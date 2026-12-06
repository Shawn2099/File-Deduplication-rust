//! Settings and location checks.
//! WP1.C: validation and an atomic `settings.json` write, and `check_locations`.
//! WP2.A adds the protected and cloud location statuses and the default-exclusions data.

use crate::error::{ErrorCode, IpcError, IpcResult};
use crate::state::{load_settings, save_settings_atomic};
use core_engine::roots::{self, PathProblem, MAX_PATH_CHARS};
use domain::{AppSettings, DefaultExclusion, LocationCheck, LocationStatus};
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Most locations one `check_locations` call accepts.
const MAX_CHECK_PATHS: usize = 64;
/// Most custom excluded folders a user can save.
const MAX_CUSTOM_EXCLUDED: usize = 500;

#[tauri::command]
pub fn get_settings(app: AppHandle) -> AppSettings {
    load_settings(&app)
}

#[tauri::command]
pub fn save_settings(app: AppHandle, settings: AppSettings) -> IpcResult<()> {
    let settings = validate_settings(settings)?;
    save_settings_atomic(&app, &settings)
}

fn invalid_input(message: impl Into<String>) -> IpcError {
    IpcError::new(ErrorCode::InvalidInput, message)
}

/// Checks the settings a user wants to save and returns them cleaned up: custom excluded
/// folders are tidied (separators, trailing slash) and de-duplicated case-insensitively, the
/// first spelling winning. Anything unacceptable is an `invalid_input` error with a friendly
/// message that does not echo the path.
pub fn validate_settings(mut settings: AppSettings) -> IpcResult<AppSettings> {
    if settings.custom_excluded_folders.len() > MAX_CUSTOM_EXCLUDED {
        return Err(invalid_input(format!(
            "You can exclude up to {MAX_CUSTOM_EXCLUDED} folders. Remove some and try again."
        )));
    }
    let mut seen = HashSet::new();
    let mut cleaned = Vec::with_capacity(settings.custom_excluded_folders.len());
    for folder in &settings.custom_excluded_folders {
        if let Err(problem) = roots::validate_absolute(&folder.to_string_lossy()) {
            return Err(invalid_input(format!(
                "An excluded folder is not valid. {}",
                location_message(problem)
            )));
        }
        // Both succeed: validate_absolute just accepted the path.
        if let (Some(key), Some(path)) = (roots::path_key(folder), roots::normalize_path(folder)) {
            if seen.insert(key) {
                cleaned.push(path);
            }
        }
    }
    settings.custom_excluded_folders = cleaned;
    Ok(settings)
}

fn location_message(problem: PathProblem) -> String {
    match problem {
        PathProblem::Empty => "The folder path is empty.".to_owned(),
        PathProblem::TooLong => format!("The path is longer than {MAX_PATH_CHARS} characters."),
        PathProblem::NotAbsolute => {
            "Use a full path that starts with a drive letter or a network share.".to_owned()
        }
        PathProblem::ParentComponent => "The path must not contain \"..\".".to_owned(),
        PathProblem::InvalidCharacters => {
            "The path contains characters Windows does not allow.".to_owned()
        }
    }
}

/// Checks each path: `ok`, `missing`, `unreadable`, `nested_in` (already covered by another
/// selected location, see `LocationCheck::nested_in`) or `invalid`. Results are in input
/// order. More than 64 paths is an `invalid_input` error.
// WP2.A: `protected` and `cloud` statuses (LocationStatus already has the variants).
#[tauri::command]
pub async fn check_locations(paths: Vec<String>) -> IpcResult<Vec<LocationCheck>> {
    if paths.len() > MAX_CHECK_PATHS {
        return Err(invalid_input(format!(
            "You can check up to {MAX_CHECK_PATHS} locations at a time."
        )));
    }
    tauri::async_runtime::spawn_blocking(move || check_locations_blocking(paths))
        .await
        .map_err(|_| IpcError::from_code(ErrorCode::Internal))
}

fn result(path: &str, status: LocationStatus, message: impl Into<String>) -> LocationCheck {
    LocationCheck {
        path: PathBuf::from(path),
        status,
        message: message.into(),
        nested_in: None,
    }
}

