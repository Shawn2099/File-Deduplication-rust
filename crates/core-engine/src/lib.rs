//! Modular deduplication engine adapter implementing `domain::DuplicateScanner`.
//!
//! Wraps `czkawka_core::tools::duplicate::DuplicateFinder` (BLAKE3 hashing, size precheck,
//! crossbeam progress channel, and atomic cancellation) while keeping `czkawka_core` types
//! completely isolated behind `domain` contracts.
//!
//! Module map (production plan section 1): `engine` runs the scan, `params` holds scan
//! tuning, `progress` maps engine progress, `results` builds groups, `roots` normalises the
//! selected locations, `protections` lists skipped system locations, `completion` decides
//! whether a scan may be reported as complete, and `drives` lists drives.

pub mod completion;
pub mod drives;
pub mod engine;
pub mod params;
pub mod progress;
pub mod protections;
pub mod results;
pub mod roots;

pub use engine::CzkawkaEngineAdapter;
pub use params::{apply_performance, thread_count_for};
pub use protections::{built_in_windows_exclusions, default_c_user_folders};
