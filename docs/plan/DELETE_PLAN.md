# ClearVault CA — Delete Selected Duplicates (GitHub issue #4)

2026-12-07. Plan only; nothing here is built yet.

**Inputs**
- issue #4
- `docs/plan/RESEARCH_DELETE.md` (first research round)
- `reports/Duplicate finder deletion practices.md`
- the research notes in `research_notes/Windows recycle and delete methods/`, which are newer than `RESEARCH_DELETE.md` and override it where they differ:
  - `microsoft_docs.md` [DOC]
  - `trusted_implementations.md` [IMPL]
  - `experiments.md`, Windows 11 [EXP-W11]
  - `server2016_experiments.md`, Server 2016 over SSH [EXP-S16]
  - `size_rule_results.md`, chunk 0 test 0.1 on a test VHD on Server 2016 [EXP-0.1]
  - `chunk0_results.md`, chunk 0 tests 0.2–0.5 [EXP-C0]. Its "0.1 NOT RUN" headline and its "(cap − usage) ÷ 2" proposal are superseded by `size_rule_results.md` and by section 3.2 here.
- the user's final decisions (section 1)
- the code on `feat/p6-hardening`

**Evidence tags used below**
- [EXP-W11] / [EXP-S16]: observed in a test, n=1. No run was repeated.
- [DOC]: Microsoft documentation, quoted in `microsoft_docs.md`.
- [IMPL]: read from source code of Electron, Qt, trash-rs and others.
- **UNVERIFIED**: not shown by any source yet. Each one names the chunk that tests it.

**Process**
- For each chunk, **Opus** writes a detailed build brief before any code, then reviews the result.
- **Sonnet** builds.
- **Haiku** runs the tests and manual checklists.
- Chunks 3, 5 and 7 touch safety rules. Each gets an extra **Opus safety review** before the next chunk starts.

**Branch**
- **`feat/p8-delete`**, off **`feat/p6-hardening`**. That branch already contains everything on `feat/beta3-tester-fixes`: 0 commits of beta3 are missing from it, and it is 101 commits ahead of `main`.
- This differs from AGENTS.md rule 5 ("off `main`"). It is the user's decision.
- One commit per chunk. Push when chunk 10 passes. Merging to `main` is the user's call.

**General rule:** keep it simple and do not over-engineer.

---

## 1. Decisions (final, from the user)

### 1.1 Results page

| Topic | Decision |
|---|---|
| Where | Current Scan Results and Previous Scan Results. It is the same page code (`ui/app/wire/results.js`) over the same stored snapshot. Scanning stays read-only, and files are never opened or run. Nothing that works today is reduced. |
| Tick-box | One at the **right end of each full path**. Nothing is ticked by default. **No** select-all and **no** auto-select helper. |
| Ticks persist | Across pages, search, filters and sorts. They are cleared on page reload and after a delete run. |
| Keep one | The last unticked copy of a group cannot be ticked. It is greyed, with the tooltip **"At least one copy must stay"**. The backend also refuses. |
| Never deletable | **Cloud folder** files: greyed, "Cloud folder". **Protected** files: greyed, "Protected location". This holds even when the user scanned those folders with a skip switch off. |
| Delete button | **"Delete N selected (size)"**. Greyed until at least one file is ticked. |
| Limit | At most **100,000 files per run**. Above that, the button is greyed with "At most 100,000 files per delete. Untick some files." The backend also refuses. |
| Old results | Results that cannot be re-checked (no stored modified time) can be ticked but are skipped at run time, with a reason. |

### 1.2 Settings and trial

| Topic | Decision |
|---|---|
| Switch | **"Allow deleting files"**, **ON by default**. When it is off there are no tick-boxes, and the Delete button is greyed with a hint linking to Settings > Deleting Files. The backend enforces the switch too. |
| Trial | Trial users can delete within their 50 stored groups. No extra rule. |

### 1.3 Pop-ups (Cancel has default focus in every pop-up; Escape = Cancel)

| Pop-up | When | Content | Buttons |
|---|---|---|---|
| **1** | After clicking Delete | "Delete N selected files (size)?" | **[Cancel] [Delete permanently] [Move to Recycle Bin]** |
| **2a** | Recycle chosen; every file can go to the bin | "Move N files to the Recycle Bin?" | **[Cancel] [Confirm]** |
| **2b** | Recycle chosen; some files cannot go to the bin | "M files can go to the Recycle Bin. N files cannot, and would be deleted permanently:" followed by counts by reason. Reasons: USB or removable drive, Network drive, Recycle Bin turned off, Too big for the Recycle Bin, Recycle Bin could not be checked (see 3.4). Then the tick-box **"I understand these N files cannot be recovered"**. | **[Cancel] [Skip these N] [Confirm]**. Confirm is enabled only after the tick. Skip these N needs no tick and recycles only the M files. If M = 0, there is no Skip button (it would do nothing). |
| **2c** | Permanent chosen | Warning "These N files will be deleted permanently. They will not go to the Recycle Bin and cannot be restored.", then the same tick-box | **[Cancel] [Confirm]**. Confirm is enabled only after the tick. |

Each pop-up 2 also shows "K files will be left alone" with reasons, when the backend has already blocked files (cannot be checked, path too long).

### 1.4 Safety rules

1. **Every permanent deletion must have been shown and confirmed.** The backend deletes a file permanently only if its id is in the set the user confirmed in pop-up 2b or 2c.
2. **The bin refuses a file during the run** (not predicted in pop-up 2). The file is never deleted permanently. It is skipped. The result screen offers **"Delete these permanently…"**, which opens pop-up 2c for just those files after a fresh check.
3. **Problem files** are skipped with a plain reason: in use, access denied, read-only (permanent mode only), changed, missing, path too long, drive not available. The result screen lists them. A **"Try again"** button covers in use, access denied and drive not available. It goes through pop-up 2 again for the same method, with a fresh check.
4. **Never** force-close a program, schedule delete-on-reboot, retry silently, clear the read-only attribute, or elevate.
5. **No path is ever deleted without confirmation.** "Try again" and "Delete these permanently…" both go back through pop-up 2.

### 1.5 Record

- One CSV per run in Local AppData.
- A section **"Files deleted after the scan"** in the PDF and Excel reports. Wording is "supports", never "certifies".
- No paths in the diagnostic logs.

---

## 2. How it works (overview)

```
Results page (wire/results.js)
  page load -> get_delete_status_for {fileIds on page}   -> per file: ok | cloud | protected
  ticks -> Map<fileId, {groupId, size}>  (kept across pages/search/filters)
  [Delete N selected (size)] -> pop-up 1
     Recycle / Permanent -> preview_delete {fileIds, mode}   (no file touched; bin pre-check per file)
       <- {recyclable:{ids,count,bytes}, no_bin:{ids,count,bytes,by_reason}, blocked:[{id,reason}]}
     -> pop-up 2a / 2b / 2c
     -> start_delete {fileIds, mode, confirmedPermanentIds}
          worker std::thread, COM STA, files in group order then path order:
            re-check target (size, mtime, identity), kept copy (unchanged, different identity)
            recycle: bin pre-check again -> IFileOperation (1 file) with guard -> PostDeleteItem check
            permanent: only if id in confirmedPermanentIds -> DeleteFileW
            CSV row + flush; every 100 files: store.remove_files
  progress pop-up polls delete_status; [Stop] -> cancel_delete (stops after current file)
  result screen: moved / deleted permanently / skipped (+reason) / stopped
     [Try again] (in use etc.)   [Delete these permanently…] (bin refused during run)
  Results refresh: summary, filters, current page
```

New code locations:
- `crates/platform/src/delete.rs`. The **only** place allowed to call `IFileOperation` or `DeleteFileW`. Also holds the bin pre-check, file identity, and the user and PC name.
- `crates/core-engine/src/delete.rs`. Pure planning and per-file decisions behind a filesystem trait, so the rules can be tested with a fake filesystem.
- `crates/storage`. V5 migration, `remove_files`, the deletion table.
- `src-tauri/src/commands/delete.rs`. Commands.
- `src-tauri/src/deletion_record.rs`. The CSV.
- `ui/app/wire/results.js`, `scan_results.html`, `scan_history.html`. UI.
- `crates/reporting`. Report section.

---

## 3. Mechanism (what the research settled)

### 3.1 Recycle: `IFileOperation`, one file per operation

