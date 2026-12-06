use crate::model::tests::{group, result, sample};
use crate::*;
use calamine::{open_workbook, Data, Reader, Xlsx};
use domain::{DuplicateGroup, ReportFormat, ReportMeta};
use std::time::Instant;

fn meta(label: &str) -> ReportMeta {
    ReportMeta {
        organisation_label: label.into(),
        unreadable_count: 4,
        skipped_locations: vec![],
    }
}

fn num(d: &Data) -> f64 {
    match d {
        Data::Float(f) => *f,
        Data::Int(i) => *i as f64,
        other => panic!("not a number: {other:?}"),
    }
}

fn synthetic(groups: usize, copies: usize) -> domain::ScanResult {
    let gs: Vec<DuplicateGroup> = (0..groups)
        .map(|i| {
            let paths: Vec<String> = (0..copies)
                .map(|c| format!(r"D:\Clients\C{}\f{:06}.pdf", c, i))
                .collect();
            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            group(
                &format!("grp-{i:06}"),
                1000 + (i as u64 % 977) * 1024,
                &refs,
            )
        })
        .collect();
    result(gs)
}

#[test]
fn excel_totals_match_the_model() {
    let r = sample();
    let m = ReportModel::build(&r, &meta("Acme & Co"), Clock::UTC);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("r.xlsx");
    export_model(&m, ReportFormat::Excel, &path, 1).unwrap();

    let mut wb: Xlsx<_> = open_workbook(&path).unwrap();
    assert_eq!(
        wb.sheet_names(),
        vec!["Summary", "Duplicate Groups", "By Type", "By Location"]
    );
    let summary = wb.worksheet_range("Summary").unwrap();
    let find = |label: &str| -> f64 {
        summary
            .rows()
            .find(|r| r[0] == Data::String(label.into()))
            .map(|r| num(&r[1]))
            .unwrap_or_else(|| panic!("no row {label}"))
    };
    assert_eq!(find("Files scanned") as u64, m.files_scanned);
    assert_eq!(find("Files with Duplicates") as u64, m.groups);
    assert_eq!(find("Extra Copies Found") as u64, m.extra_copies);
    assert_eq!(
        find("Space Used by Extra Copies (bytes)") as u64,
        m.extra_bytes
    );

    // One row per file; the per-group extra space adds back up to the same total.
    let sheet = wb.worksheet_range("Duplicate Groups").unwrap();
    let rows: Vec<_> = sheet.rows().skip(1).collect();
    assert_eq!(rows.len() as u64, m.total_files);
    let mut extra = 0.0;
    let mut last = String::new();
    for row in &rows {
        let id = row[1].to_string();
        if id != last {
            extra += num(&row[9]);
            last = id;
        }
    }
    assert_eq!(extra as u64, m.extra_bytes);

    let types = wb.worksheet_range("By Type").unwrap();
    let total = types.rows().next_back().unwrap();
    assert_eq!(total[0], Data::String("Total".into()));
    assert_eq!(num(&total[1]) as u64, m.groups);
    assert_eq!(num(&total[2]) as u64, m.extra_bytes);
    let cat_sum: f64 = types
        .rows()
        .skip(1)
        .filter(|r| r[0] != Data::String("Total".into()))
        .map(|r| num(&r[2]))
        .sum();
    assert_eq!(cat_sum as u64, m.extra_bytes);
}

#[test]
fn formula_like_names_stay_plain_text() {
    let names = ["=1+1", "+SUM(A1)", "-2+3", "@cmd", r#"=HYPERLINK("x","y")"#];
    let groups: Vec<DuplicateGroup> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let a = format!(r"D:\x\{n}");
            let b = format!(r"E:\y\{n}");
            group(&format!("g{i}"), 100, &[a.as_str(), b.as_str()])
        })
        .collect();
    let r = result(groups);
    let m = ReportModel::build(&r, &meta("T"), Clock::UTC);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f.xlsx");
    write_excel(&m, &path).unwrap();
    let mut wb: Xlsx<_> = open_workbook(&path).unwrap();
    let sheet = wb.worksheet_range("Duplicate Groups").unwrap();
    let seen: Vec<String> = sheet.rows().skip(1).map(|r| r[2].to_string()).collect();
    for n in names {
        assert!(seen.iter().any(|s| s == n), "{n} not kept as text");
    }
    for row in sheet.rows().skip(1) {
        assert!(
            matches!(row[2], Data::String(_)),
            "name cell is not a string"
        );
    }
    // No cell anywhere is a formula.
    let formulas = wb.worksheet_formula("Duplicate Groups").unwrap();
    assert!(formulas.rows().all(|r| r.iter().all(|c| c.is_empty())));
}

