//! Drive listing for the Select Locations page (plan section 4.4).
//!
//! Drives come from `platform::drives` (`GetLogicalDrives`, `GetDriveTypeW`, the storage bus
//! type, `GetDiskFreeSpaceExW`). CD-ROM and RAM disks are hidden. A drive that cannot be read
//! (no media, locked, disconnected network share) is listed with `available: false` and
//! `selectable: false`. Network and removable drives are never preselected. A USB disk that
//! Windows calls "fixed" is reported as removable with `usb: true`.

use domain::{DomainError, DomainResult, DriveInfo, DriveKind};
use platform::drives::{self, BusType, DriveType};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long the whole listing waits for slow drives (a disconnected network share can block
/// inside Windows for tens of seconds). Drives that miss it are listed as unavailable.
const PROBE_DEADLINE: Duration = Duration::from_secs(4);

/// What Windows reported for one drive; the input of [`classify`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DriveProbe {
    pub drive_type: DriveType,
    pub bus: Option<BusType>,
    /// The volume could be read now (`GetDiskFreeSpaceExW` succeeded).
    pub available: bool,
    pub total_bytes: u64,
    pub label: String,
}

/// The decision for one drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DriveClass {
    pub kind: DriveKind,
    pub usb: bool,
    pub selectable: bool,
    pub preselected: bool,
}

/// Pure classification. `None` means hidden (CD-ROM, RAM disk, no such root).
pub(crate) fn classify(p: &DriveProbe) -> Option<DriveClass> {
    let usb = p.bus == Some(BusType::Usb);
    let removable_bus = matches!(p.bus, Some(BusType::Usb | BusType::Sd | BusType::Mmc));
    let kind = match p.drive_type {
        DriveType::CdRom | DriveType::RamDisk | DriveType::NoRootDir | DriveType::Unknown => {
            return None;
        }
        DriveType::Remote => DriveKind::Network,
        DriveType::Removable => DriveKind::Removable,
        DriveType::Fixed if removable_bus => DriveKind::Removable,
        DriveType::Fixed => DriveKind::Internal,
    };
    Some(DriveClass {
        kind,
        usb: usb && kind != DriveKind::Network,
        selectable: p.available,
        preselected: p.available && kind == DriveKind::Internal && !looks_like_system_partition(p),
    })
}

/// Labels of partitions that hold boot or recovery data, not user files.
const SYSTEM_LABELS: [&str; 4] = ["Recovery", "System Reserved", "SYSTEM", "EFI"];
/// Drives smaller than this are not preselected (recovery and boot partitions).
const MIN_PRESELECT_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// A drive that is probably a recovery or boot partition: tiny, or labelled like one. It
/// stays listed and selectable; it is just not ticked for the user. An unreadable drive
/// (size 0) is not selectable anyway.
fn looks_like_system_partition(p: &DriveProbe) -> bool {
    p.total_bytes < MIN_PRESELECT_BYTES
        || SYSTEM_LABELS
            .iter()
            .any(|l| p.label.trim().eq_ignore_ascii_case(l))
}

struct Probed {
    probe: DriveProbe,
    total_bytes: u64,
    free_bytes: u64,
    label: String,
}

fn probe_drive(root: &Path, drive_type: DriveType) -> Probed {
    // A network share has no local disk to ask for a bus type.
    let bus = (drive_type != DriveType::Remote)
        .then(|| drives::bus_type(root).ok())
        .flatten();
    let space = drives::disk_space(root).ok();
    let label = if space.is_some() {
        drives::volume_label(root).unwrap_or_default()
    } else {
        String::new()
    };
    Probed {
        probe: DriveProbe {
            drive_type,
            bus,
            available: space.is_some(),
            total_bytes: space.map_or(0, |s| s.total_bytes),
            label: label.clone(),
        },
        total_bytes: space.map_or(0, |s| s.total_bytes),
        free_bytes: space.map_or(0, |s| s.free_bytes),
        label,
    }
}

