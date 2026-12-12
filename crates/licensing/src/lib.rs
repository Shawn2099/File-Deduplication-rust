//! Trial and offline licensing (Phase 7).
//!
//! Activation is offline: the app writes a `.screq` request (machine ID, licence key,
//! organisation); the vendor signs it with `keygen-cli` (Ed25519); the user imports the
//! response, which is verified against the public key in `public_key.rs` and the machine ID.
//! The signed response is kept as is and re-verified on every start. The trial (2 scans, 50
//! groups each) is counted in `store.rs`.

pub mod code;
pub mod keys;
pub mod machine;
pub mod public_key;
pub mod store;
#[doc(hidden)]
pub mod test_keys;

use domain::{
    ActivationRequest, ActivationResponse, LicenceError, LicenceInfo, LicenceStatus,
    LicenseProvider,
};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Mutex;
use store::{write_atomic, Mirror, RegistryMirror, TrialStore, LICENCE_FILE};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// Trial scans allowed (PRD Addendum 3: "both trial scans").
pub const TRIAL_SCAN_LIMIT: u8 = 2;
/// Duplicate groups a trial scan keeps (the first 50, A-Z).
pub const TRIAL_MAX_GROUPS: usize = 50;
const MAX_FILE_BYTES: usize = 64 * 1024;
const MAX_ORG_CHARS: usize = 120;

pub fn now_utc_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

/// `%ProgramData%\SoleCopy`. The installer creates it with Modify for Users.
pub fn default_state_dir() -> PathBuf {
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
        .join("SoleCopy")
}

/// The bytes the issuer signs: a hash of machine, key, organisation and issue time.
pub fn canonical_activation_payload(
    machine_id: &str,
    licence_key: &str,
    organisation_name: &str,
    issued_at_utc: &str,
) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(b"SOLECOPY_V1|");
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

/// Checks the Ed25519 signature (and nothing else).
pub fn verify_activation_signature(
    verifying_key: &VerifyingKey,
    response: &ActivationResponse,
) -> Result<(), LicenceError> {
    if response.response_version != 1 || response.organisation_name.trim().is_empty() {
        return Err(LicenceError::InvalidResponse);
    }
    let sig_bytes =
        hex::decode(response.signature_hex.trim()).map_err(|_| LicenceError::InvalidResponse)?;
    let signature = Signature::from_slice(&sig_bytes).map_err(|_| LicenceError::InvalidResponse)?;
    let payload = canonical_activation_payload(
        &response.machine_id,
        &response.licence_key,
        &response.organisation_name,
        &response.issued_at_utc,
    );
    verifying_key
        .verify(&payload, &signature)
        .map_err(|_| LicenceError::InvalidResponse)
}

/// Licence ID: the first 16 hex digits (upper case) of SHA-256 over the signed content and
/// the signature, so it does not depend on how the response text was formatted.
pub fn licence_id(response: &ActivationResponse) -> String {
    let mut hasher = Sha256::new();
    hasher.update(canonical_activation_payload(
        &response.machine_id,
        &response.licence_key,
        &response.organisation_name,
        &response.issued_at_utc,
    ));
    hasher.update(response.signature_hex.trim().to_lowercase().as_bytes());
    hex::encode(&hasher.finalize()[..8]).to_uppercase()
}

/// Parses a response from a `.scresp` file, pasted file text (any whitespace/line breaks) or an
/// activation code (`SCA1-...`, the same file bytes written as text).
pub fn parse_response(text: &str) -> Result<ActivationResponse, LicenceError> {
    if text.len() > MAX_FILE_BYTES {
        return Err(LicenceError::InvalidResponse);
    }
    let trimmed = text.trim().trim_start_matches('\u{feff}');
    if !trimmed.starts_with('{') && code::has_prefix(code::RESPONSE_PREFIX, trimmed) {
        let bytes =
            code::decode(code::RESPONSE_PREFIX, trimmed).ok_or(LicenceError::InvalidResponse)?;
        return serde_json::from_slice(&bytes).map_err(|_| LicenceError::InvalidResponse);
    }
    serde_json::from_str(trimmed).map_err(|_| LicenceError::InvalidResponse)
}

