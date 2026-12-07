# ClearVault CA — Reports and deletion log per scan (beta 5, version 0.9.4)

2026-12-08. Plan only; nothing here is built yet.

**Inputs**
- **The product owner's approved design** (section 1.1), including two additions approved during planning:
  - A: timing for rebuilding the CSV;
  - B: a scan folder that is missing or cannot be reached.

  The owner's design wins over everything else below.
- **Background research only:** `reports/Deletion audit trail and reports.md` and `research_notes/Competitor results and reports/*.md`. The research suggested more (a ledger across scans, a "Past scans" list, `hashes.txt`, a Files deleted sheet). The owner chose the simpler design.
- **The code on `feat/p8-delete` at `adaa154`:**
  - `crates/reporting` builds the PDF and the Excel file from one `ReportModel`. `commands/report.rs` saves them through a Save dialog.
  - `crates/storage` has the `deletion` table (V5). `remove_files` deletes rows and overwrites the scan totals. `write_snapshot` clears `deletion`.
  - `src-tauri/src/deletion_record.rs` writes one CSV per delete run in `%LOCALAPPDATA%\com.innovizta.clearvault-ca\deletion-records\`.
  - Also: `commands/delete.rs`, `commands/scan.rs`, `crates/domain` (`AppSettings`, `DeletionRecord`, `ReportMeta`), `ui/app/wire/results.js`, `results_delete.js`, `settings.js` and the four settings HTML pages.
- **`docs/plan/DELETE_PLAN.md`:** this plan uses its format. Its safety rules (sections 1.4 and 3) are unchanged.

**Process**
- **Opus** writes a short build brief for each chunk before any code, then reviews the result.
- **Sonnet** builds.
- **Haiku** runs the tests and the manual checklists.
- Chunk 4 changes how a delete run records its outcomes. It gets an extra **Opus safety review** before chunk 5 starts.

**Branch**
- **`feat/p9-reports`**, off **`feat/p8-delete`**. This differs from AGENTS.md rule 5 ("off `main`"). It is the user's decision, as for phase 8.
- One commit per chunk. Push when chunk 7 passes. Merging is the user's call.

**Disk (about 5 GB free)**
- Build only the crates a chunk touches (`-p <crate>`), with the **release** profile only. That is the profile the existing verifications use.
- No second profile. No `--workspace` before chunk 7.
- Chunks 1 and 2 never build `src-tauri`. The first app build is in chunk 3.
- If free space drops below 2 GB, delete `target\debug` (never `target\release`) and tell the user.

**General rule:** keep it simple and do not over-engineer. Add nothing to the UI beyond section 1.

---

## 1. Decisions

### 1.1 Approved by the owner

| # | Topic | Decision |
|---|---|---|
| 1 | Folder | One folder per scan: `<parent>\Scan YYYY-MM-DD HHMM`. It is named from the scan **finish** time: local, 24-hour, year first so names sort. If the name is taken, add ` (2)`, ` (3)` and so on. Never overwrite. The default parent is `Documents\ClearVault Reports`; it can be changed in Settings. ClearVault checks the folder can be written to. It warns **once** if the folder is inside OneDrive. If the folder cannot be written, it asks for another. |
| 2 | `Scan result.xlsx` | Written automatically **once**, when a scan finishes successfully. It shows the condition at scan time: every duplicate group and file, plus the scan facts on an About sheet. It is never rewritten, except to re-create it when it is missing (B). Read-only measures: read-only recommended; sheet protection with no password (AutoFilter allowed); the file's read-only attribute. Rows past 1,000,000 continue on extra sheets. On the trial, the 50-group limit is stated inside. Strings are written as text. Writing it never blocks or fails the scan: if it fails, the scan still completes, and the app says once where and why. |
| 3 | `Deletion log.csv` | In the scan folder. Created at the first delete batch from that scan's results and appended with each batch. Columns: local date and time; file path; size; hash; method (Recycle Bin or permanent); result, including skipped and failed with the reason; kept copy; Windows user; PC; run id. UTF-8 with BOM, formula-neutralised. It **replaces** the per-run CSVs in `%LOCALAPPDATA%\...\deletion-records`: that folder logic is removed. The Settings button "Open Deletion Records Folder" becomes **"Open Reports Folder"**. |
| 4 | Master log | Kept only in the app database (the existing `deletion` table), for the current scan only. Every batch writes the database first, then the CSV. If the CSV is locked (open in Excel) or missing, ClearVault retries or rebuilds it from the database and says plainly: "Close Deletion log.csv; it will be updated afterwards." When the **next** scan starts, before the database is cleared, ClearVault makes sure the CSV is complete, rewriting it from the database if needed. If it cannot be written, see B3. |
| 5 | `Summary report.pdf` | Made only when the user clicks the existing **Create Report** button. About 2 pages. Contents: scan facts; totals found at scan; deletions made from this scan (counts only, from the database); the names of the xlsx and the CSV in the same folder; the xlsx SHA-256 and a `Get-FileHash` check command; the CSV row count; "Keep the original; work on a copy."; "ClearVault keeps deletion records only until the next scan. Keep this folder if you need them."; the trial note. No long path lists. The wording is "supports", never "certifies". It is saved into the scan folder with no Save dialog, and then the folder opens. |
| 6 | Storage | Keep the scan's **original** totals: `remove_files` no longer overwrites them. New fields come in migration **V6**. The xlsx and the PDF always show the totals at scan time. |
| 7 | Delete result screen | Gets an **"Open folder"** button that opens the scan folder. The Results page is otherwise unchanged; groups with one copy left already disappear. |
| 8 | Docs and version | Update INSTALL.md, the PRD Addendum and AGENTS.md. Bump the version from 0.9.3 to **0.9.4**. |
| A | CSV rebuild speed | A timing test rewrites the full `Deletion log.csv` from 100,000 database rows. The expected time is about 1 s locally. Record the measured time. |
| B | Scan folder missing or unreachable | Handled whenever the app writes to the scan folder: each delete batch, the check before the next scan, and PDF creation. **B1. OneDrive online-only placeholder:** the folder exists, so write normally. No message. **B2. Folder deleted, moved or renamed, but its location can be reached:** re-create the same folder path, rewrite the full `Deletion log.csv` from the database, and re-create `Scan result.xlsx` from the database snapshot. Show one info message: "The report folder was missing, so it was created again: <path>." **B3. Location unreachable** (drive unplugged, network down, OneDrive signed out, no permission). Before a new scan clears the database, ask once: "The deletion log for your previous scan can't be saved to <path>. Choose another folder to save it, or start the new scan without saving it." Buttons: **[Choose folder]** / **[Start scan without saving]**. Choose folder creates a new `Scan YYYY-MM-DD HHMM` folder inside the chosen folder and writes the CSV and the xlsx there, then scans. Start without saving lets the scan go ahead; the log is lost (the firm's decision). During a delete batch (not a new scan), B3 keeps the rows in the database and shows "Deletion log.csv couldn't be updated; it will be saved later." It never blocks or fails the delete. |

### 1.2 Decisions this plan makes (the owner should know)

| # | Decision | Why |
|---|---|---|
| D1 | **The database stores skipped and failed rows too**, with reason, Windows code, user, PC and the local-time text. Every query that counts *deletions* filters on the "gone" results. This reverses DELETE_PLAN chunk 4: "Do not store skips in SQLite". | Rule 4 rebuilds the CSV from the database, so the database must hold every CSV row. Storing the local-time text makes a rebuilt CSV byte-identical. |
| D2 | **Deleted files are moved, not erased, in the database.** `remove_files` moves file rows to a new `file_removed` table and dropped groups to `grp_removed`. The Results queries keep reading `file` and `grp`, so they do not change. The scan-time result is rebuilt from both. | Rule B2 re-creates the xlsx "from the snapshot". Without this, the re-created xlsx would list fewer files after a delete. The 200k-group query speed is unchanged. |
| D3 | **Every file's log row is committed to the database right after the file is handled**, then written to the open CSV. The snapshot update (`remove_files`) stays batched every 100 files. If the **database** write fails, the run stops after that file; this is today's rule for a CSV failure. A **CSV** failure never stops a run. | This keeps today's crash safety: the CSV was flushed per row. Batching log rows every 100 would lose up to 99 outcomes in a crash. |
| D4 | **The reports parent folder is excluded from scans**, like ClearVault's own data folder. It is not shown in Settings > Excluded folders. **[Change…] always stores `<picked folder>\ClearVault Reports`** and shows that full path. So picking `D:\Clients` or a drive root never drops the user's data from scans. | Documents is usually scanned. Copied scan folders would otherwise show up as duplicates, and could be deleted. |
| D5 | **Clicking Create Report again saves `Summary report (2).pdf`**, then `(3)` and so on. | The same never-overwrite rule as the folder. |
| D6 | **Create Report waits until the CSV is complete.** If the CSV is locked, Create Report refuses with "Close Deletion log.csv; it will be updated afterwards." It also refuses while the xlsx is still being written. | The PDF prints the CSV's row count. |
| D7 | **Excel export is removed.** Create Report makes the PDF only. These all go: the PDF/Excel menu, `estimate_pdf_pages`, the "long PDF" warning and `reveal_last_report`. | The xlsx is already in the folder, and the PDF is about 2 pages. |
| D8 | **0.9.3 snapshots (V5 → V6).** Rows removed before 0.9.4 are gone from the database. The original extra copies and bytes are rebuilt exactly: the live value plus the deleted rows. The group count and the deleted files' rows cannot be rebuilt. The PDF and the About sheet say: "Scan made with an earlier version; files deleted before 0.9.4 are not listed." Such a scan has no folder; one is created from the scan time the first time it is needed. Old CSVs in `deletion-records` are **left in place and never deleted**. | Honest totals without guessing. No user data is removed. |
| D9 | **The OneDrive warning** shows once per folder choice. A settings flag remembers that the user kept the folder. Known Folder Move often puts Documents inside OneDrive, so the default folder triggers this warning on many PCs. | The owner asked to "warn once". |
| D10 | **A re-created `Scan result.xlsx` (B2) carries the scan finish time as its document date.** If two writes of the same data then give identical bytes (chunk 2 test), the SHA-256 stays the same. If not, the new hash is stored and the PDF says "Re-created on <date>". | The PDF always prints the hash of the file that is in the folder. |
| D11 | **"Start scan without saving" (B3)** writes one line to the diagnostic log with counts only: `deletion_log_discarded rows=N`. Nothing else is written. | It is the firm's choice, but support should be able to see that it happened. |

### 1.3 Older scans (Previous Scan Results)

- The database only ever holds **one** snapshot. Current Scan Results and Previous Scan Results are the same page over the same snapshot. So Create Report works on both, for that scan.
- Older scans exist only as their `Scan …` folders on disk, with whatever the user kept. ClearVault does not list, read or change them. **"Open Reports Folder"** in Settings shows them.
- No history page and no re-generation for older scans.

---

## 2. How it works (overview)

```
Scan finishes -> persist_snapshot (V6: found_* = totals; file_removed/grp_removed emptied)
  -> status "completed" published (results show at once)
  -> report thread: ensure_scan_folder()
       claim <parent>\Scan YYYY-MM-DD HHMM[ (n)]  (create_dir claims the name)
       Scan result.xlsx <- store.load_scan_result_at_scan() (temp, rename, SHA-256, read-only)
       failure -> scan_status.report_problem (shown once on the Results page)

