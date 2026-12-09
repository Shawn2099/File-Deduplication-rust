//! Tests for `Scan result.xlsx` (`write_scan_result`) and the scan folder helpers.

use crate::folder::{
    check_writable, claim_scan_folder, folder_state, scan_folder_name, unique_file, FolderState,
    Fs, WriteProblem,
};
use crate::model::tests::{group, result, sample};
use crate::*;
use calamine::{open_workbook, Data, Reader, Xlsx};
use domain::{DuplicateGroup, ReportMeta, ScanFacts};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

fn meta(label: &str) -> ReportMeta {
    ReportMeta {
        organisation_label: label.into(),
        unreadable_count: 4,
        skipped_locations: vec![],
        deletions: vec![],
    }
}

fn facts() -> ScanFacts {
    ScanFacts {
        found_groups: 5,
        found_extra_copies: 6,
        found_extra_bytes: 6_000_000_000,
        ..Default::default()
    }
}

fn about_value(wb: &mut Xlsx<std::io::BufReader<std::fs::File>>, label: &str) -> Option<Data> {
    let about = wb.worksheet_range("About").unwrap();
    let found = about
        .rows()
        .find(|r| r[0] == Data::String(label.into()))
        .map(|r| r[1].clone());
    found
}

fn write(r: &domain::ScanResult, org: &str, f: ScanFacts, dir: &Path) -> ScanResultFile {
    let m = ReportModel::build(r, &meta(org), Clock::UTC).with_scan_facts(f, "0.9.4");
    write_scan_result(&m, dir).unwrap()
}

#[test]
fn about_and_sheets_match_the_model() {
    let r = sample();
    let dir = tempfile::tempdir().unwrap();
    let file = write(&r, "Acme & Co", facts(), dir.path());
    assert_eq!(file.path, dir.path().join("Scan result.xlsx"));

    let mut wb: Xlsx<_> = open_workbook(&file.path).unwrap();
    assert_eq!(
        wb.sheet_names(),
        vec!["About", "Duplicate files", "By Type", "By Location"]
    );
    assert!(!wb.sheet_names().iter().any(|n| n.contains("Deleted")));
    let num = |d: Data| match d {
        Data::Float(f) => f,
        Data::Int(i) => i as f64,
        other => panic!("not a number: {other:?}"),
    };
    assert_eq!(
        about_value(&mut wb, "Prepared for"),
        Some(Data::String("Acme & Co".into()))
    );
    assert_eq!(
        num(about_value(&mut wb, "Files scanned").unwrap()),
        148_320.0
    );
    assert_eq!(num(about_value(&mut wb, "Duplicate groups").unwrap()), 5.0);
    assert_eq!(num(about_value(&mut wb, "Extra copies").unwrap()), 6.0);
    assert_eq!(
        num(about_value(&mut wb, "Space used by extra copies (bytes)").unwrap()),
        6_000_000_000.0
    );
    assert_eq!(
        about_value(&mut wb, "SoleCopy version"),
        Some(Data::String("0.9.4".into()))
    );
    let finished = about_value(&mut wb, "Scan finished").unwrap().to_string();
    assert!(finished.starts_with("6 Dec 2026, 09:02"), "{finished}");
    assert!(about_value(&mut wb, "Locations scanned")
        .unwrap()
        .to_string()
        .contains(r"D:\Clients"));
    // Not trial, not estimated, not re-created: those lines are absent.
    assert_eq!(about_value(&mut wb, "Trial results"), None);
    assert_eq!(about_value(&mut wb, "Earlier version"), None);
    assert_eq!(about_value(&mut wb, "Re-created"), None);
    assert!(about_value(&mut wb, "About this workbook")
        .unwrap()
        .to_string()
        .contains("Deletion log.csv"));

    // The group sheet has the Hash column and one row per file.
    let sheet = wb.worksheet_range("Duplicate files").unwrap();
    let head: Vec<String> = sheet
        .rows()
        .next()
        .unwrap()
        .iter()
        .map(|c| c.to_string())
        .collect();
    assert_eq!(head.last().unwrap(), "Hash (BLAKE3)");
    assert_eq!(sheet.rows().skip(1).count(), 11);
}

