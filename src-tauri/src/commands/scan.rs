//! Scan lifecycle commands: choose locations, start, cancel and poll a scan.

use crate::error::{
    ErrorCode, IpcError, IpcResult, MSG_DRIVE_DISCONNECTED, MSG_FOLDER_NOT_ACCESSIBLE,
    MSG_LIST_DRIVES_FAILED, MSG_NO_LOCATIONS, MSG_SCAN_CRASHED, MSG_SCAN_FAILED,
};
use crate::state::{
    data_dir, load_settings, remove_scan_marker, write_scan_marker, AppServices, ScanStatus, Shared,
};
use crate::store::StoreHandle;
use core_engine::completion::{
    drive_root_of, inaccessible_roots, is_accessible, run_scan_checked, ScanEnd, REAL_CHECKS,
};
use core_engine::{
    resolve_protections, resolve_roots, scan_config, ProtectionReason, RootsError, SkipReason,
    SkippedRoot,
};
use domain::{
    DriveInfo, ScanFailureReason, ScanResult, ScanStage, SkippedLocation, SkippedSummary,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use storage::SnapshotMeta;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub async fn list_drives(services: State<'_, AppServices>) -> IpcResult<Vec<DriveInfo>> {
    let scanner = services.scanner.clone();
    tauri::async_runtime::spawn_blocking(move || scanner.list_drives())
        .await
        .map_err(|_| IpcError::internal(MSG_LIST_DRIVES_FAILED))?
        .map_err(|_| IpcError::internal(MSG_LIST_DRIVES_FAILED))
}

#[tauri::command]
pub async fn pick_folders(app: AppHandle) -> Vec<String> {
    app.dialog()
        .file()
        .set_title("Add folders to scan")
        .blocking_pick_folders()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

/// Waits (off the UI thread) for a cancelled scan's worker to finish, then claims the slot.
/// Returns the new scan's generation and cancel flag.
fn claim_scan_slot(app: &AppHandle) -> IpcResult<(u64, Arc<AtomicBool>)> {
    let shared = app.state::<Shared>();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        {
            let mut slot = shared.lock();
            if slot.status.state != "running" {
                slot.generation += 1;
                let cancel = Arc::new(AtomicBool::new(false));
                slot.status = ScanStatus {
                    state: "running".into(),
                    stage: Some(ScanStage::Collecting),
                    ..Default::default()
                };
                slot.started = Some(Instant::now());
                slot.cancel = Some(cancel.clone());
                return Ok((slot.generation, cancel));
            }
            let cancelling = slot
                .cancel
                .as_ref()
                .is_some_and(|c| c.load(Ordering::Relaxed));
            if !cancelling {
                return Err(ErrorCode::ScanRunning.into());
            }
        }
        if Instant::now() >= deadline {
            return Err(ErrorCode::PreviousScanStopping.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Friendly text shown for a failed scan; never contains paths or OS error text.
pub fn failure_message(reason: ScanFailureReason) -> &'static str {
    match reason {
        ScanFailureReason::DriveDisconnected => MSG_DRIVE_DISCONNECTED,
        ScanFailureReason::FolderNotAccessible => MSG_FOLDER_NOT_ACCESSIBLE,
        ScanFailureReason::NoLocations => MSG_NO_LOCATIONS,
        ScanFailureReason::Crashed => MSG_SCAN_CRASHED,
        ScanFailureReason::Internal => MSG_SCAN_FAILED,
    }
}

/// Records how a scan ended in the status the UI polls.
pub fn apply_end(status: &mut ScanStatus, end: ScanEnd) {
    match end {
        ScanEnd::Completed {
            has_duplicates,
            skipped_count,
        } => {
            status.state = "completed".into();
            status.has_duplicates = has_duplicates;
            status.skipped_count = skipped_count;
        }
        ScanEnd::Cancelled => status.state = "cancelled".into(),
        ScanEnd::Failed {
            reason,
            skipped_count,
        } => {
            status.state = "failed".into();
            status.reason_code = Some(reason);
            status.error = Some(failure_message(reason).into());
            status.skipped_count = skipped_count;
        }
    }
}

/// Shown when protected locations cannot be worked out; the scan never starts then.
const MSG_PROTECTIONS_UNCONFIRMED: &str =
    "ClearVault CA could not confirm which folders are protected, so the scan did not start.";
/// Shown when every selected location is protected, a cloud folder or unavailable.
const MSG_NO_SCANNABLE_LOCATIONS: &str =
    "None of the selected locations can be scanned because they are protected, in a cloud folder or not available. Choose other folders.";

/// The stable text code for a skipped location, as shown to the UI (`protected`, `cloud`,
/// `app_data`, `unavailable`, `missing`, `unreadable`).
pub fn skip_reason_code(reason: SkipReason) -> &'static str {
    match reason {
        SkipReason::Protection(ProtectionReason::Protected) => "protected",
        SkipReason::Protection(ProtectionReason::Cloud) => "cloud",
        SkipReason::Protection(ProtectionReason::AppData) => "app_data",
        SkipReason::Unavailable => "unavailable",
        SkipReason::Missing => "missing",
        SkipReason::Unreadable => "unreadable",
    }
}

fn to_skipped_locations(skipped: &[SkippedRoot]) -> Vec<SkippedLocation> {
    skipped
        .iter()
        .map(|s| SkippedLocation {
            path: s.path.clone(),
            reason: skip_reason_code(s.reason).into(),
        })
        .collect()
}

/// Saves a finished scan as the new snapshot (one transaction; on error the old one stays).
pub fn persist_snapshot(
    store: &StoreHandle,
    result: &ScanResult,
    skipped_count: u64,
    changed_during_scan: u64,
    skipped_locations: &[SkippedLocation],
) -> Result<(), String> {
    let meta = SnapshotMeta {
        skipped: SkippedSummary {
            count: skipped_count,
            examples: Vec::new(),
        },
        changed_during_scan,
        skipped_locations: skipped_locations.to_vec(),
    };
    store
        .lock()
        .replace_snapshot_with_meta(result, &meta)
        .map_err(|e| {
            eprintln!("saving the snapshot failed: {e}");
            e.to_string()
        })
}

fn folder_not_accessible(count: usize) -> IpcError {
    let which = if count == 1 {
        "One of the selected locations cannot be opened".to_string()
    } else {
        format!("{count} of the selected locations cannot be opened")
    };
    IpcError::new(
        ErrorCode::FolderNotAccessible,
        format!("{which}. Remove it from the list or reconnect the drive, then try again."),
    )
}

/// Backstop for the scan worker thread: if it exits without publishing a terminal state (a
/// panic anywhere, including store access), report `crashed` for its own generation and
/// remove the marker, so the UI never polls a scan that is "running" forever.
struct WorkerGuard {
    app: AppHandle,
    generation: u64,
    data: Option<PathBuf>,
    published: bool,
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        if self.published {
            return;
        }
        eprintln!("scan worker exited without a result; reporting a crash");
        if let Some(dir) = &self.data {
            remove_scan_marker(dir);
        }
        let shared = self.app.state::<Shared>();
        let mut slot = shared.lock();
        if slot.generation != self.generation {
            return;
        }
        slot.cancel = None;
        apply_end(
            &mut slot.status,
            ScanEnd::Failed {
                reason: ScanFailureReason::Crashed,
                skipped_count: 0,
            },
        );
    }
}

#[tauri::command]
pub async fn start_scan(app: AppHandle, roots: Vec<String>) -> IpcResult<()> {
    let roots = core_engine::roots::normalize_roots(roots.into_iter().map(PathBuf::from).collect());
    if roots.is_empty() {
        return Err(ErrorCode::NoLocations.into());
    }
    // Fail closed: protections and roots are resolved, and every scan root must be readable,
    // before anything starts. Listing a network share can be slow, so this runs off the UI
    // thread.
    let settings = load_settings(&app);
    let own_data = data_dir(&app).map_err(|_| IpcError::internal(MSG_PROTECTIONS_UNCONFIRMED))?;
    let resolve_settings = settings.clone();
    let (resolved, protections) = tauri::async_runtime::spawn_blocking(move || {
        let mut volumes: Vec<PathBuf> = roots.iter().filter_map(|r| drive_root_of(r)).collect();
        volumes.sort();
        volumes.dedup();
        let protections =
            resolve_protections(&volumes, &resolve_settings, &own_data).map_err(|e| {
                eprintln!("protections could not be resolved: {e}");
                IpcError::internal(MSG_PROTECTIONS_UNCONFIRMED)
            })?;
        let resolved = resolve_roots(&roots, &protections).map_err(|e| match e {
            RootsError::NoUsableRoots => {
                IpcError::new(ErrorCode::NoLocations, MSG_NO_SCANNABLE_LOCATIONS)
            }
            other => {
                eprintln!("selected locations could not be resolved: {other}");
                IpcError::internal(MSG_SCAN_FAILED)
            }
        })?;
        let access: Vec<PathBuf> = resolved
            .scan_roots
            .iter()
            .map(|r| r.access.clone())
            .collect();
        let bad = inaccessible_roots(&access, &is_accessible).len();
        if bad > 0 {
            return Err(folder_not_accessible(bad));
        }
        Ok((resolved, protections))
    })
    .await
    .map_err(|_| IpcError::internal(MSG_SCAN_FAILED))??;
    let skipped_locations = to_skipped_locations(&resolved.skipped);

    let claim_app = app.clone();
    let (generation, cancel) =
        tauri::async_runtime::spawn_blocking(move || claim_scan_slot(&claim_app))
            .await
            .map_err(|_| IpcError::internal(MSG_SCAN_FAILED))??;

    let scanner = app.state::<AppServices>().scanner.clone();
    // The engine gets `\\?\` paths and the complete protection list (built-in, cloud, own
    // data folder and the user's custom folders).
    let config = scan_config(
        &resolved,
        &protections,
        settings.built_in_protections_enabled,
        settings.performance,
    );
    let display_roots: Vec<PathBuf> = resolved
        .scan_roots
        .iter()
        .map(|r| r.display.clone())
        .collect();
    let data = data_dir(&app).ok();
    if let Some(dir) = &data {
        if let Err(e) = write_scan_marker(dir, &display_roots) {
            eprintln!("could not write the scan marker: {e}");
        }
    }

    std::thread::spawn(move || {
        // Publishes a `crashed` failure if anything below panics before the terminal state.
        let mut guard = WorkerGuard {
            app: app.clone(),
            generation,
            data: data.clone(),
            published: false,
        };
        // Per-thread; released on every exit path, including a panic unwind.
        let _keep_awake = platform::power::KeepAwake::new();
        let shared = app.state::<Shared>();
        let on_progress = |p: domain::ScanProgress| {
            let mut slot = shared.lock();
            if slot.generation != generation {
                return;
            }
            if p.stage == ScanStage::Collecting {
                slot.status.files_found = slot.status.files_found.max(p.files_processed);
            }
            slot.status.stage = Some(p.stage);
            slot.status.files_processed = p.files_processed;
        };
        let store = app.state::<StoreHandle>();
        let end = run_scan_checked(
            scanner.as_ref(),
            &config,
            cancel.clone(),
            &on_progress,
            &REAL_CHECKS,
            &|result, skipped, changed| {
                persist_snapshot(&store, result, skipped, changed, &skipped_locations)
            },
        );

        // The marker goes before the terminal state is published, on every outcome.
        if let Some(dir) = &data {
            remove_scan_marker(dir);
        }
        let mut slot = shared.lock();
        guard.published = true;
        if slot.generation != generation {
            return; // a newer scan owns the slot now
        }
        slot.cancel = None;
        apply_end(&mut slot.status, end);
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_scan(shared: State<'_, Shared>) {
    if let Some(flag) = &shared.lock().cancel {
        flag.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn scan_status(shared: State<'_, Shared>) -> ScanStatus {
    let slot = shared.lock();
    let mut status = slot.status.clone();
    if status.state == "running" {
        if let Some(t) = slot.started {
            status.elapsed_ms = t.elapsed().as_millis() as u64;
        }
    }
    if status.state.is_empty() {
        status.state = "idle".into();
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_engine::completion::{run_scan, Checks};
    use core_engine::CzkawkaEngineAdapter;
    use domain::{ScanConfig, ScanPerformance};
    use std::sync::atomic::AtomicBool;
    use std::sync::Mutex;
    use storage::Store;
    use testkit::Fixture;

    fn fixture() -> Fixture {
        let mut fx = Fixture::new().unwrap();
        fx.write("a/one.pdf", b"duplicate content for the lifecycle test")
            .unwrap();
        fx.write("b/two.pdf", b"duplicate content for the lifecycle test")
            .unwrap();
        fx.write("c/other.txt", b"not a duplicate of anything")
            .unwrap();
        fx
    }

    fn config(fx: &Fixture) -> ScanConfig {
        ScanConfig {
            roots: vec![fx.root().to_path_buf()],
            excluded_folders: vec![],
            use_built_in_protections: false,
            performance: ScanPerformance::Balanced,
        }
    }

    /// A store holding a previous snapshot from another (fake) scan.
    fn store_with_previous() -> (StoreHandle, ScanResult) {
        let fx = fixture();
        let end_store = StoreHandle(Mutex::new(Store::open_in_memory().unwrap()));
        let end = run_scan(
            &CzkawkaEngineAdapter::new(),
            &config(&fx),
            Arc::new(AtomicBool::new(false)),
            &|_| {},
            &REAL_CHECKS,
            &|r, s| persist_snapshot(&end_store, r, s, 0, &[]),
        );
        assert!(matches!(end, ScanEnd::Completed { .. }));
        let previous = end_store.lock().load_scan_result().unwrap().unwrap();
        (end_store, previous)
    }

    fn scan_into(store: &StoreHandle, fx: &Fixture, cancel: bool, checks: &Checks<'_>) -> ScanEnd {
        run_scan(
            &CzkawkaEngineAdapter::new(),
            &config(fx),
            Arc::new(AtomicBool::new(cancel)),
            &|_| {},
            checks,
            &|r, s| persist_snapshot(store, r, s, 0, &[]),
        )
    }

    #[test]
    fn completed_scan_replaces_snapshot_and_reports_round_trip() {
        let (store, _) = store_with_previous();
        let fx = fixture();
        let end = scan_into(&store, &fx, false, &REAL_CHECKS);
        assert!(matches!(
            end,
            ScanEnd::Completed {
                has_duplicates: true,
                ..
            }
        ));
        let guard = store.lock();
        let summary = guard.summary().unwrap().unwrap();
        let rebuilt = guard.load_scan_result().unwrap().unwrap();
        // Totals feeding the reports equal the Results summary.
        assert_eq!(rebuilt.total_groups as u64, summary.groups);
        assert_eq!(rebuilt.extra_copies, summary.extra_copies);
        assert_eq!(rebuilt.extra_copies_bytes, summary.extra_bytes);
        assert_eq!(summary.skipped.count, 0);
        assert_eq!(summary.changed_during_scan, 0);
        assert_eq!(rebuilt.scanned_roots, vec![fx.root().to_path_buf()]);
        fx.verify_unchanged().unwrap();
    }

    #[test]
    fn failed_and_cancelled_scans_leave_the_snapshot_untouched() {
        let (store, previous) = store_with_previous();
        let fx = fixture();
        let missing = Checks {
            accessible: &|_| false,
            exists: &|_| true,
        };
        let gone = Checks {
            accessible: &|_| false,
            exists: &|_| false,
        };
        assert!(matches!(
            scan_into(&store, &fx, false, &missing),
            ScanEnd::Failed {
                reason: ScanFailureReason::FolderNotAccessible,
                ..
            }
        ));
        assert!(matches!(
            scan_into(&store, &fx, false, &gone),
            ScanEnd::Failed {
                reason: ScanFailureReason::DriveDisconnected,
                ..
            }
        ));
        assert_eq!(
            scan_into(&store, &fx, true, &REAL_CHECKS),
            ScanEnd::Cancelled
        );
        assert_eq!(store.lock().load_scan_result().unwrap().unwrap(), previous);
        fx.verify_unchanged().unwrap();
    }

    #[test]
    fn unreadable_start_roots_are_detected_before_scanning() {
        let fx = fixture();
        let gone = fx.path("not_there");
        let roots = vec![fx.root().to_path_buf(), gone.clone()];
        let bad = inaccessible_roots(&roots, &is_accessible);
        assert_eq!(bad, vec![&gone]);
        let e = folder_not_accessible(1);
        assert_eq!(e.code, ErrorCode::FolderNotAccessible);
        assert!(!e.message.contains('\\'));
    }

    #[test]
    fn failed_save_reports_internal_and_keeps_old_snapshot() {
        let (store, previous) = store_with_previous();
        let fx = fixture();
        let end = run_scan(
            &CzkawkaEngineAdapter::new(),
            &config(&fx),
            Arc::new(AtomicBool::new(false)),
            &|_| {},
            &REAL_CHECKS,
            &|_, _| Err("disk full".into()),
        );
        let mut status = ScanStatus::default();
        apply_end(&mut status, end);
        assert_eq!(status.state, "failed");
        assert_eq!(status.reason_code, Some(ScanFailureReason::Internal));
        assert_eq!(status.error.as_deref(), Some(MSG_SCAN_FAILED));
        assert_eq!(store.lock().load_scan_result().unwrap().unwrap(), previous);
    }

    #[test]
    fn status_serialises_reason_code_and_skipped_count() {
        let mut status = ScanStatus::default();
        apply_end(
            &mut status,
            ScanEnd::Failed {
                reason: ScanFailureReason::DriveDisconnected,
                skipped_count: 3,
            },
        );
        let v = serde_json::to_value(&status).unwrap();
        assert_eq!(v["reason_code"], "drive_disconnected");
        assert_eq!(v["skipped_count"], 3);
        assert_eq!(v["state"], "failed");
        assert_eq!(
            serde_json::to_value(ScanStatus::default()).unwrap()["reason_code"],
            serde_json::Value::Null
        );
    }
}
