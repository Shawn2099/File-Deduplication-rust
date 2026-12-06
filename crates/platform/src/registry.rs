//! Registry access: the `Fonts` key, cloud `SyncRootManager` roots, `MachineGuid`, and the
//! ClearVault flags under `HKLM\SOFTWARE\Innovizta\ClearVaultCA` (WP2.A, WP2.F, Phase 7).

use crate::{PlatformError, Result};
use std::path::PathBuf;

/// Reads a `REG_DWORD` under `HKEY_LOCAL_MACHINE\<subkey>`. `Ok(None)` when the key or value
/// does not exist; `Err` when it exists but cannot be read. Owner: WP2.A (used by WP2.F for
/// the `ProtectionOff` flag).
pub fn read_hklm_dword(_subkey: &str, _value: &str) -> Result<Option<u32>> {
    Err(PlatformError::NotImplemented("registry::read_hklm_dword"))
}

/// Reads a `REG_SZ` under `HKEY_LOCAL_MACHINE\<subkey>`; same contract as
/// [`read_hklm_dword`]. Owner: WP2.A.
pub fn read_hklm_string(_subkey: &str, _value: &str) -> Result<Option<String>> {
    Err(PlatformError::NotImplemented("registry::read_hklm_string"))
}

/// Writes a `REG_DWORD` under `HKEY_LOCAL_MACHINE\<subkey>`; needs an elevated process.
/// Owner: WP2.F.
pub fn write_hklm_dword(_subkey: &str, _value: &str, _data: u32) -> Result<()> {
    Err(PlatformError::NotImplemented("registry::write_hklm_dword"))
}

/// Every `UserSyncRoots` value under
/// `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager` (OneDrive,
/// Dropbox, ...), as folder paths. An empty list is a valid answer (no cloud client);
/// an unreadable key is `Err` (fail closed). Owner: WP2.A.
pub fn user_sync_roots() -> Result<Vec<PathBuf>> {
    Err(PlatformError::NotImplemented("registry::user_sync_roots"))
}
