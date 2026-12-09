//! Manual check against a real SMB share (ignored by default). Set `SOLECOPY_TEST_SHARE_DIR`
//! to a writable folder on a share, as `\\server\share\folder` or a mapped `Z:\folder`, then
//! run `cargo test --release -p core-engine --test share_probe -- --ignored --nocapture`.
//!
//! Optional, to check that rule 6 (same file under two names) holds across names:
//! * `SOLECOPY_TEST_SHARE_DIR2`: the same folder through another server name
//!   (`\\10.0.0.5\share\folder` and `\\fileserver\share\folder`);
//! * `SOLECOPY_TEST_LOCAL_DIR`: the same folder by its local path on the server itself
//!   (when the test runs on the file server).
//!
//! It creates two files of its own in that folder and checks what the delete code relies on:
//! the stored (canonical, plain) path form, the file id (`FileIdInfo`) over SMB, one identity
//! for one file whatever the name, the "no Recycle Bin" decision, and a permanent delete of
//! its own file. Nothing else is touched.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use core_engine::plain_path::plain_form;
use platform::delete::{
    bin_check, delete_permanently, identity, normal_absolute, BinCheck, FileIdentity, NoBinReason,
    PermanentOutcome,
};
use std::path::{Path, PathBuf};

/// Removes the probe's own files even when an assert fails.
struct Cleanup(Vec<PathBuf>);

impl Drop for Cleanup {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// The identity of `name` inside the folder named by environment variable `var`, read through
/// the stored (plain) form, when the variable is set.
fn identity_via(var: &str, name: &str) -> Option<(PathBuf, FileIdentity)> {
    let dir = PathBuf::from(std::env::var(var).ok()?);
    let stored = plain_form(&dunce::canonicalize(dir.join(name)).unwrap());
    let id = identity(&stored).expect("identity through the other name");
    Some((stored, id))
}

fn same(a: &FileIdentity, b: &FileIdentity) -> bool {
    a.volume_serial == b.volume_serial && a.file_id == b.file_id
}

#[test]
#[ignore = "needs SOLECOPY_TEST_SHARE_DIR (a writable folder on an SMB share)"]
fn real_share_file_can_be_identified_and_deleted() {
    let dir = PathBuf::from(std::env::var("SOLECOPY_TEST_SHARE_DIR").expect("set the folder"));
    let stamp = std::process::id();
    let (name_a, name_b) = (
        format!("solecopy-probe-{stamp}-a.txt"),
        format!("solecopy-probe-{stamp}-b.txt"),
    );
    let a = dir.join(&name_a);
    let b = dir.join(&name_b);
    let _cleanup = Cleanup(vec![a.clone(), b.clone()]);
    std::fs::write(&a, b"probe").unwrap();
    std::fs::write(&b, b"probe").unwrap();

    // What a scan stores (results.rs): canonical path, then the plain form.
    let stored_a = plain_form(&dunce::canonicalize(&a).unwrap());
    let stored_b = plain_form(&dunce::canonicalize(&b).unwrap());
    println!("stored: {}", stored_a.display());
    assert!(normal_absolute(&stored_a), "{}", stored_a.display());
    assert!(stored_a.to_string_lossy().starts_with(r"\\"));

    let ia = identity(&stored_a).expect("FileIdInfo over SMB");
    let ib = identity(&stored_b).expect("FileIdInfo over SMB");
    println!(
        "serial {:016x}, ids {:02x?} / {:02x?}",
        ia.volume_serial, ia.file_id, ib.file_id
    );
    assert_ne!(ia.file_id, [0; 16], "server returned no file id");
    assert_ne!(ia.file_id, ib.file_id, "two files share one id");
    assert!(!ia.is_link && !ia.is_directory);
    // The same name read twice gives the same identity (a stable id).
    assert!(same(&ia, &identity(&stored_a).unwrap()));

    // One file under another name must have the same identity, or rule 6 could not see that
    // a "kept" copy is the very file being deleted.
    for var in ["SOLECOPY_TEST_SHARE_DIR2", "SOLECOPY_TEST_LOCAL_DIR"] {
        if let Some((other, io)) = identity_via(var, &name_a) {
            println!(
                "{var}: {} serial {:016x}, id {:02x?}",
                other.display(),
                io.volume_serial,
                io.file_id
            );
            assert!(same(&ia, &io), "{var}: one file, two identities");
            let (_, iob) = identity_via(var, &name_b).unwrap();
            assert!(same(&ib, &iob), "{var}: one file, two identities");
            assert!(!same(&ia, &iob));
        }
    }

    assert_eq!(
        bin_check(&stored_a, 5),
        BinCheck::NoBin(NoBinReason::Network)
    );
    assert_eq!(delete_permanently(&stored_a), PermanentOutcome::Deleted);
    assert!(!Path::new(&a).exists());
    assert_eq!(delete_permanently(&stored_b), PermanentOutcome::Deleted);
}
