//! Shared domain models, error types, and decoupled service traits for ClearVault CA.
//!
//! This crate has zero dependencies on UI frameworks, Tauri, or specific scan/export engines.
//! Every type that crosses the IPC boundary is mirrored in `ui/src/types/domain.ts`
//! (snake_case JSON), following the backend contract in `docs/plan/IMPLEMENTATION_PLAN.md`
//! section 5.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering as CmpOrdering;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use thiserror::Error;

mod category;
mod drive;
mod fmt;

pub use category::{
    all_known_extensions, category_of_ext, category_of_name, ext_of_name, Category, ALL_CATEGORIES,
};
pub use drive::{display_path, drive_of};
pub use fmt::{human_size, indian, size_parts};

#[derive(Debug, Error)]
pub enum DomainError {
    #[error("Invalid scan configuration: {0}")]
    InvalidConfig(String),
    #[error("Scan cancelled by user")]
    Cancelled,
    #[error("Scan failed: {0}")]
    ScanFailed(String),
    #[error("Licensing error: {0}")]
    License(String),
    #[error("Report export error: {0}")]
    Report(String),
    #[error("Storage error: {0}")]
    Storage(String),
}

pub type DomainResult<T> = Result<T, DomainError>;

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

/// Scan performance setting (PRD Settings). Maps to the scan thread-pool size in Phase 1
/// (plan section 4.3 item 5); it never affects caching.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScanPerformance {
    Low,
    #[default]
    Balanced,
    High,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMode {
    #[default]
    Light,
    Dark,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(from = "RawAppSettings")]
pub struct AppSettings {
    /// Skip Windows system folders (a user switch; see `core_engine::protections::Skips`).
    pub skip_system_folders: bool,
    /// Skip installed-application folders.
    pub skip_app_folders: bool,
    /// Skip the Recycle Bin.
    pub skip_recycle_bin: bool,
    /// Skip OneDrive and other cloud sync folders. A plain user choice: independent of the
    /// administrator flag, no UAC. Old settings files without it mean on.
    pub skip_cloud_folders: bool,
    pub performance: ScanPerformance,
    pub appearance: AppearanceMode,
    pub diagnostic_logging_enabled: bool,
    /// "Allow deleting files": lets the user delete selected duplicate copies from the
    /// results. On by default, also for older settings files that lack it.
    pub allow_file_deletion: bool,
    pub custom_excluded_folders: Vec<PathBuf>,
    /// Parent folder for the per-scan report folders; `None` means the default
    /// (`Documents\ClearVault Reports`).
    #[serde(default)]
    pub report_folder: Option<PathBuf>,
    /// The user kept a reports folder that is inside a cloud-sync folder (warned once).
    #[serde(default)]
    pub report_folder_cloud_ok: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            skip_system_folders: true,
            skip_app_folders: true,
            skip_recycle_bin: true,
            skip_cloud_folders: true,
            performance: ScanPerformance::Balanced,
            appearance: AppearanceMode::Light,
            diagnostic_logging_enabled: false,
            allow_file_deletion: true,
            custom_excluded_folders: Vec::new(),
            report_folder: None,
            report_folder_cloud_ok: false,
        }
    }
}

/// What `settings.json` holds on disk. Older files have one `built_in_protections_enabled`
/// switch; when the three new switches are absent it supplies their value (read only, never
/// written back).
#[derive(Deserialize)]
#[serde(default)]
struct RawAppSettings {
    built_in_protections_enabled: Option<bool>,
    skip_system_folders: Option<bool>,
    skip_app_folders: Option<bool>,
    skip_recycle_bin: Option<bool>,
    skip_cloud_folders: bool,
    performance: ScanPerformance,
    appearance: AppearanceMode,
    diagnostic_logging_enabled: bool,
    allow_file_deletion: bool,
    custom_excluded_folders: Vec<PathBuf>,
    report_folder: Option<PathBuf>,
    report_folder_cloud_ok: bool,
}

impl Default for RawAppSettings {
    fn default() -> Self {
        let d = AppSettings::default();
        Self {
            built_in_protections_enabled: None,
            skip_system_folders: None,
            skip_app_folders: None,
            skip_recycle_bin: None,
            skip_cloud_folders: d.skip_cloud_folders,
            performance: d.performance,
            appearance: d.appearance,
            diagnostic_logging_enabled: d.diagnostic_logging_enabled,
            allow_file_deletion: d.allow_file_deletion,
            custom_excluded_folders: d.custom_excluded_folders,
            report_folder: d.report_folder,
            report_folder_cloud_ok: d.report_folder_cloud_ok,
        }
    }
}

impl From<RawAppSettings> for AppSettings {
    fn from(raw: RawAppSettings) -> Self {
        let old = raw.built_in_protections_enabled.unwrap_or(true);
        Self {
            skip_system_folders: raw.skip_system_folders.unwrap_or(old),
            skip_app_folders: raw.skip_app_folders.unwrap_or(old),
            skip_recycle_bin: raw.skip_recycle_bin.unwrap_or(old),
            skip_cloud_folders: raw.skip_cloud_folders,
            performance: raw.performance,
            appearance: raw.appearance,
            diagnostic_logging_enabled: raw.diagnostic_logging_enabled,
            allow_file_deletion: raw.allow_file_deletion,
            custom_excluded_folders: raw.custom_excluded_folders,
            report_folder: raw.report_folder,
            report_folder_cloud_ok: raw.report_folder_cloud_ok,
        }
    }
}

