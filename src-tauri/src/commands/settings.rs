//! Settings and location checks.
//! WP1.C: validation and an atomic `settings.json` write, and `check_locations`.
//! WP2.A adds the protected and cloud location statuses and the default-exclusions data.

use crate::error::{ErrorCode, IpcError, IpcResult};
use crate::state::{data_dir, load_settings, load_settings_strict, save_settings_atomic};
use core_engine::protections::{resolve_protections, ProtectionReason, ProtectionSet, Skips};
use core_engine::protections_for_paths;
use core_engine::roots::{self, PathProblem, MAX_PATH_CHARS};
use domain::{
    AppSettings, DefaultExclusion, LocationCheck, LocationStatus, MSG_LOCATION_CLOUD,
    MSG_LOCATION_PROTECTED,
};
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Most locations one `check_locations` call accepts.
const MAX_CHECK_PATHS: usize = 64;
/// Most custom excluded folders a user can save.
const MAX_CUSTOM_EXCLUDED: usize = 500;

#[tauri::command(async)]
pub fn get_settings(app: AppHandle) -> AppSettings {
    load_settings(&app)
}

#[tauri::command(async)]
pub fn save_settings(app: AppHandle, settings: AppSettings) -> IpcResult<()> {
    let settings = validate_settings(settings)?;
    let old = load_settings(&app);
    save_settings_atomic(&app, &settings)?;
    // The line is written while logging is on: after switching on, before switching off.
    if settings.diagnostic_logging_enabled {
        crate::logging::set_enabled(true);
        crate::events::settings_saved(&old, &settings);
    } else {
        crate::events::settings_saved(&old, &settings);
        crate::logging::set_enabled(false);
    }
    Ok(())
}

/// What `check_report_folder` found.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ReportFolderCheck {
    pub path: String,
    pub writable: bool,
    pub problem_text: Option<String>,
    /// The folder is inside OneDrive or another cloud-sync folder.
    pub in_cloud: bool,
}

/// The pure part of `check_report_folder`: whether `path` can be used, without creating
/// anything except the probe file in a folder that already exists.
pub fn check_report_path(fs: &dyn reporting::folder::Fs, path: &Path) -> ReportFolderCheck {
    let problem = if !crate::reports::usable_parent(path) {
        Some("choose a folder, not a drive".to_owned())
    } else {
        crate::reports::check_parent(fs, path).err()
    };
    ReportFolderCheck {
        path: path.to_string_lossy().into_owned(),
        writable: problem.is_none(),
        problem_text: problem,
        in_cloud: platform::known_folders::is_in_cloud_folder(path),
    }
}

/// Checks a reports folder (the given one, or the one in use) can be written to and whether
/// it is inside a cloud-sync folder (for the one-time OneDrive warning).
#[tauri::command(async)]
pub fn check_report_folder(app: AppHandle, path: Option<String>) -> ReportFolderCheck {
    let path = match path {
        Some(p) => PathBuf::from(p),
        None => crate::reports::report_parent(&load_settings(&app)),
    };
    check_report_path(&reporting::folder::RealFs, &path)
}

/// Which built-in protections are effectively on (plan 4.7), and whether an administrator has
/// allowed them to be turned off on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ProtectionState {
    pub system: bool,
    pub apps: bool,
    pub recycle: bool,
    /// Cloud folders are skipped. A user choice, so it never needs the machine flag.
    pub cloud: bool,
    pub machine_flag_off: bool,
}

/// The one rule for the protection switches; the same one `resolve_protections` applies.
pub fn combine_protection(settings: &AppSettings, machine_flag_off: bool) -> ProtectionState {
    let skips = Skips::from_settings(settings, machine_flag_off);
    ProtectionState {
        system: skips.system,
        apps: skips.apps,
        recycle: skips.recycle,
        cloud: skips.cloud,
        machine_flag_off,
    }
}

/// Reads the machine flag. A read error counts as "flag not set" (protection stays on).
fn machine_flag_off() -> bool {
    match platform::registry::read_hklm_dword(
        platform::registry::SOLECOPY_KEY,
        platform::registry::PROTECTION_OFF_VALUE,
    ) {
        Ok(v) => v.is_some_and(|v| v != 0),
        Err(e) => {
            tracing::warn!("protection flag could not be read: {e}");
            false
        }
    }
}

