//! Built-in protected locations that scans skip (production plan WP2.A, sections 4.1 and 4.7).
//! Phase 2 resolves them at run time on every selected volume ([`resolve_protections`]); the
//! fixed `C:` list below is the prototype fallback the engine still uses until WP2.D swaps it.

use domain::AppSettings;
use std::path::{Path, PathBuf};

/// Why a location is skipped. Drives the Select Locations badge and the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProtectionReason {
    /// System or installed-application location (Windows, Program Files, Recycle Bin, ...),
    /// ClearVault's own data folder, and the user's custom excluded folders.
    Protected,
    /// A cloud sync root (OneDrive, ...). Excluded while the user's cloud switch is on.
    Cloud,
    /// Per-profile application data (`AppData\Local\Programs`, `WindowsApps`, `Temp`, `Packages`).
    AppData,
}

/// Why protections could not be resolved. Callers must refuse to scan on any of these.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProtectionError {
    /// A known folder, registry value or volume could not be read; the text is for the log.
    #[error("cannot resolve protected locations: {0}")]
    Unresolved(String),
    /// A platform call (known folder, registry, volume) failed.
    #[error("cannot resolve protected locations: {0}")]
    Platform(#[from] platform::PlatformError),
    /// Contract stub (WP2.0) until WP2.A lands.
    #[error("protection resolution is not implemented yet")]
    NotImplemented,
}

/// The protected path prefixes of one scan, resolved at run time on every selected volume.
///
/// Matching is by path component, case-insensitive, after normalising `\\?\` prefixes and
/// trailing dots and spaces, so `C:\Windows` covers `C:\windows\x` but not `C:\WindowsApps2`.
/// 8.3 short names (`PROGRA~1`) are not expanded here: roots arrive in final-path form from
/// `roots::resolve_roots`. There is deliberately no public "empty" constructor: an empty set
/// would let a scan read system folders, so the only ways to get one are
/// [`resolve_protections`] and [`ProtectionSet::from_entries`] (for the resolver and tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectionSet {
    entries: Vec<(PathBuf, ProtectionReason)>,
    /// Normalised component key of each entry (same order as `entries`).
    keys: Vec<Vec<String>>,
    /// Volumes (`c:` or `\\server\share`, case-folded) whose per-volume entries were asked for.
    volumes: Vec<String>,
    /// The subset of `volumes` that could not be listed because they were gone or not ready:
    /// no per-volume entries exist for them, so nothing on them may be scanned.
    unready: Vec<String>,
}

impl ProtectionSet {
    /// Builds a set from already-resolved prefixes.
    pub fn from_entries(entries: Vec<(PathBuf, ProtectionReason)>) -> Self {
        let keys = entries.iter().map(|(p, _)| component_key(p)).collect();
        Self {
            entries,
            keys,
            volumes: Vec::new(),
            unready: Vec::new(),
        }
    }

    /// As [`from_entries`](Self::from_entries) with the volume bookkeeping filled in.
    #[cfg(test)]
    pub(crate) fn from_entries_with_volumes(
        entries: Vec<(PathBuf, ProtectionReason)>,
        volumes: Vec<String>,
        unready: Vec<String>,
    ) -> Self {
        Self {
            volumes,
            unready,
            ..Self::from_entries(entries)
        }
    }

    /// True when per-volume entries were resolved for the volume holding `path`.
    pub fn covers_volume(&self, path: &Path) -> bool {
        crate::roots::volume_key_of(path).is_some_and(|k| self.volumes.contains(&k))
    }

    /// True when the volume holding `path` could not be listed while resolving (gone or not
    /// ready). Such a volume has no per-volume protections and must not be scanned.
    pub fn volume_unready(&self, path: &Path) -> bool {
        crate::roots::volume_key_of(path).is_some_and(|k| self.unready.contains(&k))
    }

    /// The resolved prefixes with their reasons, for `get_default_exclusions` and for the
    /// engine's excluded-paths list.
    pub fn entries(&self) -> &[(PathBuf, ProtectionReason)] {
        &self.entries
    }

    /// The reason `path` is protected (it is, or is inside, a protected prefix), or `None`.
    /// A path that merely contains protected folders is not protected. If several prefixes
    /// match, `Cloud` wins, then `Protected`, then `AppData`.
    pub fn classify(&self, path: &Path) -> Option<ProtectionReason> {
        let key = component_key(path);
        self.entries
            .iter()
            .zip(&self.keys)
            .filter(|(_, k)| !k.is_empty() && key.starts_with(k))
            .map(|((_, reason), _)| *reason)
            .min_by_key(|r| match r {
                ProtectionReason::Cloud => 0,
                ProtectionReason::Protected => 1,
                ProtectionReason::AppData => 2,
            })
    }

