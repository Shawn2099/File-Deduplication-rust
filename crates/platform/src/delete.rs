//! The only code in the app that removes a user file (delete plan chunk 3, sections 3.1 to 3.4).
//!
//! * Recycling goes through `IFileOperation`, one file per operation, on a single-threaded
//!   COM apartment, with three safety layers: a pre-check ([`bin_check`]), a
//!   `PreDeleteItem` guard, and a check of what Windows reported afterwards.
//! * Permanent deletion goes through `DeleteFileW` and is never cleared, retried or forced.
//!
//! Nothing here logs a path. Callers (chunk 5) decide what may be deleted; this module only
//! does the one file it is given and reports exactly what happened.

use crate::{PlatformError, Result};
use std::path::Path;

/// Longest path, in UTF-16 units, that is deleted. `MAX_PATH` includes the terminator, so a
/// path of 260 or more units is skipped (`SHCreateItemFromParsingName` rejects `\\?\` paths).
pub const MAX_PATH_UNITS: usize = 259;

/// Whether a path is too long to be deleted safely (more than 259 UTF-16 units).
pub fn path_too_long(path: &Path) -> bool {
    utf16_len(path) > MAX_PATH_UNITS
}

#[cfg(windows)]
fn utf16_len(path: &Path) -> usize {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().count()
}

#[cfg(not(windows))]
fn utf16_len(path: &Path) -> usize {
    path.to_string_lossy().encode_utf16().count()
}

/// A full path in the normal Win32 form: `C:\...` or `\\server\share\...`. Relative,
/// drive-relative (`C:x`), rooted-without-drive, verbatim (`\\?\`) and device (`\\.\`) paths
/// are refused.
pub fn normal_absolute(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    if !path.is_absolute() {
        return false;
    }
    matches!(
        path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::UNC(..))
    )
}

/// Whether `root` (from `GetVolumePathNameW`) is a bare drive root such as `C:\`. A volume
/// mounted in a folder (`C:\mnt\vol\`) is not: the drive helpers only look at the letter, so
/// they would describe the host drive instead of the mounted volume.
pub fn is_drive_root(root: &Path) -> bool {
    let s = root.as_os_str().to_string_lossy();
    let b = s.as_bytes();
    b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\'
}

// ---------------------------------------------------------------------------------------
// Layer 1: the Recycle Bin pre-check (section 3.2). Pure decision, fed by Windows reads.
// ---------------------------------------------------------------------------------------

/// Why a file cannot go to the Recycle Bin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoBinReason {
    UsbOrRemovable,
    Network,
    BinOff,
    TooBig,
    /// The bin could not be checked (fail closed).
    Unknown,
}

/// Result of the layer 1 pre-check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinCheck {
    Recycle,
    NoBin(NoBinReason),
}

/// Rule 4a: the file must be at most half of `MaxCapacity` (MiB). A missing or zero cap never
/// fits. u64 arithmetic, so a huge cap cannot overflow.
pub fn size_fits_bin(size: u64, max_capacity_mib: Option<u32>) -> bool {
    match max_capacity_mib {
        Some(cap) if cap > 0 => size <= u64::from(cap) * 1_048_576 / 2,
        _ => false,
    }
}

/// Rule 4b (no bin key yet): the file must be at most 1 % of the volume (rounded down). An
/// unknown or zero total never fits.
pub fn size_fits_no_key(size: u64, volume_total_bytes: Option<u64>) -> bool {
    match volume_total_bytes {
        Some(total) if total > 0 => size <= total / 100,
        _ => false,
    }
}

/// What kind of drive holds the file (`GetDriveTypeW`, or a UNC path).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Remote,
    /// CD-ROM, RAM disk, no root, or unreadable.
    Other,
}

/// Values read from the bin's registry key (it exists).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyFacts {
    pub nuke_on_delete: Option<u32>,
    pub max_capacity_mib: Option<u32>,
}

/// Everything layer 1 reads, so the decision is one pure function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BinFacts {
    pub drive: DriveKind,
    /// `NoRecycleFiles` is 1 in `HKCU` or `HKLM` policies.
    pub policy_off: bool,
    /// `None` means the volume's bin key is absent (not "the bin is off").
    pub key: Option<KeyFacts>,
    /// Read only when the key is absent.
    pub volume_total_bytes: Option<u64>,
}

