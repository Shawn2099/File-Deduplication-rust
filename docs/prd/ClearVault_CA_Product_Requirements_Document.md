# ClearVault CA
## Product Requirements Document (PRD) — User Experience, Behaviour and Product Decisions

**Product:** ClearVault CA  
**Category:** Windows desktop application for duplicate-file detection and reporting  
**Developed by:** Innovizta Technologies  
**Document status:** Consolidated requirements baseline  
**Scope:** Product purpose, user-facing behaviour, screen requirements, business rules and rationale. This is not a technical architecture or implementation specification.

---

# 1. Product Overview

ClearVault CA is a Windows desktop application intended primarily for CA firms and their employees. It identifies duplicate files across selected drives and folders, presents the locations of those copies, and generates reports so the organisation can review the findings.

The product is designed for ordinary office users, not only technical users. A CA, office administrator or intern should be able to select locations, run a scan, review duplicate groups, open file locations and generate reports without understanding the internal duplicate-detection process.

**Core product principle: ClearVault CA identifies and reports duplicates; it does not clean up the computer.** It must not delete, move, rename, modify or automatically remove files. The organisation decides what action, if any, to take after reviewing the findings. *(Superseded by Addendum section 11: deleting selected duplicate copies is now a confirmed feature.)*

## 1.1 Typical user scenario

1. An employee opens ClearVault CA.
2. The employee selects the drives and folders to examine.
3. The employee starts a scan.
4. ClearVault CA identifies duplicate files.
5. The employee reviews duplicate groups and their full locations.
6. The employee opens locations in Windows Explorer when needed.
7. The employee generates a PDF or Excel report.
8. The employee may close the application and return later to access the latest completed scan without scanning again.

An important scenario is a Friday scan followed by a return on Monday. The employee must be able to reopen the application and view the latest completed scan through **Previous Scan Results**, even after the application and computer have been shut down.

## 1.2 Product principles

- **Clarity over complexity:** Show information that helps the user complete the task.
- **Familiar Windows behaviour:** Use recognisable desktop controls, menus, dialogs, file and folder conventions.
- **No destructive actions:** Identify and report; never remove or alter files.
- **Full path visibility:** Make it clear exactly where every copy is located.
- **Trustworthy information:** Do not display progress figures or claims that cannot be reliably supported.
- **Preserve completed work:** A new, cancelled or failed scan must not silently destroy the last successfully completed scan.
- **Consistent screens:** Current and previous results should behave consistently while clearly distinguishing a fresh result from a saved snapshot.
- **Readable at normal desktop use:** Comfortable text sizes, spacing and contrast take priority over compactness.
- **Offline-first operation:** Normal scanning, result review and report creation should work locally. Internet is required for online activation, but not for normal use after successful activation.

---

# 2. Application Structure and Navigation

The application uses a consistent Windows desktop window, ClearVault CA identity, a simple top bar and a main menu.

## 2.1 Main menu

The menu contains:

1. **Start New Scan** — begins the location-selection workflow.
2. **Previous Scan Results** — opens the latest successfully completed scan, if one exists.
3. **Settings** — opens user-facing application preferences.
4. **Licence Management** — displays licence status and activation options.
5. **About ClearVault** — opens a separate About page.
6. **Exit** — closes the application, subject to the scanning confirmation behaviour below.

The menu should remain simple and should not become a collection of technical controls.

## 2.2 Navigation away from results

When a user is viewing existing scan results and chooses **Start New Scan**, the application must ask for confirmation before leaving the results screen.

The confirmation protects the user from accidentally navigating away from findings they may still be reviewing. It should explain that the current results remain available under Previous Scan Results and ask whether the user wants to continue to a new scan.

The user must be able to cancel and remain on the current results screen.

---

# 3. First-Run Welcome and Trial Experience

The welcome screen is the first screen shown when the application is opened on a computer that is not activated and is operating under the trial.

The trial counter is intentionally restricted to:
- the first welcome/trial screen; and
- the Licence Management area.

Do not repeat the counter throughout scanning, results, menus or ordinary application pages. This keeps the main experience focused on the user's work rather than repeatedly reminding them of the trial.

## 3.1 Trial allowance

Agreed trial rules:

- **2 scans in total.**
- **Up to 50 duplicate groups displayed per trial scan.**
- Cancelled scans are not counted as completed trial scans.
- The trial has no time limit.
- The trial lets an organisation evaluate scanning, result review and reporting.