ensure_scan_folder()  (every write: delete batch, next-scan check, PDF)
  folder exists (also OneDrive placeholder)              -> Ok              (B1)
  missing, location reachable -> create same path, rebuild CSV and xlsx
                                 -> Ok(recreated)  "The report folder was missing ..." (B2)
  unreachable                                            -> Unavailable     (B3)

Delete run (start_delete): never refused for folder or CSV reasons
  ensure_scan_folder; open Deletion log.csv for append (locked/unavailable -> CSV pending)
  per file: store.append_deletion(row)   [DB commit; failure stops the run]
            CSV row + flush               [failure: CSV pending; run goes on]
  every 100 files and at the end: remove_files(ids) (moves rows); CSV sync; set_log_sync
  result: counts, [Open folder], one line if the CSV is pending (locked / B3 / B2 info)

sync_deletion_log (Results focus, Create Report, app exit, next scan start)
  size == log_bytes and last id written -> nothing | newer rows -> append | else -> rebuild

Next scan (start_scan, slot claimed) -> sync_deletion_log
  failure -> slot released, error deletion_log_unsaved -> B3 dialog
     [Choose folder] -> save_scan_report_to {folder} -> start_scan again
     [Start scan without saving] -> start_scan {discardLog: true}

Create Report -> ensure_scan_folder, sync_deletion_log (locked -> refuse, D6)
  -> Summary report.pdf (or "(n)") -> open the folder
```

**Files in a scan folder:**
- `Scan result.xlsx`;
- `Deletion log.csv`, only after a delete;
- `Summary report.pdf`, `Summary report (2).pdf` …, only when the user clicks Create Report.

---

## 3. Chunks

| # | Chunk | Builds | Review |
|---|---|---|---|
| 1 | Storage V6 and domain | `domain`, `storage` | Opus |
| 2 | `Scan result.xlsx` writer and folder helpers | `reporting`, `platform` | Opus |
| 3 | Scan folder, settings, xlsx at scan end, B1/B2/B3 detection | `clearvault-ca` | Opus |
| 4 | Deletion log: database first, CSV per scan, next-scan gate | `clearvault-ca` | Opus **+ safety review** |
| 5 | Short `Summary report.pdf` and Create Report | `reporting`, `clearvault-ca` | Opus |
| 6 | UI: Settings, Create Report, delete result screen, dialogs | UI (+ app build) | Opus |
| 7 | Docs, version 0.9.4, end-to-end checks, push | workspace | Opus final + Haiku checklist |

---

### Chunk 1 — Storage V6 and domain

**Goal.**
- The scan keeps its original totals and its scan-time rows (D2).
- `deletion` holds every log row (D1).
- The scan row remembers its folder, the xlsx hash and how far the CSV has been written.

**Files.**
- `crates/domain/src/lib.rs`:
  - `DeletionRecord` gains these `#[serde(default)]` fields:
    - `run_id`;
    - `at_local`, the CSV time text `YYYY-MM-DD HH:MM:SS`;
    - `reason`, a `Reason::code()` text (`''` when none);
    - `os_code`, `0x…` or `''`;
    - `windows_user`;
    - `pc_name`.
  - `result` gains the values `skipped` and `not_attempted`.
  - New `DeletionRecord::is_gone()`: true for `recycled`, `deleted`, `deleted_permanently_by_windows` and `deleted_unconfirmed`.
  - New `ScanFacts`:
    - `found_groups`, `found_extra_copies`, `found_extra_bytes`, `found_estimated` (D8);
    - `report_dir: Option<PathBuf>`, `xlsx_sha256`, `xlsx_recreated_at: Option<String>`;
    - `log_path: Option<PathBuf>`, `log_last_id: i64`, `log_bytes: u64`.
  - New `DeletionCounts`:
    - `recycled`, `permanent`, `by_windows`, `unconfirmed`, `skipped`, `not_attempted`;
    - `rows` (all rows);
    - `gone_bytes`.
  - `DeletionRecord` derives `Default`, so the existing struct literal in `delete.rs` still compiles with `..Default::default()`.
  - `ReportMeta.deletions` stays for now, filled from rows that left. Chunk 5 replaces it with `DeletionCounts` and removes it.
  - `AppSettings` gains two `#[serde(default)]` fields:
    - `report_folder: Option<PathBuf>`, where `None` means the default folder;
    - `report_folder_cloud_ok: bool` (D9).

    `Default` and `RawAppSettings` follow.
