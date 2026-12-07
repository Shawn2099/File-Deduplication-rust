//! Machine ID: a hash of the Windows `MachineGuid` only (a disk restore or volume change must not
//! invalidate a licence), shown
//! as four groups of eight hex digits. Nothing readable about the computer leaves it.

use domain::LicenceError;
use sha2::{Digest, Sha256};

/// The ID for this computer.
pub fn machine_id() -> Result<String, LicenceError> {
    let guid = machine_guid()?;
    Ok(hash_machine(&guid))
}

pub(crate) fn hash_machine(guid: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"CLEARVAULT_MACHINE_V2|");
    hasher.update(guid.trim().as_bytes());
    let hex_id = hex::encode(&hasher.finalize()[..16]).to_uppercase();
    format!(
        "{}-{}-{}-{}",
        &hex_id[0..8],
        &hex_id[8..16],
        &hex_id[16..24],
        &hex_id[24..32]
    )
}

#[cfg(windows)]
fn machine_guid() -> Result<String, LicenceError> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
    use winreg::RegKey;
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Cryptography",
            KEY_READ | KEY_WOW64_64KEY,
        )
        .map_err(|e| {
            tracing::warn!("cannot read MachineGuid: {e}");
            LicenceError::Storage
        })?;
    key.get_value::<String, _>("MachineGuid").map_err(|e| {
        tracing::warn!("missing MachineGuid: {e}");
        LicenceError::Storage
    })
}

#[cfg(not(windows))]
fn machine_guid() -> Result<String, LicenceError> {
    Ok("DEV-NONWINDOWS-MACHINE".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_is_stable_and_depends_on_the_guid() {
        let a = hash_machine("guid-1");
        assert_eq!(a, hash_machine("guid-1"));
        assert_ne!(a, hash_machine("guid-2"));
        assert_eq!(a.len(), 8 * 4 + 3);
    }

    #[test]
    fn this_computer_has_an_id() {
        let a = machine_id().unwrap();
        assert_eq!(a, machine_id().unwrap());
    }
}
