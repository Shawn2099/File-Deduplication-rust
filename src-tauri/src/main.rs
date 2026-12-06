#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clearvault_ca_lib::{run_with_services, AppServices};
use core_engine::CzkawkaEngineAdapter;
use domain::LicenseState;
use ed25519_dalek::VerifyingKey;
use licensing::{OfflineLicenseManager, TRIAL_MAX_GROUPS, TRIAL_SCAN_LIMIT};
use reporting::ClearVaultReportExporter;
use std::sync::Arc;

// Placeholder verifying key for scaffold; replace with Innovizta Technologies production public key.
const PLACEHOLDER_PUBKEY: [u8; 32] = [0u8; 32];

fn main() {
    let verifying_key = VerifyingKey::from_bytes(&PLACEHOLDER_PUBKEY)
        .unwrap_or_else(|_| panic!("Invalid embedded verifying key"));

    let services = AppServices {
        scanner: Arc::new(CzkawkaEngineAdapter::new()),
        licensing: Arc::new(OfflineLicenseManager::new(
            verifying_key,
            "LOCAL-MACHINE-SCAFFOLD".into(),
            LicenseState::Trial {
                scans_used: 0,
                scans_limit: TRIAL_SCAN_LIMIT,
                max_groups_per_scan: TRIAL_MAX_GROUPS,
            },
        )),
        reporting: Arc::new(ClearVaultReportExporter::new()),
    };

    run_with_services(services);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_pubkey_decodes_with_ed25519_dalek_3() {
        assert!(VerifyingKey::from_bytes(&PLACEHOLDER_PUBKEY).is_ok());
    }
}
