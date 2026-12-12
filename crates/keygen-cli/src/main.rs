//! Internal-only offline activation signing CLI for Innovizta Technologies.
//! Never distribute this binary to end users.

use domain::ActivationResponse;
use ed25519_dalek::{SigningKey, VerifyingKey};
use keygen_cli::{
    append_register, generate_keys, issue_response, manual_request, new_licence_key,
    org_other_machines, parse_request, read_hex_32, register_path, response_code, response_json,
    verify_response_text,
};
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
SoleCopy Internal Offline Keygen CLI

USAGE:
  keygen-cli generate-keys [--out-dir <dir>]
  keygen-cli new-key
  keygen-cli sign-request --private-key <hex|path> (--request <file.screq> | --request-code <SCR1-code>) [--org <name>] [--out <file.scresp>] [--register <file.csv>]
  keygen-cli sign-manual  --private-key <hex|path> --machine-id <id> [--key <licence_key>] --org <name> [--out <file.scresp>] [--register <file.csv>]
  keygen-cli verify       --public-key <hex|path> --response <file.scresp>

  A request with no licence key (SoleCopy 1.0.1 and later) gets a new key when it is signed.
  --org on sign-request overrides the organisation written in the request.
  --register: CSV log of issued licences (default: licence_register.csv next to the private key).
  --private-key test uses the built-in TEST key (matches the test public key in the app)."
    );
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn load_signing_key(spec: &str) -> Result<SigningKey, String> {
    if spec == "test" {
        eprintln!("WARNING: signing with the built-in TEST key. Never do this for a customer.");
    }
    keygen_cli::load_signing_key(spec)
}

fn cmd_generate_keys(args: &[String]) -> Result<(), String> {
    let keys = generate_keys(flag_value(args, "--out-dir").as_deref())?;
    let Some(out_dir) = keys.written_to else {
        println!("PRIVATE_KEY_HEX={}", keys.private_hex);
        println!("PUBLIC_KEY_HEX={}", keys.public_hex);
        eprintln!("Tip: use --out-dir <folder> to save the keys to files instead.");
        return Ok(());
    };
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

fn register_for(args: &[String]) -> PathBuf {
    register_path(
        flag_value(args, "--register").as_deref(),
        flag_value(args, "--private-key").as_deref(),
    )
}

/// Records the response in the register and prints the duplicate-machine warning, if any.
fn record(path: &Path, resp: &ActivationResponse) -> Result<(), String> {
    let others = append_register(path, resp)?;
    if !others.is_empty() {
        eprintln!(
            "WARNING: licence key {} was already issued to a different computer ({}). \
             One computer per licence: check this is a genuine PC replacement.",
            resp.licence_key,
            others.join(", ")
        );
    }
    let same_org = org_other_machines(path, resp);
    if !same_org.is_empty() {
        eprintln!(
            "WARNING: organisation \"{}\" already has a licence on a different computer ({}). \
             One computer per licence: check this is a second purchase or a genuine PC replacement.",
            resp.organisation_name,
            same_org.join(", ")
        );
    }
    println!("Recorded in licence register {}", path.display());
    Ok(())
}

fn cmd_new_key() -> Result<(), String> {
    println!("{}", new_licence_key()?);
    Ok(())
}

fn cmd_sign_request(args: &[String]) -> Result<(), String> {
    let priv_spec =
        flag_value(args, "--private-key").ok_or_else(|| "Missing --private-key".to_string())?;
    let req_json = match (
        flag_value(args, "--request"),
        flag_value(args, "--request-code"),
    ) {
        (Some(path), _) => fs::read_to_string(&path)
            .map_err(|e| format!("Failed reading request '{path}': {e}"))?,
        (None, Some(code)) => code,
        (None, None) => return Err("Missing --request <file> or --request-code <code>".to_string()),
    };
    let req = parse_request(&req_json)?;

    let signing_key = load_signing_key(&priv_spec)?;
    let resp = issue_response(&signing_key, &req, flag_value(args, "--org").as_deref())?;
    emit_response(&resp, flag_value(args, "--out").as_deref())?;
    record(&register_for(args), &resp)
}

fn cmd_sign_manual(args: &[String]) -> Result<(), String> {
    let priv_spec =
        flag_value(args, "--private-key").ok_or_else(|| "Missing --private-key".to_string())?;
    let machine_id =
        flag_value(args, "--machine-id").ok_or_else(|| "Missing --machine-id".to_string())?;
    let key = flag_value(args, "--key").unwrap_or_default();
    let org = flag_value(args, "--org").ok_or_else(|| "Missing --org".to_string())?;

    let req = manual_request(&machine_id, &key, &org);
    let resp = issue_response(&load_signing_key(&priv_spec)?, &req, None)?;
    emit_response(&resp, flag_value(args, "--out").as_deref())?;
    record(&register_for(args), &resp)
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
    let resp = verify_response_text(&verifying_key, &resp_json)?;
    println!("VALID: {} ({})", resp.organisation_name, resp.machine_id);
    Ok(())
}

fn emit_response(resp: &ActivationResponse, out: Option<&str>) -> Result<(), String> {
    let json = response_json(resp)?;
    if let Some(path) = out {
        fs::write(path, &json).map_err(|e| format!("Failed writing '{path}': {e}"))?;
        println!("Signed activation response written to {path}");
    } else {
        println!("{json}");
    }
    println!("Activation code (send this to the customer):");
    println!("{}", response_code(resp)?);
    Ok(())
}
