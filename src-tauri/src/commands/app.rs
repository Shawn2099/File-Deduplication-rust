//! Application-level commands: app state, version, exit.

use crate::error::IpcError;
use crate::error::IpcResult;
use crate::state::AppServices;
use crate::state::{
    shutdown_scan, take_interrupted_previous, take_settings_recovered, Shared, SHUTDOWN_GRACE,
};
use crate::store::{persistence_unavailable, take_snapshot_recovered, with_store};
use domain::{AppState, LaunchScreen, LicenceStatus, ScanPerformance};
use tauri::{AppHandle, Manager};

/// Launch state for the UI. `interrupted_previous`, `settings_recovered` and
/// `snapshot_recovered` are one-shot notices: true on the first call after launch only.
/// `persistence_unavailable` is not one-shot: it stays true for the whole session.
/// `launch_screen`: trial welcome on every trial launch, the exhausted page when the trial
/// is used up or the licence is invalid, straight to Select Locations when licensed.
#[tauri::command]
pub async fn get_app_state(app: AppHandle) -> IpcResult<AppState> {
    let scan_running = app.state::<Shared>().lock().status.state == "running";
    let has_previous_scan = with_store(app.clone(), |s| s.has_snapshot()).await?;
    let licence = app.state::<AppServices>().licensing.info();
    let launch_screen = match licence.status {
        LicenceStatus::Trial => LaunchScreen::TrialWelcome,
        LicenceStatus::TrialExhausted | LicenceStatus::Invalid => LaunchScreen::TrialExhausted,
        LicenceStatus::Licensed => LaunchScreen::SelectLocations,
    };
    Ok(AppState {
        licence: Some(licence),
        has_previous_scan,
        scan_running,
        interrupted_previous: take_interrupted_previous(),
        settings_recovered: take_settings_recovered(),
        snapshot_recovered: take_snapshot_recovered(),
        persistence_unavailable: persistence_unavailable(),
        launch_screen,
    })
}

#[tauri::command(async)]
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

/// The scan performance this run of SoleCopy started with (its scan pool was built from it).
/// `None` if the pool was never set up. The settings page compares it with the saved setting
/// to tell whether a restart is needed.
#[tauri::command(async)]
pub fn active_scan_performance() -> Option<ScanPerformance> {
    core_engine::scan_pool::active_performance()
}

/// Refuses while a scan or a delete is running.
fn ensure_idle(shared: &Shared) -> Result<(), IpcError> {
    let s = shared.lock();
    if s.status.state == "running" || s.delete_running {
        return Err(IpcError::from_code(crate::error::ErrorCode::Busy));
    }
    Ok(())
}

/// Restarts SoleCopy so a changed scan performance setting takes effect. Settings are already
/// on disk (Save Changes writes them before the UI asks). Tauri ends this process through the
/// normal exit path (the `RunEvent::Exit` handler stops scans and syncs logs), releases the
/// single-instance lock, and only then starts the new process.
#[tauri::command]
pub async fn restart_app(app: AppHandle) -> IpcResult<()> {
    ensure_idle(&app.state::<Shared>())?;
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_is_refused_while_busy() {
        let shared = Shared::default();
        assert!(ensure_idle(&shared).is_ok());
        shared.lock().delete_running = true;
        assert!(ensure_idle(&shared).is_err());
        shared.lock().delete_running = false;
        shared.lock().status.state = "running".to_owned();
        assert!(ensure_idle(&shared).is_err());
        shared.lock().status.state = "completed".to_owned();
        assert!(ensure_idle(&shared).is_ok());
    }
}