const MSG_PROTECTION_DECLINED: &str =
    "Administrator permission was not granted, so this protection stays on.";
const MSG_PROTECTION_FAILED: &str =
    "Could not turn off this protection. It stays on. Please try again.";
/// How long the elevated helper may take once the UAC prompt has been answered.
const HELPER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Maps the elevated helper's outcome to success or a friendly error. Only exit code 0 is
/// success; a declined UAC prompt (1223) gets its own message.
fn helper_outcome(result: platform::Result<u32>) -> IpcResult<()> {
    match result {
        Ok(platform::elevation::EXIT_OK) => Ok(()),
        Err(platform::PlatformError::Os { code, .. })
            if code == platform::elevation::ERROR_CANCELLED =>
        {
            Err(IpcError::new(
                ErrorCode::AccessDenied,
                MSG_PROTECTION_DECLINED,
            ))
        }
        other => {
            tracing::warn!("protection helper failed: {other:?}");
            Err(IpcError::internal(MSG_PROTECTION_FAILED))
        }
    }
}

#[tauri::command(async)]
pub fn get_protection_state(app: AppHandle) -> ProtectionState {
    combine_protection(&load_settings(&app), machine_flag_off())
}

/// Sets one switch (`system`, `apps`, `recycle` or `cloud`) in `settings`.
fn apply_switch(settings: &mut AppSettings, switch: &str, on: bool) -> IpcResult<()> {
    match switch {
        "system" => settings.skip_system_folders = on,
        "apps" => settings.skip_app_folders = on,
        "recycle" => settings.skip_recycle_bin = on,
        "cloud" => settings.skip_cloud_folders = on,
        _ => return Err(invalid_input("Unknown protection switch.")),
    }
    Ok(())
}

/// Turns one protection switch on or off. On just saves. Off saves too when an administrator
/// already allowed it on this PC (the machine flag); otherwise it first relaunches this exe
/// elevated (UAC) to set the flag. The `cloud` switch is a plain preference: it just saves. A declined prompt or any failure leaves everything unchanged.
#[tauri::command]
pub async fn set_protection_switch(
    app: AppHandle,
    switch: String,
    on: bool,
) -> IpcResult<ProtectionState> {
    // Reject an unknown name before any prompt.
    apply_switch(&mut AppSettings::default(), &switch, on)?;
    let mut flag = false;
    if !on && switch != "cloud" {
        flag = tauri::async_runtime::spawn_blocking(machine_flag_off)
            .await
            .map_err(|_| IpcError::from_code(ErrorCode::Internal))?;
        if !flag {
            let outcome = tauri::async_runtime::spawn_blocking(|| {
                platform::elevation::run_elevated_and_wait(
                    &[std::ffi::OsString::from(
                        platform::elevation::PROTECTION_OFF_ARG,
                    )],
                    HELPER_TIMEOUT,
                )
            })
            .await
            .map_err(|_| IpcError::from_code(ErrorCode::Internal))?;
            helper_outcome(outcome)?;
            // Trust but verify: the flag must really be set before the switch follows.
            flag = tauri::async_runtime::spawn_blocking(machine_flag_off)
                .await
                .map_err(|_| IpcError::from_code(ErrorCode::Internal))?;
            if !flag {
                return Err(IpcError::internal(MSG_PROTECTION_FAILED));
            }
        }
    }
    // Never write back guessed defaults over a settings file that could not be read.
    let mut settings = load_settings_strict(&app)?;
    apply_switch(&mut settings, &switch, on)?;
    save_settings_atomic(&app, &settings)?;
    if on || switch == "cloud" {
        flag = tauri::async_runtime::spawn_blocking(machine_flag_off)
            .await
            .map_err(|_| IpcError::from_code(ErrorCode::Internal))?;
    }
    Ok(combine_protection(&settings, flag))
}

fn invalid_input(message: impl Into<String>) -> IpcError {
    IpcError::new(ErrorCode::InvalidInput, message)
}

