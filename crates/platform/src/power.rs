//! Sleep prevention: an RAII guard around `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)`
//! held on the scan thread so the PC does not sleep during a long scan (WP1.D).
