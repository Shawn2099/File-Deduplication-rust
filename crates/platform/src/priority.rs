//! Windows background mode for the calling thread: lower CPU, I/O and memory priority, so
//! people using the same PC or file server come first and their cached files stay in memory.
//!
//! Background mode can only be set on the calling thread, so the scan pool calls this from
//! each of its worker threads as they start, on the Low setting only.

use crate::{PlatformError, Result};

/// Puts the calling thread into background mode
/// (`SetThreadPriority(THREAD_MODE_BACKGROUND_BEGIN)`). Stays in effect until the thread ends.
#[cfg(windows)]
pub fn enter_background() -> Result<()> {
    use windows::Win32::Foundation::GetLastError;
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
    };
    // SAFETY: the pseudo handle from GetCurrentThread is always valid for the calling thread.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN).map_err(|_| {
            PlatformError::Os {
                api: "SetThreadPriority",
                code: GetLastError().0,
            }
        })
    }
}

/// Not supported off Windows.
#[cfg(not(windows))]
pub fn enter_background() -> Result<()> {
    Err(PlatformError::Unsupported)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn second_call_on_one_thread_reports_already_background() {
        let (first, second) = std::thread::spawn(|| (enter_background(), enter_background()))
            .join()
            .map_err(|_| "thread panicked")
            .unwrap_or((Err(PlatformError::NotFound), Err(PlatformError::NotFound)));
        assert_eq!(first, Ok(()));
        // ERROR_THREAD_MODE_ALREADY_BACKGROUND (400) proves the first call set the mode.
        assert_eq!(
            second,
            Err(PlatformError::Os {
                api: "SetThreadPriority",
                code: 400
            })
        );
    }
}
