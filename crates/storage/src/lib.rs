//! SQLite snapshot store for the last completed scan (production plan WP1.A).
//!
//! Will hold the `scan`, `grp` and `file` tables (`PRAGMA user_version` migrations), write a
//! whole scan in one transaction so a crash keeps the old snapshot, and serve the paged
//! queries behind `get_result_summary`, `get_filter_options`, `query_groups` and
//! `file_path(file_id)`. Empty until WP1.A.
