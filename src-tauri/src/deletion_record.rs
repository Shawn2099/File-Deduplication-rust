//! The deletion record (delete plan chunk 6): one Excel-friendly CSV per delete run in
//! `%LOCALAPPDATA%\<identifier>\deletion-records\`, one row per file (skips included),
//! flushed after every row so it survives a crash. It is not under `logs\`, so the
//! diagnostic ZIP never contains it. Paths are written here and never to the diagnostic log.

use core_engine::delete::{FileOutcome, FileResult, Mode, Reason};
use std::borrow::Cow;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use time::OffsetDateTime;

pub const FOLDER_NAME: &str = "deletion-records";

pub const HEADER: [&str; 11] = [
    "Time (local)",
    "Windows user",
    "PC name",
    "File path",
    "Size (bytes)",
    "Hash (BLAKE3)",
    "Kept copy",
    "Method",
    "Result",
    "Reason",
    "Windows code",
];

/// `<app data>\deletion-records`.
pub fn records_dir() -> Option<PathBuf> {
    crate::panic::app_dir().map(|d| d.join(FOLDER_NAME))
}

/// The columns Method, Result and Reason for one outcome. `mode` is the method of a skipped
/// file; a deleted file shows what was actually done to it.
pub fn texts(outcome: &FileOutcome, mode: Mode) -> (&'static str, &'static str, &'static str) {
    const BIN: &str = "Recycle Bin";
    const PERM: &str = "Permanent";
    let attempted = if mode == Mode::Recycle { BIN } else { PERM };
    match &outcome.result {
        FileResult::Recycled => (BIN, "Moved to Recycle Bin", ""),
        FileResult::DeletedPermanently => (PERM, "Deleted permanently", ""),
        FileResult::DeletedPermanentlyByWindows => (
            BIN,
            "Deleted permanently by Windows (Recycle Bin did not keep it)",
            "",
        ),
        FileResult::GoneUnconfirmed => (BIN, "Gone, not confirmed in the Recycle Bin", ""),
        // The run ended (stopped, or halted after an unexpected permanent delete) before it
        // reached this file.
        FileResult::Skipped(Reason::NotAttempted) => (
            attempted,
            "Stopped before this file",
            "The run was stopped before this file was reached",
        ),
        FileResult::Skipped(r) => (attempted, "Skipped", r.text()),
    }
}

/// A cell that Excel could run as a formula gets a leading apostrophe.
fn safe(cell: &str) -> Cow<'_, str> {
    if cell.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        Cow::Owned(format!("'{cell}"))
    } else {
        Cow::Borrowed(cell)
    }
}

fn local_now() -> OffsetDateTime {
    let utc = OffsetDateTime::now_utc();
    match time::UtcOffset::current_local_offset() {
        Ok(o) => utc.to_offset(o),
        Err(_) => utc,
    }
}

pub struct RecordWriter {
    out: csv::Writer<File>,
    path: PathBuf,
    user: String,
    pc: String,
}

