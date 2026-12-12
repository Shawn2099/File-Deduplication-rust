# ClearVault CA
## PRD Addendum — UI Details, Clarifications and Decisions

**Companion document:** *ClearVault_CA_Product_Requirements_Document.md*  
**Purpose:** This addendum records decisions and UI requirements discussed after the original PRD was created. It is intended to be read together with the original PRD, not as a replacement for it.

**Product:** ClearVault CA  
**Developed by:** Innovizta Technologies  
**Status:** Addendum to the consolidated PRD

---

# 1. How to Use This Addendum

The original PRD remains the primary description of ClearVault CA's purpose, screens, product rules and intended user experience.

This addendum:
- records decisions made after the original PRD;
- makes previously discussed UI details more explicit;
- fills gaps identified during the PRD review;
- clarifies the behaviour expected from certain controls and application states.

If a topic is not changed or expanded here, continue to follow the original PRD.

---

# 2. Duplicate Results — Sorting

Sorting must be available on both:
- **Page 3 — Current Scan Results**;
- **Page 4 — Previous Scan Results**.

Sorting is separate from searching and filtering. Changing the sort order changes only the order in which matching duplicate groups are displayed. It must not change the scan data, remove groups or alter active filters.

## 2.1 Sorting options

Provide a simple **Sort by** dropdown with these options:

1. **File Name (A–Z)** — alphabetical ascending order.
2. **File Name (Z–A)** — alphabetical descending order.
3. **File Size (Largest First)** — largest duplicate groups first.
4. **File Size (Smallest First)** — smallest duplicate groups first.
5. **Number of Copies (Most First)** — groups containing the greatest number of copies first.
6. **Number of Copies (Fewest First)** — groups containing the fewest copies first.

## 2.2 Default sorting

The default sorting order is **File Name (A–Z)**.

The selected sorting option should be visible to the user. Sorting should be easy to change without opening an advanced settings panel.

## 2.3 Sorting and group behaviour

- Sorting applies to duplicate groups, not to individual file paths inside a group.
- The copies within a group should remain together.
- Sorting must work alongside search and filters.
- Applying or clearing a filter must not unexpectedly reset the selected sorting order.
- The same sorting choices should be available in Current Scan Results and Previous Scan Results.

The intention is to help users review large result sets in the order most useful to them without making the results screen complicated.

---

# 3. Application Launch Behaviour

The launch destination depends on whether the computer has an active lifetime licence or is still using the trial.

## 3.1 Trial computer

When the application is operating under the trial:
- show the Trial Welcome screen every time the application launches;
- show the trial scan counter on that welcome screen;
- provide the option to continue into ClearVault CA;
- keep the counter limited to the Trial Welcome screen and Licence Management.

When both trial scans have been used, show the Trial Exhausted screen on application launch. The user can continue into the application to explore its screens and access saved results, but cannot start another scan until a licence is activated.

## 3.2 Activated computer

When the application has an active lifetime licence:
- open directly to **Start New Scan (Page 1)**;
- do not automatically begin a scan;
- do not show the trial welcome screen or trial counter;
- keep Previous Scan Results accessible through the main menu.

Previously completed scan results must remain available according to the Previous Scan Results rules in the original PRD. Opening the application or arriving at Start New Scan must not discard those saved results.

---

# 4. Settings — Restore Defaults Confirmed for Version 1

Restore Defaults is confirmed as part of the first release.

## 4.1 Placement and interaction

- Place **Restore Defaults** at the bottom of the Settings experience, consistent with the existing Settings design.
- Selecting it opens a confirmation dialog.
- The user can keep current settings or confirm the reset.

Suggested dialog:

**Restore Default Settings?**

“This will reset your application preferences to their original values. Your licence and saved scan results will not be affected.”

Actions:
- **Keep Current Settings**
- **Restore Defaults**

## 4.2 What Restore Defaults resets

Restore Defaults resets user-configurable preferences to their original application defaults, including the agreed settings such as:
- built-in scan protections enabled;
- Balanced scan performance;
- Light appearance;
- Diagnostic Logging disabled;
- Allow deleting files on;
- removal of user-added custom excluded-folder preferences, subject to the final product's confirmation wording.

The interface should make clear that custom preferences will be reset.

## 4.3 What Restore Defaults must not affect

Restoring defaults must not:
- deactivate or alter the lifetime licence;
- change the licensed organisation name;
- erase the licence ID or activation state;
- delete the latest saved completed scan;
- delete previously generated reports;
- reset or replenish trial scans;
- change the application's product identity.

