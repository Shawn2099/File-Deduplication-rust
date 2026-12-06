//! Modular licensing and trial management implementing `domain::LicenseProvider`.
//!
//! Uses Ed25519 asymmetric signatures for offline activation responses (and future online responses),
//! Windows `MachineGuid` hardware binding, and atomic file persistence.

use domain::{
    ActivationRequest, ActivationResponse, DomainError, DomainResult, LicenseProvider, LicenseState,
};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

pub const TRIAL_SCAN_LIMIT: u8 = 2;
pub const TRIAL_MAX_GROUPS: usize = 50;

pub fn now_utc_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

/// Canonical message signed by the offline/online activation authority.
pub fn canonical_activation_payload(
    machine_id: &str,
    licence_key: &str,
    organisation_name: &str,
    issued_at_utc: &str,
) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(b"CLEARVAULT_CA_V1|");
    hasher.update(machine_id.trim().as_bytes());
    hasher.update(b"|");
    hasher.update(licence_key.trim().as_bytes());
    hasher.update(b"|");
    hasher.update(organisation_name.trim().as_bytes());
    hasher.update(b"|");
    hasher.update(issued_at_utc.trim().as_bytes());
    hasher.finalize().to_vec()
}

pub fn sign_activation_response(
    signing_key: &SigningKey,
    machine_id: &str,
    licence_key: &str,
    organisation_name: &str,
    issued_at_utc: &str,
) -> ActivationResponse {
    let payload =
        canonical_activation_payload(machine_id, licence_key, organisation_name, issued_at_utc);
    let signature = signing_key.sign(&payload);
    ActivationResponse {
        response_version: 1,
        machine_id: machine_id.trim().to_string(),
        licence_key: licence_key.trim().to_string(),
        organisation_name: organisation_name.trim().to_string(),
        issued_at_utc: issued_at_utc.trim().to_string(),
        signature_hex: hex::encode(signature.to_bytes()),
    }
}

pub fn verify_activation_signature(
    verifying_key: &VerifyingKey,
    response: &ActivationResponse,
) -> DomainResult<()> {
    if response.response_version != 1 {
        return Err(DomainError::License(format!(
            "Unsupported activation response version: {}",
            response.response_version
        )));
    }
    if response.organisation_name.trim().is_empty() {
        return Err(DomainError::License(
            "Activation response is missing organisation name.".into(),
        ));
    }

    let sig_bytes = hex::decode(response.signature_hex.trim())
        .map_err(|e| DomainError::License(format!("Invalid signature hex: {e}")))?;
    let signature = Signature::from_slice(&sig_bytes)
        .map_err(|e| DomainError::License(format!("Invalid Ed25519 signature: {e}")))?;

    let payload = canonical_activation_payload(
        &response.machine_id,
        &response.licence_key,
        &response.organisation_name,
        &response.issued_at_utc,
    );

    verifying_key
        .verify(&payload, &signature)
        .map_err(|_| DomainError::License("Activation signature verification failed.".into()))
}

/// Computes a privacy-preserving, stable machine fingerprint from the Windows MachineGuid.
pub fn get_windows_machine_id() -> DomainResult<String> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let crypto = hklm
            .open_subkey(r"SOFTWARE\Microsoft\Cryptography")
            .map_err(|e| DomainError::License(format!("Cannot read Windows MachineGuid: {e}")))?;
        let guid: String = crypto
            .get_value("MachineGuid")
            .map_err(|e| DomainError::License(format!("Missing Windows MachineGuid: {e}")))?;

        let mut hasher = Sha256::new();
        hasher.update(b"CLEARVAULT_MACHINE_V1|");
        hasher.update(guid.trim().as_bytes());
        let digest = hasher.finalize();
        // 16 bytes (32 hex chars) grouped for easy readability in offline requests.
        let hex_id = hex::encode(&digest[..16]).to_uppercase();
        Ok(format!(
            "{}-{}-{}-{}",
            &hex_id[0..8],
            &hex_id[8..16],
            &hex_id[16..24],
            &hex_id[24..32]
        ))
    }

    #[cfg(not(windows))]
    {
        Ok("DEV-NONWINDOWS-MACHINE".to_string())
    }
}

pub fn default_license_state_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("ClearVaultCA").join("license_state.json")
}

