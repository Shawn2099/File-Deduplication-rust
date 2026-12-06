//! Resolving protections and scan roots together (plan 4.1 and 4.5).
//!
//! Per-volume protections (`$Recycle.Bin`, `Windows.old`, `Program Files*`, other Windows
//! installs) depend on which volumes the scan really reads. A typed root such as `X:\` can be
//! a `subst` alias of `C:\`, a junction into another drive or a mapped drive, so the volume
//! the scan reads is only known after the roots are resolved. [`converge`] therefore resolves
//! protections for the typed volumes, resolves the roots, and repeats with every volume the
//! resolved roots are on until all of them are covered. [`prepare_scan`] and
//! `check_locations` both use it, so the Select Locations page and the scan always agree.
//!
//! A volume that could not be listed (gone or not ready) has no per-volume protections. It
//! is retried once; if it is still unlisted, scan roots on it are skipped as `Unavailable`.
//! Nothing is ever scanned without the protections of its own volume.

use crate::protections::{resolve_protections, ProtectionError, ProtectionSet};
use crate::roots::{
    resolve_roots, volume_root_of, ResolvedRoots, RootsError, SkipReason, SkippedRoot,
};
use domain::AppSettings;
use std::path::{Path, PathBuf};

/// Most resolve-and-check rounds before giving up (typed volumes, resolved volumes, one retry
/// of a volume that was not ready, and a little slack for chained aliases).
const MAX_PASSES: usize = 6;

/// Why a scan cannot be prepared.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrepareError {
    /// Protected locations could not be worked out; the scan must not start.
    #[error(transparent)]
    Protections(#[from] ProtectionError),
    /// The selected locations could not be resolved, or none is left.
    #[error(transparent)]
    Roots(#[from] RootsError),
}

/// What [`converge`] asks after each protection pass: the volumes the resolved roots are on,
/// plus the pass's own result.
type Probe<'a, T, E> = dyn Fn(&ProtectionSet) -> Result<(Vec<PathBuf>, T), E> + 'a;

/// Resolves the typed roots against a set of protections.
type RootsResolver<'a> =
    dyn Fn(&[PathBuf], &ProtectionSet) -> Result<ResolvedRoots, RootsError> + 'a;

/// Roots and protections that agree with each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedScan {
    pub resolved: ResolvedRoots,
    pub protections: ProtectionSet,
}

fn push_unique(volumes: &mut Vec<PathBuf>, extra: impl IntoIterator<Item = PathBuf>) -> bool {
    let key = |p: &Path| crate::roots::volume_key_of(p);
    let mut added = false;
    for v in extra {
        let k = key(&v);
        if k.is_some() && !volumes.iter().any(|have| key(have) == k) {
            volumes.push(v);
            added = true;
        }
    }
    added
}

/// Resolves protections for `typed_volumes`, asks `probe` which volumes the resolved roots are
/// really on (it also returns its own result, computed against these protections), and adds
/// every volume not yet covered, until nothing is missing. A volume that was not ready is
/// retried once. Returns the final protections with the probe result computed against them.
pub fn converge<T, E: From<ProtectionError>>(
    typed_volumes: Vec<PathBuf>,
    resolve: &dyn Fn(&[PathBuf]) -> Result<ProtectionSet, ProtectionError>,
    probe: &Probe<'_, T, E>,
) -> Result<(ProtectionSet, T), E> {
    let mut volumes: Vec<PathBuf> = Vec::new();
    push_unique(&mut volumes, typed_volumes);
    let mut retried_unready = false;
    for _ in 0..MAX_PASSES {
        let set = resolve(&volumes)?;
        let (needed, outcome) = probe(&set)?;
        let missing: Vec<PathBuf> = needed
            .iter()
            .filter(|v| !set.covers_volume(v))
            .cloned()
            .collect();
        if push_unique(&mut volumes, missing) {
            continue;
        }
        if !retried_unready && needed.iter().any(|v| set.volume_unready(v)) {
            retried_unready = true;
            continue;
        }
        return Ok((set, outcome));
    }
    Err(ProtectionError::Unresolved(
        "the volumes of the selected locations did not settle".to_owned(),
    )
    .into())
}

