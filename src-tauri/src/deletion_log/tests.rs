use super::*;
use crate::reports::{ReportLock, DEFAULT_FOLDER_NAME};
use domain::{DuplicateFile, DuplicateGroup, ScanResult};
use reporting::folder::RealFs;
use std::sync::Mutex;
use storage::Store;

fn rec(path: &str, result: &str) -> DeletionRecord {
    DeletionRecord {
        at_utc: "2026-12-08T10:00:00Z".into(),
        at_local: "2026-12-08 15:30:00".into(),
        path: path.into(),
        size_bytes: 42,
        hash: "ab".into(),
        kept_path: r"C:\keep\a.txt".into(),
        method: "recycle".into(),
        result: result.into(),
        run_id: "run1".into(),
        windows_user: "me".into(),
        pc_name: "pc".into(),
        ..Default::default()
    }
}

fn read_rows(path: &Path) -> (Vec<u8>, Vec<Vec<String>>) {
    let bytes = std::fs::read(path).unwrap();
    let mut r = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(&bytes[3..]);
    let rows = r
        .records()
        .map(|r| r.unwrap().iter().map(str::to_owned).collect())
        .collect();
    (bytes, rows)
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

fn store() -> StoreHandle {
    let groups = vec![DuplicateGroup::new(
        "h1",
        10,
        vec![file(r"C:\d\a.txt"), file(r"C:\d\b.txt")],
    )];
    let t = domain::group_totals(&groups);
    let result = ScanResult {
        scan_id: "s".into(),
        completed_at_utc: "2026-12-08T10:15:00Z".into(),
        scanned_roots: vec![PathBuf::from(r"C:\")],
        total_files_scanned: 10,
        total_groups: t.total_groups,
        extra_copies: t.extra_copies,
        extra_copies_bytes: t.extra_copies_bytes,
        trial_limited: false,
        groups,
    };
    let mut s = Store::open_in_memory().unwrap();
    s.replace_snapshot(&result).unwrap();
    StoreHandle(Mutex::new(s))
}

fn add_rows(h: &StoreHandle, n: usize) {
    for i in 0..n {
        let r = rec(&format!(r"C:\x\file{i}.txt"), "recycled");
        h.lock().append_deletion(&r).unwrap();
    }
}

fn ctx<'a>(h: &'a StoreHandle, parent: &'a Path) -> Ctx<'a> {
    Ctx {
        store: h,
        fs: &RealFs,
        parent,
        org_label: "TRIAL VERSION",
    }
}

#[test]
fn bom_header_and_crlf() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join(FILE_NAME);
    drop(LogFile::open_append(&path).unwrap());
    let (bytes, rows) = read_rows(&path);
    assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
    assert_eq!(rows[0], HEADER);
    assert!(bytes.ends_with(b"\r\n"));
    // Opening again appends: no second BOM or header.
    drop(LogFile::open_append(&path).unwrap());
    assert_eq!(read_rows(&path).1.len(), 1);
}

#[test]
fn unicode_paths_round_trip_and_rows_are_readable_while_open() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join(FILE_NAME);
    let mut f = LogFile::open_append(&path).unwrap();
    let ml = r"C:\ഫയലുകൾ\രേഖ.txt";
    let ar = r"D:\ملفات\وثيقة.pdf";
    f.write_row(&rec(ml, "recycled")).unwrap();
    let mut permanent = rec(ar, "deleted");
    permanent.method = "permanent".into();
    f.write_row(&permanent).unwrap();
    let (_, rows) = read_rows(&path);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1][1], ml);
    assert_eq!(rows[2][1], ar);
    assert_eq!(rows[1][2], "42");
    assert_eq!(rows[1][4], "Recycle Bin");
    assert_eq!(rows[1][5], "Moved to Recycle Bin");
    assert_eq!(rows[2][4], "Permanent");
    assert_eq!(rows[1][0], "2026-12-08 15:30:00");
    assert_eq!(rows[1][11], "run1");
}

#[test]
fn formula_cells_are_neutralised() {
    let evil = "=cmd|' /C calc'!A1";
    let mut r = rec(evil, "skipped");
    r.reason = "missing".into();
    r.hash = "+h".into();
    r.windows_user = "=me".into();
    r.pc_name = "@pc".into();
    let cells = row_cells(&r);
    assert_eq!(cells[1], format!("'{evil}"));
    assert_eq!(cells[3], "'+h");
    assert_eq!(cells[9], "'=me");
    assert_eq!(cells[10], "'@pc");
    for cell in &cells {
        assert!(!cell.starts_with(['=', '+', '@']));
    }
    assert_eq!(cells[6], "Moved or deleted since the scan");
}

