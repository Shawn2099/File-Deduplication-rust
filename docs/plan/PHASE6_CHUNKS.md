# Phase 6: chunk specs (C6–C16) and review of C1–C4

Planned by Opus on 2026-12-07 on branch `feat/p6-hardening` (HEAD a58a5dc, with C5 and C17 still in
progress in the working tree). Companion to `PHASE6_PLAN.md`. One chunk = one commit, built by Sonnet,
checked by Haiku. Every brief below is meant to be read on its own.

Rules for every chunk (from `AGENTS.md`, `PRODUCTION_PLAN.md` and the user):
- The app never deletes, moves, renames, opens or runs user files.
- Logs, crash notes and the log ZIP never contain file names or paths, even with logging on.
- Keep it simple: no feature beyond the brief, no new framework, no refactor of code the chunk does not need.
- The Stitch HTML pages stay (all 39, including the 14 design-only `dialog_*`/`state_*` pages and
  `main_application_menu.html`, which no page links to).
- Rust builds are serialised (one target dir, little disk). Use `cargo check`/`clippy` while working and
  `cargo test --release -p <crate>` for tests. No debug `target` folder unless a brief says so.
- `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings` pass at the end of every
  Rust chunk.
- Commit messages: `Phase 6 C<n>: <what>` plus the attribution lines.

---

## 1. Big-picture review of C1–C4

Only real problems. Each has an owner chunk.

| # | Problem | Fix (owner) |
|---|---|---|
| P1 | **Two derivations of the logs folder.** `panic::logs_dir()` builds `%APPDATA%\com.innovizta.clearvault-ca\logs` from the `APPDATA` variable and a copied `IDENTIFIER` constant; `open_logs_folder` uses Tauri's `app_data_dir()/logs` (the RoamingAppData known folder); C5's `logging.rs` uses `panic::logs_dir()`. They match today, but they can drift (identifier change, `APPDATA` missing or changed). | Treat `panic::logs_dir()` as the only source. C6 changes `open_logs_folder` to use it and gives `export_diagnostic_logs` the same folder. Add a unit test that `IDENTIFIER` equals the `identifier` in `tauri.conf.json` (read the file with `include_str!`) (C6). |
| P2 | **(Decided 2026-12-07: everything Local, C6b.) Everything lived in Roaming AppData**: snapshot DB (can be large for 200k files), logs and crash notes. On domain networks with roaming profiles (the client's file servers and domain controllers) this data is copied at every log-on and log-off. ProgramData holds only the licence and trial data (Phase 7). | **User decision** (section 4). Cheapest option: logs and crash notes move to `%LOCALAPPDATA%\com.innovizta.clearvault-ca\logs` (that is Tauri's `app_log_dir()`). It is a one-line change in `logs_dir()`, nothing to migrate, best done while C5 is open. Moving the snapshot needs a migration, so leave it for later. |
| P3 | **Redaction still lets parts of file names through.** C4 only hides words that contain `/` or `\`. C5 (in progress) adds a `name.ext` rule, but `"Report Q1.xlsx"` still leaves `Report`, names without an extension stay, and Debug output (`{:?}` of a `PathBuf` or `String`) puts the whole name in double quotes. | Add one rule to `redact()`: **any double-quoted span becomes `"<text>"`** (Rust Debug always quotes strings and paths). Add a test for `"Report Q1.xlsx"` and `"Invoice March"`. Fold this into C5 if it is still open, otherwise C6. Accept that bare multi-word names printed with Display and no extension can still get through. Code must never log names, and C8 adds a grep check for that. |
| P4 | **A panic in a sync command kills the app.** Tauri runs commands that are not `async` on the main thread. A panic there unwinds into the WebView2 callback and the process aborts. The window just disappears: the crash note is written, but no message box appears. Phase exit criterion: "an injected panic never kills the window". The 9 sync commands are `app_version`, `open_logs_folder`, `get_licence_info`, `create_activation_request`, `cancel_scan`, `scan_status` (polled all the time), `get_settings`, `save_settings` and `get_protection_state`. | C8: mark each one `#[tauri::command(async)]` so it runs on the async runtime, where a panic only ends that one call. No change to signatures or behaviour. |
| P5 | **The panic hook also fires for caught panics** (scan worker `catch_unwind` in `completion.rs`, `post_check`, `platform::power`, and `apply_performance`'s guard around czkawka's `set_number_of_threads`). That is fine and useful: a crashed scan leaves a note. But several rayon threads that panic at once can write notes with the same millisecond stamp, so one overwrites another. | Minor. No change needed. C7 removes `apply_performance`, so no expected panic is left. |
| P6 | **The scan worker's panic boundary must survive C7.** The scan will run inside `ThreadPool::install`. `run_scan_checked`'s `catch_unwind` must stay **inside** the closure passed to `install`, and the closure must wrap the whole of `run_scan_checked`. Otherwise `post_check` runs in the normal-priority global pool. | Written into C7. |
| P7 | **C3 left the search text unbounded.** WP 6.B says "bounded strings". `query_groups.search` has no length cap. The other inputs (roots ≤ 64 and ≤ 32,767 characters, `check_locations` ≤ 64, excluded folders ≤ 500, licence key/org) are covered. | C8 adds a cap of 1,000 characters on `query.search` (returns `invalid_input`). |
| P8 | **C2's timing asserts run in debug `cargo test --workspace`** (phase-end run) and on the slow 2-core Server 2016 box, where the < 1 s limits can fail for reasons that have nothing to do with the code. | C8: wrap the timing asserts in `if !cfg!(debug_assertions)` (the counts and results are still checked). |
| P9 | **Backtraces in shipped crash notes will mostly be `<unknown>`.** Release builds ship without PDBs, so function names cannot be resolved. The `Location: file:line` line is the useful part. | No code change. Keep the PDB of every release build with the release artefacts (not in the MSI) for support. Note for the release checklist. |
| P10 | **`fatal::show` only covers `build()` errors.** A panic on the main thread before `build()` (for example in `OfflineLicenseManager::system()`) or later in `run` also ends silently. | Once P4 is done the main thread runs very little of our code. Accept it; no extra machinery. |

What fits together and needs nothing: C1's message box (setup errors reach `build()` as `Err` in Tauri 2,
so a `store::init` failure also shows the box); C3's limits match `check_locations`; C4's 20-note pruning
only touches `crash-*.txt`, and C5's `max_log_files(7)` only touches `clearvault.*.log`, so they never
delete each other's files; `panic = "unwind"` is the default (no profile overrides it).

---

## 2. Build order and parallel groups

