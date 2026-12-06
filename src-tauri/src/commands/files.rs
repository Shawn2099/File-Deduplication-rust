//! Opening and revealing files in Explorer through the Shell APIs (WP1.D, plan section 4.6).
//!
//! The UI never sends a path. JS call shapes (Tauri converts camelCase to snake_case):
//! `invoke('reveal_file', { fileId: 42 })` and
//! `invoke('open_file', { fileId: 42, confirmed: true })` (`confirmed` is optional).
//! Errors reject with `{ code, message }`: `missing`, `blocked`, `needs_confirmation`
//! (re-send with `confirmed: true` after the user agrees) or `internal`.

use crate::error::{ErrorCode, IpcError, IpcResult};
use platform::shell::{self, ShellError};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

const MSG_FILE_MISSING: &str = "This file may have been moved or deleted since the scan.";

fn missing() -> IpcError {
    IpcError::new(ErrorCode::Missing, MSG_FILE_MISSING)
}

fn map_shell_error(e: ShellError) -> IpcError {
    match e {
        ShellError::NotFound => missing(),
        other => IpcError::internal(other.to_string()),
    }
}

/// Decides whether a file may be opened. Pure so it can be tested without the Shell.
fn check_open_policy(path: &Path, confirmed: bool) -> IpcResult<()> {
    if shell::is_blocked(path) {
        return Err(ErrorCode::Blocked.into());
    }
    if shell::needs_confirmation(path) && !confirmed {
        let kind = shell::file_type(path)
            .map(|e| format!(".{e} files"))
            .unwrap_or_else(|| "This type of file".into());
        return Err(IpcError::new(
            ErrorCode::NeedsConfirmation,
            format!("{kind} can run programs on your computer. Open it only if you trust it."),
        ));
    }
    Ok(())
}

async fn resolve(app: &AppHandle, file_id: u64) -> IpcResult<PathBuf> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || crate::store::file_path(&app, file_id))
        .await
        .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
}

#[tauri::command]
pub async fn reveal_file(app: AppHandle, file_id: u64) -> IpcResult<()> {
    let path = resolve(&app, file_id).await?;
    tauri::async_runtime::spawn_blocking(move || shell::reveal(&path))
        .await
        .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
        .map_err(map_shell_error)
}

#[tauri::command]
pub async fn open_file(app: AppHandle, file_id: u64, confirmed: Option<bool>) -> IpcResult<()> {
    let path = resolve(&app, file_id).await?;
    check_open_policy(&path, confirmed.unwrap_or(false))?;
    tauri::async_runtime::spawn_blocking(move || {
        if path.symlink_metadata().is_err() {
            return Err(ShellError::NotFound);
        }
        shell::open(&path)
    })
    .await
    .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
    .map_err(map_shell_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(r: IpcResult<()>) -> Option<ErrorCode> {
        r.err().map(|e| e.code)
    }

    #[test]
    fn ordinary_files_open_without_confirmation() {
        assert!(check_open_policy(Path::new(r"C:\a\report.pdf"), false).is_ok());
    }

    #[test]
    fn risky_files_need_confirmation_and_name_the_type() {
        let e = check_open_policy(Path::new(r"C:\a\setup.EXE"), false).unwrap_err();
        assert_eq!(e.code, ErrorCode::NeedsConfirmation);
        assert!(e.message.contains(".exe"), "{}", e.message);
        assert!(!e.message.contains('\\'));
        assert!(check_open_policy(Path::new(r"C:\a\report.pdf.exe"), true).is_ok());
    }

    #[test]
    fn trailing_dot_or_space_is_blocked_even_when_confirmed() {
        for f in [r"C:\a\x.exe.", r"C:\a\x.exe ", r"C:\a\x.txt."] {
            assert_eq!(
                code(check_open_policy(Path::new(f), true)),
                Some(ErrorCode::Blocked)
            );
        }
    }

    #[test]
    fn missing_error_has_the_scan_message() {
        let e = map_shell_error(ShellError::NotFound);
        assert_eq!(
            (e.code, e.message.as_str()),
            (ErrorCode::Missing, MSG_FILE_MISSING)
        );
        assert_eq!(
            map_shell_error(ShellError::NoAssociation).message,
            "No program is set to open this type of file."
        );
    }
}