/// Layer 1 decision, in the order of section 3.2.
pub fn decide_bin(f: &BinFacts, size: u64) -> BinCheck {
    use NoBinReason as R;
    match f.drive {
        DriveKind::Fixed => {}
        DriveKind::Removable => return BinCheck::NoBin(R::UsbOrRemovable),
        DriveKind::Remote => return BinCheck::NoBin(R::Network),
        DriveKind::Other => return BinCheck::NoBin(R::Unknown),
    }
    if f.policy_off {
        return BinCheck::NoBin(R::BinOff);
    }
    match f.key {
        Some(k) => {
            match k.nuke_on_delete {
                Some(0) => {}
                Some(_) => return BinCheck::NoBin(R::BinOff),
                None => return BinCheck::NoBin(R::Unknown),
            }
            match k.max_capacity_mib {
                Some(0) => BinCheck::NoBin(R::BinOff),
                None => BinCheck::NoBin(R::Unknown),
                cap => {
                    if size_fits_bin(size, cap) {
                        BinCheck::Recycle
                    } else {
                        BinCheck::NoBin(R::TooBig)
                    }
                }
            }
        }
        None => {
            if size_fits_no_key(size, f.volume_total_bytes) {
                BinCheck::Recycle
            } else {
                BinCheck::NoBin(R::Unknown)
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// Layer 2 and 3: the guard and the outcome mapping (pure parts).
// ---------------------------------------------------------------------------------------

/// `TSF_DELETE_RECYCLE_IF_POSSIBLE`: the operation intends to recycle.
const TSF_DELETE_RECYCLE_IF_POSSIBLE: u32 = 0x80;

/// Layer 2: `PreDeleteItem` lets the delete go ahead only if the recycle bit is set.
pub fn guard_allows(dw_flags: u32) -> bool {
    dw_flags & TSF_DELETE_RECYCLE_IF_POSSIBLE != 0
}

/// `HRESULT` Windows gives for a file locked by another program.
pub const HR_IN_USE: i32 = 0x8027_0027_u32 as i32;
/// `E_ABORT`, returned by `PerformOperations` when the guard aborted.
const HR_ABORT: i32 = 0x8000_4004_u32 as i32;
const HR_E_FAIL: i32 = 0x8000_4005_u32 as i32;

/// What happened to a recycle request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecycleOutcome {
    /// In the Recycle Bin (`psiNewlyCreated` non-NULL).
    Recycled,
    /// Windows reported success without a bin item: the file is gone. The caller stops the run.
    DeletedPermanentlyByWindows,
    /// The file is gone but Windows never said where it went. The caller stops the run.
    GoneUnconfirmed,
    /// The guard refused (the bin would not be used); the file is kept.
    Refused,
    /// Failed with this HRESULT; the file is still there.
    Failed { hr: i32 },
}

/// What the sink and the operation reported, before mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecycleObservation {
    /// The `PreDeleteItem` guard returned `E_ABORT`.
    pub guard_aborted: bool,
    /// `PostDeleteItem` fired, with its `hrDelete` and whether `psiNewlyCreated` was non-NULL.
    pub post: Option<(i32, bool)>,
    /// `PerformOperations` error, if any.
    pub perform_hr: Option<i32>,
    /// `GetAnyOperationsAborted`.
    pub any_aborted: bool,
    /// The path no longer exists after the operation.
    pub file_gone: bool,
}

/// Layer 3: map what was observed to one outcome (section 3.2 table). A file that is gone
/// without proof of the bin is never reported as a plain failure.
pub fn classify_recycle(o: &RecycleObservation) -> RecycleOutcome {
    if let Some((hr, newly_created)) = o.post {
        if hr >= 0 {
            return if newly_created {
                RecycleOutcome::Recycled
            } else {
                RecycleOutcome::DeletedPermanentlyByWindows
            };
        }
        return if o.file_gone {
            RecycleOutcome::GoneUnconfirmed
        } else if o.guard_aborted {
            // [EXP-S16] E4: after the guard's E_ABORT, PostDeleteItem still fires with
            // hrDelete 0x80004004. The file is kept: a refusal, not a failure.
            RecycleOutcome::Refused
        } else {
            RecycleOutcome::Failed { hr }
        };
    }
    if o.file_gone {
        return RecycleOutcome::GoneUnconfirmed;
    }
    if o.guard_aborted || o.perform_hr == Some(HR_ABORT) {
        return RecycleOutcome::Refused;
    }
    let hr = o
        .perform_hr
        .filter(|hr| *hr < 0)
        .unwrap_or(if o.any_aborted { HR_ABORT } else { HR_E_FAIL });
    RecycleOutcome::Failed { hr }
}

/// Plain meaning of a failure code, for the planner's reason codes (section 3.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    InUse,
    AccessDenied,
    Missing,
    DriveUnavailable,
    Other,
}

/// Maps a recycle `hrDelete`. Only `0x80270027` is verified; the `HRESULT_FROM_WIN32` forms
/// of 5, 2 and 3 are unverified (chunk 10 checks them).
pub fn recycle_failure_kind(hr: i32) -> FailureKind {
    if hr == HR_IN_USE {
        return FailureKind::InUse;
    }
    let code = hr as u32;
    if code >> 16 == 0x8007 {
        return permanent_failure_kind(code & 0xFFFF);
    }
    FailureKind::Other
}

/// Maps a Win32 error code from `DeleteFileW` (32 verified; 5 verified for read-only;
/// 2 and 3 documented; drive-gone codes unverified).
pub fn permanent_failure_kind(code: u32) -> FailureKind {
    match code {
        32 => FailureKind::InUse,
        5 => FailureKind::AccessDenied,
        2 | 3 => FailureKind::Missing,
        21 | 53 | 55 | 59 | 67 | 1167 => FailureKind::DriveUnavailable,
        _ => FailureKind::Other,
    }
}

// ---------------------------------------------------------------------------------------
// Public API types.
// ---------------------------------------------------------------------------------------

/// Who a file is, without reading its content (section 3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileIdentity {
    pub volume_serial: u64,
    pub file_id: [u8; 16],
    pub is_reparse_point: bool,
    /// A symbolic link, mount point or any other name-surrogate reparse point
    /// ([`reparse_tag_is_link`]). Other reparse tags are allowed by the plan.
    pub is_link: bool,
    /// The path is a directory (never deleted).
    pub is_directory: bool,
    pub is_read_only: bool,
}

