//! Excel export: Summary, Duplicate Groups (one row per file, split into "(2)", "(3)" ... sheets
//! without ever splitting a group), By Type, By Location and, only when files were deleted
//! after the scan, Deleted Files.
//!
//! Every text cell is written with `write_string` (never `write`), so a file called
//! `=cmd()` or `+1+1` is stored as plain text and can never become a formula. There are no
//! formulas anywhere. The big sheets use constant-memory mode.

use crate::dates::parse_rfc3339;
use crate::model::{
    deletion_method_label, deletion_result_label, group_category, group_extra_bytes, ReportModel,
};
use domain::{display_path, drive_of, human_size};
use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook, Worksheet, XlsxError};
use std::path::Path;

/// Data rows (header excluded) per Duplicate Groups sheet.
pub const ROWS_PER_SHEET: u32 = 1_000_000;

/// Indian digit grouping (1,23,45,678). Excel ignores the position of the comma in a plain
/// `#,##,##0` format, so use conditions.
const INDIAN_FMT: &str = r"[>=10000000]##\,##\,##\,##0;[>=100000]##\,##\,##0;##,##0";
const MAX_CELL_CHARS: usize = 32_000;

/// What `write_excel` produced, for tests and logs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExcelStats {
    /// Data rows on each Duplicate Groups sheet, in order.
    pub group_sheet_rows: Vec<u32>,
}

fn err(e: XlsxError) -> String {
    format!("Excel error: {e}")
}

/// Text safe for a cell: no control characters (illegal in XML), limited to Excel's cell size.
fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .take(MAX_CELL_CHARS)
        .collect()
}

struct Styles {
    head: Format,
    count: Format,
    title: Format,
    label: Format,
    wrap: Format,
    bold: Format,
}

fn styles() -> Styles {
    Styles {
        head: Format::new()
            .set_bold()
            .set_font_color(Color::White)
            .set_background_color(Color::RGB(0x0037B0)),
        count: Format::new()
            .set_num_format(INDIAN_FMT)
            .set_align(FormatAlign::Right),
        title: Format::new().set_bold().set_font_size(14),
        label: Format::new().set_bold(),
        wrap: Format::new().set_text_wrap(),
        bold: Format::new().set_bold(),
    }
}

pub fn write_excel(model: &ReportModel, path: &Path) -> Result<ExcelStats, String> {
    write_excel_with_limit(model, path, ROWS_PER_SHEET)
}

pub(crate) fn write_excel_with_limit(
    model: &ReportModel,
    path: &Path,
    rows_per_sheet: u32,
) -> Result<ExcelStats, String> {
    let st = styles();
    let mut wb = Workbook::new();
    if let Some(dir) = path.parent() {
        // Spill files next to the target, not on the system drive.
        let _ = wb.set_tempdir(dir);
    }

    summary_sheet(wb.add_worksheet(), model, &st).map_err(err)?;

    let mut stats = ExcelStats::default();
    let mut next = 0usize;
    loop {
        let ws = wb.add_worksheet_with_constant_memory().map_err(err)?;
        let name = if stats.group_sheet_rows.is_empty() {
            "Duplicate Groups".to_string()
        } else {
            format!("Duplicate Groups ({})", stats.group_sheet_rows.len() + 1)
        };
        ws.set_name(&name).map_err(err)?;
        let (rows, after) = groups_sheet(ws, model, next, rows_per_sheet, &st).map_err(err)?;
        stats.group_sheet_rows.push(rows);
        next = after;
        if next >= model.order.len() {
            break;
        }
    }

    type_sheet(wb.add_worksheet(), model, &st).map_err(err)?;
    location_sheet(wb.add_worksheet(), model, &st).map_err(err)?;
    if !model.deletions.is_empty() {
        deleted_sheet(wb.add_worksheet(), model, &st).map_err(err)?;
    }

    wb.save(path).map_err(err)?;
    Ok(stats)
}

