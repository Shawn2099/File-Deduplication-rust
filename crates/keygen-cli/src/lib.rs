//! Reusable licence-issuing logic shared by `keygen-cli` and `keygen-web`.
//! Nothing here prints: callers decide how to show results.
//! Internal-only. Never distribute to end users.

use domain::{ActivationRequest, ActivationResponse};
use ed25519_dalek::{SigningKey, VerifyingKey};
use getrandom::rand_core::UnwrapErr;
use getrandom::SysRng;
use licensing::keys::{make_key, normalise_key};
use licensing::{now_utc_rfc3339, sign_activation_response, verify_activation_signature};
use std::fs;
use std::path::{Path, PathBuf};

/// `test` means the built-in test key (for development only); anything else is hex or a file.
/// The CLI prints its own warning for `test`.
pub fn load_signing_key(spec: &str) -> Result<SigningKey, String> {
    if spec == "test" {
        return Ok(licensing::test_keys::test_signing_key());
    }
    Ok(SigningKey::from_bytes(&read_hex_32(spec)?))
}

pub fn read_hex_32(spec: &str) -> Result<[u8; 32], String> {
    let raw = if Path::new(spec).exists() {
        fs::read_to_string(spec).map_err(|e| format!("Failed reading key file '{spec}': {e}"))?
    } else {
        spec.to_string()
    };
    let bytes = hex::decode(raw.trim()).map_err(|e| format!("Invalid hex key: {e}"))?;
    bytes
        .try_into()
        .map_err(|_| "Expected a 32-byte (64 hex chars) Ed25519 key".to_string())
}

/// A freshly generated key pair (hex) and, if written to disk, the folder.
pub struct GeneratedKeys {
    pub private_hex: String,
    pub public_hex: String,
    pub written_to: Option<PathBuf>,
}

/// Generates a key pair. With `out_dir`, writes `private_key.hex` and `public_key.hex` there
/// and refuses to overwrite existing keys.
pub fn generate_keys(out_dir: Option<&str>) -> Result<GeneratedKeys, String> {
    // Check before generating anything: never overwrite existing keys.
    if let Some(dir) = out_dir {
        for name in ["private_key.hex", "public_key.hex"] {
            if Path::new(dir).join(name).exists() {
                return Err(format!(
                    "{name} already exists in '{dir}'. Refusing to overwrite existing keys. \
                     Choose an empty folder."
                ));
            }
        }
    }
    let signing_key = SigningKey::generate(&mut UnwrapErr(SysRng));
    let private_hex = hex::encode(signing_key.to_bytes());
    let public_hex = hex::encode(signing_key.verifying_key().to_bytes());

    let Some(dir) = out_dir else {
        return Ok(GeneratedKeys {
            private_hex,
            public_hex,
            written_to: None,
        });
    };
    let out_dir = Path::new(dir);
    fs::create_dir_all(out_dir).map_err(|e| format!("Cannot create '{dir}': {e}"))?;
    write_new(&out_dir.join("private_key.hex"), &private_hex)?;
    write_new(&out_dir.join("public_key.hex"), &public_hex)?;
    Ok(GeneratedKeys {
        private_hex,
        public_hex,
        written_to: Some(out_dir.to_path_buf()),
    })
}

/// Writes a new file; fails if it already exists.
fn write_new(path: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("Cannot create {}: {e}", path.display()))?;
    f.write_all(text.as_bytes())
        .map_err(|e| format!("Failed writing {}: {e}", path.display()))
}

/// A new random `SC-...` licence key.
pub fn new_licence_key() -> Result<String, String> {
    let mut random = [0u8; 15];
    getrandom::fill(&mut random).map_err(|e| format!("No random source: {e}"))?;
    Ok(make_key(random))
}

/// Parses the text of a `.screq` file, or a request code (`SCR1-...`).
pub fn parse_request(text: &str) -> Result<ActivationRequest, String> {
    licensing::parse_request(text)
        .map_err(|_| "Invalid request: not a request file or a complete request code.".to_string())
}

