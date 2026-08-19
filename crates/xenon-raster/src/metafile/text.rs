//! Best-effort single-run text painter shared by WMF's `META_EXTTEXTOUT`/
//! `META_TEXTOUT` and EMF's `EMR_EXTTEXTOUTW` handling — real fixture
//! motivation: `Test_Examples/pptx/lo_sd_control_background_color.pptx`'s
//! own ActiveX checkbox WMF previews carry their own authored caption
//! ("CheckBox1", …) as a real `META_EXTTEXTOUT` string, nothing else in
//! that same preview draws it — skipping text entirely here would leave
//! the caption this project's own ActiveX gap explicitly asks for
//! (`p:control`'s own "checkbox/button's authored caption text" scope
//! line) permanently blank even after the metafile plumbing lands.
//!
//! **Deliberately not a real shaping engine.** This crate already has a
//! real per-glyph outline extractor ([`crate::glyph::glyph_path_at`],
//! `skrifa`-backed) and this project's own Carlito fallback font, both
//! reused here unchanged — what this module adds on top is only the
//! minimum needed to turn a plain Unicode string into a sequence of
//! `(glyph_id, pen_x)` pairs: `skrifa::charmap::Charmap`'s direct
//! codepoint→glyph lookup plus `skrifa::metrics::GlyphMetrics::
//! advance_width`, both native `skrifa` capabilities that need no
//! separate shaping crate. There is no bidi, no ligature substitution, no
//! kerning, no combining-mark positioning, no `Dx`-array honoring (a
//! metafile's own declared inter-character spacing, parsed by both
//! [`super::wmf`]/[`super::emf`] but not threaded down to here) — every
//! character maps independently through the font's own `cmap`, left to
//! right, at that glyph's own natural advance width. For the short,
//! plain-Latin captions real ActiveX/OLE preview metafiles in this
//! corpus actually contain, this reproduces a legible, correctly spelled
//! label; it is not a claim of general Unicode text layout.
//!
//! **Only Carlito Regular is vendored here** (a second copy of the exact
//! file `xenon_core::fonts::CARLITO_REGULAR` already bundles — crate
//! layering, this crate's own doc comment below explains why) — a
//! metafile's own `LogFont`/`LogFontExDv` weight/italic bits are read
//! ([`super::FontSpec::italic`]) and italic is genuinely applied (the
//! same faux-italic shear [`crate::glyph::glyph_path_at`] already
//! supports); bold is not faked here (no stroke-to-embolden pass, unlike
//! [`crate::render::paint_glyph_run`]'s own real-text path) — a real
//! fixture bold caption still paints, just at regular weight, an honest
//! "recognized but not the requested weight" gap rather than a second
//! faux-bold implementation duplicating that render.rs machinery for a
//! best-effort corner.

use crate::backend::{glyph_sk_path, Rgba8};
use skrifa::charmap::Charmap;
use skrifa::instance::{LocationRef, Size};
use skrifa::metrics::GlyphMetrics;
use skrifa::FontRef;

/// A second, independent copy of the exact same vendored file
/// `xenon_core::fonts::CARLITO_REGULAR` embeds — necessary, not
/// accidental duplication: `xenon-core` sits *above* `xenon-raster` in
/// this workspace's locked crate layering (SPEC-02, this crate's own
/// `lib.rs` doc comment: `xenon-raster -> xenon-layout` only), so this
/// crate cannot import `xenon-core`'s own font constant without an
/// illegal back-edge. Same font, same license (`assets/fonts/carlito/
/// OFL.txt`, copied alongside it), same upstream source — just present a
/// second time so each crate that needs bundled-font bytes can stay
/// self-contained within the layering the rest of this workspace already
/// enforces.
const CARLITO_REGULAR: &[u8] = include_bytes!("../../assets/fonts/carlito/Carlito-Regular.ttf");

/// Fallback advance, in already-scaled px, used only for a codepoint the
/// bundled font's own `cmap` has no glyph for at all (`Charmap::map`
/// returns `None`) — keeps the pen advancing roughly plausibly rather
/// than stacking every subsequent character on top of the missing one.
/// Half the em size is the conventional "roughly one narrow character
/// wide" placeholder advance real text layouts use for a `.notdef`-style
/// gap.
fn fallback_advance_px(ppem: f32) -> f32 {
    ppem * 0.5
}

