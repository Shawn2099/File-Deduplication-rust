//! Scan safety rules (WP2.D, plan 4.2, 4.5 and section 8) against the real engine and
//! temp-dir fixtures: protected locations give no results, files changed during the scan are
//! dropped and counted, results match an independent SHA-256 manifest, cancel is quick and
//! the fixture is never modified.
#![allow(clippy::unwrap_used, clippy::expect_used)] // test/dev code only

use core_engine::completion::{post_check, run_scan_checked, ScanEnd, REAL_CHECKS};
use core_engine::{
    scan_config, CzkawkaEngineAdapter, ProtectionReason, ProtectionSet, ResolvedRoot, ResolvedRoots,
};
use domain::{
    group_totals, DuplicateFile, DuplicateGroup, DuplicateScanner, ScanConfig, ScanPerformance,
    ScanProgress, ScanResult, ScanStage,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use testkit::Fixture;

const PAYLOAD_A: &[u8] = b"ClearVault safety payload A 0123456789 0123456789";
const PAYLOAD_B: &[u8] = b"ClearVault safety payload B 9876543210 9876543210";

fn real(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap()
}

/// Mirrors what `start_scan` hands the engine: resolved roots plus a protection set.
fn config_for(root: &Path, protected: &[&Path]) -> ScanConfig {
    let resolved = ResolvedRoots {
        scan_roots: vec![ResolvedRoot {
            display: root.to_path_buf(),
            access: root.to_path_buf(),
            volume_key: "test".into(),
        }],
        skipped: Vec::new(),
    };
    let set = ProtectionSet::from_entries(
        protected
            .iter()
            .map(|p| (real(p), ProtectionReason::Protected))
            .collect(),
    );
    scan_config(&resolved, &set, true, ScanPerformance::Balanced)
}

#[derive(Default)]
struct Saved {
    last: Mutex<Option<(ScanResult, u64, u64)>>,
}

fn run(
    config: &ScanConfig,
    cancel: Arc<AtomicBool>,
    on_progress: &(dyn Fn(ScanProgress) + Send + Sync),
    saved: &Saved,
) -> ScanEnd {
    run_scan_checked(
        &CzkawkaEngineAdapter::new(),
        config,
        cancel,
        on_progress,
        &REAL_CHECKS,
        &|r, skipped, changed| {
            *saved.last.lock().unwrap() = Some((r.clone(), skipped, changed));
            Ok(())
        },
    )
}

fn scan(config: &ScanConfig) -> (ScanEnd, Option<(ScanResult, u64, u64)>) {
    let saved = Saved::default();
    let end = run(config, Arc::new(AtomicBool::new(false)), &|_| {}, &saved);
    let last = saved.last.lock().unwrap().clone();
    (end, last)
}

fn paths_of(result: &ScanResult) -> BTreeSet<PathBuf> {
    result
        .groups
        .iter()
        .flat_map(|g| g.files.iter().map(|f| f.path.clone()))
        .collect()
}

fn totals_are_consistent(result: &ScanResult) {
    let t = group_totals(&result.groups);
    assert_eq!(result.total_groups, t.total_groups);
    assert_eq!(result.extra_copies, t.extra_copies);
    assert_eq!(result.extra_copies_bytes, t.extra_copies_bytes);
    assert!(result.groups.iter().all(|g| g.files.len() >= 2));
}

#[test]
fn protected_entry_gives_no_results_inside_it() {
    let mut fx = Fixture::new().unwrap();
    // A mock second Windows install: everything under it is protected.
    fx.write("X/Windows/System32/config/a.dat", PAYLOAD_A)
        .unwrap();
    fx.write("X/Windows/System32/config/b.dat", PAYLOAD_A)
        .unwrap();
    fx.write("X/Windows/System32/config/only.dat", PAYLOAD_B)
        .unwrap();
    // PAYLOAD_B has a copy in the open: its group would have 2 files only without the
    // protected one, so it must disappear; PAYLOAD_A has copies outside.
    fx.write("docs/b_copy.dat", PAYLOAD_B).unwrap();
    fx.write("docs/a_one.dat", PAYLOAD_A).unwrap();
    fx.write("docs/a_two.dat", PAYLOAD_A).unwrap();
    let protected = fx.path("X/Windows");

    let (end, saved) = scan(&config_for(fx.root(), &[&protected]));
    assert!(matches!(end, ScanEnd::Completed { .. }), "{end:?}");
    let (result, _, changed) = saved.unwrap();
    assert_eq!(changed, 0);
    let protected = real(&protected);
    for path in paths_of(&result) {
        assert!(
            !path.starts_with(&protected),
            "protected file in results: {}",
            path.display()
        );
    }
    assert_eq!(result.total_groups, 1);
    assert_eq!(result.groups[0].files.len(), 2);
    totals_are_consistent(&result);
    fx.verify_unchanged().unwrap();
}

#[test]
fn protection_matches_whole_components_only() {
    let mut fx = Fixture::new().unwrap();
    fx.write("Windows/one.dat", PAYLOAD_A).unwrap();
    fx.write("Windows/two.dat", PAYLOAD_A).unwrap();
    // `WindowsApps2` merely starts with the same letters: it must still be scanned.
    fx.write("WindowsApps2/one.dat", PAYLOAD_B).unwrap();
    fx.write("WindowsApps2/two.dat", PAYLOAD_B).unwrap();
    let protected = fx.path("Windows");

    let (end, saved) = scan(&config_for(fx.root(), &[&protected]));
    assert!(matches!(end, ScanEnd::Completed { .. }), "{end:?}");
    let (result, _, _) = saved.unwrap();
    assert_eq!(result.total_groups, 1);
    let root = real(fx.root());
    let expected: BTreeSet<PathBuf> = ["WindowsApps2/one.dat", "WindowsApps2/two.dat"]
        .iter()
        .map(|p| root.join(p))
        .collect();
    assert_eq!(paths_of(&result), expected);
    fx.verify_unchanged().unwrap();
}

#[test]
fn protection_is_case_insensitive() {
    let mut fx = Fixture::new().unwrap();
    fx.write("Prog/one.dat", PAYLOAD_A).unwrap();
    fx.write("Prog/two.dat", PAYLOAD_A).unwrap();
    fx.write("open/one.dat", PAYLOAD_B).unwrap();
    fx.write("open/two.dat", PAYLOAD_B).unwrap();
    let mut config = config_for(fx.root(), &[]);
    // The list names the folder in another case than the disk does.
    config.excluded_folders = vec![real(&fx.path("Prog"))
        .to_string_lossy()
        .to_uppercase()
        .into()];
    let (_, saved) = scan(&config);
    let (result, _, _) = saved.unwrap();
    assert_eq!(result.total_groups, 1);
    assert!(paths_of(&result)
        .iter()
        .all(|p| p.to_string_lossy().contains("open")));
    fx.verify_unchanged().unwrap();
}

/// Runs a scan that modifies files right after the engine finished (the `Finalising` signal
/// comes after the search and before the result is built), i.e. before `post_check`.
fn scan_with_mutation(fx: &Fixture, mutate: impl Fn() + Send + Sync) -> (ScanEnd, ScanResult, u64) {
    let saved = Saved::default();
    let done = AtomicBool::new(false);
    let end = run(
        &config_for(fx.root(), &[]),
        Arc::new(AtomicBool::new(false)),
        &|p| {
            if p.stage == ScanStage::Finalising && !done.swap(true, Ordering::SeqCst) {
                mutate();
            }
        },
        &saved,
    );
    let (result, _, changed) = saved.last.lock().unwrap().clone().unwrap();
    (end, result, changed)
}

#[test]
fn file_changed_during_scan_is_dropped_and_counted() {
    let mut fx = Fixture::new().unwrap();
    for name in ["a/one.dat", "b/two.dat", "c/three.dat"] {
        fx.write(name, PAYLOAD_A).unwrap();
    }
    fx.write("d/x.dat", PAYLOAD_B).unwrap();
    fx.write("e/y.dat", PAYLOAD_B).unwrap();

    let victim = fx.path("b/two.dat");
    // Same size, new modified time: a newer save during the scan.
    let touched = victim.clone();
    let (end, result, changed) = scan_with_mutation(&fx, move || {
        let f = fs::OpenOptions::new().write(true).open(&touched).unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(3600))
            .unwrap();
    });
    assert!(matches!(end, ScanEnd::Completed { .. }), "{end:?}");
    assert_eq!(changed, 1);
    let victim = real(&victim);
    assert!(!paths_of(&result).contains(&victim));
    let group_a = result
        .groups
        .iter()
        .find(|g| g.file_size_bytes == PAYLOAD_A.len() as u64 && g.files.len() == 2)
        .expect("the group of three keeps its two untouched copies");
    assert_eq!(group_a.extra_copies(), 1);
    totals_are_consistent(&result);
    assert_eq!(result.total_groups, 2);
}

