# Installing SoleCopy

## Requirements
- Windows 10 (version 1607 or later), Windows 11, or Windows Server 2016 or later, 64-bit. Microsoft Edge WebView2 is included in the installer.
- 2 CPU cores and 4 GB RAM minimum (8 GB recommended for large drives).
- About 300 MB of disk space during install. No internet connection is needed.

## Install
1. Download `SoleCopy_1.0.0_x64_en-US.msi`.
2. Double-click it.
3. Windows may show **"Windows protected your PC"** (SmartScreen). The installer is not code-signed yet, so Windows does not recognise the publisher. This is expected. Click **More info**, then **Run anyway**.
4. Approve the administrator prompt and follow the installer.
5. If the PC does not have Microsoft Edge WebView2, the installer adds it automatically (offline, nothing is downloaded).
6. Start **SoleCopy** from the Start menu or the desktop shortcut.

## First run and trial
The trial allows 2 scans. Each trial scan shows the first 50 duplicate groups, A to Z. To keep using SoleCopy, buy a licence: click **Contact Us to Purchase** to see the email address to write to. You receive a licence key (format `SC-XXXX-XXXX-XXXX-XXXX`) to activate.

## Activate a licence
Activation works without internet. You can use a text code or a file.
1. Menu > Licence Management > Activate Licence. Enter your licence key and organisation name.
2. Click **Get request code**. A code starting `SCR1-` appears. Click **Copy**.
3. Email that code to support@innoviztatechnologies.com. (Instead, click **Save request file instead** and send the `SoleCopy_Activation_Request.screq` file.)
4. You get an activation code starting `SCA1-`. Open the same page, paste it into **Paste the activation code you received** and click **Activate**. (If you were sent a `.scresp` file instead, use **Choose response file instead**.)

The codes are long, so copy and paste them rather than typing. They can be pasted with line breaks, spaces or dashes in them, in capitals or small letters. Copy all of it. A licence works on one computer. For a new PC, send a new request code with the same key.

## Searching results
The search box on the results pages accepts:
- Part of a file name: `invoice`.
- A whole folder name: `Finance` finds files in any folder called Finance (not `Finance2`).
- A folder sequence: `Clients\2023` finds files where those folders follow each other.
- A full folder or file path, including one pasted with Explorer's "Copy as path" (the quotes are ignored).

Each group shows why it matched. Paths are matched as scanned. A mapped drive (`Z:\Share`) and the same place as a network path (`\\server\share`) are different text, so search the way the scan listed it.

## Deleting duplicate files
You can delete ticked duplicate copies from the results. At least one copy of each file is always kept.
- Choose **Move to Recycle Bin** or **Delete permanently**. Deleting permanently asks you to confirm and cannot be undone.
- Files on USB drives and network drives usually cannot go to the Recycle Bin. SoleCopy lists them and asks you to confirm before they are deleted permanently.
- Moving files to the Recycle Bin works as it does in Explorer. If that drive's Recycle Bin is full, Windows removes its oldest items to make room.
- Each scan has its own folder, `Documents\SoleCopy Reports\Scan <date> <time>`. It holds `Scan result.xlsx` (written when the scan finishes), `Deletion log.csv` (after you delete) and `Summary report.pdf` (when you click Create Report). You can change the parent folder in Settings.
- A second scan in the same minute gets a folder ending in ` (2)`. Clicking Create Report again saves `Summary report (2).pdf`. Nothing is overwritten.
- `Scan result.xlsx` is protected against accidental changes. To work on it, save a copy. The PDF prints the workbook's SHA-256 fingerprint so you can check it was not changed.
- If `Deletion log.csv` is open in Excel during a delete, the delete still finishes. Close the file and SoleCopy adds the missing rows.
- If the scan folder was deleted or moved, SoleCopy creates it again with the full log. If the folder cannot be reached (for example a USB drive is unplugged), SoleCopy asks before the next scan: choose another folder (it saves a new `Scan <date> <time>` folder there) or choose **Start scan without saving**.
- Keep the scan folder if you need the records: SoleCopy keeps deletion records only until the next scan.
- If Documents is inside OneDrive, SoleCopy warns you once. Files marked online-only still work, but keep the folder on this PC if you want it always available.
- To switch deleting off, go to Settings > Deleting Files and turn off **Allow deleting files**.

## Logs
Settings > Diagnostics > **Open Logs Folder** (also in `%LOCALAPPDATA%\com.innovizta.solecopy\logs`). If you contact support, turn on **Enable Diagnostic Logging**, repeat the problem, then click **Export Diagnostic Logs** and send the ZIP.

## Updating
Install the new SoleCopy version over the old one. Settings, saved results and the licence are kept.

If this PC had the earlier **ClearVault CA** test version, installing SoleCopy replaces it, but its activation and results do not carry over: activate SoleCopy with your SoleCopy licence key (it starts with `SC-`). The old ClearVault CA data can be deleted (see the table below).

## Uninstall: what stays and how to remove it
Uninstall from Windows Settings > Apps > SoleCopy > Uninstall (on Windows Server 2016: Control Panel > Programs and Features). Uninstalling removes the program but leaves your data behind on purpose. Some of it lists the paths of files from your scans, so if the PC is being passed to someone else or disposed of, remove it as below.

| What | Where | Holds | Remove? |
|---|---|---|---|
| Scan data | `%LOCALAPPDATA%\com.innovizta.solecopy` | The last scan's results database (`snapshot.sqlite3`, which lists the path of every duplicate found), `settings.json`, `logs`, and the program's browser cache | Delete the folder to remove all file paths and settings. |
| Licence and trial | `%ProgramData%\SoleCopy` | Your licence and trial count | Keep it if you reinstall, so SoleCopy stays activated. Deleting it means you must activate again. |
| Licence mirror | Registry key `HKEY_CURRENT_USER\Software\SoleCopy` | A copy of the trial count | Keep it with the folder above. Remove only on a PC you are giving away. |
| Old ClearVault CA data (only if that test version was used) | `%LOCALAPPDATA%\com.innovizta.clearvault-ca`, `%ProgramData%\ClearVaultCA`, registry key `HKEY_CURRENT_USER\Software\ClearVaultCA` | Results, settings and licence of the old test version | Not used by SoleCopy. Delete them. |
| Reports | `Documents\SoleCopy Reports` | `Scan result.xlsx`, `Summary report.pdf` and `Deletion log.csv` for each scan | Your records, so they are kept. Delete the folder if you do not need them. |

To open the first folder, press Windows + R, type `%LOCALAPPDATA%\com.innovizta.solecopy` and press Enter. Do the same with `%ProgramData%\SoleCopy`.
