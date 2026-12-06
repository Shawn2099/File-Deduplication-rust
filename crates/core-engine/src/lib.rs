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
pub mod prepare;
pub mod progress;
pub mod protections;
pub mod results;
pub mod roots;

pub use completion::{post_check, run_scan_checked, CompletionOutcome, CompletionReport};
pub use engine::CzkawkaEngineAdapter;
pub use params::{apply_performance, exclusion_set, scan_config, thread_count_for};
pub use prepare::{prepare_scan, protections_for_paths, PrepareError, PreparedScan};
pub use protections::{built_in_windows_exclusions, default_c_user_folders};
pub use protections::{resolve_protections, ProtectionError, ProtectionReason, ProtectionSet};
pub use roots::{resolve_roots, ResolvedRoot, ResolvedRoots, RootsError, SkipReason, SkippedRoot};
