//! Page layout of the report, following the approved v2 design. Coordinates are CSS-style
//! pixels (the design is 794 x 1123 px for A4); the renderer scales them by 0.75 to points.
//! Layout produces drawing operations per page; the renderer adds the trial banner, watermark
//! and "Page x of y" footer once the page count is known.

use super::text::{Run, TextEngine};
use crate::dates::parse_rfc3339;
use crate::model::{group_extra_bytes, ReportModel, Segment};
use domain::{display_path, human_size, indian, size_parts};

pub const PAGE_W: f32 = 793.7;
pub const PAGE_H: f32 = 1122.5;
pub const ML: f32 = 64.0;
pub const CW: f32 = PAGE_W - 2.0 * ML;
const BODY_TOP: f32 = 58.0;
/// Lowest y that body content may reach (the footer sits below).
const BOTTOM: f32 = 1058.0;
const CONT_H: f32 = 19.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);
pub const INK: Rgb = Rgb(0x0F, 0x17, 0x2A);
pub const INK2: Rgb = Rgb(0x33, 0x41, 0x55);
pub const MUTED: Rgb = Rgb(0x64, 0x74, 0x8B);
pub const SOFT: Rgb = Rgb(0x94, 0xA3, 0xB8);
pub const RULE: Rgb = Rgb(0xE2, 0xE8, 0xF0);
pub const FILL: Rgb = Rgb(0xF1, 0xF5, 0xF9);
pub const TRACK: Rgb = Rgb(0xF8, 0xFA, 0xFC);
pub const BRAND: Rgb = Rgb(0x00, 0x37, 0xB0);
pub const BAR: Rgb = Rgb(0x1D, 0x4E, 0xD8);
pub const OTHER: Rgb = Rgb(0xCB, 0xD5, 0xE1);
pub const WARN: Rgb = Rgb(0xB4, 0x53, 0x09);
pub const WARN_FILL: Rgb = Rgb(0xFE, 0xF6, 0xEC);
pub const WARN_TEXT: Rgb = Rgb(0x7C, 0x2D, 0x12);
pub const WHITE: Rgb = Rgb(255, 255, 255);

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

pub struct Layout<'e, 'm, 'a> {
    eng: &'e TextEngine<'a>,
    m: &'e ReportModel<'m>,
    pub pages: Vec<Page>,
    y: f32,
    top: f32,
}

fn pct_text(part: u64, whole: u64) -> String {
    if whole == 0 {
        "0%".into()
    } else {
        format!("{:.1}%", part as f64 / whole as f64 * 100.0)
    }
}

/// Unit shared by one table's size column, chosen from its largest value.
fn unit_for(max_bytes: u64) -> (&'static str, f64) {
    const KB: f64 = 1024.0;
    if max_bytes as f64 >= KB * KB * KB {
        ("GB", KB * KB * KB)
    } else if max_bytes as f64 >= KB * KB {
        ("MB", KB * KB)
    } else if max_bytes as f64 >= KB {
        ("KB", KB)
    } else {
        ("B", 1.0)
    }
}

fn in_unit(bytes: u64, div: f64) -> String {
    if div == 1.0 {
        indian(bytes)
    } else {
        format!("{:.1}", bytes as f64 / div)
    }
}

struct BarRow {
    label: String,
    count: String,
    frac: f32,
    value: String,
    share: Option<String>,
    other: bool,
}

struct BarCols {
    label_w: f32,
    count_w: f32,
    bar_w: f32,
    value_w: f32,
    /// 0 when the table has no share column.
    share_w: f32,
}