/// Reparse tag bit 29 (`IsReparseTagNameSurrogate`): the point stands for another file system
/// entity. True for symbolic links (0xA000000C), mount points (0xA0000003) and any other
/// name-surrogate tag; false for cloud files, deduplication and WOF tags.
pub fn reparse_tag_is_link(tag: u32) -> bool {
    tag & 0x2000_0000 != 0
}

/// Result of a permanent delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermanentOutcome {
    Deleted,
    Failed { code: u32 },
}

// ---------------------------------------------------------------------------------------
// Windows implementation.
// ---------------------------------------------------------------------------------------

#[cfg(windows)]
pub use win::{account_names, bin_check, delete_permanently, identity, RecycleSession};

#[cfg(not(windows))]
pub use other::{account_names, bin_check, delete_permanently, identity, RecycleSession};

#[cfg(windows)]
mod win {
    use super::*;
    use crate::{drives, registry};
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
    use std::sync::Arc;
    use windows::core::{implement, Ref, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, E_ABORT, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, DeleteFileW, FileAttributeTagInfo, FileIdInfo, GetFileInformationByHandleEx,
        GetVolumeNameForVolumeMountPointW, GetVolumePathNameW, FILE_ATTRIBUTE_TAG_INFO,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IBindCtx, CLSCTX_ALL,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::WindowsProgramming::{GetComputerNameW, GetUserNameW};
    use windows::Win32::UI::Shell::{
        FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
        IShellItem, SHCreateItemFromParsingName, FILEOPERATION_FLAGS,
    };

    /// `FOFX_RECYCLEONDELETE` (0x00080000) + `FOF_NO_UI`, written as its four parts
    /// (`FOF_SILENT` 0x4 | `FOF_NOCONFIRMATION` 0x10 | `FOF_NOERRORUI` 0x400 |
    /// `FOF_NOCONFIRMMKDIR` 0x200). No `FOFX_EARLYFAILURE`, no elevation, no nuke warning.
    const RECYCLE_FLAGS: u32 = 0x0008_0000 | 0x4 | 0x10 | 0x400 | 0x200;
    const _: () = assert!(RECYCLE_FLAGS == 0x0008_0614);

    const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const ERROR_FILENAME_EXCED_RANGE: u32 = 206;
    const ERROR_INVALID_PARAMETER: u32 = 87;

    const BITBUCKET_VOLUME: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
    const POLICIES_EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";

    fn wide_path(path: &Path) -> Option<Vec<u16>> {
        let w: Vec<u16> = path.as_os_str().encode_wide().collect();
        if w.is_empty() || w.contains(&0) {
            return None;
        }
        let mut w = w;
        w.push(0);
        Some(w)
    }

    /// Delete and identity calls only accept a full path in the normal form (drive letter or
    /// UNC): a relative path is never resolved against the process's current folder, and
    /// verbatim or device forms are refused (section 3.3: normal path form only).
    fn usable(path: &Path) -> bool {
        normal_absolute(path) && !path_too_long(path)
    }

    fn win32_code(e: &windows::core::Error) -> u32 {
        let hr = e.code().0 as u32;
        if hr >> 16 == 0x8007 {
            hr & 0xFFFF
        } else {
            hr
        }
    }

    fn os_err(api: &'static str, e: &windows::core::Error) -> PlatformError {
        PlatformError::Os {
            api,
            code: e.code().0 as u32,
        }
    }

    // ---- identity ---------------------------------------------------------------------

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from a successful CreateFileW and is closed once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    /// File identity from an attributes-only handle. The handle is closed before returning.
    pub fn identity(path: &Path) -> Result<FileIdentity> {
        if !usable(path) {
            return Err(PlatformError::Os {
                api: "identity",
                code: ERROR_FILENAME_EXCED_RANGE,
            });
        }
        let w = wide_path(path).ok_or(PlatformError::Os {
            api: "identity",
            code: ERROR_INVALID_PARAMETER,
        })?;
        // SAFETY: `w` is NUL-terminated and outlives the call. Attributes-only access, full
        // sharing, and the reparse point itself is opened (never followed).
        let h = unsafe {
            CreateFileW(
                PCWSTR(w.as_ptr()),
                FILE_READ_ATTRIBUTES.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                // Backup semantics only lets a directory be opened (to say it is one).
                FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        };
        let h = match h {
            Ok(h) => Handle(h),
            Err(e) => {
                return Err(match win32_code(&e) {
                    2 | 3 => PlatformError::NotFound,
                    _ => os_err("CreateFileW", &e),
                })
            }
        };
        let mut id = FILE_ID_INFO::default();
        // SAFETY: `id` is a valid out buffer of exactly the size passed.
        unsafe {
            GetFileInformationByHandleEx(
                h.0,
                FileIdInfo,
                std::ptr::from_mut(&mut id).cast(),
                std::mem::size_of::<FILE_ID_INFO>() as u32,
            )
        }
        .map_err(|e| os_err("GetFileInformationByHandleEx", &e))?;
        let mut tag = FILE_ATTRIBUTE_TAG_INFO::default();
        // SAFETY: as above.
        unsafe {
            GetFileInformationByHandleEx(
                h.0,
                FileAttributeTagInfo,
                std::ptr::from_mut(&mut tag).cast(),
                std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
            )
        }
        .map_err(|e| os_err("GetFileInformationByHandleEx", &e))?;
        let is_reparse_point = tag.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
        Ok(FileIdentity {
            volume_serial: id.VolumeSerialNumber,
            file_id: id.FileId.Identifier,
            is_reparse_point,
            is_link: is_reparse_point && reparse_tag_is_link(tag.ReparseTag),
            is_directory: tag.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0,
            is_read_only: tag.FileAttributes & FILE_ATTRIBUTE_READONLY != 0,
        })
    }

    // ---- layer 1 reads ----------------------------------------------------------------

    fn is_unc(path: &Path) -> bool {
        let s = path.as_os_str().to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            // `\\?\C:\...` is a local path; `\\?\UNC\...` is a share.
            return rest.len() >= 4 && rest[..4].eq_ignore_ascii_case(r"UNC\");
        }
        s.starts_with(r"\\")
    }

    fn volume_root(path: &Path) -> Option<PathBuf> {
        let w = wide_path(path)?;
        let mut buf = [0u16; 261];
        // SAFETY: `w` is NUL-terminated; `buf` is a valid output slice.
        unsafe { GetVolumePathNameW(PCWSTR(w.as_ptr()), &mut buf) }.ok()?;
        let len = buf.iter().position(|&c| c == 0)?;
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
    }

    /// `{GUID}` of the volume that holds `root`.
    fn volume_guid(root: &Path) -> Option<String> {
        let mut r = wide_path(root)?;
        if r.len() >= 2 && r[r.len() - 2] != u16::from(b'\\') {
            r.insert(r.len() - 1, u16::from(b'\\'));
        }
        let mut buf = [0u16; 64];
        // SAFETY: `r` is NUL-terminated; `buf` is a valid output slice.
        unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(r.as_ptr()), &mut buf) }.ok()?;
        let len = buf.iter().position(|&c| c == 0)?;
        let name = String::from_utf16_lossy(&buf[..len]);
        let start = name.find('{')?;
        let end = name.find('}')?;
        (end > start).then(|| name[start..=end].to_string())
    }

