use super::*;
use calamine::{open_workbook, Reader, Xlsx};
use core_engine::protections::{resolve_protections_with, Skips};
use domain::{DuplicateFile, DuplicateGroup, ScanResult};
use sha2::{Digest, Sha256};
use storage::Store;

const AT: &str = "2026-12-08T10:15:00Z";

/// A file system that answers from a list: only `dirs` exist, and `write` is the answer to
/// every writability check.
struct FakeFs {
    dirs: Vec<PathBuf>,
    write: Result<(), WriteProblem>,
}

impl Fs for FakeFs {
    fn is_dir(&self, path: &Path) -> bool {
        self.dirs.iter().any(|d| d == path)
    }
    fn check_writable(&self, _dir: &Path) -> Result<(), WriteProblem> {
        self.write
    }
}

fn file(path: &str) -> DuplicateFile {
    DuplicateFile {
        path: PathBuf::from(path),
        file_name: Path::new(path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        extension: "txt".into(),
        size_bytes: 10,
        modified_timestamp: Some(1000),
        modified_nanos: None,
    }
}

fn scan_result(at: &str) -> ScanResult {
    let groups = vec![
        DuplicateGroup::new(
            "h1",
            10,
            vec![
                file(r"C:\d\a.txt"),
                file(r"C:\d\b.txt"),
                file(r"C:\d\c.txt"),
            ],
        ),
        DuplicateGroup::new("h2", 10, vec![file(r"C:\e\x.txt"), file(r"C:\e\y.txt")]),
    ];
    let t = domain::group_totals(&groups);
    ScanResult {
        scan_id: "s".into(),
        completed_at_utc: at.into(),
        scanned_roots: vec![PathBuf::from(r"C:\")],
        total_files_scanned: 10,
        total_groups: t.total_groups,
        extra_copies: t.extra_copies,
        extra_copies_bytes: t.extra_copies_bytes,
        trial_limited: false,
        groups,
    }
}

fn store(at: &str) -> StoreHandle {
    let mut s = Store::open_in_memory().unwrap();
    s.replace_snapshot(&scan_result(at)).unwrap();
    StoreHandle(Mutex::new(s))
}

fn ctx<'a>(store: &'a StoreHandle, fs: &'a dyn Fs, parent: &'a Path) -> Ctx<'a> {
    Ctx {
        store,
        fs,
        parent,
        org_label: "TRIAL VERSION",
    }
}

fn sha_of(path: &Path) -> String {
    Sha256::digest(std::fs::read(path).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn group_rows(xlsx: &Path) -> usize {
    let mut wb: Xlsx<_> = open_workbook(xlsx).unwrap();
    wb.worksheet_range("Duplicate files").unwrap().height()
}

fn facts(h: &StoreHandle) -> domain::ScanFacts {
    h.lock().scan_facts().unwrap().unwrap()
}

/// Removes a folder whose files may be read-only.
#[allow(clippy::permissions_set_readonly_false)] // Windows-only test cleanup of read-only workbooks
fn remove_all(dir: &Path) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let mut perms = entry.metadata().unwrap().permissions();
        perms.set_readonly(false);
        let _ = std::fs::set_permissions(entry.path(), perms);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_completed_scan_gets_its_folder_and_workbook() {
    let tmp = tempfile::tempdir().unwrap();
    // Like a fresh PC: the reports folder does not exist yet.
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    let lock = ReportLock::default();
    let g = lock.lock();
    let ok = ensure_scan_folder(&ctx(&h, &RealFs, &parent), &g).unwrap();

    let name = folder::scan_folder_name(local_from_rfc3339(AT));
    assert_eq!(ok.dir, parent.join(&name));
    assert!(!ok.recreated);
    let xlsx = ok.dir.join(SCAN_RESULT_NAME);
    assert!(xlsx.is_file());
    let f = facts(&h);
    assert_eq!(f.report_dir.as_deref(), Some(ok.dir.as_path()));
    assert_eq!(f.xlsx_sha256, sha_of(&xlsx));
    assert_eq!(f.xlsx_recreated_at, None);
    // 5 files and a header row.
    assert_eq!(group_rows(&xlsx), 6);
}

#[test]
fn an_unwritable_parent_never_fails_the_scan_and_creates_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    let fs = FakeFs {
        dirs: vec![tmp.path().to_path_buf()],
        write: Err(WriteProblem::ReadOnly),
    };
    let lock = ReportLock::default();
    let g = lock.lock();
    let e = ensure_scan_folder(&ctx(&h, &fs, &parent), &g).unwrap_err();
    assert!(matches!(e, ReportProblem::Unavailable { .. }));
    assert!(e.to_string().contains("does not allow"));
    assert!(!parent.exists());
    // The scan itself is stored and counted.
    let sum = h.lock().summary().unwrap().unwrap();
    assert_eq!(sum.groups, 2);
    assert_eq!(facts(&h).report_dir, None);
}

#[test]
fn two_scans_in_the_same_minute_get_numbered_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    let lock = ReportLock::default();
    let g = lock.lock();
    let first = ensure_scan_folder(&ctx(&h, &RealFs, &parent), &g).unwrap();
    h.lock().replace_snapshot(&scan_result(AT)).unwrap();
    let second = ensure_scan_folder(&ctx(&h, &RealFs, &parent), &g).unwrap();
    assert_ne!(first.dir, second.dir);
    assert!(second
        .dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .ends_with(" (2)"));
    assert!(second.dir.join(SCAN_RESULT_NAME).is_file());
    assert_eq!(facts(&h).report_dir.as_deref(), Some(second.dir.as_path()));
}

#[test]
fn b1_a_present_folder_is_used_without_a_message_or_a_rewrite() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    let lock = ReportLock::default();
    let g = lock.lock();
    let first = ensure_scan_folder(&ctx(&h, &RealFs, &parent), &g).unwrap();
    let before = facts(&h);
    let again = ensure_scan_folder(&ctx(&h, &RealFs, &parent), &g).unwrap();
    assert_eq!(again, first);
    assert!(!again.recreated);
    // Nothing was re-created: the same file, the same hash, no "re-created" mark.
    assert_eq!(facts(&h), before);
    assert_eq!(
        sha_of(&first.dir.join(SCAN_RESULT_NAME)),
        before.xlsx_sha256
    );
}

