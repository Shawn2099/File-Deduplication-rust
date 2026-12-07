use super::*;
use domain::{
    DeletionRecord, DuplicateFile, DuplicateGroup, ModifiedFilter, ResultSource, SkippedSummary,
    SortBy,
};
use std::time::Instant;
use tempfile::TempDir;

/// The earlier `remove_files` API as a test helper: log rows first (each its own
/// transaction, as a delete run does), then the rows leave the live results.
trait RemoveFiles {
    fn remove_files(
        &mut self,
        run_id: &str,
        ids: &[u64],
        records: &[DeletionRecord],
    ) -> Result<(), StorageError>;
}

impl RemoveFiles for Store {
    fn remove_files(
        &mut self,
        run_id: &str,
        ids: &[u64],
        records: &[DeletionRecord],
    ) -> Result<(), StorageError> {
        for rec in records {
            let mut rec = rec.clone();
            if rec.run_id.is_empty() {
                rec.run_id = run_id.to_owned();
            }
            self.append_deletion(&rec)?;
        }
        self.remove_rows(ids)
    }
}

fn file(path: &str, size: u64) -> DuplicateFile {
    let p = PathBuf::from(path);
    DuplicateFile {
        file_name: p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        extension: p
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default(),
        path: p,
        size_bytes: size,
        modified_timestamp: None,
        modified_nanos: None,
    }
}

fn group(id: &str, size: u64, paths: &[&str]) -> DuplicateGroup {
    DuplicateGroup::new(id, size, paths.iter().map(|p| file(p, size)).collect())
}

fn result(groups: Vec<DuplicateGroup>) -> ScanResult {
    let t = group_totals(&groups);
    ScanResult {
        scan_id: "scan-1".into(),
        completed_at_utc: "2026-12-06T10:00:00Z".into(),
        scanned_roots: vec![PathBuf::from(r"C:\data"), PathBuf::from(r"D:\")],
        total_files_scanned: 1234,
        total_groups: t.total_groups,
        extra_copies: t.extra_copies,
        extra_copies_bytes: t.extra_copies_bytes,
        trial_limited: false,
        groups,
    }
}

fn query() -> GroupQuery {
    GroupQuery {
        source: ResultSource::Current,
        search: String::new(),
        extensions: vec![],
        categories: vec![],
        drives: vec![],
        modified: ModifiedFilter::Any,
        sort: SortBy::FileNameAsc,
        offset: 0,
        limit: 100,
    }
}

fn names(store: &Store, q: &GroupQuery) -> Vec<String> {
    store
        .query_groups(q)
        .unwrap()
        .groups
        .into_iter()
        .map(|g| g.name)
        .collect()
}

/// Five groups with distinct names, sizes and copy counts.
fn sample() -> ScanResult {
    result(vec![
        group("a", 500, &[r"C:\x\Bravo.txt", r"C:\y\bravo.txt"]),
        group(
            "b",
            5_000_000,
            &[r"C:\x\alpha.PDF", r"D:\y\alpha.pdf", r"D:\z\alpha.pdf"],
        ),
        group(
            "c",
            300_000_000,
            &[r"D:\v\charlie.mp4", r"D:\w\charlie.mp4"],
        ),
        group(
            "d",
            2_000_000_000,
            &[r"\\NAS\Share\d\delta.iso", r"C:\d\delta.iso"],
        ),
        group(
            "e",
            10,
            &[
                r"C:\1\echo.log",
                r"C:\2\echo.log",
                r"C:\3\echo.log",
                r"C:\4\echo.log",
            ],
        ),
    ])
}

fn loaded(r: &ScanResult) -> Store {
    let mut s = Store::open_in_memory().unwrap();
    s.replace_snapshot(r).unwrap();
    s
}

#[test]
fn migrates_empty_database_and_is_idempotent() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snap.sqlite3");
    let s = Store::open(&path).unwrap();
    assert_eq!(s.open_outcome(), OpenOutcome::Fresh);
    let v: i64 = s
        .conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, schema::MIGRATIONS.len() as i64);
    assert!(!s.has_snapshot().unwrap());
    assert!(s.summary().unwrap().is_none());
    assert_eq!(s.query_groups(&query()).unwrap().total_matching, 0);
    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!(s.open_outcome(), OpenOutcome::Existing);
}

#[test]
fn migrates_old_version_forward_and_rejects_newer() {
    let mut conn = Connection::open_in_memory().unwrap();
    let m1 = "CREATE TABLE t1 (a INTEGER);";
    let m2 = "CREATE TABLE t2 (b INTEGER); INSERT INTO t1 VALUES (7);";
    schema::migrate(&mut conn, &[m1]).unwrap();
    conn.execute("INSERT INTO t1 VALUES (1)", []).unwrap();
    schema::migrate(&mut conn, &[m1, m2]).unwrap();
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 2);
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM t1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 2, "existing data kept, migration 2 applied once");
    let err = schema::migrate(&mut conn, &[m1]).unwrap_err();
    assert!(matches!(
        err,
        StorageError::NewerSchema {
            found: 2,
            supported: 1
        }
    ));
    // A failing migration rolls back, version unchanged.
    let bad = "CREATE TABLE t3 (c INTEGER); THIS IS NOT SQL;";
    assert!(schema::migrate(&mut conn, &[m1, m2, bad]).is_err());
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 2);
    assert!(conn.prepare("SELECT * FROM t3").is_err());
}

#[test]
fn newer_schema_file_is_not_quarantined() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snap.sqlite3");
    {
        let c = Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA user_version = 99;").unwrap();
    }
    assert!(matches!(
        Store::open(&path),
        Err(StorageError::NewerSchema { found: 99, .. })
    ));
    assert!(path.exists());
}

#[test]
fn snapshot_round_trip_summary_and_files() {
    let mut s = Store::open_in_memory().unwrap();
    let r = sample();
    let meta = SnapshotMeta {
        skipped: SkippedSummary {
            count: 3,
            examples: vec!["locked.db".into()],
        },
        changed_during_scan: 2,
        skipped_locations: vec![domain::SkippedLocation {
            path: r"C:\Windows".into(),
            reason: "protected".into(),
        }],
    };
    s.replace_snapshot_with_meta(&r, &meta).unwrap();
    assert!(s.has_snapshot().unwrap());
    let sum = s.summary().unwrap().unwrap();
    assert_eq!(sum.scanned_at_utc, r.completed_at_utc);
    assert_eq!(sum.roots, r.scanned_roots);
    assert_eq!(sum.groups, 5);
    assert_eq!(sum.extra_copies, r.extra_copies);
    assert_eq!(sum.extra_bytes, r.extra_copies_bytes);
    assert_eq!(sum.skipped, meta.skipped);
    assert_eq!(sum.changed_during_scan, 2);
    assert_eq!(sum.skipped_locations, meta.skipped_locations);
    assert!(!sum.trial_limited);

    let page = s.query_groups(&query()).unwrap();
    assert_eq!(page.total_matching, 5);
    let alpha = &page.groups[0];
    assert_eq!(alpha.name, "alpha.PDF");
    assert_eq!(alpha.copies, 3);
    assert_eq!(alpha.size_bytes, 5_000_000);
    assert_eq!(alpha.files.len(), 3);
    assert_eq!(alpha.files[0].path, PathBuf::from(r"C:\x\alpha.PDF"));
    assert_eq!(alpha.files[0].file_name, "alpha.PDF");
    // file ids resolve to the stored path
    for f in &alpha.files {
        assert_eq!(s.file_path(f.id).unwrap(), Some(f.path.clone()));
    }
    assert_eq!(s.file_path(9_999_999).unwrap(), None);
    assert_eq!(s.file_path(u64::MAX).unwrap(), None);
}

