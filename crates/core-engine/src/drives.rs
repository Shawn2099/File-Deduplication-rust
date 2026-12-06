//! Drive listing for the Select Locations page.
//!
//! Rough listing via `sysinfo` (Phase 0). Phase 2 (WP2.C) replaces it with
//! `GetLogicalDrives`/`GetDriveTypeW`/bus-type detection (plan section 4.4), which also
//! detects network drives and unavailable media (`available: false`, `selectable: false`) and
//! sets `usb` and reclassifies USB disks as `Removable`.

use domain::{DomainError, DomainResult, DriveInfo, DriveKind};
use std::collections::BTreeSet;
use std::path::Path;
use sysinfo::Disks;

#[cfg(windows)]
fn is_network_drive(root: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    const DRIVE_REMOTE: u32 = 4;
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 string that outlives the call.
    unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr()) == DRIVE_REMOTE }
}

#[cfg(not(windows))]
fn is_network_drive(_root: &Path) -> bool {
    false
}

/// Lists the drives of this computer, sorted by root.
pub fn list_drives() -> DomainResult<Vec<DriveInfo>> {
    let disks = Disks::new_with_refreshed_list()
        .map_err(|e| DomainError::ScanFailed(format!("Cannot list drives: {e}")))?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();

    for disk in disks.iter() {
        let root = disk.mount_point().to_path_buf();
        if !seen.insert(root.clone()) {
            continue;
        }
        let kind = if is_network_drive(&root) {
            DriveKind::Network
        } else if disk.is_removable() {
            DriveKind::Removable
        } else {
            DriveKind::Internal
        };

        out.push(DriveInfo {
            id: drive_id(&root),
            label: disk.name().to_string_lossy().trim().to_string(),
            kind,
            available: true,
            selectable: true,
            usb: false,
            preselected: kind == DriveKind::Internal,
            total_bytes: disk.total_space(),
            free_bytes: disk.available_space(),
            root,
        });
    }

    out.sort_by(|a, b| a.root.cmp(&b.root));
    Ok(out)
}

/// Drive id from a mount point, e.g. `C:\` -> `C`.
pub(crate) fn drive_id(root: &Path) -> String {
    let s = root.to_string_lossy();
    let trimmed = s.trim_end_matches(['\\', '/']);
    trimmed.strip_suffix(':').unwrap_or(trimmed).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_drives_returns_at_least_one_drive() {
        let drives = list_drives().expect("list_drives should succeed");
        assert!(!drives.is_empty());
        for d in &drives {
            assert!(!d.id.is_empty());
            assert_eq!(d.preselected, d.kind == DriveKind::Internal);
        }
    }

    #[test]
    fn drive_id_strips_separator_and_colon() {
        assert_eq!(drive_id(Path::new(r"C:\")), "C");
        assert_eq!(drive_id(Path::new("D:")), "D");
    }
}
