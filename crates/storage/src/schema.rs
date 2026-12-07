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

/// Version 2: keep what is needed to rebuild a `ScanResult` exactly (group id, file modified
/// time) so reports built from the snapshot match what the scan produced.
const V2: &str = "
ALTER TABLE grp ADD COLUMN group_id TEXT NOT NULL DEFAULT '';
ALTER TABLE file ADD COLUMN modified INTEGER;
";

/// Version 3: a per-file lower-case extension, so the extension filter matches any file in a
/// group (a group named `a.jpg` also holds `b.jpeg`). Existing rows are backfilled from the
/// stored file name (SQLite `lower()` is ASCII-only, which covers real extensions; new rows
/// are folded in Rust). `rtrim(name, <name without dots>)` keeps everything up to the last
/// dot; a name with no dot, or only a leading one (`.bashrc`), has no extension.
const V3: &str = "
ALTER TABLE file ADD COLUMN ext_lower TEXT NOT NULL DEFAULT '';
UPDATE file SET ext_lower = CASE
    WHEN instr(file_name, '.') = 0 THEN ''
    WHEN length(rtrim(file_name, replace(file_name, '.', ''))) = 1 THEN ''
    ELSE lower(substr(file_name, length(rtrim(file_name, replace(file_name, '.', ''))) + 1))
END;
CREATE INDEX idx_file_group_ext ON file (group_id, ext_lower);
";

/// Version 4: the newest modified time of each group (for the "Last modified" filter and the
/// "Recently modified" sort) and an index for the default sort (space used by extra copies).
const V4: &str = "
ALTER TABLE grp ADD COLUMN newest_modified INTEGER;
UPDATE grp SET newest_modified = (SELECT MAX(modified) FROM file WHERE file.group_id = grp.id);
CREATE INDEX idx_grp_extra_desc    ON grp (extra_bytes DESC, name_lower, id);
CREATE INDEX idx_grp_modified_desc ON grp (newest_modified DESC, name_lower, id);
";

/// Version 5 (delete): the content hash of each group (old rows keep `''`) and the record of
/// files deleted after the scan. Only files that really left their location are stored here;
/// skips go to the per-run CSV only.
const V5: &str = "
ALTER TABLE grp ADD COLUMN hash TEXT NOT NULL DEFAULT '';
CREATE TABLE deletion (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    at_utc TEXT NOT NULL,
    path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    hash TEXT NOT NULL,
    group_name TEXT NOT NULL,
    kept_path TEXT NOT NULL,
    method TEXT NOT NULL,
    result TEXT NOT NULL
);
";

pub(crate) const MIGRATIONS: &[&str] = &[V1, V2, V3, V4, V5];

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
