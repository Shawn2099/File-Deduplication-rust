//! Create Report: the short `Summary report.pdf` in the scan folder, and the scan-folder
//! commands the Settings and Results pages use.
//!
//! JS call shape: `invoke('create_summary_report', { source: 'current' })` returns
//! `{ path, folder, message }` (`message` is the B2 info line when the folder was created
//! again). There is no Save dialog: the PDF goes into the scan folder and the folder opens
//! with the PDF selected. Current and previous results read the same stored snapshot.

use crate::error::{ErrorCode, IpcError, IpcResult, MSG_EXPORT_FAILED, MSG_NO_SCAN_RESULTS};
use crate::reports::{self, ReportLock, ReportProblem, ReportState, SummaryError};
use domain::ResultSource;
use platform::shell;
use serde::Serialize;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

const MSG_READ_ONLY: &str =
    "The scan's report folder is read-only. Choose another reports folder in Settings and try again.";
const MSG_LOCKED: &str =
    "A file in the report folder is open in another program. Close it and try again.";
const MSG_FONTS: &str = "The fonts needed for the PDF were not found on this computer.";
const MSG_STILL_SAVING: &str = "Scan result.xlsx is still being saved. Try again in a moment.";

fn failed(message: &str) -> IpcError {
    IpcError::new(ErrorCode::ExportFailed, message)
}

/// Friendly text for what `reporting` reported.
fn friendly(error: &str) -> &'static str {
    if error == reporting::ERR_READ_ONLY {
        MSG_READ_ONLY
    } else if error == reporting::ERR_LOCKED {
        MSG_LOCKED
    } else if error == reporting::ERR_FONTS {
        MSG_FONTS
    } else {
        MSG_EXPORT_FAILED
    }
}

/// What `create_summary_report` returns.
#[derive(Serialize)]
pub struct SummaryView {
    pub path: String,
    pub folder: String,
    pub message: Option<String>,
}

/// Maps a refusal to the error the UI shows.
fn summary_error(e: &SummaryError) -> IpcError {
    match e {
        SummaryError::Problem(ReportProblem::NoScan) => IpcError::internal(MSG_NO_SCAN_RESULTS),
        SummaryError::Problem(p) => problem_error(p),
        SummaryError::LogLocked => failed(crate::deletion_log::MSG_LOCKED),
        SummaryError::Write(text) => failed(friendly(text)),
    }
}

/// Makes `Summary report.pdf` in the scan folder and opens the folder. Refuses with `busy`
/// while a scan or a delete runs or while `Scan result.xlsx` is still being written; with
/// `reports_folder_unavailable` (B3) when the folder cannot be reached, so the UI can offer
/// "Choose folder" (`save_scan_report_to`) and then try again.
#[tauri::command]
pub async fn create_summary_report(app: AppHandle, source: ResultSource) -> IpcResult<SummaryView> {
    let _ = source;
    let started = std::time::Instant::now();
    if scan_or_delete_running(&app) {
        return Err(ErrorCode::Busy.into());
    }
    let worker = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let lock = worker.state::<ReportLock>();
        let Some(guard) = lock.try_lock() else {
            return Err(IpcError::new(ErrorCode::Busy, MSG_STILL_SAVING));
        };
        // A scan or delete may have started while this waited for the lock.
        if scan_or_delete_running(&worker) {
            return Err(ErrorCode::Busy.into());
        }
        reports::with_app_ctx(&worker, |ctx| reports::create_summary_report(ctx, &guard)).map_err(
            |e| {
                if let SummaryError::Write(_) = &e {
                    tracing::error!("summary report failed");
                }
                summary_error(&e)
            },
        )
    })
    .await
    .map_err(|_| IpcError::from_code(ErrorCode::Internal))?;
    let ms = started.elapsed().as_millis() as u64;
    match &result {
        Ok(out) => tracing::info!(
            "{}",
            crate::events::format_report_created(Some(out.groups), ms, None)
        ),
        Err(e) => tracing::info!(
            "{}",
            crate::events::format_report_created(None, ms, Some(&crate::events::snake(&e.code)))
        ),
    }
    let out = result?;
    // Opens the folder with the PDF selected. The report is made either way.
    let pdf = out.path.clone();
    let revealed = tauri::async_runtime::spawn_blocking(move || shell::reveal(&pdf)).await;
    if !matches!(revealed, Ok(Ok(()))) {
        tracing::warn!("could not open the report folder");
    }
    Ok(SummaryView {
        path: out.path.to_string_lossy().into_owned(),
        folder: out.folder.to_string_lossy().into_owned(),
        message: out.message,
    })
}

