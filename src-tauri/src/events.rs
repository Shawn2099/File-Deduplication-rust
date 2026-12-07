//! Diagnostic-log events. One INFO line per event, built from counts, codes, durations and
//! flags only: never a path, file name, folder, drive label, organisation or licence key.
//! (The log sink redacts as a safety net, but nothing here relies on it.)
//! Formatting is split from emitting so the lines can be tested without a subscriber.

use core_engine::completion::ScanEnd;
use domain::{
    AppSettings, DriveInfo, DriveKind, LicenceInfo, LicenceStatus, ResultSource, ScanFailureReason,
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
) -> String {
    let priority = match background {
        Some(true) => "background",
        Some(false) => "normal",
        None => "none",
    };
    format!(
        "scan start roots={} local_drives={} local_folders={} network_shares={} performance={} \
         scan_threads={} scan_priority={priority}",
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
) {
    tracing::info!(
        "{}",
        format_scan_start(kinds, performance, threads, background)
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

/// "Start scan without saving": counts only, never a path.
pub fn deletion_log_discarded(rows: u64) {
    tracing::info!("deletion_log_discarded rows={rows}");
}

pub fn exit_while_scanning() {
    tracing::info!("app exit while a scan is running; stopping the scan");
}

/// How a report export ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportOutcome {
    Saved,
    UserCancelled,
    Failed(String),
}

pub fn format_report_export(
    format: &impl Serialize,
    source: ResultSource,
    groups: Option<u64>,
    pdf_pages: Option<u32>,
    elapsed_ms: u64,
    outcome: &ExportOutcome,
) -> String {
    let mut line = format!(
        "report export format={} source={}",
        snake(format),
        snake(&source)
    );
    if let Some(g) = groups {
        line.push_str(&format!(" groups={g}"));
    }
    if let Some(p) = pdf_pages {
        line.push_str(&format!(" pdf_pages={p}"));
    }
    line.push_str(&match outcome {
        ExportOutcome::Saved => " outcome=saved".to_string(),
        ExportOutcome::UserCancelled => " outcome=user_cancelled".to_string(),
        ExportOutcome::Failed(code) => format!(" outcome=failed code={code}"),
    });
    line.push_str(&format!(" elapsed_ms={elapsed_ms}"));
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
        let normal = format_scan_start(k, ScanPerformance::Balanced, Some(4), Some(false));
        assert!(normal.contains("scan_threads=4 scan_priority=normal"));
        let low = format_scan_start(k, ScanPerformance::Low, Some(1), Some(true));
        assert!(low.contains("scan_priority=background"));
        let none = format_scan_start(k, ScanPerformance::Balanced, None, None);
        assert!(none.contains("scan_threads=none scan_priority=none"));
    }
}