fn summary_sheet(ws: &mut Worksheet, m: &ReportModel, st: &Styles) -> Result<(), XlsxError> {
    ws.set_name("Summary")?;
    ws.set_column_width(0, 36)?;
    ws.set_column_width(1, 90)?;
    ws.write_string_with_format(0, 0, "ClearVault CA - Duplicate Files Report", &st.title)?;
    let mut row = 2u32;
    let mut text = |ws: &mut Worksheet, label: &str, value: &str| -> Result<(), XlsxError> {
        ws.write_string_with_format(row, 0, label, &st.label)?;
        ws.write_string_with_format(row, 1, clean(value), &st.wrap)?;
        row += 1;
        Ok(())
    };
    let org = if m.organisation.is_empty() {
        "TRIAL VERSION"
    } else {
        &m.organisation
    };
    text(ws, "Prepared for", org)?;
    if m.is_trial {
        text(ws, "Edition", "TRIAL VERSION - not for client use")?;
    }
    let when = m
        .scan_unix
        .map(|t| {
            format!(
                "{} {} (UTC{})",
                m.clock.date_time(t),
                m.clock.short_zone(),
                m.clock.offset_label().trim_start_matches("UTC")
            )
        })
        .unwrap_or_else(|| m.result.completed_at_utc.clone());
    text(ws, "Scan completed", &when)?;
    text(ws, "Locations scanned", &m.locations.join("; "))?;
    text(ws, "Not scanned", &m.not_scanned_text())?;
    if m.trial_limited {
        text(
            ws,
            "Trial results",
            "First 50 duplicate groups only (A-Z by file name). Every figure covers those groups only.",
        )?;
    }
    row += 1;
    let mut num = |ws: &mut Worksheet, label: &str, v: u64| -> Result<(), XlsxError> {
        ws.write_string_with_format(row, 0, label, &st.label)?;
        ws.write_number_with_format(row, 1, v as f64, &st.count)?;
        row += 1;
        Ok(())
    };
    num(ws, "Files scanned", m.files_scanned)?;
    num(ws, "Files with Duplicates", m.groups)?;
    num(ws, "Extra Copies Found", m.extra_copies)?;
    num(ws, "Space Used by Extra Copies (bytes)", m.extra_bytes)?;
    ws.write_string_with_format(row, 0, "Space Used by Extra Copies", &st.label)?;
    ws.write_string(row, 1, human_size(m.extra_bytes))?;
    row += 1;
    if let Some(line) = m.deleted_line() {
        let (label, value) = line.split_once(": ").unwrap_or(("", &line));
        ws.write_string_with_format(row, 0, label, &st.label)?;
        ws.write_string_with_format(row, 1, value, &st.wrap)?;
        row += 1;
        ws.write_string_with_format(row, 0, "Note", &st.label)?;
        ws.write_string_with_format(
            row,
            1,
            "Figures describe the results after these deletions.",
            &st.wrap,
        )?;
        row += 1;
    }
    row += 1;
    ws.write_string_with_format(row, 0, "In short", &st.label)?;
    ws.write_string_with_format(row, 1, clean(&m.sentence_text()), &st.wrap)?;
    Ok(())
}

fn groups_sheet(
    ws: &mut Worksheet,
    m: &ReportModel,
    start: usize,
    limit: u32,
    st: &Styles,
) -> Result<(u32, usize), XlsxError> {
    let heads = [
        "Group #",
        "Group ID",
        "File name",
        "Full path",
        "Drive",
        "Category",
        "Size (bytes)",
        "Last modified",
        "Copies",
        "Extra space for group (bytes)",
    ];
    let widths = [10.0, 14.0, 36.0, 90.0, 18.0, 20.0, 16.0, 20.0, 9.0, 28.0];
    for (c, (h, w)) in heads.iter().zip(widths).enumerate() {
        ws.set_column_width(c as u16, w)?;
        ws.write_string_with_format(0, c as u16, *h, &st.head)?;
    }
    ws.set_freeze_panes(1, 0)?;

    let mut row = 1u32;
    let mut next = start;
    while next < m.order.len() {
        let gi = m.order[next];
        let g = m.group(gi);
        let n = g.files.len() as u32;
        // A group never starts on a full sheet unless it is the first on it.
        if row > 1 && (row - 1) + n > limit {
            break;
        }
        let rank = (next + 1) as f64;
        let cat = group_category(g).label();
        let extra = group_extra_bytes(g) as f64;
        for f in &g.files {
            let full = display_path(&f.path.to_string_lossy());
            ws.write_number_with_format(row, 0, rank, &st.count)?;
            ws.write_string(row, 1, clean(&g.id))?;
            ws.write_string(row, 2, clean(&f.file_name))?;
            ws.write_string(row, 3, clean(&full))?;
            ws.write_string(row, 4, clean(&drive_of(&full)))?;
            ws.write_string(row, 5, cat)?;
            ws.write_number_with_format(row, 6, f.size_bytes as f64, &st.count)?;
            ws.write_string(
                row,
                7,
                f.modified_timestamp
                    .map(|t| m.clock.iso(t))
                    .unwrap_or_default(),
            )?;
            ws.write_number_with_format(row, 8, g.copies() as f64, &st.count)?;
            ws.write_number_with_format(row, 9, extra, &st.count)?;
            row += 1;
        }
        next += 1;
    }
    ws.autofilter(0, 0, row.saturating_sub(1).max(1), 9)?;
    Ok((row - 1, next))
}

fn pct(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64 * 1000.0).round() / 10.0
    }
}