The counter communicates how many trial scans remain, for example, “2 of 2 scans remaining” or “1 of 2 scans remaining”. It should be clear without overpowering the welcome screen.

The 50-group limit applies to duplicate groups, not the number of individual file paths inside a group.

## 3.2 Welcome screen content

The welcome screen should contain:

- A small “TRIAL VERSION” label.
- Heading such as “Welcome to ClearVault CA”.
- Short description: “Duplicate File Detection and Reporting.”
- Trial scan counter.
- Concise explanation of what the trial allows the user to try.
- Purchase/contact section.
- A route to enter a licence key for users who already have one.
- Primary action to continue into ClearVault CA.

The feature explanation should communicate that the user can:
- scan selected drives and folders;
- view up to 50 duplicate groups per trial scan;
- generate PDF and Excel reports.

Trial reports identify the report as a trial report. The organisation name area in a trial report displays **“TRIAL VERSION”**, rather than implying that a trial user has activated an organisation licence.

The purchase message should be professional and non-aggressive. It should invite users who find the product useful to contact Innovizta Technologies to purchase a lifetime licence for the computer.

## 3.3 Trial exhausted state

After both trial scans have been used, show a clear trial-exhausted screen.

Suggested heading: **“Your Trial Scans Have Been Used”**.

The screen communicates:
- no trial scans remain;
- saved results remain available;
- the user can continue exploring the application;
- the user can open previous scan results and export PDF or Excel reports from those saved results;
- the user can explore Settings and other application features;
- a new scan cannot be started without activating a licence;
- trial results are limited to the first 50 duplicate groups per scan.

The user is not locked out when the trial ends. They may continue exploring the available screens and settings, review saved results and generate reports from those results. They simply cannot start another scan until a licence is activated.

Provide:
- **Continue to ClearVault CA** — access to the rest of the application;
- **Contact Us to Purchase** — a route to contact the product team;
- **Enter Licence Key** — opens activation.

The counter belongs on this trial-exhausted screen as part of the trial experience, but must not appear on unrelated screens.

## 3.4 Trial behaviour rules

- A scan counts against the trial only when it completes successfully.
- A cancelled scan does not consume one of the two trial scans.
- A scan that fails before successful completion is not treated as a completed trial scan.
- The trial limit is 50 duplicate groups per scan.
- The user can view saved results after exhausting the trial.
- The user can generate reports from saved trial results after exhausting the trial.
- The user can explore Settings and About information after exhausting the trial.
- The user cannot start another scan until a valid licence is activated.

---

# 4. Licence Management and Activation

ClearVault CA is sold under a **lifetime licence for one computer**. It is not a subscription.

The licence experience must be understandable to a non-technical office user. It should distinguish between entering a key, activating online, activating offline and viewing an already activated licence.

## 4.1 Licence model

Agreed rules:

- One licence is for one computer.
- The licence is lifetime.
- Successful activation unlocks unlimited scans and full duplicate results, without the trial's 50-group limit.
- The organisation name supplied during activation is used in PDF and Excel reports.
- Internet access is required for online activation.
- After successful activation, a regular internet connection is not required for normal application use.

The commercial policy for transferring a licence to a replacement computer, reactivation after a Windows reinstall, and the scope of future-version upgrades has not been defined in the discussions. The interface must not promise transfer, reactivation or upgrade rights until those policies are confirmed by the business.

## 4.2 Activation entry points

Users may reach activation:
- from the first-run welcome screen;
- from the trial-exhausted screen;
- from Licence Management in the application menu.

Activation accepts one licence key and an organisation name.

## 4.3 Online activation screen

The Online Activation screen contains:

**Organisation Name**
- Text field for the firm or organisation name.
- The name is stored as the licensed organisation name after successful activation.
- The name appears on PDF and Excel reports.
- Use a useful placeholder/example, but do not prefill a fictitious real organisation.

**Licence Key**
- One licence-key field.
- Show a visual example of the expected key format.
- Allow the user to paste the key.
- Provide clear validation feedback without exposing technical error details.

**Actions**
- Activate Licence.
- Offline Activation.
- Back.

The explanatory panel should state:
- lifetime licence;
- one computer per licence;
- internet required for online activation;
- no regular internet connection required after successful activation.

## 4.4 Offline activation

