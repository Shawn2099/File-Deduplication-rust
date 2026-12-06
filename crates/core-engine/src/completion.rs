//! Completion rules: a scan is Completed only if every root was readable at the start and still
//! is at the end, the engine reported no critical error, it was not cancelled, no worker
//! panicked and the result was saved (production plan WP1.B). [`run_scan`] applies them and
//! returns the one [`ScanEnd`] the app reports; it never reports "no duplicates" for a root
//! that disappeared.
//!
//! File-system checks go through [`Checks`] so tests can simulate a vanished drive.

use domain::{
    DomainError, DuplicateScanner, ScanConfig, ScanFailureReason, ScanProgress, ScanResult,
};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// How many engine messages are written to the log.
const LOGGED_MESSAGES: usize = 20;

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

/// Runs `scanner` over `config` and applies the completion rules.
///
/// `persist` saves a finished result (with its skipped count) and returns an error text for
/// the log on failure; it runs only after every check passed, so a failed or cancelled scan
/// never touches the stored snapshot. Panics in the scanner or in `persist` become
/// `Failed { reason: Crashed }`.
pub fn run_scan(
    scanner: &dyn DuplicateScanner,
    config: &ScanConfig,
    cancel: Arc<AtomicBool>,
    on_progress: &(dyn Fn(ScanProgress) + Send + Sync),
    checks: &Checks<'_>,
    persist: &dyn Fn(&ScanResult, u64) -> Result<(), String>,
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
    let output = match outcome {
        Err(_) => return failed(ScanFailureReason::Crashed, 0),
        Ok(Err(DomainError::Cancelled)) => return ScanEnd::Cancelled,
        Ok(Err(e)) => {
            eprintln!("scan failed: {e}");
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

    for message in output.skipped_messages.iter().take(LOGGED_MESSAGES) {
        eprintln!("scan skipped: {message}");
    }
    let skipped = output.skipped_count;

    // The engine silently ignores a root that disappeared; that must not look like "no
    // duplicates".
    let lost = inaccessible_roots(&config.roots, checks.accessible);
    if !lost.is_empty() {
        return failed(vanished_reason(&lost, checks.exists), skipped);
    }

    let saved = std::panic::catch_unwind(AssertUnwindSafe(|| persist(&output.result, skipped)));
    match saved {
        Err(_) => failed(ScanFailureReason::Crashed, skipped),
        Ok(Err(e)) => {
            eprintln!("could not save the scan: {e}");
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