/// Lists the drives of this computer, sorted by letter. Blocking: call it off the UI thread
/// (the `list_drives` command already uses `spawn_blocking`).
pub fn list_drives() -> DomainResult<Vec<DriveInfo>> {
    let roots = drives::logical_drives()
        .map_err(|e| DomainError::ScanFailed(format!("Cannot list drives: {e}")))?;

    // Probe each visible drive on its own thread so one stuck share cannot hold up the rest.
    let (tx, rx) = mpsc::channel::<(usize, Probed)>();
    let mut pending: Vec<(usize, PathBuf, DriveType)> = Vec::new();
    for root in roots {
        let Ok(dt) = drives::drive_type(&root) else {
            continue;
        };
        // Hidden types are never probed (no spin-up of optical drives).
        let hidden = DriveProbe {
            drive_type: dt,
            bus: None,
            available: false,
            total_bytes: 0,
            label: String::new(),
        };
        if classify(&hidden).is_none() {
            continue;
        }
        let idx = pending.len();
        let (r, t) = (root.clone(), tx.clone());
        let spawned = std::thread::Builder::new()
            .name("drive-probe".into())
            .spawn(move || {
                let _ = t.send((idx, probe_drive(&r, dt)));
            });
        if spawned.is_err() {
            return Err(DomainError::ScanFailed("Cannot list drives".into()));
        }
        pending.push((idx, root, dt));
    }
    drop(tx);

    let mut results: Vec<Option<Probed>> = pending.iter().map(|_| None).collect();
    let deadline = Instant::now() + PROBE_DEADLINE;
    let mut remaining = pending.len();
    while remaining > 0 {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok((idx, p)) => {
                results[idx] = Some(p);
                remaining -= 1;
            }
            Err(_) => break, // timed out or all senders gone
        }
    }

    let mut out = Vec::new();
    for ((_, root, dt), res) in pending.into_iter().zip(results) {
        let p = res.unwrap_or(Probed {
            probe: DriveProbe {
                drive_type: dt,
                bus: None,
                available: false,
                total_bytes: 0,
                label: String::new(),
            },
            total_bytes: 0,
            free_bytes: 0,
            label: String::new(),
        });
        let Some(class) = classify(&p.probe) else {
            continue;
        };
        out.push(DriveInfo {
            id: drive_id(&root),
            label: p.label,
            kind: class.kind,
            available: p.probe.available,
            selectable: class.selectable,
            usb: class.usb,
            preselected: class.preselected,
            total_bytes: p.total_bytes,
            free_bytes: p.free_bytes,
            root,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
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

    fn probe(drive_type: DriveType, bus: Option<BusType>, available: bool) -> DriveProbe {
        DriveProbe {
            drive_type,
            bus,
            available,
            total_bytes: 500 * 1024 * 1024 * 1024,
            label: "Data".into(),
        }
    }

    fn class(drive_type: DriveType, bus: Option<BusType>, available: bool) -> Option<DriveClass> {
        classify(&probe(drive_type, bus, available))
    }

    #[test]
    fn cdrom_ramdisk_and_missing_roots_are_hidden() {
        for t in [
            DriveType::CdRom,
            DriveType::RamDisk,
            DriveType::NoRootDir,
            DriveType::Unknown,
        ] {
            assert_eq!(class(t, None, true), None, "{t:?}");
        }
    }

    #[test]
    fn internal_fixed_drive_is_preselected() {
        let c = class(DriveType::Fixed, Some(BusType::Nvme), true).unwrap();
        assert_eq!(c.kind, DriveKind::Internal);
        assert!(c.selectable && c.preselected && !c.usb);
        let c = class(DriveType::Fixed, None, true).unwrap();
        assert_eq!(c.kind, DriveKind::Internal);
    }

    #[test]
    fn small_or_system_labelled_drives_are_listed_but_not_preselected() {
        let mut p = probe(DriveType::Fixed, None, true);
        p.total_bytes = 500 * 1024 * 1024;
        let c = classify(&p).unwrap();
        assert!(c.selectable && !c.preselected);
        for label in ["Recovery", "System Reserved", "system", "EFI"] {
            let mut p = probe(DriveType::Fixed, None, true);
            p.label = label.into();
            let c = classify(&p).unwrap();
            assert!(c.selectable && !c.preselected, "{label}");
        }
    }

    #[test]
    fn usb_disk_reporting_fixed_is_removable() {
        let c = class(DriveType::Fixed, Some(BusType::Usb), true).unwrap();
        assert_eq!(c.kind, DriveKind::Removable);
        assert!(c.usb && c.selectable && !c.preselected);
    }

    #[test]
    fn sd_and_mmc_fixed_are_removable_but_not_usb() {
        for b in [BusType::Sd, BusType::Mmc] {
            let c = class(DriveType::Fixed, Some(b), true).unwrap();
            assert_eq!(c.kind, DriveKind::Removable);
            assert!(!c.usb && !c.preselected);
        }
    }

    #[test]
    fn removable_type_is_removable_and_never_preselected() {
        let c = class(DriveType::Removable, None, true).unwrap();
        assert_eq!(c.kind, DriveKind::Removable);
        assert!(!c.preselected && c.selectable);
        let c = class(DriveType::Removable, Some(BusType::Usb), true).unwrap();
        assert!(c.usb);
    }

    #[test]
    fn network_is_shown_but_not_preselected() {
        let c = class(DriveType::Remote, None, true).unwrap();
        assert_eq!(c.kind, DriveKind::Network);
        assert!(c.selectable && !c.preselected && !c.usb);
    }

    #[test]
    fn unavailable_drives_are_listed_but_not_selectable() {
        for t in [DriveType::Fixed, DriveType::Removable, DriveType::Remote] {
            let c = class(t, None, false).unwrap();
            assert!(!c.selectable && !c.preselected, "{t:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn live_system_drive_is_available_and_internal() {
        let drives = list_drives().expect("list_drives should succeed");
        let c = drives
            .iter()
            .find(|d| d.id == "C")
            .expect("C: should be listed");
        assert!(c.available && c.selectable && c.preselected);
        assert_eq!(c.kind, DriveKind::Internal);
        assert!(c.total_bytes > 0);
        let ids: Vec<_> = drives.iter().map(|d| d.id.clone()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted);
        for d in &drives {
            assert!(d.selectable <= d.available);
            assert!(!d.preselected || d.kind == DriveKind::Internal);
        }
    }

    #[test]
    fn drive_id_strips_separator_and_colon() {
        assert_eq!(drive_id(Path::new(r"C:\")), "C");
        assert_eq!(drive_id(Path::new("D:")), "D");
    }
}