Offline activation is for computers without internet access. It uses a two-stage process.

### Stage 1 — Generate Activation Request

- User enters the organisation name.
- User selects **Generate Request Code**.
- ClearVault CA generates a request code associated with that computer and organisation details.
- User can copy the request code.
- User can export the request information as a file.
- Instructions explain that the code or exported file must be sent to the ClearVault team.
- The organisation name is shown with the request so the user can verify it.

### Stage 2 — Enter Activation Response

- The ClearVault team supplies an activation response code.
- User enters the response code.
- User selects **Activate**.
- The application provides a clear success or failure result.

The user should not need to understand the underlying licence mechanism.

## 4.5 Licence Management — active licence

After activation, display:

- Licence status: Active.
- Licensed organisation.
- Licence type: Lifetime.
- Activation date.
- Device: This Computer.
- Licence ID.
- Copy action for the Licence ID.
- Concise confirmation that the lifetime licence is active on this computer and normal application use does not require an internet connection.
- Continue to ClearVault CA action.

Do not add subscription renewal dates, monthly billing, seat counts or subscription-management concepts.

Do not display Deactivate, Transfer or Move Licence actions unless the business has formally confirmed that the product supports that action and its policy.

## 4.6 Activation feedback and error states

Design clear outcomes for:

1. **Invalid Licence Key** — the key could not be verified; ask the user to check it and try again.
2. **No Internet Connection** — online activation could not reach the activation service; offer Retry and Offline Activation.
3. **Licence Already Activated** — the licence is already associated with another computer; direct the user to ClearVault support. Do not imply that the one-computer rule can be bypassed.
4. **Licence Activated Successfully** — show organisation name, Lifetime licence type and Active status, followed by Continue to ClearVault CA.
5. **Invalid Activation Response** — the offline response could not be verified; ask the user to check the response supplied by the ClearVault team and try again.
6. **Activation Request Ready** — confirm that the request has been generated and provide Copy Code and Done actions.

Use ordinary language in messages. Technical diagnostics belong in logs, not in the main message.

---

# 5. Page 1 — Select Locations

## 5.1 Purpose

This screen lets the user decide which drives and folders ClearVault CA should examine.

The goal is to make location selection clear and safe. Users can select several locations in one scan without repeating the process for each folder.

## 5.2 Drive selection

Display available:
- internal drives;
- USB/removable drives;
- network drives or locations.

Agreed defaults:
- Internal drives are preselected.
- USB/removable drives are visible but unchecked.
- Network drives are visible but unchecked.
- Network locations/devices have a distinct colour or clear visual treatment.

Make selected and unselected states obvious.

## 5.3 Folder selection

Users can add and select multiple custom folders in the same scan. Do not restrict them to one custom folder.

Supported combinations include:
- one or more internal drives;
- internal drive plus USB drive;
- internal drive plus network location;
- multiple custom folders;
- combinations of drives and multiple custom folders.

Users must be able to review selected locations before proceeding.

## 5.4 Usability requirements

- Support many drives and folders.
- Allow vertical scrolling when needed.
- Make selection states easy to recognise.
- Avoid presenting a confusing technical directory tree by default.
- Allow users to add and remove custom folder selections without losing other selected locations.
- Make the next action clear.

This is a location-selection step, not a settings screen. Advanced scan configuration should not be mixed into it.

---

# 6. Page 2 — Scanning

## 6.1 Purpose

The scanning screen communicates that ClearVault CA is working and presents a small number of trustworthy progress indicators. It should not overwhelm users with internal processing details.

## 6.2 Information to display

Show only metrics that can be reported reliably:
- elapsed time;
- number of files processed, if reliably available during the scan;
- percentage complete, only if it can be calculated reliably.

Do not show a percentage merely to make the screen look informative. If a reliable total is unavailable, omit percentage progress.

Do not show estimated savings, predicted cleanup space, preview results or figures that cannot be supported by the scanning process.

## 6.3 Cancelling a scan

Provide a clear Cancel Scan action.

Selecting it opens a confirmation dialog:
- **Cancel Scan** — confirms cancellation.
- **Continue Scanning** — closes the dialog and returns to the active scan.

The wording should make clear that cancelling stops the current scan.

A cancelled scan is not completed and must not replace the last successfully completed scan.

## 6.4 Closing the application during scanning

If the user attempts to close ClearVault CA while a scan is in progress, show a confirmation warning.