#[test]
fn file_ids_are_not_reused_by_a_later_snapshot() {
    let mut s = loaded(&sample());
    let old_id = s.query_groups(&query()).unwrap().groups[0].files[0].id;
    s.replace_snapshot(&sample()).unwrap();
    assert_eq!(s.file_path(old_id).unwrap(), None);
}

#[test]
fn every_sort_orders_with_stable_tiebreak() {
    let mut r = sample();
    // Two groups tied on name, size and copies: id decides.
    r.groups
        .push(group("t1", 7, &[r"C:\q\tie.txt", r"C:\r\tie.txt"]));
    r.groups
        .push(group("t2", 7, &[r"C:\s\tie.txt", r"C:\t\tie.txt"]));
    let s = loaded(&r);
    let mut q = query();
    let ids = |s: &Store, q: &GroupQuery| -> Vec<String> {
        s.query_groups(q)
            .unwrap()
            .groups
            .into_iter()
            .map(|g| g.id)
            .collect()
    };
    let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();

    q.sort = SortBy::FileNameAsc;
    assert_eq!(
        names(&s, &q),
        n(&[
            "alpha.PDF",
            "Bravo.txt",
            "charlie.mp4",
            "delta.iso",
            "echo.log",
            "tie.txt",
            "tie.txt"
        ])
    );
    q.sort = SortBy::FileNameDesc;
    assert_eq!(
        names(&s, &q),
        n(&[
            "tie.txt",
            "tie.txt",
            "echo.log",
            "delta.iso",
            "charlie.mp4",
            "Bravo.txt",
            "alpha.PDF"
        ])
    );
    // tie.txt groups are ids 6 and 7 (insertion order): ascending id in both directions.
    assert_eq!(&ids(&s, &q)[..2], &n(&["6", "7"])[..]);
    q.sort = SortBy::SizeDesc;
    assert_eq!(
        names(&s, &q),
        n(&[
            "delta.iso",
            "charlie.mp4",
            "alpha.PDF",
            "Bravo.txt",
            "echo.log",
            "tie.txt",
            "tie.txt"
        ])
    );
    q.sort = SortBy::SizeAsc;
    assert_eq!(
        names(&s, &q),
        n(&[
            "tie.txt",
            "tie.txt",
            "echo.log",
            "Bravo.txt",
            "alpha.PDF",
            "charlie.mp4",
            "delta.iso"
        ])
    );
    assert_eq!(&ids(&s, &q)[..2], &n(&["6", "7"])[..]);
    q.sort = SortBy::CopiesDesc;
    assert_eq!(
        names(&s, &q),
        n(&[
            "echo.log",
            "alpha.PDF",
            "Bravo.txt",
            "charlie.mp4",
            "delta.iso",
            "tie.txt",
            "tie.txt"
        ])
    );
    q.sort = SortBy::CopiesAsc;
    assert_eq!(
        names(&s, &q),
        n(&[
            "Bravo.txt",
            "charlie.mp4",
            "delta.iso",
            "tie.txt",
            "tie.txt",
            "alpha.PDF",
            "echo.log"
        ])
    );
    assert_eq!(&ids(&s, &q)[3..5], &n(&["6", "7"])[..]);
}

#[test]
fn search_is_case_insensitive_on_name_and_path() {
    let s = loaded(&sample());
    let mut q = query();
    q.search = "BRAVO".into();
    assert_eq!(names(&s, &q), vec!["Bravo.txt"]);
    q.search = r"d:\y".into(); // path fragment only
    assert_eq!(names(&s, &q), vec!["alpha.PDF"]);
    q.search = "  alpha ".into(); // trimmed
    assert_eq!(names(&s, &q), vec!["alpha.PDF"]);
    q.search = ".pdf".into(); // extension
    assert_eq!(names(&s, &q), vec!["alpha.PDF"]);
    q.search = "nothing-matches".into();
    let page = s.query_groups(&q).unwrap();
    assert_eq!((page.total_matching, page.groups.len()), (0, 0));
    // A match through one copy still returns every copy of the group.
    q.search = r"\z\".into();
    assert_eq!(s.query_groups(&q).unwrap().groups[0].files.len(), 3);
}

#[test]
fn search_treats_wildcards_and_quotes_literally() {
    let s = loaded(&result(vec![
        group("1", 1, &[r"C:\a\100%_done.txt", r"C:\b\100%_done.txt"]),
        group("2", 1, &[r"C:\a\100xxdone.txt", r"C:\b\100xxdone.txt"]),
        group("3", 1, &[r"C:\a\it's [odd].txt", r"C:\b\it's [odd].txt"]),
    ]));
    let mut q = query();
    q.search = "%".into();
    assert_eq!(names(&s, &q), vec!["100%_done.txt"]);
    q.search = "_".into();
    assert_eq!(names(&s, &q), vec!["100%_done.txt"]);
    q.search = "100%_".into();
    assert_eq!(names(&s, &q), vec!["100%_done.txt"]);
    q.search = "100__done".into();
    assert!(names(&s, &q).is_empty());
    q.search = "it's [odd]".into();
    assert_eq!(names(&s, &q), vec!["it's [odd].txt"]);
    q.search = r"\".into();
    assert_eq!(
        s.query_groups(&q).unwrap().total_matching,
        3,
        "backslash is a literal (in every path)"
    );
    q.search = "'; DROP TABLE grp; --".into();
    assert!(names(&s, &q).is_empty());
    q.search = "a\0b".into(); // NUL is dropped, never truncates or errors
    assert!(s.query_groups(&q).is_ok());
    assert!(s.has_snapshot().unwrap());
}

#[test]
fn search_handles_unicode_names() {
    let s = loaded(&result(vec![
        group("1", 1, &[r"C:\ഫോട്ടോ\ചിത്രം.JPG", r"D:\ഫോട്ടോ\ചിത്രം.JPG"]),
        group("2", 1, &[r"C:\وثائق\تقرير.PDF", r"D:\وثائق\تقرير.PDF"]),
        group("3", 1, &[r"C:\x\ÉCOLE.txt", r"D:\x\ÉCOLE.txt"]),
        group("4", 1, &[r"C:\x\Straße.txt", r"D:\x\Straße.txt"]),
    ]));
    let mut q = query();
    q.search = "ചിത്രം".into();
    assert_eq!(names(&s, &q), vec!["ചിത്രം.JPG"]);
    q.search = "ഫോട്ടോ".into();
    assert_eq!(names(&s, &q), vec!["ചിത്രം.JPG"]);
    q.search = "تقرير".into();
    assert_eq!(names(&s, &q), vec!["تقرير.PDF"]);
    q.search = "école".into(); // folded across non-ASCII case
    assert_eq!(names(&s, &q), vec!["ÉCOLE.txt"]);
    q.search = "straße".into();
    assert_eq!(names(&s, &q), vec!["Straße.txt"]);
    // Extension filter and file ids on Unicode paths.
    q.search.clear();
    q.extensions = vec!["jpg".into()];
    let page = s.query_groups(&q).unwrap();
    assert_eq!(page.groups.len(), 1);
    assert_eq!(
        s.file_path(page.groups[0].files[0].id).unwrap().unwrap(),
        PathBuf::from(r"C:\ഫോട്ടോ\ചിത്രം.JPG")
    );
}

