//! Opening and revealing files in Explorer.
//! WP1.D changes both commands to take `{ file_id, confirmed? }` and use the Shell APIs.

use crate::error::{
    ErrorCode, IpcError, IpcResult, MSG_OPEN_EXPLORER_FAILED, MSG_OPEN_FILE_FAILED,
};

#[tauri::command]
pub fn reveal_file(path: String) -> IpcResult<()> {
    use std::os::windows::process::CommandExt;
    if !std::path::Path::new(&path).exists() {
        return Err(ErrorCode::Missing.into());
    }
    // Explorer needs exactly /select,"<path>" (paths may contain spaces).
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{path}\""))
        .spawn()
        .map(|_| ())
        .map_err(|_| IpcError::internal(MSG_OPEN_EXPLORER_FAILED))
}

const BLOCKED_OPEN_EXTENSIONS: &[&str] = &[
    "exe",
    "bat",
    "cmd",
    "com",
    "msi",
    "ps1",
    "vbs",
    "js",
    "lnk",
    "scr",
    "hta",
    "wsf",
    "wsh",
    "jse",
    "vbe",
    "jar",
    "reg",
    "msc",
    "cpl",
    "pif",
    "scf",
    "url",
    "inf",
    "chm",
    "appx",
    "msix",
    "appxbundle",
    "msixbundle",
    "msp",
    "dll",
    "sys",
    "docm",
    "xlsm",
    "pptm",
];

fn is_blocked_to_open(path: &std::path::Path) -> bool {
    // Windows strips trailing dots/spaces, so "foo.exe." would still launch foo.exe.
    if path
        .to_str()
        .is_some_and(|s| s.ends_with('.') || s.ends_with(' '))
    {
        return true;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| BLOCKED_OPEN_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

#[tauri::command]
pub fn open_file(path: String) -> IpcResult<()> {
    let p = std::path::Path::new(&path);
    if is_blocked_to_open(p) {
        return Err(ErrorCode::Blocked.into());
    }
    if !p.exists() {
        return Err(ErrorCode::Missing.into());
    }
    std::process::Command::new("explorer.exe")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|_| IpcError::internal(MSG_OPEN_FILE_FAILED))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_files_are_not_opened() {
        for f in ["a.EXE", "b.bat", "c.Lnk", "d.js", "e.ps1"] {
            assert!(is_blocked_to_open(std::path::Path::new(f)), "{f}");
        }
        assert!(!is_blocked_to_open(std::path::Path::new("report.pdf")));
        assert!(!is_blocked_to_open(std::path::Path::new("noext")));
    }
}
