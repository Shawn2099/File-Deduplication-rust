//! Application-level commands: app state, version, exit.

use crate::error::{IpcError, IpcResult};
use domain::AppState;
use tauri::AppHandle;

/// Launch state for the UI: licence, previous scan, running scan, launch screen.
/// Real implementation: WP1.B (scan lifecycle) with Phase 7 (licence).
#[tauri::command]
pub fn get_app_state() -> IpcResult<AppState> {
    Err(IpcError::not_implemented())
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
pub fn exit_app(app: AppHandle) {
    app.exit(0);
}
