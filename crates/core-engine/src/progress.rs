//! Maps czkawka progress messages to the coarse `domain::ScanProgress` stages.
//! Phase 5 replaces this with the five fixed, monotonic steps.

use czkawka_core::common::progress_data::{ProgressData, ToolStage};
use domain::{ScanProgress, ScanStage};

pub(crate) fn map_progress(pd: &ProgressData) -> ScanProgress {
    let stage = match pd.stage {
        ToolStage::CollectingFolders | ToolStage::CollectingFiles(_) => ScanStage::Collecting,
        _ => ScanStage::Comparing,
    };

    ScanProgress {
        stage,
        files_processed: pd.entries_checked as u64,
    }
}
