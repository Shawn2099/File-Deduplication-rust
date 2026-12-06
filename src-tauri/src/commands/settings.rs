//! Settings and location checks.
//! WP1.C adds validation and an atomic `settings.json` write; WP2.A the protected-location data.

use crate::error::{IpcError, IpcResult, MSG_SAVE_SETTINGS_FAILED};
use crate::state::{load_settings, settings_file};
use domain::{AppSettings, DefaultExclusion, LocationCheck};
use tauri::AppHandle;

#[tauri::command]
pub fn get_settings(app: AppHandle) -> AppSettings {
    load_settings(&app)
}

#[tauri::command]
pub fn save_settings(app: AppHandle, settings: AppSettings) -> IpcResult<()> {
    let err = || IpcError::internal(MSG_SAVE_SETTINGS_FAILED);
    let file = settings_file(&app).map_err(|_| err())?;
    let json = serde_json::to_string_pretty(&settings).map_err(|_| err())?;
    std::fs::write(file, json).map_err(|_| err())
}

/// Checks each path: ok, missing, unreadable, protected or cloud. WP1.C (ok, missing,
/// unreadable) and WP2.A (protected, cloud).
#[tauri::command]
pub fn check_locations(paths: Vec<String>) -> IpcResult<Vec<LocationCheck>> {
    let _ = paths;
    Err(IpcError::not_implemented())
}

/// The folders ClearVault skips by default, with the reason. WP2.A.
#[tauri::command]
pub fn get_default_exclusions() -> IpcResult<Vec<DefaultExclusion>> {
    Err(IpcError::not_implemented())
}