Suggested message:

**Close ClearVault CA?**  
“A scan is currently in progress. Closing the application will interrupt the scan. Do you want to close anyway?”

Actions:
- **Close Application** — confirms closing and interrupts the scan.
- **Continue Scanning** — dismisses the warning and returns to the scan.

The warning must appear when the user closes the application during an active scan. The user should not accidentally terminate a scan through the window close control.

---

# 7. Page 3 — Current Scan Results

## 7.1 Purpose

This screen presents duplicate groups found by the scan that has just completed. It is a review and reporting screen, not a file-cleaning screen.

The user must be able to:
- understand the overall result;
- search and filter duplicate groups;
- see every copy's full path;
- open a file or its containing folder in Windows Explorer;
- create a PDF or Excel report;
- run another scan when ready.

## 7.2 Heading and summary

Heading: **Duplicate Files Found**

Subtitle: **These files have copies in more than one location.**

Three summary cards:

1. **Files with Duplicates** — number of duplicate groups.
2. **Extra Copies Found** — total number of copies beyond one copy in each group.
3. **Space Used by Extra Copies** — combined size of the extra copies beyond one copy in each group.

These definitions must remain consistent in the application and reports.

Example: if a duplicate group contains three identical files:
- duplicate groups increases by 1;
- extra copies increases by 2;
- space used by extra copies counts the size of two copies.

The file size shown within a duplicate group is the size per copy. Do not label the combined group size as the size of each file.

Avoid terms such as “reclaimable space” or “space that will be recovered”. ClearVault CA does not delete files and cannot guarantee that the user will remove any copies. *(Superseded by Addendum section 11: deleting selected duplicate copies is now a confirmed feature.)*

## 7.3 Search

Use the placeholder:

**“Search by file name or location...”**

Search supports:
- filename;
- full file path;
- file extension.

Search narrows the displayed duplicate groups without changing the underlying scan results.

## 7.4 Filters

Provide simple filters for:
- File Type;
- Drive / Location;
- File Size.

Provide a **Clear Filters** action.

Do not add an “All Duplicates” checkbox or confusing filter controls.

## 7.5 Duplicate group presentation

All duplicate groups are expanded by default so users can immediately see copy locations. Each group can be collapsed or expanded individually.

Provide:
- Expand All;
- Collapse All.

Each group heading shows:
- filename prominently;
- copy count;
- file size per copy.

The filename should be prominent, approximately 17–18 px semibold in the agreed design direction. The copy count is a small, clear badge.

## 7.6 File path rows

Each copy is represented by its full path.

Decisions:
- Do not label entries “Copy 1”, “Copy 2” and so on.
- Do not label one path as the original, primary or preferred copy.
- Do not add drive-name labels that imply a ranking or preferred location.
- Show the complete path, not a shortened path with ellipses.
- Long paths wrap naturally onto additional lines.
- The clickable area covers the wrapped path text.
- A subtle folder/file icon may be used without making the row visually busy.

The path is visibly clickable using a clear blue treatment and sufficient contrast.

### Path interaction

- Single-click: highlights/selects the path row.
- Double-click: opens Windows Explorer and selects the exact file.
- Right-click: opens a context menu with:
  - Open File;
  - Open Containing Folder;
  - Copy Full Path.

Hover behaviour:
- hand cursor;
- underline or another clear link indication;
- subtle background treatment;
- tooltip: “Double-click to open this file in Windows Explorer”.

The path remains readable and selectable when it wraps.

## 7.7 Bottom actions

**Create Report**
- Primary blue action.
- Opens a choice between PDF Report and Excel Report.
- User chooses the format at the time of creation.
- Application asks where to save the report every time; it does not remember a report-save location.

**Scan Again**
- Secondary outline or ghost action.
- Starts the new-scan flow.
- If leaving current results, show the agreed confirmation first.

Both actions should be comfortable to click and visually consistent. The bottom action area must not obscure the results list.

## 7.8 Large result sets

- Support large numbers of duplicate groups.
- Use vertical scrolling.
- Avoid nested scrollbars.
- Keep bottom actions accessible without covering result content.
- Remain responsive and usable with many groups and long paths.

## 7.9 Explicitly excluded behaviour