- `crates/storage/src/schema.rs`, **V6**:
  ```sql
  ALTER TABLE scan ADD COLUMN found_groups INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE scan ADD COLUMN found_extra_copies INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE scan ADD COLUMN found_extra_bytes INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE scan ADD COLUMN found_estimated INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE scan ADD COLUMN report_dir TEXT NOT NULL DEFAULT '';
  ALTER TABLE scan ADD COLUMN xlsx_sha256 TEXT NOT NULL DEFAULT '';
  ALTER TABLE scan ADD COLUMN xlsx_recreated_at TEXT NOT NULL DEFAULT '';
  ALTER TABLE scan ADD COLUMN log_path TEXT NOT NULL DEFAULT '';
  ALTER TABLE scan ADD COLUMN log_last_id INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE scan ADD COLUMN log_bytes INTEGER NOT NULL DEFAULT 0;
  -- V5 rows are all files that left; each one lowered extra copies by 1 and bytes by its size.
  UPDATE scan SET
    found_groups = total_groups,
    found_extra_copies = extra_copies + (SELECT COUNT(*) FROM deletion),
    found_extra_bytes = extra_bytes + (SELECT COALESCE(SUM(size_bytes), 0) FROM deletion),
    found_estimated = (SELECT COUNT(*) > 0 FROM deletion);
  ALTER TABLE deletion ADD COLUMN at_local TEXT NOT NULL DEFAULT '';
  ALTER TABLE deletion ADD COLUMN reason TEXT NOT NULL DEFAULT '';
  ALTER TABLE deletion ADD COLUMN os_code TEXT NOT NULL DEFAULT '';
  ALTER TABLE deletion ADD COLUMN windows_user TEXT NOT NULL DEFAULT '';
  ALTER TABLE deletion ADD COLUMN pc_name TEXT NOT NULL DEFAULT '';
  -- Scan-time rows taken out of the live results (D2). Same columns as file / grp, ids kept.
  CREATE TABLE file_removed (id INTEGER PRIMARY KEY, group_id INTEGER NOT NULL,
    file_name TEXT NOT NULL, path TEXT NOT NULL, modified INTEGER);
  CREATE TABLE grp_removed (id INTEGER PRIMARY KEY, group_id TEXT NOT NULL,
    size_bytes INTEGER NOT NULL, hash TEXT NOT NULL);
  ```
- `crates/storage/src/lib.rs`:
  - **`write_snapshot`**:
    - sets `found_*` to the totals it writes, and `found_estimated = 0`;
    - resets the report and log columns;
    - clears `deletion`, `file_removed` and `grp_removed`. Chunk 4 makes sure the CSV is complete before this runs.
  - **New `remove_rows(ids)`** never touches `found_*`. **`remove_files(run_id, ids, records)`** stays as a thin wrapper (`append_deletion` per record, then `remove_rows`), so `delete.rs` builds unchanged. Chunk 4 switches the caller and removes the wrapper.
    - Each file row is copied into `file_removed`, then deleted.
    - A group left with fewer than 2 files: its last file row goes to `file_removed`, and its `grp` row to `grp_removed`.
    - The live totals are recomputed as today.
  - **New `load_scan_result_at_scan()`**: like `load_scan_result`, but over `grp ∪ grp_removed` and `file ∪ file_removed`, in id order, built with `DuplicateGroup::new`. The result equals the result as stored at scan end. Trial snapshots keep `trial_limited`.
  - **New `append_deletion(&DeletionRecord) -> i64`** returns the row id; one transaction. `group_name` is looked up from the file row, which still exists at that point.
  - **Counting:** `summary().deleted_files` and `last_deleted_at_utc` count gone rows only. `deletions()` (gone rows only) is kept for tests.
  - **New functions:**
    - `deletion_counts()`;
    - `deletion_rows_after(after_id, limit) -> Vec<(i64, DeletionRecord)>`, in id order;
    - `scan_facts()`;
    - `set_scan_report(dir, sha, recreated_at)` and `set_log_sync(path, last_id, bytes)`. Both setters return an error when there is no snapshot.
  - **`load_report_source`** returns `(ScanResult at scan, unreadable, skipped_locations, ScanFacts, DeletionCounts)`.

**Tests.**
- **V5 → V6 with deletions:**
  - `found_extra_copies` and `found_extra_bytes` equal the pre-delete values;
  - `found_estimated = 1`;
  - old rows read back with empty new fields.
- **V5 → V6 with no deletions:** `found_*` equals the live values; `found_estimated = 0`.
- **`remove_files`** (3 copies → 2; 2 copies → group gone):
  - the live results and totals shrink;
  - `found_*` stays the same;
  - `load_scan_result_at_scan()` **equals the original `ScanResult`**: same groups, files, order, names and hashes.
- `query_groups`, `filter_options`, the category counts and `contains_path` see only live rows.
- **`append_deletion`** stores skipped rows. `summary().deleted_files`, `deletions()` and `deletion_counts()` count correctly; skips are not counted as deleted.
- `deletion_rows_after` pages in id order.
- **A new snapshot** clears `deletion`, `file_removed` and `grp_removed`, and resets the report and log columns.
- Setters without a snapshot return an error.
- Rollback on error, using the existing failing-hook pattern.
- An old `settings.json` without the new fields loads with `None` and `false`.

**Verification.**
- `cargo clippy -p domain -p storage --all-targets -- -D warnings`
- `cargo test --release -p domain -p storage`
- The 200k timing test: `query_groups` is still under 1 s, and `remove_files` of 100 files stays in the same range.
- **Every chunk is additive and leaves the workspace building.** An old API is removed only in the chunk that rewrites its callers: `remove_files` and `deletions()` in chunk 4; `ReportMeta.deletions`, `write_excel`'s export path and `export_report` in chunk 5. To check this cheaply, run `cargo check -p reporting -p clearvault-ca` here; it builds no binaries.

**Do not.**
- Do not renumber ids.
- Do not edit V1–V5.
- Do not add a `gone` flag to `file` and `grp`: every query would change (D2).

---

### Chunk 2 — `Scan result.xlsx` writer and folder helpers

**Goal.** A pure, tested writer for the scan-time workbook, plus folder naming and folder checks. Nothing is wired into the app yet.

**Files.**
- **`crates/reporting/src/excel.rs`** becomes the scan-result workbook.
  - **Sheets:**
    - About;
    - Duplicate files, then `Duplicate files (2)` and so on. This is the existing 1,000,000-row split; a group never spans two sheets;
    - By Type;
    - By Location.

    The Deleted Files sheet and the "files deleted after the scan" lines are removed.
  - **Group sheet columns:** today's columns, plus **Hash (BLAKE3)** (the group hash; `''` for old rows).
  - **About sheet:**
    - prepared for (organisation or TRIAL VERSION);
    - scan finished (local time and zone);
    - locations scanned, and locations not scanned;
    - files scanned, duplicate groups, extra copies, and space used by extra copies (bytes and readable), from `ScanFacts.found_*`;
    - which sheets hold the file rows;
    - app version;
    - "This workbook shows the duplicate files found when the scan finished. ClearVault does not change it after deletions; see Deletion log.csv in the same folder."
    - "The sheets are protected against accidental changes (no password)."
    - On the trial: "TRIAL VERSION: first 50 duplicate groups only (A–Z by file name). Every figure covers those groups only."
    - With `found_estimated`: the D8 line.
    - When re-created (B2): "Re-created on <date> from ClearVault's copy of the scan."
  - **Read-only measures:**
    - `Workbook::read_only_recommended()`.
    - Every sheet gets `protect_with_options`, with no password and `ProtectionOptions { use_autofilter: true, select_locked_cells: true, select_unlocked_cells: true, format_columns: true, ..Default::default() }`.
    - **Check first** in `~/.cargo/registry/.../rust_xlsxwriter-0.105.0` that protection and `autofilter` work on `add_worksheet_with_constant_memory()` sheets. If they do not, protect only the normal sheets, and record that in the brief.
  - `DocProperties::set_creation_datetime(scan finish time)` (D10).
  - Every text cell still goes through `write_string`. No formulas, no hyperlinks.
