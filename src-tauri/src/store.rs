//! The SQLite snapshot store as Tauri state: opened once at startup, shared behind a mutex.

use crate::error::{ErrorCode, IpcError, IpcResult};
use crate::state::{data_dir, last_scan_file};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use storage::{LegacyImport, OpenOutcome, Store};
use tauri::{AppHandle, Manager};

pub const DB_FILE_NAME: &str = "snapshot.sqlite3";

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

/// Opens `<app data>/snapshot.sqlite3`, imports the prototype's `last_scan.json` if the store
/// is empty, and manages the handle. If the file cannot be used at all the app still starts
/// with an in-memory store (no persistence) rather than failing to launch.
pub fn init(app: &AppHandle) -> Result<(), IpcError> {
    let store = match data_dir(app).and_then(|dir| {
        Store::open(&dir.join(DB_FILE_NAME)).map_err(|e| IpcError::internal(e.to_string()))
    }) {
        Ok(store) => store,
        Err(e) => {
            eprintln!("snapshot store unavailable, using memory only: {e}");
            Store::open_in_memory().map_err(|e| IpcError::internal(e.to_string()))?
        }
    };
    let mut store = store;
    if let Ok(legacy) = last_scan_file(app) {
        match store.import_legacy_json(&legacy) {
            Ok(LegacyImport::Imported) => eprintln!("imported previous scan from last_scan.json"),
            Ok(_) => {}
            Err(e) => eprintln!("legacy scan import failed: {e}"),
        }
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
        Err(e) => Err(IpcError::internal(e.to_string())),
    }
}
