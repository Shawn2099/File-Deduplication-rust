//! `ReportModel`: the single source of every total and breakdown in the PDF, the Excel file
//! (and, by using the same domain helpers, the Results screen). Built once from the stored
//! snapshot; the writers only format what is here.

use crate::dates::{parse_rfc3339, Clock};
use domain::{
    category_of_name, display_path, drive_of, human_size, indian, Category, DeletionCounts,
    DeletionRecord, DuplicateGroup, ReportMeta, ScanFacts, ScanResult, ALL_CATEGORIES,
};
use std::collections::HashMap;

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;
/// Years shown on the age chart (the scan year and the nine before it).
const AGE_YEARS: i32 = 10;

#[derive(Debug, Clone, PartialEq)]
pub struct TopGroup {
    /// Index into `ScanResult::groups`.
    pub group: usize,
    pub copies: u64,
    pub size_each: u64,
    pub extra_bytes: u64,
    /// Drives holding a copy, in first-seen order.
    pub found_on: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryRow {
    pub category: Category,
    pub groups: u64,
    pub extra_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveRow {
    pub drive: String,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeRow {
    pub label: &'static str,
    pub groups: u64,
    pub extra_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRow {
    pub folder: String,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearRow {
    pub label: String,
    pub files: u64,
    /// True for the "Unknown" column (drawn in grey).
    pub unknown: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotScanned {
    /// `(location, why)` for every selected location left out.
    pub locations: Vec<(String, String)>,
    pub unreadable: u64,
}

/// One piece of the plain summary sentence; `bold` pieces carry the key figures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub bold: bool,
}

pub struct ReportModel<'a> {
    pub result: &'a ScanResult,
    pub clock: Clock,
    pub organisation: String,
    pub is_trial: bool,
    /// The trial cut removed groups: the 50-group note is shown.
    pub trial_limited: bool,
    pub scan_unix: Option<i64>,
    pub locations: Vec<String>,
    pub not_scanned: NotScanned,

    pub files_scanned: u64,
    /// "Files with Duplicates".
    pub groups: u64,
    /// "Extra Copies Found".
    pub extra_copies: u64,
    /// "Space Used by Extra Copies".
    pub extra_bytes: u64,
    /// Every copy of every group.
    pub total_files: u64,
    pub total_bytes: u64,

    /// Indexes into `result.groups`, biggest extra space first (then name, then id).
    pub order: Vec<usize>,
    pub top: Vec<TopGroup>,
    pub by_category: Vec<CategoryRow>,
    pub by_drive: Vec<DriveRow>,
    pub by_size: Vec<SizeRow>,
    pub top_folders: Vec<FolderRow>,
    pub by_year: Vec<YearRow>,
    /// Copies last modified before `older_than_year`.
    pub older_files: u64,
    pub older_than_year: i32,
    pub sentence: Vec<Segment>,

    /// Files deleted after the scan, oldest first. The group figures above already describe
    /// the results after these deletions.
    pub deletions: Vec<DeletionRecord>,
    /// Moved to the Recycle Bin.
    pub deleted_recycled: u64,
    /// Not in the Recycle Bin: permanent deletes, including those Windows made itself.
    pub deleted_permanent: u64,
    /// Gone from the folder but not found in the Recycle Bin afterwards (not counted as
    /// permanent).
    pub deleted_unconfirmed: u64,
    /// The part of `deleted_permanent` that Windows deleted although the Recycle Bin was
    /// asked to keep the file.
    pub deleted_by_windows: u64,

    /// The scan's original totals and report facts (the `Scan result.xlsx` About sheet).
    /// Empty until [`ReportModel::with_scan_facts`] is called.
    pub facts: ScanFacts,
    pub app_version: String,
}

/// Space used by extra copies of one group: size x (copies - 1).
pub fn group_extra_bytes(g: &DuplicateGroup) -> u64 {
    g.file_size_bytes.saturating_mul(g.extra_copies())
}

/// The category a group counts under in the breakdowns: that of its display name, so every
/// group is counted exactly once and the rows add up to the total. (The results filter is
/// looser: a mixed group such as `a.jpg` + `b.mp4` appears under both categories.)
pub fn group_category(g: &DuplicateGroup) -> Category {
    category_of_name(&g.file_name)
}

/// How a deleted file left its folder, in plain words (PDF column and Excel "Method").
pub fn deletion_method_label(d: &DeletionRecord) -> &'static str {
    if d.result == "recycled" {
        "Recycle Bin"
    } else if d.result == "deleted_unconfirmed" {
        "Recycle Bin (not confirmed)"
    } else {
        "Permanent"
    }
}

/// What happened, in plain words (Excel "Result"; the PDF shortens it).
pub fn deletion_result_label(d: &DeletionRecord) -> &'static str {
    match d.result.as_str() {
        "recycled" => "Moved to the Recycle Bin",
        "deleted" => "Deleted permanently",
        "deleted_permanently_by_windows" => {
            "Deleted permanently by Windows (Recycle Bin did not keep it)"
        }
        "deleted_unconfirmed" => "Gone — not confirmed in the Recycle Bin; check the Recycle Bin",
        _ => "Deleted",
    }
}

fn why_skipped(reason: &str) -> &'static str {
    match reason {
        "protected" => "protected location",
        "cloud" => "cloud folder",
        "app_data" => "app data folder",
        "unavailable" => "drive not available",
        "missing" => "folder not found",
        "unreadable" => "folder could not be opened",
        _ => "skipped",
    }
}

fn parent_folder(path: &str) -> &str {
    match path.rfind(['\\', '/']) {
        Some(i) if i > 0 => &path[..i],
        _ => path,
    }
}

/// Orders by space used by extra copies, then name A-Z (case-insensitive), then id: the same
/// as the Results screen's default sort.
fn cmp_for_report(a: &DuplicateGroup, b: &DuplicateGroup) -> std::cmp::Ordering {
    group_extra_bytes(b)
        .cmp(&group_extra_bytes(a))
        .then_with(|| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()))
        .then_with(|| a.id.cmp(&b.id))
}

