//! Text for the PDF: bidi runs, a font per grapheme cluster, HarfBuzz shaping (rustybuzz) and
//! line wrapping. File names always use a left-to-right base direction, as Explorer does.

use super::fonts::{FontSet, LoadedFont, SLOT_COUNT};
use krilla::text::{GlyphId, KrillaGlyph};
use std::cell::RefCell;
use std::collections::HashMap;
use unicode_bidi::{BidiInfo, Level};
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;

pub struct Piece {
    pub slot: usize,
    pub bold: bool,
    pub text: String,
    pub glyphs: Vec<KrillaGlyph>,
    pub width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RunStyle {
    pub bold: bool,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub text: String,
    pub style: RunStyle,
}

impl Run {
    pub fn new(text: impl Into<String>, bold: bool, muted: bool) -> Run {
        Run {
            text: text.into(),
            style: RunStyle { bold, muted },
        }
    }
}

type WidthKey = (String, bool, u32);

pub struct TextEngine<'a> {
    fonts: &'a FontSet<'a>,
    memo: RefCell<HashMap<WidthKey, f32>>,
}

fn preferred_slot(c: char) -> Option<usize> {
    match c.script() {
        Script::Common | Script::Inherited => None,
        Script::Devanagari
        | Script::Malayalam
        | Script::Tamil
        | Script::Bengali
        | Script::Telugu
        | Script::Kannada
        | Script::Gujarati
        | Script::Gurmukhi
        | Script::Sinhala
        | Script::Oriya => Some(1),
        Script::Han => Some(2),
        Script::Hiragana | Script::Katakana => Some(3),
        Script::Hangul => Some(4),
        _ => Some(0),
    }
}