/// Checks the settings a user wants to save and returns them cleaned up: custom excluded
/// folders are tidied (separators, trailing slash) and de-duplicated case-insensitively, the
/// first spelling winning. Anything unacceptable is an `invalid_input` error with a friendly
/// message that does not echo the path.
pub fn validate_settings(mut settings: AppSettings) -> IpcResult<AppSettings> {
    if settings.custom_excluded_folders.len() > MAX_CUSTOM_EXCLUDED {
        return Err(invalid_input(format!(
            "You can exclude up to {MAX_CUSTOM_EXCLUDED} folders. Remove some and try again."
        )));
    }
    let mut seen = HashSet::new();
    let mut cleaned = Vec::with_capacity(settings.custom_excluded_folders.len());
    for folder in &settings.custom_excluded_folders {
        if let Err(problem) = roots::validate_absolute(&folder.to_string_lossy()) {
            return Err(invalid_input(format!(
                "An excluded folder is not valid. {}",
                location_message(problem)
            )));
        }
        // Both succeed: validate_absolute just accepted the path.
        if let (Some(key), Some(path)) = (roots::path_key(folder), roots::normalize_path(folder)) {
            if seen.insert(key) {
                cleaned.push(path);
            }
        }
    }
    settings.custom_excluded_folders = cleaned;
    // The reports folder is added to every scan's protections, so a bad value must not get
    // saved: it has to be a real absolute folder, not a drive root.
    if let Some(folder) = &mut settings.report_folder {
        let valid = roots::validate_absolute(&folder.to_string_lossy()).is_ok()
            && crate::reports::usable_parent(folder);
        if !valid {
            return Err(invalid_input(
                "The reports folder is not valid. Choose a folder, not a whole drive.",
            ));
        }
        // D4: the reports folder is excluded from every scan, so it is always the app's own
        // `<picked>\SoleCopy Reports`, never the picked folder itself (which would drop the
        // user's files there from scans).
        let named = folder
            .file_name()
            .is_some_and(|n| crate::reports::is_reports_folder_name(&n.to_string_lossy()));
        if !named {
            folder.push(crate::reports::DEFAULT_FOLDER_NAME);
        }
    }
    Ok(settings)
}

fn location_message(problem: PathProblem) -> String {
    match problem {
        PathProblem::Empty => "The folder path is empty.".to_owned(),
        PathProblem::TooLong => format!("The path is longer than {MAX_PATH_CHARS} characters."),
        PathProblem::NotAbsolute => {
            "Use a full path that starts with a drive letter or a network share.".to_owned()
        }
        PathProblem::ParentComponent => "The path must not contain \"..\".".to_owned(),
        PathProblem::InvalidCharacters => {
            "The path contains characters Windows does not allow.".to_owned()
        }
    }
}

/// Checks each path: `ok`, `missing`, `unreadable`, `nested_in` (already covered by another
/// selected location, see `LocationCheck::nested_in`) or `invalid`. Results are in input
/// order. A location that is, or is inside, a protected or cloud folder is `protected` or
/// `cloud` (it will be skipped); one that merely contains protected folders stays `ok`. If
/// the protected locations cannot be worked out the whole call fails with a friendly error,
/// so nothing is silently shown as fine. More than 64 paths is an `invalid_input` error.
#[tauri::command]
pub async fn check_locations(app: AppHandle, paths: Vec<String>) -> IpcResult<Vec<LocationCheck>> {
    if paths.len() > MAX_CHECK_PATHS {
        return Err(invalid_input(format!(
            "You can check up to {MAX_CHECK_PATHS} locations at a time."
        )));
    }
    // A settings file that exists but cannot be read must not become the defaults: the
    // user's excluded folders would silently stop being reported.
    let settings = load_settings_strict(&app)?;
    let own_data = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        check_locations_resolving(paths, &settings, &own_data)
    })
    .await
    .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
}

const MSG_PROTECTIONS_UNAVAILABLE: &str =
    "SoleCopy could not check which folders are protected. Please try again.";

