# ClearVault CA — Implementation Plan (Rust + Tauri v2)

Version 2, 2026-12-06. Replaces the 2026-12-02 draft and records the decisions made since.
Precedence when documents disagree: PRD Addendum > PRD > this plan > Stitch mockups > `Dedup_Product_and_Engineering_Plan.md` (historical; its Go/Fyne/CLI design is superseded).

---

## 1. Rules that never bend

1. Scanning never modifies files (czkawka `DeleteMethod::None` always). Files are deleted only through `platform::delete`, after the user confirms. Never call czkawka's or the `trash` crate's delete functions. No code path moves, renames, writes or links a user file. See PRD Addendum section 11 and `DELETE_PLAN.md`.
2. The app writes only to its own data folders (including its own deletion records folder) and to a report or ZIP path the user picked in a Save dialog. Writes go to a temp file first, then a rename. The app refuses to save over a file that appears in the scan results.
3. Fail closed. If system folders cannot be resolved or a selected root is missing or unreadable, the scan does not succeed.
4. A cancelled, failed or interrupted scan never replaces the last completed scan and never uses up a trial scan.
5. Anything skipped is counted and shown. The app never implies full coverage.
6. File names are untrusted text. Escape them in the UI and reports; write Excel cells as strings only.
7. Reading a file may update its last-access time. Content is never changed.

## 2. Decisions (settled; do not reopen)

| Topic | Decision |
|---|---|
| Team | One developer. One branch per phase (`feat/phaseN-<name>`), merged to `main` when its exit test passes. |
| Engine | Battle-tested code only, never a hand-written engine. **V1 uses `czkawka_core` 12.0.2 from crates.io, unmodified.** All safety work happens in our adapter around it. |
| Engine licences | `czkawka_core` is MIT. It always pulls in `rawler` (**LGPL-2.1**, camera RAW) and `symphonia` (MPL-2.0, audio); neither is used for duplicate finding. V1 ships them with full notices and licence texts. **After V1:** copy `czkawka_core` into the repo, trimmed to the duplicate finder, which removes both. |
| Default scan scope | PRD 5.2: internal drives preselected; USB and network drives shown but unchecked. Built-in protections (section 4.1) decide what is skipped. `C:\Users` and AppData are not excluded wholesale (PRD 10.2). |
| Drive types in V1 | Internal, USB/removable and network drives. **No cloud storage:** OneDrive and every other registered cloud sync folder is excluded automatically as a built-in protection and listed with the default exclusions. |
| Activation | **V1 is offline activation only.** Online activation (PRD 4.3, the "No Internet" and "Already Activated" states) moves to a later version. Approved by the product owner. |
| Signing keys | The client generates and holds the production Ed25519 key pair and issues activation responses with `keygen-cli`. Only the public key is embedded in the app. |
| Trial | 2 completed scans. A trial scan keeps the **first 50 groups sorted by file name A–Z**; only those are stored. **Summary cards and reports count only those 50 groups.** A scan that completes with zero duplicates still uses a trial scan. |
| Summary definitions (PRD 7.2) | **Files with Duplicates** = number of groups. **Extra Copies Found** = Σ(copies − 1). **Space Used by Extra Copies** = Σ size × (copies − 1). Identical in UI, Excel and PDF. The word "recoverable" never appears in the UI or reports. |
| Group display name | The first file name A–Z (case-insensitive) among the group's copies. Rows show full paths, never "original". |
| Sort "File Size" | Sorts by size per copy. Ties broken by file name A–Z. |
| Results UI | One vertical scroll with virtualisation; no pagination. All groups expanded by default. |
| Deferred | Contact details, licence transfer/reinstall/upgrade policy, code-signing certificate (order before Phase 7). |

## 3. Technology

