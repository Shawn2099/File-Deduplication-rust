//! The short `Summary report.pdf`: its text, its variants and its length.

use crate::model::tests::{group, result, sample};
use crate::*;
use domain::{DeletionCounts, ReportMeta, ScanFacts, ScanResult};

const SHA: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

fn meta(label: &str) -> ReportMeta {
    ReportMeta {
        organisation_label: label.into(),
        unreadable_count: 31,
        skipped_locations: vec![],
        deletions: vec![],
    }
}

fn facts() -> ScanFacts {
    ScanFacts {
        found_groups: 5,
        found_extra_copies: 6,
        found_extra_bytes: 6_025_000_000,
        xlsx_sha256: SHA.into(),
        ..Default::default()
    }
}

fn counts() -> DeletionCounts {
    DeletionCounts {
        recycled: 2,
        permanent: 1,
        by_windows: 1,
        skipped: 3,
        not_attempted: 4,
        rows: 11,
        gone_bytes: 5_000_000,
        ..Default::default()
    }
}

fn model(r: &ScanResult, org: &str, f: &ScanFacts, c: &DeletionCounts) -> SummaryModel {
    SummaryModel::build(r, &meta(org), f, c, true, Clock::UTC)
}

fn render(m: &SummaryModel) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let files = FontFiles::load_from(dir.path()).unwrap();
    pdf::render(m, &files, 1_765_000_000, "test").unwrap()
}

fn pages(bytes: &[u8]) -> usize {
    lopdf::Document::load_mem(bytes).unwrap().get_pages().len()
}

fn text_of(bytes: &[u8]) -> String {
    let doc = lopdf::Document::load_mem(bytes).unwrap();
    let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
    doc.extract_text(&pages).unwrap()
}

