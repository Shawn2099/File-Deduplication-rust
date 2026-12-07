//! Dev-only end-to-end driver for the delete feature (delete plan chunk 10, step 2).
//!
//! It runs the production path without the window: `gate` -> `check_groups` ->
//! `check_confirmation` -> `core_engine::delete::preview` -> `core_engine::delete::run`, with the
//! real `RealFs` (over `platform::delete`) and a real `RecycleSession` on its own thread, exactly
//! as `start_delete_blocking` wires them. Only the Tauri state (snapshot store, record file,
//! status slot) is left out.
//!
//! It touches only uniquely named test files it creates in the folder it is given. A file it
//! sends to a Recycle Bin is removed from the bin again by matching the `$I` file that names it
//! exactly (no shell verb, so no dialog).
//!
//! ```text
//! delete_e2e general <dir>          rows that need no bin registry change (any machine)
//! delete_e2e bin <dir-on-test-vhd>  bin off / size rule / missing key (changes HKCU BitBucket
//!                                   values for that volume only; refuses C:)
//! delete_e2e speed <dir> <n>        n files, one per operation (refuses C:)
//! delete_e2e manifest <X:>          list the current user's bin folder on a drive
//! delete_e2e hold <file> <none|del> <secs>   helper child that keeps a file open
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use clearvault_ca_lib::commands::delete::{
    check_confirmation, check_groups, gate, DeleteMode, RealFs,
};
use core_engine::delete::{
    preview, run, FileOutcome, FileRef, FileResult, GroupCopies, Mode, Preview, RunEnd,
};
use core_engine::protections::{resolve_protections_with, ProtectionSet, Skips};
use domain::AppSettings;
use platform::delete::{identity, BinCheck, RecycleSession};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const BITBUCKET: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";

// ---------------------------------------------------------------------------------------
// Rows
// ---------------------------------------------------------------------------------------

#[derive(Default)]
struct Rows {
    fails: u32,
}

impl Rows {
    fn row(&mut self, id: &str, expected: &str, observed: &str, pass: bool) {
        if !pass {
            self.fails += 1;
        }
        println!(
            "ROW|{id}|{}|expected: {expected}|observed: {observed}",
            if pass { "PASS" } else { "FAIL" }
        );
    }
    fn note(&self, text: &str) {
        println!("NOTE|{text}");
    }
}

fn nonce() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------------------
// Snapshot, protections, pipeline
// ---------------------------------------------------------------------------------------

fn snap(id: u64, path: &Path) -> FileRef {
    // The same whole-seconds rule `matches_snapshot` uses. `\\?\` form so long paths work.
    let meta = fs::symlink_metadata(verbatim(path)).expect("snapshot metadata");
    let secs = meta
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    FileRef {
        id,
        path: path.to_path_buf(),
        size: meta.len(),
        modified: Some(i64::try_from(secs).unwrap()),
    }
}

fn verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if s.starts_with(r"\\?\") {
        p.to_path_buf()
    } else {
        PathBuf::from(format!(r"\\?\{s}"))
    }
}

fn protections(groups: &[GroupCopies]) -> ProtectionSet {
    let mut vols: Vec<PathBuf> = Vec::new();
    for f in groups.iter().flat_map(|g| g.files.iter()) {
        if let Some(r) = core_engine::roots::volume_root_of(&f.path) {
            if !vols.contains(&r) {
                vols.push(r);
            }
        }
    }
    resolve_protections_with(
        &vols,
        &AppSettings::default(),
        &std::env::temp_dir().join("clearvault_e2e_own_data"),
        Skips::ALL,
    )
    .expect("protections")
}

struct Piped {
    preview: Preview,
    outcomes: Vec<FileOutcome>,
    end: RunEnd,
    run_ms: u128,
}

/// What the click path does: request checks, preview, then the run on its own thread.
/// `force_confirm` adds ids to the confirmed set after the preview (planner-level checks).
fn pipeline(
    groups: &[GroupCopies],
    ids: &[u64],
    mode: DeleteMode,
    confirm_all: bool,
    force_confirm: &[u64],
    between: &dyn Fn(),
) -> Result<Piped, String> {
    gate(true, false, ids).map_err(|e| format!("gate: {e:?}"))?;
    check_groups(ids, groups).map_err(|e| format!("check_groups: {e:?}"))?;
    let confirmed_req: Vec<u64> = if confirm_all {
        ids.to_vec()
    } else {
        Vec::new()
    };
    check_confirmation(ids, mode, &confirmed_req).map_err(|e| format!("confirm: {e:?}"))?;
    let prot = protections(groups);
    let m: Mode = mode.into();
    let pv = preview(ids, m, groups, &prot, &RealFs { session: None });
    let no_bin: HashSet<u64> = pv.no_bin.ids.iter().copied().collect();
    let mut confirmed: HashSet<u64> = confirmed_req
        .iter()
        .copied()
        .filter(|i| no_bin.contains(i))
        .collect();
    confirmed.extend(force_confirm.iter().copied());
    between();
    let cancel = AtomicBool::new(false);
    let mut outcomes = Vec::new();
    let mut end = RunEnd::Finished;
    let mut run_ms = 0;
    std::thread::scope(|s| {
        s.spawn(|| {
            let session = if mode == DeleteMode::Recycle {
                Some(RecycleSession::new().expect("STA session"))
            } else {
                None
            };
            let fs = RealFs {
                session: session.as_ref(),
            };
            let t = Instant::now();
            end = run(ids, m, &confirmed, groups, &prot, &fs, &cancel, &mut |o| {
                outcomes.push(o)
            });
            run_ms = t.elapsed().as_millis();
        });
    });
    Ok(Piped {
        preview: pv,
        outcomes,
        end,
        run_ms,
    })
}

