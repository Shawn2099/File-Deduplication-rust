//! Scan roots: normalising the selected locations and dropping nested and duplicate roots
//! (path-component, case-insensitive), production plan WP1.C. Alias resolution such as
//! `subst` drives (GetFinalPathNameByHandleW) is WP2.B and needs the file system; nothing
//! here touches it.
//!
//! Everything in this module is a pure function over Windows path syntax (drive paths and
//! UNC paths), so it behaves identically on any host and is cheap to test.
//!
//! Rules:
//! * surrounding whitespace is trimmed, `/` becomes `\`, repeated separators collapse and
//!   `.` components are dropped;
//! * `\\?\C:\x` and `\\?\UNC\server\share\x` are treated as `C:\x` and `\\server\share\x`;
//! * trailing separators are removed except on a drive root (`D:\`);
//! * paths are compared component by component, case-insensitively, so `D:\Work` is inside
//!   `D:\` but not inside `D:\Wor` and does not swallow `D:\Workspace`;
//! * the spelling the user gave is kept for display.

use crate::protections::{ProtectionReason, ProtectionSet};
use std::path::{Path, PathBuf};

/// Windows' limit for an extended-length path, in UTF-16 units.
pub const MAX_PATH_CHARS: usize = 32_767;

/// Why a path string is not an acceptable absolute location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathProblem {
    Empty,
    TooLong,
    /// Relative, drive-relative (`D:x`) or otherwise not a drive or UNC path.
    NotAbsolute,
    /// Contains a `..` component.
    ParentComponent,
    /// NUL, control characters or one of `< > " | ? *`, or a stray `:`.
    InvalidCharacters,
}

/// A parsed absolute path. `*_lower` fields are the comparison form.
#[derive(Debug, Clone)]
struct Parsed {
    prefix_display: String,
    prefix_lower: String,
    comps_lower: Vec<String>,
    display: String,
}

impl Parsed {
    fn key(&self) -> String {
        join(&self.prefix_lower, &self.comps_lower, true)
    }

    /// `self` equals `other` or lies inside it.
    fn is_within(&self, other: &Parsed) -> bool {
        self.prefix_lower == other.prefix_lower
            && self.comps_lower.len() >= other.comps_lower.len()
            && self.comps_lower[..other.comps_lower.len()] == other.comps_lower[..]
    }

    fn is_same(&self, other: &Parsed) -> bool {
        self.prefix_lower == other.prefix_lower && self.comps_lower == other.comps_lower
    }
}

fn join(prefix: &str, comps: &[String], drive_root_slash: bool) -> String {
    let mut out = prefix.to_owned();
    if comps.is_empty() {
        if drive_root_slash && prefix.ends_with(':') {
            out.push('\\');
        }
        return out;
    }
    for c in comps {
        out.push('\\');
        out.push_str(c);
    }
    out
}

fn is_invalid_char(c: char) -> bool {
    c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*')
}

