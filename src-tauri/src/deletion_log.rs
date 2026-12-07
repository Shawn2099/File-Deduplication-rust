//! `Deletion log.csv` (reports plan chunk 4): one Excel-friendly CSV per scan, in the scan
//! folder, with one row per file a delete run handled (skips and failures included).
//!
//! The database is the master (the `deletion` table); the CSV follows it and can always be
//! rebuilt from it. `row_cells` is the only formatter, for the per-row appends and for a
//! rebuild alike, so a rebuilt file is byte-identical to one that was appended to. The CSV is
//! not under `logs\`, so the diagnostic ZIP never contains it. Paths are written here and never
//! to the diagnostic log.
//!
//! A problem with the CSV or its folder never stops a delete: the rows stay in the database
//! and the file is brought up to date later (`sync_deletion_log`).

use crate::reports::{self, Ctx, ReportGuard, ReportLock, ReportProblem};
use crate::store::StoreHandle;
use core_engine::delete::Reason;
use domain::DeletionRecord;
use reporting::folder;
use std::borrow::Cow;
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

/// The file's name in the scan folder.
pub const FILE_NAME: &str = "Deletion log.csv";

pub const HEADER: [&str; 12] = [
    "Date and time (local)",
    "File path",
    "Size (bytes)",
    "Hash (BLAKE3)",
    "Method",
    "Result",
    "Reason",
    "Windows code",
    "Kept copy",
    "Windows user",
    "PC name",
    "Run ID",
];

/// Rows are read from the database in pages of this many when a file is rebuilt.
const PAGE: usize = 5_000;
const BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

const ALL_REASONS: [Reason; 18] = [
    Reason::ProtectedLocation,
    Reason::CloudFolder,
    Reason::KeepOneCopy,
    Reason::PathTooLong,
    Reason::CannotVerify,
    Reason::Missing,
    Reason::ChangedSinceScan,
    Reason::NoVerifiedCopyLeft,
    Reason::SameFileAsOtherCopy,
    Reason::RecycleBinNotAvailable,
    Reason::RecycleBinRefused,
    Reason::InUse,
    Reason::AccessDenied,
    Reason::DriveUnavailable,
    Reason::ReadOnly,
    Reason::NotAttempted,
    Reason::NotConfirmed,
    Reason::Failed,
];

/// The text for a stored `Reason::code()`; empty for none or an unknown code.
fn reason_text(code: &str) -> &'static str {
    ALL_REASONS
        .iter()
        .find(|r| r.code() == code)
        .map_or("", |r| r.text())
}

/// The columns Method, Result and Reason for a stored row. A skipped row shows the method that
/// was attempted; a deleted one shows what was actually done to the file.
fn texts(rec: &DeletionRecord) -> (&'static str, &'static str, &'static str) {
    const BIN: &str = "Recycle Bin";
    const PERM: &str = "Permanent";
    let attempted = if rec.method == "recycle" { BIN } else { PERM };
    match rec.result.as_str() {
        "recycled" => (BIN, "Moved to Recycle Bin", ""),
        "deleted" => (PERM, "Deleted permanently", ""),
        "deleted_permanently_by_windows" => (
            BIN,
            "Deleted permanently by Windows (Recycle Bin did not keep it)",
            "",
        ),
        "deleted_unconfirmed" => (BIN, "Gone, not confirmed in the Recycle Bin", ""),
        // The run ended (stopped, or halted after an unexpected permanent delete) before it
        // reached this file.
        "not_attempted" => (
            attempted,
            "Stopped before this file",
            "The run was stopped before this file was reached",
        ),
        _ => (attempted, "Skipped", reason_text(&rec.reason)),
    }
}

/// A cell that Excel could run as a formula gets a leading apostrophe.
fn safe(cell: &str) -> Cow<'_, str> {
    if cell.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        Cow::Owned(format!("'{cell}"))
    } else {
        Cow::Borrowed(cell)
    }
}