#[test]
fn trial_estimated_and_recreated_lines_appear_only_when_they_apply() {
    let mut r = sample();
    r.trial_limited = true;
    let dir = tempfile::tempdir().unwrap();
    let f = ScanFacts {
        found_estimated: true,
        xlsx_recreated_at: Some("8 Dec 2026".into()),
        ..facts()
    };
    let file = write(&r, "TRIAL VERSION", f, dir.path());
    let mut wb: Xlsx<_> = open_workbook(&file.path).unwrap();
    let trial = about_value(&mut wb, "Trial results").unwrap().to_string();
    assert!(trial.contains("first 50 duplicate groups only"), "{trial}");
    assert!(about_value(&mut wb, "Earlier version")
        .unwrap()
        .to_string()
        .contains("with an earlier version are not listed"));
    assert!(about_value(&mut wb, "Re-created")
        .unwrap()
        .to_string()
        .contains("8 Dec 2026"));
}

#[test]
fn formula_like_names_stay_text_and_the_hash_is_written() {
    let names = ["=1+1", "+SUM(A1)", "-2+3", "@cmd", r#"=HYPERLINK("x","y")"#];
    let groups: Vec<DuplicateGroup> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let a = format!(r"D:\x\{n}");
            let b = format!(r"E:\y\{n}");
            group(&format!("g{i}"), 100, &[a.as_str(), b.as_str()]).with_hash("deadbeef")
        })
        .collect();
    let r = result(groups);
    let dir = tempfile::tempdir().unwrap();
    let file = write(&r, "T", facts(), dir.path());
    let mut wb: Xlsx<_> = open_workbook(&file.path).unwrap();
    let sheet = wb.worksheet_range("Duplicate files").unwrap();
    for row in sheet.rows().skip(1) {
        assert!(matches!(row[2], Data::String(_)), "name is not a string");
        assert_eq!(row[10], Data::String("deadbeef".into()));
    }
    let seen: Vec<String> = sheet.rows().skip(1).map(|r| r[2].to_string()).collect();
    for n in names {
        assert!(seen.iter().any(|s| s == n), "{n} not kept as text");
    }
    for name in ["About", "Duplicate files", "By Type", "By Location"] {
        let formulas = wb.worksheet_formula(name).unwrap();
        assert!(formulas.rows().all(|r| r.iter().all(|c| c.is_empty())));
    }
}

#[test]
fn groups_are_never_split_and_extra_sheets_are_named() {
    let groups: Vec<DuplicateGroup> = (0..10)
        .map(|i| {
            let paths: Vec<String> = (0..3)
                .map(|c| format!(r"D:\Clients\C{c}\f{i:06}.pdf"))
                .collect();
            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            group(&format!("g{i}"), 1000 + i as u64, &refs)
        })
        .collect();
    let r = result(groups);
    let m = ReportModel::build(&r, &meta("T"), Clock::UTC).with_scan_facts(facts(), "0.9.4");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.xlsx");
    let stats = excel::write_scan_workbook_with_limit(&m, &path, 10).unwrap();
    assert_eq!(stats.group_sheet_rows, vec![9, 9, 9, 3]);
    let mut wb: Xlsx<_> = open_workbook(&path).unwrap();
    let names = wb.sheet_names();
    for n in [
        "Duplicate files",
        "Duplicate files (2)",
        "Duplicate files (3)",
        "Duplicate files (4)",
    ] {
        assert!(names.contains(&n.to_string()), "{n}");
        let rows = wb.worksheet_range(n).unwrap().rows().skip(1).count();
        assert_eq!(rows % 3, 0, "{n} split a group");
    }
    let holders = about_value(&mut wb, "File rows are on")
        .unwrap()
        .to_string();
    assert!(
        holders.contains("Duplicate files (4) (3 rows)"),
        "{holders}"
    );
}

