//! Delete commands (delete plan chunk 7). The UI sends file ids and a mode, never paths.
//! Every decision is made by `core_engine::delete`; this module wires it to the snapshot
//! store, the protections, the Windows wrapper and the deletion record.
//!
//! A delete runs on its own `std::thread` (COM needs a single-threaded apartment for the
//! Recycle Bin). The store lock is held only while a batch of finished files is removed from
//! the snapshot, never across a file operation.

use crate::deletion_record::{records_dir, RecordWriter};
use crate::error::{ErrorCode, IpcError, IpcResult, MSG_INTERNAL, MSG_PROTECTIONS_UNCONFIRMED};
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
    "ClearVault CA could not confirm which folders are protected, so nothing was deleted.";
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
                path: d.path,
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
        .name("clearvault-delete".into())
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
            // The record is created only once the run can really start (no empty record for a
            // run that never began), and before the first file is touched.
            let (user, pc) = platform::delete::account_names();
            let writer = match records_dir()
                .ok_or(())
                .and_then(|d| RecordWriter::create(&d, &user, &pc).map_err(|_| ()))
            {
                Ok(w) => w,
                Err(()) => {
                    guard.abort();
                    let _ = tx.send(Err(ErrorCode::RecordUnavailable.into()));
                    return;
                }
            };
            crate::events::delete_started(req.len(), mode == DeleteMode::Recycle);
            let _ = tx.send(Ok(()));
            let store = thread_app.state::<StoreHandle>();
            let slot = thread_app.state::<DeleteSlot>();
            let fs = RealFs {
                session: session.as_ref(),
            };
            let mut writer = writer;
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
                },
                &mut writer,
            );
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