#[test]
fn groups_are_never_split_across_sheets() {
    let r = synthetic(10, 3); // 30 rows
    let m = ReportModel::build(&r, &meta("T"), Clock::UTC);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.xlsx");
    let stats = excel::write_excel_with_limit(&m, &path, 10).unwrap();
    assert_eq!(stats.group_sheet_rows, vec![9, 9, 9, 3]);
    let mut wb: Xlsx<_> = open_workbook(&path).unwrap();
    assert!(wb
        .sheet_names()
        .contains(&"Duplicate Groups (2)".to_string()));
    let mut total = 0;
    for name in [
        "Duplicate Groups",
        "Duplicate Groups (2)",
        "Duplicate Groups (3)",
        "Duplicate Groups (4)",
    ] {
        let s = wb.worksheet_range(name).unwrap();
        let rows: Vec<_> = s.rows().skip(1).collect();
        assert_eq!(rows.len() % 3, 0, "{name} split a group");
        total += rows.len();
    }
    assert_eq!(total, 30);
}

#[test]
fn read_only_target_gives_a_clear_error_and_keeps_the_file() {
    let r = sample();
    let m = ReportModel::build(&r, &meta("T"), Clock::UTC);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ro.xlsx");
    std::fs::write(&path, b"old").unwrap();
    let mut perm = std::fs::metadata(&path).unwrap().permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&path, perm.clone()).unwrap();
    let err = export_model(&m, ReportFormat::Excel, &path, 1).unwrap_err();
    assert_eq!(err, ERR_READ_ONLY);
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    std::fs::set_permissions(&path, perm).unwrap();
    // No temp file is left behind.
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(left.len(), 1);
}

#[test]
fn pdf_is_written_for_licensed_and_trial() {
    if FontFiles::load_system().is_err() {
        eprintln!("skipped: Windows fonts not present");
        return;
    }
    let mut r = sample();
    r.trial_limited = true;
    for label in ["Sri Lakshmi & Associates", "TRIAL VERSION"] {
        let m = ReportModel::build(&r, &meta(label), Clock::UTC);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r.pdf");
        export_model(&m, ReportFormat::Pdf, &path, 1_765_000_000).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        assert!(bytes.len() > 5_000);
    }
}

#[test]
fn page_estimate_is_in_the_right_range() {
    // 3 copies each, ~60-character paths.
    let est = estimate_pages(1000, 3000, 3000 * 60);
    assert!((60..=110).contains(&est), "{est}");
    assert_eq!(estimate_pages(0, 0, 0), 2);
}

#[test]
fn excel_200k_rows_timing() {
    let r = synthetic(100_000, 2);
    let m = ReportModel::build(&r, &meta("T"), Clock::UTC);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.xlsx");
    let t = Instant::now();
    write_excel(&m, &path).unwrap();
    let secs = t.elapsed().as_secs_f64();
    eprintln!(
        "EXCEL 200,000 rows: {secs:.2}s, {} bytes",
        std::fs::metadata(&path).unwrap().len()
    );
    assert!(secs < 20.0, "too slow: {secs}");
}

#[test]
#[ignore = "slow: 1,000,000+ rows"]
fn excel_million_row_split() {
    let r = synthetic(500_500, 2); // 1,001,000 rows
    let m = ReportModel::build(&r, &meta("T"), Clock::UTC);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("huge.xlsx");
    let t = Instant::now();
    let stats = write_excel(&m, &path).unwrap();
    eprintln!(
        "EXCEL 1,001,000 rows: {:.1}s, sheets {:?}",
        t.elapsed().as_secs_f64(),
        stats.group_sheet_rows
    );
    assert_eq!(stats.group_sheet_rows.len(), 2);
    assert_eq!(stats.group_sheet_rows.iter().sum::<u32>(), 1_001_000);
    assert!(stats.group_sheet_rows[0] <= 1_000_000);
}
