//! The scan folder (reports plan chunk 3): one folder per scan inside the reports folder,
//! holding `Scan result.xlsx` (and, from chunk 4, `Deletion log.csv`).
//!
//! Everything here is split from Tauri: the helpers take the store, a file system (`Fs`, so
//! the missing and unreachable cases can be tested), the reports parent folder and the
//! organisation label. The commands in `commands/report.rs` are thin wrappers.
//!
//! One rule for every write into the scan folder ([`ensure_scan_folder`]):
//! - B1 the folder is there (a OneDrive online-only placeholder counts): use it, no message;
//! - B2 the folder is gone but its location can be reached: create the same path again;
//! - B3 the location cannot be reached: report it, write nothing anywhere else.

use crate::state::AppServices;
use crate::store::StoreHandle;
use domain::{AppSettings, ReportMeta};
use reporting::folder::{self, FolderState, Fs, RealFs, WriteProblem};
use reporting::{Clock, ReportModel, SummaryModel, SCAN_RESULT_NAME};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, TryLockError};
use tauri::{AppHandle, Manager};

/// Name of the folder SoleCopy creates for its reports.
pub const DEFAULT_FOLDER_NAME: &str = "SoleCopy Reports";

/// True when `name` is the reports folder name.
pub fn is_reports_folder_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(DEFAULT_FOLDER_NAME)
}

// ---------------------------------------------------------------------------
// The lock
// ---------------------------------------------------------------------------

/// Serialises everything that writes into a scan folder. Taken once at each entry point (the
/// scan-end thread, a command, the start and end of a delete run, app exit); the helpers
/// below take a `&ReportGuard` and never lock again, because `Mutex` is not re-entrant.
#[derive(Default)]
pub struct ReportLock(Mutex<()>);

/// Proof that the [`ReportLock`] is held.
pub struct ReportGuard<'a>(#[allow(dead_code)] MutexGuard<'a, ()>);

impl ReportLock {
    /// Waits for the lock; a poisoned lock (a panicked writer) is still usable.
    pub fn lock(&self) -> ReportGuard<'_> {
        ReportGuard(self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// The lock if it is free right now.
    pub fn try_lock(&self) -> Option<ReportGuard<'_>> {
        match self.0.try_lock() {
            Ok(g) => Some(ReportGuard(g)),
            Err(TryLockError::Poisoned(e)) => Some(ReportGuard(e.into_inner())),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

// ---------------------------------------------------------------------------
// The reports parent folder
// ---------------------------------------------------------------------------

/// True for a path that can be used as (or inside) the reports folder: absolute and not a
/// drive or share root.
pub fn usable_parent(path: &Path) -> bool {
    path.is_absolute() && path.parent().is_some()
}

/// The reports parent: the setting if it is usable, otherwise `<Documents>\SoleCopy
/// Reports`. `documents` is where Documents is (`None` when it cannot be found, then
/// `%USERPROFILE%\Documents` is used).
pub fn report_parent_with(settings: &AppSettings, documents: Option<PathBuf>) -> PathBuf {
    if let Some(p) = settings.report_folder.as_ref().filter(|p| usable_parent(p)) {
        return p.clone();
    }
    let docs = documents.unwrap_or_else(|| {
        let profile = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_default();
        profile.join("Documents")
    });
    docs.join(DEFAULT_FOLDER_NAME)
}

/// [`report_parent_with`] for this PC.
pub fn report_parent(settings: &AppSettings) -> PathBuf {
    let documents =
        platform::known_folders::get(platform::known_folders::KnownFolder::Documents).ok();
    report_parent_with(settings, documents)
}

/// D4: the settings a scan or a delete resolves its protections with. The reports parent
/// folder is protected like SoleCopy's own data folder, so copied scan folders never show
/// up as duplicates. The saved settings are not changed.
pub fn with_reports_excluded(settings: &AppSettings) -> AppSettings {
    let mut s = settings.clone();
    s.custom_excluded_folders.push(report_parent(settings));
    s
}

// ---------------------------------------------------------------------------
// Problems
// ---------------------------------------------------------------------------

/// Why the scan folder could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReportProblem {
    /// There is no stored scan.
    NoScan,
    /// B3: the location cannot be reached. Nothing was written.
    Unavailable { path: PathBuf, reason: String },
    /// Anything else, in plain words.
    Failed(String),
}

impl std::fmt::Display for ReportProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoScan => f.write_str("There are no scan results."),
            Self::Unavailable { path, reason } => write!(
                f,
                "The report folder {} cannot be used: {reason}.",
                path.display()
            ),
            Self::Failed(text) => f.write_str(text),
        }
    }
}

