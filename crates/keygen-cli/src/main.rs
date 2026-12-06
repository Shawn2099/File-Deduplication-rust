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
use std::path::Path;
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
  keygen-cli sign-request --private-key <hex|path> --request <file.cvreq> [--org <name>] [--out <file.cvresp>]
  keygen-cli sign-manual  --private-key <hex|path> --machine-id <id> --key <licence_key> --org <name> [--out <file.cvresp>]
  keygen-cli verify       --public-key <hex|path> --response <file.cvresp>

  --org on sign-request overrides the organisation written in the request.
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
    let signing_key = SigningKey::generate(&mut UnwrapErr(SysRng));
    let verifying_key = signing_key.verifying_key();

    let priv_hex = hex::encode(signing_key.to_bytes());
    let pub_hex = hex::encode(verifying_key.to_bytes());

    if let Some(dir) = flag_value(args, "--out-dir") {
        let out_dir = Path::new(&dir);
        fs::create_dir_all(out_dir).map_err(|e| format!("Cannot create '{dir}': {e}"))?;
        fs::write(out_dir.join("private_key.hex"), &priv_hex)
            .map_err(|e| format!("Failed writing private_key.hex: {e}"))?;
        fs::write(out_dir.join("public_key.hex"), &pub_hex)
            .map_err(|e| format!("Failed writing public_key.hex: {e}"))?;
        println!("Keys written to {}", out_dir.display());
    } else {
        println!("PRIVATE_KEY_HEX={priv_hex}");
        println!("PUBLIC_KEY_HEX={pub_hex}");
    }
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
    if req.machine_id.trim().is_empty() {
        return Err("The request has no machine ID.".into());
    }
    let org = org_override.unwrap_or(&req.organisation_name).trim();
    if org.is_empty() {
        return Err("No organisation: the request has none and --org was not given.".into());
    }
    Ok(sign_activation_response(
        signing_key,
        &req.machine_id,
        &key,
        org,
        &now_utc_rfc3339(),
    ))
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
    emit_response(&resp, flag_value(args, "--out").as_deref())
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
    emit_response(&resp, flag_value(args, "--out").as_deref())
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
}