/// [`prepare_scan`] with the two resolvers passed in, so the loop can be tested.
pub fn prepare_scan_with(
    typed_roots: &[PathBuf],
    resolve: &dyn Fn(&[PathBuf]) -> Result<ProtectionSet, ProtectionError>,
    roots: &RootsResolver<'_>,
) -> Result<PreparedScan, PrepareError> {
    let typed_volumes: Vec<PathBuf> = typed_roots
        .iter()
        .filter_map(|r| volume_root_of(r))
        .collect();
    let (protections, mut resolved) =
        converge::<ResolvedRoots, PrepareError>(typed_volumes, resolve, &|prot| {
            let resolved = roots(typed_roots, prot)?;
            let volumes = resolved
                .scan_roots
                .iter()
                .filter_map(|r| volume_root_of(&r.access))
                .collect();
            Ok((volumes, resolved))
        })?;

    // A root on a volume that never became listable has no per-volume protections: skip it.
    let (ready, lost): (Vec<_>, Vec<_>) = std::mem::take(&mut resolved.scan_roots)
        .into_iter()
        .partition(|r| !protections.volume_unready(&r.access));
    resolved
        .skipped
        .extend(lost.into_iter().map(|r| SkippedRoot {
            path: r.display,
            reason: SkipReason::Unavailable,
        }));
    if ready.is_empty() {
        return Err(RootsError::NoUsableRoots.into());
    }
    resolved.scan_roots = ready;
    Ok(PreparedScan {
        resolved,
        protections,
    })
}

/// Resolves the protections and the scan roots for a selection together (see the module
/// docs). `typed_roots` are the normalised roots the user chose.
pub fn prepare_scan(
    typed_roots: &[PathBuf],
    settings: &AppSettings,
    own_data_dir: &Path,
) -> Result<PreparedScan, PrepareError> {
    prepare_scan_with(
        typed_roots,
        &|volumes| resolve_protections(volumes, settings, own_data_dir),
        &|typed, prot| resolve_roots(typed, prot),
    )
}