| Item | Rule | Evidence |
|---|---|---|
| Thread | A dedicated `std::thread` calls `CoInitializeEx(COINIT_APARTMENTTHREADED)` explicitly. The COM default is multithreaded. `RPC_E_CHANGED_MODE` or any other failure means "Recycle Bin not available": the run does not start. | [DOC] "IFileOperation can only be applied in a single-threaded apartment". [EXP-S16]: an explicit STA thread worked over SSH, with no UI and no hang. |
| Flags | `SetOperationFlags(0x00080614)` = `FOFX_RECYCLEONDELETE` (0x00080000) + `FOF_NO_UI` (0x0614 = `FOF_SILENT` \| `FOF_NOCONFIRMATION` \| `FOF_NOERRORUI` \| `FOF_NOCONFIRMMKDIR`). This is the exact value tested on both machines. The same idea as Electron (`FOF_NO_UI \| FOFX_RECYCLEONDELETE`, plus UI and undo flags) and Qt (`FOF_ALLOWUNDO \| FOFX_RECYCLEONDELETE \| …`). `FOF_NO_UI` is a `shellapi.h` composite, not a name documented on the IFileOperation page, so the code writes it out as its four parts. | [EXP-W11] T1, [EXP-S16] E1, [IMPL], [DOC] |
| Not used | `FOFX_EARLYFAILURE` (0x00100000, [DOC]). With one file per operation it adds nothing, and it changes the `PerformOperations` result for a locked file (0x80270027 with aborted False, versus 0 with aborted True), which would complicate the mapping [EXP-W11 test 7b]. Also not used: `FOFX_SHOWELEVATIONPROMPT` (no elevation) and `FOF_WANTNUKEWARNING` (a dialog). | [EXP-W11], [DOC] |
| One file per operation | `PreDeleteItem` returning an error cancels "the delete operation and all subsequent operations pending". So in a batch, one refusal would also drop every later file. One file per `IFileOperation` keeps every outcome separate. | [DOC]; Electron and Qt also do one item per call [IMPL] |
| Speed | 200 files one per operation: 3,967 ms (about 20 ms per file); as one batch: 1,488 ms. 100,000 files therefore take about 33 minutes, with progress and Stop. Acceptable. **UNVERIFIED** on Server 2016 and on HDD (chunk 10 times 1,000 files there). | [EXP-W11] test 6 (n=1, per-file ran first) |
| Success test | `hrDelete` is **0x00270008** for every successful delete, recycle or permanent. Use `SUCCEEDED(hr)` (hr >= 0), never `hr == 0`. | [EXP-W11], [EXP-S16] |
| Long paths | `SHCreateItemFromParsingName` on a `\\?\` path returned E_INVALIDARG; nothing was deleted. Rule: paths longer than 259 UTF-16 units (MAX_PATH including the terminator) are skipped `path_too_long` in both modes. | RESEARCH_DELETE §4 [EXP] |
| Bin refresh, bin listing | Do not verify a recycle by listing the bin: listing lags. Use the sink result. The desktop bin icon may not refresh (cosmetic, ignored). | RESEARCH_DELETE §6 [EXP], [DOC] Q&A |

### 3.2 Three safety layers for recycling

**Layer 1 — pre-check.** Runs in `preview_delete` (before pop-up 2) **and again per file right before the operation**. A file is recyclable only if every check passes. Otherwise it is "no bin", with a reason.

1. **Drive type.** `GetDriveTypeW(volume root) == DRIVE_FIXED`.
   - `DRIVE_REMOVABLE` → reason `usb_or_removable`.
   - `DRIVE_REMOTE`, or any UNC path → reason `network`.
   - Anything else → reason `bin_unknown`.
   - Network shares are always "no bin", even where folder redirection gives them a bin (send2trash #2). This is conservative: the user is asked, never surprised.
2. **Volume GUID.** Map the root to its volume GUID: `GetVolumePathNameW`, then `GetVolumeNameForVolumeMountPointW`. If that fails (for example on a `subst` drive, **UNVERIFIED**) → reason `bin_unknown`.
3. **Bin enabled.** Read `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{GUID}`. The code must tell "key absent" apart from "value absent".
   - The policy `NoRecycleFiles` must not be 1 in either `HKCU` or `HKLM` `\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer`. If it is 1 → `bin_off`. The policy location is **UNVERIFIED**: sources disagree [DOC §3]. Reading both is cheap, and layer 2 is the real catch for bin-off.
   - **Key present:** `NukeOnDelete = 1` → `bin_off`. `NukeOnDelete = 0` → go to step 4a. A missing or unreadable `NukeOnDelete` → `bin_unknown`.
   - **Key absent** (the drive is `DRIVE_FIXED`, step 1) → go to step 4b. [EXP-0.1]: on a volume with no key, the first recycle succeeded, and Windows created the key itself (MaxCapacity 19 on a 200 MB volume, about 10 %, NukeOnDelete 0). So a missing key means "bin on, default cap", not "bin off". [EXP-C0]: on this PC only C: has a key; the two other fixed volumes have none.
   - Any other registry error → `bin_unknown`.
4. **Size.** The cap is per user and per volume (`HKCU`). It is read fresh per file, because the user can change it at any time.
   - **4a. Key present.** `MaxCapacity` is in **MiB** [EXP-0.1]. The file must pass **size ≤ MaxCapacity × 1,048,576 ÷ 2** (half the cap; use u64 arithmetic).
     - Over that → `too_big`.
     - `MaxCapacity = 0` → `bin_off`. [EXP-0.1]: a cap of 0 made Windows drop the recycle flag (dwFlags 0x202), and the guard aborted with the file kept.
     - A missing or unreadable `MaxCapacity` → `bin_unknown`.
   - **4b. Key absent.** The file must pass **size ≤ volume total size ÷ 100** (1 %). The total is `lpTotalNumberOfBytes` from `GetDiskFreeSpaceExW(volume root)`.
     - Over that → `bin_unknown`. The real cap is not known, so "too big" would claim too much.
     - `GetDiskFreeSpaceExW` fails or returns 0 → `bin_unknown`.
     - Windows creates the key on the first recycle. Later files in the same run are re-checked against that real key (rule 4a). A file shown as recyclable in pop-up 2 that fails the re-check is skipped `recycle_bin_not_available` and is never switched to permanent (chunk 5 rule 8). This is expected, not a bug.

**Why half the cap (evidence-based).**
- [EXP-S16] E3: with a small cap, an oversize file passed the flag guard and was **deleted permanently, silently** (`psiNewlyCreated` NULL). Layer 2 cannot catch this. Layer 3 only reports it after the file is gone. So layer 1 is the only prevention for "too big".
- [EXP-0.1], cap 10 MiB, empty bin: 10,485,760 bytes (exactly the cap) was recycled. 10,485,761 bytes (+1 byte) was **deleted permanently, silently**, with guard flag 0x80 still set. 10,000,001 bytes was recycled, so the unit is MiB, not MB. **The true threshold is the cap itself.**
- Half the cap keeps a 50 % margin. It covers rounding, other Windows versions, and the fact that every probe was n=1 on one 200 MB volume. It costs nothing with real caps:
  - 13,439 MiB on this PC's C:, so files up to about 6.6 GiB recycle;
  - 97,406 MiB on the server's C:, so files up to about 47.5 GiB recycle.
- **"(cap − bin usage)" is rejected.** [EXP-0.1] shows Windows does not subtract usage: with 8 MiB already in a 10 MiB bin, a 9.5 MiB file was recycled. With a nearly full bin, a usage rule would push most files into the permanent group, although Windows would have recycled them. That is less safe for users. It would also need a `SHQueryRecycleBinW` call per file.
- **Windows purges the oldest bin items to make room** [EXP-0.1]: recycling a file into a bin that is partly full deletes that drive's oldest bin items, oldest first. Explorer's Delete does exactly the same, so this is normal Windows behaviour, not ours. It is **not** added to pop-ups 2a/2b: it applies to every recycle the user already does in Explorer, and a line on every confirm is noise next to the permanent-delete warnings that matter. It goes into `docs/INSTALL.md` (chunk 10).

**Why 1 % of the volume when the key is missing.**
- Without the rule, every file on a data drive where nobody has deleted anything yet would land in the permanent group. That is safe, but it pushes users toward permanent deletes.
- Windows' default cap seen was about 10 % of the volume. 1 % is a tenfold margin. On a 1 TB drive it still lets files up to 10 GB recycle.
- If the bin is in fact off for that drive (for example by policy), layer 2 aborts and the file is kept (`recycle_bin_refused`).
- If the real default cap is below 1 %, layer 3 sees `psiNewlyCreated` NULL, records the file truthfully, and stops the run. At most one file is affected. The default cap on large volumes is **UNVERIFIED** (chunk 10).

**Layer 2 — `PreDeleteItem` guard.**
- Return **`E_ABORT`** unless `dwFlags & 0x80` (`TSF_DELETE_RECYCLE_IF_POSSIBLE`, "Recycle on file delete, if possible" [DOC]).
- This catches the bin being disabled: [EXP-S16] E4 with `NukeOnDelete=1` gave `dwFlags` 0x202, the guard aborted, `PerformOperations` returned 0x80004004, and the file was kept. It also catches any call made without the recycle flag ([EXP-W11] T2: 0x202).
- It does **not** catch "too big": E3 still showed 0x282.
- The bit shows intent, not outcome [EXP-W11]. Same as Electron (`E_ABORT`) and Qt (`E_FAIL`) [IMPL].
- Outcome: the file is skipped with `recycle_bin_refused` and offered on the result screen.

**Layer 3 — after the operation, always checked.**
- Record `hrDelete` and whether `psiNewlyCreated` is NULL in `PostDeleteItem`.
- After `PerformOperations`, always call `GetAnyOperationsAborted` ([DOC]: success can be returned even when stopped).

| Seen | Outcome | Run |
|---|---|---|
| `SUCCEEDED(hrDelete)` and `psiNewlyCreated` non-NULL | `moved_to_recycle_bin` | continue |
| `SUCCEEDED(hrDelete)` and `psiNewlyCreated` **NULL** | `deleted_permanently_by_windows`, recorded truthfully in the CSV, the store and the result screen | **STOP the run**: the rest are `not_attempted` |
| `PostDeleteItem` never fired, and the file is **gone** afterwards | `deleted_unconfirmed` (outcome unknown), recorded as "Gone, not confirmed in the Recycle Bin" | **STOP the run** |
| guard aborted (0x80004004) | skipped `recycle_bin_refused` | continue |
| `hrDelete` 0x80270027 | skipped `in_use` ([EXP-W11] T3a, [EXP-S16] E5a: file kept, aborted True) | continue |
| other failure, file still there | skipped, mapped by code (3.5) | continue |

**Layer 3 cannot be confirmed in advance.** It is the one way a file can be deleted permanently without the user's confirmation, and it is why layer 1 has a wide margin and why the run stops at once.

### 3.3 Permanent: `DeleteFileW`

- Used only for ids in `confirmedPermanentIds`, with the normal path form (no `\\?\`; long paths are skipped earlier).
- **Read-only:** [EXP-W11] T4 and [EXP-S16] E6b: returns FALSE, error 5, file intact.
  - **User decision:** skip with reason `read_only`. The attribute is checked before the call, so the reason is exact. **Do not clear the attribute.** The Server note suggested clearing it; the user overrides that.
  - This applies to **permanent mode only**. Recycling read-only files works on both machines ([EXP-W11] T4, [EXP-S16] E6a).
- **Locked** (another handle without `FILE_SHARE_DELETE`): returns FALSE, error 32, file intact ([EXP-W11], [EXP-S16] E5b). Reason `in_use`.
- **Held open with `FILE_SHARE_DELETE` elsewhere:** returns TRUE, and the name disappears at once ([EXP-W11] T3b). Count it as `deleted_permanently`. A holder in **another process** gives the same result: TRUE, name gone at once ([EXP-C0] 0.5, PC). The controls without `FILE_SHARE_DELETE` gave error 32, with the file kept.
- Missing (error 2 or 3) → `missing` ([DOC]).
- Drive gone (error 21, 53, 67 and similar) → `drive_unavailable` (codes **UNVERIFIED**; chunk 10).
- **UNVERIFIED** on a network share; chunk 10 tests it.

### 3.4 Identity and re-check

**Identity**
- Taken from `GetFileInformationByHandleEx(FileIdInfo)`: the 128-bit `FileId` plus the 64-bit volume serial ([DOC]: "The file identifier and the volume serial number uniquely identify a file").
- Open with `FILE_READ_ATTRIBUTES` only, share mode `READ | WRITE | DELETE`, and `FILE_FLAG_OPEN_REPARSE_POINT`.
- Close the handle **before** any delete call. Never read content.
- Attributes-only access is enough on NTFS: it gave the same `FileIdInfo` as a `GENERIC_READ` open ([EXP-C0] 0.5, PC). A chunk 3 `--ignored` test keeps checking it.
- **UNVERIFIED** on Server 2016, exFAT and FAT32. [DOC]: FAT file ids "can change over time". If identity cannot be read → skip `cannot_verify`.

**Hard links**
- They share the identity, and `nNumberOfLinks` = 2 ([EXP-W11] test 5).
- They are **not separate copies** for the keep-one rule.
- Simplest safe rule: **a target that shares its identity with any other path in its group is skipped** with `same_file_as_other_copy`. Deleting one name of a hard link frees nothing and confuses the record.

**Re-check per file, right before acting.** All must pass, or the file is skipped.
1. **Target unchanged.** It exists, and its size and modified time equal the snapshot. Use **the same calculation as `core_engine::completion::unchanged`** (`symlink_metadata`, whole seconds since the epoch, truncated). Factor it into a shared helper rather than converting a FILETIME by hand.
2. **Not a link.** A file whose reparse tag is a symbolic link or mount point → skip `cannot_verify`. Other reparse tags are allowed. Cloud files are already blocked by protections. **UNVERIFIED:** whether Windows Server Data Deduplication or WOF-compressed files carry other tags and behave normally. Chunk 10 has a row for this.
3. **Kept copy.** At least one copy in the same group that is **not in this request at all** (order-independent) exists, is unchanged by the same rule, and has an identity different from the target's. The first such copy in path order becomes `kept_path` in the record. None → skip `no_verified_copy_left`.

**Known limit (accepted for V1).**
- The scan does not record file identity: czkawka does not provide it. So a file replaced by a different file with the same size and modified time is not detected.
- Recycle and `DeleteFileW` take a path, so there is a short gap between the re-check and the delete.
- Both are best effort, as recorded in RESEARCH_DELETE §5.

### 3.5 Reason codes (one list for planner, CSV and UI)

| Code | Text shown and written | Try again? |
|---|---|---|
| `protected_location` | Protected location, never deleted | – |
| `cloud_folder` | Cloud folder, never deleted | – |
| `keep_one_copy` | At least one copy must stay | – |
| `path_too_long` | Path too long for Windows to delete safely | – |
| `cannot_verify` | Cannot be checked (older scan, link, or no file id) | – |
| `missing` | Moved or deleted since the scan | – |
| `changed_since_scan` | Changed since the scan | – |
| `no_verified_copy_left` | No other copy could be confirmed, so this copy was kept | – |
| `same_file_as_other_copy` | Same file as another copy (hard link) | – |
| `recycle_bin_not_available` | Recycle Bin not available for this file now | offered via "Delete these permanently…" |
| `recycle_bin_refused` | Windows would not move it to the Recycle Bin | offered via "Delete these permanently…" |
| `in_use` | File is in use by another program | yes |
| `access_denied` | No permission to delete this file | yes |
| `drive_unavailable` | Drive not available | yes |
| `read_only` | File is read-only (permanent delete only) | – |
| `not_attempted` | Stopped before this file | yes |
| `failed` | Could not be deleted (Windows error code in the record) | – |

**No-bin reasons** (pop-up 2b only): `usb_or_removable` "USB or removable drive", `network` "Network drive", `bin_off` "Recycle Bin turned off", `too_big` "Too big for the Recycle Bin", `bin_unknown` "Recycle Bin could not be checked".

**Recycle `hrDelete` mapping:** only 0x80270027 → `in_use` is verified. The `HRESULT_FROM_WIN32` codes for 5, 2 and 3 → `access_denied` and `missing` are **UNVERIFIED** (chunk 10). Any other code → `failed`, with the code written in the CSV.

---

## 4. Chunks

### Chunk 0 — Remaining experiments (no product code)

**Goal.** Close only the items still open after `experiments.md` and `server2016_experiments.md`.

**Status (2026-12-07): done for chunk 3.** Test 0.1 has run and fixed the size rule (section 3.2). Chunk 3 is unblocked. The tests left over need hardware or a desktop session and have moved to chunk 10.

| # | Status | Result |
|---|---|---|
| 0.1 | **VERIFIED** (Server 2016, fresh 200 MB test VHD, n=1 per probe; the test-user route failed, the VHD route was used) | `MaxCapacity` is MiB. The threshold is exactly the cap. Bin usage is not subtracted, and Windows purges the oldest items instead. Cap 0 = bin off. A missing key is re-created by Windows on the first recycle. The administrator's C: bin was unchanged throughout. See `size_rule_results.md`. |
| 0.2 | **VERIFIED** on the PC | Only C: has a key. Two unlettered fixed volumes have none. The server has two extra keys (cap 12287) that are not mapped to volumes. |
| 0.3 | **Moved to chunk 10** | Needs an interactive RDP session; not possible over SSH. |
| 0.4 | **Moved to chunk 10** | No USB, exFAT/FAT32, network or `subst` drive on hand. |
| 0.5 | **VERIFIED** on the PC; server part moved to chunk 10 | Attributes-only identity works on NTFS. A cross-process `FILE_SHARE_DELETE` holder → `DeleteFileW` TRUE. |

**Fit.** Test 0.1 could change the size rule, so it had to finish before chunk 3 (done). Everything else fails closed in the design: either the file goes to the "no bin" group, or layer 3 stops the run.

**Files.**
- Results: `research_notes/Windows recycle and delete methods/size_rule_results.md` (0.1) and `chunk0_results.md` (0.2–0.5). Scripts and logs are beside them. The planned `remaining_experiments.md` was not created; chunk 10 writes its results there.
- Copy the scripts to the `experiments` branch under `rnd/delete/` afterwards.

**Tests** (test files only, named `cvtest_*` / `zz_dedup_exp_*`; record and restore every bin setting):

| # | Test | Machine | Blocks |
|---|---|---|---|
| 0.1 | **Size rule.** Run as a **new local test user** (own `$Recycle.Bin\<SID>` and own HKCU caps, so its bin starts empty), or on a small test VHD. Never with the administrator's bin, which holds 21 real items that a purge would hit first. Take the Server note's `$I` manifest of the administrator's bin before and after, and abort if any non-test entry changes. Set that user's `MaxCapacity` = 10 for C:. (a) With an empty test bin, recycle 4.9, 5.1, 9.9, 10.1 and 11 MB files. (b) Put 8 MB of test files in the bin, then recycle a 4 MB file. For each, record the dwFlags, `psiNewlyCreated`, whether the file is in the bin, and whether **older bin items were purged** (use the `$I` manifest method from the Server note). Also confirm `MaxCapacity` is in MB. Decide: keep "≤ cap ÷ 2", or switch to "≤ (cap − bin usage) ÷ 2". | Server 2016 (admin) | **chunk 3** |
| 0.2 | **Missing BitBucket key.** List which fixed volumes have a `BitBucket\Volume\{GUID}` key on both machines, including a newly attached disk if one is available. Decides how often `bin_unknown` appears. | both | no |
| 0.3 | **Remote Desktop desktop session.** Re-run E1, E3a (at 1 MB) and E4 from an interactive RDP session (not SSH) on the Server, signed in as the same test user as 0.1 (never with the administrator's bin), with the same manifest check. Confirm the same results, and that no dialog appears. | Server 2016 | no |
| 0.4 | **USB stick, external USB disk, exFAT/FAT32, network share (mapped and UNC), `subst` drive.** For each, record `GetDriveTypeW`, whether the volume-GUID lookup works, the BitBucket values, and a recycle with the guard (dwFlags, outcome). | this PC, when the hardware is available; otherwise chunk 10 | no |
| 0.5 | **Identity details.** Does `FILE_READ_ATTRIBUTES`-only access work for `FileIdInfo`? Does a file held open with `FILE_SHARE_DELETE` by **another process** behave as in T3b? | this PC (and Server) | no |

**Server Core.** Not available. It is out of scope, because V1 needs WebView2 and the desktop shell. Document it as untested in the release notes.

**Verification.**
- Every row is filled in, or marked "moved to chunk 10".
- Settings are read back after restore (as in the Server note).
- Test bin entries are removed. Use **no** `InvokeVerb('delete')` on bin items (it raised a modal dialog, [EXP-W11]).
- Not one non-test bin item is touched.

**Do not.**
- Do not change Recycle Bin settings on this PC.
- Do not use real user files.
- Do not leave test items in either bin.
- Do not write product code.

---

### Chunk 1 — Documents: the app is no longer read-only

**Goal.** Make the sources of truth describe the delete feature before any code exists.

**Fit.** AGENTS.md says "PRD Addendum > PRD > implementation plan". So the decision goes into the Addendum, and the others point to it.

**Edits.**
- `AGENTS.md`:
  - **Product:** "duplicate-file detection, reporting and user-confirmed deletion of selected duplicate copies".
  - **Core principle:** "Scanning is read-only. Files change only when the user ticks duplicate copies and confirms deletion; at least one copy of each group always stays."
  - **Core Capabilities:** add "Delete selected duplicates" (Recycle Bin or confirmed permanent delete, per-run CSV record).
  - **Out of Scope:** keep "automatic deletion (without user selection), moving, quarantine, hard links".
  - **Engineering rule 1:** "Scanning never modifies files (czkawka `DeleteMethod::None` always). Files are deleted only through `platform::delete`, after the user confirms. Never call czkawka's or the `trash` crate's delete functions."
  - **Engineering rule 5:** note that Phase 8 branches off `feat/p6-hardening` by the user's decision.
- `docs/prd/ClearVault_CA_PRD_Addendum_UI_and_Decisions.md`:
  - new **section 11 "Delete Selected Duplicates (V1)"** summarising section 1 of this plan;
  - section 9 register rows for: delete on Results, switch ON by default, Recycle Bin rule, keep-one, permanent tick-box, CSV record, reports "supports";
  - section 10 adds "user-confirmed deletion of selected duplicates".
- `docs/prd/ClearVault_CA_Product_Requirements_Document.md`:
  - **annotate, do not rewrite.** Add "Superseded by Addendum section 11" at each place that says the app never deletes or bans Delete and checkboxes:
    - overview principle;
    - "does not delete files";
    - 7.9 excluded behaviour;
    - 10.6 diagnostics (the record is not a diagnostic log);
    - 10.8 deletion settings;
    - 11.1 About text;
    - 14 boundaries;
    - 15.3 "No deletion or cleanup action".
  - Keep: no recommendation of which copy to keep, no claim that a copy is the "original", no "reclaim".
- `docs/plan/IMPLEMENTATION_PLAN.md`:
  - rule 1 as in AGENTS;
  - rule 2 adds "and its own deletion records folder";
  - remove the ban on "Delete" and checkboxes in results (keep the ban on "Clean", "reclaim", "original").
- `docs/plan/PRODUCTION_PLAN.md`:
  - add "### Phase 8 — Delete selected duplicates (`feat/p8-delete`)" pointing to this file;
  - add the manual delete tests on both machines to the release checklist.
- `docs/plan/RESEARCH_DELETE.md`: update "Items still to verify". Mark items answered by the research notes, and point to them as the newer source.
- `README.md` (product line).
- `ui/app/about_clearvault.html`, About text: "…identifies duplicate files, generates reports and, only when you choose, deletes selected duplicate copies (at least one copy is always kept). It never opens or runs your files."
- `docs/prd/Dedup_Product_and_Engineering_Plan.md` is historical. Leave it unchanged.

**Verification.**
- `git grep -n -i "never delete\|does not delete\|read-only\|not delete" -- AGENTS.md README.md docs/prd docs/plan ui/app`: every remaining hit is about scanning, historical, or annotated.
- `node scripts/check-ui-actions.mjs`.

**Do not.**
- Do not change code.
- Do not delete PRD text.
- Do not use "reclaim", "recoverable space", "certify" or "guarantee".
- Do not change the PDF closing note here (that is chunk 9).

---

### Chunk 2 — Settings switch "Allow deleting files"

**Goal.** A persisted switch, ON by default, read by the UI and enforced by the backend.

**Files.**
- `crates/domain/src/lib.rs`:
  - `AppSettings.allow_file_deletion: bool` (Default `true`);
  - `RawAppSettings` gets the same field with serde default `true`, so **older settings files load as ON**;
  - add it to the `From` impl.
- `src-tauri/src/commands/settings.rs`: `validate_settings` passes it through. No UAC and no machine flag.
- `src-tauri/src/events.rs`: the `settings_saved` line adds `delete=on|off`.
- `ui/app/settings.html`: new section **"Deleting Files"** (`id="deleting-files"`) after Scan Safety, with:
  - the switch `toggle-allow-delete` and the text "Allow deleting files: lets you delete selected duplicate copies from the results. At least one copy of each file is always kept.";
  - the line "A record of every deletion is saved on this PC.";
  - an **Open Deletion Records Folder** button (`data-on-click="openDeletionRecords()"`, wired in chunk 6).
- Sidebar of every `settings*.html` page: a "Deleting Files" item pointing to `settings.html#deleting-files`.
- `ui/app/wire/settings.js`:
  - read the switch in `apply()` and write it in `collect()`;
  - it is saved with Save Changes, like Diagnostic Logging;
  - Restore Defaults sets it ON (add it to the restore function in `ui/app/js/settings.js`).