The results screen must not include:
- Delete, Clean or Cleanup; *(Delete is superseded by Addendum section 11; Clean and Cleanup remain excluded.)*
- automatic removal;
- file-move actions;
- checkboxes for selecting files to delete; *(Superseded by Addendum section 11.)*
- recommendations about which copy to retain;
- claims that a particular copy is the original;
- claims that space will definitely be recovered.

ClearVault CA is an identification and reporting tool, not a duplicate-file deletion utility. *(Superseded by Addendum section 11: deleting selected duplicate copies is now a confirmed feature.)*

---

# 8. Page 4 — Previous Scan Results

## 8.1 Purpose

Previous Scan Results is a separate screen accessed through the main menu. It allows the user to reopen the latest successfully completed scan after closing the application or shutting down the computer.

The key scenario is an employee who scans on Friday, closes the application, and returns on Monday. They can open the previous results and continue reviewing or reporting without scanning again.

## 8.2 Relationship to Page 3

Page 4 should be almost identical to Page 3:
- same summary cards;
- same search;
- same filters;
- same duplicate group presentation;
- all groups expanded by default;
- individual collapse/expand;
- full clickable paths;
- same path interactions;
- PDF and Excel report generation.

Page 3 remains the current scan results screen. Page 4 is the saved previous-scan view. The two must not be confused.

## 8.3 Heading and status

Heading: **Previous Scan Results**

Subtitle: **Results from your last completed scan.**

Show a small green **Completed** status.

Show timestamp:
**Last scanned: [date/time]**

The timestamp makes clear when the saved scan was performed. Do not imply that files have been checked again when saved results are opened.

## 8.4 Saved-result behaviour

- Opening Previous Scan Results must not start a scan.
- Load the saved result snapshot from the latest successfully completed scan.
- Retain only the latest successfully completed scan for this feature.
- A cancelled or failed scan must not overwrite the previous completed scan.
- Generate PDF or Excel reports from the saved scan data.
- Search and filters narrow the view without changing the saved scan itself.

Results represent a snapshot from scan time. Files may have been moved, renamed or deleted since then. The application must not imply that old paths have been rechecked or are guaranteed to remain valid. If a user attempts to open a path that no longer exists, explain that the location may have changed since the scan.

## 8.5 Bottom actions

- **Create Report** — primary action; supports PDF and Excel.
- **Run New Scan** — secondary action; takes the user to location selection.

Starting a new scan from Previous Scan Results follows the same confirmation rule where the user is leaving displayed results.

## 8.6 No previous scan state

If no completed scan is available, show a clear empty state.

Suggested heading:
**No Previous Scan Available**

Suggested explanation:
“No completed scan is available yet. Start a new scan to view results here.”

Provide a **Start New Scan** action.

Do not show blank summary cards or an empty results table that could be mistaken for a completed scan with zero duplicates.

---

# 9. Reports

*(Superseded by Addendum section 12: `Scan result.xlsx` is written automatically at scan end, Create Report makes `Summary report.pdf` only, and both are saved in a scan folder under `Documents\ClearVault Reports`. The Excel choice and the Save dialog below no longer apply.)*

## 9.1 Supported formats

ClearVault CA supports:
- PDF Report;
- Excel Report.

The user chooses the format from the Create Report action on the results screen.

## 9.2 Save location

Ask the user where to save each report. Do not remember the last report-save location as a default preference. This lets the user choose the appropriate destination for each report.

## 9.3 Report contents

Reports should include, where applicable:
- organisation name;
- scan date and time;
- selected scan locations;
- duplicate group count;
- total extra copies;
- space used by extra copies;
- duplicate filenames;
- all file paths for each group;
- file size per copy.

The report must use the same definitions as the results screen.

## 9.4 Organisation identity

For an activated licence, reports use the organisation name entered during activation.

For trial reports, the organisation identity area displays **“TRIAL VERSION”**.

Do not use a fabricated organisation name.

## 9.5 Report integrity

Reports are generated from the scan data being viewed:
- current results use the current completed scan;
- previous results use the saved previous-scan snapshot.

Generating a report must not initiate a new scan or alter files.

---

# 10. Settings

## 10.1 Purpose and design principle

Settings should remain small, understandable and infrequently visited. It is not a developer control panel.

Expose only options that an ordinary CA firm user can understand and that have a meaningful effect on the product.

## 10.2 Scan Safety

### Built-in exclusions

Provide these default protections, enabled by default:
- Skip Windows system folders.
- Skip installed application folders.
- Skip Recycle Bin.

