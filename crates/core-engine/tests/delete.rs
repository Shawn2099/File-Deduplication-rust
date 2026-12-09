//! Delete planner and runner tests (delete plan chunk 5) over a fake file system.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use core_engine::delete::*;
use core_engine::protections::{ProtectionReason, ProtectionSet};
use platform::delete::{BinCheck, FileIdentity, NoBinReason, PermanentOutcome, RecycleOutcome};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

type Hook = Box<dyn Fn(&Fake, &Path)>;

#[derive(Clone)]
struct Entry {
    size: u64,
    modified: i64,
    exists: bool,
    identity: Option<FileIdentity>,
    bin: BinCheck,
    recycle: RecycleOutcome,
    perm: PermanentOutcome,
}

struct Fake {
    files: RefCell<HashMap<PathBuf, Entry>>,
    calls: RefCell<Vec<String>>,
    /// Runs when a path is recycled or deleted (to flip state mid-run).
    on_act: RefCell<Option<Hook>>,
}

fn ident(n: u8) -> FileIdentity {
    FileIdentity {
        volume_serial: 1,
        file_id: [n; 16],
        is_reparse_point: false,
        is_link: false,
        is_directory: false,
        is_read_only: false,
    }
}

impl Fake {
    fn new() -> Self {
        Fake {
            files: RefCell::new(HashMap::new()),
            calls: RefCell::new(Vec::new()),
            on_act: RefCell::new(None),
        }
    }
    fn add(&self, path: &str, n: u8) {
        self.files.borrow_mut().insert(
            PathBuf::from(path),
            Entry {
                size: 100,
                modified: 1000,
                exists: true,
                identity: Some(ident(n)),
                bin: BinCheck::Recycle,
                recycle: RecycleOutcome::Recycled,
                perm: PermanentOutcome::Deleted,
            },
        );
    }
    fn edit(&self, path: &str, f: impl FnOnce(&mut Entry)) {
        f(self.files.borrow_mut().get_mut(Path::new(path)).unwrap());
    }
    fn called(&self, what: &str) -> usize {
        self.calls
            .borrow()
            .iter()
            .filter(|c| c.starts_with(what))
            .count()
    }
    fn act(&self, p: &Path) {
        if let Some(f) = self.on_act.borrow().as_ref() {
            f(self, p);
        }
    }
}

impl DeleteFs for Fake {
    fn same_size_and_mtime(&self, p: &Path, size: u64, modified: i64) -> Result<bool, Missing> {
        match self.files.borrow().get(p) {
            Some(e) if e.exists => Ok(e.size == size && e.modified == modified),
            _ => Err(Missing),
        }
    }
    fn identity(&self, p: &Path) -> Option<FileIdentity> {
        self.files.borrow().get(p).and_then(|e| e.identity)
    }
    fn bin_check(&self, p: &Path, _size: u64) -> BinCheck {
        self.files.borrow().get(p).unwrap().bin
    }
    fn recycle(&self, p: &Path) -> RecycleOutcome {
        self.calls
            .borrow_mut()
            .push(format!("recycle {}", p.display()));
        self.act(p);
        self.files.borrow().get(p).unwrap().recycle
    }
    fn delete_permanently(&self, p: &Path) -> PermanentOutcome {
        self.calls
            .borrow_mut()
            .push(format!("perm {}", p.display()));
        self.act(p);
        self.files.borrow().get(p).unwrap().perm
    }
}

fn file(id: u64, path: &str) -> FileRef {
    FileRef {
        id,
        path: PathBuf::from(path),
        size: 100,
        modified: Some(1000),
    }
}

fn group(gid: u64, files: Vec<FileRef>) -> GroupCopies {
    GroupCopies {
        group_id: gid,
        files,
    }
}

/// Group 1: ids 1 and 2 (`C:\d\a.txt`, `C:\d\b.txt`), plus 3 as the copy that stays.
fn one_group() -> (Fake, Vec<GroupCopies>) {
    let fs = Fake::new();
    fs.add(r"C:\d\a.txt", 1);
    fs.add(r"C:\d\b.txt", 2);
    fs.add(r"C:\d\c.txt", 3);
    let g = group(
        1,
        vec![
            file(1, r"C:\d\a.txt"),
            file(2, r"C:\d\b.txt"),
            file(3, r"C:\d\c.txt"),
        ],
    );
    (fs, vec![g])
}