#[test]
fn group_reduced_to_one_is_dropped_and_totals_recomputed() {
    let mut fx = Fixture::new().unwrap();
    fx.write("a/one.dat", PAYLOAD_A).unwrap();
    fx.write("b/two.dat", PAYLOAD_A).unwrap();
    fx.write("c/x.dat", PAYLOAD_B).unwrap();
    fx.write("d/y.dat", PAYLOAD_B).unwrap();

    // One copy of A changes size, one copy of B is deleted.
    let (a, b) = (fx.path("a/one.dat"), fx.path("d/y.dat"));
    let (end, result, changed) = scan_with_mutation(&fx, move || {
        fs::write(&a, b"now much longer than before, so a different size").unwrap();
        fs::remove_file(&b).unwrap();
    });
    assert!(matches!(end, ScanEnd::Completed { .. }), "{end:?}");
    assert_eq!(changed, 2);
    assert!(result.groups.is_empty());
    assert_eq!(result.total_groups, 0);
    assert_eq!(result.extra_copies, 0);
    assert_eq!(result.extra_copies_bytes, 0);
}

#[test]
fn group_hash_survives_post_check_even_when_a_copy_is_dropped() {
    let mut fx = Fixture::new().unwrap();
    fx.write("a/one.dat", PAYLOAD_A).unwrap();
    fx.write("b/two.dat", PAYLOAD_A).unwrap();
    fx.write("c/three.dat", PAYLOAD_A).unwrap();
    let (_, saved) = scan(&config_for(fx.root(), &[]));
    let (mut result, _, _) = saved.unwrap();
    let hash = result.groups[0].hash.clone();
    assert!(!hash.is_empty());
    fs::write(fx.path("a/one.dat"), b"changed, and a different size").unwrap();
    assert_eq!(post_check(&mut result), Ok(1));
    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.groups[0].files.len(), 2);
    assert_eq!(result.groups[0].hash, hash);
}

