//! Tauri commands for the client prototype (see docs/plan/MVP_PLAN.md).
//! The UI is the Stitch HTML in ui/app/; pages call these with `window.__TAURI__.core.invoke`.

use domain::{
    DriveInfo, DuplicateScanner, LicenseProvider, LicenseState, ReportExporter, ReportFormat,
    ScanConfig, ScanPerformance, ScanResult, ScanStage,
};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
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
}

#[derive(Default)]
struct Shared(Mutex<ScanSlot>);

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
fn list_drives(services: State<'_, AppServices>) -> Result<Vec<DriveInfo>, String> {
    services.scanner.list_drives().map_err(|e| e.to_string())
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
fn start_scan(
    app: AppHandle,
    services: State<'_, AppServices>,
    shared: State<'_, Shared>,
    roots: Vec<String>,
) -> Result<(), String> {
    if roots.is_empty() {
        return Err("Select at least one drive or folder.".into());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut slot = shared.0.lock().unwrap();
        if slot.status.state == "running" {
            return Err("A scan is already running.".into());
        }
        slot.status = ScanStatus { state: "running".into(), stage: Some(ScanStage::Collecting), ..Default::default() };
        slot.started = Some(Instant::now());
        slot.cancel = Some(cancel.clone());
    }

    let scanner = services.scanner.clone();
    let config = ScanConfig {
        roots: roots.into_iter().map(PathBuf::from).collect(),
        excluded_folders: vec![],
        use_built_in_protections: true,
        performance: ScanPerformance::Balanced,
    };

    std::thread::spawn(move || {
        let shared = app.state::<Shared>();
        let on_progress = |p: domain::ScanProgress| {
            let mut slot = shared.0.lock().unwrap();
            if p.stage == ScanStage::Collecting {
                slot.status.files_found = slot.status.files_found.max(p.files_processed);
            }
            slot.status.stage = Some(p.stage);
            slot.status.files_processed = p.files_processed;
        };
        let outcome = scanner.scan(&config, cancel.clone(), &on_progress);

        let mut slot = shared.0.lock().unwrap();
        slot.cancel = None;
        match outcome {
            _ if cancel.load(Ordering::Relaxed) => slot.status.state = "cancelled".into(),
            Ok(result) => {
                if let Ok(file) = last_scan_file(&app) {
                    if let Ok(json) = serde_json::to_string(&result) {
                        let _ = std::fs::write(file, json);
                    }
                }
                slot.status.has_duplicates = !result.groups.is_empty();
                slot.status.state = "completed".into();
                slot.result = Some(result);
            }
            Err(e) => {
                slot.status.state = "failed".into();
                slot.status.error = Some(e.to_string());
            }
        }
    });
    Ok(())
}

#[tauri::command]
fn cancel_scan(shared: State<'_, Shared>) {
    if let Some(flag) = &shared.0.lock().unwrap().cancel {
        flag.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
fn scan_status(shared: State<'_, Shared>) -> ScanStatus {
    let slot = shared.0.lock().unwrap();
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
fn get_results(app: AppHandle, shared: State<'_, Shared>) -> Option<ScanResult> {
    let mut slot = shared.0.lock().unwrap();
    if slot.result.is_none() {
        slot.result = load_saved(&app);
    }
    slot.result.clone()
}

#[tauri::command]
fn reveal_file(path: String) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Explorer needs exactly /select,"<path>" (paths may contain spaces).
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{path}\""))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_file(path: String) -> Result<(), String> {
    if !std::path::Path::new(&path).exists() {
        return Err("This file no longer exists at this location.".into());
    }
    std::process::Command::new("explorer.exe")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Ask where to save, then write the Excel report. Returns the saved path, or None if cancelled.
#[tauri::command]
async fn export_excel(
    app: AppHandle,
    services: State<'_, AppServices>,
    shared: State<'_, Shared>,
) -> Result<Option<String>, String> {
    let result = shared.0.lock().unwrap().result.clone().or_else(|| load_saved(&app));
    let Some(result) = result else {
        return Err("There are no scan results to export.".into());
    };
    let date = result.completed_at_utc.get(..10).unwrap_or("report").to_string();
    let Some(target) = app
        .dialog()
        .file()
        .set_title("Save Excel report")
        .set_file_name(format!("ClearVault_Duplicate_Report_{date}.xlsx"))
        .add_filter("Excel workbook", &["xlsx"])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = target.into_path().map_err(|e| e.to_string())?;
    services
        .reporting
        .export_report(&result, ReportFormat::Excel, "", &path)
        .map_err(|e| e.to_string())?;
    Ok(Some(path.to_string_lossy().into_owned()))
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
        .invoke_handler(tauri::generate_handler![
            get_license_status,
            list_drives,
            pick_folders,
            start_scan,
            cancel_scan,
            scan_status,
            get_results,
            reveal_file,
            open_file,
            export_excel,
            exit_app
        ])
        .run(tauri::generate_context!())
        .expect("error while running ClearVault CA");
}
