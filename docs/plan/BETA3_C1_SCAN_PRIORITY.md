# Beta 3 · C1 — Scan priority follows the Performance setting

Branch: `feat/beta3-tester-fixes`. Planner: Opus. Builder: Sonnet. Checks: Haiku.
Read `AGENTS.md` first. Release-mode builds only (`--release`), as in `PHASE6_CHUNKS.md`.

## Problem

Beta tester 1: scans are slow from "Step 3 of 5 · Quick comparison" onward (steps 3–4 read and hash file
contents). This happens on both Balanced and High.

Cause (strong hypothesis): `crates/core-engine/src/scan_pool.rs` puts every scan-pool thread into Windows
background mode (`platform::priority::enter_background` → `SetThreadPriority(THREAD_MODE_BACKGROUND_BEGIN)`)
whatever the Performance setting is. Background mode lowers CPU priority. It also drops I/O priority to Very Low
and memory priority to low, and steps 3–4 are the I/O-heavy part of a scan.

## User decisions (final)

| Setting | Threads | Priority |
|---|---|---|
| Low | 1 | Windows background mode (unchanged) |
| Balanced (default) | half the logical cores, **minimum 1** (was minimum 2) | **normal** (no background mode) |
| High | all logical cores | **normal** (not raised above normal) |

- The pool is still built once at start-up. A changed setting still applies after a restart.
- Reports and the UI stay on rayon's global pool at normal priority.
- No new UI settings and no extra machinery.

Accepted trade-off: Balanced no longer protects a busy file server's CPU, disk or standby cache. Low still does,
and the Low card already says "Best for servers that people are using."

## Code changes

### 1. `crates/core-engine/src/params.rs`
- `thread_count_for`: Balanced becomes `(cores / 2).max(1)`. Low and High stay as they are; `cores.max(1)` stays.
- Doc comment (line ~88): `Low = 1, Balanced = half the cores (at least 1), High = all cores.`
- Test `performance_maps_to_thread_counts`: keep `Low,16→1`, `Balanced,16→8`, `High,16→16`, `Low,1→1` and
  `High,0→1`. Replace the two Balanced small-core rows with:
  - `Balanced,1→1`
  - `Balanced,2→1`
  - `Balanced,3→1`
  - `Balanced,4→2`
  - `Balanced,0→1`

### 2. `crates/core-engine/src/scan_pool.rs`
- `build(performance, cores)`: attach the `start_handler` that calls `platform::priority::enter_background()`
  **only when `performance == ScanPerformance::Low`**. Rayon boxes the handler, so this compiles:
  ```rust
  let mut builder = rayon::ThreadPoolBuilder::new()
      .num_threads(thread_count_for(performance, cores))
      .stack_size(DEFAULT_WORKER_THREAD_SIZE)
      .thread_name(|i| format!("clearvault-scan-{i}"));
  if performance == ScanPerformance::Low {
      builder = builder.start_handler(|_| {
          // Failure (old OS) only means this thread runs at normal priority.
          let _ = platform::priority::enter_background();
      });
  }
  builder.build()
  ```
- Add `static BACKGROUND: OnceLock<bool> = OnceLock::new();`. In `init`, when `POOL.set(pool)` succeeds, also
  `let _ = BACKGROUND.set(performance == ScanPerformance::Low);`. Add:
  ```rust
  /// Whether the scan pool runs in Windows background mode (Low); `None` when there is no pool.
  pub fn background() -> Option<bool> { POOL.get().and(BACKGROUND.get().copied()) }
  ```
  Why: once Balanced can be 1 thread, `scan_threads=1` in the log no longer tells Low apart from Balanced on a
  2–3 core server, which is the tester's kind of machine. The logged `performance=` is the current setting, and
  that may differ from the start-up setting if it changed without a restart. Recording what the pool was built
  with keeps the diagnostic log honest.
- Keep `init`, `threads`, `install`, the `OnceLock` and the start-up-only rule exactly as they are.
- Module doc (lines 1–4), suggested text: "The scan's own rayon pool, built once at start-up from the Performance
  setting. On Low its single thread runs in Windows background mode, so a scan never competes with people using a
  busy PC or file server. Balanced and High run at normal priority. Reports and the UI keep using rayon's global
  pool. A changed setting applies after a restart."