- **`crates/reporting/src/lib.rs`:**
  - New `write_scan_result(model, dir) -> Result<ScanResultFile { path, sha256 }, String>`:
    1. writes `.Scan result.xlsx.clearvault-tmp` in `dir`;
    2. renames it to `Scan result.xlsx`. An existing file is an error and is never overwritten (the B2 re-create only runs when the file is missing);
    3. computes the SHA-256 of the final file, with `sha2` 0.10 (already in `Cargo.lock` through `licensing`);
    4. sets the read-only attribute.
  - The `ReportExporter` trait and today's Excel export stay until chunk 5, which removes them with their caller. The new writer is added beside them. `cargo check -p clearvault-ca` must still pass.
- **New `crates/reporting/src/folder.rs`** (pure, no Windows calls):
  - `scan_folder_name(local: OffsetDateTime)` returns `"Scan YYYY-MM-DD HHMM"`.
  - `claim_scan_folder(parent, name) -> io::Result<PathBuf>`: `create_dir_all(parent)`, then `create_dir(name)`. On `AlreadyExists`, try ` (2)` up to ` (99)`. `create_dir` makes the claim atomic.
  - `unique_file(dir, stem, ext)`: the first free name of `stem.ext`, `stem (2).ext` and so on.
  - `check_writable(dir) -> Result<(), WriteProblem>`: creates and deletes `.clearvault-write-test` with `create_new`. `WriteProblem` is `ReadOnly`, `Missing` or `Other(code)`.
  - `folder_state(dir) -> FolderState`, behind a small `Fs` trait so B1/B2/B3 can be tested with a fake filesystem. Values:
    - `Present`;
    - `MissingReachable`: the nearest existing ancestor is found on the same drive or share, and `check_writable` passes there;
    - `Unreachable(reason)`.
- **`crates/platform/src/known_folders.rs`:** add `KnownFolder::Documents` (`FOLDERID_Documents`). The non-Windows stub returns `Unsupported`.
- **`crates/platform` (or `core_engine::protections`):** a public `is_in_cloud_folder(path) -> bool`. It uses the existing `onedrive_account_folders()` and `user_sync_roots()`, and the protection set's prefix compare.

**Tests.**
- **Re-read with `calamine`:**
  - About values match the model;
  - the trial line appears only on the trial;
  - a formula-like file name stays a string;
  - the Hash column is present;
  - there is no Deleted Files sheet.
- **`write_excel_with_limit` with a small limit:** groups are never split; sheets are named `(2)`, `(3)`.
- **Protection:** unzip and check for `<sheetProtection` with `autoFilter="0"` on each sheet, and for `readOnlyRecommended="1"`.
- **`write_scan_result`:**
  - an existing file gives an error and is left unchanged;
  - the SHA-256 equals an independent hash of the file;
  - the file is read-only afterwards;
  - no temp file is left after a failure.
- **D10:** write the same model twice, into two folders. Record whether the bytes are identical; the answer decides the PDF wording in chunk 5.
- **`claim_scan_folder`:** the name format; ` (2)` when the name is taken; an existing folder is never reused.
- **`unique_file`** gives `(2)`, then `(3)`.
- **`folder_state`** with the fake `Fs`:
  - folder present → `Present`;
  - folder gone but parent present → `MissingReachable`;
  - drive root gone → `Unreachable`;
  - ancestor read-only → `Unreachable`.
- `KnownFolder::Documents` resolves on Windows (`--ignored`).

**Verification.**
- `cargo clippy -p reporting -p platform --all-targets -- -D warnings`
- `cargo test --release -p reporting -p platform`
- Manual: open a workbook in Excel. Check the read-only prompt, that AutoFilter works, that editing is refused, and that Malayalam names display.

**Do not.**
- Do not add formulas, hyperlinks or a password.
- Do not call the workbook "secure" or "tamper-proof".
- Do not touch the PDF here.

---

### Chunk 3 — Scan folder, settings, xlsx at scan end, B1/B2/B3 detection

**Goal.**
- Every successful scan gets its folder and `Scan result.xlsx`, without delaying or failing the scan.
- The parent folder is a setting.
- One function decides B1/B2/B3 for every later write.

**Files.**
- **New `src-tauri/src/reports.rs`:**
  - `report_parent(settings)`: `settings.report_folder`; otherwise `KnownFolder::Documents\ClearVault Reports`; if Documents cannot be resolved, `%USERPROFILE%\Documents\ClearVault Reports`.
  - `ReportLock`: a `Mutex<()>` in managed state, so two writers never touch the folder at the same time.
    - **It is taken once, at each entry point**: the scan-end thread, a command, the start and end of a delete run, or app exit.
    - Inner helpers (`ensure_scan_folder`, `sync_deletion_log`, `rebuild`) take a `&ReportGuard` and **never lock again**. `std::sync::Mutex` is not re-entrant, so locking again would deadlock.
    - **A delete run uses `try_lock`.** If the lock is busy (for example, the scan-end xlsx is still being written), the CSV is marked pending and the run goes on. This keeps rule B3: a delete is never blocked.
    - Per-row CSV appends during a run need no lock: the run holds the open file, and scans and Create Report are refused while a delete runs.
  - `ensure_scan_folder(app) -> Result<FolderOk { dir, recreated: bool }, ReportProblem>`:
    1. Read `scan_facts()`. No snapshot → `NoScan`.
    2. `report_dir` is empty (first time, or a 0.9.3 scan): `check_writable(parent)`, then `claim_scan_folder(parent, name from completed_at_utc in local time)`, then `set_scan_report`.
    3. `report_dir` is set: check `folder_state`.
       - **B1** `Present` (an OneDrive placeholder counts): use it. No message.
       - **B2** `MissingReachable`: `create_dir_all` the **same path**, re-create the xlsx, rebuild the CSV (chunk 4), and return `recreated: true`. The caller shows "The report folder was missing, so it was created again: <path>." once.
       - **B3** `Unreachable`: return `ReportProblem::Unavailable(path, plain reason)`.
    4. If `Scan result.xlsx` is missing from a present folder, write it from `load_scan_result_at_scan()`. Release the store lock before writing. Then `set_scan_report(dir, sha, recreated_at)`. The scan-end write is this same call.
  - `report_state(app)`: the folder, whether the xlsx is present, the log status (chunk 4), and the last problem text.
- **`commands/scan.rs`:**
  - After `apply_end` publishes `completed`, start a normal-priority `std::thread` named `clearvault-report` that calls `ensure_scan_folder`. It never runs on the scan pool. The store lock is held only inside store calls.
  - On failure, set `ScanSlot.status.report_problem: Option<String>`, if the generation still matches. The Results page shows it once (chunk 6). The next scan clears it.
  - **D4:** add `report_parent(settings)` to the scan's protection set, like `own_data_dir`, without changing the saved exclusions. If `resolve_protections_with` takes only one own-data path, pass a slice.
