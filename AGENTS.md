# SoleCopy — Project Context

## Product

**SoleCopy** (by Innovizta Technologies) is a Windows desktop application for duplicate-file detection, reporting and user-confirmed deletion of selected duplicate copies, designed primarily for CA firms and office users.

**Core principle:** Scanning is read-only. Files change only when the user ticks duplicate copies and confirms deletion; at least one copy of each group always stays.

## Source of Truth

All product behaviour, screens, business rules, trial/licensing, and UI decisions are defined in:
- `docs/prd/SoleCopy_CA_Product_Requirements_Document.md` — Primary PRD (consolidated requirements baseline)
- `docs/prd/SoleCopy_CA_PRD_Addendum_UI_and_Decisions.md` — Companion UI details, sorting, launch behaviour, and confirmed V1 decisions
- `docs/ui/stitch_auditclips_file_deduplication_software/` — UI mockups and `solecopy_design_system.md`
- `docs/plan/IMPLEMENTATION_PLAN.md` — **Current implementation plan**: settled decisions, safety design, IPC contract, phases and work packages. Read it before starting any work.
- `docs/prd/Dedup_Product_and_Engineering_Plan.md` — Earlier R&D plan (historical only; its Go/Fyne/CLI design is superseded)

When documents disagree: PRD Addendum > PRD > implementation plan > Stitch mockups.

R&D experiments, benchmarks, and reports are archived on the **`experiments`** branch under `rnd/`.

## Core Capabilities (V1)

- **Scan locations:** Internal, USB/removable and network drives, plus any number of custom folders. Internal drives are preselected; USB and network drives are shown unchecked. Built-in protections skip Windows system folders, installed-application folders, the Recycle Bin and cloud sync folders (OneDrive etc.). `C:\Users` and AppData are **not** excluded wholesale.
- **Exact duplicate detection:** Group exact duplicate files across locations (BLAKE3 hashing / Rust deduplication core), showing full paths, names, sizes and extensions. Summary: duplicate groups, extra copies (copies beyond one per group) and space used by extra copies. Never say "recoverable" or "reclaim".
- **Results & persistence:** Search, filter, and sort duplicate groups (Current Scan Results & persisted Previous Scan Results); reveal files in Windows Explorer.
- **Delete selected duplicates:** The user ticks duplicate copies on the results pages and deletes them to the Recycle Bin or by a confirmed permanent delete. Each scan's folder holds `Deletion log.csv`. Controlled by the "Allow deleting files" setting (on by default). See PRD Addendum sections 11 and 12.
- **Reporting:** `Scan result.xlsx` is written automatically when a scan finishes, and Create Report makes `Summary report.pdf`, both in `Documents\SoleCopy Reports\Scan ...` (folder changeable in Settings). See PRD Addendum section 12.
- **Trial & Licensing:** 2-scan trial (first 50 duplicate groups A–Z per trial scan) and **offline** lifetime licence activation. Online activation is deferred to a later version.
- **Settings:** Built-in scan protections, Low/Balanced/High scan performance (Balanced default), Light/Dark/System appearance (Light default), Diagnostic Logging toggle, custom excluded folders, and Restore Defaults.

## Out of Scope for V1

- Automatic deletion (without user selection), moving, quarantine, hard links.
- Cloud services, web dashboard, or REST API; scanning cloud storage (OneDrive etc.); online activation.
- AI or similarity-based (fuzzy) detection.
- Advanced scheduling.

## Engineering Rules

1. Scanning never modifies files (czkawka `DeleteMethod::None` always). Files are deleted only through `platform::delete`, after the user confirms. Never call czkawka's or the `trash` crate's delete functions.
2. Use battle-tested libraries; never hand-write a duplicate engine. V1 uses `czkawka_core` 12.0.2, vendored and trimmed to the duplicate finder (the duplicate code paths are unmodified); verify its API and behaviour against its source in `vendor/czkawka_core` — never guess.
3. Preserve completed scan results when starting, cancelling, or failing a new scan.
4. Keep the UI and architecture simple, offline-first, and reliable for non-technical desktop users.
5. One feature branch per phase (`feat/phaseN-<name>`) off `main`. Exception: Phase 8 (`feat/p8-delete`) branches off `feat/p6-hardening` by the user's decision. Phase 9 (`feat/p9-reports`) branches off `feat/p8-delete` by the user's decision.
6. `czkawka_core` is vendored in `vendor/czkawka_core`, trimmed to the duplicate finder (see `vendor/VENDORED.md`), so `rawler` (LGPL-2.1) and `symphonia` (MPL-2.0) are no longer dependencies. Add no copyleft dependencies other than the MPL-2.0 Tauri crates already listed in `deny.toml` and `THIRD_PARTY_NOTICES.md`.