The confirmation message must distinguish resetting preferences from deleting user data or changing licence status.

---

# 5. Settings — Diagnostic Log Export Confirmed for Version 1

Diagnostic log export is confirmed for the first release.

The Diagnostics section should contain:

1. **Enable Diagnostic Logging** — toggle, OFF by default.
2. **Open Logs Folder** — opens the folder containing application logs.
3. **Export Diagnostic Logs** — creates a ZIP archive containing relevant diagnostic logs for the user to share with Innovizta Technologies support.

## 5.1 Export interaction

- The user starts the export manually.
- The application asks where to save the ZIP file.
- The export should show a clear progress or completion state where appropriate.
- On success, show a confirmation that the diagnostic archive was created.
- If export fails, show a clear error and an appropriate retry option.
- Do not export logs automatically or send them to support without the user's action.

## 5.2 User-facing privacy explanation

Before or during export, provide a concise explanation that diagnostic logs may contain technical details such as file paths or application activity relevant to troubleshooting.

The user should be able to choose whether and where to share the exported ZIP. Exporting the archive does not itself send it to Innovizta Technologies.

Keep this feature simple. Do not expose log levels, retention controls or developer-oriented settings to ordinary users.

---

# 6. Additional UI Requirements Clarified During Review

The following requirements were discussed or identified as missing from the original PRD and should be treated as part of the complete UI specification.

## 6.1 Page 1 — Location selection combinations

The location-selection screen must support combinations of multiple location types in one scan, including:
- multiple internal drives;
- internal drives together with USB/removable drives;
- internal drives together with network locations;
- multiple custom folders;
- multiple custom folders together with selected drives;
- combinations of internal, removable, network and custom-folder locations.

Users must be able to see and review the complete set of selected locations before starting the scan.

The user must not be forced to choose only one drive or one custom folder.

## 6.2 Page 2 — Visual consistency

The Scan Progress screen must follow the same design language as the other application screens, particularly Page 1:
- consistent typography;
- consistent spacing;
- consistent blue accent and neutral backgrounds;
- consistent button styling;
- clear, readable progress information.

The progress screen should remain simple and should show only metrics that are reliably available, as specified in the original PRD.

## 6.3 Page 3 and Page 4 — File path presentation

The file paths should be comfortable to read, with an intended design size of approximately **15–16 px**.

- Use a subtle folder/file icon alongside the path where appropriate.
- The icon must not compete visually with the path.
- Long paths wrap naturally.
- Do not truncate paths with ellipses.
- The full wrapped path area remains clickable.
- Preserve the single-click, double-click, right-click and hover behaviour specified in the original PRD.

## 6.4 Results action bar

On both Current Scan Results and Previous Scan Results:
- keep the bottom action bar accessible;
- do not let it cover result rows;
- ensure the results content can scroll independently as needed;
- avoid nested scrollbars;
- preserve comfortable spacing around the last visible result.

## 6.5 Windows desktop window controls

The application is a Windows desktop GUI. Its overall window should support familiar Windows controls:
- Minimise;
- Maximise;
- Restore;
- Close.

The application window should be resizable. Its content must remain usable when the window dimensions change.

The close action during an active scan must follow the confirmation behaviour in the original PRD.

## 6.6 Resizing and display scaling

The UI should remain readable and usable at common desktop window sizes and Windows display scaling settings.

In particular:
- controls should not overlap;
- text should not be clipped;
- long paths should wrap;
- cards and content areas should adapt to available space;
- fixed action bars should not obscure content;
- scrolling should remain predictable.

The design should be reviewed at the intended desktop reference size of 1920 × 1080 and at smaller resizable window sizes.

## 6.7 Keyboard and focus behaviour

The desktop UI should support ordinary keyboard interaction:
- Tab to move between controls;
- Enter to activate the focused action where appropriate;
- Escape to close or dismiss a dialog where safe;
- visible keyboard focus indication.

Essential actions must not depend only on hover behaviour.

---

# 7. Additional Application States to Include in the UI Inventory

The following states should be represented in the design inventory and handled in the product experience. They do not all need to be separate full pages; many can be compact messages or dialogs.

## 7.1 Scanning and location states

- Selected folder cannot be accessed.
- Selected drive becomes disconnected during scanning.
- Scan is interrupted.
- Scan fails.
- Scan completes with no duplicate files found.