#[test]
fn b2_a_deleted_folder_is_created_again_with_the_scan_time_workbook() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    let lock = ReportLock::default();
    let g = lock.lock();
    let first = ensure_scan_folder(&ctx(&h, &RealFs, &parent), &g).unwrap();
    let rows_at_scan = group_rows(&first.dir.join(SCAN_RESULT_NAME));

    // Two files are deleted after the scan (one group is gone, one has a copy less), then the
    // user deletes the whole scan folder.
    let ids: Vec<u64> = h
        .lock()
        .group_files(&[1, 2])
        .unwrap()
        .iter()
        .take(2)
        .map(|d| d.id)
        .collect();
    h.lock().remove_rows(&ids).unwrap();
    remove_all(&first.dir);

    let again = ensure_scan_folder(&ctx(&h, &RealFs, &parent), &g).unwrap();
    assert!(again.recreated);
    assert_eq!(again.dir, first.dir);
    let xlsx = again.dir.join(SCAN_RESULT_NAME);
    // The re-created workbook lists the deleted files too.
    assert_eq!(group_rows(&xlsx), rows_at_scan);
    let f = facts(&h);
    assert_eq!(f.xlsx_sha256, sha_of(&xlsx));
    assert!(f.xlsx_recreated_at.is_some());
}

