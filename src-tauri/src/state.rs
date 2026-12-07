//! Shared application state: the injected services, the single scan slot and the files in
//! the app data folder.

use crate::error::{IpcError, MSG_INTERNAL, MSG_PROTECTIONS_UNCONFIRMED, MSG_SAVE_SETTINGS_FAILED};
use domain::{
    AppSettings, DuplicateScanner, LicenseProvider, ReportExporter, ScanFailureReason, ScanStage,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tauri::{AppHandle, Manager};

pub struct AppServices {
    pub scanner: Arc<dyn DuplicateScanner>,
    pub licensing: Arc<dyn LicenseProvider>,
    pub reporting: Arc<dyn ReportExporter>,
}

/// What the Scanning page polls.
#[derive(Clone, Serialize, Default)]
pub struct ScanStatus {
    /// idle | running | completed | cancelled | failed
    pub state: String,
    pub stage: Option<ScanStage>,
    pub files_processed: u64,
    pub files_found: u64,
    /// Fixed progress steps (plan Phase 5): 1..=`step_count`, never goes backwards.
    pub step: u8,
    pub step_count: u8,
    pub step_label: String,
    /// `null` = indeterminate (step 1).
    pub step_percent: Option<u8>,
    /// Files done in the step, and files in the step's work set (0 = unknown).
    pub count: u64,
    pub count_total: u64,
    pub elapsed_ms: u64,
    pub error: Option<String>,
    pub has_duplicates: bool,
    /// Why a failed scan failed; `null` otherwise.
    pub reason_code: Option<ScanFailureReason>,
    /// Files or folders the engine could not read during the scan.
    pub skipped_count: u64,
    /// Set after a completed scan when its report folder or `Scan result.xlsx` could not be
    /// saved, in plain words. The Results page shows it once; the next scan clears it.
    pub report_problem: Option<String>,
}

#[derive(Default)]
pub struct ScanSlot {
    pub status: ScanStatus,
    pub started: Option<Instant>,
    pub cancel: Option<Arc<AtomicBool>>,
    /// Bumped for every scan so a stale worker can never overwrite a newer scan's state.
    pub generation: u64,
    /// A delete run is active. Kept here, under the scan slot's lock, so a scan and a delete
    /// can never both start (`start_scan` and `start_delete` each check it while holding it).
    pub delete_running: bool,
}

#[derive(Default)]
pub struct Shared(Mutex<ScanSlot>);

impl Shared {
    /// Locks the scan slot; a poisoned lock (a panicked worker) is still usable.
    pub fn lock(&self) -> MutexGuard<'_, ScanSlot> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

// ---------------------------------------------------------------------------
// Delete run state
// ---------------------------------------------------------------------------

/// One file of a finished delete run, for the result screen (paths come from the snapshot
/// taken at start and are for display only).
#[derive(Clone, Serialize)]
pub struct OutcomeView {
    pub file_id: u64,
    pub group_id: u64,
    pub path: String,
    pub size: u64,
    /// recycled | deleted | deleted_permanently_by_windows | deleted_unconfirmed | skipped
    pub result: String,
    /// The reason code of a skipped file.
    pub reason: Option<String>,
    pub reason_text: Option<String>,
    pub try_again: bool,
}

/// What `delete_status` returns.
#[derive(Clone, Serialize, Default)]
pub struct DeleteStatus {
    pub running: bool,
    pub run_id: String,
    pub done: u64,
    pub total: u64,
    pub recycled: u64,
    /// Deleted permanently (by the user's choice, by Windows, or gone unconfirmed).
    pub deleted: u64,
    pub skipped: u64,
    /// Windows deleted a file permanently or it vanished unconfirmed; the rest were not tried.
    pub halted: bool,
    /// Stopped by the user (or by the app closing).
    pub stopped: bool,
    /// The deletion record could not be written, so the run stopped after that file.
    pub record_failed: bool,
    /// `Deletion log.csv` is behind the database (open in Excel, folder out of reach); it is
    /// brought up to date later.
    pub log_pending: bool,
    /// The one line the result screen shows about the log or the report folder, if any.
    pub log_message: Option<String>,
    /// The scan folder (for the "Open folder" button), once there is one.
    pub scan_folder: Option<String>,
    pub finished: bool,
    /// Present only when finished.
    pub outcomes: Option<Vec<OutcomeView>>,
}

#[derive(Default)]
pub struct DeleteState {
    pub status: DeleteStatus,
    pub cancel: Option<Arc<AtomicBool>>,
    /// Collected while running; moved into `status.outcomes` when the run finishes.
    pub outcomes: Vec<OutcomeView>,
}

#[derive(Default)]
pub struct DeleteSlot(Mutex<DeleteState>);

impl DeleteSlot {
    pub fn lock(&self) -> MutexGuard<'_, DeleteState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Claims the slot for a new run unless a scan or another delete is active. The scan slot's
    /// lock is held while the flag is set, so this and `claim_scan_slot` exclude each other.
    /// `generation` is the scan generation the request was checked against: if a scan ran and
    /// replaced the snapshot since, the checked groups are stale and the run does not start.
    pub fn claim(
        &self,
        shared: &Shared,
        generation: u64,
        run_id: &str,
        total: u64,
    ) -> Result<Arc<AtomicBool>, IpcError> {
        let mut scan = shared.lock();
        if scan.status.state == "running" || scan.delete_running {
            return Err(IpcError::from_code(crate::error::ErrorCode::Busy));
        }
        if scan.generation != generation {
            return Err(IpcError::new(
                crate::error::ErrorCode::InvalidInput,
                crate::commands::delete::MSG_STALE,
            ));
        }
        scan.delete_running = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let mut d = self.lock();
        *d = DeleteState {
            status: DeleteStatus {
                running: true,
                run_id: run_id.to_owned(),
                total,
                ..Default::default()
            },
            cancel: Some(cancel.clone()),
            outcomes: Vec::new(),
        };
        Ok(cancel)
    }
}

/// Protections for the delete commands, kept for a short time so paging through results does
/// not resolve them again for every page. Rebuilt when expired or when a new volume appears.
#[derive(Default)]
pub struct ProtectionCache(Mutex<Option<CachedProtections>>);

pub struct CachedProtections {
    pub built: Instant,
    /// Lower-case volume roots the set was built for.
    pub volumes: Vec<String>,
    pub set: Arc<core_engine::protections::ProtectionSet>,
}

impl ProtectionCache {
    pub const MAX_AGE: std::time::Duration = std::time::Duration::from_secs(30);

    pub fn lock(&self) -> MutexGuard<'_, Option<CachedProtections>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Called before the process ends: asks a running delete to stop after the current file and
/// waits up to `grace` for it to finish and flush the record.
pub fn shutdown_delete(app: &AppHandle, grace: std::time::Duration) {
    let slot = app.state::<DeleteSlot>();
    {
        let d = slot.lock();
        if !d.status.running {
            return;
        }
        if let Some(flag) = &d.cancel {
            flag.store(true, Ordering::Relaxed);
        }
    }
    let deadline = Instant::now() + grace;
    while slot.lock().status.running && Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// The per-user data folder (`%LOCALAPPDATA%\<identifier>`, see `panic::app_dir`), created
/// if needed.
pub fn data_dir(_app: &AppHandle) -> Result<PathBuf, IpcError> {
    let dir = crate::panic::app_dir().ok_or_else(|| {
        tracing::warn!("app data folder unavailable");
        IpcError::internal(MSG_INTERNAL)
    })?;
    std::fs::create_dir_all(&dir).map_err(|e| {
        tracing::warn!("could not create the app data folder: {e}");
        IpcError::internal(MSG_INTERNAL)
    })?;
    Ok(dir)
}

pub fn settings_file(app: &AppHandle) -> Result<PathBuf, IpcError> {
    Ok(data_dir(app)?.join("settings.json"))
}

/// Set when a corrupt `settings.json` was set aside and defaults were used; the UI shows a
/// one-time notice later (read it with `take_settings_recovered`).
static SETTINGS_RECOVERED: AtomicBool = AtomicBool::new(false);

/// True once after a corrupt settings file was replaced by defaults, then false again.
pub fn take_settings_recovered() -> bool {
    SETTINGS_RECOVERED.swap(false, Ordering::SeqCst)
}

/// Saved settings; a missing file gives the defaults and a corrupt one is set aside (see
/// `load_settings_from`).
pub fn load_settings(app: &AppHandle) -> AppSettings {
    match settings_file(app) {
        Ok(file) => match try_load_settings_from(&file) {
            Ok(settings) => settings,
            Err(e) => {
                let note = match e {
                    SettingsError::Corrupt => {
                        SETTINGS_RECOVERED.store(true, Ordering::SeqCst);
                        "settings were corrupt and have been set aside; defaults used"
                    }
                    SettingsError::Unreadable(_) => "settings could not be read; defaults used",
                };
                STARTUP_WARNINGS
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(note);
                AppSettings::default()
            }
        },
        Err(_) => AppSettings::default(),
    }
}

/// Warnings found while loading settings before logging was set up.
static STARTUP_WARNINGS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

/// Logs (and clears) the warnings collected by `load_settings`; call after `logging::init`.
pub fn log_startup_warnings() {
    let notes = std::mem::take(&mut *STARTUP_WARNINGS.lock().unwrap_or_else(|p| p.into_inner()));
    for n in notes {
        tracing::warn!("{n}");
    }
}

/// Why the settings could not be read.
#[derive(Debug)]
pub enum SettingsError {
    /// The file exists but could not be read (locked, access denied, a device error).
    Unreadable(std::io::Error),
    /// The file is not valid settings JSON. It has been renamed to `<name>.corrupt-<unix
    /// seconds>` so nothing is lost; the next read finds no file and gives the defaults.
    Corrupt,
}

/// Reads the settings file. `Ok` with the defaults only when the file does not exist; a file
/// that exists but cannot be read, or is corrupt, is an `Err`, so a caller that must not guess
/// (a scan, which would otherwise lose the user's excluded folders) can refuse.
pub fn try_load_settings_from(file: &Path) -> Result<AppSettings, SettingsError> {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(AppSettings::default()),
        Err(e) => return Err(SettingsError::Unreadable(e)),
    };
    match serde_json::from_slice::<AppSettings>(&bytes) {
        Ok(settings) => Ok(settings),
        Err(_) => {
            set_aside_corrupt(file);
            Err(SettingsError::Corrupt)
        }
    }
}

/// Settings for something that must not run on guessed values (a scan, a location check, a
/// change that is saved back): a missing file gives the defaults, anything else that stops
/// the file being read refuses with the friendly "protections unconfirmed" message. A corrupt
/// file is set aside, the one-time notice is queued and this attempt is refused; the next
/// attempt starts from the defaults.
pub fn load_settings_strict(app: &AppHandle) -> Result<AppSettings, IpcError> {
    let file = settings_file(app)?;
    try_load_settings_from(&file).map_err(|e| {
        match &e {
            SettingsError::Unreadable(io) => tracing::warn!("settings could not be read: {io}"),
            SettingsError::Corrupt => {
                tracing::warn!("settings were corrupt and have been set aside");
                SETTINGS_RECOVERED.store(true, Ordering::SeqCst);
            }
        }
        IpcError::internal(MSG_PROTECTIONS_UNCONFIRMED)
    })
}

/// Reads the settings file for display and start-up. Missing or unreadable gives the
/// defaults. If the file exists but is not valid settings JSON it is renamed to
/// `<name>.corrupt-<unix seconds>` (so nothing is lost), the defaults are returned and the flag
/// is `true`.
pub fn load_settings_from(file: &Path) -> (AppSettings, bool) {
    match try_load_settings_from(file) {
        Ok(settings) => (settings, false),
        Err(SettingsError::Corrupt) => (AppSettings::default(), true),
        Err(SettingsError::Unreadable(_)) => (AppSettings::default(), false),
    }
}

fn set_aside_corrupt(file: &Path) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".corrupt-{ts}"));
    let mut target = file.with_file_name(&name);
    let mut n = 1;
    while target.exists() {
        let mut unique = name.clone();
        unique.push(format!("-{n}"));
        target = file.with_file_name(unique);
        n += 1;
    }
    // If the rename fails the corrupt file stays and the next save overwrites it.
    let _ = std::fs::rename(file, target);
}

