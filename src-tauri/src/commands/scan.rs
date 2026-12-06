//! Scan lifecycle commands: choose locations, start, cancel and poll a scan.

use crate::error::{
    ErrorCode, IpcError, IpcResult, MSG_LIST_DRIVES_FAILED, MSG_SCAN_CRASHED, MSG_SCAN_FAILED,
};
use crate::state::{last_scan_file, load_settings, AppServices, ScanStatus, Shared};
use domain::{DomainError, DriveInfo, ScanConfig, ScanStage};
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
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

#[tauri::command]
pub async fn start_scan(app: AppHandle, roots: Vec<String>) -> IpcResult<()> {
    if roots.is_empty() {
        return Err(ErrorCode::NoLocations.into());
    }
    let claim_app = app.clone();
    let (generation, cancel) =
        tauri::async_runtime::spawn_blocking(move || claim_scan_slot(&claim_app))
            .await
            .map_err(|_| IpcError::internal(MSG_SCAN_FAILED))??;

    let settings = load_settings(&app);
    let scanner = app.state::<AppServices>().scanner.clone();
    let config = ScanConfig {
        roots: roots.into_iter().map(PathBuf::from).collect(),
        excluded_folders: settings.custom_excluded_folders,
        use_built_in_protections: settings.built_in_protections_enabled,
        performance: settings.performance,
    };

    std::thread::spawn(move || {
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
        let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
            scanner.scan(&config, cancel.clone(), &on_progress)
        }));

        let mut slot = shared.lock();
        if slot.generation != generation {
            return; // a newer scan owns the slot now
        }
        slot.cancel = None;
        match outcome {
            _ if cancel.load(Ordering::Relaxed) => slot.status.state = "cancelled".into(),
            Ok(Ok(result)) => {
                if let Ok(file) = last_scan_file(&app) {
                    if let Ok(json) = serde_json::to_string(&result) {
                        let _ = std::fs::write(file, json);
                    }
                }
                slot.status.has_duplicates = !result.groups.is_empty();
                slot.status.state = "completed".into();
                slot.result = Some(result);
            }
            Ok(Err(DomainError::Cancelled)) => slot.status.state = "cancelled".into(),
            Ok(Err(_)) => {
                slot.status.state = "failed".into();
                slot.status.error = Some(MSG_SCAN_FAILED.into());
            }
            Err(_) => {
                slot.status.state = "failed".into();
                slot.status.error = Some(MSG_SCAN_CRASHED.into());
            }
        }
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
