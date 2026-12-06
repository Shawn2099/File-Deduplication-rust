//! The public key the app trusts for activation responses. The ONE place to swap.
//!
//! TODO(release): replace `PUBLIC_KEY_HEX` with the client's production public key (they run
//! `keygen-cli generate-keys` and keep the private half). Until then this is the TEST key, so
//! anyone can forge a licence. Update `KEY_FINGERPRINT` too; a unit test checks it.

use ed25519_dalek::VerifyingKey;

/// Hex of the 32-byte Ed25519 public key. Currently the TEST key (`test_keys.rs`).
pub const PUBLIC_KEY_HEX: &str = "6cfd89f46ed68ab67f544f74a066138f52d5c13d7e547e663cdf59e4fc7f19d0";

/// First 16 hex digits of SHA-256 of the public key bytes; shown in diagnostics, checked by a test.
pub const KEY_FINGERPRINT: &str = "633a94549d0b976f";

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
    fn embedded_key_is_the_test_key_with_the_documented_fingerprint() {
        let embedded = embedded_verifying_key().expect("valid key");
        // TODO(release): when the production key is embedded, drop the test-key assertion.
        assert_eq!(embedded, test_signing_key().verifying_key());
        assert_eq!(fingerprint_of(&embedded), KEY_FINGERPRINT);
    }
}
