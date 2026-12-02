//! Shared domain models, error types, and decoupled service traits for ClearVault CA.
//!
//! This crate has zero dependencies on UI frameworks, Tauri, or specific scan/export engines.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use thiserror::Error;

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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScanPerformance {
    Balanced,
    Fast,
    LowImpact,
}

impl Default for ScanPerformance {
    fn default() -> Self {
        Self::Balanced
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMode {
    Light,
}

impl Default for AppearanceMode {
    fn default() -> Self {
        Self::Light
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub built_in_protections_enabled: bool,
    pub performance: ScanPerformance,
    pub appearance: AppearanceMode,
    pub diagnostic_logging_enabled: bool,
    pub custom_excluded_folders: Vec<PathBuf>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            built_in_protections_enabled: true,
            performance: ScanPerformance::Balanced,
            appearance: AppearanceMode::Light,
            diagnostic_logging_enabled: false,
            custom_excluded_folders: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveInfo {
    pub path: PathBuf,
    pub label: String,
    pub is_system_drive: bool,
    pub is_removable: bool,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanConfig {
    pub roots: Vec<PathBuf>,
    pub excluded_folders: Vec<PathBuf>,
    pub use_built_in_protections: bool,
    pub performance: ScanPerformance,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanStage {
    Preparing,
    CollectingFiles,
    GroupingBySize,
    HashingPrecheck,
    HashingFullContent,
    Finalizing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgress {
    pub stage: ScanStage,
    pub files_discovered: u64,
    pub files_processed: u64,
    pub current_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateFile {
    pub path: PathBuf,
    pub file_name: String,
    pub extension: String,
    pub size_bytes: u64,
    pub modified_timestamp: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub id: String,
    pub file_name: String,
    pub file_size_bytes: u64,
    pub recoverable_bytes: u64,
    pub files: Vec<DuplicateFile>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    FileNameAsc,
    FileNameDesc,
    SizeDesc,
    SizeAsc,
    CopiesDesc,
    CopiesAsc,
}

impl Default for SortBy {
    fn default() -> Self {
        Self::FileNameAsc
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanResult {
    pub scan_id: String,
    pub completed_at_utc: String,
    pub scanned_roots: Vec<PathBuf>,
    pub total_files_scanned: u64,
    pub total_groups: usize,
    pub total_duplicate_files: usize,
    pub total_recoverable_bytes: u64,
    pub is_trial_truncated: bool,
    pub groups: Vec<DuplicateGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LicenseState {
    Trial {
        scans_used: u8,
        scans_limit: u8,
        max_groups_per_scan: usize,
    },
    TrialExhausted {
        scans_used: u8,
        scans_limit: u8,
    },
    Activated {
        organisation_name: String,
        licence_key_masked: String,
        activated_at_utc: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivationRequest {
    pub request_version: u8,
    pub machine_id: String,
    pub licence_key: String,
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

/// Decoupled duplicate scanning engine contract.
pub trait DuplicateScanner: Send + Sync {
    fn list_drives(&self) -> DomainResult<Vec<DriveInfo>>;

    fn scan(
        &self,
        config: &ScanConfig,
        cancel_flag: Arc<AtomicBool>,
        on_progress: &(dyn Fn(ScanProgress) + Send + Sync),
    ) -> DomainResult<ScanResult>;
}

/// Decoupled licensing & trial management contract.
pub trait LicenseProvider: Send + Sync {
    fn status(&self) -> DomainResult<LicenseState>;
    fn can_start_scan(&self) -> DomainResult<bool>;
    fn record_completed_trial_scan(&self) -> DomainResult<LicenseState>;
    fn create_offline_request(&self, licence_key: &str) -> DomainResult<ActivationRequest>;
    fn activate_offline(&self, response: &ActivationResponse) -> DomainResult<LicenseState>;
}

/// Decoupled report & diagnostic export contract.
pub trait ReportExporter: Send + Sync {
    fn export_report(
        &self,
        result: &ScanResult,
        format: ReportFormat,
        organisation_label: &str,
        output_path: &std::path::Path,
    ) -> DomainResult<()>;

    fn export_diagnostic_logs(
        &self,
        log_dir: &std::path::Path,
        output_zip: &std::path::Path,
    ) -> DomainResult<()>;
}

/// Decoupled atomic persistence for Previous Scan Results.
pub trait ScanHistoryStore: Send + Sync {
    fn load_latest(&self) -> DomainResult<Option<ScanResult>>;
    fn save_latest(&self, result: &ScanResult) -> DomainResult<()>;
}
