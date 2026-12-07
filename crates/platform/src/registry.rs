//! Registry access: the `Fonts` key, cloud `SyncRootManager` roots, `MachineGuid`, and the
//! ClearVault flags under `HKLM\SOFTWARE\Innovizta\ClearVaultCA` (WP2.A, WP2.F, Phase 7).

use crate::{PlatformError, Result};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    KEY_SET_VALUE, KEY_WOW64_64KEY, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE,
};

/// `SyncRootManager` (OneDrive, Dropbox, ...) below `HKLM` / `HKCU`.
const SYNC_ROOT_MANAGER: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager";

/// Win32 `ERROR_INVALID_DATA`: a value has an unexpected type.
const INVALID_DATA: u32 = 13;

fn os_err(api: &'static str, code: u32) -> PlatformError {
    PlatformError::Os { api, code }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Every open and create asks for the 64-bit view of the registry (`KEY_WOW64_64KEY`), so a
/// 32-bit build reads and writes the same `HKLM` keys (`ProtectionOff`, `SyncRootManager`,
/// `ProfileList`) as the 64-bit app, the installer and the elevated helper.
///
/// An open registry key, closed on drop.
struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful RegOpenKeyExW and is closed once.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// Opens `hive\subkey` for reading. `Ok(None)` when the key does not exist.
fn open(hive: HKEY, subkey: &str) -> Result<Option<Key>> {
    let name = wide(subkey);
    let mut handle = HKEY::default();
    // SAFETY: `name` is NUL-terminated and outlives the call; `handle` is a valid out pointer.
    let status = unsafe {
        RegOpenKeyExW(
            hive,
            PCWSTR(name.as_ptr()),
            None,
            KEY_READ | KEY_WOW64_64KEY,
            &mut handle,
        )
    };
    match status {
        s if s.0 == 0 => Ok(Some(Key(handle))),
        s if s == ERROR_FILE_NOT_FOUND || s == ERROR_PATH_NOT_FOUND => Ok(None),
        s => Err(os_err("RegOpenKeyExW", s.0)),
    }
}

/// Converts registry string data (UTF-16 bytes, maybe without or with several NULs).
fn string_from_bytes(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&u| u != 0)
        .collect();
    OsString::from_wide(&units).to_string_lossy().into_owned()
}

