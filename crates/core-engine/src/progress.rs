//! The five fixed progress steps (plan Phase 5), never czkawka's own 0-7 stages.
//!
//! `map_progress` turns a czkawka message into a raw step update (for `DuplicateFinder` by
//! hash with both caches off). `StepTracker` makes the result monotonic for display.
//!
//! | czkawka stage                                   | step                     |
//! |-------------------------------------------------|--------------------------|
//! | `CollectingFolders`, `CollectingFiles`          | 1 Finding files          |
//! | `Duplicate(HidingHardLinks)`                    | 2 Preparing              |
//! | `Duplicate(PreHashing)`                         | 3 Quick comparison       |
//! | `Duplicate(FullHashing)`                        | 4 Full comparison        |
//! | engine "Finalising" + post-check                | 5 Checking results       |
//! | cache load/save stages, anything else           | folded: no update        |

use czkawka_core::common::progress_data::{DuplicateStage, ProgressData, ToolStage};
use domain::{ScanProgress, ScanStage};

pub const STEP_COUNT: u8 = 5;

pub fn step_label(step: u8) -> &'static str {
    match step {
        1 => "Finding files",
        2 => "Preparing",
        3 => "Quick comparison",
        4 => "Full comparison",
        _ => "Checking results",
    }
}

fn stage_of(step: u8) -> ScanStage {
    match step {
        1 => ScanStage::Collecting,
        5 => ScanStage::Finalising,
        _ => ScanStage::Comparing,
    }
}

/// A raw progress update for `step`. `done`/`total` drive the percent; `files_*` the count.
pub fn step_progress(
    step: u8,
    done: u64,
    total: u64,
    files: u64,
    files_total: u64,
) -> ScanProgress {
    ScanProgress {
        stage: stage_of(step),
        files_processed: files,
        step,
        done,
        total,
        files_total,
    }
}

/// `None` for stages that fold into the surrounding step (cache loading and saving).
pub(crate) fn map_progress(pd: &ProgressData) -> Option<ScanProgress> {
    let files = pd.entries_checked as u64;
    let files_total = pd.entries_to_check as u64;
    // Byte totals are the honest measure for hashing; entries otherwise.
    let (done, total) = if pd.bytes_to_check > 0 {
        (pd.bytes_checked, pd.bytes_to_check)
    } else {
        (files, files_total)
    };
    let step = match pd.stage {
        ToolStage::CollectingFolders | ToolStage::CollectingFiles(_) => {
            return Some(step_progress(1, files, 0, files, 0));
        }
        ToolStage::Duplicate(DuplicateStage::HidingHardLinks) => 2,
        ToolStage::Duplicate(DuplicateStage::PreHashing) => 3,
        ToolStage::Duplicate(DuplicateStage::FullHashing) => 4,
        _ => return None,
    };
    Some(step_progress(step, done, total, files, files_total))
}

/// What the UI shows for the current step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepView {
    pub step: u8,
    pub step_count: u8,
    pub step_label: &'static str,
    /// `None` = indeterminate (moving bar).
    pub step_percent: Option<u8>,
    pub count: u64,
    pub files_total: u64,
}

/// Never goes backwards: the step only rises; within a step the percent is the maximum seen,
/// capped at 99 (the step ends when the next one starts); shrinking totals are ignored.
#[derive(Debug, Clone)]
pub struct StepTracker {
    step: u8,
    percent: Option<u8>,
    count: u64,
    files_total: u64,
    total: u64,
}

impl Default for StepTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl StepTracker {
    pub fn new() -> Self {
        Self {
            step: 1,
            percent: None,
            count: 0,
            files_total: 0,
            total: 0,
        }
    }

    pub fn view(&self) -> StepView {
        StepView {
            step: self.step,
            step_count: STEP_COUNT,
            step_label: step_label(self.step),
            step_percent: self.percent,
            count: self.count,
            files_total: self.files_total,
        }
    }