#[test]
fn texts_for_every_result() {
    let mut stopped = rec("C:\\a", "not_attempted");
    stopped.reason = "not_attempted".into();
    let (_, result, reason) = texts(&stopped);
    assert_eq!(result, "Stopped before this file");
    assert!(reason.contains("stopped"));
    // A permanent delete the user did not confirm was never "stopped before".
    let mut unconfirmed = rec("C:\\a", "skipped");
    unconfirmed.method = "permanent".into();
    unconfirmed.reason = "not_confirmed".into();
    let (method, result, reason) = texts(&unconfirmed);
    assert_eq!((method, result), ("Permanent", "Skipped"));
    assert!(reason.contains("Not confirmed"));
    assert_eq!(
        texts(&rec("C:\\a", "deleted_permanently_by_windows")).1,
        "Deleted permanently by Windows (Recycle Bin did not keep it)"
    );
    assert_eq!(
        texts(&rec("C:\\a", "deleted_unconfirmed")).1,
        "Gone, not confirmed in the Recycle Bin"
    );
    // Every reason code written by a run reads back to its text.
    for r in ALL_REASONS {
        assert_eq!(reason_text(r.code()), r.text());
    }
    assert_eq!(reason_text(""), "");
}

#[test]
fn windows_code_column() {
    let mut r = rec("C:\\a", "skipped");
    r.os_code = "0x80270027".into();
    assert_eq!(row_cells(&r)[7], "0x80270027");
}

#[test]
fn the_zip_of_logs_never_holds_the_csv() {
    let d = tempfile::tempdir().unwrap();
    let mut f = LogFile::open_append(&d.path().join(FILE_NAME)).unwrap();
    f.write_row(&rec("C:\\a", "recycled")).unwrap();
    std::fs::write(d.path().join("clearvault.2026-12-07.log"), b"x").unwrap();
    let zip = crate::commands::diagnostics::build_log_zip(d.path(), "1").unwrap();
    let text = String::from_utf8_lossy(&zip);
    assert!(!text.contains("Deletion log"));
}

#[test]
fn a_rebuilt_file_equals_the_appended_one_byte_for_byte() {
    let d = tempfile::tempdir().unwrap();
    let h = store();
    let appended = d.path().join("appended.csv");
    let mut f = LogFile::open_append(&appended).unwrap();
    for i in 0..7 {
        let mut r = rec(&format!(r"C:\ഫയലുകൾ\file{i}.txt"), "recycled");
        if i % 3 == 0 {
            r.result = "skipped".into();
            r.reason = "in_use".into();
            r.os_code = "0x00000020".into();
        }
        h.lock().append_deletion(&r).unwrap();
        f.write_row(&r).unwrap();
    }
    drop(f);
    let rebuilt = d.path().join("rebuilt.csv");
    let (last, len) = rebuild(&rebuilt, &h).unwrap();
    assert_eq!(last, 7);
    assert_eq!(
        std::fs::read(&appended).unwrap(),
        std::fs::read(&rebuilt).unwrap()
    );
    assert_eq!(len, std::fs::metadata(&rebuilt).unwrap().len());
    // No temporary file is left.
    assert!(!d.path().join(".rebuilt.csv.clearvault-tmp").exists());
}

/// Stored rows -> the file in the scan folder, through the same code a run and the gate use.
fn synced(h: &StoreHandle, parent: &Path) -> LogStatus {
    let lock = ReportLock::default();
    let g = lock.lock();
    sync_deletion_log(&ctx(h, parent), &g)
}

fn csv_of(h: &StoreHandle) -> PathBuf {
    h.lock().scan_facts().unwrap().unwrap().log_path.unwrap()
}