/// The text with all white space collapsed, so a wrapped line still matches.
fn flat(bytes: &[u8]) -> String {
    text_of(bytes)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn shows_the_scan_time_totals_counts_hash_and_files() {
    // The live results have fewer groups than were found: the PDF prints the stored totals.
    let mut r = sample();
    r.groups.truncate(2);
    let m = model(&r, "Acme & Co", &facts(), &counts());
    let bytes = render(&m);
    let t = flat(&bytes);
    for want in [
        "Duplicate files summary",
        "Files deleted 4",
        "Duplicate groups found 5",
        "Extra copies 6",
        "Space used by extra copies",
        "Moved to the Recycle Bin 2",
        "Deleted permanently 1",
        "Deleted permanently by Windows 1",
        "Not deleted (skipped) 3",
        "Not reached (stopped) 4",
        "Space no longer used by these copies",
        "Scan result.xlsx",
        "SHA-256",
        SHA,
        "Get-FileHash -Algorithm SHA256",
        "Deletion log.csv",
        "(11 rows)",
        "Keep these report files as they are; work on a copy of the workbook.",
        "until the next scan",
        "supports",
        "D:\\Clients",
        "1,48,320",
    ] {
        assert!(t.contains(want), "missing {want:?} in {t}");
    }
    let lower = t.to_lowercase();
    for bad in ["certifies", "guarantee", "freed", "reclaim", "recoverable"] {
        assert!(!lower.contains(bad), "found {bad}");
    }
    // "certif" appears only in "not a certificate".
    assert_eq!(
        lower.matches("certif").count(),
        lower.matches("not a certificate").count()
    );
}

#[test]
fn has_no_file_paths_from_the_groups() {
    let r = sample();
    let m = model(&r, "Acme & Co", &facts(), &counts());
    let t = flat(&render(&m));
    for g in &r.groups {
        for f in &g.files {
            let p = f.path.to_string_lossy().into_owned();
            assert!(!t.contains(&p), "found {p}");
            assert!(!t.contains(&f.file_name), "found {}", f.file_name);
        }
    }
}

#[test]
fn no_deletions_says_so_and_has_no_csv_line() {
    let r = sample();
    let m = model(&r, "Acme & Co", &facts(), &DeletionCounts::default());
    let bytes = render(&m);
    let t = flat(&bytes);
    assert!(t.contains("No files have been deleted from these results."));
    assert!(t.contains("No deletion log: nothing was deleted."));
    assert!(!t.contains("every file SoleCopy tried"));
    assert!(!t.contains("Moved to the Recycle Bin"));
    assert_eq!(pages(&bytes), 1);
}

#[test]
fn estimated_totals_carry_the_earlier_version_line() {
    let r = sample();
    let f = ScanFacts {
        found_estimated: true,
        ..facts()
    };
    let t = flat(&render(&model(&r, "Acme", &f, &counts())));
    assert!(t.contains(
        "Scan made with an earlier version; files deleted with an earlier version are not listed."
    ));
    let t = flat(&render(&model(&r, "Acme", &facts(), &counts())));
    assert!(!t.contains("earlier version"));
}

#[test]
fn recreated_workbook_says_so() {
    let r = sample();
    let f = ScanFacts {
        xlsx_recreated_at: Some("08 Dec 2026, 10:30".into()),
        ..facts()
    };
    let t = flat(&render(&model(&r, "Acme", &f, &counts())));
    assert!(t.contains("Re-created on 08 Dec 2026, 10:30."), "{t}");
}

#[test]
fn trial_has_banner_note_and_watermark_text() {
    let mut r = sample();
    r.trial_limited = true;
    let m = model(&r, "TRIAL VERSION", &facts(), &counts());
    let t = flat(&render(&m));
    assert!(t.contains("TRIAL VERSION · NOT FOR CLIENT USE"), "{t}");
    assert!(t.contains("TRIAL VERSION: only the first 50 duplicate groups"));
    assert!(t.matches("TRIAL VERSION").count() >= 3);
    let licensed = flat(&render(&model(&r, "Acme", &facts(), &counts())));
    assert!(!licensed.contains("first 50 duplicate groups"));
}

#[test]
fn stays_short_for_200k_groups() {
    let groups: Vec<_> = (0..200_000)
        .map(|i| {
            let a = format!(r"D:\Clients\A\f{i:06}.pdf");
            let b = format!(r"E:\Backup\B\f{i:06}.pdf");
            group(&format!("g{i}"), 1000, &[a.as_str(), b.as_str()])
        })
        .collect();
    let r = result(groups);
    let f = ScanFacts {
        found_groups: 200_000,
        found_extra_copies: 200_000,
        found_extra_bytes: 200_000_000,
        xlsx_sha256: SHA.into(),
        ..Default::default()
    };
    let bytes = render(&model(&r, "Acme & Co", &f, &counts()));
    let n = pages(&bytes);
    assert!((1..=2).contains(&n), "{n} pages");
    assert!(bytes.len() < 200_000, "{} bytes", bytes.len());
}

#[test]
fn second_call_writes_a_numbered_copy_and_keeps_the_first() {
    if FontFiles::load_system().is_err() {
        eprintln!("skipped: Windows fonts not present");
        return;
    }
    let r = sample();
    let m = model(&r, "Acme & Co", &facts(), &counts());
    let dir = tempfile::tempdir().unwrap();
    let p1 = write_summary_pdf(&m, dir.path()).unwrap();
    assert_eq!(p1, dir.path().join("Summary report.pdf"));
    let first = std::fs::read(&p1).unwrap();
    assert!(first.starts_with(b"%PDF"));
    let p2 = write_summary_pdf(&m, dir.path()).unwrap();
    assert_eq!(p2, dir.path().join("Summary report (2).pdf"));
    assert_eq!(std::fs::read(&p1).unwrap(), first);
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "no temp files left: {names:?}");
}

