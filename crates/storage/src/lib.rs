//! SQLite snapshot store for the last completed scan (production plan WP1.A).
//!
//! One snapshot at a time: `scan` (one row), `grp` (duplicate groups) and `file` (copies).
//! [`Store::replace_snapshot`] swaps the whole snapshot in a single transaction, so a failed
//! or interrupted write leaves the previous snapshot intact. Queries are paged and sorted in
//! SQL (indexes on every sort key), so the UI never holds the full result set.
//!
//! Durability: `journal_mode = DELETE` with `synchronous = FULL`. The snapshot is written
//! once per scan, so WAL's write speed is not needed, while the rollback journal keeps the
//! store a single file (nothing to copy or quarantine alongside it), works on any local
//! volume and restores the old snapshot on the next open if power fails mid-write.

mod error;
mod paths;
mod query;
mod schema;
#[cfg(test)]
mod tests;

pub use error::StorageError;
pub use query::MAX_PAGE;

use domain::{
    category_of_ext, group_totals, Category, CategoryCount, DeletionRecord, DuplicateFile,
    DuplicateGroup, FilterOptions, GroupPage, GroupQuery, ResultSummary, ScanResult,
    SkippedLocation, SkippedSummary, ALL_CATEGORIES,
};
use paths::{clamp_i64, drive_of, fold, path_string};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// What `load_report_source` returns: the scan, the unreadable-file count, the locations left
/// out and the deletion record.
pub type ReportSource = (ScanResult, u64, Vec<SkippedLocation>, Vec<DeletionRecord>);

/// How [`Store::open`] found the database file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenOutcome {
    /// No file (or an empty one): a new database was created.
    Fresh,
    /// An existing, healthy database was opened (and migrated if it was older).
    Existing,
    /// The file was corrupt: it was renamed to `<name>.corrupt-<unix ts>` and a new empty
    /// database created. The app should tell the user once that the previous scan is gone.
    RecoveredFromCorruption,
}

/// Facts about a scan that are not part of `domain::ScanResult`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnapshotMeta {
    pub skipped: SkippedSummary,
    pub changed_during_scan: u64,
    /// Selected locations left out before the scan (protected, cloud, unavailable, ...).
    pub skipped_locations: Vec<SkippedLocation>,
}

/// What the `skipped_json` column holds: the engine's skipped files plus the skipped
/// locations. `locations` has a default so snapshots written before Phase 2 still load.
#[derive(Serialize, Deserialize)]
struct StoredSkipped {
    count: u64,
    examples: Vec<String>,
    #[serde(default)]
    locations: Vec<SkippedLocation>,
}

/// What the delete planner needs to know about one stored file (all from the snapshot).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDetail {
    pub id: u64,
    /// The group's row id (the id the UI shows for the group).
    pub group_id: u64,
    pub path: PathBuf,
    pub size_bytes: u64,
    /// `None` for legacy imports and rows from before schema V2.
    pub modified: Option<i64>,
    /// Group content hash; empty for snapshots written before V5.
    pub hash: String,
}

/// Result of [`Store::import_legacy_json`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyImport {
    /// The prototype file was imported and renamed to `last_scan.json.imported`.
    Imported,
    /// There is no legacy file.
    NotPresent,
    /// The store already has a snapshot; the legacy file was left alone.
    SnapshotExists,
    /// The legacy file could not be parsed; it was renamed to `last_scan.json.unreadable`.
    Unreadable,
}

pub struct Store {
    conn: Connection,
    outcome: OpenOutcome,
}

impl Store {
    /// Opens (creating and migrating as needed) the database at `path`. A corrupt file is
    /// quarantined and replaced by an empty database; see [`Store::open_outcome`].
    pub fn open(path: &Path) -> Result<Store, StorageError> {
        let existed = std::fs::metadata(path)
            .map(|m| m.len() > 0)
            .unwrap_or(false);
        match Self::open_connection(path) {
            Ok(conn) => Ok(Store {
                conn,
                outcome: if existed {
                    OpenOutcome::Existing
                } else {
                    OpenOutcome::Fresh
                },
            }),
            Err(e) if e.is_corruption() => {
                quarantine(path)?;
                Ok(Store {
                    conn: Self::open_connection(path)?,
                    outcome: OpenOutcome::RecoveredFromCorruption,
                })
            }
            Err(e) => Err(e),
        }
    }