#[test]
fn sync_writes_appends_rebuilds_and_only_when_needed() {
    let d = tempfile::tempdir().unwrap();
    let parent = d.path().join(DEFAULT_FOLDER_NAME);
    let h = store();
    // No rows: nothing is created, not even the scan folder.
    assert_eq!(synced(&h, &parent), LogStatus::NothingToDo);
    assert!(!parent.exists());

    add_rows(&h, 3);
    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    let path = csv_of(&h);
    assert_eq!(read_rows(&path).1.len(), 4);
    let facts = h.lock().scan_facts().unwrap().unwrap();
    assert_eq!(facts.log_last_id, 3);
    assert_eq!(facts.log_bytes, std::fs::metadata(&path).unwrap().len());

    // Complete already: the file is not touched.
    let before = std::fs::read(&path).unwrap();
    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    assert_eq!(std::fs::read(&path).unwrap(), before);

    // Newer rows are appended: the first bytes stay as they were.
    add_rows(&h, 2);
    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    let after = std::fs::read(&path).unwrap();
    assert!(after.starts_with(&before));
    assert_eq!(read_rows(&path).1.len(), 6);

    // The user deletes the file: it is rebuilt from the database.
    std::fs::remove_file(&path).unwrap();
    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    assert_eq!(std::fs::read(&path).unwrap(), after);
}

#[test]
fn a_workbook_that_cannot_be_recreated_does_not_stop_the_csv() {
    let d = tempfile::tempdir().unwrap();
    let parent = d.path().join(DEFAULT_FOLDER_NAME);
    let h = store();
    add_rows(&h, 2);
    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    let path = csv_of(&h);
    let dir = path.parent().unwrap().to_path_buf();
    // Workbook and CSV are gone, and a folder sits where the workbook's temp file goes, so
    // the workbook cannot be written.
    let xlsx = dir.join(reporting::SCAN_RESULT_NAME);
    let _ = std::fs::remove_file(&xlsx);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(dir.join(".Scan result.xlsx.clearvault-tmp")).unwrap();
    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    assert_eq!(read_rows(&path).1.len(), 3);
    assert!(!xlsx.exists());
}

#[test]
fn a_partial_line_after_a_crash_is_rebuilt_without_duplicates() {
    let d = tempfile::tempdir().unwrap();
    let parent = d.path().join(DEFAULT_FOLDER_NAME);
    let h = store();
    add_rows(&h, 3);
    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    let path = csv_of(&h);
    let good = std::fs::read(&path).unwrap();
    // A row was half written when the app died, and its database row exists too.
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"2026-12-08 15:3")
        .unwrap();
    h.lock()
        .append_deletion(&rec(r"C:/x/after.txt", "recycled"))
        .unwrap();
    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    let rows = read_rows(&path).1;
    assert_eq!(rows.len(), 5);
    assert!(std::fs::read(&path)
        .unwrap()
        .starts_with(&good[..good.len() - 2]));
    let paths: std::collections::HashSet<_> = rows.iter().map(|r| r[1].clone()).collect();
    assert_eq!(paths.len(), 5, "no duplicate rows");
}

#[cfg(windows)]
#[test]
fn a_csv_open_in_excel_is_reported_and_caught_up_afterwards() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = tempfile::tempdir().unwrap();
    let parent = d.path().join(DEFAULT_FOLDER_NAME);
    let h = store();
    add_rows(&h, 2);
    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    let path = csv_of(&h);

    // Excel: open for reading, other programs may read but not write.
    let excel = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    add_rows(&h, 2);
    // Appending is refused...
    assert_eq!(LogFile::open_append(&path).err(), Some(OpenError::Locked));
    // ...and so is the sync that would append, with the plain "locked" status.
    assert_eq!(synced(&h, &parent), LogStatus::Locked(path.clone()));
    // Rebuilding over it is refused too, and leaves the file and no temp file behind.
    let e = rebuild(&path, &h).unwrap_err();
    assert_eq!(e, RebuildError::Locked);
    assert_eq!(read_rows(&path).1.len(), 3);
    assert!(std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .flatten()
        .all(|f| !f.file_name().to_string_lossy().ends_with(".clearvault-tmp")));

    drop(excel);
    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    assert_eq!(read_rows(&path).1.len(), 5);
}