    pub fn update(&mut self, p: &ScanProgress) -> StepView {
        let step = p.step.clamp(1, STEP_COUNT);
        if step < self.step {
            return self.view(); // a late message from an earlier step
        }
        if step > self.step {
            self.step = step;
            self.percent = (step > 1).then_some(0);
            self.count = 0;
            self.files_total = 0;
            self.total = 0;
        }
        self.count = self.count.max(p.files_processed);
        self.files_total = self.files_total.max(p.files_total);
        self.total = self.total.max(p.total);
        if self.step > 1 && self.total > 0 {
            let pct = (p.done.min(self.total) * 100 / self.total).min(99) as u8;
            self.percent = Some(self.percent.unwrap_or(0).max(pct));
        }
        self.view()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use czkawka_core::common::model::CheckingMethod;

    fn pd(
        stage: ToolStage,
        checked: usize,
        to_check: usize,
        bytes: u64,
        bytes_to: u64,
    ) -> ProgressData {
        ProgressData {
            stage,
            entries_checked: checked,
            entries_to_check: to_check,
            bytes_checked: bytes,
            bytes_to_check: bytes_to,
        }
    }

    fn run(seq: &[ScanProgress]) -> Vec<StepView> {
        let mut t = StepTracker::new();
        seq.iter().map(|p| t.update(p)).collect()
    }

    fn assert_monotonic(views: &[StepView]) {
        for w in views.windows(2) {
            assert!(w[1].step >= w[0].step, "step went back: {w:?}");
            if w[1].step == w[0].step {
                assert!(
                    w[1].step_percent >= w[0].step_percent,
                    "percent went back: {w:?}"
                );
                assert!(w[1].count >= w[0].count, "count went back: {w:?}");
            }
        }
        for v in views {
            assert!(v.step_percent.is_none_or(|p| p <= 99));
        }
    }

    #[test]
    fn czkawka_stages_map_to_the_five_steps() {
        let dup = ToolStage::Duplicate;
        let step = |s| map_progress(&pd(s, 5, 10, 0, 0)).map(|p| p.step);
        assert_eq!(step(ToolStage::CollectingFolders), Some(1));
        assert_eq!(
            step(ToolStage::CollectingFiles(CheckingMethod::Hash)),
            Some(1)
        );
        assert_eq!(step(dup(DuplicateStage::HidingHardLinks)), Some(2));
        assert_eq!(step(dup(DuplicateStage::PreHashing)), Some(3));
        assert_eq!(step(dup(DuplicateStage::FullHashing)), Some(4));
        assert_eq!(step(dup(DuplicateStage::SavingPreHashCache)), None);
        assert_eq!(step(dup(DuplicateStage::SavingHashCache)), None);
        assert_eq!(step(ToolStage::DeletingFiles), None);
        // Collecting is indeterminate; hashing prefers bytes.
        let p = map_progress(&pd(
            ToolStage::CollectingFiles(CheckingMethod::Hash),
            7,
            0,
            0,
            0,
        ))
        .unwrap();
        assert_eq!((p.total, p.files_processed), (0, 7));
        let p = map_progress(&pd(dup(DuplicateStage::FullHashing), 1, 4, 50, 200)).unwrap();
        assert_eq!((p.done, p.total, p.files_total), (50, 200, 4));
    }

    #[test]
    fn out_of_order_and_shrinking_totals_never_go_back() {
        let seq = [
            step_progress(1, 10, 0, 10, 0),
            step_progress(3, 50, 100, 5, 10),
            step_progress(3, 20, 100, 2, 10), // older value
            step_progress(2, 5, 5, 5, 5),     // late message from an earlier step
            step_progress(3, 60, 40, 6, 10),  // total shrank: ignored, 60/100
            step_progress(1, 99, 0, 99, 0),   // late collecting count
            step_progress(3, 100, 100, 10, 10),
            step_progress(4, 0, 1000, 0, 3),
            step_progress(4, 10, 500, 0, 3), // total shrank: 10/1000
            step_progress(5, 0, 0, 0, 0),
        ];
        let views = run(&seq);
        assert_monotonic(&views);
        assert_eq!(views[1].step_percent, Some(50));
        assert_eq!(views[2].step_percent, Some(50));
        assert_eq!(views[3].step, 3);
        assert_eq!(views[4].step_percent, Some(60));
        assert_eq!(
            views[6].step_percent,
            Some(99),
            "capped until the step ends"
        );
        assert_eq!(views[8].step_percent, Some(1));
        assert_eq!(views[9].step, 5);
    }

    #[test]
    fn zero_totals_and_skipped_steps() {
        // Nothing to compare: steps 2-4 never report or report zero totals.
        let views = run(&[
            step_progress(1, 3, 0, 3, 0),
            step_progress(2, 0, 0, 0, 0),
            step_progress(3, 0, 0, 0, 0),
            step_progress(5, 0, 0, 0, 0),
            step_progress(5, 1, 4, 0, 4),
            step_progress(5, 4, 4, 0, 4),
        ]);
        assert_monotonic(&views);
        assert_eq!(views[0].step_percent, None, "step 1 is indeterminate");
        assert_eq!(views[1].step_percent, Some(0));
        assert_eq!(views[3].step, 5);
        assert_eq!(views[5].step_percent, Some(99));
        assert_eq!(views[5].step_label, "Checking results");
    }

    #[test]
    fn cache_stages_fold_into_the_previous_step() {
        let mut t = StepTracker::new();
        let mut last = t.view();
        for s in [
            ToolStage::Duplicate(DuplicateStage::HidingHardLinks),
            ToolStage::Duplicate(DuplicateStage::PreHashing),
            ToolStage::Duplicate(DuplicateStage::SavingPreHashCache),
            ToolStage::Duplicate(DuplicateStage::FullHashing),
            ToolStage::Duplicate(DuplicateStage::SavingHashCache),
        ] {
            if let Some(p) = map_progress(&pd(s, 1, 2, 0, 0)) {
                last = t.update(&p);
            }
        }
        assert_eq!(last.step, 4);
    }
}
