//! Local web console for issuing SoleCopy licences.
//!
//! The handlers are pure: `handle(state, request) -> response`, so they are tested without
//! sockets. `main.rs` is the thin tiny_http loop around them. Internal-only.

use domain::ActivationResponse;
use ed25519_dalek::SigningKey;
use keygen_cli::{
    append_register, issue_response, manual_request, new_licence_key, org_other_machines,
    parse_request, public_key_hex, read_register_rows, response_json, verify_response_text,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;

/// Largest request body accepted.
pub const MAX_BODY: usize = 64 * 1024;

const INDEX_HTML: &str = include_str!("../ui/index.html");
const APP_JS: &str = include_str!("../ui/app.js");
const APP_CSS: &str = include_str!("../ui/app.css");

pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'";

pub struct AppState {
    pub signing_key: SigningKey,
    pub test_key: bool,
    pub register_path: PathBuf,
    pub token: String,
    pub port: u16,
}

/// What the HTTP layer hands over. `body` holds at most `MAX_BODY + 1` bytes.
pub struct Request {
    pub method: String,
    pub path: String,
    pub host: Option<String>,
    pub origin: Option<String>,
    pub token: Option<String>,
    pub body: Vec<u8>,
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
}

fn json_resp(status: u16, value: Value) -> Response {
    Response {
        status,
        content_type: "application/json; charset=utf-8",
        body: value.to_string(),
    }
}

fn error(status: u16, message: &str) -> Response {
    json_resp(status, json!({ "error": message }))
}

fn asset(content_type: &'static str, body: &str) -> Response {
    Response {
        status: 200,
        content_type,
        body: body.to_string(),
    }
}

/// Constant-time equality of two strings.
pub fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = (a.len() ^ b.len()) as u8;
    for i in 0..a.len().max(b.len()) {
        diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0);
    }
    diff == 0
}

/// A random 32-byte session token as hex.
pub fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("No random source: {e}"))?;
    Ok(hex::encode(bytes))
}

pub fn handle(state: &AppState, req: &Request) -> Response {
    // DNS rebinding and cross-site protection come first, for every route.
    let host_ok = req.host.as_deref() == Some(format!("127.0.0.1:{}", state.port).as_str());
    if !host_ok {
        return error(403, "Forbidden.");
    }
    if let Some(origin) = &req.origin {
        if origin != &format!("http://127.0.0.1:{}", state.port) {
            return error(403, "Forbidden.");
        }
    }
    if req.method.eq_ignore_ascii_case("OPTIONS") {
        return error(403, "Forbidden.");
    }
    let path = req.path.split(['?', '#']).next().unwrap_or("");
    let is_get = req.method.eq_ignore_ascii_case("GET");
    let is_post = req.method.eq_ignore_ascii_case("POST");

    match (path, is_get) {
        ("/", true) => return asset("text/html; charset=utf-8", INDEX_HTML),
        ("/app.js", true) => return asset("text/javascript; charset=utf-8", APP_JS),
        ("/app.css", true) => return asset("text/css; charset=utf-8", APP_CSS),
        _ => {}
    }
    if !path.starts_with("/api/") {
        return error(404, "Not found.");
    }
    let route_known = matches!(
        (path, is_get, is_post),
        ("/api/status" | "/api/register", true, _)
            | (
                "/api/new-key" | "/api/sign-request" | "/api/sign-manual" | "/api/verify",
                _,
                true
            )
    );
    if !route_known {
        return error(404, "Not found.");
    }
    match &req.token {
        Some(t) if ct_eq(t, &state.token) => {}
        _ => return error(403, "Forbidden."),
    }
    if req.body.len() > MAX_BODY {
        return error(413, "The request is too large.");
    }
    match path {
        "/api/status" => status(state),
        "/api/register" => register(state),
        "/api/new-key" => new_key(),
        "/api/sign-request" => with_body(&req.body, |b: SignRequestBody| sign_request(state, b)),
        "/api/sign-manual" => with_body(&req.body, |b: SignManualBody| sign_manual(state, b)),
        _ => with_body(&req.body, |b: VerifyBody| verify(state, b)),
    }
}

