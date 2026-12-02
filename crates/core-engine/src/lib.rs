//! Modular deduplication engine adapter implementing `domain::DuplicateScanner`.
//!
//! Internally this will wrap `czkawka_core` (BLAKE3, size prehash, cancellation, progress channel)
//! while keeping `czkawka_core` types completely isolated from the rest of the workspace.

use domain::{
    DomainError, DomainResult, DriveInfo, DuplicateScanner, ScanConfig, ScanProgress, ScanResult,
    ScanStage,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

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
        // Placeholder: will enumerate Windows logical drives via Win32 / sysinfo.
        Ok(Vec::new())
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

        on_progress(ScanProgress {
            stage: ScanStage::Preparing,
            files_discovered: 0,
            files_processed: 0,
            current_path: None,
        });

        // TODO: Wire `czkawka_core::tools::duplicate::DuplicateFinder` with BLAKE3 + stop_flag.
        Ok(ScanResult {
            scan_id: "scaffold-scan".into(),
            completed_at_utc: "1970-01-01T00:00:00Z".into(),
            scanned_roots: config.roots.clone(),
            total_files_scanned: 0,
            total_groups: 0,
            total_duplicate_files: 0,
            total_recoverable_bytes: 0,
            is_trial_truncated: false,
            groups: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::ScanPerformance;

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
}
