//! Drive discovery: `GetLogicalDrives`, `GetDriveTypeW`, the `IOCTL_STORAGE_QUERY_PROPERTY` bus
//! type (USB counts as removable even when it reports "fixed") and `GetDiskFreeSpaceExW`
//! (WP2.C, plan section 4.4).

use crate::{PlatformError, Result};
use std::path::{Path, PathBuf};

/// `GetDriveTypeW` result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveType {
    Unknown,
    /// The root does not exist.
    NoRootDir,
    Removable,
    Fixed,
    Remote,
    CdRom,
    RamDisk,
}

/// Storage bus from `IOCTL_STORAGE_QUERY_PROPERTY`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusType {
    Usb,
    Sata,
    Nvme,
    Other,
    Unknown,
}

/// Free and total bytes of a volume (`GetDiskFreeSpaceExW`, the caller's quota view).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskSpace {
    pub total_bytes: u64,
    pub free_bytes: u64,
}

/// Roots (`C:\`) of every logical drive from `GetLogicalDrives`. Owner: WP2.C.
pub fn logical_drives() -> Result<Vec<PathBuf>> {
    Err(PlatformError::NotImplemented("drives::logical_drives"))
}

/// `GetDriveTypeW` for a drive root. Owner: WP2.C.
pub fn drive_type(_root: &Path) -> Result<DriveType> {
    Err(PlatformError::NotImplemented("drives::drive_type"))
}

/// Bus type of the disk behind a drive root. A USB disk that reports as `Fixed` is still
/// treated as removable by `core_engine::drives`. `Err` or `Unknown` is treated as "not
/// USB" only for the kind label, never for safety decisions. Owner: WP2.C.
pub fn bus_type(_root: &Path) -> Result<BusType> {
    Err(PlatformError::NotImplemented("drives::bus_type"))
}

/// Total and free bytes; `Err` for a drive with no media or one that is locked (shown as
/// unavailable, not selectable). Owner: WP2.C.
pub fn disk_space(_root: &Path) -> Result<DiskSpace> {
    Err(PlatformError::NotImplemented("drives::disk_space"))
}