/// Plain words for a failed write check.
pub fn problem_text(p: WriteProblem) -> String {
    match p {
        WriteProblem::ReadOnly => "Windows does not allow saving in that location".into(),
        WriteProblem::Missing => "the drive or network location is not available".into(),
        WriteProblem::Other(code) => format!("that location cannot be written to (code {code})"),
    }
}

/// The nearest folder that exists at or above `path`, if any.
fn nearest_existing<'a>(fs: &dyn Fs, path: &'a Path) -> Option<&'a Path> {
    path.ancestors().find(|a| fs.is_dir(a))
}

/// Checks that a reports parent folder can be created or written to, without creating it:
/// the check runs on the nearest folder that exists (on a fresh PC `Documents\SoleCopy
/// Reports` does not exist yet).
pub fn check_parent(fs: &dyn Fs, parent: &Path) -> Result<(), String> {
    let Some(existing) = nearest_existing(fs, parent) else {
        return Err("the drive or network location is not available".into());
    };
    fs.check_writable(existing).map_err(problem_text)
}

// ---------------------------------------------------------------------------
// Time
// ---------------------------------------------------------------------------

fn local_offset() -> time::UtcOffset {
    time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC)
}

/// An RFC 3339 time as local time; now if it cannot be read.
fn local_from_rfc3339(text: &str) -> time::OffsetDateTime {
    time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| time::OffsetDateTime::now_utc())
        .to_offset(local_offset())
}

/// Now as the CSV shows it: local time, `YYYY-MM-DD HH:MM:SS`.
pub fn local_stamp() -> String {
    let t = time::OffsetDateTime::now_utc().to_offset(local_offset());
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

fn now_text() -> String {
    Clock::local().date_time(time::OffsetDateTime::now_utc().unix_timestamp())
}

// ---------------------------------------------------------------------------
// The scan folder
// ---------------------------------------------------------------------------

/// Everything the helpers need, as plain parts.
pub struct Ctx<'a> {
    pub store: &'a StoreHandle,
    pub fs: &'a dyn Fs,
    /// The reports parent folder.
    pub parent: &'a Path,
    /// The licensed organisation, or "TRIAL VERSION".
    pub org_label: &'a str,
}

/// A scan folder that can be written to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderOk {
    pub dir: PathBuf,
    /// B2: the folder was missing and was created again.
    pub recreated: bool,
}

fn store_failed<E: std::fmt::Display>(e: E) -> ReportProblem {
    tracing::warn!("report store access failed: {e}");
    ReportProblem::Failed("The scan results could not be read.".into())
}

/// Makes sure the stored scan has a folder that can be written to and a `Scan result.xlsx`
/// in it. Used by the scan-end thread and by every later write (a delete batch, the check
/// before the next scan, the PDF).
pub fn ensure_scan_folder(ctx: &Ctx, g: &ReportGuard) -> Result<FolderOk, ReportProblem> {
    ensure_folder(ctx, g, true)
}

/// Like `ensure_scan_folder`, for a deletion-log sync: re-creating `Scan result.xlsx` is best
/// effort. A workbook that cannot be written must not make the CSV pending (or show B3) when
/// the CSV itself can be written. The next strict call tries the workbook again.
pub fn ensure_scan_folder_for_log(ctx: &Ctx, g: &ReportGuard) -> Result<FolderOk, ReportProblem> {
    ensure_folder(ctx, g, false)
}