    /// True when `path` must not be scanned or shown: `classify(path).is_some()`. Applied to
    /// every result row after the scan as well as passed to the engine.
    pub fn is_excluded(&self, path: &Path) -> bool {
        self.classify(path).is_some()
    }
}

/// Marker for the first component of a UNC path (`\\server\share`).
const UNC_MARK: &str = r"\\";

/// Normalises a path to upper-cased components: `/` becomes `\`, `\\?\`, `\\?\UNC\` and `\??\`
/// prefixes are dropped (UNC keeps a marker), `.` and empty components vanish, `..` pops, and
/// trailing dots and spaces are trimmed from every component (Windows ignores them).
fn component_key(path: &Path) -> Vec<String> {
    let text = path.to_string_lossy().replace('/', r"\");
    let lower = text.to_ascii_lowercase();
    let (rest, unc) = if lower.starts_with(r"\\?\unc\") {
        (&text[8..], true)
    } else if lower.starts_with(r"\\?\") || lower.starts_with(r"\\.\") || lower.starts_with(r"\??\")
    {
        (&text[4..], false)
    } else if let Some(unc_rest) = text.strip_prefix(r"\\") {
        (unc_rest, true)
    } else {
        (text.as_str(), false)
    };
    let mut out: Vec<String> = Vec::new();
    if unc {
        out.push(UNC_MARK.to_owned());
    }
    let floor = out.len();
    for part in rest.split('\\') {
        if part == ".." {
            // Never pops the drive or the UNC marker/server.
            if out.len() > floor + 1 {
                out.pop();
            }
            continue;
        }
        // Empty parts, `.` and parts made only of dots and spaces vanish.
        let part = part.trim_end_matches(['.', ' ']);
        if !part.is_empty() {
            out.push(part.to_uppercase());
        }
    }
    out
}

fn is_drive(component: &str) -> bool {
    let b = component.as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// Absolute drive-letter or UNC key.
fn is_absolute_key(key: &[String]) -> bool {
    match key.first() {
        Some(first) => first == UNC_MARK || is_drive(first),
        None => false,
    }
}

/// The per-volume names of plan 4.1 (folders and files at the top of every volume).
const PER_VOLUME_SYSTEM: [&str; 15] = [
    "System Volume Information",
    "Recovery",
    "Windows.old",
    "$Windows.~BT",
    "$Windows.~WS",
    "$WinREAgent",
    "$SysReset",
    "$GetCurrent",
    "Config.Msi",
    "PerfLogs",
    "pagefile.sys",
    "hiberfil.sys",
    "swapfile.sys",
    "DumpStack.log",
    "DumpStack.log.tmp",
];
const PER_VOLUME_APPS: [&str; 1] = ["MSOCache"];
const PER_VOLUME_RECYCLE: [&str; 1] = ["$Recycle.Bin"];

/// Which built-in categories a scan skips. System = Windows folders and per-volume system
/// entries; apps = Program Files, ProgramData, per-profile app data and `MSOCache`;
/// recycle = `$Recycle.Bin`; cloud = OneDrive and other cloud sync roots. ClearVault's data
/// folder and the user's excluded folders are skipped whatever these say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Skips {
    pub system: bool,
    pub apps: bool,
    pub recycle: bool,
    pub cloud: bool,
}

impl Skips {
    pub const ALL: Skips = Skips {
        system: true,
        apps: true,
        recycle: true,
        cloud: true,
    };

    /// The one rule: a system, app or recycle category is skipped unless its user switch is off
    /// **and** an administrator allowed protections to be turned off on this PC (the machine
    /// flag). Cloud is the user's own choice: it follows its switch alone, no flag, no UAC.
    pub fn from_settings(settings: &AppSettings, machine_flag_set: bool) -> Self {
        let skip = |user_on: bool| user_on || !machine_flag_set;
        Self {
            system: skip(settings.skip_system_folders),
            apps: skip(settings.skip_app_folders),
            recycle: skip(settings.skip_recycle_bin),
            cloud: settings.skip_cloud_folders,
        }
    }

    /// True when any per-volume category (system, apps, recycle) is on; cloud has no
    /// per-volume entries.
    pub fn any(self) -> bool {
        self.system || self.apps || self.recycle
    }

    fn names(self) -> impl Iterator<Item = &'static str> {
        let pick = |on: bool, names: &'static [&'static str]| if on { names } else { &[] };
        pick(self.system, &PER_VOLUME_SYSTEM)
            .iter()
            .chain(pick(self.apps, &PER_VOLUME_APPS))
            .chain(pick(self.recycle, &PER_VOLUME_RECYCLE))
            .copied()
    }
}

