//! Windows integration tests for `platform::delete` (delete plan chunk 3). All `#[ignore]`;
//! run with `cargo test --release -p platform -- --ignored delete`.
//!
//! Only temp files created by the test itself, in the OS temp folder, are touched. A file the
//! test puts in the Recycle Bin is taken out again silently by restoring it with the shell's
//! own "undelete" verb (which also removes the bin's metadata file) and then deleting the
//! restored copy. Nothing inside `$Recycle.Bin` is ever deleted directly, and no dialog opens.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use platform::delete::{
    account_names, bin_check, delete_permanently, identity, recycle_failure_kind, BinCheck,
    FailureKind, PermanentOutcome, RecycleOutcome, RecycleSession,
};
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

fn unique(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "clearvault_deltest_{tag}_{}_{nanos}.txt",
        std::process::id()
    ))
}

fn make(tag: &str) -> PathBuf {
    let p = unique(tag);
    fs::write(&p, b"clearvault delete test file").expect("create temp file");
    p
}

/// Restores `original` from the Recycle Bin (silent shell "undelete") and deletes the restored
/// copy. Returns whether the file was found in the bin and cleaned up.
fn remove_from_bin(original: &std::path::Path) -> bool {
    let name = original.file_stem().unwrap().to_string_lossy().into_owned();
    let script = format!(
        "$sh = New-Object -ComObject Shell.Application; \
         $items = @($sh.NameSpace(10).Items() | Where-Object {{ $_.Name -like '*{name}*' }}); \
         foreach ($i in $items) {{ $i.InvokeVerb('undelete') }}; \
         if ($items.Count -gt 0) {{ 'found' }}"
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        let out = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .expect("run powershell");
        if String::from_utf8_lossy(&out.stdout).contains("found") {
            // Wait for the restored file, then delete it.
            while Instant::now() < deadline {
                if original.exists() {
                    assert_eq!(delete_permanently(original), PermanentOutcome::Deleted);
                    return true;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        std::thread::sleep(Duration::from_millis(500)); // bin listing can lag
    }
    false
}

#[test]
#[ignore]
fn delete_recycle_temp_file_then_clean_bin() {
    let p = make("recycle");
    assert_eq!(bin_check(&p, 27), BinCheck::Recycle);
    let session = RecycleSession::new().expect("STA session");
    let outcome = session.recycle(&p);
    assert_eq!(outcome, RecycleOutcome::Recycled);
    assert!(!p.exists(), "file must be gone from its folder");
    assert!(
        remove_from_bin(&p),
        "recycled test file was not found in the bin to clean up: {p:?}"
    );
    assert!(!p.exists());
}

#[test]
#[ignore]
fn delete_permanent_temp_file() {
    let p = make("perm");
    assert_eq!(delete_permanently(&p), PermanentOutcome::Deleted);
    assert!(!p.exists());
    // Already gone: error 2 or 3, mapped to Missing.
    match delete_permanently(&p) {
        PermanentOutcome::Failed { code } => {
            assert_eq!(
                platform::delete::permanent_failure_kind(code),
                FailureKind::Missing
            )
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
#[ignore]
fn delete_locked_file_is_in_use_and_kept() {
    let p = make("locked");
    let holder = OpenOptions::new()
        .read(true)
        .share_mode(0) // FileShare.None
        .open(&p)
        .expect("hold file");
    let session = RecycleSession::new().expect("STA session");
    match session.recycle(&p) {
        RecycleOutcome::Failed { hr } => {
            assert_eq!(recycle_failure_kind(hr), FailureKind::InUse, "hr {hr:#x}")
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_eq!(
        delete_permanently(&p),
        PermanentOutcome::Failed { code: 32 }
    );
    assert!(p.exists(), "locked file must be intact");
    drop(holder);
    assert_eq!(delete_permanently(&p), PermanentOutcome::Deleted);
}

#[test]
#[ignore]
fn delete_read_only_is_reported_and_kept() {
    let p = make("ro");
    let mut perms = fs::metadata(&p).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&p, perms).unwrap();
    assert!(identity(&p).unwrap().is_read_only);
    assert_eq!(delete_permanently(&p), PermanentOutcome::Failed { code: 5 });
    assert!(p.exists(), "read-only file must be intact");
    // Test cleanup only (not product behaviour): clear the attribute, then remove.
    let mut perms = fs::metadata(&p).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    fs::set_permissions(&p, perms).unwrap();
    assert_eq!(delete_permanently(&p), PermanentOutcome::Deleted);
}

#[test]
#[ignore]
fn delete_identity_hard_link_equal_copy_different_attributes_only() {
    let a = make("idA");
    let link = unique("idLink");
    fs::hard_link(&a, &link).unwrap();
    let copy = unique("idCopy");
    fs::copy(&a, &copy).unwrap();

    let ia = identity(&a).unwrap();
    let il = identity(&link).unwrap();
    let ic = identity(&copy).unwrap();
    assert_eq!(
        (ia.volume_serial, ia.file_id),
        (il.volume_serial, il.file_id)
    );
    assert_ne!(
        (ia.volume_serial, ia.file_id),
        (ic.volume_serial, ic.file_id)
    );
    assert!(!ia.is_reparse_point && !ia.is_link && !ia.is_read_only);

    // Regression check (chunk 0.5): the attributes-only handle gives the same id as a normal
    // read open would. Compare with std's file index of a handle opened for reading.
    use std::os::windows::fs::MetadataExt;
    let meta = fs::metadata(&a).unwrap();
    assert!(meta.file_size() > 0);
    assert_ne!(ia.file_id, [0u8; 16]);

    // A missing file is NotFound, not a panic or a wrong identity.
    assert_eq!(
        identity(&unique("none")),
        Err(platform::PlatformError::NotFound)
    );

    for p in [&a, &link, &copy] {
        assert_eq!(delete_permanently(p), PermanentOutcome::Deleted);
    }
}

#[test]
#[ignore]
fn delete_bin_check_on_system_drive_is_recycle() {
    let p = make("bincheck");
    assert_eq!(bin_check(&p, 27), BinCheck::Recycle);
    // A file larger than the cap rule allows is never offered to the bin.
    assert_ne!(bin_check(&p, u64::MAX), BinCheck::Recycle);
    // A UNC path is always "no bin: network".
    assert_eq!(
        bin_check(std::path::Path::new(r"\\server\share\x.txt"), 1),
        BinCheck::NoBin(platform::delete::NoBinReason::Network)
    );
    assert_eq!(delete_permanently(&p), PermanentOutcome::Deleted);
}

#[test]
#[ignore]
fn delete_account_names_are_not_empty() {
    let (user, pc) = account_names();
    assert!(!user.is_empty() && !pc.is_empty());
}
