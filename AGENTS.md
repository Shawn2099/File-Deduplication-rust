# ClearVault CA — Project Context

## Product

**ClearVault CA** (by Innovizta Technologies) is a read-only Windows desktop application for duplicate-file detection and reporting, designed primarily for CA firms and office users.

**Core principle:** ClearVault CA identifies and reports exact duplicate files; it **never** deletes, moves, renames, or modifies user files.

## Source of Truth

All product behaviour, screens, business rules, trial/licensing, and UI decisions are defined in:
- `docs/prd/ClearVault_CA_Product_Requirements_Document.md` — Primary PRD (consolidated requirements baseline)
- `docs/prd/ClearVault_CA_PRD_Addendum_UI_and_Decisions.md` — Companion UI details, sorting, launch behaviour, and confirmed V1 decisions
- `docs/ui/stitch_auditclips_file_deduplication_software/` — UI mockups and `clearvault_ca_design_system.md`
- `docs/prd/Dedup_Product_and_Engineering_Plan.md` — Earlier R&D engineering plan (historical reference)

R&D experiments, benchmarks, and reports are archived on the **`experiments`** branch under `rnd/`.

## Core Capabilities (V1)

- **Scan locations:** All drives, selected drives, or custom folders; default `C:` scan focuses on user data folders and excludes Windows, application, and protected system paths.
- **Exact duplicate detection:** Group exact duplicate files across locations (BLAKE3 hashing / Rust deduplication core), showing full paths, names, sizes, extensions, and recoverable storage.
- **Results & persistence:** Search, filter, and sort duplicate groups (Current Scan Results & persisted Previous Scan Results); reveal files in Windows Explorer.
- **Reporting:** Export **PDF** and **Excel** reports (with trial/activated organisation branding).
- **Trial & Licensing:** 2-scan trial (up to 50 duplicate groups per trial scan) and offline/online lifetime licence activation.
- **Settings:** Built-in scan protections, Balanced scan performance, Light appearance, Diagnostic Logging toggle, custom excluded folders, and Restore Defaults.

## Out of Scope for V1

- Automatic deletion, movement, or quarantine of files.
- Cloud services, web dashboard, or REST API.
- AI or similarity-based (fuzzy) detection.
- Advanced scheduling.

## Engineering Rules

1. Never modify or delete original user files; keep all scanning read-only.
2. Verify CLI/engine flags and behaviour against actual builds — never guess.
3. Preserve completed scan results when starting, cancelling, or failing a new scan.
4. Keep the UI and architecture simple, offline-first, and reliable for non-technical desktop users.
5. Do all new development on feature branches (`feat/<name>`) off `main`.