/// The blocking part of `check_locations`; touches the file system.
pub fn check_locations_blocking(paths: Vec<String>) -> Vec<LocationCheck> {
    let path_bufs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let covering = roots::covering_roots(&path_bufs);
    paths
        .iter()
        .zip(path_bufs.iter().zip(covering))
        .map(|(raw, (buf, covered_by))| {
            let folder = match roots::validate_absolute(raw) {
                Ok(()) => roots::normalize_path(buf),
                Err(problem) => {
                    return result(raw, LocationStatus::Invalid, location_message(problem))
                }
            };
            let Some(folder) = folder else {
                return result(
                    raw,
                    LocationStatus::Invalid,
                    location_message(PathProblem::NotAbsolute),
                );
            };
            match probe_folder(&folder) {
                Probe::Missing => {
                    result(raw, LocationStatus::Missing, "This folder was not found.")
                }
                Probe::NotAFolder => result(
                    raw,
                    LocationStatus::Invalid,
                    "This is a file. Choose a folder instead.",
                ),
                Probe::Unreadable => result(
                    raw,
                    LocationStatus::Unreadable,
                    "This folder cannot be opened. Check that you have access to it.",
                ),
                Probe::Ok => match covered_by {
                    Some(outer) => LocationCheck {
                        nested_in: Some(outer),
                        ..result(
                            raw,
                            LocationStatus::NestedIn,
                            "Already included in another selected location.",
                        )
                    },
                    None => result(raw, LocationStatus::Ok, "Ready to scan."),
                },
            }
        })
        .collect()
}

enum Probe {
    Ok,
    Missing,
    NotAFolder,
    Unreadable,
}

fn probe_folder(folder: &Path) -> Probe {
    match std::fs::metadata(folder) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Probe::Missing,
        Err(_) => return Probe::Unreadable,
        Ok(m) if !m.is_dir() => return Probe::NotAFolder,
        Ok(_) => {}
    }
    match std::fs::read_dir(folder) {
        Ok(_) => Probe::Ok,
        Err(e) if e.kind() == ErrorKind::NotFound => Probe::Missing,
        Err(_) => Probe::Unreadable,
    }
}

/// The folders ClearVault skips by default, with the reason. WP2.A.
#[tauri::command]
pub fn get_default_exclusions() -> IpcResult<Vec<DefaultExclusion>> {
    Err(IpcError::not_implemented())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings_with(folders: &[&str]) -> AppSettings {
        AppSettings {
            custom_excluded_folders: folders.iter().map(PathBuf::from).collect(),
            ..AppSettings::default()
        }
    }

    #[test]
    fn validate_dedups_case_insensitively_and_tidies() {
        let out = validate_settings(settings_with(&[r"D:\Old\", "d:/old", r"E:\x"])).unwrap();
        assert_eq!(
            out.custom_excluded_folders,
            vec![PathBuf::from(r"D:\Old"), PathBuf::from(r"E:\x")]
        );
    }

    #[test]
    fn validate_rejects_relative_dotdot_empty_and_long() {
        for bad in ["Work", r"D:\a\..\b", ""] {
            let e = validate_settings(settings_with(&[bad])).unwrap_err();
            assert_eq!(e.code, ErrorCode::InvalidInput, "{bad}");
        }
        let long = format!(r"D:\{}", "a".repeat(MAX_PATH_CHARS));
        assert_eq!(
            validate_settings(settings_with(&[&long])).unwrap_err().code,
            ErrorCode::InvalidInput
        );
    }

    #[test]
    fn validate_caps_the_list() {
        let many: Vec<String> = (0..=MAX_CUSTOM_EXCLUDED)
            .map(|i| format!(r"D:\f{i}"))
            .collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(
            validate_settings(settings_with(&refs)).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        assert!(validate_settings(settings_with(&refs[..MAX_CUSTOM_EXCLUDED])).is_ok());
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("clearvault-loc-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn s(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn check_reports_each_status() {
        let dir = scratch("status");
        let sub = dir.join("Sub");
        std::fs::create_dir_all(&sub).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, b"x").unwrap();
        let out = check_locations_blocking(vec![
            s(&dir),
            s(&sub),
            s(&dir.join("nope")),
            s(&file),
            r"relative\dir".into(),
            format!(r"{}\..\x", s(&dir)),
        ]);
        let statuses: Vec<_> = out.iter().map(|c| c.status).collect();
        assert_eq!(
            statuses,
            vec![
                LocationStatus::Ok,
                LocationStatus::NestedIn,
                LocationStatus::Missing,
                LocationStatus::Invalid,
                LocationStatus::Invalid,
                LocationStatus::Invalid,
            ]
        );
        assert_eq!(out[1].nested_in, roots::normalize_path(&dir));
        assert!(out[0].nested_in.is_none());
        assert!(out
            .iter()
            .all(|c| !c.message.contains("clearvault-loc-test")));
    }

    #[test]
    fn check_json_shape() {
        let dir = scratch("json");
        let out = check_locations_blocking(vec![s(&dir), s(&dir.join("x"))]);
        let v = serde_json::to_value(&out[0]).unwrap();
        assert_eq!(v["status"], "ok");
        assert!(v.get("nested_in").is_none());
        assert!(v["message"].is_string());
        assert_eq!(serde_json::to_value(&out[1]).unwrap()["status"], "missing");
    }

    #[test]
    fn empty_input_gives_empty_output() {
        assert!(check_locations_blocking(Vec::new()).is_empty());
    }
}
