//! IPC error type. Every command that can fail rejects with `{ "code": "...", "message": "..." }`.
//!
//! `code` is stable snake_case and may be matched by the UI; `message` is the friendly text
//! shown to the user (no paths, no technical detail).

use serde::Serialize;

/// Stable error codes. Add new codes at the end of a group; never rename an existing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Internal,
    NotImplemented,
    InvalidInput,
    ScanRunning,
    PreviousScanStopping,
    NoLocations,
    DriveDisconnected,
    FolderNotAccessible,
    Missing,
    NeedsConfirmation,
    Blocked,
    ExportFailed,
    TrialExhausted,
    LicenceInvalid,
    AccessDenied,
    InvalidLicenceKey,
    InvalidActivationResponse,
    WrongComputer,
    DeletionDisabled,
    KeepOneCopy,
    Busy,
    RecordUnavailable,
    TooManyFiles,
    ReportsFolderUnavailable,
    DeletionLogUnsaved,
}

pub const MSG_INTERNAL: &str = "Something went wrong. Please try again.";
pub const MSG_NOT_IMPLEMENTED: &str = "This feature is not available yet.";
pub const MSG_INVALID_INPUT: &str = "The request was not valid. Please check it and try again.";
pub const MSG_SCAN_RUNNING: &str = "A scan is already running.";
pub const MSG_PREVIOUS_SCAN_STOPPING: &str =
    "The previous scan is still stopping. Please try again in a moment.";
pub const MSG_NO_LOCATIONS: &str = "Select at least one drive or folder.";
pub const MSG_DRIVE_DISCONNECTED: &str =
    "A selected drive was disconnected. Reconnect it and try again.";
pub const MSG_FOLDER_NOT_ACCESSIBLE: &str =
    "A selected folder cannot be opened. Check that it exists and that you have access.";
pub const MSG_MISSING: &str = "This file no longer exists at this location.";
pub const MSG_NEEDS_CONFIRMATION: &str = "Please confirm that you want to open this file.";
pub const MSG_BLOCKED: &str =
    "For safety, ClearVault does not open program files. Use Open Containing Folder instead.";
pub const MSG_EXPORT_FAILED: &str =
    "Could not save the report. Close the file if it is open in another program and try again.";
pub const MSG_TRIAL_EXHAUSTED: &str =
    "Your free trial has ended. Activate ClearVault CA to continue.";
pub const MSG_LICENCE_INVALID: &str = "This licence could not be verified.";
pub const MSG_INVALID_LICENCE_KEY: &str =
    "The licence key you entered could not be verified. Please check the key and try again.";
pub const MSG_INVALID_ACTIVATION_RESPONSE: &str =
    "The activation response could not be verified. Please check the response supplied by the ClearVault team.";
pub const MSG_WRONG_COMPUTER: &str =
    "This activation response was issued for a different computer. Please contact the ClearVault team.";
pub const MSG_DELETION_DISABLED: &str =
    "Deleting files is turned off. Turn it on in Settings to delete files.";
pub const MSG_KEEP_ONE_COPY: &str =
    "At least one copy of every file must stay. Untick at least one copy in each group.";
pub const MSG_BUSY: &str = "A scan or a delete is already running. Please wait for it to finish.";
pub const MSG_RECORD_UNAVAILABLE: &str =
    "The deletion record could not be created, so nothing was deleted.";
pub const MSG_TOO_MANY_FILES: &str = "At most 100,000 files per delete. Untick some files.";
pub const MSG_REPORTS_FOLDER_UNAVAILABLE: &str =
    "The reports folder could not be used. Choose another folder and try again.";
pub const MSG_DELETION_LOG_UNSAVED: &str =
    "The deletion log for your previous scan could not be saved. Choose another folder to save it, or start the new scan without saving it.";
pub const MSG_INVALID_ORGANISATION: &str =
    "Please enter your organisation name (up to 120 characters, without the | character).";
pub const MSG_LICENCE_NOT_SAVED: &str =
    "The licence could not be saved on this computer. Please try again.";

pub const MSG_ACCESS_DENIED: &str = "ClearVault CA does not have permission to open this file.";

pub const MSG_SCAN_FAILED: &str =
    "The scan could not be completed. Please check the selected locations and try again.";
pub const MSG_SCAN_CRASHED: &str = "The scan stopped unexpectedly. Please try again.";
pub const MSG_NO_SCAN_RESULTS: &str = "There are no scan results to export.";
pub const MSG_LIST_DRIVES_FAILED: &str = "Could not list the drives on this computer.";
/// Shown when protected locations or the saved settings cannot be confirmed; no scan starts.
pub const MSG_PROTECTIONS_UNCONFIRMED: &str =
    "ClearVault CA could not confirm which folders are protected, so the scan did not start.";
pub const MSG_SAVE_SETTINGS_FAILED: &str = "Could not save your settings. Please try again.";
pub const MSG_OPEN_LOGS_FAILED: &str = "Could not open the logs folder.";
pub const MSG_EXPORT_LOGS_FAILED: &str = "Could not save the logs. Please choose another folder.";
pub const MSG_OPEN_EXPLORER_FAILED: &str = "Could not open File Explorer.";
pub const MSG_OPEN_FILE_FAILED: &str = "Could not open this file.";