// ---------------------------------------------------------------------------
// Drives and locations (IPC: list_drives, check_locations, get_default_exclusions)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DriveKind {
    Internal,
    Removable,
    Network,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DriveInfo {
    pub id: String,
    pub root: PathBuf,
    pub label: String,
    pub kind: DriveKind,
    /// The drive can be read now. A drive with no media or a locked volume is listed with
    /// `available: false` (zero sizes) instead of being hidden.
    pub available: bool,
    /// The user may tick it. Always false when `!available`; the UI shows it greyed out.
    pub selectable: bool,
    /// The disk is on the USB bus. Such a disk is reported as `Removable` even when Windows
    /// calls it "fixed".
    #[serde(default)]
    pub usb: bool,
    /// Ticked by default: internal drives only, never network or removable.
    pub preselected: bool,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LocationStatus {
    Ok,
    Protected,
    Unreadable,
    Missing,
    Cloud,
    /// Already covered by another selected location (see `LocationCheck::nested_in`).
    NestedIn,
    /// Not a usable absolute folder path (relative, too long, `..`, a file, ...).
    Invalid,
    /// On a drive that is listed but cannot be read now (no media, locked, disconnected).
    Unavailable,
}

/// `check_locations` message for [`LocationStatus::Protected`].
pub const MSG_LOCATION_PROTECTED: &str = "Will be skipped (protected location)";
/// `check_locations` message for [`LocationStatus::Cloud`].
pub const MSG_LOCATION_CLOUD: &str = "Will be skipped (cloud folder)";
/// `check_locations` message for [`LocationStatus::Unavailable`].
pub const MSG_LOCATION_UNAVAILABLE: &str = "This drive is not available right now.";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocationCheck {
    pub path: PathBuf,
    pub status: LocationStatus,
    pub message: String,
    /// For `nested_in`: the selected location that already covers this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nested_in: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DefaultExclusion {
    pub path: PathBuf,
    pub reason: String,
}

// ---------------------------------------------------------------------------
// App state (IPC: get_app_state)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LaunchScreen {
    TrialWelcome,
    TrialExhausted,
    SelectLocations,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppState {
    /// Added with licensing in Phase 7; absent from the JSON until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<LicenceInfo>,
    pub has_previous_scan: bool,
    pub scan_running: bool,
    /// The previous run ended mid-scan (crash, power loss). One-shot: true on the first
    /// `get_app_state` after launch only.
    #[serde(default)]
    pub interrupted_previous: bool,
    /// A corrupt settings file was replaced by defaults. One-shot.
    #[serde(default)]
    pub settings_recovered: bool,
    /// A corrupt snapshot database was set aside and the previous results are gone. One-shot.
    #[serde(default)]
    pub snapshot_recovered: bool,
    /// The snapshot database could not be opened, so scan results are kept in memory only
    /// and lost on exit. Not one-shot: true for the whole session.
    #[serde(default)]
    pub persistence_unavailable: bool,
    pub launch_screen: LaunchScreen,
}

// ---------------------------------------------------------------------------
// Scanning (IPC: start_scan, cancel_scan, events scan-progress / scan-finished)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanConfig {
    pub roots: Vec<PathBuf>,
    pub excluded_folders: Vec<PathBuf>,
    pub use_built_in_protections: bool,
    pub performance: ScanPerformance,
}

/// Coarse scan stage shown to the user. No percentage in V1 (plan section 5).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScanStage {
    Collecting,
    Comparing,
    Finalising,
}

/// Progress reported by a [`DuplicateScanner`] while it runs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanProgress {
    pub stage: ScanStage,
    /// Items processed within the current stage (files found while collecting,
    /// files hashed while comparing).
    pub files_processed: u64,
    /// Raw fixed step 1..=5 (Finding files, Preparing, Quick comparison, Full comparison,
    /// Checking results). Not yet monotonic; the consumer runs it through a step tracker.
    pub step: u8,
    /// Work done and work total within the step (`total == 0`: unknown or no work).
    pub done: u64,
    pub total: u64,
    /// Files in the step's work set (0 = unknown), for the "N of M files" card.
    pub files_total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanStarted {
    pub scan_id: String,
}

/// Payload of the `scan-progress` event.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanProgressEvent {
    pub scan_id: String,
    pub stage: ScanStage,
    pub files_processed: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScanOutcome {
    Completed,
    Cancelled,
    Failed,
}

/// Payload of the `scan-finished` event.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanFinishedEvent {
    pub scan_id: String,
    pub outcome: ScanOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub has_duplicates: bool,
}

// ---------------------------------------------------------------------------
// Scan results (engine output and stored snapshot)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DuplicateFile {
    pub path: PathBuf,
    pub file_name: String,
    pub extension: String,
    pub size_bytes: u64,
    pub modified_timestamp: Option<i64>,
    /// Sub-second part of the modified time as the engine saw it, for the post-scan check
    /// (`core_engine::post_check`) only: never stored or sent to the UI, and cleared once the
    /// check has run.
    #[serde(skip)]
    pub modified_nanos: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DuplicateGroup {
    pub id: String,
    /// Display name: the first file name A–Z (case-insensitive) among the copies.
    pub file_name: String,
    /// Size of one copy.
    pub file_size_bytes: u64,
    /// Space used by extra copies in this group: size × (copies − 1).
    pub extra_copies_bytes: u64,
    /// Copies sorted by full path A–Z (case-insensitive).
    pub files: Vec<DuplicateFile>,
    /// Content hash (BLAKE3, hex) the engine matched the copies on; empty for snapshots
    /// written before it was stored.
    #[serde(default)]
    pub hash: String,
}

impl DuplicateGroup {
    /// Builds a group with the plan section 2 definitions: files sorted by full path,
    /// display name chosen A–Z among the copies, extra-copies bytes derived from the count.
    pub fn new(id: impl Into<String>, file_size_bytes: u64, mut files: Vec<DuplicateFile>) -> Self {
        files.sort_by(|a, b| cmp_path_ci(&a.path, &b.path));
        let file_name = display_name(&files);
        let extra_copies_bytes = file_size_bytes.saturating_mul(extra_copies_of(files.len()));
        Self {
            id: id.into(),
            file_name,
            file_size_bytes,
            extra_copies_bytes,
            files,
            hash: String::new(),
        }
    }

    /// Sets the content hash (builder style, so `new` keeps its signature).
    pub fn with_hash(mut self, hash: impl Into<String>) -> Self {
        self.hash = hash.into();
        self
    }

