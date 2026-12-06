//! Tauri commands for the client prototype (see docs/plan/MVP_PLAN.md).
//! The UI is the Stitch HTML in ui/app/; pages call these with `window.__TAURI__.core.invoke`.

use domain::{
    AppSettings, DomainError, DriveInfo, DuplicateScanner, LicenseProvider, LicenseState, ReportExporter, ReportFormat,
    ScanConfig, ScanResult, ScanStage,
};
use serde::Serialize;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

pub struct AppServices {
    pub scanner: Arc<dyn DuplicateScanner>,
    pub licensing: Arc<dyn LicenseProvider>,
    pub reporting: Arc<dyn ReportExporter>,
}

/// What the Scanning page polls.
#[derive(Clone, Serialize, Default)]
pub struct ScanStatus {
    /// idle | running | completed | cancelled | failed
    pub state: String,
    pub stage: Option<ScanStage>,
    pub files_processed: u64,
    pub files_found: u64,
    pub elapsed_ms: u64,
    pub error: Option<String>,
    pub has_duplicates: bool,
}

#[derive(Default)]
struct ScanSlot {
    status: ScanStatus,
    started: Option<Instant>,
    cancel: Option<Arc<AtomicBool>>,
    result: Option<ScanResult>,
    /// Bumped for every scan so a stale worker can never overwrite a newer scan's state.
    generation: u64,
}

#[derive(Default)]
struct Shared(Mutex<ScanSlot>);

impl Shared {
    /// Locks the scan slot; a poisoned lock (a panicked worker) is still usable.
    fn lock(&self) -> MutexGuard<'_, ScanSlot> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

const MSG_SCAN_FAILED: &str =
    "The scan could not be completed. Please check the selected locations and try again.";
const MSG_SCAN_CRASHED: &str = "The scan stopped unexpectedly. Please try again.";
const MSG_EXPORT_FAILED: &str =
    "Could not save the report. Close the file if it is open in another program and try again.";

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

/// Saved settings; a missing or corrupt file gives the defaults.
fn load_settings(app: &AppHandle) -> AppSettings {
    settings_file(app)
        .ok()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn last_scan_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("last_scan.json"))
}

fn load_saved(app: &AppHandle) -> Option<ScanResult> {
    let file = last_scan_file(app).ok()?;
    let text = std::fs::read_to_string(file).ok()?;
    serde_json::from_str(&text).ok()
}