impl Key {
    /// Raw data and type of a value; `Ok(None)` when the value does not exist.
    fn query(&self, name: &str) -> Result<Option<(REG_VALUE_TYPE, Vec<u8>)>> {
        let wname = wide(name);
        let mut size: u32 = 0;
        let mut kind = REG_VALUE_TYPE::default();
        // SAFETY: size query with a null data pointer; all pointers are valid for the call.
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                PCWSTR(wname.as_ptr()),
                None,
                Some(&mut kind),
                None,
                Some(&mut size),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status.0 != 0 {
            return Err(os_err("RegQueryValueExW", status.0));
        }
        // The value can grow between the two calls; retry a few times.
        for _ in 0..4 {
            let mut buf = vec![0u8; size as usize + 2];
            let mut len = buf.len() as u32;
            // SAFETY: `buf` is valid for `len` bytes.
            let status = unsafe {
                RegQueryValueExW(
                    self.0,
                    PCWSTR(wname.as_ptr()),
                    None,
                    Some(&mut kind),
                    Some(buf.as_mut_ptr()),
                    Some(&mut len),
                )
            };
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(None);
            }
            if status.0 == 234 {
                size = len; // ERROR_MORE_DATA
                continue;
            }
            if status.0 != 0 {
                return Err(os_err("RegQueryValueExW", status.0));
            }
            buf.truncate(len as usize);
            return Ok(Some((kind, buf)));
        }
        Err(os_err("RegQueryValueExW", 234))
    }

    fn string(&self, name: &str) -> Result<Option<String>> {
        match self.query(name)? {
            None => Ok(None),
            Some((kind, data)) if kind == REG_SZ || kind == REG_EXPAND_SZ => {
                Ok(Some(string_from_bytes(&data)))
            }
            Some(_) => Err(os_err("RegQueryValueExW", INVALID_DATA)),
        }
    }

    fn dword(&self, name: &str) -> Result<Option<u32>> {
        match self.query(name)? {
            None => Ok(None),
            Some((kind, data)) if kind == REG_DWORD && data.len() >= 4 => {
                Ok(Some(u32::from_le_bytes([
                    data[0], data[1], data[2], data[3],
                ])))
            }
            Some(_) => Err(os_err("RegQueryValueExW", INVALID_DATA)),
        }
    }

    /// Names of the direct subkeys.
    fn subkeys(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for index in 0u32.. {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            // SAFETY: `buf` holds `len` UTF-16 units; the other arguments are optional.
            let status = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status.0 != 0 {
                return Err(os_err("RegEnumKeyExW", status.0));
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        Ok(out)
    }

    /// Data of every `REG_SZ` / `REG_EXPAND_SZ` value (other types are ignored).
    fn string_values(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for index in 0u32.. {
            let mut name = [0u16; 16_384];
            let mut name_len = name.len() as u32;
            let mut kind = 0u32;
            let mut size = 0u32;
            // SAFETY: first call asks only for the data size.
            let status = unsafe {
                RegEnumValueW(
                    self.0,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    &mut name_len,
                    None,
                    Some(&mut kind),
                    None,
                    Some(&mut size),
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status.0 != 0 {
                return Err(os_err("RegEnumValueW", status.0));
            }
            if kind != REG_SZ.0 && kind != REG_EXPAND_SZ.0 {
                continue;
            }
            let value_name = String::from_utf16_lossy(&name[..name_len as usize]);
            if let Some(text) = self.string(&value_name)? {
                out.push(text);
            }
        }
        Ok(out)
    }
}

/// Reads a `REG_DWORD` under `HKEY_LOCAL_MACHINE\<subkey>`. `Ok(None)` when the key or value
/// does not exist; `Err` when it exists but cannot be read. Owner: WP2.A (used by WP2.F for
/// the `ProtectionOff` flag).
pub fn read_hklm_dword(subkey: &str, value: &str) -> Result<Option<u32>> {
    match open(HKEY_LOCAL_MACHINE, subkey)? {
        Some(key) => key.dword(value),
        None => Ok(None),
    }
}

/// Reads a `REG_DWORD` under `HKEY_CURRENT_USER\<subkey>`. Same contract as
/// [`read_hklm_dword`]: a missing key or value is `Ok(None)`, anything else that fails is
/// `Err`. Owner: delete wrapper (Recycle Bin settings).
pub fn read_hkcu_dword(subkey: &str, value: &str) -> Result<Option<u32>> {
    match open(HKEY_CURRENT_USER, subkey)? {
        Some(key) => key.dword(value),
        None => Ok(None),
    }
}

/// Whether `HKEY_CURRENT_USER\<subkey>` exists. `Ok(false)` only for "not found"; any other
/// error is `Err`, so a key that cannot be opened is never mistaken for an absent one.
pub fn hkcu_key_exists(subkey: &str) -> Result<bool> {
    Ok(open(HKEY_CURRENT_USER, subkey)?.is_some())
}

/// Reads a `REG_SZ` (or `REG_EXPAND_SZ`, returned unexpanded) under
/// `HKEY_LOCAL_MACHINE\<subkey>`; same contract as [`read_hklm_dword`]. Owner: WP2.A.
pub fn read_hklm_string(subkey: &str, value: &str) -> Result<Option<String>> {
    match open(HKEY_LOCAL_MACHINE, subkey)? {
        Some(key) => key.string(value),
        None => Ok(None),
    }
}

/// Names of the direct subkeys of `HKEY_LOCAL_MACHINE\<subkey>`; empty when the key does not
/// exist, `Err` when it exists but cannot be read.
pub fn hklm_subkeys(subkey: &str) -> Result<Vec<String>> {
    match open(HKEY_LOCAL_MACHINE, subkey)? {
        Some(key) => key.subkeys(),
        None => Ok(Vec::new()),
    }
}

/// The ClearVault machine key below `HKLM` (holds the `ProtectionOff` flag).
pub const CLEARVAULT_KEY: &str = r"SOFTWARE\Innovizta\ClearVaultCA";
/// The `REG_DWORD` value under [`CLEARVAULT_KEY`]: non-zero turns built-in protection off
/// (together with the user preference, plan 4.7).
pub const PROTECTION_OFF_VALUE: &str = "ProtectionOff";

/// Creates (if needed) `hive\subkey` and sets a `REG_DWORD`.
fn write_dword(hive: HKEY, subkey: &str, value: &str, data: u32) -> Result<()> {
    let name = wide(subkey);
    let value_name = wide(value);
    let mut handle = HKEY::default();
    // SAFETY: `name` is NUL-terminated and outlives the call; `handle` is a valid out pointer.
    let status = unsafe {
        RegCreateKeyExW(
            hive,
            PCWSTR(name.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            None,
            &mut handle,
            None,
        )
    };
    if status.0 != 0 {
        return Err(os_err("RegCreateKeyExW", status.0));
    }
    let key = Key(handle);
    let bytes = data.to_le_bytes();
    // SAFETY: the key is open for writing; the name is NUL-terminated; `bytes` is 4 bytes.
    let status = unsafe {
        RegSetValueExW(
            key.0,
            PCWSTR(value_name.as_ptr()),
            None,
            REG_DWORD,
            Some(&bytes),
        )
    };
    if status.0 != 0 {
        return Err(os_err("RegSetValueExW", status.0));
    }
    Ok(())
}

/// Deletes a value under `hive\subkey`. A missing key or value is success.
fn delete_value(hive: HKEY, subkey: &str, value: &str) -> Result<()> {
    let name = wide(subkey);
    let value_name = wide(value);
    let mut handle = HKEY::default();
    // SAFETY: `name` is NUL-terminated and outlives the call; `handle` is a valid out pointer.
    let status = unsafe {
        RegOpenKeyExW(
            hive,
            PCWSTR(name.as_ptr()),
            None,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            &mut handle,
        )
    };
    if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
        return Ok(());
    }
    if status.0 != 0 {
        return Err(os_err("RegOpenKeyExW", status.0));
    }
    let key = Key(handle);
    // SAFETY: the key is open for writing; the name is NUL-terminated.
    let status = unsafe { RegDeleteValueW(key.0, PCWSTR(value_name.as_ptr())) };
    if status.0 != 0 && status != ERROR_FILE_NOT_FOUND {
        return Err(os_err("RegDeleteValueW", status.0));
    }
    Ok(())
}

/// Writes a `REG_DWORD` under `HKEY_LOCAL_MACHINE\<subkey>`, creating the key; needs an
/// elevated process (otherwise `Err(Os { code: 5 })`). Owner: WP2.F.
pub fn write_hklm_dword(subkey: &str, value: &str, data: u32) -> Result<()> {
    write_dword(HKEY_LOCAL_MACHINE, subkey, value, data)
}

/// Deletes a value under `HKEY_LOCAL_MACHINE\<subkey>`; a missing key or value is `Ok`.
/// Needs an elevated process. Owner: WP2.F.
pub fn delete_hklm_value(subkey: &str, value: &str) -> Result<()> {
    delete_value(HKEY_LOCAL_MACHINE, subkey, value)
}

/// Every `UserSyncRoots` value under `...\Explorer\SyncRootManager\<provider>` (OneDrive,
/// Dropbox, ...) in `HKCU` and `HKLM`, as folder paths. No `SyncRootManager` key, no provider
/// or no values is a valid answer (no cloud client): `Ok` with fewer or no entries. A key that
/// exists but cannot be read is `Err` (fail closed). Owner: WP2.A.
pub fn user_sync_roots() -> Result<Vec<PathBuf>> {
    let mut roots = sync_roots_under(HKEY_CURRENT_USER, SYNC_ROOT_MANAGER)?;
    roots.extend(sync_roots_under(HKEY_LOCAL_MACHINE, SYNC_ROOT_MANAGER)?);
    Ok(roots)
}

const ONEDRIVE_ACCOUNTS: &str = r"Software\Microsoft\OneDrive\Accounts";

/// `HKCU\Software\Microsoft\OneDrive\Accounts\*\UserFolder`: the local folder of every
/// signed-in OneDrive account (Personal, Business1, ...). A missing key or value is `Ok` with
/// fewer or no entries; an existing key that cannot be read is `Err` (fail closed).
pub fn onedrive_account_folders() -> Result<Vec<PathBuf>> {
    onedrive_folders_under(HKEY_CURRENT_USER, ONEDRIVE_ACCOUNTS)
}

fn onedrive_folders_under(hive: HKEY, accounts_key: &str) -> Result<Vec<PathBuf>> {
    let Some(accounts) = open(hive, accounts_key)? else {
        return Ok(Vec::new());
    };
    let mut folders = Vec::new();
    for account in accounts.subkeys()? {
        let Some(key) = open(hive, &format!(r"{accounts_key}\{account}"))? else {
            continue;
        };
        let folder = key.string("UserFolder")?.unwrap_or_default();
        let folder = folder.trim();
        if !folder.is_empty() {
            folders.push(PathBuf::from(folder));
        }
    }
    Ok(folders)
}

fn sync_roots_under(hive: HKEY, manager_key: &str) -> Result<Vec<PathBuf>> {
    let Some(manager) = open(hive, manager_key)? else {
        return Ok(Vec::new());
    };
    let mut roots = Vec::new();
    for provider in manager.subkeys()? {
        let Some(key) = open(hive, &format!(r"{manager_key}\{provider}\UserSyncRoots"))? else {
            continue;
        };
        for value in key.string_values()? {
            let value = value.trim();
            if !value.is_empty() {
                roots.push(PathBuf::from(value));
            }
        }
    }
    Ok(roots)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_keys_are_ok_and_empty() {
        let missing = r"SOFTWARE\ClearVaultCA-test-does-not-exist";
        assert_eq!(sync_roots_under(HKEY_CURRENT_USER, missing), Ok(Vec::new()));
        assert_eq!(
            onedrive_folders_under(HKEY_CURRENT_USER, missing),
            Ok(Vec::new())
        );
        assert_eq!(read_hklm_dword(missing, "x"), Ok(None));
        assert_eq!(read_hklm_string(missing, "x"), Ok(None));
        assert_eq!(hklm_subkeys(missing), Ok(Vec::new()));
    }

    #[test]
    fn real_machine_reads_succeed() {
        assert!(user_sync_roots().is_ok());
        assert!(onedrive_account_folders().is_ok());
        let sub = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        assert!(read_hklm_string(sub, "SystemRoot").unwrap().is_some());
        assert_eq!(read_hklm_dword(sub, "NoSuchValue-x"), Ok(None));
        assert!(!hklm_subkeys(&format!(r"{sub}\ProfileList"))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn dword_write_and_delete_round_trip_under_hkcu() {
        let base = format!(r"Software\ClearVaultCA-test-w-{}", std::process::id());
        assert_eq!(write_dword(HKEY_CURRENT_USER, &base, "Flag", 1), Ok(()));
        let read = open(HKEY_CURRENT_USER, &base)
            .unwrap()
            .map(|k| k.dword("Flag"));
        assert_eq!(read, Some(Ok(Some(1))));
        assert_eq!(write_dword(HKEY_CURRENT_USER, &base, "Flag", 0), Ok(()));
        let read = open(HKEY_CURRENT_USER, &base)
            .unwrap()
            .map(|k| k.dword("Flag"));
        assert_eq!(read, Some(Ok(Some(0))));
        assert_eq!(delete_value(HKEY_CURRENT_USER, &base, "Flag"), Ok(()));
        let read = open(HKEY_CURRENT_USER, &base)
            .unwrap()
            .map(|k| k.dword("Flag"));
        assert_eq!(read, Some(Ok(None)));
        // Deleting again, or from a missing key, is fine.
        assert_eq!(delete_value(HKEY_CURRENT_USER, &base, "Flag"), Ok(()));
        let _ = std::process::Command::new("reg")
            .args(["delete", &format!(r"HKCU\{base}"), "/f"])
            .output();
        assert_eq!(delete_value(HKEY_CURRENT_USER, &base, "Flag"), Ok(()));
    }

    #[test]
    fn sync_root_values_are_read() {
        let base = format!(r"Software\ClearVaultCA-test-{}", std::process::id());
        let key = format!(r"HKCU\{base}\ProviderA\UserSyncRoots");
        let added = std::process::Command::new("reg")
            .args([
                "add",
                &key,
                "/v",
                "S-1-5-21-1",
                "/t",
                "REG_SZ",
                "/d",
                r"D:\Sync",
                "/f",
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if added {
            let roots = sync_roots_under(HKEY_CURRENT_USER, &base);
            let _ = std::process::Command::new("reg")
                .args(["delete", &format!(r"HKCU\{base}"), "/f"])
                .output();
            assert_eq!(roots, Ok(vec![PathBuf::from(r"D:\Sync")]));
        }
    }
}
