//! Test kit for ClearVault CA (dev-dependency only, never shipped).
//!
//! A [`Fixture`] builds a file tree in a fresh temp directory and records a SHA-256
//! manifest (content hash, size and modified time of every file it wrote). After a scan,
//! [`Fixture::verify_unchanged`] proves the scan changed nothing. Fixtures never touch the
//! developer's real files and delete themselves when dropped.
#![allow(clippy::unwrap_used, clippy::expect_used)] // test/dev code only

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;
use tempfile::TempDir;

/// What was recorded for one fixture file when it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestEntry {
    /// Lower-case hex SHA-256 of the content.
    pub sha256: String,
    pub size: u64,
    pub modified: SystemTime,
}

/// A difference found by [`Fixture::verify_unchanged`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Difference {
    Missing(PathBuf),
    ContentChanged(PathBuf),
    SizeChanged(PathBuf),
    ModifiedTimeChanged(PathBuf),
    /// A file exists on disk that the fixture never wrote.
    Unexpected(PathBuf),
}

/// A temp directory with files written through it and a manifest of what it wrote.
#[derive(Debug)]
pub struct Fixture {
    dir: TempDir,
    manifest: BTreeMap<PathBuf, ManifestEntry>,
}

impl Fixture {
    /// Creates an empty fixture in a new temp directory.
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            dir: tempfile::Builder::new()
                .prefix("clearvault_fixture_")
                .tempdir()?,
            manifest: BTreeMap::new(),
        })
    }

    /// The fixture's root folder.
    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    /// The absolute path of `relative` inside the fixture.
    pub fn path(&self, relative: impl AsRef<Path>) -> PathBuf {
        self.root().join(relative)
    }

    /// Writes a file (creating parent folders) and records it in the manifest.
    /// `relative` must stay inside the fixture. Returns the file's absolute path.
    pub fn write(
        &mut self,
        relative: impl AsRef<Path>,
        contents: impl AsRef<[u8]>,
    ) -> io::Result<PathBuf> {
        let relative = relative.as_ref();
        if relative.is_absolute()
            || relative.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::Prefix(_) | Component::RootDir
                )
            })
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "fixture paths must be relative and stay inside the fixture",
            ));
        }
        let full = self.root().join(relative);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&full, contents.as_ref())?;
        let entry = describe(&full)?;
        self.manifest.insert(relative.to_path_buf(), entry);
        Ok(full)
    }

    /// The recorded manifest, keyed by path relative to the fixture root.
    pub fn manifest(&self) -> &BTreeMap<PathBuf, ManifestEntry> {
        &self.manifest
    }

    /// Compares the folder with the manifest: every recorded file must still exist with
    /// the same content, size and modified time, and no other file may exist.
    pub fn verify_unchanged(&self) -> Result<(), Vec<Difference>> {
        let mut differences = Vec::new();
        for (relative, expected) in &self.manifest {
            let full = self.root().join(relative);
            match describe(&full) {
                Err(_) => differences.push(Difference::Missing(relative.clone())),
                Ok(actual) => {
                    if actual.size != expected.size {
                        differences.push(Difference::SizeChanged(relative.clone()));
                    } else if actual.sha256 != expected.sha256 {
                        differences.push(Difference::ContentChanged(relative.clone()));
                    }
                    if actual.modified != expected.modified {
                        differences.push(Difference::ModifiedTimeChanged(relative.clone()));
                    }
                }
            }
        }
        let mut on_disk = Vec::new();
        collect_files(self.root(), &mut on_disk);
        for full in on_disk {
            if let Ok(relative) = full.strip_prefix(self.root()) {
                if !self.manifest.contains_key(relative) {
                    differences.push(Difference::Unexpected(relative.to_path_buf()));
                }
            }
        }
        if differences.is_empty() {
            Ok(())
        } else {
            Err(differences)
        }
    }
}

fn describe(path: &Path) -> io::Result<ManifestEntry> {
    let bytes = fs::read(path)?;
    let meta = fs::metadata(path)?;
    Ok(ManifestEntry {
        sha256: hex(&Sha256::digest(&bytes)),
        size: meta.len(),
        modified: meta.modified()?,
    })
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(t) if t.is_dir() => collect_files(&path, out),
            Ok(t) if t.is_file() => out.push(path),
            _ => {}
        }
    }
}

