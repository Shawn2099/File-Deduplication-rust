//! Modular deduplication engine adapter implementing `domain::DuplicateScanner`.
//!
//! Wraps `czkawka_core::tools::duplicate::DuplicateFinder` (BLAKE3 hashing, size precheck,
//! crossbeam progress channel, and atomic cancellation) while keeping `czkawka_core` types
//! completely isolated behind `domain` contracts.

use crossbeam_channel::unbounded;
use czkawka_core::common::config_cache_path::set_config_cache_path;
use czkawka_core::common::model::{CheckingMethod, HashType};
use czkawka_core::common::progress_data::{DuplicateStage, ProgressData, ToolStage};
use czkawka_core::common::tool_data::{CommonData, DeleteMethod};
use czkawka_core::common::traits::Search;
use czkawka_core::tools::duplicate::{DuplicateFinder, DuplicateFinderParameters};
use domain::{
    DomainError, DomainResult, DriveInfo, DuplicateFile, DuplicateGroup, DuplicateScanner,
    ScanConfig, ScanPerformance, ScanProgress, ScanResult, ScanStage,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};

static INIT_CACHE_PATHS: Once = Once::new();

fn ensure_czkawka_paths_initialized() {
    INIT_CACHE_PATHS.call_once(|| {
        let _ = set_config_cache_path("ClearVaultCA", "ClearVaultCA");
    });
}
use sysinfo::{DiskKind, Disks};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// Default Windows protected/system exclusions applied when `use_built_in_protections` is true.
pub fn built_in_windows_exclusions() -> Vec<PathBuf> {
    vec![
        PathBuf::from(r"C:\Windows"),
        PathBuf::from(r"C:\Program Files"),
        PathBuf::from(r"C:\Program Files (x86)"),
        PathBuf::from(r"C:\ProgramData"),
        PathBuf::from(r"C:\$Recycle.Bin"),
        PathBuf::from(r"C:\System Volume Information"),
    ]
}

/// Returns standard user-data folders on `C:` when scanning the system drive safely.
pub fn default_c_user_folders() -> Vec<PathBuf> {
    let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return Vec::new();
    };
    ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music"]
        .into_iter()
        .map(|sub| profile.join(sub))
        .filter(|p| p.exists())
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
        let disks = Disks::new_with_refreshed_list();
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();

        for disk in disks.list() {
            let mount = disk.mount_point().to_path_buf();
            if !seen.insert(mount.clone()) {
                continue;
            }
            let mount_str = mount.to_string_lossy();
            let is_system_drive = mount_str.eq_ignore_ascii_case(r"C:\")
                || mount_str.eq_ignore_ascii_case("C:");
            let label = disk.name().to_string_lossy().trim().to_string();
            let is_removable = disk.is_removable()
                || matches!(disk.kind(), DiskKind::Unknown(_)) && disk.is_removable();

            out.push(DriveInfo {
                path: mount,
                label,
                is_system_drive,
                is_removable,
                total_bytes: disk.total_space(),
                available_bytes: disk.available_space(),
            });
        }

        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    fn scan(
        &self,
        config: &ScanConfig,
        cancel_flag: Arc<AtomicBool>,
        on_progress: &(dyn Fn(ScanProgress) + Send + Sync),
    ) -> DomainResult<ScanResult> {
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
            stage: ScanStage::Preparing,
            files_discovered: 0,
            files_processed: 0,
            current_path: None,
        });

        let mut excluded = config.excluded_folders.clone();
        if config.use_built_in_protections {
            excluded.extend(built_in_windows_exclusions());
        }

        // Performance tuning via minimal cache size / prehash cache.
        let use_prehash_cache = !matches!(config.performance, ScanPerformance::LowImpact);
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
        finder.set_excluded_paths(excluded);
        finder.set_minimal_file_size(1);
        finder.set_use_cache(false);
        // Hard read-only guarantee: never allow czkawka_core to delete/move/link anything.
        finder.set_delete_method(DeleteMethod::None);

        let (tx, rx) = unbounded::<ProgressData>();
        let stop_clone = Arc::clone(&cancel_flag);

        let results_map = std::thread::scope(|s| {
            let progress_handle = s.spawn(move || {
                while let Ok(pd) = rx.recv() {
                    on_progress(map_progress(&pd));
                }
            });

            finder.search(&stop_clone, Some(&tx));
            drop(tx);
            let _ = progress_handle.join();

            if finder.get_stopped_search() || cancel_flag.load(Ordering::Relaxed) {
                return Err(DomainError::Cancelled);
            }

            Ok(finder.get_files_sorted_by_hash().clone())
        })?;

        ensure_czkawka_paths_initialized();

        on_progress(ScanProgress {
            stage: ScanStage::Finalizing,
            files_discovered: 0,
            files_processed: 0,
            current_path: None,
        });

        let mut groups = Vec::new();
        let mut total_duplicate_files = 0usize;
        let mut total_recoverable_bytes = 0u64;
        let mut group_idx = 0usize;

        for (file_size, hash_groups) in results_map {
            for entries in hash_groups {
                if entries.len() < 2 {
                    continue;
                }
                group_idx += 1;
                let files: Vec<DuplicateFile> = entries
                    .into_iter()
                    .map(|entry| {
                        let file_name = file_name_of(&entry.path);
                        let extension = extension_of(&entry.path);
                        DuplicateFile {
                            path: entry.path,
                            file_name,
                            extension,
                            size_bytes: entry.size,
                            modified_timestamp: Some(entry.modified_date as i64),
                        }
                    })
                    .collect();

                let count = files.len();
                let recoverable = file_size.saturating_mul((count as u64).saturating_sub(1));
                let primary_name = files
                    .first()
                    .map(|f| f.file_name.clone())
                    .unwrap_or_else(|| "Unknown".into());

                total_duplicate_files += count;
                total_recoverable_bytes = total_recoverable_bytes.saturating_add(recoverable);

                groups.push(DuplicateGroup {
                    id: format!("grp-{group_idx:05}"),
                    file_name: primary_name,
                    file_size_bytes: file_size,
                    recoverable_bytes: recoverable,
                    files,
                });
            }
        }

        let completed_at_utc = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_else(|_| "1970-01-01T00:00:00Z".into());

        Ok(ScanResult {
            scan_id: format!("scan-{}", OffsetDateTime::now_utc().unix_timestamp()),
            completed_at_utc,
            scanned_roots: config.roots.clone(),
            total_files_scanned: total_duplicate_files as u64,
            total_groups: groups.len(),
            total_duplicate_files,
            total_recoverable_bytes,
            is_trial_truncated: false,
            groups,
        })
    }
}