    pub fn copies(&self) -> usize {
        self.files.len()
    }

    /// Copies beyond the first one: copies − 1.
    pub fn extra_copies(&self) -> u64 {
        extra_copies_of(self.files.len())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanResult {
    pub scan_id: String,
    pub completed_at_utc: String,
    pub scanned_roots: Vec<PathBuf>,
    /// Number of files the engine examined (see the engine adapter for how it is measured).
    pub total_files_scanned: u64,
    /// "Files with Duplicates": number of groups.
    pub total_groups: usize,
    /// "Extra Copies Found": Σ(copies − 1).
    pub extra_copies: u64,
    /// "Space Used by Extra Copies": Σ size × (copies − 1).
    pub extra_copies_bytes: u64,
    /// True when the trial limit removed groups from this result.
    pub trial_limited: bool,
    pub groups: Vec<DuplicateGroup>,
}

/// Summary totals derived from a set of groups (plan section 2 definitions).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GroupTotals {
    pub total_groups: usize,
    pub extra_copies: u64,
    pub extra_copies_bytes: u64,
}

pub fn group_totals(groups: &[DuplicateGroup]) -> GroupTotals {
    groups
        .iter()
        .fold(GroupTotals::default(), |acc, g| GroupTotals {
            total_groups: acc.total_groups + 1,
            extra_copies: acc.extra_copies.saturating_add(g.extra_copies()),
            extra_copies_bytes: acc
                .extra_copies_bytes
                .saturating_add(g.file_size_bytes.saturating_mul(g.extra_copies())),
        })
}

/// Orders groups by display name A–Z (case-insensitive), then by size, then by id.
pub fn cmp_groups_by_name(a: &DuplicateGroup, b: &DuplicateGroup) -> CmpOrdering {
    cmp_str_ci(&a.file_name, &b.file_name)
        .then(a.file_size_bytes.cmp(&b.file_size_bytes))
        .then_with(|| a.id.cmp(&b.id))
}

/// Applies the trial cut (plan section 2): sorts groups by display name A–Z, keeps the
/// first `max_groups`, recomputes the summary totals from the kept groups and sets
/// `trial_limited` when anything was removed.
pub fn apply_trial_limit(mut result: ScanResult, max_groups: usize) -> ScanResult {
    result.groups.sort_by(cmp_groups_by_name);
    let cut = result.groups.len() > max_groups;
    result.groups.truncate(max_groups);
    let totals = group_totals(&result.groups);
    result.total_groups = totals.total_groups;
    result.extra_copies = totals.extra_copies;
    result.extra_copies_bytes = totals.extra_copies_bytes;
    result.trial_limited = result.trial_limited || cut;
    result
}

fn extra_copies_of(copies: usize) -> u64 {
    (copies as u64).saturating_sub(1)
}

fn display_name(files: &[DuplicateFile]) -> String {
    files
        .iter()
        .map(|f| f.file_name.as_str())
        .min_by(|a, b| cmp_str_ci(a, b))
        .unwrap_or_default()
        .to_string()
}

/// Case-insensitive comparison with an exact-match tie-break so the order is total.
fn cmp_str_ci(a: &str, b: &str) -> CmpOrdering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}

fn cmp_path_ci(a: &Path, b: &Path) -> CmpOrdering {
    cmp_str_ci(&a.to_string_lossy(), &b.to_string_lossy())
}

// ---------------------------------------------------------------------------
// Results queries (IPC: get_result_summary, get_filter_options, query_groups)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResultSource {
    Current,
    Previous,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct SkippedSummary {
    pub count: u64,
    pub examples: Vec<String>,
}

/// A selected location that was left out of a scan and why (`reason` is one of `protected`,
/// `cloud`, `app_data`, `unavailable`, `missing`, `unreadable`). `path` is the on-screen form.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkippedLocation {
    pub path: PathBuf,
    pub reason: String,
}

/// Output of `get_result_summary`. Field names follow the IPC contract (`groups`,
/// `extra_bytes`), which shortens the `ScanResult` names.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResultSummary {
    pub scanned_at_utc: String,
    pub roots: Vec<PathBuf>,
    pub groups: u64,
    pub extra_copies: u64,
    pub extra_bytes: u64,
    pub trial_limited: bool,
    pub skipped: SkippedSummary,
    pub changed_during_scan: u64,
    /// Selected locations left out before the scan started.
    #[serde(default)]
    pub skipped_locations: Vec<SkippedLocation>,
    /// Files deleted from this snapshot since the scan (rows in the deletion record).
    #[serde(default)]
    pub deleted_files: u64,
    /// When the last of them was deleted (UTC, RFC 3339); `None` if none were.
    #[serde(default)]
    pub last_deleted_at_utc: Option<String>,
}

/// One row of the deletion log: a file the delete run handled, whether it left its location
/// or was skipped. Use [`DeletionRecord::is_gone`] to tell them apart.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeletionRecord {
    pub at_utc: String,
    pub path: String,
    pub size_bytes: u64,
    pub hash: String,
    pub kept_path: String,
    /// `recycle` or `permanent`.
    pub method: String,
    /// `recycled`, `deleted`, `deleted_permanently_by_windows`, `deleted_unconfirmed`,
    /// `skipped` or `not_attempted`.
    pub result: String,
    #[serde(default)]
    pub run_id: String,
    /// Local time as the CSV shows it: `YYYY-MM-DD HH:MM:SS`.
    #[serde(default)]
    pub at_local: String,
    /// A `Reason::code()` text; empty when there is none.
    #[serde(default)]
    pub reason: String,
    /// `0x...` Windows code, or empty.
    #[serde(default)]
    pub os_code: String,
    #[serde(default)]
    pub windows_user: String,
    #[serde(default)]
    pub pc_name: String,
}

impl DeletionRecord {
    /// True when the file left its location (recycled or permanently deleted).
    pub fn is_gone(&self) -> bool {
        matches!(
            self.result.as_str(),
            "recycled" | "deleted" | "deleted_permanently_by_windows" | "deleted_unconfirmed"
        )
    }
}