/// The twelve cells of a log row. Pure: the same row always gives the same cells.
pub fn row_cells(rec: &DeletionRecord) -> [String; 12] {
    let (method, result, reason) = texts(rec);
    [
        rec.at_local.clone(),
        safe(&rec.path).into_owned(),
        rec.size_bytes.to_string(),
        safe(&rec.hash).into_owned(),
        method.to_owned(),
        result.to_owned(),
        reason.to_owned(),
        rec.os_code.clone(),
        safe(&rec.kept_path).into_owned(),
        safe(&rec.windows_user).into_owned(),
        safe(&rec.pc_name).into_owned(),
        safe(&rec.run_id).into_owned(),
    ]
}

fn csv_writer<W: Write>(w: W) -> csv::Writer<W> {
    csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(w)
}

fn is_sharing_violation(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(32) | Some(33))
}

// ---------------------------------------------------------------------------
// The open file
// ---------------------------------------------------------------------------

/// Why the CSV could not be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// Another program (Excel) has it open.
    Locked,
    Failed(String),
}

/// `Deletion log.csv` open for appending. Each row is flushed as it is written.
pub struct LogFile {
    out: csv::Writer<File>,
}

impl LogFile {
    /// Opens the file for appending, or creates it with the BOM, the header and CRLF line ends.
    pub fn open_append(path: &Path) -> Result<Self, OpenError> {
        let existed = path.exists();
        let mut options = OpenOptions::new();
        options.append(true);
        if !existed {
            options.create_new(true);
        }
        let mut file = options.open(path).map_err(|e| {
            if is_sharing_violation(&e) || (existed && e.kind() == io::ErrorKind::PermissionDenied)
            {
                OpenError::Locked
            } else {
                OpenError::Failed(e.to_string())
            }
        })?;
        if existed {
            return Ok(Self {
                out: csv_writer(file),
            });
        }
        let started = file
            .write_all(&BOM)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                let mut out = csv_writer(file);
                out.write_record(HEADER)
                    .and_then(|()| out.flush().map_err(Into::into))
                    .map_err(|e| e.to_string())?;
                Ok(out)
            });
        match started {
            Ok(out) => Ok(Self { out }),
            Err(e) => {
                // A file without its full header must not be left for later appends.
                let _ = std::fs::remove_file(path);
                Err(OpenError::Failed(e))
            }
        }
    }

    /// Writes one row and flushes it.
    pub fn write_row(&mut self, rec: &DeletionRecord) -> io::Result<()> {
        self.out.write_record(row_cells(rec))?;
        self.out.flush()
    }

    /// Forces the rows written so far onto the disk.
    pub fn sync(&mut self) -> io::Result<()> {
        self.out.flush()?;
        self.out.get_ref().sync_data()
    }

    /// The file's length now.
    pub fn len(&self) -> io::Result<u64> {
        self.out.get_ref().metadata().map(|m| m.len())
    }

    /// True when the file is empty (never the case once it has its header).
    pub fn is_empty(&self) -> bool {
        self.len().map(|n| n == 0).unwrap_or(true)
    }
}

// ---------------------------------------------------------------------------
// Rebuild
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RebuildError {
    /// The target is open in another program; nothing was changed.
    Locked,
    Failed(String),
}

/// Rewrites the whole CSV from the database: a temporary file next to the target, synced, then
/// renamed over it. Returns the id of the last row written and the file's length. The store
/// lock is held only while a page of rows is read, never while the file is written.
pub fn rebuild(path: &Path, store: &StoreHandle) -> Result<(i64, u64), RebuildError> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| FILE_NAME.into());
    let tmp = path.with_file_name(format!(".{name}.clearvault-tmp"));
    let failed = |e: &dyn std::fmt::Display| RebuildError::Failed(e.to_string());
    let _ = std::fs::remove_file(&tmp);
    let written = (|| -> Result<i64, RebuildError> {
        let file = File::create(&tmp).map_err(|e| failed(&e))?;
        let mut buffered = BufWriter::with_capacity(256 * 1024, file);
        buffered.write_all(&BOM).map_err(|e| failed(&e))?;
        let mut out = csv_writer(buffered);
        out.write_record(HEADER).map_err(|e| failed(&e))?;
        let mut last = 0i64;
        loop {
            let page = store
                .lock()
                .deletion_rows_after(last, PAGE)
                .map_err(|e| failed(&e))?;
            let Some((last_id, _)) = page.last() else {
                break;
            };
            let last_id = *last_id;
            for (_, rec) in &page {
                out.write_record(row_cells(rec)).map_err(|e| failed(&e))?;
            }
            last = last_id;
        }
        let buffered = out.into_inner().map_err(|e| failed(&e.error()))?;
        let file = buffered.into_inner().map_err(|e| failed(&e.error()))?;
        file.sync_data().map_err(|e| failed(&e))?;
        Ok(last)
    })();
    let last = match written {
        Ok(l) => l,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    };
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(
            if is_sharing_violation(&e) || e.kind() == io::ErrorKind::PermissionDenied {
                RebuildError::Locked
            } else {
                failed(&e)
            },
        );
    }
    let len = std::fs::metadata(path).map_err(|e| failed(&e))?.len();
    Ok((last, len))
}

