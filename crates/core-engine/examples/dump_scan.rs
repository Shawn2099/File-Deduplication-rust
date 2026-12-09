//! Usage: dump_scan <folder> <out.txt> [runs]
//! Dev-only. Scans a folder with the real engine and writes a canonical dump of the result
//! (totals, then every group with hash, size and file paths) so two builds can be compared.
#![allow(clippy::unwrap_used, clippy::expect_used)] // dev code only

use core_engine::{thread_count_for, CzkawkaEngineAdapter};
use domain::{DuplicateScanner, ScanConfig, ScanPerformance};
use std::fmt::Write as _;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = dunce::canonicalize(&args[0]).unwrap();
    let runs: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(5);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let threads = thread_count_for(ScanPerformance::Balanced, cores);
    let mut dump = String::new();
    let mut times = Vec::new();
    for i in 0..=runs {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .stack_size(czkawka_core::common::consts::DEFAULT_WORKER_THREAD_SIZE)
            .build()
            .unwrap();
        let config = ScanConfig {
            roots: vec![folder.clone()],
            excluded_folders: vec![],
            use_built_in_protections: false,
            performance: ScanPerformance::Balanced,
        };
        let start = Instant::now();
        let out = pool
            .install(|| {
                CzkawkaEngineAdapter::new().scan_detailed(
                    &config,
                    Arc::new(AtomicBool::new(false)),
                    &|_| {},
                )
            })
            .expect("scan failed");
        let ms = start.elapsed().as_millis();
        if i == 0 {
            println!("warmup ms={ms} (not counted)");
        } else {
            times.push(ms);
            println!("run={i} ms={ms}");
        }
        if i == 1 {
            let r = &out.result;
            let _ = writeln!(
                dump,
                "files_scanned={} groups={} extra_copies={} extra_bytes={} skipped={}",
                r.total_files_scanned,
                r.total_groups,
                r.extra_copies,
                r.extra_copies_bytes,
                out.skipped_count
            );
            let mut groups: Vec<String> = r
                .groups
                .iter()
                .map(|g| {
                    let mut s = format!(
                        "{} size={} extra={}\n",
                        g.hash, g.file_size_bytes, g.extra_copies_bytes
                    );
                    for f in &g.files {
                        let _ = writeln!(
                            s,
                            "  {} | {} | {}",
                            f.path.display(),
                            f.size_bytes,
                            f.modified_timestamp.unwrap_or(0)
                        );
                    }
                    s
                })
                .collect();
            groups.sort();
            for g in groups {
                dump.push_str(&g);
            }
        }
    }
    times.sort_unstable();
    println!(
        "threads={threads} runs={runs} min_ms={} median_ms={} max_ms={}",
        times[0],
        times[times.len() / 2],
        times[times.len() - 1]
    );
    std::fs::write(&args[1], dump).unwrap();
}