#[test]
fn b3_an_unreachable_location_is_reported_and_nothing_is_written() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    let lock = ReportLock::default();
    let g = lock.lock();
    let first = ensure_scan_folder(&ctx(&h, &RealFs, &parent), &g).unwrap();
    remove_all(&first.dir);

    // The drive is gone: no folder of the path exists any more.
    let gone = FakeFs {
        dirs: vec![],
        write: Err(WriteProblem::Missing),
    };
    let e = ensure_scan_folder(&ctx(&h, &gone, &parent), &g).unwrap_err();
    match e {
        ReportProblem::Unavailable { path, .. } => assert_eq!(path, first.dir),
        other => panic!("{other:?}"),
    }
    assert!(!first.dir.exists());
    assert!(!parent.join("anything").exists());
    // The stored folder is unchanged, so a later retry still targets it.
    assert_eq!(facts(&h).report_dir.as_deref(), Some(first.dir.as_path()));
}

#[test]
fn save_scan_report_to_writes_into_the_chosen_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let chosen = tmp.path().join("chosen");
    std::fs::create_dir_all(&chosen).unwrap();
    let h = store(AT);
    let lock = ReportLock::default();
    let g = lock.lock();
    let c = ctx(&h, &RealFs, &parent);
    ensure_scan_folder(&c, &g).unwrap();

    // The chosen folder already holds another scan's files: they are never touched.
    std::fs::write(chosen.join(SCAN_RESULT_NAME), b"older scan").unwrap();
    std::fs::write(chosen.join("Deletion log.csv"), b"older log").unwrap();

    let ok = save_scan_report_to(&c, &g, &chosen).unwrap();
    // A scan folder of its own inside the chosen folder, with the usual names.
    assert_eq!(ok.dir.parent(), Some(chosen.as_path()));
    assert!(ok
        .dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("Scan "));
    let xlsx = ok.dir.join(SCAN_RESULT_NAME);
    assert!(xlsx.is_file());
    let f = facts(&h);
    assert_eq!(f.report_dir.as_deref(), Some(ok.dir.as_path()));
    // The hash the PDF prints is the hash of the file the PDF names.
    assert_eq!(f.xlsx_sha256, sha_of(&xlsx));
    // The first scan folder had a workbook, so this one says it was written again.
    assert!(f.xlsx_recreated_at.is_some());
    assert_eq!(
        std::fs::read(chosen.join(SCAN_RESULT_NAME)).unwrap(),
        b"older scan"
    );
    assert_eq!(
        std::fs::read(chosen.join("Deletion log.csv")).unwrap(),
        b"older log"
    );

    // Choosing the same folder again claims another scan folder, never overwriting.
    let again = save_scan_report_to(&c, &g, &chosen).unwrap();
    assert_ne!(again.dir, ok.dir);
    assert_eq!(
        facts(&h).xlsx_sha256,
        sha_of(&again.dir.join(SCAN_RESULT_NAME))
    );

    // A folder that is not there is refused and changes nothing.
    let before = facts(&h);
    let e = save_scan_report_to(&c, &g, &tmp.path().join("nope")).unwrap_err();
    assert!(matches!(e, ReportProblem::Unavailable { .. }));
    assert_eq!(facts(&h), before);
}

#[test]
fn the_parent_folder_defaults_to_documents_and_the_setting_overrides() {
    let mut settings = AppSettings::default();
    let docs = PathBuf::from(r"C:\Users\x\Documents");
    let default = report_parent_with(&settings, Some(docs.clone()));
    assert_eq!(default, docs.join("ClearVault Reports"));
    assert!(default.ends_with(DEFAULT_FOLDER_NAME));
    // Documents cannot be found: the profile's Documents folder.
    let fallback = report_parent_with(&settings, None);
    assert!(fallback.ends_with(r"Documents\ClearVault Reports"));

    settings.report_folder = Some(PathBuf::from(r"D:\Clients\ClearVault Reports"));
    assert_eq!(
        report_parent_with(&settings, Some(docs.clone())),
        PathBuf::from(r"D:\Clients\ClearVault Reports")
    );
    // A relative value or a drive root is ignored.
    for bad in ["reports", r"D:\"] {
        settings.report_folder = Some(PathBuf::from(bad));
        assert_eq!(
            report_parent_with(&settings, Some(docs.clone())),
            docs.join("ClearVault Reports")
        );
    }
}