#[test]
fn every_sheet_is_protected_and_read_only_is_recommended() {
    let r = sample();
    let dir = tempfile::tempdir().unwrap();
    let file = write(&r, "T", facts(), dir.path());
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&file.path).unwrap()).unwrap();
    let mut read = |name: &str| -> String {
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    };
    let workbook = read("xl/workbook.xml");
    assert!(
        workbook.contains(r#"readOnlyRecommended="1""#),
        "{workbook}"
    );
    // About, Duplicate files (constant memory), By Type, By Location.
    for n in 1..=4 {
        let xml = read(&format!("xl/worksheets/sheet{n}.xml"));
        let tag = xml
            .find("<sheetProtection")
            .unwrap_or_else(|| panic!("sheet{n} is not protected"));
        let end = xml[tag..].find("/>").unwrap();
        let attrs = &xml[tag..tag + end];
        assert!(attrs.contains(r#"sheet="1""#), "sheet{n}: {attrs}");
        assert!(attrs.contains(r#"autoFilter="0""#), "sheet{n}: {attrs}");
        assert!(!attrs.contains("password"), "sheet{n}: {attrs}");
    }
    // The group sheet still has its AutoFilter.
    assert!(read("xl/worksheets/sheet2.xml").contains("<autoFilter"));
}

#[test]
fn document_properties_and_share_format_are_set() {
    let r = sample();
    let dir = tempfile::tempdir().unwrap();
    for (org, company) in [("T", "T"), ("TRIAL VERSION", "SoleCopy")] {
        let sub = dir.path().join(company);
        std::fs::create_dir(&sub).unwrap();
        let file = write(&r, org, facts(), &sub);
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&file.path).unwrap()).unwrap();
        let mut read = |name: &str| -> String {
            let mut s = String::new();
            zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
            s
        };
        let core = read("docProps/core.xml");
        assert!(
            core.contains("<dc:title>SoleCopy scan result</dc:title>"),
            "{core}"
        );
        assert!(core.contains("<dc:creator>SoleCopy</dc:creator>"), "{core}");
        let app = read("docProps/app.xml");
        assert!(
            app.contains(&format!("<Company>{company}</Company>")),
            "{app}"
        );
        // The Share % columns carry an explicit number format, and so do the counts.
        let styles = read("xl/styles.xml");
        assert!(styles.contains(r#"formatCode="0.0""#), "{styles}");
        assert!(styles.contains("[&gt;=10000000]"), "{styles}");
    }
}

#[test]
fn write_scan_result_hashes_sets_read_only_and_never_overwrites() {
    let r = sample();
    let dir = tempfile::tempdir().unwrap();
    let file = write(&r, "T", facts(), dir.path());
    let bytes = std::fs::read(&file.path).unwrap();
    let independent: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(file.sha256, independent);
    assert!(std::fs::metadata(&file.path)
        .unwrap()
        .permissions()
        .readonly());
    // No temporary file is left.
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, vec!["Scan result.xlsx".to_string()]);

    // A second write is refused and the first file is untouched.
    let m = ReportModel::build(&r, &meta("Other"), Clock::UTC).with_scan_facts(facts(), "0.9.4");
    assert_eq!(write_scan_result(&m, dir.path()).unwrap_err(), ERR_EXISTS);
    assert_eq!(std::fs::read(&file.path).unwrap(), bytes);
}

#[test]
fn a_failed_write_leaves_no_temp_file_and_a_stale_one_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path().join(".Scan result.xlsx.solecopy-tmp");
    std::fs::write(&tmp, b"stale").unwrap();
    let err = crate::write_scan_file(dir.path(), crate::SCAN_RESULT_NAME, |t| {
        std::fs::write(t, b"half").unwrap();
        Err("boom".to_string())
    })
    .unwrap_err();
    assert_eq!(err, "boom");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

    // A missing folder is an error and creates nothing.
    let missing = dir.path().join("nope");
    let r = sample();
    let m = ReportModel::build(&r, &meta("T"), Clock::UTC);
    assert!(write_scan_result(&m, &missing).is_err());
    assert!(!missing.exists());
}

#[test]
fn same_model_written_twice_gives_the_same_bytes() {
    // D10: decides how the PDF words a re-created workbook. Recorded here as a fact.
    let r = sample();
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let fa = write(&r, "T", facts(), a.path());
    let fb = write(&r, "T", facts(), b.path());
    let same = std::fs::read(&fa.path).unwrap() == std::fs::read(&fb.path).unwrap();
    println!("D10: two writes of the same model are byte-identical: {same}");
    assert_eq!(fa.sha256 == fb.sha256, same);
    assert!(
        same,
        "re-created workbook differs: PDF must say 'Re-created on'"
    );
}

// ---- folder helpers ----

#[test]
fn folder_name_is_year_first_24_hour() {
    use time::{Date, Month, UtcOffset};
    let at = |m: Month, d: u8, h: u8, mi: u8, off: UtcOffset| {
        Date::from_calendar_date(2026, m, d)
            .unwrap()
            .with_hms(h, mi, 59)
            .unwrap()
            .assume_offset(off)
    };
    let ist = UtcOffset::from_hms(5, 30, 0).unwrap();
    assert_eq!(
        scan_folder_name(at(Month::December, 8, 14, 5, ist)),
        "Scan 2026-12-08 1405"
    );
    assert_eq!(
        scan_folder_name(at(Month::January, 2, 0, 7, UtcOffset::UTC)),
        "Scan 2026-01-02 0007"
    );
}

#[test]
fn claim_scan_folder_never_reuses_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("Reports").join("SoleCopy Reports");
    let a = claim_scan_folder(&parent, "Scan 2026-12-08 1405").unwrap();
    assert_eq!(a, parent.join("Scan 2026-12-08 1405"));
    std::fs::write(a.join("keep.txt"), b"x").unwrap();
    let b = claim_scan_folder(&parent, "Scan 2026-12-08 1405").unwrap();
    assert_eq!(b, parent.join("Scan 2026-12-08 1405 (2)"));
    let c = claim_scan_folder(&parent, "Scan 2026-12-08 1405").unwrap();
    assert_eq!(c, parent.join("Scan 2026-12-08 1405 (3)"));
    assert!(a.join("keep.txt").exists());
    assert_eq!(std::fs::read_dir(&b).unwrap().count(), 0);
}

#[test]
fn unique_file_counts_up() {
    let dir = tempfile::tempdir().unwrap();
    let p1 = unique_file(dir.path(), "Summary report", "pdf");
    assert_eq!(p1, dir.path().join("Summary report.pdf"));
    std::fs::write(&p1, b"1").unwrap();
    let p2 = unique_file(dir.path(), "Summary report", "pdf");
    assert_eq!(p2, dir.path().join("Summary report (2).pdf"));
    std::fs::write(&p2, b"2").unwrap();
    assert_eq!(
        unique_file(dir.path(), "Summary report", "pdf"),
        dir.path().join("Summary report (3).pdf")
    );
}

#[test]
fn check_writable_works_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(check_writable(dir.path()), Ok(()));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    assert_eq!(
        check_writable(&dir.path().join("missing")),
        Err(WriteProblem::Missing)
    );
}

