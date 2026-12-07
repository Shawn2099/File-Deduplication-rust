//! Sleep prevention: an RAII guard around `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)`
//! held on the scan thread so the PC does not sleep during a long scan (WP1.D).
//!
//! The execution state is per thread, so the guard must be created on the thread that does the
//! work and is `!Send` to stop it being moved to another thread and released there. Dropping
//! restores `ES_CONTINUOUS` on every exit path, including panic unwinding.

use std::marker::PhantomData;
use windows::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED, EXECUTION_STATE,
};

/// Keeps the system awake (display may still turn off) while alive.
#[must_use = "the PC may sleep again as soon as the guard is dropped"]
pub struct KeepAwake {
    set_state: fn(EXECUTION_STATE),
    _not_send: PhantomData<*const ()>,
}

fn set_real(state: EXECUTION_STATE) {
    // SAFETY: plain Win32 call with valid flags; it only changes this thread's state.
    unsafe {
        SetThreadExecutionState(state);
    }
}

impl KeepAwake {
    /// Prevents system sleep until the returned guard is dropped.
    pub fn new() -> Self {
        Self::with_backend(set_real)
    }

    fn with_backend(set_state: fn(EXECUTION_STATE)) -> Self {
        set_state(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        Self {
            set_state,
            _not_send: PhantomData,
        }
    }
}

impl Default for KeepAwake {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        (self.set_state)(ES_CONTINUOUS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static CALLS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    }

    fn record(state: EXECUTION_STATE) {
        CALLS.with(|c| c.borrow_mut().push(state.0));
    }

    fn calls() -> Vec<u32> {
        CALLS.with(|c| c.borrow().clone())
    }

    const SET: u32 = ES_CONTINUOUS.0 | ES_SYSTEM_REQUIRED.0;

    #[test]
    fn sets_on_create_and_clears_on_drop() {
        CALLS.with(|c| c.borrow_mut().clear());
        let g = KeepAwake::with_backend(record);
        assert_eq!(calls(), vec![SET]);
        drop(g);
        assert_eq!(calls(), vec![SET, ES_CONTINUOUS.0]);
    }

    #[test]
    fn drop_runs_on_panic_unwind() {
        CALLS.with(|c| c.borrow_mut().clear());
        let r = std::panic::catch_unwind(|| {
            let _g = KeepAwake::with_backend(record);
            panic!("scan crashed");
        });
        assert!(r.is_err());
        assert_eq!(calls(), vec![SET, ES_CONTINUOUS.0]);
    }

    #[test]
    fn real_guard_creates_and_drops() {
        let g = KeepAwake::new();
        drop(g);
    }
}