/// Writes `settings` to the settings file atomically (see `write_atomic`).
pub fn save_settings_atomic(app: &AppHandle, settings: &AppSettings) -> Result<(), IpcError> {
    let file = settings_file(app)?;
    save_settings_to(&file, settings).map_err(|_| IpcError::internal(MSG_SAVE_SETTINGS_FAILED))
}

pub fn save_settings_to(file: &Path, settings: &AppSettings) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(settings).map_err(std::io::Error::other)?;
    write_atomic(file, &json)
}

/// Writes `<file>.tmp` next to the target, flushes and syncs it, then renames it over the
/// target. `std::fs::rename` replaces an existing file on Windows (MoveFileExW with
/// MOVEFILE_REPLACE_EXISTING), so a crash leaves either the old or the new file, never half.
pub fn write_atomic(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut tmp_name = file.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = file.with_file_name(tmp_name);
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.flush()?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, file)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// The prototype's `last_scan.json`; only read once, to import it into the snapshot store.
pub fn last_scan_file(app: &AppHandle) -> Result<PathBuf, IpcError> {
    Ok(data_dir(app)?.join("last_scan.json"))
}

// ---------------------------------------------------------------------------
// Scan-in-progress marker
// ---------------------------------------------------------------------------

/// Written when a scan starts and removed when it ends in any way. If it is still there at
/// launch, the previous run died mid-scan.
pub const SCAN_MARKER_NAME: &str = "scan_in_progress";

