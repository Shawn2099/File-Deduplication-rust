//! Schema and `PRAGMA user_version` migrations.
//!
//! `user_version` equals the number of migrations applied. Append new entries to
//! [`MIGRATIONS`]; never edit or reorder an existing one.

use crate::StorageError;
use rusqlite::Connection;

/// Version 1: the whole snapshot. Ids use AUTOINCREMENT so a file id handed to the UI is never
/// reused by a later snapshot (a stale id then reports "missing" instead of another file).
const V1: &str = "
CREATE TABLE scan (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    scan_id TEXT NOT NULL,
    completed_at_utc TEXT NOT NULL,
    roots_json TEXT NOT NULL,
    total_files_scanned INTEGER NOT NULL,
    skipped_json TEXT NOT NULL,
    changed_during_scan INTEGER NOT NULL,
    trial_limited INTEGER NOT NULL,
    total_groups INTEGER NOT NULL,
    extra_copies INTEGER NOT NULL,
    extra_bytes INTEGER NOT NULL
);
CREATE TABLE grp (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    file_name TEXT NOT NULL,
    name_lower TEXT NOT NULL,
    ext_lower TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    copies INTEGER NOT NULL,
    extra_bytes INTEGER NOT NULL
);
CREATE TABLE file (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    group_id INTEGER NOT NULL REFERENCES grp(id) ON DELETE CASCADE,
    file_name TEXT NOT NULL,
    path TEXT NOT NULL,
    path_lower TEXT NOT NULL,
    drive TEXT NOT NULL
);
CREATE INDEX idx_grp_name_asc    ON grp (name_lower, id);
CREATE INDEX idx_grp_name_desc   ON grp (name_lower DESC, id);
CREATE INDEX idx_grp_size_asc    ON grp (size_bytes, name_lower, id);
CREATE INDEX idx_grp_size_desc   ON grp (size_bytes DESC, name_lower, id);
CREATE INDEX idx_grp_copies_asc  ON grp (copies, name_lower, id);
CREATE INDEX idx_grp_copies_desc ON grp (copies DESC, name_lower, id);
CREATE INDEX idx_grp_ext         ON grp (ext_lower);
CREATE INDEX idx_file_group_drive ON file (group_id, drive);
CREATE INDEX idx_file_drive      ON file (drive);
";

pub(crate) const MIGRATIONS: &[&str] = &[V1];

/// Applies every migration newer than the database's `user_version`, each in its own
/// transaction together with the version bump.
pub(crate) fn migrate(conn: &mut Connection, migrations: &[&str]) -> Result<(), StorageError> {
    let supported = migrations.len() as i64;
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if current > supported {
        return Err(StorageError::NewerSchema {
            found: current,
            supported,
        });
    }
    for (index, sql) in migrations.iter().enumerate().skip(current.max(0) as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", index + 1))?;
        tx.commit()?;
    }
    Ok(())
}