/// Parses a request from a `.screq` file's text or a request code (`SCR1-...`).
pub fn parse_request(text: &str) -> Result<ActivationRequest, LicenceError> {
    if text.len() > MAX_FILE_BYTES {
        return Err(LicenceError::InvalidResponse);
    }
    let trimmed = text.trim().trim_start_matches('\u{feff}');
    if !trimmed.starts_with('{') && code::has_prefix(code::REQUEST_PREFIX, trimmed) {
        let bytes =
            code::decode(code::REQUEST_PREFIX, trimmed).ok_or(LicenceError::InvalidResponse)?;
        return serde_json::from_slice(&bytes).map_err(|_| LicenceError::InvalidResponse);
    }
    serde_json::from_str(trimmed).map_err(|_| LicenceError::InvalidResponse)
}

/// The request as the text code: the exact bytes of the request file.
pub fn request_code(request: &ActivationRequest) -> Result<String, LicenceError> {
    let bytes = serde_json::to_vec_pretty(request).map_err(|_| LicenceError::Storage)?;
    Ok(code::encode(code::REQUEST_PREFIX, &bytes))
}

/// The response as the text code: the exact bytes of the response file.
pub fn response_code(response: &ActivationResponse) -> Result<String, LicenceError> {
    let bytes = serde_json::to_vec_pretty(response).map_err(|_| LicenceError::Storage)?;
    Ok(code::encode(code::RESPONSE_PREFIX, &bytes))
}

fn clean_organisation(org: &str) -> Result<String, LicenceError> {
    let org = org.trim();
    if org.is_empty() || org.chars().count() > MAX_ORG_CHARS || org.chars().any(char::is_control)
        // `|` separates the fields of the signed payload.
        || org.contains('|')
    {
        return Err(LicenceError::InvalidOrganisation);
    }
    Ok(org.to_string())
}

/// Offline licence manager: signed licence on disk plus the trial counter.
pub struct OfflineLicenseManager {
    /// `None` only if the embedded key constant is broken: nothing then verifies.
    verifying_key: Option<VerifyingKey>,
    machine_id: Result<String, LicenceError>,
    trial: TrialStore,
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
    /// Highest count seen this session, so a failed save cannot give a scan back.
    used_in_memory: Mutex<u8>,
}

impl OfflineLicenseManager {
    pub fn new(
        verifying_key: VerifyingKey,
        machine_id: Result<String, LicenceError>,
        trial: TrialStore,
        clock: Box<dyn Fn() -> i64 + Send + Sync>,
    ) -> Self {
        Self::with_key(Some(verifying_key), machine_id, trial, clock)
    }

    fn with_key(
        verifying_key: Option<VerifyingKey>,
        machine_id: Result<String, LicenceError>,
        trial: TrialStore,
        clock: Box<dyn Fn() -> i64 + Send + Sync>,
    ) -> Self {
        Self {
            verifying_key,
            machine_id,
            trial,
            clock,
            used_in_memory: Mutex::new(0),
        }
    }