// ---------------------------------------------------------------------------
// Keeping the file in step with the database
// ---------------------------------------------------------------------------

/// How a sync ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogStatus {
    /// There are no log rows, so there is no file to keep.
    NothingToDo,
    /// The file is complete. `recreated`: its folder was missing and was created again (B2).
    Synced { recreated: bool },
    /// The file is open in another program; it will be updated afterwards.
    Locked(PathBuf),
    /// The folder or the file cannot be reached or written (B3).
    Unavailable(PathBuf, String),
}

/// Where the CSV is: the stored path, or a free `Deletion log.csv` name in the scan folder.
fn log_path_for(ctx: &Ctx, dir: &Path) -> PathBuf {
    let stored = ctx
        .store
        .lock()
        .scan_facts()
        .ok()
        .flatten()
        .and_then(|f| f.log_path);
    stored.unwrap_or_else(|| folder::unique_file(dir, "Deletion log", "csv"))
}

fn rows_in_log(ctx: &Ctx) -> u64 {
    ctx.store
        .lock()
        .deletion_counts()
        .map(|c| c.rows)
        .unwrap_or(0)
}

/// Brings the file in `dir` up to date with the database, the cheapest way that works:
/// nothing when it already matches, an append when only newer rows are missing, a full
/// rebuild otherwise (missing, shorter, longer, never written).
fn sync_in(ctx: &Ctx, dir: &Path, recreated: bool) -> LogStatus {
    if rows_in_log(ctx) == 0 {
        return LogStatus::NothingToDo;
    }
    let facts = match ctx.store.lock().scan_facts() {
        Ok(Some(f)) => f,
        Ok(None) => return LogStatus::NothingToDo,
        Err(e) => return LogStatus::Unavailable(dir.to_path_buf(), e.to_string()),
    };
    let path = facts
        .log_path
        .clone()
        .unwrap_or_else(|| folder::unique_file(dir, "Deletion log", "csv"));
    let len = std::fs::metadata(&path).ok().map(|m| m.len());
    let newer = ctx
        .store
        .lock()
        .deletion_rows_after(facts.log_last_id, 1)
        .map(|r| !r.is_empty());
    let newer = match newer {
        Ok(n) => n,
        Err(e) => return LogStatus::Unavailable(path, e.to_string()),
    };
    let matches_file = len == Some(facts.log_bytes) && facts.log_bytes > 0;
    let result = if matches_file && !newer {
        return LogStatus::Synced { recreated };
    } else if matches_file {
        append_newer(ctx, &path, facts.log_last_id)
    } else {
        rebuild(&path, ctx.store).map_err(|e| match e {
            RebuildError::Locked => OpenError::Locked,
            RebuildError::Failed(t) => OpenError::Failed(t),
        })
    };
    match result {
        Ok((last, len)) => match ctx.store.lock().set_log_sync(&path, last, len) {
            Ok(()) => LogStatus::Synced { recreated },
            Err(e) => LogStatus::Unavailable(path, e.to_string()),
        },
        Err(OpenError::Locked) => LogStatus::Locked(path),
        Err(OpenError::Failed(t)) => LogStatus::Unavailable(path, t),
    }
}