    fn drive_kind(root: &Path) -> DriveKind {
        match drives::drive_type(root) {
            Ok(drives::DriveType::Fixed) => DriveKind::Fixed,
            Ok(drives::DriveType::Removable) => DriveKind::Removable,
            Ok(drives::DriveType::Remote) => DriveKind::Remote,
            _ => DriveKind::Other,
        }
    }

    /// Reads the facts for `decide_bin`; `None` when any read fails (fail closed).
    fn read_facts(path: &Path) -> Option<BinFacts> {
        if is_unc(path) {
            return Some(BinFacts {
                drive: DriveKind::Remote,
                policy_off: false,
                key: None,
                volume_total_bytes: None,
            });
        }
        let root = volume_root(path)?;
        // A volume mounted in a folder: drive type and size would come from the host drive
        // letter, so it cannot be checked (fail closed).
        if !is_drive_root(&root) {
            return None;
        }
        let drive = drive_kind(&root);
        if drive != DriveKind::Fixed {
            return Some(BinFacts {
                drive,
                policy_off: false,
                key: None,
                volume_total_bytes: None,
            });
        }
        let guid = volume_guid(&root)?;
        let policy_off = registry::read_hkcu_dword(POLICIES_EXPLORER, "NoRecycleFiles")
            .ok()?
            .unwrap_or(0)
            == 1
            || registry::read_hklm_dword(POLICIES_EXPLORER, "NoRecycleFiles")
                .ok()?
                .unwrap_or(0)
                == 1;
        let key_path = format!(r"{BITBUCKET_VOLUME}\{guid}");
        let key = if registry::hkcu_key_exists(&key_path).ok()? {
            Some(KeyFacts {
                nuke_on_delete: registry::read_hkcu_dword(&key_path, "NukeOnDelete").ok()?,
                max_capacity_mib: registry::read_hkcu_dword(&key_path, "MaxCapacity").ok()?,
            })
        } else {
            None
        };
        let volume_total_bytes = if key.is_none() {
            drives::disk_space(&root).ok().map(|d| d.total_bytes)
        } else {
            None
        };
        Some(BinFacts {
            drive,
            policy_off,
            key,
            volume_total_bytes,
        })
    }

