# ClearVault CA — MVP / Client Prototype Plan

2026-12-06. Goal: a working, installable demo for the client, built as fast as possible.
The full product plan (`IMPLEMENTATION_PLAN.md`) stays as the reference for the real build; this prototype deliberately skips most of it.

## Scope

**Works for real**
- Select Locations: real drives, add/remove folders (Windows folder picker).
- Scanning: real scan with Czkawka, elapsed time and files processed, Cancel, close-during-scan warning.
- Results: real duplicate groups, summary cards, search, filters, 3 sort options, expand/collapse, double-click reveals in Explorer, right-click Open File / Open Containing Folder / Copy Full Path, Excel report.
- Previous Scan Results: last completed scan saved to a file and shown after restart.
- Installer: Windows MSI (`target/release/bundle/msi/`). NSIS was dropped: Windows Defender blocks its Tauri helper plugin on this PC.

**Shown but not working (click-through only)**
Trial, licence, activation, settings, about, other dialogs and states, PDF report.

**Skipped for the prototype**
Licences/notices, CI, trial limits, activation, safety hardening beyond the simple built-in skip list, OneDrive/drive-type edge cases, large-result performance work, tests beyond the existing ones.

## How it is built

- **UI = the Stitch HTML files, used directly.** `scripts/import-stitch.py` copies every mockup into `ui/app/<screen>.html` once and:
  - rewrites the links between screens;
  - swaps the Tailwind CDN and Google Fonts for local copies in `ui/app/vendor/` (works offline);
  - uses Segoe UI instead of Open Sans;
  - makes the page fill the app window, and adds `app.js`.
  After the import, the pages are edited by hand; do not re-run the import over edited pages.
- **No React, no Vite, no build step for the UI.** Tauri serves `ui/app/` as static files.
- **The Stitch title bar is the real window title bar** (window has no native frame); `app.js` wires Minimise/Maximise/Close and dragging.
- **Backend:** a few Tauri commands in `src-tauri/src/lib.rs`: `list_drives`, `pick_folders`, `start_scan`, `cancel_scan`, `scan_status` (polled every 300 ms), `get_results`, `reveal_file`, `open_file`, `export_excel`, `exit_app`. The last completed scan is saved as JSON in the app data folder.
- Pages call the backend with `window.__TAURI__.core.invoke(...)`.

## Steps

1. Import Stitch pages + local Tailwind/fonts + `app.js` (window controls, menu Exit).
2. Backend commands + scan thread + JSON save.
3. Wire Select Locations → Scanning → Results (+ No Duplicates state, Previous Scan Results).
4. Start page: Trial Welcome → Continue → Select Locations.
5. Build the NSIS installer and test install on this PC.

## Branch
`feat/prototype`.
