//! Path resolution: `GetFinalPathNameByHandleW` to resolve `subst` and mapped drives, and
//! conversion between the `\\?\` access form and the normal on-screen form (WP2.B).

use crate::{PlatformError, Result};
use std::path::{Path, PathBuf};

/// Resolves `path` through `GetFinalPathNameByHandleW` (opens a metadata handle only), so a
/// `subst` or mapped-drive alias gives the real location. Returned in normal on-screen form
/// (no `\\?\`). `Err` when the path cannot be opened. Owner: WP2.B.
pub fn final_path(_path: &Path) -> Result<PathBuf> {
    Err(PlatformError::NotImplemented("paths::final_path"))
}

/// True when `path` is a reparse point (junction, symlink, mount point) that scans must not
/// follow. `Err` when its attributes cannot be read (callers treat that as "do not follow").
/// Owner: WP2.B.
pub fn is_reparse_point(_path: &Path) -> Result<bool> {
    Err(PlatformError::NotImplemented("paths::is_reparse_point"))
}

/// The `\\?\` (or `\\?\UNC\`) extended-length form used to open files; the input is made
/// absolute first. Owner: WP2.B.
pub fn to_access_form(_path: &Path) -> Result<PathBuf> {
    Err(PlatformError::NotImplemented("paths::to_access_form"))
}

/// The normal on-screen form of a path, with any `\\?\` prefix removed. Owner: WP2.B.
pub fn to_display_form(_path: &Path) -> Result<PathBuf> {
    Err(PlatformError::NotImplemented("paths::to_display_form"))
}
