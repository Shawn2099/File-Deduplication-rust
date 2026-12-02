export type SortBy =
  | "file_name_asc"
  | "file_name_desc"
  | "size_desc"
  | "size_asc"
  | "copies_desc"
  | "copies_asc";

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

export interface DriveInfo {
  path: string;
  label: string;
  is_system_drive: boolean;
  is_removable: boolean;
  total_bytes: number;
  available_bytes: number;
}
