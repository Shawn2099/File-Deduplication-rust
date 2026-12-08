//! Dev-only end-to-end driver for the reports and deletion log (reports plan chunk 7, step 2).
//!
//! It runs the real backend code paths without the window and without Tauri state:
//! a real scan (`run_scan_checked` over the real engine) -> `persist_snapshot` -> the scan
//! folder and `Scan result.xlsx` (`ensure_scan_folder`) -> delete runs (`gate`, `check_groups`,
//! `check_confirmation`, `preview`, `RunLog::start`, `execute`, with the real `RealFs` and a
//! real `RecycleSession`) -> `Deletion log.csv` -> `create_summary_report` -> the next-scan gate
//! (`sync_deletion_log`). Each scenario gets its own folder under `<root>` and prints
//! `OUT|scenario|key|value` lines. `tools/reports_inspect.py` then opens the real files.
//!
//! It only ever touches files it creates under `<root>`. Recycle Bin deletes are limited to a
//! few tiny files and the bin is never read or changed.
//!
//! ```text
//! reports_e2e all <root>          every scenario below
//! reports_e2e <scenario> <root>   one of: basic trial locked b2 b3 readonly kill excluded speed
//! reports_e2e hold <file> <secs>  helper: keeps a file open with no sharing
//! reports_e2e killchild <dir>     helper: the delete run that gets killed
//! ```
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::permissions_set_readonly_false
)]

use clearvault_ca_lib::commands::delete::{
    check_confirmation, check_groups, execute, gate, load_groups, DeleteMode, RealFs, RunInput,
};
use clearvault_ca_lib::commands::scan::persist_snapshot;
use clearvault_ca_lib::deletion_log::{sync_deletion_log, RunLog};
use clearvault_ca_lib::reports::{
    self, create_summary_report, ensure_scan_folder, save_scan_report_to, with_reports_excluded,
    Ctx, ReportLock,
};
use clearvault_ca_lib::state::{DeleteSlot, DeleteStatus, Shared};
use clearvault_ca_lib::store::StoreHandle;
use core_engine::completion::{run_scan_checked, ScanEnd, REAL_CHECKS};
use core_engine::delete::{preview, run, Mode};
use core_engine::protections::{resolve_protections_with, Skips};
use core_engine::CzkawkaEngineAdapter;
use domain::{AppSettings, ScanConfig, ScanPerformance};
use platform::delete::RecycleSession;
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use storage::Store;

fn out(sc: &str, key: &str, val: impl std::fmt::Display) {
    println!("OUT|{sc}|{key}|{val}");
}

struct Env {
    dir: PathBuf,
    data: PathBuf,
    parent: PathBuf,
    store: StoreHandle,
    lock: ReportLock,
    label: &'static str,
    max_gid: u64,
}

impl Env {
    fn new(root: &Path, name: &str) -> Env {
        let dir = root.join(name);
        if dir.exists() {
            force_remove(&dir);
        }
        let data = dir.join("data");
        fs::create_dir_all(&data).unwrap();
        let parent = dir.join("reports").join("ClearVault Reports");
        Env {
            store: StoreHandle(Mutex::new(Store::open_in_memory().unwrap())),
            dir,
            data,
            parent,
            lock: ReportLock::default(),
            label: "Test Organisation",
            max_gid: 0,
        }
    }
    fn on_disk(root: &Path, name: &str, keep: bool) -> Env {
        let mut e = Env::new(root, name);
        if keep {
            // re-open mode: Env::new wiped the folder, so this is only for the fresh case
        }
        e.store = StoreHandle(Mutex::new(Store::open(&e.dir.join("db.sqlite3")).unwrap()));
        e
    }
    fn reopen(root: &Path, name: &str) -> Env {
        let dir = root.join(name);
        Env {
            store: StoreHandle(Mutex::new(Store::open(&dir.join("db.sqlite3")).unwrap())),
            data: dir.join("data"),
            parent: dir.join("reports").join("ClearVault Reports"),
            dir,
            lock: ReportLock::default(),
            label: "Test Organisation",
            max_gid: 0,
        }
    }
    fn with<T>(&self, f: impl FnOnce(&Ctx) -> T) -> T {
        f(&Ctx {
            store: &self.store,
            fs: &reporting::folder::RealFs,
            parent: &self.parent,
            org_label: self.label,
        })
    }
}

/// Writes `n` files with the same content, one per directory `d0..`; returns their paths.
fn dup(base: &Path, name: &str, content: &[u8], dirs: &[&str]) -> Vec<PathBuf> {
    dirs.iter()
        .map(|d| {
            let dir = base.join(d);
            fs::create_dir_all(&dir).unwrap();
            let p = dir.join(name);
            fs::write(&p, content).unwrap();
            p
        })
        .collect()
}