/// Appends the rows after `after` to the existing file. Returns the last id and the length.
fn append_newer(ctx: &Ctx, path: &Path, after: i64) -> Result<(i64, u64), OpenError> {
    let mut file = LogFile::open_append(path)?;
    let failed = |e: &dyn std::fmt::Display| OpenError::Failed(e.to_string());
    let mut last = after;
    loop {
        let page = ctx
            .store
            .lock()
            .deletion_rows_after(last, PAGE)
            .map_err(|e| failed(&e))?;
        let Some((last_id, _)) = page.last() else {
            break;
        };
        let last_id = *last_id;
        for (_, rec) in &page {
            file.write_row(rec).map_err(|e| failed(&e))?;
        }
        last = last_id;
    }
    file.sync().map_err(|e| failed(&e))?;
    let len = file.len().map_err(|e| failed(&e))?;
    Ok((last, len))
}

/// Makes sure the CSV is complete (the caller holds the `ReportLock`). Used by the check before
/// a new scan, Create Report, the Results page and app exit. A scan folder that was deleted is
/// created again and the whole CSV is rewritten (B2); one that cannot be reached is
/// `Unavailable` (B3). With no log rows it touches nothing.
pub fn sync_deletion_log(ctx: &Ctx, g: &ReportGuard) -> LogStatus {
    if rows_in_log(ctx) == 0 {
        return LogStatus::NothingToDo;
    }
    match reports::ensure_scan_folder_for_log(ctx, g) {
        Ok(ok) => sync_in(ctx, &ok.dir, ok.recreated),
        Err(ReportProblem::NoScan) => LogStatus::NothingToDo,
        Err(ReportProblem::Unavailable { path, reason }) => LogStatus::Unavailable(path, reason),
        Err(ReportProblem::Failed(text)) => LogStatus::Unavailable(ctx.parent.to_path_buf(), text),
    }
}

/// Rewrites the CSV into `folder` (a folder the user chose) from the database and makes it
/// this scan's log. With no log rows only the stored path is forgotten, so the next delete
/// creates the file there.
pub fn save_log_to(ctx: &Ctx, _g: &ReportGuard, folder: &Path) -> LogStatus {
    if rows_in_log(ctx) == 0 {
        let _ = ctx.store.lock().set_log_sync(Path::new(""), 0, 0);
        return LogStatus::NothingToDo;
    }
    let path = folder::unique_file(folder, "Deletion log", "csv");
    match rebuild(&path, ctx.store) {
        Ok((last, len)) => match ctx.store.lock().set_log_sync(&path, last, len) {
            Ok(()) => LogStatus::Synced { recreated: false },
            Err(e) => LogStatus::Unavailable(path, e.to_string()),
        },
        Err(RebuildError::Locked) => LogStatus::Locked(path),
        Err(RebuildError::Failed(t)) => LogStatus::Unavailable(path, t),
    }
}

// ---------------------------------------------------------------------------
// One delete run
// ---------------------------------------------------------------------------

pub const MSG_LOCKED: &str = "Close Deletion log.csv; it will be updated afterwards.";
pub const MSG_LATER: &str = "Deletion log.csv couldn't be updated; it will be saved later.";

/// Why the CSV is not being written during a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    /// Open in another program.
    Locked,
    /// Folder unreachable, a write failed, or the report lock was busy.
    Later,
}

/// The CSV side of one delete run. The database always has every row; the CSV is written as
/// long as it can be, and `pending` says why not.
pub struct RunLog {
    file: Option<LogFile>,
    path: Option<PathBuf>,
    pending: Option<Pending>,
    /// The scan folder was missing and was created again (B2).
    recreated: Option<PathBuf>,
    /// Id of the last database row that is also in the CSV.
    last_id: i64,
}

impl RunLog {
    fn pending(why: Pending) -> Self {
        Self {
            file: None,
            path: None,
            pending: Some(why),
            recreated: None,
            last_id: 0,
        }
    }

    /// A run log that writes no CSV (for tests of the database side).
    #[cfg(test)]
    pub fn none() -> Self {
        Self::pending(Pending::Later)
    }

