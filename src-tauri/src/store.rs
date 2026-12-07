//! The SQLite snapshot store as Tauri state: opened once at startup, shared behind a mutex.

use crate::error::{ErrorCode, IpcError, IpcResult};
use crate::state::{data_dir, last_scan_file};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use storage::{LegacyImport, OpenOutcome, Store};
use tauri::{AppHandle, Manager};

pub const DB_FILE_NAME: &str = "snapshot.sqlite3";

/// Set at startup when a corrupt snapshot database was set aside; read once by `get_app_state`.
static SNAPSHOT_RECOVERED: AtomicBool = AtomicBool::new(false);

/// True once after the snapshot database was found corrupt and replaced, then false again.
pub fn take_snapshot_recovered() -> bool {
    SNAPSHOT_RECOVERED.swap(false, Ordering::SeqCst)
}

/// Set at startup when the database could not be opened and results live in memory only.
/// Not one-shot: the UI shows a persistent warning while it is true.
static PERSISTENCE_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// True when scan results cannot be saved to disk in this session.
pub fn persistence_unavailable() -> bool {
    PERSISTENCE_UNAVAILABLE.load(Ordering::SeqCst)
}

pub struct StoreHandle(pub Mutex<Store>);

impl StoreHandle {
    /// Locks the store; a poisoned lock (a panic in another command) is still usable because
    /// every write is a single transaction.
    pub fn lock(&self) -> MutexGuard<'_, Store> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// True when the database file was corrupt at startup and an empty one replaced it.
    pub fn recovered_from_corruption(&self) -> bool {
        self.lock().open_outcome() == OpenOutcome::RecoveredFromCorruption
    }
}

/// Opens `<local app data>/snapshot.sqlite3`, imports the prototype's `last_scan.json` if the store
/// is empty, and manages the handle. If the file cannot be used at all the app still starts
/// with an in-memory store (no persistence) rather than failing to launch.
pub fn init(app: &AppHandle) -> Result<(), IpcError> {
    let opened = data_dir(app).and_then(|dir| {
        Store::open(&dir.join(DB_FILE_NAME)).map_err(|e| {
            tracing::warn!("snapshot store open failed: {e}");
            IpcError::from_code(ErrorCode::Internal)
        })
    });
    let store = match opened {
        Ok(mut store) => {
            // The prototype's last_scan.json is only imported into a real, persistent store.
            if let Ok(legacy) = last_scan_file(app) {
                match store.import_legacy_json(&legacy) {
                    Ok(LegacyImport::Imported) => {
                        tracing::info!("imported previous scan from last_scan.json")
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!("legacy scan import failed: {e}"),
                }
            }
            store
        }
        Err(_) => {
            tracing::warn!("snapshot store unavailable, using memory only");
            PERSISTENCE_UNAVAILABLE.store(true, Ordering::SeqCst);
            Store::open_in_memory().map_err(|e| {
                tracing::warn!("in-memory snapshot store failed: {e}");
                IpcError::from_code(ErrorCode::Internal)
            })?
        }
    };
    if store.open_outcome() == OpenOutcome::RecoveredFromCorruption {
        SNAPSHOT_RECOVERED.store(true, Ordering::SeqCst);
    }
    app.manage(StoreHandle(Mutex::new(store)));
    Ok(())
}

/// The stored path for a file id from `query_groups`; `missing` when the id is unknown (for
/// example the snapshot was replaced since the UI loaded the page).
pub fn file_path(app: &AppHandle, id: u64) -> IpcResult<PathBuf> {
    let handle = app.state::<StoreHandle>();
    let found = handle.lock().file_path(id);
    match found {
        Ok(Some(path)) => Ok(path),
        Ok(None) => Err(ErrorCode::Missing.into()),
        Err(e) => {
            tracing::warn!("file path lookup failed: {e}");
            Err(IpcError::from_code(ErrorCode::Internal))
        }
    }
}

/// Runs `work` against the store on the blocking pool (SQLite calls never run on the async
/// executor). Storage errors are logged and reported as a friendly internal error.
pub async fn with_store<T, F>(app: AppHandle, work: F) -> IpcResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Store) -> Result<T, storage::StorageError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let handle = app.state::<StoreHandle>();
        let store = handle.lock();
        work(&store).map_err(|e| {
            tracing::warn!("snapshot query failed: {e}");
            IpcError::from_code(ErrorCode::Internal)
        })
    })
    .await
    .map_err(|_| IpcError::from_code(ErrorCode::Internal))?
}
