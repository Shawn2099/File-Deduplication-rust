//! Explorer integration: reveal a file with `SHParseDisplayName` + `SHOpenFolderAndSelectItems`
//! (falling back to opening the parent folder) and open a file with `ShellExecuteW("open")`;
//! long paths go through `\\?\` (WP1.D, plan section 4.6).