// ---------------------------------------------------------------------------
// The scan folder (reports plan chunk 3)
// ---------------------------------------------------------------------------

/// The scan folder a command used, and whether it had to be created again (B2).
#[derive(Serialize)]
pub struct FolderView {
    pub folder: String,
    pub recreated: bool,
}

/// True while a scan or a delete runs: nothing may write into the scan folder then.
fn scan_or_delete_running(app: &AppHandle) -> bool {
    let s = app.state::<crate::state::Shared>();
    let s = s.lock();
    s.status.state == "running" || s.delete_running
}

/// Only a folder that cannot be reached gets the "Choose folder" error code (#7); anything
/// else is a plain failure the UI shows as the failure card.
fn problem_error(p: &ReportProblem) -> IpcError {
    match p {
        ReportProblem::Unavailable { .. } => {
            IpcError::new(ErrorCode::ReportsFolderUnavailable, p.to_string())
        }
        ReportProblem::Failed(text) => failed(text),
        ReportProblem::NoScan => IpcError::internal(MSG_NO_SCAN_RESULTS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn report_error_failed_is_export_failed_with_its_text() {
        let e = problem_error(&ReportProblem::Failed(
            "The scan results could not be read.".into(),
        ));
        assert!(matches!(e.code, ErrorCode::ExportFailed));
        assert_eq!(e.message, "The scan results could not be read.");
    }

    #[test]
    fn report_error_unavailable_keeps_its_code() {
        let e = problem_error(&ReportProblem::Unavailable {
            path: PathBuf::from(r"D:\Reports"),
            reason: "not found".into(),
        });
        assert!(matches!(e.code, ErrorCode::ReportsFolderUnavailable));
    }

    #[test]
    fn report_error_no_scan_is_internal() {
        let e = problem_error(&ReportProblem::NoScan);
        assert_eq!(e.message, MSG_NO_SCAN_RESULTS);
        assert!(matches!(e.code, ErrorCode::Internal));
    }
}

/// Where the scan's reports are: the folder, whether `Scan result.xlsx` is in it, and so on.
/// Reads only; creates nothing.
#[tauri::command]
pub async fn get_report_state(app: AppHandle) -> IpcResult<ReportState> {
    tauri::async_runtime::spawn_blocking(move || {
        reports::with_app_ctx(&app, reports::report_state).map_err(|e| problem_error(&e))
    })
    .await
    .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
}

/// Opens the scan folder (`scan` true and the folder exists) or otherwise the reports parent
/// folder, which is created if it is missing.
#[tauri::command]
pub async fn open_reports_folder(app: AppHandle, scan: bool) -> IpcResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let fail = || IpcError::internal("Could not open the reports folder.");
        let settings = crate::state::load_settings(&app);
        let store = app.state::<crate::store::StoreHandle>();
        let scan_dir = if scan {
            store
                .lock()
                .scan_facts()
                .ok()
                .flatten()
                .and_then(|f| f.report_dir)
                .filter(|d| d.is_dir())
        } else {
            None
        };
        let dir = match scan_dir {
            Some(d) => d,
            None => {
                let parent = reports::report_parent(&settings);
                std::fs::create_dir_all(&parent).map_err(|_| fail())?;
                parent
            }
        };
        shell::open(&dir).map_err(|_| fail())
    })
    .await
    .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
}

