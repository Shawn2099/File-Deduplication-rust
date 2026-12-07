//! Usage: cargo run --release -p core-engine --example scan_timing -- <folder> [--threads N] [--busy]
//! Dev-only. Scans one folder with the real engine in a fresh rayon pool, with the same thread
//! count each run; only the priority changes (background mode = old behaviour, normal = new).
#![allow(clippy::unwrap_used, clippy::expect_used)] // dev code only

use core_engine::progress::StepTracker;
use core_engine::{thread_count_for, CzkawkaEngineAdapter};
use domain::{DuplicateScanner, ScanConfig, ScanPerformance, ScanProgress};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

struct Run {
    total: u128,
    s12: Option<u128>,
    s34: Option<u128>,
}

fn run_once(folder: &std::path::Path, threads: usize, background: bool) -> Run {
    let mut b = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .stack_size(czkawka_core::common::consts::DEFAULT_WORKER_THREAD_SIZE);
    if background {
        b = b.start_handler(|_| {
            let _ = platform::priority::enter_background();
        });
    }
    let pool = b.build().unwrap();
    let config = ScanConfig {
        roots: vec![folder.to_path_buf()],
        excluded_folders: vec![],
        use_built_in_protections: false,
        performance: ScanPerformance::Balanced,
    };
    let start = Instant::now();
    let tracker = Mutex::new(StepTracker::new());
    let marks: Mutex<(Option<u128>, Option<u128>)> = Mutex::new((None, None));
    let on_progress = |p: ScanProgress| {
        let view = tracker.lock().unwrap().update(&p);
        let now = start.elapsed().as_millis();
        let mut m = marks.lock().unwrap();
        if view.step >= 3 && m.0.is_none() {
            m.0 = Some(now);
        }
        if view.step >= 5 && m.1.is_none() {
            m.1 = Some(now);
        }
    };
    let result = pool.install(|| {
        CzkawkaEngineAdapter::new().scan_detailed(
            &config,
            Arc::new(AtomicBool::new(false)),
            &on_progress,
        )
    });
    result.expect("scan failed");
    let total = start.elapsed().as_millis();
    let (s3, s5) = *marks.lock().unwrap();
    Run {
        total,
        s12: s3,
        s34: s3.map(|a| s5.unwrap_or(total) - a),
    }
}

fn ms(v: Option<u128>) -> String {
    v.map_or("n/a".into(), |v| v.to_string())
}

fn median(mut v: Vec<u128>) -> String {
    if v.is_empty() {
        return "n/a".into();
    }
    v.sort_unstable();
    v[v.len() / 2].to_string()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = dunce::canonicalize(args.first().expect("folder")).unwrap();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let threads = args
        .iter()
        .position(|a| a == "--threads")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| thread_count_for(ScanPerformance::Balanced, cores));
    let stop = Arc::new(AtomicBool::new(false));
    let mut spinners = Vec::new();
    if args.iter().any(|a| a == "--busy") {
        for _ in 0..cores {
            let stop = stop.clone();
            spinners.push(std::thread::spawn(move || {
                let mut x = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    x = std::hint::black_box(x.wrapping_add(1));
                }
            }));
        }
    }
    let warm = run_once(&folder, threads, false);
    println!("warmup total_ms={} (not counted)", warm.total);
    let (mut normal, mut background) = (Vec::new(), Vec::new());
    for i in 1..=4 {
        let bg = i % 2 == 0;
        let r = run_once(&folder, threads, bg);
        println!(
            "run={i} mode={} threads={threads} total_ms={} steps1_2_ms={} steps3_4_ms={}",
            if bg { "background" } else { "normal" },
            r.total,
            ms(r.s12),
            ms(r.s34)
        );
        if let Some(v) = r.s34 {
            if bg { &mut background } else { &mut normal }.push(v);
        }
    }
    stop.store(true, Ordering::Relaxed);
    for s in spinners {
        let _ = s.join();
    }
    println!(
        "median steps3_4_ms normal={} background={}",
        median(normal),
        median(background)
    );
}
