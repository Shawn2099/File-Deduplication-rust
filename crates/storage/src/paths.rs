//! Helpers that turn paths into the strings stored in the snapshot.

use std::path::Path;

/// Stored form of a path (lossy for the rare non-UTF-8 name).
pub(crate) fn path_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Case-folding used for every `*_lower` column and for search terms, so both sides agree.
/// SQLite's own `lower()` is ASCII-only, hence the fold happens in Rust.
pub(crate) fn fold(s: &str) -> String {
    s.to_lowercase()
}

/// The drive a path lives on: `C:` for drive-letter paths, `\\server\share` (lower case) for
/// UNC paths, empty when unknown. Handles the `\\?\` and `\\?\UNC\` long-path prefixes.
pub(crate) fn drive_of(path: &str) -> String {
    let p = path.strip_prefix(r"\\?\").unwrap_or(path);
    if let Some(unc) = p.strip_prefix(r"UNC\") {
        return unc_root(unc);
    }
    let b = p.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return format!("{}:", (b[0] as char).to_ascii_uppercase());
    }
    if let Some(unc) = p.strip_prefix(r"\\") {
        return unc_root(unc);
    }
    String::new()
}

fn unc_root(rest: &str) -> String {
    let mut parts = rest.split(['\\', '/']).filter(|s| !s.is_empty());
    match (parts.next(), parts.next()) {
        (Some(server), Some(share)) => format!(r"\\{server}\{share}").to_lowercase(),
        (Some(server), None) => format!(r"\\{server}").to_lowercase(),
        _ => String::new(),
    }
}

/// Normalises a drive value sent by the UI to the stored form.
pub(crate) fn normalize_drive(d: &str) -> String {
    let d = d.trim();
    let b = d.as_bytes();
    if !b.is_empty()
        && b[0].is_ascii_alphabetic()
        && (b.len() == 1 || (b.len() == 2 && b[1] == b':'))
    {
        return format!("{}:", (b[0] as char).to_ascii_uppercase());
    }
    d.to_lowercase()
}

pub(crate) fn clamp_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives() {
        assert_eq!(drive_of(r"c:\a\b.txt"), "C:");
        assert_eq!(drive_of(r"\\?\D:\long\x"), "D:");
        assert_eq!(drive_of(r"\\NAS\Share\dir\f"), r"\\nas\share");
        assert_eq!(drive_of(r"\\?\UNC\NAS\Share\f"), r"\\nas\share");
        assert_eq!(drive_of("relative/x"), "");
        assert_eq!(normalize_drive("c"), "C:");
        assert_eq!(normalize_drive("C:"), "C:");
        assert_eq!(normalize_drive(r"\\NAS\Share"), r"\\nas\share");
    }
}