/// The answer of `sync_deletion_log`.
#[derive(Serialize)]
pub struct LogSyncView {
    /// `nothing`, `synced`, `locked`, `unavailable` or `busy` (a delete is running).
    pub status: &'static str,
    pub message: Option<String>,
    pub folder: Option<String>,
}

/// Makes sure `Deletion log.csv` is complete (the Results page asks when it gets focus, and
/// Create Report asks before it writes). Does nothing while a delete runs: that run holds the
/// file open and brings it up to date itself.
#[tauri::command]
pub async fn sync_deletion_log(app: AppHandle) -> IpcResult<LogSyncView> {
    use crate::deletion_log::{self, LogStatus};
    if scan_or_delete_running(&app) {
        return Ok(LogSyncView {
            status: "busy",
            message: None,
            folder: None,
        });
    }
    tauri::async_runtime::spawn_blocking(move || {
        let lock = app.state::<ReportLock>();
        let guard = lock.lock();
        if scan_or_delete_running(&app) {
            return Ok(LogSyncView {
                status: "busy",
                message: None,
                folder: None,
            });
        }
        let status =
            reports::with_app_ctx(&app, |ctx| deletion_log::sync_deletion_log(ctx, &guard));
        let folder = app
            .state::<crate::store::StoreHandle>()
            .lock()
            .scan_facts()
            .ok()
            .flatten()
            .and_then(|f| f.report_dir)
            .map(|p| p.to_string_lossy().into_owned());
        let (status, message) = match status {
            LogStatus::NothingToDo => ("nothing", None),
            LogStatus::Synced { recreated: true } => (
                "synced",
                folder.as_ref().map(|f| {
                    format!("The report folder was missing, so it was created again: {f}.")
                }),
            ),
            LogStatus::Synced { recreated: false } => ("synced", None),
            LogStatus::Locked(_) => ("locked", Some(deletion_log::MSG_LOCKED.to_owned())),
            LogStatus::Unavailable(path, _) => (
                "unavailable",
                Some(crate::commands::scan::deletion_log_unsaved(&path, false).message),
            ),
        };
        Ok(LogSyncView {
            status,
            message,
            folder,
        })
    })
    .await
    .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
}

/// Tries the scan folder again (after the user picked another reports folder in Settings).
#[tauri::command]
pub async fn retry_scan_report(app: AppHandle) -> IpcResult<FolderView> {
    if scan_or_delete_running(&app) {
        return Err(ErrorCode::Busy.into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let lock = app.state::<ReportLock>();
        let guard = lock.lock();
        if scan_or_delete_running(&app) {
            return Err(ErrorCode::Busy.into());
        }
        reports::ensure_scan_folder_app(&app, &guard)
            .map(|ok| FolderView {
                folder: ok.dir.to_string_lossy().into_owned(),
                recreated: ok.recreated,
            })
            .map_err(|e| problem_error(&e))
    })
    .await
    .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
}

/// Saves the scan's reports straight into a folder the user chose (the "Choose folder"
/// answer when the old folder cannot be reached).
#[tauri::command]
pub async fn save_scan_report_to(app: AppHandle, folder: String) -> IpcResult<FolderView> {
    if scan_or_delete_running(&app) {
        return Err(ErrorCode::Busy.into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let lock = app.state::<ReportLock>();
        let guard = lock.lock();
        if scan_or_delete_running(&app) {
            return Err(ErrorCode::Busy.into());
        }
        let folder = PathBuf::from(folder);
        reports::with_app_ctx(&app, |ctx| {
            reports::save_scan_report_to(ctx, &guard, &folder)
        })
        .map(|ok| FolderView {
            folder: ok.dir.to_string_lossy().into_owned(),
            recreated: ok.recreated,
        })
        .map_err(|e| problem_error(&e))
    })
    .await
    .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
}