impl<'e, 'm, 'a> Layout<'e, 'm, 'a> {
    pub fn new(eng: &'e TextEngine<'a>, m: &'e ReportModel<'m>) -> Self {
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
        let left_title = "Duplicate Files Report";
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

    fn ensure(&mut self, h: f32, continued_title: &str) {
        if self.y + h > BOTTOM && self.y > self.top + 1.0 {
            self.new_page();
            self.big_title(continued_title, true);
        }
    }

    fn big_title(&mut self, title: &str, continued: bool) {
        self.y += 14.0;
        self.text(ML, self.y, 29.0, title, 20.0, true, INK, 0.0);
        if continued {
            let w = self.eng.width(title, 20.0, true);
            self.text(
                ML + w + 6.0,
                self.y,
                29.0,
                "(continued)",
                20.0,
                false,
                MUTED,
                0.0,
            );
        }
        self.y += 29.0 + 14.0;
    }

    pub fn build(mut self) -> Vec<Page> {
        self.cover();
        if self.m.groups > 0 {
            self.top10();
            self.breakdown();
            self.list();
        }
        self.end_matter();
        self.pages
    }

    // ---- cover page ----------------------------------------------------------------------

    fn cover(&mut self) {
        self.pages.push(Page::default());
        self.y = self.top;
        let m = self.m;
        self.rect(ML, self.y + 2.4, 14.0, 14.0, BRAND);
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
        self.y += 18.85 + 26.0;
        self.text(
            ML,
            self.y,
            34.5,
            "Duplicate Files Report",
            30.0,
            true,
            INK,
            0.0,
        );
        self.y += 34.5 + 16.0;
        self.text(ML, self.y, 14.5, "PREPARED FOR", 10.0, true, MUTED, 1.2);
        self.y += 14.5 + 2.0;
        let org = self.org_text();
        let color = if m.is_trial { WARN } else { INK };
        for line in self.plain_lines(&org, 19.0, true, CW) {
            self.text(ML, self.y, 27.55, &line, 19.0, true, color, 0.0);
            self.y += 27.55;
        }

        self.y += 22.0;
        self.rect(ML, self.y, CW, 1.0, RULE);
        self.y += 1.0 + 14.0;
        let when = match m.scan_unix {
            Some(t) => {
                let zone = m.clock.short_zone();
                let mut v = vec![Run::new(
                    format!("{} {}", m.clock.date_time(t), zone),
                    false,
                    false,
                )];
                if zone == "IST" {
                    v.push(Run::new(
                        format!(" ({})", m.clock.offset_label()),
                        false,
                        true,
                    ));
                }
                v
            }
            None => vec![Run::new(m.result.completed_at_utc.clone(), false, false)],
        };
        let rows: Vec<(&str, Vec<Run>)> = vec![
            ("Scan completed", when),
            ("Locations scanned", self.location_runs()),
            ("Not scanned", self.not_scanned_runs()),
        ];
        for (label, runs) in rows {
            self.text(ML, self.y, 16.7, label, 11.5, false, MUTED, 0.0);
            let h = self.rich(ML + 130.0, self.y, CW - 130.0, 16.7, 11.5, &runs, INK, INK);
            self.y += h.max(16.7) + 6.0;
        }
        self.y -= 6.0;

        if m.trial_limited {
            self.y += 16.0;
            let runs = vec![
                Run::new("Trial results: first 50 groups only. ", true, false),
                Run::new(
                    "The trial keeps the first 50 duplicate groups in A–Z order by file name, and every figure in this report covers those 50 groups only. Activate a licence and scan again for the full results.",
                    false,
                    false,
                ),
            ];
            let lines = self.eng.wrap_runs(&runs, 10.5, CW - 28.0);
            let h = lines.len() as f32 * 16.3 + 20.0;
            self.rect(ML, self.y, CW, h, WARN);
            self.rect(ML + 1.0, self.y + 1.0, CW - 2.0, h - 2.0, WARN_FILL);
            self.rich(
                ML + 14.0,
                self.y + 10.0,
                CW - 28.0,
                16.3,
                10.5,
                &runs,
                WARN_TEXT,
                WARN,
            );
            self.y += h;
        }

        // Four key figures.
        self.y += 24.0;
        self.rect(ML, self.y, CW, 1.0, INK);
        let col_w = CW / 4.0;
        let (n, unit) = size_parts(m.extra_bytes);
        let figures = [
            ("Files scanned", indian(m.files_scanned), None),
            ("Files with Duplicates", indian(m.groups), None),
            ("Extra Copies Found", indian(m.extra_copies), None),
            ("Space Used by Extra Copies", n, Some(unit)),
        ];
        let top = self.y + 1.0;
        for (i, (label, value, unit)) in figures.iter().enumerate() {
            let x = ML + col_w * i as f32;
            let pad = if i == 0 { 0.0 } else { 16.0 };
            if i > 0 {
                self.rect(x, top, 1.0, 60.8, RULE);
            }
            self.text(x + pad, top + 12.0, 15.2, label, 10.5, true, INK2, 0.0);
            let color = if i == 3 { BRAND } else { INK };
            self.text(
                x + pad,
                top + 12.0 + 15.2 + 3.0,
                28.6,
                value,
                26.0,
                true,
                color,
                0.0,
            );
            if let Some(u) = unit {
                let w = self.eng.width(value, 26.0, true);
                self.text(
                    x + pad + w + 3.0,
                    top + 12.0 + 15.2 + 3.0 + 7.0,
                    20.0,
                    u,
                    14.0,
                    true,
                    color,
                    0.0,
                );
            }
        }
        self.y = top + 60.8;

        // Summary sentence.
        self.y += 20.0;
        let runs: Vec<Run> = m
            .sentence
            .iter()
            .map(|Segment { text, bold }| Run::new(text.clone(), *bold, false))
            .collect();
        let lines = self.eng.wrap_runs(&runs, 13.0, CW - 15.0);
        let h = lines.len() as f32 * 20.8;
        self.rect(ML, self.y, 3.0, h, BRAND);
        self.rich(ML + 15.0, self.y, CW - 15.0, 20.8, 13.0, &runs, INK2, INK);
        self.y += h;

        // Deletions since the scan, and what that means for the figures above.
        if let Some(line) = m.deleted_line() {
            self.y += 14.0;
            for l in self.plain_lines(&line, 11.5, true, CW) {
                self.text(ML, self.y, 17.0, &l, 11.5, true, INK2, 0.0);
                self.y += 17.0;
            }
            self.text(
                ML,
                self.y,
                17.0,
                "Figures describe the results after these deletions.",
                11.5,
                false,
                MUTED,
                0.0,
            );
            self.y += 17.0;
        }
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
        if ns.unreadable > 0 {
            runs.push(Run::new(" · ", false, true));
            runs.push(Run::new(
                format!(
                    "{} {} could not be read",
                    indian(ns.unreadable),
                    if ns.unreadable == 1 { "file" } else { "files" }
                ),
                false,
                false,
            ));
        }
        runs
    }

    // ---- top 10 --------------------------------------------------------------------------

    fn block_head(&mut self, title: &str, caption: &str) {
        self.text(ML, self.y, 19.6, title, 13.5, true, INK, 0.0);
        self.y += 19.6 + 2.0;
        for l in self.plain_lines(caption, 10.0, false, CW) {
            self.text(ML, self.y, 14.5, &l, 10.0, false, MUTED, 0.0);
            self.y += 14.5;
        }
        self.y += 9.0;
    }

    fn th_rule(&mut self, top: f32) {
        self.rect(ML, top + 14.5 + 5.0, CW, 1.0, INK2);
    }

    fn top10(&mut self) {
        let m = self.m;
        self.y += 26.0;
        let caption = if m.trial_limited {
            format!(
                "Ranked by space used by extra copies, within the {} trial groups.",
                indian(m.groups)
            )
        } else {
            "Ranked by space used by extra copies. Every copy's location is in the full list."
                .to_string()
        };
        self.block_head("Top 10 duplicates by space", &caption);
        let cols = [24.0, CW - 368.0, 150.0, 48.0, 70.0, 76.0];
        let mut xs = Vec::new();
        let mut x = ML;
        for w in cols {
            xs.push(x);
            x += w;
        }
        let t = self.y;
        self.text(xs[0], t, 14.5, "#", 9.5, true, MUTED, 0.0);
        self.text(xs[1], t, 14.5, "File name", 9.5, true, MUTED, 0.0);
        self.text(xs[2], t, 14.5, "Found on", 9.5, true, MUTED, 0.0);
        self.text_right(xs[3] + cols[3] - 6.0, t, 14.5, "Copies", 9.5, true, MUTED);
        self.text_right(
            xs[4] + cols[4] - 6.0,
            t,
            14.5,
            "Size each",
            9.5,
            true,
            MUTED,
        );
        self.text_right(
            xs[5] + cols[5] - 6.0,
            t,
            14.5,
            "Extra space",
            9.5,
            true,
            MUTED,
        );
        self.th_rule(t);
        self.y += 14.5 + 5.0 + 1.0;
        for (i, top) in m.top.iter().enumerate() {
            let g = m.group(top.group);
            let name_lines = self.plain_lines(&g.file_name, 11.5, true, cols[1] - 6.0);
            let found = top.found_on.join(", ");
            let found_lines = self.plain_lines(&found, 11.5, false, cols[2] - 6.0);
            let n = name_lines.len().max(found_lines.len()).max(1) as f32;
            if self.y + n * 16.7 + 11.0 > BOTTOM {
                self.new_page();
            }
            let ty = self.y + 5.0;
            self.text(
                xs[0],
                ty,
                16.7,
                &(i + 1).to_string(),
                11.5,
                true,
                MUTED,
                0.0,
            );
            for (k, l) in name_lines.iter().enumerate() {
                self.text(xs[1], ty + k as f32 * 16.7, 16.7, l, 11.5, true, INK, 0.0);
            }
            for (k, l) in found_lines.iter().enumerate() {
                self.text(xs[2], ty + k as f32 * 16.7, 16.7, l, 11.5, false, INK, 0.0);
            }
            self.text_right(
                xs[3] + cols[3] - 6.0,
                ty,
                16.7,
                &indian(top.copies),
                11.5,
                false,
                INK,
            );
            self.text_right(
                xs[4] + cols[4] - 6.0,
                ty,
                16.7,
                &human_size(top.size_each),
                11.5,
                false,
                INK,
            );
            self.text_right(
                xs[5] + cols[5] - 6.0,
                ty,
                16.7,
                &human_size(top.extra_bytes),
                11.5,
                true,
                INK,
            );
            self.y += n * 16.7 + 10.0;
            self.rect(ML, self.y, CW, 1.0, RULE);
            self.y += 1.0;
        }
    }

    // ---- breakdown -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn bar_table(
        &mut self,
        label_head: &str,
        count_head: &str,
        unit: &str,
        cols: &BarCols,
        label_bold: bool,
        rows: &[BarRow],
        total: Option<BarRow>,
    ) {
        let x_count = ML + cols.label_w;
        let x_bar = x_count + cols.count_w + 12.0;
        let x_value = ML + cols.label_w + cols.count_w + cols.bar_w;
        let x_share = x_value + cols.value_w;
        let t = self.y;
        self.text(ML, t, 14.5, label_head, 9.5, true, MUTED, 0.0);
        self.text_right(
            x_count + cols.count_w - 6.0,
            t,
            14.5,
            count_head,
            9.5,
            true,
            MUTED,
        );
        self.text_right(
            x_value + cols.value_w - 6.0,
            t,
            14.5,
            unit,
            9.5,
            true,
            MUTED,
        );
        if cols.share_w > 0.0 {
            self.text_right(
                x_share + cols.share_w - 6.0,
                t,
                14.5,
                "Share",
                9.5,
                true,
                MUTED,
            );
        }
        self.th_rule(t);
        self.y += 14.5 + 5.0 + 1.0;
        let draw_row = |s: &mut Self, r: &BarRow, bold: bool, is_total: bool| {
            if is_total {
                s.rect(ML, s.y, CW, 1.0, INK2);
            }
            let lines = s.plain_lines(&r.label, 11.5, bold, cols.label_w - 6.0);
            let n = lines.len().max(1) as f32;
            let top = s.y + 5.0 + if is_total { 1.0 } else { 0.0 };
            for (k, l) in lines.iter().enumerate() {
                s.text(ML, top + k as f32 * 16.7, 16.7, l, 11.5, bold, INK, 0.0);
            }
            s.text_right(
                x_count + cols.count_w - 6.0,
                top,
                16.7,
                &r.count,
                11.5,
                bold,
                INK,
            );
            if cols.bar_w > 0.0 && !is_total {
                let bw = cols.bar_w - 12.0 - 6.0;
                let cy = top + (n * 16.7 - 10.0) / 2.0;
                s.rect(x_bar, cy, bw, 10.0, TRACK);
                let fw = (bw * r.frac).max(if r.frac > 0.0 { 1.0 } else { 0.0 });
                s.rect(x_bar, cy, fw, 10.0, if r.other { OTHER } else { BAR });
            }
            s.text_right(
                x_value + cols.value_w - 6.0,
                top,
                16.7,
                &r.value,
                11.5,
                bold,
                INK,
            );
            if let Some(sh) = &r.share {
                s.text_right(x_share + cols.share_w - 6.0, top, 16.7, sh, 11.5, bold, INK);
            }
            s.y = top + n * 16.7 + 5.0;
            if !is_total {
                s.rect(ML, s.y, CW, 1.0, RULE);
                s.y += 1.0;
            }
        };
        for r in rows {
            draw_row(self, r, label_bold, false);
        }
        if let Some(t) = total {
            draw_row(self, &t, true, true);
        }
    }