fn describe(o: &FileOutcome) -> String {
    match &o.result {
        FileResult::Recycled => "recycled".into(),
        FileResult::DeletedPermanently => "deleted_permanently".into(),
        FileResult::DeletedPermanentlyByWindows => "deleted_permanently_by_windows".into(),
        FileResult::GoneUnconfirmed => "deleted_unconfirmed".into(),
        FileResult::Skipped(r) => format!("skipped:{}", r.code()),
    }
}

fn first(p: &Piped) -> String {
    p.outcomes.first().map_or("none".into(), describe)
}

fn pv_summary(p: &Preview) -> String {
    let nb: Vec<String> = p
        .no_bin
        .by_reason
        .iter()
        .map(|r| format!("{:?}x{}", r.reason, r.count))
        .collect();
    let bl: Vec<String> = p
        .blocked
        .iter()
        .map(|(_, r)| r.code().to_string())
        .collect();
    format!(
        "recyclable={} no_bin={}[{}] blocked=[{}]",
        p.recyclable.count,
        p.no_bin.count,
        nb.join(","),
        bl.join(",")
    )
}

fn group(gid: u64, files: Vec<FileRef>) -> GroupCopies {
    GroupCopies {
        group_id: gid,
        files,
    }
}

fn mk(dir: &Path, name: &str, size: usize) -> PathBuf {
    let p = dir.join(name);
    let mut data = format!("clearvault e2e {name} {}\n", nonce()).into_bytes();
    data.resize(size.max(data.len()), b'x');
    fs::write(&p, data).unwrap();
    p
}

fn set_ro(p: &Path, ro: bool) {
    let mut perms = fs::metadata(verbatim(p)).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(ro);
    fs::set_permissions(verbatim(p), perms).unwrap();
}

// ---------------------------------------------------------------------------------------
// Recycle Bin cleanup (same technique as crates/platform/tests/delete_win.rs)
// ---------------------------------------------------------------------------------------

fn user_sid() -> String {
    let out = Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .rsplit(',')
        .next()
        .unwrap()
        .trim_matches('"')
        .to_string()
}

fn bin_dir(drive: &str) -> PathBuf {
    PathBuf::from(format!(r"{drive}\$Recycle.Bin\{}", user_sid()))
}

fn original_path_in_i_file(bytes: &[u8]) -> Option<String> {
    let version = u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
    let name = match version {
        1 => bytes.get(24..)?,
        2 => bytes.get(28..)?,
        _ => return None,
    };
    let units: Vec<u16> = name
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

fn drive_of(p: &Path) -> String {
    p.to_string_lossy()[..2].to_uppercase()
}

/// Long-name, lowercase form of a file's full path (as the bin stores it).
fn bin_key(p: &Path) -> String {
    let parent = fs::canonicalize(p.parent().unwrap()).unwrap();
    let parent = parent.to_string_lossy();
    let parent = parent.strip_prefix(r"\\?\").unwrap_or(&parent).to_string();
    format!(r"{parent}\{}", p.file_name().unwrap().to_string_lossy()).to_lowercase()
}

/// `$I` files of `drive`'s bin (current user) whose original path is in `wanted`.
fn find_in_bin(drive: &str, wanted: &HashSet<String>) -> Vec<PathBuf> {
    let dir = bin_dir(drive);
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    rd.filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("$I"))
        })
        .filter(|p| {
            fs::read(p)
                .ok()
                .and_then(|b| original_path_in_i_file(&b))
                .is_some_and(|s| wanted.contains(&s.to_lowercase()))
        })
        .collect()
}