#[test]
fn builds_with_only_bundled_fonts_for_every_script() {
    let names = [
        "\u{0939}\u{093f}\u{0928}\u{094d}\u{0926}\u{0940}",
        "\u{0d2e}\u{0d32}\u{0d2f}\u{0d3e}\u{0d33}\u{0d02}",
        "\u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064a}\u{0629}",
    ];
    let mut r = sample();
    r.scanned_roots = names
        .iter()
        .map(|n| std::path::PathBuf::from(format!(r"D:\{n}")))
        .collect();
    let m = model(
        &r,
        "\u{0d2e}\u{0d32}\u{0d2f}\u{0d3e}\u{0d33}\u{0d02} Noto Test",
        &facts(),
        &counts(),
    );
    let bytes = render(&m);
    assert!(bytes.starts_with(b"%PDF"));
    assert!(bytes.len() > 5_000);
}

fn three_locations() -> ScanResult {
    let mut r = sample();
    r.scanned_roots = [r"D:\Clients", r"E:\Backup", r"C:\Users\Admin\Downloads"]
        .iter()
        .map(std::path::PathBuf::from)
        .collect();
    r
}

fn one_page_check(files: &FontFiles) {
    let r = three_locations();
    let m = model(&r, "Acme & Co", &facts(), &counts());
    let (n, y) = pdf::layout_end(&m, files);
    assert_eq!(n, 1, "pages (y={y})");
    assert!(y < pdf::BODY_BOTTOM - 40.0, "ends too low: {y}");
}

#[test]
fn with_deletions_fits_on_one_page() {
    let dir = tempfile::tempdir().unwrap();
    one_page_check(&FontFiles::load_from(dir.path()).unwrap());
}

#[test]
fn with_deletions_fits_on_one_page_system_fonts() {
    match FontFiles::load_system() {
        Ok(files) => one_page_check(&files),
        Err(_) => eprintln!("skipped: Windows fonts not present"),
    }
}

fn trial_one_page_check(files: &FontFiles) {
    let mut r = three_locations();
    r.trial_limited = true;
    let m = model(&r, "TRIAL VERSION", &facts(), &counts());
    let (n, y) = pdf::layout_end(&m, files);
    assert_eq!(n, 1, "pages (y={y})");
    assert!(y < pdf::BODY_BOTTOM, "ends too low: {y}");
}

#[test]
fn trial_with_deletions_fits_on_one_page() {
    let dir = tempfile::tempdir().unwrap();
    trial_one_page_check(&FontFiles::load_from(dir.path()).unwrap());
}

#[test]
fn trial_with_deletions_fits_on_one_page_system_fonts() {
    match FontFiles::load_system() {
        Ok(files) => trial_one_page_check(&files),
        Err(_) => eprintln!("skipped: Windows fonts not present"),
    }
}

#[test]
fn unc_location_keeps_both_backslashes() {
    let mut r = sample();
    r.scanned_roots = vec![std::path::PathBuf::from(r"\\server\share\x")];
    let t = flat(&render(&model(&r, "Acme", &facts(), &counts())));
    assert!(t.contains(r"\\server\share\x"), "{t}");
}

#[test]
fn closing_never_alone() {
    let mut r = sample();
    r.trial_limited = true;
    r.scanned_roots = (0..8)
        .map(|i| std::path::PathBuf::from(format!(r"D:\Clients\Location number {i}")))
        .collect();
    let mut meta = meta("TRIAL VERSION");
    meta.skipped_locations = (0..6)
        .map(|i| domain::SkippedLocation {
            path: std::path::PathBuf::from(format!(r"F:\Unavailable {i}")),
            reason: "unavailable".into(),
        })
        .collect();
    let all = DeletionCounts {
        recycled: 2,
        permanent: 1,
        by_windows: 1,
        unconfirmed: 1,
        skipped: 3,
        not_attempted: 4,
        rows: 12,
        gone_bytes: 5_000_000,
    };
    let m = SummaryModel::build(&r, &meta, &facts(), &all, true, Clock::UTC);
    let bytes = render(&m);
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    let mut found = false;
    for (no, _) in doc.get_pages() {
        let t = doc.extract_text(&[no]).unwrap();
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.contains("not a certificate") {
            found = true;
            assert!(
                t.contains("Good to know"),
                "closing alone on page {no}: {t}"
            );
        }
    }
    assert!(found);
}