const PROTECTION_OFF_KEY: &str = r"SOFTWARE\Innovizta\ClearVaultCA";
const PROTECTION_OFF_VALUE: &str = "ProtectionOff";

fn unresolved(what: &str) -> ProtectionError {
    ProtectionError::Unresolved(what.to_owned())
}

/// Resolves every protected location for a scan over `volumes` (the roots of the selected
/// drives, used to find per-volume folders and other Windows installs).
///
/// Includes (plan 4.1): the Windows directory and any top-level directory holding
/// `System32\config`, the per-volume list, Program Files/ProgramData, top-level `Program
/// Files*` on each volume, per-profile `AppData\Local\Programs` and `WindowsApps`, cloud sync
/// roots (unless `skip_cloud_folders` is off), `own_data_dir` (always) and `settings.custom_excluded_folders` (always).
/// Each built-in category (see [`Skips`]) is omitted only when its user switch is off **and**
/// the HKLM `ProtectionOff` flag (an administrator allowed it) is set (plan 4.7). Only drive-letter volumes
/// get per-volume entries. Any failure to resolve returns `Err`: fail closed, never partial.
pub fn resolve_protections(
    volumes: &[PathBuf],
    settings: &AppSettings,
    own_data_dir: &Path,
) -> Result<ProtectionSet, ProtectionError> {
    let skips = Skips::from_settings(settings, protection_flag_set()?);
    resolve_protections_with(volumes, settings, own_data_dir, skips)
}

/// True when the machine flag `HKLM\SOFTWARE\Innovizta\ClearVaultCA\ProtectionOff` is non-zero.
fn protection_flag_set() -> Result<bool, ProtectionError> {
    Ok(
        platform::registry::read_hklm_dword(PROTECTION_OFF_KEY, PROTECTION_OFF_VALUE)?
            .is_some_and(|v| v != 0),
    )
}

/// As [`resolve_protections`] with the decision made: a category of `skips` that is false is
/// left out (cloud roots are looked up only when `skips.cloud`); `own_data_dir` and custom
/// excluded folders are always included.
pub fn resolve_protections_with(
    volumes: &[PathBuf],
    settings: &AppSettings,
    own_data_dir: &Path,
    skips: Skips,
) -> Result<ProtectionSet, ProtectionError> {
    use platform::known_folders::{get, user_profiles, KnownFolder};
    let mut out: Vec<(PathBuf, ProtectionReason)> = Vec::new();
    let mut seen_volumes: Vec<String> = Vec::new();
    let mut unready_volumes: Vec<String> = Vec::new();

    if skips.system {
        out.push((get(KnownFolder::Windows)?, ProtectionReason::Protected));
    }
    if skips.apps {
        for folder in [
            KnownFolder::ProgramFiles,
            KnownFolder::ProgramFilesX86,
            KnownFolder::ProgramData,
        ] {
            out.push((get(folder)?, ProtectionReason::Protected));
        }
        let mut profiles = user_profiles()?;
        let local = get(KnownFolder::LocalAppData)?;
        for profile in profiles.drain(..) {
            out.push((
                profile.join(r"AppData\Local\Programs"),
                ProtectionReason::AppData,
            ));
            out.push((
                profile.join(r"AppData\Local\Microsoft\WindowsApps"),
                ProtectionReason::AppData,
            ));
            push_temp_and_packages(&profile.join(r"AppData\Local"), &mut out);
        }
        push_temp_and_packages(&local, &mut out);
        for var in ["TEMP", "TMP"] {
            if let Some(value) = std::env::var_os(var).filter(|v| !v.is_empty()) {
                let path = PathBuf::from(value);
                // A drive root or share root is never a temp folder worth protecting wholesale.
                let key = component_key(&path);
                if key.len() > 1 && is_absolute_key(&key) {
                    out.push((path, ProtectionReason::AppData));
                }
            }
        }
        out.push((local.join("Programs"), ProtectionReason::AppData));
        out.push((
            local.join(r"Microsoft\WindowsApps"),
            ProtectionReason::AppData,
        ));
    }
    if skips.any() {
        for volume in volumes {
            let (Some(root), Some(key)) = (
                crate::roots::volume_root_of(volume),
                crate::roots::volume_key_of(volume),
            ) else {
                continue;
            };
            if seen_volumes.contains(&key) {
                continue;
            }
            seen_volumes.push(key.clone());
            if !volume_entries(&root, skips, &mut out)? {
                unready_volumes.push(key);
            }
        }
    }

    if skips.cloud {
        let env = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
            .map(|var| std::env::var_os(var).map(PathBuf::from));
        for root in cloud_roots(
            platform::registry::user_sync_roots()?,
            platform::registry::onedrive_account_folders()?,
            env,
        ) {
            out.push((root, ProtectionReason::Cloud));
        }
    }

    if !is_absolute_key(&component_key(own_data_dir)) {
        return Err(unresolved(
            "the ClearVault data folder is not an absolute path",
        ));
    }
    out.push((own_data_dir.to_path_buf(), ProtectionReason::Protected));

    for folder in &settings.custom_excluded_folders {
        if !is_absolute_key(&component_key(folder)) {
            return Err(unresolved("an excluded folder is not an absolute path"));
        }
        out.push((folder.clone(), ProtectionReason::Protected));
    }

    let mut seen = std::collections::HashSet::new();
    out.retain(|(p, r)| seen.insert((component_key(p), *r)));
    let mut set = ProtectionSet::from_entries(out);
    // Requested volumes are recorded even with built-in protection off, so callers can tell
    // which volumes a later pass still has to add.
    for volume in volumes {
        if let Some(key) = crate::roots::volume_key_of(volume) {
            if !seen_volumes.contains(&key) {
                seen_volumes.push(key);
            }
        }
    }
    set.volumes = seen_volumes;
    set.unready = unready_volumes;
    Ok(set)
}