/// Atomic file-backed persistence for trial & activation state.
pub struct FileLicenseStore {
    path: PathBuf,
}

impl FileLicenseStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load_or_default(&self) -> DomainResult<LicenseState> {
        if !self.path.exists() {
            return Ok(LicenseState::Trial {
                scans_used: 0,
                scans_limit: TRIAL_SCAN_LIMIT,
                max_groups_per_scan: TRIAL_MAX_GROUPS,
            });
        }
        let raw = std::fs::read_to_string(&self.path)
            .map_err(|e| DomainError::Storage(format!("Failed to read license state: {e}")))?;
        serde_json::from_str(&raw)
            .map_err(|e| DomainError::Storage(format!("Corrupt license state file: {e}")))
    }

    pub fn save_atomic(&self, state: &LicenseState) -> DomainResult<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| DomainError::Storage(format!("Failed to create config dir: {e}")))?;
        }
        let json = serde_json::to_string_pretty(state)
            .map_err(|e| DomainError::Storage(format!("Failed to serialize license state: {e}")))?;

        let tmp_path = self.path.with_extension("json.tmp");
        std::fs::write(&tmp_path, json).map_err(|e| {
            DomainError::Storage(format!("Failed to write temp license state: {e}"))
        })?;
        std::fs::rename(&tmp_path, &self.path)
            .map_err(|e| DomainError::Storage(format!("Failed to commit license state: {e}")))?;
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

pub struct OfflineLicenseManager {
    verifying_key: VerifyingKey,
    machine_id: String,
    store: Option<FileLicenseStore>,
    state: Mutex<LicenseState>,
}

impl OfflineLicenseManager {
    pub fn new(
        verifying_key: VerifyingKey,
        machine_id: String,
        initial_state: LicenseState,
    ) -> Self {
        Self {
            verifying_key,
            machine_id,
            store: None,
            state: Mutex::new(initial_state),
        }
    }

    pub fn with_file_store(
        verifying_key: VerifyingKey,
        machine_id: String,
        store: FileLicenseStore,
    ) -> DomainResult<Self> {
        let initial = store.load_or_default()?;
        Ok(Self {
            verifying_key,
            machine_id,
            store: Some(store),
            state: Mutex::new(initial),
        })
    }

    fn persist_if_configured(&self, state: &LicenseState) -> DomainResult<()> {
        if let Some(store) = &self.store {
            store.save_atomic(state)?;
        }
        Ok(())
    }
}

impl LicenseProvider for OfflineLicenseManager {
    fn status(&self) -> DomainResult<LicenseState> {
        let guard = self
            .state
            .lock()
            .map_err(|_| DomainError::License("License state lock poisoned".into()))?;
        Ok(guard.clone())
    }

    fn can_start_scan(&self) -> DomainResult<bool> {
        Ok(!matches!(
            self.status()?,
            LicenseState::TrialExhausted { .. }
        ))
    }

    fn record_completed_trial_scan(&self) -> DomainResult<LicenseState> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| DomainError::License("License state lock poisoned".into()))?;
        if let LicenseState::Trial {
            scans_used,
            scans_limit,
            max_groups_per_scan,
        } = *guard
        {
            let next = scans_used.saturating_add(1);
            *guard = if next >= scans_limit {
                LicenseState::TrialExhausted {
                    scans_used: next,
                    scans_limit,
                }
            } else {
                LicenseState::Trial {
                    scans_used: next,
                    scans_limit,
                    max_groups_per_scan,
                }
            };
            self.persist_if_configured(&guard)?;
        }
        Ok(guard.clone())
    }

    fn create_offline_request(&self, licence_key: &str) -> DomainResult<ActivationRequest> {
        let trimmed = licence_key.trim();
        if trimmed.is_empty() {
            return Err(DomainError::License("Licence key cannot be empty.".into()));
        }
        Ok(ActivationRequest {
            request_version: 1,
            machine_id: self.machine_id.clone(),
            licence_key: trimmed.to_string(),
            created_at_utc: now_utc_rfc3339(),
        })
    }

    fn activate_offline(&self, response: &ActivationResponse) -> DomainResult<LicenseState> {
        if response.machine_id.trim() != self.machine_id {
            return Err(DomainError::License(
                "Activation response is bound to a different computer.".into(),
            ));
        }
        verify_activation_signature(&self.verifying_key, response)?;

        let mut guard = self
            .state
            .lock()
            .map_err(|_| DomainError::License("License state lock poisoned".into()))?;
        let masked = mask_key(&response.licence_key);
        *guard = LicenseState::Activated {
            organisation_name: response.organisation_name.trim().to_string(),
            licence_key_masked: masked,
            activated_at_utc: response.issued_at_utc.clone(),
        };
        self.persist_if_configured(&guard)?;
        Ok(guard.clone())
    }
}

