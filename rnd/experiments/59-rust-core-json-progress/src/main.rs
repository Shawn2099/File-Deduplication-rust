use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use clap::Parser;
use crossbeam_channel::unbounded;
use czkawka_core::common::model::{CheckingMethod, HashType};
use czkawka_core::common::progress_data::ProgressData;
use czkawka_core::common::threads::set_number_of_threads;
use czkawka_core::common::tool_data::CommonData;
use czkawka_core::common::traits::Search;
use czkawka_core::tools::duplicate::{DuplicateFinder, DuplicateFinderParameters};
use serde::Serialize;

#[derive(Debug, Parser)]
#[command(about = "Read-only Czkawka core duplicate scan with JSON results and live JSONL progress")]
struct Args {
    #[arg(long, default_value = "C:\\")]
    root: PathBuf,

    #[arg(long, default_value = "0", help = "0 uses all available CPU threads")]
    threads: usize,

    #[arg(long = "exclude", value_name = "PATH")]
    excluded_paths: Vec<PathBuf>,

    #[arg(long, value_name = "DIR")]
    output_dir: PathBuf,
}

#[derive(Serialize)]
struct ProgressEvent {
    event: &'static str,
    sequence: usize,
    time_unix_ms: u128,
    stage: String,
    label: String,
    is_indeterminate: bool,
    stage_percent: Option<i32>,
    overall_percent: Option<i32>,
    entries_checked: usize,
    entries_total: usize,
    bytes_checked: u64,
    bytes_total: u64,
}

#[derive(Serialize)]
struct Member {
    path: PathBuf,
    size_bytes: u64,
    modified_unix_seconds: u64,
}

#[derive(Serialize)]
struct DuplicateGroup {
    size_bytes: u64,
    blake3: String,
    members: Vec<Member>,
}

#[derive(Serialize)]
struct Summary {
    groups: usize,
    members: usize,
    extra_copies: usize,
    duplicate_bytes_by_extra_path: u64,
}

#[derive(Serialize)]
struct ScanResult {
    schema_version: u32,
    engine: &'static str,
    engine_version: &'static str,
    status: &'static str,
    started_unix_ms: u128,
    finished_unix_ms: u128,
    duration_ms: u128,
    root: PathBuf,
    excluded_paths: Vec<PathBuf>,
    hash_method: &'static str,
    hash_algorithm: &'static str,
    cache_enabled: bool,
    prehash_cache_enabled: bool,
    hard_links_included_as_paths: bool,
    deletion_enabled: bool,
    threads_requested: usize,
    summary: Summary,
    groups: Vec<DuplicateGroup>,
    warnings: Vec<String>,
    errors: Vec<String>,
    critical_error: Option<String>,
    progress_file: PathBuf,
}

fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn canonical_directory(path: &Path, label: &str) -> Result<PathBuf, String> {
    let canonical = fs::canonicalize(path).map_err(|error| format!("{label} {}: {error}", path.display()))?;
    if !canonical.is_dir() {
        return Err(format!("{label} is not a directory: {}", canonical.display()));
    }
    Ok(canonical)
}