- Rebuild CSS: `cd ui && npm run build:css`.

**Tests.**
- Default is true.
- JSON without the field → true.
- `false` round-trips.
- `state.rs`: save, then load, keeps the value.

**Verification.**
- `cargo fmt --all --check`
- `cargo clippy -p domain -p clearvault-ca --all-targets -- -D warnings`
- `cargo test --release -p domain`
- `cargo test --release -p clearvault-ca settings`
- `node scripts/check-ui-actions.mjs`
- Manual (Haiku, release build): off → Save → restart → still off. Restore Defaults → on.

**Edge cases.** A corrupt settings file falls back to defaults, so the switch comes up ON, which matches the decision.

**Do not.**
- Do not ask for admin.
- Do not hide the switch in trial or exhausted-trial states.

---

### Chunk 3 — Windows delete wrapper (`platform::delete`)

**Goal.** The only code in the app that removes a user file. It is small, synchronous, and handles one file per call. It implements section 3 exactly.

**Fit.** Chunk 5 calls it through a trait. **Build-ready:** chunk 0 test 0.1 has fixed the size rule (section 3.2, steps 3–4).

**Files.**
- New `crates/platform/src/delete.rs`, declared in `crates/platform/src/lib.rs`.
- `crates/platform/Cargo.toml`: add the `windows` features for:
  - `IFileOperation`, `IFileOperationProgressSink`, `IShellItem`, `SHCreateItemFromParsingName`;
  - `#[implement]`;
  - `GetFileInformationByHandleEx`, `GetVolumeNameForVolumeMountPointW`, `GetDiskFreeSpaceExW`.

  Check the exact feature names in the pinned `windows` crate source in `~/.cargo/registry`. Do not guess. `SHQueryRecycleBinW` is **not** needed.
