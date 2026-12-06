//! ClearVault CA desktop shell: the Tauri builder, plugins, setup and the one command list.
//! Commands live in `commands/`, shared state in `state.rs`, IPC errors in `error.rs`.
//! The UI is the Stitch HTML in ui/app/; pages call commands with `window.__TAURI__.core.invoke`.

pub mod commands;
pub mod error;
pub mod state;
pub mod store;

pub use state::AppServices;

use state::{load_settings, Shared};

pub fn run_with_services(services: AppServices) {
    tauri::Builder::default()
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
        .setup(|app| {
            // Thread pool size is fixed for the process; a changed setting applies on next start.
            core_engine::apply_performance(load_settings(app.handle()).performance);
            state::detect_interrupted_previous(app.handle());
            store::init(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::get_app_state,
            commands::app::app_version,
            commands::app::exit_app,
            commands::scan::list_drives,
            commands::scan::pick_folders,
            commands::scan::start_scan,
            commands::scan::cancel_scan,
            commands::scan::scan_status,
            commands::results::get_result_summary,
            commands::results::get_filter_options,
            commands::results::query_groups,
            commands::files::reveal_file,
            commands::files::open_file,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::check_locations,
            commands::settings::get_default_exclusions,
            commands::settings::get_protection_state,
            commands::settings::set_protection_off,
            commands::settings::set_protection_on,
            commands::report::export_excel,
            commands::report::export_pdf,
            commands::report::export_report,
            commands::licence::get_license_status,
            commands::licence::get_licence_info,
            commands::licence::create_activation_request,
            commands::licence::export_activation_request,
            commands::licence::import_activation_response,
            commands::diagnostics::open_logs_folder,
            commands::diagnostics::export_diagnostic_logs,
        ])
        .build(tauri::generate_context!())
        .expect("error while building ClearVault CA")
        .run(|app, event| {
            // Every path that ends the process (window close, exit_app, OS shutdown) passes
            // here; a scan still running must not leave its marker behind.
            if let tauri::RunEvent::Exit = event {
                state::shutdown_scan(app, state::SHUTDOWN_GRACE);
            }
        });
}
