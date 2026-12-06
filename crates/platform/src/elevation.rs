//! Elevation: detect whether the process is elevated and relaunch the exe elevated (UAC) to
//! write the protection flag (WP2.F, plan section 4.7).

use crate::{PlatformError, Result};
use std::ffi::OsString;

/// True when the current process token is elevated (administrator, UAC accepted).
/// Fail closed: `Err` must be treated as "not elevated". Owner: WP2.F.
pub fn is_elevated() -> Result<bool> {
    Err(PlatformError::NotImplemented("elevation::is_elevated"))
}

/// Relaunches this exe elevated through the UAC prompt (`ShellExecuteW` with `runas`) with
/// `args`, and returns once it was launched (or the user declined: `Err(Os)`). The elevated
/// copy writes the protection flag and exits. Owner: WP2.F.
pub fn relaunch_elevated(_args: &[OsString]) -> Result<()> {
    Err(PlatformError::NotImplemented(
        "elevation::relaunch_elevated",
    ))
}
