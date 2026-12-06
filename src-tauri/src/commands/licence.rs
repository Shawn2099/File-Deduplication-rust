//! Trial and offline licence activation. Real implementation: Phase 7 (WP7.A).

use crate::error::{ErrorCode, IpcError, IpcResult};
use crate::state::AppServices;
use domain::{ActivationRequest, LicenseState};
use tauri::State;

#[tauri::command]
pub fn get_license_status(services: State<'_, AppServices>) -> IpcResult<LicenseState> {
    services.licensing.status().map_err(|e| {
        eprintln!("licence status failed: {e}");
        IpcError::from_code(ErrorCode::Internal)
    })
}

/// Licence details for the Licence Management page (organisation, masked key, licence ID).
#[tauri::command]
pub fn get_licence_info() -> IpcResult<LicenseState> {
    Err(IpcError::not_implemented())
}

/// Builds the offline activation request for a licence key and organisation name.
#[tauri::command]
pub fn create_activation_request(
    licence_key: String,
    organisation: String,
) -> IpcResult<ActivationRequest> {
    let _ = (licence_key, organisation);
    Err(IpcError::not_implemented())
}

/// Saves the activation request as a `.cvreq` file; returns the saved path or `None` if the
/// user cancelled the Save dialog.
#[tauri::command]
pub async fn export_activation_request() -> IpcResult<Option<String>> {
    Err(IpcError::not_implemented())
}

/// Applies the signed activation response, given as pasted text or a file path.
#[tauri::command]
pub fn import_activation_response(
    text: Option<String>,
    path: Option<String>,
) -> IpcResult<LicenseState> {
    let _ = (text, path);
    Err(IpcError::not_implemented())
}
