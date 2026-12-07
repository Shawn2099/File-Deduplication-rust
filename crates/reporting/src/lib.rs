//! Reports: `Scan result.xlsx` (rust_xlsxwriter, from `ReportModel`) and the short
//! `Summary report.pdf` (krilla, from `SummaryModel`). Files are written to a temporary file next to the target and
//! renamed into place, so a failure never leaves a half-written report.

mod dates;
mod excel;
pub mod folder;
mod model;
mod pdf;

pub use dates::Clock;
pub use excel::{write_excel, write_scan_workbook, ExcelStats};
pub use model::{ReportModel, SummaryModel};
pub use pdf::FontFiles;

use domain::{DomainError, DomainResult, ReportExporter};
use std::path::{Path, PathBuf};

/// Messages the command layer matches on to pick a friendly explanation.
pub const ERR_READ_ONLY: &str = "target-read-only";
pub const ERR_LOCKED: &str = "target-in-use";
pub const ERR_FONTS: &str = "fonts-missing";
/// `write_scan_result` found a `Scan result.xlsx` already in the folder and left it alone.
pub const ERR_EXISTS: &str = "target-exists";

/// File name of the scan-time workbook.
pub const SCAN_RESULT_NAME: &str = "Scan result.xlsx";

/// A written `Scan result.xlsx`: where it is and the SHA-256 of its bytes (lower-case hex).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanResultFile {
    pub path: PathBuf,
    pub sha256: String,
}

pub struct ClearVaultReportExporter;

impl ClearVaultReportExporter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ClearVaultReportExporter {
    fn default() -> Self {
        Self::new()
    }
}

fn io_error(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => ERR_LOCKED.to_string(),
        _ => match e.raw_os_error() {
            Some(32) | Some(33) => ERR_LOCKED.to_string(),
            _ => format!("io: {e}"),
        },
    }
}

fn temp_path_for(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "report".into());
    target.with_file_name(format!(".{name}.clearvault-tmp"))
}

/// Writes through `write` to a temporary file and renames it over `target`.
fn write_atomically(
    target: &Path,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if let Ok(meta) = std::fs::metadata(target) {
        if meta.permissions().readonly() {
            return Err(ERR_READ_ONLY.to_string());
        }
    }
    let tmp = temp_path_for(target);
    // Creating the temp file first proves the folder is writable before the slow work.
    if let Err(e) = std::fs::File::create(&tmp) {
        return Err(if e.kind() == std::io::ErrorKind::PermissionDenied {
            ERR_READ_ONLY.to_string()
        } else {
            io_error(&e)
        });
    }
    let result = write(&tmp).and_then(|()| std::fs::rename(&tmp, target).map_err(|e| io_error(&e)));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// SHA-256 of a file, as lower-case hex.
fn sha256_file(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Writes `Scan result.xlsx` into `dir`: a temporary file first, then a rename. An existing
/// `Scan result.xlsx` is an error (`ERR_EXISTS`) and is never overwritten. Afterwards the
/// file's read-only attribute is set. No temporary file is left behind on failure.
pub fn write_scan_result(model: &ReportModel, dir: &Path) -> Result<ScanResultFile, String> {
    write_scan_result_named(model, dir, SCAN_RESULT_NAME)
}

/// As [`write_scan_result`] with another file name (`Scan result (2).xlsx`, chosen by the
/// caller with `folder::unique_file` when a user-chosen folder already has one).
pub fn write_scan_result_named(
    model: &ReportModel,
    dir: &Path,
    file_name: &str,
) -> Result<ScanResultFile, String> {
    write_scan_file(dir, file_name, |tmp| {
        excel::write_scan_workbook(model, tmp).map(|_| ())
    })
}

fn write_scan_file(
    dir: &Path,
    file_name: &str,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<ScanResultFile, String> {
    let target = dir.join(file_name);
    if target.exists() {
        return Err(ERR_EXISTS.to_string());
    }
    let tmp = temp_path_for(&target);
    // A stale temporary file (the app closed mid-write) is replaced.
    let _ = std::fs::remove_file(&tmp);
    let done = write(&tmp)
        .and_then(|()| sha256_file(&tmp).map_err(|e| io_error(&e)))
        .and_then(|sha256| {
            if target.exists() {
                return Err(ERR_EXISTS.to_string());
            }
            std::fs::rename(&tmp, &target).map_err(|e| io_error(&e))?;
            Ok(sha256)
        });
    let sha256 = match done {
        Ok(h) => h,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    };
    if let Ok(meta) = std::fs::metadata(&target) {
        let mut perms = meta.permissions();
        perms.set_readonly(true);
        let _ = std::fs::set_permissions(&target, perms);
    }
    Ok(ScanResultFile {
        path: target,
        sha256,
    })
}

/// Writes the Excel workbook for `model` to `output_path` (atomically).
pub fn export_excel(model: &ReportModel, output_path: &Path) -> Result<(), String> {
    write_atomically(output_path, |tmp| write_excel(model, tmp).map(|_| ()))
}

/// File name stem of the summary PDF.
pub const SUMMARY_STEM: &str = "Summary report";

/// Renders the summary PDF to bytes with the Windows system fonts.
pub fn render_summary(model: &SummaryModel, generated_unix: i64) -> Result<Vec<u8>, String> {
    let fonts = FontFiles::load_system().map_err(|_| ERR_FONTS.to_string())?;
    pdf::render(model, &fonts, generated_unix, env!("CARGO_PKG_VERSION"))
}

/// Writes the summary PDF into `dir` as `Summary report.pdf`, or `Summary report (2).pdf`
/// and so on when the name is taken (an earlier report is never overwritten). The file is
/// written to a temporary file first and renamed. Returns the path written.
pub fn write_summary_pdf(model: &SummaryModel, dir: &Path) -> Result<PathBuf, String> {
    let bytes = render_summary(model, dates::now_unix())?;
    write_summary_bytes(&bytes, dir)
}

/// The writing half of [`write_summary_pdf`], for callers that already hold the bytes.
pub fn write_summary_bytes(bytes: &[u8], dir: &Path) -> Result<PathBuf, String> {
    let target = folder::unique_file(dir, SUMMARY_STEM, "pdf");
    write_atomically(&target, |tmp| {
        std::fs::write(tmp, bytes).map_err(|e| io_error(&e))
    })?;
    Ok(target)
}

impl ReportExporter for ClearVaultReportExporter {
    fn export_diagnostic_logs(&self, _log_dir: &Path, _output_zip: &Path) -> DomainResult<()> {
        Err(DomainError::Report(
            "Diagnostic log ZIP export pending logging setup.".into(),
        ))
    }
}

#[cfg(test)]
mod scan_tests;
#[cfg(test)]
mod summary_tests;
#[cfg(test)]
mod tests;