#[test]
fn post_check_keeps_clean_results_and_counts_nothing() {
    let mut fx = Fixture::new().unwrap();
    fx.write("a/one.dat", PAYLOAD_A).unwrap();
    fx.write("b/two.dat", PAYLOAD_A).unwrap();
    let (_, saved) = scan(&config_for(fx.root(), &[]));
    let (mut result, _, _) = saved.unwrap();
    let before = result.clone();
    assert_eq!(post_check(&mut result), Ok(0));
    assert_eq!(result, before);
    fx.verify_unchanged().unwrap();
}

#[test]
fn post_check_is_fast_for_thousands_of_files() {
    let dir = tempfile::tempdir().unwrap();
    let n = 4_000usize;
    let mut groups = Vec::new();
    for g in 0..n / 2 {
        let mut files = Vec::new();
        for c in 0..2 {
            let path = dir.path().join(format!("g{g}_{c}.dat"));
            fs::write(&path, b"x").unwrap();
            let m = fs::metadata(&path).unwrap().modified().unwrap();
            files.push(DuplicateFile {
                file_name: format!("g{g}_{c}.dat"),
                extension: "dat".into(),
                size_bytes: 1,
                modified_timestamp: Some(
                    m.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs() as i64,
                ),
                modified_nanos: Some(
                    m.duration_since(SystemTime::UNIX_EPOCH)
                        .unwrap()
                        .subsec_nanos(),
                ),
                path,
            });
        }
        groups.push(DuplicateGroup::new(format!("grp-{g:05}"), 1, files));
    }
    let totals = group_totals(&groups);
    let mut result = ScanResult {
        scan_id: "t".into(),
        completed_at_utc: "2026-12-06T00:00:00Z".into(),
        scanned_roots: vec![dir.path().to_path_buf()],
        total_files_scanned: n as u64,
        total_groups: totals.total_groups,
        extra_copies: totals.extra_copies,
        extra_copies_bytes: totals.extra_copies_bytes,
        trial_limited: false,
        groups,
    };
    fs::remove_file(dir.path().join("g7_1.dat")).unwrap();
    let started = Instant::now();
    assert_eq!(post_check(&mut result), Ok(1));
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(result.total_groups, n / 2 - 1);
    totals_are_consistent(&result);
}

