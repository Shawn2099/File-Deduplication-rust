//! The one place a verbatim path (`\\?\C:\x`, `\\?\UNC\server\share\x`) is turned into the
//! normal Win32 form (`C:\x`, `\\server\share\x`) that the delete checks accept.
//!
//! `std::fs::canonicalize` returns verbatim paths for every file. `dunce::simplified` makes a
//! drive path plain but leaves every `\\?\UNC\` path verbatim, so files on a network share
//! were stored in a form the delete checks refuse. [`plain_form`] keeps dunce's behaviour for
//! drive paths and applies the same rules to share paths.
//!
//! The plain form is only produced when Win32 reaches the very same file through it: every
//! name must be one that Win32 does not rewrite (no trailing dot or space, no reserved device
//! name, no `.`/`..`, no invalid characters) and the result must fit the delete length limit.
//! Anything else is returned unchanged, and the delete checks then refuse it (fail closed).

use platform::delete::{normal_absolute, path_too_long};
use std::path::{Component, Path, PathBuf, Prefix};

/// The normal Win32 form of `path` when it is a verbatim drive or share path that can be
/// written that way safely; otherwise `path` unchanged. Pure, no I/O.
pub fn plain_form(path: &Path) -> PathBuf {
    match path.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            // Unchanged behaviour for local paths (what scans have always stored).
            Prefix::VerbatimDisk(_) => dunce::simplified(path).to_path_buf(),
            Prefix::VerbatimUNC(..) => plain_unc(path).unwrap_or_else(|| path.to_path_buf()),
            _ => path.to_path_buf(),
        },
        _ => path.to_path_buf(),
    }
}