    /// The real thing: embedded public key, this computer's ID, `%ProgramData%`, the HKCU
    /// mirror and the system clock.
    pub fn system() -> Self {
        Self::with_key(
            public_key::embedded_verifying_key(),
            machine::machine_id(),
            TrialStore::new(
                default_state_dir(),
                Box::new(RegistryMirror),
                TRIAL_SCAN_LIMIT,
            ),
            Box::new(|| OffsetDateTime::now_utc().unix_timestamp()),
        )
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    fn licence_path(&self) -> PathBuf {
        self.trial.dir().join(LICENCE_FILE)
    }

    /// `Ok(None)` no licence saved; `Ok(Some(..))` valid; `Err(())` saved but not valid.
    fn saved_licence(&self) -> Result<Option<(ActivationResponse, String)>, ()> {
        let text = match std::fs::read_to_string(self.licence_path()) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                tracing::warn!("licence file unreadable: {e}");
                return Err(());
            }
        };
        let response = parse_response(&text).map_err(|_| ())?;
        self.check(&response).map_err(|_| ())?;
        let key = keys::normalise_key(&response.licence_key).ok_or(())?;
        Ok(Some((response, key)))
    }

    fn check(&self, response: &ActivationResponse) -> Result<String, LicenceError> {
        let verifying_key = self
            .verifying_key
            .as_ref()
            .ok_or(LicenceError::InvalidResponse)?;
        verify_activation_signature(verifying_key, response)?;
        let key =
            keys::normalise_key(&response.licence_key).ok_or(LicenceError::InvalidResponse)?;
        let machine = self.machine_id.as_ref().map_err(|e| *e)?;
        if response.machine_id.trim() != machine {
            return Err(LicenceError::WrongComputer);
        }
        Ok(key)
    }

    fn trial_used(&self) -> u8 {
        let read = self.trial.load(self.now());
        let mut mem = self
            .used_in_memory
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *mem = (*mem).max(read.scans_used).min(TRIAL_SCAN_LIMIT);
        *mem
    }

    fn info_with(&self, used: u8) -> LicenceInfo {
        let mut info = LicenceInfo {
            status: LicenceStatus::Trial,
            organisation: None,
            licence_id: None,
            licence_key_masked: None,
            activated_at_utc: None,
            scans_used: used,
            scans_allowed: TRIAL_SCAN_LIMIT,
            max_groups_per_scan: TRIAL_MAX_GROUPS,
        };
        match self.saved_licence() {
            Ok(Some((response, key))) => {
                info.status = LicenceStatus::Licensed;
                info.organisation = Some(response.organisation_name.trim().to_string());
                info.licence_id = Some(licence_id(&response));
                info.licence_key_masked = Some(keys::mask_key(&key));
                info.activated_at_utc = Some(response.issued_at_utc.clone());
            }
            Ok(None) => {
                if used >= TRIAL_SCAN_LIMIT || !self.trial.writable() {
                    info.status = LicenceStatus::TrialExhausted;
                }
            }
            Err(()) => info.status = LicenceStatus::Invalid,
        }
        info
    }
}

impl LicenseProvider for OfflineLicenseManager {
    fn info(&self) -> LicenceInfo {
        self.info_with(self.trial_used())
    }

    fn can_start_scan(&self) -> bool {
        matches!(
            self.info().status,
            LicenceStatus::Trial | LicenceStatus::Licensed
        )
    }

    fn trial_group_limit(&self) -> Option<usize> {
        (self.info().status == LicenceStatus::Trial).then_some(TRIAL_MAX_GROUPS)
    }

    fn record_completed_scan(&self) {
        if self.info().is_licensed() {
            return;
        }
        let next = {
            let used = self.trial_used();
            let mut mem = self
                .used_in_memory
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *mem = used.saturating_add(1).min(TRIAL_SCAN_LIMIT);
            *mem
        };
        self.trial.store_count(next, self.now());
    }

    fn create_request(
        &self,
        licence_key: &str,
        organisation: &str,
    ) -> Result<ActivationRequest, LicenceError> {
        // 1.0.1: the customer no longer types a key. An empty key means "the issuer makes one".
        let key = if licence_key.trim().is_empty() {
            String::new()
        } else {
            keys::normalise_key(licence_key).ok_or(LicenceError::InvalidKey)?
        };
        let organisation_name = clean_organisation(organisation)?;
        let machine_id = self.machine_id.clone()?;
        Ok(ActivationRequest {
            request_version: 1,
            machine_id,
            licence_key: key,
            organisation_name,
            created_at_utc: now_utc_rfc3339(),
        })
    }

    fn activate(&self, response: &ActivationResponse) -> Result<LicenceInfo, LicenceError> {
        self.check(response)?;
        let json = serde_json::to_vec_pretty(response).map_err(|_| LicenceError::Storage)?;
        write_atomic(&self.licence_path(), &json).map_err(|e| {
            tracing::warn!("could not save the licence: {e}");
            LicenceError::Storage
        })?;
        Ok(self.info())
    }
}