## 7.2 Results states

- Search returns no matching results.
- Filters return no matching duplicate groups.
- A file path from a saved scan no longer exists or cannot be opened.
- PDF report generation fails.
- Excel report generation fails.
- Report generation succeeds.

## 7.3 Settings and diagnostics states

- Restore Defaults confirmation.
- Settings saved confirmation.
- Diagnostic log export in progress, if the export takes noticeable time.
- Diagnostic log export succeeded.
- Diagnostic log export failed.
- Folder selection for custom exclusions.
- Administrator authorisation required when disabling built-in protection.

Messages should be concise, understandable and appropriate to the situation. Ordinary access problems should not be presented as catastrophic failures.

---

# 8. About and Product Identity — Clarification

The original PRD identifies Innovizta Technologies as the developer. This addendum clarifies the intended separation of identities:

- **Product:** ClearVault CA.
- **Developer/publisher:** Innovizta Technologies.
- **Licensed organisation:** The customer organisation entered during licence activation.

The licensed organisation name is used in activated PDF and Excel reports. Innovizta Technologies is the developer identity and should not replace the customer's organisation name in those reports.

Innovizta Technologies should be identified in the About page and appropriate installer/publisher information. It should not be added prominently to every application screen.

The Third-Party Licences link remains discreetly accessible from About. The Czkawka Core MIT notice is a compliance item, not a marketing element. The full required notice must be included in the distributed application.

---

# 9. Updated Decisions Register

This register records the decisions added or clarified after the original PRD.

| Area | Confirmed decision |
|---|---|
| Results sorting | Six options: filename A–Z, filename Z–A, largest size first, smallest size first, most copies first, fewest copies first |
| Default sorting | File Name (A–Z) |
| Sorting availability | Both Current Scan Results and Previous Scan Results |
| Sorting and filters | Sorting changes group order only; it does not change the result set |
| Activated launch | Open directly to Start New Scan; do not start scanning automatically |
| Trial launch | Show Trial Welcome on every launch while trial remains active; show Trial Exhausted after both scans are used |
| Restore Defaults | Included in Version 1 |
| Restore Defaults scope | Resets preferences only; does not affect licence, organisation identity, trial count or saved scan results |
| Diagnostic log export | Included in Version 1 |
| Diagnostic export destination | User chooses where to save the ZIP |
| Diagnostic export sharing | User exports manually; no automatic sending |
| File path typography | Approximately 15–16 px, readable and fully visible |
| Results action bar | Remains accessible without covering result content |
| Windows window controls | Minimise, Maximise, Restore and Close |
| Keyboard support | Tab, Enter, Escape where appropriate, and visible focus states |
| Developer identity | Innovizta Technologies |
| Customer report identity | Organisation name entered during licence activation |
| Delete on Results | Selected duplicate copies can be deleted from Current and Previous Scan Results (section 11); supersedes the PRD "never deletes" statements |
| Allow deleting files | Setting, ON by default (including older settings files); Restore Defaults turns it on |
| Recycle Bin rule | Recycle Bin is the first choice; files that cannot go to the bin are listed by reason and need an explicit tick-box before any permanent delete |
| Keep one copy | At least one copy of every group always stays; the UI greys the last copy and the backend refuses |
| Permanent delete | Only after the tick-box "I understand these N files cannot be recovered" |
| Deletion record | One CSV per run in Local AppData; not part of the diagnostic logs |
| Reports | Section "Files deleted after the scan"; wording "supports", never "certifies" |
| Licence activation (V1) | One page, three steps: your details, save the request file and email it to support@innoviztatechnologies.com, import the reply (file or pasted text). The page remembers a saved request across restarts. Replaces the PRD 4.4 two-stage screen, Copy Code and the online-activation dialogs |
| Activation: organisation name only (2026-12-12) | Activation asks for the organisation name only. The licence key is made by the issuer and arrives inside the activation code. Supersedes the PRD's "one licence-key field" |

---

# 10. Combined Product Context

Read this addendum together with the original **ClearVault_CA_Product_Requirements_Document.md**.

The original PRD describes the product, primary screens, trial and licence rules, scanning behaviour, results, reports, settings, About page and product boundaries.

