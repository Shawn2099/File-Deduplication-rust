//! Windows integration tests for `platform::delete` (delete plan chunk 3). All `#[ignore]`;
//! run with `cargo test --release -p platform -- --ignored delete`.
//!
//! Only temp files created by the test itself, in the OS temp folder, are touched. A file the
//! test puts in the Recycle Bin is removed again without any shell verb (no dialog): the one
//! `$I` file in the user's own bin folder whose content names exactly the test file's full
//! path is found, then its `$R` content file and the `$I` file itself are deleted
//! (cleanup note in `research_notes/.../experiments.md`). Nothing else in the bin is touched.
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

/// The current user's SID, from `whoami /user /fo csv /nh` (`"domain\user","S-1-5-..."`).
fn user_sid() -> String {
    let out = Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()
        .expect("run whoami");
    let text = String::from_utf8_lossy(&out.stdout);
    let sid = text
        .trim()
        .rsplit(',')
        .next()
        .unwrap()
        .trim_matches('"')
        .to_string();
    assert!(sid.starts_with("S-1-"), "unexpected whoami output");
    sid
}

/// Original path stored in a `$I` file (version 1: name at byte 24, version 2: length at
/// byte 24, name at byte 28), as UTF-16 without the terminator.
fn original_path_in_i_file(bytes: &[u8]) -> Option<String> {
    let version = u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
    let name = match version {
        1 => bytes.get(24..)?,
        2 => bytes.get(28..)?,
        _ => return None,
    };
    let units: Vec<u16> = name
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

/// Removes the one bin entry whose `$I` file names exactly `original`: its `$R` content file,
/// then the `$I` file. No shell verb (no dialog can open), and nothing whose `$I` does not
/// name our uniquely named test file is touched. Returns whether exactly one entry was found
/// and removed.
fn remove_from_bin(original: &std::path::Path) -> bool {
    // Long-name form of the folder (the bin stores the full long path), without `\\?\`.
    let parent = fs::canonicalize(original.parent().unwrap()).unwrap();
    let parent = parent.to_string_lossy();
    let parent = parent.strip_prefix(r"\\?\").unwrap_or(&parent);
    let want = format!(
        r"{parent}\{}",
        original.file_name().unwrap().to_string_lossy()
    )
    .to_lowercase();
    let drive = &want[..2]; // "c:"
    let dir = PathBuf::from(format!(r"{drive}\$Recycle.Bin\{}", user_sid()));
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        let matches: Vec<PathBuf> = fs::read_dir(&dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| {
                        p.file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with("$I"))
                    })
                    .filter(|p| {
                        fs::read(p)
                            .ok()
                            .and_then(|b| original_path_in_i_file(&b))
                            .is_some_and(|s| s.to_lowercase() == want)
                    })
                    .collect()
            })
            .unwrap_or_default();
        match matches.as_slice() {
            [] => std::thread::sleep(Duration::from_millis(300)), // the bin can lag
            [i_file] => {
                let name = i_file.file_name().unwrap().to_string_lossy().into_owned();
                let r_file = dir.join(format!("$R{}", &name[2..]));
                assert!(
                    r_file.is_file(),
                    "content file for the test entry is missing"
                );
                // Test cleanup only: these two files are our own test file's bin entry.
                fs::remove_file(&r_file).expect("remove $R");
                fs::remove_file(i_file).expect("remove $I");
                return true;
            }
            _ => panic!("more than one bin entry names the test file"),
        }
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
    assert!(!ia.is_reparse_point && !ia.is_link && !ia.is_read_only && !ia.is_directory);
    assert!(identity(&std::env::temp_dir()).unwrap().is_directory);

    // Regression check (chunk 0.5): identity works with an attributes-only handle (it never
    // opens the file for reading) and gives a real, non-zero id.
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
