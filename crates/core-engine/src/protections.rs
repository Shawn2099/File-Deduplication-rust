//! Built-in protected locations that scans skip (production plan WP2.A, sections 4.1 and 4.7).
//! Phase 2 resolves them at run time on every selected volume; until then this is the fixed
//! `C:` list from the prototype.

use std::path::PathBuf;

/// Default Windows protected/system exclusions applied when `use_built_in_protections` is true.
pub fn built_in_windows_exclusions() -> Vec<PathBuf> {
    vec![
        PathBuf::from(r"C:\Windows"),
        PathBuf::from(r"C:\Program Files"),
        PathBuf::from(r"C:\Program Files (x86)"),
        PathBuf::from(r"C:\ProgramData"),
        PathBuf::from(r"C:\$Recycle.Bin"),
        PathBuf::from(r"C:\System Volume Information"),
    ]
}

/// Returns standard user-data folders on `C:` when scanning the system drive safely.
pub fn default_c_user_folders() -> Vec<PathBuf> {
    let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return Vec::new();
    };
    [
        "Desktop",
        "Documents",
        "Downloads",
        "Pictures",
        "Videos",
        "Music",
    ]
    .into_iter()
    .map(|sub| profile.join(sub))
    .filter(|p| p.exists())
    .collect()
}
