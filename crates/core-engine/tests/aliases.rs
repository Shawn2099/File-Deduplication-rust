//! WP2.B: aliases and junctions against the real engine and real folders (Windows only).
#![allow(clippy::unwrap_used, clippy::expect_used)] // test/dev code only
#![cfg(windows)]

use core_engine::protections::{ProtectionReason, ProtectionSet};
use core_engine::{resolve_roots, CzkawkaEngineAdapter, SkipReason};
use domain::{DuplicateScanner, ScanConfig, ScanPerformance, ScanResult};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};
use testkit::{make_junction, Fixture, Subst};

const PAYLOAD: &[u8] = b"ClearVault alias test payload 0123456789 0123456789";

fn scan(roots: Vec<PathBuf>) -> ScanResult {
    let config = ScanConfig {
        roots,
        excluded_folders: vec![],
        use_built_in_protections: false,
        performance: ScanPerformance::Balanced,
    };
    CzkawkaEngineAdapter::new()
        .scan(&config, Arc::new(AtomicBool::new(false)), &|_| {})
        .expect("scan")
}

fn all_paths(r: &ScanResult) -> Vec<PathBuf> {
    r.groups
        .iter()
        .flat_map(|g| g.files.iter().map(|f| f.path.clone()))
        .collect()
}

/// A protection set that matches nothing, built through the public constructor.
fn nothing_protected() -> ProtectionSet {
    ProtectionSet::from_entries(vec![(
        PathBuf::from(r"Z:\clearvault_never_exists"),
        ProtectionReason::Protected,
    )])
}

