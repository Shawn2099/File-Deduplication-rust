//! Completion rules: a scan is Completed only if every root was readable at the start and still
//! is at the end, the engine reported no critical error, it was not cancelled, no worker
//! panicked and the result was saved (production plan WP1.B). [`run_scan`] applies them and
//! returns the one [`ScanEnd`] the app reports; it never reports "no duplicates" for a root
//! that disappeared.
//!
//! File-system checks go through [`Checks`] so tests can simulate a vanished drive.

use crate::progress::step_progress;
use crate::roots::SkippedRoot;
use domain::{
    group_totals, DomainError, DuplicateFile, DuplicateGroup, DuplicateScanner, ScanConfig,
    ScanFailureReason, ScanProgress, ScanResult,
};
use rayon::prelude::*;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

/// The file-system questions the completion rules ask.
pub struct Checks<'a> {
    /// Can the folder be opened and listed?
    pub accessible: &'a dyn Fn(&Path) -> bool,
    /// Does the path exist (used on a drive root to tell a vanished drive from a folder)?
    pub exists: &'a dyn Fn(&Path) -> bool,
}

/// The real file system.
pub const REAL_CHECKS: Checks<'static> = Checks {
    accessible: &is_accessible,
    exists: &path_exists,
};

/// True when `path` exists and can be listed.
pub fn is_accessible(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok()
}

fn path_exists(path: &Path) -> bool {
    path.exists()
}

/// The roots that cannot be opened, in the given order.
pub fn inaccessible_roots<'a>(
    roots: &'a [PathBuf],
    accessible: &dyn Fn(&Path) -> bool,
) -> Vec<&'a PathBuf> {
    roots.iter().filter(|r| !accessible(r)).collect()
}

/// `E:\` for `E:\x\y`, `\\server\share\` for a UNC path, `None` for anything else.
pub fn drive_root_of(path: &Path) -> Option<PathBuf> {
    let s = path.to_string_lossy();
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return Some(PathBuf::from(format!("{}:\\", b[0] as char)));
    }
    let unc = s.strip_prefix(r"\\")?;
    let mut parts = unc.split('\\').filter(|p| !p.is_empty());
    let (server, share) = (parts.next()?, parts.next()?);
    Some(PathBuf::from(format!(r"\\{server}\{share}\")))
}

/// Why the given (now unreadable) roots count as lost: `DriveDisconnected` when the drive or
/// share of at least one is itself gone (an unplugged USB drive, a dropped network share),
/// otherwise `FolderNotAccessible`.
pub fn vanished_reason(lost: &[&PathBuf], exists: &dyn Fn(&Path) -> bool) -> ScanFailureReason {
    let drive_gone = lost
        .iter()
        .any(|r| drive_root_of(r).is_some_and(|d| !exists(&d)));
    if drive_gone {
        ScanFailureReason::DriveDisconnected
    } else {
        ScanFailureReason::FolderNotAccessible
    }
}

/// How a scan ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanEnd {
    /// Finished and saved. Partial or uncertain results never reach this variant.
    Completed {
        has_duplicates: bool,
        skipped_count: u64,
    },
    /// Stopped by the user; nothing was saved.
    Cancelled,
    /// Did not finish; nothing was saved and the previous snapshot is untouched.
    Failed {
        reason: ScanFailureReason,
        skipped_count: u64,
    },
}

/// How a scan ended, without the details.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionOutcome {
    Completed,
    Cancelled,
    Failed(ScanFailureReason),
}

/// Everything the app records and shows about how a scan ended: what [`ScanEnd`] carries plus
/// the Phase 2 safety facts. Saved with the snapshot (`SnapshotMeta`) and shown on the results
/// and Select Locations pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionReport {
    pub outcome: CompletionOutcome,
    /// Files or folders the engine could not read.
    pub skipped_count: u64,
    /// Result files dropped by [`post_check`] because their size or modified time changed.
    pub changed_during_scan: u64,
    /// Selected locations left out before the scan (protected, cloud, unavailable, ...).
    pub skipped_locations: Vec<SkippedRoot>,
}

