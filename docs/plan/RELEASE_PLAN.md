# ClearVault CA — Beta 6 fixes and V1 release (0.9.6 RC → 1.0.0)

2026-12-09 (Wed). This is a plan only; none of it is built yet.

**Priority change (user, Wed evening): a DEMO build for a client on Thu 2026-12-10 comes first.** It holds everything the user sees (section 0). The activation code (chunk A) waits until after the demo.

**Goal.** Ship one release candidate, **0.9.6**, to testers by **Fri 2026-12-11**. If testers find nothing, release the same code as **V1 (1.0.0)** by **Sun 2026-12-13**. The user's one requirement: **everything we ship must work.**

**Inputs**
- Issues #7, #8, #9, #10, #13, #16, #17, #20, #21, #22, #23 and #24, with their comments.
- The user's decisions (section 1.1). They are final.
- The code on `main` at `50b6a26`:
  - `crates/storage` (`query.rs`, `schema.rs`, `lib.rs`, `paths.rs`, `tests.rs`);
  - `crates/domain`;
  - `crates/reporting/src/pdf/layout.rs` and `summary_tests.rs`;
  - `src-tauri/src/commands/{delete,report,settings,scan}.rs`, `reports.rs`, `deletion_log.rs`, `error.rs`;
  - `ui/app/wire/{results,results_delete,start_scan,settings,activation}.js`, `ui/app/js/scan_*.js`, the four `settings*.html` pages, `scan_results.html` and `scan_history.html`;
  - `docs/INSTALL.md`.
- The formats of `REPORTS_PLAN.md` and `DELETE_PLAN.md`, whose safety rules are unchanged. AGENTS.md rules apply: files are never opened or run; there is no "recoverable" or "reclaim"; reports say "supports", never "certifies".

**Process**
- **Opus** writes a short brief before each chunk and reviews the result.
- **Sonnet** builds one chunk at a time.
- **Haiku** runs the chunk's verification commands and reports the output, including printed timings.
- **Extra safety review:** chunk 1 changes what a delete run takes out of the results. It gets an Opus safety review before chunk 2 starts.

**Branch**
- `feat/beta6-tester-fixes`, off `main`.
- One commit per chunk. Commit messages use "Fixes #N" when a chunk closes an issue, otherwise "Refs #N". #17 takes "Refs #17" until its last item lands; that commit says "Fixes #17".
- Push and open a PR at the RC (chunk 12). Merging is the user's call.

**Disk**
- Release profile only. Build only the crates a chunk touches (`-p <crate>`).
- `--workspace` runs only in chunks 9 and 12.
- If free space drops below 2 GB, delete `target\debug` (never `target\release`) and tell the user.

**General rules**
- Keep it simple; do not over-engineer.
- No new features beyond this plan; no redesigns.
- Every cleanup item must point to code that was read or a measurement that was taken.

**Out of V1**
- #11, code signing: no budget; the install guide already explains SmartScreen.
- #15, trimming czkawka.
- #19, richer diagnostics.
- #14: won't fix. A normal close already waits through `shutdown_delete`; only a hard kill is affected. No code.
- #9: a docs note only (chunk 12).

---

## 0. Tiers (read this first)

**The order below replaces the run order in section 3.** Each tier is built in this order. If time runs out, the tail of the tier is cut, never the head.

### DEMO BUILD (Thu 2026-12-10): what the user sees

