//! Always-on panic hook: writes a redacted crash note to `<local app data>\logs\crash-<time>.txt`
//! and keeps the newest 20. Notes never contain file names or paths of user data. Every file
//! error is ignored: the hook must never panic itself.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const KEEP: usize = 20;
/// Folder name under Local AppData (`%LOCALAPPDATA%\<identifier>`); must match tauri.conf.json.
const IDENTIFIER: &str = "com.innovizta.clearvault-ca";

/// Redacts one log line but keeps its first token (the timestamp), which would look like a file name.
pub fn redact_log_line(line: &str) -> String {
    match line.split_once(' ') {
        Some((stamp, rest)) => format!("{stamp} {}", redact(rest)),
        None => redact(line),
    }
}

/// Re-redacts stored log text line by line (timestamps kept). Crash-note `Location:` lines
/// are crate-relative source locations, never user paths, so they stay as they are.
pub fn redact_log_text(text: &str) -> String {
    text.split_inclusive('\n')
        .map(|l| {
            if l.starts_with("Location: ") {
                l.to_string()
            } else {
                redact_log_line(l)
            }
        })
        .collect()
}

/// Replaces anything path-like with `<path>`: drive paths and UNC paths (to the next quote or
/// the end of the text, since file names may hold spaces) and any word with `/` or `\`.
pub fn redact(s: &str) -> String {
    let hidden = hide_quoted(s);
    let chars: Vec<char> = hidden.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let after = chars.get(i + 2).copied();
        let prev_ok = i == 0 || !chars[i - 1].is_alphanumeric();
        let drive = prev_ok
            && c.is_ascii_alphabetic()
            && next == Some(':')
            && matches!(after, Some('\\') | Some('/'));
        let unc = c == '\\' && next == Some('\\');
        if drive || unc {
            // Stop at the matching closing quote when the path follows a quote character,
            // else only at a double quote or newline (names may hold ' and spaces).
            let quote = (i > 0 && matches!(chars[i - 1], '"' | '\'' | '`')).then(|| chars[i - 1]);
            while i < chars.len() && chars[i] != '\n' && chars[i] != quote.unwrap_or('"') {
                i += 1;
            }
            out.push_str("<path>");
        } else if c.is_whitespace() {
            out.push(c);
            i += 1;
        } else {
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if word.contains('/') || word.contains('\\') {
                out.push_str("<path>");
            } else {
                out.push_str(&hide_file_name(&word));
            }
        }
    }
    out
}

