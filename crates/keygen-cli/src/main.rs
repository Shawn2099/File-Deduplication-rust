//! Internal-only offline activation signing CLI for Innovizta Technologies.
//! Never distribute this binary to end users.

use domain::{ActivationRequest, ActivationResponse};
use ed25519_dalek::{SigningKey, VerifyingKey};
use getrandom::rand_core::UnwrapErr;
use getrandom::SysRng;
use licensing::keys::{make_key, normalise_key};
use licensing::{now_utc_rfc3339, sign_activation_response, verify_activation_signature};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

fn main() {
    if let Err(err) = run(env::args().skip(1).collect()) {
        eprintln!("Error: {err}");
        process::exit(1);
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        print_usage();
        return Ok(());
    };

    match cmd {
        "generate-keys" => cmd_generate_keys(&args[1..]),
        "new-key" => cmd_new_key(),
        "sign-request" => cmd_sign_request(&args[1..]),
        "sign-manual" => cmd_sign_manual(&args[1..]),
        "verify" => cmd_verify(&args[1..]),
        "-h" | "--help" | "help" => {
            print_usage();
            Ok(())
        }
        other => Err(format!("Unknown subcommand '{other}'. Run with --help.")),
    }
}

fn print_usage() {
    println!(
        "\
ClearVault CA Internal Offline Keygen CLI

USAGE:
  keygen-cli generate-keys [--out-dir <dir>]
  keygen-cli new-key
  keygen-cli sign-request --private-key <hex|path> --request <file.cvreq> [--org <name>] [--out <file.cvresp>] [--register <file.csv>]
  keygen-cli sign-manual  --private-key <hex|path> --machine-id <id> --key <licence_key> --org <name> [--out <file.cvresp>] [--register <file.csv>]
  keygen-cli verify       --public-key <hex|path> --response <file.cvresp>

  --org on sign-request overrides the organisation written in the request.
  --register: CSV log of issued licences (default: licence_register.csv next to the private key).
  --private-key test uses the built-in TEST key (matches the test public key in the app)."
    );
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

/// `test` means the built-in test key (for development only); anything else is hex or a file.
fn load_signing_key(spec: &str) -> Result<SigningKey, String> {
    if spec == "test" {
        eprintln!("WARNING: signing with the built-in TEST key. Never do this for a customer.");
        return Ok(licensing::test_keys::test_signing_key());
    }
    Ok(SigningKey::from_bytes(&read_hex_32(spec)?))
}

fn read_hex_32(spec: &str) -> Result<[u8; 32], String> {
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

fn cmd_generate_keys(args: &[String]) -> Result<(), String> {
    let out_dir = flag_value(args, "--out-dir");
    // Check before generating anything: never overwrite existing keys.
    if let Some(dir) = &out_dir {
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
    let priv_hex = hex::encode(signing_key.to_bytes());
    let pub_hex = hex::encode(signing_key.verifying_key().to_bytes());

    let Some(dir) = out_dir else {
        println!("PRIVATE_KEY_HEX={priv_hex}");
        println!("PUBLIC_KEY_HEX={pub_hex}");
        eprintln!("Tip: use --out-dir <folder> to save the keys to files instead.");
        return Ok(());
    };
    let out_dir = Path::new(&dir);
    fs::create_dir_all(out_dir).map_err(|e| format!("Cannot create '{dir}': {e}"))?;
    write_new(&out_dir.join("private_key.hex"), &priv_hex)?;
    write_new(&out_dir.join("public_key.hex"), &pub_hex)?;
    println!("Keys written to {}", out_dir.display());
    println!("  private_key.hex  SECRET. Signs licences.");
    println!("  public_key.hex   Safe to share. Goes into the app build.");
    println!("\nNext steps:");
    println!("  1. Back up private_key.hex on two separate offline media (e.g. two USB drives).");
    println!(
        "     Never email it, upload it, or commit it. Lose it and no new licence can be issued."
    );
    println!("  2. Copy public_key.hex to crates/licensing/keys/production_public_key.hex");
    println!("     in the app source, then build the release.");
    println!("  3. Keep private_key.hex off the build machine and out of the repository.");
    Ok(())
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

// ---- Licence register (CSV) ----

const REGISTER_HEADER: &str = "issued_at_utc,licence_key,organisation_name,machine_id,licence_id";

fn csv_field(s: &str) -> String {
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
fn parse_csv(text: &str) -> Vec<Vec<String>> {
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
fn other_machines_for_key(register_text: &str, licence_key: &str, machine_id: &str) -> Vec<String> {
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

/// Where the register goes: `--register`, else next to the private key file, else the
/// current folder (key given as hex or `test`).
fn register_path(args: &[String]) -> PathBuf {
    if let Some(p) = flag_value(args, "--register") {
        return PathBuf::from(p);
    }
    let dir = flag_value(args, "--private-key")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    dir.join("licence_register.csv")
}

/// Appends one line for an issued response. Warns (never fails) if the key was already
/// issued to a different machine.
fn append_register(path: &Path, resp: &ActivationResponse) -> Result<(), String> {
    use std::io::Write;
    let existing = fs::read_to_string(path).unwrap_or_default();
    let others = other_machines_for_key(&existing, &resp.licence_key, &resp.machine_id);
    if !others.is_empty() {
        eprintln!(
            "WARNING: licence key {} was already issued to a different computer ({}). \
             One computer per licence: check this is a genuine PC replacement.",
            resp.licence_key,
            others.join(", ")
        );
    }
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
    println!("Recorded in licence register {}", path.display());
    Ok(())
}

/// Signs a request: the key must be a valid `CVCA-...` key; the organisation is the override
/// if given, else the one written in the request.
fn issue_response(
    signing_key: &SigningKey,
    req: &ActivationRequest,
    org_override: Option<&str>,
) -> Result<ActivationResponse, String> {
    let key = normalise_key(&req.licence_key)
        .ok_or_else(|| "The licence key in the request is not valid.".to_string())?;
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
fn valid_machine_id(id: &str) -> bool {
    let parts: Vec<&str> = id.trim().split('-').collect();
    parts.len() == 4
        && parts.iter().all(|p| {
            p.len() == 8
                && p.chars()
                    .all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c))
        })
}

fn cmd_new_key() -> Result<(), String> {
    let mut random = [0u8; 15];
    getrandom::fill(&mut random).map_err(|e| format!("No random source: {e}"))?;
    println!("{}", make_key(random));
    Ok(())
}

fn cmd_sign_request(args: &[String]) -> Result<(), String> {
    let priv_spec =
        flag_value(args, "--private-key").ok_or_else(|| "Missing --private-key".to_string())?;
    let req_path = flag_value(args, "--request").ok_or_else(|| "Missing --request".to_string())?;

    let req_json = fs::read_to_string(&req_path)
        .map_err(|e| format!("Failed reading request '{req_path}': {e}"))?;
    let req: ActivationRequest =
        serde_json::from_str(req_json.trim().trim_start_matches('\u{feff}'))
            .map_err(|e| format!("Invalid request file: {e}"))?;

    let signing_key = load_signing_key(&priv_spec)?;
    let resp = issue_response(&signing_key, &req, flag_value(args, "--org").as_deref())?;
    emit_response(&resp, flag_value(args, "--out").as_deref())?;
    append_register(&register_path(args), &resp)
}

fn cmd_sign_manual(args: &[String]) -> Result<(), String> {
    let priv_spec =
        flag_value(args, "--private-key").ok_or_else(|| "Missing --private-key".to_string())?;
    let machine_id =
        flag_value(args, "--machine-id").ok_or_else(|| "Missing --machine-id".to_string())?;
    let key = flag_value(args, "--key").ok_or_else(|| "Missing --key".to_string())?;
    let org = flag_value(args, "--org").ok_or_else(|| "Missing --org".to_string())?;

    let req = ActivationRequest {
        request_version: 1,
        machine_id,
        licence_key: key,
        organisation_name: org,
        created_at_utc: now_utc_rfc3339(),
    };
    let resp = issue_response(&load_signing_key(&priv_spec)?, &req, None)?;
    emit_response(&resp, flag_value(args, "--out").as_deref())?;
    append_register(&register_path(args), &resp)
}

fn cmd_verify(args: &[String]) -> Result<(), String> {
    let pub_spec =
        flag_value(args, "--public-key").ok_or_else(|| "Missing --public-key".to_string())?;
    let resp_path =
        flag_value(args, "--response").ok_or_else(|| "Missing --response".to_string())?;

    let verifying_key = VerifyingKey::from_bytes(&read_hex_32(&pub_spec)?)
        .map_err(|e| format!("Invalid public key: {e}"))?;
    let resp_json = fs::read_to_string(&resp_path)
        .map_err(|e| format!("Failed reading response '{resp_path}': {e}"))?;
    let resp: ActivationResponse =
        serde_json::from_str(&resp_json).map_err(|e| format!("Invalid response JSON: {e}"))?;

    verify_activation_signature(&verifying_key, &resp)
        .map_err(|_| "INVALID: the signature does not match.".to_string())?;
    println!("VALID: {} ({})", resp.organisation_name, resp.machine_id);
    Ok(())
}

fn emit_response(resp: &ActivationResponse, out: Option<&str>) -> Result<(), String> {
    let json = serde_json::to_string_pretty(resp).map_err(|e| e.to_string())?;
    if let Some(path) = out {
        fs::write(path, &json).map_err(|e| format!("Failed writing '{path}': {e}"))?;
        println!("Signed activation response written to {path}");
    } else {
        println!("{json}");
    }
    Ok(())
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
            "CVCA-TEST-9999",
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
            licence_key: "CVCA-ABCD-1234".into(),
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
    fn generate_keys_writes_files_and_refuses_to_overwrite() {
        let dir = temp("gen");
        let args = vec!["--out-dir".to_string(), dir.to_string_lossy().into_owned()];
        cmd_generate_keys(&args).unwrap();
        let private = fs::read_to_string(dir.join("private_key.hex")).unwrap();
        let public = fs::read_to_string(dir.join("public_key.hex")).unwrap();
        let sk = SigningKey::from_bytes(&read_hex_32(&private).unwrap());
        assert_eq!(hex::encode(sk.verifying_key().to_bytes()), public);
        // Second run must fail and leave the keys untouched.
        assert!(cmd_generate_keys(&args)
            .unwrap_err()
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
        let args = vec![
            "--private-key".to_string(),
            kf.to_string_lossy().into_owned(),
        ];
        assert_eq!(register_path(&args), dir.join("licence_register.csv"));
        let _ = fs::remove_dir_all(dir);
    }
}
