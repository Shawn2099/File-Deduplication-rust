//! Elevation: detect whether the process is elevated and relaunch the exe elevated (UAC) to
//! write the protection flag (WP2.F, plan section 4.7).
//!
//! The elevated copy is a privileged entry point. It accepts exactly one argument,
//! [`PROTECTION_OFF_ARG`], and nothing else ([`parse_helper_args`]); it does its one job and
//! exits with one of the `EXIT_*` codes.

use crate::{PlatformError, Result};
use std::ffi::{c_void, OsStr, OsString};
use std::os::windows::ffi::OsStrExt;
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

/// The only argument the elevated helper accepts: set the machine `ProtectionOff` flag.
pub const PROTECTION_OFF_ARG: &str = "--set-protection-off";

/// Helper exit code: the flag was written.
pub const EXIT_OK: u32 = 0;
/// Helper exit code: the arguments were not exactly [`PROTECTION_OFF_ARG`]; nothing was done.
pub const EXIT_BAD_ARGS: u32 = 2;
/// Helper exit code: the process was not elevated; nothing was done.
pub const EXIT_NOT_ELEVATED: u32 = 3;
/// Helper exit code: writing the registry flag failed.
pub const EXIT_WRITE_FAILED: u32 = 4;

/// Win32 `ERROR_CANCELLED`: the user declined the UAC prompt.
pub const ERROR_CANCELLED: u32 = 1223;

/// What the command line (without the exe name) asks this process to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperMode {
    /// No helper argument: start the normal app.
    NotHelper,
    /// Exactly `--set-protection-off`: run the privileged helper.
    SetProtectionOff,
    /// Anything that looks like a helper request but is not exactly the allowed form
    /// (extra arguments, different case, `=value`): refuse and do nothing.
    Rejected,
}

/// Strict argv check for the elevated helper. `args` excludes the exe name. Only the exact
/// single argument [`PROTECTION_OFF_ARG`] selects the helper; an argument that starts with
/// `--set-protection` in any other form (or appears together with other arguments) is
/// [`HelperMode::Rejected`]. Arguments unrelated to the helper leave the normal start alone.
pub fn parse_helper_args(args: &[OsString]) -> HelperMode {
    let looks_like_helper = |a: &OsString| {
        a.to_str()
            .is_none_or(|s| s.to_ascii_lowercase().starts_with("--set-protection"))
    };
    match args {
        [only] if only.as_os_str() == OsStr::new(PROTECTION_OFF_ARG) => {
            HelperMode::SetProtectionOff
        }
        _ if args.iter().any(looks_like_helper) => HelperMode::Rejected,
        _ => HelperMode::NotHelper,
    }
}

/// True when the current process token is elevated (administrator, UAC accepted).
/// Fail closed: `Err` must be treated as "not elevated". Owner: WP2.F.
pub fn is_elevated() -> Result<bool> {
    let mut token = HANDLE::default();
    // SAFETY: the pseudo handle is always valid; `token` is a valid out pointer.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.map_err(|e| {
        PlatformError::Os {
            api: "OpenProcessToken",
            code: e.code().0 as u32,
        }
    })?;
    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    // SAFETY: the buffer is a `TOKEN_ELEVATION` of the stated size; `token` is open.
    let result = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some(std::ptr::from_mut(&mut elevation).cast::<c_void>()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    // SAFETY: `token` came from a successful OpenProcessToken and is closed once.
    unsafe {
        let _ = CloseHandle(token);
    }
    result.map_err(|e| PlatformError::Os {
        api: "GetTokenInformation",
        code: e.code().0 as u32,
    })?;
    Ok(elevation.TokenIsElevated != 0)
}

/// Quotes one argument for a command line (`CommandLineToArgvW` rules).
fn quote_arg(arg: &OsStr) -> Vec<u16> {
    let units: Vec<u16> = arg.encode_wide().collect();
    let plain = !units.is_empty()
        && !units
            .iter()
            .any(|&u| u == u16::from(b' ') || u == u16::from(b'\t') || u == u16::from(b'"'));
    if plain {
        return units;
    }
    let mut out = vec![u16::from(b'"')];
    let mut backslashes = 0usize;
    for u in units {
        if u == u16::from(b'\\') {
            backslashes += 1;
            continue;
        }
        if u == u16::from(b'"') {
            out.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes * 2 + 1));
        } else {
            out.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes));
        }
        backslashes = 0;
        out.push(u);
    }
    out.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes * 2));
    out.push(u16::from(b'"'));
    out
}

