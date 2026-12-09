//! Delete commands (delete plan chunk 7). The UI sends file ids and a mode, never paths.
//! Every decision is made by `core_engine::delete`; this module wires it to the snapshot
//! store, the protections, the Windows wrapper and the deletion record.
//!
//! A delete runs on its own `std::thread` (COM needs a single-threaded apartment for the
//! Recycle Bin). The store lock is held only while a batch of finished files is removed from
//! the snapshot, never across a file operation.

use crate::deletion_log::RunLog;
use crate::error::{ErrorCode, IpcError, IpcResult, MSG_INTERNAL, MSG_PROTECTIONS_UNCONFIRMED};
use crate::reports::{self, Ctx, ReportLock};
use crate::state::{
    data_dir, load_settings_strict, DeleteSlot, DeleteState, DeleteStatus, OutcomeView,
    ProtectionCache, Shared,
};
use crate::store::{with_store, StoreHandle};
use core_engine::completion::matches_snapshot;
use core_engine::delete::{
    no_bin_code, preview, run, validate, DeleteFs, FileOutcome, FileRef, FileResult, GroupCopies,
    Missing, Mode, Reason, RequestError, RunEnd,
};
use core_engine::protections::{resolve_protections_with, ProtectionReason, ProtectionSet, Skips};
use domain::DeletionRecord;
use platform::delete::{BinCheck, FileIdentity, PermanentOutcome, RecycleOutcome, RecycleSession};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tauri::{AppHandle, Manager, State};

/// Most files in one delete run.
pub const MAX_FILES: usize = 100_000;
/// Finished files are taken out of the snapshot in batches of this many.
const STORE_BATCH: usize = 100;

const MSG_PROTECTIONS_UNCONFIRMED_DELETE: &str =
    "SoleCopy could not confirm which folders are protected, so nothing was deleted.";
pub(crate) const MSG_STALE: &str =
    "These results have changed. Please reload the page and try again.";
const MSG_NO_BIN_SESSION: &str = "The Recycle Bin is not available, so nothing was deleted.";
const MSG_NEEDS_CONFIRM: &str = "Please confirm the files to delete permanently.";

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeleteMode {
    Recycle,
    Permanent,
}

impl From<DeleteMode> for Mode {
    fn from(m: DeleteMode) -> Self {
        match m {
            DeleteMode::Recycle => Mode::Recycle,
            DeleteMode::Permanent => Mode::Permanent,
        }
    }
}

// ---------------------------------------------------------------------------
// Request checks (pure)
// ---------------------------------------------------------------------------

fn unique(ids: &[u64]) -> HashSet<u64> {
    ids.iter().copied().collect()
}

/// The first checks, before anything is read: something is selected, deleting is allowed
/// (the setting, read fresh by the caller), nothing else is running, and not too many files.
pub fn gate(allow_deletion: bool, busy: bool, ids: &[u64]) -> IpcResult<()> {
    if ids.is_empty() {
        return Err(IpcError::from_code(ErrorCode::InvalidInput));
    }
    if !allow_deletion {
        return Err(ErrorCode::DeletionDisabled.into());
    }
    if busy {
        return Err(ErrorCode::Busy.into());
    }
    if unique(ids).len() > MAX_FILES {
        return Err(ErrorCode::TooManyFiles.into());
    }
    Ok(())
}

/// Stale ids and the keep-one rule, through the planner's own `validate`.
pub fn check_groups(ids: &[u64], groups: &[GroupCopies]) -> IpcResult<()> {
    validate(ids, groups, MAX_FILES).map_err(|e| match e {
        RequestError::TooMany => ErrorCode::TooManyFiles.into(),
        RequestError::UnknownIds(_) => IpcError::new(ErrorCode::InvalidInput, MSG_STALE),
        RequestError::KeepOneCopy { group } => {
            let name = groups
                .iter()
                .find(|g| g.group_id == group)
                .and_then(|g| g.files.first())
                .and_then(|f| f.path.file_name())
                .map(|n| n.to_string_lossy().into_owned());
            let message = match name {
                Some(n) => format!(
                    "At least one copy of \"{n}\" must stay. Untick at least one copy in that group."
                ),
                None => crate::error::MSG_KEEP_ONE_COPY.to_owned(),
            };
            IpcError::new(ErrorCode::KeepOneCopy, message)
        }
    })
}

/// The backend re-confirms what the pop-up showed: the confirmed ids are part of the request,
/// and a permanent delete needs every file confirmed. A bool would not do, because the
/// classification can change between the pop-up and the click.
pub fn check_confirmation(ids: &[u64], mode: DeleteMode, confirmed: &[u64]) -> IpcResult<()> {
    let (want, conf) = (unique(ids), unique(confirmed));
    let bad = !conf.is_subset(&want) || (mode == DeleteMode::Permanent && conf != want);
    if bad {
        return Err(IpcError::new(
            ErrorCode::NeedsConfirmation,
            MSG_NEEDS_CONFIRM,
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The real file system
// ---------------------------------------------------------------------------

/// `DeleteFs` over `platform::delete`. `session` is the Recycle Bin apartment of the run
/// thread; a preview and a permanent run have none.
pub struct RealFs<'a> {
    pub session: Option<&'a RecycleSession>,
}

impl DeleteFs for RealFs<'_> {
    fn same_size_and_mtime(&self, p: &Path, size: u64, modified: i64) -> Result<bool, Missing> {
        matches_snapshot(p, size, Some(modified), None)
    }
    fn identity(&self, p: &Path) -> Option<FileIdentity> {
        platform::delete::identity(p).ok()
    }
    fn bin_check(&self, p: &Path, size: u64) -> BinCheck {
        platform::delete::bin_check(p, size)
    }
    fn recycle(&self, p: &Path) -> RecycleOutcome {
        match self.session {
            Some(s) => s.recycle(p),
            // No apartment: nothing is touched.
            None => RecycleOutcome::Failed {
                hr: 0x8000_4005_u32 as i32,
            },
        }
    }
    fn delete_permanently(&self, p: &Path) -> PermanentOutcome {
        platform::delete::delete_permanently(p)
    }
}

// ---------------------------------------------------------------------------
// Snapshot data and protections
// ---------------------------------------------------------------------------

/// Every copy of every group that has a requested file, plus each group's hash.
pub struct Loaded {
    pub groups: Vec<GroupCopies>,
    pub hashes: HashMap<u64, String>,
}

pub fn load_groups(store: &storage::Store, ids: &[u64]) -> Result<Loaded, storage::StorageError> {
    let mut gids: Vec<u64> = store
        .file_details(ids)?
        .iter()
        .map(|d| d.group_id)
        .collect();
    gids.sort_unstable();
    gids.dedup();
    let mut groups: BTreeMap<u64, GroupCopies> = BTreeMap::new();
    let mut hashes = HashMap::new();
    for d in store.group_files(&gids)? {
        hashes.entry(d.group_id).or_insert(d.hash);
        groups
            .entry(d.group_id)
            .or_insert_with(|| GroupCopies {
                group_id: d.group_id,
                files: Vec::new(),
            })
            .files
            .push(FileRef {
                id: d.id,
                path: core_engine::plain_path::plain_form(&d.path),
                size: d.size_bytes,
                modified: d.modified,
            });
    }
    Ok(Loaded {
        groups: groups.into_values().collect(),
        hashes,
    })
}

/// The distinct volume roots of `paths`, in first-seen order.
fn volumes_of<'a>(paths: impl Iterator<Item = &'a Path>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for p in paths {
        if let Some(root) = core_engine::roots::volume_root_of(p) {
            if seen.insert(root.to_string_lossy().to_lowercase()) {
                out.push(root);
            }
        }
    }
    out
}

/// Protections that never follow the user's skip switches (`Skips::ALL`), plus the own data
/// folder and the custom exclusions.
fn resolve(app: &AppHandle, volumes: &[PathBuf]) -> IpcResult<ProtectionSet> {
    // D4: the reports folder is protected like the own data folder (more protection only).
    let settings = crate::reports::with_reports_excluded(&load_settings_strict(app)?);
    let own = data_dir(app).map_err(|_| IpcError::internal(MSG_PROTECTIONS_UNCONFIRMED))?;
    resolve_protections_with(volumes, &settings, &own, Skips::ALL).map_err(|e| {
        tracing::warn!("delete protections could not be resolved: {e}");
        IpcError::internal(MSG_PROTECTIONS_UNCONFIRMED_DELETE)
    })
}

/// The cached set for the status page, rebuilt when it is old or a new volume appears.
fn cached_protections(app: &AppHandle, volumes: &[PathBuf]) -> IpcResult<Arc<ProtectionSet>> {
    let cache = app.state::<ProtectionCache>();
    let keys: Vec<String> = volumes
        .iter()
        .map(|v| v.to_string_lossy().to_lowercase())
        .collect();
    {
        let c = cache.lock();
        if let Some(c) = c.as_ref() {
            if c.built.elapsed() < ProtectionCache::MAX_AGE
                && keys.iter().all(|k| c.volumes.contains(k))
            {
                return Ok(c.set.clone());
            }
        }
    }
    let set = Arc::new(resolve(app, volumes)?);
    *cache.lock() = Some(crate::state::CachedProtections {
        built: Instant::now(),
        volumes: keys,
        set: set.clone(),
    });
    Ok(set)
}

/// Whether a scan or delete runs, and the current scan generation (read together).
fn busy_and_generation(shared: &Shared) -> (bool, u64) {
    let s = shared.lock();
    (
        s.status.state == "running" || s.delete_running,
        s.generation,
    )
}

// ---------------------------------------------------------------------------
// get_delete_status_for
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct FileBlock {
    pub file_id: u64,
    /// `null`, `cloud_folder` or `protected_location`.
    pub block: Option<&'static str>,
}

#[tauri::command]
pub async fn get_delete_status_for(
    app: AppHandle,
    file_ids: Vec<u64>,
) -> IpcResult<Vec<FileBlock>> {
    if file_ids.len() > 5000 {
        return Err(ErrorCode::InvalidInput.into());
    }
    let details = with_store(app.clone(), move |s| s.file_details(&file_ids)).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let volumes = volumes_of(details.iter().map(|d| d.path.as_path()));
        // Fail closed: if the protections cannot be resolved, nothing is deletable.
        let set = cached_protections(&app, &volumes).ok();
        Ok(details
            .iter()
            .map(|d| FileBlock {
                file_id: d.id,
                block: match set.as_ref().map(|s| s.classify(&d.path)) {
                    None => Some("protected_location"),
                    Some(Some(ProtectionReason::Cloud)) => Some("cloud_folder"),
                    Some(Some(_)) => Some("protected_location"),
                    Some(None) => None,
                },
            })
            .collect())
    })
    .await
    .map_err(|_| IpcError::internal(MSG_INTERNAL))?
}

