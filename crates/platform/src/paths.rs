//! Path resolution: `GetFinalPathNameByHandleW` to resolve `subst` and mapped drives, and
//! conversion between the `\\?\` access form and the normal on-screen form (WP2.B).

use crate::{PlatformError, Result};
use std::path::{Path, PathBuf};

const EXTENDED_PREFIX: &str = r"\\?\";
const EXTENDED_UNC_PREFIX: &str = r"\\?\UNC\";

/// The `\\?\` (or `\\?\UNC\`) extended-length form used to open files; the input is made
/// absolute first (so `/` becomes `\`, `.` and `..` are resolved and, as Win32 does, trailing
/// dots and spaces are dropped). A path already in `\\?\` form is returned unchanged.
pub fn to_access_form(path: &Path) -> Result<PathBuf> {
    let text = path.to_string_lossy();
    if text.starts_with(EXTENDED_PREFIX) || text.starts_with(r"\\.\") {
        return Ok(path.to_path_buf());
    }
    let abs = std::path::absolute(path).map_err(|e| PlatformError::Os {
        api: "absolute",
        code: e.raw_os_error().unwrap_or(0) as u32,
    })?;
    let text = abs.to_string_lossy();
    if text.starts_with(EXTENDED_PREFIX) {
        return Ok(abs);
    }
    if let Some(rest) = text.strip_prefix(r"\\") {
        if rest.is_empty() {
            return Err(PlatformError::NotFound);
        }
        return Ok(PathBuf::from(format!("{EXTENDED_UNC_PREFIX}{rest}")));
    }
    let bytes = text.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        return Ok(PathBuf::from(format!("{EXTENDED_PREFIX}{text}")));
    }
    // Not a drive or UNC path: there is no safe extended form.
    Err(PlatformError::NotFound)
}

/// The normal on-screen form of a path, with any `\\?\` prefix removed (`\\?\UNC\s\x` becomes
/// `\\s\x`). Other paths are returned unchanged.
pub fn to_display_form(path: &Path) -> Result<PathBuf> {
    let text = path.to_string_lossy();
    if let Some(rest) = strip_prefix_ci(&text, EXTENDED_UNC_PREFIX) {
        return Ok(PathBuf::from(format!(r"\\{rest}")));
    }
    if let Some(rest) = strip_prefix_ci(&text, EXTENDED_PREFIX) {
        // `\\?\Volume{guid}\..` has no drive letter; leave it rather than invent a form.
        let b = rest.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            return Ok(PathBuf::from(rest));
        }
        return Ok(path.to_path_buf());
    }
    Ok(path.to_path_buf())
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

/// Resolves `path` through `GetFinalPathNameByHandleW` (opens a metadata handle only, no
/// access rights, all sharing allowed), so a `subst` or mapped-drive alias, a junction or a
/// symlink gives the real location. Returned in normal on-screen form (no `\\?\`). `Err`
/// when the path cannot be opened: `NotFound` for a missing item, `Os` otherwise.
#[cfg(windows)]
pub fn final_path(path: &Path) -> Result<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetFinalPathNameByHandleW, FILE_FLAG_BACKUP_SEMANTICS, FILE_NAME_NORMALIZED,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GETFINALPATHNAMEBYHANDLE_FLAGS,
        OPEN_EXISTING, VOLUME_NAME_DOS,
    };

    let access = to_access_form(path)?;
    let mut wide: Vec<u16> = access.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(PlatformError::NotFound);
    }
    wide.push(0);

    // SAFETY: `wide` is NUL-terminated and outlives the call; no security attributes or
    // template handle are passed.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .map_err(|e| os_error("CreateFileW", &e))?;

    let mut buf = vec![0u16; 1024];
    let result = loop {
        // SAFETY: `handle` is valid until closed below and `buf` is a writable slice.
        let n = unsafe {
            GetFinalPathNameByHandleW(
                handle,
                &mut buf,
                GETFINALPATHNAMEBYHANDLE_FLAGS(FILE_NAME_NORMALIZED.0 | VOLUME_NAME_DOS.0),
            )
        } as usize;
        if n == 0 {
            break Err(os_error(
                "GetFinalPathNameByHandleW",
                &windows::core::Error::from_thread(),
            ));
        }
        if n < buf.len() {
            buf.truncate(n);
            break Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf)));
        }
        // `n` is the required size including the terminator.
        buf = vec![0u16; n + 1];
    };
    // SAFETY: the handle came from CreateFileW above and is closed exactly once.
    let _ = unsafe { CloseHandle(handle) };
    to_display_form(&result?)
}