fn none() -> ProtectionSet {
    ProtectionSet::from_entries(vec![])
}

struct Done {
    out: Vec<FileOutcome>,
    end: RunEnd,
}

fn go(
    req: &[u64],
    mode: Mode,
    confirmed: &[u64],
    groups: &[GroupCopies],
    prot: &ProtectionSet,
    fs: &Fake,
) -> Done {
    let cancel = AtomicBool::new(false);
    go_cancel(req, mode, confirmed, groups, prot, fs, &cancel)
}

fn go_cancel(
    req: &[u64],
    mode: Mode,
    confirmed: &[u64],
    groups: &[GroupCopies],
    prot: &ProtectionSet,
    fs: &Fake,
    cancel: &AtomicBool,
) -> Done {
    let conf: HashSet<u64> = confirmed.iter().copied().collect();
    let mut out = Vec::new();
    let end = run(req, mode, &conf, groups, prot, fs, cancel, &mut |o| {
        out.push(o)
    });
    Done { out, end }
}

fn skipped(d: &Done, id: u64) -> Reason {
    match &d.out.iter().find(|o| o.id == id).unwrap().result {
        FileResult::Skipped(r) => *r,
        other => panic!("id {id} not skipped: {other:?}"),
    }
}

fn result(d: &Done, id: u64) -> FileResult {
    d.out.iter().find(|o| o.id == id).unwrap().result.clone()
}

#[test]
fn validate_rules() {
    let (_fs, groups) = one_group();
    assert_eq!(validate(&[1, 2], &groups, 10), Ok(()));
    assert_eq!(
        validate(&[1, 2, 3], &groups, 10),
        Err(RequestError::KeepOneCopy { group: 1 })
    );
    assert_eq!(
        validate(&[1, 99, 98], &groups, 10),
        Err(RequestError::UnknownIds(vec![98, 99]))
    );
    assert_eq!(validate(&[1, 2], &groups, 1), Err(RequestError::TooMany));
    let big: Vec<u64> = (0..=100_000).collect();
    assert_eq!(validate(&big, &groups, 100_000), Err(RequestError::TooMany));
    // Repeats count once.
    assert_eq!(validate(&[1, 1, 1], &groups, 1), Ok(()));
}

