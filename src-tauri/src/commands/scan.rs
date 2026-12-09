//! Scan lifecycle commands: choose locations, start, cancel and poll a scan.

use crate::error::{
    ErrorCode, IpcError, IpcResult, MSG_DRIVE_DISCONNECTED, MSG_FOLDER_NOT_ACCESSIBLE,
    MSG_LIST_DRIVES_FAILED, MSG_NO_LOCATIONS, MSG_PROTECTIONS_UNCONFIRMED, MSG_SCAN_CRASHED,
    MSG_SCAN_FAILED,
};
use crate::state::{
    data_dir, load_settings_strict, remove_scan_marker, write_scan_marker, AppServices, ScanStatus,
    Shared,
};
use crate::store::StoreHandle;
use core_engine::completion::{
    inaccessible_roots, is_accessible, run_scan_checked, ScanEnd, REAL_CHECKS,
};
use core_engine::roots::MAX_PATH_CHARS;
use core_engine::{
    prepare_scan, scan_config, PrepareError, ProtectionReason, RootsError, SkipReason, SkippedRoot,
};
use domain::{
    DriveInfo, LicenceStatus, ScanFailureReason, ScanResult, ScanStage, SkippedLocation,
    SkippedSummary,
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
pub async fn pick_folders(app: AppHandle, title: Option<String>) -> Vec<String> {
    app.dialog()
        .file()
        .set_title(title.unwrap_or_else(|| "Add folders to scan".to_owned()))
        .blocking_pick_folders()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

/// What the slot held before a scan claimed it, to put back if the scan never starts.
pub struct PreviousSlot {
    status: ScanStatus,
    started: Option<Instant>,
}

/// Waits (off the UI thread) for a cancelled scan's worker to finish, then claims the slot
/// for a scan that is still being prepared (protections and roots are being resolved). The
/// slot shows "running" and has a cancel flag from this moment, so a cancel or an app exit
/// during preparation is seen. Returns the new scan's generation, its cancel flag and what to
/// restore if preparation fails.
pub(crate) fn claim_scan_slot(shared: &Shared) -> IpcResult<(u64, Arc<AtomicBool>, PreviousSlot)> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        {
            let mut slot = shared.lock();
            if slot.delete_running {
                return Err(ErrorCode::Busy.into());
            }
            if slot.status.state != "running" {
                let previous = PreviousSlot {
                    status: slot.status.clone(),
                    started: slot.started,
                };
                slot.generation += 1;
                let cancel = Arc::new(AtomicBool::new(false));
                slot.status = ScanStatus {
                    state: "running".into(),
                    stage: Some(ScanStage::Collecting),
                    step: 1,
                    step_count: 5,
                    step_label: "Finding files".into(),
                    ..Default::default()
                };
                slot.started = Some(Instant::now());
                slot.cancel = Some(cancel.clone());
                return Ok((slot.generation, cancel, previous));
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

/// The scan could not be prepared: gives the slot back as it was (the previous result stays
/// what the UI sees). Does nothing if a newer scan owns the slot.
fn release_after_failed_prepare(shared: &Shared, generation: u64, previous: PreviousSlot) {
    let mut slot = shared.lock();
    if slot.generation != generation {
        return;
    }
    slot.cancel = None;
    slot.status = previous.status;
    slot.started = previous.started;
}

/// Preparation is done: true when a cancel arrived meanwhile. The scan is then not started
/// and the slot ends as "cancelled" (cancel wins; nothing was scanned or saved).
fn cancelled_while_preparing(shared: &Shared, generation: u64, cancel: &AtomicBool) -> bool {
    let mut slot = shared.lock();
    if slot.generation != generation || !cancel.load(Ordering::Relaxed) {
        return false;
    }
    slot.cancel = None;
    slot.status = ScanStatus {
        state: "cancelled".into(),
        ..Default::default()
    };
    true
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

/// The result as it is stored: on the trial (`limit` is `Some`) only the first `limit` groups,
/// sorted A-Z, with the totals recomputed from them and `trial_limited` set when groups were
/// cut; otherwise the result itself.
pub fn result_for_storage(
    result: &ScanResult,
    limit: Option<usize>,
) -> std::borrow::Cow<'_, ScanResult> {
    match limit {
        Some(max) => std::borrow::Cow::Owned(domain::apply_trial_limit(result.clone(), max)),
        None => std::borrow::Cow::Borrowed(result),
    }
}

/// A trial scan is counted only when it ran to the end and was saved: even one that found no
/// duplicates; never one that was cancelled or failed.
pub fn counts_as_trial_scan(end: &ScanEnd) -> bool {
    matches!(end, ScanEnd::Completed { .. })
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
            tracing::warn!("saving the snapshot failed: {e}");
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
    started: Instant,
    published: bool,
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        if self.published {
            return;
        }
        tracing::error!("scan worker exited without a result; reporting a crash");
        crate::events::scan_end(
            &ScanEnd::Failed {
                reason: ScanFailureReason::Crashed,
                skipped_count: 0,
            },
            None,
            &[],
            self.started.elapsed().as_millis() as u64,
        );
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

/// Splits the selection the UI sent: the acceptable absolute roots (cleaned up, nested and
/// duplicate ones removed) and the entries that are not acceptable paths, reported as skipped
/// `unreadable` locations instead of being dropped silently.
pub fn split_selection(raw: Vec<String>) -> (Vec<PathBuf>, Vec<SkippedLocation>) {
    let invalid: Vec<SkippedLocation> = raw
        .iter()
        .filter(|r| core_engine::roots::validate_absolute(r).is_err())
        .map(|r| SkippedLocation {
            path: PathBuf::from(r),
            reason: skip_reason_code(SkipReason::Unreadable).into(),
        })
        .collect();
    let valid = core_engine::roots::normalize_roots(raw.into_iter().map(PathBuf::from).collect());
    (valid, invalid)
}

/// Most locations one scan may start with (the same cap as `check_locations`).
const MAX_SCAN_ROOTS: usize = 64;

/// Refuses a request with too many roots or a root longer than any Windows path.
pub fn check_scan_request(roots: &[String]) -> IpcResult<()> {
    if roots.len() > MAX_SCAN_ROOTS {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            format!("You can scan up to {MAX_SCAN_ROOTS} locations at a time."),
        ));
    }
    if roots.iter().any(|r| r.chars().count() > MAX_PATH_CHARS) {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            format!("A selected location is longer than {MAX_PATH_CHARS} characters."),
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn start_scan(
    app: AppHandle,
    roots: Vec<String>,
    discard_log: Option<bool>,
) -> IpcResult<()> {
    let result = start_scan_inner(app, roots, discard_log.unwrap_or(false)).await;
    if let Err(e) = &result {
        crate::events::scan_not_started(&e.code);
    }
    result
}

async fn start_scan_inner(app: AppHandle, roots: Vec<String>, discard_log: bool) -> IpcResult<()> {
    check_scan_request(&roots)?;
    // Trial used up (or an unusable licence): no scan, whatever else is wrong with the request.
    let licensing = app.state::<AppServices>().licensing.clone();
    let licence = licensing.info();
    match licence.status {
        LicenceStatus::Trial | LicenceStatus::Licensed => {}
        LicenceStatus::Invalid => return Err(ErrorCode::LicenceInvalid.into()),
        LicenceStatus::TrialExhausted => return Err(ErrorCode::TrialExhausted.into()),
    }
    // On the trial only the first groups A-Z are kept (cut when the scan is stored).
    let trial_limit =
        (licence.status == LicenceStatus::Trial).then_some(licence.max_groups_per_scan);
    let (roots, invalid) = split_selection(roots);
    if roots.is_empty() {
        return Err(ErrorCode::NoLocations.into());
    }
    // Fail closed: a settings file that exists but cannot be read must not become the
    // defaults (the user's excluded folders would silently stop applying).
    let settings = load_settings_strict(&app)?;
    let own_data = data_dir(&app).map_err(|_| IpcError::internal(MSG_PROTECTIONS_UNCONFIRMED))?;

    // The slot is claimed before the slow resolution so a cancel or an app exit during it is
    // noticed; every early return below gives it back.
    let claim_app = app.clone();
    let (generation, cancel, previous) =
        tauri::async_runtime::spawn_blocking(move || claim_scan_slot(&claim_app.state::<Shared>()))
            .await
            .map_err(|_| IpcError::internal(MSG_SCAN_FAILED))??;

    // The deletion log of the previous scan must be complete before the new scan can replace
    // it. From here no delete can start, so what is complete now stays complete. Only the
    // user's explicit "Start scan without saving" skips this.
    if let Err(e) = deletion_log_gate(&app, discard_log).await {
        release_after_failed_prepare(&app.state::<Shared>(), generation, previous);
        return Err(e);
    }

    // Protections and roots are resolved together (a typed root can be an alias of another
    // volume), and every scan root must be readable, before anything starts. Listing a
    // network share can be slow, so this runs off the UI thread.
    // D4: the reports folder is protected like SoleCopy's own data folder (not saved).
    let resolve_settings = crate::reports::with_reports_excluded(&settings);
    let prepared = tauri::async_runtime::spawn_blocking(move || {
        let prepared = prepare_scan(&roots, &resolve_settings, &own_data).map_err(|e| match e {
            PrepareError::Roots(RootsError::NoUsableRoots) => {
                IpcError::new(ErrorCode::NoLocations, MSG_NO_SCANNABLE_LOCATIONS)
            }
            PrepareError::Protections(e) => {
                tracing::warn!("protections could not be resolved: {e}");
                IpcError::internal(MSG_PROTECTIONS_UNCONFIRMED)
            }
            PrepareError::Roots(other) => {
                tracing::warn!("selected locations could not be resolved: {other}");
                IpcError::internal(MSG_SCAN_FAILED)
            }
        })?;
        let access: Vec<PathBuf> = prepared
            .resolved
            .scan_roots
            .iter()
            .map(|r| r.access.clone())
            .collect();
        let bad = inaccessible_roots(&access, &is_accessible).len();
        if bad > 0 {
            return Err(folder_not_accessible(bad));
        }
        Ok(prepared)
    })
    .await
    .map_err(|_| IpcError::internal(MSG_SCAN_FAILED))
    .and_then(|r| r);
    let prepared = match prepared {
        Ok(p) => p,
        Err(e) => {
            release_after_failed_prepare(&app.state::<Shared>(), generation, previous);
            return Err(e);
        }
    };
    let (resolved, protections) = (prepared.resolved, prepared.protections);
    // Entries the UI sent that are not paths come first, then what resolution left out.
    let mut skipped_locations = invalid;
    skipped_locations.extend(to_skipped_locations(&resolved.skipped));

    // A cancel (or an app exit) that arrived while preparing wins: nothing is started.
    if cancelled_while_preparing(&app.state::<Shared>(), generation, &cancel) {
        crate::events::scan_end(&ScanEnd::Cancelled, None, &skipped_locations, 0);
        return Ok(());
    }

    let scanner = app.state::<AppServices>().scanner.clone();
    // The engine gets `\\?\` paths and the complete protection list (built-in, cloud, own
    // data folder and the user's custom folders).
    let config = scan_config(
        &resolved,
        &protections,
        settings.skip_system_folders || settings.skip_app_folders || settings.skip_recycle_bin,
        settings.performance,
    );
    let performance = settings.performance;
    let display_roots: Vec<PathBuf> = resolved
        .scan_roots
        .iter()
        .map(|r| r.display.clone())
        .collect();
    let data = data_dir(&app).ok();
    if let Some(dir) = &data {
        if let Err(e) = write_scan_marker(dir, &display_roots) {
            tracing::warn!("could not write the scan marker: {e}");
        }
    }

    let exclusions = config.excluded_folders.len();
    std::thread::spawn(move || {
        let started = Instant::now();
        let elapsed = move || started.elapsed().as_millis() as u64;
        // Publishes a `crashed` failure if anything below panics before the terminal state.
        let mut guard = WorkerGuard {
            app: app.clone(),
            generation,
            data: data.clone(),
            started,
            published: false,
        };
        crate::events::system_facts_once();
        if crate::logging::is_enabled() {
            // Only the log needs the drive list; a failure just means folders are not told apart.
            let drives = scanner.list_drives().unwrap_or_default();
            crate::events::scan_start(
                crate::events::classify_roots(&display_roots, &drives),
                performance,
                core_engine::scan_pool::threads(),
                core_engine::scan_pool::background(),
                exclusions,
            );
        }
        let last_step = std::sync::atomic::AtomicU8::new(0);
        // Per-step timings for the diagnostic log; only filled while logging is on.
        let timings = std::sync::Mutex::new(crate::events::ScanTimings::default());
        // Per-thread; released on every exit path, including a panic unwind.
        let _keep_awake = platform::power::KeepAwake::new();
        let shared = app.state::<Shared>();
        let tracker = std::sync::Mutex::new(core_engine::progress::StepTracker::new());
        let on_progress = |p: domain::ScanProgress| {
            // Held until the slot is written so two threads cannot publish out of order.
            let mut tracker = tracker.lock().unwrap_or_else(|e| e.into_inner());
            let view = tracker.update(&p);
            crate::events::scan_stage(&last_step, &view, p.stage, elapsed());
            if crate::logging::is_enabled() && p.step == view.step {
                timings.lock().unwrap_or_else(|e| e.into_inner()).record(
                    view.step,
                    p.files_processed,
                    p.done,
                    elapsed(),
                );
            }
            let mut slot = shared.lock();
            if slot.generation != generation {
                return;
            }
            if p.stage == ScanStage::Collecting {
                slot.status.files_found = slot.status.files_found.max(p.files_processed);
            }
            slot.status.stage = Some(p.stage);
            slot.status.files_processed = p.files_processed;
            slot.status.step = view.step;
            slot.status.step_count = view.step_count;
            slot.status.step_label = view.step_label.to_string();
            slot.status.step_percent = view.step_percent;
            slot.status.count = view.count;
            slot.status.count_total = view.files_total;
        };
        let store = app.state::<StoreHandle>();
        // Scanning runs in the scan pool (background mode only on Low); the save below runs on this
        // normal-priority thread.
        let pending = std::sync::Mutex::new(None);
        let end = core_engine::scan_pool::install(|| {
            run_scan_checked(
                scanner.as_ref(),
                &config,
                cancel.clone(),
                &on_progress,
                &REAL_CHECKS,
                &|result, skipped, changed| {
                    let stored = result_for_storage(result, trial_limit).into_owned();
                    *pending.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some((stored, skipped, changed));
                    Ok(())
                },
            )
        });
        if crate::logging::is_enabled() {
            let t = timings.lock().unwrap_or_else(|e| e.into_inner());
            crate::events::scan_steps(&t, elapsed());
        }
        let mut totals = None;
        let end = match (end, pending.into_inner().unwrap_or_else(|e| e.into_inner())) {
            (
                ScanEnd::Completed {
                    has_duplicates,
                    skipped_count,
                },
                Some((stored, skipped, changed)),
            ) => {
                totals = Some(crate::events::ScanTotals::from(&stored));
                let save_started = Instant::now();
                let saved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    persist_snapshot(&store, &stored, skipped, changed, &skipped_locations)
                }));
                crate::events::snapshot_saved(
                    matches!(saved, Ok(Ok(()))),
                    save_started.elapsed().as_millis() as u64,
                );
                match saved {
                    Ok(Ok(())) => ScanEnd::Completed {
                        has_duplicates,
                        skipped_count,
                    },
                    Ok(Err(e)) => {
                        tracing::warn!("could not save the scan: {e}");
                        ScanEnd::Failed {
                            reason: ScanFailureReason::Internal,
                            skipped_count,
                        }
                    }
                    Err(_) => ScanEnd::Failed {
                        reason: ScanFailureReason::Crashed,
                        skipped_count,
                    },
                }
            }
            (end, _) => end,
        };
        crate::events::scan_end(&end, totals, &skipped_locations, elapsed());
        // Counted only after the result was saved, and before the UI sees "completed".
        if counts_as_trial_scan(&end) {
            licensing.record_completed_scan();
        }

        // The marker goes before the terminal state is published, on every outcome.
        if let Some(dir) = &data {
            remove_scan_marker(dir);
        }
        let completed = matches!(end, ScanEnd::Completed { .. });
        {
            let mut slot = shared.lock();
            guard.published = true;
            if slot.generation != generation {
                return; // a newer scan owns the slot now
            }
            slot.cancel = None;
            apply_end(&mut slot.status, end);
        }
        // The results are already showing; the folder and the workbook follow without
        // delaying or failing the scan.
        if completed {
            spawn_report_thread(app.clone(), generation);
        }
    });
    Ok(())
}

/// The next-scan gate: makes sure `Deletion log.csv` holds every row of the previous scan.
/// `deletion_log_unsaved` (with the path) when it cannot be written; `discard` skips the check
/// and writes one counts-only line to the diagnostic log (D11).
async fn deletion_log_gate(app: &AppHandle, discard: bool) -> IpcResult<()> {
    use crate::deletion_log::{sync_deletion_log, LogStatus};
    let gate_app = app.clone();
    let status = tauri::async_runtime::spawn_blocking(move || {
        if discard {
            let rows = gate_app
                .state::<StoreHandle>()
                .lock()
                .deletion_counts()
                .map_or(0, |c| c.rows);
            if rows > 0 {
                crate::events::deletion_log_discarded(rows);
            }
            return LogStatus::NothingToDo;
        }
        let lock = gate_app.state::<crate::reports::ReportLock>();
        let guard = lock.lock();
        crate::reports::with_app_ctx(&gate_app, |ctx| sync_deletion_log(ctx, &guard))
    })
    .await
    .map_err(|_| IpcError::internal(MSG_SCAN_FAILED))?;
    match status {
        LogStatus::NothingToDo | LogStatus::Synced { .. } => Ok(()),
        LogStatus::Locked(path) => Err(deletion_log_unsaved(&path, true)),
        LogStatus::Unavailable(path, _) => Err(deletion_log_unsaved(&path, false)),
    }
}

/// The question the user answers with "Choose folder" or "Start scan without saving".
pub fn deletion_log_unsaved(path: &std::path::Path, locked: bool) -> IpcError {
    let mut message = format!(
        "The deletion log for your previous scan can't be saved to {}. Choose another folder to save it, or start the new scan without saving it.",
        path.display()
    );
    if locked {
        message.push_str(" If Deletion log.csv is open in Excel, close it and try again.");
    }
    IpcError::new(ErrorCode::DeletionLogUnsaved, message)
}

/// Writes the scan folder and `Scan result.xlsx` on a normal-priority thread of its own (never
/// the scan pool). A problem is stored in the scan status, once, if this scan still owns it.
fn spawn_report_thread(app: AppHandle, generation: u64) {
    let spawned = std::thread::Builder::new()
        .name("solecopy-report".into())
        .spawn(move || {
            let xlsx_started = std::time::Instant::now();
            let outcome = {
                let lock = app.state::<crate::reports::ReportLock>();
                let guard = lock.lock();
                crate::reports::ensure_scan_folder_app(&app, &guard)
            };
            crate::events::report_xlsx(outcome.is_ok(), xlsx_started.elapsed().as_millis() as u64);
            if let Err(problem) = outcome {
                tracing::warn!("scan report could not be saved");
                let shared = app.state::<Shared>();
                let mut slot = shared.lock();
                if slot.generation == generation {
                    slot.status.report_problem = Some(problem.to_string());
                }
            }
        });
    if spawned.is_err() {
        tracing::warn!("report thread could not be started");
    }
}

#[tauri::command(async)]
pub fn cancel_scan(shared: State<'_, Shared>) {
    if let Some(flag) = &shared.lock().cancel {
        flag.store(true, Ordering::Relaxed);
        crate::events::cancel_requested();
    }
}

#[tauri::command(async)]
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
    fn invalid_selection_entries_are_reported_not_dropped() {
        let (valid, invalid) = split_selection(vec![
            r"D:\Work".into(),
            "relative".into(),
            r"D:\..".into(),
            "".into(),
            r"D:\Work\Sub".into(),
        ]);
        assert_eq!(valid, vec![PathBuf::from(r"D:\Work")]);
        let paths: Vec<_> = invalid.iter().map(|s| s.path.clone()).collect();
        assert_eq!(
            paths,
            vec![
                PathBuf::from("relative"),
                PathBuf::from(r"D:\.."),
                PathBuf::from("")
            ]
        );
        assert!(invalid.iter().all(|s| s.reason == "unreadable"));
        // Nothing valid: the caller refuses with "no locations".
        assert!(split_selection(vec!["x".into()]).0.is_empty());
    }

    #[test]
    fn scan_request_limits() {
        let ok: Vec<String> = (0..MAX_SCAN_ROOTS).map(|i| format!(r"D:\f{i}")).collect();
        assert!(check_scan_request(&ok).is_ok());
        let mut many = ok.clone();
        many.push(r"D:\extra".into());
        assert_eq!(
            check_scan_request(&many).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        let at_limit = format!(r"D:\{}", "a".repeat(MAX_PATH_CHARS - 3));
        assert!(check_scan_request(&[at_limit]).is_ok());
        let long = format!(r"D:\{}", "a".repeat(MAX_PATH_CHARS));
        assert_eq!(
            check_scan_request(&[long]).unwrap_err().code,
            ErrorCode::InvalidInput
        );
    }

    #[test]
    fn slot_is_claimed_before_resolution_and_cancel_is_seen() {
        let shared = Shared::default();
        {
            let mut slot = shared.lock();
            slot.status.state = "completed".into();
        }
        let (generation, cancel, previous) = claim_scan_slot(&shared).unwrap();
        assert_eq!(shared.lock().status.state, "running");
        // A second start while preparing is refused.
        assert_eq!(
            claim_scan_slot(&shared).err().map(|e| e.code),
            Some(ErrorCode::ScanRunning)
        );
        // Cancel during preparation reaches the flag that start_scan checks afterwards.
        shared
            .lock()
            .cancel
            .as_ref()
            .unwrap()
            .store(true, Ordering::Relaxed);
        assert!(cancelled_while_preparing(&shared, generation, &cancel));
        let status = shared.lock().status.clone();
        assert_eq!(status.state, "cancelled");
        assert!(shared.lock().cancel.is_none());
        // The slot can be claimed again, with a newer generation.
        let (next, _, _) = claim_scan_slot(&shared).unwrap();
        assert_eq!(next, generation + 1);
        drop(previous);
    }

    #[test]
    fn failed_preparation_restores_the_previous_state() {
        let shared = Shared::default();
        shared.lock().status.state = "completed".into();
        shared.lock().status.has_duplicates = true;
        let (generation, cancel, previous) = claim_scan_slot(&shared).unwrap();
        assert!(!cancelled_while_preparing(&shared, generation, &cancel));
        release_after_failed_prepare(&shared, generation, previous);
        let slot = shared.lock();
        assert_eq!(slot.status.state, "completed");
        assert!(slot.status.has_duplicates);
        assert!(slot.cancel.is_none());
    }

    #[test]
    fn a_stale_preparation_never_touches_a_newer_scan() {
        let shared = Shared::default();
        let (old, cancel, previous) = claim_scan_slot(&shared).unwrap();
        // The old preparation ended some other way and a newer scan claimed the slot.
        shared.lock().status.state = "idle".into();
        let (newer, _, _) = claim_scan_slot(&shared).unwrap();
        assert!(newer > old);
        cancel.store(true, Ordering::Relaxed);
        assert!(!cancelled_while_preparing(&shared, old, &cancel));
        release_after_failed_prepare(&shared, old, previous);
        assert_eq!(shared.lock().status.state, "running");
        assert_eq!(shared.lock().generation, newer);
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

    fn synthetic_result(groups: usize) -> ScanResult {
        use domain::{group_totals, DuplicateFile, DuplicateGroup};
        // Names in a scrambled order so that sorting matters.
        let groups: Vec<DuplicateGroup> = (0..groups)
            .map(|i| {
                let n = (i * 37) % groups.max(1);
                let name = format!("file-{n:03}.pdf");
                let files = (0..2)
                    .map(|c| DuplicateFile {
                        path: PathBuf::from(format!(r"D:\copy{c}\{name}")),
                        file_name: name.clone(),
                        extension: "pdf".into(),
                        size_bytes: 100,
                        modified_timestamp: None,
                        modified_nanos: None,
                    })
                    .collect();
                DuplicateGroup::new(format!("grp-{i:05}"), 100, files)
            })
            .collect();
        let totals = group_totals(&groups);
        ScanResult {
            scan_id: "scan".into(),
            completed_at_utc: "2026-12-06T00:00:00Z".into(),
            scanned_roots: vec![PathBuf::from(r"D:\")],
            total_files_scanned: 1000,
            total_groups: totals.total_groups,
            extra_copies: totals.extra_copies,
            extra_copies_bytes: totals.extra_copies_bytes,
            trial_limited: false,
            groups,
        }
    }

    #[test]
    fn trial_stores_exactly_the_first_50_groups_a_to_z_with_matching_totals() {
        let store = StoreHandle(Mutex::new(Store::open_in_memory().unwrap()));
        let result = synthetic_result(80);
        let stored = result_for_storage(&result, Some(licensing::TRIAL_MAX_GROUPS));
        persist_snapshot(&store, &stored, 0, 0, &[]).unwrap();

        let loaded = store.lock().load_scan_result().unwrap().unwrap();
        assert_eq!(loaded.groups.len(), 50);
        assert_eq!(loaded.total_groups, 50);
        assert_eq!(loaded.extra_copies, 50);
        assert_eq!(loaded.extra_copies_bytes, 50 * 100);
        assert!(loaded.trial_limited);
        let names: Vec<&str> = loaded.groups.iter().map(|g| g.file_name.as_str()).collect();
        let mut sorted = names.clone();
        sorted.sort_by_key(|n| n.to_lowercase());
        assert_eq!(names, sorted);
        assert_eq!(names[0], "file-000.pdf");
        assert_eq!(names[49], "file-049.pdf");
        // The summary cards read the same 50.
        let summary = store.lock().summary().unwrap().unwrap();
        assert_eq!((summary.groups, summary.trial_limited), (50, true));
    }

    #[test]
    fn trial_with_few_groups_is_not_marked_limited_and_licensed_is_untouched() {
        let few = synthetic_result(10);
        let stored = result_for_storage(&few, Some(50));
        assert_eq!(stored.groups.len(), 10);
        assert!(!stored.trial_limited);

        let many = synthetic_result(80);
        let stored = result_for_storage(&many, None);
        assert!(matches!(stored, std::borrow::Cow::Borrowed(_)));
        assert_eq!(stored.groups.len(), 80);
        assert!(!stored.trial_limited);
    }

    #[test]
    fn only_completed_scans_count_towards_the_trial() {
        let completed = |has_duplicates| ScanEnd::Completed {
            has_duplicates,
            skipped_count: 0,
        };
        assert!(counts_as_trial_scan(&completed(true)));
        assert!(counts_as_trial_scan(&completed(false)));
        assert!(!counts_as_trial_scan(&ScanEnd::Cancelled));
        assert!(!counts_as_trial_scan(&ScanEnd::Failed {
            reason: ScanFailureReason::Internal,
            skipped_count: 0,
        }));
    }
}