    fn breakdown(&mut self) {
        const TITLE: &str = "Breakdown of what was found";
        let m = self.m;
        self.new_page();
        self.big_title(TITLE, false);
        let std_cols = BarCols {
            label_w: 140.0,
            count_w: 70.0,
            bar_w: CW - 140.0 - 70.0 - 64.0 - 52.0,
            value_w: 64.0,
            share_w: 52.0,
        };

        // By file type (categories).
        {
            let (unit, div) = unit_for(
                m.by_category
                    .iter()
                    .map(|c| c.extra_bytes)
                    .max()
                    .unwrap_or(0),
            );
            let max = m
                .by_category
                .iter()
                .map(|c| c.extra_bytes)
                .max()
                .unwrap_or(1)
                .max(1);
            let rows: Vec<BarRow> = m
                .by_category
                .iter()
                .map(|c| BarRow {
                    label: c.category.label().to_string(),
                    count: indian(c.groups),
                    frac: c.extra_bytes as f32 / max as f32,
                    value: in_unit(c.extra_bytes, div),
                    share: Some(pct_text(c.extra_bytes, m.extra_bytes)),
                    other: c.category == domain::Category::Other,
                })
                .collect();
            let total = BarRow {
                label: "Total".into(),
                count: indian(m.groups),
                frac: 0.0,
                value: in_unit(m.extra_bytes, div),
                share: Some("100%".into()),
                other: false,
            };
            let h = 60.0 + (rows.len() + 2) as f32 * 28.0 + 28.0;
            self.ensure(h, TITLE);
            self.block_head(
                "By file type",
                &format!(
                    "Space used by extra copies. Adds up to {}.",
                    human_size(m.extra_bytes)
                ),
            );
            self.bar_table(
                "File type",
                "Groups",
                unit,
                &std_cols,
                true,
                &rows,
                Some(total),
            );
            self.y += 28.0;
        }

        // By drive or share (every copy counted).
        {
            const MAX_ROWS: usize = 8;
            let mut drives: Vec<(String, u64, u64)> = m
                .by_drive
                .iter()
                .map(|d| (d.drive.clone(), d.files, d.bytes))
                .collect();
            if drives.len() > MAX_ROWS {
                let rest = drives.split_off(MAX_ROWS - 1);
                drives.push((
                    format!("{} other locations", rest.len()),
                    rest.iter().map(|r| r.1).sum(),
                    rest.iter().map(|r| r.2).sum(),
                ));
            }
            let (unit, div) = unit_for(m.total_bytes);
            let max = drives.iter().map(|d| d.2).max().unwrap_or(1).max(1);
            let rows: Vec<BarRow> = drives
                .iter()
                .map(|(d, files, bytes)| BarRow {
                    label: d.clone(),
                    count: indian(*files),
                    frac: *bytes as f32 / max as f32,
                    value: in_unit(*bytes, div),
                    share: Some(pct_text(*bytes, m.total_bytes)),
                    other: false,
                })
                .collect();
            let total = BarRow {
                label: "Total".into(),
                count: indian(m.total_files),
                frac: 0.0,
                value: in_unit(m.total_bytes, div),
                share: Some("100%".into()),
                other: false,
            };
            let h = 75.0 + (rows.len() + 2) as f32 * 28.0 + 28.0;
            self.ensure(h, TITLE);
            self.block_head(
                "By drive or network share",
                &format!(
                    "Every copy counted, including the one the firm keeps. Adds up to {} files and {}.",
                    indian(m.total_files),
                    human_size(m.total_bytes)
                ),
            );
            self.bar_table(
                "Drive or share",
                "Files",
                unit,
                &std_cols,
                true,
                &rows,
                Some(total),
            );
            self.y += 28.0;
        }

        // By size of one copy.
        {
            let (unit, div) = unit_for(m.by_size.iter().map(|c| c.extra_bytes).max().unwrap_or(0));
            let max = m
                .by_size
                .iter()
                .map(|c| c.extra_bytes)
                .max()
                .unwrap_or(1)
                .max(1);
            let rows: Vec<BarRow> = m
                .by_size
                .iter()
                .map(|c| BarRow {
                    label: c.label.to_string(),
                    count: indian(c.groups),
                    frac: c.extra_bytes as f32 / max as f32,
                    value: in_unit(c.extra_bytes, div),
                    share: Some(pct_text(c.extra_bytes, m.extra_bytes)),
                    other: false,
                })
                .collect();
            let h = 75.0 + (rows.len() + 1) as f32 * 28.0 + 28.0;
            self.ensure(h, TITLE);
            self.block_head(
                "By size of one copy",
                &format!(
                    "Space used by extra copies. Adds up to {} groups and {}.",
                    indian(m.groups),
                    human_size(m.extra_bytes)
                ),
            );
            self.bar_table(
                "Size of one copy",
                "Groups",
                unit,
                &std_cols,
                false,
                &rows,
                None,
            );
            self.y += 28.0;
        }

        // Top 10 folders.
        {
            let (unit, div) = unit_for(m.top_folders.iter().map(|c| c.bytes).max().unwrap_or(0));
            let max = m
                .top_folders
                .iter()
                .map(|c| c.bytes)
                .max()
                .unwrap_or(1)
                .max(1);
            let rows: Vec<BarRow> = m
                .top_folders
                .iter()
                .map(|f| BarRow {
                    label: f.folder.clone(),
                    count: indian(f.files),
                    frac: f.bytes as f32 / max as f32,
                    value: in_unit(f.bytes, div),
                    share: None,
                    other: false,
                })
                .collect();
            let held: u64 = m.top_folders.iter().map(|f| f.bytes).sum();
            let h = 75.0 + (rows.len() + 1) as f32 * 40.0 + 28.0;
            self.ensure(h, TITLE);
            self.block_head(
                "Top 10 folders",
                &format!(
                    "Folders that directly hold duplicate files, by space (every copy counted). These {} hold {} of {} ({}).",
                    rows.len(),
                    human_size(held),
                    human_size(m.total_bytes),
                    pct_text(held, m.total_bytes).replace(".0%", "%")
                ),
            );
            let cols = BarCols {
                label_w: CW - 62.0 - 150.0 - 52.0,
                count_w: 62.0,
                bar_w: 150.0,
                value_w: 52.0,
                share_w: 0.0,
            };
            self.bar_table("Folder", "Files", unit, &cols, false, &rows, None);
            self.y += 28.0;
        }

        // By age.
        {
            self.ensure(75.0 + 140.0 + 60.0, TITLE);
            self.block_head(
                "By age (year last modified)",
                &format!(
                    "Duplicate files (every copy) by the date Windows shows as \"Date modified\". Adds up to {} files.",
                    indian(m.total_files)
                ),
            );
            let n = m.by_year.len().max(1);
            let gap = 8.0;
            let col_w = (CW - 4.0 - gap * (n as f32 - 1.0)) / n as f32;
            let max = m.by_year.iter().map(|y| y.files).max().unwrap_or(1).max(1);
            let chart_h = 140.0;
            let base = self.y + chart_h;
            for (i, yr) in m.by_year.iter().enumerate() {
                let x = ML + 2.0 + i as f32 * (col_w + gap);
                let bh = if yr.files == 0 {
                    0.0
                } else {
                    ((chart_h - 16.0) * yr.files as f32 / max as f32).max(1.5)
                };
                self.rect(
                    x,
                    base - bh,
                    col_w,
                    bh,
                    if yr.unknown { OTHER } else { BAR },
                );
                let v = indian(yr.files);
                let w = self.eng.width(&v, 9.0, false);
                self.text(
                    x + (col_w - w) / 2.0,
                    base - bh - 3.0 - 13.0,
                    13.0,
                    &v,
                    9.0,
                    false,
                    INK2,
                    0.0,
                );
            }
            self.rect(ML, base, CW, 1.0, INK2);
            self.y = base + 1.0 + 4.0;
            let mut label_h = 13.8f32;
            for (i, yr) in m.by_year.iter().enumerate() {
                let x = ML + 2.0 + i as f32 * (col_w + gap);
                let lines = self.plain_lines(&yr.label, 9.5, false, col_w + gap);
                for (k, l) in lines.iter().enumerate() {
                    let w = self.eng.width(l, 9.5, false);
                    self.text(
                        x + (col_w - w) / 2.0,
                        self.y + k as f32 * 13.8,
                        13.8,
                        l,
                        9.5,
                        false,
                        MUTED,
                        0.0,
                    );
                }
                label_h = label_h.max(lines.len() as f32 * 13.8);
            }
            self.y += label_h + 7.0;
            let pct = if m.total_files == 0 {
                0
            } else {
                (m.older_files as f64 / m.total_files as f64 * 100.0).round() as u64
            };
            let first = format!(
                "{} duplicate files ({}%) were last modified before {}.",
                indian(m.older_files),
                pct,
                m.older_than_year
            );
            let w = self.eng.width(&first, 10.0, true);
            self.text(ML, self.y, 14.5, &first, 10.0, true, INK2, 0.0);
            self.text(
                ML + w + 4.0,
                self.y,
                14.5,
                "\"Unknown\": Windows did not record a date.",
                10.0,
                false,
                MUTED,
                0.0,
            );
            self.y += 14.5;
        }
    }