#[cfg(windows)]
#[test]
fn a_file_under_the_reports_folder_is_protected_in_a_scan() {
    let settings = AppSettings {
        report_folder: Some(PathBuf::from(r"D:\Clients\ClearVault Reports")),
        ..Default::default()
    };
    let effective = with_reports_excluded(&settings);
    // The saved settings are not touched.
    assert!(settings.custom_excluded_folders.is_empty());
    let own = PathBuf::from(r"C:\ProgramData\ClearVaultOwn");
    let set = resolve_protections_with(&[], &effective, &own, Skips::ALL).unwrap();
    let inside = Path::new(r"D:\Clients\ClearVault Reports\Scan 2026-12-08 1015\a.txt");
    assert!(set.classify(inside).is_some());
    assert!(set.classify(Path::new(r"D:\Clients\other\a.txt")).is_none());
}

#[test]
fn the_lock_makes_two_writers_write_one_workbook() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    let lock = ReportLock::default();
    let results: Vec<FolderOk> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..2)
            .map(|_| {
                s.spawn(|| {
                    let g = lock.lock();
                    ensure_scan_folder(&ctx(&h, &RealFs, &parent), &g).unwrap()
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    // Both calls ended on the same folder: no second ` (2)` folder, one workbook.
    assert_eq!(results[0].dir, results[1].dir);
    let folders = std::fs::read_dir(&parent).unwrap().count();
    assert_eq!(folders, 1);
    let sha = facts(&h).xlsx_sha256;
    assert_eq!(sha, sha_of(&results[0].dir.join(SCAN_RESULT_NAME)));
    // A busy lock is seen by try_lock.
    let held = lock.lock();
    assert!(lock.try_lock().is_none());
    drop(held);
    assert!(lock.try_lock().is_some());
}

#[test]
fn a_stale_temp_file_is_replaced_and_the_state_is_readable() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    let lock = ReportLock::default();
    let g = lock.lock();
    let c = ctx(&h, &RealFs, &parent);
    let before = report_state(&c).unwrap();
    assert!(before.has_scan && before.folder.is_none());
    // The app closed mid-write: the folder is claimed, a temp file is left, no workbook.
    let name = folder::scan_folder_name(local_from_rfc3339(AT));
    let dir = folder::claim_scan_folder(&parent, &name).unwrap();
    std::fs::write(dir.join(".Scan result.xlsx.clearvault-tmp"), b"half").unwrap();
    h.lock().set_scan_report(&dir, "", None).unwrap();
    let mid = report_state(&c).unwrap();
    assert!(mid.folder_present && !mid.xlsx_present);
    ensure_scan_folder(&c, &g).unwrap();
    let after = report_state(&c).unwrap();
    assert!(after.xlsx_present);
    assert!(!dir.join(".Scan result.xlsx.clearvault-tmp").exists());
}

// ---------------------------------------------------------------------------
// Create Report (Summary report.pdf)
// ---------------------------------------------------------------------------

fn fonts_missing() -> bool {
    let missing = reporting::FontFiles::load_system().is_err();
    if missing {
        eprintln!("skipped: Windows fonts not present");
    }
    missing
}

fn log_row(path: &str, result: &str) -> domain::DeletionRecord {
    domain::DeletionRecord {
        at_utc: AT.into(),
        at_local: "2026-12-08 15:45:00".into(),
        path: path.into(),
        size_bytes: 10,
        hash: "ab".into(),
        kept_path: r"C:\d\a.txt".into(),
        method: "recycle".into(),
        result: result.into(),
        run_id: "run1".into(),
        windows_user: "me".into(),
        pc_name: "pc".into(),
        ..Default::default()
    }
}

fn pdfs_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".pdf"))
        .collect();
    v.sort();
    v
}