// ---------------------------------------------------------------------------
// preview_delete / start_delete
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct BucketView {
    pub ids: Vec<u64>,
    pub count: u64,
    pub bytes: u64,
}

#[derive(Serialize)]
pub struct ReasonView {
    pub reason: &'static str,
    pub count: u64,
    pub bytes: u64,
}

#[derive(Serialize)]
pub struct NoBinView {
    pub ids: Vec<u64>,
    pub count: u64,
    pub bytes: u64,
    pub by_reason: Vec<ReasonView>,
}

#[derive(Serialize)]
pub struct BlockedView {
    pub file_id: u64,
    pub reason: &'static str,
    pub reason_text: &'static str,
}

#[derive(Serialize)]
pub struct PreviewView {
    pub recyclable: BucketView,
    pub no_bin: NoBinView,
    pub blocked: Vec<BlockedView>,
}

fn preview_view(p: &core_engine::delete::Preview) -> PreviewView {
    PreviewView {
        recyclable: BucketView {
            ids: p.recyclable.ids.clone(),
            count: p.recyclable.count,
            bytes: p.recyclable.bytes,
        },
        no_bin: NoBinView {
            ids: p.no_bin.ids.clone(),
            count: p.no_bin.count,
            bytes: p.no_bin.bytes,
            by_reason: p
                .no_bin
                .by_reason
                .iter()
                .map(|r| ReasonView {
                    reason: no_bin_code(r.reason),
                    count: r.count,
                    bytes: r.bytes,
                })
                .collect(),
        },
        blocked: p
            .blocked
            .iter()
            .map(|(id, r)| BlockedView {
                file_id: *id,
                reason: r.code(),
                reason_text: r.text(),
            })
            .collect(),
    }
}

struct Prepared {
    loaded: Loaded,
    protections: ProtectionSet,
    preview: core_engine::delete::Preview,
    /// The scan generation the snapshot was read under; `claim` refuses if it changed.
    generation: u64,
}

/// The shared front half of `preview_delete` and `start_delete`: the setting (read fresh), busy,
/// the request checks, fresh protections and the preview. Touches no file.
fn prepare(
    app: &AppHandle,
    ids: &[u64],
    mode: DeleteMode,
    confirmed: Option<&[u64]>,
) -> IpcResult<Prepared> {
    let settings = load_settings_strict(app)?;
    let (busy, generation) = busy_and_generation(&app.state::<Shared>());
    gate(settings.allow_file_deletion, busy, ids)?;
    if let Some(c) = confirmed {
        check_confirmation(ids, mode, c)?;
    }
    let loaded = {
        let handle = app.state::<StoreHandle>();
        let store = handle.lock();
        load_groups(&store, ids).map_err(|e| {
            tracing::warn!("delete lookup failed: {e}");
            IpcError::from_code(ErrorCode::Internal)
        })?
    };
    check_groups(ids, &loaded.groups)?;
    let volumes = volumes_of(
        loaded
            .groups
            .iter()
            .flat_map(|g| g.files.iter().map(|f| f.path.as_path())),
    );
    let protections = resolve(app, &volumes)?;
    let preview = preview(
        ids,
        mode.into(),
        &loaded.groups,
        &protections,
        &RealFs { session: None },
    );
    Ok(Prepared {
        loaded,
        protections,
        preview,
        generation,
    })
}

#[tauri::command]
pub async fn preview_delete(
    app: AppHandle,
    file_ids: Vec<u64>,
    mode: DeleteMode,
) -> IpcResult<PreviewView> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = prepare(&app, &file_ids, mode, None)?;
        Ok(preview_view(&p.preview))
    })
    .await
    .map_err(|_| IpcError::internal(MSG_INTERNAL))?
}

#[derive(Serialize)]
pub struct RunStarted {
    pub run_id: String,
}

fn new_run_id() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{ms}-{}", std::process::id())
}

#[tauri::command]
pub async fn start_delete(
    app: AppHandle,
    file_ids: Vec<u64>,
    mode: DeleteMode,
    confirmed_permanent_ids: Vec<u64>,
) -> IpcResult<RunStarted> {
    tauri::async_runtime::spawn_blocking(move || {
        start_delete_blocking(&app, file_ids, mode, &confirmed_permanent_ids)
    })
    .await
    .map_err(|_| IpcError::internal(MSG_INTERNAL))?
}

fn start_delete_blocking(
    app: &AppHandle,
    file_ids: Vec<u64>,
    mode: DeleteMode,
    confirmed_ids: &[u64],
) -> IpcResult<RunStarted> {
    let prepared = prepare(app, &file_ids, mode, Some(confirmed_ids))?;
    let req: Vec<u64> = unique(&file_ids).into_iter().collect();
    // Only files this run's own preview says would be deleted permanently can be confirmed.
    let no_bin: HashSet<u64> = prepared.preview.no_bin.ids.iter().copied().collect();
    let confirmed: HashSet<u64> = confirmed_ids
        .iter()
        .copied()
        .filter(|id| no_bin.contains(id))
        .collect();

    let run_id = new_run_id();
    let shared = app.state::<Shared>();
    let slot = app.state::<DeleteSlot>();
    let cancel = slot.claim(&shared, prepared.generation, &run_id, req.len() as u64)?;
    let guard = RunGuard { app: app.clone() };

    let (tx, rx) = std::sync::mpsc::channel::<Result<(), IpcError>>();
    let thread_app = app.clone();
    let thread_run_id = run_id.clone();
    let spawned = std::thread::Builder::new()
        .name("solecopy-delete".into())
        .spawn(move || {
            let guard = guard;
            // The Recycle Bin needs its own single-threaded apartment on this thread. If it
            // cannot be made, nothing has been touched and the run does not start.
            let session = if mode == DeleteMode::Recycle {
                match RecycleSession::new() {
                    Ok(s) => Some(s),
                    Err(e) => {
                        tracing::warn!("recycle session unavailable: {e}");
                        guard.abort();
                        let _ = tx.send(Err(IpcError::internal(MSG_NO_BIN_SESSION)));
                        return;
                    }
                }
            } else {
                None
            };
            // Nothing about the scan folder or the CSV can refuse or stop a delete: the log is
            // prepared on this thread, after the caller has been told the run started.
            let (user, pc) = platform::delete::account_names();
            crate::events::delete_started(req.len(), mode == DeleteMode::Recycle);
            let _ = tx.send(Ok(()));
            let store = thread_app.state::<StoreHandle>();
            let slot = thread_app.state::<DeleteSlot>();
            let lock = thread_app.state::<ReportLock>();
            let fs = RealFs {
                session: session.as_ref(),
            };
            reports::with_app_ctx(&thread_app, |ctx| {
                let log = RunLog::start(ctx, &lock);
                execute(
                    &RunInput {
                        run_id: &thread_run_id,
                        req: &req,
                        mode: mode.into(),
                        confirmed: &confirmed,
                        groups: &prepared.loaded.groups,
                        hashes: &prepared.loaded.hashes,
                        protections: &prepared.protections,
                        fs: &fs,
                        store: &store,
                        slot: &slot,
                        cancel: &cancel,
                        ctx,
                        lock: &lock,
                        user: &user,
                        pc: &pc,
                        root_present: &platform_root_present,
                    },
                    log,
                )
            });
            drop(guard);
        });
    if spawned.is_err() {
        // The closure (and with it the guard) was never run or was dropped: reset the slot.
        RunGuard { app: app.clone() }.abort();
        return Err(IpcError::internal(MSG_INTERNAL));
    }
    match rx.recv() {
        Ok(Ok(())) => Ok(RunStarted { run_id }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(IpcError::internal(MSG_INTERNAL)),
    }
}

/// Frees the scan slot's `delete_running` flag however the run thread ends, and closes the
/// status if the thread died before it did.
struct RunGuard {
    app: AppHandle,
}

impl RunGuard {
    /// The run never started: forget it completely.
    fn abort(self) {
        *self.app.state::<DeleteSlot>().lock() = DeleteState::default();
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        {
            let slot = self.app.state::<DeleteSlot>();
            let mut d = slot.lock();
            if d.status.running {
                d.status.running = false;
                d.status.finished = true;
                d.status.stopped = true;
                d.status.outcomes = Some(std::mem::take(&mut d.outcomes));
            }
        }
        self.app.state::<Shared>().lock().delete_running = false;
    }
}

// ---------------------------------------------------------------------------
// The run
// ---------------------------------------------------------------------------

pub struct RunInput<'a> {
    pub run_id: &'a str,
    pub req: &'a [u64],
    pub mode: Mode,
    pub confirmed: &'a HashSet<u64>,
    pub groups: &'a [GroupCopies],
    pub hashes: &'a HashMap<u64, String>,
    pub protections: &'a ProtectionSet,
    pub fs: &'a dyn DeleteFs,
    pub store: &'a StoreHandle,
    pub slot: &'a DeleteSlot,
    pub cancel: &'a AtomicBool,
    /// The report folder and the store, for the deletion log.
    pub ctx: &'a Ctx<'a>,
    pub lock: &'a ReportLock,
    /// Windows user and PC name, written to every log row.
    pub user: &'a str,
    pub pc: &'a str,
    /// True when a drive or share (as `domain::drive_of` returns it: `D:` or `\server\share`)
    /// can be reached now. Decides whether a file found missing leaves the results (D1).
    pub root_present: &'a dyn Fn(&str) -> bool,
}

/// The real probe: the root's top folder exists now.
fn platform_root_present(root: &str) -> bool {
    Path::new(&format!("{root}\\")).is_dir()
}

/// A file the run found missing leaves the results only when its drive or share can be
/// reached now (D1): an unplugged USB stick also reports "path not found".
///
/// Only a Missing found by the pre-delete check counts (it has no OS code). A Missing the
/// delete call itself reported carries an OS code and may be a dropped drive, so the row stays.
/// Only an unreachable result is cached per root, so a dead share costs one timeout and a drive
/// that drops mid-run keeps the rows of every later missing file.
fn missing_and_reachable(
    o: &FileOutcome,
    roots: &mut HashMap<String, bool>,
    present: &dyn Fn(&str) -> bool,
) -> bool {
    if !matches!(o.result, FileResult::Skipped(Reason::Missing)) || o.os_code.is_some() {
        return false;
    }
    let root = domain::drive_of(&o.path.to_string_lossy());
    if root.is_empty() || roots.get(&root) == Some(&false) {
        return false;
    }
    let ok = present(&root);
    if !ok {
        roots.insert(root, false);
    }
    ok
}