impl<'a> ReportModel<'a> {
    pub fn build(result: &'a ScanResult, meta: &ReportMeta, clock: Clock) -> ReportModel<'a> {
        let scan_unix = parse_rfc3339(&result.completed_at_utc);
        let scan_year = scan_unix.and_then(|t| clock.year(t));

        let mut order: Vec<usize> = (0..result.groups.len()).collect();
        order.sort_by(|&a, &b| cmp_for_report(&result.groups[a], &result.groups[b]));

        let mut groups = 0u64;
        let mut extra_copies = 0u64;
        let mut extra_bytes = 0u64;
        let mut total_files = 0u64;
        let mut total_bytes = 0u64;
        let mut cat_rows: HashMap<Category, (u64, u64)> = HashMap::new();
        let mut drives: HashMap<String, (u64, u64)> = HashMap::new();
        let mut folders: HashMap<String, (String, u64, u64)> = HashMap::new();
        let mut size_rows = [(0u64, 0u64); 5];
        let mut year_counts: HashMap<i32, u64> = HashMap::new();
        let mut unknown_year = 0u64;

        for g in &result.groups {
            groups += 1;
            extra_copies = extra_copies.saturating_add(g.extra_copies());
            let extra = group_extra_bytes(g);
            extra_bytes = extra_bytes.saturating_add(extra);
            let e = cat_rows.entry(group_category(g)).or_default();
            e.0 += 1;
            e.1 = e.1.saturating_add(extra);
            let bucket = match g.file_size_bytes {
                s if s < MIB => 0,
                s if s < 10 * MIB => 1,
                s if s < 100 * MIB => 2,
                s if s < GIB => 3,
                _ => 4,
            };
            size_rows[bucket].0 += 1;
            size_rows[bucket].1 = size_rows[bucket].1.saturating_add(extra);

            for f in &g.files {
                total_files += 1;
                total_bytes = total_bytes.saturating_add(f.size_bytes);
                let path = display_path(&f.path.to_string_lossy());
                let drive = drive_of(&path);
                let d = drives.entry(drive).or_default();
                d.0 += 1;
                d.1 = d.1.saturating_add(f.size_bytes);
                let parent = parent_folder(&path);
                let slot = match folders.get_mut(&parent.to_lowercase()) {
                    Some(slot) => slot,
                    None => {
                        folders
                            .entry(parent.to_lowercase())
                            .or_insert((parent.to_string(), 0, 0))
                    }
                };
                slot.1 += 1;
                slot.2 = slot.2.saturating_add(f.size_bytes);
                match f.modified_timestamp.and_then(|t| clock.year(t)) {
                    Some(y) => *year_counts.entry(y).or_default() += 1,
                    None => unknown_year += 1,
                }
            }
        }

        let mut by_category: Vec<CategoryRow> = ALL_CATEGORIES
            .iter()
            .filter_map(|c| {
                cat_rows.get(c).map(|&(g, b)| CategoryRow {
                    category: *c,
                    groups: g,
                    extra_bytes: b,
                })
            })
            .collect();
        by_category.sort_by(|a, b| {
            b.extra_bytes
                .cmp(&a.extra_bytes)
                .then(b.groups.cmp(&a.groups))
        });

        let mut by_drive: Vec<DriveRow> = drives
            .into_iter()
            .map(|(d, (files, bytes))| DriveRow {
                drive: if d.is_empty() {
                    "Unknown location".into()
                } else {
                    d
                },
                files,
                bytes,
            })
            .collect();
        by_drive.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.drive.cmp(&b.drive)));