- The registry module gains:
  - `read_hkcu_dword(subkey, value) -> Result<Option<u32>>`, with the same rules as `read_hklm_dword` (missing key or value = `Ok(None)`);
  - `hkcu_key_exists(subkey) -> Result<bool>` (`Ok(false)` only for "not found"; any other error is `Err`). `read_hkcu_dword` alone cannot tell "key absent" from "value absent", and section 3.2 treats them differently.

**API** (all `Result<_, PlatformError>`; non-Windows stubs return `Unsupported`):

```rust
pub struct FileIdentity { pub volume_serial: u64, pub file_id: [u8; 16], pub is_reparse_point: bool, pub is_read_only: bool }
pub fn identity(path: &Path) -> Result<FileIdentity>;   // FILE_READ_ATTRIBUTES, share R|W|D, OPEN_REPARSE_POINT; handle closed on return
pub enum NoBinReason { UsbOrRemovable, Network, BinOff, TooBig, Unknown }
pub enum BinCheck { Recycle, NoBin(NoBinReason) }
pub fn bin_check(path: &Path, size: u64) -> BinCheck;    // layer 1 (section 3.2); any error -> NoBin(Unknown)
pub fn size_fits_bin(size: u64, max_capacity_mib: Option<u32>) -> bool;        // pure, rule 4a: cap > 0 && size <= cap * 1_048_576 / 2 (u64)
pub fn size_fits_no_key(size: u64, volume_total_bytes: Option<u64>) -> bool;   // pure, rule 4b: total > 0 && size <= total / 100
pub enum RecycleOutcome { Recycled, DeletedPermanentlyByWindows, GoneUnconfirmed, Refused, Failed { hr: i32 } }
pub struct RecycleSession { /* STA COM init on this thread; !Send */ }
impl RecycleSession { pub fn new() -> Result<Self>; pub fn recycle(&self, path: &Path) -> RecycleOutcome; }
pub enum PermanentOutcome { Deleted, Failed { code: u32 } }
pub fn delete_permanently(path: &Path) -> PermanentOutcome;   // DeleteFileW, normal path form only
pub fn account_names() -> (String, String);                   // (Windows user, PC name); "" on error
```