fn ensure_folder(
    ctx: &Ctx,
    g: &ReportGuard,
    xlsx_required: bool,
) -> Result<FolderOk, ReportProblem> {
    let (facts, scanned_at) = {
        let s = ctx.store.lock();
        (
            s.scan_facts().map_err(store_failed)?,
            s.summary().map_err(store_failed)?.map(|x| x.scanned_at_utc),
        )
    };
    let (Some(facts), Some(scanned_at)) = (facts, scanned_at) else {
        return Err(ReportProblem::NoScan);
    };
    let mut recreated = false;
    let dir = match facts.report_dir.clone() {
        // First time (or a 0.9.3 scan): claim `<parent>\Scan YYYY-MM-DD HHMM`.
        None => {
            check_parent(ctx.fs, ctx.parent).map_err(|reason| ReportProblem::Unavailable {
                path: ctx.parent.to_path_buf(),
                reason,
            })?;
            let name = folder::scan_folder_name(local_from_rfc3339(&scanned_at));
            let dir = folder::claim_scan_folder(ctx.parent, &name).map_err(|e| {
                tracing::warn!("scan folder could not be created: {e}");
                ReportProblem::Failed(format!(
                    "The report folder could not be created in {}.",
                    ctx.parent.display()
                ))
            })?;
            set_report_if_same(ctx, &scanned_at, &dir, "", None)?;
            dir
        }
        Some(dir) => match folder::folder_state(ctx.fs, &dir) {
            // B1: also an OneDrive online-only placeholder.
            FolderState::Present => dir,
            // B2: the same path again. The CSV is rebuilt by the log sync (its file is gone).
            FolderState::MissingReachable => {
                std::fs::create_dir_all(&dir).map_err(|e| {
                    tracing::warn!("scan folder could not be created again: {e}");
                    ReportProblem::Failed(format!(
                        "The report folder {} could not be created again.",
                        dir.display()
                    ))
                })?;
                recreated = true;
                dir
            }
            // B3: nothing is written anywhere else.
            FolderState::Unreachable(reason) => {
                return Err(ReportProblem::Unavailable { path: dir, reason })
            }
        },
    };
    if !dir.join(SCAN_RESULT_NAME).exists() {
        let written = write_xlsx(ctx, g, &dir, &scanned_at, !facts.xlsx_sha256.is_empty());
        if xlsx_required {
            written?;
        } else if written.is_err() {
            tracing::warn!("Scan result.xlsx could not be re-created; the log sync goes on");
        }
    }
    Ok(FolderOk { dir, recreated })
}

/// Saves the scan folder and the workbook hash, but only if the stored scan is still the one
/// the caller started with (a newer scan must never inherit an old folder or hash).
fn set_report_if_same(
    ctx: &Ctx,
    scanned_at: &str,
    dir: &Path,
    sha: &str,
    recreated_at: Option<&str>,
) -> Result<(), ReportProblem> {
    let mut s = ctx.store.lock();
    let same = s
        .summary()
        .map_err(store_failed)?
        .is_some_and(|x| x.scanned_at_utc == scanned_at);
    if !same {
        return Err(ReportProblem::Failed(
            "The scan was replaced while its report was being saved.".into(),
        ));
    }
    s.set_scan_report(dir, sha, recreated_at)
        .map_err(store_failed)
}

/// Writes the scan-time workbook as `file_name` in `dir`, from the stored snapshot. The store
/// lock is released before the workbook is written. `recreated`: a workbook was written for
/// this scan before, so the About sheet says it was re-created.
fn build_and_write_xlsx(
    ctx: &Ctx,
    dir: &Path,
    file_name: &str,
    recreated: bool,
) -> Result<(reporting::ScanResultFile, Option<String>), ReportProblem> {
    let source = ctx
        .store
        .lock()
        .load_report_source()
        .map_err(store_failed)?;
    let Some((result, unreadable, locations, mut facts, _counts)) = source else {
        return Err(ReportProblem::NoScan);
    };
    let recreated_at = recreated.then(now_text);
    facts.xlsx_recreated_at = recreated_at.clone();
    let meta = ReportMeta {
        organisation_label: ctx.org_label.to_owned(),
        unreadable_count: unreadable,
        skipped_locations: locations,
        deletions: Vec::new(),
    };
    let model = ReportModel::build(&result, &meta, Clock::local())
        .with_scan_facts(facts, env!("CARGO_PKG_VERSION"));
    let file = reporting::write_scan_result_named(&model, dir, file_name).map_err(|e| {
        tracing::warn!("Scan result.xlsx could not be written: {e}");
        ReportProblem::Failed(format!(
            "Scan result.xlsx could not be saved in {}.",
            dir.display()
        ))
    })?;
    Ok((file, recreated_at))
}

fn write_xlsx(
    ctx: &Ctx,
    _g: &ReportGuard,
    dir: &Path,
    scanned_at: &str,
    recreated: bool,
) -> Result<(), ReportProblem> {
    let (file, recreated_at) = build_and_write_xlsx(ctx, dir, SCAN_RESULT_NAME, recreated)?;
    set_report_if_same(ctx, scanned_at, dir, &file.sha256, recreated_at.as_deref())
}

