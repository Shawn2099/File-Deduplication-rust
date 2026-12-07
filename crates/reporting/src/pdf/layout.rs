//! Page layout of the report, following the approved v2 design. Coordinates are CSS-style
//! pixels (the design is 794 x 1123 px for A4); the renderer scales them by 0.75 to points.
//! Layout produces drawing operations per page; the renderer adds the trial banner, watermark
//! and "Page x of y" footer once the page count is known.

use super::text::{Run, TextEngine};
use crate::model::SummaryModel;
use domain::{human_size, indian};

pub const PAGE_W: f32 = 793.7;
pub const PAGE_H: f32 = 1122.5;
pub const ML: f32 = 64.0;
pub const CW: f32 = PAGE_W - 2.0 * ML;
const BODY_TOP: f32 = 58.0;
/// Lowest y that body content may reach (the footer sits below).
const BOTTOM: f32 = 1058.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);
pub const INK: Rgb = Rgb(0x0F, 0x17, 0x2A);
pub const INK2: Rgb = Rgb(0x33, 0x41, 0x55);
pub const MUTED: Rgb = Rgb(0x64, 0x74, 0x8B);
pub const RULE: Rgb = Rgb(0xE2, 0xE8, 0xF0);
pub const FILL: Rgb = Rgb(0xF1, 0xF5, 0xF9);
pub const BRAND: Rgb = Rgb(0x00, 0x37, 0xB0);
pub const WARN: Rgb = Rgb(0xB4, 0x53, 0x09);
pub const WARN_FILL: Rgb = Rgb(0xFE, 0xF6, 0xEC);
pub const WARN_TEXT: Rgb = Rgb(0x7C, 0x2D, 0x12);

#[derive(Debug, Clone)]
pub enum Op {
    Text {
        x: f32,
        y: f32,
        text: String,
        size: f32,
        bold: bool,
        color: Rgb,
        tracking: f32,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: Rgb,
    },
}

#[derive(Default)]
pub struct Page {
    pub ops: Vec<Op>,
}

pub struct Layout<'e, 'a> {
    eng: &'e TextEngine<'a>,
    m: &'e SummaryModel,
    pub pages: Vec<Page>,
    y: f32,
    top: f32,
}

impl<'e, 'a> Layout<'e, 'a> {
    pub fn new(eng: &'e TextEngine<'a>, m: &'e SummaryModel) -> Self {
        Layout {
            eng,
            m,
            pages: Vec::new(),
            y: 0.0,
            top: if m.is_trial { BODY_TOP + 8.0 } else { BODY_TOP },
        }
    }

    // ---- primitives ----------------------------------------------------------------------

    fn ops(&mut self) -> &mut Vec<Op> {
        if self.pages.is_empty() {
            self.pages.push(Page::default());
        }
        let last = self.pages.len() - 1;
        &mut self.pages[last].ops
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        self.ops().push(Op::Rect { x, y, w, h, color });
    }