        let labels = [
            "Under 1 MB",
            "1–10 MB",
            "10–100 MB",
            "100 MB–1 GB",
            "1 GB and over",
        ];
        let by_size: Vec<SizeRow> = labels
            .iter()
            .zip(size_rows)
            .map(|(l, (g, b))| SizeRow {
                label: l,
                groups: g,
                extra_bytes: b,
            })
            .collect();

        let mut top_folders: Vec<FolderRow> = folders
            .into_values()
            .map(|(folder, files, bytes)| FolderRow {
                folder,
                files,
                bytes,
            })
            .collect();
        top_folders.sort_by(|a, b| {
            b.bytes
                .cmp(&a.bytes)
                .then(b.files.cmp(&a.files))
                .then_with(|| a.folder.cmp(&b.folder))
        });
        top_folders.truncate(10);

        // Age chart: the scan year and the nine before it, "Before" for older, then Unknown.
        let last_year = scan_year.unwrap_or(1970);
        let first_year = last_year - (AGE_YEARS - 1);
        let mut by_year: Vec<YearRow> = Vec::new();
        let before: u64 = year_counts
            .iter()
            .filter(|(y, _)| **y < first_year)
            .map(|(_, n)| *n)
            .sum();
        by_year.push(YearRow {
            label: format!("Before {first_year}"),
            files: before,
            unknown: false,
        });
        for y in first_year..=last_year {
            let mut n = year_counts.get(&y).copied().unwrap_or(0);
            if y == last_year {
                // A date after the scan year (clock skew) still counts in the last column.
                n += year_counts
                    .iter()
                    .filter(|(yy, _)| **yy > last_year)
                    .map(|(_, c)| *c)
                    .sum::<u64>();
            }
            by_year.push(YearRow {
                label: y.to_string(),
                files: n,
                unknown: false,
            });
        }
        by_year.push(YearRow {
            label: "Unknown".into(),
            files: unknown_year,
            unknown: true,
        });
        let older_than_year = last_year - 6;
        let older_files: u64 = year_counts
            .iter()
            .filter(|(y, _)| **y < older_than_year)
            .map(|(_, n)| *n)
            .sum();

