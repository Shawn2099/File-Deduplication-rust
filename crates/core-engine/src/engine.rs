//! The czkawka-backed scan: `CzkawkaEngineAdapter` implements `domain::DuplicateScanner`.

use crate::drives;
use crate::params::exclusion_set;
use crate::progress::map_progress;
use crate::results::{build_groups, files_scanned_estimate};
use crossbeam_channel::unbounded;
use czkawka_core::common::config_cache_path::set_config_cache_path;
use czkawka_core::common::model::{CheckingMethod, HashType};
use czkawka_core::common::progress_data::{ProgressData, ToolStage};
use czkawka_core::common::tool_data::{CommonData, DeleteMethod};
use czkawka_core::common::traits::Search;
use czkawka_core::tools::duplicate::{DuplicateEntry, DuplicateFinder, DuplicateFinderParameters};
use domain::{
    group_totals, DomainError, DomainResult, DriveInfo, DuplicateScanner, ScanConfig, ScanOutput,
    ScanProgress, ScanResult, ScanStage,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// How many engine messages are kept for the log.
const MAX_LOGGED_MESSAGES: usize = 20;

/// Wildcard patterns czkawka skips (matched against the full, lower-cased path; a pattern
/// needs a `*`): folder-view files, Office owner files, temporary files and virtual disk
/// images. Quality, not safety: these never form duplicate groups.
const NOISE_EXCLUDED_ITEMS: [&str; 10] = [
    r"*\desktop.ini",
    r"*\thumbs.db",
    r"*\ehthumbs.db",
    r"*\.ds_store",
    r"*\~$*",
    "*.tmp",
    "*.vhd",
    "*.vhdx",
    "*.vmdk",
    "*.vdi",
];

static INIT_CACHE_PATHS: Once = Once::new();

fn ensure_czkawka_paths_initialized() {
    INIT_CACHE_PATHS.call_once(|| {
        let _ = set_config_cache_path("ClearVaultCA", "ClearVaultCA");
    });
}

/// The sub-second part of the modified time of every grouped file, read right after the
/// search (the engine itself keeps whole seconds). A file that cannot be read is left out.
fn modified_nanos_of(
    results: &std::collections::BTreeMap<u64, Vec<Vec<DuplicateEntry>>>,
) -> HashMap<PathBuf, u32> {
    use rayon::prelude::*;
    let paths: Vec<&PathBuf> = results
        .values()
        .flatten()
        .filter(|entries| entries.len() > 1)
        .flatten()
        .map(|entry| &entry.path)
        .collect();
    paths
        .into_par_iter()
        .filter_map(|path| {
            let access = platform::paths::to_access_form(path).ok()?;
            let modified = std::fs::symlink_metadata(access).ok()?.modified().ok()?;
            let nanos = modified
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .subsec_nanos();
            Some((path.clone(), nanos))
        })
        .collect()
}

pub struct CzkawkaEngineAdapter;

impl CzkawkaEngineAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for CzkawkaEngineAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl DuplicateScanner for CzkawkaEngineAdapter {
    fn list_drives(&self) -> DomainResult<Vec<DriveInfo>> {
        drives::list_drives()
    }

    fn scan(
        &self,
        config: &ScanConfig,
        cancel_flag: Arc<AtomicBool>,
        on_progress: &(dyn Fn(ScanProgress) + Send + Sync),
    ) -> DomainResult<ScanResult> {
        self.scan_detailed(config, cancel_flag, on_progress)
            .map(|o| o.result)
    }

    fn scan_detailed(
        &self,
        config: &ScanConfig,
        cancel_flag: Arc<AtomicBool>,
        on_progress: &(dyn Fn(ScanProgress) + Send + Sync),
    ) -> DomainResult<ScanOutput> {
        if config.roots.is_empty() {
            return Err(DomainError::InvalidConfig(
                "At least one drive or folder must be selected.".into(),
            ));
        }

        if cancel_flag.load(Ordering::Relaxed) {
            return Err(DomainError::Cancelled);
        }

        ensure_czkawka_paths_initialized();

        on_progress(ScanProgress {
            stage: ScanStage::Collecting,
            files_processed: 0,
        });

        // `excluded_folders` is the complete, already-resolved protection list (plan 4.1);
        // `use_built_in_protections` is informational and adds nothing here.
        let excluded = config.excluded_folders.clone();
        let protections = exclusion_set(&excluded);

        // Both caches are always off (plan section 4.3 item 1): a stale cache could group
        // different files. `config.performance` maps to the scan thread pool in Phase 1.
        let use_prehash_cache = false;
        let params = DuplicateFinderParameters::new(
            CheckingMethod::Hash,
            HashType::Blake3,
            use_prehash_cache,
            0,
            0,
            false,
        );

        let mut finder = DuplicateFinder::new(params);
        finder.set_included_paths(config.roots.clone());
        finder.set_excluded_paths(excluded.clone());
        finder.set_excluded_items(
            NOISE_EXCLUDED_ITEMS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
        );
        finder.set_minimal_file_size(1);
        finder.set_use_cache(false);
        // One file with two names (hard link) is not a duplicate (plan section 4.3 item 3).
        finder.set_hide_hard_links(true);
        // Hard read-only guarantee: never allow czkawka_core to delete/move/link anything.
        finder.set_delete_method(DeleteMethod::None);

        let (tx, rx) = unbounded::<ProgressData>();
        let stop_clone = Arc::clone(&cancel_flag);

        let (results_map, files_seen_while_collecting, skipped) = std::thread::scope(|s| {
            // Forwards progress and returns the highest file count seen while collecting.
            let progress_handle = s.spawn(move || {
                let mut max_collected = 0u64;
                while let Ok(pd) = rx.recv() {
                    if matches!(pd.stage, ToolStage::CollectingFiles(_)) {
                        max_collected = max_collected.max(pd.entries_checked as u64);
                    }
                    on_progress(map_progress(&pd));
                }
                max_collected
            });

            finder.search(&stop_clone, Some(&tx));
            drop(tx);
            let files_seen = progress_handle.join().unwrap_or(0);

            if finder.get_stopped_search() || cancel_flag.load(Ordering::Relaxed) {
                return Err(DomainError::Cancelled);
            }

            // czkawka reports a stop through the flag (checked above); a critical message
            // means it could not run at all, so there is nothing to trust in the results.
            let messages = finder.get_text_messages();
            if let Some(critical) = &messages.critical {
                return Err(DomainError::ScanFailed(format!(
                    "engine critical: {critical}"
                )));
            }
            let skipped: Vec<String> = messages
                .warnings
                .iter()
                .chain(messages.errors.iter())
                .cloned()
                .collect();
            Ok((
                finder.get_files_sorted_by_hash().clone(),
                files_seen,
                skipped,
            ))
        })?;

        // Taken before anything else happens after the search, so `post_check` can notice a
        // change within the same second (czkawka only reports whole seconds).
        let nanos = modified_nanos_of(&results_map);

        on_progress(ScanProgress {
            stage: ScanStage::Finalising,
            files_processed: 0,
        });

        let (groups, files_in_groups) = build_groups(results_map, &nanos, &|p| {
            !excluded.is_empty() && protections.is_excluded(p)
        });

        let totals = group_totals(&groups);
        let now = OffsetDateTime::now_utc();
        let completed_at_utc = now
            .format(&Rfc3339)
            .unwrap_or_else(|_| "1970-01-01T00:00:00Z".into());

        let result = ScanResult {
            scan_id: format!("scan-{}", now.unix_timestamp()),
            completed_at_utc,
            scanned_roots: config
                .roots
                .iter()
                .map(|r| dunce::simplified(r).to_path_buf())
                .collect(),
            total_files_scanned: files_scanned_estimate(
                files_seen_while_collecting,
                files_in_groups,
            ),
            total_groups: totals.total_groups,
            extra_copies: totals.extra_copies,
            extra_copies_bytes: totals.extra_copies_bytes,
            trial_limited: false,
            groups,
        };
        Ok(ScanOutput {
            result,
            skipped_count: skipped.len() as u64,
            skipped_messages: skipped.into_iter().take(MAX_LOGGED_MESSAGES).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::ScanPerformance;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn test_dir(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("clearvault_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn scan_dir(root: &Path) -> ScanResult {
        let engine = CzkawkaEngineAdapter::new();
        let cfg = ScanConfig {
            roots: vec![root.to_path_buf()],
            excluded_folders: vec![],
            use_built_in_protections: false,
            performance: ScanPerformance::Balanced,
        };
        engine
            .scan(&cfg, Arc::new(AtomicBool::new(false)), &|_| {})
            .expect("scan should succeed")
    }

    #[test]
    fn empty_roots_returns_invalid_config() {
        let engine = CzkawkaEngineAdapter::new();
        let cfg = ScanConfig {
            roots: vec![],
            excluded_folders: vec![],
            use_built_in_protections: true,
            performance: ScanPerformance::Balanced,
        };
        let res = engine.scan(&cfg, Arc::new(AtomicBool::new(false)), &|_| {});
        assert!(matches!(res, Err(DomainError::InvalidConfig(_))));
    }

    #[test]
    fn finds_exact_duplicates_and_ignores_unique_files() {
        let root = test_dir("scan_pair");
        fs::create_dir_all(root.join("sub")).unwrap();

        let dup_bytes = b"ClearVault CA exact duplicate payload 1234567890";
        fs::write(root.join("invoice_a.pdf"), dup_bytes).unwrap();
        fs::write(root.join("sub").join("invoice_b.pdf"), dup_bytes).unwrap();
        fs::write(root.join("unique.txt"), b"totally different content").unwrap();

        let result = scan_dir(&root);

        assert_eq!(result.total_groups, 1);
        assert_eq!(result.extra_copies, 1);
        assert_eq!(result.extra_copies_bytes, dup_bytes.len() as u64);
        assert!(!result.trial_limited);
        let group = &result.groups[0];
        assert_eq!(group.file_name, "invoice_a.pdf");
        assert_eq!(group.extra_copies_bytes, dup_bytes.len() as u64);
        assert!(result.total_files_scanned >= 2);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn noise_files_and_disk_images_never_form_groups() {
        let root = test_dir("scan_noise");
        let payload = b"same bytes in every file here";
        for name in [
            "a.txt",
            "b.txt",
            "desktop.ini",
            "Thumbs.db",
            ".DS_Store",
            "~$report.docx",
            "x.tmp",
            "disk.vhdx",
            "disk.vmdk",
            "disk.vdi",
            "disk.vhd",
        ] {
            fs::write(root.join(name), payload).unwrap();
        }
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub").join("desktop.ini"), payload).unwrap();
        let result = scan_dir(&root);
        assert_eq!(result.total_groups, 1);
        let names: Vec<_> = result.groups[0]
            .files
            .iter()
            .map(|f| f.file_name.clone())
            .collect();
        assert_eq!(names, vec!["a.txt", "b.txt"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn three_identical_files_give_two_extra_copies() {
        let root = test_dir("scan_triple");
        fs::create_dir_all(root.join("b")).unwrap();
        fs::create_dir_all(root.join("a")).unwrap();

        let payload = vec![0xA5u8; 4096];
        fs::write(root.join("b").join("Zeta.dat"), &payload).unwrap();
        fs::write(root.join("a").join("report.dat"), &payload).unwrap();
        fs::write(root.join("alpha.dat"), &payload).unwrap();
        fs::write(root.join("other.dat"), b"different").unwrap();

        let result = scan_dir(&root);

        assert_eq!(result.total_groups, 1);
        assert_eq!(result.extra_copies, 2);
        assert_eq!(result.extra_copies_bytes, 2 * payload.len() as u64);
        let group = &result.groups[0];
        assert_eq!(group.files.len(), 3);
        assert_eq!(group.file_size_bytes, payload.len() as u64);
        assert_eq!(group.extra_copies_bytes, 2 * payload.len() as u64);
        // Display name: first file name A–Z, case-insensitive.
        assert_eq!(group.file_name, "alpha.dat");
        // Files sorted by full path A–Z (case-insensitive).
        let lower: Vec<String> = group
            .files
            .iter()
            .map(|f| f.path.to_string_lossy().to_lowercase())
            .collect();
        let mut sorted = lower.clone();
        sorted.sort();
        assert_eq!(lower, sorted);
        assert!(result.total_files_scanned >= 3);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cancellation_flag_stops_scan() {
        let engine = CzkawkaEngineAdapter::new();
        let cfg = ScanConfig {
            roots: vec![std::env::temp_dir()],
            excluded_folders: vec![],
            use_built_in_protections: false,
            performance: ScanPerformance::Balanced,
        };
        let cancel = Arc::new(AtomicBool::new(true));
        let res = engine.scan(&cfg, cancel, &|_| {});
        assert!(matches!(res, Err(DomainError::Cancelled)));
    }
}
