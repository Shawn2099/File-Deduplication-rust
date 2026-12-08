//! Storage errors. Messages are for logs; the app shows its own friendly text.

use rusqlite::ErrorCode;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// The database was written by a newer version of the app. It is left untouched.
    #[error("database schema version {found} is newer than supported version {supported}")]
    NewerSchema { found: i64, supported: i64 },
    /// There is no stored scan to update.
    #[error("there is no stored scan")]
    NoSnapshot,
    /// Filling the search columns of an older database failed. Rolled back; never corruption.
    #[error("search column backfill failed: {0}")]
    Backfill(String),
    /// The integrity check failed or the file is not a database.
    #[error("database is corrupt: {0}")]
    Corrupt(String),
}

impl StorageError {
    /// True when the error means the file itself is damaged (as opposed to a transient
    /// problem such as a locked or read-only file).
    pub(crate) fn is_corruption(&self) -> bool {
        match self {
            Self::Corrupt(_) => true,
            Self::Sqlite(rusqlite::Error::SqliteFailure(e, _)) => {
                matches!(e.code, ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
            }
            _ => false,
        }
    }
}