        let top: Vec<TopGroup> = order
            .iter()
            .take(10)
            .map(|&i| {
                let g = &result.groups[i];
                let mut found_on: Vec<String> = Vec::new();
                for f in &g.files {
                    let d = drive_of(&display_path(&f.path.to_string_lossy()));
                    let d = if d.is_empty() {
                        "Unknown".to_string()
                    } else {
                        d
                    };
                    if !found_on.contains(&d) {
                        found_on.push(d);
                    }
                }
                TopGroup {
                    group: i,
                    copies: g.copies() as u64,
                    size_each: g.file_size_bytes,
                    extra_bytes: group_extra_bytes(g),
                    found_on,
                }
            })
            .collect();

        let not_scanned = NotScanned {
            locations: meta
                .skipped_locations
                .iter()
                .map(|l| {
                    (
                        display_path(&l.path.to_string_lossy()),
                        why_skipped(&l.reason).to_string(),
                    )
                })
                .collect(),
            unreadable: meta.unreadable_count,
        };

        let mut model = ReportModel {
            result,
            clock,
            organisation: meta.organisation_label.trim().to_string(),
            is_trial: meta.is_trial(),
            trial_limited: result.trial_limited,
            scan_unix,
            locations: result
                .scanned_roots
                .iter()
                .map(|p| display_path(&p.to_string_lossy()))
                .collect(),
            not_scanned,
            files_scanned: result.total_files_scanned,
            groups,
            extra_copies,
            extra_bytes,
            total_files,
            total_bytes,
            order,
            top,
            by_category,
            by_drive,
            by_size,
            top_folders,
            by_year,
            older_files,
            older_than_year,
            sentence: Vec::new(),
            deleted_recycled: meta
                .deletions
                .iter()
                .filter(|d| d.result == "recycled")
                .count() as u64,
            deleted_permanent: meta
                .deletions
                .iter()
                .filter(|d| d.result != "recycled" && d.result != "deleted_unconfirmed")
                .count() as u64,
            deleted_unconfirmed: meta
                .deletions
                .iter()
                .filter(|d| d.result == "deleted_unconfirmed")
                .count() as u64,
            deleted_by_windows: meta
                .deletions
                .iter()
                .filter(|d| d.result == "deleted_permanently_by_windows")
                .count() as u64,
            deletions: meta.deletions.clone(),
            facts: ScanFacts::default(),
            app_version: String::new(),
        };
        model.sentence = model.build_sentence();
        model
    }

    /// Adds what the `Scan result.xlsx` About sheet states: the scan's original totals and the
    /// app version.
    pub fn with_scan_facts(mut self, facts: ScanFacts, app_version: &str) -> Self {
        self.facts = facts;
        self.app_version = app_version.to_owned();
        self
    }

    /// "Files deleted after the scan: N (Recycle Bin: a, permanent: b)"; `None` when nothing
    /// was deleted.
    pub fn deleted_line(&self) -> Option<String> {
        if self.deletions.is_empty() {
            return None;
        }
        let unconfirmed = if self.deleted_unconfirmed > 0 {
            format!(", not confirmed: {}", indian(self.deleted_unconfirmed))
        } else {
            String::new()
        };
        Some(format!(
            "Files deleted after the scan: {} (Recycle Bin: {}, permanent: {}{})",
            indian(self.deletions.len() as u64),
            indian(self.deleted_recycled),
            indian(self.deleted_permanent),
            unconfirmed
        ))
    }

    fn build_sentence(&self) -> Vec<Segment> {
        let seg = |t: String, b: bool| Segment { text: t, bold: b };
        if self.groups == 0 || self.extra_bytes == 0 {
            return vec![seg("No duplicate files were found.".into(), false)];
        }
        let pct = |part: u64, whole: u64| -> String {
            format!("{}%", ((part as f64 / whole as f64) * 100.0).round() as u64)
        };
        let mut out = Vec::new();
        if let Some(c) = self.by_category.first() {
            let scope = if self.trial_limited {
                format!("in these {} groups ", indian(self.groups))
            } else {
                String::new()
            };
            out.push(seg(format!("The most extra space {scope}is in "), false));
            out.push(seg(
                format!(
                    "{} ({})",
                    c.category.label(),
                    pct(c.extra_bytes, self.extra_bytes)
                ),
                true,
            ));
            out.push(seg(".".into(), false));
        }
        if self.groups > 10 {
            let top_bytes: u64 = self.top.iter().map(|t| t.extra_bytes).sum();
            out.push(seg(" The 10 largest groups hold ".into(), false));
            out.push(seg(
                format!(
                    "{} ({})",
                    human_size(top_bytes),
                    pct(top_bytes, self.extra_bytes)
                ),
                true,
            ));
            out.push(seg(
                format!(
                    " of the {} used by extra copies.",
                    human_size(self.extra_bytes)
                ),
                false,
            ));
        }
        out
    }

    /// The summary sentence as plain text (Excel).
    pub fn sentence_text(&self) -> String {
        self.sentence.iter().map(|s| s.text.as_str()).collect()
    }

    /// "Nothing left out" or the list of skipped locations and unreadable files, as plain text.
    pub fn not_scanned_text(&self) -> String {
        let mut parts: Vec<String> = self
            .not_scanned
            .locations
            .iter()
            .map(|(p, why)| format!("{p} ({why})"))
            .collect();
        if parts.is_empty() {
            parts.push("Nothing left out".into());
        }
        if self.not_scanned.unreadable > 0 {
            let n = self.not_scanned.unreadable;
            parts.push(format!(
                "{} {} could not be read",
                indian(n),
                if n == 1 { "file" } else { "files" }
            ));
        }
        parts.join(" · ")
    }

    /// Display file name of group `i` and the group's id.
    pub fn group(&self, i: usize) -> &DuplicateGroup {
        &self.result.groups[i]
    }
}