fn type_sheet(ws: &mut Worksheet, m: &ReportModel, st: &Styles) -> Result<(), XlsxError> {
    ws.set_name("By Type")?;
    for (c, w) in [28.0, 12.0, 24.0, 22.0, 10.0].into_iter().enumerate() {
        ws.set_column_width(c as u16, w)?;
    }
    for (c, h) in [
        "File type",
        "Groups",
        "Space used by extra copies (bytes)",
        "Space used by extra copies",
        "Share %",
    ]
    .iter()
    .enumerate()
    {
        ws.write_string_with_format(0, c as u16, *h, &st.head)?;
    }
    let mut row = 1;
    for r in &m.by_category {
        ws.write_string(row, 0, r.category.label())?;
        ws.write_number_with_format(row, 1, r.groups as f64, &st.count)?;
        ws.write_number_with_format(row, 2, r.extra_bytes as f64, &st.count)?;
        ws.write_string(row, 3, human_size(r.extra_bytes))?;
        ws.write_number(row, 4, pct(r.extra_bytes, m.extra_bytes))?;
        row += 1;
    }
    ws.write_string_with_format(row, 0, "Total", &st.bold)?;
    ws.write_number_with_format(row, 1, m.groups as f64, &st.count)?;
    ws.write_number_with_format(row, 2, m.extra_bytes as f64, &st.count)?;
    ws.write_string(row, 3, human_size(m.extra_bytes))?;
    ws.write_number(row, 4, if m.extra_bytes == 0 { 0.0 } else { 100.0 })?;
    ws.set_freeze_panes(1, 0)?;
    Ok(())
}

fn location_sheet(ws: &mut Worksheet, m: &ReportModel, st: &Styles) -> Result<(), XlsxError> {
    ws.set_name("By Location")?;
    for (c, w) in [80.0, 12.0, 22.0, 18.0, 10.0].into_iter().enumerate() {
        ws.set_column_width(c as u16, w)?;
    }
    let head = |ws: &mut Worksheet, row: u32, first: &str| -> Result<(), XlsxError> {
        for (c, h) in [first, "Files", "Space (bytes)", "Space", "Share %"]
            .iter()
            .enumerate()
        {
            ws.write_string_with_format(row, c as u16, *h, &st.head)?;
        }
        Ok(())
    };
    head(ws, 0, "Drive or network share (every copy counted)")?;
    let mut row = 1;
    for d in &m.by_drive {
        ws.write_string(row, 0, clean(&d.drive))?;
        ws.write_number_with_format(row, 1, d.files as f64, &st.count)?;
        ws.write_number_with_format(row, 2, d.bytes as f64, &st.count)?;
        ws.write_string(row, 3, human_size(d.bytes))?;
        ws.write_number(row, 4, pct(d.bytes, m.total_bytes))?;
        row += 1;
    }
    ws.write_string_with_format(row, 0, "Total", &st.bold)?;
    ws.write_number_with_format(row, 1, m.total_files as f64, &st.count)?;
    ws.write_number_with_format(row, 2, m.total_bytes as f64, &st.count)?;
    ws.write_string(row, 3, human_size(m.total_bytes))?;
    row += 2;
    head(ws, row, "Top 10 folders (every copy counted)")?;
    row += 1;
    for f in &m.top_folders {
        ws.write_string(row, 0, clean(&f.folder))?;
        ws.write_number_with_format(row, 1, f.files as f64, &st.count)?;
        ws.write_number_with_format(row, 2, f.bytes as f64, &st.count)?;
        ws.write_string(row, 3, human_size(f.bytes))?;
        ws.write_number(row, 4, pct(f.bytes, m.total_bytes))?;
        row += 1;
    }
    Ok(())
}

/// One row per file deleted after the scan (strings and numbers only), oldest first.
fn deleted_sheet(ws: &mut Worksheet, m: &ReportModel, st: &Styles) -> Result<(), XlsxError> {
    ws.set_name("Deleted Files")?;
    let heads = [
        "Date",
        "Full path",
        "Size (bytes)",
        "Method",
        "Result",
        "Kept copy",
        "Hash",
    ];
    let widths = [20.0, 90.0, 16.0, 14.0, 52.0, 90.0, 66.0];
    for (c, (h, w)) in heads.iter().zip(widths).enumerate() {
        ws.set_column_width(c as u16, w)?;
        ws.write_string_with_format(0, c as u16, *h, &st.head)?;
    }
    ws.set_freeze_panes(1, 0)?;
    let mut row = 1u32;
    for d in &m.deletions {
        let when = parse_rfc3339(&d.at_utc)
            .map(|t| m.clock.iso(t))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| d.at_utc.clone());
        ws.write_string(row, 0, clean(&when))?;
        ws.write_string(row, 1, clean(&display_path(&d.path)))?;
        ws.write_number_with_format(row, 2, d.size_bytes as f64, &st.count)?;
        ws.write_string(row, 3, deletion_method_label(d))?;
        ws.write_string(row, 4, deletion_result_label(d))?;
        ws.write_string(row, 5, clean(&display_path(&d.kept_path)))?;
        ws.write_string(row, 6, clean(&d.hash))?;
        row += 1;
    }
    ws.autofilter(0, 0, row.saturating_sub(1).max(1), 6)?;
    Ok(())
}
