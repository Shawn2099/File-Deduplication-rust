# SoleCopy 1.0 release notes

Installer: `SoleCopy_1.0.0_x64_en-US.msi`. See [INSTALL.md](INSTALL.md).

## What SoleCopy 1.0 does
SoleCopy finds exact duplicate files on your PC, on USB drives and on network drives, and helps you clean them up safely. It works offline.
- **Scans.** Choose drives and folders. SoleCopy skips Windows system folders, installed programs, the Recycle Bin and cloud sync folders. Scanning never changes your files.
- **Results.** See each group of duplicates with full paths, sizes and the number of extra copies. Search, sort and filter. Results from your previous scan are kept.
- **Delete with your say-so.** Tick the copies you want to remove and confirm. They go to the Recycle Bin where Windows allows it, or are deleted permanently after you confirm. At least one copy of every file is always kept.
- **Reports.** `Scan result.xlsx` is written when a scan finishes. **Create Report** makes a one-page `Summary report.pdf`. `Deletion log.csv` records every deletion. All are saved in `Documents\SoleCopy Reports`.
- **Trial and licence.** The trial allows 2 scans, each showing the first 50 duplicate groups. A lifetime licence is activated offline with a text code or a file.
- **Settings.** Scan protections, scan speed (Low, Balanced, High), diagnostic logging, and your own excluded folders.

## What is new in 1.0
- **Activation by code.** Copy a request code, email it, and paste the activation code you get back. Files still work too.
- **Better search.** Search by part of a file name, a whole folder name, a folder sequence such as `Clients\2023`, or a pasted folder path (including Explorer's "Copy as path"). Each group shows why it matched.
- **Faster results.** Opening or closing a group no longer redraws the whole list, and search is quicker on large scans.
- **Moved or deleted files.** A file found missing during a delete leaves the results, and totals update.
- **Simpler summary report.** One plain page: key numbers first, then what was deleted, then where the full lists are.
- **Clearer messages.** Report errors, delete progress (with a time-left estimate), stopping and continuing a delete, and the permanent-delete warning are clearer. The number of groups is called **Duplicate groups** everywhere.
- **Buy and licence information.** **Contact Us to Purchase** shows the email address with a Copy button. About shows the Licence Agreement.
- **Right-click menu.** Right-click a file path for **Show in Windows Explorer** and **Copy Full Path**. Double-clicking a path opens Explorer.
- **Network drives.** Duplicates on network shares and mapped drives can be deleted (permanently, with a warning). Searching a mapped-drive path such as `Z:\Clients` finds the files on the share.
- **Scan speed change.** Changing Low, Balanced or High asks to restart SoleCopy, so the new speed is used straight away.

## Known limitations
- The installer is not code-signed yet. Windows shows "Windows protected your PC". Click **More info**, then **Run anyway**.
- Files on network drives cannot go to the Recycle Bin, so SoleCopy deletes them permanently after you tick the warning.
- A read-only file is skipped and never deleted. Remove the read-only setting in Windows first if you want it gone.
- Activation codes are long (about 400 and 700 characters). Copy and paste them rather than typing.