- **`commands/settings.rs`:**
  - `report_folder` and `report_folder_cloud_ok` are saved with the other settings.
  - New `check_report_folder { path? }` → `{ path, writable, problem_text?, in_cloud }`. It creates nothing except the probe file, in an existing folder.
- **New commands in `commands/report.rs`:**
  - `get_report_state`.
  - `open_reports_folder { scan: bool }`: opens the scan folder when `scan` is set and the folder exists; otherwise the parent (created if missing). Uses `platform::shell::open`.
  - `retry_scan_report`: calls `ensure_scan_folder`. Used after the user picks another folder in Settings.
  - `save_scan_report_to { folder }` (used by B3, and by Create Report in B3):
    - writes `Scan result.xlsx` and `Deletion log.csv` (chunk 4) into a new `Scan YYYY-MM-DD HHMM` folder inside the chosen folder (commit d88d2b7), so the names are always the usual ones;
    - sets `report_dir` to that folder, and `log_path`;
    - refuses with `busy` while a scan or a delete runs.
- **`lib.rs`, `build.rs`, `capabilities/default.json`:** register the commands. Commit the generated `permissions/autogenerated/*.toml`.
- **`error.rs`:** add `reports_folder_unavailable`.

**Tests.** Inner functions are split from the Tauri wrappers, with a temp store and temp folders. Use the fake `Fs` from chunk 2 where a real setup is hard.
- **Completed scan:** `Scan YYYY-MM-DD HHMM\Scan result.xlsx` exists. `report_dir` and `xlsx_sha256` are set, and the hash matches.
- **Parent folder read-only:**
  - the scan is still stored and counted;
  - `report_problem` is set;
  - no folder is created.
- Two scans in the same minute → the second folder gets ` (2)`.
- **B1:** folder present → no message; nothing re-created.
- **B2:** the folder is deleted after a delete batch →
  - the same path is re-created, with `recreated: true`;
  - the new xlsx lists the deleted files too, so it equals the scan-time result.
- **B3:** the fake `Fs` makes the root unreachable → `Unavailable` with the path; nothing is written anywhere else.
- **`save_scan_report_to`:**
  - both files land in a new `Scan YYYY-MM-DD HHMM` folder inside the chosen folder;
  - `report_dir` is updated;
  - names get `(2)` if taken.
- **`report_parent`:** the default ends with `ClearVault Reports`; the setting overrides it.
- A file under the reports parent is classified as protected in a scan.
- **`ReportLock`:** two calls at once write one xlsx.

**Verification.**
- `cargo clippy -p reporting -p clearvault-ca --all-targets -- -D warnings`
- `cargo test --release -p clearvault-ca reports scan`
- `cargo build --release`. The app starts, and a scan creates the folder in Documents.

**Edge cases.**
- **The app closes while the xlsx is being written:** the temp file stays and the xlsx is missing. The next `ensure_scan_folder` writes the xlsx and replaces the stale temp file.
- **No duplicates found:** the folder and the xlsx are still written (About sheet, empty group sheet). One rule, no special case.
- **Trial:** the snapshot is already cut to 50 groups, and the About sheet says so.

**Do not.**
- Do not delay "completed" for the xlsx.
- Do not fail the scan, or count it differently, if the xlsx fails.
- Do not show a pop-up from the worker thread.
- Do not write anywhere except the reports folder or a folder the user chose.

---

### Chunk 4 — Deletion log: database first, CSV per scan, next-scan gate

**Goal.**
- The database holds every log row before anything else happens.
- `Deletion log.csv` follows the database and can always be rebuilt from it.
- The CSV is complete before a new scan clears the database, unless the user chose to start without saving.

**Files.**
- **`src-tauri/src/deletion_record.rs` → rename to `deletion_log.rs`:**
  - **Remove** `records_dir`, `FOLDER_NAME`, the per-run file name and `RecordWriter::create`.
  - **Keep** `texts()`, `safe()` and the column logic. Columns, in order:
    `Date and time (local), File path, Size (bytes), Hash (BLAKE3), Method, Result, Reason, Windows code, Kept copy, Windows user, PC name, Run ID`.
    - Method: `Recycle Bin` or `Permanent`.
    - Result: today's texts.
    - Reason: the `Reason::text()` for the stored code.
  - `row_cells(&DeletionRecord) -> [String; 12]`. It is pure, so a rebuild gives the same bytes as the appends did.
  - `LogFile::open_append(path)`:
    - opens the file, or creates it with BOM, header and CRLF;
    - returns `Locked` on error 32 or 33, or on `PermissionDenied` for an existing file;
    - returns `Failed` on anything else.
  - `write_row` writes and flushes. `sync()` calls `sync_data`.
  - `rebuild(path, store)`:
    1. writes `.Deletion log.csv.clearvault-tmp` from `deletion_rows_after(0, …)` in pages of 5,000, then syncs it;
    2. renames it over the target (`MoveFileExW` replace). If the target is locked: return `Locked` and remove the temp file;
    3. returns `(last_id, bytes)`.
  - `sync_deletion_log(app, &ReportGuard) -> LogStatus` (the caller holds `ReportLock`; see chunk 3). Results: `NothingToDo`, `Synced { recreated }`, `Locked(path)` or `Unavailable(path, text)`. Steps:
    1. No rows → `NothingToDo`.
    2. `ensure_scan_folder`. B3 → `Unavailable`. B2 → the folder was re-created, so rebuild.
    3. The log path is `log_path`, otherwise `<report_dir>\Deletion log.csv`.
    4. File size == `log_bytes` and `log_last_id` == max id → `Synced`.
    5. File size == `log_bytes` and newer rows exist → append them, then `set_log_sync`.
    6. Anything else (missing, shorter, longer, never written) → `rebuild`, then `set_log_sync`.
- **`commands/delete.rs`:**
  - **Nothing about the folder or the CSV can refuse or stop a delete** (rule B3).
  - **Run start:** in the run thread, `try_lock` `ReportLock`. If it is busy, the CSV is pending for this run. Otherwise, replace `RecordWriter::create` with `sync_deletion_log` (this brings an existing CSV up to date, and covers B2), then `LogFile::open_append`. On `Locked`, `Failed` or `Unavailable`, the CSV is "pending" for this run, with the matching message.
  - **`execute`, per outcome**, in this order:
    1. Build the `DeletionRecord` for every outcome, skips included, with `at_local`, user, PC, reason code, OS code and run id.
    2. `store.lock().append_deletion(&rec)`. On error: set `record_failed` and cancel after this file. This is today's rule, now applied to the database.
    3. If the CSV is open: `write_row`. On error: close the CSV and mark it pending. Never cancel.
    4. If the file is gone: push its id for `remove_files`.
  - **Every 100 files, and at the end:**
    1. `remove_files`. On failure: warn and keep the ids pending, as today.
    2. CSV `sync()`.
    3. `set_log_sync(path, last id written, file length)`, only while the CSV is not pending.
  - **At the end:** if the CSV was pending, try `sync_deletion_log` once.
  - **Final status** carries `scan_folder` and `log_message: Option<String>`, which is one of:
    - locked: "Close Deletion log.csv; it will be updated afterwards."
    - B3: "Deletion log.csv couldn't be updated; it will be saved later."
    - B2 (info): "The report folder was missing, so it was created again: <path>."
  - Switch to `append_deletion` and `remove_rows`, and remove the old `remove_files` wrapper and `deletions()` users (chunk 1 API).
  - Remove the `open_deletion_records` command. `open_reports_folder` replaces it.
  - Diagnostic log: counts only, plus `log_pending=bool`. No paths.
