# Installing ClearVault CA

## Requirements
- Windows 10 (version 1607 or later), Windows 11, or Windows Server 2016 or later, 64-bit.
- 2 CPU cores and 4 GB RAM minimum (8 GB recommended for large drives).
- About 300 MB of disk space during install. No internet connection is needed.

## Install
1. Download `ClearVault-CA_<version>_x64.msi`.
2. Double-click it.
3. Windows may show **"Windows protected your PC"**. The installer is not code-signed yet, so Windows does not recognise the publisher. Click **More info**, then **Run anyway**.
4. Approve the administrator prompt and follow the installer.
5. If the PC does not have Microsoft Edge WebView2, the installer adds it automatically (offline, nothing is downloaded).
6. Start **ClearVault CA** from the Start menu or the desktop shortcut.

## Trial
The trial allows 2 scans. Each trial scan shows up to 50 duplicate groups. To keep using the app, buy a licence and activate it (Menu → Licence Management → Activate Licence: save the request file, email it to support@innoviztatechnologies.com, then import the reply).

## Deleting duplicate files
You can delete ticked duplicate copies from the results. At least one copy of each file is always kept.
- Moving files to the Recycle Bin works as it does in Explorer. If that drive's Recycle Bin is full, Windows removes its oldest items to make room.
- Each scan has its own folder, `Documents\ClearVault Reports\Scan <date> <time>`. It holds `Scan result.xlsx` (written when the scan finishes), `Deletion log.csv` (after you delete) and `Summary report.pdf` (when you click Create Report). You can change the parent folder in Settings.
- Keep the scan folder if you need the records: ClearVault keeps deletion records only until the next scan.
- Folders from older versions in `%LOCALAPPDATA%\com.innovizta.clearvault-ca\deletion-records` are left as they were.
- If Documents is inside OneDrive, ClearVault warns you once. Files marked online-only still work, but keep the folder on this PC if you want it always available.
- To switch deleting off, go to Settings > Deleting Files and turn off **Allow deleting files**.

## Updating
Install the new version over the old one. Settings, saved results and the trial or licence are kept.

## Uninstall
Windows Settings → Apps → ClearVault CA → Uninstall (on Windows Server 2016: Control Panel → Programs and Features).

## Beta builds
Beta builds (version 0.9.x) are the real product given to early users. A licence activated on a beta build stays valid after updating to 1.0. Please report problems with a screenshot and, if possible, a diagnostic log ZIP (Settings → Diagnostics → turn on Enable Diagnostic Logging, repeat the problem, then Export Diagnostic Logs).
