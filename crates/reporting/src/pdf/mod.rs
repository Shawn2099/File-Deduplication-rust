//! PDF report (krilla) laid out per the approved v2 design. Windows system fonts only.

mod fonts;
mod layout;
mod text;

pub use fonts::FontFiles;

use crate::model::ReportModel;
use fonts::FontSet;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::metadata::Metadata;
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::Document;
use layout::{Layout, Op, Rgb, MUTED, PAGE_H, PAGE_W, WARN};
use text::TextEngine;

/// CSS px to PDF points.
const SCALE: f32 = 0.75;
const WATERMARK: Rgb = Rgb(0xFB, 0xEB, 0xD9);

fn fill(c: Rgb) -> Fill {
    Fill {
        paint: rgb::Color::new(c.0, c.1, c.2).into(),
        ..Default::default()
    }
}

/// Rough page count from counts alone (no layout): used for the "over 300 pages" prompt.
/// Cover, breakdown and sign-off take 4 pages; a group takes a header band plus one line per
/// copy; paths that wrap add a little.
pub fn estimate_pages(groups: u64, files: u64, path_chars: u64) -> u32 {
    if groups == 0 {
        return 2;
    }
    // About 1,000 px of body per page. Header 26 px; copy row 20 px, plus wrapped lines.
    let avg_path = path_chars as f64 / files.max(1) as f64;
    let wrap_extra = ((avg_path / 85.0).ceil() - 1.0).max(0.0) * 13.8;
    let px = groups as f64 * 26.0 + files as f64 * (20.0 + wrap_extra);
    4 + (px / 960.0).ceil() as u32
}

pub fn render(
    m: &ReportModel,
    files: &FontFiles,
    generated_unix: i64,
    version: &str,
) -> Result<Vec<u8>, String> {
    let fonts = FontSet::new(files);
    let eng = TextEngine::new(&fonts);
    let pages = Layout::new(&eng, m).build();
    let total = pages.len();

    let report_id = format!("CV-{}-{}", generated_unix, m.clock.stamp(generated_unix));
    let generated = format!(
        "{} {}",
        m.clock.date_time(generated_unix),
        m.clock.short_zone()
    );
    let mut foot = String::new();
    if m.is_trial {
        foot.push_str("TRIAL VERSION · ");
    }
    foot.push_str(&format!(
        "Report ID {report_id} · Generated {generated} · ClearVault CA {version}"
    ));

    let mut doc = Document::new();
    let size = Size::from_wh(PAGE_W * SCALE, PAGE_H * SCALE).ok_or("bad page size")?;
    for (i, page) in pages.iter().enumerate() {
        let mut pg = doc.start_page_with(PageSettings::new(size));
        let mut s = pg.surface();
        s.push_transform(&Transform::from_scale(SCALE, SCALE));

        let rect = |s: &mut krilla::surface::Surface, x: f32, y: f32, w: f32, h: f32, c: Rgb| {
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            if let Some(r) = Rect::from_xywh(x, y, w, h) {
                let mut pb = PathBuilder::new();
                pb.push_rect(r);
                if let Some(path) = pb.finish() {
                    s.set_fill(Some(fill(c)));
                    s.draw_path(&path);
                }
            }
        };
        let draw_text = |s: &mut krilla::surface::Surface,
                         x: f32,
                         y: f32,
                         t: &str,
                         size: f32,
                         bold: bool,
                         c: Rgb,
                         tracking: f32| {
            s.set_fill(Some(fill(c)));
            let mut cx = x;
            for p in eng.layout_line(t, size, bold, tracking) {
                if let Some(f) = fonts.get(p.slot, p.bold) {
                    s.draw_glyphs(
                        Point::from_xy(cx, y),
                        &p.glyphs,
                        f.krilla.clone(),
                        &p.text,
                        size,
                        false,
                    );
                }
                cx += p.width;
            }
        };

        // Trial watermark first, so it sits under the content.
        if m.is_trial {
            let wm = "TRIAL VERSION";
            let w = eng.width(wm, 110.0, true);
            s.push_transform(&Transform::from_translate(PAGE_W / 2.0, PAGE_H / 2.0));
            s.push_transform(&Transform::from_rotate(-35.0));
            draw_text(
                &mut s,
                -w / 2.0,
                110.0 * 0.35,
                wm,
                110.0,
                true,
                WATERMARK,
                0.0,
            );
            s.pop();
            s.pop();
            // Banner bar.
            rect(&mut s, 0.0, 0.0, PAGE_W, 22.0, WARN);
            let b = "TRIAL VERSION · NOT FOR CLIENT USE";
            let bw = eng.width_tracked(b, 10.0, true, 1.0);
            draw_text(
                &mut s,
                (PAGE_W - bw) / 2.0,
                15.5,
                b,
                10.0,
                true,
                Rgb(255, 255, 255),
                1.0,
            );
        }

        for op in &page.ops {
            match op {
                Op::Rect { x, y, w, h, color } => rect(&mut s, *x, *y, *w, *h, *color),
                Op::Text {
                    x,
                    y,
                    text,
                    size,
                    bold,
                    color,
                    tracking,
                } => draw_text(&mut s, *x, *y, text, *size, *bold, *color, *tracking),
            }
        }

        // Footer.
        rect(&mut s, layout::ML, 1066.0, layout::CW, 1.0, layout::RULE);
        let right = format!("Page {} of {}", i + 1, total);
        let rw = eng.width(&right, 9.0, true);
        draw_text(
            &mut s,
            layout::ML + layout::CW - rw,
            1086.0,
            &right,
            9.0,
            true,
            layout::INK2,
            0.0,
        );
        let room = layout::CW - rw - 16.0;
        let left = eng.fit(&foot, 9.0, false, room);
        draw_text(&mut s, layout::ML, 1086.0, &left, 9.0, false, MUTED, 0.0);

        s.pop();
        s.finish();
        pg.finish();
    }
    let title = format!("Duplicate Files Report - {}", m.organisation);
    doc.set_metadata(
        Metadata::new()
            .title(title)
            .creator("ClearVault CA".to_string()),
    );
    doc.finish().map_err(|e| format!("PDF error: {e:?}"))
}