/// Facts about the stored scan that are not part of the scan result: its original totals,
/// where its report folder is and how far the deletion log has been written.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanFacts {
    /// Totals at scan time (they do not change when files are deleted).
    pub found_groups: u64,
    pub found_extra_copies: u64,
    pub found_extra_bytes: u64,
    /// The scan was made before files deleted earlier were tracked: copies and bytes are
    /// rebuilt exactly, the group count and the deleted files are not.
    pub found_estimated: bool,
    pub report_dir: Option<PathBuf>,
    pub xlsx_sha256: String,
    pub xlsx_recreated_at: Option<String>,
    pub log_path: Option<PathBuf>,
    pub log_last_id: i64,
    pub log_bytes: u64,
}

/// Counts over the deletion log of the stored scan.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeletionCounts {
    pub recycled: u64,
    pub permanent: u64,
    pub by_windows: u64,
    pub unconfirmed: u64,
    pub skipped: u64,
    pub not_attempted: u64,
    /// Every row, whatever its result.
    pub rows: u64,
    /// Bytes of the files that are gone.
    pub gone_bytes: u64,
}

/// One entry of the File Type filter: a category present in the snapshot and the number of
/// groups that have at least one copy in it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CategoryCount {
    pub key: String,
    pub label: String,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct FilterOptions {
    pub extensions: Vec<String>,
    pub drives: Vec<String>,
    /// Only the categories present, in display order.
    #[serde(default)]
    pub categories: Vec<CategoryCount>,
}

/// "Last modified" filter: a group matches when its newest copy was last modified more than
/// this long ago. Groups with no recorded date never match a non-`Any` value.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum ModifiedFilter {
    #[default]
    #[serde(rename = "any")]
    Any,
    #[serde(rename = "over_1y")]
    Over1Year,
    #[serde(rename = "over_3y")]
    Over3Years,
    #[serde(rename = "over_5y")]
    Over5Years,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    /// Space used by extra copies, highest first (default).
    #[default]
    ExtraSpaceDesc,
    FileNameAsc,
    FileNameDesc,
    SizeDesc,
    SizeAsc,
    CopiesDesc,
    CopiesAsc,
    /// Newest copy first; groups with no date last.
    ModifiedDesc,
}

/// Input of `query_groups`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GroupQuery {
    pub source: ResultSource,
    pub search: String,
    /// Lower-case extensions to keep. The results screen filters by category instead and
    /// leaves this out, so it must be optional.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Category keys (`documents`, `images`, ..., `other`); a group matches when any of its
    /// copies is in one of them.
    #[serde(default)]
    pub categories: Vec<String>,
    pub drives: Vec<String>,
    #[serde(default)]
    pub modified: ModifiedFilter,
    #[serde(default)]
    pub sort: SortBy,
    pub offset: u64,
    pub limit: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileRow {
    /// Stable numeric id of the file row in the stored snapshot. The UI sends this id (never
    /// a path) to `reveal_file` / `open_file` (plan section 4.6).
    pub id: u64,
    pub path: PathBuf,
    pub file_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GroupRow {
    pub id: String,
    pub name: String,
    pub size_bytes: u64,
    pub copies: u64,
    pub files: Vec<FileRow>,
}

/// Output of `query_groups`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GroupPage {
    pub total_matching: u64,
    pub groups: Vec<GroupRow>,
}

// ---------------------------------------------------------------------------
// Scan failure reasons (IPC: scan_status.reason_code, scan-finished.reason)
// ---------------------------------------------------------------------------

/// Why a scan ended as Failed. Drives which PRD state page the UI shows.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScanFailureReason {
    /// A selected drive or folder disappeared during the scan (for example an unplugged USB).
    DriveDisconnected,
    /// A selected folder could not be read (missing or access denied) before the scan.
    FolderNotAccessible,
    /// No usable location was left to scan.
    NoLocations,
    /// The scan worker stopped unexpectedly (panic).
    Crashed,
    /// Any other failure.
    Internal,
}

// ---------------------------------------------------------------------------
// Licensing
// ---------------------------------------------------------------------------

/// The label reports carry before a licence is activated.
pub const TRIAL_REPORT_LABEL: &str = "TRIAL VERSION";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LicenceStatus {
    /// Trial with scans left.
    Trial,
    /// A valid activated licence for this computer.
    Licensed,
    /// Trial scans used up (or the trial data was missing or tampered with).
    TrialExhausted,
    /// A saved licence exists but does not verify (damaged, or for another computer).
    Invalid,
}

/// Everything the UI and the reports need to know about the licence.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LicenceInfo {
    pub status: LicenceStatus,
    /// Organisation from the activated licence; `None` unless `status` is `licensed`.
    pub organisation: Option<String>,
    /// First 16 hex digits (upper case) of SHA-256 of the signed response; licensed only.
    pub licence_id: Option<String>,
    /// `****-****-****-1234`; licensed only.
    pub licence_key_masked: Option<String>,
    pub activated_at_utc: Option<String>,
    pub scans_used: u8,
    pub scans_allowed: u8,
    /// Duplicate groups a trial scan keeps.
    pub max_groups_per_scan: usize,
}

impl LicenceInfo {
    pub fn is_licensed(&self) -> bool {
        self.status == LicenceStatus::Licensed
    }

    pub fn scans_remaining(&self) -> u8 {
        self.scans_allowed.saturating_sub(self.scans_used)
    }

    /// The organisation line for reports: the licensed organisation, else "TRIAL VERSION".
    pub fn report_label(&self) -> String {
        match (&self.status, &self.organisation) {
            (LicenceStatus::Licensed, Some(org)) if !org.trim().is_empty() => org.clone(),
            _ => TRIAL_REPORT_LABEL.to_string(),
        }
    }
}