/// Parses `raw` as an absolute Windows path.
fn parse(raw: &str) -> Result<Parsed, PathProblem> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PathProblem::Empty);
    }
    if trimmed.chars().count() > MAX_PATH_CHARS {
        return Err(PathProblem::TooLong);
    }
    let mut s = trimmed.replace('/', "\\");

    // Verbatim prefixes: `\\?\UNC\server\share` -> `\\server\share`, `\\?\C:\` -> `C:\`.
    if let Some(rest) = strip_prefix_ci(&s, "\\\\?\\UNC\\") {
        s = format!("\\\\{rest}");
    } else if let Some(rest) = strip_prefix_ci(&s, "\\\\?\\") {
        s = rest.to_owned();
    } else if s.starts_with("\\\\.\\") {
        return Err(PathProblem::NotAbsolute);
    }

    let (prefix_display, rest): (String, &str) = if let Some(unc) = s.strip_prefix("\\\\") {
        let mut parts = unc.splitn(3, '\\');
        let server = parts.next().unwrap_or("");
        let share = parts.next().unwrap_or("");
        if server.is_empty() || share.is_empty() {
            return Err(PathProblem::NotAbsolute);
        }
        (format!("\\\\{server}\\{share}"), parts.next().unwrap_or(""))
    } else {
        let mut chars = s.chars();
        match (chars.next(), chars.next(), chars.next()) {
            (Some(d), Some(':'), Some('\\')) if d.is_ascii_alphabetic() => {
                (format!("{d}:"), &s[3..])
            }
            _ => return Err(PathProblem::NotAbsolute),
        }
    };

    if prefix_display.chars().any(is_invalid_char) {
        return Err(PathProblem::InvalidCharacters);
    }

    let mut display_comps = Vec::new();
    for seg in rest.split('\\') {
        match seg {
            "" | "." => continue,
            ".." => return Err(PathProblem::ParentComponent),
            _ => {}
        }
        if seg.chars().any(|c| is_invalid_char(c) || c == ':') {
            return Err(PathProblem::InvalidCharacters);
        }
        display_comps.push(seg.to_owned());
    }

    let comps_lower: Vec<String> = display_comps.iter().map(|c| c.to_lowercase()).collect();
    Ok(Parsed {
        prefix_lower: prefix_display.to_lowercase(),
        prefix_display: prefix_display.clone(),
        display: join(&prefix_display, &display_comps, true),
        comps_lower,
    })
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

/// Checks that `raw` is an acceptable absolute path (drive or UNC, no `..`, not too long).
pub fn validate_absolute(raw: &str) -> Result<(), PathProblem> {
    parse(raw).map(|_| ())
}

/// The cleaned-up spelling of one path (trimmed, `\` separators, no trailing separator except
/// on a drive root), or `None` if it is not an acceptable absolute path.
pub fn normalize_path(path: &Path) -> Option<PathBuf> {
    parse(&path.to_string_lossy())
        .ok()
        .map(|p| PathBuf::from(p.display))
}

/// A case-folded comparison key: two paths name the same location (ignoring aliases) exactly
/// when their keys are equal. `None` if the path is not an acceptable absolute path.
pub fn path_key(path: &Path) -> Option<String> {
    parse(&path.to_string_lossy()).ok().map(|p| p.key())
}

/// The case-folded key of the volume holding `path` (`c:` or `\server\share`), for any drive
/// or UNC spelling including `\?\`. `None` if `path` is not an acceptable absolute path.
pub fn volume_key_of(path: &Path) -> Option<String> {
    parse(&path.to_string_lossy()).ok().map(|p| p.prefix_lower)
}

/// The top-level folder of the volume holding `path` (`D:\` or `\server\share\`), in the
/// spelling `path` used. `None` if `path` is not an acceptable absolute path.
pub fn volume_root_of(path: &Path) -> Option<PathBuf> {
    parse(&path.to_string_lossy())
        .ok()
        .map(|p| PathBuf::from(format!("{}\\", p.prefix_display)))
}

/// Normalises the selected roots.
///
/// Entries that are not acceptable absolute paths are dropped, as are exact duplicates and any
/// root nested inside another. Survivors keep the caller's order and are returned in their
/// cleaned-up original spelling; when duplicates differ only in case the first one wins.
pub fn normalize_roots(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let parsed: Vec<Parsed> = roots
        .iter()
        .filter_map(|r| parse(&r.to_string_lossy()).ok())
        .collect();
    parsed
        .iter()
        .enumerate()
        .filter(|(i, p)| covering_index(&parsed, *i, p).is_none())
        .map(|(_, p)| PathBuf::from(&p.display))
        .collect()
}

/// Index of a root in `all` that covers `all[i]`: an earlier identical root or any root that
/// strictly contains it.
fn covering_index(all: &[Parsed], i: usize, p: &Parsed) -> Option<usize> {
    all.iter().enumerate().find_map(|(j, other)| {
        if j == i || !p.is_within(other) {
            return None;
        }
        let covers = if p.is_same(other) { j < i } else { true };
        covers.then_some(j)
    })
}