- `build` doc: "A pool of `thread_count_for(performance, cores)` threads, in background mode only for Low."
- Tests: keep `pool_size_and_thread_names` (cores = 8 → 1/4/8, unchanged) and `install_without_a_pool_runs_inline`.
  Add a Windows-only priority test:
  ```rust
  #[cfg(windows)]
  #[test]
  fn only_low_runs_in_background_mode() {
      use platform::PlatformError;
      let already = Err(PlatformError::Os { api: "SetThreadPriority", code: 400 });
      let low = build(ScanPerformance::Low, 8).unwrap();
      assert_eq!(low.install(platform::priority::enter_background), already);
      for p in [ScanPerformance::Balanced, ScanPerformance::High] {
          let pool = build(p, 8).unwrap();
          assert_eq!(pool.install(platform::priority::enter_background), Ok(()));
      }
  }
  ```
  How it works: 400 = `ERROR_THREAD_MODE_ALREADY_BACKGROUND`, so the call fails only on a thread already in
  background mode. `priority.rs` already asserts 400 (PHASE6_CHUNKS C7 wrongly says 402; ignore it). The Balanced
  and High pools here are throwaway, so moving one of their threads into background mode is harmless.
  `platform::PlatformError` is the export path. `unwrap` is fine in tests (`clippy.toml` has
  `allow-unwrap-in-tests = true`).

### 3. `crates/platform/src/priority.rs`
- Doc comment only. Module doc line 4–5: "...so the scan pool calls this from each of its worker threads as they
  start, on the Low setting only." No code change. Keep its test.

### 4. `src-tauri/src/events.rs` + callers
- `format_scan_start(kinds, performance, threads: Option<usize>, background: Option<bool>)`. Append
  ` scan_priority={}` after `scan_threads=`, with `background` / `normal` / `none` for
  `Some(true)` / `Some(false)` / `None`. `scan_start` gets the same extra parameter.
- `src-tauri/src/commands/scan.rs` (~line 456): pass `core_engine::scan_pool::background()`.
- `src-tauri/src/logging.rs` test (~line 214): pass `Some(false)`. Nothing asserts on the `scan_threads` text
  today. If the Sonnet builder finds an assert, update it.
- `events.rs` has no test module yet. Add a small `#[cfg(test)] mod tests` with one test:
  - `format_scan_start(RootKinds::default(), Balanced, Some(4), Some(false))` contains
    `scan_threads=4 scan_priority=normal`.
  - `(…, Low, Some(1), Some(true))` contains `scan_priority=background`.
  - `(…, None, None)` contains `scan_threads=none scan_priority=none`.

### 5. `src-tauri/src/commands/scan.rs` comment (~line 489)
- Replace "Scanning runs at background priority; the save below runs on this normal-priority thread." with
  "Scanning runs in the scan pool (background mode only on Low); the save below runs on this normal-priority
  thread."

### 6. `src-tauri/src/lib.rs`
- No change. The `scan_pool::init(settings.performance)` call and its "applies on next start" comment stay.

## Panic boundary (no change needed; confirm only)
- `run_scan_checked` wraps `scanner.scan_detailed` in `catch_unwind` (`completion.rs` ~330). That call sits
  inside the `scan_pool::install` closure, so an engine panic becomes `ScanEnd::Failed{Crashed}` on the pool thread.
- If anything else in the closure panics, `pool.install` re-raises it on the std worker thread. `WorkerGuard`
  then publishes `crashed`, and `KeepAwake` is released during the unwind.
- The only per-thread code is Low's `start_handler`. It ignores a `Result` and cannot panic.
- This chunk does not touch `install`.

## UI and user-facing text: no change
- `ui/app/settings_scan_performance.html` (and the same cards in the other 4 settings pages): "Low: Uses one
  reading thread. Best for servers that people are using." / "Balanced: Balances scanning speed and system
  performance." / "High: Prioritises scanning speed. May use more system resources." All three are still true.
  None of them mentions background mode, priority or thread counts beyond Low's "one reading thread".
