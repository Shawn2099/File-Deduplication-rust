# SoleCopy 0.9.5 release notes

Installer: `SoleCopy_0.9.5_x64_en-US.msi`. See [INSTALL.md](INSTALL.md).

## What is new
- **New name.** ClearVault CA is now **SoleCopy**. Licence keys now look like `SC-XXXX-XXXX-XXXX-XXXX`. The program is `solecopy.exe`, and reports go to `Documents\SoleCopy Reports` by default.
- **Better search (#23).** Search by part of a file name, a whole folder name, a folder sequence such as `Clients\2023`, or a pasted folder path (including Explorer's "Copy as path"). Each group shows why it matched.
- **Faster results (#24).** Opening or closing a group no longer redraws the whole list. Search is quicker on large scans.
- **Files that were moved or deleted since the scan (#20).** If a file is found missing during a delete run, it leaves the results. A group left with one copy disappears and the totals update. The deletion log still records it as skipped.
- **Simpler Summary report.pdf (#22, #17).** One plain page: key numbers first, then what was deleted, then where the full lists are.
- **Clearer report errors (#7).** If a report cannot be saved, you see a plain message with Try Again. The "choose another folder" message appears only when the folder cannot be reached.
- **Small fixes (#21, #17).** The "Deleting finished" button now says **Open Reports Folder**. The results message no longer covers the footer. Settings text and the Restore dialog are clearer.

## Upgrading from ClearVault CA
Uninstall ClearVault CA first. SoleCopy does not carry over old settings, saved results or licences. A licence issued for ClearVault CA does not work in SoleCopy. You need a new licence.

## Known limitations
- Activation by text code: the app shows a request code (`SCR1-...`) to email, and you paste the activation code (`SCA1-...`) you get back. The request and reply files still work as an alternative. Codes are the same signed data as the files, written as text; they are long (about 400 and 700 characters) so copy and paste them rather than typing.
- The installer is not code-signed. Windows shows "Windows protected your PC". Click **More info**, then **Run anyway**.
- Search matches paths as scanned. A mapped drive (`Z:\Share`) and the same folder as `\server\share` are different text.
- #16 (file dialogs) could not be reproduced and is unchanged.
