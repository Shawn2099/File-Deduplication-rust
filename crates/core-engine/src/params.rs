//! Scan tuning: thread counts per performance setting. Phase 4 also moves every czkawka
//! flag here and replaces the global thread pool with a per-scan pool.

use crate::protections::{ProtectionReason, ProtectionSet};
use crate::roots::ResolvedRoots;
use domain::{ScanConfig, ScanPerformance};
use std::path::PathBuf;
use std::sync::Once;

/// The exclusion set a scan runs with: exactly the folders the caller resolved
/// (`resolve_protections` entries plus the user's custom folders), handed to the engine as
/// `ScanConfig::excluded_folders`. The engine passes them to czkawka and re-checks every
/// result row against the same set. The engine adds nothing of its own, so the caller is the
/// single source of truth for what is protected.
pub fn exclusion_set(excluded_folders: &[PathBuf]) -> ProtectionSet {
    ProtectionSet::from_entries(
        excluded_folders
            .iter()
            .map(|p| (p.clone(), ProtectionReason::Protected))
            .collect(),
    )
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

/// The engine configuration for resolved roots and protections: `\?\` access paths in,
/// every protection entry (built-in, cloud, own data folder, custom folders) as an exclusion.
pub fn scan_config(
    resolved: &ResolvedRoots,
    protections: &ProtectionSet,
    use_built_in_protections: bool,
    performance: ScanPerformance,
) -> ScanConfig {
    ScanConfig {
        roots: resolved
            .scan_roots
            .iter()
            .map(|r| r.access.clone())
            .collect(),
        excluded_folders: protections
            .entries()
            .iter()
            .map(|(path, _)| path.clone())
            .collect(),
        use_built_in_protections,
        performance,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn performance_maps_to_thread_counts() {
        assert_eq!(thread_count_for(ScanPerformance::Low, 16), 4);
        assert_eq!(thread_count_for(ScanPerformance::Balanced, 16), 8);
        assert_eq!(thread_count_for(ScanPerformance::High, 16), 16);
        assert_eq!(thread_count_for(ScanPerformance::Low, 2), 1);
        assert_eq!(thread_count_for(ScanPerformance::Balanced, 1), 1);
        assert_eq!(thread_count_for(ScanPerformance::High, 0), 1);
    }
}
