//! Explorer integration: reveal a file with `SHParseDisplayName` + `SHOpenFolderAndSelectItems`
//! (falling back to opening the parent folder) and open a file with `ShellExecuteExW("open")`;
//! long paths go through `\\?\` (WP1.D, plan section 4.6).
//!
//! Both calls run on a short-lived thread with COM initialised (apartment threaded), so they are
//! safe to call from any thread, and neither spawns `explorer.exe` or builds a command string.

use std::ffi::OsStr;
use std::fmt;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::GetLastError;
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteExW, SEE_MASK_FLAG_NO_UI,
    SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Extensions that run code, install software or load code: the user must confirm first.
/// Plan 4.6 list plus the prototype's blocked list.
const RISKY_EXTENSIONS: &[&str] = &[
    "exe",
    "msi",
    "bat",
    "cmd",
    "ps1",
    "vbs",
    "js",
    "lnk",
    "scr",
    "com",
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
    "dotm",
    "xlam",
    "xltm",
    "ppam",
    "potm",
    "ppsm",
    "sldm",
    "xlsb",
    "xll",
    "py",
    "pyw",
    "pyz",
    "pyzw",
    "ps1xml",
    "ps2",
    "ps2xml",
    "psc1",
    "psc2",
    "psm1",
    "psd1",
    "sct",
    "wsc",
    "ws",
    "gadget",
    "application",
    "jnlp",
    "appref-ms",
    "settingcontent-ms",
    "diagcab",
    "ocx",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "dot",
    "xlt",
    "xla",
    "xlm",
    "ppa",
    "wll",
    "ade",
    "adp",
    "mde",
    "bas",
    "vb",
    "mst",
    "msu",
    "shs",
    "shb",
    "theme",
    "themepack",
    "library-ms",
    "search-ms",
    "iqy",
    "xbap",
    "xnk",
    "ins",
    "isp",
    "job",
    "rgs",
    "vsmacros",
    "drv",
    "appinstaller",
    "msh",
    "msh1",
    "msh2",
    "mshxml",
    "msh1xml",
    "msh2xml",
];

const MAX_PATH: usize = 260;

/// Why a shell call failed, with a user-facing message that never contains a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellError {
    /// The file (and, for reveal, its folder) no longer exists.
    NotFound,
    /// No program is set to open this file type.
    NoAssociation,
    /// Windows refused access.
    AccessDenied,
    /// Anything else, with the raw code for logs.
    Failed(i32),
}

impl fmt::Display for ShellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotFound => "This file may have been moved or deleted since the scan.",
            Self::NoAssociation => "No program is set to open this type of file.",
            Self::AccessDenied => "Windows did not allow access to this file.",
            Self::Failed(_) => "Could not open this file.",
        })
    }
}

impl std::error::Error for ShellError {}

fn file_name(path: &Path) -> &OsStr {
    path.file_name().unwrap_or_default()
}

/// True when the path ends in `.` or a space, or when the file name contains `:`.
/// Windows strips trailing dots and spaces, so `foo.exe.` would still launch `foo.exe`, and
/// `name:stream` addresses an NTFS alternate data stream; such paths are refused outright and
/// can never be confirmed.
pub fn is_blocked(path: &Path) -> bool {
    let trailing = matches!(
        path.as_os_str().encode_wide().last(),
        Some(c) if c == u16::from(b'.') || c == u16::from(b' ')
    );
    trailing || file_name(path).encode_wide().any(|c| c == u16::from(b':'))
}

/// The lower-cased text after the last dot of the file name (so `.exe` alone counts).
fn extension_lower(path: &Path) -> Option<String> {
    let name = file_name(path).to_string_lossy();
    let (_, ext) = name.rsplit_once('.')?;
    Some(ext.to_ascii_lowercase())
}

/// True for executables, scripts, shortcuts, installers and macro documents: ask before opening.
/// Only the last extension counts, so `report.pdf.exe` is risky and `report.exe.pdf` is not.
/// Blocked paths ([`is_blocked`]) are not confirmable and are reported separately.
pub fn needs_confirmation(path: &Path) -> bool {
    extension_lower(path).is_some_and(|e| RISKY_EXTENSIONS.contains(&e.as_str()))
}

