//! Delete planner and runner (delete plan chunk 5): every decision about which selected
//! copies may be deleted, and how, in one pure module. It calls no Windows API: everything
//! that touches a file goes through [`DeleteFs`], whose real implementation wraps
//! `platform::delete` and [`crate::completion::matches_snapshot`], and whose test
//! implementation is a fake.
//!
//! Permanence is decided in exactly one place, rule 8 inside [`run`]. A file is deleted
//! permanently only if its id is in the confirmed set; a file shown as recyclable is never
//! switched to a permanent delete (plan sections 1.4 and 3.2).

use crate::protections::{ProtectionReason, ProtectionSet};
use platform::delete::{
    normal_absolute, path_too_long, permanent_failure_kind, recycle_failure_kind, BinCheck,
    FailureKind, FileIdentity, NoBinReason, PermanentOutcome, RecycleOutcome,
};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The path does not exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Missing;

/// Everything the planner asks of the file system. Never reads file content.
pub trait DeleteFs {
    /// The path is a regular file (not a directory or a link) of exactly `size` bytes whose
    /// modified time is `modified` (whole seconds). `Err(Missing)` if it does not exist.
    fn same_size_and_mtime(&self, p: &Path, size: u64, modified: i64) -> Result<bool, Missing>;
    /// Volume serial and file id, or `None` when they cannot be read.
    fn identity(&self, p: &Path) -> Option<FileIdentity>;
    /// Layer 1 Recycle Bin pre-check.
    fn bin_check(&self, p: &Path, size: u64) -> BinCheck;
    fn recycle(&self, p: &Path) -> RecycleOutcome;
    fn delete_permanently(&self, p: &Path) -> PermanentOutcome;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Recycle,
    Permanent,
}

/// One stored copy.
#[derive(Debug, Clone)]
pub struct FileRef {
    pub id: u64,
    pub path: PathBuf,
    pub size: u64,
    /// Whole seconds since the epoch; `None` for results saved before it was recorded.
    pub modified: Option<i64>,
}

/// Every stored copy of one duplicate group (not only the selected ones).
#[derive(Debug, Clone)]
pub struct GroupCopies {
    pub group_id: u64,
    pub files: Vec<FileRef>,
}

/// Reason codes (plan section 3.5): one list for the planner, the CSV and the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    ProtectedLocation,
    CloudFolder,
    KeepOneCopy,
    PathTooLong,
    CannotVerify,
    Missing,
    ChangedSinceScan,
    NoVerifiedCopyLeft,
    SameFileAsOtherCopy,
    RecycleBinNotAvailable,
    RecycleBinRefused,
    InUse,
    AccessDenied,
    DriveUnavailable,
    ReadOnly,
    NotAttempted,
    /// Permanent delete without the user's confirmation for this file; nothing was touched.
    NotConfirmed,
    Failed,
}

