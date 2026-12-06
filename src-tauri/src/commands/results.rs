//! Result queries over the SQLite snapshot of the latest completed scan (`store.rs`).

use crate::error::IpcResult;
use crate::store::with_store;
use domain::{FilterOptions, GroupPage, GroupQuery, ResultSource, ResultSummary};
use tauri::AppHandle;

/// Summary cards, scan date, skipped and changed-during-scan counts; `None` when there is no
/// stored scan. Current and previous results read the same snapshot.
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