/// Protections for `check_locations`: the same convergence as a scan, with the volumes the
/// paths really resolve to (`subst`, junction, mapped drive) added to the typed ones. Paths
/// that cannot be resolved (missing, invalid) simply add nothing.
pub fn protections_for_paths(
    paths: &[PathBuf],
    resolve: &dyn Fn(&[PathBuf]) -> Result<ProtectionSet, ProtectionError>,
    final_volume: &dyn Fn(&Path) -> Option<PathBuf>,
) -> Result<ProtectionSet, ProtectionError> {
    let typed: Vec<PathBuf> = paths.iter().filter_map(|p| volume_root_of(p)).collect();
    // Independent of the protections, so worked out once.
    let resolved: Vec<PathBuf> = paths.iter().filter_map(|p| final_volume(p)).collect();
    converge::<(), ProtectionError>(typed, resolve, &|_| Ok((resolved.clone(), ())))
        .map(|(set, ())| set)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protections::{resolve_protections_with, ProtectionReason, Skips};
    use crate::roots::ResolvedRoot;
    use std::cell::RefCell;

    /// Records every protection request.
    struct Fake {
        requests: RefCell<Vec<Vec<String>>>,
    }

    fn fake_set(volumes: &[PathBuf], unready: &[&str]) -> ProtectionSet {
        // Per-volume entries are faked by one plain entry; only coverage and readiness are
        // under test here.
        let entries = volumes
            .iter()
            .map(|v| (v.join("$Recycle.Bin"), ProtectionReason::Protected))
            .collect();
        let keys = volumes
            .iter()
            .filter_map(|v| crate::roots::volume_key_of(v))
            .collect();
        ProtectionSet::from_entries_with_volumes(
            entries,
            keys,
            unready.iter().map(|s| s.to_string()).collect(),
        )
    }

    fn resolved_on(volume_root: &str, typed: &str) -> ResolvedRoots {
        ResolvedRoots {
            scan_roots: vec![ResolvedRoot {
                display: PathBuf::from(typed),
                access: PathBuf::from(format!(r"\\?\{volume_root}data")),
                volume_key: volume_root.trim_end_matches('\\').to_lowercase(),
            }],
            skipped: Vec::new(),
        }
    }

    #[test]
    fn resolved_volume_is_added_and_protected() {
        // Typed X:\ is really D:\ (subst, junction or mapped drive).
        let fake = Fake {
            requests: RefCell::new(Vec::new()),
        };
        let typed = vec![PathBuf::from(r"X:\data")];
        let prepared = prepare_scan_with(
            &typed,
            &|volumes| {
                fake.requests.borrow_mut().push(
                    volumes
                        .iter()
                        .map(|v| v.to_string_lossy().into_owned())
                        .collect(),
                );
                Ok(fake_set(volumes, &[]))
            },
            &|_, _| Ok(resolved_on(r"D:\", r"X:\data")),
        )
        .unwrap();
        let requests = fake.requests.borrow();
        assert_eq!(requests[0], vec![r"X:\".to_owned()]);
        assert!(requests.last().unwrap().contains(&r"D:\".to_owned()));
        assert!(prepared
            .protections
            .is_excluded(Path::new(r"D:\$Recycle.Bin\x")));
        assert_eq!(prepared.resolved.scan_roots.len(), 1);
    }

    #[test]
    fn unready_volume_is_retried_once_then_root_is_skipped() {
        let calls = RefCell::new(0usize);
        let typed = vec![PathBuf::from(r"D:\a"), PathBuf::from(r"E:\b")];
        let result = prepare_scan_with(
            &typed,
            &|volumes| {
                *calls.borrow_mut() += 1;
                Ok(fake_set(volumes, &["d:"]))
            },
            &|typed, _| {
                Ok(ResolvedRoots {
                    scan_roots: typed
                        .iter()
                        .map(|t| {
                            let root = if t.starts_with("D:") { r"D:\" } else { r"E:\" };
                            resolved_on(root, &t.to_string_lossy()).scan_roots.remove(0)
                        })
                        .collect(),
                    skipped: Vec::new(),
                })
            },
        )
        .unwrap();
        assert_eq!(*calls.borrow(), 2, "one retry, no more");
        assert_eq!(result.resolved.scan_roots.len(), 1);
        assert_eq!(
            result.resolved.scan_roots[0].display,
            PathBuf::from(r"E:\b")
        );
        assert_eq!(
            result.resolved.skipped,
            vec![SkippedRoot {
                path: PathBuf::from(r"D:\a"),
                reason: SkipReason::Unavailable
            }]
        );
    }

    #[test]
    fn unready_volume_that_recovers_is_scanned() {
        let calls = RefCell::new(0usize);
        let typed = vec![PathBuf::from(r"D:\a")];
        let result = prepare_scan_with(
            &typed,
            &|volumes| {
                *calls.borrow_mut() += 1;
                let unready: &[&str] = if *calls.borrow() == 1 { &["d:"] } else { &[] };
                Ok(fake_set(volumes, unready))
            },
            &|_, _| Ok(resolved_on(r"D:\", r"D:\a")),
        )
        .unwrap();
        assert_eq!(*calls.borrow(), 2);
        assert_eq!(result.resolved.scan_roots.len(), 1);
        assert!(result.resolved.skipped.is_empty());
    }

    #[test]
    fn only_unready_roots_means_no_usable_roots() {
        let typed = vec![PathBuf::from(r"D:\a")];
        let err = prepare_scan_with(
            &typed,
            &|volumes| Ok(fake_set(volumes, &["d:"])),
            &|_, _| Ok(resolved_on(r"D:\", r"D:\a")),
        )
        .unwrap_err();
        assert_eq!(err, PrepareError::Roots(RootsError::NoUsableRoots));
    }

    #[test]
    fn resolver_errors_fail_closed() {
        let typed = vec![PathBuf::from(r"D:\a")];
        let err = prepare_scan_with(
            &typed,
            &|_| Err(ProtectionError::Unresolved("boom".into())),
            &|_, _| unreachable!(),
        )
        .unwrap_err();
        assert!(matches!(err, PrepareError::Protections(_)));
    }

    #[test]
    fn check_paths_use_the_resolved_volume_too() {
        let seen = RefCell::new(Vec::new());
        let set = protections_for_paths(
            &[PathBuf::from(r"X:\data")],
            &|volumes| {
                *seen.borrow_mut() = volumes.to_vec();
                Ok(fake_set(volumes, &[]))
            },
            &|_| Some(PathBuf::from(r"D:\")),
        )
        .unwrap();
        assert!(seen.borrow().contains(&PathBuf::from(r"D:\")));
        assert!(set.covers_volume(Path::new(r"D:\x")));
        assert!(set.covers_volume(Path::new(r"X:\x")));
    }

    /// Real `subst` alias of a folder on another volume: the typed volume (`X:`) differs from
    /// the volume the scan reads, and the real resolvers must still protect the real one.
    #[cfg(windows)]
    #[test]
    fn subst_alias_gets_the_real_volumes_protections() {
        // Not under %TEMP%: the temp folder is a built-in protected location now.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join("target")
            .join(format!("cv-prep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        let Some(subst) = testkit::Subst::new(&dir.join("data")) else {
            let _ = std::fs::remove_dir_all(&dir);
            return; // no free drive letter or no `subst`: skip
        };
        let own = dir.join("own");
        std::fs::create_dir_all(&own).unwrap();
        let typed = vec![subst.root()];
        let settings = AppSettings::default();
        let real_volume = volume_root_of(&dir).unwrap();

        // Typed volumes only (the old behaviour) misses the real volume's entries.
        let typed_only =
            resolve_protections_with(&[subst.root()], &settings, &own, Skips::ALL).unwrap();
        assert!(!typed_only.covers_volume(&real_volume));

        let prepared = prepare_scan_with(
            &typed,
            &|volumes| resolve_protections_with(volumes, &settings, &own, Skips::ALL),
            &|t, p| resolve_roots(t, p),
        )
        .unwrap();
        assert!(prepared.protections.covers_volume(&real_volume));
        assert!(prepared
            .protections
            .is_excluded(&real_volume.join(r"$Recycle.Bin\S-1-5")));
        assert!(prepared
            .protections
            .is_excluded(&real_volume.join("Windows.old")));
        let root = &prepared.resolved.scan_roots[0];
        assert!(root
            .access
            .to_string_lossy()
            .to_lowercase()
            .contains("cv-prep-"));
        drop(subst);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
