//! `Scan result.xlsx` (About, Duplicate files, By Type, By Location; `write_scan_workbook`)
//! and, until the report rewrite removes it, the older export (`write_excel`): Summary, Duplicate Groups (one row per file, split into "(2)", "(3)" ... sheets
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
use domain::{display_path, drive_of, human_size, indian};
use rust_xlsxwriter::{
    Color, DocProperties, ExcelDateTime, Format, FormatAlign, ProtectionOptions, Workbook,
    Worksheet, XlsxError,
};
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
    /// Share % columns: one decimal, same right alignment as the counts.
    percent: Format,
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
        percent: Format::new()
            .set_num_format("0.0")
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
        let (rows, after) =
            groups_sheet(ws, model, next, rows_per_sheet, &st, false).map_err(err)?;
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
    ws.write_string_with_format(0, 0, "SoleCopy - Duplicate Files Report", &st.title)?;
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
    with_hash: bool,
) -> Result<(u32, usize), XlsxError> {
    let mut heads = vec![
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
    let mut widths = vec![10.0, 14.0, 36.0, 90.0, 18.0, 20.0, 16.0, 20.0, 9.0, 28.0];
    if with_hash {
        heads.push("Hash (BLAKE3)");
        widths.push(66.0);
    }
    let last_col = heads.len() as u16 - 1;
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
            if with_hash {
                ws.write_string(row, 10, clean(&g.hash))?;
            }
            row += 1;
        }
        next += 1;
    }
    ws.autofilter(0, 0, row.saturating_sub(1).max(1), last_col)?;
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
        ws.write_number_with_format(row, 4, pct(r.extra_bytes, m.extra_bytes), &st.percent)?;
        row += 1;
    }
    ws.write_string_with_format(row, 0, "Total", &st.bold)?;
    ws.write_number_with_format(row, 1, m.groups as f64, &st.count)?;
    ws.write_number_with_format(row, 2, m.extra_bytes as f64, &st.count)?;
    ws.write_string(row, 3, human_size(m.extra_bytes))?;
    ws.write_number_with_format(
        row,
        4,
        if m.extra_bytes == 0 { 0.0 } else { 100.0 },
        &st.percent,
    )?;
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
        ws.write_number_with_format(row, 4, pct(d.bytes, m.total_bytes), &st.percent)?;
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
        ws.write_number_with_format(row, 4, pct(f.bytes, m.total_bytes), &st.percent)?;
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

// ---------------------------------------------------------------------------
// Scan result.xlsx
// ---------------------------------------------------------------------------

/// Sheet protection with no password. AutoFilter, selecting and column widths stay allowed;
/// everything else is refused, so the workbook cannot be changed by accident.
fn protect(ws: &mut Worksheet) {
    ws.protect_with_options(&ProtectionOptions {
        use_autofilter: true,
        select_locked_cells: true,
        select_unlocked_cells: true,
        format_columns: true,
        ..Default::default()
    });
}

pub fn write_scan_workbook(model: &ReportModel, path: &Path) -> Result<ExcelStats, String> {
    write_scan_workbook_with_limit(model, path, ROWS_PER_SHEET)
}

/// The scan-time workbook: About, Duplicate files (split into "(2)", "(3)" ... sheets without
/// ever splitting a group), By Type and By Location. Nothing about files deleted afterwards.
pub(crate) fn write_scan_workbook_with_limit(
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
    wb.read_only_recommended();
    // The same data gives the same document date (the scan finish time).
    let mut props = DocProperties::new()
        .set_title("SoleCopy scan result")
        .set_author("SoleCopy")
        .set_company(company(model));
    if let Some(created) = model.scan_unix.and_then(utc_excel_time) {
        props = props.set_creation_datetime(&created);
    }
    wb.set_properties(&props);

    // About comes first but needs the sheet names, so it is filled in at the end.
    wb.add_worksheet().set_name("About").map_err(err)?;

    let mut stats = ExcelStats::default();
    let mut names: Vec<String> = Vec::new();
    let mut next = 0usize;
    loop {
        let ws = wb.add_worksheet_with_constant_memory().map_err(err)?;
        let name = if names.is_empty() {
            "Duplicate files".to_string()
        } else {
            format!("Duplicate files ({})", names.len() + 1)
        };
        ws.set_name(&name).map_err(err)?;
        let (rows, after) =
            groups_sheet(ws, model, next, rows_per_sheet, &st, true).map_err(err)?;
        protect(ws);
        names.push(name);
        stats.group_sheet_rows.push(rows);
        next = after;
        if next >= model.order.len() {
            break;
        }
    }

    let ws = wb.add_worksheet();
    type_sheet(ws, model, &st).map_err(err)?;
    protect(ws);
    let ws = wb.add_worksheet();
    location_sheet(ws, model, &st).map_err(err)?;
    protect(ws);

    let about = wb.worksheet_from_index(0).map_err(err)?;
    about_sheet(about, model, &st, &names, &stats.group_sheet_rows).map_err(err)?;
    protect(about);

    wb.save(path).map_err(err)?;
    Ok(stats)
}