These protections reduce the risk of scanning operating-system and application locations that are not appropriate targets for ordinary duplicate review.

### Custom excluded folders

Users can add multiple custom excluded folders and remove them later.

Distinguish built-in protected exclusions from custom exclusions. Provide a way to view the default exclusions.

Do not exclude the entire `C:\Users` directory or all AppData locations by default.

### Explicit selection of protected locations

If the user selects a protected directory on the location-selection screen, explain that it will be skipped because of the safety rules. Do not imply that a protected location will be scanned when the application will actually skip it.

### Disabling built-in protection

The user may disable built-in protection, but doing so requires administrator authorisation. A simple informational popup alone is not sufficient.

The user should understand that disabling protection can expose important Windows or application locations to scanning.

The safety rules must apply to actual scanning behaviour, not just to the interface.

## 10.3 Scan Performance

Provide three understandable choices:

- **Low** — uses fewer system resources.
- **Balanced** — recommended default.
- **High** — prioritises scanning speed and may use more system resources.

Balanced is the default.

Do not expose technical settings such as CPU thread counts, hashing algorithms, pre-hashing controls or manual cache configuration.

## 10.4 Report Preferences

Ask where to save each report. PDF and Excel are both supported, and the user chooses the format when selecting Create Report.

Do not add a remembered report destination.

## 10.5 Appearance

Provide:
- Light;
- Dark;
- System.

Do not provide a Compact Display option. The product prioritises readability. Do not add a font-size selector in the initial version.

## 10.6 Diagnostics

Keep diagnostics simple. The discussed controls are:
- Open Logs Folder.
- Enable Diagnostic Logging, if supported.

An Export Diagnostic Logs action (for example, as a ZIP file) may be considered if useful for support, but it was not confirmed as a mandatory initial requirement.

Do not add complex log levels, retention settings or technical diagnostic controls for ordinary users.