fn with_body<T: for<'de> Deserialize<'de>>(body: &[u8], f: impl FnOnce(T) -> Response) -> Response {
    match serde_json::from_slice::<T>(body) {
        Ok(v) => f(v),
        Err(_) => error(
            400,
            "The request was not understood. Some required details are missing.",
        ),
    }
}

#[derive(Deserialize)]
struct SignRequestBody {
    request_text: String,
    #[serde(default)]
    org_override: Option<String>,
}

#[derive(Deserialize)]
struct SignManualBody {
    machine_id: String,
    licence_key: String,
    organisation: String,
}

#[derive(Deserialize)]
struct VerifyBody {
    response_text: String,
}

fn status(state: &AppState) -> Response {
    let count = read_register_rows(&state.register_path)
        .map(|r| r.len())
        .unwrap_or(0);
    json_resp(
        200,
        json!({
            "public_key_fingerprint": public_key_hex(&state.signing_key)[..16],
            "test_key": state.test_key,
            "register_path": state.register_path.display().to_string(),
            "issued_count": count,
        }),
    )
}

fn new_key() -> Response {
    match new_licence_key() {
        Ok(k) => json_resp(200, json!({ "licence_key": k })),
        Err(e) => error(500, &e),
    }
}

fn register(state: &AppState) -> Response {
    match read_register_rows(&state.register_path) {
        Ok(rows) => {
            let rows: Vec<Value> = rows
                .into_iter()
                .rev()
                .map(|r| {
                    json!({
                        "issued_at_utc": r.issued_at_utc,
                        "licence_key": r.licence_key,
                        "organisation_name": r.organisation_name,
                        "machine_id": r.machine_id,
                        "licence_id": r.licence_id,
                    })
                })
                .collect();
            json_resp(200, json!({ "rows": rows }))
        }
        Err(e) => error(500, &e),
    }
}

fn sign_request(state: &AppState, body: SignRequestBody) -> Response {
    let req = match parse_request(&body.request_text) {
        Ok(r) => r,
        Err(_) => return error(
            400,
            "This does not look like a SoleCopy activation request (.screq file or SCR1- code).",
        ),
    };
    let org = body
        .org_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    issue(state, issue_response(&state.signing_key, &req, org))
}

fn sign_manual(state: &AppState, body: SignManualBody) -> Response {
    let req = manual_request(
        body.machine_id.trim(),
        body.licence_key.trim(),
        body.organisation.trim(),
    );
    issue(state, issue_response(&state.signing_key, &req, None))
}

/// Records an issued response in the register and builds the reply.
fn issue(state: &AppState, result: Result<ActivationResponse, String>) -> Response {
    let resp = match result {
        Ok(r) => r,
        Err(e) => return error(400, &e),
    };
    let text = match response_json(&resp) {
        Ok(t) => t,
        Err(e) => return error(500, &e),
    };
    let others = match append_register(&state.register_path, &resp) {
        Ok(o) => o,
        Err(e) => {
            return error(
                500,
                &format!("The licence was not issued because it could not be recorded. {e}"),
            )
        }
    };
    let mut warnings = Vec::new();
    if !others.is_empty() {
        warnings.push(format!(
            "This licence key was already activated on {} other computer(s): {}. \
             One computer per licence: check this is a genuine PC replacement.",
            others.len(),
            others.join(", ")
        ));
    }
    let same_org = org_other_machines(&state.register_path, &resp);
    if !same_org.is_empty() {
        warnings.push(format!(
            "This organisation already has a licence on {} other computer(s): {}. \
             One computer per licence: check this is a second purchase or a genuine PC replacement.",
            same_org.len(),
            same_org.join(", ")
        ));
    }
    json_resp(
        200,
        json!({
            "response_text": text,
            "activation_code": match licensing::response_code(&resp) {
                Ok(c) => c,
                Err(_) => return error(500, "Could not make the activation code."),
            },
            "file_name": file_name(&resp),
            "organisation": resp.organisation_name,
            "machine_id": resp.machine_id,
            "licence_key": resp.licence_key,
            "licence_id": licensing::licence_id(&resp),
            "warnings": warnings,
        }),
    )
}

