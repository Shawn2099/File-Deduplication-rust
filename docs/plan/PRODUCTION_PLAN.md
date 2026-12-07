# ClearVault CA — Production Plan

2026-12-06. Takes the client prototype (`MVP_PLAN.md`, branch `feat/prototype`) to production quality.
`IMPLEMENTATION_PLAN.md` stays the reference for rules (sections 1, 4, 8, 9); this file sets the order and the work packages.

Order (set by the user): 1 core functionality → 2 scan safety → 3 reports → 4 engine flags → 5 progress → 6 crash hardening → 7 trial and licensing → release.

Settled: keep the Stitch HTML pages (no React); full `czkawka_core` 12.0.2 unmodified; offline activation only; trial = first 50 groups A–Z; no OneDrive (auto-excluded); MSI via WiX; one branch per phase; battle-tested crates, licences MIT/Apache/BSD/zlib/OFL/CC0 only (rawler LGPL and symphonia MPL accepted as czkawka's existing dependencies).

## 0. Findings that shape the plan

- `src-tauri/src/lib.rs` holds every command, the scan state and JSON persistence: the merge-conflict hotspot. WP1.0 splits it first.
- `get_results` sends the whole result to the UI, which pages in JS. Too slow for 200,000 files; becomes server-side `query_groups` paging.
- `reveal_file`/`open_file` take raw paths and spawn `explorer.exe`; executables are refused rather than confirmed. Plan 4.6 wants file IDs, `SHOpenFolderAndSelectItems`, `ShellExecuteW`.
- `start_scan` never validates roots; czkawka only warns on a missing root and reports "no duplicates" (fail-open, plan 4.2).
- `last_scan.json` and `settings.json` are not written atomically.
- `list_drives` uses sysinfo: no unavailable drives, no USB-as-fixed detection. `built_in_windows_exclusions()` hard-codes `C:\`.
- `apply_performance` builds rayon's global pool once (needs a restart).
- czkawka 12.0.2 facts:
  - `get_number_of_threads()` panics if unset, but is only called inside `set_number_of_threads`.
  - Duplicate search parallelism uses rayon's current pool (`tools/duplicate/core.rs` lines 230, 400, 575; `common/dir_traversal.rs` line 292), so `ThreadPool::install` controls it. Build the pool with `stack_size(DEFAULT_WORKER_THREAD_SIZE)`.
  - `ProgressData { stage, entries_checked, entries_to_check, bytes_checked, bytes_to_check }`; bytes are used for PreHashing and FullHashing.
  - Stage indexes: collecting = 0; HidingHardLinks 1, LoadingPreHashCache 2, PreHashing 3, SavingPreHashCache 4, LoadingHashCache 5, FullHashing 6, SavingHashCache 7. The cache stages emit progress even with caches off.
  - czkawka caps its own percentages at 99; progress messages arrive about every 200 ms.
  - Symlinks and junctions are not followed by traversal (must be proved by test).
- Adapter flags already right: `CheckingMethod::Hash`, `HashType::Blake3`, cache off, prehash cache off, min size 1, hide hard links, `DeleteMethod::None`.
- All 39 Stitch pages carry the same inline `tailwind.config`, 196 inline `onclick` attributes and inline scripts: a strict CSP requires moving them into files.

## 1. Conventions for every phase

- **Branches:** `feat/p<N>-<name>`, each from the previous phase's finished branch, merged in order.
- **Test kit:** new `crates/testkit` (dev-only) builds fixtures in a temp dir with a SHA-256 manifest: junctions (`mklink /J`), hard links, `subst`, Unicode names, and a synthetic large snapshot. Never the developer's real files.
- **Platform crate:** new `crates/platform` with safe Windows API wrappers, one module per concern (`power`, `shell`, `drives`, `known_folders`, `paths`, `registry`, `elevation`, `fatal`), all declared in WP1.0.
- **Commands:** WP1.0 reduces `src-tauri/src/lib.rs` to the builder and one `generate_handler!` list with stubs for every planned command (returning `not_implemented`). Commands live in `src-tauri/src/commands/{app,scan,results,files,settings,report,licence,diagnostics}.rs` plus `state.rs` and `error.rs`. IPC errors are `{code, message}` with stable codes (`drive_disconnected`, `needs_confirmation`, `missing`, `trial_exhausted`, …).
- **Engine modules:** `crates/core-engine/src/{engine,params,progress,results,roots,protections,completion,drives}.rs`.
- **Per package:** `cargo fmt --check`, `cargo clippy -D warnings`, targeted tests, release-mode click-path.
- **Safety review:** any change touching plan sections 1 or 4 gets a separate review before merge.
- **Agents:** Sonnet plans, builds and reviews; Haiku runs routine work (builds, tests, searches). Edits run in parallel by file ownership; Rust builds are serialised (one target directory).

## 2. Phases

### Phase 1 — Core functionality (`feat/p1-core`)
WP1.0 first and alone: module split, command stubs, testkit and platform skeletons, IPC error type, domain types for paged queries. Then in parallel:

| WP | Owns | Work |
|---|---|---|
| 1.A Storage | `crates/storage` (new), `commands/results.rs` | SQLite snapshot (`rusqlite` bundled): `scan`, `grp`, `file` tables, `PRAGMA user_version`. Whole scan written in one transaction; the old snapshot survives a crash. `get_result_summary`, `get_filter_options`, `query_groups` (search name/path/extension, filters, 6 sorts, offset/limit), `file_path(file_id)`. One-time import of `last_scan.json`. Indexes on sort keys and lower-cased name/path. |
| 1.B Scan lifecycle | `commands/scan.rs`, `state.rs`, `core-engine/{completion,results}.rs` | Failure reasons (`drive_disconnected`, `folder_not_accessible`, `no_locations`, `crashed`). Roots checked before (exist, readable) and after (still exist): a vanished drive is Failed, never "no duplicates". czkawka `get_text_messages()`: critical = Failed; warnings/errors = skipped count + first 20, full list to the log. "Interrupted": marker written at start; the next launch shows `state_scan_interrupted` once and keeps the old snapshot. Cancel/fail never overwrite the snapshot. `get_app_state`. |
| 1.C Roots and settings | `core-engine/roots.rs`, `commands/settings.rs` | Normalise; drop nested and duplicate roots (path-component, case-insensitive). `check_locations` (ok / missing / unreadable). Atomic `settings.json` write; settings validation. |
| 1.D OS integration | `crates/platform/{power,shell}.rs`, `commands/files.rs`, `src-tauri/Cargo.toml`, `main.rs` | Single instance (`tauri-plugin-single-instance` 2.5.x, focuses the window). Sleep prevention: RAII `SetThreadExecutionState(ES_CONTINUOUS \| ES_SYSTEM_REQUIRED)` on the scan thread. Reveal: `SHParseDisplayName` + `SHOpenFolderAndSelectItems` (COM thread; fallback opens the parent). Open: `ShellExecuteW("open")` by `file_id`; executables/scripts/shortcuts/installers return `needs_confirmation` and are re-sent with `confirmed: true`. Missing file → `missing`. Long paths via `\\?\`. |
| 1.E UI wiring | `ui/app/wire/{results,start_scan,scan_progress}.js`, state pages | Results through `query_groups` (100 groups a page, search debounce), 6 sorts, all states (no duplicates, failed, interrupted, drive disconnected, folder not accessible, search empty, path missing), skipped-files line, executable confirm dialog. Previous Results uses the same query. |

IPC: new `get_app_state`, `check_locations`, `query_groups`, `get_result_summary`, `get_filter_options`; `reveal_file`/`open_file` take `{file_id, confirmed?}`; `scan_status` gains `reason_code`, `skipped_count`, `interrupted_previous`; `get_results` removed.

Tests: nested-root dedupe; schema migration; every sort/filter/search; atomic write with a leftover temp file; missing root → Failed and snapshot unchanged; cancel → snapshot unchanged; simulated crash mid-write → old snapshot loads; locked file (`FILE_SHARE_NONE`) → skipped 1; Unicode names round-trip. Manual: quit mid-scan → Interrupted; unplug USB mid-scan; launch twice; idle PC during a long scan; open an `.exe` → confirm; reveal a deleted file → missing message.

Exit: every PRD state page reachable from a real condition; first `query_groups` page on a 20,000-group snapshot under 200 ms; `lib.rs` unchanged after WP1.0.

### Phase 2 — Scan safety, plan 4.1–4.5 (`feat/p2-safety`)
WP2.0 first: freeze `ProtectionSet`, `ResolvedRoots`, `CompletionReport`. Then 2.A–2.D in parallel, then 2.E and 2.F.

| WP | Owns | Work |
|---|---|---|
| 2.A Protections | `core-engine/protections.rs`, `platform/{known_folders,registry}.rs` | Resolved at run time on every selected volume: Windows dir, any dir containing `System32\config`, per-volume list (4.1), Program Files/ProgramData via `SHGetKnownFolderPath`, top-level `Program Files*`, per-profile `AppData\Local\Programs` and `WindowsApps`, ClearVault's own data folder (always). Cloud: every `SyncRootManager` `UserSyncRoots` value plus `%OneDrive*%` (always excluded). Resolution failure → fail closed. `get_default_exclusions`; `check_locations` adds protected/cloud ("Will be skipped (protected location)"). Exclusions re-applied to every result row. |
| 2.B Aliases, junctions | `core-engine/roots.rs`, `platform/paths.rs` | Resolve roots with `GetFinalPathNameByHandleW` (handles `subst` and mapped drives; dedupe). Junctions/symlinks never followed. `\\?\` for access, normal form on screen. |
| 2.C Drives | `core-engine/drives.rs`, `platform/drives.rs` | `GetLogicalDrives`, `GetDriveTypeW`, `IOCTL_STORAGE_QUERY_PROPERTY` bus type (USB = removable even if "fixed"). CD-ROM and RAM disks hidden; unavailable drives shown, not selectable; network unticked. `GetDiskFreeSpaceExW`. sysinfo removed. |
| 2.D Completion rules | `core-engine/{completion,engine}.rs`, `core-engine/tests/safety.rs` | Plan 4.2 (roots at start and end, no critical, not cancelled, no panic). Post-check every result file's size and modified time; drop changed rows, count "changed during scan", drop groups below 2; recompute totals. |
| 2.E UI | `wire/start_scan.js`, `start_scan.html`, `wire/results.js` | Protected / cloud / unavailable badges; skipped locations; "changed during scan" count. |
| 2.F Protection-off (4.7) | `platform/elevation.rs`, `main.rs`, `commands/settings.rs`, `wire/settings.js` | Off only if `HKLM\SOFTWARE\Innovizta\ClearVaultCA\ProtectionOff` **and** the user preference say off. Toggle relaunches the exe elevated (UAC) to write the flag; Restore Defaults turns protection on without admin. Wire `dialog_administrator_permission_required.html`. |

Tests: path-component matching (`C:\Windows` vs `C:\WindowsApps2`); mock `X\Windows\System32\config` gives no results; case differences; trailing dot/space; junction loop; hard link counts once; `subst` alias → one root; nested roots; file modified mid-scan dropped and counted; cancel at each stage within 2 s; results match an independent SHA-256 manifest. Admin-only, manual: VHD second Windows volume; USB reporting as fixed. Manual: real OneDrive excluded; USB unplugged mid-scan; protected folder badge.

Exit: plan section 8 safety suite passes; fixture contents, sizes and modified times unchanged after every scan.

#### Phase 2 — changes made along the way (user decisions, 2026-12-06)
| # | Change | Status |
|---|---|---|
| 2.G | **Files are never opened or run.** "Open File" removed from the results menu, `open_file` unregistered. Double-click, Enter and "Show in Windows Explorer" only open Explorer with the file selected. | Done, tested (15730a4) |
| 2.H | **Skip list from research:** per-volume `DumpStack.log(.tmp)`, `MSOCache`; `AppData\Local\Temp`, `%TEMP%`, `AppData\Local\Packages`. Clutter and disk images never reported: `*.vhd(x)`, `*.vmdk`, `*.vdi`, `*.tmp`, `desktop.ini`, `thumbs.db`, `ehthumbs.db`, `.ds_store`, `~$*`. | Done, tested (00ddf4f) |
| 2.I | **Three independent protection switches** (Windows system folders, installed applications, Recycle Bin) replace the single master switch. Admin approval (UAC) is needed once per PC, the first time any switch is turned off; turning on never asks. Old `built_in_protections_enabled` migrates. | Done, tested (7f8a141): each switch saves alone, no UAC on this PC |
| 2.J | **Cloud folders switch** "Skip OneDrive and other cloud folders", on by default, no admin prompt. Detection: SyncRootManager (HKCU+HKLM), `%OneDrive*%`, `HKCU\Software\Microsoft\OneDrive\Accounts\*\UserFolder`; Known-Folder-Move folders covered because they sit under the sync root. Location screen hint under the cloud badge. Verified with a temporary Cloud Filter API sync root (no OneDrive on the dev PC). Known limit: Google Drive "stream" as its own drive letter. | Done (5e8cb78); switch saves alone with toast, no UAC. Badge not seen live (no cloud root on dev PC) |
| 2.K | **Menu locked while scanning** (stage 2). Leaving through the menu used to cancel the scan silently. Now the Menu button is disabled with a tooltip until the scan ends; Cancel Scan (with confirm) is the only way out. Close button / Menu Exit ask first. | Done, tested |
| 2.L | **App, not browser:** the WebView2 right-click menu (Back, Refresh, Save as, Print) is hidden; F5/Ctrl+R, Alt+←/→, Ctrl+P/S/U/F/N, F12, zoom keys, Ctrl+wheel and mouse back/forward buttons are blocked. Text boxes keep Cut/Copy/Paste; our own row menu still works. (`ui/app/app.js`) | Done, tested |
| 2.M | **Add Folders** confirmed folder-only (Windows folder picker, multi-select); a file path can't be selected. | Checked, no change |
| 2.N | **Restart is acceptable** for settings that need it (affects Phase 4). | Decision |
| 2.O | **Alt+F4 / taskbar close during a scan** now asks "Close ClearVault CA?" like the ✕ button (it used to close at once). A normal close cancels the scan cleanly, so "Scan Interrupted" appears only after a crash or forced kill. (`wire/scan_progress.js`, `onCloseRequested`) | Written, next build |
| 2.P | **Step 1 file count** ("Files found") was hidden by the page helper; now always shown. Counts use Indian grouping. Time estimate reads "About N min left in this step" (it covers the current step only). | Written, next build |
| 2.Q | **Activation wording:** V1 is offline-only, so the sidebar reads "Licence Key" / "Activation Request" instead of "Online/Offline Activation", and the request page no longer implies an online route. | Written, next build |

#### Manual test pass (next build) — must all pass before Phase 2 merges
1. Settings: each of the three protection switches toggles alone; no UAC prompt on this PC (flag already set); turning all on removes the red warning and the amber banner on the location screen.
2. UAC on a PC without the flag: Decline → switch stays on with a message; Accept → off.
3. Cloud switch: on → a folder inside a cloud root shows "Cloud folder – Will be skipped" + Settings hint; off → no badge, folder scanned. No admin prompt.
4. During a scan: Menu is greyed out with tooltip; ✕ asks before closing; Cancel Scan asks; Menu unlocks on results / no-duplicates / failure screens.
5. During a scan: right-click shows no browser menu; F5, Ctrl+R, Alt+←, mouse back button do nothing; the scan keeps going.
6. Results: right-click row → only "Show in Windows Explorer" and "Copy Full Path"; search box right-click still offers Cut/Copy/Paste; Ctrl+C/Ctrl+V work in the search box.
7. Alt+F4 mid-scan → "Close ClearVault CA?" prompt; Continue Scanning keeps it running; Close Application exits. Killing the process (Task Manager) mid-scan → next start shows "Scan Interrupted", previous results kept.
8. Regression: protected badges (C:\Windows, Temp), clutter files absent from results, skipped-locations note.

**Results, release build 3805c34 (2026-12-06):** 1 pass. 2 needs a PC without the flag. 3 switch passes; badge not checked (no cloud root here). 4 pass (menu greyed, ✕ and Cancel ask, menu unlocks). 5 pass. 6 pass (row menu has 2 items). 7 failed as written: Alt+F4 closed without asking → fixed as 2.O, retest. 8 not yet rechecked. Also passed: 5-step progress with time estimate; trial 2 scans → "Trial Scans Have Been Used" page, 50-group A–Z limit with note; activation with a test key (lower-case key accepted, `|` in name rejected), licensed scan shows all 3,003 groups. Retest 2.O–2.Q on the next build.

#### WP2.0 contract (frozen; signatures change only by agreement)
All stubs compile and **fail closed** (return `Err`, or "protected"/"excluded"). Owners replace bodies only; they do not rename or re-type items. Shared Cargo edits (core-engine already depends on `platform` and `thiserror`) are done.

| Item | Signature | Owner | Fail-closed rule |
|---|---|---|---|
| `platform::PlatformError`, `platform::Result` | `NotImplemented / NotFound / Os{api,code} / Unsupported` | shared | Every wrapper returns `Result`; callers treat `Err` as unsafe. |
| `platform::known_folders` | `enum KnownFolder{Windows,ProgramFiles,ProgramFilesX86,ProgramData,Profile,LocalAppData}`; `get(KnownFolder)->Result<PathBuf>`; `user_profiles()->Result<Vec<PathBuf>>` | 2.A | `Err` aborts protection resolution. |
| `platform::registry` | `read_hklm_dword/read_hklm_string(subkey,value)->Result<Option<_>>`; `write_hklm_dword(..)->Result<()>` (2.F); `user_sync_roots()->Result<Vec<PathBuf>>` | 2.A (2.F write) | Missing value is `Ok(None)`; unreadable key is `Err`. |
| `platform::paths` | `final_path`, `to_access_form`, `to_display_form(&Path)->Result<PathBuf>`; `is_reparse_point(&Path)->Result<bool>` | 2.B | `Err` on a root is a scan error; `Err` from `is_reparse_point` means "do not follow". |
| `platform::drives` | `logical_drives()->Result<Vec<PathBuf>>`; `drive_type(&Path)->Result<DriveType>`; `bus_type(&Path)->Result<BusType>`; `disk_space(&Path)->Result<DiskSpace>` | 2.C | `disk_space` `Err` = drive unavailable, not selectable. |
| `platform::elevation` | `is_elevated()->Result<bool>`; `relaunch_elevated(&[OsString])->Result<()>` | 2.F | `Err` = not elevated. |
| `core_engine::protections` | `enum ProtectionReason{Protected,Cloud,AppData}`; `ProtectionSet` (`from_entries`, `entries`, `classify(&Path)->Option<ProtectionReason>`, `is_excluded(&Path)->bool`); `resolve_protections(volumes:&[PathBuf], &AppSettings, own_data_dir:&Path)->Result<ProtectionSet, ProtectionError>` | 2.A | No public empty set. Any resolution failure is `Err`, never a partial set. Stub `classify` says "Protected" for everything. Cloud and `own_data_dir` stay excluded with protection off; custom excluded folders enter as `Protected`. Matching is by component, case-insensitive, `\?\` and trailing dot/space normalised. |
| `core_engine::roots` | `ResolvedRoot{display, access (\?\), volume_key}`; `SkipReason{Protection(ProtectionReason),Unavailable,Missing,Unreadable}`; `SkippedRoot{path,reason}`; `ResolvedRoots{scan_roots,skipped}`; `resolve_roots(&[PathBuf], &ProtectionSet)->Result<ResolvedRoots, RootsError>`; existing `normalize_roots` reused | 2.B | Unresolvable root = `Err`, never dropped silently; empty `scan_roots` = `Err(NoUsableRoots)`. |
| `core_engine::drives` | `list_drives()->DomainResult<Vec<DriveInfo>>` (same signature, used by the `DuplicateScanner` trait); `domain::DriveInfo` gains `selectable: bool`, `usb: bool` next to existing `available` | 2.C | Unavailable drive: `available=false`, `selectable=false`. Network and removable never preselected. Legacy fields `root,label,kind,total_bytes,free_bytes,preselected` unchanged for `start_scan.js`. |
| `core_engine::completion` | `CompletionOutcome{Completed,Cancelled,Failed(ScanFailureReason)}`; `CompletionReport{outcome,skipped_count,changed_during_scan,skipped_locations}` + `CompletionReport::from_end(&ScanEnd, changed, Vec<SkippedRoot>)`; `post_check(&mut ScanResult)->Result<u64, PostCheckError>` (count dropped) | 2.D | `post_check` `Err` = scan Failed (`Internal`), nothing saved. `ScanEnd`/`run_scan` unchanged for now; 2.D calls `post_check` between the engine and `persist` and feeds the count into `SnapshotMeta.changed_during_scan`. |
| `domain::LocationStatus` | adds `Unavailable` (`protected`, `cloud` already exist; serde snake_case). Consts `MSG_LOCATION_PROTECTED` ("Will be skipped (protected location)"), `MSG_LOCATION_CLOUD` ("Will be skipped (cloud folder)"), `MSG_LOCATION_UNAVAILABLE` | 2.A wires `check_locations` | The JS treats unknown non-ok statuses as non-blocking notices; `protected`, `cloud` and `unavailable` are not in its blocking list. |

Not changed by WP2.0: `built_in_windows_exclusions()` and `default_c_user_folders()` (the engine still uses the first until 2.D swaps in `ProtectionSet`), `check_locations_blocking`, `get_default_exclusions` (still `not_implemented`), `start_scan`.

### Phase 3 — Reports (`feat/p3-reports`)

| WP | Owns | Work |
|---|---|---|
| 3.A Excel | `reporting/src/{excel,model}.rs` | `ReportModel` is the single source of totals for screen, Excel and PDF. "Summary" sheet (title, organisation, date, locations, three totals, skipped count, trial label); "Groups" sheet(s), one row per file, new sheet after 1,000,000 rows, groups never split. Strings only (no formulas: blocks formula injection from names like `=cmd()`). Frozen header, autofilter, widths, constant-memory mode. Temp file then rename; refuse to overwrite a file that is in the results. |
| 3.B PDF | `reporting/src/pdf/{mod,fonts,shape,layout}.rs` | `krilla` 0.8.x (compressed, subset fonts) with our own text pipeline: `unicode-bidi` runs → grapheme/script split → font per script → per-character cmap fallback (never splitting a cluster, ZWJ/ZWNJ) → `rustybuzz` shaping → `draw_glyphs`. Windows fonts found via the registry `Fonts` key: Segoe UI (Latin, Greek, Cyrillic, Arabic, Hebrew), Nirmala UI (Indic), Microsoft YaHei / Yu Gothic (CJK), Malgun Gothic (Hangul). Embedding allowed only when the font's `fsType` permits subsetting; no Microsoft font is shipped. Fallback: bundled Liberation Sans, Noto (OFL) only where a PC lacks the system font. Missing glyph prints U+FFFD. Paths wrap at `\`, `/` or a grapheme boundary; header, footer, page numbers. `genpdf` removed. **Spike gate first:** a one-page PDF with Malayalam, Hindi, Tamil, Arabic, Hebrew and CJK names, checked in Edge, Acrobat and by text extraction. If Indic conjuncts are wrong, fall back to WebView2 print-to-PDF. |
| 3.C Organisation name, UI | `commands/report.rs`, `wire/results.js` | Decided: no new field. Reports show the organisation from the activated licence only; before activation they show "TRIAL VERSION". Report state pages (success, Excel failed, PDF failed) wired. `export_report {source, format}`. |

Tests: 1,000,000-row split on a synthetic 2.5M-row result; formula-injection names; totals identical in `ReportModel`, Excel (re-read with `calamine`) and PDF text; bidi order; fsType gate; PDF size budget; read-only target → failure state. Manual: Excel opens in Excel; PDF in Edge and Acrobat with readable Malayalam, Arabic, CJK and working copy-paste.

Exit: totals match across screen, Excel and PDF; scripts render correctly; 200,000-row Excel in under 20 s.

**Results screen filters (user decision 2026-12-06, built in Phase 3, same categories as the report):**
- File type as categories with counts, only those present: Documents (pdf, doc/docx, xls/xlsx/xlsm, csv, txt, rtf, odt/ods, ppt/pptx), Images, Videos, Audio, Archives & backups (zip, rar, 7z, bak, …), Email (pst, ost, msg, eml), Accounting data (Tally, QuickBooks), Other. Exact extensions still searchable (".xlsx").
- New default sort "Space used by extra copies (highest first)" = size × (copies − 1), same wording as the summary card; also Largest file, Most copies, File name A–Z, Recently modified. (The trial still *keeps* the first 50 groups A–Z; only the display sort changes.)
- New "Last modified" filter: Any / over 1 year ago / over 3 years / over 5 years.
- Search unchanged. Drive / Location filter unchanged. **File Size filter removed** (user, 2026-12-06). "Same / different folders" filter: not wanted.

**Report contents (fixed by the user 2026-12-06; design follows the contents):**
1. Summary: organisation (licence) or TRIAL VERSION, scan date, locations scanned; key figures (files scanned, files with duplicates, extra copies, space used by extra copies); one plain sentence on where most duplicate space is.
2. Breakdown with graph + small table: by file type; by drive/location; top folders; by size of one copy; by age (year last modified).
3. Top 10 duplicates by space (one-page highlight).
4. Full list: every group and every copy (no cap in the full version; trial = 50 groups), biggest first; file name, full path, size, modified date. Excel always has everything.
5. Review / sign-off box (Reviewed by, Signature, Date, Remarks).
6. Short closing note, 2–3 lines: read-only, exact-content matches, not a certificate of compliance. No method/limitations page, no definitions, no scan internals, no skipped-locations page.
- Very large lists: before exporting a PDF whose estimated page count is large, the app asks: "This PDF will be about N pages. Continue, or export Excel only?" (threshold set in code, e.g. > 300 pages).
- Excel: Summary, Duplicate Groups / All Files (split at 1,000,000 rows, groups never split), By Type, By Location; strings/numbers only, no formulas.

**Spike gate result (2026-12-06): PASS.** krilla 0.8.2 + rustybuzz 0.20.1 + unicode-bidi 0.3.18 + unicode-script + unicode-segmentation, own pipeline, `draw_glyphs`. Malayalam (conjuncts, chillus), Hindi, Tamil, Arabic (joined, RTL, digits), Hebrew, Chinese, Japanese, Korean, mixed Latin+Arabic paths and long wrapped paths render correctly (matches Edge reference). Windows fonts (Segoe UI, Nirmala, YaHei, Yu Gothic, Malgun) all fsType 0x0008, so subset embedding is allowed. One page with 5 fonts = 65 KB. Lessons: force LTR base direction for file names (as Explorer does); put Common characters (digits, punctuation, spaces) in Segoe UI. Copy/paste of Indic text depends on the PDF reader (PyMuPDF good, pypdf garbles some), so the report promises correct display, not perfect copy/paste. Still to check: Acrobat and Edge viewer. WebView2 print fallback not needed. Spike code: scratchpad `pdfspike/`.

**Status (2026-12-06): built and committed (80850cc); code review running.** Notes: the Liberation fallback fonts were dropped (Windows system fonts only; on a PC without Segoe UI the PDF fails and the app suggests Excel). Large-PDF question is an in-app dialog (Cancel / Create PDF anyway / Create Excel instead). Open: Excel Indian number format not checked in Excel itself; SQL sort/filter timing measured at 20k rows, 200k still to check (6.D); PDF still to check in Edge and Acrobat.

### Phase 4 — Engine flags and per-scan threads (`feat/p4-engine`)
> **Changed 2026-12-06:** the user accepts an app restart for settings. Keep the start-up thread pool (`apply_performance`); do **not** build a per-scan pool. Phase 4 is reduced to the flags in `params.rs` with tests, and the Settings toast says "applies after restart". The per-scan pool bullet below is dropped.

- All czkawka settings in one `params.rs` function, each asserted by a unit test: Hash + BLAKE3, prehash cache off, cache off, min size 1, hide hard links, recursive, no reference folders, no dry run, no trash, no JSON save, delete method none, no extension filter, no outdated-cache deletion. Confirm `set_config_cache_path` writes nothing with caches off; drop it if it does.
- Replace `apply_performance` with a per-scan `rayon::ThreadPoolBuilder::new().num_threads(n).stack_size(DEFAULT_WORKER_THREAD_SIZE)` and `pool.install(|| finder.search(..))`. Plan 4.3: Low = 2, Balanced = half the cores (min 2), High = all. Never call `set_number_of_threads`; remove the startup hook. Applies to the next scan, no restart; the Settings toast changes accordingly.
- Tests: thread count probe inside the pool; two scans with different settings back to back; flags read back via `get_cd()`. Manual: change Low → High, scan without restarting, CPU use changes.

### Phase 5 — Progress (`feat/p5-progress`)
- Five fixed steps (never czkawka's 0–7): 1 Finding files (indeterminate + live count), 2 Preparing (hard links), 3 Quick comparison (prehash, bytes), 4 Full comparison (bytes), 5 Checking results (our post-check). Cache stages fold into the previous step.
- `ScanStatus` gains `step`, `step_count`, `step_label`, `step_percent` (none = indeterminate), `count`.
- Never backwards: step index only rises; within a step percent = max(previous, floor(100 × done / total)), capped at 99 until the step ends; shrinking totals ignored; zero-work steps complete at once. The UI also keeps the maximum shown and eases the bar with a CSS transition.
- Display: "Step 3 of 5 · Quick comparison", real bar on steps 3–5, moving bar with "N files found" on step 1, elapsed time throughout. No overall percent (no honest weights). No word "hashing" on screen.
- Tests: scripted progress sequences (out of order, shrinking, zero totals) give monotonic output; 5,000-file corpus shows real percentages; manual: 10 scans with no backward movement.
- **Added 2026-12-06 (user saw the moving placeholder bar on a 22-lakh-file C: scan):** rough "About N min left" on steps 3–4 only, after ≥15 s in the step and ≥5 % progress, smoothed, hidden when unreliable, always worded "About". Started early, in parallel with Phase 2 wrap-up. Manual pass also checks: menu lock (2.K) and browser-key blocking (2.L) still hold on the new progress page.

**Status (2026-12-07): code done.** Covers the five fixed steps, the never-backwards bar, the menu lock, "About N min left" on steps 3–4 only, the clean start page (commit 4e4c1fa), and the 5,000-file progress test (c060399). Manual checks still to do:

- Manual checks (user, next build):
  - 10 scans with no backward movement.
  - Time left shown only on steps 3–4.
  - Step 5 visible.
  - Menu lock (2.K).
  - Browser-key blocking (2.L).
  - Alt+F4 retest (2.O).

### Phase 6 — Crash hardening and performance (`feat/p6-hardening`)

| WP | Owns | Work |
|---|---|---|
| 6.A Logging, panics | `src-tauri/src/{logging,panic}.rs`, `commands/diagnostics.rs` | `tracing` + `tracing-appender` (daily file in `logs`, keep 7), following `diagnostic_logging_enabled`. Panic hook logs panic + backtrace; `panic = "unwind"` kept. Log ZIP export (`zip`, deflate only); paths redacted by default. |
| 6.B Errors, recovery | all crates, `commands/*` | Deny `unwrap`/`expect` outside tests. Fatal start errors → native message box. Corrupt `settings.json` → set aside, defaults, one-time notice. Corrupt SQLite → integrity check, quarantine, "no previous scan". IPC validation (root count/length/form, excluded folders ≤ 500, known `file_id`, bounded strings). |
| 6.C CSP, compiled Tailwind | `ui/tailwind.config.js`, `ui/package.json`, `scripts/build-css.*`, `ui/app/*.html`, `ui/app/js/*`, `tauri.conf.json`, `capabilities/default.json`, `src-tauri/build.rs` | Extract and check the 39 page configs are identical → one `ui/tailwind.config.js` (Tailwind v3). Build `vendor/tailwind.css` with the Tailwind v3 CLI; remove `vendor/tailwind.js` and inline configs. Codemod inline scripts into `ui/app/js/<page>.js` and the 196 `onclick` into `data-action` delegation. CSP `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src ipc: http://ipc.localhost`. Minimal capabilities; app commands restricted in `build.rs`; no devtools in release. |
| 6.D Large results | `storage`, `wire/results.js`, `ui/app/vendor` | Virtualised list (`@tanstack/virtual-core`, bundled) over `query_groups`. 200,000-file synthetic snapshot: first page, sort and search under 1 s, smooth scrolling, bounded memory. One real scan of 200,000 tiny files. |

| 6.E Busy and low-end servers (user, 2026-12-06) | `core-engine`, `src-tauri` | Clients run this on old servers (2 cores, 4 GB RAM, 10k RPM disks) that are also file servers or domain controllers with ~10 PCs using them. (1) (Changed beta 3, BETA3_C1: only Low runs in background mode; Balanced and High run at normal priority.) Scan worker threads run in Windows background mode (`THREAD_MODE_BACKGROUND_BEGIN`): lowest disk and memory priority, so users' file requests go first and their cached files are not pushed out. (2) "Low" = 1 reading thread (gentlest on hard disks); Settings text "Low: for servers in use". (3) Measure peak memory per million files; publish minimum requirements (Windows 10/11 or Server 2016+, 64-bit, 2 cores, 4 GB RAM, 8 GB recommended) and advice: on busy servers run full scans after office hours or one shared folder at a time. (4) Load test on the Server 2016 box: app limited to 2 cores, continuous SMB copies from another PC; measure copy speed and file-open delay with no scan, normal scan, background mode. |
| 6.F Small screens | `src-tauri/src/lib.rs` | Done in Phase 3 commit: window opens maximised when 1240×820 does not fit (1024×768 servers). Check layout at 1024×768 on the server. |

Tests: worker panic → Failed, not a crash; panic writes a log; logging off writes nothing; ZIP contains no paths; each corrupt-file recovery; bad-path IPC cases; no CSP violations; screenshot comparison of the 10 main pages before/after compiled Tailwind.

Exit: no CSP violations; 200,000 benchmark passes; an injected panic never kills the window.

**Status (2026-12-07): code done, pushed.** Chunks C1–C17 (see `docs/plan/PHASE6_PLAN.md`), Opus final review fixes, then a release click-through of the built app found and fixed: results list never loaded (`query_groups` required `extensions`, broken since Phase 3); Diagnostic Logging switch did nothing (since Phase 2); logging recorded no scan activity (now app start, scan stages and end, report, settings and licence events, no paths); Restore Defaults wording (PRD addendum 4); developer note in shown notices; main-thread crash (WebView2 cannot start) now shows the fatal message box. Appearance hidden for V1 (dark mode never built; user decision). 6.D virtual list dropped (paging + 200k storage test instead). MSI installed and uninstalled cleanly on the Server 2016 box (WebView2 installed by the MSI, version guard passed at build 14393, ProgramData folder with Users modify, Start menu and desktop shortcuts). Open: 6.E load test and 1024×768 check on the server (user); "Files scanned" in reports is a lower bound (czkawka gives no final count) — improve in a later version.

### Phase 7 — Trial and licensing (`feat/p7-licensing`)
- **7.A Wire `crates/licensing`:** `get_licence_info`, `create_activation_request {licence_key, organisation}`, `export_activation_request` (`.cvreq`), `import_activation_response` (file or text), launch screen. Key `CVCA-XXXX-XXXX-XXXX-XXXX` (Crockford base32, check digit). Licence ID = first 16 hex of SHA-256(signed response). Machine ID = MachineGuid + system volume serial. Production public key from the client. Errors mapped to the existing dialogs.
- **7.B Trial:** on completion keep only the first 50 groups A–Z before storing; count rises on completion only (zero duplicates counts; cancel/fail don't); `start_scan` → `trial_exhausted`; reports and cards count the 50 with a trial label.
- **7.C Storage:** `%ProgramData%\ClearVaultCA` created by a WiX fragment granting Users modify; atomic writes, HMAC, registry mirror; clock-rollback detection. Offline trial is a deterrent only (tell the client).
- **7.D UI:** trial welcome, trial exhausted, licence management, activation pages and dialogs, launch behaviour per PRD Addendum 3.
- Tests: keygen-cli → app round trip; tampered signature; wrong machine; bad key format/check digit; clock rollback; corrupt licence; trial counting; exactly 50 groups A–Z stored. Manual: PRD 15.2 offline items on a clean VM; upgrade keeps the trial count.

### Phase 8 — Delete selected duplicates (`feat/p8-delete`)
Plan, decisions, chunks and tests: `docs/plan/DELETE_PLAN.md` (GitHub issue #4). Branches off `feat/p6-hardening` by the user's decision. Decisions are recorded in PRD Addendum section 11.

**Status (2026-12-07):** chunks 1-9 built and reviewed; chunk 10 prep done (version 0.9.3, unconfirmed-delete labels fixed in reports, install guide note). Manual delete tests pending (user, this PC and Server 2016 box); beta 4 MSI not built yet.

### Phase 9 — Reports and deletion log per scan (`feat/p9-reports`)
Plan, decisions and chunks: `docs/plan/REPORTS_PLAN.md`. Branches off `feat/p8-delete` by the user's decision. Decisions are recorded in PRD Addendum section 12.

**Status (2026-12-08):** chunks 1-7 built (version 0.9.4, beta 5); end-to-end checklist on this PC and the Server 2016 box pending; not pushed.

### Then — Release (plan section 9)

**Release checklist (2026-12-07; all phases code-complete):**
| Item | Who | State |
|---|---|---|
| LGPL-2.1: accepted by the user for V1 (2026-12-07); compliance statement in the notices points to the public source repo + 3-year written offer. The GitHub repo must stay public (or the offer honoured) | User | Done |
| Production key pair: generated 2026-12-07 with `keygen-cli generate-keys` into `Documents\ClearVault-Keys` on the dev PC (outside the repo); public key in `crates/licensing/keys/production_public_key.hex`; builds no longer use the test key. Owner must back up `private_key.hex` to two offline places | User | Done (backup: user) |
| Code signing: not for V1 (no budget, user 2026-12-07). Installer is unsigned: SmartScreen shows "Windows protected your PC" (More info → Run anyway); write this in the install guide. Later: Azure Trusted Signing or SignPath Foundation (free for open source) | User | Accepted |
| Support email and website in About (support@innoviztatechnologies.com, www.innoviztatechnologies.com) | Client | Done |
| Server 2016 by RDP: trial screens, 2 scans then trial used, PDF, 1024×768 layout; 6.E load test | User | To do |
| PDF in Edge and Acrobat; Excel Indian number format in Excel; screenshot pass of main screens | User | To do |
| Phase 2 manual tests 2, 3, 7, 8; Phase 5 manual checks | User | To do |
| Clean Windows 10 and Windows 11 install, upgrade over an older build keeps the trial count, uninstall | User | To do |
| Beta 3 tester fixes (issue #2 scan priority, #3 one-page activation) merged into `feat/p6-hardening` (2026-12-07) | Us | Done |
| Manual delete tests (DELETE_PLAN chunk 10) on this PC and the Server 2016 box, in a Remote Desktop session: Recycle Bin, permanent, USB, network, locked and read-only files, Stop, Try again | User | To do |
| Merge `feat/p6-hardening` (contains all phases) into `main`; tag `v1.0.0`; version number in `tauri.conf.json` | Us after review | After the above |

Signed MSI; upgrade/uninstall; Defender and SmartScreen; Windows 10 and 11 clean machines; `THIRD_PARTY_NOTICES` with full licence texts (LGPL-2.1 and MPL-2.0) and where to get the `rawler` and `symphonia` source; LGPL-2.1 accepted by the user for V1 (2026-12-07; no separate legal review); real About details; no placeholders; ProgramData ACL on the installed build.

**Installer (2026-12-06):** WiX MSI bundles the WebView2 offline installer (`webviewInstallMode: offlineInstaller`), run only when WebView2 is missing; works without internet (+~130 MB). The Visual C++ runtime is linked statically and the UCRT is part of Windows 10/Server 2016+, so WebView2 is the only prerequisite. To do: stop cleanly with a clear message on Windows older than 10 / Server 2016; bundle `THIRD_PARTY_NOTICES.md` and show it from About (today About shows only the czkawka MIT text); add vendored tailwind.js (MIT) and Material Symbols (Apache-2.0) to the notices generator; regenerate notices after the last dependency change.

**Clean-PC test machine:** Windows Server 2016 trial box (SSH `innoviztawinserver2016`, 1024×768 screen, no WebView2, UAC on). Install like a normal user, check WebView2 install, ProgramData folder and permissions, trial, scan, uninstall. Admin-approval test needs a second admin account (the built-in Administrator never sees UAC prompts).

**Later app version, not V1: trim czkawka_core (user decision 2026-12-07; V1 ships the full czkawka_core 12.0.2 with `rawler` and `symphonia`; trim only after the base app is finished and tested).** Private copy in our repo as `crates/czkawka_core` from 12.0.2 (not a GitHub fork: forks of public repos cannot be made private); keep LICENSE_MIT and an origin note. Keep only the duplicate tool and the shared code it uses; remove the other 12 tools and their libraries, which removes `rawler` (LGPL-2.1, the relinking obligation) and `symphonia` (MPL-2.0). Proof: old and new engines give identical results on the same folders, safety tests and upstream duplicate tests pass. Tauri's own MPL crates (cssparser, selectors, …) remain and only need notices. Cost: upstream fixes copied by hand (check czkawka release notes before each of our releases).

## 3. Crates

| Crate | Version | Licence | Use |
|---|---|---|---|
| rusqlite (`bundled`) | 0.43 | MIT | snapshot |
| tauri-plugin-single-instance | 2.5.x | MIT/Apache-2.0 | single instance |
| tracing, tracing-subscriber, tracing-appender | 0.1 / 0.3 / 0.2 | MIT | logging |
| zip (deflate only) | latest | MIT | log ZIP |
| krilla | 0.8.x | MIT/Apache-2.0 | PDF (MSRV 1.92) |
| rustybuzz | as krilla | MIT | shaping |
| unicode-bidi, unicode-script, unicode-segmentation | latest | MIT/Apache-2.0 | text runs |
| skrifa | as krilla | MIT/Apache-2.0 | cmap, fsType |
| windows | latest | MIT/Apache-2.0 | Win32 APIs |
| calamine, lopdf (dev) | latest | MIT | report checks |
| Tailwind CLI v3.4, @tanstack/virtual-core | — | MIT | CSS, list |

Run a licence check (`cargo deny check licenses`) after each addition.

## 4. Risks
- PDF shaping of Indic scripts with our own layout is the largest risk: hence the spike gate and the WebView2 fallback.
- Font file names vary by Windows build: look fonts up through the registry.
- krilla needs Rust 1.92 or newer.
- Junction behaviour must be proved by test.
- Compiled Tailwind can differ slightly from the in-browser script: screenshot comparison.
- The CSP codemod touches all 39 pages: one commit.
- Low disk space: free-space checks with clear errors for reports and log ZIPs.
- Offline trial protection is a deterrent only.

## 5. Needed from the user or client
- Code-signing certificate (OV or EV).
- Support email and website for About.
- Production key pair (client runs `keygen-cli`; we embed the public key only).
- Decided 2026-12-06: organisation name from the licence only (no field); missing or tampered trial/licence data → trial treated as used (fail closed); logging off → crash notes only, no paths. Still to confirm: PRD Addendum 3 launch behaviour final.
- Test kit: clean Windows 10 VM, Windows 11 PC, USB stick, network share, real OneDrive account.
- LGPL-2.1: accepted by the user for V1 (2026-12-07).
- **Closed 2026-12-07:** the user accepted LGPL-2.1 for V1 without a separate legal review; the compliance statement in the notices is final (source on the public repo + 3-year written offer).

## 6. Disk strategy (C: about 7 GB free)
- Delete `target\debug`; keep only `target\release`.
- Iterate with `cargo check`/`clippy`; test one crate at a time in release (`cargo test --release -p <crate>`); whole workspace only at phase ends.
- Smaller debug info in the workspace `Cargo.toml` if debug builds are needed.
- If another drive becomes available, point `CARGO_TARGET_DIR` and `TEMP` at it.
- MSI only at phase ends; copy it out and delete `target\release\bundle`.
- Fixtures in the system temp folder, deleted by each test; the 200,000-file corpus uses tiny files or a synthetic snapshot.
- One Rust-compiling agent at a time.

**Later app version, not V1: dark mode / Appearance setting (user decision 2026-12-07).** No dark styles were ever built, so the Appearance page and sidebar entry were removed for V1; the saved setting stays "light" (`wire/settings.js` falls back to it). Restore the page from git history (`ui/app/settings_appearance.html` and the "Appearance" sections/nav items in the other `settings*.html`) once dark styles exist.
