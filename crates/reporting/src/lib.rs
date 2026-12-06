//! Modular report & diagnostic log exporter implementing `domain::ReportExporter`.

use domain::{DomainError, DomainResult, ReportExporter, ReportFormat, ScanResult};
use genpdf::elements::{Break, Paragraph};
use genpdf::{fonts, style, Alignment, Document, Element, Margins, PageDecorator};
use rust_xlsxwriter::Workbook;
use std::path::Path;

static FONT_REGULAR: &[u8] = include_bytes!("../fonts/LiberationSans-Regular.ttf");
static FONT_BOLD: &[u8] = include_bytes!("../fonts/LiberationSans-Bold.ttf");
static FONT_ITALIC: &[u8] = include_bytes!("../fonts/LiberationSans-Italic.ttf");
static FONT_BOLD_ITALIC: &[u8] = include_bytes!("../fonts/LiberationSans-BoldItalic.ttf");

/// Max characters per printed path line (paths have no spaces to wrap on, so we break them).
const PATH_CHUNK: usize = 85;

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
            ReportFormat::Pdf => export_pdf(result, organisation_label, output_path),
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
        .write_string(0, 0, report_title_line(organisation_label))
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

fn report_title_line(organisation_label: &str) -> String {
    let org = organisation_label.trim();
    if org.is_empty() {
        "ClearVault CA".to_string()
    } else {
        format!("ClearVault CA — {org}")
    }
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

/// "2026-12-06T10:15:30Z" -> "2026-12-06 10:15 UTC"; falls back to the raw string.
fn human_date(rfc3339: &str) -> String {
    match (rfc3339.get(0..10), rfc3339.get(11..16)) {
        (Some(d), Some(t)) if rfc3339.as_bytes().get(10) == Some(&b'T') => format!("{d} {t} UTC"),
        _ => rfc3339.to_string(),
    }
}

/// Split a path into lines of at most `PATH_CHUNK` chars, preferring to break after `\` or `/`.
fn split_path(path: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut count = 0;
    for ch in path.chars() {
        cur.push(ch);
        count += 1;
        let at_sep = ch == '\\' || ch == '/';
        if count >= PATH_CHUNK || (at_sep && count >= PATH_CHUNK * 2 / 3) {
            lines.push(std::mem::take(&mut cur));
            count = 0;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Page margins plus a centred "Page N" footer.
struct FooterDecorator {
    page: usize,
}

impl PageDecorator for FooterDecorator {
    fn decorate_page<'a>(
        &mut self,
        context: &genpdf::Context,
        mut area: genpdf::render::Area<'a>,
        style: style::Style,
    ) -> Result<genpdf::render::Area<'a>, genpdf::error::Error> {
        self.page += 1;
        area.add_margins(Margins::trbl(15, 15, 12, 15));
        let footer_h = genpdf::Mm::from(8);
        let mut footer = area.clone();
        footer.add_offset(genpdf::Position::new(0, area.size().height - footer_h));
        Paragraph::new(format!("Page {}", self.page))
            .aligned(Alignment::Center)
            .styled(style::Style::new().with_font_size(9))
            .render(context, footer, style)?;
        area.set_height(area.size().height - footer_h);
        Ok(area)
    }
}

fn export_pdf(
    result: &ScanResult,
    organisation_label: &str,
    output_path: &Path,
) -> DomainResult<()> {
    let err = |e: genpdf::error::Error| DomainError::Report(e.to_string());
    let load = |b: &[u8]| fonts::FontData::new(b.to_vec(), None).map_err(err);
    let family = fonts::FontFamily {
        regular: load(FONT_REGULAR)?,
        bold: load(FONT_BOLD)?,
        italic: load(FONT_ITALIC)?,
        bold_italic: load(FONT_BOLD_ITALIC)?,
    };

    let mut doc = Document::new(family);
    doc.set_title("ClearVault CA – Duplicate Files Report");
    doc.set_paper_size(genpdf::PaperSize::A4);
    doc.set_font_size(10);
    doc.set_line_spacing(1.1);
    doc.set_page_decorator(FooterDecorator { page: 0 });

    doc.push(
        Paragraph::new("ClearVault CA – Duplicate Files Report")
            .styled(style::Style::new().bold().with_font_size(18)),
    );
    let org = organisation_label.trim();
    if !org.is_empty() {
        doc.push(Paragraph::new(org).styled(style::Style::new().with_font_size(12)));
    }
    doc.push(Break::new(0.5));
    doc.push(Paragraph::new(format!(
        "Scan date: {}",
        human_date(&result.completed_at_utc)
    )));
    let roots: Vec<String> = result
        .scanned_roots
        .iter()
        .map(|r| r.to_string_lossy().into_owned())
        .collect();
    for line in split_path(&format!("Scanned locations: {}", roots.join(", "))) {
        doc.push(Paragraph::new(line));
    }
    doc.push(Break::new(0.5));
    let bold = style::Style::new().bold();
    doc.push(
        Paragraph::new(format!("Files with Duplicates: {}", result.total_groups)).styled(bold),
    );
    doc.push(Paragraph::new(format!("Extra Copies Found: {}", result.extra_copies)).styled(bold));
    doc.push(
        Paragraph::new(format!(
            "Space Used by Extra Copies: {}",
            human_size(result.extra_copies_bytes)
        ))
        .styled(bold),
    );
    doc.push(Break::new(1));

    for group in &result.groups {
        let heading = format!(
            "{} — {} — {} copies",
            group.file_name,
            human_size(group.file_size_bytes),
            group.files.len()
        );
        for line in split_path(&heading) {
            doc.push(Paragraph::new(line).styled(bold));
        }
        for file in &group.files {
            let path = file.path.to_string_lossy();
            for (i, line) in split_path(&path).into_iter().enumerate() {
                let indent = if i == 0 { 4 } else { 9 };
                doc.push(Paragraph::new(line).padded(Margins::trbl(0, 0, 0, indent)));
            }
        }
        doc.push(Break::new(0.6));
    }

    doc.render_to_file(output_path).map_err(err)
}

#[cfg(test)]
mod pdf_tests {
    use super::*;
    use domain::{DuplicateFile, DuplicateGroup};
    use std::path::PathBuf;

    fn synthetic(groups: usize) -> ScanResult {
        let deep = "very long folder name for testing wrapping\\".repeat(5);
        let gs = (0..groups)
            .map(|g| {
                let files = (0..3)
                    .map(|c| DuplicateFile {
                        path: PathBuf::from(format!(r"C:\Clients\{deep}copy{c}\file_{g}.pdf")),
                        file_name: format!("file_{g}.pdf"),
                        extension: "pdf".into(),
                        size_bytes: 1_234_567,
                        modified_timestamp: None,
                        modified_nanos: None,
                    })
                    .collect();
                DuplicateGroup {
                    id: format!("g{g}"),
                    file_name: format!("file_{g}.pdf"),
                    file_size_bytes: 1_234_567,
                    extra_copies_bytes: 2 * 1_234_567,
                    files,
                }
            })
            .collect();
        ScanResult {
            scan_id: "s".into(),
            completed_at_utc: "2026-12-06T10:15:30Z".into(),
            scanned_roots: vec![PathBuf::from(r"C:\\"), PathBuf::from(r"D:\\")],
            total_files_scanned: 100,
            total_groups: groups,
            extra_copies: 2 * groups as u64,
            extra_copies_bytes: 49_100_000,
            trial_limited: false,
            groups: gs,
        }
    }

    #[test]
    fn pdf_5000_groups() {
        let dir = std::env::temp_dir().join(format!("cv_pdf_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("report.pdf");
        let t = std::time::Instant::now();
        ClearVaultReportExporter::new()
            .export_report(&synthetic(5000), ReportFormat::Pdf, "Acme & Co", &out)
            .unwrap();
        let len = std::fs::metadata(&out).unwrap().len();
        println!("5000-group PDF: {:?}, {} bytes", t.elapsed(), len);
        assert!(len > 0);
        assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdf_empty_org_and_helpers() {
        let dir = std::env::temp_dir().join(format!("cv_pdf2_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("r.pdf");
        ClearVaultReportExporter::new()
            .export_report(&synthetic(2), ReportFormat::Pdf, "", &out)
            .unwrap();
        assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(report_title_line(" "), "ClearVault CA");
        assert_eq!(human_size(49_100_000), "46.8 MB");
        assert_eq!(human_date("2026-12-06T10:15:30Z"), "2026-12-06 10:15 UTC");
        assert!(split_path(&"a".repeat(300))
            .iter()
            .all(|l| l.len() <= PATH_CHUNK));
    }
}