/// Creates a directory junction `link` pointing at `target` (`mklink /J`, no admin needed).
/// The junction is not recorded in any manifest. Windows only.
#[cfg(windows)]
pub fn make_junction(link: &Path, target: &Path) -> io::Result<()> {
    let out = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link.to_string_lossy().replace('/', "\\"))
        .arg(target.to_string_lossy().replace('/', "\\"))
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(
            String::from_utf8_lossy(&out.stdout).into_owned(),
        ))
    }
}

/// A `subst` drive letter pointing at a folder, removed again on drop. Windows only.
#[cfg(windows)]
#[derive(Debug)]
pub struct Subst {
    letter: char,
}

#[cfg(windows)]
impl Subst {
    /// Maps the highest free drive letter to `target`; `None` when no letter is free or
    /// `subst` fails (callers skip their test then).
    pub fn new(target: &Path) -> Option<Self> {
        for letter in ('F'..='Z').rev() {
            if Path::new(&format!("{letter}:\\")).exists() {
                continue;
            }
            let ok = std::process::Command::new("subst")
                .arg(format!("{letter}:"))
                .arg(target)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            if ok {
                return Some(Self { letter });
            }
        }
        None
    }

    /// The drive root, such as `Z:\`.
    pub fn root(&self) -> PathBuf {
        PathBuf::from(format!("{}:\\", self.letter))
    }
}

#[cfg(windows)]
impl Drop for Subst {
    fn drop(&mut self) {
        let _ = std::process::Command::new("subst")
            .arg(format!("{}:", self.letter))
            .arg("/D")
            .output();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_files_and_records_a_manifest() {
        let mut fx = Fixture::new().unwrap();
        let p = fx.write("a/b/hello.txt", b"hello").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"hello");
        let entry = &fx.manifest()[Path::new("a/b/hello.txt")];
        assert_eq!(entry.size, 5);
        assert_eq!(
            entry.sha256,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    #[test]
    fn supports_unicode_names() {
        let mut fx = Fixture::new().unwrap();
        fx.write("\u{0d2e}\u{0d32}\u{0d2f}\u{0d3e}\u{0d33}\u{0d02}/\u{0939}\u{093f}\u{0928}\u{094d}\u{0926}\u{0940}.txt", "x")
            .unwrap();
        assert!(fx.verify_unchanged().is_ok());
    }

    #[test]
    fn verify_passes_when_nothing_changed() {
        let mut fx = Fixture::new().unwrap();
        fx.write("one.txt", "1").unwrap();
        fx.write("dir/two.txt", "22").unwrap();
        assert_eq!(fx.verify_unchanged(), Ok(()));
    }

    #[test]
    fn verify_detects_changes_deletions_and_extra_files() {
        let mut fx = Fixture::new().unwrap();
        fx.write("same_size.txt", "aaaa").unwrap();
        fx.write("longer.txt", "bb").unwrap();
        fx.write("gone.txt", "c").unwrap();
        fs::write(fx.path("same_size.txt"), "bbbb").unwrap();
        fs::write(fx.path("longer.txt"), "bbb").unwrap();
        fs::remove_file(fx.path("gone.txt")).unwrap();
        fs::write(fx.path("extra.txt"), "z").unwrap();

        let diffs = fx.verify_unchanged().unwrap_err();
        assert!(diffs.contains(&Difference::ContentChanged("same_size.txt".into())));
        assert!(diffs.contains(&Difference::SizeChanged("longer.txt".into())));
        assert!(diffs.contains(&Difference::Missing("gone.txt".into())));
        assert!(diffs.contains(&Difference::Unexpected("extra.txt".into())));
    }

    #[test]
    fn verify_detects_modified_time_only_change() {
        let mut fx = Fixture::new().unwrap();
        let p = fx.write("t.txt", "same").unwrap();
        let file = fs::OpenOptions::new().write(true).open(&p).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
        drop(file);
        let diffs = fx.verify_unchanged().unwrap_err();
        assert_eq!(diffs, vec![Difference::ModifiedTimeChanged("t.txt".into())]);
    }

    #[test]
    fn rejects_paths_outside_the_fixture() {
        let mut fx = Fixture::new().unwrap();
        assert!(fx.write("../escape.txt", "x").is_err());
        assert!(fx.write(std::env::temp_dir().join("abs.txt"), "x").is_err());
    }

    #[test]
    fn temp_dir_is_removed_on_drop() {
        let root = {
            let mut fx = Fixture::new().unwrap();
            fx.write("a.txt", "a").unwrap();
            fx.root().to_path_buf()
        };
        assert!(!root.exists());
    }
}
