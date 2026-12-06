//! Scan tuning: every czkawka flag (`new_finder`) and the thread count per performance
//! setting. The thread pool is sized once at start-up (`apply_performance`); a changed
//! setting applies the next time the app starts.

use crate::protections::{ProtectionReason, ProtectionSet};
use crate::roots::{volume_key_of, volume_root_of, ResolvedRoots};
use czkawka_core::common::model::{CheckingMethod, HashType};
use czkawka_core::common::tool_data::{CommonData, DeleteMethod};
use czkawka_core::tools::duplicate::{DuplicateFinder, DuplicateFinderParameters};
use domain::{ScanConfig, ScanPerformance};
use std::path::{Path, PathBuf};
use std::sync::Once;

/// The exclusion set a scan runs with: exactly the folders the caller resolved
/// (`resolve_protections` entries plus the user's custom folders), handed to the engine as
/// `ScanConfig::excluded_folders`. The engine passes them to czkawka and re-checks every
/// result row against the same set. The engine adds nothing of its own, so the caller is the
/// single source of truth for what is protected.
pub fn exclusion_set(excluded_folders: &[PathBuf]) -> ProtectionSet {
    ProtectionSet::from_entries(
        excluded_folders
            .iter()
            .map(|p| (p.clone(), ProtectionReason::Protected))
            .collect(),
    )
}

/// Wildcard patterns czkawka skips (matched against the full, lower-cased path; a pattern
/// needs a `*`): folder-view files, Office owner files, temporary files and virtual disk
/// images. Quality, not safety: these never form duplicate groups. Always passed explicitly,
/// so czkawka's own default list is never used.
pub const NOISE_EXCLUDED_ITEMS: [&str; 10] = [
    r"*\desktop.ini",
    r"*\thumbs.db",
    r"*\ehthumbs.db",
    r"*\.ds_store",
    r"*\~$*",
    "*.tmp",
    "*.vhd",
    "*.vhdx",
    "*.vmdk",
    "*.vdi",
];

/// The one place every czkawka duplicate-finder setting is made. Settings not listed keep
/// czkawka's defaults, which are the safe values: no reference folders, no dry run, no
/// trash, no JSON output, no extension filter (all file types), no maximal size.
///
/// - Exact matching: size, then BLAKE3 of the content (`CheckingMethod::Hash`).
/// - Both caches off, so a stale cache can never group different files, and czkawka never
///   reads or writes a cache file (it then needs no `set_config_cache_path` either).
/// - Minimal file size 1: empty files are deliberately not reported as duplicates (czkawka
///   also raises 0 to 1 itself).
/// - Hard links are one file with two names, not duplicates.
/// - Delete method `None`: czkawka can never delete, move or link anything.
/// - Name comparison is case-insensitive (it only matters for the name-based methods).
pub fn new_finder(roots: Vec<PathBuf>, excluded_folders: Vec<PathBuf>) -> DuplicateFinder {
    let params = DuplicateFinderParameters::new(
        CheckingMethod::Hash,
        HashType::Blake3,
        false, // prehash cache
        0,
        0,
        false, // case-sensitive name comparison
    );
    let mut finder = DuplicateFinder::new(params);
    finder.set_included_paths(roots);
    finder.set_excluded_paths(excluded_folders);
    finder.set_excluded_items(
        NOISE_EXCLUDED_ITEMS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    );
    finder.set_minimal_file_size(1);
    finder.set_recursive_search(true);
    finder.set_use_cache(false);
    finder.set_delete_outdated_cache(false);
    finder.set_save_also_as_json(false);
    finder.set_hide_hard_links(true);
    finder.set_use_reference_folders(false);
    finder.set_dry_run(false);
    finder.set_move_to_trash(false);
    finder.set_delete_method(DeleteMethod::None);
    finder
}

/// Scan thread count for a performance setting. `cores` is the machine's logical core count.
/// Low = 2, Balanced = half the cores (at least 2), High = all cores.
pub fn thread_count_for(performance: ScanPerformance, cores: usize) -> usize {
    let cores = cores.max(1);
    match performance {
        ScanPerformance::Low => 2,
        ScanPerformance::Balanced => (cores / 2).max(2),
        ScanPerformance::High => cores,
    }
}