impl CompletionReport {
    /// Builds the report for an existing [`ScanEnd`]; WP2.D passes the post-check count and
    /// the roots skipped by `roots::resolve_roots`.
    pub fn from_end(
        end: &ScanEnd,
        changed_during_scan: u64,
        skipped_locations: Vec<SkippedRoot>,
    ) -> Self {
        let (outcome, skipped_count) = match end {
            ScanEnd::Completed { skipped_count, .. } => {
                (CompletionOutcome::Completed, *skipped_count)
            }
            ScanEnd::Cancelled => (CompletionOutcome::Cancelled, 0),
            ScanEnd::Failed {
                reason,
                skipped_count,
            } => (CompletionOutcome::Failed(*reason), *skipped_count),
        };
        Self {
            outcome,
            skipped_count,
            changed_during_scan,
            skipped_locations,
        }
    }
}

/// Why the post-scan check could not vouch for the result.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PostCheckError {
    /// The user stopped the scan while the check ran.
    #[error("the post-scan check was cancelled")]
    Cancelled,
    /// The check itself failed (a panic in a worker); the text is for the log.
    #[error("the post-scan check failed: {0}")]
    Internal(String),
}

/// The `\\?\` form used to stat result files (long paths, trailing dots or spaces).
fn access_form(path: &Path) -> PathBuf {
    if !cfg!(windows) {
        return path.to_path_buf();
    }
    let s = path.to_string_lossy().replace('/', "\\");
    if s.starts_with(r"\\?\") {
        PathBuf::from(s)
    } else if let Some(unc) = s.strip_prefix(r"\\") {
        PathBuf::from(format!(r"\\?\UNC\{unc}"))
    } else if s.as_bytes().get(1) == Some(&b':') {
        PathBuf::from(format!(r"\\?\{s}"))
    } else {
        PathBuf::from(s)
    }
}

/// True when the file is still a regular file with the size and modified time the engine saw.
/// Any error (missing, locked, access denied) counts as changed: fail closed.
fn unchanged(file: &DuplicateFile) -> bool {
    matches_snapshot(
        &file.path,
        file.size_bytes,
        file.modified_timestamp,
        file.modified_nanos,
    ) == Ok(true)
}

/// The one "same file as the snapshot" rule, shared by the post-scan check and the delete
/// re-check. `Ok(true)` only for a regular file (never a directory or a link: it uses
/// `symlink_metadata`) whose size equals `size` and whose modified time, in whole seconds
/// since the epoch (truncated), equals `modified_secs`; the sub-second part is compared too
/// when `nanos` is given. `Err(Missing)` when the path does not exist; every other problem
/// is `Ok(false)`, so the caller fails closed.
pub fn matches_snapshot(
    path: &Path,
    size: u64,
    modified_secs: Option<i64>,
    nanos: Option<u32>,
) -> Result<bool, crate::delete::Missing> {
    let meta = match std::fs::symlink_metadata(access_form(path)) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(crate::delete::Missing),
        Err(_) => return Ok(false),
    };
    if !meta.is_file() || meta.len() != size {
        return Ok(false);
    }
    let Some(modified) = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
    else {
        return Ok(false);
    };
    // Whole seconds as the engine saw them, and the sub-second part when it was recorded:
    // a save within the same second still counts as a change.
    let secs = i64::try_from(modified.as_secs()).ok();
    Ok(secs.is_some()
        && secs == modified_secs
        && nanos.is_none_or(|n| n == modified.subsec_nanos()))
}

/// Re-reads size and modified time of every file in `result` and drops rows that no longer
/// match what the engine saw (changed or vanished during the scan), then drops groups left
/// with fewer than 2 files and recomputes the totals. Returns how many files were dropped
/// for having changed, to be reported as `changed_during_scan`. It runs inside [`run_scan`]
/// after the engine finishes and before `persist`. Fail closed: `Err` means the result
/// cannot be trusted and the scan ends as Failed (`Internal`). Files are checked in parallel.
pub fn post_check(result: &mut ScanResult) -> Result<u64, PostCheckError> {
    post_check_cancellable(result, &AtomicBool::new(false), &|_, _| {})
}