static INTERRUPTED_PREVIOUS: AtomicBool = AtomicBool::new(false);

/// True once if the previous run was interrupted mid-scan, then false again.
pub fn take_interrupted_previous() -> bool {
    INTERRUPTED_PREVIOUS.swap(false, Ordering::SeqCst)
}

/// Writes the marker atomically: start time (unix seconds) and the roots being scanned.
pub fn write_scan_marker(dir: &Path, roots: &[PathBuf]) -> std::io::Result<()> {
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let body = serde_json::json!({
        "started_unix": started,
        "roots": roots.iter().map(|r| r.to_string_lossy()).collect::<Vec<_>>(),
    });
    write_atomic(&dir.join(SCAN_MARKER_NAME), body.to_string().as_bytes())
}

/// Removes the marker; a missing marker is fine.
pub fn remove_scan_marker(dir: &Path) {
    if let Err(e) = std::fs::remove_file(dir.join(SCAN_MARKER_NAME)) {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!("could not remove the scan marker: {e}");
        }
    }
}

/// Launch check: true (and the marker deleted) if a marker was left behind. The previous
/// snapshot is not touched, because a scan only replaces it after it completed.
pub fn consume_scan_marker(dir: &Path) -> bool {
    let marker = dir.join(SCAN_MARKER_NAME);
    let found = marker.exists();
    if found {
        remove_scan_marker(dir);
    }
    // A leftover temp file from an interrupted marker write is also stale.
    let _ = std::fs::remove_file(dir.join(format!("{SCAN_MARKER_NAME}.tmp")));
    found
}

