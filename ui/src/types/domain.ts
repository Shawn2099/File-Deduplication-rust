// Mirror of `crates/domain` IPC types (snake_case JSON).
// Contract: docs/plan/IMPLEMENTATION_PLAN.md section 5. Keep both sides in sync.
// u64 values arrive as JSON numbers; paths arrive as strings.

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

export type ScanPerformance = "low" | "balanced" | "high";

export type AppearanceMode = "light" | "dark" | "system";

export interface AppSettings {
  built_in_protections_enabled: boolean;
  performance: ScanPerformance;
  appearance: AppearanceMode;
  diagnostic_logging_enabled: boolean;
  custom_excluded_folders: string[];
}

// ---------------------------------------------------------------------------
// Licensing and app state
// ---------------------------------------------------------------------------

export type LicenseState =
  | {
      status: "trial";
      scans_used: number;
      scans_limit: number;
      max_groups_per_scan: number;
    }
  | {
      status: "trial_exhausted";
      scans_used: number;
      scans_limit: number;
    }
  | {
      status: "activated";
      organisation_name: string;
      licence_key_masked: string;
      activated_at_utc: string;
    };

export type LaunchScreen = "trial_welcome" | "trial_exhausted" | "select_locations";

export interface AppState {
  licence: LicenseState;
  has_previous_scan: boolean;
  scan_running: boolean;
  launch_screen: LaunchScreen;
}

// ---------------------------------------------------------------------------
// Drives and locations
// ---------------------------------------------------------------------------

export type DriveKind = "internal" | "removable" | "network";

export interface DriveInfo {
  id: string;
  root: string;
  label: string;
  kind: DriveKind;
  available: boolean;
  preselected: boolean;
  total_bytes: number;
  free_bytes: number;
}

export type LocationStatus = "ok" | "protected" | "unreadable" | "missing" | "cloud";

export interface LocationCheck {
  path: string;
  status: LocationStatus;
  message: string;
}

export interface DefaultExclusion {
  path: string;
  reason: string;
}

// ---------------------------------------------------------------------------
// Scanning
// ---------------------------------------------------------------------------

export type ScanStage = "collecting" | "comparing" | "finalising";

export interface ScanStarted {
  scan_id: string;
}

/** Payload of the `scan-progress` event. */
export interface ScanProgressEvent {
  scan_id: string;
  stage: ScanStage;
  files_processed: number;
  elapsed_ms: number;
}

export type ScanOutcome = "completed" | "cancelled" | "failed";

/** Payload of the `scan-finished` event. */
export interface ScanFinishedEvent {
  scan_id: string;
  outcome: ScanOutcome;
  reason?: string;
  has_duplicates: boolean;
}

// ---------------------------------------------------------------------------
// Results
// ---------------------------------------------------------------------------

export type ResultSource = "current" | "previous";

export interface SkippedSummary {
  count: number;
  examples: string[];
}

export interface ResultSummary {
  scanned_at_utc: string;
  roots: string[];
  groups: number;
  extra_copies: number;
  extra_bytes: number;
  trial_limited: boolean;
  skipped: SkippedSummary;
  changed_during_scan: number;
}

export interface FilterOptions {
  extensions: string[];
  drives: string[];
}

export type SizeFilter = "any" | "lt1mb" | "1to100mb" | "100mbto1gb" | "gt1gb";

export type SortBy =
  | "file_name_asc"
  | "file_name_desc"
  | "size_desc"
  | "size_asc"
  | "copies_desc"
  | "copies_asc";

export interface GroupQuery {
  source: ResultSource;
  search: string;
  extensions: string[];
  drives: string[];
  size: SizeFilter;
  sort: SortBy;
  offset: number;
  limit: number;
}

export interface FileRow {
  id: string;
  path: string;
  file_name: string;
}

export interface GroupRow {
  id: string;
  name: string;
  size_bytes: number;
  copies: number;
  files: FileRow[];
}

export interface GroupPage {
  total_matching: number;
  groups: GroupRow[];
}

export type ReportFormat = "pdf" | "excel";
