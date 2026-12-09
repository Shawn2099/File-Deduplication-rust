//! Manual check against a real SMB share (ignored by default). Set `SOLECOPY_TEST_SHARE_DIR`
//! to a writable folder on a share, as `\\server\share\folder` or a mapped `Z:\folder`, then
//! run `cargo test --release -p core-engine --test share_probe -- --ignored --nocapture`.
//!
//! It creates two files of its own in that folder and checks what the delete code relies on:
//! the stored (canonical, plain) path form, the file id (`FileIdInfo`) over SMB, the "no
//! Recycle Bin" decision, and a permanent delete of its own file. Nothing else is touched.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use core_engine::plain_path::plain_form;
use platform::delete::{
    bin_check, delete_permanently, identity, normal_absolute, BinCheck, NoBinReason,
    PermanentOutcome,
};
use std::path::PathBuf;

#[test]
#[ignore = "needs SOLECOPY_TEST_SHARE_DIR (a writable folder on an SMB share)"]
fn real_share_file_can_be_identified_and_deleted() {
    let dir = PathBuf::from(std::env::var("SOLECOPY_TEST_SHARE_DIR").expect("set the folder"));
    let stamp = std::process::id();
    let a = dir.join(format!("solecopy-probe-{stamp}-a.txt"));
    let b = dir.join(format!("solecopy-probe-{stamp}-b.txt"));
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
        "serial {:08x}, ids {:02x?} / {:02x?}",
        ia.volume_serial, ia.file_id, ib.file_id
    );
    assert_ne!(ia.file_id, [0; 16], "server returned no file id");
    assert_ne!(ia.file_id, ib.file_id, "two files share one id");
    assert!(!ia.is_link && !ia.is_directory);

    assert_eq!(
        bin_check(&stored_a, 5),
        BinCheck::NoBin(NoBinReason::Network)
    );
    assert_eq!(delete_permanently(&stored_a), PermanentOutcome::Deleted);
    assert!(!a.exists());
    assert_eq!(delete_permanently(&stored_b), PermanentOutcome::Deleted);
}