fn map_progress(pd: &ProgressData) -> ScanProgress {
    let stage = match pd.stage {
        ToolStage::CollectingFolders | ToolStage::CollectingFiles(_) => ScanStage::CollectingFiles,
        ToolStage::Duplicate(DuplicateStage::HidingHardLinks) => ScanStage::GroupingBySize,
        ToolStage::Duplicate(
            DuplicateStage::LoadingPreHashCache(_)
            | DuplicateStage::PreHashing
            | DuplicateStage::SavingPreHashCache,
        ) => ScanStage::HashingPrecheck,
        ToolStage::Duplicate(
            DuplicateStage::LoadingHashCache(_)
            | DuplicateStage::FullHashing
            | DuplicateStage::SavingHashCache,
        ) => ScanStage::HashingFullContent,
        _ => ScanStage::Preparing,
    };

    ScanProgress {
        stage,
        files_discovered: pd.entries_to_check as u64,
        files_processed: pd.entries_checked as u64,
        current_path: None,
    }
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
    use std::fs;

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
    fn list_drives_returns_at_least_one_drive() {
        let engine = CzkawkaEngineAdapter::new();
        let drives = engine.list_drives().expect("list_drives should succeed");
        assert!(!drives.is_empty());
    }

    #[test]
    fn finds_exact_duplicates_and_ignores_unique_files() {
        let root = std::env::temp_dir().join(format!("clearvault_scan_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sub")).unwrap();

        let dup_bytes = b"ClearVault CA exact duplicate payload 1234567890";
        fs::write(root.join("invoice_a.pdf"), dup_bytes).unwrap();
        fs::write(root.join("sub").join("invoice_b.pdf"), dup_bytes).unwrap();
        fs::write(root.join("unique.txt"), b"totally different content").unwrap();

        let engine = CzkawkaEngineAdapter::new();
        let cfg = ScanConfig {
            roots: vec![root.clone()],
            excluded_folders: vec![],
            use_built_in_protections: false,
            performance: ScanPerformance::Balanced,
        };

        let result = engine
            .scan(&cfg, Arc::new(AtomicBool::new(false)), &|_| {})
            .expect("scan should succeed");

        assert_eq!(result.total_groups, 1);
        assert_eq!(result.total_duplicate_files, 2);
        assert_eq!(result.total_recoverable_bytes, dup_bytes.len() as u64);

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
