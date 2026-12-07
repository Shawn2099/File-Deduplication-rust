//! Windows version guard (Phase 6 C15). The build number comes from the registry because
//! `GetVersionEx` reports a false value without a manifest, and the MSI reads the same value,
//! so the installer and the app agree.

use crate::registry;

/// Windows 10 1607 / Windows Server 2016.
pub const MIN_BUILD: u32 = 14393;

/// Parses the `CurrentBuildNumber` registry text (surrounding spaces allowed).
pub fn parse_build(s: &str) -> Option<u32> {
    s.trim().parse().ok()
}

/// The running Windows build number; `None` when it cannot be read.
pub fn build_number() -> Option<u32> {
    registry::read_hklm_string(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuildNumber",
    )
    .ok()
    .flatten()
    .and_then(|s| parse_build(&s))
}

/// An unreadable build is allowed (fail open): a registry quirk must not lock out a working
/// PC, and the MSI is the main guard.
pub fn is_supported(build: Option<u32>) -> bool {
    build.is_none_or(|b| b >= MIN_BUILD)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_build_numbers() {
        assert_eq!(parse_build("14393"), Some(14393));
        assert_eq!(parse_build(" 26100 "), Some(26100));
        assert_eq!(parse_build("abc"), None);
        assert_eq!(parse_build(""), None);
    }

    #[test]
    fn support_threshold() {
        assert!(!is_supported(Some(14392)));
        assert!(is_supported(Some(14393)));
        assert!(is_supported(None));
    }

    #[cfg(windows)]
    #[test]
    fn this_pc_is_supported() {
        let b = build_number().expect("build number readable");
        assert!(b >= MIN_BUILD);
    }
}
