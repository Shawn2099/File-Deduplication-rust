use std::fs::{self, File};
use std::io::{self, BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use clap::Parser;
use fclones::config::{GroupConfig, OutputFormat};
use fclones::log::{Log, LogLevel, ProgressBarLength};
use fclones::progress::ProgressTracker;
use fclones::{group_files, write_report, FileLen, Path as FclonePath};
use serde::Serialize;
use sysinfo::{CpuExt, ProcessExt, System, SystemExt};

#[derive(Debug, Parser)]
#[command(about = "Read-only FClones scan with JSON results, JSONL progress, and resource metrics")]
struct Args {
    #[arg(long, default_value = "C:\\", value_name = "DIR")]
    root: PathBuf,

    #[arg(long, value_name = "DIR")]
    output_dir: PathBuf,

    #[arg(long, default_value_t = 1000, value_name = "MILLISECONDS")]
    sample_interval_ms: u64,

    /// FClones group options (for example --hash-fn blake3 and --threads main:8).
    #[command(flatten)]
    engine: GroupConfig,
}

#[derive(Clone, Serialize)]
struct ProgressEvent {
    event: &'static str,
    time_unix_ms: u128,
    elapsed_ms: u128,
    stage: String,
    label: String,
    is_indeterminate: bool,
    stage_percent: Option<u8>,
    current: u64,
    total: Option<u64>,
    unit: &'static str,
    stage_eta_seconds: Option<u64>,
}

#[derive(Serialize)]
struct MetricEvent {
    event: &'static str,
    time_unix_ms: u128,
    elapsed_ms: u128,
    process_cpu_percent: Option<f32>,
    process_cpu_percent_of_machine: Option<f32>,
    process_working_set_bytes: Option<u64>,
    process_virtual_bytes: Option<u64>,
    process_io_read_bytes_total: Option<u64>,
    process_io_write_bytes_total: Option<u64>,
    process_io_read_bytes_interval: Option<u64>,
    process_io_write_bytes_interval: Option<u64>,
    system_cpu_percent: Option<f32>,
    system_memory_used_bytes: Option<u64>,
    system_memory_total_bytes: Option<u64>,
    system_memory_available_bytes: Option<u64>,
}

#[derive(Serialize)]
struct DiagnosticEvent {
    event: &'static str,
    time_unix_ms: u128,
    level: &'static str,
    message: String,
}

#[derive(Clone, Copy)]
enum Unit {
    Items,
    Bytes,
    Unknown,
}

impl Unit {
    fn as_str(self) -> &'static str {
        match self {
            Self::Items => "items",
            Self::Bytes => "bytes",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone)]
struct ProgressSnapshot {
    stage: String,
    current: u64,
    total: Option<u64>,
    unit: Unit,
}

struct ActiveProgress {
    stage: String,
    total: Option<u64>,
    unit: Unit,
    current: Arc<AtomicU64>,
}

struct SharedProgress {
    stage: Mutex<ActiveProgress>,
    diagnostics: Mutex<Vec<(LogLevel, String)>>,
}

struct EtaAnchor {
    stage: String,
    current: u64,
    at: Instant,
}

struct Counter {
    current: Arc<AtomicU64>,
}

impl ProgressTracker for Counter {
    fn inc(&self, delta: u64) {
        self.current.fetch_add(delta, Ordering::Relaxed);
    }
}

#[derive(Clone)]
struct JsonLog {
    shared: Arc<SharedProgress>,
}

impl Log for JsonLog {
    fn progress_bar(&self, msg: &str, len: ProgressBarLength) -> Arc<dyn ProgressTracker> {
        let (total, unit) = match len {
            ProgressBarLength::Items(n) => (Some(n), Unit::Items),
            ProgressBarLength::Bytes(n) => (Some(n), Unit::Bytes),
            ProgressBarLength::Unknown => (None, Unit::Unknown),
        };
        let counter = Arc::new(AtomicU64::new(0));
        if let Ok(mut state) = self.shared.stage.lock() {
            *state = ActiveProgress {
                stage: msg.to_owned(),
                total,
                unit,
                current: counter.clone(),
            };
        }
        Arc::new(Counter { current: counter })
    }

    fn log(&self, level: LogLevel, msg: String) {
        if let Ok(mut queue) = self.shared.diagnostics.lock() {
            queue.push((level, msg));
        }
    }
}

fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn write_line<T: Serialize>(writer: &mut BufWriter<File>, value: &T) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, value)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn canonical_dir(path: &Path, name: &str) -> Result<PathBuf, String> {
    let full = fs::canonicalize(path).map_err(|e| format!("Cannot resolve {name} {}: {e}", path.display()))?;
    if !full.is_dir() {
        return Err(format!("{name} is not a directory: {}", full.display()));
    }
    Ok(full)
}