```
running now:  C5 (src-tauri/*, core-engine/completion.rs, licensing, Cargo files)   C17 (crates/reporting)

Track U (ui/ only, may start now):   C6.ui -> C7.ui -> C9 -> C10 -> C11 -> C12
Track R (Rust, after C5 commits):    C6.rust -> C7.rust -> C8 (also after C17) -> C15 -> C14
Then (after C12 and C14):            C13 -> C16 (C16 also after C17)
```

Parallel-safe (no file is owned by two of them at the same time):
- **Group A, now:** Track U ∥ C5 ∥ C17. Track U touches only `ui/`, while C5 and C17 touch no `ui/` file.
- **Group B:** Track U ∥ Track R. C6 and C7 are each split into a `.ui` commit (Track U) and a `.rust`
  commit (Track R) so that the two tracks never edit the same file.
- **Group C:** C15 ∥ C14 ∥ C13 for edits (C15: `main.rs`, `crates/platform`, `wix/programdata.wxs`; C14:
  `src-tauri/build.rs`, `capabilities/default.json`; C13: `tauri.conf.json` only). Their Rust builds still
  run one at a time.
- **Not parallel:** C8 with any other Rust chunk (it touches every crate); C13 with C16 (both edit
  `tauri.conf.json`); C16 with Track U (About page).

---

## 3. Chunk briefs

### C6 — Log ZIP export from Settings

**Goal.** "Export Logs" in Settings > Diagnostics saves a ZIP of the diagnostic logs and crash notes
for support. Every entry is redacted. Nothing else from the data folder goes in.

**C6.ui (Track U, `ui/app/wire/settings.js` only).**
- In the `window.showToast` wrapper (around line 166), the branch for
  `"Diagnostic logs exported to ZIP for support"` currently shows "not available in this preview". Replace it with:
  `cv.invoke("export_diagnostic_logs").then((saved) => { if (saved) originalToast("Logs saved as a ZIP file."); }).catch((e) => originalToast(String(e)));`
- Keep the string-matching wrapper as it is. C12 keeps the page's `showToast('…')` call text the same, so this
  keeps working. Do not show the saved path in the toast.

**C6.rust (Track R, after C5 is committed).** Files: `src-tauri/src/commands/diagnostics.rs`,
`src-tauri/Cargo.toml`, `src-tauri/src/error.rs`, `src-tauri/src/panic.rs` (only P1/P3 if still open).
- Dependency: `zip` latest, `default-features = false, features = ["deflate"]`. Run `cargo deny check licenses`
  and expect it to pass.
- `pub fn build_log_zip(logs_dir: &Path, version: &str) -> std::io::Result<Vec<u8>>` (pure, testable):
  - Reads only regular files in `logs_dir` (not subfolders) whose name matches `clearvault.*.log` (C5's daily
    files) or `crash-*.txt` (C4).
  - Runs every file's text (`String::from_utf8_lossy`) through `panic::redact()` **again**. That protects older
    files written before the redaction rules were finished.
  - Entry name = the bare file name. Add `README.txt`: `ClearVault CA <version> diagnostic logs. File names and
    paths are removed.`
  - Builds the ZIP in memory with deflate (logs are small: 7 days plus 20 notes). Skips unreadable files silently.
- `export_diagnostic_logs` (already registered, now a stub; keep it `async`):
  1. Ask where to save: `spawn_blocking` save dialog, the same pattern as `report.rs` lines 66–75. Title
     "Save diagnostic logs", file name `ClearVault_Logs.zip`, filter `ZIP file`/`zip`. Cancel → `Ok(None)`.
  2. Refuse a target that is a file in the current results. Reuse the same `contains_path` check as
     `export_report`, so a duplicate file is never overwritten.
  3. `state::write_atomic(target, &bytes)`. Error → `IpcError::internal(MSG_EXPORT_LOGS_FAILED)`, new const
     `"Could not save the logs. Please choose another folder."`.
  4. Return `Ok(Some(path_string))`. Never log the target path. Log only `tracing::info!("log zip exported")`.
- `open_logs_folder`: use `panic::logs_dir()` instead of `data_dir()/logs` (P1).
- P1 test: `IDENTIFIER == identifier in include_str!("../tauri.conf.json")` (parse with `serde_json`).

**Edge cases.** No logs folder yet → ZIP with only `README.txt` (still useful to support). A log file locked by
the appender is read with a normal shared read, which works on Windows. Target on a read-only or full disk → error
message, no partial file (write_atomic).

**Do not.** Include `settings.json`, `scan_in_progress` (it holds root paths), the snapshot, the licence or any
other file. Add a size cap, a progress bar or an "open ZIP" button. Add a new command.