- **`commands/scan.rs` gate:**
  - `start_scan` gains an optional `discardLog: bool`.
  - In `start_scan_inner`, right **after** `claim_scan_slot` (no delete can start from then on) and before resolution, call `sync_deletion_log`:
    - `NothingToDo` or `Synced` → go on.
    - `Locked` or `Unavailable` → `release_after_failed_prepare`, then return `deletion_log_unsaved` with: "The deletion log for your previous scan can't be saved to <path>. Choose another folder to save it, or start the new scan without saving it." For `Locked`, add: "If Deletion log.csv is open in Excel, close it and try again."
  - With `discardLog: true`: skip the gate, write `deletion_log_discarded rows=N` to the diagnostic log (D11), and go on.
  - Deletes cannot run during a scan. So a CSV that was complete when the scan started is still complete when `write_snapshot` clears the table.
- **New command `sync_deletion_log`** → `{ status, message?, folder }`, for the UI (chunk 6).
- **`save_scan_report_to`** (chunk 3) now also rebuilds the CSV into a new `Scan YYYY-MM-DD HHMM` folder inside the chosen folder and sets `log_path`.
- **`RunEvent::Exit`:** a best-effort `sync_deletion_log` after the delete grace period. Errors are ignored.
- **`error.rs`:** add `deletion_log_unsaved`. `record_unavailable` stays, for a failed database append.
- **`lib.rs`, `build.rs`, capabilities and autogenerated permissions:** remove `open_deletion_records`; add the new commands.
- **`logging.rs` and `build_log_zip`:** unchanged. The CSV is never in `logs\`.

**Tests.** These use a fake `DeleteFs`, the fake `Fs` for the folder cases, and a temp store and folder.
- **A run of 3 files** (1 recycled, 1 skipped, 1 permanent):
  - 3 database rows;
  - the CSV is BOM + header + 3 rows, in the same order;
  - `deletion_counts` gives 1/1/1;
  - `log_bytes` equals the file length.
- **A second run:** rows are appended and the file is not rewritten (same creation time, first bytes unchanged).
- **CSV opened with deny-write sharing during the run** (like Excel):
  - the run completes;
  - every database row is present;
  - the status shows the locked message;
  - after the handle closes, `sync_deletion_log` rebuilds the CSV, and it equals the database.
- **CSV deleted by the user** → rebuilt.
- **CSV with an extra partial line** (crash after a write) → rebuilt, with no duplicate rows.
- **Rebuild output** equals the appended output, byte for byte.
- **A — rebuild speed:**
  - Rebuild from 100,000 synthetic rows (with Malayalam paths).
  - Mark the test `#[ignore]`; run it with `--release -- --ignored --nocapture`.
  - Expect about 1 s on this PC.
  - **Record the measured time** in the chunk brief and in the commit message. More than 5 s is a finding for Opus.
- **B1** (fake `Fs`: folder present, marked as a placeholder): normal append, no message.
- **B2 during a delete batch** (folder removed):
  - the same path is re-created;
  - the full CSV is rewritten and equals the database;
  - the xlsx is re-created;
  - the info message is shown;
  - the run is not affected.
- **B3 during a delete batch** (root unreachable):
  - the run completes and every row is in the database;
  - the message is "couldn't be updated; it will be saved later";
  - no file is written anywhere else.
- **B3 at the next scan:**
  - returns `deletion_log_unsaved` with the path;
  - the slot is released;
  - the snapshot and `deletion` are untouched.

  Then each way out:
  - `save_scan_report_to` puts the CSV and the xlsx in a new `Scan YYYY-MM-DD HHMM` folder inside the chosen folder. The scan then proceeds, and the chosen folder's CSV holds every row.
  - `discardLog: true`: the scan proceeds, the counts-only diagnostic line is written, and nothing is written to disk.
- **Gate with an out-of-date CSV in a reachable folder:** the CSV is completed first, then the scan starts.
- **`append_deletion` fails** (hook): the run stops after that file, and no file is touched after the failure.
- A formula cell `=cmd|' /C calc'!A1` is neutralised.
- Malayalam and Arabic paths round-trip.
- The `build_log_zip` output has no CSV.
- The existing delete tests (keep one copy, permanent confirmation, halt) still pass.

**Verification.**
- `cargo clippy -p clearvault-ca --all-targets -- -D warnings`
- `cargo test --release -p clearvault-ca delete deletion_log scan reports`
- `cargo test --release -p clearvault-ca deletion_log -- --ignored --nocapture` (A)
- `git grep -n "deletion-records\|records_dir\|open_deletion_records" src-tauri ui` → nothing.
- **Timing (D3):**
  - Delete 1,000 files on this PC and on the Server 2016 box (HDD), and note ms per file against 0.9.3.
  - If the per-file commit adds more than 10 ms per file, commit log rows every 10 files instead (the CSV follows), and record that in the brief.
- **Opus safety review** before chunk 5. It covers this chunk **and the chunk 1 storage diff**: `remove_rows` moving rows, `write_snapshot` clearing, and the V6 backfill. Check that:
  - no file is touched before its database row can be written;
  - a CSV or folder problem never deletes, skips, retries or blocks a file;
  - the gate cannot be bypassed except by the explicit "Start scan without saving";
  - `write_snapshot` never runs with an unsynced CSV, unless the user chose that;
  - B2 re-creates only the scan folder's own path;
  - the diagnostic log has no paths;
  - DELETE_PLAN sections 1.4 and 3 are unchanged.

**Edge cases.**
- **The app closes mid-run:** the database has every finished file. The CSV size differs from `log_bytes`, so the next sync rebuilds it.
- **The CSV is OneDrive online-only and the PC is offline:** opening it fails. This is handled as B3: the rows stay in the database and are saved later.

**Do not.**
- Do not stop, refuse or alter a delete because of the CSV or the folder.
- Do not delete or move the old `deletion-records` folder or its files.
- Do not write the CSV anywhere except the scan folder or a folder the user chose.
- Do not hold the store lock across a file operation or a CSV rebuild.

---

### Chunk 5 — Short `Summary report.pdf` and Create Report

**Goal.** One click makes a short PDF in the scan folder, which points to the xlsx and the CSV. Then the folder opens.

**Files.**
- **`crates/reporting/src/model.rs`:** the PDF model drops `deletions` and the per-file data. It takes:
  - `ScanFacts` and `DeletionCounts`;
  - the xlsx name, and whether it is present;
  - the CSV name and its row count;
  - the locations and the skipped data.

  The xlsx (chunk 2) keeps its own model of groups and files.
- **`crates/reporting/src/pdf/layout.rs`:**
  - **Keep** the header, footer, trial banner, watermark and text engine.
  - **Remove** the file list, the deleted section, `top10` and `breakdown` (about 1,000 lines).
  - **New content:**
    1. **Title:** "ClearVault CA — Duplicate files summary"; prepared for; the trial banner on the trial.
    2. **Scan:** finished (local time); locations scanned; not scanned; files scanned; files that could not be read.
    3. **Found at scan:** duplicate groups, extra copies, and space used by extra copies (`found_*`). With `found_estimated`, add the D8 line.
    4. **Deleted from this scan's results** (counts only), or "No files have been deleted from these results.":
       - moved to the Recycle Bin;
       - deleted permanently;
       - deleted permanently by Windows;
       - gone, not confirmed;
       - skipped;
       - not reached (stopped);
       - space no longer used by these copies (`gone_bytes`).
    5. **Files in this folder:**
       - "Scan result.xlsx — every duplicate file found at scan time."
         - Then "SHA-256: <stored hash>" and the check command `Get-FileHash -Algorithm SHA256 ".\Scan result.xlsx"` (run in this folder).
         - If the file was re-created and the hash changed (D10): "Re-created on <date>."
       - "Deletion log.csv — one row per file ClearVault tried to delete (N rows)", or "No deletion log: nothing was deleted."
    6. **Notes:**
       - "Keep the original; work on a copy."
       - "If Get-FileHash shows a different value, the workbook was changed or re-saved after it was made."
       - "ClearVault keeps deletion records only until the next scan. Keep this folder if you need them."
       - Trial: "TRIAL VERSION: first 50 duplicate groups only."
    7. **Closing:** "This report supports the firm's review and record-keeping. ClearVault CA read files to find duplicates and deleted only the copies the user selected, always keeping at least one copy. It does not identify personal data and is not a certificate of compliance."
  - No paths, except the scanned locations.