    /// Layer 1. Any failure gives `NoBin(Unknown)`.
    pub fn bin_check(path: &Path, size: u64) -> BinCheck {
        match read_facts(path) {
            Some(f) => decide_bin(&f, size),
            None => BinCheck::NoBin(NoBinReason::Unknown),
        }
    }

    // ---- recycle ----------------------------------------------------------------------

    /// Records what `IFileOperation` tells the sink. Shared with the caller through an `Arc`.
    #[derive(Default)]
    struct SinkState {
        guard_aborted: AtomicBool,
        post_fired: AtomicBool,
        hr_delete: AtomicI32,
        newly_created: AtomicBool,
    }

    #[implement(IFileOperationProgressSink)]
    struct Sink(Arc<SinkState>);

    #[allow(non_snake_case)]
    impl IFileOperationProgressSink_Impl for Sink_Impl {
        fn StartOperations(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: windows::core::HRESULT) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreRenameItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostRenameItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: windows::core::HRESULT,
            _: Ref<IShellItem>,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: windows::core::HRESULT,
            _: Ref<IShellItem>,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: windows::core::HRESULT,
            _: Ref<IShellItem>,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreDeleteItem(&self, dwflags: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
            if guard_allows(dwflags) {
                Ok(())
            } else {
                self.0.guard_aborted.store(true, Ordering::SeqCst);
                Err(E_ABORT.into())
            }
        }
        fn PostDeleteItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            hrdelete: windows::core::HRESULT,
            psinewlycreated: Ref<IShellItem>,
        ) -> windows::core::Result<()> {
            self.0.hr_delete.store(hrdelete.0, Ordering::SeqCst);
            self.0
                .newly_created
                .store(!psinewlycreated.is_null(), Ordering::SeqCst);
            self.0.post_fired.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            _: windows::core::HRESULT,
            _: Ref<IShellItem>,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
    }

    /// A single-threaded COM apartment on the current thread. Not `Send`: it must stay on the
    /// thread that created it, and the thread must not already be in a multithreaded apartment.
    pub struct RecycleSession {
        _not_send: std::marker::PhantomData<*const ()>,
    }

    impl RecycleSession {
        /// `CoInitializeEx(COINIT_APARTMENTTHREADED)`. Any failure (including
        /// `RPC_E_CHANGED_MODE`) means the Recycle Bin is not available: the run must not start.
        pub fn new() -> Result<Self> {
            // SAFETY: plain COM initialisation for this thread; balanced by `Drop`.
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            if hr.is_err() {
                return Err(PlatformError::Os {
                    api: "CoInitializeEx",
                    code: hr.0 as u32,
                });
            }
            Ok(Self {
                _not_send: std::marker::PhantomData,
            })
        }

