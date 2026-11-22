//! Where the renderer put each word of a slide's own text.
//!
//! An editor that marks words on the slide (a spelling underline) has to
//! know where they were drawn, and only the renderer knows: wrapping,
//! fonts, alignment, anchoring and rotation are its decisions. This walks
//! the glyph entries the renderer paints, with the painter's own pen rule
//! and whole-pixel rounding at scale 1, so a box sits under the ink of the
//! scale-1 picture rather than under a second guess at the layout.
//!
//! Scope: the main text path of shapes on the slide itself, at any depth
//! inside groups. Table-cell, SmartArt and chart text, and text drawn from
//! the layout or master, are not reported.

use xenon_layout::math::{emu_to_px_scaled, EMU_PER_PX_AT_SCALE_1, SCALE_FX_ONE};
use xenon_layout::scene::{ObjectId, ResolvedShape};
use xenon_raster::backend::GlyphRunPaint;

use crate::text::ResolvedTextRun;

/// A slide's text and where each piece of it was drawn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlideTextLayout {
    /// Every run of the slide's own shapes, in document order.
    pub runs: Vec<LayoutRun>,
    /// Every drawn piece of those runs: a word, or what lies between two.
    pub pieces: Vec<LayoutPiece>,
}

/// One run's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutRun {
    /// The owning shape, as the model view spells its id.
    pub object: String,
    /// The paragraph's index in the shape.
    pub paragraph: u32,
    /// The run's index in the paragraph.
    pub run: u32,
    /// The run's text, as authored.
    pub text: String,
}

/// One drawn piece of one run. Lengths are slide EMUs. `(x, y)` is the top
/// left of the piece's line box, which is `w` by `h` and turned `deg`
/// degrees clockwise about that corner.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutPiece {
    /// The owning shape, as the model view spells its id.
    pub object: String,
    /// The paragraph's index in the shape.
    pub paragraph: u32,
    /// The run's index in the paragraph.
    pub run: u32,
    /// Start of the byte range in the run's text.
    pub start: usize,
    /// End of the byte range.
    pub end: usize,
    /// Left of the box.
    pub x: f64,
    /// Top of the box.
    pub y: f64,
    /// Length along the line.
    pub w: f64,
    /// Height of the line box.
    pub h: f64,
    /// Rotation, degrees clockwise.
    pub deg: f64,
}

/// How far above the baseline a line box starts, and how tall it is, in
/// ems: the renderer's own highlight box.
const ASCENT_EM: f64 = 0.93;
const HEIGHT_EM: f64 = 1.17;

/// Split `text` into words and what lies between them: a word is a maximal
/// stretch of letters and digits (apostrophes inside it included), a
/// stretch of blanks is one piece, and any other character is a piece.
fn split_pieces(text: &str) -> Vec<(usize, usize)> {
    #[derive(Clone, Copy, PartialEq)]
    enum Class {
        Word,
        Blank,
        Mark,
    }
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut last = Class::Mark;
    for (at, c) in text.char_indices() {
        let class = if c.is_alphanumeric() || c == '\'' || c == '\u{2019}' {
            Class::Word
        } else if c.is_whitespace() {
            Class::Blank
        } else {
            Class::Mark
        };
        let end = at + c.len_utf8();
        match out.last_mut() {
            Some(piece) if class == last && class != Class::Mark => piece.1 = end,
            _ => out.push((at, end)),
        }
        last = class;
    }
    out
}