**Behaviour.**
- `recycle`, one `IFileOperation` per call:
  1. `SetOperationFlags(0x00080614)`;
  2. `SHCreateItemFromParsingName`;
  3. `DeleteItem(item, sink)`;
  4. `PerformOperations`;
  5. `GetAnyOperationsAborted`;
  6. map the result as in the layer 3 table. For `GoneUnconfirmed`, check that the file is gone with `symlink_metadata`.
- The sink:
  - `PreDeleteItem` returns `E_ABORT` unless `dwFlags & 0x80`;
  - `PostDeleteItem` stores `hrDelete` and `psiNewlyCreated.is_null()`;
  - every other sink method returns `S_OK`.
- `RecycleSession::new` calls `CoInitializeEx(None, COINIT_APARTMENTTHREADED)`. `CoUninitialize` runs on drop. The session must stay on its thread.
- `bin_check` runs the four layer-1 steps exactly as section 3.2. Any failure gives `NoBin(Unknown)`: fail closed. Keep the decision in one pure function that the Windows reads feed, so every branch is unit-tested:
  ```rust
  pub struct BinFacts { pub drive_fixed: bool, pub policy_off: bool, pub key: Option<KeyFacts>, pub volume_total_bytes: Option<u64> }
  pub struct KeyFacts { pub nuke_on_delete: Option<u32>, pub max_capacity_mib: Option<u32> }   // key present
  pub fn decide_bin(f: &BinFacts, size: u64) -> BinCheck;   // pure
  ```
  - `key: None` means the key is absent (`hkcu_key_exists` returned `Ok(false)`). Then rule 4b applies, and `volume_total_bytes` is read with `GetDiskFreeSpaceExW` only in that case.
  - A registry `Err` never becomes `key: None`. It gives `NoBin(Unknown)` directly.
  - Order: not fixed → its reason (step 1); policy off → `BinOff`; key present: nuke 1 → `BinOff`, nuke missing → `Unknown`, cap 0 → `BinOff`, cap missing → `Unknown`, then `size_fits_bin` or `TooBig`; key absent: `size_fits_no_key` or `Unknown`.
- Paths longer than 259 UTF-16 units: `recycle` returns `Failed` and `delete_permanently` returns `Failed`. The planner skips them earlier anyway.
- No path is written to any log.

