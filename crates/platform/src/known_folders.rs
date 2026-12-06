//! Well-known folders through `SHGetKnownFolderPath` (Windows, Program Files, ProgramData,
//! per-profile folders) used to resolve protected locations at run time (WP2.A, plan 4.1).

use crate::{PlatformError, Result};
use std::path::PathBuf;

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
pub fn get(_folder: KnownFolder) -> Result<PathBuf> {
    Err(PlatformError::NotImplemented("known_folders::get"))
}

/// Profile folders of every user on this computer (the children of the profile list in the
/// registry or of `FOLDERID_UserProfiles`), so per-profile protections cover other users too.
/// Owner: WP2.A.
pub fn user_profiles() -> Result<Vec<PathBuf>> {
    Err(PlatformError::NotImplemented(
        "known_folders::user_profiles",
    ))
}