/// True when `path` is itself a reparse point (junction, symlink, mount point, cloud
/// placeholder) that scans must not follow; the final component is not resolved. `Err` when
/// its attributes cannot be read (callers treat that as "do not follow").
#[cfg(windows)]
pub fn is_reparse_point(path: &Path) -> Result<bool> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT, INVALID_FILE_ATTRIBUTES,
    };

    let access = to_access_form(path)?;
    let mut wide: Vec<u16> = access.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(PlatformError::NotFound);
    }
    wide.push(0);
    // SAFETY: `wide` is NUL-terminated and outlives the call.
    let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    if attrs == INVALID_FILE_ATTRIBUTES {
        return Err(os_error(
            "GetFileAttributesW",
            &windows::core::Error::from_thread(),
        ));
    }
    Ok(attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
}

#[cfg(windows)]
fn os_error(api: &'static str, e: &windows::core::Error) -> PlatformError {
    // Win32 errors come back as 0x8007xxxx HRESULTs; keep the plain Win32 code.
    let raw = e.code().0 as u32;
    let code = if raw >> 16 == 0x8007 {
        raw & 0xFFFF
    } else {
        raw
    };
    // ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_INVALID_NAME, ERROR_BAD_NETPATH.
    if matches!(code, 2 | 3) {
        PlatformError::NotFound
    } else {
        PlatformError::Os { api, code }
    }
}

/// The `\\server\share` that drive `letter` is mapped to, from `WNetGetConnectionW`. It reads
/// the local connection table and opens nothing on the share. `None` for a drive that is not
/// a connected network mapping, or on any error.
#[cfg(windows)]
pub fn mapped_drive_target(letter: char) -> Option<String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::NO_ERROR;
    use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;

    if !letter.is_ascii_alphabetic() {
        return None;
    }
    let local: Vec<u16> = format!("{letter}:").encode_utf16().chain([0]).collect();
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `local` is NUL-terminated; `buf` holds `len` writable units.
    let rc = unsafe {
        WNetGetConnectionW(
            PCWSTR(local.as_ptr()),
            Some(PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
    };
    if rc != NO_ERROR {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0)?;
    let remote = String::from_utf16(&buf[..end]).ok()?;
    remote.starts_with(r"\\").then_some(remote)
}

/// Not available off Windows.
#[cfg(not(windows))]
pub fn mapped_drive_target(_letter: char) -> Option<String> {
    None
}

/// Not available off Windows.
#[cfg(not(windows))]
pub fn final_path(_path: &Path) -> Result<PathBuf> {
    Err(PlatformError::Unsupported)
}

/// Not available off Windows.
#[cfg(not(windows))]
pub fn is_reparse_point(_path: &Path) -> Result<bool> {
    Err(PlatformError::Unsupported)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn local_drive_has_no_mapped_share() {
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let letter = system.chars().next().unwrap_or('C');
        assert_eq!(mapped_drive_target(letter), None);
        assert_eq!(mapped_drive_target('1'), None);
    }

    #[test]
    fn display_form_strips_prefixes() {
        let d = |s: &str| to_display_form(Path::new(s)).unwrap();
        assert_eq!(d(r"\\?\C:\Data\x"), PathBuf::from(r"C:\Data\x"));
        assert_eq!(d(r"\\?\UNC\srv\share\x"), PathBuf::from(r"\\srv\share\x"));
        assert_eq!(d(r"C:\plain"), PathBuf::from(r"C:\plain"));
        assert_eq!(
            d(r"\\?\Volume{1234}\x"),
            PathBuf::from(r"\\?\Volume{1234}\x")
        );
    }

    #[test]
    fn access_form_prefixes_drive_and_unc() {
        let a = |s: &str| to_access_form(Path::new(s)).unwrap();
        assert_eq!(a(r"C:\Data\x"), PathBuf::from(r"\\?\C:\Data\x"));
        assert_eq!(a(r"C:/Data/./x"), PathBuf::from(r"\\?\C:\Data\x"));
        assert_eq!(a(r"\\srv\share\x"), PathBuf::from(r"\\?\UNC\srv\share\x"));
        assert_eq!(a(r"\\?\C:\Data"), PathBuf::from(r"\\?\C:\Data"));
    }

    #[test]
    fn final_path_of_missing_item_is_not_found() {
        let p = std::env::temp_dir().join("solecopy_no_such_dir_b2");
        assert_eq!(final_path(&p), Err(PlatformError::NotFound));
    }

    #[test]
    fn final_path_and_reparse_check_on_a_plain_directory() {
        let dir = std::env::temp_dir();
        let fp = final_path(&dir).unwrap();
        assert!(!fp.to_string_lossy().starts_with(r"\\?\"));
        assert_eq!(is_reparse_point(&dir), Ok(false));
        assert!(is_reparse_point(&dir.join("solecopy_no_such_b2")).is_err());
    }
}