/// Replaces double-quoted text holding a space, slash, backslash or dot with `"<redacted>"`.
fn hide_quoted(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(open) = rest.find('"') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('"') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let inner = &after[..close];
        if inner.contains(|c: char| c.is_whitespace() || matches!(c, '/' | '\\' | '.')) {
            out.push_str("\"<redacted>\"");
        } else {
            out.push('"');
            out.push_str(inner);
            out.push('"');
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Replaces a word that looks like `name.ext` (extension of 1-8 letters or digits with at least
/// one letter, e.g. `.pdf`, `.tar.gz`) with `<path>`, keeping surrounding punctuation.
/// Version numbers such as `1.2.3` have no letter in the extension and stay.
fn hide_file_name(word: &str) -> String {
    let core_start = word
        .find(|c: char| c.is_alphanumeric())
        .unwrap_or(word.len());
    let core_end = word
        .rfind(|c: char| c.is_alphanumeric())
        .map_or(core_start, |i| {
            i + word[i..].chars().next().map_or(1, char::len_utf8)
        });
    let core = &word[core_start..core_end];
    if let Some((stem, ext)) = core.rsplit_once('.') {
        let ext_ok = (1..=8).contains(&ext.chars().count())
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
            && ext.chars().any(|c| c.is_ascii_alphabetic());
        if ext_ok && !stem.is_empty() {
            return format!("{}<path>{}", &word[..core_start], &word[core_end..]);
        }
    }
    word.to_string()
}

/// Crate-relative source path: drops any absolute prefix.
fn relative_location(loc: &str) -> String {
    let l = loc.replace('\\', "/");
    if let Some(p) = l.rfind("/src/") {
        return l[p + 1..].to_string();
    }
    let absolute = l.starts_with('/') || l.contains(':');
    if absolute {
        l.rsplit('/').next().unwrap_or("").to_string()
    } else {
        l
    }
}

/// Keeps only the function names of a std backtrace (drops the `at <path>:line` lines).
fn function_names(backtrace: &str) -> Vec<String> {
    backtrace
        .lines()
        .filter_map(|line| {
            let t = line.trim_start();
            let (num, rest) = t.split_once(':')?;
            if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(redact(rest.trim()))
        })
        .collect()
}

pub fn crash_note(
    version: &str,
    time: &str,
    thread_name: &str,
    location: &str,
    message: &str,
    backtrace_text: &str,
) -> String {
    let mut s = format!(
        "ClearVault CA crash note\nVersion: {version}\nTime (UTC): {time}\nThread: {thread_name}\nLocation: {}\nMessage: {}\nBacktrace:\n",
        relative_location(location),
        redact(message)
    );
    for f in function_names(backtrace_text) {
        s.push_str("  ");
        s.push_str(&f);
        s.push('\n');
    }
    s
}

/// `(display time, file-name time)` in UTC from seconds and millis since the Unix epoch.
fn utc_stamps(secs: u64, millis: u32) -> (String, String) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (h, m, sec) = (rem / 3600, rem % 3600 / 60, rem % 60);
    // Civil-from-days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    (
        format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}:{sec:02}"),
        format!("{y:04}{mo:02}{d:02}-{h:02}{m:02}{sec:02}-{millis:03}"),
    )
}

/// Deletes all but the newest `keep` `crash-*.txt` files (names sort by time).
fn prune(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            n.starts_with("crash-") && n.ends_with(".txt")
        })
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(keep);
    for p in files.into_iter().take(extra) {
        let _ = std::fs::remove_file(p);
    }
}

/// The per-user app folder `%LOCALAPPDATA%\com.innovizta.clearvault-ca` (settings, results,
/// logs). Single source for every per-user path. Never creates folders and never panics (the
/// panic hook calls it).
pub fn app_dir() -> Option<PathBuf> {
    use platform::known_folders::{get, KnownFolder};
    let base = get(KnownFolder::LocalAppData)
        .ok()
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))?;
    Some(base.join(IDENTIFIER))
}

pub fn logs_dir() -> Option<PathBuf> {
    app_dir().map(|d| d.join("logs"))
}

fn write_note(info: &std::panic::PanicHookInfo<'_>) {
    let Some(dir) = logs_dir() else { return };
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "non-text panic".to_string());
    let location = info
        .location()
        .map(|l| format!("{}:{}", l.file(), l.line()))
        .unwrap_or_default();
    let thread = std::thread::current();
    let bt = std::backtrace::Backtrace::force_capture().to_string();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let (shown, stamp) = utc_stamps(now.as_secs(), now.subsec_millis());
    let note = crash_note(
        env!("CARGO_PKG_VERSION"),
        &shown,
        thread.name().unwrap_or("unnamed"),
        &location,
        &message,
        &bt,
    );
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(format!("crash-{stamp}.txt")), note);
    prune(&dir, KEEP);
}

const FATAL_TEXT: &str = "ClearVault CA stopped unexpectedly and needs to close. Please restart the app. If this keeps happening, restart your computer, or reinstall ClearVault CA (this also repairs the Microsoft Edge WebView2 component it needs), and contact support.";

/// Set once the fatal box has been shown, so nested panics never show it twice.
static FATAL_SHOWN: AtomicBool = AtomicBool::new(false);

/// Only a panic on the main thread shows the fatal box; worker-thread panics (scan thread
/// etc.) are already handled as crashed scans.
fn should_show_fatal(thread_name: Option<&str>) -> bool {
    thread_name == Some("main")
}