struct ScanOut {
    end: String,
    gate: String,
    folder: Result<reports::FolderOk, reports::ReportProblem>,
    scan_ms: u128,
    report_ms: u128,
}

/// The scan path: the next-scan gate, the real scan, `persist_snapshot`, then what the report
/// thread does.
fn scan(
    env: &mut Env,
    roots: Vec<PathBuf>,
    excluded: Vec<PathBuf>,
    trial: Option<usize>,
) -> ScanOut {
    let gate = {
        let g = env.lock.lock();
        env.with(|ctx| format!("{:?}", sync_deletion_log(ctx, &g)))
    };
    let excluded: Vec<PathBuf> = excluded
        .into_iter()
        .map(|p| {
            if p == Path::new("@parent") {
                env.parent.clone()
            } else {
                p
            }
        })
        .collect();
    let config = ScanConfig {
        roots,
        excluded_folders: excluded,
        use_built_in_protections: false,
        performance: ScanPerformance::Balanced,
    };
    let t = Instant::now();
    let end = run_scan_checked(
        &CzkawkaEngineAdapter::new(),
        &config,
        Arc::new(AtomicBool::new(false)),
        &|_| {},
        &REAL_CHECKS,
        &|r, s, c| {
            let stored = clearvault_ca_lib::commands::scan::result_for_storage(r, trial);
            persist_snapshot(&env.store, &stored, s, c, &[])
        },
    );
    let scan_ms = t.elapsed().as_millis();
    let end_text = match &end {
        ScanEnd::Completed { .. } => "completed".to_string(),
        other => format!("{other:?}"),
    };
    env.max_gid += env.store.lock().summary().unwrap().map_or(0, |s| s.groups);
    let t = Instant::now();
    let folder = {
        let g = env.lock.lock();
        env.with(|ctx| ensure_scan_folder(ctx, &g))
    };
    ScanOut {
        end: end_text,
        gate,
        folder,
        scan_ms,
        report_ms: t.elapsed().as_millis(),
    }
}

/// `(file id, path)` of every copy but the first in each group.
fn extras(env: &Env) -> Vec<(u64, PathBuf)> {
    let gids: Vec<u64> = (1..=env.max_gid).collect();
    let mut files = env.store.lock().group_files(&gids).unwrap();
    files.sort_by_key(|d| (d.group_id, d.id));
    let mut seen = HashSet::new();
    files
        .into_iter()
        .filter(|d| !seen.insert(d.group_id))
        .map(|d| (d.id, d.path))
        .collect()
}

fn protections_for(env: &Env, paths: &[PathBuf]) -> core_engine::protections::ProtectionSet {
    let mut vols: Vec<PathBuf> = Vec::new();
    for p in paths {
        if let Some(r) = core_engine::roots::volume_root_of(p) {
            if !vols.contains(&r) {
                vols.push(r);
            }
        }
    }
    resolve_protections_with(
        &vols,
        &with_reports_excluded(&AppSettings::default()),
        &env.dir.join("own_data"),
        Skips::ALL,
    )
    .expect("protections")
}