        /// Moves one file to the Recycle Bin: one `IFileOperation`, flags `0x00080614`, the
        /// guard sink, `PerformOperations`, then `GetAnyOperationsAborted`.
        pub fn recycle(&self, path: &Path) -> RecycleOutcome {
            let fail = |hr: i32| RecycleOutcome::Failed { hr };
            if !usable(path) {
                return fail(HRESULT_INVALID_ARG);
            }
            let Some(w) = wide_path(path) else {
                return fail(HRESULT_INVALID_ARG);
            };
            // SAFETY: standard COM calls on this thread's STA; every pointer passed is a valid
            // local or a NUL-terminated buffer that outlives the call.
            unsafe {
                let op: IFileOperation = match CoCreateInstance(&FileOperation, None, CLSCTX_ALL) {
                    Ok(op) => op,
                    Err(e) => return fail(e.code().0),
                };
                if let Err(e) = op.SetOperationFlags(FILEOPERATION_FLAGS(RECYCLE_FLAGS)) {
                    return fail(e.code().0);
                }
                let item: IShellItem =
                    match SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None::<&IBindCtx>) {
                        Ok(item) => item,
                        Err(e) => return fail(e.code().0),
                    };
                let state = Arc::new(SinkState::default());
                let sink: IFileOperationProgressSink = Sink(Arc::clone(&state)).into();
                if let Err(e) = op.DeleteItem(&item, &sink) {
                    return fail(e.code().0);
                }
                let perform = op.PerformOperations();
                let any_aborted = op.GetAnyOperationsAborted().map(|b| b.as_bool());
                let post = state.post_fired.load(Ordering::SeqCst).then(|| {
                    (
                        state.hr_delete.load(Ordering::SeqCst),
                        state.newly_created.load(Ordering::SeqCst),
                    )
                });
                let obs = RecycleObservation {
                    guard_aborted: state.guard_aborted.load(Ordering::SeqCst),
                    post,
                    perform_hr: perform.err().map(|e| e.code().0),
                    // If the abort flag cannot be read, treat it as aborted (fail closed).
                    any_aborted: any_aborted.unwrap_or(true),
                    file_gone: matches!(
                        std::fs::symlink_metadata(path),
                        Err(ref e) if e.kind() == std::io::ErrorKind::NotFound
                    ),
                };
                classify_recycle(&obs)
            }
        }
    }

    const HRESULT_INVALID_ARG: i32 = 0x8007_0057_u32 as i32;

    impl Drop for RecycleSession {
        fn drop(&mut self) {
            // SAFETY: balances the successful CoInitializeEx in `new` on the same thread.
            unsafe { CoUninitialize() };
        }
    }

    // ---- permanent --------------------------------------------------------------------

    /// `DeleteFileW`, normal path form only. Never clears attributes and never retries.
    pub fn delete_permanently(path: &Path) -> PermanentOutcome {
        if path_too_long(path) {
            return PermanentOutcome::Failed {
                code: ERROR_FILENAME_EXCED_RANGE,
            };
        }
        if !normal_absolute(path) {
            return PermanentOutcome::Failed {
                code: ERROR_INVALID_PARAMETER,
            };
        }
        let Some(w) = wide_path(path) else {
            return PermanentOutcome::Failed {
                code: ERROR_INVALID_PARAMETER,
            };
        };
        // SAFETY: `w` is NUL-terminated and outlives the call.
        match unsafe { DeleteFileW(PCWSTR(w.as_ptr())) } {
            Ok(()) => PermanentOutcome::Deleted,
            Err(e) => PermanentOutcome::Failed {
                code: win32_code(&e),
            },
        }
    }

    // ---- names ------------------------------------------------------------------------

    /// `(Windows user, PC name)`; an empty string where a name cannot be read.
    pub fn account_names() -> (String, String) {
        let mut user = [0u16; 257];
        let mut n = user.len() as u32;
        // SAFETY: `user` holds `n` units.
        let user = if unsafe { GetUserNameW(Some(PWSTR(user.as_mut_ptr())), &mut n) }.is_ok() {
            // `n` includes the terminator.
            String::from_utf16_lossy(&user[..(n as usize).saturating_sub(1)])
        } else {
            String::new()
        };
        let mut pc = [0u16; 64];
        let mut n = pc.len() as u32;
        // SAFETY: `pc` holds `n` units.
        let pc = if unsafe { GetComputerNameW(Some(PWSTR(pc.as_mut_ptr())), &mut n) }.is_ok() {
            // `n` excludes the terminator.
            String::from_utf16_lossy(&pc[..n as usize])
        } else {
            String::new()
        };
        (user, pc)
    }
}

#[cfg(not(windows))]
mod other {
    use super::*;