/// The licensed organisation, else "SoleCopy" (not the trial label).
fn company<'a>(m: &'a ReportModel<'_>) -> &'a str {
    let org = m.organisation.trim();
    if org.is_empty() || org == domain::TRIAL_REPORT_LABEL {
        "SoleCopy"
    } else {
        org
    }
}

fn utc_excel_time(unix: i64) -> Option<ExcelDateTime> {
    let t = time::OffsetDateTime::from_unix_timestamp(unix).ok()?;
    ExcelDateTime::from_ymd(t.year().try_into().ok()?, t.month() as u8, t.day())
        .ok()?
        .and_hms(t.hour().into(), t.minute(), t.second())
        .ok()
}

/// One label / text row on the About sheet.
fn put_text(
    ws: &mut Worksheet,
    st: &Styles,
    row: &mut u32,
    label: &str,
    value: &str,
) -> Result<(), XlsxError> {
    ws.write_string_with_format(*row, 0, label, &st.label)?;
    ws.write_string_with_format(*row, 1, clean(value), &st.wrap)?;
    *row += 1;
    Ok(())
}

/// One label / number row on the About sheet.
fn put_num(
    ws: &mut Worksheet,
    st: &Styles,
    row: &mut u32,
    label: &str,
    v: u64,
) -> Result<(), XlsxError> {
    ws.write_string_with_format(*row, 0, label, &st.label)?;
    ws.write_number_with_format(*row, 1, v as f64, &st.count)?;
    *row += 1;
    Ok(())
}

fn about_sheet(
    ws: &mut Worksheet,
    m: &ReportModel,
    st: &Styles,
    sheet_names: &[String],
    sheet_rows: &[u32],
) -> Result<(), XlsxError> {
    ws.set_column_width(0, 36)?;
    ws.set_column_width(1, 90)?;
    ws.write_string_with_format(0, 0, "SoleCopy - Scan result", &st.title)?;
    let row = &mut 2u32;
    let org = if m.organisation.is_empty() {
        "TRIAL VERSION"
    } else {
        &m.organisation
    };
    put_text(ws, st, row, "Prepared for", org)?;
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
    put_text(ws, st, row, "Scan finished", &when)?;
    put_text(ws, st, row, "Locations scanned", &m.locations.join("; "))?;
    put_text(ws, st, row, "Not scanned", &m.not_scanned_text())?;
    *row += 1;
    put_num(ws, st, row, "Files scanned", m.files_scanned)?;
    put_num(ws, st, row, "Duplicate groups", m.facts.found_groups)?;
    put_num(ws, st, row, "Extra copies", m.facts.found_extra_copies)?;
    put_num(
        ws,
        st,
        row,
        "Space used by extra copies (bytes)",
        m.facts.found_extra_bytes,
    )?;
    put_text(
        ws,
        st,
        row,
        "Space used by extra copies",
        &human_size(m.facts.found_extra_bytes),
    )?;
    *row += 1;
    let holders: Vec<String> = sheet_names
        .iter()
        .zip(sheet_rows)
        .map(|(n, r)| format!("{n} ({} rows)", indian(u64::from(*r))))
        .collect();
    put_text(ws, st, row, "File rows are on", &holders.join("; "))?;
    put_text(ws, st, row, "SoleCopy version", &m.app_version)?;
    *row += 1;
    put_text(
        ws,
        st,
        row,
        "About this workbook",
        "This workbook shows the duplicate files found when the scan finished. SoleCopy does \
         not change it after deletions; see Deletion log.csv in the same folder.",
    )?;
    put_text(
        ws,
        st,
        row,
        "Protection",
        "The sheets are protected against accidental changes (no password).",
    )?;
    if m.trial_limited {
        put_text(
            ws,
            st,
            row,
            "Trial results",
            "TRIAL VERSION: first 50 duplicate groups only (A\u{2013}Z by file name). Every \
             figure covers those groups only.",
        )?;
    }
    if m.facts.found_estimated {
        put_text(
            ws,
            st,
            row,
            "Earlier version",
            "Scan made with an earlier version; files deleted with an earlier version are not listed.",
        )?;
    }
    if let Some(on) = &m.facts.xlsx_recreated_at {
        put_text(
            ws,
            st,
            row,
            "Re-created",
            &format!("Re-created on {on} from SoleCopy's copy of the scan."),
        )?;
    }
    Ok(())
}