/// The activation code (`SCA1-...`) for a response: the same bytes as the response file.
pub fn response_code(resp: &ActivationResponse) -> Result<String, String> {
    licensing::response_code(resp).map_err(|_| "Could not make the activation code.".to_string())
}

/// A request built by hand (manual activation).
pub fn manual_request(
    machine_id: &str,
    licence_key: &str,
    organisation: &str,
) -> ActivationRequest {
    ActivationRequest {
        request_version: 1,
        machine_id: machine_id.to_string(),
        licence_key: licence_key.to_string(),
        organisation_name: organisation.to_string(),
        created_at_utc: now_utc_rfc3339(),
    }
}

/// The exact `.scresp` file content.
pub fn response_json(resp: &ActivationResponse) -> Result<String, String> {
    serde_json::to_string_pretty(resp).map_err(|e| e.to_string())
}

/// Public key as hex.
pub fn public_key_hex(key: &SigningKey) -> String {
    hex::encode(key.verifying_key().to_bytes())
}

/// Checks a `.scresp` text against a public key. Returns the response if the signature holds.
pub fn verify_response_text(
    verifying_key: &VerifyingKey,
    text: &str,
) -> Result<ActivationResponse, String> {
    let resp: ActivationResponse = licensing::parse_response(text).map_err(|_| {
        "Invalid response: not a response file or a complete activation code.".to_string()
    })?;
    verify_activation_signature(verifying_key, &resp)
        .map_err(|_| "INVALID: the signature does not match.".to_string())?;
    Ok(resp)
}

// ---- Licence register (CSV) ----

pub const REGISTER_HEADER: &str =
    "issued_at_utc,licence_key,organisation_name,machine_id,licence_id";

pub fn csv_field(s: &str) -> String {
    // A cell starting with = + - @ (or tab/CR) is a formula in Excel: make it plain text.
    let s = &if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Parses CSV text (quotes, doubled quotes, newlines inside quotes) into rows.
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut field) = (Vec::new(), Vec::new(), String::new());
    let (mut quoted, mut chars) = (
        false,
        text.trim_start_matches('\u{feff}').chars().peekable(),
    );
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',', false) => row.push(std::mem::take(&mut field)),
            ('\r', false) => {}
            ('\n', false) => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            (c, _) => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Machine IDs this licence key was already issued to, other than `machine_id`.
pub fn other_machines_for_key(
    register_text: &str,
    licence_key: &str,
    machine_id: &str,
) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for row in parse_csv(register_text).iter().skip(1) {
        if row.len() >= 4
            && row[1] == licence_key
            && row[3] != machine_id
            && !found.contains(&row[3])
        {
            found.push(row[3].clone());
        }
    }
    found
}

/// Machine IDs in the register for the same organisation name (case and outer spaces ignored)
/// under a different licence key, other than `machine_id`. With keys made at signing time,
/// this is how a second computer for the same firm is noticed.
pub fn other_machines_for_org(
    register_text: &str,
    organisation: &str,
    licence_key: &str,
    machine_id: &str,
) -> Vec<String> {
    let org = organisation.trim().to_lowercase();
    let mut found: Vec<String> = Vec::new();
    for row in parse_csv(register_text).iter().skip(1) {
        if row.len() >= 4
            && row[2].trim().to_lowercase() == org
            && row[1] != licence_key
            && row[3] != machine_id
            && !found.contains(&row[3])
        {
            found.push(row[3].clone());
        }
    }
    found
}

/// The same check against the register file. A missing file is an empty register.
pub fn org_other_machines(path: &Path, resp: &ActivationResponse) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    other_machines_for_org(
        &text,
        &resp.organisation_name,
        &resp.licence_key,
        &resp.machine_id,
    )
}

/// Where the register goes: `register` if given, else next to the private key file, else the
/// current folder (key given as hex or `test`).
pub fn register_path(register: Option<&str>, private_key: Option<&str>) -> PathBuf {
    if let Some(p) = register {
        return PathBuf::from(p);
    }
    let dir = private_key
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    dir.join("licence_register.csv")
}

