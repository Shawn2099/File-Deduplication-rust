//! The scan's own rayon pool, built once at start-up from the Performance setting. On Low its
//! single thread runs in Windows background mode, so a scan never competes with people using a
//! busy PC or file server. Balanced and High run at normal priority. Reports and the UI keep
//! using rayon's global pool. A changed setting applies after a restart.

use crate::params::thread_count_for;
use czkawka_core::common::consts::DEFAULT_WORKER_THREAD_SIZE;
use domain::ScanPerformance;
use std::sync::OnceLock;

static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
static BACKGROUND: OnceLock<bool> = OnceLock::new();
static ACTIVE: OnceLock<ScanPerformance> = OnceLock::new();

/// A pool of `thread_count_for(performance, cores)` threads, in background mode only for Low.
pub fn build(
    performance: ScanPerformance,
    cores: usize,
) -> Result<rayon::ThreadPool, rayon::ThreadPoolBuildError> {
    let mut builder = rayon::ThreadPoolBuilder::new()
        .num_threads(thread_count_for(performance, cores))
        .stack_size(DEFAULT_WORKER_THREAD_SIZE)
        .thread_name(|i| format!("solecopy-scan-{i}"));
    if performance == ScanPerformance::Low {
        builder = builder.start_handler(|_| {
            // Failure (old OS) only means this thread runs at normal priority.
            let _ = platform::priority::enter_background();
        });
    }
    builder.build()
}

/// Builds the scan pool once per process; later calls do nothing. If building fails the
/// pool stays empty and scans run at normal priority.
pub fn init(performance: ScanPerformance) {
    let _ = ACTIVE.set(performance);
    if POOL.get().is_some() {
        return;
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    match build(performance, cores) {
        Ok(pool) => {
            if POOL.set(pool).is_ok() {
                let _ = BACKGROUND.set(performance == ScanPerformance::Low);
            }
        }
        Err(e) => tracing::warn!("scan pool could not be built, scans run at normal priority: {e}"),
    }
}

/// The performance setting this process started with (what `init` was given); `None` before
/// `init`. A later change to the setting only applies after a restart.
pub fn active_performance() -> Option<ScanPerformance> {
    ACTIVE.get().copied()
}

/// Threads in the scan pool; `None` when there is no pool (scans run at normal priority).
pub fn threads() -> Option<usize> {
    POOL.get().map(|p| p.current_num_threads())
}

/// Whether the scan pool runs in Windows background mode (Low); `None` when there is no pool.
pub fn background() -> Option<bool> {
    POOL.get().and(BACKGROUND.get().copied())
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
        assert!(name.unwrap_or_default().starts_with("solecopy-scan-"));
        let balanced = build(ScanPerformance::Balanced, 8).unwrap();
        assert_eq!(balanced.install(rayon::current_num_threads), 4);
        let high = build(ScanPerformance::High, 8).unwrap();
        assert_eq!(high.install(rayon::current_num_threads), 8);
    }

    #[test]
    fn install_without_a_pool_runs_inline() {
        assert_eq!(install(|| 7), 7);
    }

    #[cfg(windows)]
    #[test]
    fn only_low_runs_in_background_mode() {
        use platform::PlatformError;
        let already = Err(PlatformError::Os {
            api: "SetThreadPriority",
            code: 400,
        });
        let low = build(ScanPerformance::Low, 8).unwrap();
        assert_eq!(low.install(platform::priority::enter_background), already);
        for p in [ScanPerformance::Balanced, ScanPerformance::High] {
            let pool = build(p, 8).unwrap();
            assert_eq!(pool.install(platform::priority::enter_background), Ok(()));
        }
    }
}