    // ---- full list -----------------------------------------------------------------------

    fn list_head(&mut self) {
        let (c1, c2, c3_end, c4_end) = (
            ML + 44.0,
            ML + 44.0 + 383.7,
            ML + CW - 74.0 - 8.0,
            ML + CW - 8.0,
        );
        let t = self.y;
        self.text(ML, t, 14.5, "#", 9.5, true, MUTED, 0.0);
        self.text(
            c1,
            t,
            14.5,
            "File name, then the location of each copy",
            9.5,
            true,
            MUTED,
            0.0,
        );
        self.text(c2, t, 14.5, "Modified", 9.5, true, MUTED, 0.0);
        self.text_right(c3_end, t, 14.5, "Size each", 9.5, true, MUTED);
        self.text_right(c4_end, t, 14.5, "Extra space", 9.5, true, MUTED);
        self.th_rule(t);
        self.y += 14.5 + 5.0 + 1.0;
    }

    fn start_list_page(&mut self, first: bool) {
        self.new_page();
        if first {
            self.y += 14.0;
            self.text(
                ML,
                self.y,
                29.0,
                "All duplicate groups",
                20.0,
                true,
                INK,
                0.0,
            );
            self.y += 29.0 + 4.0;
            let sub = format!(
                "All {} groups, largest extra space first. Copies are listed in path order; the size is the same for every copy in a group.",
                indian(self.m.groups)
            );
            for l in self.plain_lines(&sub, 11.0, false, CW) {
                self.text(ML, self.y, 16.0, &l, 11.0, false, INK2, 0.0);
                self.y += 16.0;
            }
            self.y += 12.0;
        } else {
            self.y += 10.0;
            let title = "All duplicate groups";
            self.text(ML, self.y, 21.75, title, 15.0, true, INK, 0.0);
            let w = self.eng.width(title, 15.0, true);
            self.text(
                ML + w + 5.0,
                self.y,
                21.75,
                "(continued)",
                15.0,
                false,
                MUTED,
                0.0,
            );
            self.y += 21.75 + 10.0;
        }
        self.list_head();
    }

