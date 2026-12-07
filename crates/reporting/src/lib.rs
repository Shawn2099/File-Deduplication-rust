//! Report export: Excel (rust_xlsxwriter) and PDF (krilla), both built from one `ReportModel`
//! so the numbers always agree. Files are written to a temporary file next to the target and
//! renamed into place, so a failure never leaves a half-written report.

mod dates;
mod excel;
pub mod folder;
mod model;
mod pdf;

pub use dates::Clock;
pub use excel::{write_excel, write_scan_workbook, ExcelStats};
pub use model::ReportModel;
pub use pdf::{estimate_pages, FontFiles};

use domain::{DomainError, DomainResult, ReportExporter, ReportFormat, ReportMeta, ScanResult};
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

/// Writes one report from a prepared model; the exporter and the tests share this.
pub fn export_model(
    model: &ReportModel,
    format: ReportFormat,
    output_path: &Path,
    generated_unix: i64,
) -> Result<(), String> {
    match format {
        ReportFormat::Excel => {
            write_atomically(output_path, |tmp| write_excel(model, tmp).map(|_| ()))
        }
        ReportFormat::Pdf => {
            let fonts = FontFiles::load_system().map_err(|_| ERR_FONTS.to_string())?;
            let bytes = pdf::render(model, &fonts, generated_unix, env!("CARGO_PKG_VERSION"))?;
            write_atomically(output_path, |tmp| {
                std::fs::write(tmp, &bytes).map_err(|e| io_error(&e))
            })
        }
    }
}

impl ReportExporter for ClearVaultReportExporter {
    fn export_report(
        &self,
        result: &ScanResult,
        meta: &ReportMeta,
        format: ReportFormat,
        output_path: &Path,
    ) -> DomainResult<()> {
        let model = ReportModel::build(result, meta, Clock::local());
        export_model(&model, format, output_path, dates::now_unix()).map_err(DomainError::Report)
    }

    fn estimate_pdf_pages(&self, result: &ScanResult) -> u32 {
        let files: u64 = result.groups.iter().map(|g| g.files.len() as u64).sum();
        let chars: u64 = result
            .groups
            .iter()
            .flat_map(|g| g.files.iter())
            .map(|f| f.path.as_os_str().len() as u64)
            .sum();
        estimate_pages(result.groups.len() as u64, files, chars)
    }

    fn export_diagnostic_logs(&self, _log_dir: &Path, _output_zip: &Path) -> DomainResult<()> {
        Err(DomainError::Report(
            "Diagnostic log ZIP export pending logging setup.".into(),
        ))
    }
}

#[cfg(test)]
mod scan_tests;
#[cfg(test)]
mod tests;
