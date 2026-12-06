//! Internal-only offline activation signing CLI for Innovizta Technologies.
//! Never distribute this binary to end users.

use domain::{ActivationRequest, ActivationResponse};
use ed25519_dalek::{SigningKey, VerifyingKey};
use getrandom::rand_core::UnwrapErr;
use getrandom::SysRng;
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
  keygen-cli sign-request --private-key <hex|path> --request <req.json> --org <name> [--out <resp.json>]
  keygen-cli sign-manual  --private-key <hex|path> --machine-id <id> --key <licence_key> --org <name> [--out <resp.json>]
  keygen-cli verify       --public-key <hex|path> --response <resp.json>"
    );
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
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

fn cmd_sign_request(args: &[String]) -> Result<(), String> {
    let priv_spec =
        flag_value(args, "--private-key").ok_or_else(|| "Missing --private-key".to_string())?;
    let req_path = flag_value(args, "--request").ok_or_else(|| "Missing --request".to_string())?;
    let org = flag_value(args, "--org").ok_or_else(|| "Missing --org".to_string())?;

    let req_json = fs::read_to_string(&req_path)
        .map_err(|e| format!("Failed reading request '{req_path}': {e}"))?;
    let req: ActivationRequest =
        serde_json::from_str(&req_json).map_err(|e| format!("Invalid request JSON: {e}"))?;

    let signing_key = SigningKey::from_bytes(&read_hex_32(&priv_spec)?);
    let resp = sign_activation_response(
        &signing_key,
        &req.machine_id,
        &req.licence_key,
        &org,
        &now_utc_rfc3339(),
    );

    emit_response(&resp, flag_value(args, "--out").as_deref())
}

fn cmd_sign_manual(args: &[String]) -> Result<(), String> {
    let priv_spec =
        flag_value(args, "--private-key").ok_or_else(|| "Missing --private-key".to_string())?;
    let machine_id =
        flag_value(args, "--machine-id").ok_or_else(|| "Missing --machine-id".to_string())?;
    let key = flag_value(args, "--key").ok_or_else(|| "Missing --key".to_string())?;
    let org = flag_value(args, "--org").ok_or_else(|| "Missing --org".to_string())?;

    let signing_key = SigningKey::from_bytes(&read_hex_32(&priv_spec)?);
    let resp = sign_activation_response(&signing_key, &machine_id, &key, &org, &now_utc_rfc3339());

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

    verify_activation_signature(&verifying_key, &resp).map_err(|e| e.to_string())?;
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
}