- **`crates/reporting/src/pdf/mod.rs`:** remove `estimate_pages`.
- **`src-tauri/src/commands/report.rs`:** replace `export_report`, `estimate_pdf_pages`, `reveal_last_report` and `LastReport` with **`create_summary_report { source }`** → `{ path, folder, message? }`.
  - **Steps:**
    1. `ensure_scan_folder`.
       - B2: go on, and return the info message.
       - B3: refuse with `reports_folder_unavailable` and the path. The UI offers [Choose folder] → `save_scan_report_to`, then a retry.
    2. `sync_deletion_log`. `Locked` → refuse with "Close Deletion log.csv; it will be updated afterwards." (D6).
    3. `load_report_source` and `deletion_counts`. The CSV row count is `rows`.
    4. Render. Pick the name with `unique_file(dir, "Summary report", "pdf")` (D5), and write atomically.
    5. `shell::reveal(pdf)` opens the folder with the PDF selected.
  - **Refuses with `busy`** while a scan or a delete runs, or while the scan-end thread holds `ReportLock` ("Scan result.xlsx is still being saved. Try again in a moment.").
  - **Errors:** keep the friendly errors (`ERR_LOCKED`, `ERR_FONTS`, read-only). Remove `MSG_IN_RESULTS`: the user no longer picks the target.
- **`lib.rs`, `build.rs`, capabilities and permissions:** remove the old commands; add the new one.
- **`events.rs`:** the report event logs `format=pdf, groups, ms, outcome`. No paths.

**Tests.**
- **PDF text (`lopdf`):**
  - shows the found totals at scan **after** a `remove_files`, not the live ones;
  - shows the counts, the stored SHA-256, `Get-FileHash`, "Scan result.xlsx", "Deletion log.csv", the row count, "Keep the original", "until the next scan" and "supports";
  - "certif" appears only in "not a certificate";
  - no file path from the groups appears;
  - 3 pages or fewer for 200k groups.
- **Variants:**
  - no deletions → the "No files have been deleted" line, and no CSV line;
  - `found_estimated` → the D8 line;
  - trial → banner, watermark and the 50-group note.
- **Second call** → `Summary report (2).pdf`; the first file is unchanged.
- **CSV locked** → refused, and no PDF written.
- **B2** → the PDF is written in the re-created folder, with the message.
- **B3** → refused with the path; nothing written.
- The existing font and bidi tests still pass.

**Verification.**
- `cargo clippy -p reporting -p clearvault-ca --all-targets -- -D warnings`
- `cargo test --release -p reporting -p clearvault-ca report`
- `cargo build --release`. Manual: Create Report opens the folder with the PDF selected; open the PDF.

**Do not.**
- Do not put path lists or deleted-file rows in the PDF.
- Do not use "certifies", "guarantees", "freed", "reclaimed" or "recoverable".
- Do not re-hash the xlsx when making the PDF: print the stored hash.
- Do not show a Save dialog.

---

### Chunk 6 — UI: Settings, Create Report, delete result screen, dialogs

**Goal.** Only the UI changes in section 1, in the existing Stitch style and with the CSP-safe `data-on-click` pattern.

**Files and behaviour.**
- **Settings.** The same block is in four pages: `settings.html`, `settings_diagnostics.html`, `settings_report_preferences.html` and `settings_scan_performance.html`. Plus `wire/settings.js`.
  - **Deleting Files:**
    - "Deletion records" text → "Reports and deletion logs are saved in the reports folder, one folder per scan."
    - "Open Deletion Records Folder" → **"Open Reports Folder"** (`open_reports_folder { scan: false }`).
  - **Report Preferences:**
    - Replace "ClearVault will always ask where you want to save a report…" with a **Reports folder** row: the current path and a **[Change…]** button.
    - [Change…] uses the existing folder picker (`pick_folders`, first entry). It appends `\ClearVault Reports` (D4), shows the full path, then calls `check_report_folder`:
      - not writable → inline red text, and the folder is not kept;
      - inside OneDrive → inline note "This folder is inside OneDrive. Reports will be uploaded to the cloud." with [Keep] / [Choose another]. Keep sets `report_folder_cloud_ok`.
    - The choice is saved with **Save Changes**, like every other setting. Restore Defaults sets the default folder again.
    - Excel row → "Scan result.xlsx is saved automatically when a scan finishes."
    - PDF row → "Summary report.pdf is made when you click Create Report."
    - "Information included in every report" → one short, accurate sentence.
- **Results pages** (`scan_results.html`, `scan_history.html`, `wire/results.js`):
  - **Create Report** calls `create_summary_report` directly.
    - Remove the PDF/Excel menu, `estimate_pdf_pages`, the long-PDF dialog, `reveal_last_report` and the `expand_less` icon.
    - The button keeps its place, label and icon.
    - Success → toast "Summary report saved in <folder name>.", plus the B2 message if one is returned.
    - Errors → the existing failure modal with the backend text.
    - `reports_folder_unavailable` → the same text with [Cancel] [Choose folder]. Choose folder → `save_scan_report_to`, then one retry.
  - **On load**, once per scan (a `sessionStorage` key with the scan time):
    - `scan_status.report_problem` → one modal with the text and [OK] [Choose folder…]. Choose folder → picker → save the setting → `retry_scan_report`.
    - `report_folder_cloud_ok` is false and the folder is in OneDrive → the same one-time note as in Settings.
  - **On window focus**, while the last delete said the CSV is pending: call `sync_deletion_log`. Synced → toast "Deletion log.csv updated." Nothing else on screen.
- **Delete result screen** (`wire/results_delete.js`):
  - "Open Deletion Record" → **"Open folder"** (`open_reports_folder { scan: true }`). It uses the same slot; it is not a second button.
  - `log_message` → one notice line with the backend text (locked, B3 or B2 info).
  - `record_failed` → "The deletion log could not be saved in ClearVault's database, so ClearVault CA stopped after that file."
  - "The full list is in the deletion record." → "The full list is in Deletion log.csv in the scan folder."
  - Halted notices: "listed in the deletion record" → "listed in Deletion log.csv".
- **Start scan** (`wire/start_scan.js`, and every place that invokes `start_scan`, including the new-scan dialog):
  - `deletion_log_unsaved` → the B3 modal with the backend text and **[Choose folder]** / **[Start scan without saving]**. Cancel and Escape close it without scanning.
  - Choose folder → picker → `save_scan_report_to` → `start_scan` again with the same selection.
  - Start scan without saving → `start_scan { …, discardLog: true }`.
- **State pages:**
  - `state_excel_report_failed.html` can no longer be reached. Remove its route and links, if any.
  - `state_report_generated_successfully.html`: "Open Folder" opens the scan folder, if the page is still used.
- **`trial_exhausted.html`, `trial_welcome.html`:** "export PDF or Excel reports" → "create a summary report".
- **`node scripts/check-ui-actions.mjs`:** update it for the removed and added handlers.