/// Deterministic pseudo-random bytes.
fn blob(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

#[test]
fn results_match_an_independent_sha256_manifest() {
    let mut fx = Fixture::new().unwrap();
    // 12 contents of assorted sizes, copied 1 to 4 times in different folders; plus decoys
    // with the same size and the same first bytes but different content.
    for i in 0..12u64 {
        let len = 300 + (i as usize % 4) * 9_000;
        let content = blob(i, len);
        for c in 0..=(i % 4) {
            fx.write(format!("f{}/copy{c}_{i}.bin", c + i % 3), &content)
                .unwrap();
        }
        let mut decoy = content.clone();
        *decoy.last_mut().unwrap() ^= 0xFF;
        fx.write(format!("decoys/decoy_{i}.bin"), &decoy).unwrap();
    }
    fx.write("empty/zero.bin", b"").unwrap();
    fx.write("empty/zero2.bin", b"").unwrap();

    let (end, saved) = scan(&config_for(fx.root(), &[]));
    assert!(matches!(end, ScanEnd::Completed { .. }), "{end:?}");
    let (result, _, changed) = saved.unwrap();
    assert_eq!(changed, 0);

    // Expected: files grouped by SHA-256 from the fixture's own manifest (empty files are
    // never duplicates: minimum size 1).
    let root = real(fx.root());
    let mut by_hash: BTreeMap<String, BTreeSet<PathBuf>> = BTreeMap::new();
    for (relative, entry) in fx.manifest() {
        if entry.size > 0 {
            by_hash
                .entry(entry.sha256.clone())
                .or_default()
                .insert(root.join(relative));
        }
    }
    let expected: BTreeSet<BTreeSet<PathBuf>> =
        by_hash.into_values().filter(|g| g.len() >= 2).collect();
    let actual: BTreeSet<BTreeSet<PathBuf>> = result
        .groups
        .iter()
        .map(|g| g.files.iter().map(|f| f.path.clone()).collect())
        .collect();
    assert_eq!(actual, expected);
    assert_eq!(result.groups.len(), expected.len());
    totals_are_consistent(&result);
    fx.verify_unchanged().unwrap();
}

/// A fixture whose scan takes long enough to cancel inside each stage: a few thousand small
/// files in many size classes (collecting, prehash) and several large identical files (full
/// hash).
fn busy_fixture() -> Fixture {
    let mut fx = Fixture::new().unwrap();
    for i in 0..1_500usize {
        fx.write(
            format!("many/d{}/f{i}.dat", i % 40),
            blob((i % 300) as u64, 64 + (i % 300)),
        )
        .unwrap();
    }
    let big = blob(777, 12 * 1024 * 1024);
    for i in 0..6 {
        fx.write(format!("big/b{i}.bin"), &big).unwrap();
    }
    fx
}

/// Cancels after `delay` (or, when `on_stage` is given, at the first progress report of that
/// stage) and returns how long the scan took to stop after the request.
fn cancel_latency(
    fx: &Fixture,
    delay: Option<Duration>,
    on_stage: Option<ScanStage>,
) -> (ScanEnd, Duration) {
    let cancel = Arc::new(AtomicBool::new(false));
    let requested_at: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
    let request = {
        let (cancel, at) = (cancel.clone(), requested_at.clone());
        move || {
            let mut at = at.lock().unwrap();
            if at.is_none() {
                *at = Some(Instant::now());
                cancel.store(true, Ordering::SeqCst);
            }
        }
    };
    if let Some(delay) = delay {
        let request = request.clone();
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            request();
        });
    }
    let saved = Saved::default();
    let end = run(
        &config_for(fx.root(), &[]),
        cancel,
        &|p| {
            if on_stage == Some(p.stage) {
                request();
            }
        },
        &saved,
    );
    let finished = Instant::now();
    let latency = requested_at
        .lock()
        .unwrap()
        .map_or(Duration::ZERO, |t| finished.saturating_duration_since(t));
    if matches!(end, ScanEnd::Cancelled) {
        assert!(saved.last.lock().unwrap().is_none(), "nothing may be saved");
    }
    (end, latency)
}