/// Why a licence action failed. The UI maps each to its own dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LicenceError {
    /// The licence key is not in the `CVCA-XXXX-XXXX-XXXX-XXXX` form or its check digit fails.
    InvalidKey,
    /// The organisation name is empty, too long or has control characters.
    InvalidOrganisation,
    /// The activation response is damaged, forged or not for this key.
    InvalidResponse,
    /// The response is valid but was issued for another computer.
    WrongComputer,
    /// The licence could not be saved.
    Storage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivationRequest {
    pub request_version: u8,
    pub machine_id: String,
    pub licence_key: String,
    /// Organisation name to appear on reports; the issuer signs it into the response.
    #[serde(default)]
    pub organisation_name: String,
    pub created_at_utc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivationResponse {
    pub response_version: u8,
    pub machine_id: String,
    pub licence_key: String,
    pub organisation_name: String,
    pub issued_at_utc: String,
    pub signature_hex: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReportFormat {
    Pdf,
    Excel,
}

// ---------------------------------------------------------------------------
// Service traits
// ---------------------------------------------------------------------------

/// A finished scan plus what the engine reported about files it could not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanOutput {
    pub result: ScanResult,
    /// Files or folders the engine skipped (locked, unreadable, ...): warnings plus errors.
    pub skipped_count: u64,
    /// The first few engine messages, for the log only. They can contain paths and OS text,
    /// so they are never shown to the user.
    pub skipped_messages: Vec<String>,
}

/// Decoupled duplicate scanning engine contract.
pub trait DuplicateScanner: Send + Sync {
    fn list_drives(&self) -> DomainResult<Vec<DriveInfo>>;

    /// Like [`DuplicateScanner::scan`], also reporting skipped files. Engines that do not
    /// track them can rely on this default (nothing skipped).
    fn scan_detailed(
        &self,
        config: &ScanConfig,
        cancel_flag: Arc<AtomicBool>,
        on_progress: &(dyn Fn(ScanProgress) + Send + Sync),
    ) -> DomainResult<ScanOutput> {
        Ok(ScanOutput {
            result: self.scan(config, cancel_flag, on_progress)?,
            skipped_count: 0,
            skipped_messages: Vec::new(),
        })
    }

    fn scan(
        &self,
        config: &ScanConfig,
        cancel_flag: Arc<AtomicBool>,
        on_progress: &(dyn Fn(ScanProgress) + Send + Sync),
    ) -> DomainResult<ScanResult>;
}

/// Decoupled licensing & trial management contract.
pub trait LicenseProvider: Send + Sync {
    /// Current licence state. Never fails: unreadable or tampered trial data reads as exhausted.
    fn info(&self) -> LicenceInfo;
    /// False once the trial is used up (or the licence is invalid).
    fn can_start_scan(&self) -> bool;
    /// `Some(n)` while on the trial (keep only the first `n` groups), `None` when licensed.
    fn trial_group_limit(&self) -> Option<usize>;
    /// Counts a completed scan against the trial; a no-op when licensed.
    fn record_completed_scan(&self);
    fn create_request(
        &self,
        licence_key: &str,
        organisation: &str,
    ) -> Result<ActivationRequest, LicenceError>;
    fn activate(&self, response: &ActivationResponse) -> Result<LicenceInfo, LicenceError>;
}

/// What a report needs besides the scan result itself.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReportMeta {
    /// The licensed organisation, or "TRIAL VERSION" before activation.
    pub organisation_label: String,
    /// Files the scan could not read (stored with the snapshot).
    pub unreadable_count: u64,
    /// Selected locations left out of the scan.
    pub skipped_locations: Vec<SkippedLocation>,
    /// Files deleted since the scan, oldest first (empty when none were).
    pub deletions: Vec<DeletionRecord>,
}

impl ReportMeta {
    /// True while the report carries the trial label (banner and watermark on every page).
    pub fn is_trial(&self) -> bool {
        self.organisation_label.trim() == TRIAL_REPORT_LABEL
    }
}

/// Decoupled report & diagnostic export contract.
pub trait ReportExporter: Send + Sync {
    fn export_report(
        &self,
        result: &ScanResult,
        meta: &ReportMeta,
        format: ReportFormat,
        output_path: &std::path::Path,
    ) -> DomainResult<()>;

    /// Rough number of pages the PDF will have, without building it.
    fn estimate_pdf_pages(&self, result: &ScanResult) -> u32;

    fn export_diagnostic_logs(
        &self,
        log_dir: &std::path::Path,
        output_zip: &std::path::Path,
    ) -> DomainResult<()>;
}

