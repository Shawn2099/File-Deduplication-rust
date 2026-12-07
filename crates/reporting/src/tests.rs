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
        deletions: vec![],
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

#[test]
fn pdf_builds_with_only_bundled_fonts() {
    let dir = tempfile::tempdir().unwrap();
    let files = FontFiles::load_from(dir.path()).unwrap();
    let names = [
        "Report.pdf",
        "\u{0939}\u{093f}\u{0928}\u{094d}\u{0926}\u{0940}.docx",
        "\u{09ac}\u{09be}\u{0982}\u{09b2}\u{09be}.txt",
        "\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}.txt",
        "\u{0c24}\u{0c46}\u{0c32}\u{0c41}\u{0c17}\u{0c41}.txt",
        "\u{0c95}\u{0ca8}\u{0ccd}\u{0ca8}\u{0ca1}.txt",
        "\u{0d2e}\u{0d32}\u{0d2f}\u{0d3e}\u{0d33}\u{0d02}.txt",
        "\u{0a97}\u{0ac1}\u{0a9c}\u{0ab0}\u{0abe}\u{0aa4}\u{0ac0}.txt",
        "\u{0a2a}\u{0a70}\u{0a1c}\u{0a3e}\u{0a2c}\u{0a40}.txt",
        "\u{0b13}\u{0b21}\u{0b3c}\u{0b3f}\u{0b06}.txt",
        "\u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064a}\u{0629}.txt",
        "\u{05e2}\u{05d1}\u{05e8}\u{05d9}\u{05ea}.txt",
    ];
    let groups: Vec<DuplicateGroup> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let a = format!(r"D:\A\{n}");
            let b = format!(r"E:\B\{n}");
            group(&format!("g{i}"), 1000 + i as u64, &[a.as_str(), b.as_str()])
        })
        .collect();
    let r = result(groups);
    let m = ReportModel::build(&r, &meta("Noto Test"), Clock::UTC);
    let bytes = pdf::render(&m, &files, 1_765_000_000, "test").unwrap();
    assert!(bytes.starts_with(b"%PDF"));
    assert!(bytes.len() > 5_000);
}

fn dels() -> Vec<domain::DeletionRecord> {
    let rec = |at: &str, path: &str, result: &str| domain::DeletionRecord {
        at_utc: at.into(),
        path: path.into(),
        size_bytes: 1500,
        hash: "abc123".into(),
        kept_path: r"D:\Keep\a.pdf".into(),
        method: if result == "recycled" {
            "recycle".into()
        } else {
            "permanent".into()
        },
        result: result.into(),
        ..Default::default()
    };
    vec![
        rec("2026-12-06T10:00:00Z", r"E:\Dup\=1+1.pdf", "recycled"),
        rec("2026-12-06T10:00:01Z", r"E:\Dup\+SUM(A1).pdf", "deleted"),
        rec(
            "2026-12-06T10:00:02Z",
            r"E:\Dup\@cmd.pdf",
            "deleted_permanently_by_windows",
        ),
        rec("2026-12-06T10:00:03Z", r"E:\Dup\b.pdf", "recycled"),
    ]
}

fn meta_with_deletions() -> ReportMeta {
    ReportMeta {
        deletions: dels(),
        ..meta("Acme & Co")
    }
}

#[test]
fn unconfirmed_deletions_are_not_permanent() {
    let mut meta = meta_with_deletions();
    meta.deletions.push(domain::DeletionRecord {
        result: "deleted_unconfirmed".into(),
        method: "recycle".into(),
        ..dels().remove(0)
    });
    let r = sample();
    let m = ReportModel::build(&r, &meta, Clock::UTC);
    assert_eq!(m.deleted_permanent, 2);
    assert_eq!(m.deleted_unconfirmed, 1);
    assert_eq!(
        m.deleted_line().unwrap(),
        "Files deleted after the scan: 5 (Recycle Bin: 2, permanent: 2, not confirmed: 1)"
    );
    let d = &meta.deletions[4];
    assert_eq!(
        crate::model::deletion_method_label(d),
        "Recycle Bin (not confirmed)"
    );
    assert!(crate::model::deletion_result_label(d).contains("check the Recycle Bin"));
}

#[test]
fn deletion_counts_and_summary_line() {
    let r = sample();
    let m = ReportModel::build(&r, &meta_with_deletions(), Clock::UTC);
    assert_eq!(m.deletions, dels());
    assert_eq!(m.deleted_recycled, 2);
    assert_eq!(m.deleted_permanent, 2);
    assert_eq!(m.deleted_by_windows, 1);
    assert_eq!(
        m.deleted_line().unwrap(),
        "Files deleted after the scan: 4 (Recycle Bin: 2, permanent: 2)"
    );
    // The group figures are untouched by the record.
    let plain = ReportModel::build(&r, &meta("Acme & Co"), Clock::UTC);
    assert_eq!(plain.deleted_line(), None);
    assert_eq!((plain.groups, plain.extra_bytes), (m.groups, m.extra_bytes));
}