#[test]
fn filters_extension_drive_size_and_combinations() {
    let s = loaded(&sample());
    let mut q = query();
    q.extensions = vec!["PDF".into(), ".iso".into()];
    assert_eq!(names(&s, &q), vec!["alpha.PDF", "delta.iso"]);
    q.extensions.clear();

    q.drives = vec!["c".into()]; // drive letter without colon accepted
    assert_eq!(
        names(&s, &q),
        vec!["alpha.PDF", "Bravo.txt", "delta.iso", "echo.log"]
    );
    q.drives = vec![r"\\NAS\SHARE".into()];
    assert_eq!(names(&s, &q), vec!["delta.iso"]);
    q.drives = vec!["D:".into(), r"\\nas\share".into()];
    assert_eq!(names(&s, &q), vec!["alpha.PDF", "charlie.mp4", "delta.iso"]);
    q.drives.clear();

    // Categories: any copy in the category; "other" = everything not in a named one.
    q.categories = vec!["documents".into()];
    assert_eq!(names(&s, &q), vec!["alpha.PDF", "Bravo.txt"]);
    q.categories = vec!["videos".into(), "archives".into()];
    assert_eq!(names(&s, &q), vec!["charlie.mp4", "delta.iso"]);
    q.categories = vec!["other".into()];
    assert_eq!(names(&s, &q), vec!["echo.log"]);
    q.categories = vec!["email".into(), "nonsense".into()];
    assert!(names(&s, &q).is_empty());
    q.categories.clear();

    // Combined with search and sort; total_matching follows the filters.
    q.drives = vec!["C:".into()];
    q.search = "a".into();
    q.sort = SortBy::SizeDesc;
    let page = s.query_groups(&q).unwrap();
    assert_eq!(page.total_matching, 3);
    assert_eq!(
        page.groups
            .iter()
            .map(|g| g.name.as_str())
            .collect::<Vec<_>>(),
        vec!["delta.iso", "alpha.PDF", "Bravo.txt"]
    );

    let opts = s.filter_options().unwrap();
    assert_eq!(opts.extensions, vec!["iso", "log", "mp4", "pdf", "txt"]);
    assert_eq!(opts.drives, vec!["C:", "D:", r"\\nas\share"]);
    let cats: Vec<(String, u64)> = opts
        .categories
        .iter()
        .map(|c| (c.key.clone(), c.count))
        .collect();
    assert_eq!(
        cats,
        vec![
            ("documents".to_string(), 2),
            ("videos".to_string(), 1),
            ("archives".to_string(), 1),
            ("other".to_string(), 1)
        ]
    );
    assert_eq!(opts.categories[0].label, "Documents");
}

#[test]
fn category_counts_equal_what_the_filter_returns() {
    // A mixed group (a.jpg + b.mp4) counts once in each of its categories.
    let mut r = sample();
    r.groups
        .push(group("m", 9, &[r"C:\m\a.jpg", r"C:\m\b.mp4"]));
    let s = loaded(&r);
    let opts = s.filter_options().unwrap();
    for c in &opts.categories {
        let mut q = query();
        q.categories = vec![c.key.clone()];
        assert_eq!(
            s.query_groups(&q).unwrap().total_matching,
            c.count,
            "{}",
            c.key
        );
    }
}

fn dated(id: &str, name: &str, modified: Option<i64>) -> DuplicateGroup {
    let mut g = group(
        id,
        10,
        &[&format!(r"C:\a\{name}"), &format!(r"C:\b\{name}")],
    );
    for (i, f) in g.files.iter_mut().enumerate() {
        // The second copy is a day newer: the group's date is its newest copy.
        f.modified_timestamp = modified.map(|m| m + i as i64 * 86_400);
    }
    g
}

#[test]
fn last_modified_filter_and_sort() {
    const DAY: i64 = 86_400;
    let now = 2_000_000_000;
    let year = 365 * DAY;
    let r = result(vec![
        dated("new", "new.txt", Some(now - 10 * DAY)),
        dated("two", "two.txt", Some(now - 2 * year)),
        dated("four", "four.txt", Some(now - 4 * year)),
        dated("seven", "seven.txt", Some(now - 7 * year)),
        dated("none", "none.txt", None),
    ]);
    let s = loaded(&r);
    let page = |m: ModifiedFilter, sort: SortBy| -> Vec<String> {
        let mut q = query();
        q.modified = m;
        q.sort = sort;
        query::query_groups_at(&s.conn, &q, now)
            .unwrap()
            .groups
            .into_iter()
            .map(|g| g.name)
            .collect()
    };
    let by = SortBy::FileNameAsc;
    assert_eq!(page(ModifiedFilter::Any, by).len(), 5);
    assert_eq!(
        page(ModifiedFilter::Over1Year, by),
        vec!["four.txt", "seven.txt", "two.txt"]
    );
    assert_eq!(
        page(ModifiedFilter::Over3Years, by),
        vec!["four.txt", "seven.txt"]
    );
    assert_eq!(page(ModifiedFilter::Over5Years, by), vec!["seven.txt"]);
    // Recently modified: newest first, no date last.
    assert_eq!(
        page(ModifiedFilter::Any, SortBy::ModifiedDesc),
        vec!["new.txt", "two.txt", "four.txt", "seven.txt", "none.txt"]
    );
}

#[test]
fn default_sort_is_space_used_by_extra_copies() {
    // size x (copies - 1): a=500, b=10,000,000, c=300,000,000, d=2,000,000,000, e=30.
    let s = loaded(&sample());
    let mut q = query();
    q.sort = SortBy::default();
    assert_eq!(
        names(&s, &q),
        vec![
            "delta.iso",
            "charlie.mp4",
            "alpha.PDF",
            "Bravo.txt",
            "echo.log"
        ]
    );
}

