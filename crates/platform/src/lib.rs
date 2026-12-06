//! Safe wrappers around the Windows APIs ClearVault CA needs, one module per concern
//! (production plan section 1). Each later work package adds the `windows` crate features it
//! uses; unsafe code stays inside this crate behind safe functions.

pub mod drives;
pub mod elevation;
pub mod fatal;
pub mod known_folders;
pub mod paths;
pub mod power;
pub mod registry;
pub mod shell;