/// The snapshot row and record for a file that is really gone, `None` for a skipped one.
fn store_record(o: &FileOutcome, hash: &str) -> Option<DeletionRecord> {
    let (method, result) = match o.result {
        FileResult::Recycled => ("recycle", "recycled"),
        FileResult::DeletedPermanently => ("permanent", "deleted"),
        FileResult::DeletedPermanentlyByWindows => ("recycle", "deleted_permanently_by_windows"),
        FileResult::GoneUnconfirmed => ("recycle", "deleted_unconfirmed"),
        FileResult::Skipped(_) => return None,
    };
    Some(DeletionRecord {
        at_utc: utc_now(),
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
        ..Default::default()
    })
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

/// Takes a batch of finished files out of the snapshot. A failed batch stays pending and is
/// tried again with the next one; the deletion record holds the truth either way.
fn flush(store: &StoreHandle, run_id: &str, ids: &mut Vec<u64>, recs: &mut Vec<DeletionRecord>) {
    if ids.is_empty() {
        return;
    }
    let done = store.lock().remove_files(run_id, ids, recs);
    match done {
        Ok(()) => {
            ids.clear();
            recs.clear();
        }
        Err(e) => tracing::warn!("delete store update failed: {e}"),
    }
}

/// Runs the delete and keeps the slot, the record and the snapshot up to date. Returns how it
/// ended. Everything touching a file goes through `inp.fs`.
pub fn execute(inp: &RunInput, record: &mut RecordWriter) -> RunEnd {
    let mut pending_ids: Vec<u64> = Vec::new();
    let mut pending_recs: Vec<DeletionRecord> = Vec::new();
    let mut record_ok = true;
    let mut written: usize = 0;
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
            let mut record_failed = false;
            written += 1;
            let write = |record: &mut RecordWriter| {
                record.write(&o, hash, inp.mode)?;
                if written.is_multiple_of(STORE_BATCH) {
                    record.sync()?;
                }
                Ok::<(), std::io::Error>(())
            };
            if record_ok && write(record).is_err() {
                // The record is the user's proof: stop after this file.
                record_ok = false;
                record_failed = true;
                inp.cancel.store(true, Ordering::Relaxed);
            }
            if let Some(r) = store_record(&o, hash) {
                pending_ids.push(o.id);
                pending_recs.push(r);
                if pending_ids.len() >= STORE_BATCH {
                    flush(inp.store, inp.run_id, &mut pending_ids, &mut pending_recs);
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
    flush(inp.store, inp.run_id, &mut pending_ids, &mut pending_recs);
    if record_ok {
        let _ = record.sync();
    }
    let mut d = inp.slot.lock();
    d.status.running = false;
    d.status.finished = true;
    d.status.halted = end == RunEnd::HaltedUnexpectedPermanent;
    d.status.stopped = end == RunEnd::Stopped;
    d.status.outcomes = Some(std::mem::take(&mut d.outcomes));
    crate::events::delete_finished(&d.status);
    end
}

// ---------------------------------------------------------------------------
// delete_status / cancel_delete / open_deletion_records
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

#[tauri::command(async)]
pub fn open_deletion_records() -> IpcResult<()> {
    let fail = || IpcError::internal("Could not open the deletion records folder.");
    let dir = records_dir().ok_or_else(fail)?;
    std::fs::create_dir_all(&dir).map_err(|_| fail())?;
    platform::shell::open(&dir).map_err(|_| fail())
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

    #[test]
    fn run_updates_store_record_and_status_and_halts_cleanly() {
        let h = store_with(vec![
            group(
                "h1",
                &[r"C:\d\a.txt", r"C:\d\b.txt", r"C:\d\c.txt", r"C:\d\d.txt"],
            ),
            group("h2", &[r"C:\e\x.txt", r"C:\e\y.txt"]),
            group("h3", &[r"C:\f\z.txt", r"C:\f\w.txt"]),
        ]);
        let before = h.lock().summary().unwrap().unwrap();
        let files = all_ids(&h);
        let id = |name: &str| files.iter().find(|f| f.2.ends_with(name)).unwrap().0;
        // Group order is by group id; within a group by path.
        let req = [id("a.txt"), id("b.txt"), id("x.txt"), id("w.txt")];
        let loaded = load_groups(&h.lock(), &req).unwrap();
        check_groups(&req, &loaded.groups).unwrap();

        let dir = std::env::temp_dir().join(format!("clearvault-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut rec = RecordWriter::create(&dir, "u", "pc").unwrap();
        let shared = Shared::default();
        let slot = DeleteSlot::default();
        let cancel = slot.claim(&shared, 0, "run1", req.len() as u64).unwrap();
        let prot = ProtectionSet::from_entries(vec![]);
        let confirmed = HashSet::new();
        let end = execute(
            &RunInput {
                run_id: "run1",
                req: &req,
                mode: Mode::Recycle,
                confirmed: &confirmed,
                groups: &loaded.groups,
                hashes: &loaded.hashes,
                protections: &prot,
                fs: &Fake,
                store: &h,
                slot: &slot,
                cancel: &cancel,
            },
            &mut rec,
        );
        assert_eq!(end, RunEnd::HaltedUnexpectedPermanent);

        let s = slot.lock().status.clone();
        assert!(s.finished && !s.running && s.halted && !s.stopped);
        assert_eq!((s.done, s.recycled, s.deleted, s.skipped), (4, 2, 1, 1));
        let outcomes = s.outcomes.unwrap();
        assert_eq!(outcomes.len(), 4);
        assert_eq!(outcomes[3].reason.as_deref(), Some("not_attempted"));
        assert!(outcomes[3].try_again);

        // a, b (recycled) and x (deleted by Windows) left the snapshot and were recorded; the
        // file that was never attempted (w) stayed. Group 2 had two copies, so it is gone.
        let del = h.lock().deletions().unwrap();
        assert_eq!(del.len(), 3);
        assert!(del
            .iter()
            .all(|d| d.hash.starts_with('h') || d.hash.is_empty()));
        assert_eq!(
            del.iter().map(|d| d.result.as_str()).collect::<Vec<_>>(),
            ["recycled", "recycled", "deleted_permanently_by_windows"]
        );
        let after = h.lock().summary().unwrap().unwrap();
        assert_eq!(after.groups, before.groups - 1);
        assert_eq!(after.deleted_files, 3);
        let left = all_ids(&h);
        assert!(left.iter().any(|f| f.0 == id("w.txt")));
        assert!(!left
            .iter()
            .any(|f| f.0 == id("a.txt") || f.0 == id("x.txt")));

        // One CSV row per requested file, skips included.
        let text = std::fs::read_to_string(rec.path()).unwrap();
        assert_eq!(text.trim_start_matches('\u{feff}').lines().count(), 5);
        assert!(text.contains("Deleted permanently by Windows"));
        assert!(text.contains("Stopped before this file"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn permanent_mode_skips_unconfirmed_files() {
        let h = store_with(vec![group(
            "h",
            &[r"C:\d\a.txt", r"C:\d\b.txt", r"C:\d\c.txt"],
        )]);
        let files = all_ids(&h);
        let (a, b) = (files[0].0, files[1].0);
        let req = [a, b];
        let loaded = load_groups(&h.lock(), &req).unwrap();
        let dir = std::env::temp_dir().join(format!("clearvault-perm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut rec = RecordWriter::create(&dir, "u", "pc").unwrap();
        let (shared, slot) = (Shared::default(), DeleteSlot::default());
        let cancel = slot.claim(&shared, 0, "r", 2).unwrap();
        let prot = ProtectionSet::from_entries(vec![]);
        let confirmed: HashSet<u64> = [a].into_iter().collect();
        execute(
            &RunInput {
                run_id: "r",
                req: &req,
                mode: Mode::Permanent,
                confirmed: &confirmed,
                groups: &loaded.groups,
                hashes: &loaded.hashes,
                protections: &prot,
                fs: &Fake,
                store: &h,
                slot: &slot,
                cancel: &cancel,
            },
            &mut rec,
        );
        let s = slot.lock().status.clone();
        assert_eq!((s.deleted, s.skipped), (1, 1));
        let del = h.lock().deletions().unwrap();
        assert_eq!(del.len(), 1);
        assert_eq!(
            (del[0].method.as_str(), del[0].result.as_str()),
            ("permanent", "deleted")
        );
        let text = std::fs::read_to_string(rec.path()).unwrap();
        assert!(text.contains("Not confirmed"));
        assert!(!text.contains("Stopped before this file"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_deleted_outcomes_reach_the_store() {
        for r in [
            FileResult::Skipped(Reason::InUse),
            FileResult::Skipped(Reason::NotAttempted),
        ] {
            let o = FileOutcome {
                id: 1,
                group_id: 1,
                path: PathBuf::from(r"C:\a"),
                size: 1,
                kept_path: None,
                result: r,
                os_code: None,
            };
            assert!(store_record(&o, "h").is_none());
        }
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
        let dir = std::env::temp_dir().join(format!("clearvault-real-{}", std::process::id()));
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
        let files = all_ids(&h);
        let victim = files.iter().find(|f| f.2 == a).unwrap().0;
        let loaded = load_groups(&h.lock(), &[victim]).unwrap();
        let mut rec = RecordWriter::create(&dir.join("rec"), "u", "pc").unwrap();
        let (shared, slot) = (Shared::default(), DeleteSlot::default());
        let cancel = slot.claim(&shared, 0, "r", 1).unwrap();
        // Protections of the temp folder's own volume are not needed: the set is empty.
        let prot = ProtectionSet::from_entries(vec![]);
        let confirmed: HashSet<u64> = [victim].into_iter().collect();
        execute(
            &RunInput {
                run_id: "r",
                req: &[victim],
                mode: Mode::Permanent,
                confirmed: &confirmed,
                groups: &loaded.groups,
                hashes: &loaded.hashes,
                protections: &prot,
                fs: &RealFs { session: None },
                store: &h,
                slot: &slot,
                cancel: &cancel,
            },
            &mut rec,
        );
        assert!(!a.exists());
        assert!(b.exists());
        assert_eq!(slot.lock().status.deleted, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