/// Resolves the protected locations for the volumes of `paths`, then checks them. The volumes
/// are those the paths are typed on **and** those they really resolve to (a `subst` alias, a
/// junction or a mapped drive), the same convergence a scan uses (`core_engine::prepare`).
pub fn check_locations_resolving(
    paths: Vec<String>,
    settings: &AppSettings,
    own_data_dir: &Path,
) -> IpcResult<Vec<LocationCheck>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let valid = valid_paths(&paths);
    let protections = protections_for_paths(
        &valid,
        &|volumes| resolve_protections(volumes, settings, own_data_dir),
        &|p| {
            let real = platform::paths::final_path(p).ok()?;
            roots::volume_root_of(&real)
        },
    )
    .map_err(|e| {
        tracing::warn!("protected locations could not be resolved: {e}");
        IpcError::internal(MSG_PROTECTIONS_UNAVAILABLE)
    })?;
    Ok(check_locations_blocking(paths, &protections))
}

/// The paths that are acceptable absolute locations, cleaned up.
fn valid_paths(paths: &[String]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|raw| roots::validate_absolute(raw).is_ok())
        .filter_map(|raw| roots::normalize_path(Path::new(raw)))
        .collect()
}

fn result(path: &str, status: LocationStatus, message: impl Into<String>) -> LocationCheck {
    LocationCheck {
        path: PathBuf::from(path),
        status,
        message: message.into(),
        nested_in: None,
    }
}

/// The blocking part of `check_locations`; touches the file system. `protections` decides
/// the `protected` and `cloud` statuses (checked before the folder is opened, because
/// protected folders are often unreadable).
pub fn check_locations_blocking(
    paths: Vec<String>,
    protections: &ProtectionSet,
) -> Vec<LocationCheck> {
    let path_bufs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let covering = roots::covering_roots(&path_bufs);
    paths
        .iter()
        .zip(path_bufs.iter().zip(covering))
        .map(|(raw, (buf, covered_by))| {
            let folder = match roots::validate_absolute(raw) {
                Ok(()) => roots::normalize_path(buf),
                Err(problem) => {
                    return result(raw, LocationStatus::Invalid, location_message(problem))
                }
            };
            let Some(folder) = folder else {
                return result(
                    raw,
                    LocationStatus::Invalid,
                    location_message(PathProblem::NotAbsolute),
                );
            };
            // As typed, and where it really is (`subst`, junction, mapped drive): either one
            // inside a protected folder is skipped, as a scan would skip it.
            let protection = protections.classify(&folder).or_else(|| {
                platform::paths::final_path(&folder)
                    .ok()
                    .and_then(|real| protections.classify(&real))
            });
            match protection {
                Some(ProtectionReason::Cloud) => {
                    return result(raw, LocationStatus::Cloud, MSG_LOCATION_CLOUD)
                }
                Some(_) => return result(raw, LocationStatus::Protected, MSG_LOCATION_PROTECTED),
                None => {}
            }
            match probe_folder(&folder) {
                Probe::Missing => {
                    result(raw, LocationStatus::Missing, "This folder was not found.")
                }
                Probe::NotAFolder => result(
                    raw,
                    LocationStatus::Invalid,
                    "This is a file. Choose a folder instead.",
                ),
                Probe::Unreadable => result(
                    raw,
                    LocationStatus::Unreadable,
                    "This folder cannot be opened. Check that you have access to it.",
                ),
                Probe::Ok => match covered_by {
                    Some(outer) => LocationCheck {
                        nested_in: Some(outer),
                        ..result(
                            raw,
                            LocationStatus::NestedIn,
                            "Already included in another selected location.",
                        )
                    },
                    None => result(raw, LocationStatus::Ok, "Ready to scan."),
                },
            }
        })
        .collect()
}

enum Probe {
    Ok,
    Missing,
    NotAFolder,
    Unreadable,
}

fn probe_folder(folder: &Path) -> Probe {
    match std::fs::metadata(folder) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Probe::Missing,
        Err(_) => return Probe::Unreadable,
        Ok(m) if !m.is_dir() => return Probe::NotAFolder,
        Ok(_) => {}
    }
    match std::fs::read_dir(folder) {
        Ok(_) => Probe::Ok,
        Err(e) if e.kind() == ErrorKind::NotFound => Probe::Missing,
        Err(_) => Probe::Unreadable,
    }
}

