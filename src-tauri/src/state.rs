//! Shared application state: the injected services, the single scan slot and the files in
//! the app data folder.

use crate::error::{IpcError, MSG_INTERNAL};
use domain::{
    AppSettings, DuplicateScanner, LicenseProvider, ReportExporter, ScanResult, ScanStage,
};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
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

/// Saved settings; a missing or corrupt file gives the defaults.
pub fn load_settings(app: &AppHandle) -> AppSettings {
    settings_file(app)
        .ok()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn last_scan_file(app: &AppHandle) -> Result<PathBuf, IpcError> {
    Ok(data_dir(app)?.join("last_scan.json"))
}

pub fn load_saved(app: &AppHandle) -> Option<ScanResult> {
    let file = last_scan_file(app).ok()?;
    let text = std::fs::read_to_string(file).ok()?;
    serde_json::from_str(&text).ok()
}