**Haiku check.**
`cargo test --release -p clearvault-ca log_zip` → `test result: ok.` with at least 1 test. The test (write it in
`diagnostics.rs`) creates a temp logs dir with `clearvault.2026-12-01.log` containing
`failed on C:\Users\a\secret.pdf and "Q1 Report.xlsx"`, `crash-20261201-101010-000.txt`, `settings.json`
and `other.txt`. It asserts that the ZIP has exactly the entries `README.txt`,
`clearvault.2026-12-01.log` and `crash-20261201-101010-000.txt`, that no entry name contains `\`, `/` or `:`,
and that no entry's text contains `:\`, `secret` or `Q1 Report`.
Also: `cargo test --release -p clearvault-ca identifier` → ok.
**Manual (user).** Settings > Diagnostics > Export Logs → save → open the ZIP in Explorer and check that you see
no file names or paths.

---

### C7 — Background scan pool

> **Changed (beta 3, BETA3_C1):** Background mode now applies to Low only. Balanced and High run at normal priority. Balanced minimum is 1 thread. The 402 in the Haiku check should read 400.

**Goal.** Scans run in their own rayon pool. The pool is built once at start-up, its threads run in Windows
background mode, and its size comes from the Performance setting (Low = 1 thread). Reports and the UI keep using
the normal-priority global pool, so they are not slowed down. A changed setting applies after a restart (user
decision 2.N).

**C7.ui (Track U; `settings.html`, `settings_appearance.html`, `settings_diagnostics.html`,
`settings_report_preferences.html`, `settings_scan_performance.html`, the same edit in all 5).**
- Low card text (around line 372): `Uses one reading thread. Best for servers that people are using.`
- Under the three performance cards, add one static line in the existing style
  (`font-body text-body-sm text-light-on-surface-variant`):
  `Changes to scan performance apply after you restart ClearVault CA.`
- HTML text only. No JS, no new classes beyond those already used on the page (C9's content scan will pick them up).

**C7.rust (Track R, after C6.rust).**
Files: `crates/platform/src/priority.rs` (new) + `lib.rs` + `Cargo.toml` features;
`crates/core-engine/src/scan_pool.rs` (new) + `lib.rs` + `params.rs`; `src-tauri/src/lib.rs` (setup);
`src-tauri/src/commands/scan.rs` (worker).
1. `platform::priority::enter_background() -> platform::Result<()>`: `SetThreadPriority(GetCurrentThread(),
   THREAD_MODE_BACKGROUND_BEGIN)`; on failure `Err(Os { api: "SetThreadPriority", code: GetLastError })`.
   Non-Windows: `Err(Unsupported)`. Add the `windows` feature it needs (`Win32_System_Threading`) if missing.
   *Why per thread:* background mode can only be set on the calling thread, and it lowers CPU, I/O **and**
   memory priority, so users of the file server come first and their cached files stay in memory.
2. `params::thread_count_for`: Low → **1** (was 2). Balanced and High unchanged. Update its unit test.
3. `core_engine::scan_pool`:
   - `pub fn build(performance, cores) -> Result<rayon::ThreadPool, rayon::ThreadPoolBuildError>`:
     `ThreadPoolBuilder::new().num_threads(thread_count_for(..)).stack_size(<czkawka DEFAULT_WORKER_THREAD_SIZE>)
     .thread_name(|i| format!("clearvault-scan-{i}")).start_handler(|_| { let _ = platform::priority::enter_background(); })`.
     Find the stack-size constant in the czkawka 12.0.2 source in `~/.cargo/registry`; do not guess its path.
   - `static POOL: OnceLock<rayon::ThreadPool>`; `pub fn init(performance)` builds once. If building fails,
     write `tracing::warn!` and leave it empty.
   - `pub fn install<R: Send>(op: impl FnOnce() -> R + Send) -> R`: `POOL.get()` → `pool.install(op)`, else
     `op()` (fallback: runs at normal priority, never fails a scan).
4. Remove `apply_performance`, its `Once` and the `set_number_of_threads` call (czkawka 12.0.2 only calls
   `get_number_of_threads` inside `set_number_of_threads`; confirm with a grep of its source before deleting).
   Update the `lib.rs` re-export and the comment at the top of `params.rs`.
5. `src-tauri/src/lib.rs` setup: replace the `apply_performance` line with
   `core_engine::scan_pool::init(load_settings(app.handle()).performance)`. Keep the comment that the setting
   applies at the next start.
6. `commands/scan.rs` worker thread: keep `KeepAwake` and `WorkerGuard` on the std worker thread (it stays alive,
   blocked in `install`, so the sleep block holds). Wrap **only** the `run_scan_checked(...)` call:
   `let end = core_engine::scan_pool::install(|| run_scan_checked(...));`. Everything rayon does inside
   (czkawka traversal, prehash, full hash, `post_check`) then runs in the scan pool (P6). If the compiler
   complains about `Send`, borrow what is needed before the closure. Do not clone big data.

**Interactions.** Reports (`reporting`, Excel and PDF) and `query_groups` never call `install`, so they run at
normal priority in the global pool, which rayon builds lazily with all cores (user decision: reports not slowed).
C8 will deny `unwrap`/`expect`, so write none. The single-instance plugin is unaffected.

**Edge cases.** One-core PC: Balanced = 2 threads (unchanged rule). `enter_background` fails (old OS, already in
background mode) → the scan still runs. Settings changed during a run → no effect until restart.

**Do not.** Build a pool per scan. Change Balanced/High. Touch czkawka. Add a priority setting in the UI.
Put background mode on the std worker or Tauri threads.

**Haiku check.**
- `cargo test --release -p platform priority` → ok. Test: on a new `std::thread`, the first `enter_background()`
  is `Ok`, and a second call returns `Err(Os{code: 402, ..})` (ERROR_THREAD_MODE_ALREADY_BACKGROUND), which
  proves the mode was set.
- `cargo test --release -p core-engine scan_pool` → ok. Test: `build(Low, 8)` →
  `pool.install(rayon::current_num_threads) == 1` and the thread name inside starts with `clearvault-scan-`;
  `build(Balanced, 8)` → 4; `build(High, 8)` → 8.
- `grep -rn "apply_performance\|set_number_of_threads" crates src-tauri --include=*.rs` → no output.
**Manual (user).** Settings → Low → restart → scan a big folder. In Task Manager > Details (add the "Base priority"
column, or use Resource Monitor > Disk, "Priority" = Background) the scan threads show Background/Low. Export a PDF
right after: same speed as before.

---

### C8 — Deny `unwrap`/`expect` outside tests (plus P4, P7, P8)

**Goal.** No production code can panic through `unwrap`/`expect`. Command panics no longer kill the app. Strings
from the UI are bounded.

**Files.** Root `Cargo.toml`, every member `Cargo.toml`, new root `clippy.toml`, all crates' `src/`,
`crates/core-engine/tests/*.rs`, `crates/storage/src/tests.rs`, `src-tauri/src/commands/*.rs`, `panic.rs` (only
if needed). Runs alone among Rust chunks (after C5, C17, C6.rust, C7.rust).

1. Root `Cargo.toml`:
   ```toml
   [workspace.lints.clippy]
   unwrap_used = "deny"
   expect_used = "deny"
   ```
   Add `[lints] workspace = true` to **every** member, including `keygen-cli` (the client runs it) and
   `src-tauri`.
2. `clippy.toml`: `allow-unwrap-in-tests = true` and `allow-expect-in-tests = true`.
   Integration test files (`crates/*/tests/*.rs`) and the dev-only `testkit` crate: put
   `#![allow(clippy::unwrap_used, clippy::expect_used)]` at the top. Their helper functions are not inside
   `#[cfg(test)]` items, so clippy would still flag them.
3. Fix every hit with the smallest change that keeps behaviour:
   - Mutex lock → `.lock().unwrap_or_else(|e| e.into_inner())` (already the project pattern).
   - Option or Result where a fallback exists → `let … else { return …/continue }`, `unwrap_or`, or `?` with the
     existing error type.
   - A real invariant (a constant parse, a compile-time-checked value) → keep it, put
     `#[allow(clippy::expect_used)] // reason: …` on the smallest item, and list each one in the commit message
     (aim for ≤ 5).
   - Build scripts: `if let Err(e) = … { panic!("…{e}") }` is fine (a panic is not an `unwrap`).
   Do not change error messages, IPC codes or public signatures.
4. **P4:** change the 9 sync commands to `#[tauri::command(async)]`: `app_version`, `open_logs_folder`,
   `get_licence_info`, `create_activation_request`, `cancel_scan`, `scan_status`, `get_settings`,
   `save_settings`, `get_protection_state`. Body and signature stay the same. If `State<'_, …>` will not compile
   with `(async)`, take `AppHandle` and call `app.state::<…>()` inside.
5. **P7:** `results.rs::query_groups`: `query.search.chars().count() > 1000` → `IpcError::new(InvalidInput,
   "The search text is too long.")`. Unit test at 1,000 / 1,001.
6. **P8:** in `crates/storage/src/tests.rs` (the 20k and 200k tests), wrap only the timing `assert!`s in
   `if !cfg!(debug_assertions) { … }`.

**Do not.** Deny `panic!`, `unreachable!` or indexing (out of scope). Rewrite modules. Add `anyhow`. Touch
`ui/`.

**Haiku check.**
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0, no warnings.
- `for f in crates/*/Cargo.toml src-tauri/Cargo.toml; do grep -A1 "^\[lints\]" $f | grep -q "workspace = true" || echo "MISSING $f"; done` → no output.
- `grep -rn "allow(clippy::\(unwrap\|expect\)_used)" crates/*/src src-tauri/src` → only the items listed in the
  commit message.
- `grep -n "tauri::command\]$" -A1 src-tauri/src/commands/*.rs | grep "pub fn"` → no output (every non-async fn
  now has `(async)`).
- `cargo test --release -p clearvault-ca` and `-p storage` → ok.
**Manual.** None.

---

### C9 — Compiled Tailwind CSS replaces the Play script

**Goal.** Every page loads one committed, compiled `ui/app/vendor/tailwind.css` (Tailwind 3.4.17). The
in-browser Play script and the 39 inline configs are gone. This is the first step toward a CSP without
`unsafe-inline`.

**Facts checked.** `vendor/tailwind.js` is the Play CDN, v3.4.17, with no plugins. All 39 inline
`<script id="tailwind-config">` blocks are byte-identical (`darkMode: 'class'`, theme.extend with colors,
borderRadius, spacing, fontFamily, fontSize, transition*). No page uses `dark:` classes.
**The Play script appends its `<style>` at the end of `<head>`** (`document.head.append`), so today Tailwind
utilities come *after* `material-symbols.css`, `app.css` and the page `<style>`. Example: an icon's
`text-[13px]` beats `.material-symbols-outlined { font-size: 24px }` only because of that order.

**Files.** `ui/package.json`, `ui/package-lock.json`, `ui/tailwind.config.js` (new), `ui/tailwind.input.css`
(new), `ui/app/vendor/tailwind.css` (new, committed), `ui/app/vendor/tailwind.js` (delete), all 39
`ui/app/*.html`.

1. `ui/package.json`: devDependency `"tailwindcss": "3.4.17"` (exact) and the script
   `"build:css": "tailwindcss -c tailwind.config.js -i tailwind.input.css -o app/vendor/tailwind.css --minify"`.
   Then `npm install`.
2. `ui/tailwind.config.js`: `module.exports = { content: [...], darkMode: 'class', theme: <copied exactly from the inline config> }`.
   Content globs:
   `["./app/*.html", "./app/app.js", "./app/wire/**/*.js", "./app/js/**/*.js"]`.
   `app/js/` does not exist yet (C10 creates it). It is listed now so classes inside the page scripts keep being
   found after they move. **Never** include `app/vendor/**`.
   Classes built in JS strings are found because Tailwind scans plain text (`classList.add('translate-x-5')`,
   template literals in `wire/results.js`, `ICONS` colour strings). The only dynamic pieces are
   `${cls}`/`${g.iconColor}`, which take whole class names from literals that are in the scanned files. So no
   safelist is needed. If a check finds a class missing, add the literal string; do not add a safelist.
