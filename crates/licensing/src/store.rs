//! Where the trial count and the licence live.
//!
//! * `<dir>\trial.cvs`: the trial count, last-seen time and an HMAC over them.
//! * a mirror of the same text in the registry (`HKCU\Software\ClearVaultCA`).
//! * `<dir>\licence.cvl`: the signed activation response, exactly as issued. It is verified
//!   with the public key on every load, so it needs no HMAC, mirror or clock.
//!
//! The trial data is a deterrent only: the HMAC secret is inside the program. Rules (fail
//! closed): bad HMAC, bad JSON, or a mirror without a file means "trial used up"; a clock that
//! moved back by more than a day means the same. Neither file nor mirror means a fresh trial.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const TRIAL_FILE: &str = "trial.cvs";
pub const LICENCE_FILE: &str = "licence.cvl";
/// A clock this far behind the last time seen counts as tampering.
pub const ROLLBACK_TOLERANCE_SECS: i64 = 24 * 60 * 60;
/// `last_seen` is only rewritten when it moved forward by at least this much.
const LAST_SEEN_STEP_SECS: i64 = 60 * 60;

const SECRET: &[u8] = b"clearvault-ca/trial-state/v1/6f1d0c77a3b94e52";

/// A second copy of the trial text outside the data folder.
pub trait Mirror: Send + Sync {
    fn read(&self) -> Option<String>;
    fn write(&self, text: &str) -> bool;
}

/// The real mirror: a value under `HKCU\Software\ClearVaultCA`.
pub struct RegistryMirror;

#[cfg(windows)]
impl Mirror for RegistryMirror {
    fn read(&self) -> Option<String> {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\ClearVaultCA")
            .ok()?
            .get_value::<String, _>("TrialState")
            .ok()
    }

    fn write(&self, text: &str) -> bool {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(r"Software\ClearVaultCA")
            .and_then(|(key, _)| key.set_value("TrialState", &text))
            .is_ok()
    }
}

#[cfg(not(windows))]
impl Mirror for RegistryMirror {
    fn read(&self) -> Option<String> {
        None
    }
    fn write(&self, _: &str) -> bool {
        true
    }
}

/// In-memory mirror for tests.
#[derive(Default)]
pub struct MemoryMirror(pub Mutex<Option<String>>);

