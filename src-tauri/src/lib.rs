//! Thin Tauri v2 adapter wiring IPC commands to decoupled `domain` trait implementations.

use domain::{DriveInfo, DuplicateScanner, LicenseProvider, LicenseState, ReportExporter};
use std::sync::Arc;
use tauri::State;

pub struct AppServices {
    pub scanner: Arc<dyn DuplicateScanner>,
    pub licensing: Arc<dyn LicenseProvider>,
    pub reporting: Arc<dyn ReportExporter>,
}

#[tauri::command]
fn get_license_status(services: State<'_, AppServices>) -> Result<LicenseState, String> {
    services.licensing.status().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_drives(services: State<'_, AppServices>) -> Result<Vec<DriveInfo>, String> {
    services.scanner.list_drives().map_err(|e| e.to_string())
}

pub fn run_with_services(services: AppServices) {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(services)
        .invoke_handler(tauri::generate_handler![get_license_status, list_drives])
        .run(tauri::generate_context!())
        .expect("error while running ClearVault CA");
}