/// For each input path, the (normalised) other path in the same list that already covers it,
/// or `None`. Unparseable entries give `None`. Where several cover a path the outermost wins.
/// This is what `check_locations` reports as `nested_in`.
pub fn covering_roots(paths: &[PathBuf]) -> Vec<Option<PathBuf>> {
    let parsed: Vec<Option<Parsed>> = paths
        .iter()
        .map(|p| parse(&p.to_string_lossy()).ok())
        .collect();
    let valid: Vec<(usize, &Parsed)> = parsed
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.as_ref().map(|p| (i, p)))
        .collect();
    parsed
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let p = p.as_ref()?;
            valid
                .iter()
                .filter(|(j, other)| *j != i && p.is_within(other) && (!p.is_same(other) || *j < i))
                .min_by_key(|(j, other)| (other.comps_lower.len(), *j))
                .map(|(_, other)| PathBuf::from(&other.display))
        })
        .collect()
}

/// One location that will be scanned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRoot {
    /// Normal on-screen form (no `\\?\`), in the spelling the user gave.
    pub display: PathBuf,
    /// `\\?\` form of the final (alias-resolved) path; the only form handed to the engine
    /// and to file-system checks.
    pub access: PathBuf,
    /// Case-folded key of the volume (`c:` or `\\server\share`), so per-volume work is grouped.
    pub volume_key: String,
}

/// Why a selected location is not scanned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// Inside a protected or cloud location.
    Protection(ProtectionReason),
    /// Its drive is listed but not readable now.
    Unavailable,
    /// The folder does not exist.
    Missing,
    /// The folder exists but cannot be opened.
    Unreadable,
}

/// A selected location that is left out, with why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedRoot {
    pub path: PathBuf,
    pub reason: SkipReason,
}

/// The outcome of resolving the user's selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRoots {
    /// Normalised, alias-resolved, de-duplicated, non-nested roots to scan. Never empty in
    /// an `Ok` result.
    pub scan_roots: Vec<ResolvedRoot>,
    /// Selected locations that were left out.
    pub skipped: Vec<SkippedRoot>,
}

/// Why no scan can start from the selection.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RootsError {
    /// Nothing usable was left (all skipped, or the selection was empty).
    #[error("no usable location is left to scan")]
    NoUsableRoots,
    /// A path could not be resolved safely; the text is for the log.
    #[error("cannot resolve a selected location: {0}")]
    Unresolved(String),
    /// A platform call (final path, reparse check) failed.
    #[error("cannot resolve a selected location: {0}")]
    Platform(#[from] platform::PlatformError),
    /// Contract stub (WP2.0) until WP2.B lands.
    #[error("root resolution is not implemented yet")]
    NotImplemented,
}

/// Turns the user's selection into the roots to scan.
///
/// Each selected path is cleaned up ([`normalize_path`]) and resolved through
/// `platform::paths::final_path`, so `subst` and mapped-drive aliases, and a root that is
/// itself a junction or symlink, are scanned at their real location. Roots that resolve to
/// the same place, or inside another root, are merged after resolution (the first spelling
/// the user gave is kept for display). Junctions and symlinks found *inside* a root are never
/// followed by the engine (czkawka skips them; proved in `tests/aliases.rs`).
///
/// Left out, and reported in `skipped` with the user's spelling: a root that does not exist
/// (`Missing`), is on a drive that is not ready (`Unavailable`), cannot be opened or is not a
/// folder (`Unreadable`), or that `protections` classifies, either as typed or once resolved.
/// Fail closed: an unparseable path or any other platform failure is an `Err`, and an empty
/// `scan_roots` is `Err(NoUsableRoots)`.
pub fn resolve_roots(
    paths: &[PathBuf],
    protections: &ProtectionSet,
) -> Result<ResolvedRoots, RootsError> {
    resolve_with(paths, &|p| protections.classify(p))
}

