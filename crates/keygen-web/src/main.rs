//! ClearVault CA Licence Console: a local web page for issuing licences.
//! Internal-only. Never distribute this program to end users.

use keygen_web::{handle, new_token, AppState, Request, CSP, MAX_BODY};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process;

struct Options {
    private_key: Option<String>,
    register: Option<String>,
    allow_test_key: bool,
    no_browser: bool,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        private_key: None,
        register: None,
        allow_test_key: false,
        no_browser: false,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--private-key" => {
                o.private_key = Some(it.next().ok_or("Missing value for --private-key")?.clone())
            }
            "--register" => {
                o.register = Some(it.next().ok_or("Missing value for --register")?.clone())
            }
            "--allow-test-key" => o.allow_test_key = true,
            "--no-browser" => o.no_browser = true,
            "-h" | "--help" => {
                println!(
                    "ClearVault CA Licence Console\n\n\
                     USAGE: keygen-web [--private-key <file>] [--register <file.csv>] [--no-browser]\n\n\
                     Default private key: private_key.hex next to this program.\n\
                     Default register: licence_register.csv next to the private key."
                );
                process::exit(0);
            }
            other => return Err(format!("Unknown option '{other}'. Run with --help.")),
        }
    }
    Ok(o)
}

fn start(args: &[String]) -> Result<(), String> {
    let o = parse_args(args)?;
    let spec = match &o.private_key {
        Some(p) => p.clone(),
        None => std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.join("private_key.hex")))
            .unwrap_or_else(|| PathBuf::from("private_key.hex"))
            .to_string_lossy()
            .into_owned(),
    };
    let test_key = spec == "test";
    if test_key && !o.allow_test_key {
        return Err(
            "The built-in TEST key is only for testing. Use your private_key.hex file.".into(),
        );
    }
    if !test_key && !Path::new(&spec).is_file() {
        return Err(format!(
            "Private key file not found: {spec}\n\
             Put private_key.hex in the same folder as this program, or use --private-key <file>."
        ));
    }
    let signing_key = keygen_cli::load_signing_key(&spec)
        .map_err(|e| format!("The private key file is not usable ({e})."))?;
    let register_path = keygen_cli::register_path(o.register.as_deref(), Some(&spec));

    let server = tiny_http::Server::http("127.0.0.1:0")
        .map_err(|e| format!("Cannot start the local server: {e}"))?;
    let port = server
        .server_addr()
        .to_ip()
        .map(|a| a.port())
        .ok_or("Cannot determine the local port.")?;
    let token = new_token()?;
    let state = AppState {
        signing_key,
        test_key,
        register_path,
        token: token.clone(),
        port,
    };

    let url = format!("http://127.0.0.1:{port}/#{token}");
    println!("ClearVault CA Licence Console");
    if test_key {
        println!(
            "WARNING: using the built-in TEST key. Never issue a licence to a customer with it."
        );
    }
    println!("Register: {}", state.register_path.display());
    println!("Open this address in your browser:\n  {url}");
    if !o.no_browser {
        open_browser(&url);
    }
    println!("Keep this window open while you use the page. Close it to stop.");

    for mut rq in server.incoming_requests() {
        let header = |name: &str| {
            rq.headers()
                .iter()
                .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
                .map(|h| h.value.as_str().to_string())
        };
        let too_big = rq.body_length().is_some_and(|n| n > MAX_BODY);
        let request_head = (header("Host"), header("Origin"), header("X-Keygen-Token"));
        let mut body = Vec::new();
        if too_big {
            body.resize(MAX_BODY + 1, 0);
        } else {
            // Bounded read: never more than the limit plus one byte.
            let _ = rq
                .as_reader()
                .take(MAX_BODY as u64 + 1)
                .read_to_end(&mut body);
        }
        let req = Request {
            method: rq.method().as_str().to_string(),
            path: rq.url().to_string(),
            host: request_head.0,
            origin: request_head.1,
            token: request_head.2,
            body,
        };
        let resp = handle(&state, &req);
        let mut out = tiny_http::Response::from_string(resp.body).with_status_code(resp.status);
        for (k, v) in [
            ("Content-Type", resp.content_type),
            ("Content-Security-Policy", CSP),
            ("X-Content-Type-Options", "nosniff"),
            ("Cache-Control", "no-store"),
        ] {
            if let Ok(h) = tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()) {
                out = out.with_header(h);
            }
        }
        let _ = rq.respond(out);
    }
    Ok(())
}

#[cfg(windows)]
fn open_browser(url: &str) {
    use std::os::windows::process::CommandExt;
    let _ = process::Command::new("cmd")
        .raw_arg(format!("/C start \"\" \"{url}\""))
        .spawn();
}

#[cfg(not(windows))]
fn open_browser(_url: &str) {}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = start(&args) {
        eprintln!("Error: {e}");
        // Keep the window readable when double-clicked.
        eprintln!("\nPress Enter to close.");
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
        process::exit(1);
    }
}