3. `ui/tailwind.input.css`: `@tailwind base; @tailwind components; @tailwind utilities;` (same layers as Play).
4. Run `npm run build:css` (in `ui/`). Keep the `/*! tailwindcss v3.4.17 | MIT License … */` banner (`--minify`
   keeps `/*!` comments; C16 relies on it).
5. Each HTML page: delete `<script src="vendor/tailwind.js"></script>` and the whole
   `<script id="tailwind-config">…</script>` block. Add
   `<link href="vendor/tailwind.css" rel="stylesheet">` as the **last element in `<head>`**, after the page's
   `<style>…</style>` (or after `app.css` if there is no style block). This keeps today's cascade order. Do the
   edit with a small one-off script (in the scratchpad, not committed), the same edit on all 39 pages.
   `index.html` has neither block and needs no Tailwind link.
6. Delete `ui/app/vendor/tailwind.js`.

**Edge cases.** `bottom-13` stays in `app.css` (not in Tailwind 3). Arbitrary values (`text-[13px]`,
`[overflow-wrap:anywhere]`, `bg-light-surface-variant/40`, `-translate-x-1/2`) work with JIT. Line endings: Git
may turn LF into CRLF; `git diff` ignores that.

**Do not.** Upgrade to Tailwind 4. Minify or rename other files. Add PostCSS or autoprefixer configs. Change
any class in the HTML. Move the `<style>` blocks (that is C11).

**Haiku check.**
1. `grep -rln "tailwind.js\|tailwind-config\|globalThis.tailwind" ui/app` → no output.
2. `cd ui && npm run build:css && git diff --exit-code -- app/vendor/tailwind.css` → exit 0 (the rebuild changes
   nothing; run this after the commit).
3. `node -e "const c=require('fs').readFileSync('ui/app/vendor/tailwind.css','utf8');for(const s of ['.text-\\\\[13px\\\\]','.translate-x-5','.bg-light-surface-variant\\\\/40','.duration-state-change','.font-body'])console.log(s,c.includes(s))"`
   → every line `true`.
4. Link order: `node -e "const fs=require('fs');let bad=0;for(const f of fs.readdirSync('ui/app').filter(f=>f.endsWith('.html')&&f!=='index.html')){const h=fs.readFileSync('ui/app/'+f,'utf8');const head=h.slice(0,h.indexOf('</head>'));const i=head.indexOf('vendor/tailwind.css');if(i<0||head.slice(i).includes('<link href=\"app.css')||head.slice(i).includes('<style')){bad++;console.log('BAD',f)}}console.log('bad',bad)"`
   → `bad 0`.
5. Screenshots (semi-automated). Before C9, and again after it, run headless Edge on the 10 main pages
   (`trial_welcome start_scan scan_progress scan_results scan_history settings licence_management activate_lifetime_licence offline_activation about_clearvault`):
   `"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe" --headless --disable-gpu --window-size=1240,820 --virtual-time-budget=3000 --screenshot=<scratch>\<before|after>\<page>.png "file:///<repo>/ui/app/<page>.html"`.
   Compare each pair with Python+Pillow if it is installed (`ImageChops.difference(...).getbbox()`; report `None` =
   identical) and otherwise list both folders for the user. Expected: identical, or tiny differences only.
**Manual (user).** Look through the before/after screenshot pairs.

---

### C10 — Inline page scripts → files

**Goal.** No `<script>` without `src`. Each page's script moves out unchanged.

