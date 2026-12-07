//! Report export (Excel and PDF) from the Results and Previous Scan Results screens.
//!
//! JS call shapes: `invoke('export_report', { source: 'current', format: 'pdf' })` returns the
//! saved path, or `null` when the user cancelled the Save dialog; `invoke('estimate_pdf_pages',
//! { source })` returns the rough page count; `invoke('reveal_last_report')` opens the folder
//! of the last saved report. Both sources read the same stored snapshot, so a report always
//! matches what the screen shows.

use crate::error::{ErrorCode, IpcError, IpcResult, MSG_EXPORT_FAILED, MSG_NO_SCAN_RESULTS};
use crate::events::ExportOutcome;
use crate::state::AppServices;
use crate::store::with_store;
use domain::{ReportFormat, ReportMeta, ResultSource};
use platform::shell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

const MSG_READ_ONLY: &str =
    "That file or folder is read-only. Choose a different name or folder and try again.";
const MSG_LOCKED: &str =
    "That file is open in another program. Close it, or choose a different name, and try again.";
const MSG_FONTS: &str =
    "The fonts needed for the PDF were not found on this computer. You can export the Excel report instead.";
const MSG_IN_RESULTS: &str =
    "That file is one of the duplicate files in these results. Choose a different name or folder.";

/// The last report saved in this session, for the "Open Folder" button.
#[derive(Default)]
pub struct LastReport(pub Mutex<Option<PathBuf>>);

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

/// Ask where to save, then write the report. Returns the saved path, or None if cancelled.
async fn export(
    app: AppHandle,
    format: ReportFormat,
    groups: &mut Option<u64>,
) -> IpcResult<Option<String>> {
    // One closure so the scan, the unreadable count and the skipped locations come from the
    // same snapshot.
    // (Until the report rewrite this still reports the live results plus the files that left.)
    let source = with_store(app.clone(), |s| {
        let Some(result) = s.load_scan_result()? else {
            return Ok(None);
        };
        let (count, locations) = match s.summary()? {
            Some(sum) => (sum.skipped.count, sum.skipped_locations),
            None => (0, Vec::new()),
        };
        Ok(Some((result, count, locations, s.deletions()?)))
    })
    .await?;
    let Some((result, unreadable_count, skipped_locations, deletions)) = source else {
        return Err(IpcError::internal(MSG_NO_SCAN_RESULTS));
    };
    *groups = Some(result.total_groups as u64);
    let (ext, title, filter) = match format {
        ReportFormat::Excel => ("xlsx", "Save Excel report", "Excel workbook"),
        ReportFormat::Pdf => ("pdf", "Save PDF report", "PDF document"),
    };
    let date = result
        .completed_at_utc
        .get(..10)
        .unwrap_or("report")
        .to_string();
    let dialog_app = app.clone();
    let target = tauri::async_runtime::spawn_blocking(move || {
        dialog_app
            .dialog()
            .file()
            .set_title(title)
            .set_file_name(format!("ClearVault_Duplicate_Report_{date}.{ext}"))
            .add_filter(filter, &[ext])
            .blocking_save_file()
    })
    .await
    .map_err(|_| IpcError::from_code(ErrorCode::Internal))?;
    let Some(target) = target else {
        return Ok(None);
    };
    let path = target
        .into_path()
        .map_err(|_| IpcError::from_code(ErrorCode::ExportFailed))?;

    // Never overwrite one of the duplicate files being reported on.
    let check = path.clone();
    let inside = with_store(app.clone(), move |s| s.contains_path(&check)).await?;
    if inside {
        return Err(failed(MSG_IN_RESULTS));
    }

    let services = app.state::<AppServices>();
    let reporting = services.reporting.clone();
    // The licensed organisation, or "TRIAL VERSION" before activation.
    let meta = ReportMeta {
        organisation_label: services.licensing.info().report_label(),
        unreadable_count,
        skipped_locations,
        deletions,
    };
    let out = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reporting.export_report(&result, &meta, format, &out)
    })
    .await
    .map_err(|_| IpcError::from_code(ErrorCode::ExportFailed))?
    .map_err(|e| {
        let text = e.to_string();
        tracing::error!("report export failed");
        failed(friendly(&text))
    })?;

    *app.state::<LastReport>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(path.clone());
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Saves a report of the chosen result set; returns the saved path or `None` if the user
/// cancelled the Save dialog. Current and previous results read the same snapshot.
#[tauri::command]
pub async fn export_report(
    app: AppHandle,
    source: ResultSource,
    format: ReportFormat,
) -> IpcResult<Option<String>> {
    let started = std::time::Instant::now();
    let mut groups = None;
    let result = export(app.clone(), format, &mut groups).await;
    let outcome = match &result {
        Ok(Some(_)) => ExportOutcome::Saved,
        Ok(None) => ExportOutcome::UserCancelled,
        Err(e) => ExportOutcome::Failed(crate::events::snake(&e.code)),
    };
    let pages = if matches!(format, ReportFormat::Pdf) && outcome == ExportOutcome::Saved {
        with_store(app, |s| s.report_counts())
            .await
            .ok()
            .map(|c| reporting::estimate_pages(c.0, c.1, c.2))
    } else {
        None
    };
    tracing::info!(
        "{}",
        crate::events::format_report_export(
            &format,
            source,
            groups,
            pages,
            started.elapsed().as_millis() as u64,
            &outcome
        )
    );
    result
}

/// Rough page count of the PDF, from counts in the database only (no groups are loaded).
#[tauri::command]
pub async fn estimate_pdf_pages(app: AppHandle, source: ResultSource) -> IpcResult<u32> {
    let _ = source;
    let counts = with_store(app, |s| s.report_counts()).await?;
    Ok(reporting::estimate_pages(counts.0, counts.1, counts.2))
}

/// Opens File Explorer with the last saved report selected.
#[tauri::command]
pub async fn reveal_last_report(app: AppHandle) -> IpcResult<()> {
    let path: Option<PathBuf> = app
        .state::<LastReport>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let Some(path) = path else {
        return Err(IpcError::from_code(ErrorCode::Missing));
    };
    reveal(&path).await
}

async fn reveal(path: &Path) -> IpcResult<()> {
    let path = path.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || shell::reveal(&path))
        .await
        .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
        .map_err(|e| {
            tracing::warn!("reveal report failed: {e:?}");
            IpcError::from_code(ErrorCode::Missing)
        })
}