/// Place every sourced entry of `glyph_runs` that belongs to `own`.
/// `glyph_count` says how many glyphs a piece shapes to in an entry's own
/// face, which is how a piece's share of the entry's advances is found.
pub(crate) fn place(
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    text_runs: &[ResolvedTextRun],
    shapes: &[ResolvedShape],
    own: &[ObjectId],
    glyph_count: impl Fn(&str, &GlyphRunPaint) -> Option<usize>,
) -> SlideTextLayout {
    #[allow(clippy::cast_precision_loss)]
    fn px(emu: i64) -> f64 {
        emu_to_px_scaled(emu, SCALE_FX_ONE) as f64
    }
    #[allow(clippy::cast_precision_loss)]
    let emu_per_px = EMU_PER_PX_AT_SCALE_1 as f64;

    let mut out = SlideTextLayout::default();
    for run in text_runs.iter().filter(|r| own.contains(&r.shape_id)) {
        out.runs.push(LayoutRun {
            object: run.shape_id.to_hex(),
            paragraph: run.paragraph_index,
            run: run.run_index,
            text: run.text.clone(),
        });
    }

    for shape in shapes.iter().filter(|s| own.contains(&s.id)) {
        // The painter's frame: the rounded corners, and unit steps along
        // the shape's top and left edges (text does not scale with a group).
        let [tl, tr, bl, _] = shape.device_corners().map(|(x, y)| (px(x), px(y)));
        let wide = (tr.0 - tl.0).hypot(tr.1 - tl.1);
        let tall = (bl.0 - tl.0).hypot(bl.1 - tl.1);
        if wide <= 0.0 || tall <= 0.0 {
            continue;
        }
        let along = ((tr.0 - tl.0) / wide, (tr.1 - tl.1) / wide);
        let down = ((bl.0 - tl.0) / tall, (bl.1 - tl.1) / tall);
        let deg = along.1.atan2(along.0).to_degrees();
        let object = shape.id.to_hex();

        let mut line: Option<u32> = None;
        let (mut pen, mut baseline) = (0.0_f64, 0.0_f64);
        for (_, paint) in glyph_runs.iter().filter(|(id, _)| *id == shape.id) {
            let ppem = px(i64::from(paint.sz_centipt) * 127);
            if line != Some(paint.line_index) {
                line = Some(paint.line_index);
                pen = px(paint.line_start_offset_emu);
                baseline =
                    (f64::from(paint.line_index) + 1.0) * ppem + px(paint.line_top_offset_emu);
            }
            let advances: Vec<f64> = paint.glyphs.iter().map(|g| px(g.x_advance)).collect();
            let entry_start = pen;
            pen += advances.iter().sum::<f64>();

            let Some(source) = paint.source else {
                continue;
            };
            let Some(text) = text_runs
                .iter()
                .find(|r| {
                    r.shape_id == shape.id
                        && r.paragraph_index == source.paragraph
                        && r.run_index == source.run
                })
                .and_then(|r| r.text.get(source.start..source.end))
            else {
                continue;
            };

            let top = baseline - ASCENT_EM * ppem;
            let mut x = entry_start;
            let mut glyph = 0usize;
            let parts = split_pieces(text);
            for (k, &(from, to)) in parts.iter().enumerate() {
                let count = if k + 1 == parts.len() {
                    advances.len()
                } else {
                    text.get(from..to)
                        .and_then(|piece| glyph_count(piece, paint))
                        .unwrap_or(0)
                };
                let next = glyph.saturating_add(count).min(advances.len());
                let w: f64 = advances.get(glyph..next).map_or(0.0, |a| a.iter().sum());
                out.pieces.push(LayoutPiece {
                    object: object.clone(),
                    paragraph: source.paragraph,
                    run: source.run,
                    start: source.start + from,
                    end: source.start + to,
                    x: (tl.0 + along.0 * x + down.0 * top) * emu_per_px,
                    y: (tl.1 + along.1 * x + down.1 * top) * emu_per_px,
                    w: w * emu_per_px,
                    h: HEIGHT_EM * ppem * emu_per_px,
                    deg,
                });
                x += w;
                glyph = next;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::split_pieces;

    #[test]
    fn text_splits_into_words_blanks_and_single_marks() {
        let text = "it\u{2019}s  red, ok";
        let got: Vec<&str> = split_pieces(text)
            .into_iter()
            .map(|(a, b)| &text[a..b])
            .collect();
        assert_eq!(got, ["it\u{2019}s", "  ", "red", ",", " ", "ok"]);
    }
}