/// Saves the scan's reports directly into a folder the user chose (B3 "Choose folder", or
/// Create Report while the old folder is unreachable): `Scan result.xlsx`, or `Scan result
/// (2).xlsx` and so on if the name is taken. The scan's folder becomes this folder.
pub fn save_scan_report_to(
    ctx: &Ctx,
    g: &ReportGuard,
    folder: &Path,
) -> Result<FolderOk, ReportProblem> {
    if !usable_parent(folder) || !ctx.fs.is_dir(folder) {
        return Err(ReportProblem::Unavailable {
            path: folder.to_path_buf(),
            reason: "that folder is not available".into(),
        });
    }
    if let Err(p) = ctx.fs.check_writable(folder) {
        return Err(ReportProblem::Unavailable {
            path: folder.to_path_buf(),
            reason: problem_text(p),
        });
    }
    let scanned_at = ctx
        .store
        .lock()
        .summary()
        .map_err(store_failed)?
        .map(|x| x.scanned_at_utc)
        .ok_or(ReportProblem::NoScan)?;
    // A fresh `Scan YYYY-MM-DD HHMM` folder inside the chosen one, so `Scan result.xlsx` and
    // `Deletion log.csv` always have their own names: the PDF names them and prints the
    // workbook's hash, which must be the hash of the file it names. The chosen folder may
    // already hold another scan's files; they are never touched.
    let name = folder::scan_folder_name(local_from_rfc3339(&scanned_at));
    let dir = folder::claim_scan_folder(folder, &name).map_err(|e| {
        tracing::warn!("scan folder could not be created in the chosen folder: {e}");
        ReportProblem::Unavailable {
            path: folder.to_path_buf(),
            reason: "a folder could not be created there".into(),
        }
    })?;
    let saved = save_into(ctx, g, &dir, &scanned_at);
    if saved.is_err() {
        // Best effort: leave no empty folder behind; the stored folder is unchanged.
        let _ = std::fs::remove_dir(&dir);
    }
    saved
}

/// The part of [`save_scan_report_to`] after the new scan folder was claimed.
fn save_into(
    ctx: &Ctx,
    g: &ReportGuard,
    dir: &Path,
    scanned_at: &str,
) -> Result<FolderOk, ReportProblem> {
    // The deletion log first: it is the part that is lost if this fails. Nothing else has
    // changed yet when it does.
    match crate::deletion_log::save_log_to(ctx, g, dir) {
        crate::deletion_log::LogStatus::NothingToDo
        | crate::deletion_log::LogStatus::Synced { .. } => {}
        crate::deletion_log::LogStatus::Locked(path) => {
            return Err(ReportProblem::Unavailable {
                path,
                reason: "the file is open in another program".into(),
            })
        }
        crate::deletion_log::LogStatus::Unavailable(path, reason) => {
            return Err(ReportProblem::Unavailable { path, reason })
        }
    }
    let had_report = ctx
        .store
        .lock()
        .scan_facts()
        .map_err(store_failed)?
        .is_some_and(|f| !f.xlsx_sha256.is_empty());
    let (file, recreated_at) = build_and_write_xlsx(ctx, dir, SCAN_RESULT_NAME, had_report)?;
    set_report_if_same(ctx, scanned_at, dir, &file.sha256, recreated_at.as_deref())?;
    Ok(FolderOk {
        dir: dir.to_path_buf(),
        recreated: false,
    })
}

// ---------------------------------------------------------------------------
// Summary report.pdf (Create Report)
// ---------------------------------------------------------------------------

/// A summary PDF that was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryOutcome {
    pub path: PathBuf,
    pub folder: PathBuf,
    /// B2: "The report folder was missing, so it was created again: <path>."
    pub message: Option<String>,
    /// Duplicate groups found at scan time (for the log line).
    pub groups: u64,
}

/// Why no summary was written. Nothing is written in any of these cases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SummaryError {
    /// No scan, or the folder cannot be reached or used (B3).
    Problem(ReportProblem),
    /// `Deletion log.csv` is open in another program (D6): the PDF prints its row count.
    LogLocked,
    /// `reporting` could not write the file (its `ERR_*` text or a plain message).
    Write(String),
}