**Tests** (manual click-path, Haiku):
- **Settings:**
  - the default folder is shown;
  - Change to a read-only folder → refused;
  - Change to a OneDrive folder → the note, then Keep;
  - Save, restart → still set;
  - Restore Defaults → back to the default;
  - Open Reports Folder opens it.
- **Scan** → the folder and the xlsx exist; no modal.
- **Scan with the reports folder read-only** → one modal. Choose folder → the xlsx is written to a new `Scan YYYY-MM-DD HHMM` folder inside the chosen folder.
- **Delete 3 files** → Open folder shows `Deletion log.csv` with 3 rows.
- **Open the CSV in Excel, then delete 2 more:**
  1. the result says "Close Deletion log.csv…";
  2. close Excel and focus the app → toast;
  3. the CSV has 5 rows.
- **Delete the scan folder in Explorer, then delete 1 more file:** "The report folder was missing, so it was created again: …". The folder has the xlsx and a 6-row CSV.
- **Reports folder on a USB stick:**
  1. unplug the stick and delete 1 file → "couldn't be updated; it will be saved later", and the delete itself works;
  2. start a new scan → the B3 modal;
  3. Choose folder → the CSV (7 rows) and the xlsx are in a new `Scan YYYY-MM-DD HHMM` folder inside the chosen folder, and the scan runs;
  4. repeat with Start scan without saving → the scan runs.
- **Create Report twice** → `Summary report.pdf` and `Summary report (2).pdf`; the folder opens.
- **Every new modal:** Escape = Cancel, and focus starts on the safe button.
- **Previous Scan Results page:** Create Report and Open folder work.

**Verification.**
- `node scripts/check-ui-actions.mjs`
- `git grep -n -i "excel report\|deletion record\|reveal_last_report\|estimate_pdf_pages\|export_report" ui/app` → only intended hits.
- `cargo build --release`, start the app and run the click-path.

**Do not.**
- Do not add pages, menus, tabs or a history list.
- Do not change the Results table, filters or tick-boxes.
- Do not put paths into `innerHTML`; use `textContent`, as today.

---

### Chunk 7 — Docs, version 0.9.4, end-to-end checks, push

**Goal.** The documents describe beta 5. The version is 0.9.4. The feature is proven on both machines.

**Edits.**
- **`docs/prd/ClearVault_CA_PRD_Addendum_UI_and_Decisions.md`:**
  - New section **12 "Reports and deletion log per scan"**: section 1.1 of this plan, plus D2, D4–D8 and D11.
  - Section 11.5 "Record" → "Superseded by section 12".
- **`docs/prd/ClearVault_CA_Product_Requirements_Document.md`:**
  - a pointer line at the report requirements;
  - update the note on line 702: the per-scan CSV is in the reports folder.
- **`AGENTS.md`:**
  - Delete selected duplicates: "A per-run CSV record is kept" → "each scan's folder holds Deletion log.csv".
  - Reporting → "`Scan result.xlsx` is written automatically when a scan finishes, and Create Report makes `Summary report.pdf`, both in `Documents\ClearVault Reports\Scan …` (folder changeable in Settings)."
  - Rule 5: add the `feat/p9-reports` exception.
- **`docs/INSTALL.md`:**
  - Replace the `deletion-records` line with the reports folder.
  - Add: "Keep the scan folder if you need the records: ClearVault keeps deletion records only until the next scan."
  - Add: "Folders from older versions in `%LOCALAPPDATA%\com.innovizta.clearvault-ca\deletion-records` are left as they were."
  - Add the OneDrive note.
- **`docs/plan/PRODUCTION_PLAN.md`:** a Phase 9 status line.
- **Version 0.9.3 → 0.9.4:**
  - in `Cargo.toml` (`[workspace.package]`), `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and `Cargo.lock`;
  - run `cargo update -w --offline`;
  - `git diff Cargo.lock` must show only the version lines of the workspace crates.
- **`node scripts/gen-notices.mjs`:** `sha2` is already in the tree, so the notices should not change.

**Steps.**
1. **Haiku runs the automated checks:**
   - `cargo fmt --all --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --release --workspace`
   - `cargo test --release -p platform -p clearvault-ca -- --ignored` (this includes timing test A; record the number)
   - `cargo deny check licenses`
   - `node scripts/check-ui-actions.mjs`
   - `git grep -n -i "reclaim\|freed\|certif\|recoverable" ui/app crates/reporting/src` → only "not a certificate"
   - `git grep -n "deletion-records\|open_deletion_records\|reveal_last_report\|estimate_pdf_pages" -- src-tauri ui crates` → nothing
2. **Build the MSI.** Then Haiku works through the **end-to-end checklist** below on **this PC** and on the **Server 2016 box**, in a Remote Desktop session as a normal user. Use test copies only.

| # | Case | Expect |
|---|---|---|
| 1 | Fresh install, scan a test folder | `Documents\ClearVault Reports\Scan <date> <time>\Scan result.xlsx` exists. Excel shows the read-only prompt. AutoFilter works. Editing is refused. About has the totals. The read-only attribute is set. |
| 2 | Two scans in the same minute | The second folder ends with ` (2)`. |
| 3 | Trial scan with more than 50 groups | About states the 50-group limit. The sheet has 50 groups. |
| 4 | File named `=1+1.txt` in a group | Shown as text in the xlsx and in the CSV (`'=1+1.txt`). |
| 5 | Delete 3 (recycle), then 2 (permanent, confirmed) | `Deletion log.csv` has 5 rows with the right method, result, user, PC and run ids. Open folder works. |
| 6 | Delete with the CSV open in Excel | The run completes. "Close Deletion log.csv…" is shown. After closing Excel, every row is there. |
| 7 | Delete the CSV in Explorer, then Create Report | The CSV is rebuilt. The PDF row count matches it. |
| 8 | Create Report | `Summary report.pdf`, 2–3 pages. The found totals equal the About sheet (not the reduced totals). The counts are shown. `Get-FileHash -Algorithm SHA256 ".\Scan result.xlsx"` equals the printed hash. |
| 9 | Create Report again | `Summary report (2).pdf` |
| 10 | Delete the whole scan folder, then delete 1 file (B2) | The same path is re-created with the full CSV. The xlsx lists every scan-time file. One info message. |
| 11 | Reports folder in OneDrive, folder set to online-only (B1) | Writes normally. No message. |
| 12 | Reports folder on a USB stick, unplugged (B3) | The delete works, with "will be saved later". The next scan asks. Choose folder saves the CSV and the xlsx into a new `Scan YYYY-MM-DD HHMM` folder inside the chosen folder. Start scan without saving also works. |
| 13 | Reports folder read-only | The scan completes. One message. |
| 14 | Reports folder inside OneDrive | One warning. Keep works. |
| 15 | Upgrade over 0.9.3 with deletions in the stored scan | The V6 migration runs. Create Report makes a folder named from the old scan time. The PDF and the About sheet carry the D8 line. The old `deletion-records` files are untouched. |
| 16 | App closed during a 1,000-file delete | After restart, the CSV is rebuilt with every finished file and no duplicate rows. |
| 17 | Copy a scan folder into a scanned folder and rescan | The reports folder is not in the results (D4). |
| 18 | Speed: 1,000 files on the Server | ms per file within 10 % of 0.9.3, or the 10-file batching from chunk 4 is in place. |
| 19 | Malayalam and Arabic names | Correct in the xlsx, in the CSV (opened in Excel) and in the PDF. |

3. **Opus final review** of the whole diff against section 1 and the DELETE_PLAN safety rules.
4. Push `feat/p9-reports`. Merging is the user's call.

**Do not.**
- Do not test on client data.
- Do not merge without the user.