fn utc_now() -> String {
    let t = time::OffsetDateTime::now_utc();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

/// The deletion log row for one outcome, skipped and failed files included. The database
/// holds exactly what the CSV shows (`deletion_log::row_cells`).
fn to_record(
    o: &FileOutcome,
    hash: &str,
    mode: Mode,
    run_id: &str,
    user: &str,
    pc: &str,
) -> DeletionRecord {
    let attempted = if mode == Mode::Recycle {
        "recycle"
    } else {
        "permanent"
    };
    let (method, result, reason) = match &o.result {
        FileResult::Recycled => ("recycle", "recycled", None),
        FileResult::DeletedPermanently => ("permanent", "deleted", None),
        FileResult::DeletedPermanentlyByWindows => {
            ("recycle", "deleted_permanently_by_windows", None)
        }
        FileResult::GoneUnconfirmed => ("recycle", "deleted_unconfirmed", None),
        FileResult::Skipped(Reason::NotAttempted) => {
            (attempted, "not_attempted", Some(Reason::NotAttempted))
        }
        FileResult::Skipped(r) => (attempted, "skipped", Some(*r)),
    };
    DeletionRecord {
        at_utc: utc_now(),
        at_local: reports::local_stamp(),
        path: o.path.to_string_lossy().into_owned(),
        size_bytes: o.size,
        hash: hash.to_owned(),
        kept_path: o
            .kept_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        method: method.into(),
        result: result.into(),
        run_id: run_id.to_owned(),
        reason: reason.map(|r| r.code().to_owned()).unwrap_or_default(),
        os_code: o
            .os_code
            .map(|c| format!("0x{:08X}", c as u32))
            .unwrap_or_default(),
        windows_user: user.to_owned(),
        pc_name: pc.to_owned(),
    }
}

fn view(o: &FileOutcome) -> OutcomeView {
    let (result, reason) = match &o.result {
        FileResult::Recycled => ("recycled", None),
        FileResult::DeletedPermanently => ("deleted", None),
        FileResult::DeletedPermanentlyByWindows => ("deleted_permanently_by_windows", None),
        FileResult::GoneUnconfirmed => ("deleted_unconfirmed", None),
        FileResult::Skipped(r) => ("skipped", Some(*r)),
    };
    OutcomeView {
        file_id: o.id,
        group_id: o.group_id,
        path: o.path.to_string_lossy().into_owned(),
        size: o.size,
        result: result.into(),
        reason: reason.map(|r: Reason| r.code().into()),
        reason_text: reason.map(|r| r.text().into()),
        try_again: reason.is_some_and(Reason::try_again),
    }
}

/// Takes a batch of finished files out of the live results. Their log rows are already in the
/// database; a failed batch stays pending and is tried again with the next one.
fn flush(store: &StoreHandle, ids: &mut Vec<u64>) {
    if ids.is_empty() {
        return;
    }
    let done = store.lock().remove_rows(ids);
    match done {
        Ok(()) => ids.clear(),
        Err(e) => tracing::warn!("delete store update failed: {e}"),
    }
}

/// Runs the delete and keeps the slot, the log and the snapshot up to date. Returns how it
/// ended. Everything touching a file goes through `inp.fs`.
///
/// For every outcome the database row comes first (a database failure stops the run after
/// that file), then the CSV row (a CSV failure only marks the CSV pending and never stops
/// the run). The live results are updated every `STORE_BATCH` files and at the end.
pub fn execute(inp: &RunInput, mut log: RunLog) -> RunEnd {
    let run_started = Instant::now();
    let mut log_time = std::time::Duration::ZERO;
    let mut pending_ids: Vec<u64> = Vec::new();
    let mut tail: Vec<DeletionRecord> = Vec::new();
    let mut handled: usize = 0;
    let mut roots: HashMap<String, bool> = HashMap::new();
    let end = run(
        inp.req,
        inp.mode,
        inp.confirmed,
        inp.groups,
        inp.protections,
        inp.fs,
        inp.cancel,
        &mut |o: FileOutcome| {
            let hash = inp.hashes.get(&o.group_id).map_or("", String::as_str);
            let rec = to_record(&o, hash, inp.mode, inp.run_id, inp.user, inp.pc);
            handled += 1;
            let mut record_failed = false;
            if matches!(o.result, FileResult::Skipped(Reason::NotAttempted)) {
                // The not-attempted tail after Stop or a halt: no file is touched any more,
                // so these rows are written in one transaction after the run ends.
                tail.push(rec);
            } else {
                let appended = inp.store.lock().append_deletion(&rec);
                match appended {
                    Ok(id) => {
                        let t = Instant::now();
                        log.write(id, &rec);
                        log_time += t.elapsed();
                    }
                    Err(e) => {
                        // The database is the user's proof: stop after this file.
                        tracing::warn!("deletion log row not saved: {e}");
                        record_failed = true;
                        inp.cancel.store(true, Ordering::Relaxed);
                    }
                }
                if rec.is_gone() || missing_and_reachable(&o, &mut roots, inp.root_present) {
                    pending_ids.push(o.id);
                }
                if pending_ids.len() >= STORE_BATCH || handled.is_multiple_of(STORE_BATCH) {
                    flush(inp.store, &mut pending_ids);
                    let t = Instant::now();
                    log.checkpoint(inp.store);
                    log_time += t.elapsed();
                }
            }
            let mut d = inp.slot.lock();
            d.status.done += 1;
            match o.result {
                FileResult::Recycled => d.status.recycled += 1,
                FileResult::Skipped(_) => d.status.skipped += 1,
                _ => d.status.deleted += 1,
            }
            d.status.record_failed |= record_failed;
            d.outcomes.push(view(&o));
        },
    );
    flush(inp.store, &mut pending_ids);
    let t = Instant::now();
    let mut tail_failed = false;
    if !tail.is_empty() {
        let saved = inp.store.lock().append_deletions(&tail);
        match saved {
            Ok(ids) => {
                for (id, rec) in ids.into_iter().zip(&tail) {
                    log.write(id, rec);
                }
            }
            Err(e) => {
                tracing::warn!("not-attempted log rows not saved: {e}");
                tail_failed = true;
            }
        }
    }
    log.checkpoint(inp.store);
    let log_pending = log.is_pending();
    let log_message = log.finish(inp.ctx, inp.lock);
    log_time += t.elapsed();
    let scan_folder = inp
        .store
        .lock()
        .scan_facts()
        .ok()
        .flatten()
        .and_then(|f| f.report_dir)
        .map(|p| p.to_string_lossy().into_owned());
    let mut d = inp.slot.lock();
    d.status.record_failed |= tail_failed;
    d.status.running = false;
    d.status.finished = true;
    d.status.halted = end == RunEnd::HaltedUnexpectedPermanent;
    d.status.stopped = end == RunEnd::Stopped;
    d.status.log_pending = log_pending;
    d.status.log_message = log_message;
    d.status.scan_folder = scan_folder;
    d.status.outcomes = Some(std::mem::take(&mut d.outcomes));
    crate::events::delete_finished(&d.status);
    if crate::logging::is_enabled() {
        crate::events::delete_timing(
            handled as u64,
            run_started.elapsed().as_millis() as u64,
            log_time.as_millis() as u64,
        );
    }
    end
}

// ---------------------------------------------------------------------------
// delete_status / cancel_delete
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn delete_status(slot: State<'_, DeleteSlot>) -> DeleteStatus {
    slot.lock().status.clone()
}

#[tauri::command]
pub fn cancel_delete(slot: State<'_, DeleteSlot>) {
    if let Some(flag) = &slot.lock().cancel {
        flag.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{DuplicateFile, DuplicateGroup, ScanResult};
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::sync::Mutex;

    /// Every file exists unchanged with its own identity; `x.txt` is the file Windows deletes
    /// permanently instead of recycling.
    struct Fake;

    impl DeleteFs for Fake {
        fn same_size_and_mtime(&self, _: &Path, _: u64, _: i64) -> Result<bool, Missing> {
            Ok(true)
        }
        fn identity(&self, p: &Path) -> Option<FileIdentity> {
            let mut h = DefaultHasher::new();
            p.hash(&mut h);
            let mut file_id = [0u8; 16];
            file_id[..8].copy_from_slice(&h.finish().to_le_bytes());
            Some(FileIdentity {
                volume_serial: 1,
                file_id,
                is_reparse_point: false,
                is_link: false,
                is_directory: false,
                is_read_only: false,
            })
        }
        fn bin_check(&self, _: &Path, _: u64) -> BinCheck {
            BinCheck::Recycle
        }
        fn recycle(&self, p: &Path) -> RecycleOutcome {
            if p.ends_with("x.txt") {
                RecycleOutcome::DeletedPermanentlyByWindows
            } else {
                RecycleOutcome::Recycled
            }
        }
        fn delete_permanently(&self, _: &Path) -> PermanentOutcome {
            PermanentOutcome::Deleted
        }
    }

    fn group(hash: &str, paths: &[&str]) -> DuplicateGroup {
        let files = paths
            .iter()
            .map(|p| DuplicateFile {
                path: PathBuf::from(p),
                file_name: Path::new(p)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                extension: "txt".into(),
                size_bytes: 10,
                modified_timestamp: Some(1000),
                modified_nanos: None,
            })
            .collect();
        DuplicateGroup::new(hash, 10, files)
    }

    fn store_with(groups: Vec<DuplicateGroup>) -> StoreHandle {
        let t = domain::group_totals(&groups);
        let r = ScanResult {
            scan_id: "s".into(),
            completed_at_utc: "2026-12-07T00:00:00Z".into(),
            scanned_roots: vec![PathBuf::from(r"C:\")],
            total_files_scanned: 10,
            total_groups: t.total_groups,
            extra_copies: t.extra_copies,
            extra_copies_bytes: t.extra_copies_bytes,
            trial_limited: false,
            groups,
        };
        let mut s = storage::Store::open_in_memory().unwrap();
        s.replace_snapshot(&r).unwrap();
        StoreHandle(Mutex::new(s))
    }

    fn all_ids(h: &StoreHandle) -> Vec<(u64, u64, PathBuf)> {
        h.lock()
            .group_files(&[1, 2, 3])
            .unwrap()
            .into_iter()
            .map(|d| (d.id, d.group_id, d.path))
            .collect()
    }

    #[test]
    fn gate_maps_each_refusal_to_its_code() {
        let code = |r: IpcResult<()>| r.unwrap_err().code;
        assert_eq!(gate(true, false, &[1]), Ok(()));
        assert_eq!(code(gate(false, false, &[1])), ErrorCode::DeletionDisabled);
        // The setting wins over everything else.
        assert_eq!(code(gate(false, true, &[1])), ErrorCode::DeletionDisabled);
        assert_eq!(code(gate(true, true, &[1])), ErrorCode::Busy);
        assert_eq!(code(gate(true, false, &[])), ErrorCode::InvalidInput);
        let many: Vec<u64> = (0..=MAX_FILES as u64).collect();
        assert_eq!(code(gate(true, false, &many)), ErrorCode::TooManyFiles);
        let exact: Vec<u64> = (0..MAX_FILES as u64).collect();
        assert_eq!(gate(true, false, &exact), Ok(()));
        // Repeated ids count once.
        assert_eq!(gate(true, false, &vec![7; MAX_FILES + 5]), Ok(()));
    }

    #[test]
    fn keep_one_copy_and_stale_ids() {
        let h = store_with(vec![group("h", &[r"C:\d\a.txt", r"C:\d\b.txt"])]);
        let loaded = load_groups(&h.lock(), &[1, 2]).unwrap();
        let e = check_groups(&[1, 2], &loaded.groups).unwrap_err();
        assert_eq!(e.code, ErrorCode::KeepOneCopy);
        assert!(e.message.contains(".txt"));
        assert_eq!(check_groups(&[1], &loaded.groups), Ok(()));
        let e = check_groups(&[1, 99], &loaded.groups).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
    }

    /// A snapshot saved before the network fix holds `\\?\UNC\` paths: they load in the plain
    /// form the delete checks accept. Unsafe names stay verbatim (and are refused).
    #[cfg(windows)]
    #[test]
    fn older_scans_with_verbatim_share_paths_load_as_plain_paths() {
        let h = store_with(vec![group(
            "h",
            &[
                r"\\?\UNC\10.10.153.208\SoleCopyTest\Archive\a.txt",
                r"\\?\C:\d\b.txt",
                r"\\?\UNC\srv\share\x.txt.",
            ],
        )]);
        let loaded = load_groups(&h.lock(), &[1]).unwrap();
        let mut paths: Vec<PathBuf> = loaded.groups[0]
            .files
            .iter()
            .map(|f| f.path.clone())
            .collect();
        paths.sort_by_key(|p| p.to_string_lossy().into_owned());
        assert_eq!(
            paths,
            vec![
                PathBuf::from(r"C:\d\b.txt"),
                PathBuf::from(r"\\10.10.153.208\SoleCopyTest\Archive\a.txt"),
                PathBuf::from(r"\\?\UNC\srv\share\x.txt."),
            ]
        );
    }

    #[test]
    fn permanent_needs_every_file_confirmed() {
        let code = |r: IpcResult<()>| r.unwrap_err().code;
        use DeleteMode::*;
        assert_eq!(check_confirmation(&[1, 2], Permanent, &[1, 2]), Ok(()));
        assert_eq!(
            code(check_confirmation(&[1, 2], Permanent, &[1])),
            ErrorCode::NeedsConfirmation
        );
        assert_eq!(
            code(check_confirmation(&[1, 2], Permanent, &[])),
            ErrorCode::NeedsConfirmation
        );
        // An id that is not part of the request.
        assert_eq!(
            code(check_confirmation(&[1, 2], Recycle, &[3])),
            ErrorCode::NeedsConfirmation
        );
        assert_eq!(
            code(check_confirmation(&[1, 2], Permanent, &[1, 2, 3])),
            ErrorCode::NeedsConfirmation
        );
        assert_eq!(check_confirmation(&[1, 2], Recycle, &[]), Ok(()));
        assert_eq!(check_confirmation(&[1, 2], Recycle, &[2]), Ok(()));
    }

    #[test]
    fn scan_and_delete_exclude_each_other() {
        // A running scan blocks a delete.
        let shared = Shared::default();
        let slot = DeleteSlot::default();
        shared.lock().status.state = "running".into();
        assert_eq!(
            slot.claim(&shared, 0, "r", 1).unwrap_err().code,
            ErrorCode::Busy
        );
        // A running delete blocks a second delete and a scan.
        let shared = Shared::default();
        slot.claim(&shared, 0, "r", 1).unwrap();
        assert!(shared.lock().delete_running);
        assert_eq!(
            slot.claim(&shared, 0, "r2", 1).unwrap_err().code,
            ErrorCode::Busy
        );
        match crate::commands::scan::claim_scan_slot(&shared) {
            Err(e) => assert_eq!(e.code, ErrorCode::Busy),
            Ok(_) => panic!("a scan started during a delete"),
        }
        assert!(busy_and_generation(&shared).0);
        // Once the delete ends, a scan can start.
        shared.lock().delete_running = false;
        assert!(crate::commands::scan::claim_scan_slot(&shared).is_ok());
    }

    #[test]
    fn a_scan_between_check_and_start_makes_the_request_stale() {
        // The request was checked at generation 0; a scan then ran (and finished) and replaced
        // the snapshot, so the checked groups no longer describe it.
        let shared = Shared::default();
        let slot = DeleteSlot::default();
        let (busy, checked_at) = busy_and_generation(&shared);
        assert!(!busy);
        let (generation, _, _) = crate::commands::scan::claim_scan_slot(&shared).unwrap();
        shared.lock().status.state = "completed".into();
        let e = slot.claim(&shared, checked_at, "r", 1).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        assert_eq!(e.message, MSG_STALE);
        assert!(!shared.lock().delete_running);
        assert!(!slot.lock().status.running);
        // Checked against the current generation, it starts.
        slot.claim(&shared, generation, "r", 1).unwrap();
        assert!(shared.lock().delete_running);
    }

    // ---- run-level tests: database first, CSV second --------------------------------

    use crate::state::DeleteStatus;
    use reporting::folder::{Fs as FolderFs, WriteProblem};

    /// A folder file system where nothing exists.
    struct FakeFolderFs;

    impl FolderFs for FakeFolderFs {
        fn is_dir(&self, _: &Path) -> bool {
            false
        }
        fn check_writable(&self, _: &Path) -> Result<(), WriteProblem> {
            Err(WriteProblem::Missing)
        }
    }

    /// Counts the calls that touch a file.
    struct Counting {
        touched: std::sync::atomic::AtomicUsize,
    }

    impl DeleteFs for Counting {
        fn same_size_and_mtime(&self, p: &Path, s: u64, m: i64) -> Result<bool, Missing> {
            Fake.same_size_and_mtime(p, s, m)
        }
        fn identity(&self, p: &Path) -> Option<FileIdentity> {
            Fake.identity(p)
        }
        fn bin_check(&self, p: &Path, s: u64) -> BinCheck {
            Fake.bin_check(p, s)
        }
        fn recycle(&self, p: &Path) -> RecycleOutcome {
            self.touched.fetch_add(1, Ordering::SeqCst);
            Fake.recycle(p)
        }
        fn delete_permanently(&self, p: &Path) -> PermanentOutcome {
            self.touched.fetch_add(1, Ordering::SeqCst);
            Fake.delete_permanently(p)
        }
    }

    struct Env {
        tmp: tempfile::TempDir,
        parent: PathBuf,
        lock: ReportLock,
    }

    impl Env {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let parent = tmp.path().join("SoleCopy Reports");
            Self {
                tmp,
                parent,
                lock: ReportLock::default(),
            }
        }

        fn ctx<'a>(&'a self, h: &'a StoreHandle, fs: &'a dyn FolderFs) -> Ctx<'a> {
            Ctx {
                store: h,
                fs,
                parent: &self.parent,
                org_label: "TRIAL VERSION",
            }
        }
    }

    fn id_of(h: &StoreHandle, name: &str) -> u64 {
        all_ids(h).iter().find(|f| f.2.ends_with(name)).unwrap().0
    }

    /// One delete run through the real `RunLog` and `execute`; returns how it ended and the
    /// final status.
    #[allow(clippy::too_many_arguments)]
    fn run_it(
        h: &StoreHandle,
        env: &Env,
        folder_fs: &dyn FolderFs,
        dfs: &dyn DeleteFs,
        req: &[u64],
        mode: Mode,
        confirmed: &[u64],
        prot: &ProtectionSet,
        run_id: &str,
    ) -> (RunEnd, DeleteStatus) {
        run_it_with(
            h,
            env,
            folder_fs,
            dfs,
            req,
            mode,
            confirmed,
            prot,
            run_id,
            &|_| true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_it_with(
        h: &StoreHandle,
        env: &Env,
        folder_fs: &dyn FolderFs,
        dfs: &dyn DeleteFs,
        req: &[u64],
        mode: Mode,
        confirmed: &[u64],
        prot: &ProtectionSet,
        run_id: &str,
        root_present: &dyn Fn(&str) -> bool,
    ) -> (RunEnd, DeleteStatus) {
        let loaded = load_groups(&h.lock(), req).unwrap();
        let (shared, slot) = (Shared::default(), DeleteSlot::default());
        let cancel = slot.claim(&shared, 0, run_id, req.len() as u64).unwrap();
        let confirmed: HashSet<u64> = confirmed.iter().copied().collect();
        let ctx = env.ctx(h, folder_fs);
        let log = RunLog::start(&ctx, &env.lock);
        let end = execute(
            &RunInput {
                run_id,
                req,
                mode,
                confirmed: &confirmed,
                groups: &loaded.groups,
                hashes: &loaded.hashes,
                protections: prot,
                fs: dfs,
                store: h,
                slot: &slot,
                cancel: &cancel,
                ctx: &ctx,
                lock: &env.lock,
                user: "me",
                pc: "pc",
                root_present,
            },
            log,
        );
        let status = slot.lock().status.clone();
        (end, status)
    }

    fn real() -> reporting::folder::RealFs {
        reporting::folder::RealFs
    }

    fn no_protections() -> ProtectionSet {
        ProtectionSet::from_entries(vec![])
    }

    fn csv_path(h: &StoreHandle) -> PathBuf {
        h.lock().scan_facts().unwrap().unwrap().log_path.unwrap()
    }

    fn csv_rows(path: &Path) -> Vec<Vec<String>> {
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
        csv::ReaderBuilder::new()
            .has_headers(false)
            .from_reader(&bytes[3..])
            .records()
            .map(|r| r.unwrap().iter().map(str::to_owned).collect())
            .collect()
    }

    fn four_groups() -> StoreHandle {
        store_with(vec![
            group(
                "h1",
                &[r"C:\d\a.txt", r"C:\d\b.txt", r"C:\d\c.txt", r"C:\d\d.txt"],
            ),
            group("h2", &[r"C:\e\x.txt", r"C:\e\y.txt"]),
            group("h3", &[r"C:\f\z.txt", r"C:\f\w.txt"]),
        ])
    }

    /// Removes a folder whose workbook is read-only.
    #[allow(clippy::permissions_set_readonly_false)] // Windows-only test cleanup
    fn remove_all(dir: &Path) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let mut p = e.metadata().unwrap().permissions();
            p.set_readonly(false);
            let _ = std::fs::set_permissions(e.path(), p);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn listing(dir: &Path) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(p) = stack.pop() {
            for e in std::fs::read_dir(&p).unwrap().flatten() {
                out.push(format!(
                    "{}:{}",
                    e.path().display(),
                    e.metadata().unwrap().len()
                ));
                if e.path().is_dir() {
                    stack.push(e.path());
                }
            }
        }
        out.sort();
        out
    }

    fn scan_for_discard() -> ScanResult {
        let g = group("h9", &[r"C:\n\a.txt", r"C:\n\b.txt"]);
        let t = domain::group_totals(std::slice::from_ref(&g));
        ScanResult {
            scan_id: "s2".into(),
            completed_at_utc: "2026-12-08T12:00:00Z".into(),
            scanned_roots: vec![PathBuf::from(r"C:\")],
            total_files_scanned: 2,
            total_groups: t.total_groups,
            extra_copies: t.extra_copies,
            extra_copies_bytes: t.extra_copies_bytes,
            trial_limited: false,
            groups: vec![g],
        }
    }

    #[test]
    fn run_updates_store_log_and_status_and_halts_cleanly() {
        let h = four_groups();
        let env = Env::new();
        let before = h.lock().summary().unwrap().unwrap();
        let req = [
            id_of(&h, "a.txt"),
            id_of(&h, "b.txt"),
            id_of(&h, "x.txt"),
            id_of(&h, "w.txt"),
        ];
        let loaded = load_groups(&h.lock(), &req).unwrap();
        check_groups(&req, &loaded.groups).unwrap();
        let (end, s) = run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &req,
            Mode::Recycle,
            &[],
            &no_protections(),
            "run1",
        );
        assert_eq!(end, RunEnd::HaltedUnexpectedPermanent);
        assert!(s.finished && !s.running && s.halted && !s.stopped);
        assert_eq!((s.done, s.recycled, s.deleted, s.skipped), (4, 2, 1, 1));
        assert!(!s.log_pending && s.log_message.is_none());
        let outcomes = s.outcomes.clone().unwrap();
        assert_eq!(outcomes.len(), 4);
        assert_eq!(outcomes[3].reason.as_deref(), Some("not_attempted"));
        assert!(outcomes[3].try_again);

        // a, b (recycled) and x (deleted by Windows) left the snapshot; w, never attempted,
        // stayed. Group 2 had two copies, so it is gone.
        let del = h.lock().deletions().unwrap();
        assert_eq!(
            del.iter().map(|d| d.result.as_str()).collect::<Vec<_>>(),
            ["recycled", "recycled", "deleted_permanently_by_windows"]
        );
        let after = h.lock().summary().unwrap().unwrap();
        assert_eq!(after.groups, before.groups - 1);
        assert_eq!(after.deleted_files, 3);
        let left = all_ids(&h);
        assert!(left.iter().any(|f| f.2.ends_with("w.txt")));
        assert!(!left
            .iter()
            .any(|f| f.2.ends_with("a.txt") || f.2.ends_with("x.txt")));

        // The database holds one row per requested file, skips included, and so does the CSV.
        let counts = h.lock().deletion_counts().unwrap();
        assert_eq!(
            (counts.recycled, counts.by_windows, counts.not_attempted),
            (2, 1, 1)
        );
        assert_eq!(counts.rows, 4);
        let path = csv_path(&h);
        assert_eq!(csv_rows(&path).len(), 5);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Deleted permanently by Windows"));
        assert!(text.contains("Stopped before this file"));
        let facts = h.lock().scan_facts().unwrap().unwrap();
        assert_eq!(facts.log_bytes, std::fs::metadata(&path).unwrap().len());
        assert_eq!(
            s.scan_folder.as_deref(),
            facts.report_dir.as_deref().and_then(Path::to_str)
        );
    }

    #[test]
    fn three_outcomes_three_rows_and_a_second_run_appends() {
        let h = four_groups();
        let env = Env::new();
        let (a, z, b) = (id_of(&h, "a.txt"), id_of(&h, "z.txt"), id_of(&h, "b.txt"));
        // z sits in a protected folder, so it is skipped.
        let prot = ProtectionSet::from_entries(vec![(
            PathBuf::from(r"C:\f"),
            core_engine::protections::ProtectionReason::Protected,
        )]);
        let (_, s1) = run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[a, z],
            Mode::Recycle,
            &[],
            &prot,
            "run1",
        );
        assert_eq!((s1.recycled, s1.skipped), (1, 1));
        let path = csv_path(&h);
        let first = std::fs::read(&path).unwrap();
        let created = std::fs::metadata(&path).unwrap().created().ok();

        let (_, s2) = run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[b],
            Mode::Permanent,
            &[b],
            &prot,
            "run2",
        );
        assert_eq!(s2.deleted, 1);
        let counts = h.lock().deletion_counts().unwrap();
        assert_eq!(
            (counts.recycled, counts.permanent, counts.skipped),
            (1, 1, 1)
        );
        let rows = csv_rows(&path);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[1][11], "run1");
        assert_eq!(rows[3][11], "run2");
        assert_eq!(rows[3][4], "Permanent");
        assert_eq!(rows[2][5], "Skipped");
        // Appended, not rewritten: the first bytes and the creation time are unchanged.
        let all = std::fs::read(&path).unwrap();
        assert!(all.starts_with(&first));
        assert_eq!(std::fs::metadata(&path).unwrap().created().ok(), created);
        let facts = h.lock().scan_facts().unwrap().unwrap();
        assert_eq!(facts.log_bytes, all.len() as u64);
        assert_eq!(facts.log_last_id, 3);
    }

    #[cfg(windows)]
    #[test]
    fn a_csv_open_in_excel_never_stops_a_run_and_is_caught_up_afterwards() {
        use std::os::windows::fs::OpenOptionsExt;
        let h = four_groups();
        let env = Env::new();
        let prot = no_protections();
        let (a, b, c) = (id_of(&h, "a.txt"), id_of(&h, "b.txt"), id_of(&h, "c.txt"));
        run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[a],
            Mode::Recycle,
            &[],
            &prot,
            "run1",
        );
        let path = csv_path(&h);
        let excel = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        let (end, s) = run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[b, c],
            Mode::Recycle,
            &[],
            &prot,
            "run2",
        );
        // The run completed and every row is in the database.
        assert_eq!(end, RunEnd::Finished);
        assert_eq!((s.done, s.recycled), (2, 2));
        assert!(!s.record_failed);
        assert!(s.log_pending);
        assert_eq!(
            s.log_message.as_deref(),
            Some(crate::deletion_log::MSG_LOCKED)
        );
        assert_eq!(h.lock().deletion_counts().unwrap().rows, 3);
        assert_eq!(csv_rows(&path).len(), 2);

        // Once Excel lets go, the CSV is caught up and equals the database.
        drop(excel);
        let rfs = real();
        let ctx = env.ctx(&h, &rfs);
        let g = env.lock.lock();
        assert_eq!(
            crate::deletion_log::sync_deletion_log(&ctx, &g),
            crate::deletion_log::LogStatus::Synced { recreated: false }
        );
        assert_eq!(csv_rows(&path).len(), 4);
        let rebuilt = env.tmp.path().join("rebuilt.csv");
        crate::deletion_log::rebuild(&rebuilt, &h).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            std::fs::read(&rebuilt).unwrap()
        );
    }

    #[test]
    fn b1_a_present_folder_gets_a_normal_append_and_no_message() {
        let h = four_groups();
        let env = Env::new();
        let prot = no_protections();
        let (a, b) = (id_of(&h, "a.txt"), id_of(&h, "b.txt"));
        run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[a],
            Mode::Recycle,
            &[],
            &prot,
            "run1",
        );
        let (_, s) = run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[b],
            Mode::Recycle,
            &[],
            &prot,
            "run2",
        );
        assert!(s.log_message.is_none() && !s.log_pending);
        assert_eq!(csv_rows(&csv_path(&h)).len(), 3);
    }

    #[test]
    fn b2_a_deleted_scan_folder_is_created_again_during_a_run() {
        let h = four_groups();
        let env = Env::new();
        let prot = no_protections();
        let (a, b) = (id_of(&h, "a.txt"), id_of(&h, "b.txt"));
        run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[a],
            Mode::Recycle,
            &[],
            &prot,
            "run1",
        );
        let dir = h.lock().scan_facts().unwrap().unwrap().report_dir.unwrap();
        remove_all(&dir);

        let (end, s) = run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[b],
            Mode::Recycle,
            &[],
            &prot,
            "run2",
        );
        assert_eq!(end, RunEnd::Finished);
        assert_eq!(s.recycled, 1);
        assert!(!s.log_pending);
        let msg = s.log_message.unwrap();
        assert!(msg.starts_with("The report folder was missing, so it was created again: "));
        assert!(msg.contains(&*dir.to_string_lossy()));
        // The same path again, the whole CSV from the database, and the workbook.
        assert!(dir.join("Scan result.xlsx").is_file());
        assert_eq!(csv_rows(&dir.join("Deletion log.csv")).len(), 3);
        assert_eq!(h.lock().deletion_counts().unwrap().rows, 2);
    }

    #[test]
    fn b3_an_unreachable_location_keeps_the_rows_and_never_fails_the_delete() {
        let h = four_groups();
        let env = Env::new();
        let prot = no_protections();
        let (a, b) = (id_of(&h, "a.txt"), id_of(&h, "b.txt"));
        run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[a],
            Mode::Recycle,
            &[],
            &prot,
            "run1",
        );
        let dir = h.lock().scan_facts().unwrap().unwrap().report_dir.unwrap();
        let before = listing(env.tmp.path());
        let (end, s) = run_it(
            &h,
            &env,
            &FakeFolderFs,
            &Fake,
            &[b],
            Mode::Recycle,
            &[],
            &prot,
            "run2",
        );
        assert_eq!(end, RunEnd::Finished);
        assert_eq!(s.recycled, 1);
        assert!(!s.record_failed && s.log_pending);
        assert_eq!(
            s.log_message.as_deref(),
            Some(crate::deletion_log::MSG_LATER)
        );
        assert_eq!(h.lock().deletion_counts().unwrap().rows, 2);
        // Nothing was written anywhere, in the scan folder or beside it.
        assert_eq!(listing(env.tmp.path()), before);
        assert!(dir.is_dir());
    }

    #[test]
    fn b3_at_the_next_scan_asks_and_each_way_out_works() {
        use crate::deletion_log::{sync_deletion_log, LogStatus};
        let h = four_groups();
        let env = Env::new();
        let prot = no_protections();
        let (a, b) = (id_of(&h, "a.txt"), id_of(&h, "b.txt"));
        run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[a, b],
            Mode::Recycle,
            &[],
            &prot,
            "run1",
        );
        let dir = h.lock().scan_facts().unwrap().unwrap().report_dir.unwrap();
        // A row the CSV has not seen yet.
        let extra = to_record(
            &FileOutcome {
                id: 0,
                group_id: 1,
                path: PathBuf::from(r"C:\d\c.txt"),
                size: 10,
                kept_path: None,
                result: FileResult::Skipped(Reason::InUse),
                os_code: None,
            },
            "h1",
            Mode::Recycle,
            "run1",
            "me",
            "pc",
        );
        h.lock().append_deletion(&extra).unwrap();

        // Reachable folder, out-of-date CSV: it is completed first, then the scan may start.
        let rfs = real();
        let ctx = env.ctx(&h, &rfs);
        {
            let g = env.lock.lock();
            assert_eq!(
                sync_deletion_log(&ctx, &g),
                LogStatus::Synced { recreated: false }
            );
            assert_eq!(csv_rows(&dir.join("Deletion log.csv")).len(), 4);
        }

        // Another row, and the location goes away: the gate answers `Unavailable` and
        // touches nothing (snapshot, rows, files).
        h.lock().append_deletion(&extra).unwrap();
        let rows_before = h.lock().deletion_counts().unwrap();
        let summary_before = h.lock().summary().unwrap();
        let on_disk = listing(env.tmp.path());
        let gone_ctx = env.ctx(&h, &FakeFolderFs);
        let status = {
            let g = env.lock.lock();
            sync_deletion_log(&gone_ctx, &g)
        };
        match &status {
            LogStatus::Unavailable(path, _) => {
                assert_eq!(path, &dir);
                let e = crate::commands::scan::deletion_log_unsaved(path, false);
                assert_eq!(e.code, ErrorCode::DeletionLogUnsaved);
                assert!(e.message.contains(&*dir.to_string_lossy()));
                assert!(e.message.contains("Choose another folder"));
                assert!(e.message.contains("without saving"));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(h.lock().deletion_counts().unwrap(), rows_before);
        assert_eq!(h.lock().summary().unwrap(), summary_before);
        assert_eq!(listing(env.tmp.path()), on_disk);

        // [Choose folder]: the CSV (every row) and the workbook land in the chosen folder.
        let chosen = env.tmp.path().join("chosen");
        std::fs::create_dir_all(&chosen).unwrap();
        // The chosen folder already has another scan's log: it is left alone.
        std::fs::write(chosen.join("Deletion log.csv"), b"older log").unwrap();
        let saved = {
            let g = env.lock.lock();
            crate::reports::save_scan_report_to(&ctx, &g, &chosen).unwrap()
        };
        assert_eq!(saved.dir.parent(), Some(chosen.as_path()));
        assert!(saved.dir.join("Scan result.xlsx").is_file());
        assert_eq!(csv_rows(&saved.dir.join("Deletion log.csv")).len(), 5);
        // The stored log is the file the PDF names.
        let facts = h.lock().scan_facts().unwrap().unwrap();
        assert_eq!(facts.log_path, Some(saved.dir.join("Deletion log.csv")));
        assert_eq!(
            std::fs::read(chosen.join("Deletion log.csv")).unwrap(),
            b"older log"
        );
        {
            // The old folder is still out of reach, but the log is saved in the new one.
            let g = env.lock.lock();
            assert_eq!(
                sync_deletion_log(&ctx, &g),
                LogStatus::Synced { recreated: false }
            );
        }
        // The scan can now replace the snapshot, and the log table starts empty.
        h.lock().replace_snapshot(&scan_for_discard()).unwrap();
        assert_eq!(h.lock().deletion_counts().unwrap().rows, 0);
    }

    #[test]
    fn start_without_saving_writes_nothing_to_disk() {
        let h = four_groups();
        let env = Env::new();
        let a = id_of(&h, "a.txt");
        run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[a],
            Mode::Recycle,
            &[],
            &no_protections(),
            "run1",
        );
        let before = listing(env.tmp.path());
        // "Start scan without saving": the gate is skipped and only a counts-only line is
        // written to the diagnostic log; the new snapshot clears the table.
        crate::events::deletion_log_discarded(h.lock().deletion_counts().unwrap().rows);
        h.lock().replace_snapshot(&scan_for_discard()).unwrap();
        assert_eq!(h.lock().deletion_counts().unwrap().rows, 0);
        assert_eq!(listing(env.tmp.path()), before);
    }

    #[test]
    fn a_failed_database_write_stops_the_run_after_that_file() {
        let dbdir = tempfile::tempdir().unwrap();
        let db = dbdir.path().join("snap.sqlite3");
        let groups = vec![group(
            "h1",
            &[r"C:\d\a.txt", r"C:\d\b.txt", r"C:\d\c.txt", r"C:\d\d.txt"],
        )];
        let t = domain::group_totals(&groups);
        let mut st = storage::Store::open(&db).unwrap();
        st.replace_snapshot(&ScanResult {
            scan_id: "s".into(),
            completed_at_utc: "2026-12-07T00:00:00Z".into(),
            scanned_roots: vec![PathBuf::from(r"C:\")],
            total_files_scanned: 4,
            total_groups: t.total_groups,
            extra_copies: t.extra_copies,
            extra_copies_bytes: t.extra_copies_bytes,
            trial_limited: false,
            groups,
        })
        .unwrap();
        let h = StoreHandle(Mutex::new(st));
        // Another connection makes every log insert fail.
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER boom BEFORE INSERT ON deletion \
                 BEGIN SELECT RAISE(ABORT, 'boom'); END;",
            )
            .unwrap();
        let env = Env::new();
        let req = [id_of(&h, "a.txt"), id_of(&h, "b.txt"), id_of(&h, "c.txt")];
        let counting = Counting {
            touched: std::sync::atomic::AtomicUsize::new(0),
        };
        let (end, s) = run_it(
            &h,
            &env,
            &real(),
            &counting,
            &req,
            Mode::Recycle,
            &[],
            &no_protections(),
            "run1",
        );
        assert_eq!(end, RunEnd::Stopped);
        assert!(s.record_failed && s.stopped);
        // Only the file whose row failed was touched; the rest were not attempted.
        assert_eq!(counting.touched.load(Ordering::SeqCst), 1);
        assert_eq!((s.recycled, s.skipped), (1, 2));
        assert_eq!(h.lock().deletion_counts().unwrap().rows, 0);
    }

    /// Raises the stop flag the first time a file is recycled, like a click on Stop.
    struct StopAfterFirst {
        cancel: std::sync::Mutex<Option<Arc<AtomicBool>>>,
        touched: std::sync::atomic::AtomicUsize,
    }

    impl DeleteFs for StopAfterFirst {
        fn same_size_and_mtime(&self, p: &Path, s: u64, m: i64) -> Result<bool, Missing> {
            Fake.same_size_and_mtime(p, s, m)
        }
        fn identity(&self, p: &Path) -> Option<FileIdentity> {
            Fake.identity(p)
        }
        fn bin_check(&self, p: &Path, s: u64) -> BinCheck {
            Fake.bin_check(p, s)
        }
        fn recycle(&self, p: &Path) -> RecycleOutcome {
            self.touched.fetch_add(1, Ordering::SeqCst);
            if let Some(c) = self.cancel.lock().unwrap().as_ref() {
                c.store(true, Ordering::Relaxed);
            }
            Fake.recycle(p)
        }
        fn delete_permanently(&self, p: &Path) -> PermanentOutcome {
            Fake.delete_permanently(p)
        }
    }

    #[test]
    fn stop_mid_run_logs_every_not_attempted_file_exactly_once() {
        let h = four_groups();
        let env = Env::new();
        let req = [
            id_of(&h, "a.txt"),
            id_of(&h, "b.txt"),
            id_of(&h, "c.txt"),
            id_of(&h, "y.txt"),
            id_of(&h, "w.txt"),
        ];
        let loaded = load_groups(&h.lock(), &req).unwrap();
        let (shared, slot) = (Shared::default(), DeleteSlot::default());
        let cancel = slot.claim(&shared, 0, "run1", req.len() as u64).unwrap();
        let fs = StopAfterFirst {
            cancel: std::sync::Mutex::new(Some(cancel.clone())),
            touched: std::sync::atomic::AtomicUsize::new(0),
        };
        let ffs = real();
        let ctx = env.ctx(&h, &ffs);
        let log = RunLog::start(&ctx, &env.lock);
        let confirmed = HashSet::new();
        let prot = no_protections();
        let end = execute(
            &RunInput {
                run_id: "run1",
                req: &req,
                mode: Mode::Recycle,
                confirmed: &confirmed,
                groups: &loaded.groups,
                hashes: &loaded.hashes,
                protections: &prot,
                fs: &fs,
                store: &h,
                slot: &slot,
                cancel: &cancel,
                ctx: &ctx,
                lock: &env.lock,
                user: "me",
                pc: "pc",
                root_present: &|_| true,
            },
            log,
        );
        let s = slot.lock().status.clone();
        assert_eq!(end, RunEnd::Stopped);
        assert!(s.stopped && s.finished && !s.record_failed && !s.log_pending);
        // Exactly one file was touched; the other four were not attempted.
        assert_eq!(fs.touched.load(Ordering::SeqCst), 1);
        assert_eq!((s.done, s.recycled, s.skipped), (5, 1, 4));
        let counts = h.lock().deletion_counts().unwrap();
        assert_eq!(
            (counts.rows, counts.recycled, counts.not_attempted),
            (5, 1, 4)
        );
        // Each tail file appears once in the CSV too.
        let rows = csv_rows(&csv_path(&h));
        assert_eq!(rows.len(), 6);
        let text = std::fs::read_to_string(csv_path(&h)).unwrap();
        assert_eq!(text.matches("Stopped before this file").count(), 4);
        for name in ["b.txt", "c.txt", "y.txt", "w.txt"] {
            let n = rows
                .iter()
                .filter(|r| r.iter().any(|c| c.ends_with(name)))
                .count();
            assert_eq!(n, 1, "{name}");
        }
    }

    #[test]
    fn permanent_mode_skips_unconfirmed_files() {
        let h = store_with(vec![group(
            "h",
            &[r"C:\d\a.txt", r"C:\d\b.txt", r"C:\d\c.txt"],
        )]);
        let env = Env::new();
        let files = all_ids(&h);
        let (a, b) = (files[0].0, files[1].0);
        let (_, s) = run_it(
            &h,
            &env,
            &real(),
            &Fake,
            &[a, b],
            Mode::Permanent,
            &[a],
            &no_protections(),
            "r",
        );
        assert_eq!((s.deleted, s.skipped), (1, 1));
        let del = h.lock().deletions().unwrap();
        assert_eq!(del.len(), 1);
        assert_eq!(
            (del[0].method.as_str(), del[0].result.as_str()),
            ("permanent", "deleted")
        );
        // The unconfirmed file is in the log as skipped, with its own reason.
        let counts = h.lock().deletion_counts().unwrap();
        assert_eq!(
            (counts.permanent, counts.skipped, counts.not_attempted),
            (1, 1, 0)
        );
        let text = std::fs::read_to_string(csv_path(&h)).unwrap();
        assert!(text.contains("Not confirmed"));
        assert!(!text.contains("Stopped before this file"));
    }

    /// `Fake`, except that one file is missing and one has changed since the scan.
    struct MissingFs {
        missing: &'static str,
        changed: &'static str,
    }

    impl DeleteFs for MissingFs {
        fn same_size_and_mtime(&self, p: &Path, s: u64, m: i64) -> Result<bool, Missing> {
            if !self.missing.is_empty() && p.to_string_lossy().ends_with(self.missing) {
                Err(Missing)
            } else if !self.changed.is_empty() && p.ends_with(self.changed) {
                Ok(false)
            } else {
                Fake.same_size_and_mtime(p, s, m)
            }
        }
        fn identity(&self, p: &Path) -> Option<FileIdentity> {
            Fake.identity(p)
        }
        fn bin_check(&self, p: &Path, s: u64) -> BinCheck {
            Fake.bin_check(p, s)
        }
        fn recycle(&self, p: &Path) -> RecycleOutcome {
            Fake.recycle(p)
        }
        fn delete_permanently(&self, p: &Path) -> PermanentOutcome {
            Fake.delete_permanently(p)
        }
    }

    fn missing_store() -> StoreHandle {
        store_with(vec![
            group("h1", &[r"C:\d\a.txt", r"C:\d\b.txt", r"C:\d\c.txt"]),
            group("h2", &[r"C:\e\d1.txt", r"C:\e\e1.txt", r"C:\e\f1.txt"]),
            group("h3", &[r"C:\f\m.txt", r"C:\f\n.txt"]),
        ])
    }

    fn page(h: &StoreHandle) -> domain::GroupPage {
        h.lock()
            .query_groups(&domain::GroupQuery {
                source: domain::ResultSource::Current,
                search: String::new(),
                extensions: vec![],
                categories: vec![],
                drives: vec![],
                modified: Default::default(),
                sort: Default::default(),
                offset: 0,
                limit: 100,
            })
            .unwrap()
    }

    #[test]
    fn missing_file_leaves_the_results_in_a_three_copy_group() {
        let h = missing_store();
        let env = Env::new();
        let before = h.lock().summary().unwrap().unwrap();
        let facts_before = h.lock().scan_facts().unwrap().unwrap();
        let original = h.lock().load_scan_result_at_scan().unwrap();
        let (a, d1) = (id_of(&h, "a.txt"), id_of(&h, "d1.txt"));
        let fs = MissingFs {
            missing: "a.txt",
            changed: "",
        };
        let (_, s) = run_it(
            &h,
            &env,
            &real(),
            &fs,
            &[a, d1],
            Mode::Recycle,
            &[],
            &no_protections(),
            "run1",
        );
        assert_eq!((s.recycled, s.skipped), (1, 1));
        assert!(!all_ids(&h).iter().any(|f| f.0 == a || f.0 == d1));
        let p = page(&h);
        let copies: Vec<u64> = p.groups.iter().map(|g| g.copies).collect();
        assert_eq!(copies, [2, 2, 2]);
        assert_eq!(p.total_matching, 3);
        let after = h.lock().summary().unwrap().unwrap();
        assert_eq!(after.extra_copies, before.extra_copies - 2);
        assert!(after.extra_bytes < before.extra_bytes);
        // Only the recycled file counts as deleted.
        assert_eq!(after.deleted_files, 1);
        let counts = h.lock().deletion_counts().unwrap();
        assert_eq!((counts.recycled, counts.skipped, counts.rows), (1, 1, 2));
        // The log keeps the missing file as skipped / missing, in the database and the CSV.
        // (`deletions()` lists only files that are gone, so the skip shows in the counts.)
        let rows = csv_rows(&csv_path(&h));
        assert_eq!(rows.len(), 3);
        let skipped = rows
            .iter()
            .find(|r| r.iter().any(|c| c.ends_with("a.txt")))
            .unwrap();
        assert!(skipped.iter().any(|c| c == "Skipped"));
        assert!(skipped
            .iter()
            .any(|c| c == "Moved or deleted since the scan"));

        // The scan's own record is untouched.
        let facts = h.lock().scan_facts().unwrap().unwrap();
        assert_eq!(
            (
                facts.found_groups,
                facts.found_extra_copies,
                facts.found_extra_bytes
            ),
            (
                facts_before.found_groups,
                facts_before.found_extra_copies,
                facts_before.found_extra_bytes
            )
        );
        assert_eq!(h.lock().load_scan_result_at_scan().unwrap(), original);
    }

    #[test]
    fn missing_file_in_a_two_copy_group_removes_the_group() {
        let h = missing_store();
        let env = Env::new();
        let before = h.lock().summary().unwrap().unwrap();
        let m = id_of(&h, "m.txt");
        let counting = Counting {
            touched: std::sync::atomic::AtomicUsize::new(0),
        };
        struct OneMissing<'a>(&'a Counting);
        impl DeleteFs for OneMissing<'_> {
            fn same_size_and_mtime(&self, p: &Path, s: u64, mt: i64) -> Result<bool, Missing> {
                if p.ends_with("m.txt") {
                    Err(Missing)
                } else {
                    self.0.same_size_and_mtime(p, s, mt)
                }
            }
            fn identity(&self, p: &Path) -> Option<FileIdentity> {
                self.0.identity(p)
            }
            fn bin_check(&self, p: &Path, s: u64) -> BinCheck {
                self.0.bin_check(p, s)
            }
            fn recycle(&self, p: &Path) -> RecycleOutcome {
                self.0.recycle(p)
            }
            fn delete_permanently(&self, p: &Path) -> PermanentOutcome {
                self.0.delete_permanently(p)
            }
        }
        run_it(
            &h,
            &env,
            &real(),
            &OneMissing(&counting),
            &[m],
            Mode::Recycle,
            &[],
            &no_protections(),
            "run1",
        );
        let p = page(&h);
        assert_eq!(p.total_matching, 2);
        assert!(!all_ids(&h).iter().any(|f| f.2.ends_with("n.txt")));
        assert_eq!(
            h.lock().summary().unwrap().unwrap().groups,
            before.groups - 1
        );
        // The other copy was never touched.
        assert_eq!(counting.touched.load(Ordering::SeqCst), 0);
        assert_eq!(h.lock().summary().unwrap().unwrap().deleted_files, 0);
    }

    #[test]
    fn missing_file_on_an_unreachable_root_stays() {
        let h = missing_store();
        let env = Env::new();
        let a = id_of(&h, "a.txt");
        let fs = MissingFs {
            missing: "a.txt",
            changed: "",
        };
        run_it_with(
            &h,
            &env,
            &real(),
            &fs,
            &[a],
            Mode::Recycle,
            &[],
            &no_protections(),
            "run1",
            &|_| false,
        );
        assert!(all_ids(&h).iter().any(|f| f.0 == a));
        assert_eq!(page(&h).groups.iter().map(|g| g.copies).max(), Some(3));
        // The log row is still written.
        let counts = h.lock().deletion_counts().unwrap();
        assert_eq!((counts.skipped, counts.rows), (1, 1));
    }

    #[test]
    fn missing_probe_runs_once_per_unreachable_root() {
        let h = missing_store();
        let env = Env::new();
        let (a, b) = (id_of(&h, "a.txt"), id_of(&h, "b.txt"));
        let fs = MissingFs {
            missing: ".txt",
            changed: "",
        };
        let calls = std::cell::RefCell::new(Vec::<String>::new());
        let probe = |r: &str| {
            calls.borrow_mut().push(r.to_owned());
            false
        };
        run_it_with(
            &h,
            &env,
            &real(),
            &fs,
            &[a, b],
            Mode::Recycle,
            &[],
            &no_protections(),
            "run1",
            &probe,
        );
        assert_eq!(*calls.borrow(), ["C:"]);
        assert!(all_ids(&h).iter().any(|f| f.0 == a));
        assert!(all_ids(&h).iter().any(|f| f.0 == b));
    }

    #[test]
    fn reachable_root_is_probed_for_every_missing_file() {
        let h = missing_store();
        let env = Env::new();
        let (a, b) = (id_of(&h, "a.txt"), id_of(&h, "b.txt"));
        let fs = MissingFs {
            missing: ".txt",
            changed: "",
        };
        let calls = std::cell::RefCell::new(Vec::<String>::new());
        let probe = |r: &str| {
            calls.borrow_mut().push(r.to_owned());
            true
        };
        run_it_with(
            &h,
            &env,
            &real(),
            &fs,
            &[a, b],
            Mode::Recycle,
            &[],
            &no_protections(),
            "run1",
            &probe,
        );
        assert_eq!(*calls.borrow(), ["C:", "C:"]);
        assert!(!all_ids(&h).iter().any(|f| f.0 == a || f.0 == b));
    }

    #[test]
    fn a_root_that_drops_mid_run_keeps_later_missing_rows() {
        let h = missing_store();
        let env = Env::new();
        let (a, b, d1) = (id_of(&h, "a.txt"), id_of(&h, "b.txt"), id_of(&h, "d1.txt"));
        let fs = MissingFs {
            missing: ".txt",
            changed: "",
        };
        let calls = std::cell::Cell::new(0);
        let probe = |_: &str| {
            calls.set(calls.get() + 1);
            calls.get() == 1
        };
        run_it_with(
            &h,
            &env,
            &real(),
            &fs,
            &[a, b, d1],
            Mode::Recycle,
            &[],
            &no_protections(),
            "run1",
            &probe,
        );
        // a was missing while the root was reachable; b and d1 after it dropped.
        // The unreachable result is cached, so there is no third probe.
        assert_eq!(calls.get(), 2);
        let ids: Vec<u64> = all_ids(&h).iter().map(|f| f.0).collect();
        assert!(!ids.contains(&a));
        assert!(ids.contains(&b) && ids.contains(&d1));
    }

    /// `Fake`, except that the delete call itself fails with the given codes.
    struct FailingFs {
        hr: i32,
        code: u32,
    }

    impl DeleteFs for FailingFs {
        fn same_size_and_mtime(&self, p: &Path, s: u64, m: i64) -> Result<bool, Missing> {
            Fake.same_size_and_mtime(p, s, m)
        }
        fn identity(&self, p: &Path) -> Option<FileIdentity> {
            Fake.identity(p)
        }
        fn bin_check(&self, p: &Path, s: u64) -> BinCheck {
            Fake.bin_check(p, s)
        }
        fn recycle(&self, _: &Path) -> RecycleOutcome {
            RecycleOutcome::Failed { hr: self.hr }
        }
        fn delete_permanently(&self, _: &Path) -> PermanentOutcome {
            PermanentOutcome::Failed { code: self.code }
        }
    }

    #[test]
    fn missing_reported_by_the_delete_call_keeps_the_row() {
        for mode in [Mode::Recycle, Mode::Permanent] {
            let h = missing_store();
            let env = Env::new();
            let a = id_of(&h, "a.txt");
            let fs = FailingFs {
                hr: 0x8007_0002_u32 as i32,
                code: 2,
            };
            let (_, s) = run_it_with(
                &h,
                &env,
                &real(),
                &fs,
                &[a],
                mode,
                &[a],
                &no_protections(),
                "run1",
                &|_| true,
            );
            assert_eq!((s.skipped, s.deleted, s.recycled), (1, 0, 0));
            assert!(all_ids(&h).iter().any(|f| f.0 == a));
        }
    }

    #[test]
    fn missing_and_reachable_probes_the_right_root() {
        let missing = |p: &str| FileOutcome {
            id: 1,
            group_id: 1,
            path: PathBuf::from(p),
            size: 1,
            kept_path: None,
            result: FileResult::Skipped(Reason::Missing),
            os_code: None,
        };
        for (path, root) in [
            (r"\\?\UNC\srv\sh\f", r"\\srv\sh"),
            (r"\\?\D:\f", "D:"),
            (r"\\srv\sh\f", r"\\srv\sh"),
        ] {
            let seen = std::cell::RefCell::new(Vec::<String>::new());
            let ok = missing_and_reachable(&missing(path), &mut HashMap::new(), &|r| {
                seen.borrow_mut().push(r.to_owned());
                true
            });
            assert!(ok, "{path}");
            assert_eq!(*seen.borrow(), [root], "{path}");
        }
        // A Missing with an OS code came from the delete call: never removed, never probed.
        let mut from_call = missing(r"C:\f");
        from_call.os_code = Some(2);
        assert!(!missing_and_reachable(
            &from_call,
            &mut HashMap::new(),
            &|_| panic!("probed")
        ));
    }

    #[test]
    fn other_skip_reasons_stay_in_the_results() {
        let h = missing_store();
        let env = Env::new();
        let (a, d1, m) = (id_of(&h, "a.txt"), id_of(&h, "d1.txt"), id_of(&h, "m.txt"));
        // a changed since the scan, d1 is protected, m is not confirmed (permanent mode).
        let prot = ProtectionSet::from_entries(vec![(
            PathBuf::from(r"C:\e"),
            core_engine::protections::ProtectionReason::Protected,
        )]);
        let fs = MissingFs {
            missing: "",
            changed: "a.txt",
        };
        let (_, s) = run_it(
            &h,
            &env,
            &real(),
            &fs,
            &[a, d1, m],
            Mode::Permanent,
            &[],
            &prot,
            "run1",
        );
        assert_eq!((s.deleted, s.recycled, s.skipped), (0, 0, 3));
        let ids: Vec<u64> = all_ids(&h).iter().map(|f| f.0).collect();
        assert!(ids.contains(&a) && ids.contains(&d1) && ids.contains(&m));
    }

    #[test]
    fn platform_probe_needs_an_existing_root() {
        // A drive letter with nothing behind it (found at run time); no network is touched.
        let unused = ('D'..='Z')
            .rev()
            .map(|c| format!("{c}:"))
            .find(|d| !Path::new(&format!("{d}\\")).exists())
            .expect("an unused drive letter");
        assert!(!platform_root_present(&unused));
        assert!(!missing_and_reachable(
            &FileOutcome {
                id: 1,
                group_id: 1,
                path: PathBuf::from("relative.txt"),
                size: 1,
                kept_path: None,
                result: FileResult::Skipped(Reason::Missing),
                os_code: None,
            },
            &mut HashMap::new(),
            &|_| true,
        ));
    }

    #[test]
    fn records_keep_skips_and_codes() {
        let skipped = FileOutcome {
            id: 1,
            group_id: 1,
            path: PathBuf::from(r"C:\a"),
            size: 1,
            kept_path: None,
            result: FileResult::Skipped(Reason::InUse),
            os_code: Some(i64::from(0x8027_0027_u32 as i32)),
        };
        let r = to_record(&skipped, "h", Mode::Permanent, "run", "u", "p");
        assert!(!r.is_gone());
        assert_eq!(
            (r.result.as_str(), r.method.as_str(), r.reason.as_str()),
            ("skipped", "permanent", "in_use")
        );
        assert_eq!(r.os_code, "0x80270027");
        let mut stopped = skipped.clone();
        stopped.result = FileResult::Skipped(Reason::NotAttempted);
        assert_eq!(
            to_record(&stopped, "h", Mode::Recycle, "run", "u", "p").result,
            "not_attempted"
        );
        let mut gone = skipped;
        gone.result = FileResult::Recycled;
        let r = to_record(&gone, "h", Mode::Recycle, "run", "u", "p");
        assert!(r.is_gone());
        assert_eq!((r.method.as_str(), r.reason.as_str()), ("recycle", ""));
        assert_eq!(r.run_id, "run");
        assert_eq!(r.at_local.len(), 19);
    }

    #[test]
    fn real_fs_without_a_session_never_recycles() {
        let fs = RealFs { session: None };
        assert!(matches!(
            fs.recycle(Path::new(r"C:\nope.txt")),
            RecycleOutcome::Failed { .. }
        ));
    }

    /// A real file in a unique temp folder, deleted permanently through the whole stack.
    #[cfg(windows)]
    #[test]
    fn permanent_delete_of_a_real_temp_file() {
        use std::time::UNIX_EPOCH;
        let dir = std::env::temp_dir().join(format!("solecopy-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
        std::fs::write(&a, b"same").unwrap();
        std::fs::write(&b, b"same").unwrap();
        let mtime = |p: &Path| {
            std::fs::metadata(p)
                .unwrap()
                .modified()
                .unwrap()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64
        };
        let mk = |p: &Path| DuplicateFile {
            path: p.to_path_buf(),
            file_name: p.file_name().unwrap().to_string_lossy().into_owned(),
            extension: "txt".into(),
            size_bytes: 4,
            modified_timestamp: Some(mtime(p)),
            modified_nanos: None,
        };
        let h = store_with(vec![DuplicateGroup::new("hh", 4, vec![mk(&a), mk(&b)])]);
        let env = Env::new();
        let files = all_ids(&h);
        let victim = files.iter().find(|f| f.2 == a).unwrap().0;
        // Protections of the temp folder's own volume are not needed: the set is empty.
        let (_, s) = run_it(
            &h,
            &env,
            &real(),
            &RealFs { session: None },
            &[victim],
            Mode::Permanent,
            &[victim],
            &no_protections(),
            "r",
        );
        assert!(!a.exists());
        assert!(b.exists());
        assert_eq!(s.deleted, 1);
        assert_eq!(csv_rows(&csv_path(&h)).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Dev timing (D3): 1,000 real temp files deleted permanently with a file-backed store,
    /// so every log row is a real committed transaction. Run with
    /// `-- --ignored --nocapture delete_1000_files_timing`.
    #[cfg(windows)]
    #[test]
    #[ignore = "timing test, run explicitly"]
    fn delete_1000_files_timing() {
        use std::time::UNIX_EPOCH;
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("files");
        std::fs::create_dir_all(&data).unwrap();
        let mtime = |p: &Path| {
            std::fs::metadata(p)
                .unwrap()
                .modified()
                .unwrap()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64
        };
        let keep = data.join("keep.bin");
        std::fs::write(&keep, b"same").unwrap();
        let mut files = vec![keep.clone()];
        for i in 0..1000 {
            let p = data.join(format!("dup{i}.bin"));
            std::fs::write(&p, b"same").unwrap();
            files.push(p);
        }
        let mk = |p: &PathBuf| DuplicateFile {
            path: p.clone(),
            file_name: p.file_name().unwrap().to_string_lossy().into_owned(),
            extension: "bin".into(),
            size_bytes: 4,
            modified_timestamp: Some(mtime(p)),
            modified_nanos: None,
        };
        let g = DuplicateGroup::new("hh", 4, files.iter().map(mk).collect());
        let t = domain::group_totals(std::slice::from_ref(&g));
        let mut st = storage::Store::open(&tmp.path().join("snap.sqlite3")).unwrap();
        st.replace_snapshot(&ScanResult {
            scan_id: "s".into(),
            completed_at_utc: "2026-12-07T00:00:00Z".into(),
            scanned_roots: vec![data.clone()],
            total_files_scanned: 1001,
            total_groups: t.total_groups,
            extra_copies: t.extra_copies,
            extra_copies_bytes: t.extra_copies_bytes,
            trial_limited: false,
            groups: vec![g],
        })
        .unwrap();
        let h = StoreHandle(Mutex::new(st));
        let env = Env::new();
        let ids: Vec<u64> = h
            .lock()
            .group_files(&[1])
            .unwrap()
            .into_iter()
            .filter(|d| d.path != keep)
            .map(|d| d.id)
            .collect();
        assert_eq!(ids.len(), 1000);
        let started = Instant::now();
        let (_, s) = run_it(
            &h,
            &env,
            &real(),
            &RealFs { session: None },
            &ids,
            Mode::Permanent,
            &ids,
            &no_protections(),
            "timing",
        );
        let took = started.elapsed();
        println!(
            "DELETE_1000 deleted={} time={took:?} per_file={:.2}ms",
            s.deleted,
            took.as_secs_f64()
        );
        assert_eq!(s.deleted, 1000);
        assert_eq!(csv_rows(&csv_path(&h)).len(), 1001);
    }
}