| Need | Choice |
|---|---|
| Versions | Latest **stable** release of every dependency when a phase starts. No alpha/beta/rc (Tauri 3 is alpha, so V1 stays on Tauri 2). As of 2026-12-06: Tauri 2.13, tauri-plugin-dialog 2.9, React 19.3, Vite 8, TypeScript 7, Tailwind 4.3, rusqlite 0.43, rust_xlsxwriter 0.105, ed25519-dalek 3, windows 0.101. |
| App shell | Tauri 2 (latest stable), NSIS installer only (per-machine, offline WebView2 bootstrapper) |
| Engine | `czkawka_core` 12.0.2 (`DuplicateFinder`, `CheckingMethod::Hash`, `HashType::Blake3`) |
| UI | React 19 + TypeScript + Vite; Tailwind CSS v4 compiled at build time (`@tailwindcss/vite`); no CDN |
| Icons | `material-symbols` npm package (Apache-2.0), bundled locally |
| Font | Segoe UI (system font, PRD 12.2). Not bundled. Monospace not used for paths. |
| Long lists | `@tanstack/react-virtual`; the backend returns pages of groups |
| Storage | SQLite via `rusqlite` (bundled feature) for the scan snapshot; JSON for settings |
| Windows APIs | `windows` crate (drives, known folders, Explorer reveal, power requests) |
| Excel | `rust_xlsxwriter` |
| PDF | Decided by the Phase 4 spike: WebView2 print-to-PDF first; fallback `typst` or `krilla`. Must render Malayalam/Hindi file names. |
| Licences | `ed25519-dalek` |

## 4. Safety design (implemented in our adapter, not inside Czkawka)