/// [`post_check`] that stops early (with [`PostCheckError::Cancelled`]) when `cancel` is set.
///
/// `progress(files_checked, files_total)` is called now and then from worker threads.
pub fn post_check_cancellable(
    result: &mut ScanResult,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64, u64) + Sync),
) -> Result<u64, PostCheckError> {
    let groups = std::mem::take(&mut result.groups);
    let total: u64 = groups.iter().map(|g| g.files.len() as u64).sum();
    let done = AtomicU64::new(0);
    let checked = std::panic::catch_unwind(AssertUnwindSafe(|| {
        groups
            .into_par_iter()
            .map(|group| {
                if cancel.load(Ordering::Relaxed) {
                    return (None, 0);
                }
                let before = group.files.len();
                let n = done.fetch_add(before as u64, Ordering::Relaxed) + before as u64;
                // Roughly every 512 files; the order across threads does not matter.
                if (n - before as u64) / 512 != n / 512 {
                    progress(n, total);
                }
                if group.files.iter().all(unchanged) {
                    return (Some(group), 0);
                }
                let DuplicateGroup {
                    id,
                    file_size_bytes,
                    files,
                    hash,
                    ..
                } = group;
                let kept: Vec<DuplicateFile> = files.into_iter().filter(unchanged).collect();
                let changed = (before - kept.len()) as u64;
                if kept.len() < 2 {
                    (None, changed)
                } else {
                    (
                        Some(DuplicateGroup::new(id, file_size_bytes, kept).with_hash(hash)),
                        changed,
                    )
                }
            })
            .collect::<Vec<_>>()
    }))
    .map_err(|_| PostCheckError::Internal("worker panic".into()))?;
    if cancel.load(Ordering::Relaxed) {
        return Err(PostCheckError::Cancelled);
    }

    let mut changed_total = 0u64;
    let mut modified_any = false;
    let mut groups = Vec::with_capacity(checked.len());
    for (group, changed) in checked {
        changed_total += changed;
        modified_any |= changed > 0;
        groups.extend(group);
    }
    if modified_any {
        // Display names can change when a copy is dropped: restore the A-Z order and ids.
        groups.sort_by(|a, b| {
            domain::cmp_groups_by_name(a, b).then_with(|| {
                a.files
                    .first()
                    .map(|f| &f.path)
                    .cmp(&b.files.first().map(|f| &f.path))
            })
        });
        for (idx, group) in groups.iter_mut().enumerate() {
            group.id = format!("grp-{:05}", idx + 1);
        }
    }
    // The sub-second times were only for this check; they are not part of the result.
    for file in groups.iter_mut().flat_map(|g| g.files.iter_mut()) {
        file.modified_nanos = None;
    }
    let totals = group_totals(&groups);
    result.groups = groups;
    result.total_groups = totals.total_groups;
    result.extra_copies = totals.extra_copies;
    result.extra_copies_bytes = totals.extra_copies_bytes;
    Ok(changed_total)
}

/// Runs `scanner` over `config` and applies the completion rules.
///
/// `persist` saves a finished result (with its skipped count) and returns an error text for
/// the log on failure; it runs only after every check passed, so a failed or cancelled scan
/// never touches the stored snapshot. Panics in the scanner or in `persist` become
/// `Failed { reason: Crashed }`. The result is [`post_check`]ed first; use [`run_scan_checked`]
/// to also receive the changed-during-scan count.
pub fn run_scan(
    scanner: &dyn DuplicateScanner,
    config: &ScanConfig,
    cancel: Arc<AtomicBool>,
    on_progress: &(dyn Fn(ScanProgress) + Send + Sync),
    checks: &Checks<'_>,
    persist: &dyn Fn(&ScanResult, u64) -> Result<(), String>,
) -> ScanEnd {
    run_scan_checked(
        scanner,
        config,
        cancel,
        on_progress,
        checks,
        &|result, skipped, _changed| persist(result, skipped),
    )
}