**Facts.** After C9, 15 pages have exactly one inline `<script>` (the page logic): `start_scan`, `scan_progress`,
`scan_results`, `scan_history`, `trial_welcome`, `trial_exhausted`, `about_clearvault`, `licence_management`,
`activate_lifetime_licence`, `offline_activation`, and the 5 settings pages (byte-identical scripts). The other
pages have none after C9.

**Files.** New `ui/app/js/<page>.js` for the 10 distinct pages, plus **one** `ui/app/js/settings.js` shared by the
5 settings pages. Those 15 HTML files.

**Rules.**
- Move the script text **verbatim** (it was never HTML-decoded, so it is safe as-is), byte for byte between the
  tags, and keep the original indentation.
- Replace the block with `<script src="js/<page>.js"></script>` **at the same position**. Do not add
  `defer`, `async` or `type="module"`. They must stay classic scripts, for two reasons:
  1. Load order stays page script → `app.js` → `wire/*.js`. Wire files override page functions
     (`window.renderGroups = …`) and read the page's top-level `const DUPLICATE_GROUPS`.
  2. Top-level `function` declarations stay `window` globals, and top-level `const`/`let` stay in the shared
     global scope that later classic scripts can see. A module or an IIFE wrapper would break both.
- The C9 content glob `./app/js/**/*.js` already covers the new files. Rebuild the CSS and confirm there is no diff
  (if there is one, a class was being picked up only from HTML: commit the new CSS too).

**Do not.** Edit the moved code (C12 handles its `onclick` strings). Merge `scan_results` and `scan_history`
(they differ). Lint or reformat the code.

**Haiku check.**
1. `grep -nE "<script(\s[^>]*)?>" ui/app/*.html | grep -v 'src="'` → no output.
2. `ls ui/app/js` → 11 files.
3. Every `js/*.js` file is referenced:
   `for f in ui/app/js/*.js; do b=$(basename $f); grep -l "js/$b" ui/app/*.html >/dev/null || echo "UNUSED $b"; done` → no output.
4. `cd ui && npm run build:css && git diff --exit-code -- app/vendor/tailwind.css` → exit 0.
5. Same headless screenshots as C9 → no new differences.
**Manual.** None until C12.

---

### C11 — Inline styles → files

**Goal.** No `<style>` blocks or `style="…"` attributes, so CSP `style-src 'self'` works.

**Facts.** There are 3 kinds of `<style>` block:
- 24 shell pages: the `.material-symbols-outlined` rule plus `@keyframes cvContentIn/cvMenuIn/cvDialogIn`,
  animations for `main`, `#app-menu-dropdown` and `[role="dialog"]`, the button/link transitions and a
  reduced-motion block.
- The 14 design-only pages: only the `.material-symbols-outlined` rule.
- `scan_progress.html`: the shell block plus `.progress-indeterminate` (and its keyframes).

There is one `style="width: 64%;"` attribute (`scan_progress.html` line ~272, `#scan-bar`, mock value). No JS
string writes `style="` or `setAttribute('style'…)`. JS sets `el.style.left/top/width` through the CSSOM, which
CSP allows. Keep it.

**Files.** `ui/app/app.css`, all HTML pages that have a `<style>` block, `scan_progress.html`.

1. Append to the **end** of `app.css`, in this order: the shell block (as in the 24 pages), then the
   `scan_progress` extras. `app.css` sits where the `<style>` block used to come (after `material-symbols.css`,
   before the C9 Tailwind link), so the cascade order is unchanged. The shell animations will now also apply to
   the 14 design-only pages. That is acceptable: no screen links to them.
2. Delete every `<style>…</style>` block.
3. Remove `style="width: 64%;"` from `#scan-bar`. The page's code sets the width on the first status update.
   Add `w-0` so that an empty bar shows until then.
4. Rebuild the CSS (`w-0` may be new); commit `tailwind.css` if it changed.

**Do not.** Rename or "clean up" the moved rules. Make per-page CSS files. Convert the CSSOM writes.

**Haiku check.**
1. `grep -rnE "<style|style=\"|setAttribute\(['\"]style" ui/app --include=*.html --include=*.js | grep -v "/vendor/"` → no output.
2. `grep -c "cvContentIn\|progress-indeterminate\|material-symbols-outlined" ui/app/app.css` → ≥ 3.
3. Headless screenshots (as in C9) → no new differences. `scan_progress` may differ only in the bar width (mock 64%
   → 0).
**Manual.** None until C12.

---

### C12 — Inline handlers → `data-on-*` delegation

**Goal.** No `on…=` attributes anywhere (HTML or HTML built in JS). One small dispatcher in `app.js` runs the same
calls, so every page keeps working without `unsafe-inline`.

**Facts.** Events used: `click`, `change`, `input`, `dblclick`, `contextmenu`. Almost every handler body is one
or more calls: `name(args)` with string, number or boolean literals, `this`, `event`, `window.close()`, or
`a(); b();`. Three are not:
`document.getElementById('online-org-error').classList.add('hidden')` (activate page),
`closeOfflineModal(); document.getElementById('response-code').focus();` and
`closeModal(); document.getElementById('licence-key').focus();`.
Handlers also appear in JS-built HTML: `wire/results.js` (`resetFilters()`, `retryResults()`,
`toggleGroup('${esc(g.id)}')`), `wire/settings.js` (`removeExcludedFolder(${index})`), `wire/start_scan.js`
(`removeCustomFolder(this)`), and the moved page scripts `js/scan_results.js` and `js/scan_history.js`
(`toggleGroup`, `selectPathRow`, `ondblclick="locateInExplorer('${escapedPath}')"`,
`oncontextmenu="openPathContextMenu(event, '${escapedPath}')"`).
Code that reads the attributes: `app.js` (`close.hasAttribute("onclick")`) and `wire/results.js`
(`removeAttribute("oninput"/"onchange"/"onclick")` and
`.replace('onclick="retryResults()"', 'onclick="location.reload()"')`).

**Design (chosen for the smallest diff).** Rename the attribute and keep its text: `onclick="X"` →
`data-on-click="X"`, and the same for `change`, `input`, `dblclick` and `contextmenu`. A tiny parser in `app.js`
reads `X`. **No `eval` and no `new Function`** (CSP forbids them anyway).