/// One delete run as `start_delete_blocking` does it. Returns the final status and the wall
/// time of the run.
fn delete(env: &Env, ids: &[u64], mode: DeleteMode) -> (DeleteStatus, u128) {
    gate(true, false, ids).expect("gate");
    let loaded = load_groups(&env.store.lock(), ids).unwrap();
    check_groups(ids, &loaded.groups).expect("check_groups");
    let confirmed_req: Vec<u64> = if mode == DeleteMode::Permanent {
        ids.to_vec()
    } else {
        Vec::new()
    };
    check_confirmation(ids, mode, &confirmed_req).expect("confirmation");
    let paths: Vec<PathBuf> = loaded
        .groups
        .iter()
        .flat_map(|g| g.files.iter().map(|f| f.path.clone()))
        .collect();
    let prot = protections_for(env, &paths);
    let m: Mode = mode.into();
    let pv = preview(ids, m, &loaded.groups, &prot, &RealFs { session: None });
    let no_bin: HashSet<u64> = pv.no_bin.ids.iter().copied().collect();
    let confirmed: HashSet<u64> = confirmed_req
        .iter()
        .copied()
        .filter(|i| no_bin.contains(i))
        .collect();
    let (shared, slot) = (Shared::default(), DeleteSlot::default());
    let run_id = format!(
        "e2e-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    );
    let cancel = slot.claim(&shared, 0, &run_id, ids.len() as u64).unwrap();
    let mut ms = 0;
    std::thread::scope(|s| {
        s.spawn(|| {
            let session = if mode == DeleteMode::Recycle {
                Some(RecycleSession::new().expect("STA session"))
            } else {
                None
            };
            let dfs = RealFs {
                session: session.as_ref(),
            };
            let (user, pc) = platform::delete::account_names();
            let t = Instant::now();
            env.with(|ctx| {
                let log = RunLog::start(ctx, &env.lock);
                execute(
                    &RunInput {
                        run_id: &run_id,
                        req: ids,
                        mode: m,
                        confirmed: &confirmed,
                        groups: &loaded.groups,
                        hashes: &loaded.hashes,
                        protections: &prot,
                        fs: &dfs,
                        store: &env.store,
                        slot: &slot,
                        cancel: &cancel,
                        ctx,
                        lock: &env.lock,
                        user: &user,
                        pc: &pc,
                        root_present: &|_| true,
                    },
                    log,
                );
            });
            ms = t.elapsed().as_millis();
        });
    });
    let st = slot.lock().status.clone();
    (st, ms)
}

fn status_line(sc: &str, tag: &str, st: &DeleteStatus, ms: u128) {
    out(
        sc,
        tag,
        format!(
            "done={} recycled={} deleted={} skipped={} pending={} stopped={} record_failed={} msg={:?} folder={:?} ms={ms}",
            st.done, st.recycled, st.deleted, st.skipped, st.log_pending, st.stopped,
            st.record_failed, st.log_message, st.scan_folder
        ),
    );
}

fn folder_of(env: &Env) -> Option<PathBuf> {
    env.store
        .lock()
        .scan_facts()
        .ok()
        .flatten()
        .and_then(|f| f.report_dir)
}

fn log_of(env: &Env) -> Option<PathBuf> {
    env.store
        .lock()
        .scan_facts()
        .ok()
        .flatten()
        .and_then(|f| f.log_path)
}

fn csv_rows(path: &Path) -> usize {
    match fs::read(path) {
        Ok(b) => {
            let text = String::from_utf8_lossy(&b[3.min(b.len())..]).into_owned();
            let mut rd = csv::ReaderBuilder::new().from_reader(text.as_bytes());
            rd.records().count()
        }
        Err(_) => 0,
    }
}

fn db_rows(env: &Env) -> u64 {
    env.store.lock().deletion_counts().unwrap().rows
}

// ---------------------------------------------------------------------------------------
// Scenarios
// ---------------------------------------------------------------------------------------

/// Rows 1, 2, 4, 5, 7, 8, 9, 19.
fn basic(root: &Path) {
    let sc = "basic";
    let mut env = Env::new(root, sc);
    let d = &env.data.clone();
    for i in 0..4 {
        dup(
            d,
            &format!("plain{i}.txt"),
            format!("plain content {i}").as_bytes(),
            &["a", "b", "c"],
        );
    }
    dup(d, "=1+1.txt", b"formula named file", &["f1", "f2"]);
    dup(d, "+cmd@x.txt", b"plus named file", &["f1", "f2"]);
    dup(
        d,
        "\u{0d2e}\u{0d32}\u{0d2f}\u{0d3e}\u{0d33}\u{0d02}.txt",
        "malayalam content".as_bytes(),
        &["m1", "m2"],
    );
    dup(
        d,
        "\u{0645}\u{0644}\u{0641}.txt",
        "arabic content".as_bytes(),
        &["r1", "r2"],
    );
    let first = scan(
        &mut env,
        vec![d.clone()],
        vec![PathBuf::from("@parent")],
        None,
    );
    out(
        sc,
        "scan1",
        format!(
            "end={} gate={} scan_ms={} report_ms={}",
            first.end, first.gate, first.scan_ms, first.report_ms
        ),
    );
    out(
        sc,
        "scan1_folder",
        format!("{:?}", first.folder.as_ref().map(|f| f.dir.clone())),
    );
    // Row 2: a second scan right away is the same minute unless the minute turned.
    let second = scan(
        &mut env,
        vec![d.clone()],
        vec![PathBuf::from("@parent")],
        None,
    );
    out(
        sc,
        "scan2_folder",
        format!("{:?}", second.folder.as_ref().map(|f| f.dir.clone())),
    );
    out(sc, "parent_listing", list_dir(&env.parent));
    let ex = extras(&env);
    out(sc, "extras", ex.len());
    // Row 5: 3 to the Recycle Bin, then 2 permanent. Plain files only, so the special names
    // stay in the xlsx and the CSV paths of row 19 come from the Malayalam/Arabic/formula ones.
    let pick = |needle: &str| -> Vec<u64> {
        ex.iter()
            .filter(|(_, p)| p.to_string_lossy().contains(needle))
            .map(|(i, _)| *i)
            .collect()
    };
    let mut recycle = pick("plain0");
    recycle.extend(pick("plain1"));
    recycle.truncate(3);
    let (st, ms) = delete(&env, &recycle, DeleteMode::Recycle);
    status_line(sc, "delete_recycle3", &st, ms);
    let mut perm = pick("=1+1");
    perm.extend(pick("\u{0d2e}"));
    perm.truncate(2);
    let (st, ms) = delete(&env, &perm, DeleteMode::Permanent);
    status_line(sc, "delete_permanent2", &st, ms);
    let more: Vec<u64> = pick("\u{0645}").into_iter().chain(pick("+cmd")).collect();
    let (st, ms) = delete(&env, &more, DeleteMode::Permanent);
    status_line(sc, "delete_permanent_arabic_plus", &st, ms);
    out(sc, "csv", format!("{:?}", log_of(&env)));
    out(sc, "csv_rows", csv_rows(&log_of(&env).unwrap()));
    out(sc, "db_rows", db_rows(&env));
    // Rows 8 and 9.
    for tag in ["pdf1", "pdf2"] {
        let g = env.lock.lock();
        let r = env.with(|ctx| create_summary_report(ctx, &g));
        out(sc, tag, format!("{:?}", r.map(|o| (o.path, o.message))));
    }
    // Row 7: the CSV deleted, then Create Report.
    let csv = log_of(&env).unwrap();
    fs::remove_file(&csv).unwrap();
    let g = env.lock.lock();
    let r = env.with(|ctx| create_summary_report(ctx, &g));
    drop(g);
    out(
        sc,
        "pdf3_after_csv_deleted",
        format!("{:?}", r.map(|o| (o.path, o.message))),
    );
    out(sc, "csv_exists_after", csv.exists());
    out(sc, "csv_rows_after", csv_rows(&csv));
    out(sc, "folder_listing", list_dir(&folder_of(&env).unwrap()));
    out(sc, "FOLDER", folder_of(&env).unwrap().display());
    out(
        sc,
        "FOLDER_FIRST_SCAN",
        first
            .folder
            .map(|f| f.dir.display().to_string())
            .unwrap_or_default(),
    );
}

/// What Explorer does after its read-only prompt: clear the attribute, then delete (the
/// older Windows `remove_dir_all` stops at the read-only workbook).
fn force_remove(dir: &Path) {
    fn clear(dir: &Path) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                clear(&path);
            } else if let Ok(m) = e.metadata() {
                let mut p = m.permissions();
                p.set_readonly(false);
                let _ = fs::set_permissions(&path, p);
            }
        }
    }
    clear(dir);
    fs::remove_dir_all(dir).unwrap();
}