/// The engine configuration for resolved roots and protections: every protection entry
/// (built-in, cloud, own data folder, custom folders) as an exclusion.
///
/// Roots are handed over in the form czkawka understands (see [`engine_paths`]): `\\?\X:\`
/// for drive roots (czkawka strips the prefix itself) and plain `\\server\share\...` for network
/// roots, with every exclusion inside a network root spelled to match it.
pub fn scan_config(
    resolved: &ResolvedRoots,
    protections: &ProtectionSet,
    use_built_in_protections: bool,
    performance: ScanPerformance,
) -> ScanConfig {
    let access: Vec<PathBuf> = resolved
        .scan_roots
        .iter()
        .map(|r| r.access.clone())
        .collect();
    let excluded: Vec<PathBuf> = protections
        .entries()
        .iter()
        .map(|(path, _)| path.clone())
        .collect();
    let (roots, excluded_folders) =
        engine_paths(&access, &excluded, &|p| platform::paths::final_path(p).ok());
    ScanConfig {
        roots,
        excluded_folders,
        use_built_in_protections,
        performance,
    }
}

/// czkawka 12.0.2 (`common/directories.rs`, `common/path_utils.rs`) only strips `\\?\` from
/// `X:` paths and lowercases only paths that do not start with `\`. It later drops an
/// exclusion unless it `starts_with` an included folder (component-wise and case-sensitive,
/// `\\?\UNC\srv\share` and `\\srv\share` being different prefixes) and compares every folder it
/// walks against the exclusions as spelled. So a network root must be given as plain
/// `\\server\share\...`, and each exclusion inside it must use the root's spelling of the
/// server and share. `real_case` returns the real-case spelling of an existing path (used for
/// the part below the share; czkawka compares it exactly).
///
/// The case-insensitive re-check of every result row (`ProtectionSet::is_excluded`) stays as
/// the backstop for spellings that cannot be matched here.
pub fn engine_paths(
    roots: &[PathBuf],
    excluded: &[PathBuf],
    real_case: &dyn Fn(&Path) -> Option<PathBuf>,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let engine_roots: Vec<PathBuf> = roots.iter().map(|r| plain_unc(r)).collect();
    let unc_volumes: Vec<(String, PathBuf)> = engine_roots
        .iter()
        .filter_map(|r| Some((volume_key_of(r)?, r.clone())))
        .filter(|(key, _)| key.starts_with(r"\\"))
        .collect();
    let engine_excluded = excluded
        .iter()
        .map(|e| {
            let plain = plain_unc(e);
            let Some(key) = volume_key_of(&plain) else {
                return plain;
            };
            let mine: Vec<&PathBuf> = unc_volumes
                .iter()
                .filter(|(k, _)| *k == key)
                .map(|(_, r)| r)
                .collect();
            if mine.is_empty() {
                return plain;
            }
            let real = real_case(&plain)
                .map(|p| plain_unc(&p))
                .filter(|p| volume_key_of(p).as_deref() == Some(key.as_str()))
                .unwrap_or(plain);
            respell_like_root(&real, &mine)
        })
        .collect();
    (engine_roots, engine_excluded)
}

/// `\\?\UNC\srv\share\x` as `\\srv\share\x`; any other path unchanged.
fn plain_unc(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.get(..8) {
        Some(head) if head.eq_ignore_ascii_case(r"\\?\UNC\") => {
            PathBuf::from(format!(r"\\{}", &text[8..]))
        }
        _ => path.to_path_buf(),
    }
}

/// The Windows path separator.
const SEP: char = '\u{5c}';