/// Installs the hook, chaining the previous one so stderr output stays.
pub fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // A panic inside the note writer must not escape the hook.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write_note(info)));
        previous(info);
        let name = std::thread::current().name().map(str::to_owned);
        if should_show_fatal(name.as_deref()) && !FATAL_SHOWN.swap(true, Ordering::SeqCst) {
            let _ = std::panic::catch_unwind(|| platform::fatal::show("ClearVault CA", FATAL_TEXT));
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_data_dir_is_local() {
        use platform::known_folders::{get, KnownFolder};
        let dir = app_dir().expect("app dir");
        assert!(dir.ends_with(IDENTIFIER));
        let local = get(KnownFolder::LocalAppData).expect("local app data");
        assert!(dir.starts_with(&local));
        assert!(!dir.to_string_lossy().contains("Roaming"));
        assert_eq!(logs_dir(), app_dir().map(|d| d.join("logs")));
    }

    #[test]
    fn fatal_box_only_for_main_thread() {
        assert!(should_show_fatal(Some("main")));
        assert!(!should_show_fatal(Some("scan")));
        assert!(!should_show_fatal(None));
    }

    #[test]
    fn identifier_matches_tauri_conf() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"].as_str(), Some(IDENTIFIER));
    }

    #[test]
    fn redact_removes_paths() {
        let r = redact("failed C:\\Users\\a\\x.pdf and \\\\srv\\s\\y and /home/a/b");
        assert!(
            !r.contains(":\\") && !r.contains("\\\\") && !r.contains("/home"),
            "{r}"
        );
        assert!(r.contains("<path>") && r.contains("failed"));
        let q = redact("open \"D:/my docs/a b.pdf\" failed");
        assert!(!q.contains("a b") && q.ends_with("failed"), "{q}");
    }

    #[test]
    fn redact_hides_slash_free_file_names() {
        let r =
            redact("cannot open secret.pdf, \"Report Q1.xlsx\" and a.tar.gz (x.DOCX) v1.2.3 done.");
        for bad in ["secret", "xlsx", "tar", "DOCX", "Report", "Q1"] {
            assert!(!r.contains(bad), "{r}");
        }
        assert!(
            r.contains("v1.2.3") && r.contains("cannot open") && r.ends_with("done."),
            "{r}"
        );
    }

    #[test]
    fn redact_handles_apostrophes_and_quotes() {
        let r = redact(r"bad C:\Data\O'Brien contract final, next");
        assert!(
            !r.contains("Brien") && !r.contains("contract") && !r.contains("final"),
            "{r}"
        );
        let r = redact(r"open 'C:\Data\a b' failed");
        assert!(!r.contains("a b") && r.ends_with("' failed"), "{r}");
        let r = redact("name \"Report Q1.xlsx\" and \"a/b\" and \"x.y\" kept \"ok\"");
        for bad in ["Report", "Q1", "xlsx", "a/b", "x.y"] {
            assert!(!r.contains(bad), "{r}");
        }
        assert!(r.contains("\"ok\"") && r.contains("kept"), "{r}");
    }

    #[test]
    fn note_drops_backtrace_paths() {
        let bt = "   0: app::scan::run\n             at C:\\Users\\a\\src\\scan.rs:10\n   1: std::rt::lang_start\n             at /rustc/abc/library/rt.rs:1\n";
        let n = crash_note(
            "1.0",
            "t",
            "main",
            "C:\\x\\y\\src\\commands\\scan.rs:42",
            "bad C:\\q\\f.pdf",
            bt,
        );
        assert!(n.contains("app::scan::run") && n.contains("std::rt::lang_start"));
        assert!(n.contains("src/commands/scan.rs:42"));
        assert!(
            !n.contains(":\\") && !n.contains("rustc") && !n.contains("f.pdf"),
            "{n}"
        );
    }

    #[test]
    fn prune_keeps_newest_20() {
        let dir = std::env::temp_dir().join(format!("cv-crash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..25 {
            std::fs::write(dir.join(format!("crash-{i:03}.txt")), "x").unwrap();
        }
        std::fs::write(dir.join("other.log"), "x").unwrap();
        prune(&dir, 20);
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names.len(), 21);
        assert!(names.contains(&"crash-024.txt".to_string()));
        assert!(!names.contains(&"crash-004.txt".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
