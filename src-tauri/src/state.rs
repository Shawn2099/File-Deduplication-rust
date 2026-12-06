//! Shared application state: the injected services, the single scan slot and the files in
//! the app data folder.

use crate::error::{IpcError, MSG_INTERNAL, MSG_SAVE_SETTINGS_FAILED};
use domain::{
    AppSettings, DuplicateScanner, LicenseProvider, ReportExporter, ScanResult, ScanStage,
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
    pub elapsed_ms: u64,
    pub error: Option<String>,
    pub has_duplicates: bool,
}

#[derive(Default)]
pub struct ScanSlot {
    pub status: ScanStatus,
    pub started: Option<Instant>,
    pub cancel: Option<Arc<AtomicBool>>,
    pub result: Option<ScanResult>,
    /// Bumped for every scan so a stale worker can never overwrite a newer scan's state.
    pub generation: u64,
}

#[derive(Default)]
pub struct Shared(Mutex<ScanSlot>);

impl Shared {
    /// Locks the scan slot; a poisoned lock (a panicked worker) is still usable.
    pub fn lock(&self) -> MutexGuard<'_, ScanSlot> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The app data folder, created if needed.
pub fn data_dir(app: &AppHandle) -> Result<PathBuf, IpcError> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| IpcError::internal(e.to_string()))?;
    std::fs::create_dir_all(&dir).map_err(|_| IpcError::internal(MSG_INTERNAL))?;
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
        Ok(file) => {
            let (settings, recovered) = load_settings_from(&file);
            if recovered {
                SETTINGS_RECOVERED.store(true, Ordering::SeqCst);
            }
            settings
        }
        Err(_) => AppSettings::default(),
    }
}

/// Reads the settings file. Missing or unreadable gives the defaults. If the file exists but
/// is not valid settings JSON it is renamed to `<name>.corrupt-<unix seconds>` (so nothing is
/// lost), the defaults are returned and the flag is `true`.
pub fn load_settings_from(file: &Path) -> (AppSettings, bool) {
    let text = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(_) => return (AppSettings::default(), false),
    };
    match serde_json::from_slice::<AppSettings>(&text) {
        Ok(settings) => (settings, false),
        Err(_) => {
            set_aside_corrupt(file);
            (AppSettings::default(), true)
        }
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

pub fn last_scan_file(app: &AppHandle) -> Result<PathBuf, IpcError> {
    Ok(data_dir(app)?.join("last_scan.json"))
}

pub fn load_saved(app: &AppHandle) -> Option<ScanResult> {
    let file = last_scan_file(app).ok()?;
    let text = std::fs::read_to_string(file).ok()?;
    serde_json::from_str(&text).ok()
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
    fn partial_file_fills_defaults() {
        let dir = scratch("partial");
        let file = dir.join("settings.json");
        std::fs::write(&file, r#"{"performance":"high"}"#).unwrap();
        let (s, recovered) = load_settings_from(&file);
        assert!(!recovered);
        assert_eq!(s.performance, ScanPerformance::High);
        assert!(s.built_in_protections_enabled);
    }
}