#[test]
fn excel_without_deletions_has_no_deleted_sheet() {
    let r = sample();
    let m = ReportModel::build(&r, &meta("T"), Clock::UTC);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("n.xlsx");
    write_excel(&m, &path).unwrap();
    let mut wb: Xlsx<_> = open_workbook(&path).unwrap();
    assert!(!wb.sheet_names().contains(&"Deleted Files".to_string()));
    let summary = wb.worksheet_range("Summary").unwrap();
    assert!(!summary
        .rows()
        .any(|r| r[0].to_string().contains("deleted after the scan")));
}

#[test]
fn excel_deleted_sheet_matches_the_records_as_text() {
    let r = sample();
    let m = ReportModel::build(&r, &meta_with_deletions(), Clock::UTC);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.xlsx");
    write_excel(&m, &path).unwrap();
    let mut wb: Xlsx<_> = open_workbook(&path).unwrap();
    assert_eq!(wb.sheet_names().last().unwrap(), "Deleted Files");
    let sheet = wb.worksheet_range("Deleted Files").unwrap();
    let rows: Vec<_> = sheet.rows().collect();
    assert_eq!(rows.len(), 1 + dels().len());
    let heads: Vec<String> = rows[0].iter().map(|c| c.to_string()).collect();
    assert_eq!(
        heads,
        [
            "Date",
            "Full path",
            "Size (bytes)",
            "Method",
            "Result",
            "Kept copy",
            "Hash"
        ]
    );
    for (row, d) in rows.iter().skip(1).zip(dels()) {
        assert_eq!(row[1], Data::String(d.path.clone()));
        assert_eq!(num(&row[2]) as u64, d.size_bytes);
        assert_eq!(row[5], Data::String(d.kept_path.clone()));
        assert_eq!(row[6], Data::String(d.hash.clone()));
        for c in [0, 1, 3, 4, 5, 6] {
            assert!(matches!(row[c], Data::String(_)), "column {c} not text");
        }
    }
    assert_eq!(rows[1][0], Data::String("2026-12-06 10:00:00".into()));
    assert_eq!(rows[3][3], Data::String("Permanent".into()));
    assert_eq!(rows[1][3], Data::String("Recycle Bin".into()));
    // The formula-like names are plain text and nothing is a formula.
    let formulas = wb.worksheet_formula("Deleted Files").unwrap();
    assert!(formulas.rows().all(|r| r.iter().all(|c| c.is_empty())));
    // Summary line.
    let summary = wb.worksheet_range("Summary").unwrap();
    let line = summary
        .rows()
        .find(|r| r[0] == Data::String("Files deleted after the scan".into()))
        .expect("summary line");
    assert_eq!(
        line[1],
        Data::String("4 (Recycle Bin: 2, permanent: 2)".into())
    );
}

fn pdf_text(bytes: &[u8]) -> String {
    let doc = lopdf::Document::load_mem(bytes).unwrap();
    let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
    doc.extract_text(&pages).unwrap()
}

fn render_bundled(m: &ReportModel) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let files = FontFiles::load_from(dir.path()).unwrap();
    pdf::render(m, &files, 1_765_000_000, "test").unwrap()
}

#[test]
fn pdf_without_deletions_keeps_the_old_closing_note() {
    let r = sample();
    let m = ReportModel::build(&r, &meta("Acme & Co"), Clock::UTC);
    let text = pdf_text(&render_bundled(&m));
    assert!(
        text.contains("did not change, move or delete anything"),
        "{text}"
    );
    assert!(!text.contains("Files deleted after the scan"));
}

#[test]
fn pdf_with_deletions_has_the_section_and_a_truthful_note() {
    let r = sample();
    let m = ReportModel::build(&r, &meta_with_deletions(), Clock::UTC);
    let text = pdf_text(&render_bundled(&m));
    assert!(text.contains("Files deleted after the scan"), "{text}");
    assert!(text.contains("Recycle Bin: 2, permanent: 2"));
    assert!(text.contains("Figures describe the results after these deletions."));
    assert!(text.contains("supports"));
    assert!(!text.contains("did not change, move or delete anything"));
    for bad in ["certifies", "guarantee", "freed", "reclaim"] {
        assert!(!text.to_lowercase().contains(bad), "found {bad}");
    }
    // "certif" appears only in "not a certificate".
    let lower = text.to_lowercase();
    assert_eq!(
        lower.matches("certif").count(),
        lower.matches("not a certificate").count()
    );
}
