//! Drive of a path, shared by the Drive filter (storage) and the report's "By drive".

/// The drive a path lives on: `C:` for drive-letter paths, `\\server\share` (lower case) for
/// UNC paths, empty when unknown. Handles the `\\?\` and `\\?\UNC\` long-path prefixes.
pub fn drive_of(path: &str) -> String {
    let p = path.strip_prefix(r"\\?\").unwrap_or(path);
    if let Some(unc) = p.strip_prefix(r"UNC\") {
        return unc_root(unc);
    }
    let b = p.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return format!("{}:", (b[0] as char).to_ascii_uppercase());
    }
    if let Some(unc) = p.strip_prefix(r"\\").or_else(|| p.strip_prefix("//")) {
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

/// A path as shown to people: without the `\\?\` long-path prefix (`\\?\UNC\a\b` -> `\\a\b`).
pub fn display_path(path: &str) -> String {
    if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_form() {
        assert_eq!(display_path(r"\\?\D:\a\b.txt"), r"D:\a\b.txt");
        assert_eq!(display_path(r"\\?\UNC\nas\share\f"), r"\\nas\share\f");
        assert_eq!(display_path(r"C:\x"), r"C:\x");
        assert_eq!(drive_of("//NAS/Share/f.txt"), r"\\nas\share");
        assert_eq!(drive_of(r"\\?\UNC\nas\share\f"), r"\\nas\share");
        assert_eq!(drive_of(r"d:\x"), "D:");
    }
}
