//! Modular report & diagnostic log exporter implementing `domain::ReportExporter`.

use domain::{DomainError, DomainResult, ReportExporter, ReportFormat, ScanResult};
use rust_xlsxwriter::Workbook;
use std::path::Path;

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

impl ReportExporter for ClearVaultReportExporter {
    fn export_report(
        &self,
        result: &ScanResult,
        format: ReportFormat,
        organisation_label: &str,
        output_path: &Path,
    ) -> DomainResult<()> {
        match format {
            ReportFormat::Excel => export_excel(result, organisation_label, output_path),
            ReportFormat::Pdf => Err(DomainError::Report(
                "PDF export implementation pending crate selection.".into(),
            )),
        }
    }

    fn export_diagnostic_logs(&self, _log_dir: &Path, _output_zip: &Path) -> DomainResult<()> {
        Err(DomainError::Report(
            "Diagnostic log ZIP export pending logging setup.".into(),
        ))
    }
}

fn export_excel(
    result: &ScanResult,
    organisation_label: &str,
    output_path: &Path,
) -> DomainResult<()> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet
        .write_string(0, 0, format!("ClearVault CA — {organisation_label}"))
        .map_err(|e| DomainError::Report(e.to_string()))?;
    sheet
        .write_string(1, 0, format!("Completed: {}", result.completed_at_utc))
        .map_err(|e| DomainError::Report(e.to_string()))?;

    sheet
        .write_string(3, 0, "Group ID")
        .map_err(|e| DomainError::Report(e.to_string()))?;
    sheet
        .write_string(3, 1, "File Name")
        .map_err(|e| DomainError::Report(e.to_string()))?;
    sheet
        .write_string(3, 2, "Size (Bytes)")
        .map_err(|e| DomainError::Report(e.to_string()))?;
    sheet
        .write_string(3, 3, "Full Path")
        .map_err(|e| DomainError::Report(e.to_string()))?;

    let mut row: u32 = 4;
    for group in &result.groups {
        for file in &group.files {
            sheet
                .write_string(row, 0, &group.id)
                .map_err(|e| DomainError::Report(e.to_string()))?;
            sheet
                .write_string(row, 1, &file.file_name)
                .map_err(|e| DomainError::Report(e.to_string()))?;
            sheet
                .write_number(row, 2, file.size_bytes as f64)
                .map_err(|e| DomainError::Report(e.to_string()))?;
            sheet
                .write_string(row, 3, file.path.to_string_lossy().as_ref())
                .map_err(|e| DomainError::Report(e.to_string()))?;
            row += 1;
        }
    }

    workbook
        .save(output_path)
        .map_err(|e| DomainError::Report(e.to_string()))
}
