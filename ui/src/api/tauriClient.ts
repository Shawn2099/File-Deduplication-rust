import { invoke } from "@tauri-apps/api/core";
import type { DriveInfo, LicenseState } from "../types/domain";

/**
 * Isolated IPC boundary so UI pages/components never depend directly on Tauri internals.
 */
export const backendApi = {
  getLicenseStatus: () => invoke<LicenseState>("get_license_status"),
  listDrives: () => invoke<DriveInfo[]>("list_drives"),
};