/// Decoupled atomic persistence for the last completed scan (Previous Scan Results).
/// Phase 1 plugs in the SQLite snapshot store behind this trait.
pub trait ScanHistoryStore: Send + Sync {
    fn load_latest(&self) -> DomainResult<Option<ScanResult>>;
    /// Replaces the stored snapshot atomically; a failed save keeps the old one.
    fn save_latest(&self, result: &ScanResult) -> DomainResult<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The exact object `ui/app/wire/results.js` buildQuery() sends (no `extensions`).
    #[test]
    fn group_query_accepts_the_results_screen_shape() {
        let ui = r#"{"source":"current","search":"","categories":[],"drives":[],
            "modified":"any","sort":"extra_space_desc","offset":0,"limit":100}"#;
        let q: GroupQuery = serde_json::from_str(ui).expect("results screen query must parse");
        assert!(q.extensions.is_empty());
        assert_eq!(q.limit, 100);
    }

    fn file(path: &str, size: u64) -> DuplicateFile {
        let p = PathBuf::from(path);
        DuplicateFile {
            file_name: p.file_name().unwrap().to_string_lossy().into_owned(),
            extension: p
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default(),
            path: p,
            size_bytes: size,
            modified_timestamp: None,
            modified_nanos: None,
        }
    }

    fn group(id: &str, size: u64, paths: &[&str]) -> DuplicateGroup {
        DuplicateGroup::new(id, size, paths.iter().map(|p| file(p, size)).collect())
    }

    fn result(groups: Vec<DuplicateGroup>) -> ScanResult {
        let totals = group_totals(&groups);
        ScanResult {
            scan_id: "scan-1".into(),
            completed_at_utc: "2026-12-06T00:00:00Z".into(),
            scanned_roots: vec![PathBuf::from(r"D:\")],
            total_files_scanned: 100,
            total_groups: totals.total_groups,
            extra_copies: totals.extra_copies,
            extra_copies_bytes: totals.extra_copies_bytes,
            trial_limited: false,
            groups,
        }
    }

    #[test]
    fn group_display_name_is_first_name_case_insensitive_and_files_sorted_by_path() {
        let g = group(
            "g1",
            10,
            &[r"C:\a\zeta.txt", r"C:\z\Alpha.txt", r"C:\B\beta.txt"],
        );
        assert_eq!(g.file_name, "Alpha.txt");
        let paths: Vec<_> = g.files.iter().map(|f| f.path.clone()).collect();
        assert_eq!(
            paths,
            vec![
                PathBuf::from(r"C:\a\zeta.txt"),
                PathBuf::from(r"C:\B\beta.txt"),
                PathBuf::from(r"C:\z\Alpha.txt"),
            ]
        );
    }

    #[test]
    fn extra_copies_maths_for_group_of_three() {
        let g = group("g1", 1000, &[r"C:\a.bin", r"C:\b.bin", r"C:\c.bin"]);
        assert_eq!(g.copies(), 3);
        assert_eq!(g.extra_copies(), 2);
        assert_eq!(g.extra_copies_bytes, 2000);
        let totals = group_totals(&[g]);
        assert_eq!(
            totals,
            GroupTotals {
                total_groups: 1,
                extra_copies: 2,
                extra_copies_bytes: 2000
            }
        );
    }

    #[test]
    fn trial_limit_keeps_first_groups_a_to_z_and_recomputes_totals() {
        let groups = vec![
            group("g1", 100, &[r"C:\x\delta.txt", r"C:\y\delta.txt"]),
            group(
                "g2",
                10,
                &[r"C:\x\Bravo.txt", r"C:\y\bravo.txt", r"C:\z\b.txt"],
            ),
            group("g3", 5, &[r"C:\x\alpha.txt", r"C:\y\alpha.txt"]),
            group("g4", 7, &[r"C:\x\charlie.txt", r"C:\y\charlie.txt"]),
        ];
        let limited = apply_trial_limit(result(groups), 2);

        let names: Vec<_> = limited
            .groups
            .iter()
            .map(|g| g.file_name.as_str())
            .collect();
        assert_eq!(names, vec!["alpha.txt", "b.txt"]);
        assert!(limited.trial_limited);
        assert_eq!(limited.total_groups, 2);
        // alpha: 1 extra × 5; b.txt group: 2 extra × 10.
        assert_eq!(limited.extra_copies, 3);
        assert_eq!(limited.extra_copies_bytes, 5 + 20);
        assert_eq!(limited.total_files_scanned, 100);
    }

    #[test]
    fn trial_limit_keeps_the_group_hash() {
        let groups = vec![
            group("g1", 10, &[r"C:\a\x.txt", r"C:\b\x.txt"]).with_hash("h1"),
            group("g2", 10, &[r"C:\a\y.txt", r"C:\b\y.txt"]).with_hash("h2"),
        ];
        let limited = apply_trial_limit(result(groups), 1);
        assert_eq!(limited.groups[0].hash, "h1");
    }

    #[test]
    fn old_snapshots_without_hash_deserialize() {
        let g: DuplicateGroup = serde_json::from_str(
            r#"{"id":"g","file_name":"a","file_size_bytes":1,"extra_copies_bytes":0,"files":[]}"#,
        )
        .unwrap();
        assert_eq!(g.hash, "");
    }

    #[test]
    fn trial_limit_ties_break_on_size_then_id() {
        let groups = vec![
            group("g3", 20, &[r"C:\a\same.txt", r"C:\b\same.txt"]),
            group("g2", 10, &[r"C:\c\same.txt", r"C:\d\same.txt"]),
            group("g1", 20, &[r"C:\e\same.txt", r"C:\f\same.txt"]),
        ];
        let limited = apply_trial_limit(result(groups), 10);
        let ids: Vec<_> = limited.groups.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["g2", "g1", "g3"]);
        assert!(!limited.trial_limited);
    }

    #[test]
    fn trial_limit_not_flagged_when_nothing_cut() {
        let groups = vec![group("g1", 4, &[r"C:\a.txt", r"C:\b.txt"])];
        let limited = apply_trial_limit(result(groups), 50);
        assert!(!limited.trial_limited);
        assert_eq!(limited.total_groups, 1);
        assert_eq!(limited.extra_copies, 1);
        assert_eq!(limited.extra_copies_bytes, 4);

        let empty = apply_trial_limit(result(vec![]), 50);
        assert!(!empty.trial_limited);
        assert_eq!(empty.total_groups, 0);
    }

    fn json<T: Serialize>(v: T) -> String {
        serde_json::to_string(&v).unwrap()
    }

    #[test]
    fn enums_serialize_to_contract_strings() {
        assert_eq!(json(ScanPerformance::Low), r#""low""#);
        assert_eq!(json(ScanPerformance::Balanced), r#""balanced""#);
        assert_eq!(json(ScanPerformance::High), r#""high""#);
        assert_eq!(ScanPerformance::default(), ScanPerformance::Balanced);

        assert_eq!(json(AppearanceMode::Light), r#""light""#);
        assert_eq!(json(AppearanceMode::Dark), r#""dark""#);
        assert_eq!(json(AppearanceMode::System), r#""system""#);
        assert_eq!(AppearanceMode::default(), AppearanceMode::Light);

        assert_eq!(json(DriveKind::Internal), r#""internal""#);
        assert_eq!(json(DriveKind::Removable), r#""removable""#);
        assert_eq!(json(DriveKind::Network), r#""network""#);

        assert_eq!(json(LocationStatus::Ok), r#""ok""#);
        assert_eq!(json(LocationStatus::Protected), r#""protected""#);
        assert_eq!(json(LocationStatus::Unreadable), r#""unreadable""#);
        assert_eq!(json(LocationStatus::Missing), r#""missing""#);
        assert_eq!(json(LocationStatus::Cloud), r#""cloud""#);
        assert_eq!(json(LocationStatus::NestedIn), r#""nested_in""#);
        assert_eq!(json(LocationStatus::Invalid), r#""invalid""#);
        assert_eq!(json(LocationStatus::Unavailable), r#""unavailable""#);

        assert_eq!(json(LaunchScreen::TrialWelcome), r#""trial_welcome""#);
        assert_eq!(json(LaunchScreen::TrialExhausted), r#""trial_exhausted""#);
        assert_eq!(json(LaunchScreen::SelectLocations), r#""select_locations""#);

        assert_eq!(json(ScanStage::Collecting), r#""collecting""#);
        assert_eq!(json(ScanStage::Comparing), r#""comparing""#);
        assert_eq!(json(ScanStage::Finalising), r#""finalising""#);

        assert_eq!(json(ScanOutcome::Completed), r#""completed""#);
        assert_eq!(json(ScanOutcome::Cancelled), r#""cancelled""#);
        assert_eq!(json(ScanOutcome::Failed), r#""failed""#);

        assert_eq!(json(ResultSource::Current), r#""current""#);
        assert_eq!(json(ResultSource::Previous), r#""previous""#);

        assert_eq!(json(ModifiedFilter::Any), r#""any""#);
        assert_eq!(json(ModifiedFilter::Over1Year), r#""over_1y""#);
        assert_eq!(json(ModifiedFilter::Over3Years), r#""over_3y""#);
        assert_eq!(json(ModifiedFilter::Over5Years), r#""over_5y""#);

        assert_eq!(json(SortBy::FileNameAsc), r#""file_name_asc""#);
        assert_eq!(json(SortBy::CopiesAsc), r#""copies_asc""#);

        assert_eq!(json(ReportFormat::Excel), r#""excel""#);
        assert_eq!(json(ReportFormat::Pdf), r#""pdf""#);
    }

    #[test]
    fn settings_round_trip_and_missing_fields_use_defaults() {
        let s = AppSettings {
            skip_system_folders: false,
            skip_app_folders: true,
            skip_recycle_bin: false,
            skip_cloud_folders: false,
            performance: ScanPerformance::High,
            appearance: AppearanceMode::Dark,
            diagnostic_logging_enabled: true,
            allow_file_deletion: false,
            custom_excluded_folders: vec![PathBuf::from(r"D:\Archive")],
            report_folder: Some(PathBuf::from(r"D:\Reports\ClearVault Reports")),
            report_folder_cloud_ok: true,
        };
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<AppSettings>(&text).unwrap(), s);

        let partial: AppSettings =
            serde_json::from_str(r#"{"performance":"low","appearance":"system"}"#).unwrap();
        assert_eq!(partial.performance, ScanPerformance::Low);
        assert_eq!(partial.appearance, AppearanceMode::System);
        assert!(
            partial.skip_system_folders && partial.skip_app_folders && partial.skip_recycle_bin
        );
        // An old settings file without the cloud switch means on, even with the old switch off.
        assert!(partial.skip_cloud_folders);
        let old_off: AppSettings =
            serde_json::from_str(r#"{"built_in_protections_enabled":false}"#).unwrap();
        assert!(old_off.skip_cloud_folders);
        assert!(!partial.diagnostic_logging_enabled);
        // Older settings files without the delete switch mean on.
        assert!(partial.allow_file_deletion);
        assert!(partial.custom_excluded_folders.is_empty());

        let empty: AppSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, AppSettings::default());
    }

    #[test]
    fn old_settings_without_report_fields_load_with_none_and_false() {
        let old: AppSettings = serde_json::from_str(r#"{"performance":"high"}"#).unwrap();
        assert_eq!(old.report_folder, None);
        assert!(!old.report_folder_cloud_ok);
    }

    #[test]
    fn is_gone_is_true_only_for_files_that_left() {
        let rec = |r: &str| DeletionRecord {
            result: r.into(),
            ..Default::default()
        };
        for gone in [
            "recycled",
            "deleted",
            "deleted_permanently_by_windows",
            "deleted_unconfirmed",
        ] {
            assert!(rec(gone).is_gone(), "{gone}");
        }
        for kept in ["skipped", "not_attempted", ""] {
            assert!(!rec(kept).is_gone(), "{kept}");
        }
    }

    #[test]
    fn allow_file_deletion_defaults_on_and_false_round_trips() {
        assert!(AppSettings::default().allow_file_deletion);
        let off: AppSettings = serde_json::from_str(r#"{"allow_file_deletion":false}"#).unwrap();
        assert!(!off.allow_file_deletion);
        let text = serde_json::to_string(&off).unwrap();
        assert!(
            !serde_json::from_str::<AppSettings>(&text)
                .unwrap()
                .allow_file_deletion
        );
        let no_field: AppSettings = serde_json::from_str(r#"{"performance":"high"}"#).unwrap();
        assert!(no_field.allow_file_deletion);
    }

    #[test]
    fn old_protection_switch_migrates_to_all_three() {
        let off: AppSettings =
            serde_json::from_str(r#"{"built_in_protections_enabled":false}"#).unwrap();
        assert!(!off.skip_system_folders && !off.skip_app_folders && !off.skip_recycle_bin);
        let on: AppSettings =
            serde_json::from_str(r#"{"built_in_protections_enabled":true}"#).unwrap();
        assert!(on.skip_system_folders && on.skip_app_folders && on.skip_recycle_bin);
        // New fields win over the old one; the old one is not written back.
        let mixed: AppSettings = serde_json::from_str(
            r#"{"built_in_protections_enabled":false,"skip_app_folders":true}"#,
        )
        .unwrap();
        assert!(!mixed.skip_system_folders && mixed.skip_app_folders && !mixed.skip_recycle_bin);
        assert!(!serde_json::to_string(&mixed)
            .unwrap()
            .contains("built_in_protections_enabled"));
    }

    #[test]
    fn scan_finished_reason_is_optional() {
        let ev = ScanFinishedEvent {
            scan_id: "s".into(),
            outcome: ScanOutcome::Completed,
            reason: None,
            has_duplicates: true,
        };
        assert_eq!(
            json(&ev),
            r#"{"scan_id":"s","outcome":"completed","has_duplicates":true}"#
        );
        let back: ScanFinishedEvent =
            serde_json::from_str(r#"{"scan_id":"s","outcome":"failed","has_duplicates":false}"#)
                .unwrap();
        assert_eq!(back.reason, None);
        assert_eq!(back.outcome, ScanOutcome::Failed);
    }

    #[test]
    fn drive_info_serializes_with_contract_fields() {
        let d = DriveInfo {
            id: "C".into(),
            root: PathBuf::from(r"C:\"),
            label: "Local Disk".into(),
            kind: DriveKind::Internal,
            available: true,
            selectable: true,
            usb: false,
            preselected: true,
            total_bytes: 10,
            free_bytes: 5,
        };
        let v: serde_json::Value = serde_json::to_value(&d).unwrap();
        let mut keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            vec![
                "available",
                "free_bytes",
                "id",
                "kind",
                "label",
                "preselected",
                "root",
                "selectable",
                "total_bytes",
                "usb"
            ]
        );
    }

    fn round_trip<T>(value: &T) -> T
    where
        T: Serialize + serde::de::DeserializeOwned,
    {
        serde_json::from_str(&serde_json::to_string(value).unwrap()).unwrap()
    }

    #[test]
    fn sort_by_has_eight_options_with_contract_names() {
        let all = [
            (SortBy::ExtraSpaceDesc, "extra_space_desc"),
            (SortBy::ModifiedDesc, "modified_desc"),
            (SortBy::FileNameAsc, "file_name_asc"),
            (SortBy::FileNameDesc, "file_name_desc"),
            (SortBy::SizeDesc, "size_desc"),
            (SortBy::SizeAsc, "size_asc"),
            (SortBy::CopiesDesc, "copies_desc"),
            (SortBy::CopiesAsc, "copies_asc"),
        ];
        for (sort, name) in all {
            assert_eq!(json(sort), format!("\"{name}\""));
            assert_eq!(round_trip(&sort), sort);
        }
        assert_eq!(SortBy::default(), SortBy::ExtraSpaceDesc);
    }

    #[test]
    fn group_query_round_trips() {
        let q = GroupQuery {
            source: ResultSource::Previous,
            search: "invoice \u{0d2e}".into(),
            extensions: vec!["pdf".into(), "xlsx".into()],
            categories: vec!["documents".into()],
            drives: vec!["D".into()],
            modified: ModifiedFilter::Over3Years,
            sort: SortBy::CopiesDesc,
            offset: 100,
            limit: 100,
        };
        assert_eq!(round_trip(&q), q);
        let v = serde_json::to_value(&q).unwrap();
        assert_eq!(v["source"], "previous");
        assert_eq!(v["modified"], "over_3y");
        assert_eq!(v["sort"], "copies_desc");
    }

    #[test]
    fn group_page_round_trips_with_numeric_file_ids() {
        let page = GroupPage {
            total_matching: 2,
            groups: vec![GroupRow {
                id: "grp-00001".into(),
                name: "a.pdf".into(),
                size_bytes: 10,
                copies: 2,
                files: vec![
                    FileRow {
                        id: 1,
                        path: PathBuf::from(r"C:\x\a.pdf"),
                        file_name: "a.pdf".into(),
                    },
                    FileRow {
                        id: 2,
                        path: PathBuf::from(r"D:\y\a.pdf"),
                        file_name: "a.pdf".into(),
                    },
                ],
            }],
        };
        assert_eq!(round_trip(&page), page);
        let v = serde_json::to_value(&page).unwrap();
        assert_eq!(v["groups"][0]["files"][1]["id"], 2);
        assert_eq!(v["total_matching"], 2);
    }

    #[test]
    fn result_summary_and_filter_options_round_trip() {
        let summary = ResultSummary {
            scanned_at_utc: "2026-12-06T10:00:00Z".into(),
            roots: vec![PathBuf::from(r"D:\Clients")],
            groups: 3,
            extra_copies: 5,
            extra_bytes: 1024,
            trial_limited: true,
            skipped: SkippedSummary {
                count: 2,
                examples: vec![r"D:\locked.dat".into()],
            },
            changed_during_scan: 1,
            skipped_locations: vec![SkippedLocation {
                path: PathBuf::from(r"C:\Windows"),
                reason: "protected".into(),
            }],
            deleted_files: 2,
            last_deleted_at_utc: Some("2026-12-07T09:00:00Z".into()),
        };
        assert_eq!(round_trip(&summary), summary);
        let options = FilterOptions {
            extensions: vec!["pdf".into()],
            drives: vec!["C".into(), "D".into()],
            categories: vec![CategoryCount {
                key: "documents".into(),
                label: "Documents".into(),
                count: 3,
            }],
        };
        assert_eq!(round_trip(&options), options);
        assert!(FilterOptions::default().extensions.is_empty());
    }

    #[test]
    fn scan_failure_reason_uses_snake_case() {
        let all = [
            (ScanFailureReason::DriveDisconnected, "drive_disconnected"),
            (
                ScanFailureReason::FolderNotAccessible,
                "folder_not_accessible",
            ),
            (ScanFailureReason::NoLocations, "no_locations"),
            (ScanFailureReason::Crashed, "crashed"),
            (ScanFailureReason::Internal, "internal"),
        ];
        for (reason, name) in all {
            assert_eq!(json(reason), format!("\"{name}\""));
            assert_eq!(round_trip(&reason), reason);
        }
    }
}
