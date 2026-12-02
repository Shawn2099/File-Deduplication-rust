//! Modular licensing and trial management implementing `domain::LicenseProvider`.
//!
//! Uses Ed25519 asymmetric signatures for offline activation responses (and future online responses).

use domain::{
    ActivationRequest, ActivationResponse, DomainError, DomainResult, LicenseProvider, LicenseState,
};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};

pub const TRIAL_SCAN_LIMIT: u8 = 2;
pub const TRIAL_MAX_GROUPS: usize = 50;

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

pub fn verify_activation_signature(
    verifying_key: &VerifyingKey,
    response: &ActivationResponse,
) -> DomainResult<()> {
    let sig_bytes = hex::decode(&response.signature_hex)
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

pub struct OfflineLicenseManager {
    verifying_key: VerifyingKey,
    machine_id: String,
    state: std::sync::Mutex<LicenseState>,
}

impl OfflineLicenseManager {
    pub fn new(verifying_key: VerifyingKey, machine_id: String, initial_state: LicenseState) -> Self {
        Self {
            verifying_key,
            machine_id,
            state: std::sync::Mutex::new(initial_state),
        }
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
        Ok(!matches!(self.status()?, LicenseState::TrialExhausted { .. }))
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
            created_at_utc: "2026-12-02T00:00:00Z".into(),
        })
    }

    fn activate_offline(&self, response: &ActivationResponse) -> DomainResult<LicenseState> {
        if response.machine_id != self.machine_id {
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
            organisation_name: response.organisation_name.clone(),
            licence_key_masked: masked,
            activated_at_utc: response.issued_at_utc.clone(),
        };
        Ok(guard.clone())
    }
}

fn mask_key(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 4 {
        return "****".into();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("****-****-{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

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

        let payload = canonical_activation_payload(
            "MACHINE-123",
            "CVCA-ABCD-1234",
            "Mehta & Associates CA",
            "2026-12-02T10:00:00Z",
        );
        let sig = signing_key.sign(&payload);
        let resp = ActivationResponse {
            response_version: 1,
            machine_id: "MACHINE-123".into(),
            licence_key: "CVCA-ABCD-1234".into(),
            organisation_name: "Mehta & Associates CA".into(),
            issued_at_utc: "2026-12-02T10:00:00Z".into(),
            signature_hex: hex::encode(sig.to_bytes()),
        };

        let next = manager.activate_offline(&resp).expect("should activate");
        assert!(matches!(next, LicenseState::Activated { .. }));
    }
}