/// The cloud roots: sync roots from the registry, OneDrive account folders and the OneDrive
/// environment variables, in that order, keeping absolute paths only. Folders redirected into
/// OneDrive (Desktop, Documents, Pictures) sit under these roots, so path-component matching
/// already covers them.
fn cloud_roots(
    sync_roots: Vec<PathBuf>,
    account_folders: Vec<PathBuf>,
    env: [Option<PathBuf>; 3],
) -> Vec<PathBuf> {
    sync_roots
        .into_iter()
        .chain(account_folders)
        .chain(env.into_iter().flatten())
        .filter(|p| is_absolute_key(&component_key(p)))
        .collect()
}

/// Per-profile temporary files and Store-app data (`Temp`, `Packages`) under a `Local` folder.
fn push_temp_and_packages(local: &Path, out: &mut Vec<(PathBuf, ProtectionReason)>) {
    out.push((local.join("Temp"), ProtectionReason::AppData));
    out.push((local.join("Packages"), ProtectionReason::AppData));
}

/// Win32 codes for a drive or share that is gone or not ready: ERROR_FILE_NOT_FOUND,
/// ERROR_PATH_NOT_FOUND, ERROR_NOT_READY, ERROR_BAD_NETPATH, ERROR_NETWORK_UNREACHABLE,
/// ERROR_DEVICE_NOT_CONNECTED, ERROR_NETNAME_DELETED, ERROR_BAD_NET_NAME,
/// ERROR_UNEXP_NET_ERR, ERROR_NO_MEDIA_IN_DRIVE (the same set `roots` treats as unavailable).
fn is_not_ready_code(code: i32) -> bool {
    matches!(
        code,
        2 | 3 | 15 | 21 | 53 | 59 | 64 | 67 | 1112 | 1167 | 1231 | 1232
    )
}

