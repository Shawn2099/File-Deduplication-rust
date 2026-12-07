//! Optional diagnostic log. Off by default: while off nothing is written and no `.log` file is
//! created (the file is opened on the first line written while on). Every line passes through
//! `panic::redact`, so logs never hold file names or paths even when logging is on.
//! Daily files `clearvault.<date>.log` in the logs folder; the newest 7 are kept.

use crate::panic::{logs_dir, redact};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::fmt::MakeWriter;

const KEEP_DAYS: usize = 7;

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Turns logging on or off at run time (start-up and Settings save).
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::SeqCst);
}

struct SinkInner {
    dir: PathBuf,
    enabled: &'static AtomicBool,
    file: Mutex<Option<RollingFileAppender>>,
}

/// Writer that opens the rolling file lazily and redacts everything it writes.
#[derive(Clone)]
struct Sink(Arc<SinkInner>);

impl Sink {
    fn new(dir: PathBuf, enabled: &'static AtomicBool) -> Self {
        Sink(Arc::new(SinkInner {
            dir,
            enabled,
            file: Mutex::new(None),
        }))
    }
}

fn open(dir: &PathBuf) -> Option<RollingFileAppender> {
    RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("clearvault")
        .filename_suffix("log")
        .max_log_files(KEEP_DAYS)
        .build(dir)
        .ok()
}

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.0.enabled.load(Ordering::SeqCst) {
            let mut guard = self.0.file.lock().unwrap_or_else(|e| e.into_inner());
            if guard.is_none() {
                *guard = open(&self.0.dir);
            }
            if let Some(f) = guard.as_mut() {
                // Keep the timestamp (first token) as is: it would look like a file name.
                let raw = String::from_utf8_lossy(buf);
                let text = match raw.split_once(' ') {
                    Some((stamp, rest)) => format!("{stamp} {}", redact(rest)),
                    None => redact(&raw),
                };
                // Logging must never fail the caller.
                let _ = f.write_all(text.as_bytes());
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Sink {
    type Writer = Sink;
    fn make_writer(&'a self) -> Sink {
        self.clone()
    }
}

fn subscriber(sink: Sink) -> impl tracing::Subscriber + Send + Sync {
    tracing_subscriber::fmt()
        .with_writer(sink)
        .with_ansi(false)
        .with_target(true)
        .with_max_level(tracing::Level::INFO)
        .finish()
}

/// Deletes `clearvault.*.log` files older than `KEEP_DAYS` days; errors are ignored.
fn prune_old(dir: &std::path::Path) {
    let limit = std::time::Duration::from_secs(KEEP_DAYS as u64 * 86_400);
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with("clearvault.") && name.ends_with(".log")) {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > limit);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Sets the switch and installs the global subscriber. Safe to call once at start-up.
pub fn init(enabled: bool) {
    set_enabled(enabled);
    if let Some(dir) = logs_dir() {
        prune_old(&dir);
        let _ = tracing::subscriber::set_global_default(subscriber(Sink::new(dir, &ENABLED)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log_files(dir: &std::path::Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "log"))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cv-log-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn off_creates_no_log_file() {
        static OFF: AtomicBool = AtomicBool::new(false);
        let dir = temp("off");
        std::fs::create_dir_all(&dir).unwrap();
        tracing::subscriber::with_default(subscriber(Sink::new(dir.clone(), &OFF)), || {
            tracing::info!("scan finished");
            tracing::error!(r"failed on C:\Users\a\secret.pdf");
        });
        assert!(log_files(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn on_writes_redacted_file() {
        static ON: AtomicBool = AtomicBool::new(true);
        let dir = temp("on");
        std::fs::create_dir_all(&dir).unwrap();
        tracing::subscriber::with_default(subscriber(Sink::new(dir.clone(), &ON)), || {
            tracing::info!("scan finished");
            tracing::error!(r"failed on C:\Users\a\secret.pdf");
        });
        let files = log_files(&dir);
        assert_eq!(files.len(), 1);
        let text = std::fs::read_to_string(&files[0]).unwrap();
        assert!(
            text.contains("scan finished") && text.contains("<path>"),
            "{text}"
        );
        assert!(text.starts_with("20"), "{text}");
        assert!(
            !text.contains(":\\") && !text.contains("secret.pdf"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