impl Mirror for MemoryMirror {
    fn read(&self) -> Option<String> {
        self.0.lock().ok()?.clone()
    }
    fn write(&self, text: &str) -> bool {
        match self.0.lock() {
            Ok(mut g) => {
                *g = Some(text.to_string());
                true
            }
            Err(_) => false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
struct Body {
    v: u8,
    scans_used: u8,
    last_seen: i64,
}

#[derive(Serialize, Deserialize)]
struct Signed {
    #[serde(flatten)]
    body: Body,
    mac: String,
}

/// What the stored trial data says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrialRead {
    pub scans_used: u8,
    /// Data was missing, damaged or the clock went back: the trial counts as used up.
    pub tampered: bool,
}

pub struct TrialStore {
    dir: PathBuf,
    mirror: Box<dyn Mirror>,
    allowed: u8,
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let ipad: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    let opad: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    let mut inner = Sha256::new();
    inner.update(&ipad);
    inner.update(msg);
    let mut outer = Sha256::new();
    outer.update(&opad);
    outer.update(inner.finalize());
    outer.finalize().into()
}

fn mac_of(body: &Body) -> String {
    let msg = format!("CVT{}|{}|{}", body.v, body.scans_used, body.last_seen);
    hex::encode(hmac_sha256(SECRET, msg.as_bytes()))
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn encode(body: Body) -> String {
    let signed = Signed {
        body,
        mac: mac_of(&body),
    };
    serde_json::to_string(&signed).unwrap_or_default()
}

fn decode(text: &str) -> Option<Body> {
    let signed: Signed = serde_json::from_str(text.trim()).ok()?;
    (signed.body.v == 1 && constant_time_eq(&signed.mac, &mac_of(&signed.body)))
        .then_some(signed.body)
}

/// Writes `<file>.tmp`, syncs it, then renames it over the target.
pub fn write_atomic(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = file.with_file_name(name);
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        // A target marked read-only would make the rename fail and freeze the trial count.
        if let Ok(meta) = std::fs::metadata(file) {
            let mut perms = meta.permissions();
            if perms.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                perms.set_readonly(false);
                let _ = std::fs::set_permissions(file, perms);
            }
        }
        std::fs::rename(&tmp, file)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

enum FileRead {
    Missing,
    Bad,
    Ok(Body),
}

impl TrialStore {
    pub fn new(dir: PathBuf, mirror: Box<dyn Mirror>, allowed: u8) -> Self {
        Self {
            dir,
            mirror,
            allowed,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file(&self) -> PathBuf {
        self.dir.join(TRIAL_FILE)
    }

    fn read_file(&self) -> FileRead {
        match std::fs::read_to_string(self.file()) {
            Ok(text) => decode(&text).map_or(FileRead::Bad, FileRead::Ok),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => FileRead::Missing,
            Err(e) => {
                tracing::warn!("trial state unreadable: {e}");
                FileRead::Bad
            }
        }
    }

    fn save(&self, body: Body) {
        let text = encode(body);
        if let Err(e) = write_atomic(&self.file(), text.as_bytes()) {
            // No file: no mirror either, or the next launch would read the pair as tampering.
            tracing::warn!("could not save the trial state: {e}");
            return;
        }
        if !self.mirror.write(&text) {
            tracing::warn!("could not save the trial mirror");
        }
    }

    fn exhausted(&self, now: i64) -> Body {
        Body {
            v: 1,
            scans_used: self.allowed,
            last_seen: now,
        }
    }

    /// Reads the trial state at time `now` (unix seconds), repairing what can be repaired.
    pub fn load(&self, now: i64) -> TrialRead {
        let file = self.read_file();
        let mirror_text = self.mirror.read();
        let mirror = mirror_text.as_deref().map(decode);

        let tampered_state = |this: &Self| {
            this.save(this.exhausted(now));
            TrialRead {
                scans_used: this.allowed,
                tampered: true,
            }
        };

        let body = match (file, mirror) {
            // First run: nothing anywhere.
            (FileRead::Missing, None) => {
                let fresh = Body {
                    v: 1,
                    scans_used: 0,
                    last_seen: now,
                };
                self.save(fresh);
                return TrialRead {
                    scans_used: 0,
                    tampered: false,
                };
            }
            (FileRead::Ok(f), None) => f, // another Windows user: no mirror yet, recreated below
            (FileRead::Ok(f), Some(Some(m))) => Body {
                scans_used: f.scans_used.max(m.scans_used),
                last_seen: f.last_seen.max(m.last_seen),
                v: 1,
            },
            // File gone or damaged, mirror gone or damaged: all fail closed.
            _ => return tampered_state(self),
        };

        if now < body.last_seen - ROLLBACK_TOLERANCE_SECS {
            return tampered_state(self);
        }
        let mut next = body;
        if now >= body.last_seen + LAST_SEEN_STEP_SECS {
            // A clock more than a day ahead is not trusted: `last_seen` stays put, so a run
            // with a wrong future date cannot lock the trial once the clock is fixed.
            if now <= body.last_seen + ROLLBACK_TOLERANCE_SECS {
                next.last_seen = now;
            }
        }
        // Write back when something moved or the two copies differ.
        if next != body || mirror_text.is_none() || mirror_text.as_deref() != Some(&encode(body)) {
            self.save(next);
        }
        TrialRead {
            scans_used: next.scans_used.min(self.allowed),
            tampered: false,
        }
    }

    /// Stores a new count (and refreshes `last_seen`).
    /// True when the saved trial count can be updated. If it cannot (file locked by
    /// permissions, folder replaced), the trial must fail closed: a count that cannot be saved
    /// would reset on every start.
    pub fn writable(&self) -> bool {
        let file = self.file();
        if let Ok(meta) = std::fs::metadata(&file) {
            if meta.permissions().readonly() {
                let mut perms = meta.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                perms.set_readonly(false);
                if std::fs::set_permissions(&file, perms).is_err() {
                    return false;
                }
            }
        }
        std::fs::OpenOptions::new().append(true).open(&file).is_ok()
    }

    pub fn store_count(&self, scans_used: u8, now: i64) {
        let prior = match self.read_file() {
            FileRead::Ok(b) => b.last_seen,
            _ => now,
        };
        self.save(Body {
            v: 1,
            scans_used: scans_used.min(self.allowed),
            last_seen: if now <= prior + ROLLBACK_TOLERANCE_SECS {
                now.max(prior)
            } else {
                prior
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct SharedMirror(Arc<MemoryMirror>);
    impl Mirror for SharedMirror {
        fn read(&self) -> Option<String> {
            self.0.read()
        }
        fn write(&self, t: &str) -> bool {
            self.0.write(t)
        }
    }

    fn setup(name: &str) -> (TrialStore, Arc<MemoryMirror>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("cv-trial-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mirror = Arc::new(MemoryMirror::default());
        let store = TrialStore::new(dir.clone(), Box::new(SharedMirror(mirror.clone())), 2);
        (store, mirror, dir)
    }

    const T0: i64 = 1_800_000_000;

    #[test]
    fn hmac_matches_the_rfc_4231_vector() {
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            hex::encode(mac),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn first_run_is_a_fresh_trial_and_survives_restart() {
        let (store, _m, dir) = setup("fresh");
        assert_eq!(
            store.load(T0),
            TrialRead {
                scans_used: 0,
                tampered: false
            }
        );
        store.store_count(1, T0 + 5);
        assert_eq!(store.load(T0 + 10).scans_used, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn deleted_file_with_mirror_present_counts_as_used() {
        let (store, _m, dir) = setup("nofile");
        store.load(T0);
        std::fs::remove_file(dir.join(TRIAL_FILE)).unwrap();
        let r = store.load(T0 + 10);
        assert!(r.tampered);
        assert_eq!(r.scans_used, 2);
        // And it stays used.
        assert_eq!(store.load(T0 + 20).scans_used, 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn edited_or_corrupt_file_counts_as_used() {
        for (name, edit) in [("edited", 0), ("garbage", 1), ("empty", 2)] {
            let (store, _m, dir) = setup(name);
            store.store_count(1, T0);
            let path = dir.join(TRIAL_FILE);
            let text = std::fs::read_to_string(&path).unwrap();
            let bad = match edit {
                0 => text.replace("\"scans_used\":1", "\"scans_used\":0"),
                1 => "{ not json".to_string(),
                _ => String::new(),
            };
            assert_ne!(bad, text);
            std::fs::write(&path, bad).unwrap();
            let r = store.load(T0 + 10);
            assert!(r.tampered, "{name}");
            assert_eq!(r.scans_used, 2, "{name}");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_damaged_mirror_counts_as_used() {
        let (store, mirror, dir) = setup("badmirror");
        store.load(T0);
        mirror.write("junk");
        assert!(store.load(T0 + 10).tampered);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn file_without_mirror_is_fine_and_recreates_the_mirror() {
        let (store, mirror, dir) = setup("nomirror");
        store.store_count(1, T0);
        *mirror.0.lock().unwrap() = None;
        let r = store.load(T0 + 10);
        assert_eq!((r.scans_used, r.tampered), (1, false));
        assert!(mirror.read().is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_higher_count_of_file_and_mirror_wins() {
        let (store, mirror, dir) = setup("max");
        store.store_count(1, T0);
        let saved = mirror.read().unwrap();
        store.store_count(2, T0 + 5);
        // The mirror is rolled back to the older (valid) text; the file still says 2.
        mirror.write(&saved);
        assert_eq!(store.load(T0 + 10).scans_used, 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn clock_rollback_over_a_day_counts_as_used() {
        let (store, _m, dir) = setup("rollback");
        store.load(T0);
        store.load(T0 + 86400); // time moves on a day at a time: last_seen advances
        store.load(T0 + 2 * 86400);
        let r = store.load(T0); // two days back
        assert!(r.tampered);
        assert_eq!(r.scans_used, 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unwritable_data_folder_leaves_no_mirror() {
        let (store, mirror, dir) = setup("nowrite");
        // A file where the folder should be: the file write fails.
        std::fs::write(&dir, b"x").unwrap();
        assert!(!store.load(T0).tampered);
        assert!(mirror.read().is_none());
        store.store_count(1, T0);
        assert!(mirror.read().is_none());
        assert!(
            !store.writable(),
            "a trial count that cannot be saved must not look usable"
        );
        let _ = std::fs::remove_file(dir);
    }

    #[test]
    fn read_only_trial_file_cannot_freeze_the_count() {
        let (store, _m, dir) = setup("readonly");
        store.load(T0);
        let file = dir.join(TRIAL_FILE);
        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&file, perms).unwrap();
        store.store_count(1, T0 + 10);
        assert_eq!(store.load(T0 + 20).scans_used, 1);
        assert!(store.writable());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn one_run_with_a_future_clock_does_not_lock_the_trial() {
        let (store, _m, dir) = setup("future");
        store.load(T0);
        let year = 365 * 86400;
        assert!(!store.load(T0 + year).tampered);
        store.store_count(1, T0 + year);
        let r = store.load(T0 + 3600); // clock fixed
        assert!(!r.tampered);
        assert_eq!(r.scans_used, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn small_clock_changes_are_tolerated() {
        let (store, _m, dir) = setup("tolerance");
        store.load(T0 + 7200);
        let r = store.load(T0 + 7200 - 3600); // one hour back (time zone, DST, drift)
        assert!(!r.tampered);
        let _ = std::fs::remove_dir_all(dir);
    }
}
