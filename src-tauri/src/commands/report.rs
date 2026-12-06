//! Report export (Excel and PDF).
//! WP3.C replaces `export_excel` / `export_pdf` with `export_report { source, format }`.

use crate::error::{ErrorCode, IpcError, IpcResult, MSG_EXPORT_FAILED, MSG_NO_SCAN_RESULTS};
use crate::state::AppServices;
use crate::store::with_store;
use domain::{ReportFormat, ResultSource};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

/// Ask where to save, then write the report. Returns the saved path, or None if cancelled.
async fn export_report_dialog(app: AppHandle, format: ReportFormat) -> IpcResult<Option<String>> {
    // The report is built from the stored snapshot, so it matches the Results screen.
    let result = with_store(app.clone(), |s| s.load_scan_result()).await?;
    let Some(result) = result else {
        return Err(IpcError::internal(MSG_NO_SCAN_RESULTS));
    };
    let (ext, title, filter) = match format {
        ReportFormat::Excel => ("xlsx", "Save Excel report", "Excel workbook"),
        ReportFormat::Pdf => ("pdf", "Save PDF report", "PDF document"),
    };
    let date = result
        .completed_at_utc
        .get(..10)
        .unwrap_or("report")
        .to_string();
    let Some(target) = app
        .dialog()
        .file()
        .set_title(title)
        .set_file_name(format!("ClearVault_Duplicate_Report_{date}.{ext}"))
        .add_filter(filter, &[ext])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = target
        .into_path()
        .map_err(|_| IpcError::from(ErrorCode::ExportFailed))?;
    let services = app.state::<AppServices>();
    let reporting = services.reporting.clone();
    // The licensed organisation, or "TRIAL VERSION" before activation.
    let label = services.licensing.info().report_label();
    let out = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reporting.export_report(&result, format, &label, &out)
    })
    .await
    .map_err(|_| IpcError::new(ErrorCode::ExportFailed, MSG_EXPORT_FAILED))?
    .map_err(|_| IpcError::new(ErrorCode::ExportFailed, MSG_EXPORT_FAILED))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn export_excel(app: AppHandle) -> IpcResult<Option<String>> {
    export_report_dialog(app, ReportFormat::Excel).await
}

#[tauri::command]
pub async fn export_pdf(app: AppHandle) -> IpcResult<Option<String>> {
    export_report_dialog(app, ReportFormat::Pdf).await
}

/// Saves a report of the chosen result set; returns the saved path or `None` if the user
/// cancelled the Save dialog. WP3.C.
#[tauri::command]
pub async fn export_report(
    source: ResultSource,
    format: ReportFormat,
) -> IpcResult<Option<String>> {
    let _ = (source, format);
    Err(IpcError::not_implemented())
}