    /// Prepares the CSV before the first file is touched: the scan folder (B1/B2/B3), an
    /// existing CSV brought up to date, then opened for appending. Never fails: any problem
    /// leaves the CSV pending. If the report lock is busy (the scan-end workbook is still
    /// being written) the CSV is pending too: a delete is never made to wait.
    pub fn start(ctx: &Ctx, lock: &ReportLock) -> Self {
        let Some(g) = lock.try_lock() else {
            return Self::pending(Pending::Later);
        };
        let ok = match reports::ensure_scan_folder_for_log(ctx, &g) {
            Ok(ok) => ok,
            Err(_) => return Self::pending(Pending::Later),
        };
        let recreated = ok.recreated.then(|| ok.dir.clone());
        match sync_in(ctx, &ok.dir, ok.recreated) {
            LogStatus::NothingToDo | LogStatus::Synced { .. } => {}
            LogStatus::Locked(_) => {
                return Self {
                    recreated,
                    ..Self::pending(Pending::Locked)
                }
            }
            LogStatus::Unavailable(..) => {
                return Self {
                    recreated,
                    ..Self::pending(Pending::Later)
                }
            }
        }
        let path = log_path_for(ctx, &ok.dir);
        let last_id = ctx
            .store
            .lock()
            .scan_facts()
            .ok()
            .flatten()
            .map_or(0, |f| f.log_last_id);
        match LogFile::open_append(&path) {
            Ok(file) => {
                let mut log = Self {
                    file: Some(file),
                    path: Some(path),
                    pending: None,
                    recreated,
                    last_id,
                };
                // Remember the file before any row is written: after a crash before the first
                // checkpoint, the next sync then rebuilds this same file instead of leaving it
                // behind incomplete and starting `Deletion log (2).csv`.
                log.checkpoint(ctx.store);
                log
            }
            Err(OpenError::Locked) => Self {
                recreated,
                path: Some(path),
                ..Self::pending(Pending::Locked)
            },
            Err(OpenError::Failed(_)) => Self {
                recreated,
                ..Self::pending(Pending::Later)
            },
        }
    }

    /// Writes the CSV row for the database row `id`. A failure only marks the CSV pending.
    pub fn write(&mut self, id: i64, rec: &DeletionRecord) {
        let Some(file) = self.file.as_mut() else {
            return;
        };
        match file.write_row(rec) {
            Ok(()) => self.last_id = id,
            Err(_) => {
                self.file = None;
                self.pending = Some(Pending::Later);
            }
        }
    }

    /// Syncs the file and remembers how far it has been written (only while it is not pending).
    pub fn checkpoint(&mut self, store: &StoreHandle) {
        let (Some(file), Some(path)) = (self.file.as_mut(), self.path.as_ref()) else {
            return;
        };
        let synced = file.sync().and_then(|()| file.len());
        match synced {
            Ok(len) => {
                if let Err(e) = store.lock().set_log_sync(path, self.last_id, len) {
                    tracing::warn!("deletion log position not saved: {e}");
                }
            }
            Err(_) => {
                self.file = None;
                self.pending = Some(Pending::Later);
            }
        }
    }

    /// True while the CSV is not being written.
    pub fn is_pending(&self) -> bool {
        self.file.is_none()
    }

    /// The end of a run: closes the file, tries once to catch a pending CSV up, and returns
    /// the one line the result screen shows (if any). Never waits for the report lock.
    pub fn finish(mut self, ctx: &Ctx, lock: &ReportLock) -> Option<String> {
        self.file = None;
        if let Some(why) = self.pending {
            self.pending = match lock.try_lock() {
                Some(g) => match sync_deletion_log(ctx, &g) {
                    LogStatus::NothingToDo | LogStatus::Synced { .. } => None,
                    LogStatus::Locked(_) => Some(Pending::Locked),
                    LogStatus::Unavailable(..) => Some(Pending::Later),
                },
                None => Some(why),
            };
        }
        let mut lines: Vec<String> = Vec::new();
        match self.pending {
            Some(Pending::Locked) => lines.push(MSG_LOCKED.into()),
            Some(Pending::Later) => lines.push(MSG_LATER.into()),
            None => {}
        }
        if let Some(dir) = &self.recreated {
            lines.push(format!(
                "The report folder was missing, so it was created again: {}.",
                dir.display()
            ));
        }
        (!lines.is_empty()).then(|| lines.join(" "))
    }
}

#[cfg(test)]
mod tests;
