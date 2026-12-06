//! Modular deduplication engine adapter implementing `domain::DuplicateScanner`.
//!
//! Wraps `czkawka_core::tools::duplicate::DuplicateFinder` (BLAKE3 hashing, size precheck,
//! crossbeam progress channel, and atomic cancellation) while keeping `czkawka_core` types
//! completely isolated behind `domain` contracts.

use crossbeam_channel::unbounded;
use czkawka_core::common::config_cache_path::set_config_cache_path;
use czkawka_core::common::model::{CheckingMethod, HashType};
use czkawka_core::common::progress_data::{ProgressData, ToolStage};
use czkawka_core::common::tool_data::{CommonData, DeleteMethod};
use czkawka_core::common::traits::Search;
use czkawka_core::tools::duplicate::{DuplicateFinder, DuplicateFinderParameters};
use domain::{
    group_totals, ScanPerformance, DomainError, DomainResult, DriveInfo, DriveKind, DuplicateFile, DuplicateGroup,
    DuplicateScanner, ScanConfig, ScanProgress, ScanResult, ScanStage,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use sysinfo::Disks;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

static INIT_CACHE_PATHS: Once = Once::new();

fn ensure_czkawka_paths_initialized() {
    INIT_CACHE_PATHS.call_once(|| {
        let _ = set_config_cache_path("ClearVaultCA", "ClearVaultCA");
    });
}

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
    [
        "Desktop",
        "Documents",
        "Downloads",
        "Pictures",
        "Videos",
        "Music",
    ]
    .into_iter()
    .map(|sub| profile.join(sub))
    .filter(|p| p.exists())
    .collect()
}

/// Scan thread count for a performance setting. `cores` is the machine's logical core count.
/// Low = a quarter, Balanced = half, High = all; never fewer than one.
pub fn thread_count_for(performance: ScanPerformance, cores: usize) -> usize {
    let cores = cores.max(1);
    match performance {
        ScanPerformance::Low => (cores / 4).max(1),
        ScanPerformance::Balanced => (cores / 2).max(1),
        ScanPerformance::High => cores,
    }
}

static INIT_THREADS: Once = Once::new();

/// Sizes the global scan thread pool once per process. czkawka's `set_number_of_threads`
/// builds rayon's global pool and panics if it runs twice, so later calls are ignored: a
/// changed setting takes effect at the next app start.
pub fn apply_performance(performance: ScanPerformance) {
    INIT_THREADS.call_once(|| {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let n = thread_count_for(performance, cores);
        let _ = std::panic::catch_unwind(|| {
            czkawka_core::common::threads::set_number_of_threads(n);
        });
    });
}

#[cfg(windows)]
fn is_network_drive(root: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    const DRIVE_REMOTE: u32 = 4;
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 string that outlives the call.
    unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr()) == DRIVE_REMOTE }
}

