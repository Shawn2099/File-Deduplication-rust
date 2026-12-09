//! Trial and offline licence activation (Phase 7).
//!
//! Flow: `create_activation_request` / `export_activation_request` (a `.screq` file for the
//! vendor) then `import_activation_response` with the signed answer (file or pasted text).

use crate::error::{
    ErrorCode, IpcError, IpcResult, MSG_INVALID_ORGANISATION, MSG_LICENCE_NOT_SAVED,
};
use crate::state::AppServices;
use domain::{ActivationRequest, LicenceError, LicenceInfo};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

/// Largest response file the app will read.
const MAX_RESPONSE_BYTES: u64 = 64 * 1024;

/// Longest licence key text accepted (a real key is 22 characters; room for pasted spaces).
const MAX_KEY_INPUT_CHARS: usize = 64;
/// Longest organisation name text accepted (the licensing crate allows 120 once trimmed).
const MAX_ORG_INPUT_CHARS: usize = 200;

/// Refuses an oversized licence key or organisation name before it reaches the licensing code.
pub fn check_licence_input(licence_key: &str, organisation: &str) -> IpcResult<()> {
    if licence_key.chars().count() > MAX_KEY_INPUT_CHARS {
        return Err(ErrorCode::InvalidLicenceKey.into());
    }
    if organisation.chars().count() > MAX_ORG_INPUT_CHARS {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            MSG_INVALID_ORGANISATION,
        ));
    }
    Ok(())
}

/// Maps a licence failure to the code the UI turns into the matching dialog.
pub fn licence_error(e: LicenceError) -> IpcError {
    match e {
        LicenceError::InvalidKey => ErrorCode::InvalidLicenceKey.into(),
        LicenceError::InvalidOrganisation => {
            IpcError::new(ErrorCode::InvalidInput, MSG_INVALID_ORGANISATION)
        }
        LicenceError::InvalidResponse => ErrorCode::InvalidActivationResponse.into(),
        LicenceError::WrongComputer => ErrorCode::WrongComputer.into(),
        LicenceError::Storage => IpcError::internal(MSG_LICENCE_NOT_SAVED),
    }
}

/// Licence status for the launch screens, Licence Management and the reports: status
/// (`trial`, `licensed`, `trial_exhausted`, `invalid`), organisation (licensed only), licence
/// ID, masked key, and the trial scan counts.
#[tauri::command(async)]
pub fn get_licence_info(services: State<'_, AppServices>) -> LicenceInfo {
    services.licensing.info()
}

/// Builds the offline activation request for a licence key and organisation name.
#[tauri::command(async)]
pub fn create_activation_request(
    services: State<'_, AppServices>,
    licence_key: String,
    organisation: String,
) -> IpcResult<ActivationRequest> {
    check_licence_input(&licence_key, &organisation)?;
    let result = services
        .licensing
        .create_request(&licence_key, &organisation)
        .map_err(licence_error);
    log_licence("activation request created", &result);
    result
}

/// The activation request as a text code (`SCR1-...`): the same bytes as the request file,
/// to paste into an email instead of sending the file.
#[tauri::command(async)]
pub fn create_activation_request_code(
    services: State<'_, AppServices>,
    licence_key: String,
    organisation: String,
) -> IpcResult<String> {
    check_licence_input(&licence_key, &organisation)?;
    let result = services
        .licensing
        .create_request(&licence_key, &organisation)
        .map_err(licence_error)
        .and_then(|r| licensing::request_code(&r).map_err(licence_error));
    log_licence("activation request code created", &result);
    result
}

/// Logs a licence step as `ok` or the IPC error code (never the key or organisation).
fn log_licence<T>(what: &str, result: &IpcResult<T>) {
    let code = match result {
        Ok(_) => "ok".to_string(),
        Err(e) => crate::events::snake(&e.code),
    };
    crate::events::licence_event(what, &code);
}