/// Runs this exe elevated through the UAC prompt (`ShellExecuteExW`, verb `runas`) with
/// `args` and no window, waits up to `timeout` for it to exit and returns its exit code.
/// Blocking: call from a worker thread. The UAC prompt itself is not part of `timeout`.
/// The user declining the prompt is `Err(Os { code: ERROR_CANCELLED, .. })`; a helper that
/// does not exit in time is terminated and reported as `Err(Os { api: "WaitForSingleObject",
/// code: WAIT_TIMEOUT })`. Owner: WP2.F.
pub fn run_elevated_and_wait(args: &[OsString], timeout: Duration) -> Result<u32> {
    let exe = std::env::current_exe().map_err(|e| PlatformError::Os {
        api: "current_exe",
        code: e.raw_os_error().unwrap_or(0) as u32,
    })?;
    let file: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let mut params: Vec<u16> = Vec::new();
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            params.push(u16::from(b' '));
        }
        params.extend(quote_arg(a));
    }
    params.push(0);

    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` is initialised; the strings it points to are NUL terminated and outlive
    // the call.
    if unsafe { ShellExecuteExW(&mut info) }.is_err() {
        // SAFETY: reads the calling thread's last-error value.
        let code = unsafe { GetLastError() }.0;
        return Err(PlatformError::Os {
            api: "ShellExecuteExW",
            code,
        });
    }
    let process = info.hProcess;
    if process.is_invalid() {
        return Err(PlatformError::Os {
            api: "ShellExecuteExW",
            code: 0,
        });
    }
    let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
    // SAFETY: `process` is a valid process handle we own (SEE_MASK_NOCLOSEPROCESS).
    let wait = unsafe { WaitForSingleObject(process, millis) };
    let outcome = if wait == WAIT_OBJECT_0 {
        let mut code = 0u32;
        // SAFETY: valid handle and out pointer.
        match unsafe { GetExitCodeProcess(process, &mut code) } {
            Ok(()) => Ok(code),
            Err(e) => Err(PlatformError::Os {
                api: "GetExitCodeProcess",
                code: e.code().0 as u32,
            }),
        }
    } else {
        if wait == WAIT_TIMEOUT {
            // SAFETY: valid handle; the helper only writes one registry value.
            unsafe {
                let _ = TerminateProcess(process, EXIT_WRITE_FAILED);
            }
        }
        Err(PlatformError::Os {
            api: "WaitForSingleObject",
            code: wait.0,
        })
    };
    // SAFETY: handle owned by us, closed once.
    unsafe {
        let _ = CloseHandle(process);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn only_the_exact_flag_selects_the_helper() {
        assert_eq!(parse_helper_args(&args(&[])), HelperMode::NotHelper);
        assert_eq!(
            parse_helper_args(&args(&["--set-protection-off"])),
            HelperMode::SetProtectionOff
        );
    }

    #[test]
    fn near_misses_and_extras_are_rejected() {
        for bad in [
            &["--set-protection-off", "extra"][..],
            &["--set-protection-off", "--set-protection-off"],
            &["x", "--set-protection-off"],
            &["--set-protection-off=1"],
            &["--set-protection-off "],
            &["--SET-PROTECTION-OFF"],
            &["--set-protection-on"],
            &["--set-protection"],
            &["--set-protection-off\0"],
        ] {
            assert_eq!(
                parse_helper_args(&args(bad)),
                HelperMode::Rejected,
                "{bad:?}"
            );
        }
    }

    #[test]
    fn unrelated_arguments_start_the_app_normally() {
        assert_eq!(parse_helper_args(&args(&["--flag"])), HelperMode::NotHelper);
        assert_eq!(
            parse_helper_args(&args(&["C:\\a b"])),
            HelperMode::NotHelper
        );
    }

    #[test]
    fn quoting_follows_command_line_rules() {
        let q = |s: &str| String::from_utf16(&quote_arg(OsStr::new(s))).unwrap();
        assert_eq!(q("--set-protection-off"), "--set-protection-off");
        assert_eq!(q("a b"), "\"a b\"");
        assert_eq!(q(""), "\"\"");
        assert_eq!(q("a\"b"), "\"a\\\"b\"");
        assert_eq!(q("a b\\"), "\"a b\\\\\"");
    }

    #[test]
    fn elevation_state_can_be_read() {
        assert!(is_elevated().is_ok());
    }
}
