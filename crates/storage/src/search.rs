//! The search box rule (see `docs/plan/RELEASE_PLAN.md` section 2).
//!
//! The box text becomes one of four kinds. Everything is compared against columns that were
//! folded in Rust (`name_lower`, `folder_lower`, `path_lower`), and every needle is a bound
//! parameter, so `%`, `_`, `[`, quotes and `\` are always literal.

use crate::paths::fold;
use rusqlite::types::Value;

/// What the search box asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Nothing usable: no search filter.
    Empty,
    /// No `\`: part of any copy's file name, or one whole folder name.
    Text(String),
    /// Whole consecutive folders anywhere in the path, optionally followed by the file name.
    /// Stored as `\a\b\`.
    Segments(String),
    /// A pasted path (folded, no trailing `\`): that file, or that folder and everything
    /// below it. `long` is the same path in the `\\?\` long form, folded like `path_lower`.
    Path { short: String, long: String },
}

fn has_drive(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// Turns the box text into a [`Kind`].
pub(crate) fn parse(text: &str) -> Kind {
    let mut t = text.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t = t[1..t.len() - 1].trim();
    }
    let t = fold(&t.replace('/', r"\").replace('\0', ""));
    if t.is_empty() {
        return Kind::Empty;
    }
    // A pasted long form is the same path as its short form.
    let t = if let Some(unc) = t.strip_prefix(r"\\?\unc\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = t.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        t
    };
    if t.starts_with(r"\\") || has_drive(&t) {
        return parse_path(&t);
    }
    if !t.contains('\\') {
        return Kind::Text(t);
    }
    let segs: Vec<&str> = t.split('\\').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        Kind::Empty
    } else {
        Kind::Segments(format!(r"\{}\", segs.join(r"\")))
    }
}

fn parse_path(t: &str) -> Kind {
    let short = if let Some(unc) = t.strip_prefix(r"\\") {
        let segs: Vec<&str> = unc.split('\\').filter(|s| !s.is_empty()).collect();
        if segs.is_empty() {
            return Kind::Empty;
        }
        format!(r"\\{}", segs.join(r"\"))
    } else {
        // `x:`, `x:foo` or `x:\foo\`. The drive letter is ASCII, so byte slicing is safe.
        let drive = &t[..2];
        let segs: Vec<&str> = t[2..].split('\\').filter(|s| !s.is_empty()).collect();
        if segs.is_empty() {
            drive.to_string()
        } else {
            format!(r"{drive}\{}", segs.join(r"\"))
        }
    };
    let long = match short.strip_prefix(r"\\") {
        Some(unc) => format!(r"\\?\unc\{unc}"),
        None => format!(r"\\?\{short}"),
    };
    Kind::Path { short, long }
}

/// The folder part of a path, folded, without the drive or `\\server\share` root and without
/// the file name, wrapped in `\` at both ends: `D:\FY 2526\Finance\a.xlsx` gives
/// `\fy 2526\finance\`. A file at a root gives `\`. Never empty.
pub(crate) fn folder_key(path: &str) -> String {
    let p = fold(path);
    let p = if let Some(unc) = p.strip_prefix(r"\\?\unc\") {
        format!(r"\\{unc}")
    } else {
        p.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(p)
    };
    let rest: &str = if let Some(unc) = p.strip_prefix(r"\\") {
        // server\share\rest
        let mut it = unc.splitn(3, '\\');
        let _server = it.next();
        let _share = it.next();
        it.next().unwrap_or("")
    } else if has_drive(&p) {
        &p[2..]
    } else {
        &p
    };
    let mut segs: Vec<&str> = rest.split('\\').filter(|s| !s.is_empty()).collect();
    segs.pop(); // the file name
    if segs.is_empty() {
        r"\".to_string()
    } else {
        format!(r"\{}\", segs.join(r"\"))
    }
}

/// The `grp.id IN (...)` clause for a kind, with its bound parameters. `None` for `Empty`.
pub(crate) fn sql(kind: &Kind) -> Option<(String, Vec<Value>)> {
    let text = |s: &str| Value::Text(s.to_string());
    let (cond, params) = match kind {
        Kind::Empty => return None,
        Kind::Text(t) => (
            "instr(f.name_lower, ?) > 0 OR instr(f.folder_lower, ?) > 0",
            vec![text(t), Value::Text(format!(r"\{t}\"))],
        ),
        Kind::Segments(s) => (
            r"instr(f.folder_lower || f.name_lower || '\', ?) > 0",
            vec![text(s)],
        ),
        Kind::Path { short, long } => (
            "f.path_lower = ? OR (f.path_lower >= ? AND f.path_lower < ?) \
             OR f.path_lower = ? OR (f.path_lower >= ? AND f.path_lower < ?)",
            vec![
                text(short),
                Value::Text(format!(r"{short}\")),
                Value::Text(format!("{short}]")),
                text(long),
                Value::Text(format!(r"{long}\")),
                Value::Text(format!("{long}]")),
            ],
        ),
    };
    Some((
        format!("grp.id IN (SELECT f.group_id FROM file f WHERE {cond})"),
        params,
    ))
}

/// The parts of a copy's path for [`explain`]: how many leading segments are the root (drive
/// or `\server\share`), and all non-empty segments in their original case. The file name is
/// the last segment.
fn split_path(path: &str) -> (usize, Vec<String>) {
    let p = domain::display_path(path);
    let root = if p.starts_with(r"\\") {
        2
    } else if has_drive(&p) {
        1
    } else {
        0
    };
    let segs = p
        .split('\\')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    (root, segs)
}

/// Why a copy matched the search (plan section 2.3): `(name_match, folder_match)`.
/// `folder_match` is the matching folder name(s) in the copy's original case. It is `None`
/// for [`Kind::Empty`] and when the copy matched only by its file name. Runs in Rust for the
/// few rows of a page; it must agree with [`sql`].
pub(crate) fn explain(kind: &Kind, file_name: &str, path: &str) -> (bool, Option<String>) {
    match kind {
        Kind::Empty => (false, None),
        Kind::Text(t) => {
            let name_match = fold(file_name).contains(t.as_str());
            let (root, segs) = split_path(path);
            let folders = segs.get(root..segs.len().saturating_sub(1)).unwrap_or(&[]);
            let folder = folders.iter().find(|f| fold(f) == *t).cloned();
            (name_match, folder)
        }
        Kind::Segments(s) => {
            let needle: Vec<&str> = s.split('\\').filter(|x| !x.is_empty()).collect();
            let (root, segs) = split_path(path);
            let from = root.min(segs.len());
            // Folders plus the file name, folded like `folder_lower || name_lower`.
            let items: Vec<String> = segs[from..].iter().map(|x| fold(x)).collect();
            let (mut name_match, mut folder) = (false, None);
            let n = needle.len();
            if n > 0 && items.len() >= n {
                for i in 0..=items.len() - n {
                    if items[i..i + n].iter().zip(&needle).all(|(a, b)| a == b) {
                        let ends_at_name = i + n == items.len();
                        name_match |= ends_at_name;
                        let folder_end = if ends_at_name { i + n - 1 } else { i + n };
                        if folder.is_none() && folder_end > i {
                            folder = Some(segs[from + i..from + folder_end].join(r"\"));
                        }
                    }
                }
            }
            (name_match, folder)
        }
        Kind::Path { short, .. } => {
            let full = fold(&domain::display_path(path));
            if full == *short {
                return (true, None);
            }
            if !full.starts_with(&format!(r"{short}\")) {
                return (false, None);
            }
            // Below the pasted folder: label it with the pasted folder's own name.
            let (root, segs) = split_path(path);
            let pasted = short.split('\\').filter(|x| !x.is_empty()).count();
            let want = if short.starts_with(r"\\") { 2 } else { 1 };
            let depth = pasted.saturating_sub(want);
            let label = if depth == 0 {
                None
            } else {
                segs.get(root + depth - 1).cloned()
            };
            (false, label)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(s: &str) -> Kind {
        Kind::Segments(s.to_string())
    }

    fn path(s: &str) -> String {
        match parse(s) {
            Kind::Path { short, .. } => short,
            other => panic!("not a path: {other:?}"),
        }
    }

    #[test]
    fn empty_kinds() {
        for s in ["", " ", r"\", r"\\", r"\\\", "\"\"", "\"  \"", "/", "\0"] {
            assert_eq!(parse(s), Kind::Empty, "{s:?}");
        }
    }

    #[test]
    fn text_kind() {
        assert_eq!(parse("  BUDG "), Kind::Text("budg".into()));
        assert_eq!(parse("Al Shab Group"), Kind::Text("al shab group".into()));
        assert_eq!(parse("100%_done"), Kind::Text("100%_done".into()));
        assert_eq!(parse("a\0b"), Kind::Text("ab".into()));
        assert_eq!(parse("ÉCOLE"), Kind::Text("école".into()));
        assert_eq!(parse("\"quoted\""), Kind::Text("quoted".into()));
    }

    #[test]
    fn segments_kind() {
        assert_eq!(parse(r"Clients\2023"), seg(r"\clients\2023\"));
        assert_eq!(parse(r"\Clients\2023\"), seg(r"\clients\2023\"));
        assert_eq!(parse(r"Clients\\2023"), seg(r"\clients\2023\"));
        assert_eq!(parse("Clients/2023"), seg(r"\clients\2023\"));
        assert_eq!(parse(r"finance\budget.xlsx"), seg(r"\finance\budget.xlsx\"));
        assert_eq!(parse(r"\finance"), seg(r"\finance\"));
    }

    #[test]
    fn path_kind() {
        assert_eq!(path(r#""D:\FY 2526\Finance""#), r"d:\fy 2526\finance");
        assert_eq!(path(r"D:\FY 2526\Finance\"), r"d:\fy 2526\finance");
        assert_eq!(path("d:/fy 2526/finance"), r"d:\fy 2526\finance");
        assert_eq!(path(r"D:\"), "d:");
        assert_eq!(path("D:"), "d:");
        assert_eq!(path("D:foo"), r"d:\foo");
        assert_eq!(path(r"\\NAS\Share\x\"), r"\\nas\share\x");
        assert_eq!(path(r"\\?\UNC\NAS\Share\x"), r"\\nas\share\x");
        assert_eq!(path(r"\\?\D:\a"), r"d:\a");
        match parse(r"\\NAS\Share\x") {
            Kind::Path { long, .. } => assert_eq!(long, r"\\?\unc\nas\share\x"),
            other => panic!("{other:?}"),
        }
        match parse(r"D:\a") {
            Kind::Path { long, .. } => assert_eq!(long, r"\\?\d:\a"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn folder_keys() {
        assert_eq!(
            folder_key(r"D:\FY 2526\Al Shab Group\Finance\a.xlsx"),
            r"\fy 2526\al shab group\finance\"
        );
        assert_eq!(folder_key(r"C:\a.txt"), r"\");
        assert_eq!(folder_key(r"\\NAS\Share\x\y\f.txt"), r"\x\y\");
        assert_eq!(folder_key(r"\\NAS\Share\f.txt"), r"\");
        assert_eq!(folder_key(r"\\?\UNC\NAS\Share\x\f.txt"), r"\x\");
        assert_eq!(folder_key(r"\\?\D:\X\f.txt"), r"\x\");
        assert_eq!(folder_key(r"D:\ÉCOLE\f.txt"), r"\école\");
        assert_eq!(folder_key("no-separators.txt"), r"\");
        assert_eq!(folder_key("rel/x"), r"\");
        assert_eq!(folder_key(r"rel\dir\x"), r"\rel\dir\");
        assert_eq!(folder_key(""), r"\");
        assert_eq!(folder_key(r"\\"), r"\");
        assert_eq!(folder_key(r"C:\"), r"\");
        assert_eq!(folder_key(r"\\?\UNC\"), r"\");
    }
}