#[test]
fn recycles_and_records_kept_path() {
    let (fs, groups) = one_group();
    let d = go(&[1, 2], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(d.end, RunEnd::Finished);
    assert_eq!(result(&d, 1), FileResult::Recycled);
    assert_eq!(result(&d, 2), FileResult::Recycled);
    for o in &d.out {
        assert_eq!(o.kept_path.as_deref(), Some(Path::new(r"C:\d\c.txt")));
    }
    assert_eq!(fs.called("perm"), 0);
}

#[test]
fn all_copies_selected_never_deletes_anything_even_without_validate() {
    let (fs, groups) = one_group();
    let d = go(&[1, 2, 3], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(d.out.len(), 3);
    for id in 1..=3 {
        assert_eq!(skipped(&d, id), Reason::NoVerifiedCopyLeft);
    }
    assert_eq!(fs.called("recycle"), 0);
}

#[test]
fn kept_copy_changed_skips_the_group() {
    let (fs, groups) = one_group();
    fs.edit(r"C:\d\c.txt", |e| e.modified = 5);
    let d = go(&[1, 2], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::NoVerifiedCopyLeft);
    assert_eq!(skipped(&d, 2), Reason::NoVerifiedCopyLeft);
    assert_eq!(fs.called("recycle"), 0);
}

#[test]
fn kept_copy_missing_but_another_unselected_copy_is_fine() {
    let (fs, mut groups) = one_group();
    fs.add(r"C:\d\d.txt", 4);
    groups[0].files.push(file(4, r"C:\d\d.txt"));
    fs.edit(r"C:\d\c.txt", |e| e.exists = false);
    let d = go(&[1, 2], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(result(&d, 1), FileResult::Recycled);
    assert_eq!(
        d.out[0].kept_path.as_deref(),
        Some(Path::new(r"C:\d\d.txt"))
    );
}

#[test]
fn hard_link_target_is_skipped_and_kept_copy_must_differ() {
    let (fs, groups) = one_group();
    fs.edit(r"C:\d\b.txt", |e| e.identity = Some(ident(1)));
    let d = go(&[1], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::SameFileAsOtherCopy);
    // The only unselected copy is the same file as the target: nothing left to keep.
    let (fs, groups) = one_group();
    fs.edit(r"C:\d\c.txt", |e| e.identity = Some(ident(2)));
    let d = go(&[2], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 2), Reason::SameFileAsOtherCopy);
    assert_eq!(fs.called("recycle"), 0);
}

#[test]
fn cloud_and_protected_are_blocked() {
    let (fs, groups) = one_group();
    let prot = ProtectionSet::from_entries(vec![
        (PathBuf::from(r"C:\d\a.txt"), ProtectionReason::Cloud),
        (PathBuf::from(r"C:\d\b.txt"), ProtectionReason::Protected),
    ]);
    let d = go(&[1, 2], Mode::Recycle, &[], &groups, &prot, &fs);
    assert_eq!(skipped(&d, 1), Reason::CloudFolder);
    assert_eq!(skipped(&d, 2), Reason::ProtectedLocation);
    assert_eq!(fs.called("recycle"), 0);
}

#[test]
fn protected_kept_copy_does_not_count_as_last_copy() {
    let (fs, groups) = one_group();
    // c.txt is the only copy outside the request, and it sits in a protected location.
    let prot = ProtectionSet::from_entries(vec![(
        PathBuf::from(r"C:\d\c.txt"),
        ProtectionReason::Protected,
    )]);
    let d = go(&[1, 2], Mode::Recycle, &[], &groups, &prot, &fs);
    assert_eq!(skipped(&d, 1), Reason::NoVerifiedCopyLeft);
    assert_eq!(skipped(&d, 2), Reason::NoVerifiedCopyLeft);
    assert_eq!(fs.called("recycle"), 0);
}

#[test]
fn cloud_kept_copy_still_counts_as_last_copy() {
    let (fs, groups) = one_group();
    // c.txt is the only copy outside the request; a cloud-folder copy is still the user's file.
    let prot = ProtectionSet::from_entries(vec![(
        PathBuf::from(r"C:\d\c.txt"),
        ProtectionReason::Cloud,
    )]);
    let d = go(&[1, 2], Mode::Recycle, &[], &groups, &prot, &fs);
    for id in [1, 2] {
        assert!(
            !matches!(result(&d, id), FileResult::Skipped(_)),
            "id {id} was skipped"
        );
    }
    assert_eq!(fs.called("recycle"), 2);
}

#[test]
fn null_modified_long_path_and_path_form() {
    let (fs, mut groups) = one_group();
    groups[0].files[0].modified = None;
    let d = go(&[1], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::CannotVerify);

    let (fs, mut groups) = one_group();
    let long = format!(r"C:\d\{}.txt", "x".repeat(260));
    fs.add(&long, 9);
    groups[0].files.push(file(9, &long));
    let d = go(&[9], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 9), Reason::PathTooLong);

    // Win32 would strip the trailing dot or space and reach another file.
    let (fs, mut groups) = one_group();
    for (id, p) in [
        (5, r"C:\d\a.txt."),
        (6, r"C:\d\b.txt "),
        (7, r"C:\d.\b.txt"),
    ] {
        fs.add(p, 10 + id as u8);
        groups[0].files.push(file(id, p));
    }
    let d = go(&[5, 6, 7], Mode::Recycle, &[], &groups, &none(), &fs);
    for id in [5, 6, 7] {
        assert_eq!(skipped(&d, id), Reason::CannotVerify);
    }
    // Verbatim, relative and parent paths are refused too.
    let (fs, mut groups) = one_group();
    for (id, p) in [
        (5, r"\\?\C:\d\e.txt"),
        (6, r"d\f.txt"),
        (7, r"C:\d\..\g.txt"),
    ] {
        fs.add(p, 10 + id as u8);
        groups[0].files.push(file(id, p));
    }
    let d = go(&[5, 6, 7], Mode::Recycle, &[], &groups, &none(), &fs);
    for id in [5, 6, 7] {
        assert_eq!(skipped(&d, id), Reason::CannotVerify);
    }
    assert_eq!(fs.called("recycle"), 0);
}

#[test]
fn missing_changed_link_directory_and_no_identity() {
    let (fs, groups) = one_group();
    fs.edit(r"C:\d\a.txt", |e| e.exists = false);
    fs.edit(r"C:\d\b.txt", |e| e.size = 7);
    let d = go(&[1, 2], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::Missing);
    assert_eq!(skipped(&d, 2), Reason::ChangedSinceScan);

    for tweak in 0..3 {
        let (fs, groups) = one_group();
        fs.edit(r"C:\d\a.txt", |e| match tweak {
            0 => e.identity = None,
            1 => e.identity.as_mut().unwrap().is_link = true,
            _ => e.identity.as_mut().unwrap().is_directory = true,
        });
        let d = go(&[1], Mode::Recycle, &[], &groups, &none(), &fs);
        assert_eq!(skipped(&d, 1), Reason::CannotVerify);
        assert_eq!(fs.called("recycle"), 0);
    }
}

#[test]
fn bin_turns_off_between_preview_and_start() {
    let (fs, groups) = one_group();
    let p = preview(&[1, 2], Mode::Recycle, &groups, &none(), &fs);
    assert_eq!(p.recyclable.count, 2);
    for path in [r"C:\d\a.txt", r"C:\d\b.txt"] {
        fs.edit(path, |e| e.bin = BinCheck::NoBin(NoBinReason::BinOff));
    }
    // Nothing is confirmed for permanent, so nothing may be deleted.
    let d = go(&[1, 2], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::RecycleBinNotAvailable);
    assert_eq!(skipped(&d, 2), Reason::RecycleBinNotAvailable);
    assert_eq!(fs.called("recycle") + fs.called("perm"), 0);
}

#[test]
fn confirmed_no_bin_file_goes_permanent_and_recyclable_confirmed_is_recycled() {
    let (fs, groups) = one_group();
    fs.edit(r"C:\d\a.txt", |e| {
        e.bin = BinCheck::NoBin(NoBinReason::Network)
    });
    // Id 2 is confirmed but its bin is fine: the safer outcome wins.
    let d = go(&[1, 2], Mode::Recycle, &[1, 2], &groups, &none(), &fs);
    assert_eq!(result(&d, 1), FileResult::DeletedPermanently);
    assert_eq!(result(&d, 2), FileResult::Recycled);
    assert_eq!(fs.called("perm"), 1);
}

#[test]
fn recycle_refusal_is_never_switched_to_permanent() {
    let (fs, groups) = one_group();
    fs.edit(r"C:\d\a.txt", |e| e.recycle = RecycleOutcome::Refused);
    let d = go(&[1], Mode::Recycle, &[1], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::RecycleBinRefused);
    assert_eq!(fs.called("perm"), 0);
}

#[test]
fn permanent_mode_needs_confirmation_and_skips_read_only() {
    let (fs, groups) = one_group();
    let d = go(&[1, 2], Mode::Permanent, &[2], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::NotConfirmed);
    assert_eq!(result(&d, 2), FileResult::DeletedPermanently);
    assert_eq!(fs.called("perm"), 1);

    let (fs, groups) = one_group();
    fs.edit(r"C:\d\a.txt", |e| {
        e.identity.as_mut().unwrap().is_read_only = true
    });
    let d = go(&[1], Mode::Permanent, &[1], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::ReadOnly);
    assert_eq!(fs.called("perm"), 0);
    // The same file in recycle mode with a confirmed no-bin file is also left alone.
    fs.edit(r"C:\d\a.txt", |e| {
        e.bin = BinCheck::NoBin(NoBinReason::Unknown)
    });
    let d = go(&[1], Mode::Recycle, &[1], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::ReadOnly);
    assert_eq!(fs.called("perm"), 0);
}

fn ten_files() -> (Fake, Vec<GroupCopies>) {
    let fs = Fake::new();
    let mut files = Vec::new();
    for i in 1..=11u64 {
        let p = format!(r"C:\d\f{i:02}.txt");
        fs.add(&p, i as u8);
        files.push(file(i, &p));
    }
    (fs, vec![group(1, files)])
}

#[test]
fn windows_permanent_delete_halts_the_run() {
    for bad in [
        RecycleOutcome::DeletedPermanentlyByWindows,
        RecycleOutcome::GoneUnconfirmed,
    ] {
        let (fs, groups) = ten_files();
        fs.edit(r"C:\d\f03.txt", |e| e.recycle = bad);
        let req: Vec<u64> = (1..=10).collect();
        let d = go(&req, Mode::Recycle, &[], &groups, &none(), &fs);
        assert_eq!(d.end, RunEnd::HaltedUnexpectedPermanent);
        assert_eq!(d.out.len(), 10);
        assert_eq!(result(&d, 2), FileResult::Recycled);
        assert!(matches!(
            result(&d, 3),
            FileResult::DeletedPermanentlyByWindows | FileResult::GoneUnconfirmed
        ));
        for id in 4..=10 {
            assert_eq!(skipped(&d, id), Reason::NotAttempted);
        }
        assert_eq!(fs.called("recycle"), 3);
    }
}

#[test]
fn cancel_midway_leaves_the_rest_not_attempted() {
    let (fs, groups) = ten_files();
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    *fs.on_act.borrow_mut() = Some(Box::new(move |fs, _| {
        if fs.called("recycle") == 4 {
            c2.store(true, Ordering::Relaxed);
        }
    }));
    let req: Vec<u64> = (1..=10).collect();
    let d = go_cancel(&req, Mode::Recycle, &[], &groups, &none(), &fs, &cancel);
    assert_eq!(d.end, RunEnd::Stopped);
    assert_eq!(d.out.len(), 10);
    assert_eq!(fs.called("recycle"), 4);
    for id in 5..=10 {
        assert_eq!(skipped(&d, id), Reason::NotAttempted);
    }
}

#[test]
fn failures_map_to_reasons_and_never_stop_the_run() {
    let (fs, groups) = ten_files();
    fs.edit(r"C:\d\f01.txt", |e| {
        e.recycle = RecycleOutcome::Failed {
            hr: platform::delete::HR_IN_USE,
        }
    });
    fs.edit(r"C:\d\f02.txt", |e| {
        e.recycle = RecycleOutcome::Failed {
            hr: 0x8000_4005_u32 as i32,
        }
    });
    fs.edit(r"C:\d\f03.txt", |e| {
        e.bin = BinCheck::NoBin(NoBinReason::Network)
    });
    fs.edit(r"C:\d\f03.txt", |e| {
        e.perm = PermanentOutcome::Failed { code: 32 }
    });
    fs.edit(r"C:\d\f04.txt", |e| {
        e.bin = BinCheck::NoBin(NoBinReason::Network)
    });
    fs.edit(r"C:\d\f04.txt", |e| {
        e.perm = PermanentOutcome::Failed { code: 5 }
    });
    let d = go(
        &[1, 2, 3, 4, 5],
        Mode::Recycle,
        &[3, 4],
        &groups,
        &none(),
        &fs,
    );
    assert_eq!(d.end, RunEnd::Finished);
    assert_eq!(skipped(&d, 1), Reason::InUse);
    assert_eq!(skipped(&d, 2), Reason::Failed);
    assert_eq!(d.out[1].os_code, Some(0x8000_4005_u32 as i32 as i64));
    assert_eq!(skipped(&d, 3), Reason::InUse);
    assert_eq!(skipped(&d, 4), Reason::AccessDenied);
    assert_eq!(result(&d, 5), FileResult::Recycled);
}

#[test]
fn preview_counts_and_bytes_by_reason() {
    let (fs, groups) = ten_files();
    fs.edit(r"C:\d\f01.txt", |e| {
        e.bin = BinCheck::NoBin(NoBinReason::Network)
    });
    fs.edit(r"C:\d\f02.txt", |e| {
        e.bin = BinCheck::NoBin(NoBinReason::Network)
    });
    fs.edit(r"C:\d\f03.txt", |e| {
        e.bin = BinCheck::NoBin(NoBinReason::TooBig)
    });
    fs.edit(r"C:\d\f04.txt", |e| e.exists = false);
    let p = preview(&[1, 2, 3, 4, 5, 6], Mode::Recycle, &groups, &none(), &fs);
    assert_eq!((p.recyclable.count, p.recyclable.bytes), (2, 200));
    assert_eq!(p.recyclable.ids, vec![5, 6]);
    assert_eq!((p.no_bin.count, p.no_bin.bytes), (3, 300));
    assert_eq!(p.no_bin.by_reason.len(), 2);
    let net = p
        .no_bin
        .by_reason
        .iter()
        .find(|c| c.reason == NoBinReason::Network)
        .unwrap();
    assert_eq!((net.count, net.bytes), (2, 200));
    assert_eq!(p.blocked, vec![(4, Reason::Missing)]);
    assert_eq!(fs.called("recycle") + fs.called("perm"), 0);

    let p = preview(&[1, 2], Mode::Permanent, &groups, &none(), &fs);
    assert_eq!(p.no_bin.count, 2);
    assert!(p.no_bin.by_reason.is_empty());
    assert_eq!(p.recyclable.count, 0);
}

#[test]
fn result_does_not_depend_on_order() {
    let run_with = |req: &[u64], reverse: bool| {
        let (fs, mut groups) = one_group();
        if reverse {
            groups[0].files.reverse();
        }
        // Two names for one file among the unselected copies, and a changed one.
        fs.edit(r"C:\d\b.txt", |e| e.modified = 9);
        let d = go(req, Mode::Recycle, &[], &groups, &none(), &fs);
        let mut v: Vec<(u64, FileResult, Option<PathBuf>)> = d
            .out
            .iter()
            .map(|o| (o.id, o.result.clone(), o.kept_path.clone()))
            .collect();
        v.sort_by_key(|x| x.0);
        v
    };
    let a = run_with(&[1, 2], false);
    assert_eq!(a, run_with(&[2, 1], true));
    assert_eq!(a, run_with(&[2, 1], false));
    assert_eq!(a[0].1, FileResult::Recycled);
}

#[test]
fn groups_run_in_group_then_path_order() {
    let (fs, mut groups) = one_group();
    fs.add(r"C:\e\z.txt", 20);
    fs.add(r"C:\e\y.txt", 21);
    fs.add(r"C:\e\k.txt", 22);
    groups.push(group(
        2,
        vec![
            file(20, r"C:\e\z.txt"),
            file(21, r"C:\e\y.txt"),
            file(22, r"C:\e\k.txt"),
        ],
    ));
    let d = go(&[21, 20, 2, 1], Mode::Recycle, &[], &groups, &none(), &fs);
    let ids: Vec<u64> = d.out.iter().map(|o| o.id).collect();
    assert_eq!(ids, vec![1, 2, 21, 20]);
}

/// The same path stored in two groups (overlapping scan roots): group 1 = {x, y}, group 2 =
/// {x, z}. Ticking y in group 1 and x in group 2 must not leave group 1 with no copy, in
/// either group order and whatever the case of the path.
#[test]
fn path_requested_in_another_group_is_never_the_kept_copy() {
    for flip in [false, true] {
        let fs = Fake::new();
        fs.add(r"C:\d\x.txt", 1);
        fs.add(r"C:\d\y.txt", 2);
        fs.add(r"C:\d\z.txt", 4);
        *fs.on_act.borrow_mut() = Some(Box::new(|fs, p| {
            fs.edit(&p.to_string_lossy(), |e| e.exists = false)
        }));
        let g1 = group(1, vec![file(1, r"C:\D\X.TXT"), file(2, r"C:\d\y.txt")]);
        let g2 = group(2, vec![file(3, r"C:\d\x.txt"), file(4, r"C:\d\z.txt")]);
        // Fake paths are exact: let the upper-case copy reach the same entry.
        let e = fs.files.borrow()[Path::new(r"C:\d\x.txt")].clone();
        fs.files
            .borrow_mut()
            .insert(PathBuf::from(r"C:\D\X.TXT"), e);
        let groups = if flip { vec![g2, g1] } else { vec![g1, g2] };
        // validate rejects it up front; preview and run still protect it on their own.
        assert_eq!(
            validate(&[2, 3], &groups, 10),
            Err(RequestError::KeepOneCopy { group: 1 })
        );
        assert_eq!(validate(&[3], &groups, 10), Ok(()));

        let p = preview(&[2, 3], Mode::Recycle, &groups, &none(), &fs);
        assert_eq!(p.blocked, vec![(2, Reason::NoVerifiedCopyLeft)]);
        assert_eq!(p.recyclable.ids, vec![3]);

        let d = go(&[2, 3], Mode::Recycle, &[], &groups, &none(), &fs);
        assert_eq!(skipped(&d, 2), Reason::NoVerifiedCopyLeft);
        assert_eq!(result(&d, 3), FileResult::Recycled);
        assert_eq!(
            d.out
                .iter()
                .find(|o| o.id == 3)
                .unwrap()
                .kept_path
                .as_deref(),
            Some(Path::new(r"C:\d\z.txt"))
        );
        assert!(fs.files.borrow()[Path::new(r"C:\d\y.txt")].exists);
        assert_eq!(fs.called("recycle"), 1);
    }
}

// ---- Network shares (SoleCopy 1.0.0 blocker: every share file was "Cannot be checked") ----

const NET_A: &str = r"\\10.10.153.208\SoleCopyTest\Archive\a.txt";
const NET_B: &str = r"\\10.10.153.208\SoleCopyTest\Archive\b.txt";
const NET_C: &str = r"\\10.10.153.208\SoleCopyTest\Backup\c.txt";

/// A share file as the real `bin_check` sees it: no Recycle Bin on a network path.
fn add_net(fs: &Fake, path: &str, n: u8) {
    fs.add(path, n);
    fs.edit(path, |e| {
        e.bin = BinCheck::NoBin(NoBinReason::Network);
        e.identity = e.identity.map(|i| FileIdentity {
            volume_serial: 7,
            ..i
        });
    });
}

/// Group 1: two share copies (ids 1, 2) and one local copy (id 3).
fn mixed_group() -> (Fake, Vec<GroupCopies>) {
    let fs = Fake::new();
    add_net(&fs, NET_A, 1);
    add_net(&fs, NET_B, 2);
    fs.add(r"C:\d\c.txt", 3);
    let g = group(
        1,
        vec![file(1, NET_A), file(2, NET_B), file(3, r"C:\d\c.txt")],
    );
    (fs, vec![g])
}

#[test]
fn share_files_go_to_the_permanent_group_with_the_network_reason() {
    let (fs, groups) = mixed_group();
    let p = preview(&[1, 2], Mode::Recycle, &groups, &none(), &fs);
    assert!(p.blocked.is_empty(), "{:?}", p.blocked);
    assert_eq!(p.recyclable.count, 0);
    assert_eq!(p.no_bin.ids, vec![1, 2]);
    assert_eq!(
        p.no_bin.by_reason,
        vec![ReasonCount {
            reason: NoBinReason::Network,
            count: 2,
            bytes: 200
        }]
    );
    // Not confirmed: nothing is touched, and nothing is ever recycled.
    let d = go(&[1, 2], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::RecycleBinNotAvailable);
    assert_eq!(fs.called("recycle") + fs.called("perm"), 0);
    // Confirmed in pop-up 2b: deleted permanently, the local copy stays.
    let d = go(&[1, 2], Mode::Recycle, &[1, 2], &groups, &none(), &fs);
    assert_eq!(result(&d, 1), FileResult::DeletedPermanently);
    assert_eq!(result(&d, 2), FileResult::DeletedPermanently);
    for o in &d.out {
        assert_eq!(o.kept_path.as_deref(), Some(Path::new(r"C:\d\c.txt")));
    }
    assert_eq!(fs.called("recycle"), 0);
    assert_eq!(fs.called("perm"), 2);
}

#[test]
fn local_copy_deleted_while_a_share_copy_stays() {
    let (fs, groups) = mixed_group();
    let d = go(&[3], Mode::Recycle, &[], &groups, &none(), &fs);
    assert_eq!(result(&d, 3), FileResult::Recycled);
    // Path order: the first share copy is the verified one that stays.
    assert_eq!(d.out[0].kept_path.as_deref(), Some(Path::new(NET_A)));
}

#[test]
fn share_copy_deleted_while_another_share_copy_stays() {
    let fs = Fake::new();
    add_net(&fs, NET_A, 1);
    add_net(&fs, NET_C, 2);
    let groups = vec![group(1, vec![file(1, NET_A), file(2, NET_C)])];
    let d = go(&[1], Mode::Permanent, &[1], &groups, &none(), &fs);
    assert_eq!(result(&d, 1), FileResult::DeletedPermanently);
    assert_eq!(d.out[0].kept_path.as_deref(), Some(Path::new(NET_C)));
}

#[test]
fn share_file_identity_checks_still_fail_closed() {
    // No file id from the server: refused, never deleted.
    let (fs, groups) = mixed_group();
    fs.edit(NET_A, |e| e.identity = None);
    let d = go(&[1], Mode::Permanent, &[1], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::CannotVerify);
    // The only kept copy is the same file as the selected one (or a server that reports one
    // id for every file): refused.
    let (fs, groups) = mixed_group();
    fs.edit(r"C:\d\c.txt", |e| e.identity = Some(ident(1)));
    fs.edit(NET_A, |e| e.identity = Some(ident(1)));
    let d = go(&[1, 2], Mode::Permanent, &[1, 2], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::SameFileAsOtherCopy);
    // The kept local copy cannot be identified and the other share copy is requested too.
    let (fs, groups) = mixed_group();
    fs.edit(r"C:\d\c.txt", |e| e.identity = None);
    let d = go(&[1, 2], Mode::Permanent, &[1, 2], &groups, &none(), &fs);
    assert_eq!(skipped(&d, 1), Reason::NoVerifiedCopyLeft);
    assert_eq!(skipped(&d, 2), Reason::NoVerifiedCopyLeft);
    assert_eq!(fs.called("perm"), 0);
}

/// What an older scan stored: `\\?\UNC\...` paths. Read through `plain_form` (as the app's
/// `load_groups` does) they delete like new scans; passed on unchanged they are refused.
#[test]
fn verbatim_share_paths_from_older_scans() {
    use core_engine::plain_path::plain_form;
    let verbatim = |p: &str| format!(r"\\?\UNC\{}", &p[2..]);
    let stored = |id: u64, p: &str| FileRef {
        id,
        path: plain_form(Path::new(&verbatim(p))),
        size: 100,
        modified: Some(1000),
    };
    let (fs, _) = mixed_group();
    let groups = vec![group(
        1,
        vec![stored(1, NET_A), stored(2, NET_B), file(3, r"C:\d\c.txt")],
    )];
    assert_eq!(groups[0].files[0].path, PathBuf::from(NET_A));
    let p = preview(&[1, 3], Mode::Recycle, &groups, &none(), &fs);
    assert!(p.blocked.is_empty(), "{:?}", p.blocked);
    assert_eq!(p.recyclable.ids, vec![3]);
    assert_eq!(p.no_bin.ids, vec![1]);

    // Without the read-side normalisation the verbatim form is refused before any check.
    let raw = vec![group(
        1,
        vec![file(1, &verbatim(NET_A)), file(3, r"C:\d\c.txt")],
    )];
    let p = preview(&[1], Mode::Permanent, &raw, &none(), &fs);
    assert_eq!(p.blocked, vec![(1, Reason::CannotVerify)]);
    // And a local copy whose only other copy is a raw verbatim share path has no kept copy.
    let p = preview(&[3], Mode::Recycle, &raw, &none(), &fs);
    assert_eq!(p.blocked, vec![(3, Reason::NoVerifiedCopyLeft)]);
}

/// One share file stored in two groups, once verbatim (older scan root form) and once plain:
/// after `plain_form` both are one path, so requesting it in one group means it never counts
/// as the copy that stays in the other.
#[test]
fn same_share_file_in_two_forms_is_one_path_for_rule_7() {
    use core_engine::plain_path::plain_form;
    let fs = Fake::new();
    add_net(&fs, NET_A, 1);
    add_net(&fs, NET_B, 2);
    add_net(&fs, NET_C, 4);
    let verbatim_a = plain_form(Path::new(&format!(r"\\?\UNC\{}", &NET_A[2..])));
    let g1 = group(
        1,
        vec![
            FileRef {
                id: 1,
                path: verbatim_a,
                size: 100,
                modified: Some(1000),
            },
            file(2, NET_B),
        ],
    );
    let g2 = group(2, vec![file(3, NET_A), file(4, NET_C)]);
    let groups = vec![g1, g2];
    assert_eq!(
        validate(&[2, 3], &groups, 10),
        Err(RequestError::KeepOneCopy { group: 1 })
    );
    let p = preview(&[2, 3], Mode::Permanent, &groups, &none(), &fs);
    assert_eq!(p.blocked, vec![(2, Reason::NoVerifiedCopyLeft)]);
    assert_eq!(p.no_bin.ids, vec![3]);
}