/// Makes `Summary report.pdf` in the scan folder (`Summary report (2).pdf` and so on when the
/// name is taken). The caller holds the [`ReportLock`]. In order: the scan folder is made sure
/// of (B2 creates it again, B3 refuses), the deletion log is brought up to date (a locked
/// file refuses), then the PDF is written from the stored scan-time totals and the stored
/// workbook hash (the workbook is not read or hashed again).
pub fn create_summary_report(ctx: &Ctx, g: &ReportGuard) -> Result<SummaryOutcome, SummaryError> {
    use crate::deletion_log::LogStatus;
    let ok = ensure_scan_folder(ctx, g).map_err(SummaryError::Problem)?;
    let mut recreated = ok.recreated;
    match crate::deletion_log::sync_deletion_log(ctx, g) {
        LogStatus::NothingToDo => {}
        LogStatus::Synced { recreated: r } => recreated |= r,
        LogStatus::Locked(_) => return Err(SummaryError::LogLocked),
        LogStatus::Unavailable(path, reason) => {
            return Err(SummaryError::Problem(ReportProblem::Unavailable {
                path,
                reason,
            }))
        }
    }
    let source = ctx
        .store
        .lock()
        .load_report_source()
        .map_err(|e| SummaryError::Problem(store_failed(e)))?;
    let Some((result, unreadable, locations, facts, counts)) = source else {
        return Err(SummaryError::Problem(ReportProblem::NoScan));
    };
    let meta = ReportMeta {
        organisation_label: ctx.org_label.to_owned(),
        unreadable_count: unreadable,
        skipped_locations: locations,
        deletions: Vec::new(),
    };
    let xlsx_present = ok.dir.join(SCAN_RESULT_NAME).exists();
    let model = SummaryModel::build(
        &result,
        &meta,
        &facts,
        &counts,
        xlsx_present,
        Clock::local(),
    );
    drop(result);
    let path = reporting::write_summary_pdf(&model, &ok.dir).map_err(SummaryError::Write)?;
    Ok(SummaryOutcome {
        path,
        message: recreated.then(|| {
            format!(
                "The report folder was missing, so it was created again: {}.",
                ok.dir.display()
            )
        }),
        folder: ok.dir,
        groups: model.found_groups,
    })
}

// ---------------------------------------------------------------------------
// State for the UI
// ---------------------------------------------------------------------------

/// What `get_report_state` returns.
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct ReportState {
    pub has_scan: bool,
    /// The scan folder, once there is one.
    pub folder: Option<String>,
    pub folder_present: bool,
    pub xlsx_present: bool,
    pub xlsx_sha256: String,
    /// The reports parent folder.
    pub parent: String,
}

/// Reads the state without creating or changing anything.
pub fn report_state(ctx: &Ctx) -> Result<ReportState, ReportProblem> {
    let facts = ctx.store.lock().scan_facts().map_err(store_failed)?;
    let mut state = ReportState {
        parent: ctx.parent.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let Some(facts) = facts else {
        return Ok(state);
    };
    state.has_scan = true;
    state.xlsx_sha256 = facts.xlsx_sha256;
    if let Some(dir) = facts.report_dir {
        state.folder_present = ctx.fs.is_dir(&dir);
        state.xlsx_present = state.folder_present && dir.join(SCAN_RESULT_NAME).exists();
        state.folder = Some(dir.to_string_lossy().into_owned());
    }
    Ok(state)
}

// ---------------------------------------------------------------------------
// Tauri glue
// ---------------------------------------------------------------------------

/// Runs `work` with the real file system, the current settings and the licence label.
pub fn with_app_ctx<T>(app: &AppHandle, work: impl FnOnce(&Ctx) -> T) -> T {
    let settings = crate::state::load_settings(app);
    let parent = report_parent(&settings);
    let org = app.state::<AppServices>().licensing.info().report_label();
    let store = app.state::<StoreHandle>();
    work(&Ctx {
        store: &store,
        fs: &RealFs,
        parent: &parent,
        org_label: &org,
    })
}

/// [`ensure_scan_folder`] for the running app.
pub fn ensure_scan_folder_app(app: &AppHandle, g: &ReportGuard) -> Result<FolderOk, ReportProblem> {
    with_app_ctx(app, |ctx| ensure_scan_folder(ctx, g))
}

#[cfg(test)]
mod tests;