### 4.1 Built-in protections (PRD 10.2: system, installed apps, Recycle Bin)
Resolve every path at run time; never assume `C:`.
- **Windows system:** Windows directory (`GetSystemWindowsDirectoryW`) and, on every selected volume, any `<dir>` containing `System32\config` (other Windows installs). Per volume: `$Recycle.Bin`, `System Volume Information`, `Recovery`, `Windows.old`, `$Windows.~BT`, `$Windows.~WS`, `$WinREAgent`, `$SysReset`, `$GetCurrent`, `Config.Msi`, `PerfLogs`, `pagefile.sys`, `hiberfil.sys`, `swapfile.sys`.
- **Installed applications:** Program Files (x64 and x86, via `SHGetKnownFolderPath`), ProgramData, any top-level `Program Files*` folder on other volumes, and per profile `AppData\Local\Programs` and `AppData\Local\Microsoft\WindowsApps`.
- **Cloud sync folders:** every sync root registered under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager` (each `UserSyncRoots` value), plus `%OneDrive%`, `%OneDriveCommercial%` and `%OneDriveConsumer%`. Reading an online-only file would download it.
- **Always excluded** (even with protection off): ClearVault's own data folder.
- Comparison is by path component, case-insensitive, after normalisation. Exclusions are passed to Czkawka **and** re-applied to every result row.
- A selected location inside a protected path is shown on Select Locations as "Will be skipped (protected location)".
- Protection off requires administrator authorisation (Phase 6, section 4.7). Cloud folders stay excluded even with protection off, because V1 does not support cloud storage.

### 4.2 A scan is "Completed" only if
- every root existed and was readable at start and still exists at the end;
- Czkawka reported no critical error;
- our cancel flag is not set and the search was not stopped;
- no panic occurred (the scan thread is wrapped in `catch_unwind`).

Otherwise it is Cancelled or Failed (with a reason). This matters because Czkawka treats a missing root as only a warning ("Provided path must exist, ignoring …") and then returns "no duplicates". It sets `critical` only when no valid root remains.

### 4.3 Adapter work around the unmodified engine
1. Turn off both caches: `set_use_cache(false)` and `use_prehash_cache = false`. A stale cache could group different files.
2. Minimum file size 1 byte (zero-byte files excluded).
3. Hide hard links: `finder.set_hide_hard_links(true)` (CommonData trait; default false). On Windows Czkawka keys them by the `file-id` crate's high-res file ID.
4. **Path case:** Czkawka lowercases every root on Windows except the drive letter (`common/path_utils.rs` `normalize_windows_path`), so result paths come back lowercase. Restore the real case for each result path with `dunce::canonicalize` (opens a metadata handle only). UNC roots are left unchanged by Czkawka.
5. **Performance setting:** run `finder.search` inside a per-scan `rayon::ThreadPool::install` (verified: Czkawka's parallel loops use the current rayon pool and it never builds a global pool; never call its `set_number_of_threads`, which would panic). Pool built once at start-up (applies after restart). Low = 1 thread in Windows background mode, Balanced = half the logical cores (minimum 1), High = all cores; Balanced and High at normal priority.
6. **Post-check:** after the engine finishes, re-read each result file's size and modified time with `metadata()`; drop rows whose values changed and count them as "changed during scan". Drop groups left with fewer than 2 copies.
7. **Skips:** after search read `finder.get_text_messages()` (`Messages { critical, messages, warnings, errors }`; unreadable files land in `warnings`). Any `critical` means Failed. Collect the warning and error messages; show counts and the first 20 entries; the full list goes to the log.
8. **Cancel:** Czkawka checks the stop flag after every read chunk during full hashing, and per file during prehash, so cancel takes effect within 2 seconds; test with a large generated file. A stopped search still returns partial groups, so our adapter discards them and reports Cancelled.
10. **Files examined:** Czkawka keeps no total after search. Count it from `ProgressData.entries_checked` of the last collection-stage progress message.
9. **Sleep:** call `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)` during a scan and release it on every exit path.

### 4.4 Drives (PRD 5.2)
Use `GetLogicalDrives`, `GetDriveTypeW` and `IOCTL_STORAGE_QUERY_PROPERTY` (bus type). Kinds: `internal`, `removable` (includes USB hard disks that report as fixed), `network`. Preselect internal only. Show unavailable drives (no media, locked) as not selectable. CD-ROM and RAM disks are hidden.

### 4.5 Edge cases

| Case | Behaviour |
|---|---|
| Junctions, symlinks | Not followed |
| Overlapping roots (`D:\` and `D:\Work`) | Remove nested roots before scanning |
| `subst` or mapped-drive aliases of the same folder | Resolve roots with `GetFinalPathNameByHandleW`; remove duplicates |
| Locked, access denied, EFS | Skipped by the engine; counted and shown. Permissions never changed |
| USB or network disconnect | Scan Failed ("drive disconnected"); previous snapshot kept |
| Long paths, trailing dot/space | `\\?\` form for access; normal form on screen |
| Sleep during scan | Prevented (4.3 item 9) |
| Disk full, app killed, power loss | Snapshot written in one SQLite transaction; the old snapshot survives |
| Second app instance | `tauri-plugin-single-instance` focuses the existing window |
| Saved path no longer exists | "This file may have been moved or deleted since the scan." |

### 4.6 Opening files (PRD 7.6)
- The UI sends a file ID, never a path.
- Reveal: `SHOpenFolderAndSelectItems`, never through a shell command.
- Open File: `ShellExecuteW` with the "open" verb. Ask first for executables, scripts, shortcuts and installers (`.exe .msi .bat .cmd .ps1 .vbs .js .lnk .scr .com`).
- Strict CSP; Tauri capabilities limited to what the app uses.

### 4.7 Privilege and the protection setting
The app runs as a standard user. Turning protection off relaunches the same exe elevated with a single argument that sets a machine flag in `HKLM\SOFTWARE\Innovizta\ClearVaultCA`. Protection is off only if that flag **and** the user's preference both say off, so Restore Defaults can always turn it back on without admin rights.

### 4.8 Trial and licence
- The 50 trial groups are fixed when the scan completes and only those are stored. Sorting, filtering or reading the database cannot reveal others.
- Licence and trial state live in `%ProgramData%\ClearVaultCA`; the installer grants Users modify rights on that folder.
- Machine ID combines `MachineGuid` with the system volume serial number, because cloned PCs can share a MachineGuid.
- Licence key format: `CVCA-XXXX-XXXX-XXXX-XXXX` (Crockford base32, last character a check digit).
- Licence ID shown on Licence Management (PRD 4.5) = first 16 hex characters of SHA-256(signed response).
- The activation request contains the organisation name and can be exported as a `.cvreq` file.
- Tell the client: an offline trial can be reset by a determined user. We deter it; we cannot prevent it.

## 5. Backend contract (IPC)

Commands are in `src-tauri/src/commands/`. Types live in `crates/domain` and are mirrored in `ui/src/types/domain.ts` (snake_case JSON).

| Command | Input | Output |
|---|---|---|
| `get_app_state` | – | `{ licence: LicenseState, has_previous_scan: bool, scan_running: bool, launch_screen: "trial_welcome" \| "trial_exhausted" \| "select_locations" }` |
| `list_drives` | – | `DriveInfo[]`: `{ id, root, label, kind: "internal"\|"removable"\|"network", available: bool, preselected: bool, total_bytes, free_bytes }` |
| `check_locations` | `{ paths: string[] }` | `[{ path, status: "ok"\|"protected"\|"unreadable"\|"missing"\|"cloud", message }]` |
| `get_default_exclusions` | – | `{ path, reason }[]` |
| `start_scan` | `{ roots: string[] }` (settings read in the backend) | `{ scan_id }`, or error `trial_exhausted` / `scan_already_running` / `no_locations` |
| `cancel_scan` | – | `()` |
| event `scan-progress` | – | `{ scan_id, stage: "collecting"\|"comparing"\|"finalising", files_processed, elapsed_ms }`. No percentage in V1: Czkawka does not give a reliable total. |
| event `scan-finished` | – | `{ scan_id, outcome: "completed"\|"cancelled"\|"failed", reason?: string, has_duplicates: bool }` |
| `get_result_summary` | `{ source: "current"\|"previous" }` | `{ scanned_at_utc, roots, groups, extra_copies, extra_bytes, trial_limited, skipped: { count, examples[] }, changed_during_scan }` or `null` |
| `get_filter_options` | `{ source }` | `{ extensions: string[], drives: string[] }` |
| `query_groups` | `{ source, search, extensions[], drives[], size: "any"\|"lt1mb"\|"1to100mb"\|"100mbto1gb"\|"gt1gb", sort: SortBy, offset, limit }` | `{ total_matching, groups: [{ id, name, size_bytes, copies, files: [{ id, path, file_name }] }] }` |
| `reveal_file` / `open_file` | `{ file_id, confirmed?: bool }` | `()`, or error `missing` / `needs_confirmation` |
| `export_report` | `{ source, format: "excel"\|"pdf" }` | Opens the Save dialog in the backend; returns `{ saved_path }` or `{ cancelled: true }` |

Rules:
- "current" means the scan completed in this session; "previous" means the saved snapshot. Both read from the same SQLite snapshot. Only the labels and headings differ.
- Search matches file name, full path and extension, case-insensitive (PRD 7.3). Sorting is applied after filtering and never resets when filters change.
- The window close handler asks the UI to confirm only when `scan_running` is true (PRD 6.4).

## 6. UI design and porting rules

Source mockups: `docs/ui/stitch_auditclips_file_deduplication_software/stitch_auditclips_file_deduplication_software/<screen>/code.html`.

**Use the Stitch UI directly, with minimal changes.** For each screen:
1. Copy its `<body>` markup into a React component nearly verbatim: `class`→`className`, `for`→`htmlFor`, inline `style` strings→objects, self-close void tags. Keep the Tailwind classes as they are.
2. Move the `tailwind.config` block (colours, radius, spacing, font sizes) from the mockup `<head>` into one shared Tailwind v4 `@theme` in `ui/src/styles/theme.css`, so the existing class names keep working. Colours become CSS variables for the later dark theme.
3. Replace demo data with props and backend data; replace inline `<script>` behaviour with React state.
4. Drop the CDN `<script>`/`<link>` tags; Tailwind is compiled and Material Symbols is bundled.
5. Factor repeated blocks (menu, dialogs, path rows) into shared components only where two or more screens use them.
6. Apply only the fixes below. Anything else in the mockup stays as designed.

Fix while porting:
- Native Windows title bar and window controls (Minimise, Maximise, Restore, Close). Remove any drawn title bar.
- Segoe UI everywhere (the mockups use Open Sans). File paths 15–16 px, blue, wrapping, never truncated.
- Six sort options; default File Name (A–Z).
- Virtual scrolling instead of "Showing 1–50 of 412" pagination.
- Results page headings: "Duplicate Files Found" with subtitle "These files have copies in more than one location." Previous page: "Previous Scan Results", "Results from your last completed scan.", green Completed badge, "Last scanned: <date/time>".
- Progress shows elapsed time and files processed only. "Continue Scanning" label in dialogs. No "hashing" wording.
- No sample firm names, licence IDs or emails. No "Clean", "reclaim" or "original" on results. ("Delete" and tick-boxes are allowed since Phase 8; see PRD Addendum section 11.)
- Keyboard: Tab order, Enter on the focused action, Escape closes safe dialogs, visible focus ring (Addendum 6.7).
- Light theme first; Dark and System themes in Phase 6 through CSS variables, so components never hard-code colours.

Shared components: `AppShell` (menu + content), `ConfirmDialog`, `StatusPanel` (empty, error and success states), `ResultsView` (used by Current and Previous), `GroupCard`, `PathRow`, `SummaryCards`, `SettingsLayout`, `LicenceCard`.

Screen inventory (39 mockups): 15 pages, 1 menu, 13 dialogs, 10 states. Screens still to design (no mockup): path missing, log export (progress/success/fail), settings saved, exclusion folder picker, default exclusions list, protected-location skip notice, filters return nothing, skipped-files summary, focus states, dark theme.

## 7. Phases

Estimates are for one developer with AI help.

| Phase | Branch | Work | Exit test | Days |
|---|---|---|---|---|
| 0 Foundation | `feat/phase0-foundation` | Tauri app builds and launches; docs fixed; domain types aligned with the PRD (performance Low/Balanced/High, appearance Light/Dark/System, summary definitions); CI (fmt, clippy, test, cargo-deny licence report); third-party notices file | `npm run tauri dev` opens the window; CI green; licence report lists rawler/symphonia as accepted | 2 |
| 1 Main screens | `feat/phase1-main-screens` | UI foundation (Tailwind, tokens, icons, AppShell); Select Locations, Scanning and Current Results screens wired end to end; scan state machine; SQLite snapshot; trial 50-group limit; basic Excel export; cancel and close dialogs | Select a folder → scan → cancel works → completed scan shows correct cards, search, filters, sort, reveal, Excel | 8–10 |
| 2 Safe engine | `feat/phase2-safe-engine` | Sections 4.1–4.5 | Safety suite (section 8) passes | 6–8 |
| 3 Previous results and states | `feat/phase3-previous-results` | Previous Scan Results; all scan and result states (no duplicates, scan failed, interrupted, drive disconnected, folder not accessible, search empty, path missing) | Friday–Monday scenario: scan, quit, relaunch, review, export | 3–4 |
| 4 Reports | `feat/phase4-reports` | Excel finalised (summary sheet + groups sheet, split at 1,000,000 rows); PDF spike then PDF; trial label; report states | Totals match across screen, Excel and PDF | 4–5 |
| 5 Trial and licensing | `feat/phase5-licensing` | Trial Welcome, Trial Exhausted, Licence Management, offline activation (request code/file, response entry), all activation dialogs, launch behaviour (Addendum 3), section 4.8 | PRD 15.2 offline items pass | 4–5 |
| 6 Settings and About | `feat/phase6-settings` | All of PRD 10–11 and Addendum 4–5: protections with admin flow, custom exclusions, performance, appearance (Light/Dark/System), diagnostics (logging toggle, open folder, ZIP export), Restore Defaults, About, Third-Party Licences | PRD 15.5 passes | 4–5 |
| 7 Release | `feat/phase7-release` | Signing, installer, ProgramData ACL, upgrade/uninstall, antivirus check, Windows 10 and 11 clean-machine tests, full notices | Release checklist (section 9) | 4–5 |

Total about 35–44 working days, plus a pilot with 2–3 CA firms. Online activation is a later version and is not estimated.

## 8. Testing

**Safety suite (generated fixtures only, never the developer's real files):**
- Content, size, name and modified time of every fixture file unchanged after a scan.
- Missing root, all roots excluded, drive removed mid-scan: Failed; snapshot and trial count unchanged.
- Mock Windows folder (`X\Windows\System32\config`) on a second volume yields no results.
- Junction loop; hard link; `subst` alias; overlapping roots.
- Cloud sync root excluded (manual check with real OneDrive).
- Locked file, denied folder, long path, Unicode (Malayalam/Hindi) names, mixed-case path, file changed mid-scan, cancel at each stage.
- Results match an independent SHA-256 manifest of the fixtures.

Tests needing admin (VHD mounts) run as a separate, manually started job.

**Also:** UI tests for each PRD state; a 200,000-file generated corpus stays responsive (results first page under 1 s); corrupt database and corrupt licence file recover safely; offline clean-machine install.

## 9. Release checklist (Phase 7)
- Code-signing certificate ordered and installer signed.
- `THIRD_PARTY_NOTICES` includes every shipped crate and npm package, with the full texts of MIT, Apache-2.0, MPL-2.0 (symphonia, with a link to its source) and **LGPL-2.1 (rawler)**. Satisfy LGPL-2.1 section 6 before selling: ship the notice and licence copy, and either provide the means to relink or a written offer of source. Get this reviewed. Removing rawler after V1 ends the obligation.
- About page shows the real version, support email and website (supplied by the client).
- No placeholder public key, machine ID or sample data in the build.

## 10. Requirement coverage

| PRD | Phase | PRD | Phase |
|---|---|---|---|
| 2 Navigation | 1, 3 | 9 Reports | 1, 4 |
| 3 Trial | 1 (limit), 5 | 10 Settings | 6 |
| 4 Licensing | 5 (offline), later (online) | 11 About | 6 |
| 5 Locations | 1, 2 | 12 Design | 1, 6, 7 |
| 6 Scanning | 1, 2 | 13 Edge states | 2, 3 |
| 7 Results | 1 | 14 Boundaries | all |
| 8 Previous results | 3 | 15 Acceptance | 7 |
| Addendum 2 Sorting | 1 | Addendum 3 Launch | 5 |
| Addendum 4–5 Settings | 6 | Addendum 6–7 UI and states | 1, 3, 6 |

## 11. Working method (subagents)

- The main session plans, defines contracts, reviews diffs and merges. Subagents implement work packages.
- Each work package (WP) lists the files it owns. Two agents never edit the same file at the same time; parallel WPs run in separate git worktrees and are merged by the main session.
- Haiku subagents do research and look-ups. Implementation subagents use a strong model. Every change touching sections 1 or 4 gets a separate review pass before merge.
- A WP is done when `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --workspace` and `npm run build` pass, and its acceptance items are demonstrated.
- No phase closes with a failing safety test.

### 11.1 Phase 0 work packages
- **WP0.1 Build (main session):** `src-tauri` in the workspace, icons, Tauri CLI as a UI dev dependency, app launches.
- **WP0.2 Docs (main session):** this plan, AGENTS.md, README.
- **WP0.3 Domain alignment:** owns `crates/domain`, `ui/src/types/domain.ts`, and call sites in `crates/core-engine` and `src-tauri`. Rename fields to the summary definitions in section 2; `ScanPerformance {Low, Balanced, High}`; `AppearanceMode {Light, Dark, System}`; IPC types from section 5. Engine: both caches off; correct `total_files_scanned`; extra-copies maths with tests.
- **WP0.4 CI and notices:** owns `.github/workflows/`, `deny.toml`, `THIRD_PARTY_NOTICES.md`. GitHub Actions on `windows-latest`: fmt, clippy, test, `cargo deny check licenses` (allow-list; rawler and symphonia explicitly accepted), UI build.

### 11.2 Phase 1 work packages
- **WP1.1 UI foundation:** owns `ui/package.json`, `ui/vite.config.ts`, `ui/src/styles/`, `ui/src/components/` (AppShell, ConfirmDialog, buttons), `ui/src/App.tsx`. Tailwind v4, tokens from the design system mapped to CSS variables, bundled Material Symbols, Segoe UI, a screen state machine (no router), main menu, CSP.
- **WP1.2 Scan backend:** owns `src-tauri/src/` and `crates/core-engine`. Commands `get_app_state`, `list_drives` (section 4.4), `check_locations`, `start_scan`, `cancel_scan`, events; scan runs on a worker thread; built-in protections v1 (fixed Windows, Program Files and ProgramData from known folders, `$Recycle.Bin`, cloud roots); trial 50-group cut and trial count on completion only; close-during-scan support.
- **WP1.3 Results backend:** owns `crates/storage` (new) and `crates/reporting`. SQLite snapshot written in one transaction; `get_result_summary`, `get_filter_options`, `query_groups`, `reveal_file`, `open_file`, Excel `export_report` with Save dialog.
- **WP1.4 Screens:** owns `ui/src/screens/` and `ui/src/api/`. Select Locations, Scanning (with Cancel and Close dialogs), Current Results (summary cards, search, filters, sort, expand/collapse, virtual list, path row interactions, Create Report menu with Excel; PDF shown disabled until Phase 4), No Duplicates Found state.

Order: WP1.1, WP1.2 and WP1.3 run in parallel (they share only the section 5 contract); WP1.4 starts when they are merged.
