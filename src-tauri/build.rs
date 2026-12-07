fn main() {
    let attrs =
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "get_app_state",
            "app_version",
            "exit_app",
            "list_drives",
            "pick_folders",
            "start_scan",
            "cancel_scan",
            "scan_status",
            "get_result_summary",
            "get_filter_options",
            "query_groups",
            "reveal_file",
            "get_settings",
            "save_settings",
            "check_locations",
            "get_default_exclusions",
            "get_protection_state",
            "set_protection_switch",
            "export_report",
            "estimate_pdf_pages",
            "reveal_last_report",
            "get_licence_info",
            "create_activation_request",
            "export_activation_request",
            "import_activation_response",
            "open_logs_folder",
            "export_diagnostic_logs",
            "get_delete_status_for",
            "preview_delete",
            "start_delete",
            "delete_status",
            "cancel_delete",
            "open_deletion_records",
        ]));
    if let Err(e) = tauri_build::try_build(attrs) {
        panic!("tauri build failed: {e:#}");
    }
}
