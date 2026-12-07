//! Result queries over the SQLite snapshot of the latest completed scan (`store.rs`).

use crate::error::{ErrorCode, IpcError, IpcResult};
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
    check_search_length(&query.search)?;
    with_store(app, move |s| s.query_groups(&query)).await
}

/// Longest search text accepted from the UI, in characters.
const MAX_SEARCH_CHARS: usize = 1000;

/// Refuses an oversized search text before it reaches the store.
fn check_search_length(search: &str) -> IpcResult<()> {
    if search.chars().count() > MAX_SEARCH_CHARS {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "The search text is too long.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_text_is_capped_at_1000_characters() {
        assert!(check_search_length(&"a".repeat(1000)).is_ok());
        let err = check_search_length(&"a".repeat(1001)).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
    }
}
