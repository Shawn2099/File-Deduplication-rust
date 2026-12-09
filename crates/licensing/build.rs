//! Picks the public key compiled into the app.
//!
//! * `keys/production_public_key.hex` present: that key is used (any profile).
//! * Absent: the TEST key is used, but only for debug builds/tests, or when
//!   `SOLECOPY_ALLOW_TEST_KEY=1` is set (local release test builds).
//! * Release build of the app (feature `release-guard`) with neither: the build fails.
use std::{env, fs, path::Path};

const TEST_KEY_HEX: &str = "c220b11025c097625a1f8f23282eb2d5b803538905f0fa1018cc40a72f2670b7";

fn main() {
    let manifest = env::var("CARGO_MANIFEST_DIR")
        .unwrap_or_else(|e| panic!("CARGO_MANIFEST_DIR not set: {e}"));
    let key_file = Path::new(&manifest).join("keys/production_public_key.hex");
    println!("cargo:rerun-if-changed=keys/production_public_key.hex");
    println!("cargo:rerun-if-env-changed=SOLECOPY_ALLOW_TEST_KEY");

    let (hex, is_test) = match fs::read_to_string(&key_file) {
        Ok(text) => {
            let hex = text.trim().to_lowercase();
            if hex.len() != 64 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                panic!(
                    "\n\n{} must contain exactly 64 hex characters (the public key from `keygen-cli generate-keys`).\n",
                    key_file.display()
                );
            }
            if hex == TEST_KEY_HEX {
                panic!("\n\nproduction_public_key.hex contains the TEST key. Use the real production public key.\n");
            }
            (hex, false)
        }
        Err(_) => {
            let guard = env::var_os("CARGO_FEATURE_RELEASE_GUARD").is_some();
            let debug = env::var("PROFILE").map(|p| p == "debug").unwrap_or(true);
            let allowed = env::var("SOLECOPY_ALLOW_TEST_KEY")
                .map(|v| v == "1")
                .unwrap_or(false);
            if guard && !debug && !allowed {
                panic!(
                    "\n\nRELEASE BUILD BLOCKED: no production public key.\n\
                     Put the 64-hex-character public key in:\n  {}\n\
                     (see docs/LICENSING_GUIDE.md). For a LOCAL TEST build only, set SOLECOPY_ALLOW_TEST_KEY=1.\n",
                    key_file.display()
                );
            }
            (TEST_KEY_HEX.to_string(), true)
        }
    };

    let out_dir = env::var("OUT_DIR").unwrap_or_else(|e| panic!("OUT_DIR not set: {e}"));
    let out = Path::new(&out_dir).join("public_key_hex.txt");
    if let Err(e) = fs::write(&out, hex) {
        panic!("cannot write {}: {e}", out.display());
    }
    println!("cargo:rustc-env=SOLECOPY_KEY_IS_TEST={is_test}");
}