| Order | Chunk | Why it is in the demo |
|---|---|---|
| 1 | 0: baseline timings (10 min) | Needed to prove that search got faster |
| 2 | B: rename to "ClearVault" | The name is on every screen and report |
| 3 | 2: search rule and speed (storage) | Faster search, new rule (#23, #24) |
| 4 | 3: search UI | Hint, "in folder" tag, highlight |
| 5 | 4: instant expand/collapse | Visible speed (#24) |
| 6 | 7: plain one-page PDF | Reports (#22, #17.5) |
| 7 | 6: plain report errors | Reports (#7); `RecordUnavailable` removed with it (#8) |
| 8 | 5: button label, Settings text, toast, Restore dialog | #21, #17 items 2–4 |
| 9 | 1: missing files leave the results | #20 (with its safety review) |
| 10 | 9: function sweep (automated part) + **dev-build pass of the C rows**, then 11: fixes | Every visible feature and filter works |
| 11 | 13: visible UI/UX cleanup, time-boxed to 1 hour | Polish seen in the sweep |
| 12 | **D: demo installer** | Below |

**Cut line:** Thu 13:00. Whatever has not started by then is left out of the demo and moves to the RC tier. Chunks 9 and D are never cut. Chunk D starts no later than Thu 15:00.

### RC (Fri 2026-12-11)
- **A:** activation code (with its safety review).
- **8:** #17 item 1.
- **10:** installer-name script (#10), if not already done in D, and the #16 check.
- Anything cut from the demo.
- **12:** RC **0.9.6**, published as a pre-release.

### Later
- **Path A** to 1.0.0 (Sun), or **path B**, RC2 0.9.7 (section 5).
- After V1: #11, #15, #19.

### Chunk D — Demo installer 0.9.5 (Thu)

1. Version 0.9.4 → **0.9.5** in the three version files, then `cargo update -w --offline`.
2. Haiku runs the chunk 9 commands 1–3 and 7–8 (fmt, clippy, tests, `check-ui-actions`, wording grep), plus the chunk B name grep.
3. Run `cd ui && npm run tauri build`. Then copy the MSI to `dist\ClearVault_0.9.5_x64.msi`, with `scripts/release-msi.mjs` if chunk 10's script exists, otherwise by hand. Delete `target
eleaseundle`.
4. **Claude smoke test of the installed MSI on this PC:**
   - it upgrades over 0.9.4 (the chunk B upgrade test);
   - About says ClearVault 0.9.5;
   - scan a demo folder; search by name, folder and pasted path; expand/collapse; filters and sorts;
   - delete to the Recycle Bin; Create Report; open the PDF;
   - Settings, including Restore Defaults.
5. Give the user the MSI path and a one-paragraph "what's new" for the demo. **No GitHub release and no tag** (it is not the RC). The branch is not pushed unless the user asks.

**Demo data:** use a prepared test folder, never client files. Suggested: a folder with a few hundred duplicates across `Finance`, `Clients3` and folder names with spaces, so the search tags show well.

---

## 1. Decisions

### 1.1 The user's decisions (final)

| # | Issue | Decision |
|---|---|---|
| U1 | #20 | A file found missing during a delete run (skip reason `Missing`, "Moved or deleted since the scan") leaves the live results **after the run**, together with the deleted files. A group left with fewer than 2 copies disappears, and the totals and counts update. Its deletion log row stays exactly as it is (skipped, missing). This applies to Current and Previous Scan Results, which share the same page code and the same snapshot. |
| U2 | #21 | The **Open folder** button in the "Deleting finished" dialog becomes **"Open Reports Folder"**. It still opens the scan's reports folder. Diagnostic logs stay in Settings only, and the Settings text says so. |
| U3 | #22, #17.5 | `Summary report.pdf` is written for non-technical readers. Key numbers come first: groups found, extra copies, space used by extra copies, and what was deleted. Headings are plain and sentences are short. The report says where the full lists are (`Scan result.xlsx`, `Deletion log.csv`). A report with deletions fits on one page where possible, and the closing paragraph never sits alone on page 2. |
| U4 | #17.1–4 | Minimal fixes (item 1: see D5). |
| U5 | #23 | The new search rule, as in section 2. |
| U6 | #24 | Expand/collapse updates only that group. Search is measured before and after; it must take under 1 s at large scale. |
| U7 | release | RC 0.9.6 by Friday. The same code becomes 1.0.0 by Sunday, changing only the version. If testers find a problem, a quick RC2 (0.9.7) follows (section 5). |
| U8 | #14, #11, #15, #19 | Out of V1, as listed above. |
| U9 | #16 | Check the code only; make no speculative changes (chunk 10). |

### 1.2 Decisions this plan makes (the owner should know)

| # | Decision | Why |
|---|---|---|
| D1 | **A missing file leaves the results only when its drive or share root can be reached now.** "Reachable" means `drive_of(path)` plus `\` is a directory. If the root cannot be reached (USB unplugged, share offline), the row stays and shows the existing amber "Moved or deleted" tag. | Rust maps `ERROR_PATH_NOT_FOUND` (3) to `NotFound`, and `matches_snapshot` returns `Missing` for it. An unplugged USB drive letter gives exactly that error, so without this guard, unplugging a stick and deleting would wipe all its copies from the results. **Flag for the owner; it does not block the plan.** |
| D2 | **`is_gone()` and `GONE_SQL` do not change.** A new predicate in `delete.rs` decides which rows leave the results. | `is_gone` feeds the deletion counts, `summary().deleted_files` and the PDF. A missing file was not deleted by ClearVault and must not be counted as deleted. |
| D3 | **Storage V7** adds `file.name_lower`, `file.folder_lower` and an index on `file.path_lower`. Existing saved scans are backfilled once in Rust after the migration, not in SQL. | SQLite `lower()` is ASCII-only, while every `*_lower` column is folded in Rust (`paths::fold`). The backfill is idempotent (`WHERE folder_lower = ''`; even a file in a root folder gets `\`), so a crash between the migration and the backfill is harmless. |
| D4 | **The reason a copy matched is worked out in Rust from the search rule's own parser.** It is computed only for the copies on the page and returned on `FileRow` (`name_match`, `folder_match`). The UI never re-implements the rule. | It is one rule in one place. A test checks that it agrees with the SQL. |
| D5 | **#17 item 1:** after **Choose folder** in the "Deletion log not saved" dialog succeeds, ClearVault checks whether the reports folder in Settings can be written. Only when it cannot, it asks once: "Save reports for new scans in `<picked>\ClearVault Reports` from now on? You can change this in Settings > Report Preferences." Buttons: **[Not now]** **[Use this folder]**. Use stores `<picked>\ClearVault Reports`, never the bare folder (rule D4 of REPORTS_PLAN). | This is the only option that removes the second "Reports not saved" message, which is what the tester hit. It reuses `check_report_folder` and `cv.saveReportFolder`, needs no backend change, and never shows when the setting is fine. Just telling the user where to change it would leave the second message in place. |
| D6 | **#17 item 2:** the results toast sits just above the footer. JS sets its `bottom` from the footer's height when it is shown. | The footer wraps at 1024×768, so no fixed `bottom-*` class is safe. This needs no new Tailwind class. |
| D7 | **#7:** only `ReportProblem::Unavailable` maps to `reports_folder_unavailable` (Choose folder). `ReportProblem::Failed` maps to `export_failed`, the plain failure card with Try Again. `sync_deletion_log` keeps its mapping (B3 before a scan). | This is the issue's expected behaviour, with the smallest change. |
| D8 | **#10:** the build output name is kept. A Node script `scripts/release-msi.mjs` copies `target\release\bundle\msi\ClearVault_<v>_x64_en-US.msi` (named after `productName`, chunk B) to `dist\ClearVault_<v>_x64.msi`, which is the name in the install guide. | Tauri 2 offers no reliable MSI file-name setting. The builder confirms this in the Tauri 2 schema first; if a supported setting exists, use it instead. The script uses Node built-ins only, like the existing scripts. |
| D10 | **One activation code.** The app shows the Computer ID; the customer emails it with the licence key and the firm name; we reply with one code `CV1-…`, which is pasted into one box. The code carries the same signed `ActivationResponse` fields in a compact binary form, written in Crockford base32 with a length field and a 4-byte check. Old `.cvresp` JSON pasted into the same box still works. | This is the user's request. The signature, the machine check and the stored licence file are unchanged, so activated beta installs keep working, and the security is the same. |
| D11 | The code stores `issued_at_utc` and the organisation as UTF-8 text with lengths, not as re-formatted values. | The signature is over these exact strings. Any re-formatting would break verification. |
| D12 | The request and response file steps leave the app: the two request commands and the response-file picker are removed. `keygen-cli` and `keygen-web` still read `.cvreq` files and still write `.cvresp` and the register. | No code that nothing uses is left in the app, and the vendor tools stay backward-compatible. |
| D13 | **Rename to "ClearVault"** in everything the user sees, including `productName`, which sets the install folder, the shortcuts and the MSI name. | The per-user data folder comes from `identifier`, and the trial and licence live in `%ProgramData%\ClearVaultCA` and `HKCU\Software\ClearVaultCA`. Those stay, so no data moves. The same `upgradeCode` makes the 0.9.6 MSI a major upgrade that removes the old "ClearVault CA" folder and shortcut. |
| D14 | Internal identifiers stay: `identifier`, `upgradeCode`, the ProgramData, registry and Local AppData names, `CLEARVAULT_CA_V1`, `CLEARVAULT_MACHINE_V2`, the `CVCA-` key prefix, crate and file names, and the repo. | Changing any of them would lose the trial count, licences or settings, or invalidate keys already sold. |
| D9 | **Versions:** demo = **0.9.5** (Thursday, not published), RC = **0.9.6**, any RC2 = **0.9.7**, final = **1.0.0**. No `-rc` suffix. | WiX MSI versions must be numeric. Each step is a higher version, so each installs over the last. |

---

## 2. The search rule (#23)

### 2.1 Parsing

The parser is `crates/storage/src/search.rs`, a new module. It normalises the box text in this order:
1. Trim.
2. If the text starts and ends with `"` (Explorer's "Copy as path"), drop that one pair, then trim again.
3. Replace `/` with `\`.
4. Remove NUL.
5. Fold with `paths::fold`.

| Kind | When | Matches a copy when | Example |
|---|---|---|---|
| `Empty` | Nothing usable is left. This covers `""`, `\`, `\\\` and spaces. | No search filter is applied, the same as an empty box. | `\` |
| `Text(t)` | The text has no `\`. | `instr(f.name_lower, t) > 0` (part of the file name), **or** `instr(f.folder_lower, '\'‖t‖'\') > 0` (a whole folder name). | `fin` matches `final.pdf` but not a folder `Finance` |
| `Segments(s)` | The text has a `\`, but does not start with `X:` or `\\`. Leading, trailing and doubled `\` are dropped. The segments are joined as `\a\b\`. | `instr(f.folder_lower ‖ f.name_lower ‖ '\', '\a\b\') > 0`. This covers whole consecutive folders anywhere in the path, **and** folders followed by the exact file name. | `Clients\2023`, `finance\report.xlsx` |
| `Path(p)` | The text starts with a drive (`X:`) or `\\server`. Drop a trailing `\`. `X:` alone or `X:foo` becomes `X:\…`. `\\` with no server is `Empty`. | `f.path_lower = p` (the full file path), **or** `f.path_lower >= p‖'\' AND f.path_lower < p‖']'` (this folder or any folder below it). Both are checked again with the `\\?\` long form (`\\?\X:\…`, `\\?\UNC\server\…`), as `contains_path` does. | `"D:\FY 2526\Finance\"` |

**Notes**
- `]` is the byte after `\`, so the range stops `…\finance` from matching `…\finance2`. SQLite's default BINARY collation compares UTF-8 bytes, so the prefix test is exact.
- `folder_lower` is the fold of the folder part, with the root removed: no drive, no `\\server\share`, no `\\?\` or `\\?\UNC\`. It is wrapped in `\` at both ends. For example, `D:\FY 2526\Al Shab Group\Finance\a.xlsx` gives `\fy 2526\al shab group\finance\`, and a file at a root gives `\`. `name_lower` is the fold of `file_name`.
- **Paths are matched as scanned.** A mapped drive and its UNC path are different text. The install guide says so (chunk 12).
- **Wildcards stay literal.** `instr` and the range compare need no escaping. In SQL, the needle is always a bound parameter.

### 2.2 SQL shape

- Each kind becomes `grp.id IN (SELECT group_id FROM file f WHERE <kind condition>)`, not a correlated `EXISTS`. The file table is scanned once (or, for `Path`, range-seeked on the new index).
- The count and the page use the same `where_clause`, so "matching N groups" and the list agree by construction.
- Keep the current correlated form only if the chunk 2 timing shows `IN` to be slower. Record both times.

### 2.3 Why a copy matched (D4)

- `search::explain(&Kind, file_name, path) -> (name_match: bool, folder_match: Option<String>)` runs in Rust for each file row on the page.
  - `Text`: `name_match` when the folded name contains `t`. `folder_match` is the first folder segment whose fold equals `t`, **in its original case** from the path.
  - `Segments`: `folder_match` is the matching run of folder segments in original case, joined with `\`. When the run ends with the file name, `name_match = true` and the label is only the folder part.
  - `Path`: an exact file match gives `name_match = true`. A match below the folder gives `folder_match` = the last segment of the pasted folder, in the copy's original case.
- `domain::FileRow` gains `#[serde(default)] pub name_match: bool` and `#[serde(default, skip_serializing_if = "Option::is_none")] pub folder_match: Option<String>`.
- The UI only shows these flags (chunk 3). An empty search gives `false` and `None`.

---

## 3. Chunks

**Must-have for the RC: chunks 0, 1, A, B, 2–12 and D. The run order is in section 0** (demo tier first). Chunk B goes before chunks 3, 5 and 7 because it touches the same pages and PDF code.
**Nice-to-have: chunk 13.** Do it only if chunks 0–12 are green before Friday 12:00.
**Order:** by risk and value. If time runs out, stop after the last finished must-have, then do chunk 12.

| # | Chunk | Issues | Builds | Review | RC |
|---|---|---|---|---|---|
| 0 | Baseline timings | #24 | storage (tests only) | — | must |
| 1 | Missing files leave the results after a delete run | #20 | clearvault-ca | Opus + **safety** | must |
| A | One activation code (Computer ID + code box; keygen output) | user request | domain, licensing, keygen-cli, keygen-web, clearvault-ca, UI | Opus + **safety** (licensing) | must |
| B | Rename to "ClearVault" where the user sees it; internal identifiers kept | user request | clearvault-ca, reporting, keygen-web, UI, MSI | Opus | must |
| 2 | Search rule: storage V7, parser, query, why-matched | #23, #24 | domain, storage | Opus | must |
| 3 | Search UI: hint, "in folder" tag, name highlight | #23 | UI | Opus | must |
| 4 | Expand/collapse without re-rendering | #24 | UI | Opus | must |
| 5 | Small UI fixes: button label, Settings text, toast, Restore dialog | #21, #17.2–4 | UI | Opus | must |
| 6 | Report errors: plain error unless the folder is unreachable; remove `RecordUnavailable` | #7, #8 | clearvault-ca, UI | Opus | must |
| 7 | Plain one-page `Summary report.pdf` | #22, #17.5 | reporting | Opus | must |
| 8 | Offer the chosen folder as the reports folder | #17.1 | UI | Opus | must |
| 9 | Full function sweep: automated part | all | workspace | Opus | must |
| 10 | Installer name script; check file dialogs | #10, #16 | scripts | Opus | must |
| 11 | Fixes found by the sweep (time-boxed) | — | as needed | Opus | must (only if the sweep finds something) |
| 12 | Release: 0.9.6 RC, docs, notices, MSI, release notes, user test list | #9, #10, #13 | workspace, MSI | Opus final + Haiku | must |
| 13 | Small UI/UX and speed cleanup | — | UI | Opus | nice |

**Common verification for every UI chunk (A, B, 3, 4, 5, 6, 8, 11, 13):**
- `node scripts/check-ui-actions.mjs`
- `cd ui && npm run build:css`, then `git status ui/app/vendor/tailwind.css`. If it changed, commit it with the chunk. A new Tailwind class does nothing until this runs.
- `cargo build --release -p clearvault-ca`, then the chunk's click-path on the dev build at **1024×768**.

**Common Rust checks:** `cargo fmt --all --check` and `cargo clippy -p <crates> --all-targets -- -D warnings`.

---

### Chunk 0 — Baseline timings (no code)

**Goal.** Record today's numbers so that chunks 2 and 4 can show they improved things.

**Haiku runs** on `main`'s code (this branch before chunk 1):
- `cargo test --release -p storage two_hundred_thousand_files_queries_are_fast -- --nocapture`
- `cargo test --release -p storage twenty_thousand_groups_first_page_is_fast -- --nocapture`

**Output.** Paste the printed lines ("200k search-only page", "search+filters page", the write time and the remove time) into the chunk 2 brief.

**Acceptance.** The numbers are recorded in the commit message of chunk 2.

---

### Chunk 1 — Missing files leave the results after a delete run (#20)

**Goal.** U1 with the D1 guard. "Fixes #20".

**Files**
- `src-tauri/src/commands/delete.rs`
  - `RunInput` gains `pub volume_present: &'a dyn Fn(&Path) -> bool`.
    - Production (`start_delete_blocking`, about line 529) passes `&platform_volume_present`. That is a new fn: `domain::drive_of(path)`; empty means `false`; otherwise `Path::new(&format!("{root}\\")).is_dir()`.
    - The test helper `run_it` takes a parameter for it (default `&|_| true`).
  - New `fn leaves_results(rec: &DeletionRecord, o: &FileOutcome, present: &mut dyn FnMut(&Path) -> bool) -> bool`: `rec.is_gone() || (matches!(o.result, FileResult::Skipped(Reason::Missing)) && present(&o.path))`.
  - In `execute`, cache `present` per root in a `HashMap<String, bool>` for the run, so a dead share is asked once.
  - Replace `if rec.is_gone() { pending_ids.push(o.id) }` with `if leaves_results(...)`. Nothing else in `execute` changes. The CSV row, the database row and the status counters stay as they are.
- No change to `crates/domain` (`is_gone`), to `storage` (`remove_rows` already drops groups below 2 copies and recomputes the totals), or to the UI (`refreshAfterDelete` already refetches the summary, the filters and the page).

**Tests** (`delete.rs` tests, with the existing `Fake`/`Counting` helpers and `four_groups()`):
1. **A missing file in a 3-copy group**, plus one recycled file elsewhere, after a run:
   - the missing file's id is no longer in `query_groups`;
   - its group now shows 2 copies;
   - `summary()` totals went down;
   - `deletion_counts().skipped` grew by 1;
   - `recycled` grew by 1 only;
   - `summary().deleted_files` counts only the recycled file;
   - its log row is `skipped` / `missing` in the database and the CSV;
   - `scan_facts().found_*` is unchanged;
   - `load_scan_result_at_scan()` still equals the original.
2. **A missing file in a 2-copy group:** the group is gone, and `total_groups` dropped by 1.
3. **Root not present** (`volume_present = |_| false`): the missing file stays in the results, and its log row is still written.
4. **Other skip reasons** (in use, changed since the scan, keep one copy): they stay in the results.
5. **`records_keep_skips_and_codes`** still passes unchanged.

**Verification**
- `cargo clippy -p clearvault-ca --all-targets -- -D warnings`
- `cargo test --release -p clearvault-ca delete`
- `cargo test --release -p clearvault-ca deletion_log`

**Manual check (dev build)**
1. Scan a test folder with 3 copies of a file.
2. Delete one copy in Explorer.
3. In the app, tick it and run a delete. The result screen says "Moved or deleted since the scan".
4. After **Done**, the row is gone and the group shows 2 copies.
5. Repeat on Previous Scan Results.

**Do not**
- Do not change `is_gone`, `GONE_SQL`, the CSV text or the counts in the PDF.
- Do not remove a missing file during preview or before the run ends.

---

### Chunk A — One activation code (replaces request and response files)

**Goal.** D10–D12. Same signature, same device lock and same stored licence; only the packaging changes. Commit "Refs" the user's request (no issue number); open one if the user wants it tracked.

**Files**
- **`crates/licensing/src/code.rs` (new)**
  - `pub fn encode(resp: &ActivationResponse) -> Result<String, LicenceError>`
  - `pub fn decode(text: &str) -> Result<ActivationResponse, LicenceError>`
  - **Byte layout (version 1):**
    1. `1u8` (code version);
    2. `u16` big-endian total length, so a cut-off paste is detected;
    3. machine ID, 16 bytes (from the 32 hex digits);
    4. licence key, 10 bytes (its 16 Crockford values × 5 bits);
    5. `issued_at_utc` as `u8` length + UTF-8 (kept as text so the signed string comes back byte for byte);
    6. organisation as `u16` length + UTF-8;
    7. the signature, 64 bytes;
    8. a check: the first 4 bytes of SHA-256 over everything before it (`sha2` is already a dependency).
  - **Text form:** `CV1-` followed by the Crockford base32 of the bytes (the alphabet of `keys.rs`; share `ALPHABET` and `value_of` by making them `pub(crate)`), in groups of 5 joined with `-`. No new crate.
  - **`encode` refuses** (`InvalidResponse`) a machine ID that is not the canonical `XXXXXXXX-…` upper-case form, a key that `normalise_key` would change, or an organisation that `clean_organisation` refuses. That way, decoding always rebuilds exactly the strings that were signed.
  - **`decode`:**
    - Ignore all whitespace and `-`, and any case. Read `O`, `I` and `L` as Crockford does. Accept the `CV1` prefix in any case.
    - Unknown character → `InvalidResponse`.
    - Fewer than 3 bytes, or fewer bytes than the length field says → **`IncompleteCode`** (new).
    - More bytes than it says, or a wrong check → `InvalidResponse`.
    - Rebuild `ActivationResponse { response_version: 1, …, signature_hex: hex(sig) }`.
- **`crates/licensing/src/lib.rs`:** `parse_response(text)`. If the trimmed text starts with `{`, use the JSON path, unchanged; this keeps the beta testers' `.cvresp` working when pasted. Otherwise call `code::decode`. `activate`/`check` are **unchanged**: `verify_activation_signature`, then the machine check. The licence is still saved as the same pretty JSON.
- **`crates/domain/src/lib.rs`**
  - `LicenceError::IncompleteCode`.
  - `LicenceInfo` gains `#[serde(default)] pub machine_id: Option<String>`, filled by `info()` from the manager's machine ID (in every status, so the page can show it).
- **`src-tauri/src/error.rs`:** `ErrorCode::ActivationCodeIncomplete` (`activation_code_incomplete`), with the message "This activation code is incomplete. Copy the whole code from the email and paste it again." Map it in `licence_error`.
- **`src-tauri/src/commands/licence.rs`**
  - `import_activation_response` takes text only. Remove the file-picker branch, `read_small_file`, `create_activation_request` and `export_activation_request`, and unregister them in `lib.rs`. Nothing will call them after the UI change.
  - `MAX_RESPONSE_BYTES` still caps the pasted text.
- **`ui/app/activate_lifetime_licence.html` and `ui/app/wire/activation.js`: two steps.**
  - **Step 1, "Send us your Computer ID":**
    - the ID from `get_licence_info().machine_id`, in a monospace box, with a **Copy** button;
    - the text "Email this Computer ID, your licence key and your firm name to support@innoviztatechnologies.com", keeping the existing copy-email button.
  - **Step 2, "Enter your activation code":**
    - one textarea labelled "Activation code", with an **Activate** button;
    - errors show in place: incomplete, invalid, wrong computer, cannot be saved.
  - Remove the request-file step, the key and organisation fields, `saveRequestFile`, `chooseResponseFile`, `startOver`, and the pending-request memory (`readPending`, `clearPending` and its storage key). Clear the old storage key once on load.
  - The activated state is unchanged.
  - Check that `trial_welcome.html`, `trial_exhausted.html` and `licence_management.html` still link to this page. `check-ui-actions` catches any removed handler that is still referenced.
- **`crates/keygen-cli`**
  - `sign-request` and `sign-manual` print the activation code after writing the `.cvresp`, with a line "Activation code (paste into the app):". The `--register` behaviour is unchanged.
  - Before signing, `issue_response` upper-cases the machine ID, so `encode` can never refuse a code that `keygen` just signed.
  - `verify` also accepts a code (through `parse_response`).
- **`crates/keygen-web`:** the issue response JSON gains `activation_code`. `ui/index.html` shows a read-only "Activation code" field with **Copy** next to the existing download. `verify` accepts a code. The register is unchanged.

**Tests**
- **`code.rs`**
  - Round trip with an ASCII organisation, a Malayalam one (`ഇന്നോവിസ്റ്റ ടെക്നോളജീസ്`) and an Arabic one, and an organisation of exactly 120 four-byte characters: `decode(encode(r)) == r`, field by field, and `verify_activation_signature` passes.
  - **Tamper:** change each character of a code in turn (to another alphabet character). Every result is rejected, as `InvalidResponse`, `IncompleteCode`, or a failed signature at `activate`. None activates.
  - **Truncated:** cut the code at 10 %, 50 % and the last group gone → `IncompleteCode`. `"CV1-"` alone → `IncompleteCode`.
  - **Tolerance:** lower case, spaces, line breaks every 40 characters, no dashes, and `O`/`I` in place of `0`/`1` all decode the same.
  - The shape is `^CV1(-[0-9A-HJKMNP-TV-Z]{1,5})+$`. Print the length for a typical organisation; expect about 240 characters.
- **`lib.rs` tests**
  - Activate with a code → licensed, `licence_id` equals the one from the same response as JSON, and the saved file is JSON.
  - A code for another machine → `WrongComputer`.
  - Old pretty and compact JSON are still accepted.
  - **Existing licence files from betas still load:** the existing test that writes a licence file and restarts passes unchanged.
- **`keygen-cli`:** `sign-manual` output contains a code that `decode`s to the written `.cvresp`.
- **`keygen-web`:** `sign_request` and `sign_manual` return an `activation_code` that verifies.
- **`commands/licence.rs`:** the incomplete error code.

**Verification**
- `cargo clippy -p domain -p licensing -p keygen-cli -p keygen-web -p clearvault-ca --all-targets -- -D warnings`
- `cargo test --release -p domain -p licensing -p keygen-cli -p keygen-web`
- `cargo test --release -p clearvault-ca licence`
- `node scripts/check-ui-actions.mjs`
- `git grep -n -i "cvreq\|saveRequestFile\|chooseResponseFile\|export_activation_request" ui/app src-tauri/src` gives nothing.
- **Manual (dev build, test key; the builder uses `keygen-cli` with the built-in test key on a dev build only):**
  1. Copy the Computer ID.
  2. Make a code with `keygen-web`.
  3. Paste it with line breaks and activate.
  4. Restart: the app is still licensed.
  5. Paste half a code: the "incomplete" message.

**Do not**
- Do not change `canonical_activation_payload`, `CLEARVAULT_CA_V1`, the machine ID hash, the key format (`CVCA-…`), the public key, or the licence file format.

---

### Chunk B — Rename to "ClearVault" everywhere the user can see it

**Goal.** D13 and D14. Upgrades keep the trial count, licence, settings and saved results.

**What drives what (verified in the code):**

| Item | Driven by | Action |
|---|---|---|
| Per-user data `%LOCALAPPDATA%\com.innovizta.clearvault-ca` (settings, results, WebView2 data) | `identifier` (`panic.rs:10`, `state.rs:214`) | **Keep** |
| `%ProgramData%\ClearVaultCA` (trial, licence) | `licensing::default_state_dir`, `wix/programdata.wxs` | **Keep** |
| `HKCU\Software\ClearVaultCA` (trial mirror); `HKLM\SOFTWARE\Innovizta\ClearVaultCA` (protection flag) | `store.rs`, `registry.rs`, `protections.rs` | **Keep** |
| `CLEARVAULT_CA_V1`, `CLEARVAULT_MACHINE_V2`, `CVCA-` keys | `licensing` | **Keep** |
| MSI upgrade | `bundle.windows.wix.upgradeCode` | **Keep** |
| Crate names, `dialog_close_clearvault_ca.html` and other file names, the repo | — | **Keep** |
| Install folder `C:\Program Files\<productName>`, Start menu / desktop shortcut, Apps & features name, MSI file name, exe version info | `productName` | **Change to "ClearVault".** The major upgrade (same `upgradeCode`) removes the old folder and shortcut. |
| Window title | `app.windows[0].title` and each page's `<title>` / title bar | Change |

**Files**
- **`src-tauri/tauri.conf.json`:** `productName` and `title` → `"ClearVault"`. Do **not** touch `identifier` or `upgradeCode`.
  - Check whether Tauri 2 names the installed exe after `productName` (look in `C:\Program Files\ClearVault CA\` on this PC's 0.9.4 install).
  - If it does, set `"mainBinaryName": "ClearVault"` only if the schema supports it, so the name is fixed and does not change by accident later. Nothing in the code depends on the exe name: grep for `.exe` in `src-tauri/src` and `crates` to confirm.
- **`src-tauri/wix/programdata.wxs`:** the Windows-version message text only; the IDs stay.
- **User-visible text:**
  - all `ui/app/*.html`: `<title>`, the title bar, headings, body text, About;
  - `ui/app/wire/*.js` messages;
  - `src-tauri/src/error.rs`, `panic.rs` and `main.rs`/`lib.rs` messages, the fatal-start and crash texts;
  - `crates/reporting`: the PDF title or footer, the XLSX text and document properties, and the CSV header (if any), with their tests;
  - `crates/keygen-web/ui/index.html` and `src/main.rs`, where the text is about the customer's app;
  - `scripts/gen-notices.mjs`, the notices header.

  Use the list from `git grep -n -I -i "clearvault ca"`; about 40 files.
- Do not rename the `CVCA-` key prefix: it is printed on licences already sold.

**Check (Haiku runs; it must give nothing)**
```
git grep -n -I -i -e "clearvault ca" -e "clearvault&nbsp;ca" -- . ":!docs/plan" ":!docs/prd" ":!*.lock" | grep -v -i "formerly clearvault ca"
```
- `docs/plan` and `docs/prd` are history and are not changed.
- Identifiers have no space (`ClearVaultCA`, `clearvault-ca`, `CLEARVAULT_CA_V1`), so the check does not hit them.
- `formerly ClearVault CA` is allowed only in INSTALL.md and the release notes (chunk 12).
- Also run `git grep -n "ClearVaultCA\|clearvault-ca\|CLEARVAULT_CA_V1\|CLEARVAULT_MACHINE_V2\|1a83bf6a-4e13-584a-8a23-eba10ab37532"` before and after. **The counts must be equal** (nothing internal was renamed).

**Tests**
- Update the string asserts in `reporting`, the `error.rs` message tests, `keygen-web` and `panic.rs`.
- `cargo test --release -p reporting -p keygen-web -p clearvault-ca`.
- **Upgrade test (chunk 12 step 3 and user test 1):**
  - before: on 0.9.4, note the trial count or licence ID, a setting, and the saved results;
  - install the 0.9.6 MSI;
  - after:
    - Apps & features shows one entry, "ClearVault 0.9.6";
    - `C:\Program Files\ClearVault CA` is gone;
    - the Start menu shows "ClearVault" only;
    - the trial count or licence ID, the setting and Previous Scan Results are the same.

**Verification**
- `cargo clippy -p reporting -p keygen-web -p clearvault-ca --all-targets -- -D warnings`
- the tests above;
- `node scripts/check-ui-actions.mjs`;
- the grep check;
- `cd ui && npm run build:css` (in case text length changes a class; the CSS is expected to be unchanged).

**Do not** change any identifier in the first five rows of the table.

---

### Chunk 2 — Search rule in storage (#23, #24 part 2)

**Goal.** Section 2 in `storage` and `domain`, faster than the baseline, with full tests. "Fixes #23" goes with chunk 3; this commit says "Refs #23, Refs #24".

**Files**
- `crates/storage/src/schema.rs`, **V7**. Append it; never edit V1–V6.
  ```sql
  ALTER TABLE file ADD COLUMN name_lower TEXT NOT NULL DEFAULT '';
  ALTER TABLE file ADD COLUMN folder_lower TEXT NOT NULL DEFAULT '';
  CREATE INDEX idx_file_path_lower ON file (path_lower);
  ```
- `crates/storage/src/search.rs` (new): `Kind`, `parse(&str) -> Kind`, `folder_key(path: &str) -> String` (D3 / section 2.1), `sql(&Kind) -> (String, Vec<Value>)` giving the `grp.id IN (…)` clause, and `explain(&Kind, file_name, path)`. Unit tests for `parse` and `folder_key` live in this file.
- `crates/storage/src/lib.rs`
  - `write_snapshot`: `ins_file` also writes `name_lower = fold(&f.file_name)` and `folder_lower = search::folder_key(&path)`.
  - `open_connection` and `open_in_memory`: after `migrate`, call the new `backfill_search_columns(&mut conn)`. In one transaction it selects `id, file_name, path FROM file WHERE folder_lower = ''` and updates both columns, computed in Rust. With nothing to do, it costs one scan.
  - `file_removed` and `remove_rows` are unchanged: their column lists are explicit.
- `crates/storage/src/query.rs`
  - `where_clause` uses `search::sql` in place of the current `instr(name_lower …) OR EXISTS(path_lower)`.
  - The page's file query stays as it is. After it, when the kind is not `Empty`, fill `name_match` and `folder_match` with `search::explain`.
- `crates/domain/src/lib.rs`: the two `FileRow` fields (section 2.3). Fix the `FileRow` literals at about line 1348 and in `query.rs`.

**Tests** (`crates/storage/src/tests.rs` and `search.rs`)
- **Rewrite `search_is_case_insensitive_on_name_and_path`** as `search_matches_names_whole_folders_and_paths`. Use a fixture whose file names cannot hit the folder needles by accident (for example `budget.xlsx`, `photo.jpg`, `notes.txt`; avoid names containing the folder text):
  1. Part of a file name, any case (`BUDG`), and the extension (`.xlsx`).
  2. **Any copy's file name** matches, not only the group's display name. Use a group whose copies have different names, such as `a.txt` and `copy of a.txt`; searching `copy of` finds the group.
  3. A whole folder (`finance`, `FINANCE`).
  4. Part of a folder name does not match: `fin` against the folder `Finance`, where no file name contains `fin`.
  5. A folder sequence: `Clients\2023` matches, `2023\Clients` does not, and `ients\2023` does not.
  6. Folders plus the exact file name (`finance\budget.xlsx`), but not `finance\budg`.
  7. A drive letter is not a folder: `C` and `D` as `Text` give no folder match. A UNC server or share is not a folder: `nas` and `share` give no folder match on `\\NAS\Share\x\…`.
  8. Folder names with spaces: `al shab group`.
  9. Pasted paths:
     - `"D:\FY 2526\Finance"` (with quotes);
     - `D:\FY 2526\Finance\` (trailing `\`);
     - `d:/fy 2526/finance` (forward slashes);
     - all three match, **and so do subfolders**.
  10. `D:\Data\finance` does not match `D:\Data\finance2\…`.
  11. A UNC path: `\\nas\share\x`.
  12. A full file path matches that file's group.
  13. `\`, `\\` and `""` give `Empty`, so the count is all groups.
  14. The paged groups' copies carry `files.len()` equal to `copies` (every copy is returned even when one matched).
- **Update `search_treats_wildcards_and_quotes_literally`:** `\` now counts all groups (as `Empty`); `%`, `_`, `100__done`, `it's [odd]`, SQL injection and NUL behave as today.
- **`search_handles_unicode_names` still passes.** Add `école` as a whole folder `ÉCOLE`.
- **Why it matched:**
  - `Text` sets `folder_match = "Finance"` (original case) on the copy in that folder and `None` on the other copy;
  - a name hit sets `name_match`;
  - `Path` with a full file path sets `name_match`.
  - **Agreement:** over the sample fixture and every needle above, a group is returned if and only if at least one of its copies has `name_match || folder_match.is_some()`.
- **The filter bar and the count agree:** for each needle, `total_matching` equals the number of groups collected by paging through with `limit = 2`.
- **V6 → V7:** build a V6 database (`schema::migrate(&mut c, &MIGRATIONS[..6])`) with rows, then open it with `Store::open`. Afterwards:
  - `name_lower` and `folder_lower` equal what a fresh `write_snapshot` gives (compare row by row, including `ÉCOLE`);
  - search works;
  - a second open does nothing.
- **Timing:** extend `two_hundred_thousand_files_queries_are_fast` with these needles, each printed and each under 1,000 ms in release:
  - a whole folder (`project42`);
  - a folder sequence (`documents\project42`);
  - a pasted path (`"D:\Users\someone\Documents\project42"`);
  - **no match** (`zzzz`), which is the worst case.

  Also print the write time, which goes up with the new index. Accept up to +30 % over the baseline.

**Verification**
- `cargo clippy -p domain -p storage --all-targets -- -D warnings`
- `cargo test --release -p domain -p storage`
- `cargo test --release -p storage two_hundred_thousand -- --nocapture`. Compare with chunk 0, and put both sets of numbers in the commit message.
- `cargo check -p clearvault-ca -p reporting`, so the workspace still builds.

**Acceptance**
- Every search is under 1 s at 200k files.
- No-match and path searches are no slower than the baseline's search-only time.
- All tests pass.

**Do not**
- Do not lower-case in SQL.
- Do not touch `file_removed` or `grp_removed`.
- Do not change the sorts and the other filters.

---

### Chunk 3 — Search UI (#23)

**Goal.** The user can see why each group matched. "Fixes #23".

**Files**
- `ui/app/scan_results.html` and `ui/app/scan_history.html`: the `#search-input` placeholder becomes **"Search by file name, folder name or folder path"**.
- `ui/app/wire/results.js`
  - `toViewGroup` keeps `name_match` and `folder_match` for each file.
  - `rowHtml`:
    - **Name match:** the file-name part of the path (after the last `\`) is wrapped in `<span class="font-semibold bg-amber-50 rounded px-0.5">`. It is built with `esc()` like the rest of the path.
    - **Folder match:** a small chip after the path, `in folder <folder_match>`, styled like the existing `missing-tag` but neutral (`bg-light-surface-variant text-light-on-surface-variant`). The text goes through `esc()`. Long names truncate with a `title` holding the full text.
  - Do not touch the paging, the debounce or the count text. The count already comes from `total_matching`.

**Tests (click-path, dev build, the chunk 2 fixture copied to a temp folder and scanned)**
- `budg` highlights the name in every copy.
- `finance` shows "in folder Finance" only on the copies inside `Finance`.
- Pasting a folder path with quotes works.
- `fin` gives "No matching files found".
- "Showing 1–N of N matching groups" and "Page 1 of 1 (N matching groups)" show the same N.
- Clear Filters removes the highlight and the tags.

**Verification:** the common UI checks, plus a grep that no `innerHTML` takes `folder_match` without `esc(`.

**Do not**
- Do not re-implement matching in JS.
- Do not add search options or a mode switch.

---

### Chunk 4 — Expand/collapse without re-rendering (#24 part 1)

**Goal.** Toggling one group touches only that group. "Fixes #24", together with the chunk 2 numbers.

**Files: `ui/app/wire/results.js`**
- `groupHtml`:
  - always renders the rows container, as `<div data-rows class="… ${g.expanded ? "" : "hidden"}">`;
  - the header `<button>` gets `data-group-id="${esc(g.id)}"`.
- New `window.toggleGroup = (id) => …`. It flips `g.expanded` in `DUPLICATE_GROUPS`, then on that group only:
  - toggles `hidden` on its `[data-rows]`;
  - sets the chevron text (`expand_more` / `chevron_right`);
  - sets `aria-expanded`.
  - Find the group with `container.querySelector(\`button[data-group-id="${CSS.escape(id)}"]\`)`.
- New `window.toggleAllGroups = (expand) => …`: the same per group, in one loop, with no rendering.
- Neither calls `renderGroups` or `DEL.afterRender`. The tick-boxes stay in the DOM when collapsed, so their state is never rebuilt.
- `js/scan_results.js` and `js/scan_history.js` are left alone. `wire/results.js` loads after them, and the dispatcher looks up `window.toggleGroup` at click time.

**Tests (manual, dev build, 100 groups on a page)**
- Toggle one group, then all.
- Tick a box, collapse and expand: the box is still ticked.
- Keyboard focus stays on the header button.
- Going back to a page shows its groups expanded. This is unchanged behaviour: `toViewGroup` keeps `expanded` only for groups already on screen. Do not add state that persists across pages.
- In DevTools: `performance.now()` around `toggleGroup` is < 16 ms.

**Verification**
- The common UI checks.
- `git grep -n "toggleGroup\|toggleAllGroups" ui/app/wire/results.js` shows that neither function body calls `renderGroups`.

**Do not** change the page scripts or the delete module.

---

### Chunk 5 — Small UI fixes (#21, #17 items 2–4)

**Goal.** "Fixes #21", "Refs #17".

**Files**
- **`ui/app/wire/results_delete.js` (line 688):** the label `"Open folder"` becomes **`"Open Reports Folder"`**. The action stays (`open_reports_folder { scan: true }`). Also, "The full list is in Deletion log.csv in the scan folder." becomes "…in the scan's reports folder." Grep for "Open folder" elsewhere in `ui/app` and make it consistent.
- **The four settings pages** (`settings.html`, `settings_diagnostics.html`, `settings_report_preferences.html`, `settings_scan_performance.html`). The same blocks are in all four; change them all.
  1. **The Diagnostic Log Files description** becomes: "Technical logs for support. They are opened only from here. They are not the deletion log: `Deletion log.csv` is in each scan's reports folder."
  2. **The Restore Defaults dialog text** becomes: "Scan protections, performance, diagnostic logging and Allow deleting files return to their defaults, the reports folder goes back to Documents\ClearVault Reports, and custom excluded folders are removed. Your licence, saved scan results and reports already saved are not affected." This matches what `confirmRestoreDefaults` and the wire reset do, and PRD Addendum 4.2/4.3.
  3. **The two dialog buttons** get `whitespace-nowrap`. The button row gets `flex-wrap`, and the panel goes from `max-w-md` to `max-w-lg`. Item 4: no wrapping inside a button at 1024×768.
- **`ui/app/wire/results.js` (D6):** a small `placeToast()` sets `#results-toast`'s `style.bottom` to `footer.offsetHeight + 16 + "px"`, measuring the footer **every time**, because the delete bar changes its height. `showToast` is a global from the page scripts, and `results_delete.js` calls it by name, so wrap it: `const orig = window.showToast; window.showToast = (m) => { placeToast(); orig(m); };`. `longToast` also calls `placeToast`. Do not edit `js/scan_*.js`. Item 2: the toast never covers the Delete button.

**Tests (manual, 1024×768)**
- After a delete, the toast sits above the footer and the Delete button can be clicked.
- The Restore dialog's buttons are on one line each.
- All four settings pages show the new texts. Grep that the old Restore text is gone (`git grep -n "Scan protections, performance and diagnostic logging return" ui/app` gives nothing).
- The delete result dialog shows "Open Reports Folder", which opens the scan folder.

**Verification:** the common UI checks.

---

### Chunk 6 — Report errors (#7) and the unused error code (#8)

**Goal.** "Fixes #7", "Fixes #8".

**Files**
- **`src-tauri/src/commands/report.rs`**
  - `problem_error`:
    - `ReportProblem::Unavailable` → `ErrorCode::ReportsFolderUnavailable`;
    - `Failed(text)` → `failed(text)` (`ExportFailed`);
    - `NoScan` → `internal(MSG_NO_SCAN_RESULTS)`.
  - `summary_error` and the callers at about lines 143, 266 and 293 then follow without change.
- **`src-tauri/src/error.rs`:** remove `RecordUnavailable`, `MSG_RECORD_UNAVAILABLE` and its code mapping. Grep `record_unavailable` in `ui/app`; remove any handler.
- **UI:** none needed. `createReport` already shows the plain failure card for any code other than `reports_folder_unavailable`.

**Tests (`report.rs` / `reports/tests.rs`)**
- `problem_error(Failed("The scan results could not be read."))` has the code `export_failed` and that text.
- `Unavailable` keeps `reports_folder_unavailable`.
- The existing error-code table test is updated.

**Verification**
- `cargo clippy -p clearvault-ca --all-targets -- -D warnings`
- `cargo test --release -p clearvault-ca report error`
- `git grep -n -i "RecordUnavailable\|record_unavailable" src-tauri ui` gives nothing.

---

### Chunk 7 — Plain one-page summary PDF (#22, #17 item 5)

**Goal.** U3. "Fixes #22", "Refs #17".

**Files**
- **`crates/reporting/src/pdf/layout.rs`, `build()`, in this order:**
  1. **Title:** "Duplicate files summary" (22 pt), with "Prepared for `<org>`" on one line below it. The trial banner follows, as today.
  2. **"Key numbers":** a 2×2 grid of number tiles (`FILL` background, the number at 18 pt bold and a short label):
     - Duplicate groups found;
     - Extra copies;
     - Space used by extra copies;
     - Files deleted (`recycled + permanent + by_windows + unconfirmed`, or "None").

     Below them, one line in `MUTED`: "A duplicate group is a set of files with exactly the same content. Extra copies are all copies beyond one in each group."
  3. **"What was deleted"** (only when `counts.rows > 0`): the existing rows with plain labels:
     - "Moved to the Recycle Bin";
     - "Deleted permanently";
     - "Deleted permanently by Windows";
     - "Gone, not confirmed";
     - "Not deleted (skipped)";
     - "Not reached (stopped)";
     - "Space no longer used by these copies".

     With no rows, a single line instead of a section: "No files have been deleted from these results."
  4. **"About this scan":** Finished, Locations scanned, Not scanned, Files scanned and Files that could not be read, as today. Keep the D8 "earlier version" line here, unchanged.
  5. **"Where to find the full lists":**
     - "Scan result.xlsx: every duplicate file found by this scan.", followed by the SHA-256 box and the `Get-FileHash` box, as today;
     - "Deletion log.csv: every file ClearVault tried to delete and what happened (N rows)." or "No deletion log: nothing was deleted.";
     - the "Re-created on" text, kept.
  6. **"Good to know":** the three existing notes, plus the trial note, unchanged in meaning.
  7. **Closing box:** the same text.
- **Spacing:**
  - `section()` takes about 46 px instead of about 63, and its `ensure` keeps a heading with about 2 rows (≈ 70 px) instead of 130;
  - `row` takes 17 + 3 instead of 17 + 5;
  - the hash and command boxes take 22 + 4.
- **Keep-together:** before "Good to know", measure the notes and the closing box. Call `ensure(notes_h + closing_h)` once, so the closing box never lands alone on a new page.
- **Required text** (tests check it):
  - "Space used by extra copies", "Scan result.xlsx", "SHA-256", the hash, "Get-FileHash -Algorithm SHA256", "Deletion log.csv", "(N rows)";
  - "Keep the original; work on a copy.", "until the next scan", "supports", "not a certificate";
  - the trial lines;
  - the D8 line.
- **Never:** "certifies", "guarantee", "freed", "reclaim", "recoverable".

**Tests (`summary_tests.rs`, updated in this same chunk)**
- Change the label asserts to the new labels, for example "Duplicate groups found", "Not deleted (skipped) 3", "Files deleted 4".
- **New `with_deletions_fits_on_one_page`:** licensed, `counts()`, 3 locations, the hash present. With bundled fonts: `pages == 1`, and the last op's y is below `BOTTOM - 40` (a layout helper returns the final y under `#[cfg(test)]`).
- **New `with_deletions_fits_on_one_page_system_fonts`:** the same with `FontFiles::load_system()`. Skip with `eprintln!` when the fonts are absent, as `second_call_…` does. The app uses system fonts, so this is the real check.
- **New `closing_never_alone`:** trial, all counts, 8 locations and 6 not-scanned locations. Find the page with "not a certificate" using `lopdf` per-page `extract_text`; it must also contain "Good to know".
- `stays_short_for_200k_groups`: tighten to `1..=2` pages.
- The other existing tests keep passing.

**Verification**
- `cargo clippy -p reporting --all-targets -- -D warnings`
- `cargo test --release -p reporting`
- **Manual:** `cargo run --release -p clearvault-ca --example reports_e2e basic <tmp>`, then open the `Summary report.pdf` in Edge. It is one page and readable; the Opus reviewer looks at it.

**Do not**
- Do not add charts, file lists or paths.
- Do not change the xlsx or the CSV.

---

### Chunk 8 — Offer the chosen folder as the reports folder (#17 item 1)

**Goal.** D5. "Fixes #17".

**Files**
- **`ui/app/app.js`:** split the path rule out of `cv.pickReportFolder` into `cv.reportPathFor(picked)`: strip trailing slashes, then append `\ClearVault Reports` unless the path already ends with it. `pickReportFolder` uses it, so its behaviour does not change.
- **`ui/app/wire/start_scan.js`, `askLogFolder`:** after `save_scan_report_to` succeeds and **before** `begin(roots, …)`:
  1. `const cur = await cv.invoke("check_report_folder", {})`. If `cur.writable`, skip all of this.
  2. Otherwise: `const cand = await cv.invoke("check_report_folder", { path: cv.reportPathFor(folder) })`. If `!cand.writable`, skip; the next scan's own message explains.
  3. Show `cv.dialog`:
     - title "Use this folder for reports?";
     - message: "Your reports folder `<cur.path>` can't be used. Save reports for new scans in `<cand.path>` from now on? You can change this in Settings > Report Preferences.";
     - buttons [Not now] and [Use this folder] (primary); focus on Use; Escape means Not now.
  4. Use → `await cv.saveReportFolder(cand.path, false)`. With `cloud_ok = false`, the Results page shows its one-time OneDrive note if `cand.in_cloud`.
  5. Any error in these steps is ignored (shown as a toast at most), and the scan starts.

**Tests (manual, dev build; reports folder set to a USB stick, then the stick removed)**
1. Delete a file, then start a scan. The "Deletion log not saved" dialog appears.
2. Choose folder `D:\Tmp\X`. The new dialog shows `D:\Tmp\X\ClearVault Reports`.
3. Use this folder. The scan runs, the results show **no** "Reports not saved" message, and Settings shows the new folder.
4. Repeat with Not now: the old message appears (as today).
5. With a writable setting, the new dialog never appears.

**Verification:** the common UI checks.

**Do not**
- Do not store the bare picked folder.
- Do not change `save_scan_report_to`.

---

### Chunk 9 — Full function sweep: automated part

**Goal.** Every user-facing feature is listed with how it is verified. Everything that can be automated is run now; anything broken goes to chunk 11. The table below is the sweep list; Haiku fills in the Result column in `docs/plan/RELEASE_SWEEP.md`, a copy of this table. **Opus reviews the Result column; it is not a summary.**

**How each feature is verified**
- **A:** automated test (`cargo test`).
- **D:** a dev driver, `src-tauri/examples/reports_e2e.rs` or `delete_e2e.rs`, plus `reports_inspect.py`.
- **S:** a scripted check (`check-ui-actions.mjs`, `git grep` rules).
- **C:** a Claude click-through of the **installed RC** in chunk 12. The 0.9.4 test did this through the real UI.
- **U:** the user, by hand (section 4).

| Area | Feature or control | Verify |
|---|---|---|
| Launch | Single instance; trial welcome or licensed → Select Locations; fatal-start message | A (`licensing`, `launch` tests), C |
| Select Locations | Drive list (internal checked, USB and network unchecked), Add folder (picker), remove a folder, protected / cloud / missing folder statuses, "Select at least one", protection-off banner | A (`core-engine` roots, drives), C, U (real USB / network) |
| Scanning | 5 steps, never-backwards bar, time left, Cancel (confirm), menu locked, Alt+F4 asks | A (`progress` tests), C |
| Scan end | Snapshot saved, failed / interrupted / drive disconnected / folder not accessible / no duplicates states, the snapshot kept on failure | A (`core-engine` safety, `storage`), C |
| Results | Summary cards, skipped-files line, paging (Prev / Next, page text), 100 per page | A (`paging_bounds`), C |
| Results | Search (all section 2 cases), "matching N groups" equals the list | A (chunk 2), C |
| Results | Filters: category with counts, drive / location, last modified; Clear Filters (sort kept) | A (`filters_*`, `category_counts_*`, `last_modified_*`), C |
| Results | Sorts: all 5 in the menu (8 in storage) | A (`every_sort_orders_with_stable_tiebreak`), C |
| Results | Expand / collapse one and all | C (chunk 4) |
| Results | Row click, double-click and Enter → Explorer; right-click menu (two items); Copy Full Path; a missing file → amber tag | A (`files.rs` tests), C |
| Delete | Tick-boxes, keep-one rule, blocked tags, Clear selection, 100,000 cap, the setting off → hint | A (`delete.rs` gate / check tests), C |
| Delete | Preview pop-ups (Recycle Bin, no bin, permanent confirm), Stop, Try again, "Delete these permanently…", the result screen, Open Reports Folder | A (`core-engine/tests/delete.rs`, `delete.rs`), D (`delete_e2e`), C, U |
| Delete | Missing files leave (chunk 1); the log row stays | A, D |
| Reports | `Scan result.xlsx` (read-only, sheets, trial note, formula-safe), `Deletion log.csv` (locked, rebuilt, B1 / B2 / B3), Create Report (`(2)` names), PDF one page | A (`reporting`, `reports`, `deletion_log`), D (`reports_e2e all`), U (Excel prompts) |
| Reports | Errors: unreachable → Choose folder; other → plain card (#7) | A (chunk 6), C |
| Previous Scan Results | Same page over the snapshot: all Results rows above, plus Create Report and delete | C (repeat the key Results steps) |
| Settings | 4 protection switches (UAC once), performance Low / Balanced / High, Diagnostic Logging, Open Logs Folder, Export ZIP, Allow deleting files, excluded folders add / remove, reports folder Change… (writable, OneDrive), Save Changes, Restore Defaults (text, reset) | A (`settings` tests), C, U (UAC on a second admin account) |
| Licence | Trial 2 scans, 50 groups A–Z, trial used page; activation page (Computer ID + Copy, activation code incl. old JSON, incomplete / invalid / wrong-computer errors), Licence Management; keygen-cli and keygen-web code output | A (`licensing`, `keygen-cli` round trip), C (with a test key on a dev build only), U (real key on a clean PC) |
| About | Version, support details, third-party notices dialog | S (version string = 0.9.6), C |
| Global | No browser menus / keys (F5, Ctrl+P …), CSP-safe handlers, no `open_file` | S (`check-ui-actions.mjs`; `git grep -n "open_file" src-tauri/src` shows no registered command), C |
| Name | No user-visible "ClearVault CA"; internal identifier counts unchanged | S (chunk B grep) |
| Wording | No "reclaim / recoverable / freed / certif…" except "not a certificate" | S (grep below) |

**Haiku runs, in this order**
1. `cargo fmt --all --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test --release --workspace`
4. `cargo test --release -p platform -p clearvault-ca -- --ignored` (record the timings)
5. `cargo run --release -p clearvault-ca --example reports_e2e all <tmp>`, then `python src-tauri/examples/reports_inspect.py <tmp>`
6. `cargo run --release -p clearvault-ca --example delete_e2e <args per its header> <tmp>`
7. `node scripts/check-ui-actions.mjs`
8. `git grep -n -i "reclaim\|freed\|certif\|recoverable" ui/app crates/reporting/src`: only "not a certificate" and the tests.
9. `git grep -n "TODO\|FIXME\|lorem\|placeholder" ui/app src-tauri/src crates`: list the hits. The `placeholder=` attributes are expected; Opus decides on the rest.
10. `cargo deny check licenses`

**Acceptance.** Every A, D and S row is green, or has a chunk 11 item with the failing output. The C and U rows carry over to chunk 12 and section 4.

---

### Chunk 10 — Installer name (#10) and file-dialog check (#16)

**#10**
- Check the Tauri 2 config schema (`tauri.conf.json` `$schema`) for an MSI file-name option. If none, add `scripts/release-msi.mjs` (D8). It:
  - reads the version from `src-tauri/tauri.conf.json`;
  - copies the built MSI to `dist\ClearVault_<v>_x64.msi`, creating `dist\`;
  - prints its SHA-256 (`node:crypto`);
  - exits non-zero if the source is missing.
- Add `dist/` to `.gitignore`. Add the step to README's build section.
- "Fixes #10" (the guide wording follows in chunk 12).

**#16 (check only)**
- List every place that opens a Windows dialog: `pick_folders`, `import_activation_response` (pick a file), the licence request save, `export_diagnostic_logs` (save).
- For each, trace every JS caller and confirm it runs only from a click or a choice in a dialog the user answered. Found so far:
  - `start_scan.js:151` and `:262`;
  - `settings.js:105` and `:199`;
  - `results.js:540` and `:586`;
  - `activation.js` `chooseResponseFile`; activate-from-text sends text only.
- Confirm that nothing runs on page load, on focus, or from a timer or poll.
- Record the table in the #16 comment draft in the release notes. Change code only if a path without a click is found.

**Verification:** `node scripts/release-msi.mjs` after an MSI build gives the right name (done in chunk 12).

---

### Chunk 11 — Fixes found by the sweep (time-boxed)

- One commit per fix, each with a test where possible.
- **Time box:** Thursday 22:00. After that, anything left is triaged with the user: fix for the RC, note it in the release notes, or move it to after V1.

---

### Chunk 12 — Release candidate 0.9.6

**Edits**
- **Version 0.9.5 → 0.9.6** (the demo build, chunk D, set 0.9.5):
  - `Cargo.toml` (`[workspace.package]`), `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`;
  - then `cargo update -w --offline`;
  - `git diff Cargo.lock` shows only the workspace crates' version lines.
  - `ui/package.json` stays as it is; it was never bumped.
- **`docs/INSTALL.md`:**
  - The file name is `ClearVault_<version>_x64.msi` (now true, #10).
  - New section **"Searching the results"**: the three ways to search (section 2.1), the "in folder" tag, and the note that a mapped drive (`Z:`) and its network path (`\\server\share`) are different. Search with the path the scan used.
  - Under Deleting: "Files that were already moved or deleted by hand leave the list after a delete run. The deletion log still lists them as skipped."
  - #9 note: "Reports for scans made with 0.9.3 show totals rebuilt from the deletions; scan again for exact totals."
- **`docs/prd/ClearVault_CA_PRD_Addendum_UI_and_Decisions.md`:**
  - new section **13 "Beta 6 fixes (0.9.6)"**: U1–U3, U5, D1, D2 and D5–D7;
  - in section 12 item 7, "Open folder" → "Open Reports Folder".
- **`docs/prd/ClearVault_CA_Product_Requirements_Document.md` 7.3:** a pointer saying the search rule is superseded by Addendum 13, with the new placeholder.
- **`docs/plan/PRODUCTION_PLAN.md`:** a status line for beta 6 / the RC.
- **`node scripts/gen-notices.mjs`.** Needs `cargo-about` and `npm ci` in `ui`. Commit `THIRD_PARTY_NOTICES.md` and `ui/app/third_party_notices.txt` if they changed. Check there are no placeholders, and that the LGPL-2.1 and MPL-2.0 texts and the source offer are present.
- **Rename and activation docs:**
  - `docs/LICENSING_GUIDE.md`: the new flow (Computer ID by email, reply with a code; `keygen-cli` / `keygen-web` print the code; old `.cvresp` files still accepted when pasted);
  - `docs/KEYGEN_WEB.md`: the "Activation code" field;
  - `docs/INSTALL.md`: the product name, the activation steps, and one line "ClearVault was formerly called ClearVault CA; upgrading keeps your licence, trial and results."
- **Release notes** `docs/release/0.9.6.md`: what changed, by issue; known limitations (#9, unsigned installer, mapped drive vs UNC); the #16 check result.

**Steps**
1. Haiku runs all of chunk 9's commands again. Version check: `Cargo.toml` (`[workspace.package]`), `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and the workspace entries in `Cargo.lock` all say 0.9.6, and so does About in the click-through. Do **not** grep the whole tree for `0.9.4`: the D8 line "files deleted before 0.9.4 are not listed" (in `crates/reporting` and its tests) and the storage migration comments must stay.
2. Build the MSI with `cd ui && npm run tauri build`, then run `node scripts/release-msi.mjs`. Copy the MSI out, and delete `target\release\bundle` (disk).
3. **Claude click-through (C rows)** on this PC: install over 0.9.4, then go through every C row in the sweep table on a test folder only, at 1024×768. Record the results in `RELEASE_SWEEP.md`.
4. **Opus final review** of the whole diff against section 1 and the DELETE_PLAN safety rules.
5. Push the branch, open the PR to `main` ("Fixes" lines are already in the commits), and tag **`v0.9.6`** on the branch head.
6. Create the GitHub **pre-release** "ClearVault 0.9.6 (release candidate)" with `gh release create v0.9.6 --prerelease --notes-file docs/release/0.9.6.md dist/ClearVault_0.9.6_x64.msi`. **Only after the user says go.**

**Acceptance**
- All automated checks are green.
- Every C row passed.
- The MSI installs, upgrades over 0.9.4 and uninstalls cleanly.

---

### Chunk 13 — Small UI/UX and speed cleanup (nice-to-have)

Only items observed in code or measured. Each item is one small commit and must pass the common UI checks.

1. **Row click highlight** (`results.js`, the click handler): it runs `querySelectorAll(".path-row")` over every row on each click. Keep a reference to the selected row and change only the old and new rows. *Observed in code.*
2. Layout glitches seen at 1024×768 during the chunk 12 click-through: wrapping buttons, cut text, overlapping toasts. Each is fixed with an existing utility class and has a screenshot in the commit message.
3. Focus and keyboard problems seen in the click-through: a modal without a focused safe button, or Escape not closing it. Fix them in the existing `cv.dialog` / `showModal` pattern.
4. Labels that differ between the Results and Previous Results pages, or between dialogs, for the same action. Found by grep, and listed in the commit.

**Do not**
- Do not add pages, controls or settings.
- Do not change behaviour beyond the observed issue.

---

## 4. Manual tests the user must run (Fri–Sat)

From #13 and the PRODUCTION_PLAN release checklist. Use test copies only, never client data. The order puts the most important first.

**Friday afternoon, this PC (Windows 11), on the installed RC**
1. Upgrade over 0.9.4 (chunk B upgrade test): one "ClearVault" entry in Apps & features, the old folder and shortcut gone; settings, results, trial count and licence kept; Previous Scan Results opens.
2. A scan of a test folder; Search (name, folder, pasted path); expand / collapse speed.
3. Delete a file by hand, then tick it and run a delete: it leaves the list (U1). Unplug a USB stick that holds results, then delete: the rows stay (D1).
4. Recycle Bin and permanent delete; Stop; Try again; Open Reports Folder.
5. Excel: the `Scan result.xlsx` read-only prompt, AutoFilter, editing refused. `Deletion log.csv` shows Malayalam and Arabic names correctly.
6. `Summary report.pdf` in Edge and Acrobat: one page, easy to read. The printed SHA-256 equals `Get-FileHash`.
7. The real Windows folder picker: Settings Change…, and Choose folder in the B3 dialog with the reports folder on an unplugged USB stick (D5).
8. OneDrive: the warning, and an online-only folder.

**Saturday, the Server 2016 box (Remote Desktop, normal user, 1024×768) and a clean PC**
9. Clean install (WebView2 added offline), SmartScreen "Run anyway", the ProgramData folder, uninstall.
10. Trial: 2 scans, then "trial used"; the 50-group limit; the PDF trial banner.
11. Activation on a clean PC with a real key: copy the Computer ID, make the code in the Licence Console, email it to yourself, and paste it from the email (D10). Also paste an old `.cvresp`'s text on a second test install.
12. Delete on a network share, a USB stick, exFAT / FAT32, and a read-only or locked file.
13. Turning a protection switch off: UAC on a second admin account.
14. If time allows: a Data Deduplication volume, the Recycle Bin size limit, and the 6.E load test.

Testers get the RC on Friday, with the release notes and a short list: items 2–6, plus "report anything that does not work".

---

## 5. Schedule and release paths

| Day | Work |
|---|---|
| **Wed 12-09** (today, evening) | Demo tier 1–3: chunks 0, B, 2. |
| **Thu 12-10** | Demo tier 4–12: chunks 3, 4, 7, 6, 5, 1, then 9 + C-row pass + 11, then 13 (1 hour). Cut line 13:00; chunk D by 15:00, demo MSI to the user by about 17:00. Evening: chunk A starts. |
| **Fri 12-11** | Morning: chunks A (finish, with safety review), 8 and 10, and anything cut from the demo. Afternoon: chunk 12 (RC 0.9.6: MSI, click-through, final review). Then the user says go, we publish the `v0.9.6` pre-release, the user runs tests 1–8 and testers start. |
| **Sat 12-12** | User tests 9–14 on the server and a clean PC. Tester feedback comes in. **Decision at 18:00:** path A or path B. |
| **Sun 12-13** | Path A: release 1.0.0. Path B: RC2 testing. |

**Path A: no problems found → 1.0.0 (version change only)**
1. The user merges the PR into `main`.
2. On `main`, one commit "Release 1.0.0":
   - the version 0.9.6 → 1.0.0 in the three files and `Cargo.lock` (`cargo update -w --offline`);
   - INSTALL.md: "Beta builds" becomes a short "Versions" note (licences from betas stay valid);
   - release notes `docs/release/1.0.0.md`, the 0.9.6 notes plus "first public release";
   - the PRODUCTION_PLAN checklist row "tag v1.0.0" marked done.
3. `git diff v0.9.6 HEAD --stat` must show only those files; any other change goes through path B.
4. Haiku runs `cargo test --release --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `node scripts/check-ui-actions.mjs`. Then build the MSI and run `release-msi.mjs`.
5. A smoke test (Claude): install over 0.9.6; About shows 1.0.0; one scan, one search, one delete, Create Report.
6. Tag `v1.0.0` on `main`. `gh release create v1.0.0 --latest --notes-file docs/release/1.0.0.md dist/ClearVault_1.0.0_x64.msi`, after the user says go.

**Path B: a problem is found → RC2 (0.9.7)**
1. Fix on `feat/beta6-tester-fixes`, one commit per issue, with a test, the full automated checks and the affected C rows.
2. Version 0.9.7, an MSI, tag `v0.9.7`, and a pre-release on Saturday night or Sunday morning.
3. Testers recheck only the affected items, plus a short smoke test. If it is clean by Sunday evening, follow path A from 0.9.7. Otherwise, V1 moves to Monday or Tuesday: the user decides. We do not ship a known-broken build.

---

## 6. Open questions for the owner

1. **D1 (guard):** a missing file stays in the list when its drive or share cannot be reached (for example, a USB stick is unplugged). Keep it this way? *The plan assumes yes.*
2. **Demo time:** what time is the client demo on Thursday? The plan aims for the MSI by about 17:00 Thu. If the demo is earlier, the cut line moves earlier, and the tail of the demo tier moves to the RC.
3. **Versions:** the demo is 0.9.5 (not published), so the RC becomes **0.9.6** and RC2 0.9.7, because each MSI must install over the last. Is that OK? *Assumed yes.*
4. **Publishing:** confirm who presses "publish" for the pre-release and the final release. *The plan assumes the user says go, and Claude runs `gh release create`.*
5. **Activation code tracking:** should A and B get GitHub issues for the release notes? *The plan assumes yes; Opus opens them at chunk A.*
