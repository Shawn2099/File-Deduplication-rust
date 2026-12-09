//! SoleCopy desktop shell: the Tauri builder, plugins, setup and the one command list.
//! Commands live in `commands/`, shared state in `state.rs`, IPC errors in `error.rs`.
//! The UI is the Stitch HTML in ui/app/; pages call commands with `window.__TAURI__.core.invoke`.

pub mod commands;
pub mod deletion_log;
pub mod error;
pub mod events;
pub mod logging;
pub mod panic;
pub mod reports;
pub mod state;
pub mod store;

pub use state::AppServices;

use state::{load_settings, Shared};

/// Old servers often have 1024x768 screens: if the window does not fit the usable screen
/// area, open it maximised instead of spilling off the edge.
fn fit_small_screen(app: &tauri::AppHandle) {
    let Some(w) = tauri::Manager::get_webview_window(app, "main") else {
        return;
    };
    if let (Ok(Some(m)), Ok(size)) = (w.current_monitor(), w.outer_size()) {
        let area = m.work_area().size;
        if size.width > area.width || size.height > area.height {
            let _ = w.maximize();
        }
    }
}

pub fn run_with_services(services: AppServices) {
    let app = tauri::Builder::default()
        // Must be the first plugin: a second launch focuses the existing window and exits.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = tauri::Manager::get_webview_window(app, "main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(services)
        .manage(Shared::default())
        .manage(state::DeleteSlot::default())
        .manage(state::ProtectionCache::default())
        .manage(reports::ReportLock::default())
        .setup(|app| {
            let settings = load_settings(app.handle());
            logging::init(settings.diagnostic_logging_enabled);
            let services = tauri::Manager::state::<AppServices>(app.handle());
            events::app_start(&settings, &services.licensing.info());
            state::log_startup_warnings();
            // Scan pool size is fixed for the process; a changed setting applies on next start.
            core_engine::scan_pool::init(settings.performance);
            state::detect_interrupted_previous(app.handle());
            store::init(app.handle())?;
            fit_small_screen(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::get_app_state,
            commands::app::app_version,
            commands::app::exit_app,
            commands::app::active_scan_performance,
            commands::app::restart_app,
            commands::scan::list_drives,
            commands::scan::pick_folders,
            commands::scan::start_scan,
            commands::scan::cancel_scan,
            commands::scan::scan_status,
            commands::results::get_result_summary,
            commands::results::get_filter_options,
            commands::results::query_groups,
            commands::files::reveal_file,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::check_locations,
            commands::settings::get_default_exclusions,
            commands::settings::get_protection_state,
            commands::settings::set_protection_switch,
            commands::settings::check_report_folder,
            commands::report::create_summary_report,
            commands::report::get_report_state,
            commands::report::open_reports_folder,
            commands::report::retry_scan_report,
            commands::report::save_scan_report_to,
            commands::licence::get_licence_info,
            commands::licence::create_activation_request,
            commands::licence::export_activation_request,
            commands::licence::create_activation_request_code,
            commands::licence::import_activation_response,
            commands::diagnostics::open_logs_folder,
            commands::diagnostics::export_diagnostic_logs,
            commands::delete::get_delete_status_for,
            commands::delete::preview_delete,
            commands::delete::start_delete,
            commands::delete::delete_status,
            commands::delete::cancel_delete,
            commands::report::sync_deletion_log,
        ])
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(_) => {
            platform::fatal::show(
                "SoleCopy",
                "SoleCopy could not start. Please restart your computer and try again. If the problem continues, reinstall the app or contact support.",
            );
            std::process::exit(1);
        }
    };
    app.run(|app, event| {
        // Every path that ends the process (window close, exit_app, OS shutdown) passes
        // here; a scan still running must not leave its marker behind.
        if let tauri::RunEvent::Exit = event {
            state::shutdown_scan(app, state::SHUTDOWN_GRACE);
            state::shutdown_delete(app, state::SHUTDOWN_GRACE);
            // Best effort: bring Deletion log.csv up to date. Never waits for a writer (a
            // long workbook write must not hang the exit) and ignores every error.
            // Skipped while a delete run still holds the file after the grace period.
            let delete_running = tauri::Manager::state::<state::Shared>(app)
                .lock()
                .delete_running;
            let lock = tauri::Manager::state::<reports::ReportLock>(app);
            let guard = if delete_running {
                None
            } else {
                lock.try_lock()
            };
            if let Some(guard) = guard {
                let _ =
                    reports::with_app_ctx(app, |ctx| deletion_log::sync_deletion_log(ctx, &guard));
            }
        }
    });
}