/// Removes exactly the bin entries that name our test files (waits for the bin to catch up).
/// Returns how many entries were found and removed.
fn clean_bin(originals: &[PathBuf]) -> usize {
    if originals.is_empty() {
        return 0;
    }
    let drive = drive_of(&originals[0]);
    let wanted: HashSet<String> = originals.iter().map(|p| bin_key(p)).collect();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut removed = 0;
    loop {
        for i in find_in_bin(&drive, &wanted) {
            let name = i.file_name().unwrap().to_string_lossy().into_owned();
            let r = i.with_file_name(format!("$R{}", &name[2..]));
            // A recycled read-only file keeps the attribute on its $R file: clear it first.
            if let Ok(m) = fs::metadata(&r) {
                if m.is_file() {
                    let mut perms = m.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(&r, perms);
                    fs::remove_file(&r).expect("remove $R");
                }
            }
            fs::remove_file(&i).expect("remove $I");
            removed += 1;
        }
        if removed >= originals.len() || Instant::now() > deadline {
            return removed;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

fn in_bin(p: &Path) -> bool {
    let wanted: HashSet<String> = [bin_key_of_gone(p)].into_iter().collect();
    !find_in_bin(&drive_of(p), &wanted).is_empty()
}

/// `bin_key` for a file that no longer exists: canonicalise the parent only.
fn bin_key_of_gone(p: &Path) -> String {
    bin_key(p)
}

// ---------------------------------------------------------------------------------------
// Child helper that keeps a file open
// ---------------------------------------------------------------------------------------

fn hold_main(path: &str, mode: &str, secs: u64) {
    // 1|2|4 = FILE_SHARE_READ|WRITE|DELETE
    let share = if mode == "del" { 7 } else { 0 };
    let _f = OpenOptions::new()
        .read(true)
        .share_mode(share)
        .open(path)
        .expect("hold open");
    println!("READY");
    std::io::stdout().flush().unwrap();
    std::thread::sleep(Duration::from_secs(secs));
}

struct Holder(std::process::Child);

impl Holder {
    fn start(path: &Path, mode: &str) -> Holder {
        let exe = std::env::current_exe().unwrap();
        let mut c = Command::new(exe)
            .args(["hold", &path.to_string_lossy(), mode, "60"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(c.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line.trim(), "READY", "holder did not start");
        Holder(c)
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// ---------------------------------------------------------------------------------------
// General rows
// ---------------------------------------------------------------------------------------

fn general(root: &Path, r: &mut Rows) {
    let dir = root.join(format!("cv_e2e_{}_{}", std::process::id(), nonce()));
    fs::create_dir_all(&dir).unwrap();
    let mut bin_originals: Vec<PathBuf> = Vec::new();
    let drive = drive_of(&dir);
    r.note(&format!("test folder {}", dir.display()));

    // 1. internal NTFS recycle, restorable (it is in the bin), then cleaned
    {
        let keep = mk(&dir, "r1_keep.txt", 100);
        let t = mk(&dir, "r1_t.txt", 100);
        let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
        let p = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
        let ok = first(&p) == "recycled" && !t.exists() && keep.exists();
        let binned = in_bin(&t);
        r.row(
            "recycle_internal_ntfs",
            "preview recyclable=1; run recycled; file gone from folder and present in the bin; keeper intact",
            &format!(
                "{}; run={}; gone={}; in_bin={binned}; keeper={}",
                pv_summary(&p.preview),
                first(&p),
                !t.exists(),
                keep.exists()
            ),
            ok && binned && p.preview.recyclable.count == 1,
        );
        bin_originals.push(t);
    }

    // 2. read-only: recycled in recycle mode
    {
        let keep = mk(&dir, "r2_keep.txt", 100);
        let t = mk(&dir, "r2_t.txt", 100);
        set_ro(&t, true);
        let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
        let p = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
        let binned = in_bin(&t);
        r.row(
            "read_only_recycle_mode",
            "recycled (read-only attribute does not stop the bin)",
            &format!("run={}; gone={}; in_bin={binned}", first(&p), !t.exists()),
            first(&p) == "recycled" && !t.exists() && binned,
        );
        bin_originals.push(t);
    }

    // 3. read-only: permanent mode skipped, attribute not cleared
    {
        let keep = mk(&dir, "r3_keep.txt", 100);
        let t = mk(&dir, "r3_t.txt", 100);
        set_ro(&t, true);
        let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
        let p = pipeline(&g, &[2], DeleteMode::Permanent, true, &[], &|| {}).unwrap();
        let pv_ro = p
            .preview
            .blocked
            .iter()
            .any(|(_, r)| r.code() == "read_only");
        // planner level: confirmed explicitly, the run itself must still refuse
        let p2 = pipeline(&g, &[2], DeleteMode::Permanent, true, &[2], &|| {}).unwrap();
        let still_ro = fs::metadata(&t).unwrap().permissions().readonly();
        r.row(
            "read_only_permanent_mode",
            "preview blocked read_only; even if confirmed the run skips read_only; file intact, attribute kept",
            &format!(
                "preview blocked read_only={pv_ro}; run(unconfirmed)={}; run(forced confirm)={}; exists={}; still_read_only={still_ro}",
                first(&p),
                first(&p2),
                t.exists()
            ),
            pv_ro && first(&p2) == "skipped:read_only" && t.exists() && still_ro,
        );
        set_ro(&t, false);
    }

    // 4. locked (share 0) by another process -> in use, both modes
    {
        let keep = mk(&dir, "r4_keep.txt", 100);
        let t = mk(&dir, "r4_t.txt", 100);
        let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
        let h = Holder::start(&t, "none");
        let a = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
        let b = pipeline(&g, &[2], DeleteMode::Permanent, true, &[], &|| {}).unwrap();
        let kept = t.exists();
        drop(h);
        r.row(
            "locked_share0_other_process",
            "in_use in recycle mode and in permanent mode, file kept",
            &format!(
                "recycle={}; permanent={}; exists={kept}",
                first(&a),
                first(&b)
            ),
            first(&a) == "skipped:in_use" && first(&b) == "skipped:in_use" && kept,
        );
        // Try again after release succeeds
        let c = pipeline(&g, &[2], DeleteMode::Permanent, true, &[], &|| {}).unwrap();
        r.row(
            "locked_then_try_again",
            "after the other process lets go, permanent delete works",
            &format!("permanent={}", first(&c)),
            first(&c) == "deleted_permanently" && !t.exists(),
        );
    }

    // 5. held with FILE_SHARE_DELETE by another process -> deleted (permanent mode)
    {
        let keep = mk(&dir, "r5_keep.txt", 100);
        let t = mk(&dir, "r5_t.txt", 100);
        let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
        let h = Holder::start(&t, "del");
        let p = pipeline(&g, &[2], DeleteMode::Permanent, true, &[], &|| {}).unwrap();
        let gone = !t.exists();
        drop(h);
        std::thread::sleep(Duration::from_millis(500));
        let gone_after = !t.exists();
        r.row(
            "held_with_share_delete_other_process",
            "deleted_permanently (DeleteFileW true); the name is gone, at once or at the latest when the other process closes it",
            &format!(
                "permanent={}; name_gone_while_held={gone}; name_gone_after_holder_closed={gone_after}",
                first(&p)
            ),
            first(&p) == "deleted_permanently" && gone_after,
        );
    }

    // 6. permanent mode, unconfirmed and confirmed
    {
        let keep = mk(&dir, "r6_keep.txt", 100);
        let t = mk(&dir, "r6_t.txt", 100);
        let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
        let a = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
        bin_originals.push(t.clone());
        let _ = a;
        // (the file above went to the bin; make a fresh pair for the permanent checks)
        let keep2 = mk(&dir, "r6b_keep.txt", 100);
        let t2 = mk(&dir, "r6b_t.txt", 100);
        let g2 = [group(1, vec![snap(1, &keep2), snap(2, &t2)])];
        let nc = pipeline(&g2, &[2], DeleteMode::Permanent, false, &[], &|| {}).err();
        let p = pipeline(&g2, &[2], DeleteMode::Permanent, true, &[], &|| {}).unwrap();
        r.row(
            "permanent_requires_confirmation_and_works",
            "request without confirmation rejected (NeedsConfirmation); confirmed -> deleted_permanently; keeper stays",
            &format!(
                "unconfirmed request={}; confirmed run={}; keeper_exists={}; t_gone={}",
                nc.unwrap_or_else(|| "ACCEPTED".into()),
                first(&p),
                keep2.exists(),
                !t2.exists()
            ),
            first(&p) == "deleted_permanently" && keep2.exists() && !t2.exists(),
        );
    }

    // 7. long path
    {
        let mut long = dir.clone();
        for i in 0..5 {
            long.push(format!("long_segment_{i}_{}", "z".repeat(50)));
        }
        fs::create_dir_all(verbatim(&long)).unwrap();
        let keep = mk(&dir, "r7_keep.txt", 100);
        let t = long.join("r7_t.txt");
        fs::write(verbatim(&t), b"clearvault e2e long path").unwrap();
        let units = t.to_string_lossy().encode_utf16().count();
        let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
        let a = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
        let b = pipeline(&g, &[2], DeleteMode::Permanent, true, &[], &|| {}).unwrap();
        let still = fs::metadata(verbatim(&t)).is_ok();
        r.row(
            "long_path",
            "path > 259 units skipped path_too_long in both modes, file kept",
            &format!(
                "units={units}; recycle={}; permanent={}; exists={still}",
                first(&a),
                first(&b)
            ),
            units > 259
                && first(&a) == "skipped:path_too_long"
                && first(&b) == "skipped:path_too_long"
                && still,
        );
        let first_seg = dir.join(format!("long_segment_0_{}", "z".repeat(50)));
        fs::remove_dir_all(verbatim(&first_seg)).unwrap();
    }

    // 8. hard-link pair (request only the link)
    {
        let a = mk(&dir, "r8_a.txt", 100);
        let link = dir.join("r8_link.txt");
        fs::hard_link(&a, &link).unwrap();
        let c = mk(&dir, "r8_c.txt", 100);
        let g = [group(1, vec![snap(1, &a), snap(2, &link), snap(3, &c)])];
        let p = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
        r.row(
            "hard_link_pair",
            "skipped same_file_as_other_copy, both names intact",
            &format!("run={}; a={} link={}", first(&p), a.exists(), link.exists()),
            first(&p) == "skipped:same_file_as_other_copy" && a.exists() && link.exists(),
        );
    }

    // 9. changed after scan (snapshot, preview, then change, then run)
    {
        let keep = mk(&dir, "r9_keep.txt", 100);
        let t = mk(&dir, "r9_t.txt", 100);
        let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
        let tt = t.clone();
        let p = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &move || {
            let mut f = OpenOptions::new().append(true).open(&tt).unwrap();
            f.write_all(b"edited after the scan").unwrap();
        })
        .unwrap();
        r.row(
            "changed_after_scan_size",
            "preview recyclable (was fine), run re-check skips changed_since_scan, file kept",
            &format!(
                "{}; run={}; exists={}",
                pv_summary(&p.preview),
                first(&p),
                t.exists()
            ),
            first(&p) == "skipped:changed_since_scan" && t.exists(),
        );
        // same size, different modified time
        let keep = mk(&dir, "r9b_keep.txt", 100);
        let t = mk(&dir, "r9b_t.txt", 100);
        let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
        let tt = t.clone();
        let p = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &move || {
            let f = OpenOptions::new().write(true).open(&tt).unwrap();
            f.set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
                .unwrap();
        })
        .unwrap();
        r.row(
            "changed_after_scan_mtime",
            "same size, new modified time -> changed_since_scan, file kept",
            &format!("run={}; exists={}", first(&p), t.exists()),
            first(&p) == "skipped:changed_since_scan" && t.exists(),
        );
        // deleted after scan
        let keep = mk(&dir, "r9c_keep.txt", 100);
        let t = mk(&dir, "r9c_t.txt", 100);
        let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
        let tt = t.clone();
        let p = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &move || {
            fs::remove_file(&tt).unwrap();
        })
        .unwrap();
        r.row(
            "missing_after_scan",
            "skipped missing",
            &format!("run={}", first(&p)),
            first(&p) == "skipped:missing",
        );
    }

    // 10. keep-one enforced
    {
        let a = mk(&dir, "r10_a.txt", 100);
        let b = mk(&dir, "r10_b.txt", 100);
        let g = [group(1, vec![snap(1, &a), snap(2, &b)])];
        let e = pipeline(&g, &[1, 2], DeleteMode::Recycle, false, &[], &|| {}).err();
        // planner on its own (request check bypassed): rule 7 must still protect
        let prot = protections(&g);
        let cancel = AtomicBool::new(false);
        let mut outs = Vec::new();
        let fs_ = RealFs { session: None };
        run(
            &[1, 2],
            Mode::Permanent,
            &[1u64, 2].into_iter().collect(),
            &g,
            &prot,
            &fs_,
            &cancel,
            &mut |o| outs.push(describe(&o)),
        );
        // the other copy changed -> no verified copy left
        let keep = mk(&dir, "r10_k.txt", 100);
        let t = mk(&dir, "r10_t.txt", 100);
        let g2 = [group(1, vec![snap(1, &keep), snap(2, &t)])];
        {
            let mut f = OpenOptions::new().append(true).open(&keep).unwrap();
            f.write_all(b"changed").unwrap();
        }
        let p = pipeline(&g2, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
        r.row(
            "keep_one_enforced",
            "all copies requested -> rejected KeepOneCopy; planner alone deletes nothing; kept copy changed -> no_verified_copy_left",
            &format!(
                "request check={}; planner-only={:?}; files_exist={}/{}; changed-keeper run={}; t_exists={}",
                e.clone().unwrap_or_else(|| "ACCEPTED".into()),
                outs,
                a.exists(),
                b.exists(),
                first(&p),
                t.exists()
            ),
            e.is_some_and(|s| s.contains("KeepOneCopy"))
                && a.exists()
                && b.exists()
                && first(&p) == "skipped:no_verified_copy_left"
                && t.exists(),
        );
    }

    // 11. WOF-compressed file (Compact OS) is not a link
    {
        let keep = mk(&dir, "r11_keep.txt", 1_000_000);
        let t = mk(&dir, "r11_t.txt", 1_000_000);
        let out = Command::new("compact")
            .args(["/c", "/exe:xpress4k", &t.to_string_lossy()])
            .output();
        let compact_msg = out
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .replace('\n', " / ")
            })
            .unwrap_or_else(|e| format!("compact failed to run: {e}"));
        let id = identity(&t).unwrap();
        if compact_msg.contains("were compressed") && !compact_msg.contains(" 0 files") {
            let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
            let p = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
            r.row(
                "wof_compressed_file",
                "file compressed by Compact OS (WOF) is not skipped as a link: recycled normally",
                &format!(
                    "compact: {}; identity.is_reparse_point={} is_link={}; run={}",
                    compact_msg.chars().take(160).collect::<String>(),
                    id.is_reparse_point,
                    id.is_link,
                    first(&p)
                ),
                !id.is_link && first(&p) == "recycled",
            );
            bin_originals.push(t);
        } else {
            r.note(&format!(
                "wof_compressed_file N/A: compact did not compress ({compact_msg})"
            ));
        }
    }

    // cleanup
    let removed = clean_bin(&bin_originals);
    r.row(
        "cleanup_bin_items",
        &format!(
            "{} bin entries of ours found and removed",
            bin_originals.len()
        ),
        &format!("{removed} removed"),
        removed == bin_originals.len(),
    );
    // Read-only leftovers and everything else in our own folder.
    for e in fs::read_dir(&dir).unwrap().flatten() {
        {
            let p = e.path();
            if p.is_file() {
                set_ro(&p, false);
            }
        }
    }
    fs::remove_dir_all(&dir).unwrap();
    r.note(&format!(
        "removed {} (exists={})",
        dir.display(),
        dir.exists()
    ));
    let _ = drive;
}

// ---------------------------------------------------------------------------------------
// Bin registry rows (test VHD only)
// ---------------------------------------------------------------------------------------

fn volume_guid(drive: &str) -> String {
    let out = Command::new("mountvol")
        .args([drive, "/L"])
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let start = s.find('{').expect("volume guid");
    let end = s.find('}').expect("volume guid");
    s[start..=end].to_string()
}

struct Key(String);

impl Key {
    fn exists(&self) -> bool {
        Command::new("reg")
            .args(["query", &self.0])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    fn set(&self, name: &str, v: u32) {
        let o = Command::new("reg")
            .args([
                "add",
                &self.0,
                "/v",
                name,
                "/t",
                "REG_DWORD",
                "/d",
                &v.to_string(),
                "/f",
            ])
            .output()
            .unwrap();
        assert!(o.status.success(), "reg add failed");
    }
    fn get(&self, name: &str) -> Option<u32> {
        let o = Command::new("reg")
            .args(["query", &self.0, "/v", name])
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&o.stdout).to_string();
        let line = s.lines().find(|l| l.contains(name))?;
        let hex = line.split_whitespace().last()?.trim_start_matches("0x");
        u32::from_str_radix(hex, 16).ok()
    }
    fn delete(&self) {
        let _ = Command::new("reg").args(["delete", &self.0, "/f"]).output();
    }
}

fn disk_total(drive: &str) -> u64 {
    platform::drives::disk_space(Path::new(&format!(r"{drive}\")))
        .map(|d| d.total_bytes)
        .unwrap_or(0)
}

fn one(dir: &Path, tag: &str, size: usize) -> (Vec<GroupCopies>, PathBuf) {
    let keep = mk(dir, &format!("{tag}_keep.dat"), size);
    let t = mk(dir, &format!("{tag}_t.dat"), size);
    (vec![group(1, vec![snap(1, &keep), snap(2, &t)])], t)
}

fn bin_rows(root: &Path, r: &mut Rows) {
    let drive = drive_of(root);
    assert!(drive != "C:", "refusing to run bin rows on C:");
    let dir = root.join(format!("cv_e2e_{}_{}", std::process::id(), nonce()));
    fs::create_dir_all(&dir).unwrap();
    let guid = volume_guid(&drive);
    let key = Key(format!(r"{BITBUCKET}\{guid}"));
    r.note(&format!(
        "volume {drive} {guid}; key present at start: {}",
        key.exists()
    ));
    let total = disk_total(&drive);
    let one_pct = total / 100;
    r.note(&format!("volume total {total} bytes; 1 % = {one_pct}"));
    let mut originals: Vec<PathBuf> = Vec::new();
    key.delete();

    // missing key, preview both sizes (key stays absent)
    let (g_small, t_small) = one(&dir, "k_small", 1_048_576);
    let (g_big, t_big) = one(&dir, "k_big", usize::try_from(one_pct + 1_048_576).unwrap());
    let key_before = key.exists();
    let pv_small = pipeline(&g_small, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
    // (pipeline also ran the recycle for small; the key is created by Windows now)
    r.row(
        "missing_key_small_file_recycled",
        &format!("key absent, file 1 MiB <= 1 % ({one_pct}): recyclable and recycled; Windows creates the key"),
        &format!(
            "{}; run={}; key_absent_before_run={}; key_exists_after={}; MaxCapacity={:?} NukeOnDelete={:?}",
            pv_summary(&pv_small.preview),
            first(&pv_small),
            !key_before,
            key.exists(),
            key.get("MaxCapacity"),
            key.get("NukeOnDelete")
        ),
        first(&pv_small) == "recycled" && key.exists() && !key_before,
    );
    originals.push(t_small);
    key.delete(); // our own test volume's key only
    let pb = pipeline(&g_big, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
    r.row(
        "missing_key_big_file_bin_unknown",
        "key absent, file > 1 %: no_bin reason Unknown (bin_unknown); run keeps it, never permanent",
        &format!(
            "{}; run={}; exists={}; key_created={}",
            pv_summary(&pb.preview),
            first(&pb),
            t_big.exists(),
            key.exists()
        ),
        pb.preview.no_bin.by_reason.len() == 1
            && format!("{:?}", pb.preview.no_bin.by_reason[0].reason) == "Unknown"
            && first(&pb) == "skipped:recycle_bin_not_available"
            && t_big.exists()
            && !key.exists(),
    );

    // size rule at MaxCapacity = 10 MiB
    key.set("NukeOnDelete", 0);
    key.set("MaxCapacity", 10);
    let half = 5 * 1_048_576usize;
    let (g, t_half) = one(&dir, "s_half", half);
    let p = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
    r.row(
        "size_rule_exactly_half_cap",
        "cap 10 MiB, file exactly 5 MiB (5,242,880) recyclable and recycled",
        &format!("{}; run={}", pv_summary(&p.preview), first(&p)),
        first(&p) == "recycled" && p.preview.recyclable.count == 1,
    );
    originals.push(t_half);
    let (g, t_over) = one(&dir, "s_over", half + 1);
    let p = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
    r.row(
        "size_rule_half_cap_plus_1",
        "5 MiB + 1 byte -> no_bin TooBig (too_big); run keeps it, never permanent",
        &format!(
            "{}; run={}; exists={}",
            pv_summary(&p.preview),
            first(&p),
            t_over.exists()
        ),
        p.preview.no_bin.by_reason.len() == 1
            && format!("{:?}", p.preview.no_bin.by_reason[0].reason) == "TooBig"
            && first(&p) == "skipped:recycle_bin_not_available"
            && t_over.exists(),
    );

    // bin turned off
    key.set("NukeOnDelete", 1);
    let (g, t_off) = one(&dir, "off", 1000);
    let p = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &|| {}).unwrap();
    r.row(
        "bin_off_nukeondelete",
        "NukeOnDelete=1 -> no_bin BinOff (bin_off); run keeps the file, never permanent",
        &format!(
            "{}; run={}; exists={}",
            pv_summary(&p.preview),
            first(&p),
            t_off.exists()
        ),
        p.preview.no_bin.by_reason.len() == 1
            && format!("{:?}", p.preview.no_bin.by_reason[0].reason) == "BinOff"
            && first(&p) == "skipped:recycle_bin_not_available"
            && t_off.exists(),
    );

    // bin turned off AFTER the preview
    key.set("NukeOnDelete", 0);
    key.set("MaxCapacity", 100);
    let (g, t_after) = one(&dir, "after", 1000);
    let k2 = Key(key.0.clone());
    let p = pipeline(&g, &[2], DeleteMode::Recycle, false, &[], &move || {
        k2.set("NukeOnDelete", 1)
    })
    .unwrap();
    r.row(
        "bin_off_after_preview",
        "preview recyclable; bin turned off before the run -> skipped recycle_bin_not_available, kept, never permanent",
        &format!(
            "{}; run={}; exists={}",
            pv_summary(&p.preview),
            first(&p),
            t_after.exists()
        ),
        p.preview.recyclable.count == 1
            && first(&p) == "skipped:recycle_bin_not_available"
            && t_after.exists(),
    );
    key.set("NukeOnDelete", 0);

    // identity + bin_check sanity straight from platform
    r.note(&format!(
        "bin_check(1000 B) after restore = {:?}",
        platform::delete::bin_check(&t_after, 1000)
    ));
    let _ = BinCheck::Recycle;

    // cleanup
    let removed = clean_bin(&originals);
    r.row(
        "cleanup_bin_items",
        &format!(
            "{} entries of ours removed from the test volume's bin",
            originals.len()
        ),
        &format!("{removed} removed"),
        removed == originals.len(),
    );
    key.delete();
    r.note(&format!(
        "registry key for {guid} removed (exists={})",
        key.exists()
    ));
    fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------------------
// Speed
// ---------------------------------------------------------------------------------------

fn speed(root: &Path, n: usize, r: &mut Rows) {
    let drive = drive_of(root);
    assert!(drive != "C:", "refusing to run the speed rows on C:");
    let dir = root.join(format!("cv_e2e_speed_{}_{}", std::process::id(), nonce()));
    fs::create_dir_all(&dir).unwrap();
    let mut groups = Vec::new();
    let mut ids = Vec::new();
    let mut targets = Vec::new();
    let t0 = Instant::now();
    for i in 0..n {
        let keep = mk(&dir, &format!("s{i}_keep.txt"), 200);
        let t = mk(&dir, &format!("s{i}_t.txt"), 200);
        let kid = (i as u64) * 2 + 1;
        groups.push(group(
            i as u64 + 1,
            vec![snap(kid, &keep), snap(kid + 1, &t)],
        ));
        ids.push(kid + 1);
        targets.push(t);
    }
    r.note(&format!(
        "created {} files in {} ms",
        n * 2,
        t0.elapsed().as_millis()
    ));
    let p = pipeline(&groups, &ids, DeleteMode::Recycle, false, &[], &|| {}).unwrap();
    let recycled = p
        .outcomes
        .iter()
        .filter(|o| o.result == FileResult::Recycled)
        .count();
    let per = p.run_ms as f64 / n as f64;
    r.row(
        "speed_1000_files_recycle",
        &format!("{n} files recycled one per operation; ms per file noted (plan: ~20 ms on W11)"),
        &format!(
            "recycled={recycled}/{n}; end={:?}; run {} ms total = {per:.1} ms per file",
            p.end, p.run_ms
        ),
        recycled == n && p.end == RunEnd::Finished,
    );
    let removed = clean_bin(&targets);
    r.row(
        "cleanup_bin_items",
        &format!("{n} entries of ours removed from the test volume's bin"),
        &format!("{removed} removed"),
        removed == n,
    );
    fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------------------

fn manifest(drive: &str) {
    let dir = bin_dir(&drive.to_uppercase());
    let mut lines: Vec<String> = fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| {
                    let m = e.metadata().ok();
                    let secs = m
                        .as_ref()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs());
                    format!(
                        "{}|{}|{secs}",
                        e.file_name().to_string_lossy(),
                        m.map_or(0, |m| m.len())
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    lines.sort();
    for l in &lines {
        println!("{l}");
    }
    println!("COUNT|{}", lines.len());
}

/// Compact OS (WOF) file in permanent mode, for a volume where recycling is not allowed here.
fn wof(root: &Path, r: &mut Rows) {
    let dir = root.join(format!("cv_e2e_wof_{}_{}", std::process::id(), nonce()));
    fs::create_dir_all(&dir).unwrap();
    let keep = mk(&dir, "w_keep.txt", 1_000_000);
    let t = mk(&dir, "w_t.txt", 1_000_000);
    let out = Command::new("compact")
        .args(["/c", "/exe:xpress4k", &t.to_string_lossy()])
        .output()
        .unwrap();
    let msg = String::from_utf8_lossy(&out.stdout).replace(
        "
", " ",
    );
    let compressed = msg.contains("1 files within") && msg.contains("were compressed");
    let id = identity(&t).unwrap();
    let g = [group(1, vec![snap(1, &keep), snap(2, &t)])];
    let p = pipeline(&g, &[2], DeleteMode::Permanent, true, &[], &|| {}).unwrap();
    r.row(
        "wof_compressed_file_permanent",
        "WOF (Compact OS) file is not skipped as a link or unverifiable: deleted_permanently",
        &format!(
            "compact_ok={compressed}; identity.is_reparse_point={} is_link={}; run={}; gone={}",
            id.is_reparse_point,
            id.is_link,
            first(&p),
            !t.exists()
        ),
        compressed && first(&p) == "deleted_permanently" && !t.exists(),
    );
    set_ro(&keep, false);
    fs::remove_dir_all(&dir).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut rows = Rows::default();
    match a.first().map(String::as_str) {
        Some("hold") => hold_main(&a[1], &a[2], a[3].parse().unwrap()),
        Some("manifest") => manifest(&a[1]),
        Some("general") => general(Path::new(&a[1]), &mut rows),
        Some("wof") => wof(Path::new(&a[1]), &mut rows),
        Some("bin") => bin_rows(Path::new(&a[1]), &mut rows),
        Some("speed") => speed(Path::new(&a[1]), a[2].parse().unwrap(), &mut rows),
        _ => {
            eprintln!("usage: delete_e2e general|bin|speed|manifest|hold ...");
            std::process::exit(2);
        }
    }
    if rows.fails > 0 {
        println!("SUMMARY|{} row(s) FAILED", rows.fails);
        std::process::exit(1);
    }
}