/// A fake file system: the listed folders exist, and writing fails in the listed ones.
struct Fake {
    dirs: HashSet<PathBuf>,
    read_only: HashSet<PathBuf>,
}

impl Fake {
    fn new(dirs: &[&str], read_only: &[&str]) -> Fake {
        Fake {
            dirs: dirs.iter().map(PathBuf::from).collect(),
            read_only: read_only.iter().map(PathBuf::from).collect(),
        }
    }
}

impl Fs for Fake {
    fn is_dir(&self, path: &Path) -> bool {
        self.dirs.contains(path)
    }
    fn check_writable(&self, dir: &Path) -> Result<(), WriteProblem> {
        if self.read_only.contains(dir) {
            Err(WriteProblem::ReadOnly)
        } else {
            Ok(())
        }
    }
}

#[test]
fn folder_state_tells_present_missing_and_unreachable_apart() {
    let scan = Path::new(r"E:\SoleCopy Reports\Scan 2026-12-08 1405");
    // B1: the folder is there.
    let fs = Fake::new(
        &[r"E:\", r"E:\SoleCopy Reports", scan.to_str().unwrap()],
        &[],
    );
    assert_eq!(folder_state(&fs, scan), FolderState::Present);
    // B2: the folder is gone but its parent can be written.
    let fs = Fake::new(&[r"E:\", r"E:\SoleCopy Reports"], &[]);
    assert_eq!(folder_state(&fs, scan), FolderState::MissingReachable);
    // B2 with the whole reports folder gone: the drive is still there.
    let fs = Fake::new(&[r"E:\"], &[]);
    assert_eq!(folder_state(&fs, scan), FolderState::MissingReachable);
    // B3: the drive is gone.
    let fs = Fake::new(&[r"C:\"], &[]);
    assert!(matches!(
        folder_state(&fs, scan),
        FolderState::Unreachable(_)
    ));
    // B3: the nearest existing folder is read-only.
    let fs = Fake::new(&[r"E:\", r"E:\SoleCopy Reports"], &[r"E:\SoleCopy Reports"]);
    assert!(matches!(
        folder_state(&fs, scan),
        FolderState::Unreachable(_)
    ));
}

#[test]
fn real_folder_state_on_a_temp_dir() {
    let dir = tempfile::tempdir().unwrap();
    let scan = dir.path().join("SoleCopy Reports").join("Scan x");
    assert_eq!(
        folder_state(&folder::RealFs, &scan),
        FolderState::MissingReachable
    );
    std::fs::create_dir_all(&scan).unwrap();
    assert_eq!(folder_state(&folder::RealFs, &scan), FolderState::Present);
}
