//! A few machine facts for the diagnostic log (CPU model, total RAM, Windows version text).
//! Read once per session, only when diagnostic logging is on. No names, paths or user data.

use crate::registry;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

/// Collapses runs of spaces and trims (CPU names are padded with spaces).
pub fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The CPU model text, for example "Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz".
pub fn cpu_model() -> Option<String> {
    registry::read_hklm_string(
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    )
    .ok()
    .flatten()
    .map(|s| tidy(&s))
    .filter(|s| !s.is_empty())
}

/// The Windows feature-release text (for example "23H2"); `None` when not present.
pub fn windows_display_version() -> Option<String> {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    ["DisplayVersion", "ReleaseId"].iter().find_map(|name| {
        registry::read_hklm_string(key, name)
            .ok()
            .flatten()
            .map(|s| tidy(&s))
            .filter(|s| !s.is_empty())
    })
}

/// Total physical memory in bytes; `None` when it cannot be read.
pub fn total_ram_bytes() -> Option<u64> {
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status` is a valid MEMORYSTATUSEX with `dwLength` set, as the API requires.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some(status.ullTotalPhys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_collapses_spaces() {
        assert_eq!(tidy("  Intel(R)   Core(TM)  i5  "), "Intel(R) Core(TM) i5");
    }

    #[cfg(windows)]
    #[test]
    fn this_pc_reports_ram_and_cpu() {
        assert!(total_ram_bytes().is_some_and(|b| b > 0));
        assert!(cpu_model().is_some());
    }
}