    fn list(&mut self) {
        let m = self.m;
        self.start_list_page(true);
        let (c1, c2) = (ML + 44.0, ML + 44.0 + 383.7);
        let name_w = 383.7 - 8.0;
        let path_w = 383.7 - 8.0;
        let (c3_end, c4_end) = (ML + CW - 74.0 - 8.0, ML + CW - 8.0);

        for (pos, &gi) in m.order.iter().enumerate() {
            let g = m.group(gi);
            let rank = indian(pos as u64 + 1);
            let copies = g.files.len();
            if copies == 0 {
                continue;
            }
            let suffix_w = 150.0_f32.min(name_w / 2.0);
            let name_lines = self.plain_lines(&g.file_name, 11.0, true, name_w - suffix_w);
            let suffix = format!("{} copies", indian(copies as u64));
            let gid = g.id.clone();
            let size = human_size(g.file_size_bytes);
            let extra = human_size(group_extra_bytes(g));

            let rows: Vec<(Vec<String>, String)> = g
                .files
                .iter()
                .map(|f| {
                    let p = display_path(&f.path.to_string_lossy());
                    let date = f
                        .modified_timestamp
                        .map(|t| m.clock.date(t))
                        .filter(|d| !d.is_empty())
                        .unwrap_or_else(|| "Not recorded".to_string());
                    (self.eng.wrap(&p, 9.5, false, path_w), date)
                })
                .collect();
            let row_h = |lines: usize| lines.max(1) as f32 * 13.8 + 6.0;

            let mut start = 0usize;
            loop {
                let header_h = name_lines.len() as f32 * 16.0 + 10.0;
                let last_first = start + 1 == copies;
                let first_h = row_h(rows[start].0.len()) + if last_first { 9.0 } else { 0.0 };
                let need = header_h + first_h + if last_first { 0.0 } else { CONT_H };
                if self.y + need > BOTTOM && self.y > self.top + 80.0 {
                    self.start_list_page(false);
                    continue;
                }
                self.rect(ML, self.y, CW, header_h, FILL);
                let top = self.y + 5.0;
                self.text(ML + 6.0, top, 16.0, &rank, 11.0, true, MUTED, 0.0);
                for (k, l) in name_lines.iter().enumerate() {
                    self.text(c1, top + k as f32 * 16.0, 16.0, l, 11.0, true, INK, 0.0);
                }
                let last_y = top + (name_lines.len() as f32 - 1.0) * 16.0;
                let lw = name_lines
                    .last()
                    .map(|l| self.eng.width(l, 11.0, true))
                    .unwrap_or(0.0);
                let mut sx = c1 + lw + 6.0;
                self.text(sx, last_y, 16.0, &suffix, 9.5, false, MUTED, 0.0);
                sx += self.eng.width(&suffix, 9.5, false) + 8.0;
                self.text(sx, last_y, 16.0, &gid, 9.0, false, SOFT, 0.0);
                sx += self.eng.width(&gid, 9.0, false) + 8.0;
                if start > 0 {
                    self.text(sx, last_y, 16.0, "continued", 9.5, true, BRAND, 0.0);
                }
                self.text_right(c3_end, top, 16.0, &size, 11.0, false, INK);
                self.text_right(c4_end, top, 16.0, &extra, 11.0, true, INK);
                self.y += header_h;

                let mut i = start;
                while i < copies {
                    let last = i + 1 == copies;
                    let h = row_h(rows[i].0.len()) + if last { 9.0 } else { 0.0 };
                    let reserve = if last { 0.0 } else { CONT_H };
                    if i > start && self.y + h + reserve > BOTTOM {
                        break;
                    }
                    let ty = self.y + 2.5;
                    self.text_right(c1 - 10.0, ty, 13.8, &(i + 1).to_string(), 9.5, false, SOFT);
                    for (k, l) in rows[i].0.iter().enumerate() {
                        self.text(c1, ty + k as f32 * 13.8, 13.8, l, 9.5, false, INK2, 0.0);
                    }
                    self.text(c2, ty, 13.8, &rows[i].1, 9.5, false, MUTED, 0.0);
                    self.y += h;
                    if !last {
                        self.rect(ML, self.y - 1.0, CW, 1.0, FILL);
                    }
                    i += 1;
                }
                if i < copies {
                    let note = format!("Continued on next page: copies {}–{}", i + 1, copies);
                    self.text(c1, self.y + 2.0, 13.05, &note, 9.0, true, BRAND, 0.0);
                    self.y += CONT_H;
                    self.start_list_page(false);
                    start = i;
                    continue;
                }
                break;
            }
        }
    }