#[test]
fn v4_migration_backfills_newest_modified() {
    let mut conn = Connection::open_in_memory().unwrap();
    schema::migrate(&mut conn, &schema::MIGRATIONS[..3]).unwrap();
    conn.execute_batch(
        "INSERT INTO grp (file_name, name_lower, ext_lower, size_bytes, copies, extra_bytes) \
         VALUES ('a.jpg', 'a.jpg', 'jpg', 1, 2, 1), ('b.jpg', 'b.jpg', 'jpg', 1, 2, 1);
         INSERT INTO file (group_id, file_name, path, path_lower, drive, modified) VALUES
           (1, 'a.jpg', 'C:/a.jpg', 'c:/a.jpg', 'C:', 100),
           (1, 'a.jpg', 'C:/x/a.jpg', 'c:/x/a.jpg', 'C:', 300),
           (2, 'b.jpg', 'C:/b.jpg', 'c:/b.jpg', 'C:', NULL);",
    )
    .unwrap();
    schema::migrate(&mut conn, schema::MIGRATIONS).unwrap();
    let v: Vec<Option<i64>> = conn
        .prepare("SELECT newest_modified FROM grp ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(v, vec![Some(300), None]);
}

#[test]
fn contains_path_matches_case_insensitively() {
    let s = loaded(&sample());
    assert!(s.contains_path(Path::new(r"c:\X\BRAVO.txt")).unwrap());
    assert!(s.contains_path(Path::new(r"\\?\C:\x\Bravo.txt")).unwrap());
    assert!(!s.contains_path(Path::new(r"C:\x\other.txt")).unwrap());
}

#[test]
fn paging_bounds() {
    let groups: Vec<_> = (0..700)
        .map(|i| {
            group(
                &format!("g{i}"),
                1,
                &[&format!(r"C:\a\f{i:04}.bin"), &format!(r"C:\b\f{i:04}.bin")],
            )
        })
        .collect();
    let s = loaded(&result(groups));
    let mut q = query();
    q.limit = 10_000;
    let page = s.query_groups(&q).unwrap();
    assert_eq!(page.groups.len(), 500, "limit capped");
    assert_eq!(page.total_matching, 700);
    q.offset = 500;
    let page = s.query_groups(&q).unwrap();
    assert_eq!(page.groups.len(), 200);
    assert_eq!(page.groups[0].name, "f0500.bin");
    q.offset = 700;
    assert!(s.query_groups(&q).unwrap().groups.is_empty());
    q.offset = u64::MAX;
    let page = s.query_groups(&q).unwrap();
    assert!(page.groups.is_empty());
    assert_eq!(page.total_matching, 700);
    q.offset = 0;
    q.limit = 0;
    let page = s.query_groups(&q).unwrap();
    assert!(page.groups.is_empty());
    assert_eq!(page.total_matching, 700);
    // Pages are contiguous and non-overlapping.
    q.limit = 100;
    let mut seen = Vec::new();
    for off in (0..700).step_by(100) {
        q.offset = off;
        seen.extend(names(&s, &q));
    }
    let mut sorted = seen.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!((seen.len(), sorted.len()), (700, 700));
}

#[test]
fn replace_snapshot_swaps_everything() {
    let mut s = loaded(&sample());
    s.replace_snapshot(&result(vec![group(
        "z",
        9,
        &[r"E:\one.txt", r"E:\two.txt"],
    )]))
    .unwrap();
    assert_eq!(names(&s, &query()), vec!["one.txt"]);
    assert_eq!(s.summary().unwrap().unwrap().groups, 1);
    // An empty scan is a valid snapshot (zero duplicates).
    s.replace_snapshot(&result(vec![])).unwrap();
    assert!(s.has_snapshot().unwrap());
    assert_eq!(s.query_groups(&query()).unwrap().total_matching, 0);
    let orphans: i64 = s
        .conn
        .query_row("SELECT COUNT(*) FROM file", [], |r| r.get(0))
        .unwrap();
    assert_eq!(orphans, 0);
}

#[test]
fn failed_replace_keeps_old_snapshot_intact() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snap.sqlite3");
    let mut s = Store::open(&path).unwrap();
    s.replace_snapshot(&sample()).unwrap();
    let before = s.query_groups(&query()).unwrap();
    let before_summary = s.summary().unwrap();

    // Fail after the 2nd group of a new, different snapshot has been written.
    let new = result(vec![
        group("n1", 1, &[r"E:\n1.txt", r"E:\n1b.txt"]),
        group("n2", 2, &[r"E:\n2.txt", r"E:\n2b.txt"]),
        group("n3", 3, &[r"E:\n3.txt", r"E:\n3b.txt"]),
    ]);
    let mut seen = 0;
    let err = s
        .write_snapshot(&new, &SnapshotMeta::default(), &mut |n| {
            seen = n + 1;
            if n == 1 {
                Err(StorageError::Io(std::io::Error::other("injected failure")))
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert!(matches!(err, StorageError::Io(_)));
    assert_eq!(seen, 2, "failure happened mid-insert");

    assert_eq!(s.query_groups(&query()).unwrap(), before);
    assert_eq!(s.summary().unwrap(), before_summary);
    // Same after reopening from disk (nothing half-committed).
    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!(s.query_groups(&query()).unwrap(), before);
    assert_eq!(s.summary().unwrap(), before_summary);
}

#[test]
fn sqlite_error_mid_insert_rolls_back_too() {
    let mut s = loaded(&sample());
    let before = s.query_groups(&query()).unwrap();
    s.conn
        .execute_batch(
            "CREATE TRIGGER boom BEFORE INSERT ON file WHEN NEW.file_name = 'boom.txt' \
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    let bad = result(vec![
        group("ok", 1, &[r"E:\fine.txt", r"E:\fine2.txt"]),
        group("bad", 1, &[r"E:\boom.txt", r"E:\boom2.txt"]),
    ]);
    assert!(s.replace_snapshot(&bad).is_err());
    assert_eq!(s.query_groups(&query()).unwrap(), before);
}

#[test]
fn corrupt_file_is_quarantined_and_store_starts_empty() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snapshot.sqlite3");
    std::fs::write(
        &path,
        b"this is not a sqlite database, just garbage \x00\xff\xfe".repeat(50),
    )
    .unwrap();
    let mut s = Store::open(&path).unwrap();
    assert_eq!(s.open_outcome(), OpenOutcome::RecoveredFromCorruption);
    assert!(!s.has_snapshot().unwrap());
    let quarantined: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("snapshot.sqlite3.corrupt-"))
        .collect();
    assert_eq!(quarantined.len(), 1, "{quarantined:?}");
    // The new store is fully usable.
    s.replace_snapshot(&sample()).unwrap();
    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!(s.open_outcome(), OpenOutcome::Existing);
    assert_eq!(s.query_groups(&query()).unwrap().total_matching, 5);
}

#[test]
fn damaged_pages_in_a_real_database_are_detected() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snapshot.sqlite3");
    {
        let mut s = Store::open(&path).unwrap();
        s.replace_snapshot(&sample()).unwrap();
    }
    // Overwrite pages after the header with junk, keeping the file a valid-looking database.
    let mut bytes = std::fs::read(&path).unwrap();
    assert!(bytes.len() > 8192);
    for b in bytes[4096..8192].iter_mut() {
        *b = 0xA5;
    }
    std::fs::write(&path, bytes).unwrap();
    let s = Store::open(&path).unwrap();
    assert_eq!(s.open_outcome(), OpenOutcome::RecoveredFromCorruption);
    assert!(!s.has_snapshot().unwrap());
}

#[test]
fn legacy_json_is_imported_once_and_renamed() {
    let dir = TempDir::new().unwrap();
    let json = dir.path().join("last_scan.json");
    std::fs::write(&json, serde_json::to_string(&sample()).unwrap()).unwrap();
    let mut s = Store::open_in_memory().unwrap();
    assert_eq!(s.import_legacy_json(&json).unwrap(), LegacyImport::Imported);
    assert!(!json.exists());
    assert!(dir.path().join("last_scan.json.imported").exists());
    assert_eq!(s.query_groups(&query()).unwrap().total_matching, 5);
    assert_eq!(
        s.import_legacy_json(&json).unwrap(),
        LegacyImport::NotPresent
    );
}

#[test]
fn legacy_json_never_overwrites_a_snapshot_and_bad_json_is_set_aside() {
    let dir = TempDir::new().unwrap();
    let json = dir.path().join("last_scan.json");
    std::fs::write(&json, serde_json::to_string(&sample()).unwrap()).unwrap();
    let mut s = Store::open_in_memory().unwrap();
    s.replace_snapshot(&result(vec![group("z", 1, &[r"E:\a.txt", r"E:\b.txt"])]))
        .unwrap();
    assert_eq!(
        s.import_legacy_json(&json).unwrap(),
        LegacyImport::SnapshotExists
    );
    assert!(json.exists());
    assert_eq!(s.query_groups(&query()).unwrap().total_matching, 1);

    let mut empty = Store::open_in_memory().unwrap();
    std::fs::write(&json, b"{ not json").unwrap();
    assert_eq!(
        empty.import_legacy_json(&json).unwrap(),
        LegacyImport::Unreadable
    );
    assert!(dir.path().join("last_scan.json.unreadable").exists());
    assert!(!empty.has_snapshot().unwrap());
}