fn write_progress(writer: &mut BufWriter<File>, sequence: usize, progress: ProgressData) -> std::io::Result<()> {
    let indeterminate = progress.stage.is_indeterminate();
    let event = ProgressEvent {
        event: "progress",
        sequence,
        time_unix_ms: now_unix_ms(),
        stage: format!("{:?}", progress.stage),
        label: progress.label(),
        is_indeterminate: indeterminate,
        stage_percent: (!indeterminate).then(|| progress.item_progress()),
        overall_percent: (!indeterminate).then(|| progress.all_progress()),
        entries_checked: progress.entries_checked,
        entries_total: progress.entries_to_check,
        bytes_checked: progress.bytes_checked,
        bytes_total: progress.bytes_to_check,
    };
    serde_json::to_writer(&mut *writer, &event)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn collect_groups(finder: &DuplicateFinder) -> Vec<DuplicateGroup> {
    finder
        .get_files_sorted_by_hash()
        .iter()
        .flat_map(|(size, hash_groups)| {
            hash_groups.iter().filter_map(move |entries| {
                (entries.len() > 1).then(|| DuplicateGroup {
                    size_bytes: *size,
                    blake3: entries.first().map_or_else(String::new, |entry| entry.hash.clone()),
                    members: entries
                        .iter()
                        .map(|entry| Member {
                            path: entry.path.clone(),
                            size_bytes: entry.size,
                            modified_unix_seconds: entry.modified_date,
                        })
                        .collect(),
                })
            })
        })
        .collect()
}

fn summarize(groups: &[DuplicateGroup]) -> Summary {
    let members = groups.iter().map(|group| group.members.len()).sum();
    let extra_copies = groups.iter().map(|group| group.members.len() - 1).sum();
    let duplicate_bytes_by_extra_path = groups.iter().fold(0_u64, |total, group| {
        total.saturating_add(group.size_bytes.saturating_mul((group.members.len() - 1) as u64))
    });
    Summary {
        groups: groups.len(),
        members,
        extra_copies,
        duplicate_bytes_by_extra_path,
    }
}

fn save_result(path: &Path, result: &ScanResult) -> std::io::Result<()> {
    let temporary_path = path.with_extension("json.tmp");
    let file = File::create(&temporary_path)?;
    let mut writer = BufWriter::new(file);
    serde_json::to_writer_pretty(&mut writer, result)?;
    writer.flush()?;
    writer.get_ref().sync_all()?;
    fs::rename(temporary_path, path)
}

fn run(args: Args) -> Result<ExitCode, String> {
    if cfg!(debug_assertions) {
        return Err("Build and run with --release to keep Czkawka core diagnostics off stdout".to_string());
    }

    let root = canonical_directory(&args.root, "Scan root")?;
    fs::create_dir_all(&args.output_dir)
        .map_err(|error| format!("Cannot create output directory {}: {error}", args.output_dir.display()))?;
    let output_dir = canonical_directory(&args.output_dir, "Output directory")?;
    if root == output_dir {
        return Err("Output directory cannot be the scan root".to_string());
    }

    let mut excluded_paths = args
        .excluded_paths
        .iter()
        .map(|path| canonical_directory(path, "Excluded path"))
        .collect::<Result<Vec<_>, _>>()?;
    if !excluded_paths.contains(&output_dir) {
        excluded_paths.push(output_dir.clone());
    }

    let results_path = output_dir.join("results.json");
    let progress_path = output_dir.join("progress.jsonl");
    let progress_file = File::create(&progress_path)
        .map_err(|error| format!("Cannot create progress file {}: {error}", progress_path.display()))?;
    let mut progress_writer = BufWriter::new(progress_file);

    set_number_of_threads(args.threads);
    let params = DuplicateFinderParameters::new(CheckingMethod::Hash, HashType::Blake3, false, 0, 0, true);
    let mut finder = DuplicateFinder::new(params);
    finder.set_included_paths(vec![root.clone()]);
    finder.set_excluded_paths(excluded_paths.clone());
    finder.set_recursive_search(true);
    finder.set_use_cache(false);
    finder.set_hide_hard_links(false);
    finder.set_dry_run(true);
    finder.set_delete_method(czkawka_core::common::tool_data::DeleteMethod::None);
    finder.set_move_to_trash(false);

    let start = Instant::now();
    let started_unix_ms = now_unix_ms();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let ctrl_c_stop = Arc::clone(&stop_flag);
    ctrlc::set_handler(move || ctrl_c_stop.store(true, std::sync::atomic::Ordering::Relaxed))
        .map_err(|error| format!("Cannot install Ctrl+C handler: {error}"))?;

    let (progress_sender, progress_receiver) = unbounded::<ProgressData>();
    let scan_stop_flag = Arc::clone(&stop_flag);
    let calculation = thread::spawn(move || {
        finder.search(&scan_stop_flag, Some(&progress_sender));
        finder
    });

    let mut sequence = 0;
    let mut progress_error = None;
    for progress in progress_receiver {
        sequence += 1;
        if progress_error.is_none()
            && let Err(error) = write_progress(&mut progress_writer, sequence, progress)
        {
            progress_error = Some(format!("Cannot write progress event: {error}"));
            stop_flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let finder = calculation.join().map_err(|_| "Czkawka core scan thread panicked".to_string())?;
    if progress_error.is_none()
        && let Err(error) = progress_writer.flush()
    {
        progress_error = Some(format!("Cannot flush progress log: {error}"));
    }

    let finished_unix_ms = now_unix_ms();
    let groups = collect_groups(&finder);
    let summary = summarize(&groups);
    let messages = finder.get_text_messages();
    let stopped = finder.get_stopped_search();
    let mut errors = messages.errors.clone();
    if let Some(error) = &progress_error {
        errors.push(error.clone());
    }
    let has_errors = messages.critical.is_some() || !errors.is_empty();
    let has_warnings = !messages.warnings.is_empty();
    let status = if stopped {
        "interrupted"
    } else if has_errors {
        "completed_with_errors"
    } else if has_warnings {
        "completed_with_warnings"
    } else {
        "completed"
    };
    let result = ScanResult {
        schema_version: 1,
        engine: "Czkawka core",
        engine_version: "12.0.2",
        status,
        started_unix_ms,
        finished_unix_ms,
        duration_ms: start.elapsed().as_millis(),
        root,
        excluded_paths,
        hash_method: "size, prehash, full-file hash",
        hash_algorithm: "BLAKE3",
        cache_enabled: false,
        prehash_cache_enabled: false,
        hard_links_included_as_paths: true,
        deletion_enabled: false,
        threads_requested: args.threads,
        summary,
        groups,
        warnings: messages.warnings.clone(),
        errors,
        critical_error: messages.critical.clone(),
        progress_file: progress_path.clone(),
    };
    save_result(&results_path, &result)
        .map_err(|error| format!("Cannot write result file {}: {error}", results_path.display()))?;

    let completion = serde_json::json!({
        "event": "complete",
        "time_unix_ms": now_unix_ms(),
        "status": status,
        "result_file": results_path,
        "progress_events": sequence,
        "duplicate_groups": result.summary.groups,
    });
    serde_json::to_writer(&mut progress_writer, &completion).map_err(|error| error.to_string())?;
    progress_writer.write_all(b"\n").map_err(|error| error.to_string())?;
    progress_writer.flush().map_err(|error| error.to_string())?;

    Ok(if stopped || has_errors { ExitCode::from(2) } else { ExitCode::SUCCESS })
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("{}", serde_json::json!({"event": "fatal_error", "message": message}));
            ExitCode::from(2)
        }
    }
}
