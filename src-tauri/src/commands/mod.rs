//! IPC commands, one module per area. Every command is listed in `generate_handler!` in
//! `lib.rs`; a package that changes a command's signature edits only its own module.

pub mod app;
pub mod delete;
pub mod diagnostics;
pub mod files;
pub mod licence;
pub mod report;
pub mod results;
pub mod scan;
pub mod settings;
