//! Drive discovery: `GetLogicalDrives`, `GetDriveTypeW`, the `IOCTL_STORAGE_QUERY_PROPERTY` bus
//! type (USB counts as removable even when it reports "fixed") and `GetDiskFreeSpaceExW`
//! (WP2.C, plan section 4.4).
//!
//! Every probe runs with `SEM_FAILCRITICALERRORS` set for the calling thread, so an empty card
//! reader or a stale mapping gives an error instead of an "insert a disk" dialog. A
//! disconnected network drive can still block inside Windows for a while; callers probe off
//! the UI thread and give up after a deadline (`core_engine::drives`).

use crate::Result;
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
    /// SD card (reader on the SD bus).
    Sd,
    /// MultiMediaCard.
    Mmc,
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

/// Roots (`C:\`) of every logical drive from `GetLogicalDrives`, in letter order.
pub fn logical_drives() -> Result<Vec<PathBuf>> {
    imp::logical_drives()
}

/// `GetDriveTypeW` for a drive root.
pub fn drive_type(root: &Path) -> Result<DriveType> {
    imp::drive_type(root)
}

/// Bus type of the disk behind a drive root. A USB disk that reports as `Fixed` is still
/// treated as removable by `core_engine::drives`. `Err` or `Unknown` is treated as "not
/// USB" only for the kind label, never for safety decisions.
pub fn bus_type(root: &Path) -> Result<BusType> {
    imp::bus_type(root)
}

/// Total and free bytes; `Err` for a drive with no media or one that is locked (shown as
/// unavailable, not selectable).
pub fn disk_space(root: &Path) -> Result<DiskSpace> {
    imp::disk_space(root)
}

/// Volume label (may be empty); `Err` when the volume cannot be read.
pub fn volume_label(root: &Path) -> Result<String> {
    imp::volume_label(root)
}

/// Volume serial number of a drive root (part of the licence machine ID).
pub fn volume_serial(root: &Path) -> Result<u32> {
    imp::volume_serial(root)
}