#[tauri::command]
fn get_license_status(services: State<'_, AppServices>) -> Result<LicenseState, String> {
    services.licensing.status().map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_drives(services: State<'_, AppServices>) -> Result<Vec<DriveInfo>, String> {
    let scanner = services.scanner.clone();
    tauri::async_runtime::spawn_blocking(move || scanner.list_drives())
        .await
        .map_err(|_| "Could not list the drives on this computer.".to_string())?
        .map_err(|_| "Could not list the drives on this computer.".to_string())
}

#[tauri::command]
async fn pick_folders(app: AppHandle) -> Vec<String> {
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

#[tauri::command]
fn get_settings(app: AppHandle) -> AppSettings {
    load_settings(&app)
}

#[tauri::command]
fn save_settings(app: AppHandle, settings: AppSettings) -> Result<(), String> {
    let err = || "Could not save your settings. Please try again.".to_string();
    let file = settings_file(&app).map_err(|_| err())?;
    let json = serde_json::to_string_pretty(&settings).map_err(|_| err())?;
    std::fs::write(file, json).map_err(|_| err())
}

#[tauri::command]
fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
fn open_logs_folder(app: AppHandle) -> Result<(), String> {
    let err = || "Could not open the logs folder.".to_string();
    let dir = app.path().app_data_dir().map_err(|_| err())?.join("logs");
    std::fs::create_dir_all(&dir).map_err(|_| err())?;
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|_| err())
}

/// Waits (off the UI thread) for a cancelled scan's worker to finish, then claims the slot.
/// Returns the new scan's generation and cancel flag.
fn claim_scan_slot(app: &AppHandle) -> Result<(u64, Arc<AtomicBool>), String> {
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
            let cancelling = slot.cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed));
            if !cancelling {
                return Err("A scan is already running.".into());
            }
        }
        if Instant::now() >= deadline {
            return Err("The previous scan is still stopping. Please try again in a moment.".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[tauri::command]
async fn start_scan(app: AppHandle, roots: Vec<String>) -> Result<(), String> {
    if roots.is_empty() {
        return Err("Select at least one drive or folder.".into());
    }
    let claim_app = app.clone();
    let (generation, cancel) =
        tauri::async_runtime::spawn_blocking(move || claim_scan_slot(&claim_app))
            .await
            .map_err(|_| MSG_SCAN_FAILED.to_string())??;

    let settings = load_settings(&app);
    let scanner = app.state::<AppServices>().scanner.clone();
    let config = ScanConfig {
        roots: roots.into_iter().map(PathBuf::from).collect(),
        excluded_folders: settings.custom_excluded_folders,
        use_built_in_protections: settings.built_in_protections_enabled,
        performance: settings.performance,
    };

    std::thread::spawn(move || {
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
fn cancel_scan(shared: State<'_, Shared>) {
    if let Some(flag) = &shared.lock().cancel {
        flag.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
fn scan_status(shared: State<'_, Shared>) -> ScanStatus {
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

/// The latest completed scan: from this session, or the one saved on disk.
#[tauri::command]
async fn get_results(app: AppHandle) -> Option<ScanResult> {
    let shared = app.state::<Shared>();
    let mut slot = shared.lock();
    if slot.result.is_none() {
        slot.result = load_saved(&app);
    }
    slot.result.clone()
}

#[tauri::command]
fn reveal_file(path: String) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    if !std::path::Path::new(&path).exists() {
        return Err("This file no longer exists at this location.".into());
    }
    // Explorer needs exactly /select,"<path>" (paths may contain spaces).
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{path}\""))
        .spawn()
        .map(|_| ())
        .map_err(|_| "Could not open File Explorer.".to_string())
}

const BLOCKED_OPEN_EXTENSIONS: &[&str] =
    &[
        "exe", "bat", "cmd", "com", "msi", "ps1", "vbs", "js", "lnk", "scr", "hta", "wsf", "wsh",
        "jse", "vbe", "jar", "reg", "msc", "cpl", "pif", "scf", "url", "inf", "chm", "appx",
        "msix", "appxbundle", "msixbundle", "msp", "dll", "sys", "docm", "xlsm", "pptm",
    ];

fn is_blocked_to_open(path: &std::path::Path) -> bool {
    // Windows strips trailing dots/spaces, so "foo.exe." would still launch foo.exe.
    if path.to_str().is_some_and(|s| s.ends_with('.') || s.ends_with(' ')) {
        return true;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| BLOCKED_OPEN_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

#[tauri::command]
fn open_file(path: String) -> Result<(), String> {
    let p = std::path::Path::new(&path);
    if is_blocked_to_open(p) {
        return Err("For safety, ClearVault does not open program files. Use Open Containing Folder instead.".into());
    }
    if !p.exists() {
        return Err("This file no longer exists at this location.".into());
    }
    std::process::Command::new("explorer.exe")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|_| "Could not open this file.".to_string())
}

/// Ask where to save, then write the report. Returns the saved path, or None if cancelled.
async fn export_report_dialog(
    app: AppHandle,
    format: ReportFormat,
) -> Result<Option<String>, String> {
    let result = {
        let shared = app.state::<Shared>();
        let held = shared.lock().result.clone();
        held.or_else(|| load_saved(&app))
    };
    let Some(result) = result else {
        return Err("There are no scan results to export.".into());
    };
    let (ext, title, filter) = match format {
        ReportFormat::Excel => ("xlsx", "Save Excel report", "Excel workbook"),
        ReportFormat::Pdf => ("pdf", "Save PDF report", "PDF document"),
    };
    let date = result.completed_at_utc.get(..10).unwrap_or("report").to_string();
    let Some(target) = app
        .dialog()
        .file()
        .set_title(title)
        .set_file_name(format!("ClearVault_Duplicate_Report_{date}.{ext}"))
        .add_filter(filter, &[ext])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = target.into_path().map_err(|_| MSG_EXPORT_FAILED.to_string())?;
    let reporting = app.state::<AppServices>().reporting.clone();
    let out = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reporting.export_report(&result, format, "", &out)
    })
    .await
    .map_err(|_| MSG_EXPORT_FAILED.to_string())?
    .map_err(|_| MSG_EXPORT_FAILED.to_string())?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
async fn export_excel(app: AppHandle) -> Result<Option<String>, String> {
    export_report_dialog(app, ReportFormat::Excel).await
}

#[tauri::command]
async fn export_pdf(app: AppHandle) -> Result<Option<String>, String> {
    export_report_dialog(app, ReportFormat::Pdf).await
}

#[tauri::command]
fn exit_app(app: AppHandle) {
    app.exit(0);
}

pub fn run_with_services(services: AppServices) {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(services)
        .manage(Shared::default())
        .setup(|app| {
            // Thread pool size is fixed for the process; a changed setting applies on next start.
            core_engine::apply_performance(load_settings(app.handle()).performance);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_license_status,
            list_drives,
            pick_folders,
            get_settings,
            save_settings,
            app_version,
            open_logs_folder,
            start_scan,
            cancel_scan,
            scan_status,
            get_results,
            reveal_file,
            open_file,
            export_excel,
            export_pdf,
            exit_app
        ])
        .run(tauri::generate_context!())
        .expect("error while running ClearVault CA");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_files_are_not_opened() {
        for f in ["a.EXE", "b.bat", "c.Lnk", "d.js", "e.ps1"] {
            assert!(is_blocked_to_open(std::path::Path::new(f)), "{f}");
        }
        assert!(!is_blocked_to_open(std::path::Path::new("report.pdf")));
        assert!(!is_blocked_to_open(std::path::Path::new("noext")));
    }
}