- `ui/app/wire/settings.js`: the restart toast is unchanged.
- PRD 10.3 (no thread counts in the UI), `docs/INSTALL.md`: nothing to change.

## Docs (short dated notes; do not rewrite history)
Add `> **Changed (beta 3, BETA3_C1):** ...` lines:
- `docs/plan/PHASE6_CHUNKS.md`, under the C7 heading: "Background mode now applies to Low only. Balanced and
  High run at normal priority. Balanced minimum is 1 thread. The 402 in the Haiku check should read 400."
- `docs/plan/PHASE6_PLAN.md` line 7 and the C7 row (line 22): "background priority on Low only."
- `docs/plan/PRODUCTION_PLAN.md` 6.E point (1): "only Low runs in background mode; Balanced and High run at
  normal priority."
- `docs/plan/IMPLEMENTATION_PLAN.md` line 78 (stale: says Low = 2, per-scan pool). Replace the last sentence
  with: "Pool built once at start-up (applies after restart). Low = 1 thread in Windows background mode,
  Balanced = half the logical cores (minimum 1), High = all cores; Balanced and High at normal priority." Keep
  the czkawka/`set_number_of_threads` warning.
- `crates/domain/src/lib.rs` `ScanPerformance` doc: unchanged. It is still correct enough, so leave it.

## Do not
- Raise any thread above normal priority, or change the process priority class.
- Build a pool per scan, or rebuild the pool when settings are saved.
- Touch rayon's global pool, reporting, `query_groups` or czkawka (no `set_number_of_threads`).
- Put background mode on the std scan worker or on Tauri threads.
- Add a UI setting, new UI text or a new settings field.
- Put timing asserts in any `#[test]` (risk P8 in PHASE6_CHUNKS).
- Use `unwrap`/`expect` in non-test code (workspace lint denies them).
- Commit the timing folder or any timing output.

## Edge cases
- 1-core or 2–3-core PC on Balanced: 1 thread at normal priority. On 2–3 cores the log will show
  `performance=balanced scan_threads=1 scan_priority=normal`.
- `enter_background` fails on Low (old OS): the thread runs at normal priority and the scan still works, as before.
- The pool cannot be built: `threads()` and `background()` are `None`, so the log shows
  `scan_threads=none scan_priority=none`, and the scan runs inline (as before).
- Settings changed without a restart: the pool keeps the start-up setting. `scan_priority` in the log shows what
  the pool really does.
- High on a busy server: normal priority means it competes with users. That is accepted; users who need
  gentleness choose Low.

## Verify (Haiku)
Run from the repo root. Each command must succeed.
1. `cargo fmt --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test --release -p core-engine` → includes `performance_maps_to_thread_counts`,
   `pool_size_and_thread_names` and `only_low_runs_in_background_mode`, all ok.
4. `cargo test --release -p platform priority` → ok.
5. `cargo test --release -p clearvault-ca` → ok (covers the new events test and the logging test that calls `scan_start`).
6. `grep -rn "enter_background" crates src-tauri --include=*.rs`. The expected output: the definition and test in
   `priority.rs`, one call inside the `if performance == ScanPerformance::Low` block in `scan_pool.rs`, and the
   new test. No other callers.
7. `grep -rn "max(2)" crates/core-engine/src/params.rs` → no output.

## Timing check (before/after, honest and small)

**What it is.** A dev-only example, `crates/core-engine/examples/scan_timing.rs`. It scans one real folder with the
real engine (`CzkawkaEngineAdapter`) inside a fresh rayon pool. The thread count is the **same** in every run, and
only the priority changes: background mode (the old behaviour) or normal (the new Balanced/High). Comparing Low
against Balanced would mix up thread count and priority, so don't.

**Build (Sonnet).** Roughly 80 lines:
- First lines: `//! Usage: cargo run --release -p core-engine --example scan_timing -- <folder> [--threads N] [--busy]`
  and `#![allow(clippy::unwrap_used, clippy::expect_used)] // dev code only`, as in `reporting/examples/sample.rs`.
