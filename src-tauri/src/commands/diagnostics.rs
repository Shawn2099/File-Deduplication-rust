//! Diagnostic logs: open the logs folder and export a log ZIP (WP6.A).

use crate::error::{IpcError, IpcResult, MSG_EXPORT_LOGS_FAILED, MSG_OPEN_LOGS_FAILED};
use crate::panic::{logs_dir, redact_log_text};
use crate::state::write_atomic;
use crate::store::with_store;
use std::io::Write;
use std::path::Path;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

#[tauri::command(async)]
pub fn open_logs_folder() -> IpcResult<()> {
    let err = || IpcError::internal(MSG_OPEN_LOGS_FAILED);
    let dir = logs_dir().ok_or_else(err)?;
    std::fs::create_dir_all(&dir).map_err(|_| err())?;
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|_| err())
}

/// True for the daily log files (`clearvault.*.log`) and crash notes (`crash-*.txt`).
fn is_log_file(name: &str) -> bool {
    (name.starts_with("clearvault.") && name.ends_with(".log"))
        || (name.starts_with("crash-") && name.ends_with(".txt"))
}

/// Builds the support ZIP in memory: a README plus every log file and crash note in
/// `logs_dir`, each run through `redact` again. Nothing else from the folder is included.
pub fn build_log_zip(logs_dir: &Path, version: &str) -> std::io::Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("README.txt", options)?;
    write!(
        zip,
        "ClearVault CA {version} diagnostic logs. File names and paths are removed."
    )?;
    let mut names: Vec<String> = std::fs::read_dir(logs_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| is_log_file(n))
        .collect();
    names.sort();
    for name in names {
        let Ok(bytes) = std::fs::read(logs_dir.join(&name)) else {
            continue;
        };
        let text = redact_log_text(&String::from_utf8_lossy(&bytes));
        zip.start_file(name, options)?;
        zip.write_all(text.as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

/// Asks where to save, then writes the log ZIP (paths redacted); returns the saved path or
/// `None` if the user cancelled.
#[tauri::command]
pub async fn export_diagnostic_logs(app: AppHandle) -> IpcResult<Option<String>> {
    let failed = || IpcError::internal(MSG_EXPORT_LOGS_FAILED);
    let dialog_app = app.clone();
    let target = tauri::async_runtime::spawn_blocking(move || {
        dialog_app
            .dialog()
            .file()
            .set_title("Save diagnostic logs")
            .set_file_name("ClearVault_Logs.zip")
            .add_filter("ZIP file", &["zip"])
            .blocking_save_file()
    })
    .await
    .map_err(|_| failed())?;
    let Some(target) = target else {
        return Ok(None);
    };
    let path = target.into_path().map_err(|_| failed())?;

    // Never overwrite one of the duplicate files in the current results.
    let check = path.clone();
    if with_store(app.clone(), move |s| s.contains_path(&check)).await? {
        return Err(IpcError::internal(
            "That file is one of the duplicate files in these results. Choose a different name or folder.",
        ));
    }

    let version = app.package_info().version.to_string();
    let out = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let dir = logs_dir().unwrap_or_default();
        let bytes = build_log_zip(&dir, &version)?;
        write_atomic(&out, &bytes)
    })
    .await
    .map_err(|_| failed())?
    .map_err(|_| failed())?;
    tracing::info!("log zip exported");
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn log_zip_has_only_redacted_logs_and_notes() {
        let dir = std::env::temp_dir().join(format!("cv_log_zip_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("clearvault.2026-12-01.log"),
            "2026-12-07T10:15:30.123456Z  INFO x: failed on C:\\Users\\a\\secret.pdf and \"Q1 Report.xlsx\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("crash-20261201-101010-000.txt"),
            "Location: src/commands/scan.rs:455\nMessage: C:\\Users\\a\\secret.pdf\n",
        )
        .unwrap();
        std::fs::write(dir.join("settings.json"), "{}").unwrap();
        std::fs::write(dir.join("other.txt"), "x").unwrap();

        let bytes = build_log_zip(&dir, "1.0.0").unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().to_string()).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "README.txt",
                "clearvault.2026-12-01.log",
                "crash-20261201-101010-000.txt"
            ]
        );
        for name in &names {
            assert!(!name.contains(['\\', '/', ':']));
            let mut text = String::new();
            zip.by_name(name)
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            assert!(
                !text.contains(":\\") && !text.contains("secret") && !text.contains("Q1 Report")
            );
        }
        let mut log = String::new();
        zip.by_name("clearvault.2026-12-01.log")
            .unwrap()
            .read_to_string(&mut log)
            .unwrap();
        assert!(log.starts_with("2026-12-07T10:15:30.123456Z "));
        let mut note = String::new();
        zip.by_name("crash-20261201-101010-000.txt")
            .unwrap()
            .read_to_string(&mut note)
            .unwrap();
        assert!(note.contains("Location: src/commands/scan.rs:455"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