/// Components of a UNC path after `\\server\share`.
fn below_share(path: &Path) -> Vec<String> {
    let text = path.to_string_lossy().replace('/', r"\");
    text.strip_prefix(r"\\")
        .map(|t| {
            t.split(SEP)
                .skip(2)
                .filter(|c| !c.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// `path` with the part that lies inside one of `roots` (same volume) spelled exactly like the
/// root, whatever the case it came in: czkawka compares network paths case-sensitively.
fn respell_like_root(path: &Path, roots: &[&PathBuf]) -> PathBuf {
    let comps = below_share(path);
    let lower: Vec<String> = comps.iter().map(|c| c.to_lowercase()).collect();
    // The longest root that contains the exclusion; otherwise only the share is respelled.
    let best = roots
        .iter()
        .map(|r| (r, below_share(r)))
        .filter(|(_, rc)| {
            rc.len() <= comps.len() && rc.iter().zip(&lower).all(|(a, b)| a.to_lowercase() == *b)
        })
        .max_by_key(|(_, rc)| rc.len());
    let (root, root_comps) = match best {
        Some((r, rc)) => ((*r).clone(), rc),
        None => (roots[0].clone(), Vec::new()),
    };
    let mut out = volume_root_of(&root)
        .map(|v| v.to_string_lossy().trim_end_matches(SEP).to_owned())
        .unwrap_or_default();
    for c in root_comps.iter().chain(comps.iter().skip(root_comps.len())) {
        out.push(SEP);
        out.push_str(c);
    }
    PathBuf::from(out)
}

static INIT_THREADS: Once = Once::new();

/// Sizes the global scan thread pool once per process. czkawka's `set_number_of_threads`
/// builds rayon's global pool and panics if it runs twice, so later calls are ignored: a
/// changed setting takes effect at the next app start.
pub fn apply_performance(performance: ScanPerformance) {
    INIT_THREADS.call_once(|| {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let n = thread_count_for(performance, cores);
        let _ = std::panic::catch_unwind(|| {
            czkawka_core::common::threads::set_number_of_threads(n);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use czkawka_core::common::traits::Search;

    /// What czkawka does to a path it is given (`Directories::canonicalize_and_clear_path`
    /// without the file system): strip `\\?\` from `X:` paths, then `normalize_windows_path`.
    fn czkawka_form(path: &Path) -> PathBuf {
        let text = path.to_string_lossy();
        let path = match text.strip_prefix(r"\\?\") {
            Some(rest) if rest.chars().nth(1) == Some(':') => PathBuf::from(rest),
            _ => path.to_path_buf(),
        };
        czkawka_core::common::normalize_windows_path(&path)
    }

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn unc_root_and_exclusions_match_in_czkawkas_comparison() {
        let roots = [p(r"\\?\UNC\Srv\Share\Data")];
        let excluded = [
            p(r"\\SRV\share\data\Sub"),
            p(r"\\?\UNC\srv\SHARE\Data\Cloud\x"),
            p(r"\\srv\share\Other"),
            p(r"\\srv\other\Data\Sub"),
            p(r"C:\Windows"),
        ];
        let (r, e) = engine_paths(&roots, &excluded, &|_| None);
        assert_eq!(r, vec![p(r"\\Srv\Share\Data")]);
        let root = czkawka_form(&r[0]);
        let inside: Vec<_> = e
            .iter()
            .map(|x| czkawka_form(x))
            .filter(|x| x.starts_with(&root))
            .collect();
        assert_eq!(
            inside,
            vec![p(r"\\Srv\Share\Data\Sub"), p(r"\\Srv\Share\Data\Cloud\x")]
        );
        // Outside the root they stay as given (czkawka drops them as pointless, correctly).
        assert_eq!(e[2], p(r"\\Srv\Share\Other"));
        assert_eq!(e[3], p(r"\\srv\other\Data\Sub"));
        assert_eq!(e[4], p(r"C:\Windows"));
    }

    #[test]
    fn unc_exclusion_takes_the_real_case_when_known() {
        let roots = [p(r"\\?\UNC\srv\share\Data")];
        let excluded = [p(r"\\SRV\SHARE\data\onedrive")];
        let real = |_: &Path| Some(p(r"\\?\UNC\Srv\SHARE\Data\OneDrive"));
        let (r, e) = engine_paths(&roots, &excluded, &real);
        assert!(czkawka_form(&e[0]).starts_with(czkawka_form(&r[0])));
        assert_eq!(e[0], p(r"\\srv\share\Data\OneDrive"));
    }

    #[test]
    fn unc_exclusion_equal_to_the_root_share() {
        let roots = [p(r"\\?\UNC\srv\share\Data")];
        let (_, e) = engine_paths(&roots, &[p(r"\\SRV\SHARE")], &|_| None);
        assert_eq!(e[0], p(r"\\srv\share"));
    }

    #[test]
    fn drive_roots_and_exclusions_match_in_czkawkas_comparison() {
        let roots = [p(r"\\?\C:\Data")];
        let excluded = [p(r"c:\DATA\Sub"), p(r"\\?\C:\Data\Cloud")];
        let (r, e) = engine_paths(&roots, &excluded, &|_| None);
        let root = czkawka_form(&r[0]);
        assert!(e.iter().all(|x| czkawka_form(x).starts_with(&root)));
    }

    #[test]
    fn performance_maps_to_thread_counts() {
        assert_eq!(thread_count_for(ScanPerformance::Low, 16), 2);
        assert_eq!(thread_count_for(ScanPerformance::Balanced, 16), 8);
        assert_eq!(thread_count_for(ScanPerformance::High, 16), 16);
        assert_eq!(thread_count_for(ScanPerformance::Low, 1), 2);
        assert_eq!(thread_count_for(ScanPerformance::Balanced, 2), 2);
        assert_eq!(thread_count_for(ScanPerformance::Balanced, 1), 2);
        assert_eq!(thread_count_for(ScanPerformance::High, 0), 1);
    }

    #[test]
    fn finder_flags_are_set_as_documented() {
        let f = new_finder(vec![p(r"C:\Data")], vec![]);
        let params = f.get_params();
        assert_eq!(params.check_method, CheckingMethod::Hash);
        assert_eq!(params.hash_type, HashType::Blake3);
        assert!(!params.use_prehash_cache);
        assert!(!params.case_sensitive_name_comparison);
        assert!(!f.get_use_cache());
        assert!(!f.get_delete_outdated_cache());
        assert_eq!(f.get_minimal_file_size(), 1);
        assert_eq!(f.get_maximal_file_size(), u64::MAX);
        assert!(f.get_hide_hard_links());
        assert!(f.get_recursive_search());
        assert!(!f.get_use_reference_folders());
        assert!(!f.get_dry_run());
        assert!(!f.get_move_to_trash());
        assert!(!f.get_save_also_as_json());
        assert_eq!(f.get_delete_method(), DeleteMethod::None);
    }

    /// No extension filter, our exclusions only, empty files left out, nothing written to
    /// czkawka's cache folder: the config/cache path is never set in this test process, and
    /// czkawka panics if a cache is touched without it.
    #[test]
    fn scan_behaviour_matches_the_flags() {
        let dir = tempfile::tempdir().unwrap();
        let w = |name: &str, body: &[u8]| std::fs::write(dir.path().join(name), body).unwrap();
        for name in [
            "a.pdf",
            "b.pdf",
            "a.xyz",
            "b.xyz",
            "desktop.ini",
            "x.tmp",
            "y.tmp",
        ] {
            w(name, b"same content");
        }
        w("empty1.txt", b"");
        w("empty2.txt", b"");
        let roots = vec![dir.path().to_path_buf()];
        let mut f = new_finder(roots, vec![]);
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        f.search(&stop, None);
        let groups: Vec<Vec<String>> = f
            .get_files_sorted_by_hash()
            .values()
            .flatten()
            .map(|g| {
                let mut v: Vec<String> = g
                    .iter()
                    .map(|e| e.path.file_name().unwrap().to_string_lossy().into_owned())
                    .collect();
                v.sort();
                v
            })
            .collect();
        // Every extension is considered; desktop.ini and *.tmp are excluded; empties are not
        // duplicates.
        assert_eq!(groups, vec![vec!["a.pdf", "a.xyz", "b.pdf", "b.xyz"]]);
        assert!(f.get_text_messages().critical.is_none());
    }
}
