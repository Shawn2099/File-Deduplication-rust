//! Scan tuning: thread counts per performance setting. Phase 4 also moves every czkawka
//! flag here and replaces the global thread pool with a per-scan pool.

use domain::ScanPerformance;
use std::sync::Once;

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