    /// Text whose line box starts at `top` and is `line_h` tall (CSS-like vertical centring).
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        x: f32,
        top: f32,
        line_h: f32,
        text: &str,
        size: f32,
        bold: bool,
        color: Rgb,
        tracking: f32,
    ) {
        if text.is_empty() {
            return;
        }
        let y = top + (line_h - size * 1.33) / 2.0 + size * 1.08;
        self.ops().push(Op::Text {
            x,
            y,
            text: text.to_string(),
            size,
            bold,
            color,
            tracking,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn text_right(
        &mut self,
        right: f32,
        top: f32,
        line_h: f32,
        text: &str,
        size: f32,
        bold: bool,
        color: Rgb,
    ) {
        let w = self.eng.width(text, size, bold);
        self.text(right - w, top, line_h, text, size, bold, color, 0.0);
    }

    /// Draws wrapped lines of styled runs; returns the height used.
    #[allow(clippy::too_many_arguments)]
    fn rich(
        &mut self,
        x: f32,
        top: f32,
        w: f32,
        lh: f32,
        size: f32,
        runs: &[Run],
        base: Rgb,
        bold_color: Rgb,
    ) -> f32 {
        let lines = self.eng.wrap_runs(runs, size, w);
        let mut y = top;
        for line in &lines {
            let mut cx = x;
            for r in line {
                let color = if r.style.muted {
                    MUTED
                } else if r.style.bold {
                    bold_color
                } else {
                    base
                };
                self.text(cx, y, lh, &r.text, size, r.style.bold, color, 0.0);
                cx += self.eng.width(&r.text, size, r.style.bold);
            }
            y += lh;
        }
        y - top
    }

    fn plain_lines(&self, text: &str, size: f32, bold: bool, w: f32) -> Vec<String> {
        self.eng.wrap(text, size, bold, w)
    }

    fn org_text(&self) -> String {
        if self.m.organisation.is_empty() {
            "TRIAL VERSION".to_string()
        } else {
            self.m.organisation.clone()
        }
    }

    // ---- page chrome ---------------------------------------------------------------------

    fn new_page(&mut self) {
        self.pages.push(Page::default());
        self.y = self.top;
        let right = self.scan_text();
        let right_w = self.eng.width(&right, 9.5, false);
        let left_title = "Duplicate files summary";
        let tw = self.eng.width(left_title, 9.5, true);
        let sep = " · ";
        let sw = self.eng.width(sep, 9.5, false);
        let room = CW - right_w - tw - sw - 24.0;
        let org = self.eng.fit(&self.org_text(), 9.5, false, room.max(40.0));
        self.text(ML, 28.0, 13.8, left_title, 9.5, true, INK2, 0.0);
        self.text(ML + tw, 28.0, 13.8, sep, 9.5, false, MUTED, 0.0);
        self.text(ML + tw + sw, 28.0, 13.8, &org, 9.5, false, MUTED, 0.0);
        self.text_right(ML + CW, 28.0, 13.8, &right, 9.5, false, MUTED);
        self.rect(ML, 47.8, CW, 1.0, RULE);
    }

    fn scan_text(&self) -> String {
        match self.m.scan_unix {
            Some(t) => format!(
                "Scan completed {} {}",
                self.m.clock.date_time(t),
                self.m.clock.short_zone()
            ),
            None => String::new(),
        }
    }

    fn ensure(&mut self, h: f32) {
        if self.y + h > BOTTOM && self.y > self.top + 1.0 {
            self.new_page();
        }
    }

    // ---- content -------------------------------------------------------------------------

    /// A section heading with a thin rule above it.
    fn section(&mut self, title: &str) {
        self.ensure(19.6 + 110.0);
        self.y += 22.0;
        self.rect(ML, self.y, CW, 1.0, RULE);
        self.y += 1.0 + 12.0;
        self.text(ML, self.y, 19.6, title, 13.5, true, INK, 0.0);
        self.y += 19.6 + 8.0;
    }

    /// A label on the left and a value (wrapped) on the right.
    fn row(&mut self, label: &str, runs: &[Run]) {
        self.ensure(40.0);
        let lw = 240.0;
        self.text(ML, self.y, 17.0, label, 11.5, false, MUTED, 0.0);
        let h = self.rich(ML + lw, self.y, CW - lw, 17.0, 11.5, runs, INK, INK);
        self.y += h.max(17.0) + 5.0;
    }

    fn plain_row(&mut self, label: &str, value: &str) {
        self.row(label, &[Run::new(value, false, false)]);
    }

    /// Wrapped paragraph text across the full width; returns nothing, advances `y`.
    fn para(&mut self, text: &str, size: f32, bold: bool, color: Rgb) {
        let lh = size * 1.6;
        for line in self.plain_lines(text, size, bold, CW) {
            self.ensure(lh + 4.0);
            self.text(ML, self.y, lh, &line, size, bold, color, 0.0);
            self.y += lh;
        }
        self.y += 4.0;
    }

    /// A paragraph indented under a bold lead line.
    fn lead_and_para(&mut self, lead: &str, text: &str) {
        self.ensure(60.0);
        self.text(ML, self.y, 18.0, lead, 11.5, true, INK, 0.0);
        self.y += 18.0;
        for line in self.plain_lines(text, 11.0, false, CW - 18.0) {
            self.ensure(20.0);
            self.text(ML + 18.0, self.y, 17.6, &line, 11.0, false, INK2, 0.0);
            self.y += 17.6;
        }
        self.y += 8.0;
    }

    pub fn build(mut self) -> Vec<Page> {
        let m = self.m;
        self.new_page();

        // Title block.
        self.rect(ML, self.y + 16.4, 14.0, 14.0, BRAND);
        self.y += 14.0;
        self.text(
            ML + 23.0,
            self.y,
            18.85,
            "ClearVault CA",
            13.0,
            true,
            INK,
            0.0,
        );
        self.y += 18.85 + 20.0;
        self.text(
            ML,
            self.y,
            34.5,
            "ClearVault CA — Duplicate files summary",
            24.0,
            true,
            INK,
            0.0,
        );
        self.y += 34.5 + 14.0;
        self.text(ML, self.y, 14.5, "PREPARED FOR", 10.0, true, MUTED, 1.2);
        self.y += 14.5 + 2.0;
        let org = self.org_text();
        let color = if m.is_trial { WARN } else { INK };
        for line in self.plain_lines(&org, 17.0, true, CW) {
            self.text(ML, self.y, 25.0, &line, 17.0, true, color, 0.0);
            self.y += 25.0;
        }
        if m.is_trial {
            self.y += 12.0;
            let text = "TRIAL VERSION: first 50 duplicate groups only. The trial keeps the first 50 duplicate groups in A–Z order by file name. Activate a licence and scan again for the full results.";
            let lines = self.plain_lines(text, 10.5, false, CW - 28.0);
            let h = lines.len() as f32 * 16.3 + 20.0;
            self.rect(ML, self.y, CW, h, WARN);
            self.rect(ML + 1.0, self.y + 1.0, CW - 2.0, h - 2.0, WARN_FILL);
            let mut ty = self.y + 10.0;
            for l in &lines {
                self.text(ML + 14.0, ty, 16.3, l, 10.5, false, WARN_TEXT, 0.0);
                ty += 16.3;
            }
            self.y += h;
        }

        // Scan.
        self.section("Scan");
        let when = match m.scan_unix {
            Some(t) => format!("{} {}", m.clock.date_time(t), m.clock.short_zone()),
            None => m.scan_fallback.clone(),
        };
        self.plain_row("Finished", &when);
        let runs = self.location_runs();
        self.row("Locations scanned", &runs);
        let runs = self.not_scanned_runs();
        self.row("Not scanned", &runs);
        self.plain_row("Files scanned", &indian(m.files_scanned));
        let unreadable = if m.not_scanned.unreadable == 0 {
            "None".to_string()
        } else {
            indian(m.not_scanned.unreadable)
        };
        self.plain_row("Files that could not be read", &unreadable);

        // Found at scan.
        self.section("Found at scan");
        self.plain_row("Duplicate groups", &indian(m.found_groups));
        self.plain_row("Extra copies", &indian(m.found_extra_copies));
        self.plain_row(
            "Space used by extra copies",
            &human_size(m.found_extra_bytes),
        );
        if m.found_estimated {
            self.y += 2.0;
            self.para(
                "Scan made with an earlier version; files deleted before 0.9.4 are not listed.",
                10.5,
                false,
                MUTED,
            );
        }

        // Deleted from this scan's results.
        self.section("Deleted from this scan's results");
        let c = &m.counts;
        if c.rows == 0 {
            self.para(
                "No files have been deleted from these results.",
                11.5,
                false,
                INK,
            );
        } else {
            self.plain_row("Moved to the Recycle Bin", &indian(c.recycled));
            self.plain_row("Deleted permanently", &indian(c.permanent));
            if c.by_windows > 0 {
                self.plain_row("Deleted permanently by Windows", &indian(c.by_windows));
            }
            if c.unconfirmed > 0 {
                self.plain_row("Gone, not confirmed", &indian(c.unconfirmed));
            }
            if c.skipped > 0 {
                self.plain_row("Skipped", &indian(c.skipped));
            }
            if c.not_attempted > 0 {
                self.plain_row("Not reached (stopped)", &indian(c.not_attempted));
            }
            self.plain_row(
                "Space no longer used by these copies",
                &human_size(c.gone_bytes),
            );
        }

        // Files in this folder.
        self.section("Files in this folder");
        if m.xlsx_present {
            self.lead_and_para(
                &format!("{} — every duplicate file found at scan time.", m.xlsx_name),
                &self.xlsx_text(),
            );
            if !m.xlsx_sha256.is_empty() {
                self.ensure(60.0);
                self.text(ML, self.y, 17.0, "SHA-256", 10.5, true, MUTED, 0.0);
                self.y += 17.0;
                self.mono_hash(&m.xlsx_sha256);
                self.text(
                    ML,
                    self.y,
                    17.0,
                    "To check it, run this in PowerShell in this folder:",
                    10.5,
                    false,
                    MUTED,
                    0.0,
                );
                self.y += 17.0;
                let cmd = format!("Get-FileHash -Algorithm SHA256 \".\\{}\"", m.xlsx_name);
                self.code_box(&cmd);
            }
        } else {
            self.para(
                &format!("{} was not found in this folder.", m.xlsx_name),
                11.5,
                false,
                WARN,
            );
        }
        self.y += 6.0;
        if c.rows > 0 {
            self.lead_and_para(
                &format!(
                    "{} — one row per file ClearVault tried to delete ({} {}).",
                    m.csv_name,
                    indian(c.rows),
                    if c.rows == 1 { "row" } else { "rows" }
                ),
                "It records the date and time, the file, how it was deleted, the result and the copy that was kept.",
            );
        } else {
            self.para("No deletion log: nothing was deleted.", 11.5, false, INK);
        }

        // Notes.
        self.section("Notes");
        let mut notes = vec![
            "Keep the original; work on a copy.",
            "If Get-FileHash shows a different value, the workbook was changed or re-saved after it was made.",
            "ClearVault keeps deletion records only until the next scan. Keep this folder if you need them.",
        ];
        if m.is_trial {
            notes.push("TRIAL VERSION: first 50 duplicate groups only.");
        }
        for n in notes {
            self.ensure(40.0);
            self.rect(ML + 2.0, self.y + 7.0, 4.0, 4.0, INK2);
            for (i, line) in self
                .plain_lines(n, 11.0, false, CW - 18.0)
                .iter()
                .enumerate()
            {
                let _ = i;
                self.text(ML + 18.0, self.y, 17.6, line, 11.0, false, INK2, 0.0);
                self.y += 17.6;
            }
            self.y += 4.0;
        }

        // Closing.
        self.y += 10.0;
        let text = "This report supports the firm's review and record-keeping. ClearVault CA read files to find duplicates and deleted only the copies the user selected, always keeping at least one copy. It does not identify personal data and is not a certificate of compliance.";
        let lines = self.plain_lines(text, 10.5, false, CW - 28.0);
        let note_h = lines.len() as f32 * 16.8 + 22.0;
        self.ensure(note_h + 4.0);
        self.rect(ML, self.y, CW, note_h, FILL);
        let mut ty = self.y + 11.0;
        for l in &lines {
            self.text(ML + 14.0, ty, 16.8, l, 10.5, false, INK2, 0.0);
            ty += 16.8;
        }
        self.y += note_h;
        self.pages
    }

    fn xlsx_text(&self) -> String {
        match &self.m.xlsx_recreated_at {
            Some(when) => {
                format!("Includes the scan facts and the trial note, if any. Re-created on {when}.")
            }
            None => "It also holds the scan facts on its About sheet.".to_string(),
        }
    }

    /// The hash, on one line (64 hex characters fit the page at this size).
    fn mono_hash(&mut self, hash: &str) {
        self.ensure(24.0);
        self.rect(ML, self.y, CW, 24.0, FILL);
        let shown = self.eng.fit(hash, 10.5, false, CW - 20.0);
        self.text(ML + 10.0, self.y, 24.0, &shown, 10.5, false, INK, 0.0);
        self.y += 24.0 + 8.0;
    }

    fn code_box(&mut self, cmd: &str) {
        self.ensure(24.0);
        self.rect(ML, self.y, CW, 24.0, FILL);
        let shown = self.eng.fit(cmd, 10.5, true, CW - 20.0);
        self.text(ML + 10.0, self.y, 24.0, &shown, 10.5, true, INK, 0.0);
        self.y += 24.0 + 6.0;
    }

    fn location_runs(&self) -> Vec<Run> {
        const MAX: usize = 8;
        let mut runs = Vec::new();
        for (i, loc) in self.m.locations.iter().take(MAX).enumerate() {
            if i > 0 {
                runs.push(Run::new(" · ", false, true));
            }
            runs.push(Run::new(loc.clone(), false, false));
        }
        if self.m.locations.len() > MAX {
            runs.push(Run::new(
                format!(
                    " · and {} more",
                    indian((self.m.locations.len() - MAX) as u64)
                ),
                false,
                true,
            ));
        }
        runs
    }

    fn not_scanned_runs(&self) -> Vec<Run> {
        const MAX: usize = 6;
        let ns = &self.m.not_scanned;
        let mut runs = Vec::new();
        for (i, (loc, why)) in ns.locations.iter().take(MAX).enumerate() {
            if i > 0 {
                runs.push(Run::new(" · ", false, true));
            }
            runs.push(Run::new(loc.clone(), false, false));
            runs.push(Run::new(format!(" ({why})"), false, true));
        }
        if ns.locations.len() > MAX {
            runs.push(Run::new(
                format!(" · and {} more", indian((ns.locations.len() - MAX) as u64)),
                false,
                true,
            ));
        }
        if ns.locations.is_empty() {
            runs.push(Run::new("No locations left out", false, false));
        }
        runs
    }
}
