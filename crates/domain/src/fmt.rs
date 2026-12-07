//! Number and size formatting shared by the report, the Excel export and (by contract) the
//! screen: Indian digit grouping and 1024-based sizes with one decimal, like `cv.formatBytes`.

/// `148320` -> `"1,48,320"` (the same as `toLocaleString("en-IN")`).
pub fn indian(n: u64) -> String {
    let s = n.to_string();
    let (head, last3) = if s.len() > 3 {
        s.split_at(s.len() - 3)
    } else {
        ("", s.as_str())
    };
    if head.is_empty() {
        return s;
    }
    let mut out = String::new();
    let first = head.len() % 2;
    if first == 1 {
        out.push_str(&head[..1]);
    }
    for (i, chunk) in head.as_bytes()[first..].chunks(2).enumerate() {
        if i > 0 || first == 1 {
            out.push(',');
        }
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
    }
    out.push(',');
    out.push_str(last3);
    out
}

const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// Splits a byte count into a number and unit: `0 B`, `512 B`, `1.5 KB`, `38.6 GB`.
pub fn size_parts(bytes: u64) -> (String, &'static str) {
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        (bytes.to_string(), UNITS[0])
    } else {
        (format!("{v:.1}"), UNITS[i])
    }
}

/// `"38.6 GB"` (matches the screen's `cv.formatBytes`; `0` is `"0 B"`).
pub fn human_size(bytes: u64) -> String {
    let (n, u) = size_parts(bytes);
    format!("{n} {u}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indian_grouping() {
        assert_eq!(indian(0), "0");
        assert_eq!(indian(999), "999");
        assert_eq!(indian(1000), "1,000");
        assert_eq!(indian(12345), "12,345");
        assert_eq!(indian(148320), "1,48,320");
        assert_eq!(indian(1234567), "12,34,567");
        assert_eq!(indian(12345678), "1,23,45,678");
        assert_eq!(indian(1_000_000_000), "1,00,00,00,000");
    }

    #[test]
    fn sizes_match_the_screen() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(49_100_000), "46.8 MB");
    }
}