fn progress_event(snapshot: ProgressSnapshot, started: Instant, eta: &mut EtaAnchor) -> ProgressEvent {
    let percent = snapshot.total.filter(|n| *n > 0).map(|total| {
        ((snapshot.current.saturating_mul(100) / total).min(100)) as u8
    });
    let stage_eta_seconds = match snapshot.total {
        Some(total) if total > snapshot.current && snapshot.current > eta.current && eta.stage == snapshot.stage => {
            let seconds = eta.at.elapsed().as_secs_f64().max(0.001);
            let rate = (snapshot.current - eta.current) as f64 / seconds;
            let remaining = (total - snapshot.current) as f64 / rate;
            eta.current = snapshot.current;
            eta.at = Instant::now();
            Some(remaining.ceil() as u64)
        }
        Some(total) if total > snapshot.current => {
            eta.stage = snapshot.stage.clone();
            eta.current = snapshot.current;
            eta.at = Instant::now();
            None
        }
        _ => {
            eta.stage = snapshot.stage.clone();
            eta.current = snapshot.current;
            eta.at = Instant::now();
            None
        }
    };
    ProgressEvent {
        event: "progress",
        time_unix_ms: unix_ms(),
        elapsed_ms: started.elapsed().as_millis(),
        stage: snapshot.stage,
        label: match (snapshot.total, snapshot.unit) {
            (Some(total), Unit::Items) => format!("{} / {} files", snapshot.current.min(total), total),
            (Some(total), Unit::Bytes) => format!("{} / {} bytes", snapshot.current.min(total), total),
            _ => format!("{} items; total unknown", snapshot.current),
        },
        is_indeterminate: snapshot.total.is_none() || snapshot.total == Some(0),
        stage_percent: percent,
        current: snapshot.current,
        total: snapshot.total,
        unit: snapshot.unit.as_str(),
        stage_eta_seconds,
    }
}

fn render_terminal(event: &ProgressEvent) {
    if !io::stderr().is_terminal() {
        return;
    }
    match event.stage_percent {
        Some(percent) => {
            let width = 32usize;
            let filled = width * percent as usize / 100;
            let bar = format!("{}{}", "#".repeat(filled), "-".repeat(width - filled));
            let eta = event.stage_eta_seconds.map(|n| format!("  stage ETA {n}s")).unwrap_or_default();
            eprint!("\r[{bar}] {percent:3}%  {}  {}{}", event.stage, event.label, eta);
        }
        None => {
            let frames = ["|", "/", "-", "\\"];
            let frame = frames[(event.elapsed_ms as usize / 200) % frames.len()];
            eprint!("\r[{frame}]  {}  {}", event.stage, event.label);
        }
    }
    let _ = io::stderr().flush();
}

