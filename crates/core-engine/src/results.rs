//! Turns czkawka's hash groups into `domain` duplicate groups and result totals.

use czkawka_core::tools::duplicate::DuplicateEntry;
use domain::{DuplicateFile, DuplicateGroup};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Builds the stable group list from czkawka's size -> hash groups map.
///
/// Every row is re-checked with `is_excluded` (the protection set): a row inside a protected
/// location is dropped even if the engine returned it, and a group left with fewer than two
/// files is dropped (WP2.D).
///
/// Returns the groups sorted A-Z by display name (ties: first path), ids assigned in that
/// order, and the number of files placed in groups.
pub(crate) fn build_groups(
    results_map: BTreeMap<u64, Vec<Vec<DuplicateEntry>>>,
    modified_nanos: &HashMap<PathBuf, u32>,
    is_excluded: &dyn Fn(&Path) -> bool,
) -> (Vec<DuplicateGroup>, u64) {
    let mut groups = Vec::new();
    let mut files_in_groups = 0u64;

    for (file_size, hash_groups) in results_map {
        for entries in hash_groups {
            if entries.len() < 2 {
                continue;
            }
            let hash = entries.first().map(|e| e.hash.clone()).unwrap_or_default();
            let files: Vec<DuplicateFile> = entries
                .into_iter()
                .filter_map(|entry| {
                    // czkawka lowercases Windows paths; restore the real casing.
                    let path = dunce::canonicalize(&entry.path)
                        .map(|p| crate::plain_path::plain_form(&p))
                        .unwrap_or(entry.path.clone());
                    if is_excluded(&path) || is_excluded(&entry.path) {
                        return None;
                    }
                    let nanos = modified_nanos.get(&entry.path).copied();
                    let file_name = file_name_of(&path);
                    let extension = extension_of(&path);
                    Some(DuplicateFile {
                        path,
                        file_name,
                        extension,
                        size_bytes: entry.size,
                        modified_timestamp: i64::try_from(entry.modified_date).ok(),
                        modified_nanos: nanos,
                    })
                })
                .collect();
            if files.len() < 2 {
                continue;
            }
            files_in_groups += files.len() as u64;
            groups.push(DuplicateGroup::new(String::new(), file_size, files).with_hash(hash));
        }
    }

    // Stable output: groups A–Z by display name (ties: size), ids assigned in that order.
    groups.sort_by(|a, b| {
        domain::cmp_groups_by_name(a, b).then_with(|| {
            let pa = a.files.first().map(|f| &f.path);
            let pb = b.files.first().map(|f| &f.path);
            pa.cmp(&pb)
        })
    });
    for (idx, group) in groups.iter_mut().enumerate() {
        group.id = format!("grp-{:05}", idx + 1);
    }
    (groups, files_in_groups)
}

/// Number of files the engine examined.
///
/// `czkawka_core` 12.0.2 exposes no exact total: `duplicate::Info` (src/tools/duplicate/mod.rs
/// lines 71-83) only counts files that share a size or hash. The only live figure is the
/// `entries_checked` counter of the `ToolStage::CollectingFiles` progress messages, which
/// the directory traversal increments once per regular file it meets
/// (src/common/dir_traversal.rs lines 253 and 346). Those messages are sent at most every
/// 200 ms and the final value is not flushed when the traversal ends
/// (src/common/progress_stop_handler.rs lines 61-95), so the last message can lag the true
/// count by up to 200 ms of traversal, and very small scans report 0. The result is therefore
/// a lower bound; it is never less than the number of files placed in duplicate groups.
pub(crate) fn files_scanned_estimate(max_collecting_entries: u64, files_in_groups: u64) -> u64 {
    max_collecting_entries.max(files_in_groups)
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn extension_of(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_scanned_estimate_never_below_files_in_groups() {
        assert_eq!(files_scanned_estimate(0, 3), 3);
        assert_eq!(files_scanned_estimate(1200, 3), 1200);
    }

    fn entry(path: &str) -> DuplicateEntry {
        DuplicateEntry {
            path: std::path::PathBuf::from(path),
            modified_date: 1,
            size: 5,
            hash: "feed".into(),
        }
    }

    #[test]
    fn group_keeps_the_engine_hash() {
        let mut map = BTreeMap::new();
        map.insert(5, vec![vec![entry(r"Z:.txt"), entry(r"Z:.txt")]]);
        let (groups, _) = build_groups(map, &HashMap::new(), &|_| false);
        assert_eq!(groups[0].hash, "feed");
    }

    #[test]
    fn excluded_rows_and_short_groups_are_dropped() {
        let mut map = BTreeMap::new();
        map.insert(
            5,
            vec![
                vec![
                    entry(r"Z:\ok.txt"),
                    entry(r"Z:\ok.txt"),
                    entry(r"Z:\prot\c.txt"),
                ],
                vec![entry(r"Z:\ok\d.txt"), entry(r"Z:\prot\e.txt")],
            ],
        );
        let (groups, files) = build_groups(map, &HashMap::new(), &|p| p.starts_with(r"Z:\prot"));
        assert_eq!(groups.len(), 1);
        assert_eq!(files, 2);
        assert!(groups[0]
            .files
            .iter()
            .all(|f| !f.path.starts_with(r"Z:\prot")));
    }

    #[test]
    fn name_and_extension_helpers() {
        assert_eq!(file_name_of(Path::new(r"C:\a\Report.PDF")), "Report.PDF");
        assert_eq!(extension_of(Path::new(r"C:\a\Report.PDF")), "pdf");
        assert_eq!(extension_of(Path::new("noext")), "");
    }
}