Do not describe diagnostics as an audit trail of file deletion or movement. ClearVault CA does not delete or move files. *(Superseded by Addendum section 11: the per-run deletion record is a separate CSV, not a diagnostic log; diagnostic logs still hold no paths. Since beta 5 the per-scan `Deletion log.csv` is in the scan's reports folder: Addendum section 12.)*

## 10.7 Restore Defaults

A Restore Defaults action was proposed as useful, with a confirmation step before applying it. It was not explicitly finalised as a mandatory requirement and should be confirmed before release.

## 10.8 Settings not required in the initial version

Do not add these as ordinary user-facing settings unless a later product decision requires them:
- manual cache location or size;
- CPU thread count;
- hashing algorithm;
- minimum file size;
- recursive scan toggle;
- scan profiles;
- compact rows/display;
- language selector;
- deletion settings; *(Superseded by Addendum section 11: an "Allow deleting files" setting exists.)*
- startup behaviour;
- scheduled scanning;
- notification configuration.

English is the only planned language for the initial version, so a language selector is not required.

---

# 11. About ClearVault

About ClearVault is a separate page accessible from the main menu. It provides product identity, publisher information and a discreet route to third-party licence notices.

## 11.1 About page content

The page should contain:
- ClearVault CA name and product identity;
- short description: “Duplicate File Detection and Reporting”;
- Developed by: **Innovizta Technologies**;
- application version;
- copyright notice for Innovizta Technologies;
- support email;
- company website;
- short statement that ClearVault CA runs on Windows, identifies duplicate files and generates reports, and does not delete, move or modify files. *(Superseded by Addendum section 11: deleting selected duplicate copies is now a confirmed feature.)*

Innovizta Technologies should be credited as developer/publisher in the About area. It should not be inserted unnecessarily into every screen or compete visually with the ClearVault CA product identity.

The exact support email, website and version are product data to be supplied for the final application. Example values in mockups must not be treated as confirmed contact details.

## 11.2 Third-party licences

The About page should include a modest **Third-Party Licences** link.

The user specifically requested that the Czkawka Core MIT licence be included for compliance, while keeping the notice in the minimum number of places and not making it prominent.

Intended experience:
- one discreet Third-Party Licences entry on the About page;
- a secondary view or dialog listing Czkawka Core and its MIT licence;
- the required MIT copyright and permission notice available in full.

The notice is included for compliance, not as a marketing message or prominent product feature.

The final distributed application must include the applicable complete licence text and required copyright/permission notice. Compliance materials should be checked against the exact third-party components and versions actually distributed.

---

# 12. Visual and Interaction Design Standards

ClearVault CA is a Windows desktop GUI application, not a website. Browser-based design references must be interpreted as desktop application screens.

## 12.1 Overall visual direction

Agreed direction:
- clean white/light interface;
- blue primary action colour;
- subtle grey borders and secondary surfaces;
- restrained green for successful/completed states;
- restrained red for failure or warning states;
- generous spacing;
- clear headings and labels;
- readable text;
- familiar Windows desktop interaction patterns.

The interface should feel professional and familiar in a CA office environment.

## 12.2 Typography and readability

- Use a familiar Windows-friendly sans-serif typeface, such as Segoe UI.
- Use comfortable text sizes.
- Avoid tiny labels and dense information.
- Differentiate headings clearly from supporting text.
- Keep file paths readable, including long paths.
- Do not sacrifice readability to fit more content on screen.

## 12.3 Desktop layout behaviour

- Design for a resizable Windows application window.
- Work at common desktop resolutions, including 1920 × 1080.
- Remain usable when the window is resized.
- Allow long lists to scroll vertically.
- Ensure fixed bottom actions do not cover scrollable content.
- Avoid nested scrollbars.
- Make menus, dialogs and context menus appropriate for mouse and keyboard use.
- Use comfortably sized click targets.
- Do not rely on mobile-only gestures or hover-only instructions for essential actions.

## 12.4 Dialogs and confirmation messages

Dialogs should:
- have a clear title;
- explain the situation in ordinary language;
- state the consequence of the primary action;
- provide clear action labels;
- distinguish safe continuation from cancellation or closing.

Avoid vague buttons such as “OK” when a descriptive action is possible.

## 12.5 Offline operation

The application is locally installed on Windows.

Normal scanning, saved-result viewing, settings, report creation and other local functions should not depend on an internet connection.

Online activation requires internet access. Offline activation is available for computers without internet access. After successful activation, a regular internet connection is not required for normal use.

Do not introduce web-only interface elements, browser navigation, cloud-only workflows or assumptions that the user is always online.

---

# 13. Important Application States and Edge Cases

| Situation | Expected user-facing behaviour |
|---|---|
| First launch, not activated | Show trial welcome screen |
| Trial scans remain | Show remaining count on welcome/trial screen and Licence Management only |
| Trial scan completes | Count one completed trial scan; show no more than 50 duplicate groups |
| Trial scan is cancelled | Do not count it as a completed trial scan |
| Trial scan fails | Do not replace last completed result; do not count it as a successful completed scan |
| Trial allowance exhausted | Allow application exploration and saved results/reports; prevent new scans until activation |
| Valid licence activated | Unlock unlimited scans and full duplicate results |
| Invalid licence key | Show clear validation error and retry option |
| No internet during online activation | Offer retry or offline activation |
| Licence already associated with another computer | Explain and direct user to support |
| Offline activation request generated | Allow code copy and request-file export |
| Invalid offline response | Explain that response could not be verified and allow retry |
| Scan in progress, user closes app | Show close confirmation |
| Scan in progress, user cancels | Show cancellation confirmation |
| New scan selected from results | Ask for confirmation before leaving results |
| Scan completes with duplicates | Show Page 3 results |
| Scan completes with no duplicates | Show “No Duplicate Files Found” state and Start New Scan action |
| No previous scan exists | Show “No Previous Scan Available” and Start New Scan |
| Previous scan exists | Show saved snapshot, completion status and timestamp |
| Old file path no longer exists | Explain that the file may have moved or been deleted since the saved scan |
| Search/filter finds no groups | Show “Search Returned No Results” and Clear Filters action |
| Restore Defaults selected | If included, ask for confirmation before resetting settings |

---

# 14. Product Boundaries — What ClearVault CA Does Not Do

These boundaries are intentional:

- ClearVault CA does not delete duplicate files. *(Superseded by Addendum section 11: deleting selected duplicate copies is now a confirmed feature.)*
- It does not move or rename files.
- It does not modify file contents.
- It does not automatically select which copy should be retained.
- It does not promise that duplicate space will be recovered.
- It does not present scan results as live verification after the scan has finished.
- It does not require users to understand hashing, threads, cache configuration or other internal scanning concepts.
- It does not require a subscription.
- It does not require a regular internet connection after successful activation for normal use.
- It does not lock users out of the application merely because the trial allowance is exhausted.

These boundaries should be reflected in labels, reports, help text and product messaging.

---

# 15. Acceptance Criteria

The product experience is aligned with the agreed requirements when the following can be demonstrated.

## 15.1 Navigation and application flow

- Main menu contains all agreed destinations.
- About ClearVault is a separate page.
- Users can return to their workflow without confusing navigation.
- Starting a new scan from existing results asks for confirmation.

## 15.2 Trial and licensing

- First-run trial screen displays a two-scan allowance.
- Trial counter appears only on the welcome/trial screen and Licence Management.
- Each successful trial scan is limited to 50 duplicate groups.
- Cancelled scans do not consume a trial scan.
- Trial does not expire by time.
- After trial exhaustion, users can explore the application and access saved results and reports.
- A new scan is unavailable until activation.
- Online activation accepts one licence key and an organisation name.
- Offline activation supports request generation and response entry.
- Active licence screen identifies licensed organisation, lifetime type, status, activation date, device and licence ID.
- Activated reports use the organisation name entered during activation.

## 15.3 Scanning and results

- Internal drives are selected by default; USB and network locations are visible but unchecked.
- Multiple custom folders can be selected.
- Scanning progress displays only reliable metrics.
- Closing the application during a scan prompts for confirmation.
- Cancelling a scan prompts for confirmation.
- A cancelled or failed scan does not replace the latest successfully completed scan.
- Duplicate groups are expanded by default.
- Users can collapse individual groups and use Expand All/Collapse All.
- Search covers filenames, paths and extensions.
- Filters cover file type, drive/location and file size.
- Full paths are visible and wrap naturally.
- Double-click opens the exact file in Windows Explorer.
- Right-click provides Open File, Open Containing Folder and Copy Full Path.
- No deletion or cleanup action is present. *(Superseded by Addendum section 11: deleting selected duplicate copies is now a confirmed feature.)*

## 15.4 Previous results and reports

- Latest successfully completed scan remains available after application restart.
- Opening Previous Scan Results does not initiate a scan.
- Previous result is clearly identified as a saved snapshot with a timestamp.
- Only the latest completed scan is retained for this feature.
- PDF and Excel reports can be generated from current and previous results.
- User is asked where to save every report.
- Reports contain agreed summary metrics, scan details, filenames, paths and file sizes.
- Trial reports identify the organisation as “TRIAL VERSION”.

## 15.5 Settings, About and compliance

- Default scan protections are enabled.
- Multiple custom excluded folders can be managed.
- Disabling built-in protection requires administrator authorisation.
- Performance choices are Low, Balanced and High, with Balanced as default.
- Appearance offers Light, Dark and System.
- About ClearVault is a separate page and credits Innovizta Technologies.
- Third-Party Licences is discreetly accessible from About.
- Required Czkawka Core MIT licence notice is available in full.

---

# 16. Decisions Still Requiring Business Confirmation

The following items were discussed or proposed but were not fully finalised. They should remain open rather than being silently treated as agreed.

1. **Licence transfer policy:** Can a lifetime licence be transferred to a replacement computer?
2. **Windows reinstall policy:** What happens when Windows is reinstalled on the same computer?
3. **Version entitlement:** Does the lifetime licence cover all future versions or a defined version range?
4. **Restore Defaults:** Confirm whether this is included in the first release.
5. **Diagnostic log export:** Confirm whether an Export Diagnostic Logs ZIP action is required in the first release.
6. **Contact details:** Confirm the final support email and company website shown in About and purchase contact areas.
7. **Licence support contact:** Confirm the exact contact destination and wording for licence conflicts and purchase enquiries.

Until these are confirmed, the interface should avoid making promises about them.

---

# 17. Final Product Direction

ClearVault CA should feel like a dependable Windows office utility: straightforward, quiet, safe and professional.

The user should always understand:
- what locations are being scanned;
- what the scan is doing;
- what duplicate groups were found;
- where each copy is located;
- when results were generated;
- how to create a report;
- whether displayed results are current or from a previous scan;
- whether the application is in trial or activated state.

The application should never make the user worry that it may delete or alter important CA-firm files. Its role is to identify duplicates, present the evidence clearly and produce a report that supports the organisation's own review process.

**ClearVault CA identifies. The organisation decides.**