/// Appends one line for an issued response. Returns the other machine IDs this key was
/// already issued to (a warning for the caller to show; it never blocks the write).
pub fn append_register(path: &Path, resp: &ActivationResponse) -> Result<Vec<String>, String> {
    use std::io::Write;
    let existing = fs::read_to_string(path).unwrap_or_default();
    let others = other_machines_for_key(&existing, &resp.licence_key, &resp.machine_id);
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("Cannot open register {}: {e}", path.display()))?;
    let mut text = String::new();
    if existing.is_empty() {
        text.push_str(REGISTER_HEADER);
        text.push('\n');
    } else if !existing.ends_with('\n') {
        text.push('\n');
    }
    let line = [
        resp.issued_at_utc.as_str(),
        &resp.licence_key,
        &resp.organisation_name,
        &resp.machine_id,
        &licensing::licence_id(resp),
    ]
    .map(csv_field)
    .join(",");
    text.push_str(&line);
    text.push('\n');
    f.write_all(text.as_bytes())
        .map_err(|e| format!("Failed writing register {}: {e}", path.display()))?;
    Ok(others)
}

/// One issued licence as recorded in the register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterRow {
    pub issued_at_utc: String,
    pub licence_key: String,
    pub organisation_name: String,
    pub machine_id: String,
    pub licence_id: String,
}

/// Rows of the register in file order (oldest first). A missing file is an empty register.
pub fn read_register_rows(path: &Path) -> Result<Vec<RegisterRow>, String> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Cannot read register {}: {e}", path.display())),
    };
    Ok(parse_csv(&text)
        .into_iter()
        .skip(1)
        .filter(|r| r.len() >= 5)
        .map(|mut r| RegisterRow {
            licence_id: r.remove(4),
            machine_id: r.remove(3),
            organisation_name: r.remove(2),
            licence_key: r.remove(1),
            issued_at_utc: r.remove(0),
        })
        .collect())
}

/// Signs a request. A request with no licence key (SoleCopy 1.0.1 and later) gets a new key
/// made here; a request that has a key (1.0.0) keeps it, and it must be a valid `SC-...` key.
/// The organisation is the override if given, else the one written in the request.
pub fn issue_response(
    signing_key: &SigningKey,
    req: &ActivationRequest,
    org_override: Option<&str>,
) -> Result<ActivationResponse, String> {
    // A 1.0.1 request has no key: make one. A request that has a key (1.0.0) keeps it.
    let key = if req.licence_key.trim().is_empty() {
        new_licence_key()?
    } else {
        normalise_key(&req.licence_key)
            .ok_or_else(|| "The licence key in the request is not valid.".to_string())?
    };
    if !valid_machine_id(&req.machine_id) {
        return Err("The machine ID is not valid (expected four groups of 8 characters 0-9 A-F, as shown in the app).".into());
    }
    let org = org_override.unwrap_or(&req.organisation_name).trim();
    if org.is_empty() {
        return Err("No organisation: the request has none and --org was not given.".into());
    }
    // Same rules as the app: at most 120 characters, no '|' (field separator) or control characters.
    if org.chars().count() > 120 || org.chars().any(char::is_control) || org.contains('|') {
        return Err("The organisation name is not valid (at most 120 characters, no '|' or control characters).".into());
    }
    Ok(sign_activation_response(
        signing_key,
        &req.machine_id,
        &key,
        org,
        &now_utc_rfc3339(),
    ))
}