/// Per-volume entries for the volume whose top-level folder is `root` (`X:\` or
/// `\\server\share\`): the plan 4.1 names, top-level `Program Files*` folders and any folder
/// holding `System32\config`. Returns `Ok(true)` when the volume was listed and `Ok(false)`
/// when it is gone or not ready: nothing was added, and the caller must not let a scan root on
/// that volume through. On a network share whose top level is access denied the fixed names
/// are still added (a deeper folder may be readable) and the listing-based ones are missing;
/// the post-scan row check and czkawka's own exclusions still apply. Any other listing error
/// fails closed.
fn volume_entries(
    root: &Path,
    skips: Skips,
    out: &mut Vec<(PathBuf, ProtectionReason)>,
) -> Result<bool, ProtectionError> {
    let is_share = root.to_string_lossy().starts_with(r"\\");
    let listing = match std::fs::read_dir(root) {
        Ok(listing) => listing,
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                || e.raw_os_error().is_some_and(is_not_ready_code) =>
        {
            return Ok(false)
        }
        Err(e) if is_share && e.raw_os_error() == Some(5) => {
            for name in skips.names() {
                out.push((root.join(name), ProtectionReason::Protected));
            }
            return Ok(true);
        }
        Err(e) => {
            return Err(ProtectionError::Unresolved(format!(
                "cannot list a selected volume: {e}"
            )))
        }
    };
    for name in skips.names() {
        out.push((root.join(name), ProtectionReason::Protected));
    }
    for entry in listing {
        let entry =
            entry.map_err(|e| ProtectionError::Unresolved(format!("cannot list a volume: {e}")))?;
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if !is_dir {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_uppercase();
        // A name that sorts as "Program Files" with anything after it ("Program Files (x86)").
        if skips.apps && name.starts_with("PROGRAM FILES") {
            out.push((path.clone(), ProtectionReason::Protected));
        }
        // Another Windows install: unreadable or missing probes mean "not one" (an
        // unreadable folder cannot be scanned either).
        if skips.system && path.join(r"System32\config").is_dir() {
            out.push((path, ProtectionReason::Protected));
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ProtectionReason::{AppData, Cloud, Protected};

    const NONE: Skips = Skips {
        system: false,
        apps: false,
        recycle: false,
        cloud: false,
    };

    fn set(entries: &[(&str, ProtectionReason)]) -> ProtectionSet {
        ProtectionSet::from_entries(
            entries
                .iter()
                .map(|(p, r)| (PathBuf::from(p), *r))
                .collect(),
        )
    }

    fn class(s: &ProtectionSet, p: &str) -> Option<ProtectionReason> {
        s.classify(Path::new(p))
    }

    #[test]
    fn matches_by_component() {
        let s = set(&[(r"C:\Windows", Protected)]);
        assert_eq!(class(&s, r"C:\Windows"), Some(Protected));
        assert_eq!(class(&s, r"C:\Windows\System32\x.dll"), Some(Protected));
        assert_eq!(class(&s, r"C:\WindowsApps2"), None);
        assert_eq!(class(&s, r"C:\WindowsApps2\x"), None);
        assert_eq!(class(&s, r"C:\Win"), None);
        assert_eq!(class(&s, r"D:\Windows"), None);
        // A parent that merely contains a protected folder is not protected.
        assert_eq!(class(&s, r"C:\"), None);
        assert!(s.is_excluded(Path::new(r"C:\Windows\x")));
        assert!(!s.is_excluded(Path::new(r"C:\Users")));
    }

    #[test]
    fn case_trailing_dot_space_and_slashes() {
        let s = set(&[(r"C:\Program Files", Protected)]);
        for p in [
            r"c:\PROGRAM FILES\a",
            r"C:\Program Files.\a",
            r"C:\Program Files \a",
            r"C:\Program Files. . \a",
            "C:/Program Files/a",
            r"C:\\Program Files\\a",
            r"C:\.\Program Files\a",
            r"C:\x\..\Program Files\a",
            r"C:\Program Files\a\..\..\Program Files",
        ] {
            assert_eq!(class(&s, p), Some(Protected), "{p}");
        }
        assert_eq!(class(&s, r"C:\Program Files (x86)"), None);
        assert_eq!(class(&s, r"C:\Program Files\..\Users"), None);
    }

    #[test]
    fn verbatim_and_unc_forms() {
        let s = set(&[(r"C:\Windows", Protected), (r"\\Srv\Share\Cloud", Cloud)]);
        assert_eq!(class(&s, r"\\?\C:\windows\x"), Some(Protected));
        assert_eq!(class(&s, r"\\?\c:\Windows."), Some(Protected));
        assert_eq!(class(&s, r"\??\C:\Windows"), Some(Protected));
        assert_eq!(class(&s, r"\\?\C:\WindowsApps2"), None);
        assert_eq!(class(&s, r"\\srv\share\cloud\a"), Some(Cloud));
        assert_eq!(class(&s, r"\\?\UNC\SRV\SHARE\Cloud\a"), Some(Cloud));
        assert_eq!(class(&s, r"\\srv\share\other"), None);
        assert_eq!(class(&s, r"\\srv\share"), None);
        // The UNC server never matches a drive path with the same names.
        assert_eq!(class(&s, r"C:\Srv\Share\Cloud"), None);
        // `..` cannot climb out of the server and share.
        assert_eq!(class(&s, r"\\srv\share\..\..\..\share\cloud"), Some(Cloud));
        // The same entry written as a verbatim path matches normal paths.
        let v = set(&[(r"\\?\D:\Old", Protected)]);
        assert_eq!(class(&v, r"d:\old\x"), Some(Protected));
    }

    #[test]
    fn cloud_wins_over_protected_and_appdata() {
        let s = set(&[
            (r"C:\Users\a\AppData\Local\Programs", AppData),
            (r"C:\Users\a", Protected),
            (r"C:\Users\a\OneDrive", Cloud),
        ]);
        assert_eq!(class(&s, r"C:\Users\a\OneDrive\x"), Some(Cloud));
        assert_eq!(
            class(&s, r"C:\Users\a\AppData\Local\Programs\p"),
            Some(Protected)
        );
        let only = set(&[(r"C:\Users\a\AppData\Local\Programs", AppData)]);
        assert_eq!(
            class(&only, r"C:\Users\a\AppData\Local\Programs\p"),
            Some(AppData)
        );
        assert_eq!(class(&only, r"C:\Users\a\AppData\Local"), None);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cv-prot-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn fake_volume_second_windows_and_program_files_are_found() {
        let vol = scratch("vol");
        std::fs::create_dir_all(vol.join(r"Win10x\System32\config")).unwrap();
        std::fs::create_dir_all(vol.join(r"Program Files (Arm)\App")).unwrap();
        std::fs::create_dir_all(vol.join("Photos")).unwrap();
        std::fs::create_dir_all(vol.join(r"NotWindows\System32")).unwrap(); // no config
        let mut out = Vec::new();
        assert!(volume_entries(&vol, Skips::ALL, &mut out).unwrap());
        let s = ProtectionSet::from_entries(out);
        assert_eq!(
            class(&s, &vol.join(r"Win10x\Users\x").to_string_lossy()),
            Some(Protected)
        );
        assert_eq!(
            class(&s, &vol.join(r"program files (arm)\App").to_string_lossy()),
            Some(Protected)
        );
        assert_eq!(
            class(&s, &vol.join(r"$Recycle.Bin\S-1").to_string_lossy()),
            Some(Protected)
        );
        assert_eq!(
            class(&s, &vol.join("pagefile.sys").to_string_lossy()),
            Some(Protected)
        );
        for name in [
            "DumpStack.log",
            "DumpStack.log.tmp",
            r"MSOCache\All Users\x",
        ] {
            assert_eq!(
                class(&s, &vol.join(name).to_string_lossy()),
                Some(Protected),
                "{name}"
            );
        }
        assert_eq!(
            class(&s, &vol.join(r"Photos\a.jpg").to_string_lossy()),
            None
        );
        assert_eq!(
            class(&s, &vol.join(r"NotWindows\a").to_string_lossy()),
            None
        );
        assert_eq!(class(&s, &vol.to_string_lossy()), None);
        let _ = std::fs::remove_dir_all(&vol);
    }

    #[test]
    fn missing_volume_adds_nothing_and_is_not_an_error() {
        let gone = scratch("gone");
        std::fs::remove_dir_all(&gone).unwrap();
        let mut out = Vec::new();
        assert_eq!(volume_entries(&gone, Skips::ALL, &mut out), Ok(false));
        assert!(out.is_empty());
    }

    fn system_drive() -> PathBuf {
        PathBuf::from(format!(
            "{}\\",
            std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
        ))
    }

    #[test]
    fn resolves_on_this_machine() {
        let own = scratch("own");
        let settings = AppSettings {
            custom_excluded_folders: vec![PathBuf::from(r"D:\Mine")],
            ..AppSettings::default()
        };
        let s = resolve_protections_with(&[system_drive()], &settings, &own, Skips::ALL).unwrap();
        let windows =
            platform::known_folders::get(platform::known_folders::KnownFolder::Windows).unwrap();
        let pf = platform::known_folders::get(platform::known_folders::KnownFolder::ProgramFiles)
            .unwrap();
        assert_eq!(s.classify(&windows.join("System32")), Some(Protected));
        assert_eq!(s.classify(&pf.join("Anything")), Some(Protected));
        assert_eq!(
            s.classify(&system_drive().join("$Recycle.Bin")),
            Some(Protected)
        );
        assert_eq!(s.classify(&own.join("settings.json")), Some(Protected));
        assert_eq!(s.classify(Path::new(r"d:\mine\x")), Some(Protected));
        assert_eq!(s.classify(&system_drive()), None);
        let _ = std::fs::remove_dir_all(&own);
    }

    #[test]
    fn protection_off_keeps_own_and_custom_only() {
        let own = scratch("off");
        let settings = AppSettings {
            skip_system_folders: false,
            skip_app_folders: false,
            skip_recycle_bin: false,
            skip_cloud_folders: false,
            custom_excluded_folders: vec![PathBuf::from(r"D:\Mine")],
            ..AppSettings::default()
        };
        let s = resolve_protections_with(&[system_drive()], &settings, &own, NONE).unwrap();
        let windows =
            platform::known_folders::get(platform::known_folders::KnownFolder::Windows).unwrap();
        assert_eq!(s.classify(&windows), None);
        assert_eq!(s.classify(&own), Some(Protected));
        assert_eq!(s.classify(Path::new(r"D:\Mine")), Some(Protected));
        let _ = std::fs::remove_dir_all(&own);
    }

    #[test]
    fn relative_inputs_fail_closed() {
        let ok = std::env::temp_dir();
        let bad_own =
            resolve_protections_with(&[], &AppSettings::default(), Path::new("data"), NONE);
        assert!(bad_own.is_err());
        let settings = AppSettings {
            custom_excluded_folders: vec![PathBuf::from("relative")],
            ..AppSettings::default()
        };
        assert!(resolve_protections_with(&[], &settings, &ok, NONE).is_err());
    }

    #[test]
    fn volume_forms_and_coverage() {
        let set = resolve_protections_with(
            &[PathBuf::from(r"\\?\d:\x"), PathBuf::from(r"D:\")],
            &AppSettings::default(),
            &std::env::temp_dir(),
            NONE,
        )
        .unwrap();
        assert!(set.covers_volume(Path::new(r"D:\anything")));
        assert!(!set.covers_volume(Path::new(r"E:\anything")));
        assert!(!set.covers_volume(Path::new(r"\\srv\share\x")));
        // With protection off nothing is listed, so nothing is "not ready".
        assert!(!set.volume_unready(Path::new(r"D:\x")));
    }

    #[test]
    fn unlisted_volume_is_reported_unready() {
        let own = scratch("unready");
        // A free drive letter that does not exist: listing fails with "not found / not ready".
        let free = (b'E'..=b'Z')
            .rev()
            .map(|c| format!("{}:\\", c as char))
            .find(|r| !Path::new(r).exists());
        let Some(free) = free else { return };
        let set = resolve_protections_with(
            &[PathBuf::from(&free)],
            &AppSettings::default(),
            &own,
            Skips::ALL,
        )
        .unwrap();
        assert!(set.covers_volume(Path::new(&free)));
        // Another test may have mapped the letter meanwhile; then there is nothing to assert.
        if !Path::new(&free).exists() {
            assert!(set.volume_unready(Path::new(&free)));
        }
        let _ = std::fs::remove_dir_all(&own);
    }

    #[test]
    fn temp_and_packages_are_skipped_but_protection_off_clears_them() {
        let own = scratch("temp");
        let local =
            platform::known_folders::get(platform::known_folders::KnownFolder::LocalAppData)
                .unwrap();
        let on = resolve_protections_with(&[], &AppSettings::default(), &own, Skips::ALL).unwrap();
        assert_eq!(on.classify(&local.join(r"Temp\a.bin")), Some(AppData));
        assert_eq!(on.classify(&local.join(r"Packages\p\a.bin")), Some(AppData));
        assert_eq!(on.classify(&local.join(r"Notes\a.bin")), None);
        let off = resolve_protections_with(&[], &AppSettings::default(), &own, NONE).unwrap();
        assert_eq!(off.classify(&local.join(r"Temp\a.bin")), None);
        let _ = std::fs::remove_dir_all(&own);
    }

    fn skips_with(system: bool, apps: bool, recycle: bool) -> Skips {
        Skips {
            system,
            apps,
            recycle,
            cloud: true,
        }
    }

    #[test]
    fn categories_are_independent() {
        let own = scratch("cats");
        let windows =
            platform::known_folders::get(platform::known_folders::KnownFolder::Windows).unwrap();
        let pf = platform::known_folders::get(platform::known_folders::KnownFolder::ProgramFiles)
            .unwrap();
        let local =
            platform::known_folders::get(platform::known_folders::KnownFolder::LocalAppData)
                .unwrap();
        let bin = system_drive().join("$Recycle.Bin");
        let svi = system_drive().join("System Volume Information");
        let resolve = |s: Skips| {
            resolve_protections_with(&[system_drive()], &AppSettings::default(), &own, s).unwrap()
        };
        // Recycle off drops only $Recycle.Bin.
        let s = resolve(skips_with(true, true, false));
        assert_eq!(s.classify(&bin), None);
        assert_eq!(s.classify(&windows), Some(Protected));
        assert_eq!(s.classify(&svi), Some(Protected));
        assert_eq!(s.classify(&pf), Some(Protected));
        // System off drops Windows and per-volume system entries, not apps or the bin.
        let s = resolve(skips_with(false, true, true));
        assert_eq!(s.classify(&windows), None);
        assert_eq!(s.classify(&svi), None);
        assert_eq!(s.classify(&bin), Some(Protected));
        assert_eq!(s.classify(&pf), Some(Protected));
        assert_eq!(s.classify(&local.join("Temp")), Some(AppData));
        // Apps off drops Program Files, temp and MSOCache, not system or the bin.
        let s = resolve(skips_with(true, false, true));
        assert_eq!(s.classify(&pf), None);
        assert_eq!(s.classify(&local.join("Temp")), None);
        assert_eq!(s.classify(&system_drive().join("MSOCache")), None);
        assert_eq!(s.classify(&windows), Some(Protected));
        assert_eq!(s.classify(&bin), Some(Protected));
        // The own data folder is always skipped.
        assert_eq!(resolve(NONE).classify(&own), Some(Protected));
        let _ = std::fs::remove_dir_all(&own);
    }

    #[test]
    fn user_switches_only_count_with_the_machine_flag() {
        let off = AppSettings {
            skip_system_folders: false,
            skip_app_folders: false,
            skip_recycle_bin: false,
            skip_cloud_folders: false,
            ..AppSettings::default()
        };
        // Flag not set: the three protections are skipped whatever the switches say; the cloud
        // switch needs no flag.
        assert_eq!(
            Skips::from_settings(&off, false),
            Skips {
                cloud: false,
                ..Skips::ALL
            }
        );
        assert_eq!(
            Skips::from_settings(&AppSettings::default(), true),
            Skips::ALL
        );
        assert_eq!(Skips::from_settings(&off, true), NONE);
        let mixed = AppSettings {
            skip_recycle_bin: false,
            ..AppSettings::default()
        };
        assert_eq!(
            Skips::from_settings(&mixed, true),
            skips_with(true, true, false)
        );
    }

    #[test]
    fn cloud_switch_is_independent_of_the_machine_flag() {
        let off = AppSettings {
            skip_cloud_folders: false,
            ..AppSettings::default()
        };
        for flag in [false, true] {
            let s = Skips::from_settings(&off, flag);
            assert!(!s.cloud, "flag={flag}");
            assert!(Skips::from_settings(&AppSettings::default(), flag).cloud);
        }
    }

    #[test]
    fn cloud_roots_are_excluded_only_while_the_switch_is_on() {
        // Injected roots stand in for the registry and OneDrive variables; the resolver reads
        // the real registry, so it is exercised through `cloud_roots` and the set directly.
        let roots = cloud_roots(
            vec![
                PathBuf::from(r"C:\Users\a\OneDrive"),
                PathBuf::from("relative"),
            ],
            vec![PathBuf::from(r"D:\Work OneDrive"), PathBuf::from("")],
            [
                Some(PathBuf::from(r"C:\Users\a\OneDrive")),
                None,
                Some(PathBuf::from(r"D:\Corp")),
            ],
        );
        assert_eq!(roots.len(), 4);
        let s = ProtectionSet::from_entries(roots.into_iter().map(|p| (p, Cloud)).collect());
        // Desktop, Documents and Pictures redirected into OneDrive are covered by the root.
        for p in [
            r"C:\Users\a\OneDrive\Documents\x.pdf",
            r"c:\users\a\onedrive\Desktop\y",
            r"D:\Work OneDrive\Pictures",
            r"D:\Corp\a",
        ] {
            assert_eq!(class(&s, p), Some(Cloud), "{p}");
        }
        assert_eq!(class(&s, r"C:\Users\a\Documents\x.pdf"), None);
        assert_eq!(class(&s, r"C:\Users\a\OneDrive2\x"), None);
    }

    #[test]
    fn real_resolver_follows_the_cloud_switch_not_the_machine_flag() {
        let own = scratch("cloudsw");
        let count = |skips: Skips| {
            resolve_protections_with(&[], &AppSettings::default(), &own, skips)
                .unwrap()
                .entries()
                .iter()
                .filter(|(_, r)| *r == Cloud)
                .count()
        };
        // Switch off: no cloud entry, whatever this PC has. Switch on: at least what the PC has
        // (possibly none); the own data folder is skipped either way.
        assert_eq!(count(NONE), 0);
        let on = Skips {
            cloud: true,
            ..NONE
        };
        let set = resolve_protections_with(&[], &AppSettings::default(), &own, on).unwrap();
        assert_eq!(set.classify(&own), Some(Protected));
        let _ = std::fs::remove_dir_all(&own);
    }
}
