//! Scan lifecycle rules (WP1.B) against the real engine and temp-dir fixtures.
#![allow(clippy::unwrap_used, clippy::expect_used)] // test/dev code only

use core_engine::completion::{run_scan, Checks, ScanEnd, REAL_CHECKS};
use core_engine::CzkawkaEngineAdapter;
use domain::{
    DomainError, DomainResult, DriveInfo, DuplicateScanner, ScanConfig, ScanFailureReason,
    ScanPerformance, ScanProgress, ScanResult,
};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use testkit::Fixture;

fn config(fx: &Fixture) -> ScanConfig {
    ScanConfig {
        roots: vec![fx.root().to_path_buf()],
        excluded_folders: vec![],
        use_built_in_protections: false,
        performance: ScanPerformance::Balanced,
    }
}

fn duplicate_fixture() -> Fixture {
    let mut fx = Fixture::new().unwrap();
    fx.write("a/invoice.pdf", b"ClearVault duplicate payload 0123456789")
        .unwrap();
    fx.write(
        "b/invoice copy.pdf",
        b"ClearVault duplicate payload 0123456789",
    )
    .unwrap();
    fx.write("unique.txt", b"something else entirely").unwrap();
    fx
}

#[derive(Default)]
struct Saved {
    calls: AtomicUsize,
    last: Mutex<Option<(ScanResult, u64)>>,
}

impl Saved {
    fn persist(&self) -> impl Fn(&ScanResult, u64) -> Result<(), String> + '_ {
        move |r, s| {
            self.calls.fetch_add(1, Ordering::SeqCst);
            *self.last.lock().unwrap() = Some((r.clone(), s));
            Ok(())
        }
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

fn run(fx: &Fixture, cancel: Arc<AtomicBool>, checks: &Checks<'_>, saved: &Saved) -> ScanEnd {
    run_scan(
        &CzkawkaEngineAdapter::new(),
        &config(fx),
        cancel,
        &|_| {},
        checks,
        &saved.persist(),
    )
}

#[test]
fn completes_saves_once_and_leaves_files_untouched() {
    let fx = duplicate_fixture();
    let saved = Saved::default();
    let end = run(&fx, Arc::new(AtomicBool::new(false)), &REAL_CHECKS, &saved);
    assert_eq!(
        end,
        ScanEnd::Completed {
            has_duplicates: true,
            skipped_count: 0
        }
    );
    assert_eq!(saved.calls(), 1);
    let (result, _) = saved.last.lock().unwrap().clone().unwrap();
    assert_eq!(result.total_groups, 1);
    fx.verify_unchanged().expect("scan must not change files");
}

#[test]
fn root_vanishing_during_scan_fails_and_saves_nothing() {
    let fx = duplicate_fixture();
    // The post-scan check sees the folder gone while its drive is still there.
    let saved = Saved::default();
    let checks = Checks {
        accessible: &|_| false,
        exists: &|_| true,
    };
    let end = run(&fx, Arc::new(AtomicBool::new(false)), &checks, &saved);
    assert_eq!(
        end,
        ScanEnd::Failed {
            reason: ScanFailureReason::FolderNotAccessible,
            skipped_count: 0
        }
    );
    // The whole drive is gone: an unplugged USB drive.
    let checks = Checks {
        accessible: &|_| false,
        exists: &|_| false,
    };
    let end = run(&fx, Arc::new(AtomicBool::new(false)), &checks, &saved);
    assert!(matches!(
        end,
        ScanEnd::Failed {
            reason: ScanFailureReason::DriveDisconnected,
            ..
        }
    ));
    assert_eq!(saved.calls(), 0, "a vanished root must never be saved");
}

#[test]
fn really_deleted_root_is_not_reported_as_no_duplicates() {
    let fx = duplicate_fixture();
    let gone = fx.path("will_be_deleted");
    std::fs::create_dir_all(&gone).unwrap();
    let mut cfg = config(&fx);
    cfg.roots = vec![gone.clone()];
    std::fs::remove_dir_all(&gone).unwrap();
    let saved = Saved::default();
    let end = run_scan(
        &CzkawkaEngineAdapter::new(),
        &cfg,
        Arc::new(AtomicBool::new(false)),
        &|_| {},
        &REAL_CHECKS,
        &saved.persist(),
    );
    assert!(matches!(end, ScanEnd::Failed { .. }), "{end:?}");
    assert_eq!(saved.calls(), 0);
}

#[test]
fn cancel_saves_nothing() {
    let fx = duplicate_fixture();
    let saved = Saved::default();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let end = run_scan(
        &CzkawkaEngineAdapter::new(),
        &config(&fx),
        cancel,
        &move |_: ScanProgress| flag.store(true, Ordering::Relaxed),
        &REAL_CHECKS,
        &saved.persist(),
    );
    assert_eq!(end, ScanEnd::Cancelled);
    assert_eq!(saved.calls(), 0);
    fx.verify_unchanged().unwrap();
}

#[cfg(windows)]
#[test]
fn locked_file_is_counted_as_skipped() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut fx = duplicate_fixture();
    let locked = fx
        .write("c/locked.pdf", b"ClearVault duplicate payload 0123456789")
        .unwrap();
    // Share mode 0: nobody else may open the file while this handle lives.
    let _hold = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&locked)
        .unwrap();
    let saved = Saved::default();
    let end = run(&fx, Arc::new(AtomicBool::new(false)), &REAL_CHECKS, &saved);
    drop(_hold);
    match end {
        ScanEnd::Completed { skipped_count, .. } => {
            assert!(skipped_count >= 1, "locked file must be counted as skipped")
        }
        other => panic!("expected Completed, got {other:?}"),
    }
    fx.verify_unchanged().unwrap();
}

