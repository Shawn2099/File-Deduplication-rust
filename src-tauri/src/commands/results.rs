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
pub async fn query_groups(app: AppHandle, mut query: GroupQuery) -> IpcResult<GroupPage> {
    check_search_length(&query.search)?;
    query.search = mapped_to_share(&query.search, &platform::paths::mapped_drive_target);
    with_store(app, move |s| s.query_groups(&query)).await
}

/// A pasted path on a mapped network drive (`Z:\Archive`) in the `\\server\share` form that
/// scans store (a mapped drive is scanned through its share). Any other text, a drive that is
/// not a connected network mapping, or a failed lookup leaves the text unchanged.
fn mapped_to_share(search: &str, target: &dyn Fn(char) -> Option<String>) -> String {
    let mut t = search.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t = t[1..t.len() - 1].trim();
    }
    let mut chars = t.chars();
    let (Some(letter), Some(':')) = (chars.next(), chars.next()) else {
        return search.to_string();
    };
    let rest = chars.as_str();
    if !letter.is_ascii_alphabetic() || !(rest.is_empty() || rest.starts_with(['\\', '/'])) {
        return search.to_string();
    }
    match target(letter) {
        Some(share) => format!("{}{rest}", share.trim_end_matches('\\')),
        None => search.to_string(),
    }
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
    fn mapped_drive_search_uses_the_share() {
        let z = |c: char| (c == 'Z').then(|| r"\\10.10.153.208\SoleCopyTest".to_string());
        let m = |s: &str| mapped_to_share(s, &z);
        assert_eq!(
            m(r"Z:\Archive\Backup"),
            r"\\10.10.153.208\SoleCopyTest\Archive\Backup"
        );
        assert_eq!(m(r"Z:\"), r"\\10.10.153.208\SoleCopyTest\");
        assert_eq!(m("Z:"), r"\\10.10.153.208\SoleCopyTest");
        assert_eq!(
            m(r#" "Z:/Archive" "#),
            r"\\10.10.153.208\SoleCopyTest/Archive"
        );
        // Not a mapped share, not a drive path, or drive-relative: unchanged.
        for s in [
            r"C:\Data",
            "Zebra",
            r"Archive\Backup",
            "Z:x",
            r"\\srv\share",
            "",
            "\u{e9}:",
        ] {
            assert_eq!(m(s), s);
        }
        let none = |_: char| None;
        assert_eq!(mapped_to_share(r"Z:\A", &none), r"Z:\A");
    }

    #[test]
    fn search_text_is_capped_at_1000_characters() {
        assert!(check_search_length(&"a".repeat(1000)).is_ok());
        let err = check_search_length(&"a".repeat(1001)).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
    }
}
