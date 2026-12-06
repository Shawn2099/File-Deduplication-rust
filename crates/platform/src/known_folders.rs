//! Well-known folders through `SHGetKnownFolderPath` (Windows, Program Files, ProgramData,
//! per-profile folders) used to resolve protected locations at run time (WP2.A, plan 4.1).

use crate::{registry, PlatformError, Result};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_ProgramData, FOLDERID_ProgramFiles,
    FOLDERID_ProgramFilesX86, FOLDERID_Windows, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

/// The well-known folders protection resolution needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KnownFolder {
    /// `FOLDERID_Windows` (`C:\Windows`).
    Windows,
    /// `FOLDERID_ProgramFiles`.
    ProgramFiles,
    /// `FOLDERID_ProgramFilesX86`.
    ProgramFilesX86,
    /// `FOLDERID_ProgramData`.
    ProgramData,
    /// `FOLDERID_Profile` of the current user.
    Profile,
    /// `FOLDERID_LocalAppData` of the current user.
    LocalAppData,
}

/// Path of a known folder via `SHGetKnownFolderPath`, in normal (not `\\?\`) form.
///
/// Fail closed: callers must treat `Err` as "protections cannot be resolved" and refuse to
/// scan. Owner: WP2.A.
pub fn get(folder: KnownFolder) -> Result<PathBuf> {
    let id = match folder {
        KnownFolder::Windows => &FOLDERID_Windows,
        KnownFolder::ProgramFiles => &FOLDERID_ProgramFiles,
        KnownFolder::ProgramFilesX86 => &FOLDERID_ProgramFilesX86,
        KnownFolder::ProgramData => &FOLDERID_ProgramData,
        KnownFolder::Profile => &FOLDERID_Profile,
        KnownFolder::LocalAppData => &FOLDERID_LocalAppData,
    };
    // SAFETY: `id` points to a static GUID; on success the returned buffer is NUL-terminated
    // and owned by us until `CoTaskMemFree`.
    unsafe {
        let pwstr =
            SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(|e| PlatformError::Os {
                api: "SHGetKnownFolderPath",
                code: e.code().0 as u32,
            })?;
        let path = PathBuf::from(OsString::from_wide(pwstr.as_wide()));
        CoTaskMemFree(Some(pwstr.as_ptr().cast_const().cast()));
        if path.as_os_str().is_empty() {
            return Err(PlatformError::NotFound);
        }
        Ok(path)
    }
}

const PROFILE_LIST: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList";

/// Profile folders of every user on this computer: the `ProfileImagePath` of each entry in
/// the `ProfileList` registry key, plus the current user's profile, so per-profile
/// protections cover other users too. Duplicates (case-insensitive) are removed. A missing
/// `ProfileList` key or an unreadable entry is `Err` (fail closed). Owner: WP2.A.
pub fn user_profiles() -> Result<Vec<PathBuf>> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut push = |p: PathBuf| {
        if seen.insert(p.to_string_lossy().to_uppercase()) {
            out.push(p);
        }
    };
    push(get(KnownFolder::Profile)?);
    let sids = registry::hklm_subkeys(PROFILE_LIST)?;
    if sids.is_empty() {
        return Err(PlatformError::NotFound);
    }
    for sid in sids {
        let raw =
            registry::read_hklm_string(&format!(r"{PROFILE_LIST}\{sid}"), "ProfileImagePath")?;
        if let Some(raw) = raw {
            let path = PathBuf::from(expand_env(&raw)?);
            if path.is_absolute() {
                push(path);
            }
        }
    }
    Ok(out)
}

/// Expands `%NAME%` references; an unknown variable is an error (fail closed).
fn expand_env(raw: &str) -> Result<String> {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                let value = std::env::var(name).map_err(|_| PlatformError::NotFound)?;
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_folders_resolve() {
        let windows = get(KnownFolder::Windows).unwrap();
        assert!(windows.join("System32").is_dir());
        assert!(get(KnownFolder::ProgramFiles).unwrap().is_dir());
        assert!(get(KnownFolder::ProgramData).unwrap().is_dir());
        assert!(get(KnownFolder::LocalAppData).unwrap().is_dir());
        assert!(get(KnownFolder::ProgramFilesX86).is_ok());
    }

    #[test]
    fn profiles_include_current_user() {
        let me = get(KnownFolder::Profile).unwrap();
        let all = user_profiles().unwrap();
        assert!(all.iter().any(|p| p
            .to_string_lossy()
            .eq_ignore_ascii_case(&me.to_string_lossy())));
    }

    #[test]
    fn env_expansion() {
        std::env::set_var("CVCA_TEST_X", r"D:\Users");
        assert_eq!(expand_env(r"%CVCA_TEST_X%\bob").unwrap(), r"D:\Users\bob");
        assert!(expand_env(r"%CVCA_NOPE_NOPE%\bob").is_err());
        assert_eq!(expand_env("50%").unwrap(), "50%");
    }
}