    /// A throw-away in-memory store (tests, or a degraded start when the file cannot be used).
    pub fn open_in_memory() -> Result<Store, StorageError> {
        let mut conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        schema::migrate(&mut conn, schema::MIGRATIONS)?;
        Ok(Store {
            conn,
            outcome: OpenOutcome::Fresh,
        })
    }

    pub fn open_outcome(&self) -> OpenOutcome {
        self.outcome
    }

    fn open_connection(path: &Path) -> Result<Connection, StorageError> {
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA journal_mode = DELETE; PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON;",
        )?;
        let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(StorageError::Corrupt(check));
        }
        schema::migrate(&mut conn, schema::MIGRATIONS)?;
        Ok(conn)
    }

    pub fn has_snapshot(&self) -> Result<bool, StorageError> {
        Ok(self
            .conn
            .query_row("SELECT EXISTS (SELECT 1 FROM scan)", [], |r| r.get(0))?)
    }

    pub fn summary(&self) -> Result<Option<ResultSummary>, StorageError> {
        let row = self
            .conn
            .query_row(
                "SELECT completed_at_utc, roots_json, total_groups, extra_copies, extra_bytes, \
                 trial_limited, skipped_json, changed_during_scan FROM scan WHERE id = 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, bool>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, i64>(7)?,
                    ))
                },
            )
            .optional()?;
        let Some((at, roots, groups, extra, bytes, trial, skipped, changed)) = row else {
            return Ok(None);
        };
        let roots: Vec<String> = serde_json::from_str(&roots)?;
        let skipped: StoredSkipped = serde_json::from_str(&skipped)?;
        let (deleted, last_deleted): (i64, Option<String>) =
            self.conn
                .query_row("SELECT COUNT(*), MAX(at_utc) FROM deletion", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
        Ok(Some(ResultSummary {
            scanned_at_utc: at,
            roots: roots.into_iter().map(PathBuf::from).collect(),
            groups: groups as u64,
            extra_copies: extra as u64,
            extra_bytes: bytes as u64,
            trial_limited: trial,
            skipped: SkippedSummary {
                count: skipped.count,
                examples: skipped.examples,
            },
            changed_during_scan: changed as u64,
            skipped_locations: skipped.locations,
            deleted_files: deleted.max(0) as u64,
            last_deleted_at_utc: last_deleted,
        }))
    }

    /// File types (lower case, no dot) and drives (`C:`, `\\server\share`) present in the
    /// snapshot, sorted. Values are accepted back unchanged by `query_groups`.
    pub fn filter_options(&self) -> Result<FilterOptions, StorageError> {
        let column = |sql: &str| -> Result<Vec<String>, StorageError> {
            let mut stmt = self.conn.prepare(sql)?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            Ok(rows.collect::<Result<_, _>>()?)
        };
        Ok(FilterOptions {
            extensions: column(
                "SELECT DISTINCT ext_lower FROM file WHERE ext_lower <> '' ORDER BY ext_lower",
            )?,
            drives: column("SELECT DISTINCT drive FROM file WHERE drive <> '' ORDER BY drive")?,
            categories: self.category_counts()?,
        })
    }

    /// Categories present, with the number of groups that have at least one copy in each (the
    /// same "any copy" rule as the File Type filter, so a count equals the list it opens).
    fn category_counts(&self) -> Result<Vec<CategoryCount>, StorageError> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT group_id, ext_lower FROM file ORDER BY group_id")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        let mut counts = [0u64; ALL_CATEGORIES.len()];
        let mut current: Option<i64> = None;
        let mut seen = [false; ALL_CATEGORIES.len()];
        let slot = |c: Category| ALL_CATEGORIES.iter().position(|x| *x == c).unwrap_or(0);
        for row in rows {
            let (gid, ext) = row?;
            if current != Some(gid) {
                for (i, s) in seen.iter_mut().enumerate() {
                    if *s {
                        counts[i] += 1;
                        *s = false;
                    }
                }
                current = Some(gid);
            }
            seen[slot(category_of_ext(&ext))] = true;
        }
        for (i, s) in seen.iter().enumerate() {
            if *s {
                counts[i] += 1;
            }
        }
        Ok(ALL_CATEGORIES
            .iter()
            .zip(counts)
            .filter(|(_, n)| *n > 0)
            .map(|(c, n)| CategoryCount {
                key: c.key().into(),
                label: c.label().into(),
                count: n,
            })
            .collect())
    }

    /// True when `path_lower` (case-folded full path) is one of the files in the snapshot.
    /// Used to refuse overwriting a file that is in the results.
    pub fn contains_path(&self, path: &Path) -> Result<bool, StorageError> {
        let wanted = fold(&path_string(path));
        let wanted = wanted.strip_prefix(r"\\?\").unwrap_or(&wanted).to_string();
        let mut stmt = self.conn.prepare(
            "SELECT path_lower FROM file WHERE path_lower = ?1 OR path_lower = ?2 LIMIT 1",
        )?;
        let long = format!(r"\\?\{wanted}");
        Ok(stmt.exists(params![wanted, long])?)
    }

    /// Cheap sizing for the PDF page estimate: groups, files and total characters in paths.
    pub fn report_counts(&self) -> Result<(u64, u64, u64), StorageError> {
        let (g,): (i64,) = self
            .conn
            .query_row("SELECT COUNT(*) FROM grp", [], |r| Ok((r.get(0)?,)))?;
        let (f, chars): (i64, i64) = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(length(path)), 0) FROM file",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((g.max(0) as u64, f.max(0) as u64, chars.max(0) as u64))
    }

    /// One page of groups. `limit` is capped at [`MAX_PAGE`]; `source` is ignored (current and
    /// previous results read the same snapshot).
    pub fn query_groups(&self, query: &GroupQuery) -> Result<GroupPage, StorageError> {
        query::query_groups(&self.conn, query)
    }

    /// Everything a report needs from the snapshot, in one call: the scan, the number of files
    /// that could not be read, the locations left out and the files deleted since the scan.
    /// `None` when there is no snapshot.
    pub fn load_report_source(&self) -> Result<Option<ReportSource>, StorageError> {
        let Some(result) = self.load_scan_result()? else {
            return Ok(None);
        };
        let (count, locations): (u64, Vec<SkippedLocation>) = match self.summary()? {
            Some(s) => (s.skipped.count, s.skipped_locations),
            None => (0, Vec::new()),
        };
        Ok(Some((result, count, locations, self.deletions()?)))
    }

    /// Rebuilds the stored scan as a `ScanResult` (for reports): groups in stored order with
    /// their files, totals recomputed from the groups exactly as when the snapshot was
    /// written. `None` when there is no snapshot.
    pub fn load_scan_result(&self) -> Result<Option<ScanResult>, StorageError> {
        let head = self
            .conn
            .query_row(
                "SELECT scan_id, completed_at_utc, roots_json, total_files_scanned, \
                 trial_limited FROM scan WHERE id = 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, bool>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((scan_id, completed_at_utc, roots, files_scanned, trial_limited)) = head else {
            return Ok(None);
        };
        let roots: Vec<String> = serde_json::from_str(&roots)?;

        let mut groups: Vec<DuplicateGroup> = Vec::new();
        let mut group_stmt = self
            .conn
            .prepare("SELECT id, group_id, size_bytes, hash FROM grp ORDER BY id")?;
        let mut file_stmt = self.conn.prepare(
            "SELECT group_id, file_name, path, modified FROM file ORDER BY group_id, id",
        )?;
        let mut index: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
        let rows = group_stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (row_id, id, size, hash) = row?;
            index.insert(row_id, groups.len());
            groups.push(DuplicateGroup {
                id,
                file_name: String::new(),
                file_size_bytes: size.max(0) as u64,
                extra_copies_bytes: 0,
                files: Vec::new(),
                hash,
            });
        }
        let rows = file_stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })?;
        for row in rows {
            let (gid, file_name, path, modified) = row?;
            let Some(&i) = index.get(&gid) else { continue };
            let size = groups[i].file_size_bytes;
            groups[i].files.push(DuplicateFile {
                extension: Path::new(&file_name)
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default(),
                path: PathBuf::from(path),
                file_name,
                size_bytes: size,
                modified_timestamp: modified,
                modified_nanos: None,
            });
        }
        // Same derivation as the engine (`DuplicateGroup::new`): the stored order is already
        // path A-Z, so the display name and extra bytes come out identical.
        let groups: Vec<DuplicateGroup> = groups
            .into_iter()
            .map(|g| DuplicateGroup::new(g.id, g.file_size_bytes, g.files).with_hash(g.hash))
            .collect();
        let totals = group_totals(&groups);
        Ok(Some(ScanResult {
            scan_id,
            completed_at_utc,
            scanned_roots: roots.into_iter().map(PathBuf::from).collect(),
            total_files_scanned: files_scanned.max(0) as u64,
            total_groups: totals.total_groups,
            extra_copies: totals.extra_copies,
            extra_copies_bytes: totals.extra_copies_bytes,
            trial_limited,
            groups,
        }))
    }

    /// The stored path of a file row, or `None` if the id is not in the current snapshot.
    pub fn file_path(&self, id: u64) -> Result<Option<PathBuf>, StorageError> {
        let Ok(id) = i64::try_from(id) else {
            return Ok(None);
        };
        Ok(self
            .conn
            .query_row("SELECT path FROM file WHERE id = ?1", [id], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
            .map(PathBuf::from))
    }

    /// Replaces the snapshot (no skipped files, nothing changed during the scan).
    pub fn replace_snapshot(&mut self, result: &ScanResult) -> Result<(), StorageError> {
        self.replace_snapshot_with_meta(result, &SnapshotMeta::default())
    }

    /// Replaces the snapshot in ONE transaction: on any error the old snapshot stays. Totals
    /// are recomputed from the groups so the summary cannot disagree with the rows.
    pub fn replace_snapshot_with_meta(
        &mut self,
        result: &ScanResult,
        meta: &SnapshotMeta,
    ) -> Result<(), StorageError> {
        self.write_snapshot(result, meta, &mut |_| Ok(()))
    }

    fn write_snapshot(
        &mut self,
        result: &ScanResult,
        meta: &SnapshotMeta,
        after_group: &mut dyn FnMut(usize) -> Result<(), StorageError>,
    ) -> Result<(), StorageError> {
        let totals = group_totals(&result.groups);
        let roots: Vec<String> = result
            .scanned_roots
            .iter()
            .map(|p| path_string(p))
            .collect();
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "DELETE FROM file; DELETE FROM grp; DELETE FROM scan; DELETE FROM deletion;",
        )?;
        tx.execute(
            "INSERT INTO scan (id, scan_id, completed_at_utc, roots_json, total_files_scanned, \
             skipped_json, changed_during_scan, trial_limited, total_groups, extra_copies, \
             extra_bytes) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                result.scan_id,
                result.completed_at_utc,
                serde_json::to_string(&roots)?,
                clamp_i64(result.total_files_scanned),
                serde_json::to_string(&StoredSkipped {
                    count: meta.skipped.count,
                    examples: meta.skipped.examples.clone(),
                    locations: meta.skipped_locations.clone(),
                })?,
                clamp_i64(meta.changed_during_scan),
                result.trial_limited,
                totals.total_groups as i64,
                clamp_i64(totals.extra_copies),
                clamp_i64(totals.extra_copies_bytes),
            ],
        )?;
        {
            let mut ins_group = tx.prepare(
                "INSERT INTO grp (file_name, name_lower, ext_lower, size_bytes, copies, \
                 extra_bytes, group_id, newest_modified, hash) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            let mut ins_file = tx.prepare(
                "INSERT INTO file (group_id, file_name, path, path_lower, drive, modified, ext_lower) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for (n, g) in result.groups.iter().enumerate() {
                let ext = ext_of(&g.file_name);
                ins_group.execute(params![
                    g.file_name,
                    fold(&g.file_name),
                    ext,
                    clamp_i64(g.file_size_bytes),
                    g.files.len() as i64,
                    clamp_i64(g.file_size_bytes.saturating_mul(g.extra_copies())),
                    g.id,
                    g.files.iter().filter_map(|f| f.modified_timestamp).max(),
                    g.hash,
                ])?;
                let gid = tx.last_insert_rowid();
                for f in &g.files {
                    let path = path_string(&f.path);
                    ins_file.execute(params![
                        gid,
                        f.file_name,
                        path,
                        fold(&path),
                        drive_of(&path),
                        f.modified_timestamp,
                        ext_of(&f.file_name),
                    ])?;
                }
                after_group(n)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Path, size, modified time, group and hash of the given file ids. Unknown ids are left
    /// out; the result is in file-id order.
    pub fn file_details(&self, ids: &[u64]) -> Result<Vec<FileDetail>, StorageError> {
        self.details_where("f.id", ids)
    }

    /// The same details for every file of the given groups (group row ids), in file-id order.
    pub fn group_files(&self, group_ids: &[u64]) -> Result<Vec<FileDetail>, StorageError> {
        self.details_where("f.group_id", group_ids)
    }

    fn details_where(&self, column: &str, ids: &[u64]) -> Result<Vec<FileDetail>, StorageError> {
        let mut out = Vec::new();
        // Chunked so the number of bound parameters stays below SQLite's limit.
        for chunk in ids.chunks(500) {
            let marks = vec!["?"; chunk.len()].join(",");
            let mut stmt = self.conn.prepare(&format!(
                "SELECT f.id, f.group_id, f.path, g.size_bytes, f.modified, g.hash \
                 FROM file f JOIN grp g ON g.id = f.group_id WHERE {column} IN ({marks}) \
                 ORDER BY f.id"
            ))?;
            let rows = stmt.query_map(
                rusqlite::params_from_iter(chunk.iter().map(|i| clamp_i64(*i))),
                |r| {
                    Ok(FileDetail {
                        id: r.get::<_, i64>(0)? as u64,
                        group_id: r.get::<_, i64>(1)? as u64,
                        path: PathBuf::from(r.get::<_, String>(2)?),
                        size_bytes: r.get::<_, i64>(3)?.max(0) as u64,
                        modified: r.get(4)?,
                        hash: r.get(5)?,
                    })
                },
            )?;
            for row in rows {
                out.push(row?);
            }
        }
        out.sort_by_key(|d| d.id);
        Ok(out)
    }

    /// Takes deleted files out of the snapshot and records them, in ONE transaction: the file
    /// rows go, the records are added, every touched group is recomputed (copies, extra bytes,
    /// newest modified, display name; a group left with fewer than 2 files is dropped) and
    /// the scan totals follow. Group and file ids stay as they were. Unknown ids are ignored.
    /// `run_id` ties the records to the delete run that produced them.
    pub fn remove_files(
        &mut self,
        run_id: &str,
        ids: &[u64],
        records: &[DeletionRecord],
    ) -> Result<(), StorageError> {
        let tx = self.conn.transaction()?;
        let mut touched: Vec<i64> = Vec::new();
        {
            let mut group_of = tx.prepare("SELECT group_id FROM file WHERE id = ?1")?;
            let mut del = tx.prepare("DELETE FROM file WHERE id = ?1")?;
            let mut name_of = tx.prepare(
                "SELECT g.file_name FROM file f JOIN grp g ON g.id = f.group_id \
                 WHERE f.path_lower = ?1 LIMIT 1",
            )?;
            let mut ins = tx.prepare(
                "INSERT INTO deletion (run_id, at_utc, path, size_bytes, hash, group_name, \
                 kept_path, method, result) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            // Group names are read first: the rows they come from are about to go.
            for rec in records {
                let name: String = name_of
                    .query_row([fold(&rec.path)], |r| r.get(0))
                    .optional()?
                    .unwrap_or_default();
                ins.execute(params![
                    run_id,
                    rec.at_utc,
                    rec.path,
                    clamp_i64(rec.size_bytes),
                    rec.hash,
                    name,
                    rec.kept_path,
                    rec.method,
                    rec.result,
                ])?;
            }
            for id in ids {
                let id = clamp_i64(*id);
                if let Some(g) = group_of
                    .query_row([id], |r| r.get::<_, i64>(0))
                    .optional()?
                {
                    del.execute([id])?;
                    if !touched.contains(&g) {
                        touched.push(g);
                    }
                }
            }
        }
        for gid in touched {
            Self::refresh_group(&tx, gid)?;
        }
        tx.execute_batch(
            "UPDATE scan SET \
               total_groups = (SELECT COUNT(*) FROM grp), \
               extra_copies = (SELECT COALESCE(SUM(copies - 1), 0) FROM grp), \
               extra_bytes = (SELECT COALESCE(SUM(extra_bytes), 0) FROM grp) \
             WHERE id = 1",
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Recomputes one group from its remaining files with the engine's own rule
    /// (`DuplicateGroup::new`), or drops it when fewer than 2 files are left.
    fn refresh_group(tx: &rusqlite::Transaction<'_>, gid: i64) -> Result<(), StorageError> {
        let size: i64 = tx.query_row("SELECT size_bytes FROM grp WHERE id = ?1", [gid], |r| {
            r.get(0)
        })?;
        let mut stmt =
            tx.prepare("SELECT file_name, path, modified FROM file WHERE group_id = ?1")?;
        let files: Vec<DuplicateFile> = stmt
            .query_map([gid], |r| {
                let file_name: String = r.get(0)?;
                Ok(DuplicateFile {
                    extension: String::new(),
                    path: PathBuf::from(r.get::<_, String>(1)?),
                    size_bytes: size.max(0) as u64,
                    modified_timestamp: r.get(2)?,
                    modified_nanos: None,
                    file_name,
                })
            })?
            .collect::<Result<_, _>>()?;
        drop(stmt);
        if files.len() < 2 {
            tx.execute("DELETE FROM file WHERE group_id = ?1", [gid])?;
            tx.execute("DELETE FROM grp WHERE id = ?1", [gid])?;
            return Ok(());
        }
        let newest = files.iter().filter_map(|f| f.modified_timestamp).max();
        let g = DuplicateGroup::new(String::new(), size.max(0) as u64, files);
        tx.execute(
            "UPDATE grp SET file_name = ?1, name_lower = ?2, ext_lower = ?3, copies = ?4, \
             extra_bytes = ?5, newest_modified = ?6 WHERE id = ?7",
            params![
                g.file_name,
                fold(&g.file_name),
                ext_of(&g.file_name),
                g.files.len() as i64,
                clamp_i64(g.extra_copies_bytes),
                newest,
                gid,
            ],
        )?;
        Ok(())
    }

    /// Every file deleted since the scan, oldest first (for the reports).
    pub fn deletions(&self) -> Result<Vec<DeletionRecord>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT at_utc, path, size_bytes, hash, kept_path, method, result \
             FROM deletion ORDER BY id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(DeletionRecord {
                at_utc: r.get(0)?,
                path: r.get(1)?,
                size_bytes: r.get::<_, i64>(2)?.max(0) as u64,
                hash: r.get(3)?,
                kept_path: r.get(4)?,
                method: r.get(5)?,
                result: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// One-time import of the prototype's `last_scan.json` into an empty store. See
    /// [`LegacyImport`] for the outcomes; the file is renamed so it is never imported twice.
    pub fn import_legacy_json(&mut self, path: &Path) -> Result<LegacyImport, StorageError> {
        if !path.is_file() {
            return Ok(LegacyImport::NotPresent);
        }
        if self.has_snapshot()? {
            return Ok(LegacyImport::SnapshotExists);
        }
        let parsed = std::fs::read_to_string(path)
            .map_err(StorageError::from)
            .and_then(|t| serde_json::from_str::<ScanResult>(&t).map_err(StorageError::from));
        match parsed {
            Ok(result) => {
                self.replace_snapshot(&result)?;
                // The data is safe in the database; a failed rename only means the (now
                // skipped) file stays where it is.
                let _ = std::fs::rename(path, with_suffix(path, ".imported"));
                Ok(LegacyImport::Imported)
            }
            Err(_) => {
                let _ = std::fs::rename(path, with_suffix(path, ".unreadable"));
                Ok(LegacyImport::Unreadable)
            }
        }
    }
}

/// Lower-cased extension of a file name, without the dot; empty when there is none.
fn ext_of(file_name: &str) -> String {
    Path::new(file_name)
        .extension()
        .map(|e| fold(&e.to_string_lossy()))
        .unwrap_or_default()
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Moves a corrupt database (and any journal beside it) out of the way. A leftover
/// `-journal` must never meet the replacement database, so sidecars always go too.
fn quarantine(path: &Path) -> Result<(), StorageError> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut target = with_suffix(path, &format!(".corrupt-{ts}"));
    let mut n = 1;
    while target.exists() {
        target = with_suffix(path, &format!(".corrupt-{ts}-{n}"));
        n += 1;
    }
    if std::fs::rename(path, &target).is_err() {
        // Could not keep a copy; the app must still start, so drop the damaged file.
        std::fs::remove_file(path)?;
    }
    for sidecar in ["-journal", "-wal", "-shm"] {
        let side = with_suffix(path, sidecar);
        if side.exists() {
            let dest = with_suffix(&target, sidecar);
            if std::fs::rename(&side, dest).is_err() {
                let _ = std::fs::remove_file(&side);
            }
        }
    }
    Ok(())
}
