//! Scan folder helpers: the folder name, claiming a free folder, free file names and the
//! checks of whether a folder can be written to or has gone missing. Pure `std::fs`; the
//! `Fs` trait lets the missing / unreachable cases be tested without a real unplugged drive.

use std::io;
use std::path::{Path, PathBuf};
use time::OffsetDateTime;

/// Name of the probe file `check_writable` creates and removes.
const PROBE_NAME: &str = ".clearvault-write-test";
/// ` (2)` ... ` (99)` are tried when a scan folder name is taken.
const MAX_SUFFIX: u32 = 99;

/// `"Scan YYYY-MM-DD HHMM"` from a local time (24-hour, year first so names sort).
pub fn scan_folder_name(local: OffsetDateTime) -> String {
    format!(
        "Scan {:04}-{:02}-{:02} {:02}{:02}",
        local.year(),
        local.month() as u8,
        local.day(),
        local.hour(),
        local.minute()
    )
}

/// Creates `parent` (and its parents) if needed, then claims the folder `name` inside it. If
/// the name is taken, ` (2)`, ` (3)` ... ` (99)` are tried. `create_dir` fails when the
/// folder exists, so the claim is atomic and an existing folder is never reused.
pub fn claim_scan_folder(parent: &Path, name: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(parent)?;
    for n in 1..=MAX_SUFFIX {
        let candidate = if n == 1 {
            parent.join(name)
        } else {
            parent.join(format!("{name} ({n})"))
        };
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free scan folder name",
    ))
}

/// The first free name of `stem.ext`, `stem (2).ext`, `stem (3).ext` ... in `dir`.
pub fn unique_file(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2u32..)
        .map(|n| dir.join(format!("{stem} ({n}).{ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Why a folder cannot be written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteProblem {
    /// Access was refused (read-only folder, no permission).
    ReadOnly,
    /// The folder does not exist.
    Missing,
    /// Anything else, with the OS error code (0 when there is none).
    Other(i32),
}

impl WriteProblem {
    fn from_io(e: &io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::PermissionDenied => Self::ReadOnly,
            io::ErrorKind::NotFound => Self::Missing,
            _ => Self::Other(e.raw_os_error().unwrap_or(0)),
        }
    }
}

/// Proves `dir` can be written to: creates `.clearvault-write-test` with `create_new` and
/// removes it again.
pub fn check_writable(dir: &Path) -> Result<(), WriteProblem> {
    let probe = dir.join(PROBE_NAME);
    // A probe left by a crash would make `create_new` fail.
    let _ = std::fs::remove_file(&probe);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(|e| WriteProblem::from_io(&e))?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// The two file system questions `folder_state` asks, so tests can answer them.
pub trait Fs {
    fn is_dir(&self, path: &Path) -> bool;
    fn check_writable(&self, dir: &Path) -> Result<(), WriteProblem>;
}

/// The real file system.
pub struct RealFs;

impl Fs for RealFs {
    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }
    fn check_writable(&self, dir: &Path) -> Result<(), WriteProblem> {
        check_writable(dir)
    }
}

/// What `folder_state` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderState {
    /// The folder is there (a OneDrive online-only placeholder counts).
    Present,
    /// The folder is gone but its nearest existing parent is on the same drive or share and
    /// can be written to: it can be created again.
    MissingReachable,
    /// The location cannot be reached or written to: drive unplugged, network down, no
    /// permission. The text says why, in plain words.
    Unreachable(String),
}

/// Decides whether the scan folder `dir` is present, can be created again, or is out of reach.
pub fn folder_state(fs: &dyn Fs, dir: &Path) -> FolderState {
    if fs.is_dir(dir) {
        return FolderState::Present;
    }
    let Some(ancestor) = dir.ancestors().skip(1).find(|a| fs.is_dir(a)) else {
        return FolderState::Unreachable("the drive or network location is not available".into());
    };
    match fs.check_writable(ancestor) {
        Ok(()) => FolderState::MissingReachable,
        Err(WriteProblem::ReadOnly) => {
            FolderState::Unreachable("Windows does not allow saving in that location".into())
        }
        Err(WriteProblem::Missing) => {
            FolderState::Unreachable("the drive or network location is not available".into())
        }
        Err(WriteProblem::Other(code)) => {
            FolderState::Unreachable(format!("that location cannot be written to (code {code})"))
        }
    }
}