impl Reason {
    pub fn code(self) -> &'static str {
        match self {
            Reason::ProtectedLocation => "protected_location",
            Reason::CloudFolder => "cloud_folder",
            Reason::KeepOneCopy => "keep_one_copy",
            Reason::PathTooLong => "path_too_long",
            Reason::CannotVerify => "cannot_verify",
            Reason::Missing => "missing",
            Reason::ChangedSinceScan => "changed_since_scan",
            Reason::NoVerifiedCopyLeft => "no_verified_copy_left",
            Reason::SameFileAsOtherCopy => "same_file_as_other_copy",
            Reason::RecycleBinNotAvailable => "recycle_bin_not_available",
            Reason::RecycleBinRefused => "recycle_bin_refused",
            Reason::InUse => "in_use",
            Reason::AccessDenied => "access_denied",
            Reason::DriveUnavailable => "drive_unavailable",
            Reason::ReadOnly => "read_only",
            Reason::NotAttempted => "not_attempted",
            Reason::NotConfirmed => "not_confirmed",
            Reason::Failed => "failed",
        }
    }

    /// The text shown and written to the record.
    pub fn text(self) -> &'static str {
        match self {
            Reason::ProtectedLocation => "Protected location, never deleted",
            Reason::CloudFolder => "Cloud folder, never deleted",
            Reason::KeepOneCopy => "At least one copy must stay",
            Reason::PathTooLong => "Path too long for Windows to delete safely",
            Reason::CannotVerify => "Cannot be checked (older scan, link, or no file id)",
            Reason::Missing => "Moved or deleted since the scan",
            Reason::ChangedSinceScan => "Changed since the scan",
            Reason::NoVerifiedCopyLeft => "No other copy could be confirmed, so this copy was kept",
            Reason::SameFileAsOtherCopy => "Same file as another copy (hard link)",
            Reason::RecycleBinNotAvailable => "Recycle Bin not available for this file now",
            Reason::RecycleBinRefused => "Windows would not move it to the Recycle Bin",
            Reason::InUse => "File is in use by another program",
            Reason::AccessDenied => "No permission to delete this file",
            Reason::DriveUnavailable => "Drive not available",
            Reason::ReadOnly => "File is read-only (permanent delete only)",
            Reason::NotAttempted => "Stopped before this file",
            Reason::NotConfirmed => "Not confirmed for permanent deletion, so it was kept",
            Reason::Failed => "Could not be deleted",
        }
    }

    /// Whether the result screen offers "Try again" (plan section 3.5).
    pub fn try_again(self) -> bool {
        matches!(
            self,
            Reason::InUse | Reason::AccessDenied | Reason::DriveUnavailable | Reason::NotAttempted
        )
    }
}

/// The code for the pop-up 2b reason list.
pub fn no_bin_code(r: NoBinReason) -> &'static str {
    match r {
        NoBinReason::UsbOrRemovable => "usb_or_removable",
        NoBinReason::Network => "network",
        NoBinReason::BinOff => "bin_off",
        NoBinReason::TooBig => "too_big",
        NoBinReason::Unknown => "bin_unknown",
    }
}

/// A whole request that is refused before anything is touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    UnknownIds(Vec<u64>),
    /// Every copy of this group is in the request (code `keep_one_copy`).
    KeepOneCopy {
        group: u64,
    },
    TooMany,
}

/// Rule 1. Order: too many, unknown ids, keep-one. Duplicate ids count once.
pub fn validate(req: &[u64], groups: &[GroupCopies], max: usize) -> Result<(), RequestError> {
    let want = Request::new(req, groups);
    if want.ids.len() > max {
        return Err(RequestError::TooMany);
    }
    let known: HashSet<u64> = groups
        .iter()
        .flat_map(|g| g.files.iter().map(|f| f.id))
        .collect();
    let mut unknown: Vec<u64> = want.ids.difference(&known).copied().collect();
    if !unknown.is_empty() {
        unknown.sort_unstable();
        return Err(RequestError::UnknownIds(unknown));
    }
    // Path-aware: a copy whose path is requested in another group is not a copy that stays.
    for g in groups {
        if g.files.iter().any(|f| want.ids.contains(&f.id))
            && g.files.iter().all(|f| want.covers(f))
        {
            return Err(RequestError::KeepOneCopy { group: g.group_id });
        }
    }
    Ok(())
}