impl ErrorCode {
    /// The friendly default message for this code.
    pub fn default_message(self) -> &'static str {
        match self {
            Self::Internal => MSG_INTERNAL,
            Self::NotImplemented => MSG_NOT_IMPLEMENTED,
            Self::InvalidInput => MSG_INVALID_INPUT,
            Self::ScanRunning => MSG_SCAN_RUNNING,
            Self::PreviousScanStopping => MSG_PREVIOUS_SCAN_STOPPING,
            Self::NoLocations => MSG_NO_LOCATIONS,
            Self::DriveDisconnected => MSG_DRIVE_DISCONNECTED,
            Self::FolderNotAccessible => MSG_FOLDER_NOT_ACCESSIBLE,
            Self::Missing => MSG_MISSING,
            Self::NeedsConfirmation => MSG_NEEDS_CONFIRMATION,
            Self::Blocked => MSG_BLOCKED,
            Self::ExportFailed => MSG_EXPORT_FAILED,
            Self::TrialExhausted => MSG_TRIAL_EXHAUSTED,
            Self::LicenceInvalid => MSG_LICENCE_INVALID,
            Self::AccessDenied => MSG_ACCESS_DENIED,
            Self::InvalidLicenceKey => MSG_INVALID_LICENCE_KEY,
            Self::InvalidActivationResponse => MSG_INVALID_ACTIVATION_RESPONSE,
            Self::WrongComputer => MSG_WRONG_COMPUTER,
            Self::DeletionDisabled => MSG_DELETION_DISABLED,
            Self::KeepOneCopy => MSG_KEEP_ONE_COPY,
            Self::Busy => MSG_BUSY,
            Self::RecordUnavailable => MSG_RECORD_UNAVAILABLE,
            Self::TooManyFiles => MSG_TOO_MANY_FILES,
            Self::ReportsFolderUnavailable => MSG_REPORTS_FOLDER_UNAVAILABLE,
            Self::DeletionLogUnsaved => MSG_DELETION_LOG_UNSAVED,
        }
    }
}

/// The error every IPC command rejects with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IpcError {
    pub code: ErrorCode,
    pub message: String,
}

pub type IpcResult<T> = Result<T, IpcError>;

impl IpcError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// An error carrying the code's default friendly message.
    pub fn from_code(code: ErrorCode) -> Self {
        Self::new(code, code.default_message())
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }

    /// Placeholder for a command whose work package has not landed yet.
    pub fn not_implemented() -> Self {
        Self::from_code(ErrorCode::NotImplemented)
    }
}

impl From<ErrorCode> for IpcError {
    fn from(code: ErrorCode) -> Self {
        Self::from_code(code)
    }
}

impl std::fmt::Display for IpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for IpcError {}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [(ErrorCode, &str); 25] = [
        (ErrorCode::Internal, "internal"),
        (ErrorCode::NotImplemented, "not_implemented"),
        (ErrorCode::InvalidInput, "invalid_input"),
        (ErrorCode::ScanRunning, "scan_running"),
        (ErrorCode::PreviousScanStopping, "previous_scan_stopping"),
        (ErrorCode::NoLocations, "no_locations"),
        (ErrorCode::DriveDisconnected, "drive_disconnected"),
        (ErrorCode::FolderNotAccessible, "folder_not_accessible"),
        (ErrorCode::Missing, "missing"),
        (ErrorCode::NeedsConfirmation, "needs_confirmation"),
        (ErrorCode::Blocked, "blocked"),
        (ErrorCode::ExportFailed, "export_failed"),
        (ErrorCode::TrialExhausted, "trial_exhausted"),
        (ErrorCode::LicenceInvalid, "licence_invalid"),
        (ErrorCode::AccessDenied, "access_denied"),
        (ErrorCode::InvalidLicenceKey, "invalid_licence_key"),
        (
            ErrorCode::InvalidActivationResponse,
            "invalid_activation_response",
        ),
        (ErrorCode::WrongComputer, "wrong_computer"),
        (ErrorCode::DeletionDisabled, "deletion_disabled"),
        (ErrorCode::KeepOneCopy, "keep_one_copy"),
        (ErrorCode::Busy, "busy"),
        (ErrorCode::RecordUnavailable, "record_unavailable"),
        (ErrorCode::TooManyFiles, "too_many_files"),
        (
            ErrorCode::ReportsFolderUnavailable,
            "reports_folder_unavailable",
        ),
        (ErrorCode::DeletionLogUnsaved, "deletion_log_unsaved"),
    ];

    #[test]
    fn codes_are_stable_snake_case() {
        for (code, name) in ALL {
            assert_eq!(serde_json::to_string(&code).unwrap(), format!("\"{name}\""));
        }
    }

    #[test]
    fn serialises_as_code_and_message_object() {
        let e = IpcError::from_code(ErrorCode::Missing);
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            serde_json::json!({"code": "missing", "message": "This file no longer exists at this location."})
        );
    }

    #[test]
    fn every_code_has_a_friendly_message() {
        for (code, _) in ALL {
            let m = code.default_message();
            assert!(!m.is_empty());
            assert!(!m.contains('\\') && !m.contains("Error"), "{m}");
        }
    }

    #[test]
    fn not_implemented_helper() {
        let e = IpcError::not_implemented();
        assert_eq!(e.code, ErrorCode::NotImplemented);
        assert_eq!(e.to_string(), MSG_NOT_IMPLEMENTED);
    }
}