/// `<org-safe>_<last4 of key>.scresp`
fn file_name(resp: &ActivationResponse) -> String {
    let mut org = String::new();
    for c in resp.organisation_name.chars() {
        if c.is_ascii_alphanumeric() {
            org.push(c);
        } else if !org.ends_with('_') {
            org.push('_');
        }
    }
    let org: String = org.trim_matches('_').chars().take(40).collect();
    let org = if org.is_empty() {
        "licence".to_string()
    } else {
        org
    };
    let key: Vec<char> = resp
        .licence_key
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let last4: String = key[key.len().saturating_sub(4)..].iter().collect();
    format!("{org}_{last4}.scresp")
}

fn verify(state: &AppState, body: VerifyBody) -> Response {
    let vk = state.signing_key.verifying_key();
    match verify_response_text(
        &vk,
        body.response_text.trim().trim_start_matches('\u{feff}'),
    ) {
        Ok(r) => json_resp(
            200,
            json!({
                "valid": true,
                "organisation": r.organisation_name,
                "machine_id": r.machine_id,
                "message": "Valid: this response was signed with your key.",
            }),
        ),
        Err(e) => json_resp(
            200,
            json!({
                "valid": false,
                "message": if e.starts_with("INVALID") {
                    "Not valid: the signature does not match your key (or the text was changed)."
                        .to_string()
                } else {
                    "This is not a SoleCopy activation response (.scresp).".to_string()
                },
            }),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::ActivationRequest;
    use licensing::keys::make_key;
    use licensing::test_keys::test_signing_key;

    const M1: &str = "AAAAAAAA-BBBBBBBB-CCCCCCCC-DDDDDDDD";
    const M2: &str = "11111111-22222222-33333333-44444444";
    const TOKEN: &str = "tok123";
    const PORT: u16 = 4567;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cv-kweb-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn state(dir: &std::path::Path) -> AppState {
        AppState {
            signing_key: test_signing_key(),
            test_key: true,
            register_path: dir.join("reg.csv"),
            token: TOKEN.into(),
            port: PORT,
        }
    }

    fn req(method: &str, path: &str, body: &str) -> Request {
        Request {
            method: method.into(),
            path: path.into(),
            host: Some(format!("127.0.0.1:{PORT}")),
            origin: None,
            token: Some(TOKEN.into()),
            body: body.as_bytes().to_vec(),
        }
    }

    fn call(s: &AppState, r: &Request) -> (u16, Value) {
        let resp = handle(s, r);
        (
            resp.status,
            serde_json::from_str(&resp.body).unwrap_or(Value::Null),
        )
    }

    fn screq(key: &str, machine: &str, org: &str) -> String {
        serde_json::to_string_pretty(&ActivationRequest {
            request_version: 1,
            machine_id: machine.into(),
            licence_key: key.into(),
            organisation_name: org.into(),
            created_at_utc: "2026-12-02T12:00:00Z".into(),
        })
        .unwrap()
    }

    fn sign(s: &AppState, text: &str, org: Option<&str>) -> (u16, Value) {
        let body = json!({ "request_text": text, "org_override": org }).to_string();
        call(s, &req("POST", "/api/sign-request", &body))
    }

    #[test]
    fn token_missing_or_wrong_is_forbidden() {
        let dir = temp("tok");
        let s = state(&dir);
        let mut r = req("GET", "/api/status", "");
        r.token = None;
        assert_eq!(call(&s, &r).0, 403);
        r.token = Some("wrong".into());
        assert_eq!(call(&s, &r).0, 403);
        r.token = Some(TOKEN.into());
        assert_eq!(call(&s, &r).0, 200);
        assert!(ct_eq("abc", "abc") && !ct_eq("abc", "abd") && !ct_eq("abc", "abcd"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn wrong_host_origin_and_options_are_forbidden() {
        let dir = temp("host");
        let s = state(&dir);
        for path in ["/", "/api/status"] {
            let mut r = req("GET", path, "");
            r.host = Some("evil.example:4567".into());
            assert_eq!(call(&s, &r).0, 403);
            r.host = Some("localhost:4567".into());
            assert_eq!(call(&s, &r).0, 403);
            r.host = None;
            assert_eq!(call(&s, &r).0, 403);
        }
        let mut r = req("GET", "/api/status", "");
        r.origin = Some("https://evil.example".into());
        assert_eq!(call(&s, &r).0, 403);
        r.origin = Some("null".into());
        assert_eq!(call(&s, &r).0, 403);
        r.origin = Some(format!("http://127.0.0.1:{PORT}"));
        assert_eq!(call(&s, &r).0, 200);
        assert_eq!(call(&s, &req("OPTIONS", "/api/status", "")).0, 403);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn oversized_body_is_413_and_unknown_paths_404() {
        let dir = temp("big");
        let s = state(&dir);
        let big = "x".repeat(MAX_BODY + 1);
        assert_eq!(call(&s, &req("POST", "/api/verify", &big)).0, 413);
        assert_eq!(call(&s, &req("GET", "/nope", "")).0, 404);
        assert_eq!(call(&s, &req("GET", "/api/nope", "")).0, 404);
        assert_eq!(call(&s, &req("POST", "/", "")).0, 404);
        assert_eq!(call(&s, &req("GET", "/app.js", "")).0, 200);
        assert_eq!(call(&s, &req("GET", "/app.css", "")).0, 200);
        assert_eq!(call(&s, &req("GET", "/", "")).0, 200);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sign_request_verifies_registers_and_warns_on_a_second_machine() {
        let dir = temp("sign");
        let s = state(&dir);
        let key = make_key([7; 15]);
        let (code, v) = sign(&s, &screq(&key, M1, "Iyer Associates"), None);
        assert_eq!(code, 200, "{v}");
        assert_eq!(v["warnings"].as_array().unwrap().len(), 0);
        assert_eq!(v["organisation"], "Iyer Associates");
        let last4: String = key
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        assert_eq!(v["file_name"], format!("Iyer_Associates_{last4}.scresp"));
        let resp = licensing::parse_response(v["response_text"].as_str().unwrap()).unwrap();
        assert!(
            licensing::verify_activation_signature(&test_signing_key().verifying_key(), &resp)
                .is_ok()
        );
        assert_eq!(read_register_rows(&s.register_path).unwrap().len(), 1);

        let (code, v) = sign(&s, &screq(&key, M2, "Iyer Associates"), None);
        assert_eq!(code, 200);
        let w = v["warnings"][0].as_str().unwrap();
        assert!(w.contains("already activated on 1 other computer(s)") && w.contains(M1));
        assert_eq!(read_register_rows(&s.register_path).unwrap().len(), 2);

        let (_, st) = call(&s, &req("GET", "/api/status", ""));
        assert_eq!(st["issued_count"], 2);
        assert_eq!(st["test_key"], true);
        assert_eq!(st["public_key_fingerprint"].as_str().unwrap().len(), 16);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_request_without_a_key_is_signed_with_a_new_key() {
        let dir = temp("nokey");
        let s = state(&dir);
        let (code, v) = sign(&s, &screq("", M1, "Iyer Associates"), None);
        assert_eq!(code, 200, "{v}");
        assert_eq!(v["warnings"].as_array().unwrap().len(), 0);
        let key = v["licence_key"].as_str().unwrap();
        assert_eq!(licensing::keys::normalise_key(key).as_deref(), Some(key));
        assert!(v["activation_code"].as_str().unwrap().starts_with("SCA1-"));

        // The same firm on a second computer is noticed by name, not by key.
        let (code, v) = sign(&s, &screq("", M2, " iyer associates "), None);
        assert_eq!(code, 200, "{v}");
        let warnings = v["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1);
        let w = warnings[0].as_str().unwrap();
        assert!(w.contains("organisation") && w.contains(M1));

        let body = json!({"machine_id": M1, "licence_key": "", "organisation": "Rao & Co"});
        let (c, v) = call(&s, &req("POST", "/api/sign-manual", &body.to_string()));
        assert_eq!(c, 200, "{v}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_request_code_gives_an_activation_code_that_matches_the_file() {
        let dir = temp("codes");
        let s = state(&dir);
        let key = make_key([6; 15]);
        let text = screq(&key, M1, "Rao & Co");
        let req_code = licensing::code::encode(licensing::code::REQUEST_PREFIX, text.as_bytes());
        let (c, v) = sign(&s, &req_code, None);
        assert_eq!(c, 200, "{v}");
        let act = v["activation_code"].as_str().unwrap();
        assert!(act.starts_with("SCA1-"));
        let bytes = licensing::code::decode("SCA1", act).unwrap();
        assert_eq!(bytes, v["response_text"].as_str().unwrap().as_bytes());
        // The verify route accepts the code too.
        let body = json!({ "response_text": act }).to_string();
        let (_, vv) = call(&s, &req("POST", "/api/verify", &body));
        assert_eq!(vv["valid"], true, "{vv}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn bad_input_is_a_400_with_a_plain_message() {
        let dir = temp("bad");
        let s = state(&dir);
        let key = make_key([8; 15]);
        let (c, v) = sign(&s, &screq(&key, "OTHER-PC", "Org"), None);
        assert_eq!(c, 400);
        assert!(v["error"].as_str().unwrap().contains("machine ID"));
        let (c, v) = sign(&s, &screq(&key, M1, "A|B"), None);
        assert_eq!(c, 400);
        assert!(v["error"].as_str().unwrap().contains("organisation"));
        let (c, v) = sign(&s, &screq("SC-ABCD-1234", M1, "Org"), None);
        assert_eq!(c, 400);
        assert!(v["error"].as_str().unwrap().contains("licence key"));
        let (c, _) = sign(&s, "not json", None);
        assert_eq!(c, 400);
        let (c, _) = call(&s, &req("POST", "/api/sign-request", "{}"));
        assert_eq!(c, 400);
        // Nothing was recorded.
        assert!(read_register_rows(&s.register_path).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn manual_activation_and_org_override() {
        let dir = temp("manual");
        let s = state(&dir);
        let key = make_key([9; 15]);
        let body = json!({"machine_id": M1, "licence_key": key, "organisation": " Rao & Co "});
        let (c, v) = call(&s, &req("POST", "/api/sign-manual", &body.to_string()));
        assert_eq!(c, 200, "{v}");
        assert_eq!(v["organisation"], "Rao & Co");
        let (_, v) = sign(&s, &screq(&key, M1, "Old Name"), Some("New Name"));
        assert_eq!(v["organisation"], "New Name");
        let (c, _) = call(&s, &req("POST", "/api/new-key", ""));
        assert_eq!(c, 200);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn verify_valid_and_tampered() {
        let dir = temp("verify");
        let s = state(&dir);
        let (_, v) = sign(&s, &screq(&make_key([5; 15]), M1, "Org One"), None);
        let text = v["response_text"].as_str().unwrap().to_string();
        let ask = |t: &str| {
            call(
                &s,
                &req(
                    "POST",
                    "/api/verify",
                    &json!({ "response_text": t }).to_string(),
                ),
            )
        };
        let (c, ok) = ask(&text);
        assert_eq!((c, ok["valid"].clone()), (200, json!(true)));
        assert_eq!(ok["organisation"], "Org One");
        let (_, bad) = ask(&text.replace("Org One", "Org Two"));
        assert_eq!(bad["valid"], false);
        let (_, junk) = ask("hello");
        assert_eq!(junk["valid"], false);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn register_is_newest_first_and_formulas_are_neutralised() {
        let dir = temp("reg");
        let s = state(&dir);
        let (_, empty) = call(&s, &req("GET", "/api/register", ""));
        assert_eq!(empty["rows"].as_array().unwrap().len(), 0);
        let k1 = make_key([1; 15]);
        let k2 = make_key([2; 15]);
        sign(&s, &screq(&k1, M1, "First"), None);
        sign(&s, &screq(&k2, M2, "=1+1"), None);
        let (_, v) = call(&s, &req("GET", "/api/register", ""));
        let rows = v["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["licence_key"], k2);
        assert_eq!(rows[1]["licence_key"], k1);
        let csv = std::fs::read_to_string(&s.register_path).unwrap();
        assert!(csv.contains("'=1+1"));
        assert!(!csv.contains(",=1+1"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