/// Zero-width and joining characters: they never get a glyph of their own check.
fn is_invisible_format(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FE00}'..='\u{FE0F}' | '\u{034F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

impl<'a> TextEngine<'a> {
    pub fn new(fonts: &'a FontSet<'a>) -> TextEngine<'a> {
        TextEngine {
            fonts,
            memo: RefCell::new(HashMap::new()),
        }
    }

    fn font(&self, slot: usize, bold: bool) -> Option<&LoadedFont<'a>> {
        self.fonts.get(slot, bold)
    }

    fn slot_has(&self, slot: usize, bold: bool, c: char) -> bool {
        self.font(slot, bold).is_some_and(|f| f.has(c))
    }

    /// The slot to use for a character: its script's font, else the previous one, else the
    /// first font that has it.
    fn pick_slot(&self, c: char, prev: usize, bold: bool) -> usize {
        if c == '\u{200D}' || c == '\u{200C}' || c.is_control() {
            return prev;
        }
        let first = match preferred_slot(c) {
            Some(s) => s,
            None => {
                if self.slot_has(0, bold, c) {
                    0
                } else {
                    prev
                }
            }
        };
        if self.slot_has(first, bold, c) {
            return first;
        }
        (0..SLOT_COUNT)
            .find(|s| self.slot_has(*s, bold, c))
            .unwrap_or(first)
    }

    /// Drops control characters and replaces any character no font can draw with U+FFFD, so
    /// the page never shows an empty box or silently loses a character.
    fn sanitize(&self, text: &str, bold: bool) -> String {
        let mut out = String::with_capacity(text.len());
        let mut prev = 0usize;
        for g in text.graphemes(true) {
            let lead = g
                .chars()
                .find(|c| !matches!(c.script(), Script::Common | Script::Inherited))
                .or_else(|| g.chars().next())
                .unwrap_or(' ');
            let slot = self.pick_slot(lead, prev, bold);
            prev = slot;
            for c in g.chars() {
                if c == '\t' {
                    out.push(' ');
                } else if c.is_control() {
                    continue;
                } else if is_invisible_format(c) || self.slot_has(slot, bold, c) {
                    out.push(c);
                } else if (0..SLOT_COUNT).any(|s| self.slot_has(s, bold, c)) {
                    // Another font has it (e.g. a lone symbol): keep it, the slot is re-picked.
                    out.push(c);
                } else if self.slot_has(slot, bold, '\u{FFFD}') {
                    out.push('\u{FFFD}');
                } else {
                    out.push('?');
                }
            }
        }
        out
    }

    fn shape(
        &self,
        slot: usize,
        bold: bool,
        text: &str,
        rtl: bool,
        size: f32,
        tracking: f32,
    ) -> (Vec<KrillaGlyph>, f32) {
        let Some(f) = self.font(slot, bold) else {
            return (Vec::new(), 0.0);
        };
        let mut buf = rustybuzz::UnicodeBuffer::new();
        buf.push_str(text);
        buf.guess_segment_properties();
        buf.set_direction(if rtl {
            rustybuzz::Direction::RightToLeft
        } else {
            rustybuzz::Direction::LeftToRight
        });
        let out = rustybuzz::shape(&f.shaper, &[], buf);
        let (infos, pos) = (out.glyph_infos(), out.glyph_positions());
        let em = f.upem;
        let track_em = tracking / size;
        let mut glyphs = Vec::with_capacity(infos.len());
        let mut width = 0.0;
        for i in 0..infos.len() {
            let start = infos[i].cluster as usize;
            let end = if !rtl {
                infos[i + 1..]
                    .iter()
                    .find(|x| x.cluster != infos[i].cluster)
                    .map_or(text.len(), |x| x.cluster as usize)
            } else {
                infos[..i]
                    .iter()
                    .rev()
                    .find(|x| x.cluster != infos[i].cluster)
                    .map_or(text.len(), |x| x.cluster as usize)
            };
            let adv = pos[i].x_advance as f32 / em + track_em;
            width += adv * size;
            glyphs.push(KrillaGlyph::new(
                GlyphId::new(infos[i].glyph_id),
                adv,
                pos[i].x_offset as f32 / em,
                pos[i].y_offset as f32 / em,
                pos[i].y_advance as f32 / em,
                start..end,
                None,
            ));
        }
        (glyphs, width)
    }

    /// Shapes one line (already wrapped) into visual-order pieces.
    pub fn layout_line(&self, line: &str, size: f32, bold: bool, tracking: f32) -> Vec<Piece> {
        let clean = self.sanitize(line, bold);
        let info = BidiInfo::new(&clean, Some(Level::ltr()));
        let mut pieces = Vec::new();
        for para in &info.paragraphs {
            let (levels, runs) = info.visual_runs(para, para.range.clone());
            for run in runs {
                let rtl = levels[run.start].is_rtl();
                let slice = &clean[run.clone()];
                let mut segs: Vec<(usize, String)> = Vec::new();
                let mut prev = 0usize;
                for g in slice.graphemes(true) {
                    let lead = g
                        .chars()
                        .find(|c| !matches!(c.script(), Script::Common | Script::Inherited))
                        .or_else(|| g.chars().next())
                        .unwrap_or(' ');
                    let slot = self.pick_slot(lead, prev, bold);
                    prev = slot;
                    match segs.last_mut() {
                        Some((s, t)) if *s == slot => t.push_str(g),
                        _ => segs.push((slot, g.to_string())),
                    }
                }
                if rtl {
                    segs.reverse();
                }
                for (slot, text) in segs {
                    let (glyphs, width) = self.shape(slot, bold, &text, rtl, size, tracking);
                    pieces.push(Piece {
                        slot,
                        bold,
                        text,
                        glyphs,
                        width,
                    });
                }
            }
        }
        pieces
    }

    /// Width of a string in px at `size`. Memoised: folder and file names repeat a lot.
    pub fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        let key = (text.to_string(), bold, (size * 10.0) as u32);
        if let Some(w) = self.memo.borrow().get(&key) {
            return *w;
        }
        let w: f32 = self
            .layout_line(text, size, bold, 0.0)
            .iter()
            .map(|p| p.width)
            .sum();
        let mut memo = self.memo.borrow_mut();
        if memo.len() > 200_000 {
            memo.clear();
        }
        memo.insert(key, w);
        w
    }

    pub fn width_tracked(&self, text: &str, size: f32, bold: bool, tracking: f32) -> f32 {
        self.layout_line(text, size, bold, tracking)
            .iter()
            .map(|p| p.width)
            .sum()
    }

    /// Wraps one run of text (a name or a path) to `max_w` px.
    pub fn wrap(&self, text: &str, size: f32, bold: bool, max_w: f32) -> Vec<String> {
        let runs = [Run::new(text, bold, false)];
        self.wrap_runs(&runs, size, max_w)
            .into_iter()
            .map(|l| l.into_iter().map(|r| r.text).collect::<String>())
            .collect()
    }

    /// Wraps styled runs; breaks after `\`, `/`, space, `_`, `-` and `,`, and between
    /// characters only when one chunk is wider than the whole line. A character cluster is
    /// never split.
    pub fn wrap_runs(&self, runs: &[Run], size: f32, max_w: f32) -> Vec<Vec<Run>> {
        let mut chunks: Vec<(String, RunStyle)> = Vec::new();
        for run in runs {
            let mut cur = String::new();
            for g in run.text.graphemes(true) {
                cur.push_str(g);
                if matches!(g, "\\" | "/" | " " | "_" | "-" | ",") {
                    chunks.push((std::mem::take(&mut cur), run.style));
                }
            }
            if !cur.is_empty() {
                chunks.push((cur, run.style));
            }
        }
        let mut lines: Vec<Vec<(String, RunStyle)>> = Vec::new();
        let mut line: Vec<(String, RunStyle)> = Vec::new();
        let mut line_w = 0.0f32;
        let push_piece =
            |line: &mut Vec<(String, RunStyle)>, text: String, style: RunStyle| match line
                .last_mut()
            {
                Some((t, s)) if *s == style => t.push_str(&text),
                _ => line.push((text, style)),
            };
        for (text, style) in chunks {
            let w = self.width(&text, size, style.bold);
            let w_trim = self.width(text.trim_end(), size, style.bold);
            if line_w + w_trim <= max_w || line.is_empty() && w_trim <= max_w {
                line_w += w;
                push_piece(&mut line, text, style);
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                line_w = 0.0;
            }
            if w_trim <= max_w {
                line_w = w;
                push_piece(&mut line, text, style);
            } else {
                // One chunk wider than a whole line: break between grapheme clusters.
                for g in text.graphemes(true) {
                    let gw = self.width(g, size, style.bold);
                    if line_w + gw > max_w && !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                        line_w = 0.0;
                    }
                    line_w += gw;
                    push_piece(&mut line, g.to_string(), style);
                }
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
            .into_iter()
            .map(|mut l| {
                if let Some((t, _)) = l.last_mut() {
                    *t = t.trim_end().to_string();
                }
                l.into_iter()
                    .map(|(text, style)| Run { text, style })
                    .collect()
            })
            .collect()
    }

    /// Shortens `text` with an ellipsis to fit `max_w`.
    pub fn fit(&self, text: &str, size: f32, bold: bool, max_w: f32) -> String {
        if self.width(text, size, bold) <= max_w {
            return text.to_string();
        }
        let mut out = String::new();
        for g in text.graphemes(true) {
            let cand = format!("{out}{g}…");
            if self.width(&cand, size, bold) > max_w {
                break;
            }
            out.push_str(g);
        }
        format!("{out}…")
    }
}