#[test]
fn create_report_writes_the_pdf_and_a_second_click_a_numbered_copy() {
    if fonts_missing() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    h.lock()
        .append_deletion(&log_row(r"C:\d\b.txt", "recycled"))
        .unwrap();
    let lock = ReportLock::default();
    let g = lock.lock();
    let c = ctx(&h, &RealFs, &parent);

    let one = create_summary_report(&c, &g).unwrap();
    assert_eq!(one.path, one.folder.join("Summary report.pdf"));
    assert_eq!(one.message, None);
    let bytes = std::fs::read(&one.path).unwrap();
    assert!(bytes.starts_with(b"%PDF"));
    // The CSV the PDF counts is complete and sits beside it.
    assert!(one.folder.join("Deletion log.csv").is_file());
    assert!(one.folder.join(SCAN_RESULT_NAME).is_file());

    let two = create_summary_report(&c, &g).unwrap();
    assert_eq!(two.path, one.folder.join("Summary report (2).pdf"));
    assert_eq!(std::fs::read(&one.path).unwrap(), bytes);
    assert_eq!(
        pdfs_in(&one.folder),
        vec!["Summary report (2).pdf", "Summary report.pdf"]
    );
}

#[test]
fn create_report_refuses_while_the_csv_is_open_and_writes_no_pdf() {
    use std::os::windows::fs::OpenOptionsExt;
    if fonts_missing() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    h.lock()
        .append_deletion(&log_row(r"C:\d\b.txt", "recycled"))
        .unwrap();
    let lock = ReportLock::default();
    let g = lock.lock();
    let c = ctx(&h, &RealFs, &parent);
    let first = create_summary_report(&c, &g).unwrap();
    let csv = first.folder.join("Deletion log.csv");

    // Excel has the log open, and a newer row is waiting in the database.
    let excel = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&csv)
        .unwrap();
    h.lock()
        .append_deletion(&log_row(r"C:\e\y.txt", "recycled"))
        .unwrap();
    assert_eq!(create_summary_report(&c, &g), Err(SummaryError::LogLocked));
    assert_eq!(pdfs_in(&first.folder), vec!["Summary report.pdf"]);

    drop(excel);
    let again = create_summary_report(&c, &g).unwrap();
    assert_eq!(again.path, first.folder.join("Summary report (2).pdf"));
}

#[test]
fn create_report_b2_writes_into_the_recreated_folder_with_the_message() {
    if fonts_missing() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    h.lock()
        .append_deletion(&log_row(r"C:\d\b.txt", "recycled"))
        .unwrap();
    let lock = ReportLock::default();
    let g = lock.lock();
    let c = ctx(&h, &RealFs, &parent);
    let first = create_summary_report(&c, &g).unwrap();
    remove_all(&first.folder);

    let again = create_summary_report(&c, &g).unwrap();
    assert_eq!(again.folder, first.folder);
    assert_eq!(again.path, first.folder.join("Summary report.pdf"));
    let message = again.message.unwrap();
    assert!(
        message.starts_with("The report folder was missing, so it was created again: "),
        "{message}"
    );
    assert!(message.contains(&first.folder.to_string_lossy().into_owned()));
    assert!(again.folder.join("Deletion log.csv").is_file());
    assert!(again.folder.join(SCAN_RESULT_NAME).is_file());
}

#[test]
fn create_report_b3_is_refused_with_the_path_and_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join(DEFAULT_FOLDER_NAME);
    let h = store(AT);
    let lock = ReportLock::default();
    let g = lock.lock();
    let first = ensure_scan_folder(&ctx(&h, &RealFs, &parent), &g).unwrap();
    remove_all(&first.dir);

    let gone = FakeFs {
        dirs: vec![],
        write: Err(WriteProblem::Missing),
    };
    match create_summary_report(&ctx(&h, &gone, &parent), &g) {
        Err(SummaryError::Problem(ReportProblem::Unavailable { path, .. })) => {
            assert_eq!(path, first.dir)
        }
        other => panic!("{other:?}"),
    }
    assert!(!first.dir.exists());
    assert_eq!(
        std::fs::read_dir(&parent).unwrap().count(),
        0,
        "nothing was written"
    );
}