fn mask_key(key: &str) -> String {
    let chars: Vec<char> = key.trim().chars().collect();
    if chars.len() <= 4 {
        return "****".into();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("****-****-{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    #[test]
    fn offline_activation_verifies_valid_signature() {
        let signing_key = SigningKey::from_bytes(&[7u8; 32]);
        let verifying_key = signing_key.verifying_key();
        let manager = OfflineLicenseManager::new(
            verifying_key,
            "MACHINE-123".into(),
            LicenseState::Trial {
                scans_used: 0,
                scans_limit: TRIAL_SCAN_LIMIT,
                max_groups_per_scan: TRIAL_MAX_GROUPS,
            },
        );

        let resp = sign_activation_response(
            &signing_key,
            "MACHINE-123",
            "CVCA-ABCD-1234",
            "Mehta & Associates CA",
            "2026-12-02T10:00:00Z",
        );

        let next = manager.activate_offline(&resp).expect("should activate");
        assert!(matches!(next, LicenseState::Activated { .. }));
    }

    #[test]
    fn offline_activation_rejects_wrong_machine_or_tampered_org() {
        let signing_key = SigningKey::from_bytes(&[7u8; 32]);
        let verifying_key = signing_key.verifying_key();
        let manager = OfflineLicenseManager::new(
            verifying_key,
            "MACHINE-123".into(),
            LicenseState::Trial {
                scans_used: 0,
                scans_limit: TRIAL_SCAN_LIMIT,
                max_groups_per_scan: TRIAL_MAX_GROUPS,
            },
        );

        let mut resp = sign_activation_response(
            &signing_key,
            "MACHINE-123",
            "CVCA-ABCD-1234",
            "Mehta & Associates CA",
            "2026-12-02T10:00:00Z",
        );
        resp.organisation_name = "Tampered Firm".into();
        assert!(manager.activate_offline(&resp).is_err());

        let wrong_machine = sign_activation_response(
            &signing_key,
            "OTHER-MACHINE",
            "CVCA-ABCD-1234",
            "Mehta & Associates CA",
            "2026-12-02T10:00:00Z",
        );
        assert!(manager.activate_offline(&wrong_machine).is_err());
    }

    #[test]
    fn trial_exhausts_after_two_scans_and_persists() {
        let tmp =
            std::env::temp_dir().join(format!("clearvault_lic_test_{}.json", std::process::id()));
        let _ = std::fs::remove_file(&tmp);

        let signing_key = SigningKey::from_bytes(&[9u8; 32]);
        let store = FileLicenseStore::new(tmp.clone());
        let mgr = OfflineLicenseManager::with_file_store(
            signing_key.verifying_key(),
            "M-1".into(),
            store,
        )
        .unwrap();

        assert!(mgr.can_start_scan().unwrap());
        mgr.record_completed_trial_scan().unwrap();
        assert!(mgr.can_start_scan().unwrap());
        let exhausted = mgr.record_completed_trial_scan().unwrap();
        assert!(matches!(exhausted, LicenseState::TrialExhausted { .. }));
        assert!(!mgr.can_start_scan().unwrap());

        // Reload from disk to verify persistence.
        let reloaded = OfflineLicenseManager::with_file_store(
            signing_key.verifying_key(),
            "M-1".into(),
            FileLicenseStore::new(tmp.clone()),
        )
        .unwrap();
        assert!(!reloaded.can_start_scan().unwrap());

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn windows_machine_id_is_deterministic() {
        let a = get_windows_machine_id().unwrap();
        let b = get_windows_machine_id().unwrap();
        assert_eq!(a, b);
        assert!(!a.is_empty());
    }
}