#[test]
fn twenty_thousand_groups_first_page_is_fast() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("big.sqlite3");
    let mut s = Store::open(&path).unwrap();
    let groups: Vec<_> = (0..20_000u64)
        .map(|i| {
            let d = ["C", "D", "E"][(i % 3) as usize];
            let ext = ["jpg", "pdf", "docx", "mp4", "txt"][(i % 5) as usize];
            group(
                &format!("g{i}"),
                (i * 7919) % 50_000_000 + 1,
                &[
                    &format!(
                        r"{d}:\Users\someone\Documents\project{}\file_{i:05}.{ext}",
                        i % 97
                    ),
                    &format!(r"{d}:\Backup\old\project{}\file_{i:05}.{ext}", i % 89),
                    &format!(r"{d}:\Downloads\copy of file_{i:05}.{ext}"),
                ],
            )
        })
        .collect();
    let r = result(groups);
    let t = Instant::now();
    s.replace_snapshot(&r).unwrap();
    println!("20,000 groups / 60,000 files written in {:?}", t.elapsed());

    let mut q = query();
    q.limit = 100;
    for sort in [
        SortBy::ExtraSpaceDesc,
        SortBy::ModifiedDesc,
        SortBy::FileNameAsc,
        SortBy::FileNameDesc,
        SortBy::SizeDesc,
        SortBy::SizeAsc,
        SortBy::CopiesDesc,
        SortBy::CopiesAsc,
    ] {
        q.sort = sort;
        let t = Instant::now();
        let page = s.query_groups(&q).unwrap();
        let e = t.elapsed();
        println!("first page {sort:?}: {e:?}");
        assert_eq!(page.groups.len(), 100);
        assert_eq!(page.total_matching, 20_000);
        // Timing limits only apply to optimised builds.
        if !cfg!(debug_assertions) {
            assert!(e.as_millis() < 200, "{sort:?} took {e:?}");
        }
    }
    q.sort = SortBy::FileNameAsc;
    q.search = "project42".into();
    q.drives = vec!["D:".into()];
    q.extensions = vec!["pdf".into()];
    q.categories = vec!["documents".into()];
    q.modified = ModifiedFilter::Over1Year;
    let t = Instant::now();
    let page = s.query_groups(&q).unwrap();
    let e = t.elapsed();
    println!(
        "search+filters page: {e:?} ({} matching)",
        page.total_matching
    );
    // Timing limits only apply to optimised builds.
    if !cfg!(debug_assertions) {
        assert!(e.as_millis() < 200);
    }
    q = query();
    q.search = "file_19999".into();
    let t = Instant::now();
    let page = s.query_groups(&q).unwrap();
    let e = t.elapsed();
    println!("search-only page: {e:?} ({} matching)", page.total_matching);
    assert_eq!(page.total_matching, 1);
    // Timing limits only apply to optimised builds.
    if !cfg!(debug_assertions) {
        assert!(e.as_millis() < 200);
    }
}

#[test]
fn two_hundred_thousand_files_queries_are_fast() {
    const TOTAL_FILES: usize = 200_000;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("huge.sqlite3");
    let mut s = Store::open(&path).unwrap();
    let mut groups = Vec::new();
    let mut files = 0usize;
    let mut i = 0u64;
    while files < TOTAL_FILES {
        let mut n = 2 + (i % 4) as usize; // 2-5 files per group
        if TOTAL_FILES - files - n < 2 {
            n = TOTAL_FILES - files; // last group takes the remainder
        }
        let d = ["C", "D", "E"][(i % 3) as usize];
        let ext = ["jpg", "pdf", "docx", "mp4", "txt"][(i % 5) as usize];
        let paths: Vec<String> = (0..n)
            .map(|k| {
                format!(
                    r"{d}:\Users\someone\Documents\project{}\copy{k}\file_{i:06}.{ext}",
                    (i + k as u64) % 97
                )
            })
            .collect();
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        groups.push(group(&format!("g{i}"), (i * 7919) % 50_000_000 + 1, &refs));
        files += n;
        i += 1;
    }
    let total_groups = groups.len();
    let r = result(groups);
    let t = Instant::now();
    s.replace_snapshot(&r).unwrap();
    println!(
        "{total_groups} groups / {files} files written in {:?}",
        t.elapsed()
    );
    assert_eq!(files, TOTAL_FILES);

    let mut q = query();
    q.limit = 100;
    for sort in [
        SortBy::ExtraSpaceDesc,
        SortBy::ModifiedDesc,
        SortBy::FileNameAsc,
        SortBy::FileNameDesc,
        SortBy::SizeDesc,
        SortBy::SizeAsc,
        SortBy::CopiesDesc,
        SortBy::CopiesAsc,
    ] {
        q.sort = sort;
        let t = Instant::now();
        let page = s.query_groups(&q).unwrap();
        let e = t.elapsed();
        println!("200k first page {sort:?}: {e:?}");
        assert_eq!(page.groups.len(), 100);
        assert_eq!(page.total_matching as usize, total_groups);
        // Timing limits only apply to optimised builds.
        if !cfg!(debug_assertions) {
            assert!(e.as_millis() < 1000, "{sort:?} took {e:?}");
        }
    }
    q.sort = SortBy::FileNameAsc;
    q.search = "project42".into();
    q.drives = vec!["D:".into()];
    q.extensions = vec!["pdf".into()];
    q.categories = vec!["documents".into()];
    let t = Instant::now();
    let page = s.query_groups(&q).unwrap();
    let e = t.elapsed();
    println!(
        "200k search+filters page: {e:?} ({} matching)",
        page.total_matching
    );
    // Timing limits only apply to optimised builds.
    if !cfg!(debug_assertions) {
        assert!(e.as_millis() < 1000, "search+filters took {e:?}");
    }
    q = query();
    q.search = "file_005000".into();
    let t = Instant::now();
    let page = s.query_groups(&q).unwrap();
    let e = t.elapsed();
    println!(
        "200k search-only page: {e:?} ({} matching)",
        page.total_matching
    );
    assert_eq!(page.total_matching, 1);
    // Timing limits only apply to optimised builds.
    if !cfg!(debug_assertions) {
        assert!(e.as_millis() < 1000, "search-only took {e:?}");
    }
    // Removing 100 files (moving rows to file_removed / grp_removed) stays quick.
    let mut q = query();
    q.limit = 100;
    let ids: Vec<u64> = s
        .query_groups(&q)
        .unwrap()
        .groups
        .iter()
        .map(|g| g.files[0].id)
        .collect();
    let t = Instant::now();
    s.remove_files("timing", &ids, &[]).unwrap();
    let e = t.elapsed();
    println!("200k remove_files of 100 files: {e:?}");
    if !cfg!(debug_assertions) {
        assert!(e.as_millis() < 1000, "remove_files took {e:?}");
    }
    let at_scan = s.load_scan_result_at_scan().unwrap().unwrap();
    assert_eq!(at_scan.total_groups, total_groups);
}

#[test]
fn load_scan_result_round_trips_groups_files_and_totals() {
    let mut r = sample();
    // Fields the snapshot must keep so reports match the scan: modified time and group ids.
    r.groups[0].files[0].modified_timestamp = Some(1_700_000_000);
    r.groups[0].id = "grp-00001".into();
    let s = loaded(&r);
    let back = s.load_scan_result().unwrap().expect("snapshot present");
    assert_eq!(back, r);
    assert_eq!(back.total_groups, r.total_groups);
    assert_eq!(back.extra_copies, r.extra_copies);
    assert_eq!(back.extra_copies_bytes, r.extra_copies_bytes);
}

