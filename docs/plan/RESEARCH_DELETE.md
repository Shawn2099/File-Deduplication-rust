# Research: "Delete selected duplicate files" on Windows (Rust + Tauri)

Scope: Windows 10/11 and Windows Server 2016+. Research only, no product code changed.

Legend: **[EXP]** = observed in a safe local experiment on this machine (Windows 11 Home 10.0.26300, NTFS fixed drive C:). **[DOC]** = from Microsoft docs or web sources, not tested here.

Experiment method: PowerShell + C# P/Invoke/COM (`SHFileOperationW`, `IFileOperation`, custom `IFileOperationProgressSink`). Test files only in `...\scratchpad\deltest` (names `zz_dedup_exp_*`). Recycle Bin settings and registry were read only. Test items were removed from the bin afterwards. Script: `C:\Users\malliath\AppData\Local\Temp\claude\s\564922050996\scratchpad\exp_recycle.ps1`.

---

## 1. Which API to use

| Option | Status | Notes |
|---|---|---|
| `IFileOperation` | **Recommended** [DOC] | Vista+ replacement for `SHFileOperation`. Desktop apps only. Min server Server 2008 R2. Supports per-item results through a progress sink. `FOFX_RECYCLEONDELETE` introduced in Windows 8, so available on Server 2016. |
| `SHFileOperationW` | Legacy [DOC] | Microsoft says IFileOperation is recommended. Needs `FOF_ALLOWUNDO` to recycle. Gives only one aggregate result (`fAnyOperationsAborted`), not per-item errors. Fails on `\\?\` paths. |
| `trash` crate | Usable, but **do not use as-is** for this feature | See below. |

**`trash` crate facts**
- Latest seen: 5.4.0 on the docs.rs source page; search listings showed 5.2.6. Check crates.io before pinning.
- Licence: MIT (GitHub repo page). Repo has 408 commits; activity dates not visible in the fetch, so maintenance status is **not confirmed**.
- Windows backend uses **IFileOperation**, not SHFileOperation [DOC: docs.rs source of `src/windows.rs`].
- Delete flags: `FOF_NO_UI | FOF_ALLOWUNDO | FOF_WANTNUKEWARNING`. **It does not set `FOFX_RECYCLEONDELETE`.**
- Its `FailureSink::PreDeleteItem` is a no-op (returns OK). It does not block permanent deletes.
- `PostDeleteItem` ignores `psiNewlyCreated`, so it cannot detect a permanent delete.
- Batch: `trash::delete_all` uses `perform_reporting_failures`. It returns the first failure as `Error::Os` (with "and N more" text). It does not return per-item results.
- Also has `list()`, `restore_all()`, `purge_all()` (purge has no error reporting).
- **Implication:** if the bin cannot take a file, `trash` will permanently delete it with no error. For a dedup tool, write our own small IFileOperation wrapper (for example via the `windows` crate) or add guards before calling `trash`.

**Batch vs per-file:** IFileOperation queues many `DeleteItem` calls and runs them in one `PerformOperations`. Per-item outcome comes from the sink (`PostDeleteItem`). **[EXP]** A locked file was reported as `hrDelete=0x80270027` (sharing violation) while `aborted=True`.

**Silent flags** [DOC]: `FOF_NO_UI` = `FOF_SILENT | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_NOCONFIRMMKDIR` (0x0614). `FOFX_EARLYFAILURE` is valid only together with `FOF_NOERRORUI` and stops the whole batch on first error. (EARLYFAILURE itself was **not** tested.)

---

## 2. Silent permanent delete: the main danger

**Docs [DOC]**
- Without `FOF_ALLOWUNDO` / `FOFX_RECYCLEONDELETE`, the operation is permanent.
- `FOF_WANTNUKEWARNING` "sends a warning if a file is being destroyed rather than recycled", but it partially overrides `FOF_NOCONFIRMATION`. It does not block the delete.
- `PostDeleteItem` docs: `hrDelete` is the real result of the delete (not the queue result). `psiNewlyCreated` is the item in the Recycle Bin, and **NULL means fully deleted**.
- `PreDeleteItem` docs: returning an error cancels the delete and all pending operations.

**Experiments [EXP]** (all on fixed NTFS C:)

| Test | Flags | Result |
|---|---|---|
| T1 | `SHFileOperationW` FO_DELETE, FOF_ALLOWUNDO + NO_UI | rc=0, file removed, went to bin (found by later bin enumeration) |
| T2 | IFileOperation `FOFX_RECYCLEONDELETE` + NO_UI | Recycled. Sink: `hrDelete=0x00270008`, `psiNewlyCreated=non-null` |
| T3 (control) | IFileOperation NO_UI only | Permanent. Sink: **`hrDelete=0x00270008`, `psiNewlyCreated=NULL`** |
| T4 | Recycle flag, file held open with FileShare.None | **File kept.** `hrDelete=0x80270027`, `aborted=True` |
| T5 | Recycle flag, read-only attribute | Recycled silently |
| T6 | Recycle flag, sink `PreDeleteItem` returns E_FAIL | **File kept.** Batch `PerformOperations` returned `0x80004005`; `PostDelete hrDelete=0x80004005` |

Key conclusions:
- **[EXP]** `hrDelete` alone does not tell recycle from permanent: both T2 and T3 returned 0x00270008. Check **`psiNewlyCreated == NULL`** in `PostDeleteItem`. But that check runs *after* the file is gone, so it can only report, not prevent.
- **[EXP]** `PreDeleteItem` returning E_FAIL stops the delete (T6). This is the only in-API way to prevent an action before it happens.
- **[DOC] not tested:** the "bin too big" case. The bin's per-drive max size is only changeable in the bin's Properties, and I was not allowed to change it. Third-party sources (AutoHotkey docs, CleverFiles, EaseUS) say an item larger than the bin's max size is deleted permanently. Explorer shows a "too big to recycle" prompt. The API behaviour with NO_UI was **not verified**. Treat it as possible silent permanent delete.
- **[DOC]** Bin disabled ("Don't move files to the Recycle Bin"): deletes are permanent. Shown in settings as `NukeOnDelete=1` (see below).

**Recommended prevention (design, not yet tested as a whole)**
1. Pre-check before calling IFileOperation, per item:
   - Drive type is DRIVE_FIXED (see section 3).
   - Bin enabled: `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{volume GUID}` value `NukeOnDelete` is 0. Read-only and observed on this machine (`NukeOnDelete=0`, `MaxCapacity=13439` MB for C:). Mapping drive letter to volume GUID was not tested.
   - File size is below the bin max size (`MaxCapacity` in MB). If not, do not recycle; ask the user for an explicit permanent delete.
2. Use `FOFX_RECYCLEONDELETE | FOF_NO_UI` (without `FOF_ALLOWUNDO` if you want recycle-only semantics). Consider adding `FOFX_EARLYFAILURE`. [DOC]
3. Install a progress sink. In `PreDeleteItem`, return E_FAIL if the dwFlags do not show a recycle request. The TRANSFER_SOURCE_FLAGS values were not checked here. Confirm the exact recycle flag name in the docs before coding. **[TO VERIFY]**
4. In `PostDeleteItem`, if `psiNewlyCreated == NULL` on a recycle request, log it and show "could not recycle" to the user. Do not count it as success.

---

## 3. Which drives have a Recycle Bin

| Drive type | Bin? | Source |
|---|---|---|
| Internal fixed NTFS | Yes | **[EXP]** on C: (DRIVE_FIXED, NTFS) |
| External USB HDD/SSD (reported fixed) | Usually yes | [DOC] Windows creates `$Recycle.Bin` on fixed disks; not tested |
| USB flash drive (reported removable) | No | [DOC] forum/vendor sources; not tested |
| exFAT / FAT32 | Depends on drive type reported, not filesystem | Unconfirmed claims both ways; not tested |
| Network share / mapped drive (DRIVE_REMOTE) | No | [DOC] sources; not tested |
| OneDrive folder | It is a normal local folder on a fixed NTFS drive | Not researched in depth; expect bin behaviour of that drive; not tested |

Detection:
- `GetDriveTypeW(root)` returns DRIVE_FIXED (3), DRIVE_REMOVABLE (2), DRIVE_REMOTE (4), and others [DOC]. Note: the function docs say a USB drive must be checked with `SetupDiGetDeviceRegistryProperty(SPDRP_REMOVAL_POLICY)`. Removable USB flash drives often report DRIVE_REMOVABLE but external HDDs may report DRIVE_FIXED.
- Our `DriveInfo` check in the experiment matched: C: `Fixed / NTFS`; D: `CDRom`.
- Rule: allow recycle only for DRIVE_FIXED with the bin enabled and size under limit. For everything else, show a clear "permanent delete" confirmation or skip the file.

---

## 4. Permanent delete (USB, network, and fallback)

- **[DOC] DeleteFileW** page could not be fetched (404). Known from general knowledge, not verified here: read-only files fail with ERROR_ACCESS_DENIED; open files fail with a sharing violation unless the other handle uses FILE_SHARE_DELETE.
- **[EXP]** Read-only + recycle: recycled (not a blocker when recycling; the read-only flag does not stop IFileOperation). Permanent read-only delete was **not** tested.
- **[EXP]** Sharing violation with IFileOperation: fails safely (T4). The file stays.
- **[DOC] Long paths:** MAX_PATH is 260. Since Windows 10 1607, `\\?\` prefix and the `longPathAware` manifest plus `LongPathsEnabled=1` let many file APIs handle long paths. DeleteFileW is on the list. `\\?\UNC\server\share` for UNC.
  - **[EXP]** LongPathsEnabled is 1 on this machine (read only).
  - **[EXP]** A 371-char file was created with `\\?\`. `IFileOperation` via `SHCreateItemFromParsingName(\\?\...)` returned **E_INVALIDARG (0x80070057)**. Nothing was deleted.
  - **[EXP]** `SHFileOperationW` on the `\\?\` path returned **rc=0x7C** (invalid name). Matches the docs: SHFileOperation fails on `\?` paths.
  - **Design:** for >260-char paths use IFileOperation with normal paths only if the app is long-path-aware, or do permanent deletes with DeleteFileW on the `\\?\` path (not tested). Simplest: skip or warn for paths over ~250 chars in the first version.
- **[DOC]** Network/UNC: no bin. Use permanent-delete confirmation.

---

## 5. Race safety (file changes between scan and delete)

Simple approach (recommended for v1):
- Just before deleting, re-read size and last-write time (and ideally file ID from `GetFileInformationByHandle` / `FileIdInfo`). If they differ from the scan, skip the item and tell the user.
- Re-check that the path still exists. Expect some races even after this; this is best effort.

Stronger approach (not tested, more complex):
- Open the file with `CreateFileW` and `DELETE` access (with FILE_SHARE_DELETE), compare the file ID on the handle with the scanned one, then delete through the handle with `SetFileInformationByHandle(FileDispositionInfo)` or `FileDispositionInfoEx`. This is for permanent delete only. IFileOperation takes paths, so the recycle path cannot use the handle approach.

---

## 6. Other Windows Server and environment risks

- **Recycle Bin is per volume, with per-user folders** (`$Recycle.Bin\<SID>`). Deleted files from other users sit in the same volume bin. Only the current user's items are shown in their Recycle Bin view. [DOC general]
- **Server Core / no Explorer:** Not verified. IFileOperation is documented as a desktop-app API (Server 2008 R2+). The Recycle Bin is a shell virtual folder, so recycling on Server Core without the shell is **unknown**. Plan a runtime check: if IFileOperation with FOFX_RECYCLEONDELETE fails or no bin folder is found, disable the recycle option and offer permanent delete only with explicit confirmation.
- **Bin UI refresh:** A Microsoft Q&A thread reports the desktop Recycle Bin icon may not refresh after IFileOperation deletes until Explorer is refreshed. Cosmetic.
- **Shell enumeration lag [EXP]:** Right after a recycle-delete, a fresh `Shell.Application` enumeration of the bin (namespace 10) sometimes did **not** list the item, though it did later. Do not verify recycle success by immediately re-listing the bin. Use the sink result.
- **Group Policy:** A Tech Community thread says Recycle Bin GPO settings had no effect on Server 2022. Not verified; check policy on target servers.
- **Admin / elevation:** Deleting files owned by other users or in protected folders can fail or need elevation. Do not auto-elevate; show the error.
- **Bin size and bin disabled settings can change at any time**, so the pre-check (section 2) must run at delete time, not only at scan time.

---

## Summary of recommendations

1. Write a thin IFileOperation wrapper (or use `windows` crate bindings). Do not use `trash` as-is, because it permanently deletes silently when recycle fails.
2. Recycle only on DRIVE_FIXED, bin enabled, size under bin max. Otherwise require explicit permanent-delete confirmation.
3. Use a progress sink: block permanent deletes in PreDeleteItem if the request is not a recycle request (confirm the flag), and check `psiNewlyCreated == NULL` as a post-check.
4. Keep paths under MAX_PATH for v1, or test long-path handling before shipping.
5. Re-check size and mtime (and file ID if feasible) right before each delete.
6. On Server Core or when the bin folder is missing, do not recycle. Test this on a Server 2016 trial machine before release.

## Items still to verify (open)

**Newer source:** `docs/plan/DELETE_PLAN.md` and the notes in `research_notes/Windows recycle and delete methods/` (`microsoft_docs.md`, `trusted_implementations.md`, `experiments.md`, `server2016_experiments.md`) override this list where they differ.

- Bin too-large behaviour with NO_UI flags: ANSWERED in part. On Server 2016 a file larger than the cap was deleted permanently and silently (`server2016_experiments.md` E3). The exact size rule is still open (DELETE_PLAN chunk 0 test 0.1).
- Exact TRANSFER_SOURCE_FLAGS recycle bit for PreDeleteItem: ANSWERED. `TSF_DELETE_RECYCLE_IF_POSSIBLE` = 0x80 (`microsoft_docs.md`; observed in `experiments.md` and `server2016_experiments.md`).
- FOFX_EARLYFAILURE behaviour: ANSWERED (`experiments.md` test 7b). It changes the `PerformOperations` result for a locked file; not used.
- USB flash, external HDD, network and OneDrive behaviour: STILL OPEN (DELETE_PLAN chunk 0 test 0.4 and chunk 10).
- Server Core / Server 2016 recycle behaviour: ANSWERED for Server 2016 over SSH (`server2016_experiments.md`); Remote Desktop session still open (test 0.3); Server Core is out of scope.
- DeleteFileW read-only and sharing-violation behaviour: ANSWERED (`experiments.md` T3, T4; `server2016_experiments.md` E5, E6). A holder in another process with `FILE_SHARE_DELETE` is still open (test 0.5).