#[test]
fn junction_inside_root_is_not_followed() {
    let mut fx = Fixture::new().unwrap();
    fx.write("root/real/a.bin", PAYLOAD).unwrap();
    fx.write("root/real/b.bin", PAYLOAD).unwrap();
    // Outside the root, with a third copy that must not show up through the junction.
    let outside = fx.path("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("outside_copy.bin"), PAYLOAD).unwrap();
    make_junction(&fx.path("root/jn"), &outside).unwrap();

    let result = scan(vec![fx.path("root")]);
    let paths = all_paths(&result);
    assert_eq!(paths.len(), 2, "{paths:?}");
    assert!(
        paths
            .iter()
            .all(|p| !p.to_string_lossy().contains("outside_copy")
                && !p.to_string_lossy().contains("jn")),
        "{paths:?}"
    );
}

#[test]
fn junction_loop_does_not_hang_or_duplicate() {
    let mut fx = Fixture::new().unwrap();
    fx.write("root/sub/a.bin", PAYLOAD).unwrap();
    fx.write("root/sub/b.bin", PAYLOAD).unwrap();
    // A junction back to its own parent and one to the root itself.
    make_junction(&fx.path("root/sub/up"), &fx.path("root/sub")).unwrap();
    make_junction(&fx.path("root/loop"), &fx.path("root")).unwrap();

    let start = Instant::now();
    let result = scan(vec![fx.path("root")]);
    assert!(start.elapsed() < Duration::from_secs(60));
    let paths = all_paths(&result);
    assert_eq!(paths.len(), 2, "{paths:?}");
    assert_eq!(result.total_groups, 1);
}

#[test]
fn hard_link_pair_is_not_a_duplicate() {
    let mut fx = Fixture::new().unwrap();
    let a = fx.write("root/a.bin", PAYLOAD).unwrap();
    fs::hard_link(&a, fx.path("root/b_link.bin")).unwrap();
    fx.write("root/unique.bin", b"nothing like the rest")
        .unwrap();
    assert_eq!(scan(vec![fx.path("root")]).total_groups, 0);

    // With a real third copy the hard-linked pair counts once: two files in the group.
    fx.write("root/c_copy.bin", PAYLOAD).unwrap();
    let result = scan(vec![fx.path("root")]);
    assert_eq!(result.total_groups, 1);
    assert_eq!(all_paths(&result).len(), 2, "{:?}", all_paths(&result));
}

#[test]
fn root_that_is_a_junction_resolves_to_its_target() {
    let mut fx = Fixture::new().unwrap();
    fx.write("real/a.bin", PAYLOAD).unwrap();
    fx.write("real/b.bin", PAYLOAD).unwrap();
    make_junction(&fx.path("jn"), &fx.path("real")).unwrap();

    let r = resolve_roots(&[fx.path("jn")], &nothing_protected()).unwrap();
    assert_eq!(r.scan_roots.len(), 1);
    let access = r.scan_roots[0].access.to_string_lossy().to_lowercase();
    assert!(access.ends_with(r"\real"), "{access}");
    assert!(!access.contains("jn"), "{access}");
    // Junction and its target together are one root.
    let r = resolve_roots(&[fx.path("jn"), fx.path("real")], &nothing_protected()).unwrap();
    assert_eq!(r.scan_roots.len(), 1);
}

#[test]
fn subst_alias_and_real_path_are_one_root() {
    let mut fx = Fixture::new().unwrap();
    fx.write("data/a.bin", PAYLOAD).unwrap();
    fx.write("data/b.bin", PAYLOAD).unwrap();
    let Some(subst) = Subst::new(&fx.path("data")) else {
        eprintln!("no free drive letter for subst; skipping");
        return;
    };
    let alias = subst.root();
    let real = fx.path("data");
    let r = resolve_roots(&[alias.clone(), real.clone()], &nothing_protected()).unwrap();
    assert_eq!(r.scan_roots.len(), 1, "{r:?}");
    // The first spelling wins for display; access is always the real location.
    assert_eq!(r.scan_roots[0].display, alias);
    let access = r.scan_roots[0].access.to_string_lossy().to_lowercase();
    assert!(
        access.ends_with(r"\data"),
        "access must be the real path: {access}"
    );
    // A subfolder reached through the alias merges into the same root.
    fs::create_dir_all(real.join("sub")).unwrap();
    let r = resolve_roots(&[alias.join("sub"), real], &nothing_protected()).unwrap();
    assert_eq!(r.scan_roots.len(), 1);

    // Scanning the resolved root finds the pair under the real path only.
    let result = scan(vec![r.scan_roots[0].access.clone()]);
    assert_eq!(result.total_groups, 1);
}

#[test]
fn unicode_long_and_trailing_dot_roots() {
    let mut fx = Fixture::new().unwrap();
    let name = "ünïcode ফোল্ডার മലയാളം";
    fx.write(format!("{name}/a.bin"), PAYLOAD).unwrap();
    fx.write(format!("{name}/b.bin"), PAYLOAD).unwrap();
    let uni = fx.path(name);
    let r = resolve_roots(std::slice::from_ref(&uni), &nothing_protected()).unwrap();
    assert_eq!(r.scan_roots.len(), 1);
    assert_eq!(scan(vec![r.scan_roots[0].access.clone()]).total_groups, 1);

    // Longer than MAX_PATH, reached through the `\\?\` access form.
    let mut long = fx.path("long");
    for _ in 0..8 {
        long.push("a_folder_name_of_thirty_chars_xx");
    }
    assert!(long.to_string_lossy().len() > 260);
    let access = platform::paths::to_access_form(&long).unwrap();
    fs::create_dir_all(&access).unwrap();
    fs::write(access.join("a.bin"), PAYLOAD).unwrap();
    fs::write(access.join("b.bin"), PAYLOAD).unwrap();
    let r = resolve_roots(&[long.clone()], &nothing_protected()).unwrap();
    assert_eq!(r.scan_roots.len(), 1);
    assert_eq!(scan(vec![r.scan_roots[0].access.clone()]).total_groups, 1);
    assert!(!platform::paths::final_path(&long)
        .unwrap()
        .to_string_lossy()
        .starts_with(r"\\?\"));

    // Trailing dot and space name the same folder as without them.
    let dotted = PathBuf::from(format!(r"{}. ", uni.display()));
    let r = resolve_roots(&[uni, dotted], &nothing_protected()).unwrap();
    assert_eq!(r.scan_roots.len(), 1, "{r:?}");
}

#[test]
fn reparse_point_check_sees_junctions_only() {
    let mut fx = Fixture::new().unwrap();
    fx.write("real/a.bin", PAYLOAD).unwrap();
    make_junction(&fx.path("jn"), &fx.path("real")).unwrap();
    assert_eq!(platform::paths::is_reparse_point(&fx.path("jn")), Ok(true));
    assert_eq!(
        platform::paths::is_reparse_point(&fx.path("real")),
        Ok(false)
    );
    assert_eq!(
        platform::paths::is_reparse_point(&fx.path("real/a.bin")),
        Ok(false)
    );
}

#[test]
fn skipped_roots_are_reported() {
    let fx = Fixture::new().unwrap();
    fs::create_dir_all(fx.path("ok")).unwrap();
    let r = resolve_roots(&[fx.path("ok"), fx.path("missing")], &nothing_protected()).unwrap();
    assert_eq!(r.scan_roots.len(), 1);
    assert_eq!(r.skipped.len(), 1);
    assert_eq!(r.skipped[0].reason, SkipReason::Missing);
    assert_eq!(r.skipped[0].path, Path::new(&fx.path("missing")));
}