#[test]
fn load_scan_result_is_none_without_snapshot() {
    let s = Store::open_in_memory().unwrap();
    assert!(s.load_scan_result().unwrap().is_none());
}

#[test]
fn extension_filter_matches_any_file_in_the_group() {
    // The group is named after its first file (a.jpg) but also holds b.jpeg.
    let s = loaded(&result(vec![
        group("g1", 10, &[r"C:\p\a.jpg", r"C:\q\b.jpeg"]),
        group("g2", 20, &[r"C:\p\c.pdf", r"C:\q\d.pdf"]),
    ]));
    let mut q = query();
    q.extensions = vec!["jpeg".into()];
    assert_eq!(names(&s, &q), vec!["a.jpg"]);
    q.extensions = vec!["JPG".into()];
    assert_eq!(names(&s, &q), vec!["a.jpg"]);
    q.extensions = vec!["jpg".into(), "pdf".into()];
    assert_eq!(names(&s, &q).len(), 2);
    q.extensions = vec!["png".into()];
    assert!(names(&s, &q).is_empty());
    assert_eq!(
        s.filter_options().unwrap().extensions,
        vec!["jpeg", "jpg", "pdf"]
    );
}

#[test]
fn v3_migration_backfills_file_extensions() {
    let mut conn = Connection::open_in_memory().unwrap();
    schema::migrate(&mut conn, &schema::MIGRATIONS[..2]).unwrap();
    conn.execute_batch(
        "INSERT INTO grp (file_name, name_lower, ext_lower, size_bytes, copies, extra_bytes) \
         VALUES ('a.jpg', 'a.jpg', 'jpg', 1, 2, 1);
         INSERT INTO file (group_id, file_name, path, path_lower, drive) VALUES
           (1, 'a.JPG', 'C:/a.JPG', 'c:/a.jpg', 'C:'),
           (1, 'b.jpeg', 'C:/b.jpeg', 'c:/b.jpeg', 'C:'),
           (1, 'x.tar.GZ', 'C:/x.tar.GZ', 'c:/x.tar.gz', 'C:'),
           (1, 'noext', 'C:/noext', 'c:/noext', 'C:'),
           (1, '.bashrc', 'C:/.bashrc', 'c:/.bashrc', 'C:'),
           (1, 'trail.', 'C:/trail.', 'c:/trail.', 'C:');",
    )
    .unwrap();
    schema::migrate(&mut conn, schema::MIGRATIONS).unwrap();
    let exts: Vec<String> = conn
        .prepare("SELECT ext_lower FROM file ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(exts, vec!["jpg", "jpeg", "gz", "", "", ""]);
}

fn rec(path: &str, kept: &str) -> DeletionRecord {
    DeletionRecord {
        at_utc: "2026-12-07T09:00:00Z".into(),
        path: path.into(),
        size_bytes: 10,
        hash: "h".into(),
        kept_path: kept.into(),
        method: "recycle".into(),
        result: "recycled".into(),
        ..Default::default()
    }
}

fn ids_of(s: &Store, group: &str) -> Vec<u64> {
    let p = s.query_groups(&query()).unwrap();
    p.groups
        .iter()
        .find(|g| g.name == group)
        .map(|g| g.files.iter().map(|f| f.id).collect())
        .unwrap_or_default()
}

#[test]
fn v5_migration_keeps_rows_with_empty_hash() {
    let mut conn = Connection::open_in_memory().unwrap();
    schema::migrate(&mut conn, &schema::MIGRATIONS[..4]).unwrap();
    conn.execute_batch(
        "INSERT INTO scan VALUES (1, 's', '2026-12-06T10:00:00Z', '[]', 5, \
           '{\"count\":0,\"examples\":[]}', 0, 0, 1, 1, 1);
         INSERT INTO grp (file_name, name_lower, ext_lower, size_bytes, copies, extra_bytes) \
         VALUES ('a.jpg', 'a.jpg', 'jpg', 1, 2, 1);
         INSERT INTO file (group_id, file_name, path, path_lower, drive, modified) VALUES
           (1, 'a.jpg', 'C:/a.jpg', 'c:/a.jpg', 'C:', 100),
           (1, 'a.jpg', 'C:/x/a.jpg', 'c:/x/a.jpg', 'C:', 300);",
    )
    .unwrap();
    schema::migrate(&mut conn, schema::MIGRATIONS).unwrap();
    let (hash, files): (String, i64) = conn
        .query_row(
            "SELECT (SELECT hash FROM grp), (SELECT COUNT(*) FROM file)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(hash, "");
    assert_eq!(files, 2);
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM deletion", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

#[test]
fn remove_files_three_copies_becomes_two() {
    let mut s = loaded(&sample());
    let ids = ids_of(&s, "alpha.PDF");
    assert_eq!(ids.len(), 3);
    let before = s.summary().unwrap().unwrap();
    s.remove_files(
        "run1",
        &ids[..1],
        &[rec(r"C:\x\alpha.PDF", r"D:\y\alpha.pdf")],
    )
    .unwrap();
    let page = s.query_groups(&query()).unwrap();
    let g = page
        .groups
        .iter()
        .find(|g| g.name.starts_with("alpha"))
        .unwrap();
    assert_eq!(g.copies, 2);
    assert_eq!(g.files.len(), 2);
    assert!(g.files.iter().all(|f| f.id != ids[0]));
    let after = s.summary().unwrap().unwrap();
    assert_eq!(after.groups, before.groups);
    assert_eq!(after.extra_copies, before.extra_copies - 1);
    assert_eq!(after.extra_bytes, before.extra_bytes - 5_000_000);
    assert_eq!(after.deleted_files, 1);
    assert_eq!(
        after.last_deleted_at_utc.as_deref(),
        Some("2026-12-07T09:00:00Z")
    );
    let d = s.deletions().unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].path, r"C:\x\alpha.PDF");
    let name: String = s
        .conn
        .query_row("SELECT group_name FROM deletion", [], |r| r.get(0))
        .unwrap();
    assert_eq!(name, "alpha.PDF");
}

#[test]
fn remove_files_two_copies_drops_the_group_and_keeps_ids() {
    let mut s = loaded(&sample());
    let group_ids_before: Vec<String> = s
        .query_groups(&query())
        .unwrap()
        .groups
        .iter()
        .map(|g| g.id.clone())
        .collect();
    let ids = ids_of(&s, "charlie.mp4");
    s.remove_files("run1", &ids[..1], &[]).unwrap();
    let page = s.query_groups(&query()).unwrap();
    assert_eq!(page.total_matching, 4);
    assert!(page.groups.iter().all(|g| g.name != "charlie.mp4"));
    // The other group ids are unchanged, and the surviving file row is gone with its group.
    for g in &page.groups {
        assert!(group_ids_before.contains(&g.id));
    }
    let left: i64 = s
        .conn
        .query_row(
            "SELECT COUNT(*) FROM file WHERE id = ?1",
            [ids[1] as i64],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
    let sum = s.summary().unwrap().unwrap();
    assert_eq!(sum.groups, 4);
    assert_eq!(sum.extra_copies, 1 + 2 + 1 + 3);
}

#[test]
fn remove_files_renames_the_group_when_the_name_giver_goes() {
    let mut s = loaded(&result(vec![DuplicateGroup::new(
        "g",
        7,
        vec![
            file(r"C:\a\Apple.txt", 7),
            file(r"C:\b\banana.txt", 7),
            file(r"C:\c\banana.txt", 7),
        ],
    )]));
    let ids = ids_of(&s, "Apple.txt");
    let apple = s
        .file_details(&ids)
        .unwrap()
        .into_iter()
        .find(|d| d.path.ends_with("Apple.txt"))
        .unwrap();
    s.remove_files("r", &[apple.id], &[]).unwrap();
    let page = s.query_groups(&query()).unwrap();
    assert_eq!(page.groups[0].name, "banana.txt");
    assert_eq!(page.groups[0].copies, 2);
    let mut q = query();
    q.search = "banana".into();
    assert_eq!(s.query_groups(&q).unwrap().total_matching, 1);
    q.search = "apple".into();
    assert_eq!(s.query_groups(&q).unwrap().total_matching, 0);
    let r = s.load_scan_result().unwrap().unwrap();
    assert_eq!(r.groups[0].file_name, "banana.txt");
    assert_eq!(r.groups[0].extra_copies_bytes, 7);
}

#[test]
fn remove_files_ignores_unknown_ids() {
    let mut s = loaded(&sample());
    let before = s.query_groups(&query()).unwrap();
    s.remove_files("r", &[999_999, u64::MAX], &[]).unwrap();
    assert_eq!(s.query_groups(&query()).unwrap(), before);
}

#[test]
fn filters_and_counts_agree_after_removal() {
    let mut s = loaded(&sample());
    // Remove one of the two .mp4 copies (group gone) and one .log copy (group stays).
    let mp4 = ids_of(&s, "charlie.mp4");
    let log = ids_of(&s, "echo.log");
    s.remove_files("r", &[mp4[0], log[0]], &[]).unwrap();
    let opts = s.filter_options().unwrap();
    assert!(!opts.extensions.contains(&"mp4".to_string()));
    assert!(opts.extensions.contains(&"log".to_string()));
    let all = s.query_groups(&query()).unwrap();
    assert_eq!(all.total_matching, 4);
    for c in &opts.categories {
        let mut q = query();
        q.categories = vec![c.key.clone()];
        assert_eq!(
            s.query_groups(&q).unwrap().total_matching,
            c.count,
            "{}",
            c.key
        );
    }
    let e = all.groups.iter().find(|g| g.name == "echo.log").unwrap();
    assert_eq!(e.copies, 3);
    let sum = s.summary().unwrap().unwrap();
    assert_eq!(sum.groups, all.total_matching);
}

#[test]
fn file_details_and_group_files() {
    let s = loaded(&sample());
    let ids = ids_of(&s, "Bravo.txt");
    let d = s.file_details(&[ids[0], 424242]).unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].size_bytes, 500);
    assert_eq!(d[0].modified, None);
    assert_eq!(d[0].hash, "");
    let gid = d[0].group_id;
    assert_eq!(s.group_files(&[gid]).unwrap().len(), 2);
}