/// [`run_scan`] whose `persist` also gets the number of files dropped by [`post_check`]
/// (`changed_during_scan`).
pub fn run_scan_checked(
    scanner: &dyn DuplicateScanner,
    config: &ScanConfig,
    cancel: Arc<AtomicBool>,
    on_progress: &(dyn Fn(ScanProgress) + Send + Sync),
    checks: &Checks<'_>,
    persist: &dyn Fn(&ScanResult, u64, u64) -> Result<(), String>,
) -> ScanEnd {
    let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
        scanner.scan_detailed(config, cancel.clone(), on_progress)
    }));
    let failed = |reason, skipped_count| ScanEnd::Failed {
        reason,
        skipped_count,
    };
    // A requested stop wins over everything else, including a finished result.
    if cancel.load(Ordering::Relaxed) {
        return ScanEnd::Cancelled;
    }
    let mut output = match outcome {
        Err(_) => return failed(ScanFailureReason::Crashed, 0),
        Ok(Err(DomainError::Cancelled)) => return ScanEnd::Cancelled,
        Ok(Err(e)) => {
            tracing::error!("scan failed: {e}");
            let lost = inaccessible_roots(&config.roots, checks.accessible);
            let reason = if lost.is_empty() {
                ScanFailureReason::Internal
            } else {
                vanished_reason(&lost, checks.exists)
            };
            return failed(reason, 0);
        }
        Ok(Ok(output)) => output,
    };

    if !output.skipped_messages.is_empty() {
        tracing::info!(
            "{} items were skipped during the scan",
            output.skipped_count
        );
    }
    let skipped = output.skipped_count;

    // The engine silently ignores a root that disappeared; that must not look like "no
    // duplicates".
    let lost = inaccessible_roots(&config.roots, checks.accessible);
    if !lost.is_empty() {
        return failed(vanished_reason(&lost, checks.exists), skipped);
    }

    // Files may have changed while the scan ran: drop them before anything is saved.
    let on_check = |done: u64, total: u64| on_progress(step_progress(5, done, total, done, total));
    let changed = match post_check_cancellable(&mut output.result, &cancel, &on_check) {
        Ok(n) => n,
        Err(PostCheckError::Cancelled) => return ScanEnd::Cancelled,
        Err(e) => {
            tracing::warn!("{e}");
            return failed(ScanFailureReason::Internal, skipped);
        }
    };
    // The roots must also still be readable after the check (a drive pulled during it).
    let lost = inaccessible_roots(&config.roots, checks.accessible);
    if !lost.is_empty() {
        return failed(vanished_reason(&lost, checks.exists), skipped);
    }
    // A stop requested while the check ran wins over saving (nothing is persisted).
    if cancel.load(Ordering::Relaxed) {
        return ScanEnd::Cancelled;
    }

    let saved = std::panic::catch_unwind(AssertUnwindSafe(|| {
        persist(&output.result, skipped, changed)
    }));
    match saved {
        Err(_) => failed(ScanFailureReason::Crashed, skipped),
        Ok(Err(e)) => {
            tracing::warn!("could not save the scan: {e}");
            failed(ScanFailureReason::Internal, skipped)
        }
        Ok(Ok(())) => ScanEnd::Completed {
            has_duplicates: !output.result.groups.is_empty(),
            skipped_count: skipped,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_roots() {
        assert_eq!(
            drive_root_of(Path::new(r"e:\a\b")),
            Some(PathBuf::from(r"e:\"))
        );
        assert_eq!(
            drive_root_of(Path::new(r"\\nas\share\a")),
            Some(PathBuf::from(r"\\nas\share\"))
        );
        assert_eq!(drive_root_of(Path::new("relative")), None);
    }

    #[test]
    fn reason_depends_on_the_drive() {
        let root = PathBuf::from(r"E:\photos");
        assert_eq!(
            vanished_reason(&[&root], &|_| false),
            ScanFailureReason::DriveDisconnected
        );
        assert_eq!(
            vanished_reason(&[&root], &|_| true),
            ScanFailureReason::FolderNotAccessible
        );
    }
}