/// How long exit waits for a cancelled scan to stop.
pub const SHUTDOWN_GRACE: std::time::Duration = std::time::Duration::from_secs(3);

/// Called before the process ends: asks a running scan to stop, waits up to `grace` for its
/// worker to publish a terminal state, then removes the marker so the next launch does not
/// report a false interruption. Blocking; call it off the UI thread where possible.
pub fn shutdown_scan(app: &AppHandle, grace: std::time::Duration) {
    let shared = app.state::<Shared>();
    {
        let slot = shared.lock();
        if slot.status.state != "running" {
            return;
        }
        crate::events::exit_while_scanning();
        if let Some(flag) = &slot.cancel {
            flag.store(true, Ordering::Relaxed);
        }
    }
    let deadline = Instant::now() + grace;
    while shared.lock().status.state == "running" && Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    if let Ok(dir) = data_dir(app) {
        remove_scan_marker(&dir);
    }
}

/// Called once from setup: records whether the previous run was interrupted.
pub fn detect_interrupted_previous(app: &AppHandle) {
    if let Ok(dir) = data_dir(app) {
        if consume_scan_marker(&dir) {
            INTERRUPTED_PREVIOUS.store(true, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod settings_file_tests {
    use super::*;
    use domain::ScanPerformance;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "clearvault-settings-test-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_file_gives_defaults_without_flag() {
        let dir = scratch("missing");
        let (s, recovered) = load_settings_from(&dir.join("settings.json"));
        assert_eq!(s, AppSettings::default());
        assert!(!recovered);
    }

    #[test]
    fn save_then_load_round_trips_and_replaces_existing() {
        let dir = scratch("roundtrip");
        let file = dir.join("settings.json");
        let mut s = AppSettings::default();
        save_settings_to(&file, &s).unwrap();
        s.performance = ScanPerformance::High;
        s.custom_excluded_folders = vec![PathBuf::from(r"D:\Archive")];
        save_settings_to(&file, &s).unwrap();
        assert_eq!(load_settings_from(&file), (s, false));
        assert!(!dir.join("settings.json.tmp").exists());
    }

    #[test]
    fn stale_tmp_file_is_overwritten() {
        let dir = scratch("stale");
        let file = dir.join("settings.json");
        std::fs::write(dir.join("settings.json.tmp"), b"garbage").unwrap();
        save_settings_to(&file, &AppSettings::default()).unwrap();
        assert!(!dir.join("settings.json.tmp").exists());
        assert!(!load_settings_from(&file).1);
    }

    #[test]
    fn corrupt_file_is_set_aside_and_defaults_returned() {
        let dir = scratch("corrupt");
        let file = dir.join("settings.json");
        std::fs::write(&file, b"{ not json").unwrap();
        let (s, recovered) = load_settings_from(&file);
        assert_eq!(s, AppSettings::default());
        assert!(recovered);
        assert!(!file.exists());
        let kept: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(kept.len(), 1);
        assert!(kept[0].starts_with("settings.json.corrupt-"), "{kept:?}");
        // The next load is clean.
        assert_eq!(load_settings_from(&file), (AppSettings::default(), false));
    }

    #[test]
    fn empty_and_wrong_type_files_count_as_corrupt() {
        for (name, body) in [("empty", ""), ("wrongtype", r#"{"performance": 7}"#)] {
            let dir = scratch(name);
            let file = dir.join("settings.json");
            std::fs::write(&file, body).unwrap();
            assert!(load_settings_from(&file).1, "{name}");
        }
    }

    #[test]
    fn settings_file_keeps_allow_file_deletion() {
        let dir = scratch("allow_delete");
        let file = dir.join("settings.json");
        let off = AppSettings {
            allow_file_deletion: false,
            ..AppSettings::default()
        };
        save_settings_to(&file, &off).unwrap();
        assert!(!try_load_settings_from(&file).unwrap().allow_file_deletion);
        // An older file without the field loads as on.
        std::fs::write(&file, br#"{"performance":"low"}"#).unwrap();
        assert!(try_load_settings_from(&file).unwrap().allow_file_deletion);
    }

    #[test]
    fn strict_read_distinguishes_missing_unreadable_and_corrupt() {
        let dir = scratch("strict");
        let file = dir.join("settings.json");
        // Missing: defaults are fine.
        assert_eq!(
            try_load_settings_from(&file).unwrap(),
            AppSettings::default()
        );
        // Present and valid.
        let s = AppSettings {
            custom_excluded_folders: vec![PathBuf::from(r"D:\Archive")],
            ..AppSettings::default()
        };
        save_settings_to(&file, &s).unwrap();
        assert_eq!(try_load_settings_from(&file).unwrap(), s);
        // Exists but cannot be read (a folder where the file should be): never defaults.
        let blocked = dir.join("blocked");
        std::fs::create_dir_all(blocked.join("settings.json")).unwrap();
        assert!(matches!(
            try_load_settings_from(&blocked.join("settings.json")),
            Err(SettingsError::Unreadable(_))
        ));
        // The lenient reader (display, start-up) still gives defaults for it.
        assert_eq!(
            load_settings_from(&blocked.join("settings.json")),
            (AppSettings::default(), false)
        );
        // Corrupt: refused, set aside, and the next read is the defaults.
        std::fs::write(&file, b"{ not json").unwrap();
        assert!(matches!(
            try_load_settings_from(&file),
            Err(SettingsError::Corrupt)
        ));
        assert!(!file.exists());
        assert_eq!(
            try_load_settings_from(&file).unwrap(),
            AppSettings::default()
        );
    }

    #[test]
    fn partial_file_fills_defaults() {
        let dir = scratch("partial");
        let file = dir.join("settings.json");
        std::fs::write(&file, r#"{"performance":"high"}"#).unwrap();
        let (s, recovered) = load_settings_from(&file);
        assert!(!recovered);
        assert_eq!(s.performance, ScanPerformance::High);
        assert!(s.skip_system_folders && s.skip_app_folders && s.skip_recycle_bin);
    }

    #[test]
    fn marker_is_consumed_once_and_removed_on_end() {
        let dir = scratch("marker");
        assert!(!consume_scan_marker(&dir));
        write_scan_marker(&dir, &[PathBuf::from(r"D:\Work")]).unwrap();
        let text = std::fs::read_to_string(dir.join(SCAN_MARKER_NAME)).unwrap();
        assert!(
            text.contains("started_unix") && text.contains("Work"),
            "{text}"
        );
        assert!(!dir.join("scan_in_progress.tmp").exists());
        // A normal end removes it, so the next launch sees nothing.
        remove_scan_marker(&dir);
        assert!(!consume_scan_marker(&dir));
        // A crash leaves it: the next launch sees it once and deletes it.
        write_scan_marker(&dir, &[]).unwrap();
        assert!(consume_scan_marker(&dir));
        assert!(!dir.join(SCAN_MARKER_NAME).exists());
        assert!(!consume_scan_marker(&dir));
        remove_scan_marker(&dir); // removing a missing marker is harmless
    }
}