fn list_dir(p: &Path) -> String {
    let mut v: Vec<String> = fs::read_dir(p)
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v.join(" ; ")
}

/// Row 3: trial with more than 50 groups.
fn trial(root: &Path) {
    let sc = "trial";
    let mut env = Env::new(root, sc);
    env.label = "TRIAL VERSION";
    let d = env.data.clone();
    for i in 0..60 {
        dup(
            &d,
            &format!("g{i:02}.txt"),
            format!("trial group {i:02}").as_bytes(),
            &["a", "b"],
        );
    }
    let s = scan(&mut env, vec![d], vec![PathBuf::from("@parent")], Some(50));
    out(
        sc,
        "scan",
        format!(
            "end={} folder={:?}",
            s.end,
            s.folder.as_ref().map(|f| f.dir.clone())
        ),
    );
    let g = env.lock.lock();
    let r = env.with(|ctx| create_summary_report(ctx, &g));
    drop(g);
    out(sc, "pdf", format!("{:?}", r.map(|o| o.path)));
    out(sc, "FOLDER", folder_of(&env).unwrap().display());
}

/// Row 6: the CSV held open by another process.
fn locked(root: &Path) {
    let sc = "locked";
    let mut env = Env::new(root, sc);
    let d = env.data.clone();
    for i in 0..6 {
        dup(
            &d,
            &format!("l{i}.txt"),
            format!("locked {i}").as_bytes(),
            &["a", "b"],
        );
    }
    let s = scan(&mut env, vec![d], vec![PathBuf::from("@parent")], None);
    out(sc, "scan", s.end);
    let ex = extras(&env);
    let ids: Vec<u64> = ex.iter().map(|e| e.0).collect();
    let (st, ms) = delete(&env, &ids[0..2], DeleteMode::Permanent);
    status_line(sc, "delete1", &st, ms);
    let csv = log_of(&env).unwrap();
    out(sc, "rows_before_lock", csv_rows(&csv));
    // Hold the file from another process with FileShare.None.
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["hold", &csv.to_string_lossy(), "6"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    out(sc, "holder", line.trim());
    let (st, ms) = delete(&env, &ids[2..4], DeleteMode::Permanent);
    status_line(sc, "delete2_while_locked", &st, ms);
    out(sc, "db_rows_while_locked", db_rows(&env));
    let g = env.lock.lock();
    let r = env.with(|ctx| create_summary_report(ctx, &g));
    drop(g);
    out(
        sc,
        "create_report_while_locked",
        format!("{:?}", r.map(|o| o.path)),
    );
    let _ = child.wait();
    out(sc, "holder_exited", true);
    let g = env.lock.lock();
    let r = env.with(|ctx| sync_deletion_log(ctx, &g));
    drop(g);
    out(sc, "sync_after_release", format!("{r:?}"));
    out(sc, "csv_rows_after_release", csv_rows(&csv));
    out(sc, "db_rows_after_release", db_rows(&env));
    let g = env.lock.lock();
    let r = env.with(|ctx| create_summary_report(ctx, &g));
    drop(g);
    out(
        sc,
        "create_report_after_release",
        format!("{:?}", r.map(|o| o.path)),
    );
    out(sc, "FOLDER", folder_of(&env).unwrap().display());
}

/// Row 10: the whole scan folder deleted, then one more file.
fn b2(root: &Path) {
    let sc = "b2";
    let mut env = Env::new(root, sc);
    let d = env.data.clone();
    for i in 0..6 {
        dup(
            &d,
            &format!("b{i}.txt"),
            format!("b2 {i}").as_bytes(),
            &["a", "b"],
        );
    }
    let s = scan(&mut env, vec![d], vec![PathBuf::from("@parent")], None);
    out(sc, "scan", s.end);
    let ids: Vec<u64> = extras(&env).iter().map(|e| e.0).collect();
    let (st, ms) = delete(&env, &ids[0..1], DeleteMode::Permanent);
    status_line(sc, "delete1", &st, ms);
    let folder = folder_of(&env).unwrap();
    out(sc, "FOLDER", folder.display());
    force_remove(&folder);
    out(sc, "folder_exists_after_remove", folder.exists());
    let (st, ms) = delete(&env, &ids[1..2], DeleteMode::Permanent);
    status_line(sc, "delete2_after_folder_removed", &st, ms);
    out(sc, "listing", list_dir(&folder));
    out(sc, "csv_rows", csv_rows(&log_of(&env).unwrap()));
    out(sc, "db_rows", db_rows(&env));
}

fn free_letter() -> String {
    for l in ["R", "S", "T", "U", "V", "W"] {
        if !Path::new(&format!("{l}:\\")).exists() {
            return format!("{l}:");
        }
    }
    panic!("no free drive letter");
}

/// Row 12-like: the reports folder on a drive that disappears.
fn b3(root: &Path) {
    let sc = "b3";
    let mut env = Env::new(root, sc);
    let d = env.data.clone();
    let vol = env.dir.join("vol");
    fs::create_dir_all(&vol).unwrap();
    let letter = free_letter();
    let st = Command::new("subst")
        .args([&letter, &vol.to_string_lossy().into_owned()])
        .status()
        .unwrap();
    out(sc, "subst", format!("{letter} ok={}", st.success()));
    env.parent = PathBuf::from(format!("{letter}\\ClearVault Reports"));
    for i in 0..6 {
        dup(
            &d,
            &format!("u{i}.txt"),
            format!("b3 {i}").as_bytes(),
            &["a", "b"],
        );
    }
    let s = scan(&mut env, vec![d.clone()], vec![], None);
    out(
        sc,
        "scan",
        format!(
            "{} folder={:?}",
            s.end,
            s.folder.as_ref().map(|f| f.dir.clone())
        ),
    );
    let ids: Vec<u64> = extras(&env).iter().map(|e| e.0).collect();
    let (st1, ms) = delete(&env, &ids[0..1], DeleteMode::Permanent);
    status_line(sc, "delete1_drive_present", &st1, ms);
    out(sc, "csv_rows_on_drive", csv_rows(&log_of(&env).unwrap()));
    let _ = Command::new("subst").args([&letter, "/d"]).status();
    out(
        sc,
        "drive_gone",
        !Path::new(&format!("{letter}\\")).exists(),
    );
    let (st2, ms) = delete(&env, &ids[1..3], DeleteMode::Permanent);
    status_line(sc, "delete2_drive_gone", &st2, ms);
    out(sc, "db_rows", db_rows(&env));
    // The next scan's gate.
    let g = env.lock.lock();
    let r = env.with(|ctx| sync_deletion_log(ctx, &g));
    drop(g);
    out(sc, "gate_next_scan", format!("{r:?}"));
    // Choose folder.
    let chosen = env.dir.join("chosen");
    fs::create_dir_all(&chosen).unwrap();
    let g = env.lock.lock();
    let saved = env.with(|ctx| save_scan_report_to(ctx, &g, &chosen));
    out(
        sc,
        "choose_folder_xlsx",
        format!("{:?}", saved.as_ref().map(|f| f.dir.clone())),
    );
    let new_dir = saved
        .as_ref()
        .map(|f| f.dir.clone())
        .unwrap_or_else(|_| chosen.clone());
    drop(g);
    out(
        sc,
        "choose_folder_csv_rows",
        csv_rows(&new_dir.join("Deletion log.csv")),
    );
    out(sc, "chosen_listing", list_dir(&chosen));
    out(sc, "new_folder_listing", list_dir(&new_dir));
    out(sc, "FOLDER", new_dir.display());
    // Start without saving: the gate result is ignored and the scan goes ahead.
    let s2 = scan(&mut env, vec![d], vec![], None);
    out(
        sc,
        "scan_after_unreachable",
        format!(
            "{} gate={} folder={:?}",
            s2.end,
            s2.gate,
            s2.folder.map(|f| f.dir)
        ),
    );
}

/// Row 13: a reports folder that cannot be written to.
fn readonly(root: &Path) {
    let sc = "readonly";
    let mut env = Env::new(root, sc);
    let d = env.data.clone();
    for i in 0..4 {
        dup(
            &d,
            &format!("o{i}.txt"),
            format!("ro {i}").as_bytes(),
            &["a", "b"],
        );
    }
    fs::create_dir_all(&env.parent).unwrap();
    // (a) Only the read-only attribute: Windows ignores it for new files in a folder.
    let mut p = fs::metadata(&env.parent).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(&env.parent, p).unwrap();
    let s = scan(
        &mut env,
        vec![d.clone()],
        vec![PathBuf::from("@parent")],
        None,
    );
    out(
        sc,
        "attr_only",
        format!("{} folder_ok={}", s.end, s.folder.is_ok()),
    );
    let mut p = fs::metadata(&env.parent).unwrap().permissions();
    p.set_readonly(false);
    fs::set_permissions(&env.parent, p).unwrap();
    // (b) A real deny on creating files and folders.
    let mut env = Env::new(root, sc);
    let d = env.data.clone();
    for i in 0..4 {
        dup(
            &d,
            &format!("o{i}.txt"),
            format!("ro {i}").as_bytes(),
            &["a", "b"],
        );
    }
    fs::create_dir_all(&env.parent).unwrap();
    let parent = env.parent.to_string_lossy().into_owned();
    let st = Command::new("icacls")
        .args([&parent, "/deny", "*S-1-1-0:(OI)(CI)(WD,AD)"])
        .stdout(Stdio::null())
        .status()
        .unwrap();
    out(sc, "icacls_deny", st.success());
    let s = scan(
        &mut env,
        vec![d.clone()],
        vec![PathBuf::from("@parent")],
        None,
    );
    out(
        sc,
        "deny_scan",
        format!("end={} folder={:?}", s.end, s.folder),
    );
    let ids: Vec<u64> = extras(&env).iter().map(|e| e.0).collect();
    let (st, ms) = delete(&env, &ids[0..1], DeleteMode::Permanent);
    status_line(sc, "delete_while_denied", &st, ms);
    let _ = Command::new("icacls")
        .args([&parent, "/remove:d", "*S-1-1-0"])
        .stdout(Stdio::null())
        .status();
    let g = env.lock.lock();
    let r = env.with(|ctx| sync_deletion_log(ctx, &g));
    drop(g);
    out(sc, "sync_after_restore", format!("{r:?}"));
    out(
        sc,
        "csv_rows_after_restore",
        log_of(&env).map_or(0, |p| csv_rows(&p)),
    );
}

/// Row 16: a delete of 1,000 files is killed, then the next start rebuilds the CSV.
fn kill(root: &Path) {
    let sc = "kill";
    let mut env = Env::on_disk(root, sc, false);
    let d = env.data.clone();
    for i in 0..1000 {
        dup(
            &d,
            &format!("k{i:04}.txt"),
            format!("kill content {i:04}").as_bytes(),
            &["a", "b"],
        );
    }
    let s = scan(
        &mut env,
        vec![d.clone()],
        vec![PathBuf::from("@parent")],
        None,
    );
    out(sc, "scan", format!("{} groups={}", s.end, env.max_gid));
    let csv_dir = folder_of(&env).unwrap();
    drop(env);
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["killchild", &root.join(sc).to_string_lossy()])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let csv = csv_dir.join("Deletion log.csv");
    let t = Instant::now();
    let mut killed_at = 0;
    loop {
        let len = fs::metadata(&csv).map(|m| m.len()).unwrap_or(0);
        if len > 60_000 {
            killed_at = len;
            let _ = child.kill();
            break;
        }
        if child.try_wait().unwrap().is_some() || t.elapsed() > Duration::from_secs(120) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let _ = child.wait();
    out(sc, "killed_at_csv_bytes", killed_at);
    out(sc, "child_run_ms", t.elapsed().as_millis());
    // Restart.
    let env = Env::reopen(root, sc);
    let rows_db = db_rows(&env);
    let gone: usize = (0..1000)
        .filter(|i| !d.join("b").join(format!("k{i:04}.txt")).exists())
        .count();
    out(sc, "db_rows_after_kill", rows_db);
    out(sc, "csv_rows_after_kill_before_sync", csv_rows(&csv));
    out(sc, "files_actually_deleted", gone);
    let g = env.lock.lock();
    let r = env.with(|ctx| sync_deletion_log(ctx, &g));
    drop(g);
    out(sc, "sync_on_restart", format!("{r:?}"));
    out(sc, "csv_rows_after_sync", csv_rows(&csv));
    // A torn tail (what a power cut can leave): cut the file, then sync again.
    let len = fs::metadata(&csv).unwrap().len();
    fs::OpenOptions::new()
        .write(true)
        .open(&csv)
        .unwrap()
        .set_len(len - 3000)
        .unwrap();
    out(sc, "csv_rows_after_truncate", csv_rows(&csv));
    let g = env.lock.lock();
    let r = env.with(|ctx| sync_deletion_log(ctx, &g));
    drop(g);
    out(sc, "sync_after_truncate", format!("{r:?}"));
    out(sc, "csv_rows_after_truncate_sync", csv_rows(&csv));
    out(sc, "listing", list_dir(&csv_dir));
    out(sc, "FOLDER", csv_dir.display());
    out(sc, "DB", env.dir.join("db.sqlite3").display());
}

fn killchild(dir: &Path) {
    let root = dir.parent().unwrap();
    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    let mut env = Env::reopen(root, &name);
    env.max_gid = 1000;
    let ids: Vec<u64> = extras(&env).iter().map(|e| e.0).collect();
    let _ = delete(&env, &ids, DeleteMode::Permanent);
}

/// Row 17: the reports folder is not in scan results.
fn excluded(root: &Path) {
    let sc = "excluded";
    let mut env = Env::new(root, sc);
    let d = env.data.clone();
    dup(&d, "keep.txt", b"user data one", &["x", "y"]);
    let s = scan(
        &mut env,
        vec![d.clone()],
        vec![PathBuf::from("@parent")],
        None,
    );
    out(sc, "first_scan", s.end);
    let folder = folder_of(&env).unwrap();
    // The user copies a scan folder into a scanned folder.
    let copy = d.join("copied scan");
    fs::create_dir_all(&copy).unwrap();
    fs::copy(
        folder.join("Scan result.xlsx"),
        copy.join("Scan result.xlsx"),
    )
    .unwrap();
    let scan_root = env.dir.clone();
    let paths = |env: &Env| -> Vec<String> {
        let gids: Vec<u64> = (1..=env.max_gid).collect();
        let mut v: Vec<String> = env
            .store
            .lock()
            .group_files(&gids)
            .unwrap()
            .into_iter()
            .map(|f| f.path.display().to_string())
            .collect();
        v.sort();
        v
    };
    // Control: nothing excluded, the reports folder is inside the scanned root.
    let s = scan(&mut env, vec![scan_root.clone()], vec![], None);
    out(sc, "control_scan", s.end);
    let p = paths(&env);
    out(
        sc,
        "control_has_reports_files",
        p.iter().any(|x| x.contains("ClearVault Reports")),
    );
    // Real: the settings path with the reports parent excluded (D4).
    let excl = with_reports_excluded(&AppSettings::default()).custom_excluded_folders;
    let mut excl2 = excl.clone();
    excl2.push(env.parent.clone());
    let s = scan(&mut env, vec![scan_root], excl2, None);
    out(sc, "excluded_scan", s.end);
    let p = paths(&env);
    out(
        sc,
        "excluded_has_reports_files",
        p.iter().any(|x| x.contains("ClearVault Reports")),
    );
    out(sc, "excluded_result_files", p.len());
}

/// Row 18: ms per file with the log, and the same run with no log, 1,000 files each.
fn speed(root: &Path) {
    let sc = "speed";
    let n = 1000;
    let mut env = Env::new(root, sc);
    let d = env.data.clone();
    for i in 0..n {
        dup(
            &d,
            &format!("s{i:04}.txt"),
            format!("speed {i:04}").as_bytes(),
            &["a", "b"],
        );
    }
    let s = scan(
        &mut env,
        vec![d.clone()],
        vec![PathBuf::from("@parent")],
        None,
    );
    out(
        sc,
        "scan",
        format!(
            "{} scan_ms={} report_ms={} groups={}",
            s.end, s.scan_ms, s.report_ms, env.max_gid
        ),
    );
    let ids: Vec<u64> = extras(&env).iter().map(|e| e.0).collect();
    let (st, ms) = delete(&env, &ids, DeleteMode::Permanent);
    status_line(sc, "with_log", &st, ms);
    out(
        sc,
        "with_log_ms_per_file",
        format!("{:.2}", ms as f64 / n as f64),
    );
    out(sc, "csv_rows", csv_rows(&log_of(&env).unwrap()));
    let csv = log_of(&env).unwrap();
    let t = Instant::now();
    let rebuilt = clearvault_ca_lib::deletion_log::rebuild(&csv, &env.store);
    out(
        sc,
        "rebuild_1000_rows_ms",
        format!("{} {:?}", t.elapsed().as_millis(), rebuilt.is_ok()),
    );
    out(sc, "FOLDER", folder_of(&env).unwrap().display());
    // Baseline: the same files and the same engine run, no database, no CSV.
    let d2 = env.dir.join("data2");
    for i in 0..n {
        dup(
            &d2,
            &format!("t{i:04}.txt"),
            format!("base {i:04}").as_bytes(),
            &["a", "b"],
        );
    }
    let s = scan(&mut env, vec![d2], vec![PathBuf::from("@parent")], None);
    out(sc, "scan2", s.end);
    let ids: Vec<u64> = extras(&env).iter().map(|e| e.0).collect();
    let loaded = load_groups(&env.store.lock(), &ids).unwrap();
    let paths: Vec<PathBuf> = loaded
        .groups
        .iter()
        .flat_map(|g| g.files.iter().map(|f| f.path.clone()))
        .collect();
    let prot = protections_for(&env, &paths);
    let cancel = AtomicBool::new(false);
    let t = Instant::now();
    let mut count = 0;
    run(
        &ids,
        Mode::Permanent,
        &ids.iter().copied().collect(),
        &loaded.groups,
        &prot,
        &RealFs { session: None },
        &cancel,
        &mut |_o| count += 1,
    );
    let ms = t.elapsed().as_millis();
    out(
        sc,
        "baseline_nolog_ms_per_file",
        format!("{:.2} (files={count})", ms as f64 / n as f64),
    );
}

fn hold(file: &str, secs: u64) {
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(file)
        .unwrap();
    println!("LOCKED");
    std::io::stdout().flush().unwrap();
    std::thread::sleep(Duration::from_secs(secs));
    drop(f);
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let root = a.get(1).map(PathBuf::from).unwrap_or_default();
    match a.first().map(String::as_str) {
        Some("hold") => hold(&a[1], a[2].parse().unwrap()),
        Some("killchild") => killchild(&root),
        Some("all") => {
            for f in [
                basic, trial, locked, b2, b3, readonly, excluded, kill, speed,
            ] {
                f(&root);
            }
        }
        Some("basic") => basic(&root),
        Some("trial") => trial(&root),
        Some("locked") => locked(&root),
        Some("b2") => b2(&root),
        Some("b3") => b3(&root),
        Some("readonly") => readonly(&root),
        Some("kill") => kill(&root),
        Some("excluded") => excluded(&root),
        Some("speed") => speed(&root),
        _ => {
            eprintln!("usage: reports_e2e all|basic|trial|locked|b2|b3|readonly|kill|excluded|speed <root>");
            std::process::exit(2);
        }
    }
}
