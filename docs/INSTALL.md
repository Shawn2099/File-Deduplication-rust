# Installing SoleCopy

## Requirements
- Windows 10 (version 1607 or later), Windows 11, or Windows Server 2016 or later, 64-bit. Microsoft Edge WebView2 is included in the installer.
- 2 CPU cores and 4 GB RAM minimum (8 GB recommended for large drives).
- About 300 MB of disk space during install. No internet connection is needed.

## Install
1. Download `SoleCopy_0.9.5_x64_en-US.msi`.
2. Double-click it.
3. Windows may show **"Windows protected your PC"**. The installer is not code-signed yet, so Windows does not recognise the publisher. Click **More info**, then **Run anyway**.
4. Approve the administrator prompt and follow the installer.
5. If the PC does not have Microsoft Edge WebView2, the installer adds it automatically (offline, nothing is downloaded).
6. Start **SoleCopy** from the Start menu or the desktop shortcut.

## Beta testers: read this first
Uninstall the old **ClearVault CA** before installing SoleCopy (Windows Settings > Apps). SoleCopy does not carry over old settings, saved results or licences. A licence issued for ClearVault CA does not work in SoleCopy: you need a new licence.

## First run and trial
The trial allows 2 scans. Each trial scan shows the first 50 duplicate groups, A to Z. To keep using the app, get a licence key (format `SC-XXXX-XXXX-XXXX-XXXX`) and activate it.

## Activate a licence
Activation works without internet.
1. Menu > Licence Management > Activate Licence. Enter your licence key and organisation name.
2. Click **Get request code**. A code starting `SCR1-` appears. Click **Copy**.
3. Email that code to support@innoviztatechnologies.com. (Instead, you can click **Save request file instead** and send the `SoleCopy_Activation_Request.screq` file.)
4. You get an activation code starting `SCA1-`. Open the same page, paste it into **Paste the activation code you received** and click **Activate**. (If you were sent a `.scresp` file instead, use **Choose response file instead**.)

The code can be pasted with line breaks, spaces or dashes in it, in capitals or small letters. Copy all of it. A licence works on one computer. For a new PC, send a new request code with the same key.

## Searching results
The search box on the results pages accepts:
- Part of a file name: `invoice`.
- A whole folder name: `Finance` finds files in any folder called Finance (not `Finance2`).
- A folder sequence: `Clients\2023` finds files where those folders follow each other.
- A full folder or file path, including one pasted with Explorer's "Copy as path" (the quotes are ignored).

Each group shows why it matched. Paths are matched as scanned. A mapped drive (`Z:\Share`) and the same place as a network path (`\\server\share`) are different text, so search the way the scan listed it.

## Deleting duplicate files
You can delete ticked duplicate copies from the results. At least one copy of each file is always kept.
- Choose **Recycle Bin** or **permanent delete**. Permanent delete asks you to confirm and cannot be undone from SoleCopy.
- Files on USB drives and network drives usually cannot go to the Recycle Bin. SoleCopy lists them and asks you to confirm before they are deleted permanently.
- Moving files to the Recycle Bin works as it does in Explorer. If that drive's Recycle Bin is full, Windows removes its oldest items to make room.
- Each scan has its own folder, `Documents\SoleCopy Reports\Scan <date> <time>`. It holds `Scan result.xlsx` (written when the scan finishes), `Deletion log.csv` (after you delete) and `Summary report.pdf` (when you click Create Report). You can change the parent folder in Settings.
- A second scan in the same minute gets a folder ending in ` (2)`. Clicking Create Report again saves `Summary report (2).pdf`. Nothing is overwritten.
- `Scan result.xlsx` is protected against accidental changes. To work on it, save a copy. The PDF prints the workbook's SHA-256 fingerprint so you can check it was not changed.
- If `Deletion log.csv` is open in Excel during a delete, the delete still finishes. Close the file and SoleCopy adds the missing rows.
- If the scan folder was deleted or moved, SoleCopy creates it again with the full log. If the folder cannot be reached (for example a USB drive is unplugged), SoleCopy asks before the next scan: choose another folder (it saves a new `Scan <date> <time>` folder there) or start the scan without saving the log.
- Keep the scan folder if you need the records: SoleCopy keeps deletion records only until the next scan.
- Folders from older versions in `%LOCALAPPDATA%\com.innovizta.solecopy\deletion-records` are left as they were.
- If Documents is inside OneDrive, SoleCopy warns you once. Files marked online-only still work, but keep the folder on this PC if you want it always available.
- To switch deleting off, go to Settings > Deleting Files and turn off **Allow deleting files**.

## Logs
Settings > Diagnostic Log Files > **Open Logs Folder** (also in Local AppData, `com.innovizta.solecopy\logs`). Licence state is kept in `%ProgramData%\SoleCopy`.

## Updating
Install the new version over the old one. Settings, saved results and the trial or licence are kept.

## Uninstall
Windows Settings → Apps → SoleCopy → Uninstall (on Windows Server 2016: Control Panel → Programs and Features).

## Beta builds
Beta builds (version 0.9.x) are the real product given to early users. A licence activated on a beta build stays valid after updating to 1.0. Please report problems with a screenshot and, if possible, a diagnostic log ZIP (Settings > Diagnostic Logging > turn on Enable Diagnostic Logging, repeat the problem, then Export Diagnostic Logs).
