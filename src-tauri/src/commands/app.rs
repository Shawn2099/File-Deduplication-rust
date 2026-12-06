//! Application-level commands: app state, version, exit.

use crate::error::IpcResult;
use crate::state::{
    shutdown_scan, take_interrupted_previous, take_settings_recovered, Shared, SHUTDOWN_GRACE,
};
use crate::store::{persistence_unavailable, take_snapshot_recovered, with_store};
use domain::{AppState, LaunchScreen};
use tauri::{AppHandle, Manager};

/// Launch state for the UI. `interrupted_previous`, `settings_recovered` and
/// `snapshot_recovered` are one-shot notices: true on the first call after launch only.
/// `persistence_unavailable` is not one-shot: it stays true for the whole session.
/// The licence (and the trial screens) join in Phase 7.
#[tauri::command]
pub async fn get_app_state(app: AppHandle) -> IpcResult<AppState> {
    let scan_running = app.state::<Shared>().lock().status.state == "running";
    let has_previous_scan = with_store(app, |s| s.has_snapshot()).await?;
    Ok(AppState {
        licence: None,
        has_previous_scan,
        scan_running,
        interrupted_previous: take_interrupted_previous(),
        settings_recovered: take_settings_recovered(),
        snapshot_recovered: take_snapshot_recovered(),
        persistence_unavailable: persistence_unavailable(),
        launch_screen: LaunchScreen::SelectLocations,
    })
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Stops a running scan (so its marker is cleaned up) and then ends the process.
#[tauri::command]
pub async fn exit_app(app: AppHandle) {
    let stopper = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        shutdown_scan(&stopper, SHUTDOWN_GRACE);
    })
    .await;
    app.exit(0);
}