#[test]
fn a_new_snapshot_clears_the_deletion_record_and_hash_round_trips() {
    let mut s = loaded(&result(vec![DuplicateGroup::new(
        "g",
        7,
        vec![
            file(r"C:\a\x.txt", 7),
            file(r"C:\b\x.txt", 7),
            file(r"C:\c\x.txt", 7),
        ],
    )
    .with_hash("abc123")]));
    let ids = ids_of(&s, "x.txt");
    s.remove_files("r", &ids[..1], &[rec(r"C:\a\x.txt", r"C:\b\x.txt")])
        .unwrap();
    assert_eq!(
        s.load_scan_result().unwrap().unwrap().groups[0].hash,
        "abc123"
    );
    assert_eq!(s.file_details(&ids).unwrap()[0].hash, "abc123");
    assert_eq!(s.deletions().unwrap().len(), 1);
    s.replace_snapshot(&sample()).unwrap();
    assert!(s.deletions().unwrap().is_empty());
    let sum = s.summary().unwrap().unwrap();
    assert_eq!((sum.deleted_files, sum.last_deleted_at_utc), (0, None));
}

// ---- V6 (reports) ----

fn gone(path: &str, result: &str, size: u64) -> DeletionRecord {
    DeletionRecord {
        result: result.into(),
        size_bytes: size,
        ..rec(path, "k")
    }
}