/// Mirror used by tests elsewhere in the workspace.
pub fn memory_mirror() -> Box<dyn Mirror> {
    Box::new(store::MemoryMirror::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::sync::Arc;
    use test_keys::test_signing_key;

    const MACHINE: &str = "AAAAAAAA-BBBBBBBB-CCCCCCCC-DDDDDDDD";
    const T0: i64 = 1_800_000_000;

    fn key() -> String {
        keys::make_key([3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 8, 9, 7, 9])
    }

    struct Rig {
        mgr: OfflineLicenseManager,
        clock: Arc<AtomicI64>,
        dir: PathBuf,
    }

    fn rig(name: &str, machine: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("cv-lic-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let clock = Arc::new(AtomicI64::new(T0));
        let c = clock.clone();
        let mgr = OfflineLicenseManager::new(
            test_signing_key().verifying_key(),
            Ok(machine.to_string()),
            TrialStore::new(dir.clone(), memory_mirror(), TRIAL_SCAN_LIMIT),
            Box::new(move || c.load(Ordering::SeqCst)),
        );
        Rig { mgr, clock, dir }
    }

    fn issue(request: &ActivationRequest) -> ActivationResponse {
        // What `keygen-cli sign-request` does.
        sign_activation_response(
            &test_signing_key(),
            &request.machine_id,
            &request.licence_key,
            &request.organisation_name,
            "2026-12-06T10:00:00Z",
        )
    }

    #[test]
    fn round_trip_request_sign_import() {
        let r = rig("roundtrip", MACHINE);
        assert_eq!(r.mgr.info().status, LicenceStatus::Trial);
        let req = r
            .mgr
            .create_request(&key().to_lowercase(), "  Mehta & Associates  ")
            .unwrap();
        assert_eq!(req.machine_id, MACHINE);
        assert_eq!(req.licence_key, key());
        // The request travels as JSON, the response comes back as pasted text.
        let req: ActivationRequest =
            serde_json::from_str(&serde_json::to_string(&req).unwrap()).unwrap();
        let text = serde_json::to_string_pretty(&issue(&req)).unwrap();
        let response = parse_response(&text).unwrap();
        let info = r.mgr.activate(&response).unwrap();
        assert_eq!(info.status, LicenceStatus::Licensed);
        assert_eq!(info.organisation.as_deref(), Some("Mehta & Associates"));
        assert_eq!(info.report_label(), "Mehta & Associates");
        assert_eq!(info.licence_id.as_deref().map(str::len), Some(16));
        assert!(info
            .licence_key_masked
            .unwrap()
            .starts_with("****-****-****-"));
        assert!(r.mgr.can_start_scan());
        assert_eq!(r.mgr.trial_group_limit(), None);
        // Survives a restart: a new manager over the same folder is still licensed.
        let again = OfflineLicenseManager::new(
            test_signing_key().verifying_key(),
            Ok(MACHINE.to_string()),
            TrialStore::new(r.dir.clone(), memory_mirror(), TRIAL_SCAN_LIMIT),
            Box::new(|| T0),
        );
        assert_eq!(again.info().status, LicenceStatus::Licensed);
        let _ = std::fs::remove_dir_all(r.dir);
    }

    #[test]
    fn licence_id_ignores_formatting() {
        let r = rig("id", MACHINE);
        let req = r.mgr.create_request(&key(), "Org").unwrap();
        let resp = issue(&req);
        let compact = parse_response(&serde_json::to_string(&resp).unwrap()).unwrap();
        let pretty = parse_response(&serde_json::to_string_pretty(&resp).unwrap()).unwrap();
        assert_eq!(licence_id(&compact), licence_id(&pretty));
        let mut other = resp.clone();
        other.organisation_name = "Other".into();
        assert_ne!(licence_id(&other), licence_id(&resp));
        let _ = std::fs::remove_dir_all(r.dir);
    }

    #[test]
    fn tampered_signature_or_fields_are_rejected() {
        let r = rig("tamper", MACHINE);
        let req = r.mgr.create_request(&key(), "Org").unwrap();
        let good = issue(&req);

        let mut org = good.clone();
        org.organisation_name = "Someone Else".into();
        assert_eq!(r.mgr.activate(&org), Err(LicenceError::InvalidResponse));

        let mut sig = good.clone();
        let flipped = if sig.signature_hex.starts_with('0') {
            '1'
        } else {
            '0'
        };
        sig.signature_hex.replace_range(0..1, &flipped.to_string());
        assert_eq!(r.mgr.activate(&sig), Err(LicenceError::InvalidResponse));

        let mut junk = good.clone();
        junk.signature_hex = "zz".into();
        assert_eq!(r.mgr.activate(&junk), Err(LicenceError::InvalidResponse));

        // Signed by some other key.
        let forged = sign_activation_response(
            &SigningKey::from_bytes(&[5u8; 32]),
            MACHINE,
            &key(),
            "Org",
            "2026-12-06T10:00:00Z",
        );
        assert_eq!(r.mgr.activate(&forged), Err(LicenceError::InvalidResponse));

        // A response with a malformed key is refused even when correctly signed.
        let bad_key = sign_activation_response(
            &test_signing_key(),
            MACHINE,
            "SC-ABCD-1234",
            "Org",
            "2026-12-06T10:00:00Z",
        );
        assert_eq!(r.mgr.activate(&bad_key), Err(LicenceError::InvalidResponse));

        assert_eq!(r.mgr.info().status, LicenceStatus::Trial);
        assert!(!r.dir.join(LICENCE_FILE).exists());
        let _ = std::fs::remove_dir_all(r.dir);
    }

    #[test]
    fn response_for_another_machine_is_refused() {
        let r = rig("machine", MACHINE);
        let other = sign_activation_response(
            &test_signing_key(),
            "11111111-22222222-33333333-44444444",
            &key(),
            "Org",
            "2026-12-06T10:00:00Z",
        );
        assert_eq!(r.mgr.activate(&other), Err(LicenceError::WrongComputer));
        assert!(!r.dir.join(LICENCE_FILE).exists());
        let _ = std::fs::remove_dir_all(r.dir);
    }

    #[test]
    fn licence_copied_to_another_computer_reads_invalid() {
        let r = rig("copied", MACHINE);
        let req = r.mgr.create_request(&key(), "Org").unwrap();
        r.mgr.activate(&issue(&req)).unwrap();
        let moved = OfflineLicenseManager::new(
            test_signing_key().verifying_key(),
            Ok("11111111-22222222-33333333-44444444".into()),
            TrialStore::new(r.dir.clone(), memory_mirror(), TRIAL_SCAN_LIMIT),
            Box::new(|| T0),
        );
        let info = moved.info();
        assert_eq!(info.status, LicenceStatus::Invalid);
        assert_eq!(info.report_label(), "TRIAL VERSION");
        assert!(!moved.can_start_scan());
        let _ = std::fs::remove_dir_all(r.dir);
    }

    #[test]
    fn damaged_licence_file_reads_invalid() {
        let r = rig("damaged", MACHINE);
        std::fs::create_dir_all(&r.dir).unwrap();
        std::fs::write(r.dir.join(LICENCE_FILE), "{ not json").unwrap();
        assert_eq!(r.mgr.info().status, LicenceStatus::Invalid);
        let _ = std::fs::remove_dir_all(r.dir);
    }

    #[test]
    fn a_request_can_have_no_key() {
        let r = rig("nokey", MACHINE);
        for empty in ["", "   "] {
            let req = r.mgr.create_request(empty, "Org").unwrap();
            assert_eq!(req.licence_key, "");
            let parsed = parse_request(&request_code(&req).unwrap()).unwrap();
            assert_eq!(parsed.licence_key, "");
            assert_eq!(parsed.organisation_name, "Org");
        }
        assert_eq!(
            r.mgr.create_request("SC-ABCD-1234", "Org").unwrap_err(),
            LicenceError::InvalidKey
        );
        let _ = std::fs::remove_dir_all(r.dir);
    }

    #[test]
    fn request_validation() {
        let r = rig("request", MACHINE);
        assert_eq!(
            r.mgr.create_request("SC-ABCD-1234", "Org").unwrap_err(),
            LicenceError::InvalidKey
        );
        let mut bad_check = key();
        let last = bad_check.pop().unwrap();
        bad_check.push(if last == '0' { '1' } else { '0' });
        assert_eq!(
            r.mgr.create_request(&bad_check, "Org").unwrap_err(),
            LicenceError::InvalidKey
        );
        assert_eq!(
            r.mgr.create_request(&key(), "   ").unwrap_err(),
            LicenceError::InvalidOrganisation
        );
        assert_eq!(
            r.mgr.create_request(&key(), "A | B").unwrap_err(),
            LicenceError::InvalidOrganisation
        );
        assert_eq!(
            r.mgr.create_request(&key(), &"x".repeat(500)).unwrap_err(),
            LicenceError::InvalidOrganisation
        );
        let _ = std::fs::remove_dir_all(r.dir);
    }

    #[test]
    fn trial_counts_completed_scans_only_and_exhausts_after_two() {
        let r = rig("count", MACHINE);
        let info = r.mgr.info();
        assert_eq!(
            (info.status, info.scans_used, info.scans_allowed),
            (LicenceStatus::Trial, 0, 2)
        );
        assert_eq!(r.mgr.trial_group_limit(), Some(50));
        // Asking whether a scan may start does not count it.
        assert!(r.mgr.can_start_scan());
        assert_eq!(r.mgr.info().scans_used, 0);
        r.mgr.record_completed_scan();
        let info = r.mgr.info();
        assert_eq!(
            (info.status, info.scans_used, info.scans_remaining()),
            (LicenceStatus::Trial, 1, 1)
        );
        r.mgr.record_completed_scan();
        assert_eq!(r.mgr.info().status, LicenceStatus::TrialExhausted);
        assert!(!r.mgr.can_start_scan());
        assert_eq!(r.mgr.trial_group_limit(), None);
        r.mgr.record_completed_scan(); // never goes past the allowance
        assert_eq!(r.mgr.info().scans_used, 2);
        let _ = std::fs::remove_dir_all(r.dir);
    }

    #[test]
    fn exhausted_trial_becomes_licensed_after_activation_and_stops_counting() {
        let r = rig("upgrade", MACHINE);
        r.mgr.record_completed_scan();
        r.mgr.record_completed_scan();
        assert!(!r.mgr.can_start_scan());
        let req = r.mgr.create_request(&key(), "Org").unwrap();
        r.mgr.activate(&issue(&req)).unwrap();
        assert!(r.mgr.can_start_scan());
        r.mgr.record_completed_scan();
        assert_eq!(r.mgr.info().scans_used, 2);
        let _ = std::fs::remove_dir_all(r.dir);
    }

    #[test]
    fn clock_rollback_fails_closed_and_stays_closed() {
        let r2 = rig("rollback", MACHINE);
        r2.clock.store(T0 + 5 * 86400, Ordering::SeqCst);
        assert_eq!(r2.mgr.info().status, LicenceStatus::Trial);
        r2.clock.store(T0, Ordering::SeqCst); // five days back
        assert_eq!(r2.mgr.info().status, LicenceStatus::TrialExhausted);
        r2.clock.store(T0 + 6 * 86400, Ordering::SeqCst);
        assert_eq!(r2.mgr.info().status, LicenceStatus::TrialExhausted);
        let _ = std::fs::remove_dir_all(r2.dir);
    }

    #[test]
    fn a_licence_survives_a_wrong_clock() {
        let r = rig("clock-licence", MACHINE);
        let req = r.mgr.create_request(&key(), "Org").unwrap();
        r.mgr.activate(&issue(&req)).unwrap();
        r.clock.store(T0 + 10 * 86400, Ordering::SeqCst);
        r.mgr.info();
        r.clock.store(T0 - 10 * 86400, Ordering::SeqCst);
        assert_eq!(r.mgr.info().status, LicenceStatus::Licensed);
        let _ = std::fs::remove_dir_all(r.dir);
    }

    #[test]
    fn failed_save_does_not_give_a_scan_back() {
        let r = rig("nosave", MACHINE);
        r.mgr.record_completed_scan();
        // Make the data folder unusable: a file where the folder should be.
        let _ = std::fs::remove_dir_all(&r.dir);
        std::fs::write(&r.dir, b"x").unwrap();
        r.mgr.record_completed_scan();
        assert_eq!(r.mgr.info().status, LicenceStatus::TrialExhausted);
        let _ = std::fs::remove_file(&r.dir);
    }

    #[test]
    fn unreadable_machine_id_blocks_requests_but_not_the_trial() {
        let dir = std::env::temp_dir().join(format!("cv-lic-{}-nomachine", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mgr = OfflineLicenseManager::new(
            test_signing_key().verifying_key(),
            Err(LicenceError::Storage),
            TrialStore::new(dir.clone(), memory_mirror(), TRIAL_SCAN_LIMIT),
            Box::new(|| T0),
        );
        assert!(mgr.can_start_scan());
        assert_eq!(
            mgr.create_request(&key(), "Org").unwrap_err(),
            LicenceError::Storage
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