/// The folders SoleCopy skips by default, with the reason, resolved now for this computer:
/// system and application folders (when protection is on), cloud sync folders and
/// SoleCopy's own data folder. Only folders that exist are listed; the user's own excluded
/// folders are not part of the list.
#[tauri::command]
pub async fn get_default_exclusions(app: AppHandle) -> IpcResult<Vec<DefaultExclusion>> {
    let mut settings = load_settings(&app);
    settings.custom_excluded_folders.clear();
    let own_data = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || default_exclusions(&settings, &own_data))
        .await
        .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
}

fn default_exclusions(
    settings: &AppSettings,
    own_data_dir: &Path,
) -> IpcResult<Vec<DefaultExclusion>> {
    let volumes = platform::drives::logical_drives().unwrap_or_else(|_| {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
        vec![PathBuf::from(format!("{drive}\\"))]
    });
    let set = resolve_protections(&volumes, settings, own_data_dir).map_err(|e| {
        tracing::warn!("protected locations could not be resolved: {e}");
        IpcError::internal(MSG_PROTECTIONS_UNAVAILABLE)
    })?;
    let mut out: Vec<DefaultExclusion> = set
        .entries()
        .iter()
        .filter(|(path, _)| {
            !matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == ErrorKind::NotFound)
        })
        .map(|(path, reason)| DefaultExclusion {
            path: path.clone(),
            reason: reason_text(*reason).to_owned(),
        })
        .collect();
    out.sort_by_key(|e| e.path.to_string_lossy().to_uppercase());
    Ok(out)
}