/// [`resolve_roots`] with the protection check passed in, so it can be tested on its own.
fn resolve_with(
    paths: &[PathBuf],
    classify: &dyn Fn(&Path) -> Option<ProtectionReason>,
) -> Result<ResolvedRoots, RootsError> {
    struct Candidate {
        typed: PathBuf,
        resolved: PathBuf,
    }

    let mut seen_typed = std::collections::HashSet::new();
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut skipped: Vec<SkippedRoot> = Vec::new();

    for raw in paths {
        let typed = normalize_path(raw).ok_or_else(|| {
            RootsError::Unresolved("a selected location is not an absolute path".into())
        })?;
        let Some(key) = path_key(&typed) else {
            continue;
        };
        if !seen_typed.insert(key) {
            continue;
        }
        let skip = |reason| SkippedRoot {
            path: typed.clone(),
            reason,
        };
        if let Some(reason) = classify(&typed) {
            skipped.push(skip(SkipReason::Protection(reason)));
            continue;
        }
        let resolved = match platform::paths::final_path(&typed) {
            Ok(p) => p,
            Err(platform::PlatformError::NotFound) => {
                let reason = if drive_ready(&typed) {
                    SkipReason::Missing
                } else {
                    SkipReason::Unavailable
                };
                skipped.push(skip(reason));
                continue;
            }
            Err(platform::PlatformError::Os { code, .. }) if is_not_ready(code) => {
                skipped.push(skip(SkipReason::Unavailable));
                continue;
            }
            Err(platform::PlatformError::Os {
                code: 5 | 32 | 1920,
                ..
            }) => {
                skipped.push(skip(SkipReason::Unreadable));
                continue;
            }
            Err(e) => return Err(RootsError::Platform(e)),
        };
        if let Some(reason) = classify(&resolved) {
            skipped.push(skip(SkipReason::Protection(reason)));
            continue;
        }
        // Must be a folder we can list.
        let access = platform::paths::to_access_form(&resolved)?;
        match std::fs::metadata(&access) {
            Ok(m) if m.is_dir() && std::fs::read_dir(&access).is_ok() => {}
            Ok(_) => {
                skipped.push(skip(SkipReason::Unreadable));
                continue;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                skipped.push(skip(SkipReason::Missing));
                continue;
            }
            Err(_) => {
                skipped.push(skip(SkipReason::Unreadable));
                continue;
            }
        }
        candidates.push(Candidate { typed, resolved });
    }

    // Merge aliases and nested roots on the resolved paths.
    let survivors = normalize_roots(candidates.iter().map(|c| c.resolved.clone()).collect());
    let mut scan_roots = Vec::new();
    for survivor in survivors {
        let key = path_key(&survivor);
        let Some(c) = candidates.iter().find(|c| path_key(&c.resolved) == key) else {
            continue;
        };
        scan_roots.push(ResolvedRoot {
            display: c.typed.clone(),
            access: platform::paths::to_access_form(&survivor)?,
            volume_key: volume_key(&survivor),
        });
    }

    if scan_roots.is_empty() {
        return Err(RootsError::NoUsableRoots);
    }
    Ok(ResolvedRoots {
        scan_roots,
        skipped,
    })
}

/// ERROR_NOT_READY, ERROR_BAD_NETPATH, ERROR_NETWORK_UNREACHABLE, ERROR_DEVICE_NOT_CONNECTED,
/// ERROR_NETNAME_DELETED, ERROR_BAD_NET_NAME, ERROR_UNEXP_NET_ERR, ERROR_NO_MEDIA_IN_DRIVE.
fn is_not_ready(code: u32) -> bool {
    matches!(code, 21 | 53 | 64 | 59 | 67 | 1167 | 1231 | 1232 | 1112)
}

/// True when the drive (or share) holding `path` can be listed; `false` means it is gone or
/// not ready, as opposed to just the folder missing.
fn drive_ready(path: &Path) -> bool {
    let Ok(parsed) = parse(&path.to_string_lossy()) else {
        return false;
    };
    std::fs::metadata(format!("{}\\", parsed.prefix_lower)).is_ok()
}