Dispatcher, in `app.js`, placed **before** `if (!inTauri) return;` so the browser design preview still works:
- One listener per event type on `document`, **capture phase** (`addEventListener(type, fn, true)`). Inline
  handlers used to run before any bubbling `document` listener (for example the page's "click outside closes
  menu" code). Capture keeps that order.
- On an event, walk from `e.target` up through `parentElement`. For each element that has `data-on-<type>`, run
  its calls in order (inline handlers on ancestors also ran, by bubbling). Stop the walk if a handler called
  `e.stopPropagation()` (check `e.cancelBubble`).
- Grammar: calls separated by `;` outside quotes. Each call is `name(args)` with
  `name = [A-Za-z_$][\w$]*`, optionally prefixed `window.`. Args are separated by commas outside quotes. Each arg
  is a `'…'` or `"…"` string (unescape `\\` → `\` and `\'` → `'`), a number, `true`, `false`, `null`, `this`
  (the element carrying the attribute) or `event`.
- Look up `window[name]` at event time, as inline handlers did; that keeps the wire overrides working. Call it
  with `this` = the element. An unknown name or a parse error → `console.error` and skip. Never throw.
- About 50 lines, commented. Export nothing new except what the check script needs (nothing).

Code changes:
1. All `*.html`: rename the attributes. Keep `&#39;` entities as they are (the browser decodes them before the
   parser sees the value).
2. The 3 non-call bodies: add small named functions in that page's `js/<page>.js` (C10 file), named after what
   they do, e.g. `hideOnlineOrgError()`, `closeOfflineModalAndFocusResponse()` and
   `closeModalAndFocusKey()`, and point the attribute at them.
3. JS template strings (`wire/results.js`, `wire/settings.js`, `wire/start_scan.js`, `js/scan_results.js`,
   `js/scan_history.js`): `onclick=` → `data-on-click=`, and so on.
4. `app.js`: `close.hasAttribute("onclick")` → `close.hasAttribute("data-on-click")`.
5. `wire/results.js`: `removeAttribute("oninput")`/`("onchange")` → `"data-on-input"`/`"data-on-change"`;
   `prevBtn/nextBtn.removeAttribute("onclick")` → `"data-on-click"`. Replace the `.replace('onclick=…')` trick:
   give `errorCard(message, action = "retryResults()")` a second parameter and call
   `errorCard(String(e), "reloadPage()")` there; add `window.reloadPage = () => location.reload();`.
6. New `scripts/check-ui-actions.mjs` (committed; the plan asks for it, about 60 lines, Node built-ins only):
   - For each HTML page: collect its `data-on-*` values, parse the names with the same grammar, and check that
     each name is defined (`function NAME(` or `window.NAME =` / `NAME = function`) in one of the scripts that
     page loads (`app.js`, `js/*`, `wire/*`). `close` is always defined (`app.js`).
   - For each `.js` file: collect `data-on-*="…"` in template strings and check the names against all of `ui/app`
     JS.
   - Also fail on any leftover `\son[a-z]+=` attribute in HTML or JS strings.
   - Output: `OK: <n> handlers, <m> names` and exit 0, or one line per problem and exit 1.

**Edge cases.** Disabled buttons get no click event (same as before). `this` inside wire functions such as
`removeCustomFolder(btn)` still receives the element, because `this` is passed as an argument. The context-menu
row handler in `js/scan_results.js` passes `event`, which still works. Paths in mock rows hold `\\` and `\'`,
which the unescape covers.

**Do not.** Rename functions or change their signatures. Turn the pages into modules. Add a framework. Change
`showToast('…')` strings (C6.ui matches them).

**Haiku check.**
1. `grep -rnE "\son(click|change|input|dblclick|contextmenu|keydown|keyup|submit|load|error|focus|blur|mouse[a-z]*)=" ui/app --include=*.html --include=*.js | grep -v /vendor/` → no output.
2. `grep -rnE "(remove|has|get|set)Attribute\(['\"]on[a-z]+['\"]|'onclick=|\"onclick=" ui/app --include=*.js` → no output.
3. `node scripts/check-ui-actions.mjs` → `OK: …`, exit 0.
4. `cd ui && npm run build:css && git diff --exit-code -- app/vendor/tailwind.css` → exit 0.
**Manual (user, release build).** Click through every main screen: menu open/close (and click-outside), Close
✕ (and during a scan it asks), settings switches, theme and performance cards, Restore Defaults dialog,
add/remove excluded folder, Start Scan: select-all/none, add/remove folder, results: expand/collapse group, Expand
All, row click/double-click/right-click menu, Copy Full Path, Clear Filters, filters, sort, paging, Create Report
menu, licence pages (activate, request code, copy, export, offline modal), About > Third-party licences.

---

### C13 — Strict CSP

**Goal.** A Content-Security-Policy that allows only the app's own files and Tauri IPC.

**File.** `src-tauri/tauri.conf.json` only (`app.security.csp`, now `null`).

Value (one string):
```
default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self' ipc: http://ipc.localhost; object-src 'none'; base-uri 'none'; form-action 'none'
```
Reasons:
- No `unsafe-inline` or `unsafe-eval` (C10–C12 removed every inline script, style and handler; Tailwind is
  compiled).
- `style-src` without `unsafe-inline` is required. Tauri adds nonces/hashes for its own injected code, and once
  a nonce is present browsers ignore `unsafe-inline` anyway. CSSOM writes (`el.style.width = …`) are not
  affected.
- `connect-src 'self'` is there for C16's `fetch('third_party_notices.txt')`. `ipc:` and
  `http://ipc.localhost` are Tauri 2's IPC on Windows.
- `img-src 'self'`: no `<img>` and no `data:` URLs exist (checked). Material Symbols loads as `font-src 'self'`.
- No `<form>`, `<iframe>` or external URL exists.
Keep `withGlobalTauri: true`. Do not set `dangerousDisableAssetCspModification`. Do not enable devtools.

**Haiku check.**
1. `node -e "const c=require('./src-tauri/tauri.conf.json').app.security.csp;console.log(c)"` → exactly the
   string above.
2. Static scan (must all be empty):
   `grep -nE "<script(\s[^>]*)?>" ui/app/*.html | grep -v 'src="'`;
   `grep -rnE "<style|style=\"|\son[a-z]+=\"|javascript:|eval\(|new Function|https?://[^\"' ]*\.(js|css)" ui/app --include=*.html --include=*.js | grep -v /vendor/`.
3. Release build succeeds (the coordinator runs the build; Haiku only reports the result).
**Manual (user).** A devtools build:
`cargo build --release -p clearvault-ca --features tauri/custom-protocol,tauri/devtools`, then start the exe with
`set WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--auto-open-devtools-for-tabs` (devtools opens by itself, since F12 is
blocked). Do the C12 click-through and filter the Console for "Content Security Policy". Expected: none. Rebuild
without `tauri/devtools` afterwards.

---

### C14 — Command ACL

**Goal.** Only the commands the UI uses can be invoked, each through its own `allow-*` permission.

**Files.** `src-tauri/build.rs`, `src-tauri/capabilities/default.json`. Do it after C6.rust and C8 (the command
list is final then). If a later chunk adds a command, that chunk adds it to both files.

1. `build.rs`:
   ```rust
   fn main() {
       let attrs = tauri_build::Attributes::new()
           .app_manifest(tauri_build::AppManifest::new().commands(&[ /* every name below */ ]));
       if let Err(e) = tauri_build::try_build(attrs) { panic!("tauri build failed: {e:#}"); }
   }
   ```
2. The list = exactly the names in `generate_handler!` in `src-tauri/src/lib.rs` (currently 26): `get_app_state,
   app_version, exit_app, list_drives, pick_folders, start_scan, cancel_scan, scan_status, get_result_summary,
   get_filter_options, query_groups, reveal_file, get_settings, save_settings, check_locations,
   get_default_exclusions, get_protection_state, set_protection_switch, export_report, estimate_pdf_pages,
   reveal_last_report, get_licence_info, create_activation_request, export_activation_request,
   import_activation_response, open_logs_folder, export_diagnostic_logs`. Re-read `lib.rs` at build time; if C5
   or C6 added a command, include it. `open_file` is not registered (decision 2.G) and must not appear.
3. `capabilities/default.json`: keep the existing `core:*` and `dialog:*` entries (`core:default` is needed for
   window and event calls; trimming it is not in scope) and add one `"allow-<name>"` per command. Take the exact
   identifier format from the generated `src-tauri/gen/schemas/desktop-schema.json` after `cargo check -p
   clearvault-ca` (expected: underscores become hyphens, e.g. `allow-get-app-state`).

**Edge case.** A command missing from the capability fails at run time with "not allowed". The check below
catches that.

**Haiku check.**
```
node -e "const fs=require('fs');const lib=fs.readFileSync('src-tauri/src/lib.rs','utf8');const h=lib.match(/generate_handler!\[([\s\S]*?)\]/)[1].split(',').map(s=>s.trim()).filter(Boolean).map(s=>s.split('::').pop()).sort();const b=[...fs.readFileSync('src-tauri/build.rs','utf8').match(/commands\(&\[([\s\S]*?)\]/)[1].matchAll(/\"(\w+)\"/g)].map(m=>m[1]).sort();const c=require('./src-tauri/capabilities/default.json').permissions.filter(p=>typeof p==='string'&&p.startsWith('allow-')).map(p=>p.slice(6).replace(/-/g,'_')).sort();const eq=(x,y)=>JSON.stringify(x)===JSON.stringify(y);console.log('handler='+h.length,'build='+b.length,'cap='+c.length,eq(h,b)&&eq(h,c)?'OK':'MISMATCH')"
```
→ `handler=N build=N cap=N OK`. Also `cargo clippy -p clearvault-ca -- -D warnings` → clean.
**Manual (user).** The C12 click-through on the release build: no "not allowed" errors.

---

### C15 — Windows version guard

**Goal.** On Windows older than build 14393 (Windows 10 1607 / Server 2016) the MSI refuses to install and the
app shows a clear message instead of failing oddly.

**Files.** `crates/platform/src/os.rs` (new) + `lib.rs`; `src-tauri/src/main.rs`;
`src-tauri/wix/programdata.wxs`.

1. `platform::os`:
   - `pub const MIN_BUILD: u32 = 14393;`
   - `pub fn parse_build(s: &str) -> Option<u32>` (trim, then parse).
   - `pub fn build_number() -> Option<u32>`: `registry::read_hklm_string(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber")`
     → `parse_build`. Any error → `None`.
   - `pub fn is_supported(build: Option<u32>) -> bool { build.is_none_or(|b| b >= MIN_BUILD) }`.
     An unreadable value **is allowed**: fail-open keeps a working PC from being locked out by a registry quirk,
     and the MSI is the main guard.
   *Why the registry:* `GetVersionEx` lies without a manifest; the MSI uses the same value, so app and installer
   agree.
2. `main.rs`, right after `panic::install()`, before the helper check:
   `if !platform::os::is_supported(platform::os::build_number()) { platform::fatal::show("ClearVault CA", "ClearVault CA needs Windows 10 (version 1607 or later), Windows 11, or Windows Server 2016 or later."); std::process::exit(1); }`
3. `programdata.wxs`, inside the existing Fragment (it is already linked through `componentRefs`, so no new
   reference is needed):
   ```xml
   <Property Id="CV_OS_BUILD">
     <RegistrySearch Id="CvOsBuild" Root="HKLM" Key="SOFTWARE\Microsoft\Windows NT\CurrentVersion"
                     Name="CurrentBuildNumber" Type="raw" Win64="yes" />
   </Property>
   <Condition Message="ClearVault CA needs Windows 10 (version 1607 or later), Windows 11, or Windows Server 2016 or later.">
     <![CDATA[Installed OR NOT CV_OS_BUILD OR CV_OS_BUILD >= 14393]]>
   </Condition>
   ```
   MSI compares a property holding digits as an integer. `VersionNT` cannot be used because Windows 10 reports
   603 to MSI. `Installed OR` keeps repair and uninstall working. Update the file's header comment.

**Note.** On Windows 7 the exe probably cannot even load (current Rust std and WebView2 need Windows 10), so the
app-side box mainly covers Windows 8.1 and Windows 10 1507/1511. That is fine; it costs nothing.

**Do not.** Add a version check anywhere else. Block on a major version (Windows 11 is also major 10). Add a
compatibility manifest.

**Haiku check.**
- `cargo test --release -p platform os` → ok. Tests: `parse_build("14393")==Some(14393)`,
  `parse_build(" 26100 ")==Some(26100)`, `parse_build("abc")==None`; `is_supported(Some(14392))==false`,
  `Some(14393)` and `None` → true; on this PC `build_number()` is `Some(b)` with `b >= 14393`.
- `grep -c "CV_OS_BUILD" src-tauri/wix/programdata.wxs` → 3.
**Manual (user).** Install the next MSI on the Server 2016 box (build 14393): it installs and starts. There is
no older OS to test the refusal on; that is accepted.

---

### C16 — Third-party notices: bundle and About

**Goal.** The installed app carries the full third-party notices and shows them from About. They cover the
**full czkawka_core 12.0.2**, including **rawler (LGPL-2.1)** and **symphonia (MPL-2.0)**, because the user
decided that V1 ships the untrimmed engine; the trim moves to a later version. The notices also cover Tailwind
CSS, Material Symbols and the Noto fonts (C17).

**Already in place.** `scripts/gen-notices.mjs` (cargo-about plus `npm ls`) writes `THIRD_PARTY_NOTICES.md` with:
czkawka MIT; rawler section (version, source `https://github.com/dnglab/dnglab` and
`https://crates.io/crates/rawler`, relink statement, full LGPL-2.1 text); symphonia crates list (source
`https://github.com/pdeljanov/Symphonia`) plus the other MPL-2.0 crates with their repositories, and the full
MPL-2.0 text; every Rust crate; npm production packages; licence texts. The About modal today shows only the
czkawka MIT text.

**Files.** `scripts/gen-notices.mjs`, `THIRD_PARTY_NOTICES.md` (regenerated), `ui/app/third_party_notices.txt`
(new, generated), `ui/app/vendor/material-symbols.LICENSE.txt` (new), `ui/app/about_clearvault.html`,
`ui/app/wire/about.js`, `src-tauri/tauri.conf.json` (`bundle.resources`). Run after C13 (shared
`tauri.conf.json`), after C17 (fonts and `OFL.txt` in `crates/reporting/fonts/`) and after C6 (the `zip`
dependency). Rerun the generator after the last dependency change of the phase.

1. Generator: add a section **"Bundled fonts and styles"** before "Licence texts" (renumber the contents list):
   - **Tailwind CSS 3.4.17** (MIT) — compiled into `vendor/tailwind.css`. Text from
     `ui/node_modules/tailwindcss/LICENSE` (it is a devDependency, so the npm section does not list it).
   - **Material Symbols Outlined** (Apache-2.0, Google) — `vendor/material-symbols.woff2`. Text from the new
     `vendor/material-symbols.LICENSE.txt` (the unchanged Apache-2.0 text from
     `https://www.apache.org/licenses/LICENSE-2.0.txt`).
   - **Noto Sans fonts** (SIL OFL-1.1) — list each `.ttf` in `crates/reporting/fonts/` by file name. Text from
     `crates/reporting/fonts/OFL.txt`, including its copyright line. Say they are embedded in the program for PDF
     reports and are not sold separately (OFL condition).
   - Remove any mention of `vendor/tailwind.js`.
   - Make the rawler paragraph a bit clearer, text only: "rawler is statically linked into ClearVault CA."
     Keep the existing offer sentence (see the legal flags below).
   - Also write the same text to `ui/app/third_party_notices.txt` (plain text, UTF-8).
2. `tauri.conf.json` → `bundle.resources: { "../THIRD_PARTY_NOTICES.md": "THIRD_PARTY_NOTICES.md" }`, so the
   MSI installs it next to the exe (in "Program Files\ClearVault CA").
3. About page (`about_clearvault.html`):
   - Under the existing licence link, add one static line: "ClearVault CA includes open-source software. Some
     components are under the LGPL-2.1 (rawler) and MPL-2.0 (symphonia) licences; their source code is available.
     See Third-Party Licences."
   - In the modal, replace the hard-coded czkawka `<pre>` text with `<pre id="third-party-text">Loading…</pre>`.
     Keep the existing classes, plus `max-h-[60vh] overflow-auto` if the modal does not scroll yet.
     Change the title from "czkawka … Licence: MIT" to "Third-Party Licences".
   - `wire/about.js`: `fetch("third_party_notices.txt").then(r => r.text()).then(t => { el.textContent = t; }).catch(() => { el.textContent = "The notices are in THIRD_PARTY_NOTICES.md in the ClearVault CA program folder."; })`.
     Use `textContent` (never `innerHTML`). This works in preview too.
4. Installer: no licence-agreement screen in Phase 6 (the EULA is a legal deliverable). Only the bundled file.

**What the About screen and the installer show (summary).** About: the one-line statement plus the full notices
in the modal (all components, LGPL-2.1 and MPL-2.0 full texts, source links, the written offer for rawler). The
install folder contains `THIRD_PARTY_NOTICES.md`.

**Legal flags (decisions, no machinery to build).** LGPL-2.1 with **static linking** into a closed-source exe:
1. §6 requires that users can relink the app with a modified rawler. With static Rust linking that means
   providing the app's object files (or rlibs) plus build instructions on request (§6(a)), or a written offer
   valid for at least 3 years (§6(c)). The notices already make an offer ("contact Innovizta"), but **Innovizta
   must decide whether to honour it** (archive the build objects for every release) and have the wording
   reviewed by a lawyer.
2. §6 also requires that the licence terms **allow modification and reverse engineering for debugging such
   modifications**. The EULA (not written yet) must not forbid this for the LGPL part.
3. The offer needs a **real contact**. The About page shows `support@innoviztatechnologies.com` and
   `www.innoviztatechnologies.com`; the production plan still lists them as "needed from the client". Confirm
   them.
4. MPL-2.0 (symphonia, also some Tauri crates): used unmodified; a source link is enough. No action.
5. Rule out any LGPL obligation by trimming czkawka (planned for a later version), which removes rawler and
   symphonia entirely.

**Do not.** Build a relink kit, a source-download feature or a new command. Edit `THIRD_PARTY_NOTICES.md` by hand.

**Haiku check.**
1. `node scripts/gen-notices.mjs` (needs `cargo about` and `npm ci` in `ui/`) → exit 0; then
   `git diff --stat` shows only the two notices files (if it changes nothing, it was already current).
2. `grep -c "GNU LESSER GENERAL PUBLIC LICENSE\|Mozilla Public License Version 2.0\|SIL OPEN FONT LICENSE\|Apache License\|tailwindcss" ui/app/third_party_notices.txt`
   → ≥ 5, and the same command on `THIRD_PARTY_NOTICES.md` gives the same number.
3. `grep -n "rawler\|symphonia\|NotoSans" ui/app/third_party_notices.txt | head` → rawler with its dnglab source
   link, symphonia with its source link, and Noto font file names all present.
4. `grep -c "tailwind.js" THIRD_PARTY_NOTICES.md` → 0.
5. `node -e "console.log(require('./src-tauri/tauri.conf.json').bundle.resources)"` → the
   `THIRD_PARTY_NOTICES.md` mapping.
6. `node scripts/check-ui-actions.mjs` → OK (the About page changed).
**Manual (user).** About → Third-Party Licences shows the long text (scroll to "rawler" and "Noto"). After the MSI
install, `THIRD_PARTY_NOTICES.md` is in the program folder.

---

## 4. Needs a user decision

1. **P2 Roaming vs Local.** (Decided 2026-12-07: everything Local (C6b).) Move logs and crash notes to `%LOCALAPPDATA%` now (recommended, one line, while C5 is
   open)? And later, should the snapshot DB move too (it roams with the profile on domain networks)?
2. **LGPL relinking offer** (C16 legal flags 1–3): does Innovizta keep the offer and archive the build objects
   per release? Lawyer review of the wording and EULA. Confirm the support email and website.
3. Nothing else is open: the C7 pool, the C9 committed CSS, keeping the Stitch pages, and putting the ACL, version
   guard and notices in Phase 6 all follow decisions already made.
