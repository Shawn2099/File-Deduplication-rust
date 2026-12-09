//! Writes sample `Summary report.pdf` files (licensed, trial, no deletions) from synthetic data.
//! Usage: cargo run --release -p reporting --example sample -- <output dir>
#![allow(clippy::unwrap_used, clippy::expect_used)] // test/dev code only

use domain::{DeletionCounts, ReportMeta, ScanFacts, ScanResult, SkippedLocation};
use reporting::{render_summary, Clock, SummaryModel};
use std::path::PathBuf;

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("output dir"));
    std::fs::create_dir_all(&out).unwrap();
    let result = ScanResult {
        scan_id: "sample".into(),
        completed_at_utc: "2026-12-06T09:02:00Z".into(),
        scanned_roots: [
            r"D:\Clients\Sri Lakshmi Traders\FY 2023-24",
            r"E:\Backup\Old Files",
            r"\\fileserver\accounts\Shared\Audit 2022",
            r"C:\Users\Admin\Downloads",
        ]
        .iter()
        .map(PathBuf::from)
        .collect(),
        total_files_scanned: 148_320,
        total_groups: 0,
        extra_copies: 0,
        extra_copies_bytes: 0,
        trial_limited: false,
        groups: Vec::new(),
    };
    let facts = ScanFacts {
        found_groups: 1_284,
        found_extra_copies: 3_902,
        found_extra_bytes: 48_300_000_000,
        xlsx_sha256: "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08".into(),
        ..Default::default()
    };
    let deleted = DeletionCounts {
        recycled: 212,
        permanent: 18,
        by_windows: 2,
        skipped: 3,
        rows: 235,
        gone_bytes: 6_400_000_000,
        ..Default::default()
    };
    let meta = |label: &str| ReportMeta {
        organisation_label: label.into(),
        unreadable_count: 31,
        skipped_locations: vec![SkippedLocation {
            path: PathBuf::from(r"F:\"),
            reason: "unavailable".into(),
        }],
        deletions: Vec::new(),
    };
    for (tag, label, counts) in [
        (
            "licensed",
            "Sri Lakshmi & Associates, Chartered Accountants",
            deleted.clone(),
        ),
        ("trial", "TRIAL VERSION", deleted.clone()),
        (
            "nodeletions",
            "Sri Lakshmi & Associates",
            DeletionCounts::default(),
        ),
    ] {
        let mut r = result.clone();
        r.trial_limited = tag == "trial";
        let m = SummaryModel::build(
            &r,
            &meta(label),
            &facts,
            &counts,
            true,
            Clock::with_offset_seconds(19_800),
        );
        let bytes = render_summary(&m, 1_765_000_000).unwrap_or_else(|e| panic!("{e}"));
        let path = out.join(format!("sample_{tag}.pdf"));
        std::fs::write(&path, bytes).unwrap();
        println!("{}", path.display());
    }
}