- Pool per run: `rayon::ThreadPoolBuilder::new().num_threads(n).stack_size(czkawka_core::common::consts::DEFAULT_WORKER_THREAD_SIZE)`,
  plus `.start_handler(|_| { let _ = platform::priority::enter_background(); })` for the background runs only.
  `n` defaults to `core_engine::thread_count_for(ScanPerformance::Balanced, cores)`.
- Config: `ScanConfig { roots: vec![folder], excluded_folders: vec![], use_built_in_protections: false,
  performance: ScanPerformance::Balanced }`. This is how `tests/lifecycle.rs` builds it. Canonicalise the folder
  path first, the same way lifecycle/logging tests pass a plain absolute path.
- Run: `pool.install(|| CzkawkaEngineAdapter::new().scan_detailed(&config, Arc::new(AtomicBool::new(false)), &on_progress))`.
  `on_progress` feeds each `ScanProgress` through `core_engine::progress::StepTracker` (behind a `Mutex`) and
  records the `Instant` when `view.step` first reaches 3 and first reaches 5. If step 5 never shows, use the scan's
  end time.
- Print one line per run: `run=<i> mode=<normal|background> threads=<n> total_ms=… steps1_2_ms=… steps3_4_ms=…`.
  Print `n/a` when step 3 never appeared, which means no same-size files and the folder is useless for this check.
- Order: 1 warm-up run (printed as `warmup`, not counted), then normal, background, normal, background. At the
  end print the median `steps3_4_ms` for each mode. **No asserts.**
- `--busy`: before the runs, start one normal-priority thread per logical core that spins (`loop { black_box(..) }`
  with an `AtomicBool` stop flag), and stop them at the end. This imitates someone using the PC, which is where
  background mode should hurt most.

**Folder (Haiku).** Use a real folder outside the repo of about 2–5 GB with real same-size duplicates. Good
choices are a copy of the user's Downloads or Documents, or this generated one:
```powershell
$d = "C:\cv-timing"; New-Item -ItemType Directory -Force $d | Out-Null
$rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
1..60 | ForEach-Object {
  $b = New-Object byte[] (25MB); $rng.GetBytes($b)
  [IO.File]::WriteAllBytes("$d\f$_.bin", $b); [IO.File]::WriteAllBytes("$d\f$_-copy.bin", $b)
}
```
That gives about 3 GB in 120 files, all one size, 60 duplicate pairs. Steps 3–4 hash everything. Delete
`C:\cv-timing` afterwards.

**Run (Haiku).**
1. `cargo run --release -p core-engine --example scan_timing -- C:\cv-timing`
2. `cargo run --release -p core-engine --example scan_timing -- C:\cv-timing --busy`
3. Report both outputs verbatim and the two medians per command. Optionally repeat with `--threads 1` to see the
   single-thread case.

**What it can and can't prove.**
- **Can:** whether background mode alone slows steps 3–4 on this PC at the same thread count, for CPU and
  warm-cache reads. With `--busy` it also shows how badly background threads starve while other work runs. If
  background is clearly slower (especially with `--busy`), the hypothesis is supported.
- **Can't:** after the warm-up the files sit in the Windows file cache, so these runs mostly measure hashing and
  CPU scheduling, not disk I/O priority. The tester's real disk, network share and cold cache are not
  reproduced. On an idle PC with a warm cache, a **small** difference is expected and does **not** disprove the
  hypothesis, because Very Low I/O priority matters most for cold reads from a busy disk. A folder larger than RAM
  would force cold reads but is impractical. Flushing the standby list (Sysinternals RAMMap → Empty → Empty
  Standby List, if the user has it) before each run gives cold numbers. That is optional and done by the user,
  not Haiku.
- **Real confirmation (user/tester):** turn on Diagnostic Logging and scan the same folder on 0.9.x and then on
  this build (Balanced, after a restart). Compare the `scan stage` lines' `elapsed_ms` for steps 3–5. The new
  build's `scan start` line should show `scan_priority=normal`.