#[test]
fn v6_migration_with_deletions_rebuilds_the_original_totals() {
    let mut conn = Connection::open_in_memory().unwrap();
    schema::migrate(&mut conn, &schema::MIGRATIONS[..5]).unwrap();
    // Live: 2 groups / 1 extra copy / 10 bytes. Two copies (10 bytes each) were deleted.
    conn.execute_batch(
        "INSERT INTO scan VALUES (1, 's', '2026-12-06T10:00:00Z', '[]', 5, \
           '{\"count\":0,\"examples\":[]}', 0, 0, 2, 1, 10);
         INSERT INTO deletion (run_id, at_utc, path, size_bytes, hash, group_name, kept_path, \
           method, result) VALUES
           ('r', 't', 'C:/a', 10, 'h', 'a', 'k', 'recycle', 'recycled'),
           ('r', 't', 'C:/b', 10, 'h', 'a', 'k', 'permanent', 'deleted');",
    )
    .unwrap();
    schema::migrate(&mut conn, schema::MIGRATIONS).unwrap();
    let (groups, extra, bytes, est): (i64, i64, i64, bool) = conn
        .query_row(
            "SELECT found_groups, found_extra_copies, found_extra_bytes, found_estimated \
             FROM scan",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!((groups, extra, bytes, est), (2, 3, 30, true));
    // Old rows read back with the new fields empty.
    let (at_local, reason, user): (String, String, String) = conn
        .query_row(
            "SELECT at_local, reason, windows_user FROM deletion LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (at_local.as_str(), reason.as_str(), user.as_str()),
        ("", "", "")
    );
}

#[test]
fn v6_migration_without_deletions_keeps_the_live_values() {
    let mut conn = Connection::open_in_memory().unwrap();
    schema::migrate(&mut conn, &schema::MIGRATIONS[..5]).unwrap();
    conn.execute_batch(
        "INSERT INTO scan VALUES (1, 's', '2026-12-06T10:00:00Z', '[]', 5, \
           '{\"count\":0,\"examples\":[]}', 0, 0, 4, 6, 99);",
    )
    .unwrap();
    schema::migrate(&mut conn, schema::MIGRATIONS).unwrap();
    let row: (i64, i64, i64, bool) = conn
        .query_row(
            "SELECT found_groups, found_extra_copies, found_extra_bytes, found_estimated \
             FROM scan",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(row, (4, 6, 99, false));
}

#[test]
fn removal_keeps_found_totals_and_the_scan_time_result() {
    let mut s = loaded(&sample());
    let original = s.load_scan_result().unwrap().unwrap();
    let facts = s.scan_facts().unwrap().unwrap();
    assert_eq!(facts.found_groups, original.total_groups as u64);
    assert_eq!(facts.found_extra_copies, original.extra_copies);
    assert_eq!(facts.found_extra_bytes, original.extra_copies_bytes);
    assert!(!facts.found_estimated);

    // 3 copies -> 2, and a 2-copy group is dropped.
    let alpha = ids_of(&s, "alpha.PDF");
    let bravo = ids_of(&s, "Bravo.txt");
    s.remove_files("r", &[alpha[0], bravo[0]], &[]).unwrap();
    let live = s.summary().unwrap().unwrap();
    assert_eq!(live.groups, original.total_groups as u64 - 1);
    assert!(live.extra_copies < original.extra_copies);
    assert_eq!(s.scan_facts().unwrap().unwrap(), facts);
    assert_eq!(s.load_scan_result_at_scan().unwrap().unwrap(), original);
    assert_eq!(
        s.load_scan_result().unwrap().unwrap().total_groups as u64,
        live.groups
    );

    // A second removal still rebuilds the same scan-time result.
    let mp4 = ids_of(&s, "charlie.mp4");
    s.remove_rows(&mp4[..1]).unwrap();
    assert_eq!(s.load_scan_result_at_scan().unwrap().unwrap(), original);
    assert_eq!(s.scan_facts().unwrap().unwrap(), facts);
}

#[test]
fn queries_see_only_live_rows_after_removal() {
    let mut s = loaded(&sample());
    let mp4 = ids_of(&s, "charlie.mp4");
    let path = s.file_path(mp4[0]).unwrap().unwrap();
    assert!(s.contains_path(&path).unwrap());
    s.remove_rows(&mp4[..1]).unwrap();
    assert!(ids_of(&s, "charlie.mp4").is_empty());
    assert!(!s
        .filter_options()
        .unwrap()
        .extensions
        .contains(&"mp4".to_string()));
    assert!(!s.contains_path(&path).unwrap());
    assert_eq!(s.file_path(mp4[0]).unwrap(), None);
}

#[test]
fn append_deletion_stores_skips_and_counts_only_gone_rows() {
    let mut s = loaded(&sample());
    let ids = ids_of(&s, "alpha.PDF");
    let a = s
        .append_deletion(&gone(r"C:\x\alpha.PDF", "recycled", 100))
        .unwrap();
    let b = s
        .append_deletion(&gone(r"D:\y\alpha.pdf", "skipped", 100))
        .unwrap();
    let c = s
        .append_deletion(&gone(r"D:\z\alpha.pdf", "not_attempted", 100))
        .unwrap();
    s.append_deletion(&gone(r"C:\q", "deleted", 7)).unwrap();
    assert!(a < b && b < c);
    let counts = s.deletion_counts().unwrap();
    assert_eq!(counts.rows, 4);
    assert_eq!(
        (
            counts.recycled,
            counts.permanent,
            counts.skipped,
            counts.not_attempted
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(counts.gone_bytes, 107);
    assert_eq!(s.deletions().unwrap().len(), 2);
    assert_eq!(s.summary().unwrap().unwrap().deleted_files, 2);
    // Appending alone does not take the file out of the results.
    assert_eq!(ids_of(&s, "alpha.PDF"), ids);
    // The group name comes from the file row.
    let name: String = s
        .conn
        .query_row("SELECT group_name FROM deletion WHERE id = ?1", [a], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(name, "alpha.PDF");
}

#[test]
fn deletion_rows_after_pages_in_id_order_with_all_fields() {
    let mut s = loaded(&sample());
    for i in 0..5 {
        let mut r = gone(&format!(r"C:\f{i}"), "recycled", i);
        r.run_id = "run".into();
        r.at_local = "2026-12-07 14:30:00".into();
        r.reason = "in_use".into();
        r.os_code = "0x20".into();
        r.windows_user = "user".into();
        r.pc_name = "PC".into();
        s.append_deletion(&r).unwrap();
    }
    let first = s.deletion_rows_after(0, 2).unwrap();
    assert_eq!(first.len(), 2);
    let next = s.deletion_rows_after(first[1].0, 10).unwrap();
    assert_eq!(next.len(), 3);
    assert!(next[0].0 > first[1].0 && next[0].0 < next[1].0);
    assert_eq!(next[0].1.path, r"C:\f2");
    assert_eq!(next[0].1.run_id, "run");
    assert_eq!(next[0].1.at_local, "2026-12-07 14:30:00");
    assert_eq!(next[0].1.reason, "in_use");
    assert_eq!(next[0].1.os_code, "0x20");
    assert_eq!(next[0].1.pc_name, "PC");
    assert!(s.deletion_rows_after(next[2].0, 10).unwrap().is_empty());
}

#[test]
fn a_new_snapshot_clears_the_log_removed_rows_and_report_columns() {
    let mut s = loaded(&sample());
    let ids = ids_of(&s, "Bravo.txt");
    s.remove_files("r", &ids[..1], &[rec(r"C:\x\Bravo.txt", "k")])
        .unwrap();
    s.set_scan_report(
        Path::new(r"C:\Reports\Scan 2026-12-06 1000"),
        "abc",
        Some("when"),
    )
    .unwrap();
    s.set_log_sync(Path::new(r"C:\Reports\x\Deletion log.csv"), 5, 99)
        .unwrap();
    let facts = s.scan_facts().unwrap().unwrap();
    assert_eq!(
        facts.report_dir.as_deref(),
        Some(Path::new(r"C:\Reports\Scan 2026-12-06 1000"))
    );
    assert_eq!(
        (
            facts.xlsx_sha256.as_str(),
            facts.log_last_id,
            facts.log_bytes
        ),
        ("abc", 5, 99)
    );
    assert_eq!(facts.xlsx_recreated_at.as_deref(), Some("when"));

    s.replace_snapshot(&sample()).unwrap();
    for table in ["deletion", "file_removed", "grp_removed"] {
        let n: i64 = s
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "{table}");
    }
    let facts = s.scan_facts().unwrap().unwrap();
    assert_eq!(facts.report_dir, None);
    assert_eq!(facts.log_path, None);
    assert_eq!(facts.xlsx_sha256, "");
    assert_eq!((facts.log_last_id, facts.log_bytes), (0, 0));
}

#[test]
fn report_setters_error_without_a_snapshot() {
    let mut s = Store::open_in_memory().unwrap();
    assert!(s.set_scan_report(Path::new(r"C:\x"), "h", None).is_err());
    assert!(s.set_log_sync(Path::new(r"C:\x"), 1, 1).is_err());
    assert!(s.scan_facts().unwrap().is_none());
    assert!(s.load_scan_result_at_scan().unwrap().is_none());
}

#[test]
fn remove_rows_rolls_back_on_error() {
    let mut s = loaded(&sample());
    let before = s.query_groups(&query()).unwrap();
    let at_scan = s.load_scan_result_at_scan().unwrap();
    let ids = ids_of(&s, "alpha.PDF");
    s.conn
        .execute_batch(
            "CREATE TRIGGER boom BEFORE UPDATE ON grp BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    assert!(s.remove_rows(&ids[..1]).is_err());
    assert_eq!(s.query_groups(&query()).unwrap(), before);
    let n: i64 = s
        .conn
        .query_row("SELECT COUNT(*) FROM file_removed", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
    assert_eq!(s.load_scan_result_at_scan().unwrap(), at_scan);
}

#[test]
fn trial_snapshot_keeps_trial_limited_at_scan() {
    let mut r = sample();
    r.trial_limited = true;
    let mut s = loaded(&r);
    let ids = ids_of(&s, "alpha.PDF");
    s.remove_rows(&ids[..1]).unwrap();
    assert!(s.load_scan_result_at_scan().unwrap().unwrap().trial_limited);
}

#[test]
fn load_report_source_is_at_scan_with_facts_and_counts() {
    let mut s = loaded(&sample());
    let original = s.load_scan_result().unwrap().unwrap();
    let ids = ids_of(&s, "alpha.PDF");
    s.remove_files("r", &ids[..1], &[rec(r"C:\x\alpha.PDF", "k")])
        .unwrap();
    let (result, unreadable, locations, facts, counts) = s.load_report_source().unwrap().unwrap();
    assert_eq!(result, original);
    assert_eq!((unreadable, locations.len()), (0, 0));
    assert_eq!(facts.found_groups, original.total_groups as u64);
    assert_eq!(counts.recycled, 1);
}