    // ---- files deleted after the scan ----------------------------------------------------

    fn deleted_head(&mut self) {
        let t = self.y;
        self.text(ML + 6.0, t, 14.5, "Date", 9.5, true, MUTED, 0.0);
        self.text(
            ML + 94.0,
            t,
            14.5,
            "File, then the copy that was kept",
            9.5,
            true,
            MUTED,
            0.0,
        );
        self.text_right(ML + CW - 112.0, t, 14.5, "Size", 9.5, true, MUTED);
        self.text(ML + CW - 100.0, t, 14.5, "How", 9.5, true, MUTED, 0.0);
        self.th_rule(t);
        self.y += 14.5 + 5.0 + 1.0;
    }

    /// The deletion record, oldest first, between the list and the sign-off box.
    fn deleted_section(&mut self) {
        let m = self.m;
        let path_w = CW - 94.0 - 124.0;
        let how_w = 98.0;
        // Heading, one-line description and column head must not be left alone at a page end.
        if self.y + 110.0 > BOTTOM {
            self.new_page();
        }
        self.y += 6.0;
        self.text(
            ML,
            self.y,
            21.75,
            "Files deleted after the scan",
            15.0,
            true,
            INK,
            0.0,
        );
        self.y += 21.75 + 4.0;
        let sub = "Deleted at the user's request, oldest first, each with the copy that was kept. Figures in this report describe the results after these deletions.";
        for l in self.plain_lines(sub, 10.5, false, CW) {
            self.text(ML, self.y, 16.0, &l, 10.5, false, INK2, 0.0);
            self.y += 16.0;
        }
        self.y += 10.0;
        self.deleted_head();

        for d in &m.deletions {
            let date = parse_rfc3339(&d.at_utc)
                .map(|t| m.clock.date(t))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Not recorded".to_string());
            let path = display_path(&d.path);
            let kept = format!("Kept: {}", display_path(&d.kept_path));
            let path_lines = self.eng.wrap(&path, 9.5, false, path_w);
            let kept_lines = self.eng.wrap(&kept, 9.0, false, path_w);
            let how = match d.result.as_str() {
                "recycled" => "Recycle Bin",
                "deleted" => "Permanent",
                "deleted_permanently_by_windows" => "Permanent, by Windows",
                "deleted_unconfirmed" => "Recycle Bin (not confirmed)",
                _ => "Deleted",
            };
            let how_lines = self.eng.wrap(how, 9.5, false, how_w);
            let h = (path_lines.len() as f32 * 13.8 + kept_lines.len() as f32 * 13.0)
                .max(how_lines.len() as f32 * 13.8)
                + 8.0;
            if self.y + h > BOTTOM {
                self.new_page();
                self.y += 10.0;
                let title = "Files deleted after the scan";
                self.text(ML, self.y, 21.75, title, 15.0, true, INK, 0.0);
                let w = self.eng.width(title, 15.0, true);
                self.text(
                    ML + w + 5.0,
                    self.y,
                    21.75,
                    "(continued)",
                    15.0,
                    false,
                    MUTED,
                    0.0,
                );
                self.y += 21.75 + 10.0;
                self.deleted_head();
            }
            let ty = self.y + 3.0;
            self.text(ML + 6.0, ty, 13.8, &date, 9.5, false, MUTED, 0.0);
            let mut ly = ty;
            for l in &path_lines {
                self.text(ML + 94.0, ly, 13.8, l, 9.5, false, INK2, 0.0);
                ly += 13.8;
            }
            for l in &kept_lines {
                self.text(ML + 94.0, ly, 13.0, l, 9.0, false, MUTED, 0.0);
                ly += 13.0;
            }
            self.text_right(
                ML + CW - 112.0,
                ty,
                13.8,
                &human_size(d.size_bytes),
                9.5,
                false,
                INK2,
            );
            for (k, l) in how_lines.iter().enumerate() {
                self.text(
                    ML + CW - 100.0,
                    ty + k as f32 * 13.8,
                    13.8,
                    l,
                    9.5,
                    false,
                    INK2,
                    0.0,
                );
            }
            self.y += h;
            self.rect(ML, self.y - 1.0, CW, 1.0, FILL);
        }
        self.y += 22.0;
    }