/// Everything the short `Summary report.pdf` shows, as plain values: no groups, no file
/// paths and no per-file rows. Built from the stored scan facts and the deletion counts.
#[derive(Debug, Clone)]
pub struct SummaryModel {
    pub clock: Clock,
    pub organisation: String,
    pub is_trial: bool,
    pub scan_unix: Option<i64>,
    /// The stored finish time as text, for when it cannot be read as a date.
    pub scan_fallback: String,
    pub locations: Vec<String>,
    pub not_scanned: NotScanned,
    pub files_scanned: u64,
    /// The scan's original totals (never changed by deletions).
    pub found_groups: u64,
    pub found_extra_copies: u64,
    pub found_extra_bytes: u64,
    pub found_estimated: bool,
    pub counts: DeletionCounts,
    pub xlsx_name: String,
    pub xlsx_present: bool,
    /// The hash stored when `Scan result.xlsx` was written (never re-computed here).
    pub xlsx_sha256: String,
    pub xlsx_recreated_at: Option<String>,
    pub csv_name: String,
}

impl SummaryModel {
    pub fn build(
        result: &ScanResult,
        meta: &ReportMeta,
        facts: &ScanFacts,
        counts: &DeletionCounts,
        xlsx_present: bool,
        clock: Clock,
    ) -> SummaryModel {
        SummaryModel {
            clock,
            organisation: meta.organisation_label.trim().to_string(),
            is_trial: meta.is_trial(),
            scan_unix: parse_rfc3339(&result.completed_at_utc),
            scan_fallback: result.completed_at_utc.clone(),
            locations: result
                .scanned_roots
                .iter()
                .map(|p| display_path(&p.to_string_lossy()))
                .collect(),
            not_scanned: NotScanned {
                locations: meta
                    .skipped_locations
                    .iter()
                    .map(|l| {
                        (
                            display_path(&l.path.to_string_lossy()),
                            why_skipped(&l.reason).to_string(),
                        )
                    })
                    .collect(),
                unreadable: meta.unreadable_count,
            },
            files_scanned: result.total_files_scanned,
            found_groups: facts.found_groups,
            found_extra_copies: facts.found_extra_copies,
            found_extra_bytes: facts.found_extra_bytes,
            found_estimated: facts.found_estimated,
            counts: counts.clone(),
            xlsx_name: crate::SCAN_RESULT_NAME.to_string(),
            xlsx_present,
            xlsx_sha256: facts.xlsx_sha256.clone(),
            xlsx_recreated_at: facts.xlsx_recreated_at.clone(),
            csv_name: "Deletion log.csv".to_string(),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use domain::{DuplicateFile, SkippedLocation};
    use std::path::PathBuf;

    pub fn file(path: &str, size: u64, modified: Option<i64>) -> DuplicateFile {
        let name = path.rsplit(['\\', '/']).next().unwrap_or(path).to_string();
        DuplicateFile {
            path: PathBuf::from(path),
            extension: String::new(),
            file_name: name,
            size_bytes: size,
            modified_timestamp: modified,
            modified_nanos: None,
        }
    }

    pub fn group(id: &str, size: u64, paths: &[&str]) -> DuplicateGroup {
        // 1,700,000,000 is Nov 2023.
        DuplicateGroup::new(
            id,
            size,
            paths
                .iter()
                .map(|p| file(p, size, Some(1_700_000_000)))
                .collect(),
        )
    }

    pub fn result(groups: Vec<DuplicateGroup>) -> ScanResult {
        let t = domain::group_totals(&groups);
        ScanResult {
            scan_id: "s".into(),
            completed_at_utc: "2026-12-06T09:02:00Z".into(),
            scanned_roots: vec![PathBuf::from(r"D:\Clients"), PathBuf::from(r"E:\Backup")],
            total_files_scanned: 148_320,
            total_groups: t.total_groups,
            extra_copies: t.extra_copies,
            extra_copies_bytes: t.extra_copies_bytes,
            trial_limited: false,
            groups,
        }
    }

    pub fn sample() -> ScanResult {
        result(vec![
            group(
                "g1",
                3_000_000_000,
                &[
                    r"D:\Clients\Audit.zip",
                    r"E:\Backup\Audit.zip",
                    r"E:\Backup\Old\Audit - Copy.zip",
                ],
            ),
            group(
                "g2",
                5_000_000,
                &[r"D:\Clients\a.pdf", r"\\nas\audit\x\a.pdf"],
            ),
            group("g3", 500, &[r"D:\Clients\n.txt", r"E:\Backup\n.txt"]),
            group("g4", 20_000_000, &[r"D:\Clients\m.pst", r"E:\Backup\m.pst"]),
            group("g5", 700, &[r"D:\Clients\z", r"E:\Backup\z"]),
        ])
    }

    fn meta() -> ReportMeta {
        ReportMeta {
            organisation_label: "Sri Lakshmi & Associates".into(),
            unreadable_count: 31,
            skipped_locations: vec![SkippedLocation {
                path: PathBuf::from(r"F:\"),
                reason: "unavailable".into(),
            }],
            deletions: Vec::new(),
        }
    }

    #[test]
    fn totals_come_from_the_groups_and_agree_everywhere() {
        let r = sample();
        let m = ReportModel::build(&r, &meta(), Clock::UTC);
        assert_eq!(m.groups, 5);
        assert_eq!(m.extra_copies, 2 + 1 + 1 + 1 + 1);
        assert_eq!(
            m.extra_bytes,
            6_000_000_000 + 5_000_000 + 500 + 20_000_000 + 700
        );
        assert_eq!(m.total_files, 3 + 2 + 2 + 2 + 2);
        // Every breakdown adds up to its total.
        assert_eq!(
            m.by_category.iter().map(|c| c.groups).sum::<u64>(),
            m.groups
        );
        assert_eq!(
            m.by_category.iter().map(|c| c.extra_bytes).sum::<u64>(),
            m.extra_bytes
        );
        assert_eq!(m.by_size.iter().map(|c| c.groups).sum::<u64>(), m.groups);
        assert_eq!(
            m.by_size.iter().map(|c| c.extra_bytes).sum::<u64>(),
            m.extra_bytes
        );
        assert_eq!(
            m.by_drive.iter().map(|d| d.files).sum::<u64>(),
            m.total_files
        );
        assert_eq!(
            m.by_drive.iter().map(|d| d.bytes).sum::<u64>(),
            m.total_bytes
        );
        assert_eq!(
            m.by_year.iter().map(|y| y.files).sum::<u64>(),
            m.total_files
        );
        // The model's totals equal the domain's own (what the screen's summary uses).
        let t = domain::group_totals(&r.groups);
        assert_eq!(
            (m.groups, m.extra_copies, m.extra_bytes),
            (t.total_groups as u64, t.extra_copies, t.extra_copies_bytes)
        );
    }

    #[test]
    fn order_and_top_ten_follow_extra_space() {
        let r = sample();
        let m = ReportModel::build(&r, &meta(), Clock::UTC);
        let names: Vec<&str> = m
            .order
            .iter()
            .map(|&i| r.groups[i].file_name.as_str())
            .collect();
        assert_eq!(
            names,
            vec!["Audit - Copy.zip", "m.pst", "a.pdf", "z", "n.txt"]
        );
        assert_eq!(m.top.len(), 5);
        assert_eq!(m.top[0].found_on, vec!["D:", "E:"]);
        assert_eq!(m.top[2].found_on.len(), 2);
        assert!(m.top[2].found_on.contains(&"D:".to_string()));
        assert!(m.top[2].found_on[0].starts_with(&"\\".repeat(2)));
        assert_eq!(m.by_category[0].category, Category::Archives);
    }

    #[test]
    fn ties_break_on_name_then_id() {
        let r = result(vec![
            group("g2", 10, &[r"D:\a\b.txt", r"D:\c\b.txt"]),
            group("g1", 10, &[r"D:\a\B.txt", r"D:\c\B.txt"]),
            group("g0", 10, &[r"D:\a\a.txt", r"D:\c\a.txt"]),
        ]);
        let m = ReportModel::build(&r, &meta(), Clock::UTC);
        let ids: Vec<&str> = m.order.iter().map(|&i| r.groups[i].id.as_str()).collect();
        assert_eq!(ids, vec!["g0", "g1", "g2"]);
    }

    #[test]
    fn not_scanned_and_sentence() {
        let r = sample();
        let m = ReportModel::build(&r, &meta(), Clock::UTC);
        assert_eq!(
            m.not_scanned_text(),
            r"F:\ (drive not available) · 31 files could not be read"
        );
        let s = m.sentence_text();
        assert!(s.contains("Archives & backups"), "{s}");
        let mut m2 = ReportModel::build(&r, &ReportMeta::default(), Clock::UTC);
        assert_eq!(m2.not_scanned_text(), "Nothing left out");
        m2.not_scanned.unreadable = 1;
        assert!(m2.not_scanned_text().ends_with("1 file could not be read"));
        let empty = result(vec![]);
        let m3 = ReportModel::build(&empty, &ReportMeta::default(), Clock::UTC);
        assert_eq!(m3.sentence_text(), "No duplicate files were found.");
        assert_eq!(m3.groups, 0);
    }

    #[test]
    fn age_buckets_and_folders() {
        let mut r = sample();
        // Two copies with no date, one from the future, one very old.
        r.groups[0].files[0].modified_timestamp = None;
        r.groups[0].files[1].modified_timestamp = Some(4_000_000_000); // 2096
        r.groups[0].files[2].modified_timestamp = Some(100); // 1970
        let m = ReportModel::build(&r, &meta(), Clock::UTC);
        let by: HashMap<&str, u64> = m
            .by_year
            .iter()
            .map(|y| (y.label.as_str(), y.files))
            .collect();
        assert_eq!(by["Unknown"], 1);
        assert_eq!(by["Before 2017"], 1);
        assert_eq!(by["2026"], 1); // the future date is counted in the last column
        assert_eq!(by["2023"], 8);
        assert_eq!(m.by_year.len(), 12);
        assert!(m.top_folders.len() <= 10);
        assert_eq!(m.top_folders[0].folder, r"D:\Clients");
    }
}