#[test]
fn cancel_stops_within_two_seconds_at_each_stage() {
    let fx = busy_fixture();
    let limit = Duration::from_secs(2);
    let cases: [(Option<Duration>, Option<ScanStage>); 7] = [
        (Some(Duration::ZERO), None),
        (Some(Duration::from_millis(30)), None),
        (Some(Duration::from_millis(100)), None),
        (Some(Duration::from_millis(250)), None),
        (Some(Duration::from_millis(600)), None),
        (None, Some(ScanStage::Collecting)),
        (None, Some(ScanStage::Comparing)),
    ];
    for (delay, stage) in cases {
        let (end, latency) = cancel_latency(&fx, delay, stage);
        eprintln!("cancel ({delay:?}, {stage:?}): {end:?} after {latency:?}");
        assert!(
            matches!(end, ScanEnd::Cancelled | ScanEnd::Completed { .. }),
            "{end:?}"
        );
        assert!(
            latency < limit,
            "cancel ({delay:?}, {stage:?}) took {latency:?}"
        );
    }
    fx.verify_unchanged().unwrap();
}

#[test]
fn fixture_is_unchanged_after_every_kind_of_scan() {
    let mut fx = Fixture::new().unwrap();
    fx.write("a/one.dat", PAYLOAD_A).unwrap();
    fx.write("b/two.dat", PAYLOAD_A).unwrap();
    fx.write("c/three.dat", PAYLOAD_B).unwrap();
    let config = config_for(fx.root(), &[]);
    let counter = AtomicU64::new(0);

    scan(&config);
    fx.verify_unchanged().unwrap();

    // Cancelled before it starts.
    let saved = Saved::default();
    let end = run(&config, Arc::new(AtomicBool::new(true)), &|_| {}, &saved);
    assert_eq!(end, ScanEnd::Cancelled);
    fx.verify_unchanged().unwrap();

    // Cancelled at the first progress report.
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    run(
        &config,
        cancel,
        &|_| {
            counter.fetch_add(1, Ordering::Relaxed);
            c2.store(true, Ordering::Relaxed);
        },
        &saved,
    );
    fx.verify_unchanged().unwrap();

    // The plain trait entry point as well.
    let engine = CzkawkaEngineAdapter::new();
    let _ = engine.scan(&config, Arc::new(AtomicBool::new(false)), &|_| {});
    fx.verify_unchanged().unwrap();
}

#[test]
fn engine_records_subsecond_times_and_post_check_catches_a_same_second_save() {
    let mut fx = Fixture::new().unwrap();
    fx.write("a/one.dat", PAYLOAD_A).unwrap();
    fx.write("b/two.dat", PAYLOAD_A).unwrap();
    fx.write("c/three.dat", PAYLOAD_A).unwrap();
    let mut result = CzkawkaEngineAdapter::new()
        .scan(
            &config_for(fx.root(), &[]),
            Arc::new(AtomicBool::new(false)),
            &|_| {},
        )
        .unwrap();
    assert_eq!(result.groups.len(), 1);
    assert!(result.groups[0]
        .files
        .iter()
        .all(|f| f.modified_nanos.is_some()));

    // One copy is saved again a moment later: the whole-second value is (almost always) the
    // same, the sub-second part is not.
    let victim = fx.path("b/two.dat");
    let before = fs::metadata(&victim).unwrap().modified().unwrap();
    let f = fs::OpenOptions::new().write(true).open(&victim).unwrap();
    f.set_modified(before + Duration::from_nanos(300)).unwrap();
    drop(f);

    assert_eq!(post_check(&mut result), Ok(1));
    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.groups[0].files.len(), 2);
    assert!(!result.groups[0]
        .files
        .iter()
        .any(|f| f.path == real(&victim)));
    // The check data is not kept in the result.
    assert!(result.groups[0]
        .files
        .iter()
        .all(|f| f.modified_nanos.is_none()));
}

