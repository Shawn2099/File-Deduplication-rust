//! Diagnostic logs: open the logs folder and export a log ZIP (WP6.A).

use crate::error::{IpcError, IpcResult, MSG_OPEN_LOGS_FAILED};
use crate::state::data_dir;
use tauri::AppHandle;

#[tauri::command]
pub fn open_logs_folder(app: AppHandle) -> IpcResult<()> {
    let err = || IpcError::internal(MSG_OPEN_LOGS_FAILED);
    let dir = data_dir(&app).map_err(|_| err())?.join("logs");
    std::fs::create_dir_all(&dir).map_err(|_| err())?;
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|_| err())
}

/// Asks where to save, then writes the log ZIP (paths redacted); returns the saved path or
/// `None` if the user cancelled.
#[tauri::command]
pub async fn export_diagnostic_logs() -> IpcResult<Option<String>> {
    Err(IpcError::not_implemented())
}