fn reason_text(reason: ProtectionReason) -> &'static str {
    match reason {
        ProtectionReason::Protected => "Protected system or application folder",
        ProtectionReason::Cloud => "Cloud sync folder",
        ProtectionReason::AppData => "Installed application data",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reports_folder_must_be_a_real_folder_not_a_drive() {
        let with = |p: &str| AppSettings {
            report_folder: Some(PathBuf::from(p)),
            ..Default::default()
        };
        assert!(validate_settings(with(r"D:\Clients\SoleCopy Reports")).is_ok());
        assert!(validate_settings(AppSettings::default()).is_ok());
        // D4: a picked folder always gets its own `SoleCopy Reports` inside, never twice.
        let folder = |p: &str| validate_settings(with(p)).unwrap().report_folder.unwrap();
        assert_eq!(
            folder(r"D:\Clients"),
            PathBuf::from(r"D:\Clients\SoleCopy Reports")
        );
        assert_eq!(
            folder(r"D:\Clients\solecopy reports"),
            PathBuf::from(r"D:\Clients\solecopy reports")
        );
        for bad in ["reports", r"D:", r"\server\share", ""] {
            assert!(validate_settings(with(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn check_report_path_names_the_problem_and_creates_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let fresh = tmp.path().join("SoleCopy Reports");
        let ok = check_report_path(&reporting::folder::RealFs, &fresh);
        assert!(ok.writable && ok.problem_text.is_none());
        assert!(!fresh.exists());
        let root = check_report_path(&reporting::folder::RealFs, Path::new(r"D:"));
        assert!(!root.writable);
    }

    #[test]
    fn a_switch_is_off_only_when_it_and_the_machine_flag_say_off() {
        let mut settings = AppSettings::default();
        apply_switch(&mut settings, "recycle", false).unwrap();
        for (flag, expected) in [(false, (true, true, true)), (true, (true, true, false))] {
            let s = combine_protection(&settings, flag);
            assert_eq!((s.system, s.apps, s.recycle), expected, "flag={flag}");
            assert_eq!(s.machine_flag_off, flag);
        }
        apply_switch(&mut settings, "system", false).unwrap();
        apply_switch(&mut settings, "apps", false).unwrap();
        let s = combine_protection(&settings, true);
        assert_eq!((s.system, s.apps, s.recycle), (false, false, false));
        apply_switch(&mut settings, "apps", true).unwrap();
        assert!(combine_protection(&settings, true).apps);
        // Cloud follows its own switch whatever the machine flag says.
        apply_switch(&mut settings, "cloud", false).unwrap();
        for flag in [false, true] {
            assert!(!combine_protection(&settings, flag).cloud, "flag={flag}");
        }
        apply_switch(&mut settings, "cloud", true).unwrap();
        assert!(combine_protection(&settings, false).cloud);
        assert_eq!(
            apply_switch(&mut settings, "bogus", true).unwrap_err().code,
            ErrorCode::InvalidInput
        );
    }

    #[test]
    fn helper_exit_codes_map_to_friendly_results() {
        use platform::PlatformError;
        assert!(helper_outcome(Ok(0)).is_ok());
        for code in [2, 3, 4, 1] {
            let e = helper_outcome(Ok(code)).unwrap_err();
            assert_eq!(e.message, MSG_PROTECTION_FAILED);
        }
        let declined = helper_outcome(Err(PlatformError::Os {
            api: "ShellExecuteExW",
            code: 1223,
        }))
        .unwrap_err();
        assert_eq!(declined.code, ErrorCode::AccessDenied);
        assert_eq!(declined.message, MSG_PROTECTION_DECLINED);
        let timeout = helper_outcome(Err(PlatformError::Os {
            api: "WaitForSingleObject",
            code: 258,
        }))
        .unwrap_err();
        assert_eq!(timeout.message, MSG_PROTECTION_FAILED);
    }

    fn settings_with(folders: &[&str]) -> AppSettings {
        AppSettings {
            custom_excluded_folders: folders.iter().map(PathBuf::from).collect(),
            ..AppSettings::default()
        }
    }

    #[test]
    fn validate_settings_passes_allow_file_deletion_through() {
        let off = AppSettings {
            allow_file_deletion: false,
            ..AppSettings::default()
        };
        assert!(!validate_settings(off).unwrap().allow_file_deletion);
        assert!(
            validate_settings(AppSettings::default())
                .unwrap()
                .allow_file_deletion
        );
    }

    #[test]
    fn validate_dedups_case_insensitively_and_tidies() {
        let out = validate_settings(settings_with(&[r"D:\Old\", "d:/old", r"E:\x"])).unwrap();
        assert_eq!(
            out.custom_excluded_folders,
            vec![PathBuf::from(r"D:\Old"), PathBuf::from(r"E:\x")]
        );
    }

    #[test]
    fn validate_rejects_relative_dotdot_empty_and_long() {
        for bad in ["Work", r"D:\a\..\b", ""] {
            let e = validate_settings(settings_with(&[bad])).unwrap_err();
            assert_eq!(e.code, ErrorCode::InvalidInput, "{bad}");
        }
        let long = format!(r"D:\{}", "a".repeat(MAX_PATH_CHARS));
        assert_eq!(
            validate_settings(settings_with(&[&long])).unwrap_err().code,
            ErrorCode::InvalidInput
        );
    }

    #[test]
    fn validate_caps_the_list() {
        let many: Vec<String> = (0..=MAX_CUSTOM_EXCLUDED)
            .map(|i| format!(r"D:\f{i}"))
            .collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(
            validate_settings(settings_with(&refs)).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        assert!(validate_settings(settings_with(&refs[..MAX_CUSTOM_EXCLUDED])).is_ok());
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("solecopy-loc-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn no_protections() -> ProtectionSet {
        ProtectionSet::from_entries(Vec::new())
    }

    #[test]
    fn protected_and_cloud_locations_are_flagged_but_parents_are_ok() {
        let dir = scratch("prot");
        let sys = dir.join("Windows");
        let cloud = dir.join("OneDrive");
        std::fs::create_dir_all(sys.join("System32")).unwrap();
        std::fs::create_dir_all(cloud.join("Docs")).unwrap();
        std::fs::create_dir_all(dir.join("WindowsApps2")).unwrap();
        let set = ProtectionSet::from_entries(vec![
            (sys.clone(), ProtectionReason::Protected),
            (cloud.clone(), ProtectionReason::Cloud),
        ]);
        let out = check_locations_blocking(
            vec![
                s(&sys),
                s(&sys.join("System32")),
                s(&cloud.join("Docs")),
                s(&dir),
                s(&dir.join("WindowsApps2")),
                s(&dir.join("windows")),
            ],
            &set,
        );
        let statuses: Vec<_> = out.iter().map(|c| c.status).collect();
        assert_eq!(
            statuses,
            vec![
                LocationStatus::Protected,
                LocationStatus::Protected,
                LocationStatus::Cloud,
                LocationStatus::Ok,
                // Not protected, only nested in the selected parent.
                LocationStatus::NestedIn,
                LocationStatus::Protected,
            ]
        );
        assert_eq!(out[0].message, MSG_LOCATION_PROTECTED);
        assert_eq!(out[2].message, MSG_LOCATION_CLOUD);
    }

    #[test]
    fn unresolvable_protections_give_a_friendly_error() {
        let relative_own = Path::new("data");
        let err = check_locations_resolving(
            vec![r"C:\x".to_owned()],
            &AppSettings::default(),
            relative_own,
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert_eq!(err.message, MSG_PROTECTIONS_UNAVAILABLE);
    }

    #[test]
    fn only_valid_paths_are_used_for_volumes() {
        let v = valid_paths(&[
            r"c:\a".into(),
            r"\\?\D:\x".into(),
            r"\\srv\share\y".into(),
            "relative".into(),
            r"D:\a\..\b".into(),
        ]);
        let roots: Vec<_> = v.iter().filter_map(|p| roots::volume_root_of(p)).collect();
        assert_eq!(
            roots,
            vec![
                PathBuf::from(r"c:\"),
                PathBuf::from(r"D:\"),
                PathBuf::from(r"\\srv\share\")
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_subst_alias_of_a_protected_folder_is_reported_protected() {
        let dir = scratch("alias");
        let sys = dir.join("Windows");
        std::fs::create_dir_all(sys.join("System32")).unwrap();
        // Long-form path, as Windows gives for real protected folders (CI temp dirs are 8.3).
        let sys = std::fs::canonicalize(&sys)
            .map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\").to_string()))
            .unwrap();
        let Some(alias) = testkit::Subst::new(&sys) else {
            return; // no free drive letter or no `subst`: skip
        };
        let set = ProtectionSet::from_entries(vec![(sys.clone(), ProtectionReason::Protected)]);
        let out = check_locations_blocking(vec![s(&alias.root())], &set);
        assert_eq!(out[0].status, LocationStatus::Protected);
        drop(alias);
    }

    #[test]
    fn default_exclusions_list_windows_and_program_files() {
        let own = scratch("defaults");
        let list = default_exclusions(&AppSettings::default(), &own).unwrap();
        let has = |name: &str| {
            list.iter()
                .any(|e| e.path.to_string_lossy().to_lowercase().ends_with(name))
        };
        assert!(has(r"\windows"));
        assert!(has(r"\program files"));
        assert!(list.iter().all(|e| !e.reason.is_empty()));
    }

    fn s(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn check_reports_each_status() {
        let dir = scratch("status");
        let sub = dir.join("Sub");
        std::fs::create_dir_all(&sub).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, b"x").unwrap();
        let out = check_locations_blocking(
            vec![
                s(&dir),
                s(&sub),
                s(&dir.join("nope")),
                s(&file),
                r"relative\dir".into(),
                format!(r"{}\..\x", s(&dir)),
            ],
            &no_protections(),
        );
        let statuses: Vec<_> = out.iter().map(|c| c.status).collect();
        assert_eq!(
            statuses,
            vec![
                LocationStatus::Ok,
                LocationStatus::NestedIn,
                LocationStatus::Missing,
                LocationStatus::Invalid,
                LocationStatus::Invalid,
                LocationStatus::Invalid,
            ]
        );
        assert_eq!(out[1].nested_in, roots::normalize_path(&dir));
        assert!(out[0].nested_in.is_none());
        assert!(out.iter().all(|c| !c.message.contains("solecopy-loc-test")));
    }

    #[test]
    fn check_json_shape() {
        let dir = scratch("json");
        let out = check_locations_blocking(vec![s(&dir), s(&dir.join("x"))], &no_protections());
        let v = serde_json::to_value(&out[0]).unwrap();
        assert_eq!(v["status"], "ok");
        assert!(v.get("nested_in").is_none());
        assert!(v["message"].is_string());
        assert_eq!(serde_json::to_value(&out[1]).unwrap()["status"], "missing");
    }

    #[test]
    fn empty_input_gives_empty_output() {
        assert!(check_locations_blocking(Vec::new(), &no_protections()).is_empty());
    }
}