/// The lower-cased extension for naming the file type in a message, e.g. "exe".
pub fn file_type(path: &Path) -> Option<String> {
    extension_lower(path).filter(|e| !e.is_empty())
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn is_long(p: &Path) -> bool {
    p.as_os_str().len() >= MAX_PATH
}

/// `\\?\C:\...` or `\\?\UNC\server\share\...` form of an absolute path; other paths unchanged.
fn extended(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if s.starts_with(r"\\?\") {
        p.to_path_buf()
    } else if let Some(unc) = s.strip_prefix(r"\\") {
        PathBuf::from(format!(r"\\?\UNC\{unc}"))
    } else if p.is_absolute() {
        PathBuf::from(format!(r"\\?\{s}"))
    } else {
        p.to_path_buf()
    }
}

/// Runs `f` on a fresh thread with COM initialised, uninitialising it on exit.
fn on_com_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    std::thread::Builder::new()
        .name("shell-com".into())
        .spawn(move || {
            // SAFETY: balanced with CoUninitialize below when initialisation succeeded.
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let out = f();
            if init.is_ok() {
                // SAFETY: matches the successful CoInitializeEx on this thread.
                unsafe { CoUninitialize() };
            }
            out
        })
        .ok()?
        .join()
        .ok()
}

/// Owns a PIDL from `SHParseDisplayName` and frees it with `CoTaskMemFree`.
struct Pidl(*mut ITEMIDLIST);

impl Drop for Pidl {
    fn drop(&mut self) {
        // SAFETY: allocated by the shell with the COM task allocator.
        unsafe { CoTaskMemFree(Some(self.0.cast_const().cast())) };
    }
}

/// Opens Explorer with `path` selected. Must run on a COM thread.
fn select_in_explorer(path: &Path) -> bool {
    let w = wide(path);
    let mut raw: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `w` is NUL terminated and outlives the call; `raw` receives an owned PIDL.
    let parsed = unsafe { SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut raw, 0, None) };
    if parsed.is_err() || raw.is_null() {
        return false;
    }
    let pidl = Pidl(raw);
    // With no child items the PIDL is the item itself and Explorer selects it in its folder.
    // SAFETY: the PIDL is valid until `pidl` drops.
    unsafe { SHOpenFolderAndSelectItems(pidl.0, None, 0) }.is_ok()
}

/// Maps a `ShellExecuteEx` failure code (legacy `SE_ERR_*` value from `hInstApp`, or a Win32
/// error from `GetLastError`) to a [`ShellError`].
fn map_exec_code(code: isize) -> ShellError {
    match code {
        2 | 3 => ShellError::NotFound,
        5 => ShellError::AccessDenied,
        // SE_ERR_ASSOCINCOMPLETE (27), SE_ERR_NOASSOC (31), ERROR_NO_ASSOCIATION (1155)
        27 | 31 | 1155 => ShellError::NoAssociation,
        other => ShellError::Failed(other as i32),
    }
}