/// Saves the activation request as a `.screq` file; returns the saved path or `None` if the
/// user cancelled the Save dialog.
#[tauri::command]
pub async fn export_activation_request(
    app: AppHandle,
    licence_key: String,
    organisation: String,
) -> IpcResult<Option<String>> {
    check_licence_input(&licence_key, &organisation)?;
    let request = app
        .state::<AppServices>()
        .licensing
        .create_request(&licence_key, &organisation)
        .map_err(licence_error);
    log_licence("activation request created", &request);
    let request = request?;
    let Some(target) = app
        .dialog()
        .file()
        .set_title("Save activation request")
        .set_file_name("SoleCopy_Activation_Request.screq")
        .add_filter("SoleCopy activation request", &["screq"])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = target
        .into_path()
        .map_err(|_| IpcError::from(ErrorCode::ExportFailed))?;
    let json =
        serde_json::to_vec_pretty(&request).map_err(|_| IpcError::from(ErrorCode::ExportFailed))?;
    std::fs::write(&path, json).map_err(|e| {
        tracing::warn!("could not save the activation request: {e}");
        IpcError::from(ErrorCode::ExportFailed)
    })?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Applies the signed activation response. With `text` it is the pasted response; without,
/// the app asks for the response file (`None` back means the user cancelled).
#[tauri::command]
pub async fn import_activation_response(
    app: AppHandle,
    text: Option<String>,
) -> IpcResult<Option<LicenceInfo>> {
    let text = match text.filter(|t| !t.trim().is_empty()) {
        Some(t) => t,
        None => {
            let Some(picked) = app
                .dialog()
                .file()
                .set_title("Choose the activation response file")
                .add_filter("SoleCopy activation response", &["scresp", "json", "txt"])
                .blocking_pick_file()
            else {
                crate::events::licence_event("activation response import", "cancelled");
                return Ok(None);
            };
            let path = picked
                .into_path()
                .map_err(|_| IpcError::from(ErrorCode::InvalidActivationResponse))?;
            read_small_file(&path)?
        }
    };
    let services = app.state::<AppServices>();
    let result = apply_response_text(services.licensing.as_ref(), &text);
    log_licence("activation response import", &result);
    result.map(Some)
}

fn read_small_file(path: &std::path::Path) -> IpcResult<String> {
    let bad = || IpcError::from(ErrorCode::InvalidActivationResponse);
    let meta = std::fs::metadata(path).map_err(|_| bad())?;
    if !meta.is_file() || meta.len() > MAX_RESPONSE_BYTES {
        return Err(bad());
    }
    std::fs::read_to_string(path).map_err(|_| bad())
}

/// Parses a response (file contents or pasted text) and activates with it.
pub fn apply_response_text(
    licensing: &dyn domain::LicenseProvider,
    text: &str,
) -> IpcResult<LicenceInfo> {
    let response = licensing::parse_response(text).map_err(licence_error)?;
    licensing.activate(&response).map_err(licence_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{LicenceStatus, LicenseProvider};
    use licensing::store::TrialStore;
    use licensing::test_keys::test_signing_key;
    use licensing::{keys, OfflineLicenseManager};

    fn manager(tag: &str) -> (OfflineLicenseManager, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("cv-ipc-lic-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mgr = OfflineLicenseManager::new(
            test_signing_key().verifying_key(),
            Ok("AAAAAAAA-BBBBBBBB-CCCCCCCC-DDDDDDDD".into()),
            TrialStore::new(dir.clone(), licensing::memory_mirror(), 2),
            Box::new(|| 1_800_000_000),
        );
        (mgr, dir)
    }

    #[test]
    fn licence_input_limits() {
        assert!(check_licence_input(&"K".repeat(MAX_KEY_INPUT_CHARS), "Rao & Co").is_ok());
        assert!(check_licence_input("SC-X", &"o".repeat(MAX_ORG_INPUT_CHARS)).is_ok());
        assert_eq!(
            check_licence_input(&"K".repeat(MAX_KEY_INPUT_CHARS + 1), "Rao")
                .unwrap_err()
                .code,
            ErrorCode::InvalidLicenceKey
        );
        assert_eq!(
            check_licence_input("SC-X", &"o".repeat(MAX_ORG_INPUT_CHARS + 1))
                .unwrap_err()
                .code,
            ErrorCode::InvalidInput
        );
    }

    /// A key with the right shape but a wrong check character is refused before any request is
    /// built (so `export_activation_request` never writes a file for it).
    #[test]
    fn request_refuses_a_key_with_a_bad_check_character() {
        let (mgr, dir) = manager("badkey");
        let good = keys::make_key([7; 15]);
        assert!(mgr.create_request(&good, "Rao & Co").is_ok());
        let mut bad = good.clone();
        let last = bad.pop().unwrap();
        bad.push(if last == '0' { '1' } else { '0' });
        for key in [
            bad.as_str(),
            "SC-AAAA-BBBB-CCCC-DDDE",
            "SC-1234",
            "not a key",
        ] {
            let err = mgr.create_request(key, "Rao & Co").unwrap_err();
            assert_eq!(
                licence_error(err).code,
                ErrorCode::InvalidLicenceKey,
                "{key}"
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The activation code from the issuer imports like the file, whatever the line wrapping.
    #[test]
    fn an_activation_code_activates_like_the_file() {
        let (mgr, dir) = manager("code");
        let key = keys::make_key([7; 15]);
        let req_code =
            licensing::request_code(&mgr.create_request(&key, "Rao & Co").unwrap()).unwrap();
        assert!(req_code.starts_with("SCR1-"));
        let req = licensing::parse_request(&req_code).unwrap();
        assert_eq!(req.licence_key, key);
        let resp = licensing::sign_activation_response(
            &test_signing_key(),
            &req.machine_id,
            &req.licence_key,
            &req.organisation_name,
            "2026-12-02T12:00:00Z",
        );
        let code = licensing::response_code(&resp).unwrap();
        let wrapped = code
            .replace(
                '-', "
",
            )
            .to_lowercase();
        let info = apply_response_text(&mgr, &wrapped).unwrap();
        assert_eq!(info.status, LicenceStatus::Licensed);
        // A cut-off code is refused with the usual code.
        let (mgr2, dir2) = manager("code2");
        let err = apply_response_text(&mgr2, &code[..code.len() - 30]).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidActivationResponse);
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(dir2);
    }

    #[test]
    fn errors_map_to_stable_codes() {
        let code = |e| licence_error(e).code;
        assert_eq!(code(LicenceError::InvalidKey), ErrorCode::InvalidLicenceKey);
        assert_eq!(
            code(LicenceError::InvalidResponse),
            ErrorCode::InvalidActivationResponse
        );
        assert_eq!(code(LicenceError::WrongComputer), ErrorCode::WrongComputer);
        assert_eq!(
            code(LicenceError::InvalidOrganisation),
            ErrorCode::InvalidInput
        );
        assert_eq!(code(LicenceError::Storage), ErrorCode::Internal);
    }

    /// The vendor side (`keygen-cli sign-request`) signs a request written by the app and the
    /// app imports the pasted text.
    #[test]
    fn issue_with_the_test_key_then_import_pasted_text() {
        let (mgr, dir) = manager("paste");
        let key = keys::make_key([7; 15]);
        let req = mgr.create_request(&key, "Rao & Co").unwrap();
        let resp = licensing::sign_activation_response(
            &test_signing_key(),
            &req.machine_id,
            &req.licence_key,
            &req.organisation_name,
            "2026-12-06T09:00:00Z",
        );
        let text = serde_json::to_string_pretty(&resp).unwrap();
        let info = apply_response_text(&mgr, &text).unwrap();
        assert_eq!(info.status, LicenceStatus::Licensed);
        assert_eq!(info.organisation.as_deref(), Some("Rao & Co"));
        // Garbage text and oversized text are "invalid response".
        for bad in ["", "hello", "{}", &"x".repeat(100_000)] {
            assert_eq!(
                apply_response_text(&mgr, bad).unwrap_err().code,
                ErrorCode::InvalidActivationResponse
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn response_files_over_the_limit_are_refused() {
        let dir = std::env::temp_dir().join(format!("cv-ipc-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big.scresp");
        std::fs::write(&big, vec![b'x'; 70_000]).unwrap();
        assert!(read_small_file(&big).is_err());
        let ok = dir.join("ok.scresp");
        std::fs::write(&ok, b"{}").unwrap();
        assert_eq!(read_small_file(&ok).unwrap(), "{}");
        assert!(read_small_file(&dir).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