#[test]
fn cancel_requested_at_finalising_wins_over_saving() {
    let mut fx = Fixture::new().unwrap();
    fx.write("a/one.dat", PAYLOAD_A).unwrap();
    fx.write("b/two.dat", PAYLOAD_A).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let saved = Saved::default();
    // The stop arrives as the engine reports `Finalising`, i.e. just before the post-check.
    let flag = cancel.clone();
    let end = run(
        &config_for(fx.root(), &[]),
        cancel,
        &move |p| {
            if p.stage == ScanStage::Finalising {
                flag.store(true, Ordering::SeqCst);
            }
        },
        &saved,
    );
    assert_eq!(end, ScanEnd::Cancelled);
    assert!(saved.last.lock().unwrap().is_none(), "nothing may be saved");
}

#[test]
fn real_scan_reports_steps_in_order_and_never_backwards() {
    let mut fx = Fixture::new().unwrap();
    for i in 0..40 {
        // Distinct payloads in pairs, all the same size, so comparing has real work to do.
        let body = format!("ClearVault progress payload {:04}", i / 2);
        fx.write(format!("a/f{i}.dat"), body.as_bytes()).unwrap();
    }
    let seen = Mutex::new(Vec::<ScanProgress>::new());
    let saved = Saved::default();
    let end = run(
        &config_for(fx.root(), &[]),
        Arc::new(AtomicBool::new(false)),
        &|p| seen.lock().unwrap().push(p),
        &saved,
    );
    assert!(matches!(end, ScanEnd::Completed { .. }));
    let mut tracker = core_engine::progress::StepTracker::new();
    let views: Vec<_> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|p| tracker.update(p))
        .collect();
    assert!(views.len() > 1);
    for w in views.windows(2) {
        assert!(w[1].step >= w[0].step);
        if w[1].step == w[0].step {
            assert!(w[1].step_percent >= w[0].step_percent);
        }
    }
    let steps: Vec<u8> = seen.lock().unwrap().iter().map(|p| p.step).collect();
    assert_eq!(steps.first(), Some(&1));
    assert!(
        steps.contains(&3) && steps.contains(&4),
        "steps seen: {steps:?}"
    );
    assert_eq!(views.last().unwrap().step, 5);
    // The raw messages arrive in step order too.
    assert!(
        steps.windows(2).all(|w| w[1] >= w[0]),
        "raw order: {steps:?}"
    );
}

#[test]
fn five_thousand_file_scan_progress_never_goes_backwards() {
    let mut fx = Fixture::new().unwrap();
    for i in 0..5000 {
        // Duplicate pairs, all the same size, so every file goes through hashing.
        let body = format!("ClearVault progress payload {:05}", i / 2);
        fx.write(format!("a/d{}/f{i}.dat", i % 50), body.as_bytes())
            .unwrap();
    }
    let seen = Mutex::new(Vec::<ScanProgress>::new());
    let saved = Saved::default();
    let end = run(
        &config_for(fx.root(), &[]),
        Arc::new(AtomicBool::new(false)),
        &|p| seen.lock().unwrap().push(p),
        &saved,
    );
    assert!(matches!(end, ScanEnd::Completed { .. }));
    let raw = seen.lock().unwrap();
    let mut tracker = core_engine::progress::StepTracker::new();
    let views: Vec<_> = raw.iter().map(|p| tracker.update(p)).collect();
    assert!(views.len() > 1);
    for w in views.windows(2) {
        assert!(w[1].step >= w[0].step, "step went backwards");
        if w[1].step == w[0].step {
            assert!(
                w[1].step_percent >= w[0].step_percent,
                "percent went backwards in step {}: {:?} -> {:?}",
                w[1].step,
                w[0].step_percent,
                w[1].step_percent
            );
        }
    }
    for step in [3u8, 4] {
        let total = raw.iter().filter(|p| p.step == step).map(|p| p.total).max();
        assert!(total.is_some_and(|t| t > 0), "step {step} total: {total:?}");
    }
    // The post-check reports every 512 files, so several distinct percents appear.
    let mut step5: Vec<u8> = views
        .iter()
        .filter(|v| v.step == 5)
        .filter_map(|v| v.step_percent)
        .filter(|p| (1..=99).contains(p))
        .collect();
    step5.sort_unstable();
    step5.dedup();
    assert!(step5.len() >= 3, "step 5 percents: {step5:?}");
    assert!(
        views.iter().all(|v| v.step_percent.is_none_or(|p| p <= 99)),
        "a percent above 99 before completion"
    );
}