/// `\\?\UNC\server\share\rest` as `\\server\share\rest`, or `None` when that is not safe.
fn plain_unc(path: &Path) -> Option<PathBuf> {
    // A name that is not valid Unicode is left verbatim (never deleted).
    let text = path.to_str()?;
    // Rust only parses the upper-case `UNC\` as `VerbatimUNC`; anything else is refused.
    let rest = text.strip_prefix(r"\\?\UNC\")?;
    let names: Vec<&str> = rest.split('\\').collect();
    // Server and share at least; an empty name (doubled or trailing `\`) is refused.
    if names.len() < 2 || !names.iter().all(|n| safe_name(n)) {
        return None;
    }
    let plain = PathBuf::from(format!(r"\\{rest}"));
    (normal_absolute(&plain) && !path_too_long(&plain)).then_some(plain)
}

/// Device names Win32 maps to a device wherever they appear, with or without an extension
/// (including the superscript-digit forms).
const RESERVED: [&str; 32] = [
    "CON",
    "PRN",
    "AUX",
    "NUL",
    "CONIN$",
    "CONOUT$",
    "COM0",
    "COM1",
    "COM2",
    "COM3",
    "COM4",
    "COM5",
    "COM6",
    "COM7",
    "COM8",
    "COM9",
    "COM\u{b9}",
    "COM\u{b2}",
    "COM\u{b3}",
    "LPT0",
    "LPT1",
    "LPT2",
    "LPT3",
    "LPT4",
    "LPT5",
    "LPT6",
    "LPT7",
    "LPT8",
    "LPT9",
    "LPT\u{b9}",
    "LPT\u{b2}",
    "LPT\u{b3}",
];

/// A name Win32 uses as written: not empty, at most 255 UTF-16 units, no control or invalid
/// characters, no trailing dot or space (Win32 strips them), and not a device name.
fn safe_name(name: &str) -> bool {
    if name.is_empty() || name.encode_utf16().count() > 255 {
        return false;
    }
    let bad_char = |c: char| {
        (c as u32) < 32 || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    };
    if name.chars().any(bad_char) || name.ends_with('.') || name.ends_with(' ') {
        return false;
    }
    // `con.txt` and `con .txt` are the device too: compare the part before the first dot,
    // without trailing spaces (stricter than Windows 11, never looser).
    let base = name.split('.').next().unwrap_or("").trim_end_matches(' ');
    !RESERVED.iter().any(|r| base.eq_ignore_ascii_case(r))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn pf(s: &str) -> PathBuf {
        plain_form(Path::new(s))
    }

    #[test]
    fn verbatim_share_path_becomes_plain() {
        assert_eq!(
            pf(r"\\?\UNC\10.10.153.208\SoleCopyTest\Archive\a b.txt"),
            PathBuf::from(r"\\10.10.153.208\SoleCopyTest\Archive\a b.txt")
        );
        assert_eq!(pf(r"\\?\UNC\srv\share"), PathBuf::from(r"\\srv\share"));
        // The plain result is what the delete checks accept.
        assert!(normal_absolute(&pf(r"\\?\UNC\srv\share\x.txt")));
    }

    #[test]
    fn verbatim_drive_path_becomes_plain() {
        assert_eq!(pf(r"\\?\C:\Data\x.txt"), PathBuf::from(r"C:\Data\x.txt"));
    }

    #[test]
    fn plain_paths_are_unchanged() {
        assert_eq!(pf(r"C:\Data\x.txt"), PathBuf::from(r"C:\Data\x.txt"));
        assert_eq!(
            pf(r"\\srv\share\x.txt"),
            PathBuf::from(r"\\srv\share\x.txt")
        );
    }

    #[test]
    fn unsafe_share_paths_stay_verbatim() {
        for s in [
            r"\\?\UNC\srv\share\dir.\x.txt", // trailing dot: Win32 would reach `dir`
            r"\\?\UNC\srv\share\x.txt.",     // trailing dot on the file
            r"\\?\UNC\srv\share\x.txt ",     // trailing space
            r"\\?\UNC\srv\share\.\x.txt",    // `.`
            r"\\?\UNC\srv\share\..\x.txt",   // `..`
            r"\\?\UNC\srv\share\CON",        // device name
            r"\\?\UNC\srv\share\con.txt",    // device name with extension
            r"\\?\UNC\srv\share\COM1 .log",  // device name, trailing space before the dot
            "\\\\?\\UNC\\srv\\share\\LPT\u{b9}", // superscript device name
            r"\\?\UNC\srv\share\a\\b.txt",   // empty name
            r"\\?\UNC\srv\share\",           // trailing separator
            r"\\?\UNC\srv",                  // no share
            r"\\?\UNC\.\share\x",            // would become a `\\.\` device path
            r"\\?\UNC\srv\share\a/b.txt",    // `/` is a literal name character here
            r"\\?\unc\srv\share\x.txt",      // not parsed as a share by Rust
            r"\\?\GLOBALROOT\Device\x",      // not a drive or share
            r"\\?\Volume{1234}\x.txt",       // volume GUID path
            r"\\.\C:\x.txt",                 // device path
        ] {
            assert_eq!(pf(s), PathBuf::from(s), "{s}");
        }
    }

    #[test]
    fn long_share_path_stays_verbatim_and_is_refused() {
        // 259 units in plain form: allowed. 260: kept verbatim (still too long).
        let head = r"\\srv\share\";
        let fits = format!("{head}{}", "a".repeat(259 - head.len()));
        let over = format!("{head}{}", "a".repeat(260 - head.len()));
        let verb = |p: &str| format!(r"\\?\UNC\{}", &p[2..]);
        assert_eq!(pf(&verb(&fits)), PathBuf::from(&fits));
        let kept = pf(&verb(&over));
        assert_eq!(kept, PathBuf::from(verb(&over)));
        assert!(path_too_long(&kept) && !normal_absolute(&kept));
    }

    #[test]
    fn long_drive_path_behaviour_is_unchanged() {
        let p = format!(r"\\?\C:\{}", "a".repeat(300));
        assert_eq!(pf(&p), PathBuf::from(&p));
    }
}
