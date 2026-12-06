//! Result queries: the latest completed scan (current session or the saved snapshot).
//! The paged queries read the SQLite snapshot (`store.rs`); `get_results` is the prototype's
//! JSON path and goes away once the UI uses `query_groups`.

use crate::error::{IpcError, IpcResult};
use crate::state::{load_saved, Shared};
use crate::store::StoreHandle;
use domain::{FilterOptions, GroupPage, GroupQuery, ResultSource, ResultSummary, ScanResult};
use storage::Store;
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

/// Runs `work` against the store on the blocking pool (SQLite calls never run on the async
/// executor). Storage errors are logged and reported as a friendly internal error.
async fn with_store<T, F>(app: AppHandle, work: F) -> IpcResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Store) -> Result<T, storage::StorageError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let handle = app.state::<StoreHandle>();
        let store = handle.lock();
        work(&store).map_err(|e| {
            eprintln!("snapshot query failed: {e}");
            IpcError::from_code(crate::error::ErrorCode::Internal)
        })
    })
    .await
    .map_err(|_| IpcError::from_code(crate::error::ErrorCode::Internal))?
}

/// Summary cards, scan date, skipped count; `None` when there is no stored scan. Current and
/// previous results read the same snapshot.
#[tauri::command]
pub async fn get_result_summary(
    app: AppHandle,
    source: ResultSource,
) -> IpcResult<Option<ResultSummary>> {
    let _ = source;
    with_store(app, |s| s.summary()).await
}

/// File types and drives that can be used as filters.
#[tauri::command]
pub async fn get_filter_options(app: AppHandle, source: ResultSource) -> IpcResult<FilterOptions> {
    let _ = source;
    with_store(app, |s| s.filter_options()).await
}

/// One page of duplicate groups with search, filters and sort applied (page size capped at
/// 500 by the store).
#[tauri::command]
pub async fn query_groups(app: AppHandle, query: GroupQuery) -> IpcResult<GroupPage> {
    with_store(app, move |s| s.query_groups(&query)).await
}
