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
/// V6 later also stores skips.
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

/// Version 6 (reports): the scan keeps its original totals (`found_*`), its report folder and
/// how far the deletion log has been written; `deletion` holds every log row (skips too);
/// scan-time rows taken out of the live results move to `file_removed` / `grp_removed`.
const V6: &str = "
ALTER TABLE scan ADD COLUMN found_groups INTEGER NOT NULL DEFAULT 0;
ALTER TABLE scan ADD COLUMN found_extra_copies INTEGER NOT NULL DEFAULT 0;
ALTER TABLE scan ADD COLUMN found_extra_bytes INTEGER NOT NULL DEFAULT 0;
ALTER TABLE scan ADD COLUMN found_estimated INTEGER NOT NULL DEFAULT 0;
ALTER TABLE scan ADD COLUMN report_dir TEXT NOT NULL DEFAULT '';
ALTER TABLE scan ADD COLUMN xlsx_sha256 TEXT NOT NULL DEFAULT '';
ALTER TABLE scan ADD COLUMN xlsx_recreated_at TEXT NOT NULL DEFAULT '';
ALTER TABLE scan ADD COLUMN log_path TEXT NOT NULL DEFAULT '';
ALTER TABLE scan ADD COLUMN log_last_id INTEGER NOT NULL DEFAULT 0;
ALTER TABLE scan ADD COLUMN log_bytes INTEGER NOT NULL DEFAULT 0;
-- V5 rows are all files that left; each one lowered extra copies by 1 and bytes by its size.
UPDATE scan SET
  found_groups = total_groups,
  found_extra_copies = extra_copies + (SELECT COUNT(*) FROM deletion),
  found_extra_bytes = extra_bytes + (SELECT COALESCE(SUM(size_bytes), 0) FROM deletion),
  found_estimated = (SELECT COUNT(*) > 0 FROM deletion);
ALTER TABLE deletion ADD COLUMN at_local TEXT NOT NULL DEFAULT '';
ALTER TABLE deletion ADD COLUMN reason TEXT NOT NULL DEFAULT '';
ALTER TABLE deletion ADD COLUMN os_code TEXT NOT NULL DEFAULT '';
ALTER TABLE deletion ADD COLUMN windows_user TEXT NOT NULL DEFAULT '';
ALTER TABLE deletion ADD COLUMN pc_name TEXT NOT NULL DEFAULT '';
-- Scan-time rows taken out of the live results. Same columns as file / grp, ids kept.
CREATE TABLE file_removed (id INTEGER PRIMARY KEY, group_id INTEGER NOT NULL,
  file_name TEXT NOT NULL, path TEXT NOT NULL, modified INTEGER);
CREATE TABLE grp_removed (id INTEGER PRIMARY KEY, group_id TEXT NOT NULL,
  size_bytes INTEGER NOT NULL, hash TEXT NOT NULL);
";

/// Version 7 (search): the folded file name and folded folder part of every copy, so the
/// search rule is a plain column compare, plus an index on `path_lower` for pasted paths.
/// Existing rows keep `''` here; `Store` fills them in Rust on open (the fold is not ASCII-only).
/// Frozen once shipped: any later change is a V8.
const V7: &str = "
ALTER TABLE file ADD COLUMN name_lower TEXT NOT NULL DEFAULT '';
ALTER TABLE file ADD COLUMN folder_lower TEXT NOT NULL DEFAULT '';
CREATE INDEX idx_file_path_lower ON file (path_lower);
";

pub(crate) const MIGRATIONS: &[&str] = &[V1, V2, V3, V4, V5, V6, V7];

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