fn drain_diagnostics(
    shared: &SharedProgress,
    writer: &mut BufWriter<File>,
) -> io::Result<()> {
    let entries = if let Ok(mut queue) = shared.diagnostics.lock() {
        std::mem::take(&mut *queue)
    } else {
        Vec::new()
    };
    for (level, message) in entries {
        let level = match level {
            LogLevel::Info => "info",
            LogLevel::Warn => "warning",
            LogLevel::Error => "error",
        };
        write_line(writer, &DiagnosticEvent {
            event: "diagnostic",
            time_unix_ms: unix_ms(),
            level,
            message,
        })?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fclones wrapper error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = Args::parse();
    if args.sample_interval_ms < 250 {
        return Err("--sample-interval-ms must be at least 250".to_owned());
    }

    let root = canonical_dir(&args.root, "scan root")?;
    fs::create_dir_all(&args.output_dir).map_err(|e| format!("Cannot create output directory: {e}"))?;
    let output_dir = canonical_dir(&args.output_dir, "output directory")?;
    let results_path = output_dir.join("results.json");
    let progress_path = output_dir.join("progress.jsonl");
    let metrics_path = output_dir.join("metrics.jsonl");

    // FClones is used only for grouping. The wrapper never calls remove, link, or dedupe.
    // Transform modes can modify inputs, so they are rejected.
    if args.engine.transform.is_some() || args.engine.in_place || args.engine.no_copy {
        return Err("transform and in-place options are disabled in this read-only wrapper".to_owned());
    }
    if format!("{:?}", args.engine.hash_fn).to_ascii_lowercase() != "blake3" {
        return Err("pass --hash-fn blake3; this experiment pins BLAKE3 for comparison with the Czkawka wrapper".to_owned());
    }

    // Match all regular paths, including hidden and ignore-file entries. Do not reuse hashes.
    args.engine.hidden = true;
    args.engine.no_ignore = true;
    args.engine.min_size = FileLen(0);
    args.engine.cache = false;
    args.engine.match_links = true;
    args.engine.paths = vec![FclonePath::from(root.clone())];
    args.engine.output = Some(results_path.clone());
    args.engine.format = OutputFormat::Json;

    // Keep the wrapper's own artifacts out of a full-volume scan.
    // FClones compares native Windows paths; keep native separators and remove
    // the extended-length prefix returned by std::fs::canonicalize so the
    // pattern matches paths discovered by its directory walker.
    let mut output_pattern_root = output_dir.to_string_lossy().to_string();
    if let Some(path) = output_pattern_root.strip_prefix(r"\\?\") {
        output_pattern_root = path.to_owned();
    }
    let output_pattern = format!("{}\\**", output_pattern_root);
    if !args.engine.exclude_patterns.iter().any(|p| p == &output_pattern) {
        args.engine.exclude_patterns.push(output_pattern);
    }

    let mut progress_writer = BufWriter::new(File::create(&progress_path).map_err(|e| e.to_string())?);
    let mut metrics_writer = BufWriter::new(File::create(&metrics_path).map_err(|e| e.to_string())?);
    let started = Instant::now();
    let shared = Arc::new(SharedProgress {
        stage: Mutex::new(ActiveProgress {
            stage: "Starting FClones".to_owned(),
            total: None,
            unit: Unit::Unknown,
            current: Arc::new(AtomicU64::new(0)),
        }),
        diagnostics: Mutex::new(Vec::new()),
    });
    let log = JsonLog { shared: shared.clone() };

    let mut system = System::new();
    let pid = sysinfo::get_current_pid().map_err(|e| format!("Cannot obtain process id: {e}"))?;
    system.refresh_process(pid);
    system.refresh_cpu();
    system.refresh_memory();
    let mut previous_io = None;
    let mut eta = EtaAnchor { stage: String::new(), current: 0, at: Instant::now() };
    let mut final_groups = None;
    let mut scan_error = None;

    let config_for_scan = args.engine.clone();
    let log_for_scan = log.clone();
    let scan_thread = thread::spawn(move || group_files(&config_for_scan, &log_for_scan));
    loop {
        thread::sleep(Duration::from_millis(args.sample_interval_ms));
        let snapshot = shared.stage.lock().map(|s| {
            ProgressSnapshot {
                stage: s.stage.clone(),
                current: s.current.load(Ordering::Relaxed),
                total: s.total,
                unit: s.unit,
            }
        }).unwrap_or_else(|_| ProgressSnapshot {
            stage: "Progress unavailable".to_owned(), current: 0, total: None, unit: Unit::Unknown,
        });
        let event = progress_event(snapshot, started, &mut eta);
        render_terminal(&event);
        write_line(&mut progress_writer, &event).map_err(|e| e.to_string())?;
        drain_diagnostics(&shared, &mut progress_writer).map_err(|e| e.to_string())?;

        system.refresh_process(pid);
        system.refresh_cpu();
        system.refresh_memory();
        let process = system.process(pid);
        let disk = process.map(|p| p.disk_usage());
        let read_total = disk.map(|d| d.total_read_bytes);
        let write_total = disk.map(|d| d.total_written_bytes);
        let (read_interval, write_interval) = match (disk, previous_io) {
            (Some(d), Some((r, w))) => (Some(d.total_read_bytes.saturating_sub(r)), Some(d.total_written_bytes.saturating_sub(w))),
            (Some(d), None) => (Some(d.read_bytes), Some(d.written_bytes)),
            _ => (None, None),
        };
        if let (Some(r), Some(w)) = (read_total, write_total) {
            previous_io = Some((r, w));
        }
        let cpu_count = system.cpus().len().max(1) as f32;
        let metric = MetricEvent {
            event: "metrics",
            time_unix_ms: unix_ms(),
            elapsed_ms: started.elapsed().as_millis(),
            process_cpu_percent: process.map(|p| p.cpu_usage()),
            process_cpu_percent_of_machine: process.map(|p| p.cpu_usage() / cpu_count),
            process_working_set_bytes: process.map(|p| p.memory()),
            process_virtual_bytes: process.map(|p| p.virtual_memory()),
            process_io_read_bytes_total: read_total,
            process_io_write_bytes_total: write_total,
            process_io_read_bytes_interval: read_interval,
            process_io_write_bytes_interval: write_interval,
            system_cpu_percent: Some(system.global_cpu_info().cpu_usage()),
            system_memory_used_bytes: Some(system.used_memory()),
            system_memory_total_bytes: Some(system.total_memory()),
            system_memory_available_bytes: Some(system.available_memory()),
        };
        write_line(&mut metrics_writer, &metric).map_err(|e| e.to_string())?;

        if scan_thread.is_finished() {
            match scan_thread.join() {
                Ok(Ok(groups)) => final_groups = Some(groups),
                Ok(Err(error)) => scan_error = Some(error.to_string()),
                Err(_) => scan_error = Some("FClones scan thread panicked".to_owned()),
            }
            break;
        }
    }
    drain_diagnostics(&shared, &mut progress_writer).map_err(|e| e.to_string())?;

    if let Some(error) = scan_error {
        let completion = serde_json::json!({
            "event": "complete", "status": "failed", "error": error,
            "elapsed_ms": started.elapsed().as_millis(), "time_unix_ms": unix_ms()
        });
        write_line(&mut progress_writer, &completion).map_err(|e| e.to_string())?;
        return Err(error);
    }

    let groups = final_groups.ok_or_else(|| "FClones produced no scan result".to_owned())?;
    write_report(&args.engine, &log, &groups).map_err(|e| format!("Cannot write JSON report: {e}"))?;
    if io::stderr().is_terminal() {
        eprintln!();
    }
    let completion = serde_json::json!({
        "event": "complete", "status": "completed", "groups": groups.len(),
        "elapsed_ms": started.elapsed().as_millis(), "time_unix_ms": unix_ms(),
        "results_file": results_path, "metrics_file": metrics_path
    });
    write_line(&mut progress_writer, &completion).map_err(|e| e.to_string())?;
    Ok(())
}
