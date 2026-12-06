//! Result queries: the latest completed scan (current session or the saved snapshot).
//! WP1.A replaces the JSON snapshot with SQLite and implements the paged queries.

use crate::error::{IpcError, IpcResult};
use crate::state::{load_saved, Shared};
use domain::{FilterOptions, GroupPage, GroupQuery, ResultSource, ResultSummary, ScanResult};
use tauri::{AppHandle, Manager};

/// The latest completed scan: from this session, or the one saved on disk.
/// Removed in Phase 1 once the UI uses `query_groups` (WP1.E).
#[tauri::command]
pub async fn get_results(app: AppHandle) -> Option<ScanResult> {
    let shared = app.state::<Shared>();
    let mut slot = shared.lock();
    if slot.result.is_none() {
        slot.result = load_saved(&app);
    }
    slot.result.clone()
}

/// Summary cards, scan date, skipped count; `None` when there is no such scan. WP1.A.
#[tauri::command]
pub fn get_result_summary(source: ResultSource) -> IpcResult<Option<ResultSummary>> {
    let _ = source;
    Err(IpcError::not_implemented())
}

/// File types and drives that can be used as filters. WP1.A.
#[tauri::command]
pub fn get_filter_options(source: ResultSource) -> IpcResult<FilterOptions> {
    let _ = source;
    Err(IpcError::not_implemented())
}

/// One page of duplicate groups with search, filters and sort applied. WP1.A.
#[tauri::command]
pub fn query_groups(query: GroupQuery) -> IpcResult<GroupPage> {
    let _ = query;
    Err(IpcError::not_implemented())
}
