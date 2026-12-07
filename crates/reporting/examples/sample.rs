//! Writes sample reports (PDF and XLSX, licensed and trial) from synthetic data.
//! Usage: cargo run --release -p reporting --example sample -- <output dir>
#![allow(clippy::unwrap_used, clippy::expect_used)] // test/dev code only

use domain::{
    DeletionRecord, DuplicateFile, DuplicateGroup, ReportFormat, ReportMeta, ScanResult,
    SkippedLocation,
};
use reporting::{export_model, Clock, ReportModel};
use std::path::PathBuf;

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("output dir"));
    std::fs::create_dir_all(&out).unwrap();
    let names = [
        "കണക്ക്_2024.xlsx",
        "ശ്രീ ലക്ഷ്മി ട്രേഡേഴ്സ്.pdf",
        "खाता बही.xlsx",
        "बैंक विवरण मार्च.pdf",
        "فاتورة ٢٠٢٤.pdf",
        "كشف حساب.xlsx",
        "Invoice 2023-24.pdf",
        "GST Return GSTR-3B.pdf",
        "Balance Sheet FY22.docx",
        "Tally Backup.zip",
        "Mail Archive.pst",
        "Site Photo.jpg",
        "Annual Meeting.mp4",
        "Voice note.mp3",
        "company.tbk",
        "notes.txt",
    ];
    let roots = [
        r"D:\Clients\Sri Lakshmi Traders\FY 2023-24\Bank Statements\Quarter 2 Reconciliation",
        r"E:\Backup\Old Files\Archive",
        "//fileserver/accounts/Shared/Audit 2022",
        r"D:\Users\Shibu\Documents\ശ്രീ ലക്ഷ്മി\കണക്ക്",
        r"C:\Users\Admin\Downloads",
    ];
    let bs = char::from(92u8).to_string();
    let roots: Vec<String> = roots.iter().map(|r| r.replace('/', &bs)).collect();
    let mut groups = Vec::new();
    for i in 0..300usize {
        let name = if i < names.len() * 18 {
            names[i % names.len()].to_string()
        } else {
            format!("file{i}.pdf")
        };
        let name = if i >= names.len() {
            format!("{i:03}_{name}")
        } else {
            name
        };
        let size = 1000 + ((i as u64 * 7919) % 5000) * 1_048_576 / (1 + (i as u64 % 7));
        let copies = 2 + (i % 4) + if i == 5 { 40 } else { 0 };
        let files: Vec<DuplicateFile> = (0..copies)
            .map(|c| {
                let root = &roots[(i + c) % roots.len()];
                let year = 2014 + ((i + c) % 13) as i64;
                DuplicateFile {
                    path: PathBuf::from(format!(r"{root}\{c}\{name}")),
                    file_name: name.clone(),
                    extension: name.rsplit('.').next().unwrap_or("").to_string(),
                    size_bytes: size,
                    modified_timestamp: if (i + c) % 17 == 0 {
                        None
                    } else {
                        Some((year - 1970) * 31_556_952 + 86_400 * (i as i64 % 300))
                    },
                    modified_nanos: None,
                }
            })
            .collect();
        groups.push(DuplicateGroup::new(
            format!("grp-{:05}", i + 1),
            size,
            files,
        ));
    }
    let t = domain::group_totals(&groups);
    let mut result = ScanResult {
        scan_id: "sample".into(),
        completed_at_utc: "2026-12-06T09:02:00Z".into(),
        scanned_roots: roots.iter().map(PathBuf::from).collect(),
        total_files_scanned: 148_320,
        total_groups: t.total_groups,
        extra_copies: t.extra_copies,
        extra_copies_bytes: t.extra_copies_bytes,
        trial_limited: false,
        groups,
    };
    let meta = |label: &str| ReportMeta {
        organisation_label: label.into(),
        unreadable_count: 31,
        skipped_locations: vec![SkippedLocation {
            path: PathBuf::from(r"F:\"),
            reason: "drive not available".into(),
        }],
        deletions: sample_deletions(),
    };
    for (tag, label, trial) in [
        (
            "licensed",
            "Sri Lakshmi & Associates, Chartered Accountants",
            false,
        ),
        ("trial", "TRIAL VERSION", true),
    ] {
        if trial {
            result.groups.truncate(50);
            let t = domain::group_totals(&result.groups);
            result.total_groups = t.total_groups;
            result.extra_copies = t.extra_copies;
            result.extra_copies_bytes = t.extra_copies_bytes;
            result.trial_limited = true;
        }
        let m = ReportModel::build(&result, &meta(label), Clock::with_offset_seconds(19_800));
        for (fmt, ext) in [(ReportFormat::Pdf, "pdf"), (ReportFormat::Excel, "xlsx")] {
            let path = out.join(format!("sample_{tag}.{ext}"));
            let t0 = std::time::Instant::now();
            export_model(&m, fmt, &path, 1_765_000_000).unwrap_or_else(|e| panic!("{e}"));
            println!(
                "{} {:.2}s {} bytes",
                path.display(),
                t0.elapsed().as_secs_f64(),
                std::fs::metadata(&path).unwrap().len()
            );
        }
    }
}

fn sample_deletions() -> Vec<DeletionRecord> {
    let rec = |at: &str, path: &str, size: u64, method: &str, result: &str| DeletionRecord {
        at_utc: at.into(),
        path: path.into(),
        size_bytes: size,
        hash: "a3f1c9d2e7b84a0f5c6e1d3b9a2f4c8e7d6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f".into(),
        kept_path: r"D:\Clients\Sharma\Statement.pdf".into(),
        method: method.into(),
        result: result.into(),
        ..Default::default()
    };
    vec![
        rec(
            "2026-12-06T10:15:30Z",
            r"E:\Backup\Sharma\Statement.pdf",
            2_400_000,
            "recycle",
            "recycled",
        ),
        rec(
            "2026-12-06T10:15:31Z",
            r"E:\Backup\=cmd()|calc.pdf",
            48_000,
            "permanent",
            "deleted",
        ),
        rec(
            "2026-12-06T10:15:32Z",
            r"E:\Backup\Old\Return 2019.xlsx",
            910_000,
            "recycle",
            "deleted_permanently_by_windows",
        ),
    ]
}