/// What happened to one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileResult {
    Recycled,
    DeletedPermanently,
    /// Windows reported success without a bin item (the run halts).
    DeletedPermanentlyByWindows,
    /// Gone, but Windows never said where (the run halts).
    GoneUnconfirmed,
    Skipped(Reason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileOutcome {
    pub id: u64,
    pub group_id: u64,
    pub path: PathBuf,
    pub size: u64,
    /// The copy that was verified to stay, when the file was verified.
    pub kept_path: Option<PathBuf>,
    pub result: FileResult,
    /// Windows error or HRESULT, set for `Reason::Failed` and other failures.
    pub os_code: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEnd {
    Finished,
    /// Cancelled; the files left are `not_attempted`.
    Stopped,
    /// Windows deleted a file permanently or it vanished unconfirmed; the rest were not tried.
    HaltedUnexpectedPermanent,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bucket {
    pub ids: Vec<u64>,
    pub count: u64,
    pub bytes: u64,
}

impl Bucket {
    fn add(&mut self, f: &FileRef) {
        self.ids.push(f.id);
        self.count += 1;
        self.bytes += f.size;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReasonCount {
    pub reason: NoBinReason,
    pub count: u64,
    pub bytes: u64,
}

/// Files that would be deleted permanently. In `Mode::Permanent` every checked file is here
/// and `by_reason` is empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoBinBucket {
    pub ids: Vec<u64>,
    pub count: u64,
    pub bytes: u64,
    pub by_reason: Vec<ReasonCount>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preview {
    pub recyclable: Bucket,
    pub no_bin: NoBinBucket,
    pub blocked: Vec<(u64, Reason)>,
}

struct Verified {
    identity: FileIdentity,
    kept_path: PathBuf,
}

/// The case-insensitive form of a path, for ordering and for comparing paths across groups.
fn path_key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// Copies in path order (case-insensitive, then id), so results never depend on input order.
fn ordered(group: &GroupCopies) -> Vec<&FileRef> {
    let mut v: Vec<&FileRef> = group.files.iter().collect();
    v.sort_by_cached_key(|f| (path_key(&f.path), f.id));
    v
}

/// What is in the request: the ids, and the paths they name in any group. A copy whose path
/// is requested in another group (the same path stored twice, e.g. from overlapping scan
/// roots) may be deleted later in the run, so it never counts as the copy that stays.
struct Request {
    ids: HashSet<u64>,
    /// Ids of every copy (in any group) that is requested by id or whose path is requested.
    covered: HashSet<u64>,
}

impl Request {
    fn new(req: &[u64], groups: &[GroupCopies]) -> Self {
        let ids: HashSet<u64> = req.iter().copied().collect();
        let paths: HashSet<String> = groups
            .iter()
            .flat_map(|g| g.files.iter())
            .filter(|f| ids.contains(&f.id))
            .map(|f| path_key(&f.path))
            .collect();
        let covered = groups
            .iter()
            .flat_map(|g| g.files.iter())
            .filter(|f| ids.contains(&f.id) || paths.contains(&path_key(&f.path)))
            .map(|f| f.id)
            .collect();
        Request { ids, covered }
    }

    /// In the request by id, or by path through another group.
    fn covers(&self, f: &FileRef) -> bool {
        self.covered.contains(&f.id)
    }
}

/// Win32 strips trailing dots and spaces from a name, so such a path would reach a different
/// file than the one stored. Also refuses `.`/`..`, relative, verbatim and device paths.
fn path_is_plain(path: &Path) -> bool {
    normal_absolute(path)
        && path.components().all(|c| match c {
            Component::Normal(n) => {
                let s = n.to_string_lossy();
                !s.ends_with('.') && !s.ends_with(' ')
            }
            Component::CurDir | Component::ParentDir => false,
            _ => true,
        })
}

fn same_identity(a: &FileIdentity, b: &FileIdentity) -> bool {
    a.volume_serial == b.volume_serial && a.file_id == b.file_id
}

type IdentityCache = HashMap<u64, Option<FileIdentity>>;

fn cached_identity(
    fs: &dyn DeleteFs,
    f: &FileRef,
    cache: &mut IdentityCache,
) -> Option<FileIdentity> {
    *cache.entry(f.id).or_insert_with(|| fs.identity(&f.path))
}

fn unchanged(fs: &dyn DeleteFs, f: &FileRef) -> Result<bool, Missing> {
    match f.modified {
        Some(m) => fs.same_size_and_mtime(&f.path, f.size, m),
        None => Ok(false),
    }
}

/// Rules 2 to 7 for one file, right before acting. `cache` holds identities of the group's
/// other copies, read once per group.
fn verify(
    file: &FileRef,
    group: &[&FileRef],
    req: &Request,
    protections: &ProtectionSet,
    fs: &dyn DeleteFs,
    cache: &mut IdentityCache,
) -> Result<Verified, Reason> {
    match protections.classify(&file.path) {
        Some(ProtectionReason::Cloud) => return Err(Reason::CloudFolder),
        Some(_) => return Err(Reason::ProtectedLocation),
        None => {}
    }
    if path_too_long(&file.path) {
        return Err(Reason::PathTooLong);
    }
    if file.modified.is_none() || !path_is_plain(&file.path) {
        return Err(Reason::CannotVerify);
    }
    match unchanged(fs, file) {
        Err(Missing) => return Err(Reason::Missing),
        Ok(false) => return Err(Reason::ChangedSinceScan),
        Ok(true) => {}
    }
    // Fresh read: this is the file the delete call will name. The identity re-check also
    // catches a path that Windows resolves to another file.
    let identity = fs.identity(&file.path).ok_or(Reason::CannotVerify)?;
    if identity.is_link || identity.is_directory {
        return Err(Reason::CannotVerify);
    }
    // Rule 6: a name that shares its identity with any other path of the group.
    for other in group.iter().filter(|o| o.id != file.id) {
        if let Some(oi) = cached_identity(fs, other, cache) {
            if same_identity(&oi, &identity) {
                return Err(Reason::SameFileAsOtherCopy);
            }
        }
    }
    // Rule 7: a verified copy that is not in the request at all (by id or by path).
    // A copy in a protected or app-data location (e.g. the Recycle Bin) never counts as the
    // one that stays. A cloud-folder copy does: it is the user's own file and stays put.
    for other in group.iter().filter(|o| !req.covers(o)) {
        if matches!(
            protections.classify(&other.path),
            Some(ProtectionReason::Protected | ProtectionReason::AppData)
        ) {
            continue;
        }
        if !path_is_plain(&other.path) || !matches!(unchanged(fs, other), Ok(true)) {
            continue;
        }
        let Some(oi) = cached_identity(fs, other, cache) else {
            continue;
        };
        if !oi.is_link && !oi.is_directory && !same_identity(&oi, &identity) {
            return Ok(Verified {
                identity,
                kept_path: other.path.clone(),
            });
        }
    }
    Err(Reason::NoVerifiedCopyLeft)
}

/// Rules 2 to 8 without touching anything: where each requested file would go. In
/// `Mode::Permanent`, `blocked` also holds read-only files and everything else is in
/// `no_bin`. Unknown ids are ignored (use [`validate`] first).
pub fn preview(
    req: &[u64],
    mode: Mode,
    groups: &[GroupCopies],
    protections: &ProtectionSet,
    fs: &dyn DeleteFs,
) -> Preview {
    let want = Request::new(req, groups);
    let mut out = Preview::default();
    for g in groups {
        let order = ordered(g);
        let mut cache = IdentityCache::new();
        for f in order.iter().filter(|f| want.ids.contains(&f.id)) {
            let v = match verify(f, &order, &want, protections, fs, &mut cache) {
                Ok(v) => v,
                Err(r) => {
                    out.blocked.push((f.id, r));
                    continue;
                }
            };
            let no_bin_reason = match mode {
                Mode::Permanent => None,
                Mode::Recycle => match fs.bin_check(&f.path, f.size) {
                    BinCheck::Recycle => {
                        out.recyclable.add(f);
                        continue;
                    }
                    BinCheck::NoBin(r) => Some(r),
                },
            };
            if v.identity.is_read_only {
                out.blocked.push((f.id, Reason::ReadOnly));
                continue;
            }
            out.no_bin.ids.push(f.id);
            out.no_bin.count += 1;
            out.no_bin.bytes += f.size;
            if let Some(r) = no_bin_reason {
                match out.no_bin.by_reason.iter_mut().find(|c| c.reason == r) {
                    Some(c) => {
                        c.count += 1;
                        c.bytes += f.size;
                    }
                    None => out.no_bin.by_reason.push(ReasonCount {
                        reason: r,
                        count: 1,
                        bytes: f.size,
                    }),
                }
            }
        }
    }
    out
}

fn failure_result(kind: FailureKind) -> FileResult {
    FileResult::Skipped(match kind {
        FailureKind::InUse => Reason::InUse,
        FailureKind::AccessDenied => Reason::AccessDenied,
        FailureKind::Missing => Reason::Missing,
        FailureKind::DriveUnavailable => Reason::DriveUnavailable,
        FailureKind::Other => Reason::Failed,
    })
}

fn recycle_result(o: RecycleOutcome) -> (FileResult, Option<i64>) {
    match o {
        RecycleOutcome::Recycled => (FileResult::Recycled, None),
        RecycleOutcome::DeletedPermanentlyByWindows => {
            (FileResult::DeletedPermanentlyByWindows, None)
        }
        RecycleOutcome::GoneUnconfirmed => (FileResult::GoneUnconfirmed, None),
        RecycleOutcome::Refused => (FileResult::Skipped(Reason::RecycleBinRefused), None),
        RecycleOutcome::Failed { hr } => (
            failure_result(recycle_failure_kind(hr)),
            Some(i64::from(hr)),
        ),
    }
}

fn permanent_result(o: PermanentOutcome) -> (FileResult, Option<i64>) {
    match o {
        PermanentOutcome::Deleted => (FileResult::DeletedPermanently, None),
        PermanentOutcome::Failed { code } => (
            failure_result(permanent_failure_kind(code)),
            Some(i64::from(code)),
        ),
    }
}

/// Runs the delete, group by group in path order, one `on_file` call per requested file.
///
/// Each file is fully re-checked right before acting (rules 2 to 7). Rule 8 below is the only
/// place that decides permanence. `confirmed_permanent` is the set the user confirmed in
/// pop-up 2b or 2c. Any unknown id is ignored, and the keep-one rule holds on its own through
/// rule 7 even if [`validate`] was skipped. `cancel` is read before each file.
#[allow(clippy::too_many_arguments)] // the signature fixed by the delete plan
pub fn run(
    req: &[u64],
    mode: Mode,
    confirmed_permanent: &HashSet<u64>,
    groups: &[GroupCopies],
    protections: &ProtectionSet,
    fs: &dyn DeleteFs,
    cancel: &AtomicBool,
    on_file: &mut dyn FnMut(FileOutcome),
) -> RunEnd {
    let want = Request::new(req, groups);
    let mut end = RunEnd::Finished;
    for g in groups {
        let order = ordered(g);
        let mut cache = IdentityCache::new();
        for f in order.iter().filter(|f| want.ids.contains(&f.id)) {
            let mut outcome = FileOutcome {
                id: f.id,
                group_id: g.group_id,
                path: f.path.clone(),
                size: f.size,
                kept_path: None,
                result: FileResult::Skipped(Reason::NotAttempted),
                os_code: None,
            };
            // Rules 9 and 10: after a halt or a stop, the rest are not attempted.
            if end == RunEnd::Finished && cancel.load(Ordering::Relaxed) {
                end = RunEnd::Stopped;
            }
            if end != RunEnd::Finished {
                on_file(outcome);
                continue;
            }
            match verify(f, &order, &want, protections, fs, &mut cache) {
                Err(r) => outcome.result = FileResult::Skipped(r),
                Ok(v) => {
                    outcome.kept_path = Some(v.kept_path);
                    // Rule 8: the only place permanence is decided.
                    let (result, code) = match mode {
                        Mode::Recycle => match fs.bin_check(&f.path, f.size) {
                            BinCheck::Recycle => recycle_result(fs.recycle(&f.path)),
                            BinCheck::NoBin(_) if confirmed_permanent.contains(&f.id) => {
                                permanent(fs, f, &v.identity)
                            }
                            BinCheck::NoBin(_) => {
                                (FileResult::Skipped(Reason::RecycleBinNotAvailable), None)
                            }
                        },
                        Mode::Permanent if confirmed_permanent.contains(&f.id) => {
                            permanent(fs, f, &v.identity)
                        }
                        Mode::Permanent => (FileResult::Skipped(Reason::NotConfirmed), None),
                    };
                    outcome.result = result;
                    outcome.os_code = code;
                    if matches!(
                        outcome.result,
                        FileResult::DeletedPermanentlyByWindows | FileResult::GoneUnconfirmed
                    ) {
                        end = RunEnd::HaltedUnexpectedPermanent;
                    }
                }
            }
            on_file(outcome);
        }
    }
    end
}

/// The one permanent delete call. A read-only file is skipped first and never cleared.
fn permanent(fs: &dyn DeleteFs, f: &FileRef, id: &FileIdentity) -> (FileResult, Option<i64>) {
    if id.is_read_only {
        return (FileResult::Skipped(Reason::ReadOnly), None);
    }
    permanent_result(fs.delete_permanently(&f.path))
}
