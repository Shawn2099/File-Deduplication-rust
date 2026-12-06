//! Built-in protected locations that scans skip (production plan WP2.A, sections 4.1 and 4.7).
//! Phase 2 resolves them at run time on every selected volume ([`resolve_protections`]); the
//! fixed `C:` list below is the prototype fallback the engine still uses until WP2.D swaps it.

use domain::AppSettings;
use std::path::{Path, PathBuf};

/// Why a location is skipped. Drives the Select Locations badge and the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProtectionReason {
    /// System or installed-application location (Windows, Program Files, Recycle Bin, ...),
    /// ClearVault's own data folder, and the user's custom excluded folders.
    Protected,
    /// A cloud sync root (OneDrive, ...). Excluded even with protection off.
    Cloud,
    /// Per-profile application data (`AppData\Local\Programs`, `WindowsApps`).
    AppData,
}

/// Why protections could not be resolved. Callers must refuse to scan on any of these.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProtectionError {
    /// A known folder, registry value or volume could not be read; the text is for the log.
    #[error("cannot resolve protected locations: {0}")]
    Unresolved(String),
    /// A platform call (known folder, registry, volume) failed.
    #[error("cannot resolve protected locations: {0}")]
    Platform(#[from] platform::PlatformError),
    /// Contract stub (WP2.0) until WP2.A lands.
    #[error("protection resolution is not implemented yet")]
    NotImplemented,
}

/// The protected path prefixes of one scan, resolved at run time on every selected volume.
///
/// Matching (WP2.A) is by path component, case-insensitive, after normalising `\\?\`
/// prefixes and trailing dots and spaces, so `C:\Windows` covers `C:\windows\x` but not
/// `C:\WindowsApps2`. There is deliberately no public "empty" constructor: an empty set would
/// let a scan read system folders, so the only ways to get one are [`resolve_protections`]
/// and [`ProtectionSet::from_entries`] (for the resolver itself and tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectionSet {
    entries: Vec<(PathBuf, ProtectionReason)>,
}

impl ProtectionSet {
    /// Builds a set from already-resolved prefixes. Owner: WP2.A.
    pub fn from_entries(entries: Vec<(PathBuf, ProtectionReason)>) -> Self {
        Self { entries }
    }

    /// The resolved prefixes with their reasons, for `get_default_exclusions` and for the
    /// engine's excluded-paths list.
    pub fn entries(&self) -> &[(PathBuf, ProtectionReason)] {
        &self.entries
    }

    /// The reason `path` is protected, or `None` when it is outside every prefix.
    /// If several prefixes match, `Cloud` wins, then `Protected`, then `AppData`.
    ///
    /// Stub rule (fail closed): until WP2.A implements matching this reports every path as
    /// `Protected`. Owner: WP2.A.
    pub fn classify(&self, _path: &Path) -> Option<ProtectionReason> {
        Some(ProtectionReason::Protected)
    }

    /// True when `path` must not be scanned or shown: `classify(path).is_some()`. Applied to
    /// every result row after the scan as well as passed to the engine. Stub: always true.
    pub fn is_excluded(&self, path: &Path) -> bool {
        self.classify(path).is_some()
    }
}

/// Resolves every protected location for a scan over `volumes` (the roots of the selected
/// drives, used to find per-volume folders and other Windows installs).
///
/// Includes (plan 4.1): the Windows directory and any directory holding `System32\config`,
/// the per-volume list, Program Files/ProgramData, per-profile `AppData\Local\Programs` and
/// `WindowsApps`, cloud sync roots (always), `own_data_dir` (always) and
/// `settings.custom_excluded_folders`. Built-in system/app entries are omitted only when
/// `settings.built_in_protections_enabled` is false **and** the HKLM `ProtectionOff` flag is
/// set (plan 4.7). Any failure to resolve returns `Err`: fail closed, never a partial set.
/// The stub always fails. Owner: WP2.A.
pub fn resolve_protections(
    _volumes: &[PathBuf],
    _settings: &AppSettings,
    _own_data_dir: &Path,
) -> Result<ProtectionSet, ProtectionError> {
    Err(ProtectionError::NotImplemented)
}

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
