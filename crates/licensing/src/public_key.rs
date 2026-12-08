//! The public key the app trusts for activation responses. The ONE place to swap.
//!
//! The public key the app trusts for activation responses.
//!
//! `build.rs` picks it: `keys/production_public_key.hex` if present, else the TEST key (debug
//! builds and tests only; release app builds fail without the file unless
//! `SOLECOPY_ALLOW_TEST_KEY=1`). See docs/LICENSING_GUIDE.md.

use ed25519_dalek::VerifyingKey;

/// Hex of the 32-byte Ed25519 public key compiled into this build.
pub const PUBLIC_KEY_HEX: &str = include_str!(concat!(env!("OUT_DIR"), "/public_key_hex.txt"));

/// True when this build embeds the TEST key (anyone can forge licences for it).
pub const IS_TEST_KEY: bool = env!("SOLECOPY_KEY_IS_TEST").len() == 4; // "true"

/// First 16 hex digits of SHA-256 of the embedded public key; for diagnostics.
pub fn key_fingerprint() -> Option<String> {
    embedded_verifying_key().map(|k| fingerprint_of(&k))
}

/// The key built into the app. `None` only if the constant is not a valid key.
pub fn embedded_verifying_key() -> Option<VerifyingKey> {
    let bytes: [u8; 32] = hex::decode(PUBLIC_KEY_HEX).ok()?.try_into().ok()?;
    VerifyingKey::from_bytes(&bytes).ok()
}

pub fn fingerprint_of(key: &VerifyingKey) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(&Sha256::digest(key.to_bytes())[..8])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_keys::test_signing_key;

    #[test]
    fn embedded_key_is_valid_and_matches_the_test_key_only_when_flagged() {
        let embedded = embedded_verifying_key().expect("valid key");
        assert_eq!(embedded == test_signing_key().verifying_key(), IS_TEST_KEY);
        assert_eq!(key_fingerprint().unwrap().len(), 16);
        if IS_TEST_KEY {
            assert_eq!(fingerprint_of(&embedded), "c398a6b125d7339c");
        }
    }

    #[test]
    fn build_script_test_key_matches_the_test_label() {
        let hex = hex::encode(test_signing_key().verifying_key().to_bytes());
        assert!(include_str!("../build.rs").contains(&format!("\"{hex}\"")));
    }
}
