//! TEST signing key. NOT FOR RELEASE.
//!
//! Its seed is derived from a public label, so anyone can recompute the private key. The app
//! embeds the matching public key (`public_key.rs`) until the client provides the production
//! key pair; then swap that one constant and delete this file's use in `keygen-cli`.

use ed25519_dalek::SigningKey;
use sha2::{Digest, Sha256};

pub const TEST_KEY_LABEL: &[u8] = b"ClearVault CA TEST signing key - NOT FOR RELEASE";

/// The test private key (anyone can derive it; see the module note).
pub fn test_signing_key() -> SigningKey {
    let seed: [u8; 32] = Sha256::digest(TEST_KEY_LABEL).into();
    SigningKey::from_bytes(&seed)
}