This addendum extends that baseline with:
- the final sorting choices and default;
- activated-user launch behaviour;
- confirmed Version 1 Restore Defaults behaviour;
- confirmed Version 1 diagnostic log export;
- additional location-selection combinations;
- more precise file-path and results action-bar presentation;
- Windows window controls, resizing and keyboard behaviour;
- additional UI states;
- a clarified identity distinction between ClearVault CA, Innovizta Technologies and the licensed customer organisation;
- user-confirmed deletion of selected duplicates (section 11).

Together, the two documents form the current product requirements context for ClearVault CA. They describe what the user should see, what each part should do and why the product behaves that way, without prescribing the technical implementation.

**ClearVault CA identifies. The organisation decides.**

---

# 11. Delete Selected Duplicates (V1)

This section supersedes every statement in the original PRD that the app never deletes, bans Delete, or bans checkboxes on results. Full detail: `docs/plan/DELETE_PLAN.md` (GitHub issue #4). Scanning stays read-only, and files are never opened or run.

## 11.1 Results pages

- Available on both Current Scan Results and Previous Scan Results (same page code, same stored snapshot).
- A tick-box at the right end of each full path. Nothing is ticked by default. There is no select-all and no auto-select helper. The app never suggests which copy to keep and never calls a copy the "original".
- Ticks persist across pages, search, filters and sorts. They are cleared on page reload and after a delete run.
- **Keep one:** the last unticked copy of a group cannot be ticked (greyed, "At least one copy must stay"). The backend also refuses.
- **Never deletable:** files in cloud folders ("Cloud folder") and protected locations ("Protected location"), even when the user scanned those folders with a skip switch off.
- Button "Delete N selected (size)", greyed until a file is ticked. At most 100,000 files per run.
- Results that cannot be re-checked (no stored modified time) can be ticked but are skipped at run time, with a reason.
- Trial users can delete within their 50 stored groups. No extra rule.

## 11.2 Setting

"Allow deleting files", ON by default (also for older settings files; Restore Defaults turns it on). When off: no tick-boxes, the Delete button is greyed with a hint linking to Settings > Deleting Files, and the backend refuses deletion.

## 11.3 Confirmation

Cancel has default focus in every pop-up; Escape cancels.
1. After Delete: "Delete N selected files (size)?" with Cancel, Delete permanently, Move to Recycle Bin.
2. Recycle chosen: if every file can go to the bin, a plain confirm. If some cannot (USB or removable drive, network drive, Recycle Bin turned off, too big for the Recycle Bin, Recycle Bin could not be checked), the pop-up lists them by reason and requires the tick-box "I understand these N files cannot be recovered", with an option to skip those files.
3. Permanent chosen: a warning and the same tick-box.

## 11.4 Safety rules

- A file is deleted permanently only if the user saw and confirmed it as permanent. A file the Recycle Bin refuses during the run is never deleted permanently instead; it is skipped and offered again through a new confirmation.
- Problem files (in use, access denied, read-only in permanent mode, changed, missing, path too long, drive not available) are skipped with a plain reason and listed on the result screen. The app never force-closes programs, schedules delete-on-reboot, retries silently, clears the read-only attribute or elevates.
- Before each file the app re-checks that it is unchanged since the scan and that another unchanged copy in the same group stays.

## 11.5 Record *(superseded by section 12)*

- One CSV per run in Local AppData (not in the diagnostic logs, and not in the diagnostic ZIP).
- PDF and Excel reports gain a section "Files deleted after the scan". The wording is "supports", never "certifies".
- No file paths in the diagnostic logs.

---

# 12. Reports and deletion log per scan (beta 5, version 0.9.4)

Full plan: `docs/plan/REPORTS_PLAN.md`. This section replaces section 11.5 and the Excel/PDF report choice in the PRD. The wording is "supports", never "certifies".

## 12.1 Reports folder and files

- **Folder.** One folder per scan: `<parent>\Scan YYYY-MM-DD HHMM`, named from the scan finish time (local, 24-hour). If the name is taken, ` (2)`, ` (3)` and so on are added; nothing is overwritten. The default parent is `Documents\ClearVault Reports`; it can be changed in Settings. The app checks the folder can be written to, warns once if it is inside OneDrive, and asks for another folder if it cannot be written.
- **Change folder.** [Change...] always stores `<picked folder>\ClearVault Reports` and shows that full path, so picking `D:\Clients` or a drive root never removes the user's data from scans.
- **Not scanned.** The reports parent folder is excluded from scans, like ClearVault's own data folder. It is not shown in Settings > Excluded folders. Copied scan folders therefore never appear as duplicates.
- **`Scan result.xlsx`.** Written automatically once, when a scan finishes successfully. It shows the scan as it was: every duplicate group and file, plus the scan facts on an About sheet. It is never rewritten, except to re-create it when it is missing. It is read-only recommended, sheet-protected with no password (AutoFilter allowed) and has the read-only attribute. Rows past 1,000,000 continue on extra sheets. On the trial, the 50-group limit is stated inside. Strings are written as text. If writing fails, the scan still completes and the app says once where and why.
- **`Deletion log.csv`.** In the scan folder. Created at the first delete batch from that scan's results and appended with each batch. Columns: local date and time; file path; size; hash; method (Recycle Bin or permanent); result (including skipped and failed, with the reason); kept copy; Windows user; PC; run id. UTF-8 with BOM, formula-neutralised. It replaces the per-run CSVs in `%LOCALAPPDATA%\com.innovizta.clearvault-ca\deletion-records`. The Settings button "Open Deletion Records Folder" is now "Open Reports Folder".
- **`Summary report.pdf`.** Made only when the user clicks Create Report; about 2 pages. It holds the scan facts, the totals found at scan, deletion counts from this scan, the names of the xlsx and CSV, the xlsx SHA-256 with a `Get-FileHash` check command, the CSV row count, "Keep the original; work on a copy.", "ClearVault keeps deletion records only until the next scan. Keep this folder if you need them." and the trial note. It has no long path lists. It is saved into the scan folder with no Save dialog, and then the folder opens.
- **Create Report again.** Saves `Summary report (2).pdf`, then `(3)` and so on. Create Report waits until the CSV is complete: if the CSV is locked it refuses with "Close Deletion log.csv; it will be updated afterwards." It also refuses while the xlsx is still being written.
- **Excel export is removed.** Create Report makes the PDF only. The PDF/Excel menu and the "long PDF" warning are gone.
- **Delete result screen.** Has an "Open folder" button that opens the scan folder.

## 12.2 Storage

- The scan's original totals are kept: deleting files no longer overwrites them. The xlsx and the PDF always show the totals at scan time.
- Deleted files are moved, not erased, in the database (`file_removed`, `grp_removed`), so the scan-time result can be rebuilt. The Results pages read the same tables as before.
- The master deletion log is kept only in the app database, for the current scan only. Every batch writes the database first, then the CSV. If the CSV is locked or missing, ClearVault retries or rebuilds it from the database and says: "Close Deletion log.csv; it will be updated afterwards." When the next scan starts, before the database is cleared, ClearVault makes sure the CSV is complete.
- **Scans from before 0.9.4.** Rows removed before 0.9.4 are gone from the database. The original extra copies and bytes are rebuilt exactly; the group count and the deleted files' rows cannot be. The PDF and the About sheet say: "Scan made with an earlier version; files deleted before 0.9.4 are not listed." Such a scan has no folder; one is created from the scan time the first time it is needed. Old CSVs in `deletion-records` are left in place and never deleted.
- Only one scan is held in the app. Older scans exist only as their `Scan ...` folders on disk. ClearVault does not list, read or change them.

## 12.3 Scan folder missing or unreachable

Handled whenever the app writes to the scan folder: each delete batch, the check before the next scan, and Create Report.

- **B1. OneDrive online-only placeholder.** The folder exists, so write normally. No message.
- **B2. Folder deleted, moved or renamed, but its location can be reached.** Re-create the same folder path, rewrite the full `Deletion log.csv` from the database and re-create `Scan result.xlsx` from the stored scan. Show one message: "The report folder was missing, so it was created again: <path>."
- **B3. Location unreachable** (drive unplugged, network down, OneDrive signed out, no permission). Before a new scan clears the database, ask once: "The deletion log for your previous scan can't be saved to <path>. Choose another folder to save it, or start the new scan without saving it." Buttons: [Choose folder] / [Start scan without saving]. During a delete batch, B3 keeps the rows in the database and shows "Deletion log.csv couldn't be updated; it will be saved later." It never blocks or fails the delete.
- **Choose folder.** [Choose folder] creates a new `Scan YYYY-MM-DD HHMM` folder inside the folder the user picks and saves the CSV and the xlsx there; files already in that folder are never touched.
- **Start scan without saving.** The log is lost (the firm's decision). One line goes to the diagnostic log, with counts only: `deletion_log_discarded rows=N`.
