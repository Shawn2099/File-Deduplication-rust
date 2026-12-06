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

/// The privileged helper: sets the machine `ProtectionOff` flag and returns an exit code. It
/// never reads any other input and touches nothing else.
fn run_protection_helper() -> u32 {
    use platform::{elevation, registry};
    match elevation::is_elevated() {
        Ok(true) => {}
        _ => return elevation::EXIT_NOT_ELEVATED,
    }
    match registry::write_hklm_dword(registry::CLEARVAULT_KEY, registry::PROTECTION_OFF_VALUE, 1) {
        Ok(()) => elevation::EXIT_OK,
        Err(_) => elevation::EXIT_WRITE_FAILED,
    }
}

/// `Some(exit code)` when this launch is the elevated helper (or a refused helper request);
/// `None` for a normal start. Runs before the Tauri builder and the single-instance plugin,
/// so no window is created and a running app is not disturbed.
fn helper_exit_code(args: &[std::ffi::OsString]) -> Option<u32> {
    use platform::elevation::{parse_helper_args, HelperMode, EXIT_BAD_ARGS};
    match parse_helper_args(args) {
        HelperMode::NotHelper => None,
        HelperMode::SetProtectionOff => Some(run_protection_helper()),
        HelperMode::Rejected => Some(EXIT_BAD_ARGS),
    }
}

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if let Some(code) = helper_exit_code(&args) {
        std::process::exit(code as i32);
    }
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
    fn rejected_helper_requests_exit_with_bad_args_and_do_nothing() {
        let args = |l: &[&str]| l.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
        assert_eq!(helper_exit_code(&args(&[])), None);
        assert_eq!(helper_exit_code(&args(&["--other"])), None);
        for bad in [
            &["--set-protection-off", "D:/x"][..],
            &["--set-protection-off=1"],
            &["--set-protection-on"],
        ] {
            assert_eq!(
                helper_exit_code(&args(bad)),
                Some(platform::elevation::EXIT_BAD_ARGS)
            );
        }
    }

    #[test]
    fn placeholder_pubkey_decodes_with_ed25519_dalek_3() {
        assert!(VerifyingKey::from_bytes(&PLACEHOLDER_PUBKEY).is_ok());
    }
}