/// Runs the "open" verb with `ShellExecuteExW`. `SEE_MASK_NOASYNC` makes the call finish the
/// verb on this thread before returning, so the short-lived COM thread cannot exit while the
/// shell is still working; `SEE_MASK_FLAG_NO_UI` stops the shell showing its own error boxes
/// (errors come back as codes and are mapped to friendly messages instead).
fn shell_open(path: &Path) -> Result<(), ShellError> {
    let w = wide(path);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: PCWSTR(w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` is fully initialised, and the strings it points to are NUL terminated
    // and outlive the call.
    let result = unsafe { ShellExecuteExW(&mut info) };
    if result.is_ok() {
        return Ok(());
    }
    // On failure `hInstApp` holds a legacy SE_ERR_* code (<= 32) when the shell set one;
    // otherwise fall back to the thread's last Win32 error.
    let legacy = info.hInstApp.0 as isize;
    let code = if (1..=32).contains(&legacy) {
        legacy
    } else {
        // SAFETY: reads the calling thread's last-error value.
        unsafe { GetLastError() }.0 as isize
    };
    Err(map_exec_code(code))
}

/// Opens `path` with its default program (`ShellExecuteW`, verb "open"). The caller is
/// responsible for the confirmation policy ([`is_blocked`], [`needs_confirmation`]).
pub fn open(path: &Path) -> Result<(), ShellError> {
    let path = path.to_path_buf();
    on_com_thread(move || {
        let first = shell_open(&path);
        match first {
            Err(ShellError::NotFound | ShellError::Failed(_)) if is_long(&path) => {
                shell_open(&extended(&path)).or(first)
            }
            other => other,
        }
    })
    .unwrap_or(Err(ShellError::Failed(-1)))
}

/// Shows `path` selected in Explorer. If the file is gone but its folder exists, opens the
/// folder instead; if neither exists, returns [`ShellError::NotFound`]. Long paths try the
/// plain form, then `\\?\`, then the parent folder.
pub fn reveal(path: &Path) -> Result<(), ShellError> {
    let path = path.to_path_buf();
    on_com_thread(move || {
        if path.symlink_metadata().is_ok() {
            if select_in_explorer(&path) {
                return Ok(());
            }
            if is_long(&path) && select_in_explorer(&extended(&path)) {
                return Ok(());
            }
        }
        match path.parent() {
            Some(parent) if parent.is_dir() => shell_open(parent)
                .or_else(|_| shell_open(&extended(parent)))
                .map_err(|_| ShellError::Failed(0)),
            _ => Err(ShellError::NotFound),
        }
    })
    .unwrap_or(Err(ShellError::Failed(-1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nc(s: &str) -> bool {
        needs_confirmation(Path::new(s))
    }

    #[test]
    fn risky_types_need_confirmation_case_insensitively() {
        for f in [
            "a.EXE", "b.bat", "c.Lnk", "d.js", "e.ps1", "f.msi", "g.CMD", "h.vbs", "i.scr",
            "j.com", "k.hta", "l.wsf", "m.dll", "n.sys", "o.docm", "p.XLSM", "q.pptm", "r.url",
        ] {
            assert!(nc(f), "{f}");
            assert!(nc(&format!(r"C:\dir.x\{f}")), "{f}");
        }
    }

    #[test]
    fn ordinary_files_do_not() {
        for f in [
            "report.pdf",
            "noext",
            "a.txt",
            "photo.JPG",
            "x.docx",
            r"C:\a.exe\b",
            "report.exe.pdf",
            "trailingdot",
        ] {
            assert!(!nc(f), "{f}");
        }
    }

    #[test]
    fn double_extensions_use_the_last_one() {
        assert!(nc("report.pdf.exe"));
        assert!(nc("invoice.docx.LNK"));
        assert!(!nc("setup.exe.txt"));
    }

    #[test]
    fn dotfile_named_like_an_extension_counts() {
        assert!(nc(r"C:\x\.exe"));
    }

    #[test]
    fn trailing_dot_or_space_is_blocked_not_confirmable() {
        for f in [
            "foo.exe.",
            "foo.exe ",
            "foo.txt.",
            "foo.txt ",
            r"C:\a\b.bat. ",
        ] {
            assert!(is_blocked(Path::new(f)), "{f:?}");
        }
        for f in ["foo.exe", "foo.txt", r"C:\a b\c", ""] {
            assert!(!is_blocked(Path::new(f)), "{f:?}");
        }
    }

    #[test]
    fn alternate_data_streams_are_blocked() {
        for f in [
            r"C:\a\report.pdf:evil.exe",
            r"C:\a\b.txt:stream:$DATA",
            "x.exe:y",
            r"C:\a\:hidden",
        ] {
            assert!(is_blocked(Path::new(f)), "{f:?}");
        }
        // A drive letter is not a stream on the file itself.
        for f in [r"C:\a\b.txt", r"C:\x\b.exe"] {
            assert!(!is_blocked(Path::new(f)), "{f:?}");
        }
    }

    #[test]
    fn extended_risky_types_need_confirmation() {
        for f in [
            "a.dotm",
            "a.xlam",
            "a.xltm",
            "a.ppam",
            "a.potm",
            "a.ppsm",
            "a.sldm",
            "a.xlsb",
            "a.xll",
            "a.py",
            "a.pyw",
            "a.ps1xml",
            "a.psm1",
            "a.psd1",
            "a.sct",
            "a.wsc",
            "a.ws",
            "a.gadget",
            "a.application",
            "a.jnlp",
            "a.appref-ms",
            "a.settingcontent-ms",
            "a.diagcab",
            "a.ocx",
            "a.ISO",
            "a.img",
            "a.vhd",
            "a.vhdx",
            "a.cpl",
            "a.msc",
        ] {
            assert!(nc(f), "{f}");
        }
    }

    #[test]
    fn exec_codes_map_to_friendly_errors() {
        assert_eq!(map_exec_code(2), ShellError::NotFound);
        assert_eq!(map_exec_code(3), ShellError::NotFound);
        assert_eq!(map_exec_code(5), ShellError::AccessDenied);
        assert_eq!(map_exec_code(31), ShellError::NoAssociation);
        assert_eq!(map_exec_code(1155), ShellError::NoAssociation);
        assert_eq!(map_exec_code(8), ShellError::Failed(8));
    }

    #[test]
    fn file_type_names_the_extension() {
        assert_eq!(file_type(Path::new("A.Exe")).as_deref(), Some("exe"));
        assert_eq!(file_type(Path::new("noext")), None);
        assert_eq!(file_type(Path::new("trailing.")), None);
    }

    #[test]
    fn extended_paths() {
        assert_eq!(extended(Path::new(r"C:\a\b")), PathBuf::from(r"\\?\C:\a\b"));
        assert_eq!(
            extended(Path::new(r"\\srv\share\f")),
            PathBuf::from(r"\\?\UNC\srv\share\f")
        );
        assert_eq!(extended(Path::new(r"\\?\C:\a")), PathBuf::from(r"\\?\C:\a"));
    }

    #[test]
    fn missing_paths_report_not_found() {
        let p = Path::new(r"C:\definitely\not\here\x.txt");
        assert_eq!(reveal(p), Err(ShellError::NotFound));
        assert_eq!(open(p), Err(ShellError::NotFound));
    }
}