#[cfg(not(windows))]
fn is_network_drive(_root: &Path) -> bool {
    false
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
    /// Rough drive listing via `sysinfo` (Phase 0). Phase 1 replaces this with
    /// `GetLogicalDrives`/`GetDriveTypeW`/bus-type detection (plan section 4.4), which also
    /// detects network drives and unavailable media.
    fn list_drives(&self) -> DomainResult<Vec<DriveInfo>> {
        let disks = Disks::new_with_refreshed_list()
            .map_err(|e| DomainError::ScanFailed(format!("Cannot list drives: {e}")))?;
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();

        for disk in disks.iter() {
            let root = disk.mount_point().to_path_buf();
            if !seen.insert(root.clone()) {
                continue;
            }
            let kind = if is_network_drive(&root) {
                DriveKind::Network
            } else if disk.is_removable() {
                DriveKind::Removable
            } else {
                DriveKind::Internal
            };

            out.push(DriveInfo {
                id: drive_id(&root),
                label: disk.name().to_string_lossy().trim().to_string(),
                kind,
                available: true,
                preselected: kind == DriveKind::Internal,
                total_bytes: disk.total_space(),
                free_bytes: disk.available_space(),
                root,
            });
        }

        out.sort_by(|a, b| a.root.cmp(&b.root));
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
            stage: ScanStage::Collecting,
            files_processed: 0,
        });

        let mut excluded = config.excluded_folders.clone();
        if config.use_built_in_protections {
            excluded.extend(built_in_windows_exclusions());
        }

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
        finder.set_excluded_paths(excluded);
        finder.set_minimal_file_size(1);
        finder.set_use_cache(false);
        // One file with two names (hard link) is not a duplicate (plan section 4.3 item 3).
        finder.set_hide_hard_links(true);
        // Hard read-only guarantee: never allow czkawka_core to delete/move/link anything.
        finder.set_delete_method(DeleteMethod::None);

        let (tx, rx) = unbounded::<ProgressData>();
        let stop_clone = Arc::clone(&cancel_flag);

        let (results_map, files_seen_while_collecting) = std::thread::scope(|s| {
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

            Ok((finder.get_files_sorted_by_hash().clone(), files_seen))
        })?;

        on_progress(ScanProgress {
            stage: ScanStage::Finalising,
            files_processed: 0,
        });

        let mut groups = Vec::new();
        let mut files_in_groups = 0u64;

        for (file_size, hash_groups) in results_map {
            for entries in hash_groups {
                if entries.len() < 2 {
                    continue;
                }
                files_in_groups += entries.len() as u64;
                let files: Vec<DuplicateFile> = entries
                    .into_iter()
                    .map(|entry| {
                        // czkawka lowercases Windows paths; restore the real casing.
                        let path = dunce::canonicalize(&entry.path).unwrap_or(entry.path);
                        let file_name = file_name_of(&path);
                        let extension = extension_of(&path);
                        DuplicateFile {
                            path,
                            file_name,
                            extension,
                            size_bytes: entry.size,
                            modified_timestamp: i64::try_from(entry.modified_date).ok(),
                        }
                    })
                    .collect();
                groups.push(DuplicateGroup::new(String::new(), file_size, files));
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

        let totals = group_totals(&groups);
        let now = OffsetDateTime::now_utc();
        let completed_at_utc = now
            .format(&Rfc3339)
            .unwrap_or_else(|_| "1970-01-01T00:00:00Z".into());

        Ok(ScanResult {
            scan_id: format!("scan-{}", now.unix_timestamp()),
            completed_at_utc,
            scanned_roots: config.roots.clone(),
            total_files_scanned: files_scanned_estimate(
                files_seen_while_collecting,
                files_in_groups,
            ),
            total_groups: totals.total_groups,
            extra_copies: totals.extra_copies,
            extra_copies_bytes: totals.extra_copies_bytes,
            trial_limited: false,
            groups,
        })
    }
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
fn files_scanned_estimate(max_collecting_entries: u64, files_in_groups: u64) -> u64 {
    max_collecting_entries.max(files_in_groups)
}

fn map_progress(pd: &ProgressData) -> ScanProgress {
    let stage = match pd.stage {
        ToolStage::CollectingFolders | ToolStage::CollectingFiles(_) => ScanStage::Collecting,
        _ => ScanStage::Comparing,
    };

    ScanProgress {
        stage,
        files_processed: pd.entries_checked as u64,
    }
}

/// Drive id from a mount point, e.g. `C:\` -> `C`.
fn drive_id(root: &Path) -> String {
    let s = root.to_string_lossy();
    let trimmed = s.trim_end_matches(['\\', '/']);
    trimmed.strip_suffix(':').unwrap_or(trimmed).to_string()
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
    fn list_drives_returns_at_least_one_drive() {
        let engine = CzkawkaEngineAdapter::new();
        let drives = engine.list_drives().expect("list_drives should succeed");
        assert!(!drives.is_empty());
        for d in &drives {
            assert!(!d.id.is_empty());
            assert_eq!(d.preselected, d.kind == DriveKind::Internal);
        }
    }

    #[test]
    fn performance_maps_to_thread_counts() {
        assert_eq!(thread_count_for(ScanPerformance::Low, 16), 4);
        assert_eq!(thread_count_for(ScanPerformance::Balanced, 16), 8);
        assert_eq!(thread_count_for(ScanPerformance::High, 16), 16);
        assert_eq!(thread_count_for(ScanPerformance::Low, 2), 1);
        assert_eq!(thread_count_for(ScanPerformance::Balanced, 1), 1);
        assert_eq!(thread_count_for(ScanPerformance::High, 0), 1);
    }

    #[test]
    fn drive_id_strips_separator_and_colon() {
        assert_eq!(drive_id(Path::new(r"C:\")), "C");
        assert_eq!(drive_id(Path::new("D:")), "D");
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
    fn files_scanned_estimate_never_below_files_in_groups() {
        assert_eq!(files_scanned_estimate(0, 3), 3);
        assert_eq!(files_scanned_estimate(1200, 3), 1200);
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