struct Fake(fn() -> DomainResult<domain::ScanOutput>);

impl DuplicateScanner for Fake {
    fn list_drives(&self) -> DomainResult<Vec<DriveInfo>> {
        Ok(vec![])
    }
    fn scan(
        &self,
        _: &ScanConfig,
        _: Arc<AtomicBool>,
        _: &(dyn Fn(ScanProgress) + Send + Sync),
    ) -> DomainResult<ScanResult> {
        unreachable!()
    }
    fn scan_detailed(
        &self,
        _: &ScanConfig,
        _: Arc<AtomicBool>,
        _: &(dyn Fn(ScanProgress) + Send + Sync),
    ) -> DomainResult<domain::ScanOutput> {
        (self.0)()
    }
}

fn run_fake(f: fn() -> DomainResult<domain::ScanOutput>, fx: &Fixture) -> ScanEnd {
    run_scan(
        &Fake(f),
        &config(fx),
        Arc::new(AtomicBool::new(false)),
        &|_| {},
        &REAL_CHECKS,
        &|_, _| Ok(()),
    )
}

#[test]
fn engine_error_panic_and_failed_save_map_to_reasons() {
    let fx = duplicate_fixture();
    let end = run_fake(
        || Err(DomainError::ScanFailed("engine critical".into())),
        &fx,
    );
    assert_eq!(
        end,
        ScanEnd::Failed {
            reason: ScanFailureReason::Internal,
            skipped_count: 0
        }
    );
    let end = run_fake(|| panic!("boom"), &fx);
    assert_eq!(
        end,
        ScanEnd::Failed {
            reason: ScanFailureReason::Crashed,
            skipped_count: 0
        }
    );
    // A real scan whose save fails: Failed(internal), not Completed.
    let end = run_scan(
        &CzkawkaEngineAdapter::new(),
        &config(&fx),
        Arc::new(AtomicBool::new(false)),
        &|_| {},
        &REAL_CHECKS,
        &|_, _| Err("disk full".into()),
    );
    assert_eq!(
        end,
        ScanEnd::Failed {
            reason: ScanFailureReason::Internal,
            skipped_count: 0
        }
    );
    let _: &Path = fx.root();
}