#[cfg(windows)]
mod imp {
    use super::{BusType, DiskSpace, DriveType};
    use crate::{PlatformError, Result};
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Diagnostics::Debug::{
        SetThreadErrorMode, SEM_FAILCRITICALERRORS, THREAD_ERROR_MODE,
    };
    use windows::Win32::System::Ioctl::{
        PropertyStandardQuery, StorageDeviceProperty, IOCTL_STORAGE_QUERY_PROPERTY,
        STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    /// Sets `SEM_FAILCRITICALERRORS` for this thread and restores the old mode on drop.
    struct ErrorModeGuard(THREAD_ERROR_MODE);

    impl ErrorModeGuard {
        fn new() -> Self {
            let mut old = THREAD_ERROR_MODE(0);
            // SAFETY: `old` is a valid out pointer for the duration of the call.
            let _ = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, Some(&mut old)) };
            Self(old)
        }
    }

    impl Drop for ErrorModeGuard {
        fn drop(&mut self) {
            // SAFETY: restores the mode this guard saved.
            let _ = unsafe { SetThreadErrorMode(self.0, None) };
        }
    }

    fn os_err(api: &'static str, e: &windows::core::Error) -> PlatformError {
        PlatformError::Os {
            api,
            code: e.code().0 as u32,
        }
    }

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }

    /// `C:\` form of a root, whatever the caller passed (`C:`, `C:\`, `\\?\C:\`).
    fn drive_letter(root: &Path) -> Result<char> {
        let s = root.to_string_lossy();
        let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
        let mut chars = s.chars();
        match (chars.next(), chars.next()) {
            (Some(c), Some(':')) if c.is_ascii_alphabetic() => Ok(c.to_ascii_uppercase()),
            _ => Err(PlatformError::NotFound),
        }
    }

    fn root_wide(root: &Path) -> Result<Vec<u16>> {
        let c = drive_letter(root)?;
        Ok(format!("{c}:\\").encode_utf16().chain(Some(0)).collect())
    }

    pub fn logical_drives() -> Result<Vec<PathBuf>> {
        // SAFETY: no arguments; returns a bitmask.
        let mask = unsafe { GetLogicalDrives() };
        if mask == 0 {
            return Err(PlatformError::Os {
                api: "GetLogicalDrives",
                code: 0,
            });
        }
        Ok((0..26u8)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| PathBuf::from(format!("{}:\\", (b'A' + i) as char)))
            .collect())
    }

    pub fn drive_type(root: &Path) -> Result<DriveType> {
        let w = root_wide(root)?;
        let _g = ErrorModeGuard::new();
        // SAFETY: `w` is NUL-terminated and outlives the call.
        let t = unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) };
        Ok(match t {
            1 => DriveType::NoRootDir,
            2 => DriveType::Removable,
            3 => DriveType::Fixed,
            4 => DriveType::Remote,
            5 => DriveType::CdRom,
            6 => DriveType::RamDisk,
            _ => DriveType::Unknown,
        })
    }

    pub fn bus_type(root: &Path) -> Result<BusType> {
        let letter = drive_letter(root)?;
        let path = wide(std::ffi::OsStr::new(&format!(r"\\.\{letter}:")));
        let _g = ErrorModeGuard::new();
        // SAFETY: `path` is NUL-terminated; zero access only queries metadata.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .map_err(|e| os_err("CreateFileW", &e))?;
        let result = query_bus(handle);
        // SAFETY: `handle` was returned by CreateFileW above and is closed once.
        let _ = unsafe { CloseHandle(handle) };
        result
    }

    fn query_bus(handle: HANDLE) -> Result<BusType> {
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceProperty,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        // The descriptor is followed by variable-length strings; 1 KiB is ample and 8-byte
        // aligned through the u64 backing store.
        let mut buf = [0u64; 128];
        let mut returned = 0u32;
        // SAFETY: input and output buffers are valid for the sizes passed.
        unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(&query as *const _ as *const c_void),
                std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                Some(buf.as_mut_ptr() as *mut c_void),
                std::mem::size_of_val(&buf) as u32,
                Some(&mut returned),
                None,
            )
        }
        .map_err(|e| os_err("DeviceIoControl", &e))?;
        if (returned as usize) < std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
            return Err(PlatformError::Os {
                api: "DeviceIoControl",
                code: 0,
            });
        }
        // SAFETY: the buffer is 8-byte aligned and the driver filled at least the descriptor.
        let desc = unsafe { &*(buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR) };
        Ok(match desc.BusType.0 {
            7 => BusType::Usb,
            0xC => BusType::Sd,
            0xD => BusType::Mmc,
            0xB => BusType::Sata,
            0x11 => BusType::Nvme,
            0 => BusType::Unknown,
            _ => BusType::Other,
        })
    }

    pub fn disk_space(root: &Path) -> Result<DiskSpace> {
        let w = root_wide(root)?;
        let _g = ErrorModeGuard::new();
        let (mut free, mut total) = (0u64, 0u64);
        // SAFETY: `w` is NUL-terminated; out pointers are valid locals.
        unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut total), None) }
            .map_err(|e| os_err("GetDiskFreeSpaceExW", &e))?;
        Ok(DiskSpace {
            total_bytes: total,
            free_bytes: free,
        })
    }

    pub fn volume_label(root: &Path) -> Result<String> {
        let w = root_wide(root)?;
        let _g = ErrorModeGuard::new();
        let mut name = [0u16; 261];
        // SAFETY: `w` is NUL-terminated; `name` is a valid buffer of the stated length.
        unsafe {
            GetVolumeInformationW(PCWSTR(w.as_ptr()), Some(&mut name), None, None, None, None)
        }
        .map_err(|e| os_err("GetVolumeInformationW", &e))?;
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        Ok(String::from_utf16_lossy(&name[..len]).trim().to_string())
    }

    pub fn volume_serial(root: &Path) -> Result<u32> {
        let w = root_wide(root)?;
        let _g = ErrorModeGuard::new();
        let mut serial = 0u32;
        // SAFETY: `w` is NUL-terminated; `serial` is a valid out pointer for the call.
        unsafe {
            GetVolumeInformationW(
                PCWSTR(w.as_ptr()),
                None,
                Some(&mut serial),
                None,
                None,
                None,
            )
        }
        .map_err(|e| os_err("GetVolumeInformationW", &e))?;
        Ok(serial)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{BusType, DiskSpace, DriveType};
    use crate::{PlatformError, Result};
    use std::path::{Path, PathBuf};

    pub fn logical_drives() -> Result<Vec<PathBuf>> {
        Err(PlatformError::Unsupported)
    }
    pub fn drive_type(_: &Path) -> Result<DriveType> {
        Err(PlatformError::Unsupported)
    }
    pub fn bus_type(_: &Path) -> Result<BusType> {
        Err(PlatformError::Unsupported)
    }
    pub fn disk_space(_: &Path) -> Result<DiskSpace> {
        Err(PlatformError::Unsupported)
    }
    pub fn volume_label(_: &Path) -> Result<String> {
        Err(PlatformError::Unsupported)
    }
    pub fn volume_serial(_: &Path) -> Result<u32> {
        Err(PlatformError::Unsupported)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn system_drive_is_listed_fixed_with_space() {
        let drives = logical_drives().expect("drives");
        let c = PathBuf::from(r"C:\");
        assert!(drives.contains(&c));
        assert_eq!(drive_type(&c).unwrap(), DriveType::Fixed);
        let s = disk_space(&c).unwrap();
        assert!(s.total_bytes > 0 && s.free_bytes <= s.total_bytes);
        assert!(volume_label(&c).is_ok());
        assert!(volume_serial(&c).is_ok());
        // Bus type is best effort (needs a handle on the volume); it must not panic.
        let _ = bus_type(&c);
    }

    #[test]
    fn rejects_non_drive_roots() {
        assert!(drive_type(Path::new(r"\\server\share")).is_err());
    }
}