    pub fn identity(_: &Path) -> Result<FileIdentity> {
        Err(PlatformError::Unsupported)
    }
    pub fn bin_check(_: &Path, _: u64) -> BinCheck {
        BinCheck::NoBin(NoBinReason::Unknown)
    }
    pub struct RecycleSession;
    impl RecycleSession {
        pub fn new() -> Result<Self> {
            Err(PlatformError::Unsupported)
        }
        pub fn recycle(&self, _: &Path) -> RecycleOutcome {
            RecycleOutcome::Failed { hr: 0 }
        }
    }
    pub fn delete_permanently(_: &Path) -> PermanentOutcome {
        PermanentOutcome::Failed { code: 0 }
    }
    pub fn account_names() -> (String, String) {
        (String::new(), String::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn name_surrogate_tags_are_links() {
        assert!(reparse_tag_is_link(0xA000_000C)); // symbolic link
        assert!(reparse_tag_is_link(0xA000_0003)); // mount point / junction
        assert!(reparse_tag_is_link(0x2000_0000)); // any other name surrogate
        assert!(!reparse_tag_is_link(0x9000_001A)); // cloud files
        assert!(!reparse_tag_is_link(0x8000_0017)); // WOF
        assert!(!reparse_tag_is_link(0x8000_0013)); // deduplication
        assert!(!reparse_tag_is_link(0));
    }

    #[test]
    fn size_fits_bin_half_cap_rule() {
        // Cap 10 MiB, as in the size experiment.
        let cap = Some(10);
        assert!(!size_fits_bin(1, None));
        assert!(!size_fits_bin(1, Some(0)));
        assert!(size_fits_bin(5_242_880, cap));
        assert!(!size_fits_bin(5_242_881, cap));
        assert!(!size_fits_bin(10_485_760, cap));
        assert!(size_fits_bin(1 << 30, Some(u32::MAX)));
    }

    #[test]
    fn size_fits_no_key_one_percent_rule() {
        let total = Some(200_000_000);
        assert!(size_fits_no_key(2_000_000, total));
        assert!(!size_fits_no_key(2_000_001, total));
        assert!(!size_fits_no_key(0, None));
        assert!(!size_fits_no_key(0, Some(0)));
        assert!(size_fits_no_key(1, Some(199)));
        assert!(!size_fits_no_key(2, Some(199)));
    }

    fn facts(key: Option<KeyFacts>) -> BinFacts {
        BinFacts {
            drive: DriveKind::Fixed,
            policy_off: false,
            key,
            volume_total_bytes: Some(200_000_000),
        }
    }

    fn key(nuke: Option<u32>, cap: Option<u32>) -> Option<KeyFacts> {
        Some(KeyFacts {
            nuke_on_delete: nuke,
            max_capacity_mib: cap,
        })
    }

    #[test]
    fn decide_bin_key_absent() {
        use BinCheck::*;
        use NoBinReason::*;
        let f = facts(None);
        assert_eq!(decide_bin(&f, 1_000), Recycle);
        assert_eq!(decide_bin(&f, 2_000_000), Recycle);
        assert_eq!(decide_bin(&f, 2_000_001), NoBin(Unknown));
        let mut g = facts(None);
        g.volume_total_bytes = None;
        assert_eq!(decide_bin(&g, 1), NoBin(Unknown));
    }

    #[test]
    fn decide_bin_key_present() {
        use BinCheck::*;
        use NoBinReason::*;
        assert_eq!(
            decide_bin(&facts(key(Some(0), Some(10))), 5_242_880),
            Recycle
        );
        assert_eq!(
            decide_bin(&facts(key(Some(0), Some(10))), 5_242_881),
            NoBin(TooBig)
        );
        assert_eq!(decide_bin(&facts(key(None, Some(10))), 1), NoBin(Unknown));
        assert_eq!(decide_bin(&facts(key(Some(0), None)), 1), NoBin(Unknown));
        assert_eq!(decide_bin(&facts(key(Some(1), Some(10))), 1), NoBin(BinOff));
        assert_eq!(decide_bin(&facts(key(Some(0), Some(0))), 1), NoBin(BinOff));
        let mut p = facts(key(Some(0), Some(10)));
        p.policy_off = true;
        assert_eq!(decide_bin(&p, 1), NoBin(BinOff));
        let mut p = facts(None);
        p.policy_off = true;
        assert_eq!(decide_bin(&p, 1), NoBin(BinOff));
    }

    #[test]
    fn decide_bin_drive_kind_wins_even_when_everything_else_passes() {
        use BinCheck::*;
        use NoBinReason::*;
        let mut f = facts(key(Some(0), Some(1000)));
        f.drive = DriveKind::Removable;
        assert_eq!(decide_bin(&f, 1), NoBin(UsbOrRemovable));
        f.drive = DriveKind::Remote;
        assert_eq!(decide_bin(&f, 1), NoBin(Network));
        f.drive = DriveKind::Other;
        assert_eq!(decide_bin(&f, 1), NoBin(Unknown));
    }

    #[test]
    fn flag_guard() {
        assert!(guard_allows(0x282));
        assert!(!guard_allows(0x202));
        assert!(!guard_allows(0));
    }

    #[test]
    fn path_length_rule() {
        let ok = PathBuf::from(format!(r"C:\{}", "a".repeat(256))); // 259 units
        let long = PathBuf::from(format!(r"C:\{}", "a".repeat(257))); // 260 units
        assert!(!path_too_long(&ok));
        assert!(path_too_long(&long));
    }

    #[cfg(windows)]
    #[test]
    fn normal_form_and_drive_root_rules() {
        assert!(normal_absolute(Path::new(r"C:\a\b.txt")));
        assert!(normal_absolute(Path::new(r"\\server\share\b.txt")));
        assert!(!normal_absolute(Path::new("relative.txt")));
        assert!(!normal_absolute(Path::new(r"C:b.txt")));
        assert!(!normal_absolute(Path::new(r"\b.txt")));
        assert!(!normal_absolute(Path::new(r"\\?\C:\a\b.txt")));
        assert!(!normal_absolute(Path::new(r"\\?\UNC\server\share\b.txt")));
        assert!(!normal_absolute(Path::new(r"\\.\C:\a\b.txt")));
        assert!(is_drive_root(Path::new(r"C:\")));
        assert!(is_drive_root(Path::new(r"d:\")));
        assert!(!is_drive_root(Path::new(r"C:\mnt\vol\")));
        assert!(!is_drive_root(Path::new(r"\\?\Volume{0000}\")));
        assert!(!is_drive_root(Path::new("D:")));
        assert!(!is_drive_root(Path::new(r"\\server\share\")));
    }

    /// A share path never goes to the Recycle Bin (decided from the path alone, no I/O), so
    /// network files always land in the permanent group with the "Network drive" reason.
    #[cfg(windows)]
    #[test]
    fn share_paths_have_no_recycle_bin() {
        for p in [
            r"\\10.10.153.208\SoleCopyTest\Archive\a.txt",
            r"\\?\UNC\srv\share\a.txt",
        ] {
            assert_eq!(
                bin_check(Path::new(p), 1),
                BinCheck::NoBin(NoBinReason::Network),
                "{p}"
            );
        }
    }

    fn obs() -> RecycleObservation {
        RecycleObservation {
            guard_aborted: false,
            post: None,
            perform_hr: None,
            any_aborted: false,
            file_gone: false,
        }
    }

    #[test]
    fn classify_recycle_table() {
        use RecycleOutcome::*;
        // Success hr 0x00270008 with a bin item.
        let o = RecycleObservation {
            post: Some((0x0027_0008, true)),
            file_gone: true,
            ..obs()
        };
        assert_eq!(classify_recycle(&o), Recycled);
        // Success without a bin item: truthfully permanent.
        let o = RecycleObservation {
            post: Some((0x0027_0008, false)),
            file_gone: true,
            ..obs()
        };
        assert_eq!(classify_recycle(&o), DeletedPermanentlyByWindows);
        // Post never fired and the file is gone.
        let o = RecycleObservation {
            file_gone: true,
            ..obs()
        };
        assert_eq!(classify_recycle(&o), GoneUnconfirmed);
        // Guard aborted, file kept.
        let o = RecycleObservation {
            guard_aborted: true,
            perform_hr: Some(HR_ABORT),
            any_aborted: true,
            ..obs()
        };
        assert_eq!(classify_recycle(&o), Refused);
        // Guard aborted and PostDeleteItem still fired with E_ABORT ([EXP-S16] E4): refused.
        let o = RecycleObservation {
            guard_aborted: true,
            post: Some((HR_ABORT, false)),
            perform_hr: Some(HR_ABORT),
            any_aborted: false,
            file_gone: false,
        };
        assert_eq!(classify_recycle(&o), Refused);
        // Locked file: hrDelete 0x80270027, file kept.
        let o = RecycleObservation {
            post: Some((HR_IN_USE, false)),
            perform_hr: Some(HR_IN_USE),
            any_aborted: true,
            ..obs()
        };
        assert_eq!(classify_recycle(&o), Failed { hr: HR_IN_USE });
        // Failure but the file vanished: never a plain failure.
        let o = RecycleObservation {
            post: Some((HR_IN_USE, false)),
            file_gone: true,
            ..obs()
        };
        assert_eq!(classify_recycle(&o), GoneUnconfirmed);
        // Nothing seen at all and the file is kept: a failure, never a success.
        assert_eq!(classify_recycle(&obs()), Failed { hr: HR_E_FAIL });
    }

    #[test]
    fn error_code_mapping() {
        use FailureKind::*;
        assert_eq!(recycle_failure_kind(HR_IN_USE), InUse);
        assert_eq!(recycle_failure_kind(0x8007_0005_u32 as i32), AccessDenied);
        assert_eq!(recycle_failure_kind(0x8007_0002_u32 as i32), Missing);
        assert_eq!(recycle_failure_kind(0x8007_0003_u32 as i32), Missing);
        assert_eq!(recycle_failure_kind(0x8000_4005_u32 as i32), Other);
        assert_eq!(permanent_failure_kind(32), InUse);
        assert_eq!(permanent_failure_kind(5), AccessDenied);
        assert_eq!(permanent_failure_kind(2), Missing);
        assert_eq!(permanent_failure_kind(53), DriveUnavailable);
        assert_eq!(permanent_failure_kind(1), Other);
    }

    #[cfg(windows)]
    #[test]
    fn relative_and_long_paths_are_refused_without_touching_anything() {
        let rel = Path::new("relative.txt");
        assert!(identity(rel).is_err());
        assert_eq!(
            delete_permanently(rel),
            PermanentOutcome::Failed { code: 87 }
        );
        let long = PathBuf::from(format!(r"C:\{}", "a".repeat(300)));
        assert_eq!(
            delete_permanently(&long),
            PermanentOutcome::Failed { code: 206 }
        );
        let s = RecycleSession::new().unwrap();
        assert!(matches!(s.recycle(&long), RecycleOutcome::Failed { .. }));
        assert!(matches!(s.recycle(rel), RecycleOutcome::Failed { .. }));
    }
}