#[test]
fn the_run_log_catches_up_when_the_csv_was_locked_at_the_start() {
    let d = tempfile::tempdir().unwrap();
    let parent = d.path().join(DEFAULT_FOLDER_NAME);
    let h = store();
    let lock = ReportLock::default();
    let c = ctx(&h, &parent);
    let mut log = RunLog::start(&c, &lock);
    assert!(!log.is_pending());
    for i in 0..3 {
        let r = rec(&format!(r"C:\x\file{i}.txt"), "recycled");
        let id = h.lock().append_deletion(&r).unwrap();
        log.write(id, &r);
    }
    log.checkpoint(&h);
    let facts = h.lock().scan_facts().unwrap().unwrap();
    assert_eq!(facts.log_last_id, 3);
    let path = facts.log_path.clone().unwrap();
    assert_eq!(facts.log_bytes, std::fs::metadata(&path).unwrap().len());
    assert_eq!(log.finish(&c, &lock), None);

    // A second run appends to the same file; its first bytes stay.
    let first = std::fs::read(&path).unwrap();
    let mut log = RunLog::start(&c, &lock);
    let r = rec(r"C:\x\more.txt", "skipped");
    let id = h.lock().append_deletion(&r).unwrap();
    log.write(id, &r);
    log.checkpoint(&h);
    assert_eq!(log.finish(&c, &lock), None);
    assert!(std::fs::read(&path).unwrap().starts_with(&first));
    assert_eq!(read_rows(&path).1.len(), 5);
}

#[test]
fn a_crash_before_the_first_checkpoint_rebuilds_the_same_file() {
    let d = tempfile::tempdir().unwrap();
    let parent = d.path().join(DEFAULT_FOLDER_NAME);
    let h = store();
    let lock = ReportLock::default();
    let c = ctx(&h, &parent);
    let mut log = RunLog::start(&c, &lock);
    assert!(!log.is_pending());
    for i in 0..3 {
        let r = rec(&format!(r"C:\x\file{i}.txt"), "recycled");
        let id = h.lock().append_deletion(&r).unwrap();
        log.write(id, &r);
    }
    // The app dies: no checkpoint, no finish. A row is half written as well.
    let path = csv_of(&h);
    drop(log);
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"2026-12-08 15:3")
        .unwrap();

    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    assert_eq!(csv_of(&h), path, "the same file is rebuilt");
    let csvs = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .flatten()
        .filter(|f| f.file_name().to_string_lossy().ends_with(".csv"))
        .count();
    assert_eq!(csvs, 1, "no second, stale CSV is left in the folder");
    let synced_bytes = std::fs::read(&path).unwrap();
    rebuild(&path, &h).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), synced_bytes);
    assert_eq!(read_rows(&path).1.len(), 4);
}

#[test]
fn a_busy_report_lock_leaves_the_csv_pending_and_a_delete_goes_on() {
    let d = tempfile::tempdir().unwrap();
    let parent = d.path().join(DEFAULT_FOLDER_NAME);
    let h = store();
    let lock = ReportLock::default();
    let c = ctx(&h, &parent);
    let busy = lock.lock();
    let mut log = RunLog::start(&c, &lock);
    assert!(log.is_pending());
    let r = rec(r"C:\x\a.txt", "recycled");
    let id = h.lock().append_deletion(&r).unwrap();
    log.write(id, &r);
    log.checkpoint(&h);
    // The lock is still busy at the end: the run says so and the row is in the database.
    assert_eq!(log.finish(&c, &lock), Some(MSG_LATER.into()));
    assert_eq!(h.lock().deletion_counts().unwrap().rows, 1);
    drop(busy);
    // Later, the sync writes the whole file.
    assert_eq!(synced(&h, &parent), LogStatus::Synced { recreated: false });
    assert_eq!(read_rows(&csv_of(&h)).1.len(), 2);
}

/// A: the full CSV rewritten from 100,000 rows. Run with `-- --ignored --nocapture`.
#[test]
#[ignore = "timing test, run explicitly"]
fn a_rebuild_of_100_000_rows_is_fast() {
    let d = tempfile::tempdir().unwrap();
    let h = store();
    {
        let mut s = h.lock();
        for i in 0..100_000u32 {
            let r = rec(
                &format!(r"D:\ക്ലയന്റ്\ഫയലുകൾ\2026\രേഖ {i}.pdf"),
                if i % 10 == 0 { "skipped" } else { "recycled" },
            );
            s.append_deletion(&r).unwrap();
        }
    }
    let path = d.path().join(FILE_NAME);
    let start = std::time::Instant::now();
    let (last, len) = rebuild(&path, &h).unwrap();
    let took = start.elapsed();
    println!("REBUILD_100K rows=100000 bytes={len} time={took:?}");
    assert_eq!(last, 100_000);
    assert_eq!(read_rows(&path).1.len(), 100_001);
    assert!(took.as_secs() < 5, "rebuild took {took:?}");
}
