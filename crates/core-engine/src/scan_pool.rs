//! The scan's own rayon pool. Built once at start-up from the Performance setting; its
//! threads run in Windows background mode so a scan never competes with people using the PC
//! or file server. Reports and the UI keep using rayon's global pool at normal priority.
//! A changed setting applies after a restart.

use crate::params::thread_count_for;
use czkawka_core::common::consts::DEFAULT_WORKER_THREAD_SIZE;
use domain::ScanPerformance;
use std::sync::OnceLock;

static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();

/// A pool of `thread_count_for(performance, cores)` background-priority threads.
pub fn build(
    performance: ScanPerformance,
    cores: usize,
) -> Result<rayon::ThreadPool, rayon::ThreadPoolBuildError> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(thread_count_for(performance, cores))
        .stack_size(DEFAULT_WORKER_THREAD_SIZE)
        .thread_name(|i| format!("clearvault-scan-{i}"))
        .start_handler(|_| {
            // Failure (old OS) only means this thread runs at normal priority.
            let _ = platform::priority::enter_background();
        })
        .build()
}

/// Builds the scan pool once per process; later calls do nothing. If building fails the
/// pool stays empty and scans run at normal priority.
pub fn init(performance: ScanPerformance) {
    if POOL.get().is_some() {
        return;
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    match build(performance, cores) {
        Ok(pool) => {
            let _ = POOL.set(pool);
        }
        Err(e) => tracing::warn!("scan pool could not be built, scans run at normal priority: {e}"),
    }
}

/// Threads in the scan pool; `None` when there is no pool (scans run at normal priority).
pub fn threads() -> Option<usize> {
    POOL.get().map(|p| p.current_num_threads())
}

/// Runs `op` inside the scan pool (everything rayon does within uses it), or directly at
/// normal priority when there is no pool. Never fails a scan.
pub fn install<R: Send>(op: impl FnOnce() -> R + Send) -> R {
    match POOL.get() {
        Some(pool) => pool.install(op),
        None => op(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_size_and_thread_names() {
        let low = build(ScanPerformance::Low, 8).unwrap();
        assert_eq!(low.install(rayon::current_num_threads), 1);
        let name = low.install(|| std::thread::current().name().map(str::to_owned));
        assert!(name.unwrap_or_default().starts_with("clearvault-scan-"));
        let balanced = build(ScanPerformance::Balanced, 8).unwrap();
        assert_eq!(balanced.install(rayon::current_num_threads), 4);
        let high = build(ScanPerformance::High, 8).unwrap();
        assert_eq!(high.install(rayon::current_num_threads), 8);
    }

    #[test]
    fn install_without_a_pool_runs_inline() {
        assert_eq!(install(|| 7), 7);
    }
}
