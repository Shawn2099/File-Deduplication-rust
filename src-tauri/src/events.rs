//! Diagnostic-log events. One INFO line per event, built from counts, codes, durations and
//! flags only: never a path, file name, folder, drive label, organisation or licence key.
//! (The log sink redacts as a safety net, but nothing here relies on it.)
//! Formatting is split from emitting so the lines can be tested without a subscriber.

use core_engine::completion::ScanEnd;
use domain::{
    AppSettings, DriveInfo, DriveKind, LicenceInfo, LicenceStatus, ScanFailureReason,
    ScanPerformance, ScanResult, ScanStage, SkippedLocation,
};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The stable snake_case name serde gives an enum value (`drive_disconnected`, `balanced`).
pub fn snake<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| "unknown".into())
}

fn on_off(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

/// `trial scans_left=N`, `licensed`, `exhausted` or `invalid`: no organisation, no key.
pub fn licence_kind(info: &LicenceInfo) -> String {
    match info.status {
        LicenceStatus::Trial => format!("trial scans_left={}", info.scans_remaining()),
        LicenceStatus::Licensed => "licensed".into(),
        LicenceStatus::TrialExhausted => "exhausted".into(),
        LicenceStatus::Invalid => "invalid".into(),
    }
}

pub fn format_app_start(
    version: &str,
    windows_build: Option<u32>,
    s: &AppSettings,
    licence: &LicenceInfo,
) -> String {
    let build = windows_build.map_or("unknown".to_string(), |b| b.to_string());
    format!(
        "app start version={version} windows_build={build} performance={} skip_system={} \
         skip_apps={} skip_recycle={} skip_cloud={} custom_exclusions={} appearance={} licence={}",
        snake(&s.performance),
        on_off(s.skip_system_folders),
        on_off(s.skip_app_folders),
        on_off(s.skip_recycle_bin),
        on_off(s.skip_cloud_folders),
        s.custom_excluded_folders.len(),
        snake(&s.appearance),
        licence_kind(licence),
    )
}

pub fn app_start(settings: &AppSettings, licence: &LicenceInfo) {
    let line = format_app_start(
        env!("CARGO_PKG_VERSION"),
        platform::os::build_number(),
        settings,
        licence,
    );
    tracing::info!("{line}");
    system_facts_once();
}

/// One line of machine facts, once per session. The CPU text is last and unquoted (the log
/// sink hides quoted text).
pub fn format_system_facts(
    windows_build: Option<u32>,
    windows_release: Option<&str>,
    logical_cores: Option<usize>,
    total_ram_bytes: Option<u64>,
    cpu_model: Option<&str>,
) -> String {
    let n = |v: Option<String>| v.unwrap_or_else(|| "unknown".to_string());
    format!(
        "system windows_build={} windows_release={} logical_cores={} total_ram_mb={} cpu={}",
        n(windows_build.map(|b| b.to_string())),
        windows_release.unwrap_or("unknown").replace(' ', "_"),
        n(logical_cores.map(|c| c.to_string())),
        n(total_ram_bytes.map(|b| (b / (1024 * 1024)).to_string())),
        cpu_model.unwrap_or("unknown"),
    )
}

static FACTS_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Logs the machine facts once per session, and only while diagnostic logging is on (so it is
/// also logged when the switch is turned on later: call it at app start and at each scan start).
pub fn system_facts_once() {
    use std::sync::atomic::Ordering;
    if crate::logging::is_enabled() && !FACTS_LOGGED.swap(true, Ordering::Relaxed) {
        system_facts();
    }
}

pub fn system_facts() {
    let line = format_system_facts(
        platform::os::build_number(),
        platform::sysinfo::windows_display_version().as_deref(),
        std::thread::available_parallelism().ok().map(|n| n.get()),
        platform::sysinfo::total_ram_bytes(),
        platform::sysinfo::cpu_model().as_deref(),
    );
    tracing::info!("{line}");
}

/// How many scan roots are local drives, local folders and network shares.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RootKinds {
    pub drives: usize,
    pub folders: usize,
    pub shares: usize,
}

fn comparable(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    s.strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| s.strip_prefix(r"\\?\").map(str::to_owned))
        .unwrap_or(s)
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

/// Sorts scan roots into local drives, local folders and network shares. A root that is a
/// drive root takes its drive's kind; a UNC path, or a folder on a network drive, is a share.
pub fn classify_roots(roots: &[PathBuf], drives: &[DriveInfo]) -> RootKinds {
    let mut kinds = RootKinds::default();
    for root in roots {
        let r = comparable(root);
        let drive = drives.iter().find(|d| comparable(&d.root) == r);
        let on_network_drive = drives
            .iter()
            .any(|d| d.kind == DriveKind::Network && r.starts_with(&comparable(&d.root)));
        match drive {
            Some(d) if d.kind == DriveKind::Network => kinds.shares += 1,
            Some(_) => kinds.drives += 1,
            None if r.starts_with(r"\\") || on_network_drive => kinds.shares += 1,
            None => kinds.folders += 1,
        }
    }
    kinds
}

pub fn format_scan_start(
    kinds: RootKinds,
    performance: ScanPerformance,
    threads: Option<usize>,
    background: Option<bool>,
    exclusions: usize,
) -> String {
    let priority = match background {
        Some(true) => "background",
        Some(false) => "normal",
        None => "none",
    };
    format!(
        "scan start roots={} local_drives={} local_folders={} network_shares={} performance={} \
         scan_threads={} scan_priority={priority} exclusions={exclusions}",
        kinds.drives + kinds.folders + kinds.shares,
        kinds.drives,
        kinds.folders,
        kinds.shares,
        snake(&performance),
        threads.map_or("none".to_string(), |t| t.to_string()),
    )
}

pub fn scan_start(
    kinds: RootKinds,
    performance: ScanPerformance,
    threads: Option<usize>,
    background: Option<bool>,
    exclusions: usize,
) {
    tracing::info!(
        "{}",
        format_scan_start(kinds, performance, threads, background, exclusions)
    );
}

pub fn format_scan_stage(step: u8, step_count: u8, stage: ScanStage, elapsed_ms: u64) -> String {
    format!(
        "scan stage step={step} of={step_count} stage={} elapsed_ms={elapsed_ms}",
        snake(&stage)
    )
}

/// Logs a stage line when the step differs from the last one logged (kept in `last_step`).
pub fn scan_stage(
    last_step: &std::sync::atomic::AtomicU8,
    view: &core_engine::progress::StepView,
    stage: ScanStage,
    elapsed_ms: u64,
) {
    use std::sync::atomic::Ordering;
    if last_step.swap(view.step, Ordering::Relaxed) != view.step {
        tracing::info!(
            "{}",
            format_scan_stage(view.step, view.step_count, stage, elapsed_ms)
        );
    }
}

/// Names of the five scan steps in the log.
const STEP_NAMES: [&str; 5] = [
    "walk",
    "size_grouping",
    "quick_compare",
    "full_hash",
    "check",
];

#[derive(Debug, Clone, Copy, Default)]
struct StepStat {
    start_ms: Option<u64>,
    files: u64,
    bytes: u64,
}

/// Per-step timing and counts for the diagnostic log, fed from the progress events the scan
/// already sends. Counts only, never a path.
#[derive(Debug, Default)]
pub struct ScanTimings {
    steps: [StepStat; 5],
}

impl ScanTimings {
    /// Notes one progress update for `step` (1..=5) at `elapsed_ms` into the scan. `files` is
    /// the step's files so far; `done` is bytes in the two hashing steps when the engine
    /// counts bytes (it then differs from `files`).
    pub fn record(&mut self, step: u8, files: u64, done: u64, elapsed_ms: u64) {
        let Some(s) = usize::from(step)
            .checked_sub(1)
            .and_then(|i| self.steps.get_mut(i))
        else {
            return;
        };
        s.start_ms.get_or_insert(elapsed_ms);
        s.files = s.files.max(files);
        if (step == 3 || step == 4) && done != files {
            s.bytes = s.bytes.max(done);
        }
    }

    /// One `scan step` line per step that ran. A step ends when the next one that ran starts;
    /// the last one ends at `end_ms`.
    pub fn lines(&self, end_ms: u64) -> Vec<String> {
        let ran: Vec<usize> = (0..5)
            .filter(|&i| self.steps[i].start_ms.is_some())
            .collect();
        ran.iter()
            .enumerate()
            .map(|(k, &i)| {
                let s = self.steps[i];
                let start = s.start_ms.unwrap_or(0);
                let stop = ran
                    .get(k + 1)
                    .and_then(|&j| self.steps[j].start_ms)
                    .unwrap_or(end_ms)
                    .max(start);
                format_scan_step(STEP_NAMES[i], stop - start, s.files, s.bytes)
            })
            .collect()
    }
}

/// `scan step name=walk ms=120 files=5000 files_per_s=41666`, plus `bytes` and `mb_per_s`
/// when bytes were counted.
pub fn format_scan_step(name: &str, ms: u64, files: u64, bytes: u64) -> String {
    let per_s = |n: u64| n.saturating_mul(1000).checked_div(ms).unwrap_or(0);
    let mut line = format!(
        "scan step name={name} ms={ms} files={files} files_per_s={}",
        per_s(files)
    );
    if bytes > 0 {
        line.push_str(&format!(
            " bytes={bytes} mb_per_s={}",
            per_s(bytes) / (1024 * 1024)
        ));
    }
    line
}

/// Logs the per-step lines when a scan's work is done.
pub fn scan_steps(timings: &ScanTimings, end_ms: u64) {
    for line in timings.lines(end_ms) {
        tracing::info!("{line}");
    }
}

/// `report xlsx outcome=saved ms=N` (the workbook and scan folder, written after the results show).
pub fn report_xlsx(saved: bool, elapsed_ms: u64) {
    tracing::info!(
        "report xlsx outcome={} ms={elapsed_ms}",
        if saved { "saved" } else { "failed" }
    );
}

/// What a finished scan found, from the stored result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanTotals {
    pub files: u64,
    pub groups: u64,
    pub extra_copies: u64,
    pub extra_bytes: u64,
}

impl From<&ScanResult> for ScanTotals {
    fn from(r: &ScanResult) -> Self {
        Self {
            files: r.total_files_scanned,
            groups: r.total_groups as u64,
            extra_copies: r.extra_copies,
            extra_bytes: r.extra_copies_bytes,
        }
    }
}

/// `protected=2,cloud=1` (or `none`): how many skipped locations each reason has.
pub fn skipped_by_reason(skipped: &[SkippedLocation]) -> String {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for s in skipped {
        match counts.iter_mut().find(|(r, _)| *r == s.reason) {
            Some((_, n)) => *n += 1,
            None => counts.push((s.reason.as_str(), 1)),
        }
    }
    if counts.is_empty() {
        return "none".into();
    }
    counts
        .iter()
        .map(|(r, n)| format!("{r}={n}"))
        .collect::<Vec<_>>()
        .join(",")
}

pub fn format_scan_end(
    end: &ScanEnd,
    totals: Option<ScanTotals>,
    skipped: &[SkippedLocation],
    elapsed_ms: u64,
) -> String {
    let (outcome, skipped_files) = match end {
        ScanEnd::Completed { skipped_count, .. } => ("completed".to_string(), *skipped_count),
        ScanEnd::Cancelled => ("cancelled".to_string(), 0),
        ScanEnd::Failed {
            reason: ScanFailureReason::Crashed,
            skipped_count,
        } => ("crashed".to_string(), *skipped_count),
        ScanEnd::Failed {
            reason,
            skipped_count,
        } => (format!("failed code={}", snake(reason)), *skipped_count),
    };
    let mut line = format!("scan end outcome={outcome}");
    if let (ScanEnd::Completed { .. }, Some(t)) = (end, totals) {
        line.push_str(&format!(
            " files_scanned={} groups={} extra_copies={} extra_bytes={}",
            t.files, t.groups, t.extra_copies, t.extra_bytes
        ));
    }
    line.push_str(&format!(
        " unreadable_items={skipped_files} skipped_locations={} elapsed_ms={elapsed_ms}",
        skipped_by_reason(skipped)
    ));
    line
}

pub fn scan_end(
    end: &ScanEnd,
    totals: Option<ScanTotals>,
    skipped: &[SkippedLocation],
    elapsed_ms: u64,
) {
    tracing::info!("{}", format_scan_end(end, totals, skipped, elapsed_ms));
}

pub fn scan_not_started(code: &impl Serialize) {
    tracing::info!("scan not started code={}", snake(code));
}

pub fn snapshot_saved(saved: bool, elapsed_ms: u64) {
    tracing::info!(
        "snapshot save outcome={} elapsed_ms={elapsed_ms}",
        if saved { "saved" } else { "failed" }
    );
}

pub fn cancel_requested() {
    tracing::info!("scan cancel requested");
}

/// `delete_started files=N mode=recycle`: counts only, never a path.
pub fn format_delete_started(files: usize, recycle: bool) -> String {
    format!(
        "delete_started files={files} mode={}",
        if recycle { "recycle" } else { "permanent" }
    )
}

pub fn delete_started(files: usize, recycle: bool) {
    tracing::info!("{}", format_delete_started(files, recycle));
}

pub fn format_delete_finished(s: &crate::state::DeleteStatus) -> String {
    format!(
        "delete_finished recycled={} permanent={} skipped={} stopped={} halted={} log_pending={}",
        s.recycled, s.deleted, s.skipped, s.stopped, s.halted, s.log_pending
    )
}

pub fn delete_finished(s: &crate::state::DeleteStatus) {
    tracing::info!("{}", format_delete_finished(s));
}

/// `delete_timing files=N total_ms=T ms_per_file=A log_write_ms=L`: how long a run took on
/// average per file and how much of it went into the deletion log. Counts and times only.
pub fn format_delete_timing(files: u64, total_ms: u64, log_write_ms: u64) -> String {
    let avg = if files == 0 {
        0.0
    } else {
        total_ms as f64 / files as f64
    };
    format!(
        "delete_timing files={files} total_ms={total_ms} ms_per_file={avg:.1} \
         log_write_ms={log_write_ms}"
    )
}

pub fn delete_timing(files: u64, total_ms: u64, log_write_ms: u64) {
    tracing::info!("{}", format_delete_timing(files, total_ms, log_write_ms));
}

/// "Start scan without saving": counts only, never a path.
pub fn deletion_log_discarded(rows: u64) {
    tracing::info!("deletion_log_discarded rows={rows}");
}

pub fn exit_while_scanning() {
    tracing::info!("app exit while a scan is running; stopping the scan");
}

/// One line for a Create Report click: no paths. `failed` is the error code on a refusal.
pub fn format_report_created(groups: Option<u64>, elapsed_ms: u64, failed: Option<&str>) -> String {
    let mut line = "report created format=pdf".to_string();
    if let Some(g) = groups {
        line.push_str(&format!(" groups={g}"));
    }
    match failed {
        None => line.push_str(" outcome=saved"),
        Some(code) => line.push_str(&format!(" outcome=failed code={code}")),
    }
    line.push_str(&format!(" ms={elapsed_ms}"));
    line
}

/// The names of the settings fields that differ, in a fixed order.
pub fn changed_fields(old: &AppSettings, new: &AppSettings) -> Vec<&'static str> {
    let checks = [
        (
            "skip_system_folders",
            old.skip_system_folders != new.skip_system_folders,
        ),
        (
            "skip_app_folders",
            old.skip_app_folders != new.skip_app_folders,
        ),
        (
            "skip_recycle_bin",
            old.skip_recycle_bin != new.skip_recycle_bin,
        ),
        (
            "skip_cloud_folders",
            old.skip_cloud_folders != new.skip_cloud_folders,
        ),
        ("performance", old.performance != new.performance),
        ("appearance", old.appearance != new.appearance),
        (
            "diagnostic_logging_enabled",
            old.diagnostic_logging_enabled != new.diagnostic_logging_enabled,
        ),
        (
            "allow_file_deletion",
            old.allow_file_deletion != new.allow_file_deletion,
        ),
        (
            "custom_excluded_folders",
            old.custom_excluded_folders != new.custom_excluded_folders,
        ),
    ];
    checks
        .into_iter()
        .filter_map(|(name, changed)| changed.then_some(name))
        .collect()
}

pub fn format_settings_saved(changed: &[&str], delete_allowed: bool) -> String {
    let delete = if delete_allowed { "on" } else { "off" };
    if changed.is_empty() {
        format!("settings saved changed=none delete={delete}")
    } else {
        format!(
            "settings saved changed={} delete={delete}",
            changed.join(",")
        )
    }
}

pub fn settings_saved(old: &AppSettings, new: &AppSettings) {
    tracing::info!(
        "{}",
        format_settings_saved(&changed_fields(old, new), new.allow_file_deletion)
    );
}

/// A licence step: `what` is a fixed phrase; `result` is `ok`, `cancelled` or an error code.
pub fn licence_event(what: &str, result: &str) {
    tracing::info!("licence {what} result={result}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_saved_line_shows_delete_switch() {
        assert_eq!(
            format_settings_saved(&[], true),
            "settings saved changed=none delete=on"
        );
        assert_eq!(
            format_settings_saved(&["allow_file_deletion"], false),
            "settings saved changed=allow_file_deletion delete=off"
        );
    }

    #[test]
    fn delete_lines_hold_counts_only() {
        assert_eq!(
            format_delete_started(3, true),
            "delete_started files=3 mode=recycle"
        );
        let s = crate::state::DeleteStatus {
            recycled: 2,
            deleted: 1,
            skipped: 4,
            stopped: true,
            ..Default::default()
        };
        assert_eq!(
            format_delete_finished(&s),
            "delete_finished recycled=2 permanent=1 skipped=4 stopped=true halted=false log_pending=false"
        );
    }

    #[test]
    fn scan_start_line_shows_threads_and_priority() {
        let k = RootKinds::default();
        let normal = format_scan_start(k, ScanPerformance::Balanced, Some(4), Some(false), 0);
        assert!(normal.contains("scan_threads=4 scan_priority=normal"));
        let low = format_scan_start(k, ScanPerformance::Low, Some(1), Some(true), 0);
        assert!(low.contains("scan_priority=background"));
        let none = format_scan_start(k, ScanPerformance::Balanced, None, None, 3);
        assert!(none.contains("scan_threads=none scan_priority=none exclusions=3"));
    }

    #[test]
    fn scan_step_lines_have_times_and_rates() {
        let mut t = ScanTimings::default();
        t.record(1, 10, 10, 100);
        t.record(1, 5000, 5000, 600);
        t.record(3, 400, 4_194_304, 1000);
        t.record(4, 100, 209_715_200, 1500);
        t.record(4, 120, 209_715_200, 2500);
        let lines = t.lines(3000);
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0],
            "scan step name=walk ms=900 files=5000 files_per_s=5555"
        );
        assert!(lines[1].starts_with("scan step name=quick_compare ms=500 files=400"));
        assert!(lines[2].contains("name=full_hash ms=1500 files=120 files_per_s=80"));
        assert!(
            lines[2].contains("bytes=209715200 mb_per_s=133"),
            "{}",
            lines[2]
        );
    }

    #[test]
    fn step_zero_and_out_of_range_are_ignored() {
        let mut t = ScanTimings::default();
        t.record(0, 1, 1, 1);
        t.record(6, 1, 1, 1);
        assert!(t.lines(10).is_empty());
    }

    #[test]
    fn system_facts_line_has_no_quotes_and_unknowns_say_so() {
        let l = format_system_facts(
            Some(26100),
            Some("24H2"),
            Some(8),
            Some(16 << 30),
            Some("Intel(R) Core(TM) i5"),
        );
        assert_eq!(
            l,
            "system windows_build=26100 windows_release=24H2 logical_cores=8 total_ram_mb=16384 cpu=Intel(R) Core(TM) i5"
        );
        assert!(format_system_facts(None, None, None, None, None).contains("windows_build=unknown"));
    }

    #[test]
    fn delete_timing_line_averages_per_file() {
        assert_eq!(
            format_delete_timing(4, 10, 3),
            "delete_timing files=4 total_ms=10 ms_per_file=2.5 log_write_ms=3"
        );
        assert!(format_delete_timing(0, 0, 0).contains("ms_per_file=0.0"));
    }
}
