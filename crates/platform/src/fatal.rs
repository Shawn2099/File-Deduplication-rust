//! Fatal start-up errors: show a native message box when the app cannot even open its
//! window (WP6.B).

/// Show a modal error box with an OK button. Used only when start-up fails before any window
/// exists. Keep `text` short and free of paths or raw error text.
#[cfg(windows)]
pub fn show(title: &str, text: &str) {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let (title, text) = (wide(title), wide(text));
    // SAFETY: both buffers are NUL-terminated and outlive the call; no owner window.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Non-Windows: print to stderr.
#[cfg(not(windows))]
pub fn show(title: &str, text: &str) {
    eprintln!("{title}: {text}");
}
