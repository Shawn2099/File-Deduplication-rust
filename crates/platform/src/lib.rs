//! Safe wrappers around the Windows APIs SoleCopy needs, one module per concern
//! (production plan section 1). Each later work package adds the `windows` crate features it
//! uses; unsafe code stays inside this crate behind safe functions.

pub mod delete;
pub mod drives;
pub mod elevation;
pub mod fatal;
pub mod known_folders;
pub mod os;
pub mod paths;
pub mod power;
pub mod priority;
pub mod registry;
pub mod shell;
pub mod sysinfo;

use std::fmt;

/// Why a platform call failed. Every WP2 wrapper returns this so callers can fail closed with
/// one `?`; the text never reaches the user (it can contain OS detail), only the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    /// The wrapper is a WP2.0 contract stub; its owning work package has not landed yet.
    NotImplemented(&'static str),
    /// The item does not exist (missing folder, registry key or value).
    NotFound,
    /// A Windows API failed; carries the Win32/HRESULT code and the API name.
    Os { api: &'static str, code: u32 },
    /// Not running on Windows.
    Unsupported,
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotImplemented(what) => write!(f, "{what} is not implemented yet"),
            Self::NotFound => f.write_str("not found"),
            Self::Os { api, code } => write!(f, "{api} failed with code {code:#x}"),
            Self::Unsupported => f.write_str("not supported on this platform"),
        }
    }
}

impl std::error::Error for PlatformError {}

/// Result of a platform call.
pub type Result<T> = std::result::Result<T, PlatformError>;