    // ---- end matter ----------------------------------------------------------------------

    fn end_matter(&mut self) {
        let m = self.m;
        let text = if m.deletions.is_empty() {
            "ClearVault CA only reads files; it did not change, move or delete anything. Files are listed as duplicates only when their contents are identical. This report supports the firm's review of stored data. It does not identify personal data and is not a certificate of compliance."
        } else {
            "ClearVault CA read files to find duplicates. At the user's request it then deleted only the files listed under 'Files deleted after the scan', keeping at least one copy of each. This report supports the firm's review and record-keeping. It does not identify personal data and is not a certificate of compliance."
        };
        let lines = self.plain_lines(text, 10.5, false, CW - 28.0);
        let note_h = lines.len() as f32 * 16.8 + 22.0;
        let need = 6.0 + 7.0 + 14.5 + 22.0 + 19.6 + 8.0 + 54.8 + 96.0 + 20.0 + note_h;
        if m.groups > 0 {
            if self.y + need > BOTTOM {
                self.new_page();
            }
            self.y += 6.0;
            self.rect(ML, self.y, CW, 1.0, INK2);
            self.y += 1.0 + 7.0;
            self.text(
                ML,
                self.y,
                14.5,
                &format!(
                    "End of list: {} groups, {} files.",
                    indian(m.groups),
                    indian(m.total_files)
                ),
                10.0,
                false,
                MUTED,
                0.0,
            );
            self.y += 14.5 + 22.0;
        } else {
            self.y += 40.0;
        }
        if !m.deletions.is_empty() {
            self.deleted_section();
            // The sign-off box and the closing note stay together on one page.
            if self.y + 19.6 + 8.0 + 54.8 + 96.0 + 20.0 + note_h > BOTTOM {
                self.new_page();
            }
        }
        self.text(ML, self.y, 19.6, "Review", 13.5, true, INK, 0.0);
        self.y += 19.6 + 8.0;
        let (w1, w2) = (CW * 1.3 / 3.1, CW * 1.0 / 3.1);
        let h = 54.8;
        let top = self.y;
        self.rect(ML, top, CW, h, INK2);
        self.rect(ML + 1.0, top + 1.0, CW - 2.0, h - 1.0, WHITE);
        self.rect(ML + w1, top + 1.0, 1.0, h - 1.0, RULE);
        self.rect(ML + w1 + w2, top + 1.0, 1.0, h - 1.0, RULE);
        self.text(
            ML + 11.0,
            top + 8.0,
            13.8,
            "Reviewed by (name and designation)",
            9.5,
            true,
            MUTED,
            0.0,
        );
        self.text(
            ML + w1 + 11.0,
            top + 8.0,
            13.8,
            "Signature",
            9.5,
            true,
            MUTED,
            0.0,
        );
        self.text(
            ML + w1 + w2 + 11.0,
            top + 8.0,
            13.8,
            "Date",
            9.5,
            true,
            MUTED,
            0.0,
        );
        let rtop = top + h;
        let rh = 96.0;
        self.rect(ML, rtop - 1.0, CW, rh + 1.0, INK2);
        self.rect(ML + 1.0, rtop, CW - 2.0, rh - 1.0, WHITE);
        self.text(
            ML + 11.0,
            rtop + 7.0,
            13.8,
            "Remarks",
            9.5,
            true,
            MUTED,
            0.0,
        );
        for k in 0..3 {
            self.rect(
                ML + 11.0,
                rtop + 36.0 + 26.0 * k as f32,
                CW - 22.0,
                1.0,
                RULE,
            );
        }
        self.y = rtop + rh + 20.0;
        self.rect(ML, self.y, CW, note_h, FILL);
        let mut ty = self.y + 11.0;
        for l in &lines {
            self.text(ML + 14.0, ty, 16.8, l, 10.5, false, INK2, 0.0);
            ty += 16.8;
        }
        self.y += note_h;
    }
}