/// `XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX`, upper-case hex, as the app makes it.
pub fn valid_machine_id(id: &str) -> bool {
    let parts: Vec<&str> = id.trim().split('-').collect();
    parts.len() == 4
        && parts.iter().all(|p| {
            p.len() == 8
                && p.chars()
                    .all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{LicenceError, LicenceStatus, LicenseProvider};
    use licensing::store::TrialStore;
    use licensing::test_keys::test_signing_key;
    use licensing::OfflineLicenseManager;

    const MACHINE: &str = "AAAAAAAA-BBBBBBBB-CCCCCCCC-DDDDDDDD";

    fn app(tag: &str, machine: &str) -> (OfflineLicenseManager, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("cv-keygen-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mgr = OfflineLicenseManager::new(
            test_signing_key().verifying_key(),
            Ok(machine.to_string()),
            TrialStore::new(dir.clone(), licensing::memory_mirror(), 2),
            Box::new(|| 1_800_000_000),
        );
        (mgr, dir)
    }

    #[test]
    fn roundtrip_sign_and_verify() {
        let signing_key = SigningKey::from_bytes(&[11u8; 32]);
        let verifying_key = signing_key.verifying_key();
        let resp = sign_activation_response(
            &signing_key,
            "ABCD-1234",
            "SC-TEST-9999",
            "Test CA Firm",
            "2026-12-02T12:00:00Z",
        );
        assert!(verify_activation_signature(&verifying_key, &resp).is_ok());
    }

    #[test]
    fn app_request_file_to_keygen_response_file_to_app_import() {
        let (mgr, dir) = app("full", MACHINE);
        let key = make_key([9; 15]);
        let request = mgr.create_request(&key, "Iyer Associates").unwrap();
        // Through the files the two programs exchange.
        let req_text = serde_json::to_string_pretty(&request).unwrap();
        let req: ActivationRequest = serde_json::from_str(&req_text).unwrap();
        let resp = issue_response(&test_signing_key(), &req, None).unwrap();
        let resp_text = serde_json::to_string_pretty(&resp).unwrap();
        let parsed = licensing::parse_response(&resp_text).unwrap();
        let info = mgr.activate(&parsed).unwrap();
        assert_eq!(info.status, LicenceStatus::Licensed);
        assert_eq!(info.organisation.as_deref(), Some("Iyer Associates"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn request_code_to_activation_code_to_app_import() {
        let (mgr, dir) = app("codes", MACHINE);
        let key = make_key([8; 15]);
        let request = mgr.create_request(&key, "Iyer Associates").unwrap();
        // What the app shows, as the customer might paste it (wrapped by an email program).
        let req_code = licensing::request_code(&request).unwrap();
        assert!(req_code.starts_with("SCR1-"));
        let wrapped = req_code.replace("-", "-\r\n ").to_lowercase();
        let req = parse_request(&wrapped).unwrap();
        assert_eq!(req.machine_id, request.machine_id);
        let resp = issue_response(&test_signing_key(), &req, None).unwrap();
        let act_code = response_code(&resp).unwrap();
        assert!(act_code.starts_with("SCA1-"));
        // The code and the file hold the same bytes.
        assert_eq!(
            licensing::code::decode("SCA1", &act_code).unwrap(),
            response_json(&resp).unwrap().into_bytes()
        );
        let parsed = licensing::parse_response(&act_code.replace('-', "\n")).unwrap();
        let info = mgr.activate(&parsed).unwrap();
        assert_eq!(info.status, LicenceStatus::Licensed);
        assert_eq!(info.organisation.as_deref(), Some("Iyer Associates"));
        // Changing a character in the middle breaks the signature or the format.
        let mid = act_code.len() / 2;
        let mut bytes = act_code.clone().into_bytes();
        bytes[mid] = if bytes[mid] == b'7' { b'8' } else { b'7' };
        let tampered = String::from_utf8(bytes).unwrap();
        if tampered != act_code {
            let (other, dir2) = app("codes2", MACHINE);
            let bad = licensing::parse_response(&tampered)
                .map_err(|_| ())
                .and_then(|r| other.activate(&r).map_err(|_| ()));
            assert!(bad.is_err());
            let _ = fs::remove_dir_all(dir2);
        }
        // A cut-off code is refused outright.
        assert!(licensing::parse_response(&act_code[..act_code.len() - 20]).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn org_override_wins_and_a_missing_org_is_refused() {
        let key = make_key([2; 15]);
        let mut req = ActivationRequest {
            request_version: 1,
            machine_id: MACHINE.into(),
            licence_key: key,
            organisation_name: "From Request".into(),
            created_at_utc: now_utc_rfc3339(),
        };
        let resp = issue_response(&test_signing_key(), &req, Some("Override Ltd")).unwrap();
        assert_eq!(resp.organisation_name, "Override Ltd");
        req.organisation_name.clear();
        assert!(issue_response(&test_signing_key(), &req, None).is_err());
    }

    #[test]
    fn keygen_refuses_bad_keys_and_the_app_refuses_other_machines() {
        let mut req = ActivationRequest {
            request_version: 1,
            machine_id: MACHINE.into(),
            licence_key: "SC-ABCD-1234".into(),
            organisation_name: "Org".into(),
            created_at_utc: now_utc_rfc3339(),
        };
        assert!(issue_response(&test_signing_key(), &req, None).is_err());

        req.licence_key = make_key([4; 15]);
        let resp = issue_response(&test_signing_key(), &req, None).unwrap();
        let (other, dir) = app("other", "11111111-22222222-33333333-44444444");
        assert_eq!(other.activate(&resp), Err(LicenceError::WrongComputer));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_response_signed_with_another_key_is_refused_by_the_app() {
        let (mgr, dir) = app("forged", MACHINE);
        let req = mgr.create_request(&make_key([5; 15]), "Org").unwrap();
        let forged = issue_response(&SigningKey::from_bytes(&[3u8; 32]), &req, None).unwrap();
        assert_eq!(mgr.activate(&forged), Err(LicenceError::InvalidResponse));
        let _ = fs::remove_dir_all(dir);
    }

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cv-keygen-t-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn resp(key: &str, org: &str, machine: &str) -> ActivationResponse {
        sign_activation_response(
            &test_signing_key(),
            machine,
            key,
            org,
            "2026-12-02T12:00:00Z",
        )
    }

    #[test]
    fn register_cells_never_start_a_formula() {
        assert_eq!(csv_field("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(csv_field("+91"), "'+91");
        assert_eq!(csv_field("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(csv_field("Mehta & Co"), "Mehta & Co");
    }

    #[test]
    fn machine_id_must_look_like_the_apps() {
        assert!(valid_machine_id("AAAAAAAA-BBBBBBBB-CCCCCCCC-DDDDDDDD"));
        assert!(valid_machine_id("0123ABCD-4567EF01-89ABCDEF-01234567"));
        assert!(!valid_machine_id("=cmd|'/c calc'!A1"));
        assert!(!valid_machine_id("OTHER-PC"));
        assert!(!valid_machine_id("aaaaaaaa-bbbbbbbb-cccccccc-dddddddd"));
    }

    #[test]
    fn csv_quoting_round_trips() {
        let dir = temp("csv");
        let reg = dir.join("r.csv");
        let key = make_key([1; 15]);
        let r = resp(&key, "Rao, \"Iyer\" & Co\nLine2", MACHINE);
        append_register(&reg, &r).unwrap();
        let text = fs::read_to_string(&reg).unwrap();
        assert!(text.starts_with(REGISTER_HEADER));
        let rows = parse_csv(&text);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][1], key);
        assert_eq!(rows[1][2], "Rao, \"Iyer\" & Co\nLine2");
        assert_eq!(rows[1][3], MACHINE);
        assert_eq!(rows[1][4], licensing::licence_id(&r));
        assert_eq!(csv_field("plain"), "plain");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn register_appends_and_flags_a_second_machine() {
        let dir = temp("dup");
        let reg = dir.join("r.csv");
        let key = make_key([2; 15]);
        append_register(&reg, &resp(&key, "Org", MACHINE)).unwrap();
        let text = fs::read_to_string(&reg).unwrap();
        // Same machine again: not a conflict. Different machine: flagged.
        assert!(other_machines_for_key(&text, &key, MACHINE).is_empty());
        assert_eq!(
            other_machines_for_key(&text, &key, "OTHER-PC"),
            vec![MACHINE.to_string()]
        );
        assert!(other_machines_for_key(&text, &make_key([3; 15]), "OTHER-PC").is_empty());
        // Warning never blocks the write.
        append_register(&reg, &resp(&key, "Org", "OTHER-PC")).unwrap();
        assert_eq!(parse_csv(&fs::read_to_string(&reg).unwrap()).len(), 3);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_request_without_a_key_gets_a_new_key_and_activates() {
        let (mgr, dir) = app("nokey", MACHINE);
        let request = mgr.create_request("", "Org").unwrap();
        assert_eq!(request.licence_key, "");
        let resp = issue_response(&test_signing_key(), &request, None).unwrap();
        assert_eq!(
            normalise_key(&resp.licence_key),
            Some(resp.licence_key.clone())
        );
        let info = mgr.activate(&resp).unwrap();
        assert_eq!(info.status, LicenceStatus::Licensed);
        assert!(info.licence_key_masked.is_some());
        // Signing the same request again makes a different key.
        let again = issue_response(&test_signing_key(), &request, None).unwrap();
        assert_ne!(again.licence_key, resp.licence_key);
        // A request that already has a key (1.0.0) keeps exactly that key.
        let key = make_key([6; 15]);
        let old = mgr.create_request(&key, "Org").unwrap();
        let kept = issue_response(&test_signing_key(), &old, None).unwrap();
        assert_eq!(kept.licence_key, key);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_second_computer_for_the_same_organisation_is_noticed() {
        let dir = temp("org");
        let reg = dir.join("r.csv");
        let key = make_key([4; 15]);
        append_register(&reg, &resp(&key, "Iyer Associates", MACHINE)).unwrap();
        let text = fs::read_to_string(&reg).unwrap();
        let other_key = make_key([5; 15]);
        // Same firm (other case, outer spaces), different key, different computer: found.
        assert_eq!(
            other_machines_for_org(&text, "  IYER associates ", &other_key, "OTHER-PC"),
            vec![MACHINE.to_string()]
        );
        // Same computer, same key, or another firm: not found.
        assert!(other_machines_for_org(&text, "Iyer Associates", &other_key, MACHINE).is_empty());
        assert!(other_machines_for_org(&text, "Iyer Associates", &key, "OTHER-PC").is_empty());
        assert!(other_machines_for_org(&text, "Rao & Co", &other_key, "OTHER-PC").is_empty());
        // The file version agrees, and a missing file is an empty register.
        let r = resp(&other_key, "iyer associates", "OTHER-PC");
        assert_eq!(org_other_machines(&reg, &r), vec![MACHINE.to_string()]);
        assert!(org_other_machines(&dir.join("none.csv"), &r).is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn generate_keys_writes_files_and_refuses_to_overwrite() {
        let dir = temp("gen");
        let out = dir.to_string_lossy().into_owned();
        generate_keys(Some(&out)).unwrap();
        let private = fs::read_to_string(dir.join("private_key.hex")).unwrap();
        let public = fs::read_to_string(dir.join("public_key.hex")).unwrap();
        let sk = SigningKey::from_bytes(&read_hex_32(&private).unwrap());
        assert_eq!(hex::encode(sk.verifying_key().to_bytes()), public);
        // Second run must fail and leave the keys untouched.
        assert!(generate_keys(Some(&out))
            .err()
            .unwrap()
            .contains("Refusing to overwrite"));
        assert_eq!(
            fs::read_to_string(dir.join("private_key.hex")).unwrap(),
            private
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn register_defaults_next_to_the_private_key() {
        let dir = temp("path");
        let kf = dir.join("private_key.hex");
        fs::write(&kf, "00").unwrap();
        let k = kf.to_string_lossy().into_owned();
        assert_eq!(
            register_path(None, Some(&k)),
            dir.join("licence_register.csv")
        );
        assert_eq!(
            register_path(Some("x.csv"), Some(&k)),
            PathBuf::from("x.csv")
        );
        let _ = fs::remove_dir_all(dir);
    }
}