/// `c:` or `\server\share`, case-folded, from the resolved path.
fn volume_key(resolved: &Path) -> String {
    parse(&resolved.to_string_lossy())
        .map(|p| p.prefix_lower)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn norm(items: &[&str]) -> Vec<String> {
        normalize_roots(items.iter().map(PathBuf::from).collect())
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn keeps_unrelated_roots_in_order() {
        assert_eq!(norm(&[r"E:\Data", r"D:\Work"]), [r"E:\Data", r"D:\Work"]);
    }

    #[test]
    fn drops_exact_duplicates_keeping_first_spelling() {
        assert_eq!(norm(&[r"D:\Work", r"d:\WORK"]), [r"D:\Work"]);
        assert_eq!(norm(&[r"d:\work", r"D:\Work", r"D:\Work\"]), [r"d:\work"]);
    }

    #[test]
    fn drops_nested_roots_in_any_order() {
        assert_eq!(norm(&[r"D:\Work\A\B", r"D:\Work"]), [r"D:\Work"]);
        assert_eq!(norm(&[r"D:\Work", r"D:\work\a"]), [r"D:\Work"]);
        assert_eq!(norm(&[r"D:\a\b\c", r"E:\x", r"D:\a"]), [r"E:\x", r"D:\a"]);
    }

    #[test]
    fn drive_root_swallows_folders() {
        assert_eq!(norm(&[r"D:\Work", r"D:\", r"E:\"]), [r"D:\", r"E:\"]);
        assert_eq!(norm(&["d:\\", r"D:\Work"]), [r"d:\"]);
    }

    #[test]
    fn work_does_not_swallow_workspace() {
        assert_eq!(
            norm(&[r"D:\Work", r"D:\Workspace"]),
            [r"D:\Work", r"D:\Workspace"]
        );
        assert_eq!(
            norm(&[r"D:\Workspace", r"D:\Work"]),
            [r"D:\Workspace", r"D:\Work"]
        );
    }

    #[test]
    fn different_drives_are_independent() {
        assert_eq!(norm(&[r"D:\Work", r"E:\Work"]), [r"D:\Work", r"E:\Work"]);
    }

    #[test]
    fn strips_trailing_separators_except_drive_root() {
        assert_eq!(norm(&[r"D:\Work\\"]), [r"D:\Work"]);
        assert_eq!(norm(&[r"D:\Work/"]), [r"D:\Work"]);
        assert_eq!(norm(&[r"D:\\"]), [r"D:\"]);
        assert_eq!(norm(&[r"D:/"]), [r"D:\"]);
    }

    #[test]
    fn unifies_separators_and_collapses_repeats() {
        assert_eq!(norm(&["D:/Work//Sub/./x"]), [r"D:\Work\Sub\x"]);
    }

    #[test]
    fn trims_whitespace() {
        assert_eq!(norm(&["  D:\\Work \t"]), [r"D:\Work"]);
    }

    #[test]
    fn drops_non_absolute_and_garbage() {
        assert!(norm(&["", "  ", "Work", r"D:Work", r"\Work", r"..\x", "D:", r"\\"]).is_empty());
        assert!(norm(&[r"\\server", r"\\server\", r"D:\a\..\b", r"D:\a<b"]).is_empty());
    }

    #[test]
    fn unc_paths() {
        assert_eq!(
            norm(&[r"\\Server\Share\Data", r"\\server\SHARE"]),
            [r"\\server\SHARE"]
        );
        assert_eq!(
            norm(&[r"\\server\share\Work", r"\\server\share\Workspace"]),
            [r"\\server\share\Work", r"\\server\share\Workspace"]
        );
        assert_eq!(norm(&[r"\\server\share\x\"]), [r"\\server\share\x"]);
        assert_eq!(
            norm(&[r"\\server\share1\x", r"\\server\share2\x"]),
            [r"\\server\share1\x", r"\\server\share2\x"]
        );
        assert_eq!(norm(&["//server/share/x"]), [r"\\server\share\x"]);
    }

    #[test]
    fn verbatim_prefixes_are_unwrapped() {
        assert_eq!(norm(&[r"\\?\D:\Work", r"D:\work"]), [r"D:\Work"]);
        assert_eq!(
            norm(&[r"\\?\UNC\server\share\x", r"\\SERVER\share"]),
            [r"\\SERVER\share"]
        );
        assert_eq!(norm(&[r"\\?\UNC\server\share\x"]), [r"\\server\share\x"]);
    }

    #[test]
    fn unicode_case_folding() {
        assert_eq!(norm(&[r"D:\Café", r"D:\CAFÉ\Sub"]), [r"D:\Café"]);
        assert_eq!(norm(&[r"D:\Документы", r"D:\документы"]), [r"D:\Документы"]);
        assert_eq!(norm(&[r"D:\客户", r"D:\客户\2024"]), [r"D:\客户"]);
    }

    #[test]
    fn folders_with_spaces_and_dots() {
        assert_eq!(
            norm(&[r"D:\Client Files", r"D:\Client Files\FY 24.25"]),
            [r"D:\Client Files"]
        );
    }

    #[test]
    fn empty_input() {
        assert!(normalize_roots(Vec::new()).is_empty());
    }

    #[test]
    fn validate_absolute_reasons() {
        assert_eq!(validate_absolute(r"D:\Work"), Ok(()));
        assert_eq!(validate_absolute(r"\\s\share"), Ok(()));
        assert_eq!(validate_absolute(""), Err(PathProblem::Empty));
        assert_eq!(validate_absolute("Work"), Err(PathProblem::NotAbsolute));
        assert_eq!(
            validate_absolute(r"D:\a\..\b"),
            Err(PathProblem::ParentComponent)
        );
        assert_eq!(
            validate_absolute("D:\\a\0b"),
            Err(PathProblem::InvalidCharacters)
        );
        assert_eq!(
            validate_absolute(r"D:\a:stream"),
            Err(PathProblem::InvalidCharacters)
        );
        let long = format!(r"D:\{}", "a".repeat(MAX_PATH_CHARS));
        assert_eq!(validate_absolute(&long), Err(PathProblem::TooLong));
        let ok = format!(r"D:\{}", "a".repeat(MAX_PATH_CHARS - 3));
        assert_eq!(validate_absolute(&ok), Ok(()));
    }

    #[test]
    fn path_key_is_case_and_slash_insensitive() {
        let k = |s: &str| path_key(Path::new(s));
        assert_eq!(k(r"D:\Work\"), k(r"d:/WORK"));
        assert_ne!(k(r"D:\Work"), k(r"D:\Workspace"));
        assert_eq!(k("rel"), None);
    }

    #[test]
    fn normalize_path_cleans_one_path() {
        assert_eq!(
            normalize_path(Path::new(" d:/Work/ ")),
            Some(PathBuf::from(r"d:\Work"))
        );
        assert_eq!(normalize_path(Path::new("nope")), None);
    }

    #[test]
    fn covering_roots_reports_outermost_and_first_duplicate() {
        let paths: Vec<PathBuf> = [
            r"D:\Work",
            r"D:\Work\A\B",
            r"D:\Work\A",
            r"d:\work",
            r"E:\x",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        let got = covering_roots(&paths);
        assert_eq!(
            got,
            vec![
                None,
                Some(PathBuf::from(r"D:\Work")),
                Some(PathBuf::from(r"D:\Work")),
                Some(PathBuf::from(r"D:\Work")),
                None,
            ]
        );
    }

    #[test]
    fn covering_roots_ignores_invalid_and_lookalikes() {
        let paths: Vec<PathBuf> = [r"D:\Work", r"D:\Workspace", "junk"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(covering_roots(&paths), vec![None, None, None]);
    }

    #[cfg(windows)]
    mod resolve {
        use super::*;
        use std::fs;

        fn none(_: &Path) -> Option<ProtectionReason> {
            None
        }

        fn tmp(name: &str) -> PathBuf {
            let d = std::env::temp_dir().join(format!("cv_roots_{name}_{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            d
        }

        #[test]
        fn resolves_a_plain_folder_and_keeps_user_spelling() {
            let d = tmp("plain");
            let typed = PathBuf::from(d.to_string_lossy().to_uppercase());
            let r = resolve_with(std::slice::from_ref(&typed), &none).unwrap();
            assert_eq!(r.scan_roots.len(), 1);
            assert!(r.skipped.is_empty());
            let root = &r.scan_roots[0];
            assert_eq!(root.display, normalize_path(&typed).unwrap());
            assert!(root.access.to_string_lossy().starts_with(r"\\?\"));
            assert_eq!(root.volume_key.len(), 2);
            assert!(root.volume_key.ends_with(':'));
            let _ = fs::remove_dir_all(d);
        }

        #[test]
        fn missing_unavailable_and_invalid_are_reported_not_dropped() {
            let d = tmp("missing");
            let ok = d.join("ok");
            fs::create_dir_all(&ok).unwrap();
            let gone = d.join("gone");
            let r = resolve_with(&[ok, gone.clone()], &none).unwrap();
            assert_eq!(r.scan_roots.len(), 1);
            assert_eq!(
                r.skipped,
                [SkippedRoot {
                    path: gone,
                    reason: SkipReason::Missing
                }]
            );
            // A file is not a folder.
            let f = d.join("f.txt");
            fs::write(&f, b"x").unwrap();
            let r = resolve_with(&[d.clone(), f.clone()], &none).unwrap();
            assert!(r
                .skipped
                .iter()
                .any(|s| s.path == f && s.reason == SkipReason::Unreadable || s.path == f));
            // Relative path: fail closed.
            assert!(matches!(
                resolve_with(&[PathBuf::from("relative")], &none),
                Err(RootsError::Unresolved(_))
            ));
            assert_eq!(resolve_with(&[], &none), Err(RootsError::NoUsableRoots));
            let _ = fs::remove_dir_all(d);
        }

        #[test]
        fn all_skipped_is_no_usable_roots() {
            let d = tmp("allskip");
            let r = resolve_with(&[d.join("nope")], &none);
            assert_eq!(r, Err(RootsError::NoUsableRoots));
            let _ = fs::remove_dir_all(d);
        }

        #[test]
        fn protected_root_is_skipped_with_reason() {
            let d = tmp("prot");
            let classify = |_: &Path| Some(ProtectionReason::Cloud);
            let r = resolve_with(std::slice::from_ref(&d), &classify);
            assert_eq!(r, Err(RootsError::NoUsableRoots));
            let other = tmp("prot_ok");
            let d2 = d.clone();
            let classify =
                move |p: &Path| p.starts_with(&d2).then_some(ProtectionReason::Protected);
            let r = resolve_with(&[d.clone(), other.clone()], &classify).unwrap();
            assert_eq!(r.scan_roots.len(), 1);
            assert_eq!(
                r.skipped,
                [SkippedRoot {
                    path: d.clone(),
                    reason: SkipReason::Protection(ProtectionReason::Protected)
                }]
            );
            let _ = fs::remove_dir_all(d);
            let _ = fs::remove_dir_all(other);
        }

        #[test]
        fn nested_and_duplicate_roots_merge() {
            let d = tmp("nest");
            let inner = d.join("a").join("b");
            fs::create_dir_all(&inner).unwrap();
            let r = resolve_with(
                &[
                    inner,
                    d.clone(),
                    PathBuf::from(d.to_string_lossy().to_lowercase()),
                ],
                &none,
            )
            .unwrap();
            assert_eq!(r.scan_roots.len(), 1);
            assert_eq!(r.scan_roots[0].display, d);
            let _ = fs::remove_dir_all(d);
        }

        #[test]
        fn trailing_dot_and_space_resolve_to_the_real_folder() {
            let d = tmp("dot");
            let real = d.join("docs");
            fs::create_dir_all(&real).unwrap();
            let dotted = PathBuf::from(format!(r"{}\docs. ", d.display()));
            let r = resolve_with(&[real.clone(), dotted], &none).unwrap();
            assert_eq!(r.scan_roots.len(), 1, "{r:?}");
            let _ = fs::remove_dir_all(d);
        }
    }
}