/// Paint `text` onto `canvas`, one real glyph outline per character, left
/// to right starting at `(x, y_baseline)` (both already-mapped device
/// px — this function has no logical-unit/window-mapping knowledge of
/// its own, same "canvas takes fully resolved device geometry" posture
/// [`super::Canvas`]'s own doc comment states for every other paint op).
/// `ppem` is the already-resolved device-px font size. A `ppem` that
/// rounds to zero/negative, or an empty string, is a silent no-op — no
/// glyph, but never a panic or a divide-by-zero inside `skrifa`'s own
/// metrics call. A character with no `cmap` entry in the bundled font is
/// skipped (never a fabricated box/placeholder glyph — REL-REQ-5) but
/// still advances the pen ([`fallback_advance_px`]), so the rest of the
/// string stays roughly correctly positioned.
pub(crate) fn draw_text(
    canvas: &mut super::Canvas,
    text: &str,
    x: f32,
    y_baseline: f32,
    ppem: f32,
    color: Rgba8,
    italic: bool,
) {
    if !(ppem > 0.0) || text.is_empty() {
        return;
    }
    let Ok(font) = FontRef::new(CARLITO_REGULAR) else {
        return;
    };
    let charmap = Charmap::new(&font);
    let metrics = GlyphMetrics::new(&font, Size::new(ppem), LocationRef::default());
    let mut pen_x = x;
    for ch in text.chars() {
        let Some(glyph_id) = charmap.map(ch) else {
            pen_x += fallback_advance_px(ppem);
            continue;
        };
        let gid16 = u16::try_from(glyph_id.to_u32()).unwrap_or(0);
        if let Some(path) = crate::glyph::glyph_path_at(CARLITO_REGULAR, gid16, ppem, pen_x, y_baseline, italic)
        {
            if let Some(sk_path) = glyph_sk_path(&path) {
                let mut paint = tiny_skia::Paint::default();
                paint.set_color_rgba8(color.r, color.g, color.b, color.a);
                paint.anti_alias = true;
                canvas.fill_path_raw(&sk_path, &paint);
            }
        }
        let advance = metrics
            .advance_width(glyph_id)
            .filter(|a| *a > 0.0)
            .unwrap_or_else(|| fallback_advance_px(ppem));
        pen_x += advance;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn draw_text_paints_visible_pixels_for_a_plain_ascii_word() {
        let mut canvas = super::super::Canvas::new(64, 32).unwrap();
        draw_text(
            &mut canvas,
            "Hi",
            2.0,
            24.0,
            20.0,
            Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            false,
        );
        let paint = canvas.into_image_paint();
        assert!(
            paint.premultiplied_rgba.iter().any(|&b| b != 0),
            "painting a real word at a real size must leave some non-transparent pixel"
        );
    }

    #[test]
    fn draw_text_is_a_no_op_for_empty_string_or_non_positive_ppem() {
        let mut canvas = super::super::Canvas::new(16, 16).unwrap();
        draw_text(&mut canvas, "", 0.0, 8.0, 10.0, Rgba8::WHITE, false);
        draw_text(&mut canvas, "x", 0.0, 8.0, 0.0, Rgba8::WHITE, false);
        draw_text(&mut canvas, "x", 0.0, 8.0, -5.0, Rgba8::WHITE, false);
        let paint = canvas.into_image_paint();
        assert!(paint.premultiplied_rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn draw_text_skips_an_unmapped_codepoint_but_keeps_advancing() {
        // U+FFFF is guaranteed unassigned/never mapped by any real cmap;
        // the following real ASCII character must still paint.
        let mut canvas = super::super::Canvas::new(64, 32).unwrap();
        draw_text(
            &mut canvas,
            "\u{FFFF}I",
            2.0,
            24.0,
            20.0,
            Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            false,
        );
        let paint = canvas.into_image_paint();
        assert!(paint.premultiplied_rgba.iter().any(|&b| b != 0));
    }
}