impl RecordWriter {
    /// Creates the folder and `ClearVault-deletions-YYYY-MM-DD_HHMMSS.csv` (local time) with the
    /// BOM and the header. A name that already exists gets `-2`, `-3`, and so on.
    pub fn create(dir: &Path, user: &str, pc: &str) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let t = local_now();
        let stem = format!(
            "ClearVault-deletions-{:04}-{:02}-{:02}_{:02}{:02}{:02}",
            t.year(),
            u8::from(t.month()),
            t.day(),
            t.hour(),
            t.minute(),
            t.second()
        );
        let mut n = 1;
        let (mut file, path) = loop {
            let name = if n == 1 {
                format!("{stem}.csv")
            } else {
                format!("{stem}-{n}.csv")
            };
            let path = dir.join(name);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(f) => break (f, path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                Err(e) => return Err(e),
            }
        };
        file.write_all(&[0xEF, 0xBB, 0xBF])?;
        let mut out = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(file);
        out.write_record(HEADER)?;
        out.flush()?;
        Ok(Self {
            out,
            path,
            user: user.to_owned(),
            pc: pc.to_owned(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Forces the rows written so far onto the disk (`flush` after each row survives a crash
    /// of the app; this also survives a power cut). Called every batch and at the end.
    pub fn sync(&mut self) -> io::Result<()> {
        self.out.flush()?;
        self.out.get_ref().sync_data()
    }

    /// Writes one row and flushes it.
    pub fn write(&mut self, outcome: &FileOutcome, hash: &str, mode: Mode) -> io::Result<()> {
        let t = local_now();
        let time = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            t.year(),
            u8::from(t.month()),
            t.day(),
            t.hour(),
            t.minute(),
            t.second()
        );
        let (method, result, reason) = texts(outcome, mode);
        let kept = outcome
            .kept_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let code = outcome
            .os_code
            .map(|c| format!("0x{:08X}", c as u32))
            .unwrap_or_default();
        self.out.write_record([
            time.as_str(),
            &safe(&self.user),
            &safe(&self.pc),
            &safe(&outcome.path.to_string_lossy()),
            &outcome.size.to_string(),
            &safe(hash),
            &safe(&kept),
            method,
            result,
            reason,
            &code,
        ])?;
        self.out.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("clearvault-rec-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn outcome(path: &str, result: FileResult) -> FileOutcome {
        FileOutcome {
            id: 1,
            group_id: 1,
            path: PathBuf::from(path),
            size: 42,
            kept_path: Some(PathBuf::from(r"C:\keep\a.txt")),
            result,
            os_code: None,
        }
    }

    fn read_rows(path: &Path) -> (Vec<u8>, Vec<Vec<String>>) {
        let bytes = std::fs::read(path).unwrap();
        let mut r = csv::ReaderBuilder::new()
            .has_headers(false)
            .from_reader(&bytes[3..]);
        let rows = r
            .records()
            .map(|r| r.unwrap().iter().map(str::to_owned).collect())
            .collect();
        (bytes, rows)
    }

    #[test]
    fn bom_header_and_crlf() {
        let d = dir("bom");
        let w = RecordWriter::create(&d, "me", "pc").unwrap();
        let (bytes, rows) = read_rows(w.path());
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
        assert_eq!(rows[0], HEADER);
        assert!(bytes.ends_with(b"\r\n"));
        let name = w.path().file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("ClearVault-deletions-") && name.ends_with(".csv"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unicode_paths_round_trip_and_rows_readable_while_open() {
        let d = dir("uni");
        let mut w = RecordWriter::create(&d, "me", "pc").unwrap();
        let ml = r"C:\ഫയലുകൾ\രേഖ.txt";
        let ar = r"D:\ملفات\وثيقة.pdf";
        w.write(&outcome(ml, FileResult::Recycled), "ab", Mode::Recycle)
            .unwrap();
        w.write(
            &outcome(ar, FileResult::DeletedPermanently),
            "cd",
            Mode::Permanent,
        )
        .unwrap();
        // Read back while the writer is still open.
        let (_, rows) = read_rows(w.path());
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1][3], ml);
        assert_eq!(rows[2][3], ar);
        assert_eq!(rows[1][4], "42");
        assert_eq!(rows[1][7], "Recycle Bin");
        assert_eq!(rows[1][8], "Moved to Recycle Bin");
        assert_eq!(rows[2][7], "Permanent");
        drop(w);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn formula_cells_are_neutralised() {
        let d = dir("inj");
        let mut w = RecordWriter::create(&d, "=me", "@pc").unwrap();
        let evil = "=cmd|' /C calc'!A1";
        w.write(
            &outcome(evil, FileResult::Skipped(Reason::Missing)),
            "+h",
            Mode::Recycle,
        )
        .unwrap();
        let (_, rows) = read_rows(w.path());
        assert_eq!(rows[1][3], format!("'{evil}"));
        assert_eq!(rows[1][1], "'=me");
        assert_eq!(rows[1][2], "'@pc");
        assert_eq!(rows[1][5], "'+h");
        for cell in &rows[1] {
            assert!(!cell.starts_with(['=', '+', '@']));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn skipped_wording_is_accurate() {
        let stopped = outcome("C:\\a", FileResult::Skipped(Reason::NotAttempted));
        let (_, result, reason) = texts(&stopped, Mode::Recycle);
        assert_eq!(result, "Stopped before this file");
        assert!(reason.contains("stopped"));
        // A permanent delete the user did not confirm was never "stopped before".
        let unconfirmed = outcome("C:\\a", FileResult::Skipped(Reason::NotConfirmed));
        let (method, result, reason) = texts(&unconfirmed, Mode::Permanent);
        assert_eq!((method, result), ("Permanent", "Skipped"));
        assert!(reason.contains("Not confirmed"));
        assert!(!reason.contains("Stopped before"));
        let w = outcome("C:\\a", FileResult::DeletedPermanentlyByWindows);
        assert_eq!(
            texts(&w, Mode::Recycle).1,
            "Deleted permanently by Windows (Recycle Bin did not keep it)"
        );
        let g = outcome("C:\\a", FileResult::GoneUnconfirmed);
        assert_eq!(
            texts(&g, Mode::Recycle).1,
            "Gone, not confirmed in the Recycle Bin"
        );
    }

    #[test]
    fn sync_keeps_rows_and_writing_continues() {
        let d = dir("sync");
        let mut w = RecordWriter::create(&d, "u", "p").unwrap();
        w.write(&outcome(r"C:\a", FileResult::Recycled), "h", Mode::Recycle)
            .unwrap();
        w.sync().unwrap();
        w.write(&outcome(r"C:\b", FileResult::Recycled), "h", Mode::Recycle)
            .unwrap();
        let (_, rows) = read_rows(w.path());
        assert_eq!(rows.len(), 3);
        drop(w);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn windows_code_column() {
        let d = dir("code");
        let mut w = RecordWriter::create(&d, "u", "p").unwrap();
        let mut o = outcome("C:\\a", FileResult::Skipped(Reason::Failed));
        o.os_code = Some(i64::from(0x8027_0027_u32 as i32));
        w.write(&o, "", Mode::Recycle).unwrap();
        let (_, rows) = read_rows(w.path());
        assert_eq!(rows[1][10], "0x80270027");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn folder_is_not_under_logs_and_zip_has_no_record() {
        let records = records_dir().unwrap();
        let logs = crate::panic::logs_dir().unwrap();
        assert!(!records.starts_with(&logs));
        assert!(records.ends_with(FOLDER_NAME));
        // The support ZIP takes only log files from the logs folder.
        let d = dir("zip");
        let rec = d.join(FOLDER_NAME);
        let mut w = RecordWriter::create(&rec, "u", "p").unwrap();
        w.write(&outcome("C:\\a", FileResult::Recycled), "h", Mode::Recycle)
            .unwrap();
        std::fs::write(d.join("clearvault.2026-12-07.log"), b"x").unwrap();
        let zip = crate::commands::diagnostics::build_log_zip(&d, "1").unwrap();
        let text = String::from_utf8_lossy(&zip);
        assert!(!text.contains(FOLDER_NAME));
        assert!(!text.contains("ClearVault-deletions"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
