//! Optional diagnostic log. Off by default: while off nothing is written and no `.log` file is
//! created (the file is opened on the first line written while on). Every line passes through
//! `panic::redact`, so logs never hold file names or paths even when logging is on.
//! Daily files `solecopy.<date>.log` in the logs folder; the newest 7 are kept.

use crate::panic::{logs_dir, redact_log_line};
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

/// True while the diagnostic log is on (lets callers skip work only the log needs).
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::SeqCst)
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
        .filename_prefix("solecopy")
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
                let text = redact_log_line(&String::from_utf8_lossy(buf));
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

/// Deletes `solecopy.*.log` files older than `KEEP_DAYS` days; errors are ignored.
fn prune_old(dir: &std::path::Path) {
    let limit = std::time::Duration::from_secs(KEEP_DAYS as u64 * 86_400);
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with("solecopy.") && name.ends_with(".log")) {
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

    #[test]
    fn scan_events_reach_the_log_without_paths() {
        use crate::events::*;
        use core_engine::completion::{run_scan, ScanEnd, REAL_CHECKS};
        use core_engine::CzkawkaEngineAdapter;
        use domain::{ScanConfig, ScanPerformance};

        static ON: AtomicBool = AtomicBool::new(true);
        let dir = temp("scan-events");
        let data = std::env::temp_dir().join(format!("SECRETNAME-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(data.join("Client Smith")).unwrap();
        std::fs::write(data.join("invoice_one.pdf"), b"same bytes for the log test").unwrap();
        std::fs::write(
            data.join("Client Smith").join("invoice_two.pdf"),
            b"same bytes for the log test",
        )
        .unwrap();
        std::fs::create_dir_all(&dir).unwrap();

        let config = ScanConfig {
            roots: vec![data.clone()],
            excluded_folders: vec![],
            use_built_in_protections: false,
            performance: ScanPerformance::Balanced,
        };
        tracing::subscriber::with_default(subscriber(Sink::new(dir.clone(), &ON)), || {
            let started = std::time::Instant::now();
            scan_start(
                classify_roots(std::slice::from_ref(&data), &[]),
                ScanPerformance::Balanced,
                Some(2),
                Some(false),
                config.excluded_folders.len(),
            );
            let totals = std::sync::Mutex::new(None);
            let timings = std::sync::Mutex::new(ScanTimings::default());
            let end = run_scan(
                &CzkawkaEngineAdapter::new(),
                &config,
                std::sync::Arc::new(AtomicBool::new(false)),
                &|p| {
                    timings.lock().unwrap().record(
                        p.step,
                        p.files_processed,
                        p.done,
                        started.elapsed().as_millis() as u64,
                    );
                },
                &REAL_CHECKS,
                &|r, _| {
                    *totals.lock().unwrap() = Some(ScanTotals::from(r));
                    Ok(())
                },
            );
            assert!(matches!(end, ScanEnd::Completed { .. }));
            scan_steps(
                &timings.lock().unwrap(),
                started.elapsed().as_millis() as u64,
            );
            system_facts();
            delete_timing(2, 5, 1);
            report_xlsx(true, 7);
            let skipped = [domain::SkippedLocation {
                path: data.clone(),
                reason: "protected".into(),
            }];
            scan_end(
                &end,
                totals.into_inner().unwrap(),
                &skipped,
                started.elapsed().as_millis() as u64,
            );
            // A path passed by mistake is still removed by the sink.
            tracing::info!("oops {}", data.display());
        });
        let files = log_files(&dir);
        assert_eq!(files.len(), 1);
        let text = std::fs::read_to_string(&files[0]).unwrap();
        assert!(
            text.contains("scan start roots=1 local_drives=0 local_folders=1"),
            "{text}"
        );
        assert!(
            text.contains("scan end outcome=completed files_scanned="),
            "{text}"
        );
        assert!(text.contains("groups=1 extra_copies=1"), "{text}");
        assert!(text.contains("skipped_locations=protected=1"), "{text}");
        assert!(text.contains("<path>"), "{text}");
        assert!(text.contains("scan step name="), "{text}");
        assert!(text.contains("system windows_build="), "{text}");
        assert!(text.contains("delete_timing files=2"), "{text}");
        assert!(text.contains("report xlsx outcome=saved"), "{text}");
        // No path separators anywhere except the one deliberate "oops" line (shown as <path>):
        // every other line has none of the test files' separators.
        for line in text.lines().filter(|l| !l.contains("oops")) {
            assert!(!line.contains('\\') && !line.contains('/'), "{line}");
        }
        for bad in ["SECRETNAME", ":\\", "invoice", "Smith"] {
            assert!(!text.contains(bad), "{bad} leaked: {text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&data);
    }
}