**Tests.**
- Unit: `size_fits_bin` (cap 10 MiB, as in [EXP-0.1]):
  - `None` → false;
  - 0 → false;
  - exactly half the cap, 5,242,880 bytes → true;
  - half the cap + 1 byte, 5,242,881 → false;
  - the full cap, 10,485,760 → false (half-cap rule, not Windows' own limit);
  - `u32::MAX` cap → no overflow (u64 arithmetic), a 1 GiB file → true.
- Unit: `size_fits_no_key`:
  - total 200,000,000: exactly 2,000,000 → true; 2,000,001 → false;
  - total `None` or 0 → false;
  - total not divisible by 100 (e.g. 199): rounds down, so 1 → true and 2 → false.
- Unit: `decide_bin`:
  - key absent, fixed drive, small file → `Recycle`; large file → `NoBin(Unknown)`; total unknown → `NoBin(Unknown)`;
  - key present, `NukeOnDelete` missing → `Unknown`; `MaxCapacity` missing → `Unknown`;
  - `NukeOnDelete` 1 → `BinOff`; `MaxCapacity` 0 → `BinOff`; policy off → `BinOff`;
  - key present, over half the cap → `TooBig`;
  - removable → `UsbOrRemovable`, remote → `Network`, even when the key and size would pass.
- Unit: the flag guard function (0x282 → allow, 0x202 → abort).
- Unit: the path-length rule.
- Unit: error-code mapping.
- `crates/platform/tests/delete_win.rs`, `#[ignore]`, temp files only. Haiku runs these with `--ignored`.
  - recycle a temp file → `Recycled`, then remove it from the bin silently (not with `InvokeVerb`). Follow the cleanup note in `experiments.md`: a silent delete of the `$R` item leaves an orphan `$I` file, which must be removed only after its content is confirmed to name the test file;
  - permanent delete → `Deleted`;
  - file held with `FileShare.None` → recycle `Failed`/`in_use` and permanent `Failed { 32 }`, file intact;
  - read-only → `identity.is_read_only`, and `DeleteFileW` `Failed { 5 }`, file intact;
  - `identity` equal for a hard-link pair and different for a copy;
  - **`identity` works with attributes-only access** (verified in chunk 0.5; this is the regression check);
  - `bin_check` on C: → `Recycle`.

**Verification.**
- `cargo clippy -p platform --all-targets -- -D warnings`
- `cargo test --release -p platform`
- `cargo test --release -p platform -- --ignored delete`
- Guard grep: `git grep -n "IFileOperation\|DeleteFileW\|SHFileOperation\|trash::\|FileDispositionInfo" -- crates src-tauri` shows hits only in `crates/platform/src/delete.rs` and its test.
- **Opus safety review** against sections 1.4 and 3.

**Do not.**
- Do not add the `trash` crate.
- Do not call czkawka's delete.
- Do not use `SHFileOperationW`, `FOFX_EARLYFAILURE`, `FOF_WANTNUKEWARNING`, elevation flags, or more than one file per operation.
- Do not clear attributes, retry, or use `MoveFileEx` delay-until-reboot.

---

### Chunk 4 — Storage: hash, partial removal, deletion table

**Goal.**
- The snapshot loses deleted files and keeps that change.
- A deletion record is kept for reports.
- New scans store the group hash.

**Fit.** Chunk 7 calls `remove_files` in batches. Chunk 9 reads `deletions()`.

**Files.**
- `crates/domain/src/lib.rs`:
  - `DuplicateGroup` gains `#[serde(default)] hash: String`;
  - `ResultSummary` gains `#[serde(default)] deleted_files: u64` and `last_deleted_at_utc: Option<String>`;
  - new `DeletionRecord { at_utc, path, size_bytes, hash, kept_path, method /* recycle|permanent */, result }`.
- `crates/core-engine/src/results.rs`: copy the czkawka entry hash into the group. `completion.rs` (`post_check`) and `domain::apply_trial_limit` keep it.
- `crates/storage/src/schema.rs` **V5**:
  ```sql
  ALTER TABLE grp ADD COLUMN hash TEXT NOT NULL DEFAULT '';
  CREATE TABLE deletion (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      run_id TEXT NOT NULL, at_utc TEXT NOT NULL,
      path TEXT NOT NULL, size_bytes INTEGER NOT NULL, hash TEXT NOT NULL,
      group_name TEXT NOT NULL, kept_path TEXT NOT NULL,
      method TEXT NOT NULL,   -- 'recycle' | 'permanent'
      result TEXT NOT NULL    -- 'recycled' | 'deleted' | 'deleted_permanently_by_windows' | 'deleted_unconfirmed'
  );
  ```
  Only files that actually left their location are stored. Skips go to the CSV only.
- `crates/storage/src/lib.rs`:
  - `write_snapshot` also clears `deletion`, because a new scan starts a new record. The CSVs keep the history.
  - `load_scan_result` reads `hash`.
  - New `file_details(ids)` and `group_files(group_ids)` return path, size, modified (`Option`), group, hash.
  - New `remove_files(ids, records)`, in **one transaction**:
    1. delete the file rows;
    2. insert the records;
    3. recompute each touched group's `copies`, `extra_bytes`, `newest_modified` and display name, using the same rule as `DuplicateGroup::new`;
    4. drop groups with fewer than 2 files;
    5. recompute the scan totals.

    Group and file ids stay stable.
  - New `deletions()`.
  - `summary()` fills the two new fields.

**Tests.**
- V4→V5 keeps rows (hash `''`).
- `remove_files`:
  - 3 copies → 2;
  - 2 copies → group gone;
  - removing the name-giving file renames the group;
  - unknown id ignored;
  - rollback on error (existing failing-hook pattern).
- `query_groups`, `filter_options` and category counts agree after removal.
- A new snapshot clears `deletion`.
- The hash survives `post_check` and the trial limit.

**Verification.**
- `cargo clippy -p domain -p storage -p core-engine --all-targets -- -D warnings`
- `cargo test --release -p storage -p domain -p core-engine`
- The 200k timing test: `query_groups` is still under 1 s.

**Edge cases.**
- Legacy imports and pre-V2 rows have a NULL `modified`. The planner skips those files as `cannot_verify`.
- A trial snapshot keeps `trial_limited`.

**Do not.**
- Do not rewrite the whole snapshot.
- Do not renumber ids.
- Do not hold the store lock during file operations.
- Do not store skips in SQLite.

---

### Chunk 5 — Delete planner and runner (`core_engine::delete`)

**Goal.** Every decision in one pure module, tested with a fake filesystem.

**Files.**
- `crates/core-engine/src/delete.rs`
- `crates/core-engine/tests/delete.rs`

**API.**
```rust
pub trait DeleteFs {   // real impl in src-tauri wraps platform::delete; tests use a fake
    fn same_size_and_mtime(&self, p: &Path, size: u64, modified: i64) -> Result<bool, Missing>;
    fn identity(&self, p: &Path) -> Option<FileIdentity>;
    fn bin_check(&self, p: &Path, size: u64) -> BinCheck;
    fn recycle(&self, p: &Path) -> RecycleOutcome;
    fn delete_permanently(&self, p: &Path) -> PermanentOutcome;
}
pub enum Mode { Recycle, Permanent }
pub fn validate(req: &[u64], groups: &[GroupCopies], max: usize) -> Result<(), RequestError>; // Unknown ids, KeepOneCopy{group}, TooMany
pub fn preview(req, mode, groups, protections, fs) -> Preview;   // recyclable / no_bin{by_reason} / blocked
pub fn run(req, mode, confirmed_permanent: &HashSet<u64>, groups, protections, fs,
           cancel: &AtomicBool, on_file: &mut dyn FnMut(FileOutcome)) -> RunEnd; // Finished | Stopped | HaltedUnexpectedPermanent
```

**Rules, in order, per file, right before acting.**
1. **Request** (`validate`, nothing touched yet):
   - every id exists;
   - no group has all its copies in the request (this rejects the whole request, with code `keep_one_copy`);
   - count ≤ 100,000.
2. **Protected or cloud.** `protections.classify(path)`:
   - `Cloud` → `cloud_folder`;
   - `Protected` or `AppData` → `protected_location`.

   The protections are built by the caller with `Skips::ALL`, the own data dir, and the custom exclusions. They never follow the user's skip switches.
3. **Path too long.** More than 259 UTF-16 units → `path_too_long`.
4. **Cannot verify.** The snapshot `modified` is NULL → `cannot_verify`.
5. **Target unchanged** (section 3.4) → `missing` or `changed_since_scan`. Identity unreadable or a reparse point → `cannot_verify`.
6. **Same file.** The target's identity equals that of any other path in its group → `same_file_as_other_copy`.
7. **Kept copy.** There is a copy **not in the request**, unchanged, with a different identity. Otherwise → `no_verified_copy_left`.
8. **Method.** This is the only place permanence is decided.
   - **Mode `Recycle`:** `bin_check`.
     - `Recycle` → `fs.recycle`.
     - `NoBin`: if the id is in `confirmed_permanent` → `fs.delete_permanently` (the read-only check comes first); otherwise skip `recycle_bin_not_available`. **A file shown as recyclable in pop-up 2 is never switched to permanent.**
     - A confirmed-permanent file that is now recyclable is recycled (the safer outcome).
   - **Mode `Permanent`:** `confirmed_permanent` must contain the id, or skip it. A read-only file is skipped `read_only`. Otherwise → `fs.delete_permanently`.
9. **Outcome mapping** as in section 3 (layer 3 table, 3.3, 3.5).
   - `DeletedPermanentlyByWindows` or `GoneUnconfirmed` → record it, then **halt**. The remaining files are `not_attempted`, and `RunEnd::HaltedUnexpectedPermanent`.
10. **Cancel.** Checked before each file. The files left are `not_attempted`.
11. **Order.** Group by group, path order within a group. One `on_file` call per file, skips included. One file's error never stops the run, except for rule 9's halt.

**Tests** (fake `DeleteFs`):
- every rule above, including:
  - all copies selected → rejected;
  - kept copy changed → group skipped;
  - kept copy missing but another unselected copy fine → proceeds, with that copy as `kept_path`;
  - hard-link target skipped;
  - cloud and protected blocked with all user switches off;
  - NULL modified;
  - long path;
- **bin turns off between preview and start** → the files shown as recyclable are skipped, not deleted permanently;
- permanent mode with an id missing from `confirmed_permanent` → skipped;
- the read-only file in permanent mode → `read_only`, with `delete_permanently` never called;
- `DeletedPermanentlyByWindows` on file 3 of 10 → recorded, files 4–10 `not_attempted`;
- `GoneUnconfirmed` → same halt;
- cancel midway;
- preview counts and bytes by reason;
- 100,001 ids → `TooMany`;
- the result does not depend on file order (kept-copy rule).

**Verification.**
- `cargo clippy -p core-engine --all-targets -- -D warnings`
- `cargo test --release -p core-engine delete`
- **Opus safety review** of rules 1–11 against section 1.4.

**Do not.**
- Do not call Windows APIs here.
- Do not decide permanence anywhere except rule 8.

---

### Chunk 6 — Deletion record (CSV)

**Goal.** A plain, Excel-friendly record per run that survives a crash.

**Files.**
- New `src-tauri/src/deletion_record.rs`.
- `csv` 1.x (Unlicense OR MIT): check `Cargo.lock`, and add it if missing.
- Run `cargo deny check licenses`, then `node scripts/gen-notices.mjs`.

**Behaviour.**
- **Folder:** `%LOCALAPPDATA%\com.innovizta.clearvault-ca\deletion-records\`. It is not `logs\`, so it never goes into the diagnostic ZIP (`build_log_zip` takes only `clearvault.*.log` and `crash-*.txt`).
- **File:** `ClearVault-deletions-YYYY-MM-DD_HHMMSS.csv` (local time), created before the first file is touched. UTF-8 **with BOM**, CRLF line endings.
- **Columns:** `Time (local), Windows user, PC name, File path, Size (bytes), Hash (BLAKE3), Kept copy, Method, Result, Reason, Windows code`.
  - **Method:** `Recycle Bin` or `Permanent`.
  - **Result:**
    - `Moved to Recycle Bin`
    - `Deleted permanently`
    - `Deleted permanently by Windows (Recycle Bin did not keep it)`
    - `Gone, not confirmed in the Recycle Bin`
    - `Skipped`
    - `Stopped before this file`
- One row per file, skips included. `flush()` after every row.
- **Formula injection:** cells starting with `=`, `+`, `-`, `@`, tab or CR get a leading `'`.
- **Failures:**
  - If the CSV cannot be created, the run does not start (`record_unavailable`).
  - If a write fails mid-run, the run stops after the current file, and the result screen says so.
- `open_deletion_records` creates the folder and opens it with the existing `platform::shell` helper.
- **Diagnostic log:** counts only — `delete_started files=N mode=…` and `delete_finished recycled=N permanent=N skipped=N stopped=bool halted=bool`. No paths.

**Tests.**
- BOM and header present.
- Malayalam and Arabic paths round-trip.
- `=cmd|' /C calc'!A1` is neutralised.
- A row can be read back while the writer is still open.
- The folder is not under `logs`.
- The `build_log_zip` output has no `deletion-records` entry.

**Verification.**
- `cargo test --release -p clearvault-ca deletion_record`
- `cargo deny check licenses`
- Manual: open a CSV in Excel and check that Unicode names display.

**Do not.**
- Do not write paths to the diagnostic log.
- Do not rotate or delete old records.
- Do not sign or encrypt them (later version).

---

### Chunk 7 — IPC commands, ACL, run state

**Goal.** Wire the planner, the wrapper, the CSV and the store into safe commands.

**Files.**
- New `src-tauri/src/commands/delete.rs`, declared in `commands/mod.rs`.
- `lib.rs`: add the commands to `generate_handler!`.
- `build.rs`: add the command names.
- `capabilities/default.json`: add the `allow-…` entries. Commit the generated `permissions/autogenerated/*.toml`.
- `state.rs`:
  - `DeleteSlot` (running, cancel flag, progress, last outcomes);
  - a cached protection set for the loaded snapshot.
- `error.rs`: add `deletion_disabled`, `keep_one_copy`, `busy`, `record_unavailable`, `too_many_files`, `needs_confirmation`.
- `commands/scan.rs`: `start_scan` returns `busy` while a delete runs.
- `RunEvent::Exit`: set the cancel flag and wait for the current file (the same grace as the scan).

**Commands** (the UI sends file ids only, never paths):

| Command | Args | Returns |
|---|---|---|
| `get_delete_status_for` | `{ fileIds }` (one page) | `[{file_id, block: null \| "cloud_folder" \| "protected_location"}]` |
| `preview_delete` | `{ fileIds, mode }` | `{ recyclable:{ids,count,bytes}, no_bin:{ids,count,bytes,by_reason}, blocked:[{file_id,reason}] }` |
| `start_delete` | `{ fileIds, mode, confirmedPermanentIds }` | `{ run_id }` |
| `delete_status` | – | `{ running, done, total, recycled, deleted, skipped, halted, finished, outcomes? (when finished) }` |
| `cancel_delete` | – | `()` |
| `open_deletion_records` | – | `()` |

**Behaviour.**
- **`get_delete_status_for`:**
  - uses the protection set built with `resolve_protections_with(volumes of the snapshot, settings, own_data_dir, Skips::ALL)`;
  - the set is cached per snapshot and rebuilt when the Results page loads, because custom exclusions may have changed;
  - if resolution fails, every file is reported `protected_location` (fail closed).
- **`preview_delete` and `start_delete`:**
  - refuse with `deletion_disabled` when the setting is off (read fresh);
  - refuse with `busy` while a scan or another delete runs;
  - refuse with `too_many_files` above 100,000;
  - refuse with `keep_one_copy` (the message names the group);
  - never check the trial state;
  - rebuild the protection set fresh, and refuse if that fails.
- **`start_delete` re-confirms on the backend:**
  - `confirmedPermanentIds` ⊆ `fileIds`;
  - in `permanent` mode, `confirmedPermanentIds` must equal `fileIds`, otherwise `needs_confirmation`.

  A bool would not be enough, because the classification can change between the pop-up and the click.
- **The run.** A dedicated `std::thread` creates `RecycleSession` (STA) and the CSV writer, then calls `core_engine::delete::run`.
  - Each outcome: write the CSV row, update the counters, and add it to a pending list.
  - Every 100 files and at the end: `store.lock().remove_files(...)`. The lock is held only for that call.
- Outcomes carry paths from the snapshot taken at start, for display only.

**Tests.**
- Argument validation: disabled, busy, too many, keep-one, and a permanent subset mismatch, each mapping to its code.
- Inner function, split from the Tauri wrapper, run with a temp store and a fake `DeleteFs`. Afterwards:
  - totals are recomputed;
  - `deletion` rows exist;
  - the CSV has one row per file;
  - a halt leaves the store consistent.
- Scan during delete → `busy`. Delete during scan → `busy`.

**Verification.**
- `cargo clippy -p clearvault-ca --all-targets -- -D warnings`
- `cargo test --release -p clearvault-ca delete`
- `cargo build --release`, then check that the generated schemas list the six commands and the app starts.
- **Opus safety review.**

**Edge cases.**
- **App closed mid-run:** the current file finishes, the CSV is flushed, and the store batch is written if possible. If not, the CSV holds the truth, and "reveal" shows the file as moved or deleted.
- **Stale ids:** `validate` rejects them.

**Do not.**
- Do not accept paths from the UI.
- Do not hold the store lock across file operations.
- Do not run deletes on async runtime threads.
- Do not let scan and delete overlap.
- Do not add any `fs:` plugin capability.

---

### Chunk 8 — Results page UI (tick-boxes and pop-ups)

**Goal.** Section 1.1–1.4 on screen, in the existing Stitch style, with the CSP-safe `data-on-click` pattern.

**Files.**
- `ui/app/wire/results.js`: main work.
- `ui/app/scan_results.html`, `ui/app/scan_history.html`: footer button and pop-up container.
- `ui/app/js/scan_results.js`, `scan_history.js`: only if a page-level function is needed.
- `ui/app/app.js`: reuse the scan's menu lock.
- `npm run build:css`.

**Behaviour.**
- **On init:** call `get_settings`.
  - **Switch off:** no tick-boxes. The Delete button is greyed, and the small text "Deleting is turned off. Turn it on in Settings > Deleting Files" links to `settings.html#deleting-files`.
- **Tick-box** at the right end of each full-path row (`aria-label="Select this copy for deletion"`).
  - Clicking it never triggers the row highlight or Explorer: `stopPropagation`, and checkbox targets are ignored in the existing click, dblclick and keydown handlers.
  - Space toggles it.
- **Greyed boxes,** with a tooltip and a small inline label:
  - `cloud_folder` "Cloud folder" and `protected_location` "Protected location", from `get_delete_status_for` per rendered page;
  - keep-one: when `ticked in group == g.copies − 1` (`g.copies` from the server, not from the rows on screen), every unticked box in that group is disabled with "At least one copy must stay".
- **Selection:** `Map<fileId, {groupId, size}>` plus a per-group count.
  - It persists across pages, search, filters and sorts.
  - It is cleared on reload and after a run.
  - A small **"Clear selection"** link unticks everything. It is not a select helper; remove it if the user does not want it.
- **Footer button:** **"Delete N selected (size)"** (`cv.formatBytes`).
  - Greyed when N = 0.
  - Greyed with "At most 100,000 files per delete. Untick some files." when N > 100,000.
- **Pop-ups:** app dialogs, not `confirm()`. Exactly as section 1.3.
  - Pop-up 1, then `preview_delete` with a "Checking files…" state, then 2a, 2b or 2c.
  - Cancel has initial focus. Escape cancels. Confirm is red whenever anything is permanent.
  - `start_delete` arguments:
    - 2a → `confirmedPermanentIds = []`;
    - 2b Confirm → `no_bin.ids`;
    - 2b Skip these N → the request without `no_bin.ids`, and `[]`;
    - 2c → `no_bin.ids` as both `fileIds` and `confirmedPermanentIds` (exactly the files pop-up 2c listed; files shown as "left alone" are not sent, so they cannot turn deletable between the pop-up and the click).
- **Progress pop-up:** "Deleting files… 1,234 of 5,000", a bar, and **Stop** ("Stops after the current file"). Poll `delete_status` every 300 ms. While it runs:
  - the menu is locked as during a scan;
  - close, Alt+F4 and Exit ask "Stop deleting and close? The file being deleted now will finish first.";
  - the report and Scan Again buttons are disabled.
- **Result screen:**
  - Counts: Moved to Recycle Bin, Deleted permanently, Skipped, Stopped before.
  - If the run **halted**: a red notice — "Windows deleted N file(s) permanently instead of moving them to the Recycle Bin. ClearVault CA stopped. The file is listed in the deletion record."
  - A list with path, size and outcome or reason. Show at most 1,000 rows, then "The full list is in the deletion record".
  - **Try again** (`in_use`, `access_denied`, `drive_unavailable`, `not_attempted`): runs pop-up 2 for the same method with those ids and a fresh `preview_delete`.
  - **Delete these permanently…** (`recycle_bin_not_available`, `recycle_bin_refused`): pop-up 2c for those ids, after a fresh preview.
  - **Open Deletion Record** and **Done**.
  - Never use "freed", "reclaimed" or "recovered space".
- **After Done:** clear the selection, then `get_result_summary`, `get_filter_options` and `fetchPage(true)`. 0 groups → the existing "No Duplicate Files Found" card.
- **Summary note** when `deleted_files > 0`: "N files were deleted with ClearVault CA on <date>. They are listed in the report and the deletion record."

**Tests.**
- `node scripts/check-ui-actions.mjs`.
- Manual click-path (Haiku, release build, test copies only):
  1. Tick across 2 pages, then search and filter: the ticks survive, and the count and size are right.
  2. The last copy is greyed with the tooltip.
  3. Cloud and protected files are greyed.
  4. Pop-up 1: Cancel is focused, and Escape cancels.
  5. 2a, 2b (including Skip these N, and Confirm disabled until ticked) and 2c.
  6. Recycle 3 files: they can be restored from the bin, the totals drop, and the results refresh.
  7. A file changed after the scan → "Changed since the scan".
  8. A file open in Excel → "In use", then Try again after closing → moved.
  9. Stop midway → the rest show "Stopped before this file".
  10. Switch off → no boxes, the Delete button is greyed, and the hint links to Settings.
  11. Exhausted trial → delete still works.
  12. Previous Scan Results → the same behaviour.
  13. 1024×768 → the pop-ups fit and scroll.

**Do not.**
- Do not use inline handlers, `confirm()` or `alert()`.
- Do not send paths.
- Do not pre-tick anything.
- Do not add select-all or auto-select.
- Do not suggest which copy to keep or say "original".
- Do not open or run files.

---

### Chunk 9 — Reports: "Files deleted after the scan"

**Goal.** Reports show deletions since the scan, and their closing note stays true.

**Files.**
- `crates/reporting/src/model.rs`: `ReportModel` gains `deletions` and the counts (recycled, permanent, by Windows).
- `crates/reporting/src/excel.rs`:
  - a new sheet **"Deleted Files"** (date, path, size, method, result, kept copy, hash; strings and numbers only);
  - one Summary line: "Files deleted after the scan: N (Recycle Bin: a, permanent: b)".
- `crates/reporting/src/pdf/layout.rs`:
  - a section **"Files deleted after the scan"** before the sign-off box, only when there are deletions;
  - one summary-page line;
  - **conditional closing note.** With no deletions, today's text. With deletions: "ClearVault CA read files to find duplicates. At the user's request it then deleted only the files listed under 'Files deleted after the scan', keeping at least one copy of each. This report supports the firm's review and record-keeping. It does not identify personal data and is not a certificate of compliance."
  - "Figures describe the results after these deletions."
- `load_report_source` and `commands/report.rs`: pass `store.deletions()`.

**Tests.**
- No deletions → old closing text, no section.
- With deletions:
  - the rows equal the records;
  - the totals match the screen;
  - Excel re-read with `calamine` keeps formula-like names as strings;
  - PDF text (`lopdf`) contains the title and "supports", and "certif" only in "not a certificate".
- The existing totals tests pass.

**Verification.**
- `cargo clippy -p reporting --all-targets -- -D warnings`
- `cargo test --release -p reporting`
- Manual: open both exports.

**Do not.**
- Do not put skipped files in reports.
- Do not use "certifies", "guarantees", "freed" or "reclaimed".
- Do not change the trial 50-group rule.

---

### Chunk 10 — End-to-end on both machines, remaining unverified items, push

**Goal.** Prove the feature on real drives, and close every item still marked UNVERIFIED.

**Steps.**
1. **Haiku runs the automated checks:**
   - `cargo fmt --all --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --release --workspace`
   - `cargo test --release -p platform -- --ignored`
   - `cargo deny check licenses`
   - `node scripts/check-ui-actions.mjs`
   - the chunk 3 guard grep
   - `git grep -n -i "reclaim\|freed\|certif" ui/app crates/reporting/src`: only "not a certificate"
2. **Build the MSI.** Test on **this PC** and on the **Server 2016 box**, in a real **Remote Desktop desktop session**, as a normal user and as admin. Use test copies only.

| Case | Expect |
|---|---|
| internal NTFS | recycled, restorable |
| **external USB disk** | per chunk 0.4: if fixed with a bin → recycled; else in 2b |
| **USB stick** | 2b "USB or removable drive"; with the tick → deleted |
| **exFAT and FAT32** | per GetDriveTypeW and the bin key; never a surprise permanent delete |
| **network share** (mapped and UNC) | 2b "Network drive"; `DeleteFileW` works; locked → in use |
| bin turned off on a test volume (Server) | 2b "Recycle Bin turned off" |
| **size rule** at a small cap (Server, test VHD or test user only) | file over half the cap → 2b "Too big"; exactly half → recycled |
| **size boundary on Windows 11** (test VHD if possible; never the real bin) | same as [EXP-0.1]: exactly the cap recycled, +1 byte permanent. Only Server 2016 was tested (**UNVERIFIED** on W11) |
| **missing BitBucket key** on a fixed volume (new VHD or data disk, both machines) | file ≤ 1 % of the volume → recycled, and Windows creates the key; file > 1 % → 2b "Recycle Bin could not be checked". Note the cap Windows creates on a large volume: the ~10 % default was seen only on 200 MB (**UNVERIFIED**; layer 3 is the backstop) |
| identity on the Server (NTFS) and on FAT/exFAT | same `FileIdInfo` with attributes-only access; else skipped `cannot_verify` |
| bin turned off **after** pop-up 2 | skipped "Recycle Bin not available now", offered on the result screen, never permanent |
| read-only | recycled in recycle mode; skipped "read-only" in permanent mode |
| locked (Excel, another process) | in use, then Try again |
| held with `FILE_SHARE_DELETE` by another process (verified on the PC in 0.5; repeat on the Server) | deleted, counted as deleted |
| long path, hard-link pair, changed after scan | skipped with the right reason |
| file on a Data Deduplication volume or WOF-compressed (Server), if available | not skipped as a link; recycled normally |
| speed | 1,000 files on the Server: note ms per file |
| chunk 8 click-path | all pass |

3. Open the CSV in Excel (Unicode names). Export PDF and Excel.
4. Record the results in a new `research_notes/Windows recycle and delete methods/remaining_experiments.md`. **Server Core:** documented as untested (not available; out of scope).
5. **`docs/INSTALL.md`, one short note:** "Moving files to the Recycle Bin works as it does in Explorer. If that drive's Recycle Bin is full, Windows removes its oldest items to make room." This is Windows behaviour [EXP-0.1], so it goes in the user notes, not in the pop-ups.
6. **Opus final safety review** of the whole diff against sections 1 and 3.
7. Update `PRODUCTION_PLAN.md` Phase 8, then push `feat/p8-delete`. Merging to `main` is the user's call.

**Do not.**
- Do not test on client data.
- Do not skip the Server run.
- Do not merge without the user.
