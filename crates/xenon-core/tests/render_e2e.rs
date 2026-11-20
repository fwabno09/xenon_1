//! End-to-end tests for this iteration's rendering-pipeline vertical
//! slice (item 4/5 of the iteration brief): real `.pptx` bytes -> resolved
//! geometry -> an actual PNG on disk, checked programmatically (dimensions,
//! resolved shape count/positions, non-blank-pixel bounding boxes) since a
//! human eyeballing images isn't available here — plus the RN-INV-1
//! determinism pin (same input renders byte-identical PNG bytes).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{
    render_all_slides, render_slide_by_index, render_slide_jpeg_with_theme, render_slide_png,
    render_slide_png_with_chain, render_slide_png_with_theme, resolve_slide_scene,
    resolve_slide_scene_with_chain, resolve_slide_scene_with_theme, slide_part_names,
    CliRenderError,
};
use xenon_core::text::{resolve_slide_paragraph_bullets, resolve_slide_run_styles};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::BulletKind;
use xenon_opc::container::OpcLimits;
use xenon_raster::backend::{GlyphRunPaint, GradientPathKind};
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(repo_root().join("corpus").join("00_smoke").join(name))
        .unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

/// Reads a real-world fixture from a named subdirectory of `Test_Examples/`
/// (e.g. `"pptx"`, `"google_slides"`) -- or, if the file isn't present on
/// this machine, prints a clear `SKIPPED:` reason and returns `None`
/// instead of panicking.
///
/// `Test_Examples/` is an ad hoc, untracked, NOT-rights-cleared local
/// corpus (see `Test_Examples/README.md`): real-world files pulled from
/// other projects' test suites for manual/local verification, explicitly
/// kept out of git because their redistribution rights were never cleared
/// for this project's own repo -- unlike `corpus/00_smoke/`, which is the
/// formal, synthetic, Apache-2.0, manifest-tracked fixture set (D19).
/// Committing `Test_Examples/` would be a licensing regression, so a
/// fresh `git clone` (and CI) never has it -- tests that depend on one of
/// its files must degrade to a graceful, loudly-announced skip rather
/// than fail the whole suite, so the test suite is hermetic: green (with
/// some tests legitimately skipped) on a fresh checkout, and fully
/// exercised (nothing skipped) on a developer machine that has the folder
/// populated locally.
///
/// `Test_Examples/` is not a single flat directory -- it has real
/// subdirectory structure (`pptx/`, `google_slides/`, plus non-.pptx
/// `keynote/` and `legacy_ppt/` corpora out of scope for this engine).
/// A helper that only ever looked in one subdirectory while silently
/// treating "file not found at this hardcoded path" the same as "fixture
/// not present on this machine" would make a test pass by never truly
/// running its assertions even on a machine that *does* have the file --
/// just in a different subdirectory. `subdir` makes the search location
/// an explicit, visible parameter instead of a baked-in assumption.
fn test_examples_file_or_skip(subdir: &str, name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join(subdir).join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/{subdir}/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md; \
             this test only runs on a machine that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

/// `Test_Examples/pptx/{name}` -- the LibreOffice/POI/python-pptx-sourced
/// real-world corpus (see `Test_Examples/README.md`).
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    test_examples_file_or_skip("pptx", name)
}

/// `Test_Examples/google_slides/{name}` -- the Google-Slides-exported
/// corpus (see `Test_Examples/README.md`), a *different* subdirectory
/// from `pptx/`: a fixture name that lives only here must not be looked
/// up via `test_examples_pptx_or_skip`, which would always report it
/// absent and silently skip, even on a machine where the file is present.
fn test_examples_google_slides_or_skip(name: &str) -> Option<Vec<u8>> {
    test_examples_file_or_skip("google_slides", name)
}

fn open_package(bytes: &[u8]) -> Package {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens")
}

/// Lift `part_name` (already known shape-bearing, e.g. from
/// [`slide_part_names`]) all the way to a bare
/// [`xenon_model::tree::ShapeTree`] -- the same open/xml/lift_part
/// sequence `xenon_core::render`'s own private `try_lift_named_part`
/// uses internally, exposed here as a small test-only helper so a test
/// can call a `ShapeTree`-level function directly
/// (`xenon_core::text::resolve_slide_run_styles`) instead of only ever
/// reaching it indirectly through a full `resolve_slide_scene_with_theme`
/// call.
fn lift_part_tree(bytes: &[u8], part_name: &str) -> xenon_model::tree::ShapeTree {
    let package = open_package(bytes);
    let xml_limits = XmlLimits::default();
    let part = package.part(part_name).expect("part exists");
    let tree = part.xml(&xml_limits).expect("valid xml");
    let mut diags = Vec::new();
    lift_part(tree, part_name, &mut diags)
        .expect("lifts without an internal-invariant error")
        .expect("shape-bearing part")
        .tree
}

/// Decode PNG bytes to `(width, height, rgba8_pixels)` — the harness's
/// only use of a PNG *decoder* in this whole iteration (engine code never
/// decodes; this is test-side verification of engine-produced bytes,
/// reusing the already-intake-approved `png` crate xenon-raster depends on
/// for encoding).
fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let width = info.width;
    let height = info.height;
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

fn all_pixels_white(pixels: &[u8]) -> bool {
    pixels.chunks_exact(4).all(|p| p == [255, 255, 255, 255])
}

/// Axis-aligned bounding box of every non-white pixel, or `None` if the
/// canvas is entirely blank.
fn non_white_bbox(width: u32, height: u32, pixels: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;
    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) * 4) as usize;
            if pixels[i..i + 4] != [255, 255, 255, 255] {
                found = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    found.then_some((min_x, min_y, max_x, max_y))
}

/// Mirrors `xenon_core::render::reshape_glyphs`'s own real production
/// logic exactly (that function is private, so this test file's own
/// manual `(shape_id, paragraph_index, run_index)` joins below re-derive
/// it by hand, same as every other field they reconstruct) --
/// `text_run_to_glyph_run`'s own doc comment has the full "why": a real
/// bold/italic run's `ResolvedTextRun::glyphs_emu` is shaped against
/// `CARLITO_REGULAR` unconditionally (bold/italic isn't even resolved yet
/// at that pass), so production re-shapes `run.text` against the run's
/// own selected weight whenever `bold || italic`. Without this, a manual
/// reconstruction that reused `run.glyphs_emu.clone()` unconditionally
/// would diverge from the real production bytes for every bold/italic
/// run -- exactly the "reproduces render_slide_png_with_theme's own bytes
/// exactly" cross-check every real-file test below depends on.
fn reshape_glyphs_for_test(
    text: &str,
    sz_centipt: i32,
    font_bytes: &[u8],
) -> Option<Vec<xenon_layout::shape::ShapedGlyphEmu>> {
    use xenon_layout::shape::Shaper;
    let (upem, _glyph_count) = xenon_raster::glyph::font_summary(font_bytes)?;
    let shaped = xenon_layout::shape::RustybuzzShaper.shape(font_bytes, text)?;
    Some(
        shaped
            .glyphs
            .iter()
            .map(|g| g.to_emu(i64::from(sz_centipt), upem))
            .collect(),
    )
}

/// Mirrors `xenon_core::render::apply_paragraph_alignment` (private to
/// that crate) exactly -- same "re-derive a private production algorithm
/// by hand because there is no public seam for it" posture
/// [`reshape_glyphs_for_test`] above already established. `entries` is
/// every [`GlyphRunPaint`] that will share one final `line_index`; this
/// sums their own glyph advances (already-shaped EMU) into one line
/// width, then sets every entry's own `line_start_offset_emu` from
/// `align`/`shape_width_emu` the identical way production does, and (for
/// `Justify`/`JustifyLow`/`Distribute`/`ThaiDistribute`, when
/// `is_last_line` is `false`) widens stretchable glyphs in place via
/// [`justify_line_for_test`] the identical way production's own
/// `justify_line` does.
fn apply_paragraph_alignment_for_test(
    entries: &mut [(ObjectId, GlyphRunPaint)],
    align: xenon_model::tree::AlignKind,
    shape_width_emu: Option<i64>,
    is_last_line: bool,
    insets: xenon_core::text::TextInsets,
) {
    use xenon_model::tree::AlignKind;
    for (_, g) in entries.iter_mut() {
        g.line_start_offset_emu = insets.l;
    }
    let Some(shape_width_emu) = shape_width_emu else {
        return;
    };
    let content_width_emu = shape_width_emu - insets.l - insets.r;
    let line_width_emu: i64 = entries
        .iter()
        .map(|(_, g)| g.glyphs.iter().map(|glyph| glyph.x_advance).sum::<i64>())
        .sum();
    match align {
        AlignKind::Center => {
            let offset = insets.l
                + xenon_layout::math::round_emu(i128::from(content_width_emu - line_width_emu), 2);
            for (_, g) in entries.iter_mut() {
                g.line_start_offset_emu = offset;
            }
        }
        AlignKind::Right => {
            let offset = insets.l + content_width_emu - line_width_emu;
            for (_, g) in entries.iter_mut() {
                g.line_start_offset_emu = offset;
            }
        }
        AlignKind::Left => {}
        AlignKind::Justify
        | AlignKind::JustifyLow
        | AlignKind::Distribute
        | AlignKind::ThaiDistribute => {
            if !is_last_line {
                justify_line_for_test(entries, shape_width_emu - line_width_emu);
            }
        }
    }
}

/// Mirrors `xenon_core::render::justify_line` (private to that crate)
/// exactly -- same posture as [`apply_paragraph_alignment_for_test`]
/// above.
fn justify_line_for_test(entries: &mut [(ObjectId, GlyphRunPaint)], deficit_emu: i64) {
    if deficit_emu <= 0 {
        return;
    }
    let mut positions: Vec<(usize, usize, bool)> = Vec::new();
    for (entry_idx, (_, g)) in entries.iter().enumerate() {
        let space_id = g.font_bytes.and_then(space_glyph_id_for_test);
        for (glyph_idx, glyph) in g.glyphs.iter().enumerate() {
            positions.push((entry_idx, glyph_idx, space_id == Some(glyph.glyph_id)));
        }
    }
    let Some(last_visible) = positions.iter().rposition(|&(_, _, is_space)| !is_space) else {
        return;
    };
    let gap_positions: Vec<(usize, usize)> = positions[..last_visible]
        .iter()
        .filter(|&&(_, _, is_space)| is_space)
        .map(|&(e, g, _)| (e, g))
        .collect();
    if gap_positions.is_empty() {
        return;
    }
    let deltas = xenon_layout::fill::justify_deltas(gap_positions.len(), deficit_emu);
    for ((entry_idx, glyph_idx), delta) in gap_positions.into_iter().zip(deltas) {
        entries[entry_idx].1.glyphs[glyph_idx].x_advance += delta;
    }
}

/// Mirrors `xenon_core::render::space_glyph_id` (private to that crate)
/// exactly -- same posture as [`apply_paragraph_alignment_for_test`]
/// above.
fn space_glyph_id_for_test(font_bytes: &[u8]) -> Option<u32> {
    use xenon_layout::shape::Shaper;
    let shaped = xenon_layout::shape::RustybuzzShaper.shape(font_bytes, " ")?;
    match shaped.glyphs.as_slice() {
        [glyph] => Some(glyph.glyph_id),
        _ => None,
    }
}

/// Mirrors `xenon_core::render::wrap_single_run_paragraph` (private to
/// that crate, wired in for LR-A3 steps 5-6's first slice: wrap single-
/// run, left-aligned paragraphs that overflow their own shape's resolved
/// width) so this file's own hand-rolled `glyph_runs_with`-style
/// reconstructions can reproduce real production's wrapping decision
/// too -- same "re-derive a private production algorithm by hand because
/// there is no public seam for it" posture [`reshape_glyphs_for_test`]
/// above already established for the bold/italic re-shape step. `None`
/// on every "don't wrap, fall back to the existing single-line path"
/// case the private original documents (already fits, the shape's own
/// width isn't in `scene.shapes` at all, or the fill pass only ever
/// produced one line); `Some(lines)` (2 or more entries, each with
/// `line_index: 0` -- the caller owns the running per-shape counter)
/// only when wrapping actually happened.
#[allow(clippy::too_many_arguments)] // test-only mirror of a private fn; explodes ResolvedTextRun's own fields plus the italic override so callers can force it
fn wrap_single_run_paragraph_for_test(
    shape_id: ObjectId,
    text: &str,
    sz_centipt: i32,
    unwrapped_glyphs_emu: &[xenon_layout::shape::ShapedGlyphEmu],
    bold: bool,
    italic: bool,
    underline: xenon_raster::backend::TextDecoration,
    strike: xenon_raster::backend::TextDecoration,
    baseline_shift_pct1000: i32,
    color: xenon_raster::backend::Rgba8,
    family: xenon_core::fonts::FontFamily,
    typeface: Option<&str>,
    scene: &xenon_layout::scene::ResolvedScene,
) -> Option<Vec<(ObjectId, GlyphRunPaint)>> {
    use xenon_layout::shape::Shaper;
    let unwrapped_width_emu: i64 = unwrapped_glyphs_emu.iter().map(|g| g.x_advance).sum();
    let shape_width_emu = scene.shapes.iter().find(|s| s.id == shape_id)?.local_ext.0;
    if unwrapped_width_emu <= shape_width_emu {
        return None;
    }
    let font_bytes = run_font_bytes_for_test(typeface, family, bold, italic);
    let (upem, _glyph_count) = xenon_raster::glyph::font_summary(font_bytes)?;
    let segmentation = xenon_layout::segment::segment_text(text, None);
    let tokens = xenon_layout::fill::measure_segmentation(text, &segmentation, |s| {
        xenon_layout::shape::RustybuzzShaper
            .shape(font_bytes, s)
            .map(|shaped| {
                shaped
                    .glyphs
                    .iter()
                    .map(|g| g.to_emu(i64::from(sz_centipt), upem).x_advance)
                    .sum()
            })
            .unwrap_or(0)
    });
    if tokens.is_empty() {
        return None;
    }
    let lines = xenon_layout::fill::greedy_fill_lines(&tokens, shape_width_emu);
    if lines.len() <= 1 {
        return None;
    }
    let mut out = Vec::with_capacity(lines.len());
    for line in &lines {
        let start = tokens[line.first].range.start;
        let end = tokens[line.last].range.end;
        let glyphs = reshape_glyphs_for_test(&text[start..end], sz_centipt, font_bytes)?;
        out.push((
            shape_id,
            GlyphRunPaint {
                width_scale_pct1000: 100_000,
                glyph_zones: None,
                italic_correction: None,
                outline_fit: None,
                text_top_emu: 0,
                line_index: 0, // overwritten by every caller
                sz_centipt,
                color,
                bold,
                italic,
                font_bytes: Some(font_bytes),
                underline,
                strike,
                baseline_shift_pct1000,
                line_start_offset_emu: 0,
                line_top_offset_emu: 0,
                baseline_from_line_index: None,
                glyphs,
                reflection: None,
                text_gradient: None,
                shadow: None,
                highlight: None,
                symbol_bullet: None,
                warp: None,
                text_image: None,
                unhinted_synthetic_bold: false,
            },
        ));
    }
    Some(out)
}

/// One resolved run's own already-resolved style/text/color bundle,
/// bundled for [`wrap_multi_run_paragraph_for_test`] below -- the several
/// per-run fields that function's own production sibling reads off
/// `ResolvedTextRun`/`ResolvedRunStyle` directly, gathered here since this
/// test file's own manual join already computed them per run before this
/// struct existed.
struct MultiRunTestInput {
    text: String,
    sz_centipt: i32,
    bold: bool,
    italic: bool,
    underline: xenon_raster::backend::TextDecoration,
    strike: xenon_raster::backend::TextDecoration,
    baseline_shift_pct1000: i32,
    color: xenon_raster::backend::Rgba8,
    /// This run's own resolved bundled-family axis
    /// ([`xenon_core::text::ResolvedRunStyle::family`]) -- orthogonal to
    /// `bold`/`italic`'s own *weight* axis (see that field's own doc
    /// comment): picks *which* of Carlito/Tinos/Cousine/Caladea, not
    /// which of that one family's four weight files. Reading `bold`/
    /// `italic` alone and always selecting via [`xenon_core::fonts::
    /// carlito_face`] -- this struct's own original shape, before this
    /// field existed -- silently repaints any run whose resolved family
    /// isn't Carlito (a real `a:latin typeface` naming e.g. "Times New
    /// Roman"/"Courier New"/"Cambria", or a theme font-scheme slot
    /// resolving to one) in the wrong typeface entirely: real, visibly
    /// wrong glyph outlines, not a subtle metric drift.
    family: xenon_core::fonts::FontFamily,
    /// This run's own resolved typeface **name** before bundled-family
    /// substitution ([`xenon_core::text::ResolvedRunStyle::typeface`]) --
    /// kept alongside `family` for the same reason that field's own doc
    /// comment gives: the opt-in host-font tier
    /// ([`xenon_core::fonts::host_face`]) needs the exact unsubstituted
    /// name, which `family` alone cannot reconstruct.
    typeface: Option<String>,
    /// `ResolvedTextRun::glyphs_emu` (always `CARLITO_REGULAR`-shaped) --
    /// kept so the `None` (no wrap) fallback can reuse it exactly the way
    /// `text_run_to_glyph_run` itself does for a non-bold/italic run.
    glyphs_emu: Vec<xenon_layout::shape::ShapedGlyphEmu>,
}

/// Mirrors `xenon_core::render::run_font_bytes` (private to that crate)
/// exactly -- the run's own real font bytes: the real installed face
/// naming exactly this run's own resolved typeface when the **opt-in**
/// host tier is active ([`xenon_core::fonts::host_face`]), else this
/// engine's bundled metric-compatible substitute ([`xenon_core::fonts::
/// resolve_face`]), which is also always the answer in an ordinary test
/// run, since `host_face` returns `None` unless `XENON_HOST_FONTS` is
/// set. Every `carlito_face(bold, italic)` call this file's own `_for_
/// test` helpers made before this function existed was silently assuming
/// `family == FontFamily::Carlito` always -- true often enough not to be
/// caught immediately, false for any run whose own `a:latin`/theme-font-
/// scheme-slot resolves to a different bundled family.
fn run_font_bytes_for_test(
    typeface: Option<&str>,
    family: xenon_core::fonts::FontFamily,
    bold: bool,
    italic: bool,
) -> &'static [u8] {
    typeface
        .and_then(|name| xenon_core::fonts::host_face(name, bold, italic))
        .unwrap_or_else(|| xenon_core::fonts::resolve_face(family, bold, italic))
}

/// Mirrors `xenon_core::render::wrap_multi_run_paragraph` (private to that
/// crate, LR-A3 steps 5-6 extended to multi-run paragraphs) -- same
/// "re-derive a private production algorithm by hand because there is no
/// public seam for it" posture [`wrap_single_run_paragraph_for_test`]
/// above already established, extended to the multi-run case. `None` on
/// every fallback case the private original documents (already fits; no
/// tokens; the fill pass only ever produced one line; a selected weight
/// fails to parse); `Some(lines)` (2 or more, each a `Vec` of one or more
/// entries sharing one line, `line_index: 0` -- the caller owns the
/// running per-shape counter) only when wrapping actually happened.
fn wrap_multi_run_paragraph_for_test(
    shape_id: ObjectId,
    runs: &[MultiRunTestInput],
    scene: &xenon_layout::scene::ResolvedScene,
) -> Option<Vec<Vec<(ObjectId, GlyphRunPaint)>>> {
    use xenon_layout::shape::Shaper;
    let shape_width_emu = scene.shapes.iter().find(|s| s.id == shape_id)?.local_ext.0;

    let mut font_bytes_upem = Vec::with_capacity(runs.len());
    for r in runs {
        let font_bytes =
            run_font_bytes_for_test(r.typeface.as_deref(), r.family, r.bold, r.italic);
        let (upem, _glyph_count) = xenon_raster::glyph::font_summary(font_bytes)?;
        font_bytes_upem.push((font_bytes, upem));
    }

    let measure_one = |text: &str, sz_centipt: i32, font_bytes: &[u8], upem: u16| -> i64 {
        xenon_layout::shape::RustybuzzShaper
            .shape(font_bytes, text)
            .map(|shaped| {
                shaped
                    .glyphs
                    .iter()
                    .map(|g| g.to_emu(i64::from(sz_centipt), upem).x_advance)
                    .sum()
            })
            .unwrap_or(0)
    };

    let unwrapped_width_emu: i64 = runs
        .iter()
        .zip(&font_bytes_upem)
        .map(|(r, &(font_bytes, upem))| measure_one(&r.text, r.sz_centipt, font_bytes, upem))
        .sum();
    if unwrapped_width_emu <= shape_width_emu {
        return None;
    }

    let mut run_bounds = Vec::with_capacity(runs.len());
    let mut para_text = String::new();
    for r in runs {
        let start = para_text.len();
        para_text.push_str(&r.text);
        run_bounds.push(start..para_text.len());
    }

    let segmentation = xenon_layout::segment::segment_text(&para_text, None);
    let measure_range = |range: std::ops::Range<usize>| -> i64 {
        let mut total = 0i64;
        for (k, bounds) in run_bounds.iter().enumerate() {
            let start = range.start.max(bounds.start);
            let end = range.end.min(bounds.end);
            if start < end {
                let (font_bytes, upem) = font_bytes_upem[k];
                total += measure_one(&para_text[start..end], runs[k].sz_centipt, font_bytes, upem);
            }
        }
        total
    };
    // Mirrors production's own `measure_paragraph_tokens`: a token's own
    // trailing whitespace is measured separately so the fill can hang it
    // past the line edge rather than charge it against the width.
    let widths = |range: std::ops::Range<usize>| -> (i64, i64) {
        let full = measure_range(range.clone());
        let trimmed = para_text[range.clone()].trim_end();
        if trimmed.len() == range.end - range.start {
            (full, 0)
        } else {
            (
                full,
                full - measure_range(range.start..range.start + trimmed.len()),
            )
        }
    };
    let mut tokens = Vec::new();
    for run_breaks in &segmentation.runs {
        let mut start = run_breaks.run.range.start;
        for b in &run_breaks.breaks {
            let range = start..b.offset;
            let (advance_emu, trailing_emu) = widths(range.clone());
            tokens.push(xenon_layout::fill::MeasuredToken {
                advance_emu,
                trailing_emu,
                range,
                script: run_breaks.run.script,
                level: run_breaks.run.level,
                break_after: Some(b.kind),
            });
            start = b.offset;
        }
        if start < run_breaks.run.range.end {
            let range = start..run_breaks.run.range.end;
            let (advance_emu, trailing_emu) = widths(range.clone());
            tokens.push(xenon_layout::fill::MeasuredToken {
                advance_emu,
                trailing_emu,
                range,
                script: run_breaks.run.script,
                level: run_breaks.run.level,
                break_after: None,
            });
        }
    }
    if tokens.is_empty() {
        return None;
    }
    let lines = xenon_layout::fill::greedy_fill_lines(&tokens, shape_width_emu);
    if lines.len() <= 1 {
        return None;
    }

    let mut out = Vec::with_capacity(lines.len());
    for line in &lines {
        let line_start = tokens[line.first].range.start;
        let line_end = tokens[line.last].range.end;
        let mut entries = Vec::new();
        for (k, bounds) in run_bounds.iter().enumerate() {
            let start = line_start.max(bounds.start);
            let end = line_end.min(bounds.end);
            if start >= end {
                continue;
            }
            let r = &runs[k];
            let (font_bytes, _) = font_bytes_upem[k];
            let glyphs = reshape_glyphs_for_test(&para_text[start..end], r.sz_centipt, font_bytes)?;
            entries.push((
                shape_id,
                GlyphRunPaint {
                    width_scale_pct1000: 100_000,
                    glyph_zones: None,
                    italic_correction: None,
                    outline_fit: None,
                    text_top_emu: 0,
                    line_index: 0, // overwritten by every caller
                    sz_centipt: r.sz_centipt,
                    color: r.color,
                    bold: r.bold,
                    italic: r.italic,
                    font_bytes: Some(font_bytes),
                    underline: r.underline,
                    strike: r.strike,
                    baseline_shift_pct1000: r.baseline_shift_pct1000,
                    line_start_offset_emu: 0,
                    line_top_offset_emu: 0,
                    baseline_from_line_index: None,
                    glyphs,
                    reflection: None,
                    text_gradient: None,
                    shadow: None,
                    highlight: None,
                    symbol_bullet: None,
                    warp: None,
                    text_image: None,
                    unhinted_synthetic_bold: false,
                },
            ));
        }
        out.push(entries);
    }
    Some(out)
}

/// Mirrors `xenon_core::render::table_cell_paint_additions` (private to
/// that crate) exactly -- same "re-derive a private production algorithm
/// by hand because there is no public seam for it" posture every other
/// `_for_test` helper above already established. Only called by tests
/// whose fixture's slide carries a real `a:tbl`/SmartArt diagram alongside
/// whatever text/style feature the test itself targets: `resolve_slide_
/// scene_with_theme` (what every real-file test in this file calls)
/// resolves `SlideSceneWithFills::tables`/`diagrams` as raw data, but the
/// *synthetic per-cell/per-dsp-shape paint parameters* (brand-new
/// `ResolvedShape`s + parallel fill/stroke/kind/glyph-run entries) are
/// only ever produced by this function and its sibling
/// [`diagram_paint_additions_for_test`], both otherwise reachable only
/// through the private `resolve_slide_render_inputs` -- so a manual
/// reconstruction that never called this would silently omit real,
/// legitimately-painted content whenever a fixture happens to carry a
/// table, diverging from `render_slide_png_with_theme`'s own real bytes
/// for a reason having nothing to do with what the test actually targets.
fn table_cell_paint_additions_for_test(
    tables: &[(ObjectId, xenon_core::table::RawTable)],
    scene: &xenon_layout::scene::ResolvedScene,
) -> (
    Vec<xenon_layout::scene::ResolvedShape>,
    Vec<(ObjectId, xenon_raster::backend::Rgba8)>,
    Vec<(ObjectId, GlyphRunPaint)>,
) {
    let mut shapes = Vec::new();
    let mut strokes = Vec::new();
    let mut glyph_runs = Vec::new();

    for (frame_id, table) in tables {
        let Some(frame_shape) = scene.shapes.iter().find(|s| s.id == *frame_id) else {
            continue;
        };
        let (origin_x, origin_y, _, _) = frame_shape.device_aabb();

        let mut col_x = Vec::with_capacity(table.col_widths_emu.len() + 1);
        col_x.push(origin_x);
        for w in &table.col_widths_emu {
            let prev = *col_x.last().unwrap_or(&origin_x);
            col_x.push(prev.saturating_add(*w));
        }

        let mut row_y = Vec::with_capacity(table.rows.len() + 1);
        row_y.push(origin_y);
        for row in &table.rows {
            let prev = *row_y.last().unwrap_or(&origin_y);
            row_y.push(prev.saturating_add(row.height_emu));
        }

        for (row_idx, row) in table.rows.iter().enumerate() {
            let col_count = table.col_widths_emu.len().min(row.cells.len());
            for (col_idx, cell) in row.cells.iter().take(col_count).enumerate() {
                let x0 = col_x[col_idx];
                let x1 = col_x[col_idx + 1];
                let y0 = row_y[row_idx];
                let y1 = row_y[row_idx + 1];
                let cell_id = frame_id.child_key(&format!(":tr{row_idx}:tc{col_idx}"));

                shapes.push(xenon_layout::scene::ResolvedShape {
                    id: cell_id,
                    transform: xenon_layout::affine::Affine2Fx::IDENTITY,
                    local_off: (x0, y0),
                    local_ext: (x1 - x0, y1 - y0),
                    rot_60kdeg: 0,
                    flip_h: false,
                    flip_v: false,
                });
                strokes.push((cell_id, xenon_raster::backend::Rgba8::BLACK));

                for (para_idx, paragraph) in cell.paragraphs.iter().enumerate() {
                    let line_index = u32::try_from(para_idx).unwrap_or(u32::MAX);
                    for run in &paragraph.runs {
                        let sz_centipt =
                            run.sz_centipt.unwrap_or(xenon_core::text::DEFAULT_SZ_CENTIPT);
                        let glyphs = reshape_glyphs_for_test(
                            &run.text,
                            sz_centipt,
                            xenon_core::fonts::CARLITO_REGULAR,
                        )
                        .unwrap_or_default();
                        let line_top_offset_emu = xenon_core::text::shape_line_top_offset_emu(
                            xenon_core::text::TextInsets::default(),
                            sz_centipt,
                            Some(xenon_core::fonts::CARLITO_REGULAR),
                        );
                        glyph_runs.push((
                            cell_id,
                            GlyphRunPaint {
                                width_scale_pct1000: 100_000,
                                glyph_zones: None,
                                italic_correction: None,
                                outline_fit: None,
                                text_top_emu: 0,
                                line_index,
                                sz_centipt,
                                color: xenon_raster::backend::Rgba8::BLACK,
                                bold: false,
                                italic: false,
                                font_bytes: None,
                                underline: xenon_raster::backend::TextDecoration::None,
                                strike: xenon_raster::backend::TextDecoration::None,
                                baseline_shift_pct1000: 0,
                                line_start_offset_emu: xenon_core::text::DEFAULT_INSET_L_EMU,
                                line_top_offset_emu,
                                baseline_from_line_index: None,
                                glyphs,
                                reflection: None,
                                text_gradient: None,
                                shadow: None,
                                highlight: None,
                                symbol_bullet: None,
                                warp: None,
                                text_image: None,
                                unhinted_synthetic_bold: false,
                            },
                        ));
                    }
                }
            }
        }
    }

    (shapes, strokes, glyph_runs)
}

/// Mirrors `xenon_core::render::diagram_paint_additions` (private to that
/// crate) -- [`table_cell_paint_additions_for_test`]'s own doc comment
/// has the full "why this needs to exist at all" account; this is its
/// SmartArt-diagram sibling, applied to a diagram's own pre-laid-out
/// `dsp:sp` shapes instead of a table's derived cell grid.
///
/// **Boxes and fills only.** Production's text half
/// (`diagram_shape_glyph_runs`) is deliberately not reproduced -- see the
/// assert inside for why, and for the guarantee that no caller can reach
/// the divergence without failing loudly.
fn diagram_paint_additions_for_test(
    diagrams: &[(ObjectId, Vec<xenon_core::diagram::ResolvedDiagramShape>)],
    scene: &xenon_layout::scene::ResolvedScene,
) -> (
    Vec<xenon_layout::scene::ResolvedShape>,
    Vec<(ObjectId, xenon_raster::backend::Rgba8)>,
    Vec<(ObjectId, xenon_raster::backend::Rgba8)>,
    Vec<(ObjectId, xenon_raster::scene::PathKind)>,
    Vec<(ObjectId, GlyphRunPaint)>,
    Vec<(ObjectId, Vec<u8>, xenon_raster::backend::ImageCrop)>,
) {
    let mut shapes = Vec::new();
    let mut fills = Vec::new();
    let mut strokes = Vec::new();
    let mut kinds = Vec::new();
    let mut glyph_runs = Vec::new();
    let mut images = Vec::new();

    let to_rgba8 = |c: xenon_layout::color::ResolvedColor| xenon_raster::backend::Rgba8 {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    };

    for (frame_id, dsp_shapes) in diagrams {
        let Some(frame_shape) = scene.shapes.iter().find(|s| s.id == *frame_id) else {
            continue;
        };
        let (origin_x, origin_y, _, _) = frame_shape.device_aabb();

        for (i, dsp) in dsp_shapes.iter().enumerate() {
            let id = frame_id.child_key(&format!(":dsp{i}"));
            shapes.push(xenon_layout::scene::ResolvedShape {
                id,
                transform: xenon_layout::affine::Affine2Fx::IDENTITY,
                local_off: (
                    origin_x.saturating_add(dsp.off_emu.0),
                    origin_y.saturating_add(dsp.off_emu.1),
                ),
                local_ext: dsp.ext_emu,
                rot_60kdeg: 0,
                flip_h: false,
                flip_v: false,
            });
            if let Some(fill) = dsp.fill {
                fills.push((id, to_rgba8(fill)));
            }
            // Mirrors production's own `a:blipFill` -> `images` entry
            // (`xenon_core::render::diagram_paint_additions`'s own doc
            // comment) -- see this function's own doc comment for why a
            // manual reconstruction needs to reproduce this too.
            if let Some(bytes) = &dsp.fill_image_bytes {
                images.push((
                    id,
                    bytes.clone(),
                    xenon_raster::backend::ImageCrop {
                        grayscale: dsp.fill_image_grayscale,
                        ..xenon_raster::backend::ImageCrop::NONE
                    },
                ));
            }
            if let Some(line) = dsp.line {
                strokes.push((id, to_rgba8(line)));
            }
            if dsp.kind != xenon_raster::scene::PathKind::Rect {
                kinds.push((id, dsp.kind));
            }

            // **Text is the one half of production this mirror does NOT
            // reproduce.** Placing a diagram label needs the shape's own
            // `dsp:txXfrm` rectangle, its `a:bodyPr@anchor`/insets, each
            // paragraph's own `a:pPr@algn` and its `a:lnSpc`-scaled line
            // box -- `xenon_core::render::diagram_shape_glyph_runs`, and
            // a second hand-maintained copy of that model here would
            // certify only that the copy matches itself. The three tests
            // that call this helper all render decks with no `ppt/
            // diagrams` parts at all, so `diagrams` is empty for every
            // one of them and this branch is unreachable there; the
            // assert makes that a loud failure rather than a silent
            // divergence the moment someone points this helper at a deck
            // that does carry one. Diagram text placement is pinned
            // against PowerPoint's own exports in `diagram_dsp_e2e.rs`
            // and `diagram_layout_e2e.rs` instead.
            assert!(
                dsp.paragraphs.iter().all(|p| p.runs.is_empty()),
                "diagram_paint_additions_for_test does not mirror production's \
                 diagram TEXT placement (xenon_core::render::\
                 diagram_shape_glyph_runs). Every caller so far renders a deck \
                 with no diagram parts; this one carries diagram text, so this \
                 reconstruction would silently disagree with the real renderer."
            );
            let _ = dsp.text_color.map_or(xenon_raster::backend::Rgba8::BLACK, to_rgba8);
        }
    }

    (shapes, fills, strokes, kinds, glyph_runs, images)
}

// ---------------------------------------------------------------------
// Dimension sanity across every 00_smoke fixture (item 4: "actually run
// it, actually look at whether the output PNG's dimensions ... match
// expectations").
// ---------------------------------------------------------------------

#[test]
fn every_00_smoke_fixture_renders_every_slide_at_the_declared_size() {
    // (fixture file, declared sldSz width px, height px) -- all four
    // 00_smoke decks declare 12192000x6858000 EMU (tools/fixture-src/
    // 00_smoke/*/ppt/presentation.xml), i.e. 1280x720 px at scale 1.0.
    for fixture in [
        "minimal.pptx",
        "one-title.pptx",
        "ascii-text.pptx",
        "three-slides.pptx",
    ] {
        let bytes = corpus_pptx(fixture);
        let package = open_package(&bytes);
        let names = slide_part_names(&package);
        assert!(
            !names.is_empty(),
            "{fixture}: expected at least one slide part"
        );
        for name in &names {
            let png_bytes = render_slide_png(&bytes, name)
                .unwrap_or_else(|e| panic!("{fixture} [{name}]: render failed: {e}"));
            assert_eq!(
                &png_bytes[0..8],
                b"\x89PNG\r\n\x1a\n",
                "{fixture} [{name}]: PNG magic"
            );
            let (w, h, _) = decode_png(&png_bytes);
            assert_eq!((w, h), (1280, 720), "{fixture} [{name}]: pixel dimensions");
        }
    }
}

#[test]
fn three_slides_has_exactly_three_slide_parts() {
    let bytes = corpus_pptx("three-slides.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(
        names.len(),
        3,
        "three-slides.pptx should expose 3 slide parts"
    );
}

// ---------------------------------------------------------------------
// Documented-gap fixtures: shapes with no `a:xfrm` resolve to zero
// shapes (LR-INV geometry gap, see xenon_layout::scene's module docs) --
// pinned here so the gap's *behavior* (blank canvas, not a crash or a
// fabricated rect) is a tested fact, not just a comment.
// ---------------------------------------------------------------------

#[test]
fn one_title_via_the_simple_path_still_renders_blank_by_design() {
    // resolve_slide_scene/render_slide_png never look at the layout/master
    // chain (LR-INV-1: pure function of the slide's own shape tree only) --
    // this is the documented, unchanged behavior of the *simple* path, not
    // an unfixed gap: resolve_slide_scene_with_chain (below) is where the
    // fix lives.
    let bytes = corpus_pptx("one-title.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);
    let resolved = resolve_slide_scene(&bytes, &names[0]).expect("resolves");
    assert!(
        resolved.shapes.is_empty(),
        "the title placeholder has no own a:xfrm and the simple path does not inherit"
    );
    let png_bytes = render_slide_png(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (1280, 720));
    assert!(
        all_pixels_white(&pixels),
        "no resolved shapes -> a blank white canvas"
    );
}

/// The chain-aware fix: one-title.pptx's title placeholder has no own
/// `a:xfrm`, but its slideLayout1.xml declares one for the matching
/// `p:ph type="title"` shape (off 914400,457200 ext 10363200,1143000,
/// hand-verified against `tools/fixture-src/00_smoke/one-title/ppt/
/// slideLayouts/slideLayout1.xml`) -- `resolve_slide_scene_with_chain`
/// must inherit exactly that box, and the rendered PNG must be non-blank.
#[test]
fn one_title_via_the_chain_aware_path_inherits_its_layout_placeholder_position() {
    let bytes = corpus_pptx("one-title.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let resolved = resolve_slide_scene_with_chain(&bytes, &names[0]).expect("resolves");
    assert_eq!(
        resolved.shapes.len(),
        1,
        "the title placeholder should now inherit a position from its slideLayout"
    );
    let (min_x, min_y, max_x, max_y) = resolved.shapes[0].device_aabb();
    assert_eq!((min_x, min_y), (914_400, 457_200));
    assert_eq!((max_x - min_x, max_y - min_y), (10_363_200, 1_143_000));

    let png_bytes = render_slide_png_with_chain(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (1280, 720));
    assert!(
        !all_pixels_white(&pixels),
        "the inherited placeholder box should paint a visible outline"
    );
}

#[test]
fn three_slides_are_all_blank_empty_sptrees() {
    let bytes = corpus_pptx("three-slides.pptx");
    let package = open_package(&bytes);
    for name in slide_part_names(&package) {
        let resolved = resolve_slide_scene(&bytes, &name).expect("resolves");
        assert!(
            resolved.shapes.is_empty(),
            "{name}: three-slides' spTrees are empty by fixture design"
        );
        let png_bytes = render_slide_png(&bytes, &name).expect("renders");
        let (_, _, pixels) = decode_png(&png_bytes);
        assert!(
            all_pixels_white(&pixels),
            "{name}: empty spTree -> blank white canvas"
        );
    }
}

// ---------------------------------------------------------------------
// A fixture with a real xfrm-bearing shape: position/size sanity against
// the fixture source's authored numbers (tools/fixture-src/00_smoke/
// ascii-text/ppt/slides/slide1.xml: off(914400,914400) ext(6096000,1143000),
// which is exact-EMU/9525 = (96,96) size (640,120)).
// ---------------------------------------------------------------------

#[test]
fn ascii_text_resolves_its_one_textbox_at_the_authored_position() {
    let bytes = corpus_pptx("ascii-text.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);
    let resolved = resolve_slide_scene(&bytes, &names[0]).expect("resolves");
    assert_eq!(
        resolved.shapes.len(),
        1,
        "exactly one xfrm-bearing shape on this slide"
    );
    let (min_x, min_y, max_x, max_y) = resolved.shapes[0].device_aabb();
    assert_eq!((min_x, min_y), (914_400, 914_400));
    assert_eq!((max_x - min_x, max_y - min_y), (6_096_000, 1_143_000));

    let png_bytes = render_slide_png(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let (bx0, by0, bx1, by1) = non_white_bbox(w, h, &pixels).expect("stroked outline is non-white");
    // Expected device rect (round_emu(emu, 9525)): x=96, y=96, w=640, h=120
    // -> right/bottom edge at 736/216. A 1px hairline stroke straddles the
    // path edge under AA, so allow a small tolerance rather than pin an
    // exact AA coverage profile (that pin belongs to a dedicated raster
    // golden test, not this cross-subsystem wiring test).
    assert!(
        (bx0 as i64 - 96).abs() <= 2,
        "left edge near x=96, got {bx0}"
    );
    assert!(
        (by0 as i64 - 96).abs() <= 2,
        "top edge near y=96, got {by0}"
    );
    assert!(
        (bx1 as i64 - 736).abs() <= 2,
        "right edge near x=736, got {bx1}"
    );
    assert!(
        (by1 as i64 - 216).abs() <= 2,
        "bottom edge near y=216, got {by1}"
    );
}

// ---------------------------------------------------------------------
// A real-world fixture (Test_Examples/pptx, not a synthetic 00_smoke
// deck): python-pptx_test_slides.pptx, one slide, 4:3 (9144000x6858000 EMU
// = 960x720 px). Its slide1.xml (fully enumerated by hand against the
// fixture bytes, every p:sp/p:pic/p:grpSp/p:cxnSp/p:graphicFrame and its
// a:xfrm) carries, in the P0 typed subset: a title placeholder with no
// xfrm (skipped, same documented gap as one-title above); seven xfrm-
// bearing sp/pic nodes (a content placeholder, a top-level picture, a
// top-level textbox, two top-level "Rounded Rectangle" shapes, and a
// 2-child group whose chOff/chExt exactly equal its own off/ext -- an
// identity remap, so the group's picture and textbox children keep their
// authored off/ext verbatim); as of `p:cxnSp` joining the P0 subset
// (`ShapeNode::Connector`), an eighth: "Straight Arrow Connector 14"
// (`p:cxnSp`, own `a:xfrm` off `(6566520,5974432)` ext `(1101824,0)` -- a
// real zero-height horizontal connector, hand-verified against the
// fixture's raw bytes); **plus, as of `p:graphicFrame` joining the P0
// subset (`ShapeNode::GraphicFrame`), a ninth**: "Table 15" (own
// `p:xfrm` off `(467544,4149080)` ext `(4104456,741680)`, `a:graphic/
// a:graphicData@uri` the DrawingML table URI -- hand-verified against the
// fixture's raw bytes), now resolved exactly like any other xfrm-bearing
// node; only its *bounds* participate (`GraphicFrame` has no `p:spPr`, so
// nothing paints for it -- see that struct's own doc comment).
// ---------------------------------------------------------------------

#[test]
fn python_pptx_real_world_fixture_resolves_nine_shapes_at_expected_positions() {
    let Some(bytes) = test_examples_pptx_or_skip("python-pptx_test_slides.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "python-pptx_test_slides.pptx has one slide");

    let resolved = resolve_slide_scene(&bytes, &names[0]).expect("resolves");
    assert_eq!(resolved.slide_w_emu, 9_144_000);
    assert_eq!(resolved.slide_h_emu, 6_858_000);
    assert_eq!(
        resolved.shapes.len(),
        9,
        "title (no xfrm) skipped; 9 xfrm-bearing sp/pic/cxnSp/graphicFrame \
         nodes remain (content placeholder, top-level picture, top-level \
         textbox, two Rounded Rectangles, the group's picture+textbox, the \
         straight-arrow connector, and the table graphicFrame)"
    );

    let mut aabbs: Vec<(i64, i64, i64, i64)> =
        resolved.shapes.iter().map(|s| s.device_aabb()).collect();
    aabbs.sort();

    let mut expected: Vec<(i64, i64, i64, i64)> = vec![
        // Content Placeholder 2.
        (
            457_200,
            1_600_201,
            457_200 + 4_114_800,
            1_600_201 + 1_756_792,
        ),
        // Picture 5.
        (
            5_580_112,
            1_988_840,
            5_580_112 + 2_679_700,
            1_988_840 + 901_700,
        ),
        // TextBox 6.
        (
            5_580_112,
            2_924_944,
            5_580_112 + 1_005_403,
            2_924_944 + 369_332,
        ),
        // Picture 8 (inside Group 10; identity chOff/chExt remap).
        (
            5_580_112,
            3_645_024,
            5_580_112 + 864_096,
            3_645_024 + 864_096,
        ),
        // TextBox 9 (inside Group 10; identity chOff/chExt remap).
        (
            5_580_112,
            4_581_128,
            5_580_112 + 1_608_659,
            4_581_128 + 369_332,
        ),
        // Rounded Rectangle 11.
        (
            5_652_120,
            5_517_232,
            5_652_120 + 914_400,
            5_517_232 + 914_400,
        ),
        // Rounded Rectangle 12.
        (
            7_668_344,
            5_517_232,
            7_668_344 + 914_400,
            5_517_232 + 914_400,
        ),
        // Straight Arrow Connector 14 (p:cxnSp, own xfrm, cy=0 -- a real
        // zero-height horizontal connector, not a degenerate-rule case:
        // both off and ext are directly authored).
        (6_566_520, 5_974_432, 6_566_520 + 1_101_824, 5_974_432),
        // Table 15 (p:graphicFrame, own p:xfrm -- bounds only, no fill/
        // stroke exists to paint; see ShapeNode::GraphicFrame's own doc
        // comment for why).
        (467_544, 4_149_080, 467_544 + 4_104_456, 4_149_080 + 741_680),
    ];
    expected.sort();
    assert_eq!(aabbs, expected);

    // Render for real and sanity-check pixel dimensions + a non-blank
    // canvas (the eight stroked shapes still paint; the table graphicFrame
    // contributes bounds only, no pixels).
    let png_bytes = render_slide_png(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    assert!(
        !all_pixels_white(&pixels),
        "8 stroked shapes should paint something"
    );
}

/// The chain-aware fix against the same real-world (non-corpus) fixture:
/// `python-pptx_test_slides.pptx`'s title placeholder (`p:ph type="title"`,
/// no idx, no own `a:xfrm`) has no `a:xfrm` on its slideLayout2.xml
/// placeholder either (both hand-verified against the fixture's raw
/// bytes — layout2's title `p:sp` carries a bare `<p:spPr/>`), so the
/// chain must skip the layout level and inherit from slideMaster1.xml's
/// title placeholder instead: off `(457200,274638)` ext
/// `(8229600,1143000)`. That makes 10 resolved shapes where the simple
/// path above resolves 9 (title newly included).
#[test]
fn python_pptx_via_the_chain_aware_path_also_resolves_the_title_from_its_master() {
    let Some(bytes) = test_examples_pptx_or_skip("python-pptx_test_slides.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let resolved = resolve_slide_scene_with_chain(&bytes, &names[0]).expect("resolves");
    assert_eq!(
        resolved.shapes.len(),
        10,
        "the 9 xfrm-bearing shapes plus the title, now inherited from the master"
    );
    let title_aabb = (
        457_200i64,
        274_638i64,
        457_200 + 8_229_600,
        274_638 + 1_143_000,
    );
    assert!(
        resolved
            .shapes
            .iter()
            .any(|s| s.device_aabb() == title_aabb),
        "expected the master-inherited title box {title_aabb:?} among the resolved shapes"
    );

    // Render for real and write to disk so the fix is inspectable as an
    // actual PNG, not just asserted geometry (the brief's "render both to
    // actual PNG files and inspect the byte-level pixel content" ask).
    let png_bytes = render_slide_png_with_chain(&bytes, &names[0]).expect("renders");
    let out_path = repo_root()
        .join("target")
        .join("python_pptx_with_chain.png");
    fs::write(&out_path, &png_bytes)
        .unwrap_or_else(|e| panic!("write {}: {e}", out_path.display()));
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    assert!(
        !all_pixels_white(&pixels),
        "10 resolved shapes should paint something"
    );
    let (bx0, by0, bx1, by1) = non_white_bbox(w, h, &pixels).expect("non-blank canvas");
    // The title's device rect (round_emu(emu, 9525), scale 1.0):
    // x=round(457200/9525)=48, y=round(274638/9525)=29 (274638/9525=28.83),
    // right=round(8686800/9525)=912, bottom=round(1417638/9525)=149. The
    // title is the top-most/left-most shape on this slide, so it should
    // set (or tie for) the overall non-blank bbox's top-left corner.
    assert!(bx0 as i64 <= 48 + 2, "left edge at/near x=48, got {bx0}");
    assert!(by0 as i64 <= 29 + 2, "top edge at/near y=29, got {by0}");
    // Sanity: the bbox must extend well past the title alone (the other
    // 9 shapes are still there too).
    assert!(
        bx1 > 500,
        "bbox should extend past the title's own right edge, got {bx1}"
    );
    assert!(
        by1 > 200,
        "bbox should extend past the title's own bottom edge, got {by1}"
    );
}

#[test]
fn python_pptx_render_is_byte_identical_across_two_calls() {
    let Some(bytes) = test_examples_pptx_or_skip("python-pptx_test_slides.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let name = slide_part_names(&package)
        .into_iter()
        .next()
        .expect("at least one slide");
    let first = render_slide_png(&bytes, &name).expect("render 1");
    let second = render_slide_png(&bytes, &name).expect("render 2");
    assert_eq!(
        first, second,
        "RN-INV-1: same input, same process, byte-identical PNG"
    );
}

/// RN-INV-1 across *separate* invocations too (not just twice in one test
/// body): write the PNG once, recompute it, and diff the bytes -- the
/// same property, exercised the other way a Hard invariant test should be.
#[test]
fn every_00_smoke_fixture_slide_renders_byte_identically_when_recomputed() {
    for fixture in [
        "minimal.pptx",
        "one-title.pptx",
        "ascii-text.pptx",
        "three-slides.pptx",
    ] {
        let bytes = corpus_pptx(fixture);
        let package = open_package(&bytes);
        for name in slide_part_names(&package) {
            let a = render_slide_png(&bytes, &name).expect("render a");
            let b = render_slide_png(&bytes, &name).expect("render b");
            assert_eq!(a, b, "{fixture} [{name}]: RN-INV-1 byte identity");
        }
    }
}

// ---------------------------------------------------------------------
// Theme/fill resolution (crate::theme): a hand-built minimal package
// exercising the full chain -- slide -> layout -> master -> theme
// navigation, p:clrMap indirection, a:schemeClr resolution, and the
// raster fill paint. (A prior run's note here said no 00_smoke/
// Test_Examples file had a direct p:spPr/a:solidFill; a later search
// specifically for the LR-A2 *transform*-chain work below found two:
// Test_Examples/pptx/poi_54542_cropped_bitmap.pptx (literal srgbClr, no
// transforms) and poi_backgrounds.pptx (schemeClr + a real lumMod/
// lumOff/alpha chain) -- see the real-world tests near the end of this
// file. This hand-built package stays as the from-scratch, fully-
// controlled proof of the theme/clrMap chain itself.)
// ---------------------------------------------------------------------

/// Deterministic stored-only single-disk ZIP (same shape as the other
/// crates' test builders, e.g. xenon-model's package_read.rs).
fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in members {
        let lho = u32::try_from(out.len()).expect("small archive");
        let size = u32::try_from(data.len()).expect("small member");
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x0021u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0x0021u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&lho.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).expect("small archive");
    let cd_size = u32::try_from(cd.len()).expect("small archive");
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// A minimal, complete package with one slide holding one rect shape
/// filled `a:schemeClr val="accent1"`, wired through a real
/// slideLayout/slideMaster/theme chain (`p:clrMap` maps `accent1` to
/// itself, the identity mapping real decks use).
fn build_solid_fill_package() -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="1828800" cy="914400"/>
</p:presentation>"#;

    const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent1"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    const LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
</p:sldLayout>"#;

    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;

    const MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="FF0000"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XML),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_XML),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ])
}

#[test]
fn schemeclr_solid_fill_resolves_through_the_full_layout_master_theme_chain() {
    let bytes = build_solid_fill_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let with_fills = resolve_slide_scene_with_theme(&bytes, &names[0]).expect("resolves");
    assert_eq!(with_fills.scene.shapes.len(), 1);
    assert_eq!(
        with_fills.fills.len(),
        1,
        "the shape's schemeClr=accent1 solidFill should resolve via clrMap+theme"
    );
    let (_, rgb) = with_fills.fills[0];
    assert_eq!(
        (rgb.r, rgb.g, rgb.b),
        (0xFF, 0x00, 0x00),
        "theme accent1 is pure red in this fixture"
    );

    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (192, 96)); // 1828800x914400 EMU / 9525
    let center = ((h / 2 * w + w / 2) * 4) as usize;
    assert_eq!(
        &pixels[center..center + 4],
        &[0xFF, 0x00, 0x00, 0xFF],
        "the shape fills the whole slide, so its center pixel must be pure red"
    );
}

/// The simple (non-theme-aware) paths must be unaffected: the same
/// package renders outline-only through `render_slide_png`.
#[test]
fn schemeclr_solid_fill_is_ignored_by_the_simple_and_chain_only_paths() {
    let bytes = build_solid_fill_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);

    let png_bytes = render_slide_png(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let center = ((h / 2 * w + w / 2) * 4) as usize;
    assert_eq!(
        &pixels[center..center + 4],
        &[255, 255, 255, 255],
        "the simple path never paints fills -- center stays white"
    );

    let chain_png = render_slide_png_with_chain(&bytes, &names[0]).expect("renders");
    let (_, _, chain_pixels) = decode_png(&chain_png);
    assert_eq!(
        &chain_pixels[center..center + 4],
        &[255, 255, 255, 255],
        "the chain-only path resolves geometry inheritance, not fills"
    );
}

/// A minimal, *incomplete* package deliberately missing every link past
/// the slideLayout -- no `_rels` file for the layout at all (so
/// `find_rel_target` for the slideMaster edge returns `None`), and
/// therefore no slideMaster or theme part either. Real-world shape:
/// exactly `step5.pptx` from the FIX-PLAN incremental-fidelity harness,
/// which ships only `ppt/slides/slide1.xml` + `ppt/slideLayouts/
/// slideLayout1.xml`.
///
/// The one shape carries a direct, literal `a:solidFill/a:srgbClr` *and*
/// a direct `a:ln/a:solidFill/a:srgbClr` -- colors `resolve_shape_fill`/
/// `shape_line_solid_fill` resolve without ever touching `clr_map`,
/// `scheme`, or `theme_tree` (see `resolve_shape_fill_full`'s/
/// `resolve_shape_line_color_full`'s own doc comments in `theme.rs`), so
/// nothing about a missing theme should stop them from painting.
fn build_no_master_theme_package() -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="1828800" cy="914400"/>
</p:presentation>"#;

    const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:srgbClr val="336699"/></a:solidFill>
        <a:ln><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:ln>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    const LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
</p:sldLayout>"#;

    // Deliberately no `ppt/slideLayouts/_rels/slideLayout1.xml.rels` --
    // the layout has no slideMaster edge to follow at all, exactly
    // `step5.pptx`'s own real shape.

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XML),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_XML),
    ])
}

/// The regression this fixture exists to pin: before this fix, `fills`/
/// `strokes` in `resolve_slide_scene_with_theme` were each computed by an
/// all-`?`-must-succeed closure requiring a resolvable slideMaster and
/// theme part before *any* color resolved -- a missing slideMaster edge
/// (this fixture's own layout has no `_rels` at all) short-circuited the
/// whole closure to `None`, and `.unwrap_or_default()` silently dropped
/// every shape's fill/stroke, including this one's direct, literal
/// `a:srgbClr` that needs no theme at all. `resolve_shape_fill_full`/
/// `resolve_shape_line_color_full`'s first, unconditional tier
/// (`resolve_shape_fill`/`shape_line_solid_fill`) never needed `clr_map`,
/// `scheme`, or `theme_tree` in the first place -- see their own doc
/// comments in `theme.rs`.
#[test]
fn direct_solid_fill_and_line_color_resolve_with_no_slide_master_or_theme_at_all() {
    let bytes = build_no_master_theme_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let resolved = resolve_slide_scene_with_theme(&bytes, &names[0]).expect("resolves");
    assert_eq!(resolved.scene.shapes.len(), 1);
    assert_eq!(
        resolved.fills.len(),
        1,
        "the shape's direct, literal srgbClr solidFill needs no theme to resolve: {:?}",
        resolved.fills
    );
    let (_, fill_rgb) = resolved.fills[0];
    assert_eq!(
        (fill_rgb.r, fill_rgb.g, fill_rgb.b),
        (0x33, 0x66, 0x99),
        "the fill's own literal srgbClr val=\"336699\""
    );
    assert_eq!(
        resolved.strokes.len(),
        1,
        "the shape's direct, literal a:ln/a:solidFill/srgbClr needs no theme to resolve either: {:?}",
        resolved.strokes
    );
    let (_, stroke_rgb) = resolved.strokes[0];
    assert_eq!(
        (stroke_rgb.r, stroke_rgb.g, stroke_rgb.b),
        (0x11, 0x22, 0x33),
        "the stroke's own literal srgbClr val=\"112233\""
    );

    // Reaches the raster backend too, through the real entry point, not
    // just the resolver layer -- the whole shape fills the slide, so its
    // center pixel must be the fill color.
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let center = ((h / 2 * w + w / 2) * 4) as usize;
    assert_eq!(
        &pixels[center..center + 4],
        &[0x33, 0x66, 0x99, 0xFF],
        "the direct fill must reach the rendered PNG even with no slideMaster/theme chain"
    );
}

// ---------------------------------------------------------------------
// LR-A2 color-transform pipeline (xenon_layout::color), against real-
// world (non-corpus, not hand-built) files -- this iteration's brief's
// explicit ask: "render a fixture ... that has an actual solid-color
// fill ... inspect the output PNG's actual pixel color", plus a second
// file with a genuine multi-op authored transform chain, not just a
// literal-hex passthrough.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/poi_54542_cropped_bitmap.pptx`, slide 1's first
/// shape ("Rectangle 5", `cNvPr id="6"`): `p:spPr/a:solidFill/a:srgbClr
/// val="3333CC"`, no transform ops, own `a:xfrm` off `(596900,406400)`
/// ext `(3048000,1498600)` (hand-verified against the raw XML). The
/// literal-hex base-color path, no theme/schemeClr lookup involved.
#[test]
fn real_world_literal_hex_solid_fill_paints_the_exact_authored_color() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_54542_cropped_bitmap.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let with_fills = resolve_slide_scene_with_theme(&bytes, &names[0]).expect("resolves");
    assert!(
        !with_fills.fills.is_empty(),
        "Rectangle 5's srgbClr solidFill should resolve with no theme needed"
    );
    let (_, rgb) = with_fills.fills[0];
    assert_eq!(
        (rgb.r, rgb.g, rgb.b, rgb.a),
        (0x33, 0x33, 0xCC, 255),
        "the file's own srgbClr val=\"3333CC\", no transform ops present"
    );

    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    // sldSz 9144000x6858000 (4:3) / 9525 = 960x720 exactly.
    assert_eq!((w, h), (960, 720));
    // Rectangle 5's device box is approx x:[63,383] y:[43,200]
    // (round_emu(EMU, 9525)); sample well inside it, clear of the 1px
    // stroke outline at the edges -- **and clear of "Picture 4"
    // (`cNvPr id="5"`, `a:blip r:embed="rId2"`), a real p:pic this same
    // file overlaps almost the whole rest of Rectangle 5 with (device
    // box approx x:[75,363] y:[61,184]) and paints on top of it (later
    // document order): now that images actually render
    // (media-intake-001-png-raster-decode.md), the original sample
    // point (150, 90) sits inside that picture, not bare rectangle
    // fill -- correct, improved behavior, not a regression, but this
    // test's own job is fill-color resolution specifically, so the
    // sample point moves to Rectangle 5's own left margin strip, inside
    // the shape but outside the picture's own left edge.
    let (px, py) = (68u32, 90u32);
    let idx = ((py * w + px) * 4) as usize;
    assert_eq!(
        &pixels[idx..idx + 4],
        &[0x33, 0x33, 0xCC, 0xFF],
        "the rendered PNG's actual pixel color at the shape's location"
    );
}

/// The same real found file as
/// `real_world_literal_hex_solid_fill_paints_the_exact_authored_color`,
/// now for the *effect* style-matrix category (SPEC-04 LR-A1's combined
/// fill/line/effect property category): all six `p:sp` on slide1 carry
/// the identical `<a:effectRef idx="2"><a:schemeClr val="accent1"/>
/// </a:effectRef>`, and `ppt/theme/theme1.xml`'s `a:effectStyleLst`
/// entry 2 (1-based, hand-verified) is `<a:outerShdw blurRad="40000"
/// dist="23000" dir="5400000"><a:srgbClr val="000000"><a:alpha
/// val="35000"/></a:srgbClr></a:outerShdw>` — Office's own default
/// drop shadow: 35% black, 3.15pt blur, 1.81pt straight down. Pinned
/// against PowerPoint's own 960x720 export of this exact slide
/// (measured during this feature's investigation): the gray falloff
/// below Rectangle 6's bottom edge (edge y=697.33 at col 310) spans
/// rows 698-704 with alpha 0.318 -> 0.008, i.e. mid-ramp pixels land
/// as neutral gray in the ~174..253 range; before this feature, every
/// one of those pixels rendered pure background white (255).
#[test]
fn real_world_theme_effectref_outer_shadow_resolves_and_paints_below_the_shapes() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_54542_cropped_bitmap.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let with_fills = resolve_slide_scene_with_theme(&bytes, &names[0]).expect("resolves");
    assert_eq!(
        with_fills.shadows.len(),
        6,
        "all six p:sp share the same effectRef idx=2 -> all six resolve the same shadow"
    );
    for (id, shadow) in &with_fills.shadows {
        assert_eq!(
            (
                shadow.color.r,
                shadow.color.g,
                shadow.color.b,
                shadow.color.a
            ),
            (0, 0, 0, 89),
            "shape {id:?}: srgbClr 000000 at alpha 35000 -> 35% of 255 = 89"
        );
        assert_eq!(
            (shadow.dx_emu, shadow.dy_emu, shadow.blur_emu),
            (0, 23_000, 40_000),
            "shape {id:?}: dir=5400000 (90 deg) decomposes dist=23000 to (0, +23000)"
        );
    }

    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    let px_at = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    // Inside the falloff band below Rectangle 6's bottom edge: a real,
    // neutral-gray, non-background pixel (PowerPoint's own export shows
    // gray 174..253 across rows 698-704 at this column; the ring
    // approximation reconstructs the same profile within ~3 gray
    // levels -- asserted loosely here, exact-alpha pinning lives in
    // xenon-raster's own unit test).
    let ramp = px_at(310, 700);
    assert_eq!(ramp[3], 255, "opaque canvas");
    assert_eq!(
        (ramp[0], ramp[1]),
        (ramp[1], ramp[2]),
        "a 35%-black shadow over white is neutral gray (r==g==b): {ramp:?}"
    );
    assert!(
        ramp[0] >= 165 && ramp[0] <= 240,
        "row 700 sits mid-ramp, clearly darker than background white \
         but far from solid: {ramp:?}"
    );

    // The falloff is bounded: dist + 2 sigma is ~5.8px, so 15px below
    // the edge the canvas is untouched white again.
    assert_eq!(
        px_at(310, 712),
        [255, 255, 255, 255],
        "beyond dist + 2 sigma the shadow must not reach"
    );

    // dir=90 deg casts straight down: nothing may paint above
    // Rectangle 5's own top edge (y~=43; the ring stack's upward
    // overhang is under 1px, so 5px above the edge is pure white).
    assert_eq!(
        px_at(200, 38),
        [255, 255, 255, 255],
        "a straight-down shadow must never cast upward"
    );

    // The shadow never tints the shape's own interior: the exact fill
    // assertion the literal-hex test above pins, re-checked here on the
    // shadowed render path (same sample point, clear of Picture 4).
    assert_eq!(
        px_at(68, 90),
        [0x33, 0x33, 0xCC, 0xFF],
        "Rectangle 5's own fill stays the exact authored color"
    );
}

/// The same real found file and shape as
/// `real_world_literal_hex_solid_fill_paints_the_exact_authored_color`,
/// rendered through the CLI-facing `render_slide_png_with_theme` at App K
/// B.52's own worked scale ("1.5") instead of `SCALE_FX_ONE` -- proves the
/// render-scale `k` knob (twenty-second/twenty-third runs) reaches the
/// real end-to-end entry point, not just `xenon-raster`'s own unit tests:
/// the canvas comes out exactly 1.5x (960x720 -> 1440x1080, no rounding
/// drift) and the shape's resolved fill color still paints correctly at
/// its scaled position.
#[test]
fn real_world_deck_renders_at_a_non_default_render_scale() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_54542_cropped_bitmap.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);

    let scale_fx = xenon_layout::math::parse_scale_fx("1.5").expect("valid scale");
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], scale_fx).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (1440, 1080), "960x720 scaled by exactly 1.5x");
    // The same shape location as the scale-1.0 test (its own left-margin
    // sample point, chosen to stay clear of "Picture 4"'s own overlap --
    // see that test's own comment), scaled by 1.5x.
    let (px, py) = (102u32, 135u32);
    let idx = ((py * w + px) * 4) as usize;
    assert_eq!(
        &pixels[idx..idx + 4],
        &[0x33, 0x33, 0xCC, 0xFF],
        "the shape's resolved fill color is unaffected by render scale"
    );
}

/// The positive counterpart the two tests above deliberately don't
/// attempt: both relocate their own sample points specifically to dodge
/// "Picture 4"'s device box (see their own comments), proving fill-color
/// resolution stays correct but never actually looking *inside* the
/// picture's own region. This test samples inside it, on the real found
/// file, proving the full core-to-raster wiring for a real embedded
/// image -- `xenon_core::image::resolve_slide_images`'s own `pic.id` ->
/// `a:blip@r:embed` -> `package.rel_graph().edge(part_name, rid)` ->
/// target media part -> `xenon_raster::image::decode_png` -> paint
/// chain -- actually reaches a real pixel for a real `.pptx` file, not
/// only the synthetic single-shape fixture
/// `image_reaches_the_backend_through_the_richest_entry_point_and_paints_real_pixels`
/// (`xenon-raster`'s own test) already covers.
///
/// The real embedded PNG (`ppt/media/image1.png`, 278x119 RGBA) is a
/// busy, non-flat photo/graphic, not a flat test color, so this doesn't
/// assert an exact byte value (bilinear-filtered real photo content
/// isn't hand-reproducible) -- it independently decoded the real source
/// PNG (via Pillow, outside this repo, not this engine) at the fractional
/// position the picture's own stretch-fill maps device point `(150, 100)`
/// to, and found a consistent, non-trivial, blue-dominant/low-green
/// purple tone across a 5x5 neighborhood around that point (every sampled
/// neighbor: blue channel > 140, green channel < 90) -- a real,
/// independently-verified property of the source image's own content at
/// that location, not a guess.
#[test]
fn real_world_picture_4_paints_its_own_real_decoded_pixels_not_background_or_the_old_rect_fill() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_54542_cropped_bitmap.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);

    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    // Device (150, 100): well inside Picture 4's own device box (approx
    // x:[75,363] y:[61,184]), independently confirmed (via Pillow,
    // outside this repo) to land in a consistently blue-dominant,
    // low-green region of the real source image.
    let (px, py) = (150u32, 100u32);
    let idx = ((py * w + px) * 4) as usize;
    let pixel = &pixels[idx..idx + 4];
    assert_ne!(
        pixel,
        [255, 255, 255, 255],
        "must not be the plain white background -- real image content must \
         have painted here"
    );
    assert_ne!(
        pixel,
        [0x33, 0x33, 0xCC, 0xFF],
        "must not be Rectangle 5's own old flat blue fill leaking through -- \
         the picture, painted after the rectangle, must be what shows here"
    );
    assert!(
        pixel[2] > 140 && pixel[1] < 90,
        "must be the real decoded image's own blue-dominant, low-green tone \
         at this location (independently verified against the source PNG \
         outside this repo): got {pixel:?}"
    );
}

/// `Test_Examples/pptx/poi_backgrounds.pptx`, slide 2's title
/// placeholder (`cNvPr id="2" name="Title 1"`): `p:spPr/a:solidFill/
/// a:schemeClr val="accent3"` with a real three-op transform chain
/// (`lumMod` 20000 + `lumOff` 80000 + `alpha` 57000) -- a file this
/// project didn't author, found specifically because the brief asked for
/// a fixture with an actual authored transform chain, not just a literal
/// hex passthrough (`ppt/theme/theme1.xml`'s `accent3` is `9BBB59`,
/// hand-verified). The title has no own `a:xfrm` (placeholder-chain
/// geometry inheritance resolves its position, the same LR-A1 step 3
/// machinery the ninth run's geometry work landed) -- this test samples
/// the shape's own resolved AABB center rather than a hand-derived pixel
/// position, so it stays correct regardless of which chain level
/// supplies the geometry.
#[test]
fn real_world_scheme_color_with_lummod_lumoff_alpha_chain_resolves_and_paints() {
    use xenon_layout::color::{apply_color_transforms, ColorTransformOp};

    let Some(bytes) = test_examples_pptx_or_skip("poi_backgrounds.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide2 = names
        .iter()
        .find(|n| n.ends_with("slide2.xml"))
        .expect("slide2 present")
        .clone();

    let with_fills = resolve_slide_scene_with_theme(&bytes, &slide2).expect("resolves");
    assert!(
        !with_fills.fills.is_empty(),
        "the title's accent3+lumMod+lumOff+alpha solidFill should resolve"
    );

    // The expected color is this crate's own pure transform function --
    // proving the *wiring* (raw-XML op extraction -> theme/clrMap base-
    // color lookup -> apply_color_transforms) end to end; the transform
    // math itself is independently vetted by xenon_layout::color's own
    // vector-table tests (including against spec04's inline table where
    // it matches, and against hand-verified values where it doesn't --
    // see that module's docs).
    let expected = apply_color_transforms(
        (0x9B, 0xBB, 0x59),
        &[
            ColorTransformOp::LumMod(20_000),
            ColorTransformOp::LumOff(80_000),
            ColorTransformOp::Alpha(57_000),
        ],
    );
    let (title_id, resolved) = with_fills.fills[0];
    assert_eq!(
        (resolved.r, resolved.g, resolved.b, resolved.a),
        (expected.r, expected.g, expected.b, expected.a)
    );

    // Find the same shape's resolved device AABB (placeholder-chain-
    // inherited, since the title has no own a:xfrm) and confirm the
    // raster actually painted something there, not just resolved a value
    // that never reaches a pixel.
    let shape = with_fills
        .scene
        .shapes
        .iter()
        .find(|s| s.id == title_id)
        .expect("the filled shape is also geometry-resolved");
    let (min_x, min_y, max_x, max_y) = shape.device_aabb();
    let cx = xenon_layout::math::emu_to_px((min_x + max_x) / 2) as u32;
    let cy = xenon_layout::math::emu_to_px((min_y + max_y) / 2) as u32;

    let png_bytes = render_slide_png_with_theme(&bytes, &slide2, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert!(cx < w && cy < h, "sampled point must be inside the canvas");
    let idx = ((cy * w + cx) * 4) as usize;
    assert_ne!(
        &pixels[idx..idx + 4],
        &[255, 255, 255, 255],
        "the shape's own resolved-AABB center must not be blank white"
    );

    // This fixture's slide2 authors its own direct `p:bg/p:bgPr/a:gradFill`
    // (4 stops, `a:lin ang="2700000"`), so the real backdrop behind the
    // title's semi-transparent fill is that resolved gradient's own color
    // at this exact pixel, not opaque white. Nearby-pixel sampling isn't
    // safe here (tried and measured: even the closer of the title's own
    // row/column neighbors still drifted past the +-4/255 tolerance
    // below, since the gradient's projected axis doesn't move in
    // lockstep with plain device-pixel distance) -- so this instead
    // mirrors `xenon_raster::backend::linear_gradient_shader`'s own
    // full-canvas-quad projection formula exactly (same AABB center,
    // same `sincos_60kdeg` axis direction, same corner-span start/end
    // derivation) against `with_fills.background_gradient`, the same
    // already-densified, straight-`Rgba8` stop list
    // `xenon_raster::render::paint_scene` itself hands to tiny-skia, to
    // compute that shader's own color at (cx, cy) directly instead of
    // approximating it.
    let bg_gradient = with_fills
        .background_gradient
        .as_ref()
        .expect("slide2's own direct p:bg/p:bgPr/a:gradFill must resolve");
    let (w_f32, h_f32) = (w as f32, h as f32);
    let (cxg, cyg) = (w_f32 / 2.0, h_f32 / 2.0);
    let (sin_fx, cos_fx) =
        xenon_layout::affine::sincos_60kdeg(i32::try_from(bg_gradient.angle_60000ths).unwrap_or(0));
    let dx = cos_fx as f32 / xenon_layout::affine::FX_ONE as f32;
    let dy = sin_fx as f32 / xenon_layout::affine::FX_ONE as f32;
    let corners = [(0.0, 0.0), (w_f32, 0.0), (w_f32, h_f32), (0.0, h_f32)];
    let (mut t_min, mut t_max) = (f32::MAX, f32::MIN);
    for &(x, y) in &corners {
        let t = (x - cxg) * dx + (y - cyg) * dy;
        t_min = t_min.min(t);
        t_max = t_max.max(t);
    }
    let start = (cxg + dx * t_min, cyg + dy * t_min);
    let end = (cxg + dx * t_max, cyg + dy * t_max);
    let (ex, ey) = (end.0 - start.0, end.1 - start.1);
    let len_sq = ex * ex + ey * ey;
    // tiny-skia samples a shader at each device pixel's own center.
    let (px, py) = (cx as f32 + 0.5, cy as f32 + 0.5);
    let s = if len_sq > 0.0 {
        (((px - start.0) * ex + (py - start.1) * ey) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let pos = (s * 100_000.0).round() as u32;
    // `bg_gradient.stops` is sorted ascending by `pos` (struct invariant)
    // and evenly spaced (`densify_gradient_stops`'s own LUT), so a
    // straight bracket + per-channel lerp between the two samples either
    // side of `pos` reconstructs the same value tiny-skia's own (already
    // fine-grained) stop-to-stop interpolation would paint.
    let stops = &bg_gradient.stops;
    let bracket = stops
        .windows(2)
        .find(|w| pos >= w[0].pos && pos <= w[1].pos);
    let bg_pixel: [u8; 4] = match bracket {
        Some(w) => {
            let span = (w[1].pos - w[0].pos) as f32;
            let t = if span > 0.0 {
                (pos - w[0].pos) as f32 / span
            } else {
                0.0
            };
            let lerp =
                |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
            [
                lerp(w[0].color.r, w[1].color.r),
                lerp(w[0].color.g, w[1].color.g),
                lerp(w[0].color.b, w[1].color.b),
                lerp(w[0].color.a, w[1].color.a),
            ]
        }
        // Only reachable if `pos` somehow fell outside every window's own
        // closed `[w[0].pos, w[1].pos]` span -- can't happen for a LUT
        // that covers `0..=100_000` end to end, kept as a defined
        // fallback rather than an unreachable panic (same posture
        // `xenon_layout::color::sample_gradient_at`'s own doc comment
        // already states for its identical bracket search).
        None => {
            let edge = if pos <= stops[0].pos {
                &stops[0]
            } else {
                &stops[stops.len() - 1]
            };
            [edge.color.r, edge.color.g, edge.color.b, edge.color.a]
        }
    };
    assert_eq!(
        bg_pixel[3], 255,
        "the resolved background gradient's own color at this pixel must \
         itself be fully opaque -- this fixture's gradient stops carry no \
         alpha op of their own, so nothing beneath the gradient should \
         still show through"
    );

    // Straight-alpha compositing over that real backdrop (RN-A1/App K
    // B.10 source-over): the pixel a viewer sees is the resolved color
    // blended with the *actual* sampled background by its own alpha, not
    // the resolved color verbatim. +-4/255 per channel tolerance for
    // tiny-skia's own analytic-AA/compositing rounding at the sampled
    // point (a documented wiring-sanity tolerance, not a golden pixel pin
    // -- same posture as this file's other real-world pixel checks).
    let over = |fg: u8, bg: u8, a: u8| -> u8 {
        xenon_layout::math::round_emu(
            i128::from(fg) * i128::from(a) + i128::from(bg) * i128::from(255 - a),
            255,
        ) as u8
    };
    let expected_pixel = [
        over(expected.r, bg_pixel[0], expected.a),
        over(expected.g, bg_pixel[1], expected.a),
        over(expected.b, bg_pixel[2], expected.a),
        255,
    ];
    for (ch, (&got, &want)) in pixels[idx..idx + 4]
        .iter()
        .zip(expected_pixel.iter())
        .enumerate()
    {
        assert!(
            (i16::from(got) - i16::from(want)).abs() <= 4,
            "channel {ch}: got {got}, expected ~{want} (+-4 AA/compositing tolerance; \
             resolved background-gradient pixel at this point was {bg_pixel:?})"
        );
    }
}

// ---------------------------------------------------------------------
// Ellipse preset geometry (crate::shape_kind), wired into
// render_slide_png_with_theme: a real file's `prstGeom prst="ellipse"`
// shape must paint as a true inscribed ellipse, not its bounding box.
// ---------------------------------------------------------------------

/// `poi_shapes.pptx` slide3's "Oval 2" shape (hand-verified against the
/// fixture's raw XML): inside a 1:1-remap group (chOff/chExt equal the
/// group's own off/ext, so no scaling), its own off(3886200,1905000)
/// ext(914400,914400) is already device-space EMU. `px = emu/9525`
/// (RN-INV-2) gives an exact device rect of (408,200,96,96) -- both
/// divisions are exact (3886200 = 9525*408, 914400 = 9525*96), so no
/// rounding ambiguity in the pinned coordinates below. Its `p:style`
/// `a:fillRef idx="1"` resolves through the theme's `accent1`
/// (`#4F81BD`, hand-verified against `ppt/theme/theme1.xml`) via a
/// plain `phClr` fill-style-list entry (no shade/tint modifiers).
#[test]
fn real_world_ellipse_renders_as_a_true_ellipse_not_a_bounding_box() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_shapes.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide3 = names
        .iter()
        .find(|n| n.ends_with("slide3.xml"))
        .expect("slide3 exists");

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide3).expect("resolves");
    // Counts ellipse-kind shapes specifically, not `kinds.len()` as a
    // whole: `kinds` holds every shape whose resolved `PathKind` differs
    // from the default `Rect` (`SlideSceneWithFills::kinds`'s own doc
    // comment), which today also includes non-ellipse presets like
    // `rightArrow` (`crate::shape_kind`'s own preset table keeps growing).
    // This slide's "Right Arrow 3" legitimately resolves to
    // `PathKind::RightArrow` -- a real, correct classification, not a bug
    // -- so a whole-`kinds` count would be a moving target as more presets
    // gain real classification; scoping to `Ellipse` keeps this test
    // pinned to what it actually documents.
    let ellipse_count = with_fills
        .kinds
        .iter()
        .filter(|(_, k)| *k == xenon_raster::scene::PathKind::Ellipse)
        .count();
    assert_eq!(
        ellipse_count, 1,
        "exactly one ellipse-kind shape on this slide"
    );

    let png_bytes = render_slide_png_with_theme(&bytes, slide3, SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    // ppt/presentation.xml declares sldSz cx="9144000" cy="6858000" (4:3)
    // -> 960x720 device px exactly (both divisions exact by 9525).
    assert_eq!((width, height), (960, 720));

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    // The oval's bounding box is (408,200)-(504,296) device px. Its
    // corner sits outside the inscribed circle -- must stay white.
    assert_eq!(
        px(408, 200),
        [255, 255, 255, 255],
        "the bounding box corner is outside the inscribed ellipse"
    );
    // The center (456,248) must be filled with theme accent1 (#4F81BD).
    let center = px(456, 248);
    let expected: [u8; 4] = [0x4F, 0x81, 0xBD, 255];
    for (ch, (&got, &want)) in center.iter().zip(expected.iter()).enumerate() {
        assert!(
            (i16::from(got) - i16::from(want)).abs() <= 4,
            "channel {ch}: got {got}, expected ~{want} (+-4 AA tolerance)"
        );
    }
}

// ---------------------------------------------------------------------
// Placeholder fill *inheritance* (crate::theme::resolve_slide_fills_with_
// chain, LR-A1 step 3's fill/style property category -- the natural next
// step once geometry already inherited, eighth/ninth runs): a shape with
// a `p:ph` link and no fill of its own resolves the matching layout
// placeholder's own fill instead.
//
// **Honesty note**: no real-world file was found exercising this
// specific pattern. A throwaway scan of every file in `Test_Examples/
// pptx` and `Test_Examples/google_slides` (235 real, found decks) for a
// slide shape with a `p:ph` link, no own fill, whose matching layout/
// master placeholder *does* carry a fill turned up zero hits: real
// decks' layout/master placeholder shapes almost always carry position/
// text-style only (`p:spPr` empty or xfrm-only) -- when a real deck's
// master/layout *does* carry a resolvable `p:style`/`a:solidFill` (many
// do, e.g. `poi_themes.pptx`'s master has 32), it is always on a
// decorative non-placeholder shape, never on the placeholder shape
// itself (hand-verified: `poi_themes.pptx` slide4's title placeholder,
// its layout's (slideLayout28) title placeholder, and its master's
// (slideMaster3) title placeholder all have empty/fill-less `p:spPr`).
// This mirrors the tenth run's identical finding for direct-shape
// `a:solidFill` before real `p:style/a:fillRef`-using files were found --
// here, unlike that case, no real file has turned up yet exercising
// placeholder-*level* fill inheritance specifically, so this fixture is
// hand-built (same minimal, fully-controlled OPC package shape as
// `build_solid_fill_package`) rather than a found file, and says so.
// ---------------------------------------------------------------------

/// A minimal, complete package: the slide's title placeholder has its
/// own `a:xfrm` (so geometry resolution is not what's under test) but no
/// fill at all; the matching layout title placeholder has no `a:xfrm` but
/// does carry a direct `a:solidFill` (`schemeClr accent1`), wired through
/// the same real slideMaster/theme `clrMap` chain
/// `build_solid_fill_package` uses (`accent1` maps to itself; theme
/// `accent1` = pure red).
fn build_placeholder_fill_inheritance_package() -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="1828800" cy="914400"/>
</p:presentation>"#;

    // The title placeholder has its own position/size and prstGeom, but
    // deliberately NO fill of any kind -- the exact gap this fixture
    // targets.
    const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    // The matching layout placeholder has no xfrm (irrelevant here -- the
    // slide's own xfrm already resolves position), but does carry a
    // direct solidFill: the value this fixture's shape should inherit.
    const LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
      <p:spPr>
        <a:solidFill><a:schemeClr val="accent1"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sldLayout>"#;

    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;

    const MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="FF0000"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XML),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_XML),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ])
}

#[test]
fn placeholder_with_no_own_fill_inherits_its_layout_placeholders_fill() {
    let bytes = build_placeholder_fill_inheritance_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let with_fills = resolve_slide_scene_with_theme(&bytes, &names[0]).expect("resolves");
    assert_eq!(with_fills.scene.shapes.len(), 1);
    assert_eq!(
        with_fills.fills.len(),
        1,
        "the title placeholder has no fill of its own, but must inherit \
         its layout placeholder's schemeClr=accent1 solidFill"
    );
    let (_, rgb) = with_fills.fills[0];
    assert_eq!(
        (rgb.r, rgb.g, rgb.b),
        (0xFF, 0x00, 0x00),
        "theme accent1 is pure red in this fixture"
    );

    // The real CLI entry point, not just the library resolution function.
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (192, 96)); // 1828800x914400 EMU / 9525
    let center = ((h / 2 * w + w / 2) * 4) as usize;
    assert_eq!(
        &pixels[center..center + 4],
        &[0xFF, 0x00, 0x00, 0xFF],
        "the inherited fill must actually paint: the shape fills the \
         whole slide, so its center pixel must be pure red"
    );
}

/// The simple/chain-only paths must still be unaffected -- they resolve
/// no fills at all (direct or inherited), same posture as
/// `schemeclr_solid_fill_is_ignored_by_the_simple_and_chain_only_paths`.
#[test]
fn placeholder_fill_inheritance_is_ignored_by_the_simple_and_chain_only_paths() {
    let bytes = build_placeholder_fill_inheritance_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);

    let png_bytes = render_slide_png(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let center = ((h / 2 * w + w / 2) * 4) as usize;
    assert_eq!(
        &pixels[center..center + 4],
        &[255, 255, 255, 255],
        "the simple path never paints fills -- center stays white"
    );

    let chain_png = render_slide_png_with_chain(&bytes, &names[0]).expect("renders");
    let (_, _, chain_pixels) = decode_png(&chain_png);
    assert_eq!(
        &chain_pixels[center..center + 4],
        &[255, 255, 255, 255],
        "the chain-only path resolves geometry inheritance, not fills"
    );
}

// ---------------------------------------------------------------------
// a:lnRef / direct a:ln stroke color (crate::theme::resolve_slide_strokes,
// SPEC-04 LR-A1's combined fill/line/effect property category's line
// half), wired into render_slide_png_with_theme -- against two real,
// found files covering both ends of the precedence rule: a shape with
// both a direct a:ln/a:solidFill AND an also-present p:style/a:lnRef
// (direct must win), and a shape with a style-ref-only a:lnRef and no
// direct a:ln at all (must resolve through the theme's lnStyleLst phClr
// slot + the lnRef's own transform chain).
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/lo_sd_shape-soft-edges.pptx` slide1's "Diamond 3"
/// (`cNvPr id="65"`): both a direct `p:spPr/a:ln/a:solidFill/a:srgbClr
/// val="325490"` AND a `p:style/a:lnRef idx="2"` (`a:schemeClr
/// val="accent1"` + `a:shade val="50000"`) are present on the same shape
/// (hand-verified against the raw XML) -- proving the "direct properties
/// win over style references" precedence rule against a real author's
/// file, not just a hand-built unit test. The slide's other shape (a text
/// box) has an explicit `<a:ln w="0"><a:noFill/></a:ln>` and no
/// `p:style`, so it must not appear in `strokes` at all.
#[test]
fn real_world_direct_ln_solid_fill_wins_over_a_present_style_lnref() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_shape-soft-edges.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let with_fills = resolve_slide_scene_with_theme(&bytes, &names[0]).expect("resolves");
    assert_eq!(
        with_fills.strokes.len(),
        1,
        "only the diamond has a resolvable line color; the text box's \
         a:ln is an explicit noFill with no style ref of its own"
    );
    let (stroke_id, stroke) = with_fills.strokes[0];
    assert_eq!(
        (stroke.r, stroke.g, stroke.b, stroke.a),
        (0x32, 0x54, 0x90, 255),
        "the shape's own direct a:ln/a:solidFill (325490) must win over \
         its also-present p:style/a:lnRef idx=2 (accent1+shade 50000)"
    );

    let (_, fill) = *with_fills
        .fills
        .iter()
        .find(|(id, _)| *id == stroke_id)
        .expect("the same shape also resolves a direct solidFill");
    assert_eq!((fill.r, fill.g, fill.b, fill.a), (0x44, 0x72, 0xC4, 255));

    let shape = with_fills
        .scene
        .shapes
        .iter()
        .find(|s| s.id == stroke_id)
        .expect("the stroked shape is also geometry-resolved");
    let (min_x, min_y, max_x, max_y) = shape.device_aabb();
    // This fixture's shape is a real `a:prstGeom prst="diamond"` (hand-
    // verified against the raw XML), not a rectangle -- so its AABB's
    // top-edge midpoint (this test's original sample point, from before
    // diamond/right-triangle/triangle preset-geometry classification
    // existed at all) is the diamond's own APEX VERTEX, not a straight
    // edge. A straight edge sitting on an integer device-pixel boundary
    // splits a centered hairline stroke ~50/50, the property the old
    // comment here relied on; a sharp vertex does not have that
    // property (its anti-aliasing coverage fraction depends on exact
    // sub-pixel vertex geometry, not a clean 50/50 split), so sampling
    // there stopped being a meaningful assertion once the shape started
    // actually rendering as a diamond instead of its old bounding-box
    // rectangle. Sample the shape's own center instead: deep inside the
    // diamond, away from every edge, so it is unambiguously pure fill —
    // still proves the resolved fill color in `with_fills.fills` really
    // reaches the rendered pixels, while the stroke-color-precedence
    // property itself (this test's actual subject) is already fully
    // proven above by the direct `with_fills.strokes[0]` assertion,
    // which needs no rendering at all.
    let center_row = xenon_layout::math::emu_to_px((min_y + max_y) / 2) as u32;
    let center_col = xenon_layout::math::emu_to_px((min_x + max_x) / 2) as u32;

    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert!(
        center_row < h && center_col < w,
        "sampled point inside the canvas"
    );
    let idx = ((center_row * w + center_col) * 4) as usize;
    let got = &pixels[idx..idx + 4];

    let expected = [fill.r, fill.g, fill.b];
    for (ch, (&g, &e)) in got[..3].iter().zip(expected.iter()).enumerate() {
        assert!(
            (i16::from(g) - i16::from(e)).abs() <= 4,
            "channel {ch}: got {g}, expected ~{e} (the diamond's own \
             center must be pure resolved fill, no stroke/AA blending \
             this deep inside the shape) -- pixels: {got:?}"
        );
    }
}

/// `Test_Examples/pptx/lo_sd_shape-soft-edges.pptx` slide1's two shapes
/// each author a direct `p:spPr/a:effectLst/a:softEdge` (hand-verified
/// against the raw XML): "Diamond 3" (`cNvPr id="65"`, same shape
/// [`real_world_direct_ln_solid_fill_wins_over_a_present_style_lnref`]
/// above already exercises for its stroke) carries `rad="228600"`; the
/// text box "Soft edge" (`cNvPr id="66"`) carries `rad="127080"`. Both
/// shapes' own `p:style/a:effectRef idx="0"` (ECMA's "no effect" marker,
/// when authored at all) never actually resolves anything -- this fixture
/// exercises the *direct* `a:effectLst` tier only, not the style-matrix
/// one (see `resolve_shape_soft_edge_full`'s own dual-path doc comment for
/// the tier that *does* cover, tested separately in `theme.rs`'s own unit
/// tests).
#[test]
fn real_world_soft_edge_resolves_both_shapes_own_direct_rad_values() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_shape-soft-edges.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let with_fills = resolve_slide_scene_with_theme(&bytes, &names[0]).expect("resolves");
    assert_eq!(
        with_fills.soft_edges.len(),
        2,
        "both shapes author a direct a:softEdge"
    );
    let rads: std::collections::BTreeSet<i64> = with_fills
        .soft_edges
        .iter()
        .map(|(_, se)| se.rad_emu)
        .collect();
    assert_eq!(
        rads,
        std::collections::BTreeSet::from([228_600, 127_080]),
        "the diamond's own rad=228600 and the text box's own rad=127080, \
         read straight off each shape's direct a:effectLst -- not a \
         fabricated or swapped value"
    );

    // End-to-end sanity: the real fixture must still render as a valid
    // PNG through the exact entry point `xenon_core::render::
    // render_slide_png_with_theme` (the pinned CLI/richest entry point),
    // and each shape's own resolved fill color must still reach its own
    // deep interior (far from any edge) at full opacity -- the soft edge
    // ring stack replaces the crisp fill only near the boundary, never
    // discoloring or hollowing out the shape's own interior. Sampled at
    // the vertical QUARTER point (not mid-height): the "Soft edge" text
    // box authors `anchor="ctr" anchorCtr="1"`, so its label's own glyph
    // ink correctly paints across the exact center pixel now that
    // `a:bodyPr@anchor` is resolved and honored (`TextInsets::anchor`) --
    // the quarter-height row is still deep interior for both shapes
    // (~52px above the text box's own centered single line; ~52px inside
    // the diamond's own slanted edge at that row, comfortably past its
    // rad=228600 = ~24px ring) while sitting on no glyph ink.
    let png_bytes =
        render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    for (id, expected_fill) in &with_fills.fills {
        let Some(shape) = with_fills.scene.shapes.iter().find(|s| s.id == *id) else {
            continue;
        };
        let (min_x, min_y, max_x, max_y) = shape.device_aabb();
        let row = xenon_layout::math::emu_to_px(min_y + (max_y - min_y) / 4) as u32;
        let col = xenon_layout::math::emu_to_px((min_x + max_x) / 2) as u32;
        if row >= h || col >= w {
            continue;
        }
        let idx = ((row * w + col) * 4) as usize;
        let got = &pixels[idx..idx + 4];
        let expected = [expected_fill.r, expected_fill.g, expected_fill.b];
        for (ch, (&g, &e)) in got[..3].iter().zip(expected.iter()).enumerate() {
            assert!(
                (i16::from(g) - i16::from(e)).abs() <= 4,
                "channel {ch}: got {g}, expected ~{e} -- shape {id:?}'s own \
                 center must still be pure resolved fill under its soft \
                 edge, exactly as deep-interior pixels {got:?}"
            );
        }
    }
}

/// `Test_Examples/pptx/lo_sd_accent-color.pptx` slide1's "Prostokąt 3"
/// (a plain rect, no own `a:xfrm`-level fill/line at all): its **only**
/// line color source is `p:style/a:lnRef idx="2"` (`a:schemeClr
/// val="accent6"` + `a:shade val="50000"`) -- no direct `a:ln` anywhere
/// in `p:spPr` (hand-verified against the raw XML). `ppt/theme/
/// theme1.xml`'s `a:lnStyleLst` 2nd entry (`w="12700"`) is a plain
/// `<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>` (hand-
/// verified), so this exercises the full style-matrix path: theme lookup
/// -> `phClr`-slot check -> base color (`accent6` = `70AD47`, identity
/// `clrMap`) -> the `lnRef`'s own `shade 50000` transform.
#[test]
fn real_world_style_ref_only_lnref_resolves_through_the_phclr_slot_and_transform_chain() {
    use xenon_layout::color::{apply_color_transforms, ColorTransformOp};

    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_accent-color.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    assert_eq!(
        with_fills.strokes.len(),
        1,
        "the slide's one shape has no direct a:ln, only a style-ref lnRef"
    );
    let (stroke_id, stroke) = with_fills.strokes[0];
    let expected_stroke =
        apply_color_transforms((0x70, 0xAD, 0x47), &[ColorTransformOp::Shade(50_000)]);
    assert_eq!(
        (stroke.r, stroke.g, stroke.b, stroke.a),
        (
            expected_stroke.r,
            expected_stroke.g,
            expected_stroke.b,
            expected_stroke.a
        ),
        "lnRef idx=2's own accent6+shade(50000) chain, applied via the \
         same xenon_layout::color function this crate's fill category uses"
    );

    assert!(
        with_fills.fills.iter().any(|(id, _)| *id == stroke_id),
        "the same shape also resolves a fillRef-based fill (its own value \
         pinned by the sibling real_world_style_ref_only_fillref_resolves_\
         through_the_phclr_slot_with_no_ops test) -- no longer needed here \
         for the blend math below, since the snapped hairline stroke paints \
         its own pure color, not a fill/stroke blend"
    );

    let shape = with_fills
        .scene
        .shapes
        .iter()
        .find(|s| s.id == stroke_id)
        .expect("the stroked shape is also geometry-resolved");
    let (min_x, min_y, max_x, _) = shape.device_aabb();
    let top_row = xenon_layout::math::emu_to_px(min_y) as u32;
    // Off-center, not `(min_x + max_x) / 2`: this fixture's own shape has
    // a horizontally-centered (`algn="ctr"`) text run sitting close enough
    // to the shape's top edge that its own antialiased glyph tip
    // contaminates the exact geometric midpoint column -- confirmed by a
    // full-row scan (every column, only the two miter-joined corners and
    // the exact midpoint column deviate from the pure stroke color).
    // Quarter-width stays clear of the text and inside the stroke.
    let mid_col = xenon_layout::math::emu_to_px(min_x + (max_x - min_x) / 4) as u32;

    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert!(
        top_row < h && mid_col < w,
        "sampled point inside the canvas"
    );
    let idx = ((top_row * w + mid_col) * 4) as usize;
    let got = &pixels[idx..idx + 4];

    // This was a 50/50 fill/stroke AA blend before `xenon-raster`'s own
    // `5723e1a` ("pixel-snap hairline strokes to fix boundary-AA
    // dilution") -- see `placeholder_with_no_own_line_color_inherits_its_
    // layout_placeholders_line_color`'s own identical comment for the
    // full account: `snap_hairline_axis`/`snap_hairline_quad` now snap a
    // ~1px stroke's geometry so a boundary-aligned edge paints one crisp,
    // fully opaque row of the stroke's own pure color, not a diluted
    // blend with the fill underneath. This test (and its lnStyleLst
    // sibling below) were two more instances of the same now-stale
    // expectation that fix left behind, never updated alongside it.
    let expected: [u8; 3] = [stroke.r, stroke.g, stroke.b];
    for (ch, (&g, &e)) in got[..3].iter().zip(expected.iter()).enumerate() {
        assert!(
            (i16::from(g) - i16::from(e)).abs() <= 4,
            "channel {ch}: got {g}, expected ~{e} (snapped hairline stroke's own \
             pure, unblended color, +-4 AA tolerance) -- pixels: {got:?}"
        );
    }
}

// ---------------------------------------------------------------------
// p:style/a:fillRef against a real found file, committed regression
// coverage (Next-list item, closing the gap the eleventh run's own
// Done entry named: that run's real-file proof --
// `poi_themes.pptx` slide1's fillRef resolving to `#4F81BD` -- was a
// one-off scratch check, never committed. This is the same category of
// gap, closed with a different real found file, not a re-run of that
// exact one.)
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/lo_sd_accent-color.pptx` slide1's "Prostokąt 3"
/// (`cNvPr id="4"`, the same shape/file
/// `real_world_style_ref_only_lnref_resolves_through_the_phclr_slot_and_
/// transform_chain` above already uses for its *line* color): its
/// `p:spPr` has **no** `a:solidFill` at all (hand-verified against the
/// raw XML) -- the shape's only fill-color source is `p:style/a:fillRef
/// idx="1"` (`a:schemeClr val="accent6"`, no transform ops on the
/// fillRef's own color child). `ppt/theme/theme1.xml`'s
/// `a:fmtScheme/a:fillStyleLst`'s 1st entry (hand-verified) is a bare
/// `<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>` -- no
/// fmtScheme-side transform ops on the `phClr` slot either, so this
/// specific fixture's fillRef path has nothing left to compose (the
/// documented "fillStyleLst-side ops not composed in" gap, `theme.rs`'s
/// own module doc, does not apply here) -- a clean, unambiguous real
/// found file pinning the base `p:style/a:fillRef` *resolution* itself:
/// theme lookup -> `phClr` substitution -> `accent6` = `70AD47`, no
/// further transform. (The existing lnRef test above touches this same
/// shape's fill only incidentally, to compute an expected stroke/fill AA
/// blend -- it never asserts the fill's own resolved value.)
#[test]
fn real_world_style_ref_only_fillref_resolves_through_the_phclr_slot_with_no_ops() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_accent-color.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    assert_eq!(
        with_fills.fills.len(),
        1,
        "the slide's one shape has no direct a:solidFill, only a style-ref fillRef"
    );
    let (fill_id, fill) = with_fills.fills[0];
    assert_eq!(
        (fill.r, fill.g, fill.b, fill.a),
        (0x70, 0xAD, 0x47, 255),
        "fillRef idx=1's own accent6, no transform ops present on either \
         the fillRef's own color child or the theme's fillStyleLst[1] \
         phClr slot"
    );

    let shape = with_fills
        .scene
        .shapes
        .iter()
        .find(|s| s.id == fill_id)
        .expect("the filled shape is also geometry-resolved");
    let (min_x, min_y, max_x, max_y) = shape.device_aabb();
    let cx = xenon_layout::math::emu_to_px((min_x + max_x) / 2) as u32;
    // A quarter of the way down, not the exact centre: this shape's own text is
    // centred, so its middle rows are ink and the geometric centre is a coin flip
    // between the fill and a glyph -- which row the text lands on moved by one when
    // the baseline snap started following PowerPoint's own rule.
    let cy = xenon_layout::math::emu_to_px(min_y + (max_y - min_y) / 4) as u32;

    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert!(cx < w && cy < h, "sampled point inside the canvas");
    let idx = ((cy * w + cx) * 4) as usize;
    assert_eq!(
        &pixels[idx..idx + 4],
        &[0x70, 0xAD, 0x47, 0xFF],
        "the rendered PNG's actual pixel color a quarter of the way down the \
         shape, centred across it (well inside the stroke outline and clear of \
         its text, unlike the edge samples the lnRef tests above use)"
    );
}

// ---------------------------------------------------------------------
// Composing the fmtScheme style-list entry's own transform ops (on its
// `phClr` placeholder) with the `a:fillRef`/`a:lnRef`'s substituted
// color's own ops (crate::theme::{fill,line}_style_slot_phclr_ops +
// resolve_shape_{fill,line}_color_full, twenty-fifth run) -- the longest-
// standing open item this file's own eleventh-run Done entry first
// flagged (and every later run's Next list kept naming): a
// `p:style/a:fillRef`/`a:lnRef` idx whose fmtScheme-side list entry wraps
// `<a:schemeClr val="phClr">` in its *own* transform ops (e.g. `<a:shade
// val="95000"/><a:satMod val="105000"/>`) now has those ops applied on
// top of the fillRef/lnRef's own substituted color, not silently
// dropped.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/poi_54542_cropped_bitmap.pptx` slide1's
/// "Rectangle 5" (`cNvPr id="6"`, the same shape
/// `real_world_literal_hex_solid_fill_paints_the_exact_authored_color`
/// above already uses for its *fill*): its `p:style/a:lnRef idx="1"` own
/// child is a bare `<a:schemeClr val="accent1"/>` with **no** transform
/// ops of its own (hand-verified against the raw XML) -- but `ppt/theme/
/// theme1.xml`'s `a:fmtScheme/a:lnStyleLst`'s 1st entry (also hand-
/// verified) is `<a:ln w="9525"><a:solidFill><a:schemeClr
/// val="phClr"><a:shade val="95000"/><a:satMod val="105000"/></a:schemeClr>
/// </a:solidFill></a:ln>` -- the *entry itself* carries two ops on its
/// `phClr` placeholder, with nothing on the lnRef's own side to compose
/// with. This is the real-world shape this run's own corpus-wide scan
/// (`Test_Examples/pptx`, 235 files) turned up: well over half of this
/// corpus's themes carry this exact `a:lnStyleLst[1]` shape (it is
/// Office's own long-standing default line-style-list entry), and this
/// specific file/shape combination was chosen because it is *also*
/// already a trusted, previously-verified fixture in this test suite
/// (the render-scale tests above use the same file and shape for their
/// own fill assertions) -- reusing it here instead of introducing a new,
/// unfamiliar file. Before this run, `resolve_shape_line_color_full`
/// resolved this shape's stroke to plain, unshaded `accent1` (`4F81BD`)
/// -- the entry's own `shade`/`satMod` silently dropped; this test pins
/// the corrected, composed value instead.
#[test]
fn real_world_lnstylelst_entrys_own_ops_compose_with_the_lnrefs_substituted_color() {
    use xenon_layout::color::{apply_color_transforms, ColorTransformOp};
    use xenon_model::object_id::ObjectId;

    let Some(bytes) = test_examples_pptx_or_skip("poi_54542_cropped_bitmap.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);
    let slide1 = &names[0];

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");

    // "Rectangle 5" is cNvPr id=6 on this slide -- computed the same way
    // the model layer itself derives every shape's identity (SPEC-01 §5/
    // App K B.4), not a hand-picked index into `strokes`/`fills` (the
    // slide has several near-identical rectangles sharing the same
    // resolved stroke color, so index position alone would not
    // distinguish them).
    let rectangle_5 = ObjectId::derive_shape(slide1, 6);

    let (_, stroke) = *with_fills
        .strokes
        .iter()
        .find(|(id, _)| *id == rectangle_5)
        .expect("Rectangle 5 resolves a stroke color via its p:style/a:lnRef");
    let expected_stroke = apply_color_transforms(
        (0x4F, 0x81, 0xBD), // theme accent1, identity clrMap
        &[
            ColorTransformOp::Shade(95_000),
            ColorTransformOp::SatMod(105_000),
        ],
    );
    assert_eq!(
        (stroke.r, stroke.g, stroke.b, stroke.a),
        (
            expected_stroke.r,
            expected_stroke.g,
            expected_stroke.b,
            expected_stroke.a
        ),
        "the lnStyleLst[1] entry's own shade+satMod, applied on top of \
         the lnRef's un-transformed accent1 -- not plain, unshaded accent1"
    );
    assert_ne!(
        (stroke.r, stroke.g, stroke.b),
        (0x4F, 0x81, 0xBD),
        "sanity check: composing must actually change the color, or this \
         test cannot distinguish the fix from the pre-this-run bug"
    );

    let (_, fill) = *with_fills
        .fills
        .iter()
        .find(|(id, _)| *id == rectangle_5)
        .expect("Rectangle 5 also resolves its own direct solidFill");
    assert_eq!((fill.r, fill.g, fill.b, fill.a), (0x33, 0x33, 0xCC, 255));

    let shape = with_fills
        .scene
        .shapes
        .iter()
        .find(|s| s.id == rectangle_5)
        .expect("Rectangle 5 is also geometry-resolved");
    let (min_x, min_y, max_x, _) = shape.device_aabb();
    let top_row = xenon_layout::math::emu_to_px(min_y) as u32;
    let mid_col = xenon_layout::math::emu_to_px((min_x + max_x) / 2) as u32;

    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert!(
        top_row < h && mid_col < w,
        "sampled point inside the canvas"
    );
    let idx = ((top_row * w + mid_col) * 4) as usize;
    let got = &pixels[idx..idx + 4];

    // This was a 50/50 fill/stroke AA blend before `xenon-raster`'s own
    // `5723e1a` ("pixel-snap hairline strokes to fix boundary-AA
    // dilution") -- see `placeholder_with_no_own_line_color_inherits_its_
    // layout_placeholders_line_color`'s own identical comment for the
    // full account: this shape's own stroke width (9525 EMU) resolves to
    // exactly one device pixel, and `snap_hairline_axis`/
    // `snap_hairline_quad` now snap that boundary-aligned edge to paint
    // one crisp, fully opaque row of the composed stroke's own pure
    // color, not a diluted blend with the fill underneath (confirmed by a
    // full-row scan: every sampled column across the shape's own width
    // matches the pure stroke color exactly, zero deviation).
    let expected: [u8; 3] = [stroke.r, stroke.g, stroke.b];
    for (ch, (&g, &e)) in got[..3].iter().zip(expected.iter()).enumerate() {
        assert!(
            (i16::from(g) - i16::from(e)).abs() <= 4,
            "channel {ch}: got {g}, expected ~{e} (snapped hairline stroke's own \
             pure, unblended composed color, +-4 AA tolerance) -- pixels: {got:?}"
        );
    }
}

// ---------------------------------------------------------------------
// Placeholder line/stroke color *inheritance* (crate::theme::
// resolve_slide_strokes_with_chain, LR-A1 step 3's fill/line/effect
// property category's line half -- the exact `resolve_slide_fills_with_
// chain` sibling, twenty-first run): a shape with a `p:ph` link and no
// line color of its own (direct or style-referenced) resolves the
// matching layout, then master, placeholder's own line color instead.
//
// **Honesty note, same posture as the fill category's own identical
// finding**: a throwaway scan (`crates/xenon-core/examples/
// scratch_stroke_chain_scan.rs`, not committed) of every real, found file
// in `Test_Examples/pptx` and `Test_Examples/google_slides` (234 files,
// 3441 slide parts) for a slide shape with a `p:ph` link, no own line
// color, whose matching layout/master placeholder *does* resolve one
// turned up **zero** hits -- the same pattern the seventeenth run
// documented for fill inheritance: real authoring tools essentially never
// put an explicit `a:ln`/`a:lnRef` line color directly on a master/layout
// **placeholder** shape (position/text-style templates, yes; line color,
// no). Given that, this run's committed regression coverage is a
// minimal, fully-real hand-built OPC package (same `build_zip`-based
// shape as `build_placeholder_fill_inheritance_package`), not a found
// file, and says so here rather than silently claiming otherwise.
// ---------------------------------------------------------------------

/// A minimal, complete package: the slide's title placeholder has its own
/// `a:xfrm`/`prstGeom`/direct `a:solidFill` (red, `accent1`) but no line
/// color of any kind; the matching layout title placeholder has no
/// `a:xfrm` but does carry a direct `a:ln/a:solidFill` (`accent2`,
/// `ED7D31`), wired through the same real slideMaster/theme `clrMap`
/// chain `build_solid_fill_package`/`build_placeholder_fill_inheritance_
/// package` use (`accent1`/`accent2` map to themselves).
fn build_placeholder_stroke_inheritance_package() -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="1828800" cy="914400"/>
</p:presentation>"#;

    // The title placeholder has its own position/size, prstGeom, and a
    // direct fill -- but deliberately NO line color of any kind (no
    // a:ln, no p:style/a:lnRef): the exact gap this fixture targets.
    const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent1"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    // The matching layout placeholder has no xfrm/fill, but does carry a
    // direct a:ln/a:solidFill: the value this fixture's shape should
    // inherit.
    const LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
      <p:spPr>
        <a:ln><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></a:ln>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sldLayout>"#;

    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;

    const MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="FF0000"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XML),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_XML),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ])
}

#[test]
fn placeholder_with_no_own_line_color_inherits_its_layout_placeholders_line_color() {
    let bytes = build_placeholder_stroke_inheritance_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let with_fills = resolve_slide_scene_with_theme(&bytes, &names[0]).expect("resolves");
    assert_eq!(with_fills.scene.shapes.len(), 1);
    assert_eq!(
        with_fills.fills.len(),
        1,
        "the title placeholder's own direct accent1 solidFill resolves normally"
    );
    assert_eq!(
        with_fills.strokes.len(),
        1,
        "the title placeholder has no line color of its own, but must \
         inherit its layout placeholder's a:ln/accent2 solidFill"
    );
    let (_, fill) = with_fills.fills[0];
    let (_, stroke) = with_fills.strokes[0];
    assert_eq!(
        (fill.r, fill.g, fill.b),
        (0xFF, 0x00, 0x00),
        "theme accent1"
    );
    assert_eq!(
        (stroke.r, stroke.g, stroke.b),
        (0xED, 0x7D, 0x31),
        "theme accent2, inherited from the layout placeholder"
    );

    // The real CLI entry point, not just the library resolution function.
    let shape = &with_fills.scene.shapes[0];
    let (min_x, min_y, max_x, _) = shape.device_aabb();
    let top_row = xenon_layout::math::emu_to_px(min_y) as u32;
    let mid_col = xenon_layout::math::emu_to_px((min_x + max_x) / 2) as u32;

    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (192, 96)); // 1828800x914400 EMU / 9525
    assert!(
        top_row < h && mid_col < w,
        "sampled point inside the canvas"
    );
    let idx = ((top_row * w + mid_col) * 4) as usize;
    let got = &pixels[idx..idx + 4];

    // This was a 50/50 fill/stroke AA blend before `xenon-raster`'s own
    // `5723e1a` ("pixel-snap hairline strokes to fix boundary-AA
    // dilution"): the shape's top edge sits exactly on an integer
    // device-pixel boundary, and that commit's whole point was to stop a
    // boundary-aligned hairline stroke's coverage from diluting 50/50
    // across the two neighboring rows the way `tinyskia`'s analytic AA
    // used to spread it — `snap_hairline_axis`/`snap_hairline_quad` now
    // snap the stroke geometry so it paints one crisp, fully opaque row
    // instead (see that commit's own `xenon-raster::backend` doc
    // comments). This test predates that fix (it lives in a different
    // crate than the one that commit touched, so it was never updated
    // alongside it) and was asserting the *old*, now-superseded diluted-
    // blend expectation — a real, if narrow, cross-crate gap the fix
    // itself left behind, caught here by a full `cargo test --workspace`
    // run rather than `cargo test -p xenon-raster` alone. The sampled
    // pixel is now the inherited stroke's own pure color, unblended.
    let got_rgb: [u8; 3] = [got[0], got[1], got[2]];
    assert_eq!(
        got_rgb,
        [stroke.r, stroke.g, stroke.b],
        "the snapped hairline stroke must paint this boundary row as its \
         own full, unblended color (inherited from the layout placeholder's \
         a:ln/accent2), not a diluted 50/50 blend with the fill"
    );
}

/// The simple/chain-only paths must still be unaffected -- they resolve
/// no strokes at all (direct or inherited), same posture as
/// `placeholder_fill_inheritance_is_ignored_by_the_simple_and_chain_only_paths`.
#[test]
fn placeholder_stroke_inheritance_is_ignored_by_the_simple_and_chain_only_paths() {
    let bytes = build_placeholder_stroke_inheritance_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);

    // The simple path resolves neither fills nor strokes -- the title's
    // own accent1 fill never paints, so the center stays white.
    let png_bytes = render_slide_png(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let center = ((h / 2 * w + w / 2) * 4) as usize;
    assert_eq!(
        &pixels[center..center + 4],
        &[255, 255, 255, 255],
        "the simple path never paints fills or strokes -- center stays white"
    );

    let chain_png = render_slide_png_with_chain(&bytes, &names[0]).expect("renders");
    let (_, _, chain_pixels) = decode_png(&chain_png);
    assert_eq!(
        &chain_pixels[center..center + 4],
        &[255, 255, 255, 255],
        "the chain-only path resolves geometry inheritance, not fills or strokes"
    );
}

// ---------------------------------------------------------------------
// Stroke dash (a:prstDash) -- resolved through the real
// render_slide_png_with_theme entry point end to end. A scratch (never-
// committed) scan of every `ppt/slides/slideN.xml` part across all 135
// `Test_Examples/pptx` files found the non-solid `a:prstDash` vocabulary
// used *exclusively* on `p:cxnSp` connector shapes (10 hits, 2 files: 9
// `sysDot` in `oxpt_PB001-Input1.pptx` slide2, 1 `dash` in
// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide10) --
// never on a plain `p:sp`. `xenon-model::tree::ShapeNode` does not model
// `p:cxnSp` yet (the crate's own documented "preserved unknown until its
// ticket lands" gap, unrelated to this run), so those real hits are
// invisible to the lifted `ShapeTree` and cannot exercise this code path
// today -- recorded honestly rather than silently claimed. This fixture
// is hand-built instead, the same honest posture the seventeenth/twenty-
// first runs' own fill/stroke-inheritance fixtures used when no real file
// exercised those particular gaps either.
// ---------------------------------------------------------------------

/// A minimal package: one unfilled rect shape, `a:ln w="19050"` (2px at
/// scale 1.0) with `a:prstDash val="dash"` (4,3 multiples scaled by
/// width_px=2.0 -> an 8px-on/6px-off device pattern) and no
/// `a:solidFill` under `a:ln` (so the stroke paints the renderer's own
/// hardcoded-black default -- this fixture is about the *dash*, not the
/// stroke *color* category, which already has its own committed
/// coverage). Same minimal layout/master/theme skeleton as
/// `build_solid_fill_package`, trimmed of anything schemeClr-dependent
/// since nothing here needs it.
fn build_dashed_stroke_package() -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="1828800" cy="914400"/>
</p:presentation>"#;

    // 192x96 device px at 9525 EMU/px (scale 1.0). Shape off
    // (95250,95250) = (10,10)px, ext (1638300,723900) = (172,76)px -- a
    // 10px margin on every side so the top-edge stroke isn't half-
    // clipped against the canvas boundary (clean, fully-covered pixels
    // to sample against instead of a half-AA edge case).
    const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Dashed"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="95250" y="95250"/><a:ext cx="1638300" cy="723900"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:ln w="19050">
          <a:solidFill><a:srgbClr val="000000"/></a:solidFill>
          <a:prstDash val="dash"/>
        </a:ln>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    const LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
</p:sldLayout>"#;

    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;

    const MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="FF0000"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XML),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_XML),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ])
}

/// The discriminating end-to-end property: a shape stroked with
/// `a:prstDash val="dash"` must leave a real, sampleable gap along its
/// own outline when rendered through the *actual*
/// `render_slide_png_with_theme` entry point -- not just checked at
/// `xenon-raster::backend`'s own unit level (`stroke_quad_dash_leaves_a_
/// real_gap_a_solid_stroke_would_have_painted`), which never exercises
/// `xenon-core::theme`'s `a:ln`/`a:prstDash` XML parsing or the
/// `resolve_slide_stroke_styles` wiring in between.
#[test]
fn real_entry_point_paints_a_genuine_dash_gap_not_a_solid_line() {
    let bytes = build_dashed_stroke_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (192, 96));

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    // Top edge spans device x in [10, 182) at y=10 (off (10,10), ext
    // (172,76)). Dash's 4,3 multiples scaled by width_px=2.0 (a:ln
    // w="19050" = 2px) give an 8px-on/6px-off, 14px-period pattern
    // starting at the path's own start (corners[0], the top-left).
    let on_x = 12u32; // offset 2 from x=10: inside the first [0,8) on-run
    let off_x = 20u32; // offset 10 from x=10: inside the [8,14) off-run
    assert_ne!(
        px(on_x, 10),
        [255, 255, 255, 255],
        "an 'on' sample along the dash pattern must be painted"
    );
    assert_eq!(
        px(off_x, 10),
        [255, 255, 255, 255],
        "an 'off' sample along the same edge must be a real gap, not \
         painted -- proves genuine dashing through the actual \
         render_slide_png_with_theme entry point end to end"
    );
}

// ---------------------------------------------------------------------
// Shape linear gradient fills (crate::theme::{shape_grad_fill,
// resolve_shape_gradient_fill,resolve_slide_gradient_fills},
// xenon_raster::backend::LinearGradient, this run) -- a shape's own
// direct p:spPr/a:gradFill (a:lin only; a:path radial/rect/shape
// gradients remain unresolved), the fill category's own gradient
// sibling to the plain a:solidFill resolve_slide_fills already handles.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/poi_backgrounds.pptx` slide4's "Rectangle 5"
/// (`cNvPr id="6"`): a direct `<a:gradFill><a:gsLst><a:gs pos="0">
/// <a:schemeClr val="tx2"/></a:gs><a:gs pos="100000"><a:schemeClr
/// val="bg1"/></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/>
/// </a:gradFill>` (hand-verified against the raw XML) -- neither stop
/// has any transform ops of its own. The slide's `p:clrMapOvr` is
/// `<a:masterClrMapping/>` (inherits the master's own map unchanged):
/// `tx2` -> `dk2` -> the theme's own `<a:srgbClr val="1F497D"/>`, `bg1`
/// -> `lt1` -> `<a:sysClr val="window" lastClr="FFFFFF"/>` (hand-verified
/// against the raw master/theme XML). `ang=5400000` (90 degrees) is
/// spec05.tex's own gradient worked example's exact angle: "vertical
/// top-to-bottom". This slide has three gradient shapes total (a 3-stop
/// `TextBox 2` and two structurally identical 2-stop rectangles,
/// `Rectangle 5`/`Rectangle 6`, at different positions); `Rectangle 5` is
/// located by its own hand-verified raw-XML geometry (`a:off x="0"
/// y="0"`, `a:ext cx="7467600" cy="1219200"`) rather than an arbitrary
/// index, since [`crate::render::SlideSceneWithFills::gradients`]' own
/// stop lists are already densified by the time this test sees them, so
/// authored stop count (2 vs 3) is no longer a distinguishing signal at
/// this layer.
#[test]
fn real_world_shape_gradient_fill_paints_a_genuine_vertical_transition() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_backgrounds.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide4 = names
        .iter()
        .find(|n| n.ends_with("slide4.xml"))
        .expect("slide4 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide4).expect("resolves");
    let shape = scene
        .scene
        .shapes
        .iter()
        .find(|s| s.device_aabb() == (0, 0, 7_467_600, 1_219_200))
        .expect("Rectangle 5 at its known raw-XML off/ext is geometry-resolved");
    let (_, grad) = scene
        .gradients
        .iter()
        .find(|(id, _)| *id == shape.id)
        .expect("Rectangle 5 resolves a gradient");
    assert_eq!(
        grad.angle_60000ths, 5_400_000,
        "a:lin ang=5400000, spec05.tex's own vertical-top-to-bottom worked example"
    );
    // Densified stop list: first sample must be tx2 (dk2 -> 1F497D), last
    // must be bg1 (lt1 -> FFFFFF) -- the two authored endpoints, exactly
    // (densify_gradient_stops's own endpoint-exactness guarantee).
    let first = grad.stops.first().expect("non-empty");
    let last = grad.stops.last().expect("non-empty");
    assert_eq!(
        (first.color.r, first.color.g, first.color.b),
        (0x1F, 0x49, 0x7D)
    );
    assert_eq!(
        (last.color.r, last.color.g, last.color.b),
        (0xFF, 0xFF, 0xFF)
    );

    let (min_x, min_y, max_x, max_y) = shape.device_aabb();
    let cx = xenon_layout::math::emu_to_px((min_x + max_x) / 2) as u32;
    let top_y = xenon_layout::math::emu_to_px(min_y + (max_y - min_y) / 20) as u32;
    let bottom_y = xenon_layout::math::emu_to_px(max_y - (max_y - min_y) / 20) as u32;

    let png_bytes = render_slide_png_with_theme(&bytes, slide4, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert!(
        cx < w && top_y < h && bottom_y < h,
        "sampled points inside the canvas"
    );
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let top = px(cx, top_y);
    let bottom = px(cx, bottom_y);
    assert!(
        top[0] < bottom[0],
        "top({top:?}, near 1F497D) must be darker than bottom({bottom:?}, near-white FFFFFF) \
         at the shape's own near-top/near-bottom edges"
    );
    // Same y, different x within the shape -- the gradient is purely
    // vertical (ang=90deg), so horizontal position must not matter.
    let left_x = xenon_layout::math::emu_to_px(min_x + (max_x - min_x) / 10) as u32;
    let right_x = xenon_layout::math::emu_to_px(max_x - (max_x - min_x) / 10) as u32;
    let mid_y = xenon_layout::math::emu_to_px((min_y + max_y) / 2) as u32;
    let left = px(left_x, mid_y);
    let right = px(right_x, mid_y);
    assert!(
        left[0].abs_diff(right[0]) <= 2,
        "no meaningful horizontal variation at ang=90deg: left({left:?}) vs right({right:?})"
    );
}

// ---------------------------------------------------------------------
// Shape path (`a:path path="circle"`) gradient fills (crate::theme::
// {shape_path_grad_fill, resolve_shape_path_gradient_fill,
// resolve_slide_path_gradient_fills}, xenon_raster::backend::PathGradient,
// this run) -- a:gradFill's *other* `EG_ShadeProperties` branch,
// deliberately deferred by `real_world_shape_gradient_fill_paints_a_
// genuine_vertical_transition`'s own run (that test's own doc comment:
// "a:lin only; a:path radial/rect/shape gradients remain unresolved").
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide1's "Subtitle 2"
/// placeholder (`cNvPr id="3"`, visible text "Gradient Fill elements",
/// `p:ph type="subTitle" idx="1"`): its own `p:spPr` authors a direct
/// `<a:gradFill flip="none" rotWithShape="1"><a:gsLst><a:gs pos="0">
/// <a:schemeClr val="accent5"/></a:gs><a:gs pos="50000"><a:schemeClr
/// val="accent1"><a:tint val="44500"/><a:satMod val="160000"/>
/// </a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="accent1">
/// <a:tint val="23500"/><a:satMod val="160000"/></a:schemeClr></a:gs>
/// </a:gsLst><a:path path="circle"><a:fillToRect r="100000" b="100000"/>
/// </a:path><a:tileRect l="-100000" t="-100000"/></a:gradFill>`
/// (hand-verified against the raw slide1 XML) -- no `a:lin` anywhere, so
/// before this run's fix this shape resolved no gradient/fill at all
/// (`shape_grad_fill`/`parse_gs_lst_and_lin` both require `a:lin`,
/// returning `None` for an `a:path`-shaped `a:gradFill`) and rendered
/// plain white, showing the slide's own white background through —
/// **this is the exact confirmed real-file bug** this run's own
/// `shape_path_grad_fill`/`resolve_shape_path_gradient_fill`/
/// `resolve_slide_path_gradient_fills` close, and `xenon-raster`'s own
/// `radial_gradient_shader` paints for the first time. The rest of this
/// fixture's own diff against real PowerPoint (real WordArt text-warp
/// effects on the title/footer, `Rectangle 3`'s own gradient TEXT fill
/// via `a:rPr/a:gradFill` — never its own `p:spPr`) is unrelated, out of
/// scope, and untouched by this test.
///
/// The theme's own `<a:accent5><a:srgbClr val="4BACC6"/></a:accent5>`
/// (hand-verified, `ppt/theme/theme1.xml`) is the `pos=0` stop's exact
/// resolved color — no transform ops on that one stop, and
/// `densify_gradient_stops`'s own endpoint-exactness guarantee
/// ([`real_world_shape_gradient_fill_paints_a_genuine_vertical_transition`]'s
/// own doc comment already relies on the identical guarantee) means the
/// densified list's own first sample is this exact color, unchanged.
/// `a:fillToRect r="100000" b="100000"` (`l`/`t` absent, default `0`)
/// collapses the "to rect" to a single point at the shape's own top-left
/// corner (`radial_gradient_shader`'s own doc comment has the exact
/// `l`/`t`/`r`/`b` edge-inset convention this depends on: `l`/`t` stay
/// `0`, `r`/`b` pull the sub-rectangle's right/bottom edges all the way
/// to the left/top ones), so `pos=0` (accent5, fully saturated) is
/// expected at the shape's own top-left corner and `pos=100000`
/// (accent1, `tint=23500` -- 23.5% original blended with 76.5% white per
/// `apply_color_transforms`'s own `Tint` formula) at its farthest
/// (bottom-right) corner — a real, visually checkable corner-to-corner
/// transition, not merely a "some fill exists" smoke check.
#[test]
fn real_world_shape_path_gradient_fill_paints_a_genuine_corner_to_corner_transition() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    assert_eq!(
        scene.path_gradients.len(),
        1,
        "exactly one shape on this slide authors a direct p:spPr/a:gradFill/ \
         a:path (\"Subtitle 2\"); \"Rectangle 3\"'s own gradFill lives on its \
         text runs' a:rPr (WordArt text fill), never its own p:spPr, so it \
         must never appear here, and no other shape on this slide authors a \
         gradFill of any kind"
    );
    let (shape_id, grad) = &scene.path_gradients[0];
    assert_eq!(grad.path_kind, GradientPathKind::Circle);
    assert_eq!(grad.fill_to_rect.l, 0);
    assert_eq!(grad.fill_to_rect.t, 0);
    assert_eq!(grad.fill_to_rect.r, 100_000);
    assert_eq!(grad.fill_to_rect.b, 100_000);
    let first = grad.stops.first().expect("non-empty");
    assert_eq!(
        (first.color.r, first.color.g, first.color.b),
        (0x4B, 0xAC, 0xC6),
        "pos=0 stop is a bare a:schemeClr val=\"accent5\", no transform ops \
         -- must resolve to the theme's own exact accent5 srgbClr"
    );

    let shape = scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == *shape_id)
        .expect("the gradient-bearing shape itself resolves real geometry \
                 (inherited from its own placeholder chain, no direct a:xfrm)");
    let (min_x, min_y, max_x, max_y) = shape.device_aabb();

    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // Inset 5% in from the raw corner on both axes so neither sample lands
    // on the shape's own stroke/border or an antialiased edge pixel --
    // still close enough to each corner (radial parameter t ~= 0.07 near
    // top-left, ~= 0.95 near bottom-right, out of the full 0..1 range) that
    // the expected stop's own color dominates the sample.
    let inset_x = ((max_x - min_x) / 20).max(1);
    let inset_y = ((max_y - min_y) / 20).max(1);
    let tl_x = xenon_layout::math::emu_to_px(min_x + inset_x) as u32;
    let tl_y = xenon_layout::math::emu_to_px(min_y + inset_y) as u32;
    let br_x = xenon_layout::math::emu_to_px(max_x - inset_x) as u32;
    let br_y = xenon_layout::math::emu_to_px(max_y - inset_y) as u32;
    assert!(
        tl_x < w && tl_y < h && br_x < w && br_y < h,
        "sampled points inside the canvas"
    );

    let top_left = px(tl_x, tl_y);
    let bottom_right = px(br_x, br_y);

    assert_ne!(
        top_left, [255, 255, 255, 255],
        "the confirmed bug this run fixes: before this run's own \
         shape_path_grad_fill/radial_gradient_shader, this shape resolved \
         no fill at all and rendered plain white here"
    );
    assert!(
        top_left[0] < 150,
        "top-left corner (pos=0, accent5 4BACC6, R=0x4B=75) must read as a \
         genuinely saturated blue, not a washed-out tint: got {top_left:?}"
    );
    assert!(
        bottom_right[0] > 180 && bottom_right[1] > 180 && bottom_right[2] > 200,
        "bottom-right corner (pos=100000, accent1 tinted 23.5% toward \
         white) must read as a light, near-white blue: got {bottom_right:?}"
    );
    assert!(
        bottom_right[0] > top_left[0] + 40,
        "genuine corner-to-corner transition, not a flat fill: \
         top_left={top_left:?} bottom_right={bottom_right:?}"
    );
}

/// Every LUT stop in `stops` must be one of at most the two authored
/// colors, and any color change between adjacent stops must happen at a
/// **single coincident `pos`** -- i.e. a genuine hard step, never a ramp
/// spread across a span. A third, in-between color anywhere in the list
/// is exactly the blend-band defect
/// [`real_world_coincident_gradient_stops_paint_a_hard_step_not_a_blend_band`]
/// pins.
fn assert_hard_step_lut(stops: &[xenon_raster::backend::GradientStop], what: &str) {
    let mut distinct: Vec<xenon_raster::backend::Rgba8> = Vec::new();
    for s in stops {
        if !distinct.contains(&s.color) {
            distinct.push(s.color);
        }
    }
    assert!(
        distinct.len() <= 2,
        "{what}: both authored stops share one pos, so the densified LUT \
         must carry at most those two colors -- every extra color is a \
         sample from a blend band that should not exist. got {distinct:?}"
    );
    let changes: Vec<usize> = stops
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0].color != w[1].color)
        .map(|(i, _)| i)
        .collect();
    assert!(
        changes.len() <= 1,
        "{what}: at most one color change in the whole LUT, got {changes:?}"
    );
    if let Some(&i) = changes.first() {
        assert_eq!(
            stops[i].pos,
            stops[i + 1].pos,
            "{what}: the color change must sit at one coincident position \
             (a hard step); a change across two different positions is the \
             blend band"
        );
    }
}

/// `Test_Examples/pptx/poi_minimal-gradient-fill-issue.pptx` slide1 is a
/// deliberate degenerate-gradient torture grid: six shapes, each a
/// two-stop `a:gradFill` whose **both `a:gs` share one `pos`** -- three
/// `a:lin` (labelled "linear / 2 steps @ 1 / @ 0 / @ .5") and three
/// `a:path path="circle"` (the same three for "radial"). Coincident stop
/// positions are legal in `a:gsLst` and author a *discontinuity*: strictly
/// before that `pos` the first stop's color, at and after it the second's.
///
/// **The confirmed bug this pins** (root-caused by pixel-diffing this
/// engine's own CLI output against a real PowerPoint 16.0 COM-automation
/// export of this exact file): `xenon_layout::color::
/// densify_gradient_stops` resampled every gradient onto a uniform
/// `GRADIENT_LUT_STEPS`-step ladder, and uniform point sampling cannot
/// represent a discontinuity -- the step at `pos=50000` landed between two
/// adjacent LUT samples and the backend's own stop-to-stop interpolation
/// smeared it into a `100000/64 = 1.5625%`-of-extent ramp. On the two
/// "@ .5" shapes that showed up as a soft diagonal band (linear) and a
/// soft quarter-arc (radial) where PowerPoint paints a clean edge. The
/// "@ 0" and "@ 1" shapes hid the same defect: their step sits on a domain
/// boundary, where a naive answer happens to coincide with the right one
/// (the "@ 1" case) or is confined to one LUT bucket at the very edge (the
/// "@ 0" case).
///
/// Real PowerPoint renders each "@ 0" shape as a flat sheet of the
/// *second* stop's color and each "@ 1" shape as a flat sheet of the
/// *first* stop's -- the boundary-collapse rule `push_hard_step`
/// implements, verified against that export rather than assumed.
///
/// **Out of scope, disclosed, deliberately not asserted here**: the
/// radial shapes also carry `<a:tileRect r="-100000" b="-100000"/>`,
/// which `xenon-raster`'s own `radial_gradient_shader` does not implement
/// -- it places the `pos=100000` ring at the AABB *edge* distance, where
/// the doubled tile puts it at the AABB *diagonal*. Measured against the
/// PowerPoint export, that leaves the radial "@ .5" arc at radius ~71px
/// instead of ~101px in a 144px box. This test therefore asserts the
/// radial step is *hard*, never where it sits; the radius gap is a
/// separate defect needing its own `a:tileRect` work.
#[test]
fn real_world_coincident_gradient_stops_paint_a_hard_step_not_a_blend_band() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_minimal-gradient-fill-issue.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");

    assert_eq!(
        scene.gradients.len(),
        3,
        "three a:lin shapes on this slide (linear @ 1 / @ 0 / @ .5)"
    );
    assert_eq!(
        scene.path_gradients.len(),
        3,
        "three a:path path=\"circle\" shapes (radial @ 1 / @ 0 / @ .5)"
    );
    for (id, grad) in &scene.gradients {
        assert_hard_step_lut(&grad.stops, &format!("a:lin shape {id:?}"));
    }
    for (id, grad) in &scene.path_gradients {
        assert_eq!(grad.path_kind, GradientPathKind::Circle);
        assert_hard_step_lut(&grad.stops, &format!("a:path shape {id:?}"));
    }

    // Exactly one of the three a:lin shapes steps at 50000; the other two
    // step on a domain boundary and so collapse to a single flat color.
    let stepping: Vec<&(ObjectId, xenon_raster::backend::LinearGradient)> = scene
        .gradients
        .iter()
        .filter(|(_, g)| g.stops.windows(2).any(|w| w[0].color != w[1].color))
        .collect();
    assert_eq!(
        stepping.len(),
        1,
        "only the \"linear / 2 steps @ .5\" shape has an interior step; \
         \"@ 0\" and \"@ 1\" collapse to one flat color each"
    );
    let (step_id, step_grad) = stepping[0];
    let boundary = step_grad
        .stops
        .windows(2)
        .find(|w| w[0].color != w[1].color)
        .expect("a color change exists");
    assert_eq!(
        (boundary[0].pos, boundary[1].pos),
        (50_000, 50_000),
        "the hard step sits exactly at the authored pos=50000"
    );
    assert_eq!(
        boundary[0].color.a, 204,
        "the pos=50000 stop authors <a:alpha val=\"80000\"/> -- 80% of 255 \
         rounds to 204, and the hard step must carry that per-stop alpha \
         through verbatim rather than forcing either side opaque"
    );
    assert_eq!(
        (
            boundary[1].color.r,
            boundary[1].color.g,
            boundary[1].color.b,
            boundary[1].color.a
        ),
        (0x51, 0x7C, 0xFC, 255),
        "the other side is a bare <a:srgbClr val=\"517CFC\"/>, fully opaque"
    );

    // Real-pixel proof: scan a text-free row across the stepping shape and
    // count pixels that are neither side's color. A hard edge leaves at
    // most an antialiasing pixel or two; the pre-fix blend band left a run
    // of them (measured 4 on this row, against PowerPoint's 1).
    let shape = scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == *step_id)
        .expect("the stepping shape resolves geometry");
    let (min_x, min_y, max_x, _max_y) = shape.device_aabb();
    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let x0 = xenon_layout::math::emu_to_px(min_x) as u32;
    let x1 = xenon_layout::math::emu_to_px(max_x) as u32;
    // 8px below the shape's own top edge: inside the fill, clear of both
    // the border and the text label lower down.
    let row = xenon_layout::math::emu_to_px(min_y) as u32 + 8;
    assert!(x1 < w && row < h, "sampled row lies inside the canvas");
    let near = |a: [u8; 4], r: u8, g: u8, b: u8| {
        i32::from(a[0]).abs_diff(i32::from(r)) <= 6
            && i32::from(a[1]).abs_diff(i32::from(g)) <= 6
            && i32::from(a[2]).abs_diff(i32::from(b)) <= 6
    };
    let mut in_between = Vec::new();
    for x in (x0 + 2)..(x1 - 2) {
        let p = px(x, row);
        // The dark side composites over white to ~(65,68,73) at 80% alpha.
        let is_dark = near(p, 65, 68, 73);
        let is_blue = near(p, 0x51, 0x7C, 0xFC);
        if !is_dark && !is_blue {
            in_between.push((x, p));
        }
    }
    assert!(
        in_between.len() <= 2,
        "a hard step must leave at most an antialiasing pixel or two \
         between the two colors on this row, not a blend band: {in_between:?}"
    );
    assert!(
        (x0 + 2..x1 - 2).any(|x| near(px(x, row), 65, 68, 73)),
        "the dark side really is painted on this row"
    );
    assert!(
        (x0 + 2..x1 - 2).any(|x| near(px(x, row), 0x51, 0x7C, 0xFC)),
        "the blue side really is painted on this row"
    );
}

/// `Test_Examples/pptx/python-pptx_test_slides.pptx` slide1's "Rounded
/// Rectangle 11" (`cNvPr id="12"`, text "Box 1"): its `p:spPr` has **no**
/// direct fill of any kind (hand-verified against the raw XML -- just
/// `a:xfrm`/`a:prstGeom`), only `<p:style><a:fillRef idx="3">
/// <a:schemeClr val="accent1"/></a:fillRef>...`; `idx="3"` in this file's
/// own real `theme1.xml` `a:fillStyleLst` is a genuine 3-stop `a:gradFill`
/// (`shade`+`satMod` ops on `phClr`, `ang=16200000`, `scaled="0"`) -- the
/// style-ref-only path this run's own `resolve_shape_gradient_fill_full`
/// adds, proven here on a shape with no direct gradFill at all (unlike
/// the sibling direct-gradFill test above). Composed stop colors
/// (`phClr` substituted with `accent1`=`4F81BD`, entry's own ops applied
/// on top) cross-checked directly against `apply_color_transforms`, the
/// same "pin against the pure function" posture other composition tests
/// in this suite already use.
#[test]
fn real_world_style_ref_gradient_resolves_through_the_phclr_slot_with_composed_ops() {
    use xenon_layout::color::apply_color_transforms;
    use xenon_layout::color::ColorTransformOp;

    let Some(bytes) = test_examples_pptx_or_skip("python-pptx_test_slides.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    let shape = scene
        .scene
        .shapes
        .iter()
        .find(|s| {
            s.device_aabb()
                == (
                    5_652_120,
                    5_517_232,
                    5_652_120 + 914_400,
                    5_517_232 + 914_400,
                )
        })
        .expect("Rounded Rectangle 11 at its known raw-XML off/ext is geometry-resolved");
    let (_, grad) = scene
        .gradients
        .iter()
        .find(|(id, _)| *id == shape.id)
        .expect("resolves via the style-ref path (no direct fill on this shape)");
    assert_eq!(grad.angle_60000ths, 16_200_000);
    // Already densified (GRADIENT_LUT_STEPS samples) by the time it
    // reaches SlideSceneWithFills::gradients -- only the first/last
    // samples are guaranteed to land exactly on an authored stop
    // (densify_gradient_stops's own endpoint-exactness guarantee); the
    // third authored stop (pos=100000, same as the last one here since
    // this entry's own last gs is also at pos=100000) is not separately
    // addressable from this densified table.
    let accent1 = (0x4F, 0x81, 0xBD);
    let expected_first = apply_color_transforms(
        accent1,
        &[
            ColorTransformOp::Shade(51_000),
            ColorTransformOp::SatMod(130_000),
        ],
    );
    let expected_last = apply_color_transforms(
        accent1,
        &[
            ColorTransformOp::Shade(94_000),
            ColorTransformOp::SatMod(135_000),
        ],
    );
    let first = grad.stops.first().expect("non-empty");
    let last = grad.stops.last().expect("non-empty");
    assert_eq!(
        (first.color.r, first.color.g, first.color.b),
        (expected_first.r, expected_first.g, expected_first.b)
    );
    assert_eq!(
        (last.color.r, last.color.g, last.color.b),
        (expected_last.r, expected_last.g, expected_last.b)
    );

    // Real-pixel proof: the shape actually paints a genuine gradient
    // (two distinct sample points differ), not a flat/blank fill --
    // through the actual render_slide_png_with_theme entry point.
    let (min_x, min_y, max_x, max_y) = shape.device_aabb();
    let x = xenon_layout::math::emu_to_px((min_x + max_x) / 2) as u32;
    let y1 = xenon_layout::math::emu_to_px(min_y + (max_y - min_y) / 10) as u32;
    let y2 = xenon_layout::math::emu_to_px(max_y - (max_y - min_y) / 10) as u32;
    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert!(
        x < w && y1 < h && y2 < h,
        "sampled points inside the canvas"
    );
    let px = |px_x: u32, px_y: u32| -> [u8; 4] {
        let i = ((px_y * w + px_x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let a = px(x, y1);
    let b = px(x, y2);
    assert_ne!(
        a, b,
        "two distinct sample points inside a real gradient must differ: {a:?} vs {b:?}"
    );
}

/// `Test_Examples/pptx/poi_63200.pptx` slide1's "Oval 5" (inside "Group
/// 4"): its own direct `p:spPr/a:gradFill` is `<a:gradFill flip="none"
/// rotWithShape="1"><a:lin ang="2700000" scaled="1"/><a:tileRect/>
/// </a:gradFill>` -- no `a:gsLst`/`a:gs` at all -- alongside `<p:style>
/// <a:fillRef idx="3"><a:schemeClr val="accent1"/></a:fillRef>...`, whose
/// slot 3 in this file's own real theme is a genuine 3-stop `phClr`
/// gradient. Before the empty-`gsLst` merge
/// ([`xenon_core::theme::resolve_shape_gradient_fill_full`]),
/// `shape_has_any_direct_fill` saw the direct (but stop-less) `a:gradFill`
/// tag and suppressed the style-ref fallback entirely -- this shape
/// rendered as an empty outline (measured against a real PowerPoint 16.0
/// export: 31.260% of slide1's pixels differed by more than 20 on any
/// channel, dropping to 1.745% once this merge landed).
///
/// "Right Arrow 6", the slide's other shape, shares the *identical*
/// `<p:style><a:fillRef idx="3">...` but has no direct `a:gradFill` of its
/// own at all, so it already rendered correctly pre-fix (the plain "no
/// direct fill -> style-ref" path). Real PowerPoint's own export shows
/// Oval 5 painted with a diagonal (top-left lighter, bottom-right darker)
/// gradient, not the theme slot's own native vertical `a:lin ang=5400000`
/// -- confirming ECMA's `CT_GradientFillProperties` treats an absent
/// `a:gsLst` on a direct override as a *partial* override: color stops
/// inherit from the style-ref, but the direct element's own `a:lin@ang`
/// still wins for geometry. Both shapes referencing the very same
/// `fillRef idx="3"` slot but ending up with two different *resolved*
/// angles is exactly what proves that: this test tells them apart by
/// their own resolved angle rather than a hand-derived (group-composed,
/// harder to get byte-exact) `device_aabb`.
#[test]
fn real_world_poi_63200_oval5_empty_gs_lst_gradfill_inherits_style_stops_but_keeps_its_own_diagonal_angle(
) {
    use xenon_layout::color::apply_color_transforms;
    use xenon_layout::color::ColorTransformOp;

    let Some(bytes) = test_examples_pptx_or_skip("poi_63200.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    assert_eq!(
        scene.gradients.len(),
        2,
        "both shapes on this slide resolve a gradient -- Oval 5 via the empty-gsLst merge, \
         Right Arrow 6 via the plain style-ref path"
    );
    let (oval_id, oval_grad) = scene
        .gradients
        .iter()
        .find(|(_, g)| g.angle_60000ths == 2_700_000)
        .expect("Oval 5's own direct a:lin ang=2700000 survives the merge");
    let (_, arrow_grad) = scene
        .gradients
        .iter()
        .find(|(_, g)| g.angle_60000ths == 5_400_000)
        .expect("Right Arrow 6 keeps fillStyleLst[3]'s own native angle -- no direct override");
    // Note: at this layer stops are already densified onto a uniform
    // GRADIENT_LUT_STEPS-sample ladder (see this test's own doc comment
    // and the sibling `real_world_style_ref_gradient_resolves_through_
    // the_phclr_slot_with_composed_ops` test's identical note) -- so
    // `.stops.len()` here is the LUT width, not the 3 authored `a:gs`
    // stops; only the first/last samples are guaranteed to land exactly
    // on an authored endpoint, checked below.
    assert!(
        oval_grad.stops.len() >= 2,
        "a real gradient, densified or not, always has at least two stops"
    );
    assert_eq!(
        oval_grad.stops.len(),
        arrow_grad.stops.len(),
        "both resolve through the same fillStyleLst[3] entry, so the LUT width matches"
    );

    // Cross-check the composed endpoints against the pure function --
    // fillStyleLst[3]'s own <a:gs pos="0"> is phClr + satMod 103000 +
    // lumMod 102000 + tint 94000; <a:gs pos="100000"> is phClr + lumMod
    // 99000 + satMod 120000 + shade 78000 -- composed with the shape's
    // own <a:fillRef idx="3"><a:schemeClr val="accent1"/></a:fillRef>
    // (accent1 = 4472C4, no ops of its own). Already densified
    // (GRADIENT_LUT_STEPS samples) by the time it reaches this table --
    // only the first/last samples are guaranteed to land exactly on an
    // authored stop, same posture as this file's other gradient tests.
    let accent1 = (0x44, 0x72, 0xC4);
    let expected_first = apply_color_transforms(
        accent1,
        &[
            ColorTransformOp::SatMod(103_000),
            ColorTransformOp::LumMod(102_000),
            ColorTransformOp::Tint(94_000),
        ],
    );
    let expected_last = apply_color_transforms(
        accent1,
        &[
            ColorTransformOp::LumMod(99_000),
            ColorTransformOp::SatMod(120_000),
            ColorTransformOp::Shade(78_000),
        ],
    );
    let first = oval_grad.stops.first().expect("non-empty");
    let last = oval_grad.stops.last().expect("non-empty");
    assert_eq!(
        (first.color.r, first.color.g, first.color.b),
        (expected_first.r, expected_first.g, expected_first.b)
    );
    assert_eq!(
        (last.color.r, last.color.g, last.color.b),
        (expected_last.r, expected_last.g, expected_last.b)
    );

    // Real-pixel proof, both halves of the fix: (1) the interior really
    // paints now (not the pre-fix empty outline: real PowerPoint's own
    // export has this shape's center at a saturated blue, never white),
    // and (2) the gradient runs along the shape's own diagonal a:lin
    // ang=2700000 (top-left lighter, bottom-right darker) rather than
    // fillStyleLst[3]'s native vertical ang=5400000 (which would leave
    // top-left and top-right roughly equal) -- measured directly against
    // a real PowerPoint 16.0 export at these same four corners.
    let shape = scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == *oval_id)
        .expect("Oval 5's own geometry resolves");
    let (min_x, min_y, max_x, max_y) = shape.device_aabb();
    let inset_x = (max_x - min_x) / 5;
    let inset_y = (max_y - min_y) / 5;
    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let px = |px_x: u32, px_y: u32| -> [u8; 4] {
        let i = ((px_y * w + px_x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let px_at = |x_emu: i64, y_emu: i64| -> [u8; 4] {
        let x = xenon_layout::math::emu_to_px(x_emu) as u32;
        let y = xenon_layout::math::emu_to_px(y_emu) as u32;
        assert!(x < w && y < h, "sampled point ({x},{y}) lies inside the canvas");
        px(x, y)
    };
    let center = px_at((min_x + max_x) / 2, (min_y + max_y) / 2);
    assert_ne!(
        center, [255, 255, 255, 255],
        "the interior really paints now -- pre-fix this was a pure-white empty outline"
    );
    let top_left = px_at(min_x + inset_x, min_y + inset_y);
    let bottom_right = px_at(max_x - inset_x, max_y - inset_y);
    assert!(
        top_left[0] > bottom_right[0] && top_left[1] > bottom_right[1] && top_left[2] > bottom_right[2],
        "a diagonal (ang=2700000) gradient must be lighter at the top-left corner and darker \
         at the bottom-right; a vertical (ang=5400000, the theme slot's own native angle) \
         would not show this: top_left={top_left:?} bottom_right={bottom_right:?}"
    );
}

/// `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide4's "Titel 1" title
/// placeholder: `<p:spPr/>` is empty (hand-verified against the raw XML
/// -- no direct fill of any kind), but its matching `slideLayout4.xml`
/// title placeholder has a direct 3-stop `a:gradFill` (`accent6` +
/// `lumMod`/`lumOff`/`shade`/`satMod` ops, `ang=5400000`). This is
/// `resolve_slide_gradient_fills_with_chain`'s own genuine inheritance
/// path (not the direct or style-ref path both already covered above) --
/// the same real file also incidentally caught a real bug in this exact
/// chain logic during development (a *different* shape on this same
/// slide, "Inhaltsplatzhalter 2"/"3", has an empty `p:spPr` too but
/// their own matching layout placeholders have no fill either, so they
/// correctly resolve nothing; the bug this test's own existence guards
/// against was a shape with a direct *unsupported* fill of its own, e.g.
/// `a:blipFill`, incorrectly inheriting anyway -- see
/// `poi_backgrounds.pptx` slide3's own case, not reachable from this
/// file, hence the separate unit tests in `theme.rs` for that exact
/// scenario).
#[test]
fn real_world_gradient_chain_inherits_a_placeholder_gradient_from_the_layout() {
    use xenon_layout::color::apply_color_transforms;
    use xenon_layout::color::ColorTransformOp;

    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide4 = names
        .iter()
        .find(|n| n.ends_with("slide4.xml"))
        .expect("slide4 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide4).expect("resolves");
    // The title placeholder's own device geometry (its p:ph inherits its
    // xfrm from the layout too, same LR-A1 step 3 machinery already
    // proven for geometry) -- found by angle rather than an assumed
    // index, since this slide has several placeholders and only the
    // title one resolves a gradient.
    let (_, grad) = scene
        .gradients
        .iter()
        .find(|(_, g)| g.angle_60000ths == 5_400_000)
        .expect("the title placeholder inherits the layout's own gradient");
    assert_eq!(
        grad.stops.len(),
        65,
        "densified, GRADIENT_LUT_STEPS + 1 samples"
    );

    let accent6 = (0xF7, 0x96, 0x46);
    let expected_first = apply_color_transforms(
        accent6,
        &[
            ColorTransformOp::LumMod(40_000),
            ColorTransformOp::LumOff(60_000),
            ColorTransformOp::Shade(30_000),
            ColorTransformOp::SatMod(115_000),
        ],
    );
    let expected_last = apply_color_transforms(
        accent6,
        &[
            ColorTransformOp::LumMod(40_000),
            ColorTransformOp::LumOff(60_000),
            ColorTransformOp::Shade(100_000),
            ColorTransformOp::SatMod(115_000),
        ],
    );
    let first = grad.stops.first().expect("non-empty");
    let last = grad.stops.last().expect("non-empty");
    assert_eq!(
        (first.color.r, first.color.g, first.color.b),
        (expected_first.r, expected_first.g, expected_first.b)
    );
    assert_eq!(
        (last.color.r, last.color.g, last.color.b),
        (expected_last.r, expected_last.g, expected_last.b)
    );
}

/// Real-file-caught regression: `Test_Examples/pptx/lo_sd_tdf114848.pptx`
/// slide1 has a shape whose own `p:spPr/a:ln` fill choice is a real
/// `a:gradFill` (a gradient-stroked outline, `a:path path="rect"` with
/// three `accent1`-based stops -- hand-verified against the raw XML).
/// Before the fix this test originally pinned, `shape_line_solid_fill`'s
/// whole-`a:ln`-span `color_ref_in` scan mistook the gradient's own first
/// stop (`accent1`+`tint 66000`+`satMod 160000`) for `a:ln`'s own direct
/// solid color, resolving a fabricated flat stroke color for a shape
/// whose real outline this engine doesn't support painting at all
/// (gradient-stroked outlines are out of scope, same as gradient/
/// pattern-filled shape interiors before their own tickets landed).
///
/// **FIX-PLAN-001 \S2.3 update**: this shape's own `a:gradFill`-stroked
/// `a:ln` is a real, direct line (`shape_has_any_real_line` correctly
/// says so) -- it must still never resolve the fabricated gradient-stop
/// color (the original regression this test protects against), but it no
/// longer resolves to *no stroke at all* either: a real line this engine
/// can't paint the true appearance of now resolves `IMPLICIT_LINE_COLOR`
/// (black) instead, on the same "real PowerPoint never omits an authored
/// line just because Xenon can't resolve its exact color" reasoning
/// `theme.rs`'s own `resolve_slide_strokes_with_chain_a_direct_
/// unsupported_line_fill_suppresses_inheritance` already pins for the
/// hand-built version of this exact shape. Asserting the resolved
/// color is exactly black inherently also proves it is *not* the
/// fabricated gradient-stop color (a resolved color cannot be both), so
/// this one assertion covers both properties without needing to
/// independently recompute the old bug's exact phantom RGB value.
#[test]
fn real_world_gradient_stroked_outline_resolves_no_fabricated_solid_color() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    let shape = scene
        .scene
        .shapes
        .iter()
        .find(|s| {
            s.device_aabb()
                == (
                    1_371_600,
                    3_886_200,
                    1_371_600 + 6_400_800,
                    3_886_200 + 1_752_600,
                )
        })
        .expect("the gradient-stroked shape at its known raw-XML off/ext is geometry-resolved");
    let resolved_stroke = scene.strokes.iter().find(|(id, _)| *id == shape.id);
    match resolved_stroke {
        None => panic!(
            "a real (if unsupported) a:gradFill-stroked a:ln must resolve the implicit \
             default color, not nothing at all (FIX-PLAN-001 \\S2.3)"
        ),
        Some((_, rgb)) => {
            assert_eq!(
                (rgb.r, rgb.g, rgb.b, rgb.a),
                (0, 0, 0, 255),
                "a real a:gradFill-stroked a:ln (unsupported, but genuinely present) must \
                 resolve IMPLICIT_LINE_COLOR (black) -- this also proves it is not the \
                 fabricated color mined from the gradient's own first stop, the original \
                 regression this test protects against: {rgb:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------
// p:bgRef's "1000-offset bgFillStyleLst" style-matrix indirection
// (crate::theme::{bg_style_ref,bg_style_slot_phclr_ops,resolve_bg_full},
// this run) -- the twenty-sixth run's own deliberately deferred gap: a
// background whose p:bg uses p:bgRef (not p:bgPr) now resolves through
// the theme's style-matrix, including the `idx > 1000` case that
// addresses a dedicated a:bgFillStyleLst rather than the shared
// a:fillStyleLst shapes' own a:fillRef/a:lnRef already use.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/poi_ca.ubc.cs.people_~emhill_presentations_
/// HowWeRefactor.pptx`: neither slide1 nor its slideLayout authors a
/// `p:bg` at all; `slideMaster1.xml` has `<p:bg><p:bgRef idx="1001">
/// <a:schemeClr val="bg2"/></p:bgRef></p:bg>` (hand-verified against the
/// raw XML), exercising the `idx > 1000` half of the "1000-offset"
/// convention: `idx - 1000 = 1` addresses the theme's own dedicated
/// `a:bgFillStyleLst`'s 1st entry, `<a:solidFill><a:schemeClr
/// val="phClr"/></a:solidFill>` -- a bare `phClr` substitution with no
/// ops of its own. `p:clrMap` on this master maps `bg2` to `dk2`, and the
/// theme's own `a:clrScheme` resolves `dk2` to a literal `<a:srgbClr
/// val="000000"/>` -- so the whole chain composes to plain opaque black.
/// Before this run, `bg_solid_fill` returned `None` for every level (a
/// `p:bgRef`-only `p:bg` has no `p:bgPr` at all), so this exact real file
/// silently fell all the way through SPEC-04's chain to the white
/// default; this test pins the corrected, resolved black instead, both
/// as the resolved `SlideSceneWithFills::background` value and as the
/// actual rendered PNG's own pixel data (through the real
/// `render_slide_png_with_theme` entry point, not just the intermediate
/// resolver).
#[test]
fn real_world_bgref_over_1000_resolves_through_the_dedicated_bg_fill_style_lst() {
    let Some(bytes) =
        test_examples_pptx_or_skip("poi_ca.ubc.cs.people_~emhill_presentations_HowWeRefactor.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    assert_eq!(
        (scene.background.r, scene.background.g, scene.background.b),
        (0, 0, 0),
        "master's p:bgRef idx=1001 -> bgFillStyleLst[1] (phClr, no ops) \
         substituted with bg2 -> clrMap dk2 -> theme srgbClr 000000"
    );

    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let corner_idx = 0usize; // (0,0): always background, never a shape.
    assert_eq!(
        &pixels[corner_idx..corner_idx + 4],
        &[0, 0, 0, 255],
        "the rendered PNG's own top-left corner pixel, {w}x{h}"
    );
}

// ---------------------------------------------------------------------
// p:clrMapOvr (SPEC-04 LR-REQ-16) -- crate::theme::{read_clr_map_ovr,
// effective_clr_map, effective_clr_map_chained}. The thirty-seventh run
// wired this into crate::theme::resolve_slide_background ONLY, per-part
// and always relative to the master, on the strength of a corpus scan
// that concluded no real file exercised a visible difference. Both halves
// of that conclusion were wrong, and the file that disproves them is
// Test_Examples/pptx/lo_sd_layout-clrmap-override.pptx (see the real-file
// test below, and crate::theme::effective_clr_map_chained's own doc
// comment): the map is now chained slide -> layout -> master and threaded
// through every color category on the slide, not just the p:bg chain.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/poi_themes.pptx`'s `ppt/slideLayouts/
/// slideLayout47.xml` (hand-verified against the raw XML): a real,
/// authored `<p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1"
/// bg2="dk2" tx2="lt2" accent1="accent1" .../></p:clrMapOvr>` -- a real
/// "dark variant" layout override (bg/tx slots flipped, accent/hlink
/// slots left identity). Proves `read_clr_map_ovr` parses a genuine
/// found-file element, not just a hand-built fixture.
#[test]
fn real_world_read_clr_map_ovr_parses_a_genuine_dark_variant_override() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_themes.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let layout = package
        .part("/ppt/slideLayouts/slideLayout47.xml")
        .expect("slideLayout47 present");
    let tree = layout.xml(&XmlLimits::default()).expect("parses");
    let map = xenon_core::theme::read_clr_map_ovr(tree)
        .expect("a real <a:overrideClrMapping/> is present on this real layout");
    assert_eq!(map.resolve("bg1"), Some("dk1"));
    assert_eq!(map.resolve("tx1"), Some("lt1"));
    assert_eq!(map.resolve("bg2"), Some("dk2"));
    assert_eq!(map.resolve("tx2"), Some("lt2"));
    assert_eq!(
        map.resolve("accent1"),
        Some("accent1"),
        "accent slots are left identity in this real override"
    );
}

/// `Test_Examples/pptx/lo_sd_layout-clrmap-override.pptx` slide1 -- the
/// real-file **visible-difference** proof the thirty-seventh run believed
/// did not exist in this corpus. `ppt/slideLayouts/slideLayout1.xml`
/// authors `<p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1"
/// bg2="dk2" tx2="lt2" accent1="accent1" .../></p:clrMapOvr>`, the slide
/// authors an explicit `<a:masterClrMapping/>`, and no level in the chain
/// authors a `p:bg` at all.
///
/// **Every expected value below is read off real PowerPoint's own render**
/// of this deck (the COM-exported ground-truth PNG), never captured from
/// this renderer's own output: PowerPoint paints the slide black, the
/// `bg1`-filled rectangle black with a white `tx1` outline, the
/// `tx1`-filled one white, the `bg2`-filled one `44546A` with an `E7E6E6`
/// `tx2` outline -- and leaves the two identity-mapped accent rectangles
/// at `4472C4`/`ED7D31`, the fixture's own built-in control. Before this
/// change every one of those was the *un*-inverted color and 97% of the
/// slide's pixels were wrong (fidelity score 573 -> 5.0, SSIM 0.019 ->
/// 0.965).
#[test]
fn real_world_layout_clr_map_ovr_inverts_the_slides_own_bg_and_tx_colors() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_layout-clrmap-override.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");

    assert_eq!(
        (
            scene.background.r,
            scene.background.g,
            scene.background.b,
            scene.background.a
        ),
        (0, 0, 0, 255),
        "no level authors a p:bg, so the implicit default bg1 applies -- through \
         the layout's own override that is dk1 (black), which is what PowerPoint \
         paints; this returned white before"
    );

    let fill_of = |id: u32| {
        let oid = ObjectId::derive_shape(slide1, id);
        scene
            .fills
            .iter()
            .find(|(i, _)| *i == oid)
            .map(|(_, c)| (c.r, c.g, c.b))
            .unwrap_or_else(|| panic!("shape {id} must resolve a fill"))
    };
    let stroke_of = |id: u32| {
        let oid = ObjectId::derive_shape(slide1, id);
        scene
            .strokes
            .iter()
            .find(|(i, _)| *i == oid)
            .map(|(_, c)| (c.r, c.g, c.b))
            .unwrap_or_else(|| panic!("shape {id} must resolve a stroke"))
    };

    // id=2 "Rectangle bg1": bg1 fill + tx1 outline, both inverted.
    assert_eq!(fill_of(2), (0, 0, 0), "bg1 -> dk1");
    assert_eq!(stroke_of(2), (255, 255, 255), "tx1 -> lt1");
    // id=3 "Rectangle tx1": the exact mirror image.
    assert_eq!(fill_of(3), (255, 255, 255), "tx1 -> lt1");
    assert_eq!(stroke_of(3), (0, 0, 0), "bg1 -> dk1");
    // id=4 "Rectangle bg2": the second mapped pair, non-monochrome so it
    // cannot pass by accident the way a black/white flip might.
    assert_eq!(fill_of(4), (0x44, 0x54, 0x6A), "bg2 -> dk2");
    assert_eq!(stroke_of(4), (0xE7, 0xE6, 0xE6), "tx2 -> lt2");
    // ids 5/6: the fixture's own control -- accent slots map to themselves
    // in this override, so these must be byte-identical before and after.
    assert_eq!(fill_of(5), (0x44, 0x72, 0xC4), "accent1 stays identity");
    assert_eq!(fill_of(6), (0xED, 0x7D, 0x31), "accent2 stays identity");

    // The actual CLI entry point's own real PNG bytes, top-left corner:
    // background, and the single pixel most obviously wrong before.
    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (_w, _h, pixels) = decode_png(&png_bytes);
    assert_eq!(
        &pixels[0..4],
        &[0, 0, 0, 255],
        "real PNG bytes, not just the resolved scene"
    );
}

/// `Test_Examples/pptx/poi_themes.pptx` slide9 (uses `slideLayout47`,
/// proven above to carry a real, non-identity `p:clrMapOvr`) -- the
/// **"authored but unresolvable"** half of `crate::theme::
/// has_authored_bg`'s split, pinned as a deliberate non-regression: this
/// layout's own `p:bg` is `<p:bgRef idx="1003"><a:schemeClr val="bg2"/>
/// </p:bgRef>`, and `idx=1003` addresses this theme's own
/// `a:bgFillStyleLst` position 3, which is a `blipFill` (a duotone
/// picture pattern), not a plain `phClr` `solidFill` -- out of scope for
/// an unrelated, pre-existing reason (`resolve_bg_full`/
/// `bg_style_slot_phclr_ops` only resolve a plain `phClr` solid style-list
/// entry). Because a `p:bg` **is** authored here, the chained-map change
/// must NOT reach for the `bg1` implicit default (which under this
/// layout's dark override would paint the slide black); PowerPoint paints
/// neither black nor white here but the picture pattern we still cannot
/// resolve, so opaque white stays the honest placeholder and this slide's
/// pixels are unchanged by this run.
///
/// **This test's name and doc previously claimed `clrMapOvr` was inert on
/// every real file in the corpus** ("a from-scratch scan of all 235
/// `Test_Examples` files ... found no file where `clrMapOvr` currently
/// changes any visible output at all"). That scan's conclusion was false:
/// `lo_sd_layout-clrmap-override.pptx` is such a file, PowerPoint's own
/// render of it inverts nearly every pixel, and the real-file test just
/// above now pins it. Retargeted rather than deleted -- the *assertion*
/// here was always a correct and useful non-regression guard; only the
/// "and no such file exists" framing around it was wrong.
#[test]
fn real_world_clr_map_ovr_authored_but_unresolvable_bg_stays_white_not_the_bg1_default() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_themes.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide9 = names
        .iter()
        .find(|n| n.ends_with("slide9.xml"))
        .expect("slide9 present");
    let scene = resolve_slide_scene_with_theme(&bytes, slide9).expect("resolves");
    assert_eq!(
        (
            scene.background.r,
            scene.background.g,
            scene.background.b,
            scene.background.a
        ),
        (255, 255, 255, 255),
        "the layout's own bgRef targets a blipFill style-list slot, still \
         unresolved for a reason unrelated to clrMapOvr -- an authored-but-\
         unresolvable background keeps the conservative white placeholder \
         and must never fall through to the bg1 implicit default, which \
         this layout's dark override would send to black"
    );
    // Deliberately NOT asserted here: the top-left *painted* pixel. This
    // slide's layout also carries a decorative duotone picture background
    // whose two `phClr` colors resolve through the color map, so what lands
    // in that corner is the picture, not `scene.background` -- a different
    // code path with a different (and here correct) answer. Pinning a
    // specific RGB there would be capturing this renderer's own output as
    // its own expectation, with no PowerPoint render of slide9 to check it
    // against. The `scene.background` assertion above is the real contract
    // and is decidable from the XML alone. (Qualitatively the picture does
    // now paint dark, which is what this layout's own slide titles itself
    // "Darker background" for.)
    let png_bytes = render_slide_png_with_theme(&bytes, slide9, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    assert_eq!(pixels.len(), 960 * 720 * 4, "a real, fully-painted frame");
}

// ---------------------------------------------------------------------
// p:bg/p:bgRef -> theme a:gradFill style-matrix slot, real-world proof.
//
// Before this slice, `crate::theme::resolve_bg_full` resolved a `p:bgRef`
// only when the addressed `a:bgFillStyleLst`/`a:fillStyleLst` slot was a
// plain `phClr` `a:solidFill` (`bg_style_slot_phclr_ops`); a `gradFill`
// slot fell silently through to the next chain level, or to the terminal
// default, and the canvas painted flat. A from-scratch rels-following
// scan of all 235 `Test_Examples/pptx` decks (676 slide-level background
// resolutions, each slide -> its own layout -> master -> theme) found
// exactly five slides across two decks where that is what the *winning*
// background level does; all five are pinned below, each against
// PowerPoint's own COM-automation export of the same slide.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/poi_themes.pptx` slide4 (and its identical
/// sibling slide6) -- the **`a:lin` half** of the `p:bgRef` gradient-slot
/// fix, and the pixel-exact one.
///
/// Chain (confirmed by following the real rels, not assumed): slide4 ->
/// `slideLayout28.xml` -> `slideMaster3.xml` -> `theme3.xml`. Neither the
/// slide nor the layout authors a `p:bg`; the **master** authors
/// `<p:bg><p:bgRef idx="1002"><a:schemeClr val="bg2"/></p:bgRef></p:bg>`,
/// and `idx=1002` addresses `theme3.xml`'s own `a:bgFillStyleLst`
/// position 2 -- a three-stop `a:gradFill` (`pos` 0 / 62000 / 100000, each
/// stop a `phClr` carrying its own `shade`/`tint`/`satMod`/`lumMod`
/// chain) with `<a:lin ang="5400000" scaled="0"/>`. The `p:bgRef`'s own
/// `bg2` resolves through that master's `p:clrMap` to `theme3`'s `lt2`
/// (`CAF278`), substitutes for every stop's `phClr`, and each stop's own
/// op chain composes on top -- exactly the composition `resolve_bg_full`
/// already performs for a *solid* slot, applied per stop.
///
/// Before this slice both slides rendered a flat white canvas. The four
/// corner samples below are **byte-identical to PowerPoint's own export**
/// of this slide, which is what makes this the fixture that proves the
/// whole path -- slot lookup, `phClr` substitution, op-chain composition,
/// densification, and the full-canvas paint -- and not just that
/// something non-white now appears.
#[test]
fn real_world_bg_ref_lin_gradient_slot_paints_the_masters_linear_background() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_themes.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide4 = names
        .iter()
        .find(|n| n.ends_with("slide4.xml"))
        .expect("slide4 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide4).expect("resolves");
    assert!(
        scene.background_gradient.is_some(),
        "the master's bgRef addresses an a:lin gradFill slot, so the linear \
         carrier must be populated"
    );
    assert!(
        scene.background_path_gradient.is_none(),
        "EG_ShadeProperties is a choice -- an a:lin slot must never also \
         populate the a:path carrier"
    );

    let png_bytes = render_slide_png_with_theme(&bytes, slide4, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    let px = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // All four corners are bare background in both renders (this slide's
    // own content is a centered white card). Every value below is
    // PowerPoint's own exported pixel at that coordinate, verbatim.
    assert_eq!(
        px(2, 2),
        [194, 243, 95, 255],
        "top-left: pos-0 stop, was flat white before this slice"
    );
    assert_eq!(px(957, 2), [200, 244, 111, 255], "top-right");
    assert_eq!(
        px(2, 717),
        [128, 163, 61, 255],
        "bottom-left: pos-100000 end"
    );
    assert_eq!(px(957, 717), [141, 172, 81, 255], "bottom-right");
}

/// `Test_Examples/pptx/poi_themes.pptx` slide3 -- the **`a:path
/// path="circle"` half**, on a deck whose author labelled this exact
/// slide "Radial Gradient Fill On Slide Layout".
///
/// Chain: slide3 -> `slideLayout6.xml` -> `slideMaster1.xml` ->
/// `theme1.xml`. The **layout** authors `<p:bg><p:bgRef idx="1003">
/// <a:schemeClr val="bg2"/></p:bgRef></p:bg>`; `idx=1003` addresses
/// `theme1.xml`'s `a:bgFillStyleLst` position 3, a two-stop `a:gradFill`
/// (`phClr`+`tint 80000`+`satMod 300000` at `pos=0`, `phClr`+`shade
/// 30000`+`satMod 200000` at `pos=100000`) whose shade geometry is
/// `<a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000"
/// b="50000"/></a:path>` -- a centred point focus. `bg2` maps to `lt2`
/// (`EEECE1`).
///
/// **Exactly matched**: the centre pixel (the `pos=0` stop, `252,247,221`)
/// and all four corners (the `pos=100000` stop, `143,140,127`), each
/// byte-identical to PowerPoint's own export -- so the stop colours, the
/// `phClr` substitution, the op composition and the focus placement are
/// all right.
///
/// **Deliberately not asserted**: the mid-edge and mid-quadrant pixels.
/// `xenon_raster::backend::radial_gradient_shader` is a *disclosed v1
/// approximation* (its own doc comment says so, and this slice reuses it
/// unchanged rather than forking a second copy for backgrounds): it
/// stretches a unit circle so the last stop lands on the bounding box's
/// own edge **midpoints**, whereas real PowerPoint grows self-similar
/// rings that reach the last stop at the **corners**. Measured against
/// PowerPoint's export of this slide, that costs up to 25/255 per channel
/// away from the centre and the corners -- e.g. at (300,200) Xenon paints
/// `199,195,175` where PowerPoint paints `222,218,195`. Pinning those
/// pixels would pin the approximation, not the contract; refining the
/// shader is its own ticket, shared with the per-shape `path_gradients`
/// that already depend on it.
#[test]
fn real_world_bg_ref_path_gradient_slot_paints_the_layouts_radial_background() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_themes.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide3 = names
        .iter()
        .find(|n| n.ends_with("slide3.xml"))
        .expect("slide3 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide3).expect("resolves");
    let grad = scene
        .background_path_gradient
        .as_ref()
        .expect("the layout's bgRef addresses an a:path circle gradFill slot");
    assert_eq!(grad.path_kind, GradientPathKind::Circle);
    assert_eq!(
        (
            grad.fill_to_rect.l,
            grad.fill_to_rect.t,
            grad.fill_to_rect.r,
            grad.fill_to_rect.b
        ),
        (50_000, 50_000, 50_000, 50_000),
        "the theme entry's own a:fillToRect, carried through verbatim"
    );
    assert!(
        scene.background_gradient.is_none(),
        "an a:path slot must never also populate the a:lin carrier"
    );

    let png_bytes = render_slide_png_with_theme(&bytes, slide3, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    let px = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // Centre = the pos-0 stop; all four corners = the pos-100000 stop.
    // Every value is PowerPoint's own exported pixel, verbatim.
    assert_eq!(
        px(479, 359),
        [252, 247, 221, 255],
        "focus centre: phClr(EEECE1) + tint 80000 + satMod 300000"
    );
    for (x, y) in [(2, 2), (957, 2), (2, 717), (957, 717)] {
        assert_eq!(
            px(x, y),
            [143, 140, 127, 255],
            "corner ({x},{y}): phClr(EEECE1) + shade 30000 + satMod 200000, \
             flat white before this slice"
        );
    }
}

/// `Test_Examples/pptx/poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx`
/// slides 2 and 3 -- the deck this slice was opened for, and the one where
/// the bug was not merely a wrong colour but *illegibility*.
///
/// Chain: both slides -> `slideLayout4.xml` -> `slideMaster1.xml` ->
/// `theme1.xml`. Neither slide authors a `p:bg`; the layout authors
/// `<p:bg><p:bgRef idx="1002"><a:schemeClr val="bg1"/></p:bgRef></p:bg>`,
/// and `idx=1002` addresses `theme1.xml`'s `a:bgFillStyleLst` position 2:
/// a three-stop `a:gradFill` (`phClr`+`tint 55000`+`satMod 300000` at
/// `pos=0`; `phClr`+`tint 65000`+`satMod 300000` at `pos=40000`;
/// `phClr`+`shade 65000`+`satMod 300000` at `pos=100000`) with
/// `<a:path path="circle"><a:fillToRect l="65000" b="98000"/></a:path>`
/// -- an off-centre focus in the top-right. That layout also carries
/// `<p:clrMapOvr><a:overrideClrMapping bg1="dk1" .../>`, so the `p:bgRef`'s
/// own `bg1` resolves through *the layout's own* effective map to `dk1`
/// (`sysClr windowText`, `lastClr 000000`) -- black, not the master map's
/// white. `resolve_slide_background_gradient` already gave each chain
/// level its own `effective_clr_map`, so this needs nothing from the
/// separate `p:clrMapOvr` chaining work on `fix/clrmapovr-g7`.
///
/// Before this slice the layout's `p:bgRef` resolved to nothing, the chain
/// fell through to the master's own `bgRef idx="1001"` (a plain solid
/// slot, `bg1 -> lt1 -> FFFFFF`), and the canvas painted white -- under
/// that same dark `p:clrMapOvr` the body text resolves to white too, so
/// these two slides rendered white-on-white.
///
/// Asserted: the resolved stop colours and geometry (decidable from the
/// XML alone), and the focus pixel -- the slide's top-right corner, where
/// this engine and PowerPoint both paint the `pos=0` stop's
/// `179,179,179`. That value is itself independently derivable: `tint`
/// is a linear-light blend toward white (`xenon_layout::color`'s own
/// documented, corpus-verified reading), so black at 55% tint is linear
/// 0.45, sRGB-encoded to 179; `satMod` is a no-op on an achromatic
/// colour. PowerPoint's own export peaks at exactly 179 there.
///
/// Per-pixel agreement away from the focus is pinned where it belongs, in
/// `render_path_gradient_e2e.rs` (26 samples per slide, read off the
/// export). This slot's `a:fillToRect` is a real *rectangle* (35% x 2% of
/// the canvas), but PowerPoint neither fills it with the `pos=0` colour nor
/// radiates from its middle: the export is a **focal** gradient whose focus
/// is the rectangle's top-right *corner*, ending on the circle through the
/// slide's corners (`xenon_raster::backend::radial_gradient_shader`, fitted
/// to 0.29 of a code value). The rectangle's own middle `(792, 7)` is
/// therefore not the first stop -- the export has 171 there, eight levels
/// below the peak -- and is asserted as such below.
#[test]
fn real_world_geom_lec1_layout_bg_ref_radial_slot_replaces_the_white_canvas() {
    let Some(bytes) =
        test_examples_pptx_or_skip("poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);

    for slide_name in ["slide2.xml", "slide3.xml"] {
        let slide = names
            .iter()
            .find(|n| n.ends_with(slide_name))
            .unwrap_or_else(|| panic!("{slide_name} present"));

        let scene = resolve_slide_scene_with_theme(&bytes, slide).expect("resolves");
        let grad = scene
            .background_path_gradient
            .as_ref()
            .unwrap_or_else(|| panic!("{slide_name}: layout4's bgRef idx=1002 must resolve"));
        assert_eq!(grad.path_kind, GradientPathKind::Circle);
        assert_eq!(
            (
                grad.fill_to_rect.l,
                grad.fill_to_rect.t,
                grad.fill_to_rect.r,
                grad.fill_to_rect.b
            ),
            (65_000, 0, 0, 98_000),
            "{slide_name}: a:fillToRect's authored l/b, with t/r at ECMA's own 0 default"
        );
        // Densified endpoints (`densify_gradient_stops` samples the
        // authored stops; the first and last samples are the endpoint
        // colours themselves). bg1 -> layout override dk1 -> black, then
        // each stop's own op chain.
        let first = grad.stops.first().expect("at least one stop");
        let last = grad.stops.last().expect("at least one stop");
        assert_eq!(
            (first.color.r, first.color.g, first.color.b),
            (179, 179, 179),
            "{slide_name}: pos-0 stop = black + tint 55000 (linear-light) + satMod 300000"
        );
        assert_eq!(
            (last.color.r, last.color.g, last.color.b),
            (0, 0, 0),
            "{slide_name}: pos-100000 stop = black + shade 65000, still black"
        );

        let png_bytes = render_slide_png_with_theme(&bytes, slide, SCALE_FX_ONE).expect("renders");
        let (w, h, pixels) = decode_png(&png_bytes);
        assert_eq!((w, h), (960, 720));
        let px = |x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
        };
        // The focus: the a:fillToRect's right and top edges, the slide's
        // top-right corner, paints the pos-0 stop -- PowerPoint's peak.
        let corner = px(959, 0);
        assert!(
            corner[..3].iter().all(|&c| c.abs_diff(179) <= 1),
            "{slide_name}: the focus corner paints the pos-0 stop, matching \
             PowerPoint's own peak value: {corner:?}"
        );
        // ... and the rectangle's middle, the old model's focus, is NOT the
        // first stop: the export has 171 there.
        let middle = px(792, 7);
        assert!(
            middle[..3].iter().all(|&c| c.abs_diff(171) <= 2),
            "{slide_name}: (792, 7) is 168 px along the top edge from the \
             focus, not the focus: {middle:?} vs the export's 171"
        );
        // The whole-canvas white this slice removes.
        assert_ne!(
            px(957, 2),
            [255, 255, 255, 255],
            "{slide_name}: top-right was flat white before this slice"
        );
        // Direction: the focus is top-right (`l=65000`, `b=98000`), so the
        // gradient must run bright there and dark at the opposite corner.
        // PowerPoint's own export agrees (179 vs 2 at these two points).
        assert!(
            px(957, 2)[0] > px(2, 717)[0] + 100,
            "{slide_name}: top-right must be far brighter than bottom-left ({:?} vs {:?})",
            px(957, 2),
            px(2, 717)
        );
    }
}

// ---------------------------------------------------------------------
// p:cxnSp real-world proof (crate::theme's fill/stroke/gradient/kind
// collectors all now merge ShapeNode::Shape|Connector into one match arm;
// this is the real-file check that the merge actually renders a
// connector, not just that it compiles/unit-tests in isolation).
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/lo_oox_connectorConnection.pptx` slide1: a real
/// `p:cxnSp` ("Connector: Elbow 6", `cNvPr id="7"`, `bentConnector5`
/// `prstGeom`, `rot="16200000" flipH="1"` own `a:xfrm`, `p:style/
/// a:lnRef idx="2"` -> `accent1` with no ops of its own) that, before this
/// slice, was entirely invisible to the layout/render pipeline -- `p:cxnSp`
/// failed `shape_liftable`'s trial, so it never even entered `ShapeTree::
/// shapes`, staying opaque inside its parent `p:spTree`'s own bag. This
/// test proves it now resolves and paints through the actual CLI entry
/// point, not merely that the workspace still compiles/builds.
#[test]
fn real_world_cxnsp_resolves_geometry_and_stroke_through_the_actual_cli_entry_point() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_connectorConnection.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "one slide in this fixture");
    let slide1 = &names[0];

    // The connector's own derived id -- same B.4 formula every other
    // shape kind uses, computed here rather than hardcoded so this test
    // documents *how* to derive it, not just its opaque hex value.
    let connector_id = ObjectId::derive_shape(slide1, 7);

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    let resolved = scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == connector_id)
        .expect(
            "the connector must be part of the resolved scene now -- it could not have \
             been before this slice, since ShapeNode::Connector did not exist and p:cxnSp \
             failed shape_liftable's trial",
        );
    // The connector's own authored a:xfrm, preserved exactly (off/ext are
    // the *local* pre-transform frame `ResolvedShape` stores).
    assert_eq!(resolved.local_off, (4_788_764, 1_292_439));
    assert_eq!(resolved.local_ext, (2_179_467, 3_784_849));
    assert_eq!(resolved.rot_60kdeg, 16_200_000);
    assert!(resolved.flip_h);
    assert!(!resolved.flip_v);

    // Its p:style/a:lnRef idx=2 -> accent1 (no ops on this real shape's own
    // fillRef/lnRef phClr) resolves a real stroke color -- the same
    // resolve_slide_strokes_with_chain path every plain p:sp already uses,
    // now also reached for a p:cxnSp.
    let (_, stroke_color) = scene
        .strokes
        .iter()
        .find(|(id, _)| *id == connector_id)
        .expect("the connector's p:style/a:lnRef must resolve a stroke color");
    assert!(
        stroke_color.a > 0,
        "resolved stroke color must be opaque-or-translucent, not a null/zero placeholder"
    );

    // Render for real through the actual CLI entry point and confirm the
    // canvas is not blank -- real PNG bytes, not just resolved geometry.
    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert!(w > 0 && h > 0, "a real decoded canvas, got {w}x{h}");
    assert!(
        !all_pixels_white(&pixels),
        "the connector plus the two rectangles on this slide should paint something"
    );
}

// ---------------------------------------------------------------------
// a:scene3d camera-rotation-as-2-D-rotation substitution, real-world
// proof: neither shape on this fixture carries its own a:xfrm@rot --
// before this fix both rendered completely axis-aligned (the rotation
// silently dropped), root-caused by reading the raw slide XML directly
// (Test_Examples/pptx/lo_oox_camera-rotation-revolution-nonwps.pptx's
// own ppt/slides/slide1.xml, hand-verified) rather than assumed.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/lo_oox_camera-rotation-revolution-nonwps.pptx`
/// slide1: two `p:sp` shapes, neither with its own `a:xfrm@rot`, each
/// instead authoring `a:scene3d/a:camera[prst=orthographicFront][lat=0]
/// [lon=0]` with a nonzero `a:rot@rev` -- "TextBox 3" (`cNvPr id=4`,
/// `rev="5400000"`, 90 deg) and "Rectangle 4" (`cNvPr id=5`,
/// `rev="18300000"`, 305 deg). Real PowerPoint (COM-automation PNG
/// export, this fix's own verification method) renders both visibly
/// rotated -- the textbox's own text reading bottom-to-top, the
/// rectangle tilted -- never axis-aligned. Confirms the derived rotation
/// reaches all the way through `resolve_slide_scene_with_theme`'s own
/// [`xenon_layout::scene::ResolvedShape::rot_60kdeg`] (not just the
/// `xenon-model` unit-test level [`scene3d_orthographic_front_qualifying_pattern_supplies_rotation_when_xfrm_has_none`]
/// already pins in `xenon-model/tests/lift_p0.rs`) and that the actual
/// CLI-reachable PNG paints real, non-blank ink for both shapes. Also
/// checks Rectangle 4's own four `device_corners()` directly (its own
/// 305-degree `rev` is not a multiple of 90, so a correctly-rotated
/// rectangle must show 4 geometrically distinct corners, not an
/// axis-aligned box) -- TextBox 3 is exempt from that particular check
/// (a rectangle rotated by exactly +/-90 degrees is still
/// axis-aligned as a bounding box; its own exact `rot_60kdeg` equality
/// assertion below is the real pin for that shape).
#[test]
fn real_world_scene3d_camera_revolution_substitutes_for_xfrm_rot_on_both_fixture_shapes() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_camera-rotation-revolution-nonwps.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "one slide in this fixture");
    let slide1 = &names[0];

    let textbox_id = ObjectId::derive_shape(slide1, 4);
    let rect_id = ObjectId::derive_shape(slide1, 5);

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    let textbox = scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == textbox_id)
        .expect("TextBox 3 must resolve");
    let rect = scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == rect_id)
        .expect("Rectangle 4 must resolve");

    // rev=5400000 (90 deg) -> -90 deg (counterclockwise) at the model
    // level (`xenon_model::tree::Xfrm::rot_60kdeg`, "as authored", any
    // i32 -- see that field's own doc comment); `ResolvedShape::
    // rot_60kdeg` is that same value AFTER
    // `xenon_layout::affine::normalize_rot_60k`'s own mod-21_600_000
    // fold (`resolve_leaf_xfrm`'s own call), so -5_400_000 normalizes to
    // 16_200_000 here, and -18_300_000 (rev=18300000, 305 deg, times
    // -1) normalizes to 3_300_000 -- the same `-rev` rule (empirically
    // measured, see `xenon_model::lift`'s own `scene3d_camera_rot_60kdeg`
    // doc comment) pinned at the unit level in `xenon-model/tests/
    // lift_p0.rs`, reconfirmed here through the real file and through
    // this crate's own normalization step.
    assert_eq!(
        textbox.rot_60kdeg, 16_200_000,
        "TextBox 3: rev=5400000 must resolve to -90 deg (== 16_200_000 \
         normalized), not the naive +90 (== 5_400_000)"
    );
    assert_eq!(
        rect.rot_60kdeg, 3_300_000,
        "Rectangle 4: rev=18300000 must resolve to -305 deg normalized \
         (== 3_300_000), the same -rev rule"
    );

    // Rectangle 4's own four transformed corners must NOT form an
    // axis-aligned rectangle -- the exact defect this fix closes (before
    // it, this shape rendered perfectly axis-aligned, its rotation
    // silently dropped). TextBox 3 is deliberately excluded from this
    // particular check: at exactly -90 degrees a rectangle's bounding
    // corners are still axis-aligned (only its own long/short axes swap,
    // not a genuinely tilted quad) even though the shape is very much
    // rotated -- its own exact `rot_60kdeg` equality assertion above is
    // already the strong, unambiguous pin for that shape; a geometric
    // "not axis-aligned" check would be actively wrong for a 90-degree
    // multiple, not just a redundant belt-and-suspenders one.
    let corners = rect.device_corners();
    let xs_distinct = corners
        .iter()
        .map(|c| c.0)
        .collect::<std::collections::BTreeSet<_>>();
    let ys_distinct = corners
        .iter()
        .map(|c| c.1)
        .collect::<std::collections::BTreeSet<_>>();
    assert!(
        xs_distinct.len() > 2 && ys_distinct.len() > 2,
        "Rectangle 4: four real corners at four distinct x's and y's -- an \
         axis-aligned rectangle would only ever show 2 distinct x's and 2 \
         distinct y's across its 4 corners"
    );

    // Real, non-blank PNG bytes through the actual CLI entry point.
    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert!(w > 0 && h > 0, "a real decoded canvas, got {w}x{h}");
    assert!(
        !all_pixels_white(&pixels),
        "the rotated textbox plus the rotated, filled rectangle should paint something"
    );
}

// ---------------------------------------------------------------------
// p:graphicFrame real-world proof, a second/independent fixture from the
// python-pptx_test_slides.pptx nine-shape test above: this one's whole
// spTree is a single p:graphicFrame, so it isolates the new capability
// completely -- there is no other shape whose paint could mask a
// regression, and no other resolved geometry that could make an empty
// scene look correct by accident.
// ---------------------------------------------------------------------

/// `Test_Examples/google_slides/gslides_004_table_heavy_3sl.pptx` slide1
/// (16:9, `12192000x6858000` EMU): a real `p:graphicFrame` ("Table 2",
/// `cNvPr id="2"`, own `p:xfrm` off `(685800,900000)` ext
/// `(7772400,4400000)`, `a:graphic/a:graphicData@uri` the DrawingML table
/// URI) that, before this slice, was entirely invisible to the layout/
/// render pipeline -- `p:graphicFrame` failed `shape_liftable`'s trial, so
/// it never even entered `ShapeTree::shapes`. This is the slide's *only*
/// shape, so it also proves the honest half of the claim: a `GraphicFrame`
/// has no `p:spPr` at all (see [`xenon_model::tree::ShapeNode::
/// GraphicFrame`]'s own doc comment), so nothing paints for it at the
/// *shape* level -- no fabricated fill/stroke/outline on the frame's own
/// id, confirmed below.
///
/// **The canvas itself is no longer expected to be blank** (a real,
/// separate feature landed after this test was first written): this
/// fixture's graphicFrame wraps a real `a:tbl`
/// (`crate::table`/`table_cell_paint_additions`, wired into
/// [`render_slide_png_with_theme`] only, via [`resolve_slide_render_inputs`]),
/// which synthesizes real per-cell shapes/hairline borders/text -- so the
/// table's own grid and cell text now legitimately paint, confined to the
/// frame's own resolved bounding box. What still must never happen is a
/// fabricated fill/stroke/outline on the *frame's own id* (asserted above)
/// or any paint outside the table's own resolved bounds.
#[test]
fn real_world_graphicframe_resolves_geometry_with_no_fabricated_pixels() {
    let Some(bytes) = test_examples_google_slides_or_skip("gslides_004_table_heavy_3sl.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 3, "three slides in this deck");
    let slide1 = &names[0];

    // Same B.4 derivation the cxnSp test above documents, computed here
    // rather than hardcoded.
    let table_id = ObjectId::derive_shape(slide1, 2);

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    let resolved = scene.scene.shapes.iter().find(|s| s.id == table_id).expect(
        "the table graphicFrame must be part of the resolved scene now -- it could not \
             have been before this slice, since ShapeNode::GraphicFrame did not exist and \
             p:graphicFrame failed shape_liftable's trial",
    );
    assert_eq!(resolved.local_off, (685_800, 900_000));
    assert_eq!(resolved.local_ext, (7_772_400, 4_400_000));

    // GraphicFrame has no p:spPr at all, so no fill/stroke collector has
    // anything to resolve -- honestly absent, not silently defaulted.
    assert!(
        !scene.fills.iter().any(|(id, _)| *id == table_id),
        "a graphicFrame must never fabricate a fill"
    );
    assert!(
        !scene.strokes.iter().any(|(id, _)| *id == table_id),
        "a graphicFrame must never fabricate a stroke"
    );

    // Render for real through the actual CLI entry point: geometry
    // resolves (proven above), and this fixture's graphicFrame wraps a
    // real table, so the canvas now legitimately paints -- but only
    // *inside* the table's own resolved bounds (device px, same
    // `emu_to_px_scaled` conversion every other real-file test in this
    // file uses), never outside it (which would mean a fabricated
    // fill/stroke/outline on the frame's own id, or content leaking past
    // its own geometry).
    let (emu_min_x, emu_min_y, emu_max_x, emu_max_y) = resolved.device_aabb();
    let px = |emu: i64| -> i64 { xenon_layout::math::emu_to_px_scaled(emu, SCALE_FX_ONE) };
    let (min_x, min_y, max_x, max_y) = (px(emu_min_x), px(emu_min_y), px(emu_max_x), px(emu_max_y));

    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (1280, 720));
    assert!(
        !all_pixels_white(&pixels),
        "this slide's only shape is a graphicFrame wrapping a real table -- its grid/\
         text must now paint something (table rendering, landed after this test was \
         first written -- see this test's own doc comment)"
    );
    // +-1px slop on each side: a hairline border running exactly along the
    // frame's own device-px boundary can antialias a faint half-coverage
    // pixel just outside it (ordinary AA, not fabricated content) -- the
    // same "AA tolerance, not a golden pixel pin" posture this file's own
    // pixel-sampling tests already take (e.g. the +-4/255 channel checks).
    const AA_SLOP_PX: i64 = 1;
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if pixels[i..i + 4] != [255, 255, 255, 255] {
                assert!(
                    i64::from(x) >= min_x - AA_SLOP_PX
                        && i64::from(x) < max_x + AA_SLOP_PX
                        && i64::from(y) >= min_y - AA_SLOP_PX
                        && i64::from(y) < max_y + AA_SLOP_PX,
                    "non-white pixel at ({x},{y}) falls outside the table's own \
                     resolved bounds ({min_x},{min_y})-({max_x},{max_y}) (+-{AA_SLOP_PX}px AA \
                     slop) -- a fabricated fill/stroke/outline on the graphicFrame itself, or \
                     content leaking past its own geometry"
                );
            }
        }
    }
}

/// Same fixture and same "this slide's only shape is a graphicFrame, so
/// the canvas must stay genuinely blank" proof as
/// `real_world_graphicframe_resolves_geometry_with_no_fabricated_pixels`
/// above, but through the two *simpler*, non-theme-aware entry points --
/// [`render_slide_png`] and [`render_slide_png_with_chain`] -- which,
/// unlike [`render_slide_png_with_theme`], do not run their
/// `ResolvedScene` through an `unpaintable`-id `retain` filter before
/// handing it to the raster backend (`resolve_slide_scene`/
/// `resolve_slide_scene_with_chain` return the scene completely
/// unfiltered). `render_scene_png`'s own doc comment ("every shape is
/// stroked outline-only... painted as a rectangle") is unconditional --
/// it has no notion of `GraphicFrame`/`CT_GraphicalObjectFrame` having no
/// `p:spPr` to ever stroke -- so a `GraphicFrame` reaching it fabricates
/// exactly the hairline rectangular outline this project's `docs/
/// PROGRESS.md` "Next (in order)" list already names as a known,
/// explicitly open gap (search that file for "GraphicFrame").
#[test]
fn graphicframe_gets_no_fabricated_outline_through_the_simple_and_chain_entry_points_either() {
    let Some(bytes) = test_examples_google_slides_or_skip("gslides_004_table_heavy_3sl.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 3, "three slides in this deck");
    let slide1 = &names[0];

    let png_bytes = render_slide_png(&bytes, slide1).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (1280, 720));
    assert!(
        all_pixels_white(&pixels),
        "render_slide_png: this slide's only shape is a graphicFrame, which paints \
         nothing -- the canvas must stay blank, not gain a fabricated outline"
    );

    let png_bytes = render_slide_png_with_chain(&bytes, slide1).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (1280, 720));
    assert!(
        all_pixels_white(&pixels),
        "render_slide_png_with_chain: this slide's only shape is a graphicFrame, which \
         paints nothing -- the canvas must stay blank, not gain a fabricated outline"
    );
}

// ---------------------------------------------------------------------
// render_all_slides / SPEC-11's `xenon render --all` batch semantics:
// "continue, report per-slide errors on stderr, exit 1 if any failed;
// --fail-fast flips it". The happy path is proven on a real multi-slide
// file below; the continue-vs-fail-fast distinction needs a slide that
// genuinely fails to render, which no found real-world .pptx has (no
// real producer emits an unparseable slide part) -- so that half uses a
// hand-built fixture instead, the same honest fallback this suite uses
// elsewhere for gaps no found file demonstrates.
// ---------------------------------------------------------------------

/// Standard IEEE 802.3 CRC-32 (the ZIP polynomial) -- a small, well-known
/// algorithm, not a new dependency. `xenon_opc`'s own reader carries a
/// member's declared `crc32` through without validating it against the
/// bytes on this read path, but a wrong one would still be an avoidable
/// landmine for a future reader of this test, so this computes a real one.
fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// `corpus/00_smoke/three-slides.pptx` (a real, committed, three-slide
/// fixture), byte-identical except `ppt/slides/slide2.xml`'s member is
/// replaced with deliberately unparseable XML bytes (Stored method, no
/// deflate involved) -- still correctly classified as a slide-typed part
/// ([Content_Types].xml/rels untouched), so [`slide_part_names`] still
/// lists it, but its own content now fails at the XML-parse stage
/// ([`xenon_core::render::RenderSlideError::XmlParse`]). Slides 1 and 3
/// stay genuinely well-formed and render normally.
fn three_slides_with_slide2_corrupted() -> Vec<u8> {
    let file = corpus_pptx("three-slides.pptx");
    let limits = OpcLimits::default();
    let inventory = xenon_opc::container::read_inventory(&file, &limits)
        .expect("three-slides.pptx's own container opens");
    let mut members = Vec::with_capacity(inventory.members.len());
    for entry in &inventory.members {
        if entry.name_raw.as_slice() == b"ppt/slides/slide2.xml" {
            let bogus: &[u8] = b"<p:sld this is not well-formed xml at all &";
            members.push(xenon_opc::writer::RawMember {
                name: entry.name_raw.clone(),
                method: 0, // Stored
                crc32: crc32_ieee(bogus),
                compressed: bogus.to_vec(),
                uncompressed_size: bogus.len() as u64,
            });
        } else {
            let raw = xenon_opc::container::read_member_raw_bytes(&file, entry, &limits)
                .expect("member reads");
            members.push(xenon_opc::writer::RawMember {
                name: entry.name_raw.clone(),
                method: entry.method,
                crc32: entry.crc32,
                compressed: raw.bytes,
                uncompressed_size: entry.uncompressed_size,
            });
        }
    }
    xenon_opc::writer::write_zip(&members).expect("reassembles into a valid ZIP/OPC container")
}

/// Real file, happy path: every slide renders, in 1-based
/// `slide_part_names` order, none failing.
#[test]
fn render_all_slides_renders_every_slide_of_a_real_multi_slide_deck() {
    let Some(bytes) = test_examples_google_slides_or_skip("gslides_003_shape_gallery_5sl.pptx")
    else {
        return;
    };
    let outcomes =
        render_all_slides(&bytes, None, None, false).expect("opens and has slide-typed parts");
    assert_eq!(outcomes.len(), 5, "this fixture's own name: 5 slides");
    for (i, outcome) in outcomes.iter().enumerate() {
        let expected_index = u32::try_from(i + 1).expect("small index");
        assert_eq!(outcome.index_1based, expected_index);
        assert!(
            outcome.result.is_ok(),
            "slide {expected_index} should render on a real, well-formed deck: {:?}",
            outcome.result
        );
    }
}

/// Real file, real pixels: slide 3 of this deck authors a
/// `prstGeom prst="pentagon"` ("Shape 4", `rot="1800000"`, fill
/// `5733CC`) and a `prstGeom prst="hexagon"` ("Shape 5",
/// `rot="2700000"`, fill `CC3396`), each in a square
/// `1600000x1600000` EMU box (168x168 device px at scale 1.0, so the
/// full box is 28_224 px).
///
/// Both presets used to fall through `xenon_core::shape_kind::
/// prst_geom_kind`'s own `_ => PathKind::Rect` arm and paint that entire
/// rotated bounding box. Measured against a real PowerPoint 16.0 export
/// of this same slide, that fallback painted 28_196 px of pentagon fill
/// (bbox 228x228) where PowerPoint paints 19_352 px (bbox 169x170), and
/// 28_024 px of hexagon fill (bbox 235x236) where PowerPoint paints
/// 21_004 px (bbox 177x177).
///
/// So this asserts the *painted area and silhouette extent* of each
/// real fill colour, not merely that something non-white appeared: the
/// exact-area geometric truths are `0.690983 * 28_224 = 19_502` px for
/// the pentagon (a regular pentagon stretched to its box) and
/// `0.75 * 28_224 = 21_168` px for the hexagon (the full box less four
/// corner triangles). Both windows below sit far clear of the 28_2xx
/// full-box figure the Rect fallback produced, so this test genuinely
/// fails on a regression back to it.
#[test]
fn pentagon_and_hexagon_presets_paint_their_real_polygons_not_the_bounding_box() {
    let Some(bytes) = test_examples_google_slides_or_skip("gslides_003_shape_gallery_5sl.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide3 = &names[2];

    let png_bytes = render_slide_png_with_theme(&bytes, slide3, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (1280, 720));

    // Interior fill is the authored `srgbClr` exactly; a small tolerance
    // keeps edge antialiasing from being counted either way.
    let measure = |rgb: [u8; 3]| -> (u32, u32, u32) {
        let (mut count, mut min_x, mut max_x, mut min_y, mut max_y) = (0u32, u32::MAX, 0u32, u32::MAX, 0u32);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let hit = (0..3).all(|c| {
                    i32::from(pixels[i + c]).abs_diff(i32::from(rgb[c])) <= 12
                });
                if hit {
                    count += 1;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        assert!(count > 0, "fill colour {rgb:?} must actually paint");
        (count, max_x - min_x + 1, max_y - min_y + 1)
    };

    let (pent_px, pent_w, pent_h) = measure([0x57, 0x33, 0xCC]);
    assert!(
        (17_500..=21_500).contains(&pent_px),
        "pentagon must paint its own ~19_502px polygon, not the 28_224px bounding box \
         (got {pent_px}px)"
    );
    assert!(
        (150..200).contains(&pent_w) && (150..200).contains(&pent_h),
        "a 168px pentagon rotated 30 degrees spans ~169x170px; the Rect fallback spanned \
         228x228 (got {pent_w}x{pent_h})"
    );

    let (hex_px, hex_w, hex_h) = measure([0xCC, 0x33, 0x96]);
    assert!(
        (19_000..=23_000).contains(&hex_px),
        "hexagon must paint its own ~21_168px polygon, not the 28_224px bounding box \
         (got {hex_px}px)"
    );
    assert!(
        (150..200).contains(&hex_w) && (150..200).contains(&hex_h),
        "a 168px hexagon rotated 45 degrees spans ~177x177px; the Rect fallback spanned \
         235x236 (got {hex_w}x{hex_h})"
    );
}

/// Real file, real pixels: slide 4 of this deck authors a
/// `prstGeom prst="star5"` ("Shape 5", `rot="2700000"` = 45°, fill
/// `CC3633`) in the same square `1600000x1600000` EMU box (168x168
/// device px, full box 28_224 px) as the pentagon/hexagon test above.
///
/// `star5` was the last preset anywhere in the `google_slides` corpus
/// still taking `prst_geom_kind`'s own `_ => PathKind::Rect` fallback:
/// measured against a real PowerPoint 16.0 export it painted
/// **27_966 px** in a **235x236** bbox (the box rotated 45°, diagonal
/// 237.6) — a **3.04x** over-paint of a shape whose true area is
/// `0.326233 * 28_224 = 9_208 px` in a **169.5x169.5** bbox.
///
/// That 0.326233 is this engine's own `PathKind::star_points` geometry
/// integrated by the shoelace formula, i.e. an independent prediction
/// from the ECMA guide chain — not a number read back off the render.
/// The windows below bracket it while sitting far clear of 27_966, so a
/// regression to the bounding box fails this test outright.
#[test]
fn star5_preset_paints_a_real_five_pointed_star_not_the_bounding_box() {
    let Some(bytes) = test_examples_google_slides_or_skip("gslides_003_shape_gallery_5sl.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide4 = &names[3];

    let png_bytes = render_slide_png_with_theme(&bytes, slide4, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (1280, 720));

    let rgb = [0xCC_u8, 0x36, 0x33];
    let (mut count, mut min_x, mut max_x, mut min_y, mut max_y) =
        (0u32, u32::MAX, 0u32, u32::MAX, 0u32);
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if (0..3).all(|c| i32::from(pixels[i + c]).abs_diff(i32::from(rgb[c])) <= 12) {
                count += 1;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    assert!(count > 0, "the star's fill colour must actually paint");
    assert!(
        (8_200..=10_200).contains(&count),
        "star5 must paint its own ~9_208px star, not the 28_224px bounding box \
         (the Rect fallback measured 27_966px); got {count}px"
    );
    let (bw, bh) = (max_x - min_x + 1, max_y - min_y + 1);
    assert!(
        (150..200).contains(&bw) && (150..200).contains(&bh),
        "a 168px star rotated 45 degrees spans ~169.5x169.5px; the Rect fallback \
         spanned 235x236 (got {bw}x{bh})"
    );
}

/// Hand-built fixture: without `--fail-fast`, a failing slide 2 does not
/// stop slides 1 and 3 from being attempted and rendered.
#[test]
fn render_all_slides_continues_past_a_failing_slide_without_fail_fast() {
    let bytes = three_slides_with_slide2_corrupted();
    let outcomes =
        render_all_slides(&bytes, None, None, false).expect("opens, has slide-typed parts");
    assert_eq!(outcomes.len(), 3, "all three slides attempted");
    assert!(
        outcomes[0].result.is_ok(),
        "slide 1 is genuinely well-formed"
    );
    assert!(
        outcomes[1].result.is_err(),
        "slide 2 was deliberately corrupted"
    );
    assert!(
        outcomes[2].result.is_ok(),
        "slide 3 is genuinely well-formed"
    );
}

/// The same hand-built fixture, with `--fail-fast`: iteration stops right
/// after slide 2's failure -- slide 3 is never attempted at all, not
/// attempted-and-discarded.
#[test]
fn render_all_slides_stops_at_the_first_failure_with_fail_fast() {
    let bytes = three_slides_with_slide2_corrupted();
    let outcomes =
        render_all_slides(&bytes, None, None, true).expect("opens, has slide-typed parts");
    assert_eq!(
        outcomes.len(),
        2,
        "fail-fast stops right after the failing slide 2 -- slide 3 never attempted"
    );
    assert!(outcomes[0].result.is_ok());
    assert!(outcomes[1].result.is_err());
}

// ---------------------------------------------------------------------
// CLI-example currency (the "render_slide.rs keeps calling a stale,
// less-capable render_slide_png_with_* function" regression that has
// already happened twice: `_with_chain` landed but the example kept
// calling plain `render_slide_png`, fixed in the ninth run; `_with_theme`
// landed but the example kept calling `_with_chain`, fixed alongside this
// test). A crude source-text check, not a type-level guarantee, but it
// directly encodes the convention documented on
// `render::render_slide_png_with_theme` itself: that name is the one
// stable "current richest entry point" every iteration extends in place,
// and the CLI example must always call it by that exact name.
// ---------------------------------------------------------------------

/// The canonical "current richest render entry point" name. Update this
/// constant (and `render_slide.rs`'s call site, in the same commit) only
/// when a *new*, more-capable name is deliberately introduced to replace
/// it -- never let this drift out of sync with what the example actually
/// calls.
const CANONICAL_RENDER_ENTRY_POINT: &str = "render_slide_png_with_theme";

#[test]
fn cli_example_calls_the_current_richest_render_entry_point() {
    let example_src = fs::read_to_string(
        repo_root()
            .join("crates")
            .join("xenon-core")
            .join("examples")
            .join("render_slide.rs"),
    )
    .expect("read render_slide.rs example source");

    let call_site = format!("xenon_core::render::{CANONICAL_RENDER_ENTRY_POINT}(");
    assert!(
        example_src.contains(&call_site),
        "render_slide.rs (the one command an actual person runs) must call \
         {CANONICAL_RENDER_ENTRY_POINT} -- if a new, richer render_slide_png_with_* \
         function was just introduced instead of extending this one in place, update \
         both render_slide.rs's call site and CANONICAL_RENDER_ENTRY_POINT above \
         together"
    );
}

// ---------------------------------------------------------------------
// `render_slide_by_index` (SPEC-11 CLI-REQ-1): the one open+select+scale+
// render composition `xenon-cli`'s `render` subcommand calls, since
// ARCH-REQ-1's edge set (layer_check.rs) only allows `xenon-cli ->
// xenon-core` -- this function, not the CLI crate, is where the
// package-open / slide-index-selection / scale-parsing logic lives. It
// does not add any new *rendering* capability (still calls
// `render_slide_png_with_theme` internally), so it does not trip the
// "extend render_slide_png_with_theme in place" convention above -- it is
// a caller-argument-resolution wrapper, not a new render function.
// ---------------------------------------------------------------------

#[test]
fn render_slide_by_index_default_selects_first_slide() {
    let bytes = corpus_pptx("three-slides.pptx");
    let package = open_package(&bytes);
    let first = slide_part_names(&package)
        .into_iter()
        .next()
        .expect("three-slides.pptx has at least one slide part");

    let via_index = render_slide_by_index(&bytes, None, None, None).expect("renders via index");
    let via_name =
        render_slide_png_with_theme(&bytes, &first, SCALE_FX_ONE).expect("renders via name");
    assert_eq!(
        via_index, via_name,
        "no --slide argument must select the same first slide (sorted order) \
         render_slide_png_with_theme would for that part directly"
    );
}

#[test]
fn render_slide_by_index_selects_the_requested_1_based_slide() {
    let bytes = corpus_pptx("three-slides.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert!(
        names.len() >= 3,
        "three-slides.pptx must have >= 3 slide parts for this test to mean anything, got {}",
        names.len()
    );

    let via_index = render_slide_by_index(&bytes, Some(2), None, None).expect("renders slide 2");
    let via_name =
        render_slide_png_with_theme(&bytes, &names[1], SCALE_FX_ONE).expect("renders via name");
    assert_eq!(
        via_index, via_name,
        "--slide 2 (1-based) must select names[1] (0-based) in slide_part_names' sorted order"
    );
}

#[test]
fn render_slide_by_index_out_of_range_names_requested_and_available() {
    let bytes = corpus_pptx("three-slides.pptx");
    let package = open_package(&bytes);
    let available = slide_part_names(&package).len();

    let err = render_slide_by_index(&bytes, Some(999), None, None)
        .expect_err("slide 999 must be out of range for a 3-slide deck");
    match err {
        CliRenderError::SlideIndexOutOfRange {
            requested,
            available: reported,
        } => {
            assert_eq!(requested, 999);
            assert_eq!(reported, available);
        }
        other => panic!("expected SlideIndexOutOfRange, got {other}"),
    }
}

#[test]
fn render_slide_by_index_zero_is_out_of_range_not_silently_slide_one() {
    let bytes = corpus_pptx("three-slides.pptx");
    let err = render_slide_by_index(&bytes, Some(0), None, None)
        .expect_err("a 1-based index of 0 must not silently mean 'first slide'");
    assert!(
        matches!(
            err,
            CliRenderError::SlideIndexOutOfRange { requested: 0, .. }
        ),
        "expected SlideIndexOutOfRange{{requested: 0, ..}}, got {err}"
    );
}

#[test]
fn render_slide_by_index_rejects_invalid_scale_grammar() {
    let bytes = corpus_pptx("three-slides.pptx");
    let err = render_slide_by_index(&bytes, None, Some("not-a-number"), None)
        .expect_err("garbage scale string must be rejected");
    assert!(
        matches!(err, CliRenderError::InvalidScale(s) if s == "not-a-number"),
        "expected InvalidScale(\"not-a-number\")"
    );
}

#[test]
fn render_slide_by_index_accepts_a_valid_scale_string_and_actually_scales() {
    let bytes = corpus_pptx("three-slides.pptx");
    let base = render_slide_by_index(&bytes, None, None, None).expect("renders at default scale");
    let (base_w, base_h, _) = decode_png(&base);

    let scaled =
        render_slide_by_index(&bytes, None, Some("2.0"), None).expect("renders at 2x scale");
    let (scaled_w, scaled_h, _) = decode_png(&scaled);

    assert_eq!(
        scaled_w,
        base_w * 2,
        "2.0 scale must double the pixel width"
    );
    assert_eq!(
        scaled_h,
        base_h * 2,
        "2.0 scale must double the pixel height"
    );
}

// ---------------------------------------------------------------------
// `--format`/`RenderFormat` (dep-intake-010-jpeg-encoder.md /
// media-intake-003-jpeg-raster-encode.md): `render_slide_by_index`/
// `render_all_slides` gained a new required `format: Option<&str>`
// parameter this run, dispatching to `render_slide_jpeg_with_theme` (the
// direct JPEG sibling of `render_slide_png_with_theme`, sharing every
// resolve/paint step via `resolve_slide_render_inputs`, diverging only at
// the final encode call) when `Some("jpeg")`. `None`/`Some("png")` must
// stay exactly the pre-existing PNG behavior, byte for byte.
// ---------------------------------------------------------------------

/// Decodes real JPEG bytes to `(width, height, rgba8_pixels)` for test
/// verification -- reusing `xenon_raster::image::decode_jpeg`, this
/// workspace's own already-pinned decoder (`dep-intake-008-zune-jpeg.md`)
/// and, notably, a genuinely *different* crate from the one
/// `encode_jpeg` itself uses (`jpeg-encoder`) -- a real cross-
/// implementation check, not the same crate verifying its own output the
/// way this file's own `decode_png` helper (necessarily) does for PNG.
fn decode_jpeg_test(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let image = xenon_raster::image::decode_jpeg(bytes).expect("a real, well-formed JPEG");
    (image.width, image.height, image.premultiplied_rgba)
}

/// `true` iff at least one pixel's RGB differs from opaque white by more
/// than `tolerance` on some channel -- a lossy-JPEG-tolerant analogue of
/// this file's own exact `all_pixels_white`/`non_white_bbox` (JPEG's own
/// DCT/quantization can nudge a pixel that was originally exactly
/// `(255,255,255)` by a few levels even far from real content, so an
/// exact-equality check would be too strict for a lossy format; a real
/// painted stroke still differs by far more than compression noise ever
/// does).
fn has_a_clearly_non_white_pixel(pixels: &[u8], tolerance: u8) -> bool {
    pixels.chunks_exact(4).any(|p| {
        p[0].abs_diff(255) > tolerance
            || p[1].abs_diff(255) > tolerance
            || p[2].abs_diff(255) > tolerance
    })
}

/// The real-file end-to-end proof: `ascii-text.pptx` (the same corpus
/// fixture `ascii_text_resolves_its_one_textbox_at_the_authored_position`
/// already renders to PNG above) rendered through
/// `render_slide_jpeg_with_theme` directly -- real JPEG magic bytes, the
/// same declared pixel dimensions the PNG path reports, the shape's own
/// stroked outline still visible as real (lossy-tolerant) non-white
/// content, and RN-INV-1 byte-determinism across two calls.
#[test]
fn render_slide_jpeg_with_theme_renders_a_real_fixture_to_a_real_jpeg() {
    let bytes = corpus_pptx("ascii-text.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let jpeg_bytes =
        render_slide_jpeg_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders to JPEG");
    assert_eq!(&jpeg_bytes[0..2], &[0xFF, 0xD8], "JPEG SOI marker");
    assert_eq!(
        &jpeg_bytes[jpeg_bytes.len() - 2..],
        [0xFF, 0xD9],
        "JPEG EOI marker"
    );

    let (w, h, pixels) = decode_jpeg_test(&jpeg_bytes);
    assert_eq!(
        (w, h),
        (1280, 720),
        "same declared pixel dimensions the PNG path reports for this fixture"
    );
    assert!(
        has_a_clearly_non_white_pixel(&pixels, 20),
        "ascii-text.pptx's one stroked textbox outline should still show up as \
         real non-white content after lossy JPEG encoding, not just vanish or \
         be indistinguishable from compression noise"
    );

    let second_call = render_slide_jpeg_with_theme(&bytes, &names[0], SCALE_FX_ONE)
        .expect("renders a second time");
    assert_eq!(
        jpeg_bytes, second_call,
        "RN-INV-1 (byte-determinism) applies to every render path, JPEG included"
    );
}

#[test]
fn render_slide_by_index_accepts_jpeg_format_and_dispatches_to_the_jpeg_entry_point() {
    let bytes = corpus_pptx("three-slides.pptx");
    let package = open_package(&bytes);
    let first = slide_part_names(&package)
        .into_iter()
        .next()
        .expect("at least one slide");

    let via_format_flag = render_slide_by_index(&bytes, None, None, Some("jpeg"))
        .expect("renders JPEG via the format flag");
    assert_eq!(&via_format_flag[0..2], &[0xFF, 0xD8], "JPEG SOI marker");

    let via_direct_entry_point =
        render_slide_jpeg_with_theme(&bytes, &first, SCALE_FX_ONE).expect("renders directly");
    assert_eq!(
        via_format_flag, via_direct_entry_point,
        "--format \"jpeg\" must select render_slide_jpeg_with_theme exactly, \
         same bytes as calling it directly"
    );
}

#[test]
fn render_slide_by_index_none_and_explicit_png_format_are_byte_identical() {
    let bytes = corpus_pptx("three-slides.pptx");
    let via_none = render_slide_by_index(&bytes, None, None, None).expect("renders (default)");
    let via_explicit_png =
        render_slide_by_index(&bytes, None, None, Some("png")).expect("renders (explicit png)");
    assert_eq!(
        via_none, via_explicit_png,
        "format: None must mean exactly the same thing as format: Some(\"png\") -- \
         zero behavior change for every pre-existing caller that never passes this \
         new parameter"
    );
    assert_eq!(
        &via_none[0..8],
        b"\x89PNG\r\n\x1a\n",
        "still PNG by default"
    );
}

#[test]
fn render_slide_by_index_rejects_an_invalid_format_string() {
    let bytes = corpus_pptx("three-slides.pptx");
    let err = render_slide_by_index(&bytes, None, None, Some("bmp"))
        .expect_err("an unrecognized format string must be rejected, not silently defaulted");
    assert!(
        matches!(err, CliRenderError::InvalidFormat(ref s) if s == "bmp"),
        "expected InvalidFormat(\"bmp\"), got {err}"
    );
}

#[test]
fn render_all_slides_accepts_jpeg_format_for_every_slide() {
    let bytes = corpus_pptx("three-slides.pptx");
    let outcomes =
        render_all_slides(&bytes, None, Some("jpeg"), false).expect("renders all slides as JPEG");
    assert_eq!(outcomes.len(), 3);
    for outcome in &outcomes {
        let slide_bytes = outcome
            .result
            .as_ref()
            .unwrap_or_else(|e| panic!("slide {}: {e}", outcome.index_1based));
        assert_eq!(
            &slide_bytes[0..2],
            &[0xFF, 0xD8],
            "slide {}: JPEG SOI marker",
            outcome.index_1based
        );
    }
}

// ---------------------------------------------------------------------
// Real-file-caught content-loss regression: a shape's real visible text
// sitting in a paragraph's second (not first) run must still be resolved
// -- the exact gap an adversarial verification pass caught by rendering
// this file through the actual `xenon` CLI and inspecting the PNG.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/lo_sd_tdf106638.pptx` slide 1's subtitle shape
/// ("Sous-titre 2", `cNvPr id="3"`, `p:ph type="subTitle" idx="1"`): its
/// second paragraph (0-based index 1) splits one real, visible sentence
/// across two runs -- a lone leading run of two characters, a Wingdings
/// private-use-area glyph (`U+F0E0`) followed by a literal space
/// (`<a:t>\u{f0e0} </a:t>`, red, tagged `a:sym typeface="Wingdings"`),
/// followed by the actual sentence run
/// (`<a:t>stratégique si la France veut se positionner</a:t>`, same
/// color) -- hand-verified byte-for-byte against the raw slide XML
/// (`<a:t>` content decoded to codepoints `F0E0 0020`, then the sentence,
/// via a dedicated hex dump, not eyeballed).
///
/// Under the current per-run model (`xenon_core::text::ResolvedTextRun::
/// run_index`), this paragraph resolves as **two** separate entries, not
/// one pre-composed string -- this test proves neither run is silently
/// dropped by collecting every entry for this exact `(shape_id,
/// paragraph_index)` pair, ordering them by `run_index`, and asserting
/// their concatenation equals the full real sentence (the original
/// content-loss bug this test has always guarded against: an earlier,
/// first-run-only reader rendered nothing but the lone leading run --
/// Carlito has no glyph for `U+F0E0`, so it painted as tofu/notdef -- with
/// the real sentence silently dropped).
#[test]
fn real_world_lo_sd_tdf106638_slide1_subtitle_resolves_both_runs_of_its_sentence_paragraph() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf106638.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "this fixture has exactly one slide");
    let slide1 = &names[0];

    let subtitle_id = ObjectId::derive_shape(slide1, 3);

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    let mut sentence_runs: Vec<_> = scene
        .text_runs
        .iter()
        .filter(|r| r.shape_id == subtitle_id && r.paragraph_index == 1)
        .collect();
    sentence_runs.sort_by_key(|r| r.run_index);
    assert_eq!(
        sentence_runs.len(),
        2,
        "the subtitle's second paragraph (index 1) must resolve its own two \
         real runs as two separate entries, not one merged/composed string"
    );
    let composed: String = sentence_runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(
        composed, "\u{2192} stratégique si la France veut se positionner",
        "the paragraph's two runs (a lone leading Wingdings-arrow-plus-space run, U+F0E0 in the file and \
         resolved to the glyph a bundled face draws for it, U+2192, then the real sentence), concatenated in run_index \
         order, must equal the full real sentence -- resolving only the \
         first run (or dropping the second) would silently lose the entire \
         visible sentence, the real content-loss bug this test guards \
         against"
    );
    assert!(
        sentence_runs[1].glyphs_emu.len() > 20,
        "the second run's own sentence text must actually shape into real \
         glyphs, not just the first run's one leading space"
    );

    // Render through the actual CLI entry point end to end on this exact
    // file -- the same real-file-through-the-real-command proof this
    // file's other real_world_* tests already require.
    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, _pixels) = decode_png(&png_bytes);
    assert!(w > 0 && h > 0, "a real decoded canvas, got {w}x{h}");
}

/// `xenon_core::text::resolve_slide_run_styles` (gap #2's detection-only
/// slice -- see that function's own doc comment for why painting is
/// deferred) against a real found file with a genuine authored `b="1"`
/// alongside plain runs with no `@b`/`@i` at all:
/// `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide 1's "Rectangle 3"
/// shape (`p:cNvPr id="4"`) authors its "Word Art Perspective" paragraph
/// as `<a:rPr ... sz="5400" b="1" .../>` (hand-verified directly against
/// the raw XML, not eyeballed through a viewer), while "Title 1"
/// (`id="2"`) and "Subtitle 2" (`id="3"`) both author plain `<a:rPr
/// lang="de-DE" dirty="0" smtClean="0"/>` runs with no `b`/`i` attribute
/// at all.
#[test]
fn real_world_lo_sd_tdf114848_slide1_detects_the_authored_bold_wordart_run_and_not_the_plain_titles(
) {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let tree = lift_part_tree(&bytes, slide1);
    let styles = resolve_slide_run_styles(&tree, &xenon_core::theme::FontScheme::default());

    let title_id = ObjectId::derive_shape(slide1, 2); // "Title 1"
    let subtitle_id = ObjectId::derive_shape(slide1, 3); // "Subtitle 2"
    let rectangle_id = ObjectId::derive_shape(slide1, 4); // "Rectangle 3"

    let title_style = styles
        .iter()
        .find(|s| s.shape_id == title_id)
        .expect("Title 1's own paragraph resolves an entry");
    assert!(
        !title_style.bold && !title_style.italic,
        "Title 1's real run has no b/i attribute at all -- both must resolve false, got {title_style:?}"
    );

    let subtitle_style = styles
        .iter()
        .find(|s| s.shape_id == subtitle_id)
        .expect("Subtitle 2's own paragraph resolves an entry");
    assert!(
        !subtitle_style.bold && !subtitle_style.italic,
        "Subtitle 2's real run also has no b/i attribute -- both false, got {subtitle_style:?}"
    );

    let rectangle_style = styles
        .iter()
        .find(|s| s.shape_id == rectangle_id)
        .expect("Rectangle 3's own paragraph resolves an entry");
    assert!(
        rectangle_style.bold,
        "Rectangle 3's real first run is authored b=\"1\" in the raw XML -- \
         must resolve bold == true, got {rectangle_style:?}"
    );
    assert!(
        !rectangle_style.italic,
        "no i attribute authored on that same run -- italic must stay false, \
         got {rectangle_style:?}"
    );
}

/// Gap #2's **painting** half, wired the run after the sixty-second
/// run's own detection-only slice (once the concurrent PNG-image-decode
/// instance that briefly occupied the same files had committed and was
/// verified sound — see `docs/PROGRESS.md`): proves the real authored
/// `b="1"` on `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide 1's
/// "Rectangle 3" (see the sibling detection test above for the exact
/// hand-verified XML) now actually paints **more ink** than the
/// identical real shape/text/font/color/position would with that one
/// flag forced off — real geometry, real Carlito-shaped glyphs, real
/// resolved color, only `bold` toggled, through the exact same lower-
/// level raster entry point `render_slide_png_with_theme` itself calls.
///
/// This also cross-checks that this test's own hand-assembled "as
/// authored" render is not an artificial rig: it must be byte-identical
/// to calling `render_slide_png_with_theme` directly on the same file,
/// proving the manual `(shape_id, paragraph_index, run_index)` join this test
/// performs matches `xenon_core::render::text_run_to_glyph_run`'s own
/// (private, so not callable from here) production logic exactly.
#[test]
fn real_world_lo_sd_tdf114848_slide1_bold_wordart_paints_more_ink_than_the_same_shape_would_unbolded(
) {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let rectangle_id = ObjectId::derive_shape(slide1, 4); // "Rectangle 3", the bold one

    let mut resolved = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    // Mirrors `resolve_slide_render_inputs`'s own retain filter exactly,
    // not just `!unpaintable.contains` -- that function preserves three
    // deliberate exceptions (`ole_objects`, `tables`, `diagrams`: each a
    // subset of `unpaintable` whose own geometry must stay in `scene` to
    // anchor the raster backend's dedicated OLE-placeholder painting, or
    // this file's own `table_cell_paint_additions_for_test`/`diagram_
    // paint_additions_for_test` synthetic-shape anchoring, respectively).
    // A plain `!unpaintable.contains` here would silently strip any such
    // frame's geometry before either mechanism ever runs -- on a fixture
    // whose *layout* (not just its own slide) carries one (real-file
    // case: an OLE `p:graphicFrame` inherited from the slide layout,
    // `showMasterSp="0"` only suppresses *master* shapes, not layout
    // ones), that fabricates a real, silent divergence from `render_
    // slide_png_with_theme`'s own real bytes for a reason having nothing
    // to do with what the test actually targets.
    let unpaintable = resolved.unpaintable.clone();
    let ole_objects = resolved.ole_objects.clone();
    let tables = resolved.tables.clone();
    let diagrams = resolved.diagrams.clone();
    resolved.scene.shapes.retain(|s| {
        !unpaintable.contains(&s.id)
            || ole_objects.contains(&s.id)
            || tables.iter().any(|(id, _)| *id == s.id)
            || diagrams.iter().any(|(id, _)| *id == s.id)
    });
    assert!(
        resolved
            .run_styles
            .iter()
            .any(|s| s.shape_id == rectangle_id && s.bold),
        "sanity: Rectangle 3 must still resolve bold == true (see the sibling \
         detection test) -- otherwise this test would trivially pass for the \
         wrong reason"
    );

    let mut fills: Vec<(ObjectId, xenon_raster::backend::Rgba8)> = resolved
        .fills
        .iter()
        .map(|&(id, c)| {
            (
                id,
                xenon_raster::backend::Rgba8 {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    a: c.a,
                },
            )
        })
        .collect();
    let mut strokes: Vec<(ObjectId, xenon_raster::backend::Rgba8)> = resolved
        .strokes
        .iter()
        .map(|&(id, c)| {
            (
                id,
                xenon_raster::backend::Rgba8 {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    a: c.a,
                },
            )
        })
        .collect();
    let background = xenon_raster::backend::Rgba8 {
        r: resolved.background.r,
        g: resolved.background.g,
        b: resolved.background.b,
        a: resolved.background.a,
    };
    // Mirrors `resolve_slide_render_inputs`'s own `ResolvedOuterShadow` ->
    // `ShadowPaint` / `ResolvedSoftEdge` -> `SoftEdgePaint` conversion
    // exactly (that function is private, so this test file's own manual
    // join re-derives it by hand, same posture as every other field it
    // reconstructs) -- `resolved.shadows`/`resolved.soft_edges` are
    // core-level types, not the raster backend's own paint-ready structs,
    // so a bare `&resolved.shadows` would not type-check against the real
    // production entry point's own call below.
    let shadows: Vec<(ObjectId, xenon_raster::backend::ShadowPaint)> = resolved
        .shadows
        .iter()
        .map(|&(id, sh)| {
            (
                id,
                xenon_raster::backend::ShadowPaint {
                    color: xenon_raster::backend::Rgba8 {
                        r: sh.color.r,
                        g: sh.color.g,
                        b: sh.color.b,
                        a: sh.color.a,
                    },
                    dx_emu: sh.dx_emu,
                    dy_emu: sh.dy_emu,
                    blur_emu: sh.blur_emu,
                    sy_pct1000: sh.sy_pct1000,
                    kx_60000ths: sh.kx_60000ths,
                    algn_bottom: sh.algn_bottom,
                },
            )
        })
        .collect();
    let soft_edges: Vec<(ObjectId, xenon_raster::backend::SoftEdgePaint)> = resolved
        .soft_edges
        .iter()
        .map(|&(id, se)| {
            (
                id,
                xenon_raster::backend::SoftEdgePaint {
                    rad_emu: se.rad_emu,
                },
            )
        })
        .collect();
    // Table cells + SmartArt dsp fallbacks: brand-new synthetic shapes/
    // fills/strokes/kinds/glyph runs, the exact same append (never
    // replacing anything already resolved above) `resolve_slide_render_
    // inputs` performs -- see `table_cell_paint_additions_for_test`'s own
    // doc comment for why a fixture with either, even one wholly
    // unrelated to what this test targets, would otherwise make this
    // test's own manual reconstruction diverge from the real production
    // bytes for a reason having nothing to do with bold/italic/underline.
    fills.extend(resolved.table_cell_fills.iter().map(|&(id, c)| {
        (
            id,
            xenon_raster::backend::Rgba8 {
                r: c.r,
                g: c.g,
                b: c.b,
                a: c.a,
            },
        )
    }));
    let mut kinds: Vec<(ObjectId, xenon_raster::scene::PathKind)> = resolved.kinds.clone();
    let (table_shapes, table_strokes, table_glyph_runs) =
        table_cell_paint_additions_for_test(&resolved.tables, &resolved.scene);
    resolved.scene.shapes.extend(table_shapes);
    strokes.extend(table_strokes);
    let (dsp_shapes, dsp_fills, dsp_strokes, dsp_kinds, dsp_glyph_runs, dsp_images) =
        diagram_paint_additions_for_test(&resolved.diagrams, &resolved.scene);
    resolved.scene.shapes.extend(dsp_shapes);
    fills.extend(dsp_fills);
    strokes.extend(dsp_strokes);
    kinds.extend(dsp_kinds);
    // A `dsp:sp`'s own `a:blipFill` -- extended into the same
    // `resolved.images` field every other picture source already
    // populates, mirroring production's own `images.extend(dsp_images)`
    // in `resolve_slide_render_inputs` (see `diagram_paint_additions_
    // for_test`'s own doc comment for why this mirror must stay faithful
    // even for a fixture unrelated to blipFill: an empty `dsp_images`
    // here is a no-op extend).
    resolved.images.extend(dsp_images);

    // The exact same `(shape_id, paragraph_index)` grouping + per-group
    // wrap decision `xenon_core::render::build_glyph_runs` performs
    // internally (that function, and the single-/multi-run wrap helpers it
    // calls, are all private, so this test re-derives the same decisions by
    // hand rather than calling them) -- `bold_override`, when `Some`,
    // forces every entry for `rectangle_id` specifically to that bold value
    // regardless of what `run_styles` itself resolved, leaving every other
    // shape's own style untouched. **Must reproduce wrapping, not just the
    // flat per-run mapping**: Rectangle 3's own two-run WordArt paragraph
    // (54pt bold, "Word Art Perspective" + "(shadow)") overflows its own
    // shape width and now wraps (`wrap_multi_run_paragraph`) -- a flat,
    // never-wraps reconstruction would diverge from
    // `render_slide_png_with_theme`'s real bytes, failing the cross-check
    // below.
    let resolve_input = |run: &xenon_core::text::ResolvedTextRun,
                         bold_override: Option<bool>|
     -> MultiRunTestInput {
        let style = resolved.run_styles.iter().find(|s| {
            s.shape_id == run.shape_id
                && s.paragraph_index == run.paragraph_index
                && s.run_index == run.run_index
        });
        let (mut bold, italic, underline, strike, baseline_shift_pct1000, family, typeface) =
            style.map_or(
                (
                    false,
                    false,
                    xenon_raster::backend::TextDecoration::None,
                    xenon_raster::backend::TextDecoration::None,
                    0,
                    xenon_core::fonts::FontFamily::Carlito,
                    None,
                ),
                |s| {
                    (
                        s.bold,
                        s.italic,
                        s.underline,
                        s.strike,
                        s.baseline_shift_pct1000,
                        s.family,
                        s.typeface.clone(),
                    )
                },
            );
        if run.shape_id == rectangle_id {
            if let Some(forced) = bold_override {
                bold = forced;
            }
        }
        MultiRunTestInput {
            text: run.text.clone(),
            sz_centipt: run.sz_centipt,
            bold,
            italic,
            underline,
            strike,
            baseline_shift_pct1000,
            family,
            typeface,
            color: xenon_raster::backend::Rgba8 {
                r: run.color.r,
                g: run.color.g,
                b: run.color.b,
                a: run.color.a,
            },
            glyphs_emu: run.glyphs_emu.clone(),
        }
    };
    // Mirrors `xenon_core::render::text_run_to_glyph_run`'s own real
    // production logic exactly (see `reshape_glyphs_for_test`'s own doc
    // comment): production always resolves a real Carlito weight file and
    // re-shapes bold/italic runs against it instead of leaving `font_bytes`
    // `None` and `glyphs` shaped against `CARLITO_REGULAR` unconditionally.
    let unwrapped_paint_for = |input: &MultiRunTestInput| -> GlyphRunPaint {
        let selected_font_bytes =
            run_font_bytes_for_test(input.typeface.as_deref(), input.family, input.bold, input.italic);
        // Mirrors `text_run_to_glyph_run`'s own `selected_is_the_shaping_
        // font` check exactly (production doc comment: "a bold/italic
        // weight file, a different bundled family, or a real host face --
        // in one condition") -- `input.bold || input.italic` alone (this
        // closure's own original condition) is wrong the moment `family`
        // exists at all: a non-bold, non-italic run whose family isn't
        // Carlito still needs re-shaping, since `input.glyphs_emu` is
        // always Carlito-shaped (`ResolvedTextRun::glyphs_emu`'s own
        // invariant) and a different family's glyph ids/advances are not
        // meaningful against it -- reusing them paints garbled glyphs,
        // not merely a metric drift.
        let selected_is_the_shaping_font = std::ptr::eq(
            selected_font_bytes.as_ptr(),
            xenon_core::fonts::CARLITO_REGULAR.as_ptr(),
        );
        let glyphs_emu = if selected_is_the_shaping_font {
            input.glyphs_emu.clone()
        } else {
            reshape_glyphs_for_test(&input.text, input.sz_centipt, selected_font_bytes)
                .unwrap_or_else(|| input.glyphs_emu.clone())
        };
        GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0, // every call site below overwrites this
            sz_centipt: input.sz_centipt,
            color: input.color,
            bold: input.bold,
            italic: input.italic,
            font_bytes: Some(selected_font_bytes),
            underline: input.underline,
            strike: input.strike,
            baseline_shift_pct1000: input.baseline_shift_pct1000,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: glyphs_emu,
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        }
    };
    let glyph_runs_with = |bold_override: Option<bool>| -> Vec<(ObjectId, GlyphRunPaint)> {
        let mut out = Vec::new();
        let mut current_shape: Option<ObjectId> = None;
        let mut next_line_index: u32 = 0;
        let runs = &resolved.text_runs;
        let mut i = 0usize;
        while i < runs.len() {
            let shape_id = runs[i].shape_id;
            let paragraph_index = runs[i].paragraph_index;
            let mut j = i + 1;
            while j < runs.len()
                && runs[j].shape_id == shape_id
                && runs[j].paragraph_index == paragraph_index
            {
                j += 1;
            }
            if current_shape != Some(shape_id) {
                current_shape = Some(shape_id);
                next_line_index = 0;
            }

            // Mirrors `xenon_core::render::build_glyph_runs`'s own
            // `resolved_paragraph_align`/`apply_paragraph_alignment` join
            // exactly (see `apply_paragraph_alignment_for_test`'s own doc
            // comment) -- neither this deck's own paragraphs are
            // non-left-aligned today, but the cross-check below would stop
            // proving anything real if this test's own reconstruction
            // silently diverged from production's real alignment logic.
            let align = resolved
                .paragraph_aligns
                .iter()
                .find(|a| a.shape_id == shape_id && a.paragraph_index == paragraph_index)
                .map_or(xenon_model::tree::AlignKind::Left, |a| a.align);
            let shape_width_emu = resolved
                .scene
                .shapes
                .iter()
                .find(|s| s.id == shape_id)
                .map(|s| s.local_ext.0);
            let insets = resolved
                .text_insets
                .iter()
                .find(|(id, _)| *id == shape_id)
                .map_or_else(xenon_core::text::TextInsets::default, |&(_, i)| i);

            if j - i > 1 {
                let group: Vec<MultiRunTestInput> = runs[i..j]
                    .iter()
                    .map(|run| resolve_input(run, bold_override))
                    .collect();
                match wrap_multi_run_paragraph_for_test(shape_id, &group, &resolved.scene) {
                    Some(lines) => {
                        let last_idx = lines.len() - 1;
                        for (idx, mut line_entries) in lines.into_iter().enumerate() {
                            apply_paragraph_alignment_for_test(
                                &mut line_entries,
                                align,
                                shape_width_emu,
                                idx == last_idx,
                            insets,
                        );
                            let line_index = next_line_index;
                            for (id, mut paint) in line_entries {
                                paint.line_index = line_index;
                                out.push((id, paint));
                            }
                            next_line_index += 1;
                        }
                    }
                    None => {
                        let line_index = next_line_index;
                        let mut line_entries: Vec<(ObjectId, GlyphRunPaint)> = group
                            .iter()
                            .map(|input| (shape_id, unwrapped_paint_for(input)))
                            .collect();
                        apply_paragraph_alignment_for_test(
                            &mut line_entries,
                            align,
                            shape_width_emu,
                            true,
                        insets,
                        );
                        for (id, paint) in line_entries {
                            let mut paint = paint;
                            paint.line_index = line_index;
                            out.push((id, paint));
                        }
                        next_line_index += 1;
                    }
                }
            } else {
                let input = resolve_input(&runs[i], bold_override);
                let wrapped = wrap_single_run_paragraph_for_test(
                    shape_id,
                    &input.text,
                    input.sz_centipt,
                    &input.glyphs_emu,
                    input.bold,
                    input.italic,
                    input.underline,
                    input.strike,
                    input.baseline_shift_pct1000,
                    input.color,
                    input.family,
                    input.typeface.as_deref(),
                    &resolved.scene,
                );
                match wrapped {
                    Some(lines) => {
                        let last_idx = lines.len() - 1;
                        for (idx, (id, paint)) in lines.into_iter().enumerate() {
                            let mut single = vec![(id, paint)];
                            apply_paragraph_alignment_for_test(
                                &mut single,
                                align,
                                shape_width_emu,
                                idx == last_idx,
                            insets,
                        );
                            let (id, mut paint) = single.remove(0);
                            paint.line_index = next_line_index;
                            next_line_index += 1;
                            out.push((id, paint));
                        }
                    }
                    None => {
                        let mut single = vec![(shape_id, unwrapped_paint_for(&input))];
                        apply_paragraph_alignment_for_test(
                            &mut single,
                            align,
                            shape_width_emu,
                            true,
                        insets,
                        );
                        let (id, mut paint) = single.remove(0);
                        paint.line_index = next_line_index;
                        next_line_index += 1;
                        out.push((id, paint));
                    }
                }
            }
            i = j;
        }
        // Mirror `xenon_core::render::build_glyph_runs`'s own vertical-
        // origin post-pass exactly, via the same public function
        // production calls -- see `shape_line_top_offset_emu`'s own doc
        // comment for why this is a shared function, not a re-derivation.
        let mut vk = 0usize;
        while vk < out.len() {
            let shape_id = out[vk].0;
            let mut vend = vk + 1;
            while vend < out.len() && out[vend].0 == shape_id {
                vend += 1;
            }
            let insets = resolved
                .text_insets
                .iter()
                .find(|(id, _)| *id == shape_id)
                .map_or(xenon_core::text::TextInsets::ZERO, |&(_, i)| i);
            let first = &out[vk].1;
            let top_offset = xenon_core::text::shape_line_top_offset_emu(
                insets,
                first.sz_centipt,
                first.font_bytes,
            );
            for (_, g) in &mut out[vk..vend] {
                g.line_top_offset_emu = top_offset;
            }
            vk = vend;
        }
        out
    };

    let render_with = |bold_override: Option<bool>| -> Vec<u8> {
        let mut all_glyph_runs = glyph_runs_with(bold_override);
        all_glyph_runs.extend(table_glyph_runs.iter().cloned());
        all_glyph_runs.extend(dsp_glyph_runs.iter().cloned());
        xenon_raster::render::render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
            &resolved.scene,
            &fills,
            &kinds,
            &resolved.custom_paths,
            &strokes,
            &resolved.widths,
            &resolved.styles,
            SCALE_FX_ONE,
            background,
            &resolved.gradients,
            &all_glyph_runs,
            xenon_core::fonts::CARLITO_REGULAR,
            &resolved.images,
            &resolved.ole_objects,
            resolved.background_image.as_deref(),
            resolved.background_tile.as_ref(),
            Some(&resolved.background_fill_rect),
            resolved.background_duotone.as_ref(),
            resolved.background_alpha_pct1000,
            &resolved.line_ends,
            &shadows,
            // This e2e harness resolves no glows of its own; an empty
            // list is the "nothing authored" identity, so these renders
            // are byte-identical to what they produced before a:glow
            // existed.
            &[],
            &soft_edges,
            &resolved.path_gradients,
            resolved.background_gradient.as_ref(),
                    &xenon_raster::wmf::NoFaces,
            resolved.background_path_gradient.as_ref(),
        )
        .expect("renders")
    };

    let as_authored_png = render_with(None); // real run_styles, Rectangle 3 stays bold
    let unbolded_png = render_with(Some(false)); // same everything, Rectangle 3 forced non-bold

    // Cross-check: this test's own hand-assembled "as authored" render
    // must match the real production entry point exactly.
    let real_entry_point_png =
        render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    if as_authored_png != real_entry_point_png {
        let (w1, h1, p1) = decode_png(&as_authored_png);
        let (w2, h2, p2) = decode_png(&real_entry_point_png);
        eprintln!("DEBUG dims: manual=({w1},{h1}) real=({w2},{h2})");
        if (w1, h1) == (w2, h2) {
            let mut first = None;
            let mut count = 0;
            for y in 0..h1 {
                for x in 0..w1 {
                    let i = ((y * w1 + x) * 4) as usize;
                    if p1[i..i + 4] != p2[i..i + 4] {
                        count += 1;
                        if first.is_none() {
                            first = Some((x, y, p1[i..i + 4].to_vec(), p2[i..i + 4].to_vec()));
                        }
                    }
                }
            }
            eprintln!("DEBUG diff_px={count} first={first:?}");
        }
    }
    assert_eq!(
        as_authored_png, real_entry_point_png,
        "this test's own manual (shape_id, paragraph_index, run_index) join must reproduce \
         render_slide_png_with_theme's own bytes exactly -- otherwise it is not \
         actually exercising the real production path"
    );

    // Rectangle 3's own resolved device-px AABB (App K B.52's emu_to_px_
    // scaled, the exact conversion the raster backend itself uses) --
    // isolates the ink comparison to this one shape's own region, not
    // the whole (multi-shape) canvas.
    let rectangle = resolved
        .scene
        .shapes
        .iter()
        .find(|s| s.id == rectangle_id)
        .expect("Rectangle 3 is still in the (unpaintable-filtered) scene");
    let (emu_min_x, emu_min_y, emu_max_x, emu_max_y) = rectangle.device_aabb();
    let px = |emu: i64| -> i64 { xenon_layout::math::emu_to_px_scaled(emu, SCALE_FX_ONE) };
    let (min_x, min_y, max_x, max_y) = (px(emu_min_x), px(emu_min_y), px(emu_max_x), px(emu_max_y));

    let (w, h, as_authored_pixels) = decode_png(&as_authored_png);
    let (w2, h2, unbolded_pixels) = decode_png(&unbolded_png);
    assert_eq!(
        (w, h),
        (w2, h2),
        "both renders must be the same canvas size"
    );

    let count_ink_in_box = |pixels: &[u8]| -> usize {
        let mut count = 0usize;
        for y in min_y.max(0)..max_y.min(i64::from(h)) {
            for x in min_x.max(0)..max_x.min(i64::from(w)) {
                let i = ((y as u32 * w + x as u32) * 4) as usize;
                if pixels[i..i + 4] != [255, 255, 255, 255] {
                    count += 1;
                }
            }
        }
        count
    };
    let bold_ink = count_ink_in_box(&as_authored_pixels);
    let unbolded_ink = count_ink_in_box(&unbolded_pixels);
    assert!(
        bold_ink > 0,
        "sanity: Rectangle 3's own real WordArt text must paint real ink"
    );
    assert!(
        bold_ink > unbolded_ink,
        "the real authored b=\"1\" must paint strictly more ink within Rectangle \
         3's own region than the identical real shape/text/font/color/position \
         would with bold forced off: bold={bold_ink} unbolded={unbolded_ink}"
    );
}

/// The faux-italic sibling of the bold test above, against a different
/// real-world fixture: `Test_Examples/pptx/poi_alterman_security.pptx`
/// slide 1's "Rectangle 3" (`p:cNvPr id="2051"`, the `subTitle`
/// placeholder) authors `i="1"` (no `b`) on all three of its own
/// paragraphs' first (only) run — "Peter Alterman, Ph.D." / "Chair,
/// U.S. Federal PKI Policy Authority and" / "Assistant CIO/E-
/// Authentication, NIH", hand-verified against the fixture's raw slide1
/// XML. Unlike bold's stroke-and-fill (strictly more ink), a shear
/// redistributes each glyph's own ink sideways per row rather than
/// adding any — so the meaningful, non-brittle real-file claim here is
/// "the italic and non-italic renders differ inside this shape's own
/// region," not "paints more ink," with the same "must still paint some
/// real ink at all" and "must reproduce the real production entry
/// point's own bytes exactly" sanity checks the bold test already
/// established.
#[test]
fn real_world_poi_alterman_security_slide1_subtitle_italic_paints_differently_than_the_same_shape_would_unitalicized(
) {
    let Some(bytes) = test_examples_pptx_or_skip("poi_alterman_security.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let subtitle_id = ObjectId::derive_shape(slide1, 2051); // "Rectangle 3", the italic subtitle

    let mut resolved = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    // Mirrors `resolve_slide_render_inputs`'s own retain filter exactly,
    // not just `!unpaintable.contains` -- that function preserves three
    // deliberate exceptions (`ole_objects`, `tables`, `diagrams`: each a
    // subset of `unpaintable` whose own geometry must stay in `scene` to
    // anchor the raster backend's dedicated OLE-placeholder painting, or
    // this file's own `table_cell_paint_additions_for_test`/`diagram_
    // paint_additions_for_test` synthetic-shape anchoring, respectively).
    // A plain `!unpaintable.contains` here would silently strip any such
    // frame's geometry before either mechanism ever runs -- on a fixture
    // whose *layout* (not just its own slide) carries one (real-file
    // case: an OLE `p:graphicFrame` inherited from the slide layout,
    // `showMasterSp="0"` only suppresses *master* shapes, not layout
    // ones), that fabricates a real, silent divergence from `render_
    // slide_png_with_theme`'s own real bytes for a reason having nothing
    // to do with what the test actually targets.
    let unpaintable = resolved.unpaintable.clone();
    let ole_objects = resolved.ole_objects.clone();
    let tables = resolved.tables.clone();
    let diagrams = resolved.diagrams.clone();
    resolved.scene.shapes.retain(|s| {
        !unpaintable.contains(&s.id)
            || ole_objects.contains(&s.id)
            || tables.iter().any(|(id, _)| *id == s.id)
            || diagrams.iter().any(|(id, _)| *id == s.id)
    });
    let subtitle_styles: Vec<_> = resolved
        .run_styles
        .iter()
        .filter(|s| s.shape_id == subtitle_id)
        .collect();
    assert_eq!(
        subtitle_styles.len(),
        3,
        "sanity: the subtitle has three real authored paragraphs, one run each"
    );
    assert!(
        subtitle_styles.iter().all(|s| s.italic && !s.bold),
        "sanity: every one of the subtitle's three real paragraphs must resolve \
         italic == true, bold == false -- otherwise this test would trivially \
         pass for the wrong reason: {subtitle_styles:?}"
    );

    let mut fills: Vec<(ObjectId, xenon_raster::backend::Rgba8)> = resolved
        .fills
        .iter()
        .map(|&(id, c)| {
            (
                id,
                xenon_raster::backend::Rgba8 {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    a: c.a,
                },
            )
        })
        .collect();
    let mut strokes: Vec<(ObjectId, xenon_raster::backend::Rgba8)> = resolved
        .strokes
        .iter()
        .map(|&(id, c)| {
            (
                id,
                xenon_raster::backend::Rgba8 {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    a: c.a,
                },
            )
        })
        .collect();
    let background = xenon_raster::backend::Rgba8 {
        r: resolved.background.r,
        g: resolved.background.g,
        b: resolved.background.b,
        a: resolved.background.a,
    };
    // Mirrors `resolve_slide_render_inputs`'s own `ResolvedOuterShadow` ->
    // `ShadowPaint` / `ResolvedSoftEdge` -> `SoftEdgePaint` conversion
    // exactly (that function is private, so this test file's own manual
    // join re-derives it by hand, same posture as every other field it
    // reconstructs) -- `resolved.shadows`/`resolved.soft_edges` are
    // core-level types, not the raster backend's own paint-ready structs,
    // so a bare `&resolved.shadows` would not type-check against the real
    // production entry point's own call below.
    let shadows: Vec<(ObjectId, xenon_raster::backend::ShadowPaint)> = resolved
        .shadows
        .iter()
        .map(|&(id, sh)| {
            (
                id,
                xenon_raster::backend::ShadowPaint {
                    color: xenon_raster::backend::Rgba8 {
                        r: sh.color.r,
                        g: sh.color.g,
                        b: sh.color.b,
                        a: sh.color.a,
                    },
                    dx_emu: sh.dx_emu,
                    dy_emu: sh.dy_emu,
                    blur_emu: sh.blur_emu,
                    sy_pct1000: sh.sy_pct1000,
                    kx_60000ths: sh.kx_60000ths,
                    algn_bottom: sh.algn_bottom,
                },
            )
        })
        .collect();
    let soft_edges: Vec<(ObjectId, xenon_raster::backend::SoftEdgePaint)> = resolved
        .soft_edges
        .iter()
        .map(|&(id, se)| {
            (
                id,
                xenon_raster::backend::SoftEdgePaint {
                    rad_emu: se.rad_emu,
                },
            )
        })
        .collect();
    // Table cells + SmartArt dsp fallbacks: brand-new synthetic shapes/
    // fills/strokes/kinds/glyph runs, the exact same append (never
    // replacing anything already resolved above) `resolve_slide_render_
    // inputs` performs -- see `table_cell_paint_additions_for_test`'s own
    // doc comment for why a fixture with either, even one wholly
    // unrelated to what this test targets, would otherwise make this
    // test's own manual reconstruction diverge from the real production
    // bytes for a reason having nothing to do with bold/italic/underline.
    fills.extend(resolved.table_cell_fills.iter().map(|&(id, c)| {
        (
            id,
            xenon_raster::backend::Rgba8 {
                r: c.r,
                g: c.g,
                b: c.b,
                a: c.a,
            },
        )
    }));
    let mut kinds: Vec<(ObjectId, xenon_raster::scene::PathKind)> = resolved.kinds.clone();
    let (table_shapes, table_strokes, table_glyph_runs) =
        table_cell_paint_additions_for_test(&resolved.tables, &resolved.scene);
    resolved.scene.shapes.extend(table_shapes);
    strokes.extend(table_strokes);
    let (dsp_shapes, dsp_fills, dsp_strokes, dsp_kinds, dsp_glyph_runs, dsp_images) =
        diagram_paint_additions_for_test(&resolved.diagrams, &resolved.scene);
    resolved.scene.shapes.extend(dsp_shapes);
    fills.extend(dsp_fills);
    strokes.extend(dsp_strokes);
    kinds.extend(dsp_kinds);
    // A `dsp:sp`'s own `a:blipFill` -- extended into the same
    // `resolved.images` field every other picture source already
    // populates, mirroring production's own `images.extend(dsp_images)`
    // in `resolve_slide_render_inputs` (see `diagram_paint_additions_
    // for_test`'s own doc comment for why this mirror must stay faithful
    // even for a fixture unrelated to blipFill: an empty `dsp_images`
    // here is a no-op extend).
    resolved.images.extend(dsp_images);

    // Same manual `(shape_id, paragraph_index, run_index)` join as the bold
    // test's own `glyph_runs_with` (`text_run_to_glyph_run` is private to
    // `xenon_core::render`) -- `italic_override`, when `Some`, forces every
    // entry for `subtitle_id` specifically to that italic value, leaving
    // every other shape's own style (including the title's real bold)
    // untouched.
    //
    // **Also reproduces production's own wrapping now**
    // (`xenon_core::render::build_glyph_runs`/`wrap_single_run_paragraph`,
    // both private, LR-A3 steps 5-6's first wired slice): this fixture's
    // real title on the same slide genuinely overflows its own shape width
    // and now wraps in real production. Without grouping by `(shape_id,
    // paragraph_index)` and reproducing that wrap here too (`wrap_single_
    // run_paragraph_for_test`, mirroring the private original by hand, same
    // posture `reshape_glyphs_for_test` already established), the
    // "reproduces render_slide_png_with_theme's own bytes exactly"
    // cross-check below would fail for a reason unrelated to this test's
    // own subject (the subtitle's italic vs. non-italic ink) -- it would be
    // comparing a wrapped real render against an unwrapped hand-rolled one.
    // The subtitle's own three real paragraphs never overflow their own
    // shape width (hand-verified), so `italic_override` never changes
    // whether *this* shape wraps -- only the unrelated title's own
    // paragraph does, identically in both `italic_override` branches.
    let glyph_runs_with = |italic_override: Option<bool>| -> Vec<(ObjectId, GlyphRunPaint)> {
        let runs = &resolved.text_runs;
        let mut out = Vec::new();
        let mut current_shape: Option<ObjectId> = None;
        let mut next_line_index: u32 = 0;
        let mut i = 0usize;
        while i < runs.len() {
            let shape_id = runs[i].shape_id;
            let paragraph_index = runs[i].paragraph_index;
            let mut j = i + 1;
            while j < runs.len()
                && runs[j].shape_id == shape_id
                && runs[j].paragraph_index == paragraph_index
            {
                j += 1;
            }
            if current_shape != Some(shape_id) {
                current_shape = Some(shape_id);
                next_line_index = 0;
            }

            // Mirrors `xenon_core::render::build_glyph_runs`'s own
            // `resolved_paragraph_align`/`apply_paragraph_alignment` join
            // exactly -- same posture as the bold/underline-strike tests'
            // own identical join (see their shared comment). Missing this
            // entirely (as this closure originally did) silently
            // hardcodes every line to `AlignKind::Left`'s zero offset
            // regardless of what `paragraph_aligns` itself resolved --
            // invisible on a deck that happens to be left-aligned
            // already, but a real, silent divergence from `render_slide_
            // png_with_theme`'s own real bytes on any deck (like this
            // one) whose placeholder-chain-inherited `a:lstStyle` actually
            // authors `algn="ctr"`.
            let align = resolved
                .paragraph_aligns
                .iter()
                .find(|a| a.shape_id == shape_id && a.paragraph_index == paragraph_index)
                .map_or(xenon_model::tree::AlignKind::Left, |a| a.align);
            let shape_width_emu = resolved
                .scene
                .shapes
                .iter()
                .find(|s| s.id == shape_id)
                .map(|s| s.local_ext.0);
            let insets = resolved
                .text_insets
                .iter()
                .find(|(id, _)| *id == shape_id)
                .map_or_else(xenon_core::text::TextInsets::default, |&(_, i)| i);

            let style_with_override = |run_index: u32| -> (
                bool,
                bool,
                xenon_raster::backend::TextDecoration,
                xenon_raster::backend::TextDecoration,
                i32,
                xenon_core::fonts::FontFamily,
                Option<String>,
            ) {
                let style = resolved.run_styles.iter().find(|s| {
                    s.shape_id == shape_id
                        && s.paragraph_index == paragraph_index
                        && s.run_index == run_index
                });
                let (bold, mut italic, underline, strike, baseline_shift_pct1000, family, typeface) =
                    style.map_or(
                        (
                            false,
                            false,
                            xenon_raster::backend::TextDecoration::None,
                            xenon_raster::backend::TextDecoration::None,
                            0,
                            xenon_core::fonts::FontFamily::Carlito,
                            None,
                        ),
                        |s| {
                            (
                                s.bold,
                                s.italic,
                                s.underline,
                                s.strike,
                                s.baseline_shift_pct1000,
                                s.family,
                                s.typeface.clone(),
                            )
                        },
                    );
                if shape_id == subtitle_id {
                    if let Some(forced) = italic_override {
                        italic = forced;
                    }
                }
                (
                    bold,
                    italic,
                    underline,
                    strike,
                    baseline_shift_pct1000,
                    family,
                    typeface,
                )
            };

            // Mirrors `xenon_core::render::text_run_to_glyph_run`'s own
            // real production logic exactly (that function is private, so
            // this test's own manual join re-derives it by hand, same as
            // every other field here): production now always resolves a
            // real Carlito weight file and re-shapes bold/italic runs
            // against it (see `reshape_glyphs_for_test`'s own doc comment)
            // instead of leaving `font_bytes` `None` and `glyphs` shaped
            // against `CARLITO_REGULAR` unconditionally.
            let paint_for = |run: &xenon_core::text::ResolvedTextRun,
                             bold: bool,
                             italic: bool,
                             underline: xenon_raster::backend::TextDecoration,
                             strike: xenon_raster::backend::TextDecoration,
                             baseline_shift_pct1000: i32,
                             family: xenon_core::fonts::FontFamily,
                             typeface: Option<&str>|
             -> GlyphRunPaint {
                let selected_font_bytes = run_font_bytes_for_test(typeface, family, bold, italic);
                // See the bold/underline-strike tests' own identical
                // `selected_is_the_shaping_font` comment: `bold || italic`
                // alone is not sufficient once `family` exists.
                let selected_is_the_shaping_font = std::ptr::eq(
                    selected_font_bytes.as_ptr(),
                    xenon_core::fonts::CARLITO_REGULAR.as_ptr(),
                );
                let glyphs_emu = if selected_is_the_shaping_font {
                    run.glyphs_emu.clone()
                } else {
                    reshape_glyphs_for_test(&run.text, run.sz_centipt, selected_font_bytes)
                        .unwrap_or_else(|| run.glyphs_emu.clone())
                };
                GlyphRunPaint {
                    width_scale_pct1000: 100_000,
                    glyph_zones: None,
                    italic_correction: None,
                    outline_fit: None,
                    text_top_emu: 0,
                    line_index: 0, // every call site below overwrites this
                    sz_centipt: run.sz_centipt,
                    color: xenon_raster::backend::Rgba8 {
                        r: run.color.r,
                        g: run.color.g,
                        b: run.color.b,
                        a: run.color.a,
                    },
                    bold,
                    italic,
                    font_bytes: Some(selected_font_bytes),
                    underline,
                    strike,
                    baseline_shift_pct1000,
                    line_start_offset_emu: 0,
                    line_top_offset_emu: 0,
                    baseline_from_line_index: None,
                    glyphs: glyphs_emu,
                    reflection: None,
                    text_gradient: None,
                    shadow: None,
                    highlight: None,
                    symbol_bullet: None,
                    warp: None,
                    text_image: None,
                    unhinted_synthetic_bold: false,
                }
            };

            if j - i > 1 {
                // Multi-run paragraph: also reproduces production's now-
                // real multi-run wrap (`wrap_multi_run_paragraph`, private,
                // see `wrap_multi_run_paragraph_for_test`'s own doc
                // comment) -- this fixture's own multi-run paragraphs never
                // overflow their own shape width (hand-verified, same as
                // the subtitle's single-run ones above), so this always
                // falls through to the `None` branch below in practice
                // here, but the wrap attempt is real, not skipped, so this
                // test stays honest about what production actually does.
                let group: Vec<MultiRunTestInput> = runs[i..j]
                    .iter()
                    .map(|run| {
                        let (bold, italic, underline, strike, baseline_shift_pct1000, family, typeface) =
                            style_with_override(run.run_index);
                        MultiRunTestInput {
                            text: run.text.clone(),
                            sz_centipt: run.sz_centipt,
                            bold,
                            italic,
                            underline,
                            strike,
                            baseline_shift_pct1000,
                            color: xenon_raster::backend::Rgba8 {
                                r: run.color.r,
                                g: run.color.g,
                                b: run.color.b,
                                a: run.color.a,
                            },
                            family,
                            typeface,
                            glyphs_emu: run.glyphs_emu.clone(),
                        }
                    })
                    .collect();
                match wrap_multi_run_paragraph_for_test(shape_id, &group, &resolved.scene) {
                    Some(lines) => {
                        let last_idx = lines.len() - 1;
                        for (idx, mut line_entries) in lines.into_iter().enumerate() {
                            apply_paragraph_alignment_for_test(
                                &mut line_entries,
                                align,
                                shape_width_emu,
                                idx == last_idx,
                                insets,
                            );
                            let line_index = next_line_index;
                            for (id, mut paint) in line_entries {
                                paint.line_index = line_index;
                                out.push((id, paint));
                            }
                            next_line_index += 1;
                        }
                    }
                    None => {
                        let line_index = next_line_index;
                        let mut line_entries: Vec<(ObjectId, GlyphRunPaint)> = runs[i..j]
                            .iter()
                            .zip(&group)
                            .map(|(run, input)| {
                                (
                                    shape_id,
                                    paint_for(
                                        run,
                                        input.bold,
                                        input.italic,
                                        input.underline,
                                        input.strike,
                                        input.baseline_shift_pct1000,
                                        input.family,
                                        input.typeface.as_deref(),
                                    ),
                                )
                            })
                            .collect();
                        apply_paragraph_alignment_for_test(
                            &mut line_entries,
                            align,
                            shape_width_emu,
                            true,
                            insets,
                        );
                        for (id, mut paint) in line_entries {
                            paint.line_index = line_index;
                            out.push((id, paint));
                        }
                        next_line_index += 1;
                    }
                }
            } else {
                let run = &runs[i];
                let (bold, italic, underline, strike, baseline_shift_pct1000, family, typeface) =
                    style_with_override(run.run_index);
                let color = xenon_raster::backend::Rgba8 {
                    r: run.color.r,
                    g: run.color.g,
                    b: run.color.b,
                    a: run.color.a,
                };
                let wrapped = wrap_single_run_paragraph_for_test(
                    shape_id,
                    &run.text,
                    run.sz_centipt,
                    &run.glyphs_emu,
                    bold,
                    italic,
                    underline,
                    strike,
                    baseline_shift_pct1000,
                    color,
                    family,
                    typeface.as_deref(),
                    &resolved.scene,
                );
                match wrapped {
                    Some(lines) => {
                        let last_idx = lines.len() - 1;
                        for (idx, (id, paint)) in lines.into_iter().enumerate() {
                            let mut single = vec![(id, paint)];
                            apply_paragraph_alignment_for_test(
                                &mut single,
                                align,
                                shape_width_emu,
                                idx == last_idx,
                                insets,
                            );
                            let (id, mut paint) = single.remove(0);
                            paint.line_index = next_line_index;
                            next_line_index += 1;
                            out.push((id, paint));
                        }
                    }
                    None => {
                        let mut single = vec![(
                            shape_id,
                            paint_for(
                                run,
                                bold,
                                italic,
                                underline,
                                strike,
                                baseline_shift_pct1000,
                                family,
                                typeface.as_deref(),
                            ),
                        )];
                        apply_paragraph_alignment_for_test(
                            &mut single,
                            align,
                            shape_width_emu,
                            true,
                            insets,
                        );
                        let (id, mut paint) = single.remove(0);
                        paint.line_index = next_line_index;
                        next_line_index += 1;
                        out.push((id, paint));
                    }
                }
            }
            i = j;
        }
        // Mirror `xenon_core::render::build_glyph_runs`'s own vertical-
        // origin post-pass exactly, via the same public function
        // production calls -- see `shape_line_top_offset_emu`'s own doc
        // comment for why this is a shared function, not a re-derivation.
        let mut vk = 0usize;
        while vk < out.len() {
            let shape_id = out[vk].0;
            let mut vend = vk + 1;
            while vend < out.len() && out[vend].0 == shape_id {
                vend += 1;
            }
            let insets = resolved
                .text_insets
                .iter()
                .find(|(id, _)| *id == shape_id)
                .map_or(xenon_core::text::TextInsets::ZERO, |&(_, i)| i);
            let first = &out[vk].1;
            let top_offset = xenon_core::text::shape_line_top_offset_emu(
                insets,
                first.sz_centipt,
                first.font_bytes,
            );
            for (_, g) in &mut out[vk..vend] {
                g.line_top_offset_emu = top_offset;
            }
            vk = vend;
        }
        out
    };

    let render_with = |italic_override: Option<bool>| -> Vec<u8> {
        let mut all_glyph_runs = glyph_runs_with(italic_override);
        all_glyph_runs.extend(table_glyph_runs.iter().cloned());
        all_glyph_runs.extend(dsp_glyph_runs.iter().cloned());
        xenon_raster::render::render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
            &resolved.scene,
            &fills,
            &kinds,
            &resolved.custom_paths,
            &strokes,
            &resolved.widths,
            &resolved.styles,
            SCALE_FX_ONE,
            background,
            &resolved.gradients,
            &all_glyph_runs,
            xenon_core::fonts::CARLITO_REGULAR,
            &resolved.images,
            &resolved.ole_objects,
            resolved.background_image.as_deref(),
            resolved.background_tile.as_ref(),
            Some(&resolved.background_fill_rect),
            resolved.background_duotone.as_ref(),
            resolved.background_alpha_pct1000,
            &resolved.line_ends,
            &shadows,
            // This e2e harness resolves no glows of its own; an empty
            // list is the "nothing authored" identity, so these renders
            // are byte-identical to what they produced before a:glow
            // existed.
            &[],
            &soft_edges,
            &resolved.path_gradients,
            resolved.background_gradient.as_ref(),
                    &xenon_raster::wmf::NoFaces,
            resolved.background_path_gradient.as_ref(),
        )
        .expect("renders")
    };

    let as_authored_png = render_with(None); // real run_styles, subtitle stays italic
    let unitalicized_png = render_with(Some(false)); // same everything, subtitle forced upright

    // Cross-check: this test's own hand-assembled "as authored" render
    // must match the real production entry point exactly -- same "not
    // an artificial rig" proof the bold test performs.
    let real_entry_point_png =
        render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    if as_authored_png != real_entry_point_png {
        let (w1, h1, p1) = decode_png(&as_authored_png);
        let (w2, h2, p2) = decode_png(&real_entry_point_png);
        eprintln!("DEBUG dims: manual=({w1},{h1}) real=({w2},{h2})");
        if (w1, h1) == (w2, h2) {
            let mut first = None;
            let mut count = 0;
            for y in 0..h1 {
                for x in 0..w1 {
                    let i = ((y * w1 + x) * 4) as usize;
                    if p1[i..i + 4] != p2[i..i + 4] {
                        count += 1;
                        if first.is_none() {
                            first = Some((x, y, p1[i..i + 4].to_vec(), p2[i..i + 4].to_vec()));
                        }
                    }
                }
            }
            eprintln!("DEBUG diff_px={count} first={first:?}");
        }
    }
    assert_eq!(
        as_authored_png, real_entry_point_png,
        "this test's own manual (shape_id, paragraph_index, run_index) join must reproduce \
         render_slide_png_with_theme's own bytes exactly -- otherwise it is not \
         actually exercising the real production path"
    );

    // Rectangle 3's own resolved device-px AABB, isolating the pixel
    // comparison to this one shape's own region -- the title ("Rectangle
    // 2", real bold, unaffected by this test's own italic_override) sits
    // in a disjoint placeholder region and must not leak into either
    // count.
    let subtitle = resolved
        .scene
        .shapes
        .iter()
        .find(|s| s.id == subtitle_id)
        .expect("Rectangle 3 is still in the (unpaintable-filtered) scene");
    let (emu_min_x, emu_min_y, emu_max_x, emu_max_y) = subtitle.device_aabb();
    let px = |emu: i64| -> i64 { xenon_layout::math::emu_to_px_scaled(emu, SCALE_FX_ONE) };
    let (min_x, min_y, max_x, max_y) = (px(emu_min_x), px(emu_min_y), px(emu_max_x), px(emu_max_y));

    let (w, h, as_authored_pixels) = decode_png(&as_authored_png);
    let (w2, h2, unitalicized_pixels) = decode_png(&unitalicized_png);
    assert_eq!(
        (w, h),
        (w2, h2),
        "both renders must be the same canvas size"
    );

    let ink_in_box = |pixels: &[u8]| -> usize {
        let mut count = 0usize;
        for y in min_y.max(0)..max_y.min(i64::from(h)) {
            for x in min_x.max(0)..max_x.min(i64::from(w)) {
                let i = ((y as u32 * w + x as u32) * 4) as usize;
                if pixels[i..i + 4] != [255, 255, 255, 255] {
                    count += 1;
                }
            }
        }
        count
    };
    let differing_pixels_in_box = || -> usize {
        let mut count = 0usize;
        for y in min_y.max(0)..max_y.min(i64::from(h)) {
            for x in min_x.max(0)..max_x.min(i64::from(w)) {
                let i = ((y as u32 * w + x as u32) * 4) as usize;
                if as_authored_pixels[i..i + 4] != unitalicized_pixels[i..i + 4] {
                    count += 1;
                }
            }
        }
        count
    };

    assert!(
        ink_in_box(&as_authored_pixels) > 0,
        "sanity: Rectangle 3's own real subtitle text must paint real ink"
    );
    assert!(
        differing_pixels_in_box() > 0,
        "the real authored i=\"1\" must paint at least some pixels differently \
         within Rectangle 3's own region than the identical real shape/text/\
         font/color/position would with italic forced off -- a real shear \
         moves ink sideways even though it need not add any"
    );
}

/// `xenon_core::text::resolve_slide_run_styles` against
/// `Test_Examples/pptx/poi_pptx2svg.pptx` slide1's pangram paragraph — the
/// exact real fixture/paragraph the sixty-fifth run's own real-file CLI
/// evidence used, and whose four real authored attributes that run's own
/// `docs/PROGRESS.md` entry named as "not done" (hand-verified directly
/// against the raw XML): "over" (`u="sng"`, no `strike`), "a lazy "
/// (`b="1" i="1" u="sng" strike="sngStrike"`), "jumped"
/// (`b="1" i="1" baseline="30000"`, superscript), "dog"
/// (`baseline="-25000"`, subscript). "Content Placeholder 4" is
/// `p:cNvPr id="5"`; the pangram is that shape's fourth paragraph
/// (`paragraph_index` 3); run indices counted directly off the raw XML's
/// own run sequence ("A" " " "quick" " " "brown" " " "fox" " " "jumped"
/// " " "over" " " "a lazy " "dog" -> indices 0..=13).
#[test]
fn real_world_poi_pptx2svg_slide1_pangram_detects_underline_strike_and_baseline_shift() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let content_id = ObjectId::derive_shape(slide1, 5); // "Content Placeholder 4"

    let tree = lift_part_tree(&bytes, slide1);
    let text_runs = xenon_core::text::resolve_slide_text_runs(
        &tree,
        &xenon_core::theme::ClrMap::default(),
        &xenon_core::theme::ColorScheme::default(),
    );
    let styles = resolve_slide_run_styles(&tree, &xenon_core::theme::FontScheme::default());

    let style_at = |run_index: u32| {
        styles
            .iter()
            .find(|s| {
                s.shape_id == content_id && s.paragraph_index == 3 && s.run_index == run_index
            })
            .unwrap_or_else(|| panic!("no resolved style for run_index {run_index}"))
    };
    let text_at = |run_index: u32| {
        text_runs
            .iter()
            .find(|r| {
                r.shape_id == content_id && r.paragraph_index == 3 && r.run_index == run_index
            })
            .unwrap_or_else(|| panic!("no resolved text run for run_index {run_index}"))
            .text
            .as_str()
    };

    assert_eq!(
        text_at(10),
        "over",
        "sanity: run_index 10 must be the word \"over\""
    );
    let over_style = style_at(10);
    assert_eq!(
        over_style.underline,
        xenon_raster::backend::TextDecoration::Single,
        "\"over\"'s real a:rPr@u=\"sng\" must resolve to TextDecoration::Single, \
         got {over_style:?}"
    );
    assert_eq!(
        over_style.strike,
        xenon_raster::backend::TextDecoration::None,
        "\"over\" authors no @strike -- must stay None, got {over_style:?}"
    );

    assert_eq!(
        text_at(12),
        "a lazy ",
        "sanity: run_index 12 must be \"a lazy \""
    );
    let a_lazy_style = style_at(12);
    assert_eq!(
        a_lazy_style.underline,
        xenon_raster::backend::TextDecoration::Single,
        "\"a lazy \"'s real a:rPr@u=\"sng\" must resolve to Single, got {a_lazy_style:?}"
    );
    assert_eq!(
        a_lazy_style.strike,
        xenon_raster::backend::TextDecoration::Single,
        "\"a lazy \"'s real a:rPr@strike=\"sngStrike\" must resolve to Single, \
         got {a_lazy_style:?}"
    );

    assert_eq!(
        text_at(8),
        "jumped",
        "sanity: run_index 8 must be \"jumped\""
    );
    assert_eq!(
        style_at(8).baseline_shift_pct1000,
        30_000,
        "\"jumped\"'s real a:rPr@baseline=\"30000\" must resolve verbatim"
    );

    assert_eq!(text_at(13), "dog", "sanity: run_index 13 must be \"dog\"");
    assert_eq!(
        style_at(13).baseline_shift_pct1000,
        -25_000,
        "\"dog\"'s real a:rPr@baseline=\"-25000\" must resolve verbatim"
    );

    // A real, unrelated run in the same paragraph (plain "A", run_index 0)
    // must stay at every default -- sanity that this test's own real-file
    // indices aren't accidentally matching everything.
    let plain_style = style_at(0);
    assert_eq!(
        plain_style.underline,
        xenon_raster::backend::TextDecoration::None
    );
    assert_eq!(
        plain_style.strike,
        xenon_raster::backend::TextDecoration::None
    );
    assert_eq!(plain_style.baseline_shift_pct1000, 0);
}

/// `xenon_core::text::resolve_run_color_full`'s two real, pixel-verified
/// rendering-fidelity bugs, both against `poi_pptx2svg.pptx` slide1
/// through the full production entry point
/// (`resolve_slide_scene_with_theme`, the exact call
/// `render_slide_png_with_theme` itself makes) — proof the real deck's
/// own raw XML resolves correctly end to end, not just a synthetic
/// snippet modeled after it (`xenon_core::text`'s own unit tests already
/// cover that half, against a hand-authored fixture built from these same
/// real snippets).
///
/// **BUG 1**: "Content Placeholder 4"'s pangram paragraph's "brown" run
/// (`paragraph_index` 3, `run_index` 4 — the same real run-index
/// numbering `real_world_poi_pptx2svg_slide1_pangram_detects_underline_
/// strike_and_baseline_shift` above already established) authors
/// `<a:schemeClr val="accent2"><a:lumMod val="50000"/></a:schemeClr>` —
/// must resolve to the lumMod-50%-darkened color, not the theme's raw,
/// untransformed accent2 (`C0504D`/rgb(192,80,77)) `resolve_run_color`'s
/// narrower scope used to leave it at.
///
/// **BUG 2**: "Oval 5"'s own "POI" run (`paragraph_index` 0, `run_index`
/// 0) carries no color of its own at all; "Oval 5"'s own
/// `p:style/a:fontRef` names `<a:schemeClr val="lt1"/>` (this deck's
/// "light 1" slot, white) — must resolve to that, not the hardcoded
/// opaque-black terminal default every colorless run used to fall
/// straight to.
#[test]
fn real_world_poi_pptx2svg_slide1_run_color_applies_transform_chain_and_style_ref_fallback() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");

    let content_id = ObjectId::derive_shape(slide1, 5); // "Content Placeholder 4"
    let brown = scene
        .text_runs
        .iter()
        .find(|r| r.shape_id == content_id && r.paragraph_index == 3 && r.run_index == 4)
        .expect("the brown run resolves");
    assert_eq!(brown.text, "brown", "sanity: run_index 4 must be \"brown\"");
    assert_ne!(
        (brown.color.r, brown.color.g, brown.color.b),
        (0xC0, 0x50, 0x4D),
        "BUG 1: \"brown\"'s own lumMod 50% transform chain must be applied, \
         not left at the theme's raw, untransformed accent2"
    );
    // Independently recomputed via the exact same pipeline
    // (`xenon_layout::color::apply_color_transforms`) this fix wires in
    // (accent2 = C0504D per this deck's own `ppt/theme/theme1.xml`) — not
    // a hand-derived approximation, so this can never drift from the
    // pipeline's own math.
    let expected_brown = xenon_layout::color::apply_color_transforms(
        (0xC0, 0x50, 0x4D),
        &[xenon_layout::color::ColorTransformOp::LumMod(50_000)],
    );
    assert_eq!(brown.color, expected_brown);

    let oval_id = ObjectId::derive_shape(slide1, 6); // "Oval 5"
    let poi = scene
        .text_runs
        .iter()
        .find(|r| r.shape_id == oval_id && r.paragraph_index == 0 && r.run_index == 0)
        .expect("the POI run resolves");
    assert_eq!(poi.text, "POI", "sanity: run_index 0 must be \"POI\"");
    assert_ne!(
        (poi.color.r, poi.color.g, poi.color.b),
        (0, 0, 0),
        "BUG 2: a colorless run must fall back to its owning shape's own \
         p:style/a:fontRef color, not the hardcoded opaque-black default"
    );
    assert_eq!(
        (poi.color.r, poi.color.g, poi.color.b),
        (0xFF, 0xFF, 0xFF),
        "\"Oval 5\"'s own p:style/a:fontRef names lt1 (white) in this deck's theme"
    );
}

/// The real, pixel-verified `Test_Examples/pptx/poi_themes.pptx` slide1
/// bug this run closes: "Subtitle 2" (`p:ph type="subTitle" idx="1"`,
/// `cNvPr id="3"`) has a completely empty `<p:spPr/>` (no `a:xfrm`) and an
/// equally empty `<a:lstStyle/>` of its own, with no `p:style` on the
/// shape and no color on its one run either -- so its real, muted-gray
/// color (real PowerPoint 16.0 COM export: RGB(137,137,137), confirmed
/// by direct pixel sampling) is authored *only* on this slide's own
/// `ppt/slideLayouts/slideLayout1.xml`'s matching `subTitle idx="1"`
/// placeholder's own `p:txBody/a:lstStyle/a:lvl1pPr/a:defRPr/a:solidFill`
/// (`<a:schemeClr val="tx1"><a:tint val="75000"/></a:schemeClr>`) --
/// previously unreachable by any resolver in this crate, always
/// resolving to opaque black instead. "Title 1" (`ctrTitle`, `cNvPr
/// id="2"`) is this fixture's own honest **negative** case: its own
/// layout/master placeholders both have empty `<a:lstStyle/>` too, so it
/// legitimately falls all the way to the hardcoded opaque-black terminal
/// default either way -- proving this change is additive (the subtitle
/// gains a real inherited color; the title's own, already-correct, black
/// is untouched) rather than a blanket recolor.
#[test]
fn real_world_poi_themes_slide1_subtitle_inherits_its_gray_color_from_the_layouts_own_lst_style() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_themes.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");

    let subtitle_id = ObjectId::derive_shape(slide1, 3); // "Subtitle 2"
    let subtitle_run = scene
        .text_runs
        .iter()
        .find(|r| r.shape_id == subtitle_id && r.paragraph_index == 0 && r.run_index == 0)
        .expect("the subtitle run resolves");
    assert_eq!(subtitle_run.text, "No subtitle", "sanity: the subtitle's own run text");
    assert_ne!(
        (subtitle_run.color.r, subtitle_run.color.g, subtitle_run.color.b),
        (0, 0, 0),
        "the subtitle placeholder must inherit its layout's own a:lstStyle \
         color, not fall all the way to opaque black"
    );
    // Independently recomputed via the exact same pipeline
    // (`xenon_layout::color::apply_color_transforms`) this fix wires in --
    // tx1 -> dk1 -> sysClr windowText lastClr 000000 (this theme's own
    // clrScheme) tinted 75%, not a hand-derived approximation.
    let expected = xenon_layout::color::apply_color_transforms(
        (0, 0, 0),
        &[xenon_layout::color::ColorTransformOp::Tint(75_000)],
    );
    assert_eq!(
        (subtitle_run.color.r, subtitle_run.color.g, subtitle_run.color.b),
        (expected.r, expected.g, expected.b),
    );
    assert_eq!(
        (subtitle_run.color.r, subtitle_run.color.g, subtitle_run.color.b),
        (137, 137, 137),
        "must match real PowerPoint 16.0's own COM-exported pixel color for this run"
    );

    let title_id = ObjectId::derive_shape(slide1, 2); // "Title 1"
    let title_run = scene
        .text_runs
        .iter()
        .find(|r| r.shape_id == title_id && r.paragraph_index == 0 && r.run_index == 0)
        .expect("the title run resolves");
    assert_eq!(title_run.text, "Standard Office theme");
    assert_eq!(
        (title_run.color.r, title_run.color.g, title_run.color.b),
        (0, 0, 0),
        "negative case: the title's own layout/master placeholders both have \
         empty a:lstStyle, so it legitimately still resolves opaque black"
    );
}

/// The real, user-reported bug this run closes: `Test_Examples/pptx/
/// poi_2411-Performance_Up.pptx` slide13 ("Monitoring Solaris: SE
/// Toolkit", a real ApacheCon conference slide). The title shape (cNvPr
/// id 39938, `p:ph type="title"`) has a completely empty `<p:spPr/>` and
/// an equally empty `<a:lstStyle/>` of its own, with no `p:style` and no
/// `a:rPr` color/size/algn of any kind on its one run/paragraph -- so its
/// title color and centered alignment are authored *only* on the deck's
/// own `ppt/slideMasters/slideMaster1.xml` `<p:txStyles><p:titleStyle>
/// <a:lvl1pPr algn="ctr"><a:defRPr sz="4400"><a:solidFill><a:srgbClr
/// val="276288"/>` -- previously unreachable by any resolver in this
/// crate (no placeholder SHAPE's own `a:lstStyle` at any level, slide/
/// layout/master alike, ever carries it). The body shape (cNvPr id
/// 39939, `p:ph type="body" sz="half" idx="1"`) has three paragraphs each
/// authoring `<a:rPr sz="2800"/>` (an explicit size, but no color and no
/// `a:pPr` at all) -- so their color and bullet glyph are likewise
/// authored only on the master's own `<p:bodyStyle><a:lvl1pPr><a:buChar
/// char="•"/><a:defRPr><a:solidFill><a:srgbClr val="276288"/>`.
#[test]
fn real_world_poi_2411_slide13_title_and_body_inherit_color_align_and_bullet_from_the_masters_own_txstyles(
) {
    let Some(bytes) = test_examples_pptx_or_skip("poi_2411-Performance_Up.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide13 = names
        .iter()
        .find(|n| n.ends_with("slide13.xml"))
        .expect("slide13 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide13).expect("resolves");

    // srgbClr 276288 -- the master titleStyle/bodyStyle's own shared color,
    // independently converted (not hand-derived): 0x27/0x62/0x88.
    let expected_master_color = (0x27u8, 0x62u8, 0x88u8);

    let title_id = ObjectId::derive_shape(slide13, 39938); // "Rectangle 2" (title)
    let title_run = scene
        .text_runs
        .iter()
        .find(|r| r.shape_id == title_id && r.paragraph_index == 0 && r.run_index == 0)
        .expect("the title run resolves");
    assert_eq!(title_run.text, "Monitoring Solaris: SE Toolkit");
    assert_eq!(
        (title_run.color.r, title_run.color.g, title_run.color.b),
        expected_master_color,
        "the title run must inherit the master's own p:txStyles titleStyle \
         color, not the hardcoded opaque-black default: {title_run:?}"
    );
    assert_eq!(
        title_run.sz_centipt, 4400,
        "the title run must inherit the master's own p:txStyles titleStyle \
         sz=4400 (44pt), the pre-existing FIX-PLAN-001 SS3.3 size tier"
    );

    let title_align = scene
        .paragraph_aligns
        .iter()
        .find(|a| a.shape_id == title_id && a.paragraph_index == 0)
        .expect("the title paragraph's align resolves");
    assert_eq!(
        title_align.align,
        xenon_model::tree::AlignKind::Center,
        "the title paragraph must inherit the master's own p:txStyles \
         titleStyle algn=\"ctr\", not the hardcoded Left default: {title_align:?}"
    );

    let body_id = ObjectId::derive_shape(slide13, 39939); // "Rectangle 4" (body)
    let body_texts = ["Lightweight", "Programmable", "Alive"];
    for (i, expected_text) in body_texts.iter().enumerate() {
        let paragraph_index = u32::try_from(i).expect("small index");
        let body_run = scene
            .text_runs
            .iter()
            .find(|r| {
                r.shape_id == body_id && r.paragraph_index == paragraph_index && r.run_index == 0
            })
            .unwrap_or_else(|| panic!("body paragraph {i}'s run resolves"));
        assert_eq!(&body_run.text, expected_text);
        // The direct `a:rPr sz="2800"` always wins -- this tier is
        // unaffected by this run's own fix, asserted here as a sanity
        // check that the master color/bullet fix didn't disturb it.
        assert_eq!(body_run.sz_centipt, 2800);
        assert_eq!(
            (body_run.color.r, body_run.color.g, body_run.color.b),
            expected_master_color,
            "body paragraph {i}'s run must inherit the master's own \
             p:txStyles bodyStyle color, not the hardcoded opaque-black \
             default: {body_run:?}"
        );

        let body_bullet = scene
            .paragraph_bullets
            .iter()
            .find(|b| b.shape_id == body_id && b.paragraph_index == paragraph_index)
            .unwrap_or_else(|| panic!("body paragraph {i}'s bullet resolves"));
        assert_eq!(
            body_bullet.kind,
            Some(xenon_model::tree::BulletKind::Char("\u{2022}".to_string())),
            "body paragraph {i} must inherit the master's own p:txStyles \
             bodyStyle a:buChar char=\"\u{2022}\" bullet, not no bullet at \
             all: {body_bullet:?}"
        );
    }
}

/// Gap #2's real-file **painting** proof for underline/strikethrough,
/// against the same `poi_pptx2svg.pptx` pangram the detection test above
/// verified — the identical "as-authored vs. forced-off, more ink, and
/// byte-identical to the real production entry point" methodology
/// `real_world_lo_sd_tdf114848_slide1_bold_wordart_paints_more_ink_...`
/// already established for bold, applied to underline/strike here: "over"
/// (underline only) and "a lazy " (underline **and** strike together)
/// forced to `TextDecoration::None` must paint strictly less ink within
/// "Content Placeholder 4"'s own region than the real, as-authored render.
#[test]
fn real_world_poi_pptx2svg_slide1_underline_and_strike_paint_more_ink_than_forced_off() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let content_id = ObjectId::derive_shape(slide1, 5); // "Content Placeholder 4"

    let mut resolved = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    // Mirrors `resolve_slide_render_inputs`'s own retain filter exactly,
    // not just `!unpaintable.contains` -- that function preserves three
    // deliberate exceptions (`ole_objects`, `tables`, `diagrams`: each a
    // subset of `unpaintable` whose own geometry must stay in `scene` to
    // anchor the raster backend's dedicated OLE-placeholder painting, or
    // this file's own `table_cell_paint_additions_for_test`/`diagram_
    // paint_additions_for_test` synthetic-shape anchoring, respectively).
    // A plain `!unpaintable.contains` here would silently strip any such
    // frame's geometry before either mechanism ever runs -- on a fixture
    // whose *layout* (not just its own slide) carries one (real-file
    // case: an OLE `p:graphicFrame` inherited from the slide layout,
    // `showMasterSp="0"` only suppresses *master* shapes, not layout
    // ones), that fabricates a real, silent divergence from `render_
    // slide_png_with_theme`'s own real bytes for a reason having nothing
    // to do with what the test actually targets.
    let unpaintable = resolved.unpaintable.clone();
    let ole_objects = resolved.ole_objects.clone();
    let tables = resolved.tables.clone();
    let diagrams = resolved.diagrams.clone();
    resolved.scene.shapes.retain(|s| {
        !unpaintable.contains(&s.id)
            || ole_objects.contains(&s.id)
            || tables.iter().any(|(id, _)| *id == s.id)
            || diagrams.iter().any(|(id, _)| *id == s.id)
    });
    assert!(
        resolved.run_styles.iter().any(|s| s.shape_id == content_id
            && s.paragraph_index == 3
            && s.run_index == 10
            && s.underline == xenon_raster::backend::TextDecoration::Single),
        "sanity: \"over\" must still resolve a real Single underline (see the \
         sibling detection test) -- otherwise this test would trivially pass \
         for the wrong reason"
    );

    let mut fills: Vec<(ObjectId, xenon_raster::backend::Rgba8)> = resolved
        .fills
        .iter()
        .map(|&(id, c)| {
            (
                id,
                xenon_raster::backend::Rgba8 {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    a: c.a,
                },
            )
        })
        .collect();
    let mut strokes: Vec<(ObjectId, xenon_raster::backend::Rgba8)> = resolved
        .strokes
        .iter()
        .map(|&(id, c)| {
            (
                id,
                xenon_raster::backend::Rgba8 {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    a: c.a,
                },
            )
        })
        .collect();
    let background = xenon_raster::backend::Rgba8 {
        r: resolved.background.r,
        g: resolved.background.g,
        b: resolved.background.b,
        a: resolved.background.a,
    };
    // Mirrors `resolve_slide_render_inputs`'s own `ResolvedOuterShadow` ->
    // `ShadowPaint` / `ResolvedSoftEdge` -> `SoftEdgePaint` conversion
    // exactly (that function is private, so this test file's own manual
    // join re-derives it by hand, same posture as every other field it
    // reconstructs) -- `resolved.shadows`/`resolved.soft_edges` are
    // core-level types, not the raster backend's own paint-ready structs,
    // so a bare `&resolved.shadows` would not type-check against the real
    // production entry point's own call below.
    let shadows: Vec<(ObjectId, xenon_raster::backend::ShadowPaint)> = resolved
        .shadows
        .iter()
        .map(|&(id, sh)| {
            (
                id,
                xenon_raster::backend::ShadowPaint {
                    color: xenon_raster::backend::Rgba8 {
                        r: sh.color.r,
                        g: sh.color.g,
                        b: sh.color.b,
                        a: sh.color.a,
                    },
                    dx_emu: sh.dx_emu,
                    dy_emu: sh.dy_emu,
                    blur_emu: sh.blur_emu,
                    sy_pct1000: sh.sy_pct1000,
                    kx_60000ths: sh.kx_60000ths,
                    algn_bottom: sh.algn_bottom,
                },
            )
        })
        .collect();
    let soft_edges: Vec<(ObjectId, xenon_raster::backend::SoftEdgePaint)> = resolved
        .soft_edges
        .iter()
        .map(|&(id, se)| {
            (
                id,
                xenon_raster::backend::SoftEdgePaint {
                    rad_emu: se.rad_emu,
                },
            )
        })
        .collect();
    // Table cells + SmartArt dsp fallbacks: brand-new synthetic shapes/
    // fills/strokes/kinds/glyph runs, the exact same append (never
    // replacing anything already resolved above) `resolve_slide_render_
    // inputs` performs -- see `table_cell_paint_additions_for_test`'s own
    // doc comment for why a fixture with either, even one wholly
    // unrelated to what this test targets, would otherwise make this
    // test's own manual reconstruction diverge from the real production
    // bytes for a reason having nothing to do with bold/italic/underline.
    fills.extend(resolved.table_cell_fills.iter().map(|&(id, c)| {
        (
            id,
            xenon_raster::backend::Rgba8 {
                r: c.r,
                g: c.g,
                b: c.b,
                a: c.a,
            },
        )
    }));
    let mut kinds: Vec<(ObjectId, xenon_raster::scene::PathKind)> = resolved.kinds.clone();
    let (table_shapes, table_strokes, table_glyph_runs) =
        table_cell_paint_additions_for_test(&resolved.tables, &resolved.scene);
    resolved.scene.shapes.extend(table_shapes);
    strokes.extend(table_strokes);
    let (dsp_shapes, dsp_fills, dsp_strokes, dsp_kinds, dsp_glyph_runs, dsp_images) =
        diagram_paint_additions_for_test(&resolved.diagrams, &resolved.scene);
    resolved.scene.shapes.extend(dsp_shapes);
    fills.extend(dsp_fills);
    strokes.extend(dsp_strokes);
    kinds.extend(dsp_kinds);
    // A `dsp:sp`'s own `a:blipFill` -- extended into the same
    // `resolved.images` field every other picture source already
    // populates, mirroring production's own `images.extend(dsp_images)`
    // in `resolve_slide_render_inputs` (see `diagram_paint_additions_
    // for_test`'s own doc comment for why this mirror must stay faithful
    // even for a fixture unrelated to blipFill: an empty `dsp_images`
    // here is a no-op extend).
    resolved.images.extend(dsp_images);

    // Same `(shape_id, paragraph_index)` grouping + per-group wrap decision
    // as the bold/italic tests' own `glyph_runs_with` (see the bold test's
    // own comment for why a flat, never-wraps reconstruction is no longer
    // sufficient) -- `force_decorations_off`, when true, zeroes underline/
    // strike for run_index 10 ("over") and 12 ("a lazy ") specifically,
    // leaving every other run's own real style (including "a lazy "'s own
    // real bold/italic) untouched. This paragraph (index 3, the pangram) is
    // itself multi-run and, at its real `normAutofit`-shrunk size, still
    // overflows "Content Placeholder 4"'s own width and wraps.
    let resolve_input = |run: &xenon_core::text::ResolvedTextRun,
                         force_decorations_off: bool|
     -> MultiRunTestInput {
        let style = resolved.run_styles.iter().find(|s| {
            s.shape_id == run.shape_id
                && s.paragraph_index == run.paragraph_index
                && s.run_index == run.run_index
        });
        let (bold, italic, mut underline, mut strike, baseline_shift_pct1000, family, typeface) =
            style.map_or(
                (
                    false,
                    false,
                    xenon_raster::backend::TextDecoration::None,
                    xenon_raster::backend::TextDecoration::None,
                    0,
                    xenon_core::fonts::FontFamily::Carlito,
                    None,
                ),
                |s| {
                    (
                        s.bold,
                        s.italic,
                        s.underline,
                        s.strike,
                        s.baseline_shift_pct1000,
                        s.family,
                        s.typeface.clone(),
                    )
                },
            );
        if force_decorations_off
            && run.shape_id == content_id
            && run.paragraph_index == 3
            && (run.run_index == 10 || run.run_index == 12)
        {
            underline = xenon_raster::backend::TextDecoration::None;
            strike = xenon_raster::backend::TextDecoration::None;
        }
        MultiRunTestInput {
            text: run.text.clone(),
            sz_centipt: run.sz_centipt,
            bold,
            italic,
            underline,
            strike,
            baseline_shift_pct1000,
            family,
            typeface,
            color: xenon_raster::backend::Rgba8 {
                r: run.color.r,
                g: run.color.g,
                b: run.color.b,
                a: run.color.a,
            },
            glyphs_emu: run.glyphs_emu.clone(),
        }
    };
    // Mirrors `xenon_core::render::text_run_to_glyph_run`'s own real
    // production logic exactly (see `reshape_glyphs_for_test`'s own doc
    // comment): production always resolves a real Carlito weight file and
    // re-shapes bold/italic runs against it instead of leaving `font_bytes`
    // `None` and `glyphs` shaped against `CARLITO_REGULAR` unconditionally.
    let unwrapped_paint_for = |input: &MultiRunTestInput| -> GlyphRunPaint {
        let selected_font_bytes =
            run_font_bytes_for_test(input.typeface.as_deref(), input.family, input.bold, input.italic);
        // Mirrors `text_run_to_glyph_run`'s own `selected_is_the_shaping_
        // font` check exactly (production doc comment: "a bold/italic
        // weight file, a different bundled family, or a real host face --
        // in one condition") -- `input.bold || input.italic` alone (this
        // closure's own original condition) is wrong the moment `family`
        // exists at all: a non-bold, non-italic run whose family isn't
        // Carlito still needs re-shaping, since `input.glyphs_emu` is
        // always Carlito-shaped (`ResolvedTextRun::glyphs_emu`'s own
        // invariant) and a different family's glyph ids/advances are not
        // meaningful against it -- reusing them paints garbled glyphs,
        // not merely a metric drift.
        let selected_is_the_shaping_font = std::ptr::eq(
            selected_font_bytes.as_ptr(),
            xenon_core::fonts::CARLITO_REGULAR.as_ptr(),
        );
        let glyphs_emu = if selected_is_the_shaping_font {
            input.glyphs_emu.clone()
        } else {
            reshape_glyphs_for_test(&input.text, input.sz_centipt, selected_font_bytes)
                .unwrap_or_else(|| input.glyphs_emu.clone())
        };
        GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0, // every call site below overwrites this
            sz_centipt: input.sz_centipt,
            color: input.color,
            bold: input.bold,
            italic: input.italic,
            font_bytes: Some(selected_font_bytes),
            underline: input.underline,
            strike: input.strike,
            baseline_shift_pct1000: input.baseline_shift_pct1000,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: glyphs_emu,
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        }
    };
    let glyph_runs_with = |force_decorations_off: bool| -> Vec<(ObjectId, GlyphRunPaint)> {
        let mut out = Vec::new();
        let mut current_shape: Option<ObjectId> = None;
        let mut next_line_index: u32 = 0;
        let runs = &resolved.text_runs;
        let mut i = 0usize;
        while i < runs.len() {
            let shape_id = runs[i].shape_id;
            let paragraph_index = runs[i].paragraph_index;
            let mut j = i + 1;
            while j < runs.len()
                && runs[j].shape_id == shape_id
                && runs[j].paragraph_index == paragraph_index
            {
                j += 1;
            }
            if current_shape != Some(shape_id) {
                current_shape = Some(shape_id);
                next_line_index = 0;
            }

            // See the bold/italic tests' own `glyph_runs_with` for why this
            // test's own reconstruction must resolve alignment too, exactly
            // mirroring `xenon_core::render::build_glyph_runs`'s own join.
            let align = resolved
                .paragraph_aligns
                .iter()
                .find(|a| a.shape_id == shape_id && a.paragraph_index == paragraph_index)
                .map_or(xenon_model::tree::AlignKind::Left, |a| a.align);
            let shape_width_emu = resolved
                .scene
                .shapes
                .iter()
                .find(|s| s.id == shape_id)
                .map(|s| s.local_ext.0);
            let insets = resolved
                .text_insets
                .iter()
                .find(|(id, _)| *id == shape_id)
                .map_or_else(xenon_core::text::TextInsets::default, |&(_, i)| i);

            if j - i > 1 {
                let group: Vec<MultiRunTestInput> = runs[i..j]
                    .iter()
                    .map(|run| resolve_input(run, force_decorations_off))
                    .collect();
                match wrap_multi_run_paragraph_for_test(shape_id, &group, &resolved.scene) {
                    Some(lines) => {
                        let last_idx = lines.len() - 1;
                        for (idx, mut line_entries) in lines.into_iter().enumerate() {
                            apply_paragraph_alignment_for_test(
                                &mut line_entries,
                                align,
                                shape_width_emu,
                                idx == last_idx,
                            insets,
                        );
                            let line_index = next_line_index;
                            for (id, mut paint) in line_entries {
                                paint.line_index = line_index;
                                out.push((id, paint));
                            }
                            next_line_index += 1;
                        }
                    }
                    None => {
                        let line_index = next_line_index;
                        let mut line_entries: Vec<(ObjectId, GlyphRunPaint)> = group
                            .iter()
                            .map(|input| (shape_id, unwrapped_paint_for(input)))
                            .collect();
                        apply_paragraph_alignment_for_test(
                            &mut line_entries,
                            align,
                            shape_width_emu,
                            true,
                        insets,
                        );
                        for (id, paint) in line_entries {
                            let mut paint = paint;
                            paint.line_index = line_index;
                            out.push((id, paint));
                        }
                        next_line_index += 1;
                    }
                }
            } else {
                let input = resolve_input(&runs[i], force_decorations_off);
                let wrapped = wrap_single_run_paragraph_for_test(
                    shape_id,
                    &input.text,
                    input.sz_centipt,
                    &input.glyphs_emu,
                    input.bold,
                    input.italic,
                    input.underline,
                    input.strike,
                    input.baseline_shift_pct1000,
                    input.color,
                    input.family,
                    input.typeface.as_deref(),
                    &resolved.scene,
                );
                match wrapped {
                    Some(lines) => {
                        let last_idx = lines.len() - 1;
                        for (idx, (id, paint)) in lines.into_iter().enumerate() {
                            let mut single = vec![(id, paint)];
                            apply_paragraph_alignment_for_test(
                                &mut single,
                                align,
                                shape_width_emu,
                                idx == last_idx,
                            insets,
                        );
                            let (id, mut paint) = single.remove(0);
                            paint.line_index = next_line_index;
                            next_line_index += 1;
                            out.push((id, paint));
                        }
                    }
                    None => {
                        let mut single = vec![(shape_id, unwrapped_paint_for(&input))];
                        apply_paragraph_alignment_for_test(
                            &mut single,
                            align,
                            shape_width_emu,
                            true,
                        insets,
                        );
                        let (id, mut paint) = single.remove(0);
                        paint.line_index = next_line_index;
                        next_line_index += 1;
                        out.push((id, paint));
                    }
                }
            }
            i = j;
        }
        // Mirror `xenon_core::render::build_glyph_runs`'s own vertical-
        // origin post-pass exactly, via the same public function
        // production calls -- see `shape_line_top_offset_emu`'s own doc
        // comment for why this is a shared function, not a re-derivation.
        let mut vk = 0usize;
        while vk < out.len() {
            let shape_id = out[vk].0;
            let mut vend = vk + 1;
            while vend < out.len() && out[vend].0 == shape_id {
                vend += 1;
            }
            let insets = resolved
                .text_insets
                .iter()
                .find(|(id, _)| *id == shape_id)
                .map_or(xenon_core::text::TextInsets::ZERO, |&(_, i)| i);
            let first = &out[vk].1;
            let top_offset = xenon_core::text::shape_line_top_offset_emu(
                insets,
                first.sz_centipt,
                first.font_bytes,
            );
            for (_, g) in &mut out[vk..vend] {
                g.line_top_offset_emu = top_offset;
            }
            vk = vend;
        }
        out
    };

    let render_with = |force_decorations_off: bool| -> Vec<u8> {
        let mut all_glyph_runs = glyph_runs_with(force_decorations_off);
        all_glyph_runs.extend(table_glyph_runs.iter().cloned());
        all_glyph_runs.extend(dsp_glyph_runs.iter().cloned());
        xenon_raster::render::render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
            &resolved.scene,
            &fills,
            &kinds,
            &resolved.custom_paths,
            &strokes,
            &resolved.widths,
            &resolved.styles,
            SCALE_FX_ONE,
            background,
            &resolved.gradients,
            &all_glyph_runs,
            xenon_core::fonts::CARLITO_REGULAR,
            &resolved.images,
            &resolved.ole_objects,
            resolved.background_image.as_deref(),
            resolved.background_tile.as_ref(),
            Some(&resolved.background_fill_rect),
            resolved.background_duotone.as_ref(),
            resolved.background_alpha_pct1000,
            &resolved.line_ends,
            &shadows,
            // This e2e harness resolves no glows of its own; an empty
            // list is the "nothing authored" identity, so these renders
            // are byte-identical to what they produced before a:glow
            // existed.
            &[],
            &soft_edges,
            &resolved.path_gradients,
            resolved.background_gradient.as_ref(),
                    &xenon_raster::wmf::NoFaces,
            resolved.background_path_gradient.as_ref(),
        )
        .expect("renders")
    };

    let as_authored_png = render_with(false); // real run_styles, "over"/"a lazy " keep their decorations
    let forced_off_png = render_with(true); // same everything, those two runs' decorations zeroed

    // Cross-check: this test's own hand-assembled "as authored" render
    // must match the real production entry point exactly -- same "not an
    // artificial rig" proof the bold/italic tests already require.
    let real_entry_point_png =
        render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    if as_authored_png != real_entry_point_png {
        let (w1, h1, p1) = decode_png(&as_authored_png);
        let (w2, h2, p2) = decode_png(&real_entry_point_png);
        if (w1, h1) == (w2, h2) {
            let mut first = None;
            let mut count = 0;
            for y in 0..h1 {
                for x in 0..w1 {
                    let i = ((y * w1 + x) * 4) as usize;
                    if p1[i..i + 4] != p2[i..i + 4] {
                        count += 1;
                        if first.is_none() {
                            first = Some((x, y, p1[i..i + 4].to_vec(), p2[i..i + 4].to_vec()));
                        }
                    }
                }
            }
            eprintln!("DEBUG diff_px={count} first={first:?}");
        }
    }
    assert_eq!(
        as_authored_png, real_entry_point_png,
        "this test's own manual (shape_id, paragraph_index, run_index) join must reproduce \
         render_slide_png_with_theme's own bytes exactly -- otherwise it is not \
         actually exercising the real production path"
    );

    let content = resolved
        .scene
        .shapes
        .iter()
        .find(|s| s.id == content_id)
        .expect("Content Placeholder 4 is still in the (unpaintable-filtered) scene");
    let (emu_min_x, emu_min_y, emu_max_x, emu_max_y) = content.device_aabb();
    let px = |emu: i64| -> i64 { xenon_layout::math::emu_to_px_scaled(emu, SCALE_FX_ONE) };
    let (min_x, min_y, max_x, max_y) = (px(emu_min_x), px(emu_min_y), px(emu_max_x), px(emu_max_y));

    let (w, h, as_authored_pixels) = decode_png(&as_authored_png);
    let (w2, h2, forced_off_pixels) = decode_png(&forced_off_png);
    assert_eq!(
        (w, h),
        (w2, h2),
        "both renders must be the same canvas size"
    );

    let count_ink_in_box = |pixels: &[u8]| -> usize {
        let mut count = 0usize;
        for y in min_y.max(0)..max_y.min(i64::from(h)) {
            for x in min_x.max(0)..max_x.min(i64::from(w)) {
                let i = ((y as u32 * w + x as u32) * 4) as usize;
                if pixels[i..i + 4] != [255, 255, 255, 255] {
                    count += 1;
                }
            }
        }
        count
    };
    let as_authored_ink = count_ink_in_box(&as_authored_pixels);
    let forced_off_ink = count_ink_in_box(&forced_off_pixels);
    assert!(
        as_authored_ink > 0,
        "sanity: Content Placeholder 4's own real pangram text must paint real ink"
    );
    assert!(
        as_authored_ink > forced_off_ink,
        "the real authored u=\"sng\"/strike=\"sngStrike\" on \"over\"/\"a lazy \" \
         must paint strictly more ink within Content Placeholder 4's own region \
         than the identical real shape/text/font/color/position would with both \
         decorations forced off: as_authored={as_authored_ink} forced_off={forced_off_ink}"
    );
}

/// `xenon_core::text::resolve_slide_text_runs`'s new `a:normAutofit`
/// `@fontScale` application, against a real corpus file that genuinely
/// authors a non-100% fontScale (found by scanning every `.pptx` in the
/// local `Test_Examples/pptx/` corpus for a raw `fontScale="..."` value
/// other than `"100000"` -- 46 such occurrences across 12 files; this is
/// the same shape/file the pangram tests above already anchor on):
/// `Test_Examples/pptx/poi_pptx2svg.pptx` slide1's "Content Placeholder 4"
/// (`p:cNvPr id="5"`) carries a real
/// `<a:normAutofit fontScale="85000" lnSpcReduction="10000"/>` on its own
/// `a:bodyPr` -- PowerPoint's own last-computed 85% shrink, baked back
/// into the authored XML, hand-verified directly against the raw XML.
/// `lnSpcReduction="10000"` is present too but stays out of scope (no
/// line-height concept in this render pipeline yet, see
/// `xenon_core::text`'s own module doc comment).
#[test]
fn real_world_poi_pptx2svg_slide1_normautofit_fontscale_scales_the_content_placeholder_not_the_title(
) {
    let Some(bytes) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let content_id = ObjectId::derive_shape(slide1, 5); // "Content Placeholder 4"
    let title_id = ObjectId::derive_shape(slide1, 4); // "Title 3"

    let tree = lift_part_tree(&bytes, slide1);
    let text_runs = xenon_core::text::resolve_slide_text_runs(
        &tree,
        &xenon_core::theme::ClrMap::default(),
        &xenon_core::theme::ColorScheme::default(),
    );

    // Pangram paragraph (paragraph_index 3), run_index 0 is the plain "A"
    // run, authored sz="2800" -- the same paragraph/shape the pangram
    // tests above already anchor on.
    let a_run = text_runs
        .iter()
        .find(|r| r.shape_id == content_id && r.paragraph_index == 3 && r.run_index == 0)
        .expect("the pangram's plain \"A\" run resolves");
    assert_eq!(
        a_run.text, "A",
        "sanity: paragraph_index 3 / run_index 0 must be the plain \"A\" run"
    );
    assert_eq!(
        a_run.sz_centipt, 2400,
        "sz=\"2800\" scaled by the shape's own real authored fontScale=\"85000\" \
         must resolve to 2800 * 0.85 = 2380, then quantise to a whole 24pt \
         (autofit_scaled_sz_centipt) -- not the unscaled 2800, and not \
         the un-quantised 2380 this test pinned before it was measured"
    );

    // A run in a different (non-pangram) paragraph of the *same* shape,
    // with a different authored size, confirms the scale applies to
    // every paragraph the shape has, not just the one paragraph that
    // happens to visually overflow.
    let body_run = text_runs
        .iter()
        .find(|r| r.shape_id == content_id && r.paragraph_index == 0 && r.run_index == 0)
        .expect("the first body paragraph's first run resolves");
    assert_eq!(
        body_run.sz_centipt, 1700,
        "sz=\"2000\" in the same autofit shape's paragraph 0 must also scale \
         by 85%, to exactly 1700"
    );

    // "Title 3" is a sibling shape on the same slide authoring no
    // a:normAutofit at all -- it must resolve at its own unscaled
    // default size, proving the scale is applied per-shape, not leaked
    // across the whole slide. This specific assertion is against the
    // NON-chain `xenon_core::text::resolve_slide_text_runs` (called
    // above): it never does master placeholder-chain inheritance at all
    // (FIX-PLAN-001 §3.3/§3.4 -- see that function's own doc comment), so
    // `Title 3` -- a real `<p:ph type="title"/>` (hand-verified directly
    // against the raw XML) with no `sz` of its own -- falls straight to
    // the title-placeholder terminal default (`TITLE_PLACEHOLDER_
    // DEFAULT_SZ_CENTIPT`, 44pt, not the flat `DEFAULT_SZ_CENTIPT` 18pt
    // every non-title shape gets -- see that constant's own doc comment
    // for the real-PowerPoint-observed divergence this reflects), never
    // the master's own real `titleStyle` value (the non-chain path has no
    // master tree to consult at all). The real production path's own
    // separately-evidenced inheritance from the master (also 44pt here,
    // but via a genuinely different mechanism) is checked separately,
    // below, against `resolved.text_runs`.
    let title_run = text_runs
        .iter()
        .find(|r| r.shape_id == title_id)
        .expect("the title's run resolves");
    assert_eq!(
        title_run.sz_centipt,
        xenon_core::text::TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT,
        "the sibling \"Title 3\" shape authors no autofit at all and must \
         stay at its own unscaled title-placeholder terminal default size \
         under the non-chain resolver specifically, got {title_run:?}"
    );

    // Full production entry point: the already-scaled value must survive
    // all the way to SlideSceneWithFills::text_runs (not just the
    // isolated resolver function), and the autofit-bearing slide must
    // still render end to end without panicking (REL-REQ-5).
    let resolved = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    let resolved_a_run = resolved
        .text_runs
        .iter()
        .find(|r| r.shape_id == content_id && r.paragraph_index == 3 && r.run_index == 0)
        .expect("the same run resolves through the full production entry point too");
    assert_eq!(
        resolved_a_run.sz_centipt, 2400,
        "the full resolve_slide_scene_with_theme production path must carry \
         the same already-scaled size through to SlideSceneWithFills::text_runs"
    );

    // FIX-PLAN-001 §3.3/§3.4: the REAL production path (unlike the bare
    // non-chain call above) now resolves "Title 3"'s inherited size from
    // its real slide master's own `<p:titleStyle><a:lvl1pPr><a:defRPr
    // sz="4400"/>` -- 44pt, hand-verified directly against `ppt/
    // slideMasters/slideMaster1.xml`'s raw XML -- not the generic 1800
    // terminal default. This is §3.3's own named real-file proof, the
    // exact 2.44x (4400/1800) size error that section's own investigation
    // found and this fix closes.
    let resolved_title_run = resolved
        .text_runs
        .iter()
        .find(|r| r.shape_id == title_id)
        .expect("the title's run resolves through the full production entry point too");
    assert_eq!(
        resolved_title_run.sz_centipt, 4400,
        "the real production path must inherit \"Title 3\"'s real master \
         titleStyle sz=\"4400\" (44pt), not the generic 1800 terminal default \
         (FIX-PLAN-001 §3.3): {resolved_title_run:?}"
    );

    let _png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE)
        .expect("the autofit-bearing slide still renders without panicking end to end");
}

/// FIX-PLAN-001 §3.3/§3.4's own dedicated general-case test, independent
/// of the autofit-focused real-file fixture above: a hand-built package
/// (no real corpus file conveniently combines a title, a body
/// placeholder, and a plain non-placeholder shape with a master that
/// gives title/body genuinely different inherited sizes) whose master
/// declares `<p:txStyles><p:titleStyle>` sz=4000 and `<p:bodyStyle>`
/// sz=2400, and whose slide has three shapes, none with a `sz` of their
/// own: a title placeholder (must inherit 4000 from `titleStyle`), a
/// body placeholder (must inherit 2400 from `bodyStyle` -- a genuinely
/// different value, proving the type-keyed lookup actually distinguishes
/// the two lists, not just "any txStyles entry"), and a plain rect with
/// no `p:ph` at all (must stay at the bare 1800 default -- proving
/// inheritance never leaks to non-placeholder shapes).
#[test]
fn real_world_placeholder_text_inherits_distinct_sizes_from_the_masters_titlestyle_and_bodystyle() {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;
    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;
    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="9144000" cy="6858000"/>
</p:presentation>"#;
    const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
      <p:spPr/>
      <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Title text</a:t></a:r></a:p></p:txBody>
    </p:sp>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="3" name="Body"/><p:cNvSpPr/><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr>
      <p:spPr/>
      <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Body text</a:t></a:r></a:p></p:txBody>
    </p:sp>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="4" name="Plain"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr/>
      <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Plain text</a:t></a:r></a:p></p:txBody>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;
    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;
    const LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
</p:sldLayout>"#;
    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;
    // The one part under real test: a genuine p:txStyles with distinct
    // titleStyle/bodyStyle sz values, hand-verified below against the
    // literal bytes rather than assumed.
    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:txStyles>
    <p:titleStyle><a:lvl1pPr><a:defRPr sz="4000"/></a:lvl1pPr></p:titleStyle>
    <p:bodyStyle><a:lvl1pPr><a:defRPr sz="2400"/></a:lvl1pPr></p:bodyStyle>
    <p:otherStyle><a:lvl1pPr><a:defRPr sz="1200"/></a:lvl1pPr></p:otherStyle>
  </p:txStyles>
</p:sldMaster>"#;
    const MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;
    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;

    // Sanity: the master's own literal bytes really do carry the three
    // distinct sz values this test's assertions rely on -- not just
    // relying on the constant above being what it says it is.
    let master_text = std::str::from_utf8(MASTER_XML).expect("valid utf8");
    assert!(master_text.contains(r#"<p:titleStyle><a:lvl1pPr><a:defRPr sz="4000"/>"#));
    assert!(master_text.contains(r#"<p:bodyStyle><a:lvl1pPr><a:defRPr sz="2400"/>"#));

    let bytes = build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XML),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_XML),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ]);

    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "exactly one slide part");
    let slide1 = &names[0];

    let title_id = ObjectId::derive_shape(slide1, 2);
    let body_id = ObjectId::derive_shape(slide1, 3);
    let plain_id = ObjectId::derive_shape(slide1, 4);

    let resolved = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");

    let title_run = resolved
        .text_runs
        .iter()
        .find(|r| r.shape_id == title_id)
        .expect("the title's run resolves");
    assert_eq!(
        title_run.sz_centipt, 4000,
        "the title placeholder (no sz of its own) must inherit the master's \
         titleStyle sz=4000, not the generic default: {title_run:?}"
    );

    let body_run = resolved
        .text_runs
        .iter()
        .find(|r| r.shape_id == body_id)
        .expect("the body's run resolves");
    assert_eq!(
        body_run.sz_centipt, 2400,
        "the body placeholder (no sz of its own) must inherit the master's \
         bodyStyle sz=2400 -- a genuinely different value than the title's, \
         proving the type-keyed lookup distinguishes the two lists: {body_run:?}"
    );

    let plain_run = resolved
        .text_runs
        .iter()
        .find(|r| r.shape_id == plain_id)
        .expect("the plain shape's run resolves");
    assert_eq!(
        plain_run.sz_centipt,
        xenon_core::text::DEFAULT_SZ_CENTIPT,
        "a plain shape with no p:ph link at all must never inherit placeholder \
         text-size chain -- must stay at the bare 1800 default: {plain_run:?}"
    );

    let _png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE)
        .expect("the slide still renders without panicking end to end");
}

/// The real, root-caused bug `xenon_core::text::resolve_slide_paragraph_
/// aligns_with_chain` (this run's own fix) closes: `Test_Examples/pptx/
/// python-pptx_no-core-props.pptx` slide1's "Title 1" (`p:ph
/// type="ctrTitle"`) has a completely empty `p:spPr`/`a:pPr` of its own,
/// and its slideLayout1.xml's own matching placeholder has an empty
/// `a:spPr`/`a:lstStyle` too (hand-verified directly against both parts'
/// raw XML) -- real PowerPoint still centers this title, via the slide
/// master's own `<p:titleStyle><a:lvl1pPr algn="ctr">`. Before this run,
/// `SlideSceneWithFills::paragraph_aligns` had no placeholder-chain
/// resolution for alignment at all (see `xenon_core::text`'s own module
/// doc comment) and this title always resolved the flat `AlignKind::Left`
/// default.
///
/// The fixture's own subtitle ("Subtitle 2", `p:ph type="subTitle"`) is
/// centered in real PowerPoint too, via a DIFFERENT tier than this run's
/// own fix: its own slideLayout1.xml's matching placeholder's own
/// `a:lstStyle` (`<a:lvl1pPr algn="ctr">`, a *layout* `a:lstStyle` entry,
/// not a master `p:txStyles` one). Originally a documented, deliberate
/// gap this run left unclosed -- closed by a later, separate commit
/// (`5a8c5df`, "placeholder a:lstStyle text tiers"); this test's own
/// subtitle assertion now checks `Center`, not the old `Left` default.
#[test]
fn real_world_python_pptx_no_core_props_slide1_ctrtitle_inherits_center_from_masters_titlestyle() {
    let Some(bytes) = test_examples_pptx_or_skip("python-pptx_no-core-props.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let title_id = ObjectId::derive_shape(slide1, 2); // "Title 1"
    let subtitle_id = ObjectId::derive_shape(slide1, 3); // "Subtitle 2"

    let resolved = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");

    let title_align = resolved
        .paragraph_aligns
        .iter()
        .find(|a| a.shape_id == title_id && a.paragraph_index == 0)
        .expect("the title's paragraph 0 alignment resolves");
    assert_eq!(
        title_align.align,
        xenon_model::tree::AlignKind::Center,
        "the ctrTitle placeholder's own paragraph, with no @algn anywhere in \
         the slide or layout, must inherit the master's own titleStyle \
         algn=\"ctr\" -- the real bug this run fixes: {title_align:?}"
    );

    // Same production path's own size tier (FIX-PLAN-001 §3.3, landed
    // before this run) -- both halves of the originally reported bug
    // (wrong alignment AND wrong size) checked together against the same
    // real fixture.
    let title_run = resolved
        .text_runs
        .iter()
        .find(|r| r.shape_id == title_id)
        .expect("the title's run resolves");
    assert_eq!(
        title_run.sz_centipt, 4400,
        "the title's run must inherit the master's titleStyle sz=4400 (44pt) \
         -- already fixed before this run, reconfirmed here since the \
         originally reported bug named both symptoms together: {title_run:?}"
    );

    // The fixture's own subtitle: real PowerPoint centers it too, via its
    // slideLayout's own lstStyle (a different tier than the master
    // p:txStyles tier this test's own title assertion above exercises).
    // Originally a documented, deliberate KNOWN GAP here (this tier was
    // not yet implemented) -- closed by a later, separate commit
    // (`5a8c5df`, "placeholder a:lstStyle text tiers"), confirmed by
    // re-running this exact assertion: it now resolves Center, not the
    // old Left default.
    let subtitle_align = resolved
        .paragraph_aligns
        .iter()
        .find(|a| a.shape_id == subtitle_id && a.paragraph_index == 0)
        .expect("the subtitle's paragraph 0 alignment resolves");
    assert_eq!(
        subtitle_align.align,
        xenon_model::tree::AlignKind::Center,
        "the subtitle placeholder's own paragraph must inherit its \
         slideLayout's own lstStyle algn=\"ctr\" -- real PowerPoint centers \
         it: {subtitle_align:?}"
    );

    let _png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE)
        .expect("the slide still renders without panicking end to end");
}

// ---------------------------------------------------------------------
// Multi-family font selection, end to end (font-intake-003, SPEC-16
// FONT-REQ-1/2) -- `xenon_core::render::text_run_to_glyph_run`'s own
// family-aware branches (`resolve_face(family, bold, italic)` for a
// non-Carlito family, and the reshape trigger `family !=
// FontFamily::Carlito`) had zero coverage anywhere in this crate's own
// integration-test surface before this slice: `crate::render`'s own unit
// tests' `style_with_index_and_family` helper existed since font-
// intake-003 landed (`0e570d9`) but, until this same run's `render.rs`
// additions, was only ever CALLED with `FontFamily::Carlito` -- the exact
// gap this section, plus those unit tests, close together (unit-level:
// `resolve_face` selection + a real re-shape against real Cousine font
// bytes, independently recomputed via the public shaper API; this
// section: the same selection/reshape logic exercised through the real,
// unmodified `render_slide_png_with_theme` production/CLI entry point on
// a real authored `a:latin`).
// ---------------------------------------------------------------------

/// A minimal, complete package with one slide holding one text-only shape
/// (no shape fill/stroke styling -- font selection is this builder's only
/// concern): one paragraph, one run, `typeface` on its own `a:latin`.
/// Same hand-built minimal layout/master/theme chain as
/// [`build_solid_fill_package`], specialized for text/font instead of
/// fill -- the shape fills the whole (deliberately generous, 4in x 2in)
/// slide so a short run at a large size has no realistic chance of
/// overflowing its own width (this engine's line-wrapping does not yet
/// consult `a:bodyPr@wrap`, so an overflowing run would wrap regardless
/// of `wrap="square"` here, which this builder's own generous sizing
/// avoids needing to reproduce).
fn build_font_family_package(typeface: &str) -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="3657600" cy="1828800"/>
</p:presentation>"#;

    let slide_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="TextBox"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="3657600" cy="1828800"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
      </p:spPr>
      <p:txBody>
        <a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" anchor="t"/>
        <a:lstStyle/>
        <a:p><a:r><a:rPr lang="en-US" sz="3200"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{typeface}"/></a:rPr><a:t>Hi</a:t></a:r></a:p>
      </p:txBody>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#
    );

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    const LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
</p:sldLayout>"#;

    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;

    const MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="FF0000"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_XML),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ])
}

/// Sanity + real production/CLI entry point: a run whose own `a:latin`
/// authors `"Courier New"` must resolve to `FontFamily::Cousine` (the
/// exact mapping `crate::fonts::family_for_typeface` documents/tests
/// independently) and must paint real, non-blank ink through
/// `render_slide_png_with_theme` -- the same "richest render entry point"
/// `xenon-cli`'s own `render` command wraps.
#[test]
fn synthetic_courier_new_run_resolves_to_font_family_cousine_and_paints_through_the_real_entry_point(
) {
    let bytes = build_font_family_package("Courier New");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);
    let slide1 = &names[0];
    let shape_id = ObjectId::derive_shape(slide1, 2);

    let tree = lift_part_tree(&bytes, slide1);
    let styles = resolve_slide_run_styles(&tree, &xenon_core::theme::FontScheme::default());
    let style = styles
        .iter()
        .find(|s| s.shape_id == shape_id)
        .expect("the run's own style resolves");
    assert_eq!(
        style.family,
        xenon_core::fonts::FontFamily::Cousine,
        "a:latin typeface=\"Courier New\" must resolve to FontFamily::Cousine, not stay \
         at the Carlito default"
    );

    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE)
        .expect("renders through the real production/CLI entry point");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert!(
        non_white_bbox(w, h, &pixels).is_some(),
        "the run's own real \"Hi\" text must paint real, non-blank ink, not silently \
         vanish"
    );
}

/// The strongest end-to-end proof available without reaching into
/// `xenon_core::render`'s private internals (this crate's own
/// `text_run_to_glyph_run` tests already cover that level directly, see
/// `crates/xenon-core/src/render.rs`): the exact same authored text
/// ("Hi", same size/color/position/shape), differing only in its own
/// `a:latin` typeface -- `"Courier New"` (resolves to `FontFamily::
/// Cousine`) vs. `"Arial"` (unmapped by `family_for_typeface`, falls back
/// to `FontFamily::Carlito`, `family_for_typeface`'s own documented,
/// independently-tested default) -- rendered through the literal same,
/// unmodified `render_slide_png_with_theme` call twice, must paint at
/// least some genuinely different pixels. No private-function mirroring
/// is needed here at all (unlike the bold/italic `glyph_runs_with`-style
/// tests above): both renders go through the real, complete production
/// path unchanged, so any pixel difference is directly attributable to
/// family selection, not to a hand-reconstructed approximation of it.
#[test]
fn synthetic_same_text_paints_genuinely_different_ink_under_cousine_than_under_carlito_through_the_real_entry_point(
) {
    let cousine_bytes = build_font_family_package("Courier New");
    let carlito_bytes = build_font_family_package("Arial");

    let cousine_names = slide_part_names(&open_package(&cousine_bytes));
    let carlito_names = slide_part_names(&open_package(&carlito_bytes));
    assert_eq!(
        cousine_names, carlito_names,
        "sanity: identical part layout"
    );

    let cousine_png = render_slide_png_with_theme(&cousine_bytes, &cousine_names[0], SCALE_FX_ONE)
        .expect("renders");
    let carlito_png = render_slide_png_with_theme(&carlito_bytes, &carlito_names[0], SCALE_FX_ONE)
        .expect("renders");

    let (w1, h1, cousine_pixels) = decode_png(&cousine_png);
    let (w2, h2, carlito_pixels) = decode_png(&carlito_png);
    assert_eq!(
        (w1, h1),
        (w2, h2),
        "both variants author the identical slide size, so both PNGs must decode to the \
         same canvas dimensions"
    );
    assert!(
        non_white_bbox(w1, h1, &cousine_pixels).is_some(),
        "sanity: the Cousine-authored variant must paint real ink"
    );
    assert!(
        non_white_bbox(w2, h2, &carlito_pixels).is_some(),
        "sanity: the Carlito-fallback variant must paint real ink too"
    );

    let differing_pixels = cousine_pixels
        .chunks_exact(4)
        .zip(carlito_pixels.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        differing_pixels > 0,
        "the exact same authored text under two different real bundled font families \
         (Cousine vs. Carlito) must paint at least some genuinely different pixels through \
         the identical, unmodified render_slide_png_with_theme production/CLI entry point \
         -- proves the correct typeface actually reaches painted output, not just a \
         resolved-but-unused field"
    );
}

// ---------------------------------------------------------------------
// `a:buChar` + `a:buFont` legacy-symbol-font bullet glyph resolution
// (`crate::fonts::known_symbol_font_bullet_glyph_substitute`,
// `crate::render::build_glyph_runs`'s own bullet-painting pass) --
// confirmed bug: `Test_Examples/pptx/oxpt_PB001-Input2.pptx` slide1's
// "TextBox 15" shape (`p:cNvPr id="16"`) authors five bulleted paragraphs
// (0-based indices 1, 2, 4, 5, 7), each `<a:buFont typeface="Wingdings"
// pitchFamily="2" charset="2"/><a:buChar char="§"/>` (hand-verified
// against the raw slide XML bytes, not eyeballed -- `char="§"` is exactly
// the two UTF-8 bytes `C2 A7`, the correct encoding of U+00A7). Real
// PowerPoint (COM automation pixel diff, this ticket's own repro) paints
// every one as a small solid black filled square; this engine previously
// painted the literal Unicode SECTION SIGN glyph instead
// (`family_for_typeface("Wingdings")` has no dedicated case, falls back
// to `FontFamily::Carlito`, and Carlito has a real "§" glyph of its own).
// The real fixture's own end-to-end test lives further below (it needs
// `Test_Examples/`, gracefully skipped when absent); the synthetic tests
// here are the ones that actually execute on every checkout/CI.
// ---------------------------------------------------------------------

/// A minimal, complete package with one slide holding one bulleted
/// text-only shape: one paragraph whose own `a:pPr` bullet authoring is
/// `bullet_ppr_xml` (a caller-supplied `a:buFont`/`a:buChar` fragment,
/// verbatim), one run ("Bulleted text", fixed black, `sz="1800"`, no own
/// `a:latin` override so the paragraph's own reference-run font is always
/// [`xenon_core::fonts::CARLITO_REGULAR`] regardless of which bullet
/// variant is under test -- the bullet glyph is this builder's only
/// varying axis). Same hand-built minimal layout/master/theme chain as
/// [`build_solid_fill_package`]/[`build_font_family_package`], generously
/// sized so the one short run has no realistic chance of wrapping.
fn build_bulleted_text_package(bullet_ppr_xml: &str) -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="4114800" cy="1828800"/>
</p:presentation>"#;

    // The shape's own `a:off x` is deliberately offset a half inch
    // (457200 EMU) from the slide's own left edge, not `x="0"` -- a
    // bullet paints to the LEFT of where the real text starts (one full
    // bullet-em of width, `build_glyph_runs`'s own `bullet_line_start_
    // offset_emu = reference_line_start_offset_emu - bullet_sz_emu`), so
    // a shape sitting flush against the slide's own left edge would clip
    // the bullet glyph off-canvas entirely (device x < 0) -- caught by
    // this exact test failing all three pixel comparisons identically
    // (every variant's bullet invisible, only the differently-clipped-or-
    // not real text differing) before this offset was added. The slide
    // itself is widened by the same half inch (`sldSz cx="4114800"` vs.
    // the shape's own unchanged `cx="3657600"`) so the shape's right edge
    // still lands exactly at the slide's own right edge, same as before.
    let slide_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="TextBox"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="457200" y="0"/><a:ext cx="3657600" cy="1828800"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
      </p:spPr>
      <p:txBody>
        <a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" anchor="t"/>
        <a:lstStyle/>
        <a:p><a:pPr>{bullet_ppr_xml}</a:pPr><a:r><a:rPr lang="en-US" sz="1800"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:rPr><a:t>Bulleted text</a:t></a:r></a:p>
      </p:txBody>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#
    );

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    const LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
</p:sldLayout>"#;

    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;

    const MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="FF0000"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_XML),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ])
}

/// The strongest end-to-end proof available without reaching into
/// `xenon_core::render`'s private internals (`crate::render::
/// build_glyph_runs`'s own unit tests, `build_glyph_runs_substitutes_*`
/// below in `render.rs` itself, already cover that level directly): the
/// exact same authored shape/run/size/color/position, differing only in
/// its own paragraph's bullet authoring -- `a:buFont
/// typeface="Wingdings"`/`a:buChar char="§"` (this ticket's own confirmed
/// bug, byte-for-byte the real fixture's own authoring) vs. a bullet
/// authored directly as `a:buChar char="▪"` (U+25AA BLACK SMALL SQUARE,
/// no `a:buFont` at all) vs. the old buggy fingerprint `a:buChar
/// char="§"` with no `a:buFont` (exactly what the Wingdings-tagged
/// variant used to paint before this fix, since `family_for_typeface`
/// silently substituted the same fallback family either way) -- rendered
/// through the literal same, unmodified `render_slide_png_with_theme`
/// call three times. No private-function mirroring or golden image is
/// needed: the fixed variant must paint **byte-identically** to the
/// directly-authored-square reference (proving the substitution reaches
/// the correct target glyph, not merely *a* different one), and must
/// paint **differently** from the old-buggy-section-sign fingerprint
/// (proving the fix actually changed the painted output, not just the
/// unit-level `.glyphs` value).
#[test]
fn synthetic_wingdings_raw_byte_bullet_paints_the_same_ink_as_a_directly_authored_black_small_square_bullet(
) {
    let repro_bytes = build_bulleted_text_package(
        r#"<a:buFont typeface="Wingdings" pitchFamily="2" charset="2"/><a:buChar char="§"/>"#,
    );
    let substitute_bytes = build_bulleted_text_package(r#"<a:buChar char="▪"/>"#);
    let old_buggy_bytes = build_bulleted_text_package(r#"<a:buChar char="§"/>"#);

    let repro_names = slide_part_names(&open_package(&repro_bytes));
    let substitute_names = slide_part_names(&open_package(&substitute_bytes));
    let old_buggy_names = slide_part_names(&open_package(&old_buggy_bytes));
    assert_eq!(
        repro_names, substitute_names,
        "sanity: identical part layout"
    );
    assert_eq!(
        repro_names, old_buggy_names,
        "sanity: identical part layout"
    );

    let repro_png =
        render_slide_png_with_theme(&repro_bytes, &repro_names[0], SCALE_FX_ONE).expect("renders");
    let substitute_png =
        render_slide_png_with_theme(&substitute_bytes, &substitute_names[0], SCALE_FX_ONE)
            .expect("renders");
    let old_buggy_png =
        render_slide_png_with_theme(&old_buggy_bytes, &old_buggy_names[0], SCALE_FX_ONE)
            .expect("renders");

    let (w1, h1, repro_pixels) = decode_png(&repro_png);
    let (w2, h2, substitute_pixels) = decode_png(&substitute_png);
    let (w3, h3, old_buggy_pixels) = decode_png(&old_buggy_png);
    assert_eq!((w1, h1), (w2, h2), "identical authored slide size");
    assert_eq!((w1, h1), (w3, h3), "identical authored slide size");

    assert!(
        non_white_bbox(w1, h1, &repro_pixels).is_some(),
        "sanity: the bullet + text must paint real, non-blank ink"
    );

    // Pixel-count diffs, not raw `assert_eq!`/`assert_ne!` on the full
    // `Vec<u8>` -- a mismatch there would dump the entire (width*height*4-
    // byte) pixel buffer twice into the failure message, the same
    // unreadable-output mistake this test's own first (pre-fix-of-the-
    // fixture) run made before its geometry bug (bullet clipped off-canvas
    // by a shape sitting flush against the slide's own left edge) was
    // found and corrected.
    let diff_count = |a: &[u8], b: &[u8]| {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(x, y)| x != y)
            .count()
    };
    let repro_vs_substitute = diff_count(&repro_pixels, &substitute_pixels);
    let repro_vs_old_buggy = diff_count(&repro_pixels, &old_buggy_pixels);
    assert_eq!(
        repro_vs_substitute, 0,
        "a:buFont typeface=\"Wingdings\"/a:buChar char=\"§\" must now paint \
         byte-identically to a bullet authored directly with the substitute \
         Unicode glyph (U+25AA BLACK SMALL SQUARE) and no a:buFont at all -- \
         the fix's own narrow substitution must reach the correct target \
         glyph exactly, not merely a different one ({repro_vs_substitute} \
         pixels differ)"
    );
    assert!(
        repro_vs_old_buggy > 0,
        "must no longer paint the old buggy literal section-sign glyph -- \
         the exact pre-fix fingerprint: a:buChar char=\"§\" shaped verbatim \
         against the paragraph's own reference-run font, with no a:buFont \
         resolution difference to distinguish it from the Wingdings-tagged \
         variant before this fix (0 pixels differ, expected > 0)"
    );
}

#[test]
fn render_slide_by_index_rejects_a_corrupt_package() {
    let garbage = b"this is not a zip/opc container".to_vec();
    let err = render_slide_by_index(&garbage, None, None, None)
        .expect_err("garbage bytes must not open as a package");
    assert!(
        matches!(err, CliRenderError::Package(_)),
        "expected CliRenderError::Package(_), got {err}"
    );
}

// ---------------------------------------------------------------------
// BiDi visual reorder per line (LR-A3 step 5's "BiDi reorder per line"
// clause, UAX #9 Rule L2) -- real-file and synthetic end-to-end proof.
// The precise reorder algorithm itself is proven at the `xenon-layout`
// level (`fill.rs`'s own `visual_order`/`visual_line_token_runs` tests,
// hand-built UAX #9 vectors) and at the `build_glyph_runs` level
// (`xenon-core/src/render.rs`'s own
// `build_glyph_runs_reorders_an_embedded_rtl_phrase_within_a_wrapped_lines_own_visual_order`
// unit test, against hand-built `ResolvedTextRun`/`ResolvedScene` inputs).
// The two tests below instead exercise the *real* OPC/XML-parsing entry
// points -- real or synthetic `.pptx` bytes all the way through
// `Package::open` -> model lift -> text-run resolution -> rendering.
// ---------------------------------------------------------------------

/// Real-file proof that genuine Hebrew content survives this engine's
/// real end-to-end pipeline without crashing or silently losing content:
/// `Test_Examples/pptx/lo_oox_tdf125085_WordArtFontTheme.pptx` is the one
/// file, out of this project's whole local `Test_Examples/pptx` corpus
/// (235 files at the time this test was written), whose raw slide XML was
/// confirmed -- by a direct scripted scan of every slide of every fixture
/// for characters in the Hebrew U+0590-05FF block -- to contain genuine
/// Hebrew text: two short paragraphs reading "מדינת" and "ישראל" ("State
/// of Israel"), each authored as its own `a:p` with `a:pPr algn="r"
/// rtl="1"`, hand-verified against the fixture's own raw XML.
///
/// **Honestly scoped, named plainly rather than overclaimed**: both of
/// this fixture's own paragraphs are single-run, single-script, uniformly
/// right-to-left (level 1 throughout each paragraph's own text, per
/// `xenon_layout::bidi::itemize_by_bidi_level`'s own resolution rules) --
/// genuinely mixed-direction *within one line* they are not, so this
/// specific real file cannot, on its own, demonstrate the BiDi visual
/// *reorder* this session's own work actually added (a uniform single-
/// level line reorders to itself whether or not the reorder step exists
/// at all -- `xenon_layout::fill::visual_line_token_runs` returns exactly
/// one, whole-line, untouched range for it). What this test *does* prove:
/// this engine's real pipeline (OPC/XML parsing -> model lift -> text-run
/// resolution -> shaping -> rasterization) handles real, third-party-
/// authored Hebrew content end to end without crashing, painting real,
/// non-blank ink. See `synthetic_mixed_bidi_paragraph_renders_through_
/// the_real_pipeline_and_reorders_as_expected` below for the actual
/// mixed-direction reorder proof through the real pipeline -- via a
/// small, hand-built synthetic fixture instead, since this local corpus
/// was searched and confirmed to have no real file combining an embedded
/// RTL phrase with surrounding LTR text on one line.
#[test]
fn real_world_lo_oox_tdf125085_hebrew_wordart_renders_without_crashing_and_paints_real_ink() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_tdf125085_WordArtFontTheme.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "sanity: this fixture has exactly one slide");

    let png = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE)
        .expect("real Hebrew content must render without error");
    let (w, h, pixels) = decode_png(&png);
    assert!(
        w > 0 && h > 0,
        "must decode to a real, non-degenerate canvas"
    );
    assert!(
        !all_pixels_white(&pixels),
        "the real authored Hebrew text (\"מדינת\" / \"ישראל\") must paint \
         some real, non-blank ink somewhere on the canvas"
    );
}

/// A minimal, complete, hand-rolled package (`build_zip`, the same
/// technique `build_solid_fill_package` and this file's other synthetic
/// fixtures already use) with one slide holding one textbox whose sole
/// paragraph is `"Hello שלום 123 world"` -- this crate's own already-
/// established mixed-script/BiDi fixture text
/// (`xenon_layout::segment`/`xenon_layout::fill`'s own tests; also
/// `xenon_core::render`'s own
/// `build_glyph_runs_reorders_an_embedded_rtl_phrase_within_a_wrapped_lines_own_visual_order`
/// unit test, which proves the identical reorder at the `build_glyph_runs`
/// level against hand-built inputs). `shape_width_emu` is the caller's
/// own choice (not fixed here) so the one test below can compute it from
/// real shaped-glyph widths first, then author it into the XML.
fn build_mixed_bidi_package(shape_width_emu: i64) -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="9144000" cy="6858000"/>
</p:presentation>"#;

    let slide_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="TextBox 1"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="{shape_width_emu}" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
      </p:spPr>
      <p:txBody>
        <a:bodyPr/>
        <a:p><a:r><a:rPr lang="en-US" sz="1800"/><a:t>Hello שלום 123 world</a:t></a:r></a:p>
      </p:txBody>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#
    );

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    const LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
</p:sldLayout>"#;

    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;

    const MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="FF0000"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_XML),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ])
}

/// Synthetic (this local corpus has no real file combining an embedded
/// RTL phrase with surrounding LTR text on one line -- see
/// `real_world_lo_oox_tdf125085_hebrew_wordart_renders_without_crashing_
/// and_paints_real_ink`'s own doc comment for the corpus search this
/// records) end-to-end proof that the BiDi visual reorder reaches all the
/// way from real `.pptx` zip/XML bytes through to a real render, not just
/// through `build_glyph_runs` called directly with hand-built inputs.
///
/// The authored shape width is computed (not guessed), the identical way
/// `xenon_core::render`'s own
/// `build_glyph_runs_reorders_an_embedded_rtl_phrase_within_a_wrapped_lines_own_visual_order`
/// unit test computes it: the sum of the first four tokens' own
/// independently re-shaped widths ("Hello ", "שלום ", "123", " ") plus a
/// small margin -- forcing `greedy_fill_lines` to close line 0 right
/// after the space following "123" and push "world" alone onto line 1, so
/// line 0 is guaranteed to carry the same three-distinct-level mix
/// (`[0, 1, 2]`) proven at the unit level.
#[test]
fn synthetic_mixed_bidi_paragraph_renders_through_the_real_pipeline_and_reorders_as_expected() {
    use xenon_layout::shape::Shaper;

    let sz_centipt = 1800;
    let tok = |s: &str| -> i64 {
        reshape_glyphs_for_test(s, sz_centipt, xenon_core::fonts::CARLITO_REGULAR)
            .expect("Carlito shapes plain ASCII/Hebrew/digits")
            .iter()
            .map(|g| g.x_advance)
            .sum()
    };
    let shape_width_emu = tok("Hello ") + tok("שלום ") + tok("123") + tok(" ") + 10;

    let bytes = build_mixed_bidi_package(shape_width_emu);
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(
        names.len(),
        1,
        "sanity: this synthetic package has one slide"
    );

    // First: confirm the real XML->model->text-run pipeline actually
    // carried this exact authored paragraph through unchanged -- the
    // premise the rest of this test (and the independent xenon_layout-
    // level recomputation below) depends on.
    let resolved = resolve_slide_scene_with_theme(&bytes, &names[0]).expect("resolves");
    assert_eq!(resolved.text_runs.len(), 1, "sanity: one run");
    let run = &resolved.text_runs[0];
    assert_eq!(run.text, "Hello שלום 123 world");
    let shape = resolved
        .scene
        .shapes
        .iter()
        .find(|s| s.id == run.shape_id)
        .expect("the textbox itself is in the resolved scene");
    assert_eq!(
        shape.local_ext.0, shape_width_emu,
        "sanity: the authored xfrm width must round-trip exactly"
    );

    // Independently (public xenon_layout APIs only, no private xenon_core
    // internals) reproduce the exact same wrap + reorder decision this
    // real, resolved run/width now feeds into production -- confirming
    // the real pipeline's own resolved values, not just a hand-built
    // stand-in, drive the documented reorder.
    let segmentation = xenon_layout::segment::segment_text(&run.text, None);
    let tokens = xenon_layout::fill::measure_segmentation(&run.text, &segmentation, |s| {
        xenon_layout::shape::RustybuzzShaper
            .shape(xenon_core::fonts::CARLITO_REGULAR, s)
            .map(|shaped| {
                shaped
                    .glyphs
                    .iter()
                    .map(|g| {
                        g.to_emu(i64::from(sz_centipt), {
                            let (upem, _) = xenon_raster::glyph::font_summary(
                                xenon_core::fonts::CARLITO_REGULAR,
                            )
                            .expect("bundled Carlito parses");
                            upem
                        })
                        .x_advance
                    })
                    .sum()
            })
            .unwrap_or(0)
    });
    assert_eq!(
        tokens.iter().map(|t| t.level).collect::<Vec<_>>(),
        vec![0, 1, 2, 0, 0],
        "sanity: the real resolved run's own text must carry the exact \
         same already-established per-token level pattern: {tokens:?}"
    );
    let lines = xenon_layout::fill::greedy_fill_lines(&tokens, shape_width_emu);
    assert_eq!(
        lines.len(),
        2,
        "sanity: must wrap into exactly two lines: {lines:?}"
    );
    let line0_runs = xenon_layout::fill::visual_line_token_runs(&tokens, &lines[0]);
    assert_eq!(
        line0_runs,
        vec![0..1, 2..3, 1..2, 3..4],
        "the real resolved run's own line 0 must reorder identically to \
         the hand-built xenon_layout-level fixture: {line0_runs:?}"
    );

    // Finally: the real, unmodified production entry point (the one
    // `xenon-cli`'s own `render` subcommand calls) must actually render
    // this, end to end, to a valid, non-blank PNG -- not just resolve
    // intermediate structures without crashing.
    let png = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE)
        .expect("a real mixed-BiDi paragraph must render without error");
    let (w, h, pixels) = decode_png(&png);
    assert!(w > 0 && h > 0);
    assert!(
        !all_pixels_white(&pixels),
        "the real authored mixed-direction paragraph must paint some \
         real, non-blank ink"
    );
}

// ---------------------------------------------------------------------
// RD-BG-1: a slideMaster's own top-level `p:spTree` non-placeholder
// shapes composite as a background layer, underneath the slide's own
// shapes, unless `showMasterSp="0"` opts out
// (`xenon_core::render::resolve_master_background_shapes`,
// `xenon_core::theme::show_master_sp`) -- landed against the real-world
// gap `Test_Examples/pptx/lo_sd_tdf123684.pptx` exposed: a slide whose
// only shape is a plain textbox, but whose slideMaster's own `p:spTree`
// carries real decorative shapes real PowerPoint composites onto it.
// ---------------------------------------------------------------------

/// A minimal, complete package for the master-background-shape gap: one
/// slide with its own single red (`accent1`) rect covering the *left
/// half* of the slide, an empty-`spTree` slideLayout (isolating this
/// fixture to the master tier alone), and a slideMaster whose own
/// `p:spTree` carries **two** shapes: a non-placeholder orange
/// (`accent2`) rect covering the *whole* slide (the master-level
/// background content this session's own work composites), and a
/// **placeholder** (`p:ph type="title"`) yellow (`accent3`) rect (proof
/// that a real placeholder in the master's own tree must NOT be treated
/// as background content -- that's the pre-existing, separate
/// placeholder-inheritance mechanism's job, not this one's).
///
/// `show_master_sp_attr`, when `Some`, is written verbatim as `p:sld`'s
/// own `@showMasterSp` (e.g. `Some("0")` to opt out); `None` omits the
/// attribute entirely (ECMA's own "show" default).
fn build_master_background_shape_package(show_master_sp_attr: Option<&str>) -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="1828800" cy="914400"/>
</p:presentation>"#;

    let show_attr = show_master_sp_attr
        .map(|v| format!(" showMasterSp=\"{v}\""))
        .unwrap_or_default();
    let slide_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"{show_attr}>
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Slide Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent1"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#
    );

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    const LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
</p:sldLayout>"#;

    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="3" name="Master Background Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent2"/></a:solidFill>
      </p:spPr>
    </p:sp>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="4" name="Title Placeholder"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="500000" cy="500000"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent3"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;

    const MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="FF0000"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="FFFF00"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_XML),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ])
}

/// The positive case: `showMasterSp` absent (ECMA default = show) means
/// the master's own non-placeholder rect composites underneath the
/// slide's own rect -- proven at both the resolved-structure level
/// (`resolve_slide_scene_with_theme`'s own `scene`/`fills`) and by
/// sampling real painted pixels through the unmodified production entry
/// point `render_slide_png_with_theme`. The master's own placeholder
/// shape must NOT appear anywhere -- that is a distinct, pre-existing
/// mechanism (layout/master placeholder *inheritance*), not this one.
#[test]
fn master_background_shapes_composite_underneath_the_slides_own_shapes() {
    let bytes = build_master_background_shape_package(None);
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);
    let slide_name = &names[0];

    // `slide_shape_id` uses `slide_name` verbatim -- the exact same
    // string `resolve_slide_scene_with_theme` is called with below, so
    // this is exact regardless of how `Package` internally normalizes
    // part-name strings. The master's own background shape's id is
    // deliberately NOT hardcoded via a guessed master part-name string:
    // it's identified structurally instead (the one other id in a
    // 2-shape scene), which also doubles as the "no third (placeholder)
    // shape" proof via the `len() == 2` assertion just below.
    let slide_shape_id = ObjectId::derive_shape(slide_name, 2);

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide_name).expect("resolves");
    assert_eq!(
        with_fills.scene.shapes.len(),
        2,
        "the slide's own rect plus the master's own non-placeholder rect \
         -- the master's own placeholder must not add a third"
    );
    assert_eq!(
        with_fills.scene.shapes[1].id, slide_shape_id,
        "the slide's own shape must still be present, last (painted on \
         top)"
    );
    let master_bg_id = with_fills.scene.shapes[0].id;
    assert_ne!(
        master_bg_id, slide_shape_id,
        "the master's own background shape must paint FIRST (furthest \
         back), before the slide's own shape, as a genuinely different id"
    );

    assert_eq!(with_fills.fills.len(), 2);
    let master_fill = with_fills
        .fills
        .iter()
        .find(|(id, _)| *id == master_bg_id)
        .expect("the master's own background rect resolves a fill")
        .1;
    assert_eq!(
        (master_fill.r, master_fill.g, master_fill.b),
        (0xED, 0x7D, 0x31),
        "the master rect's own accent2 solidFill must resolve through the \
         master's own clrMap/theme, same chain the slide's own shapes use"
    );

    // End-to-end: the real production entry point must actually paint
    // both layers. Slide size 1828800x914400 EMU / 9525 = 192x96 px; the
    // slide's own rect covers px x in [0,96), the master's own rect
    // covers the whole canvas, so a pixel sampled from the right half
    // (x=150) can only be the master's own accent2 orange, while a pixel
    // from the left half (x=20) must be the slide's own accent1 red,
    // painted on top.
    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (192, 96));
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    assert_eq!(
        px(20, 48),
        [0xFF, 0x00, 0x00, 0xFF],
        "left half: the slide's own red rect must win, painted over the \
         master's own background"
    );
    assert_eq!(
        px(150, 48),
        [0xED, 0x7D, 0x31, 0xFF],
        "right half: only the master's own background rect reaches this \
         pixel, so it must be its accent2 orange, not white"
    );
}

/// The negative case: `p:sld/@showMasterSp="0"` must suppress the
/// master's own background shape entirely -- the slide renders exactly
/// as if the master's own `p:spTree` were empty.
#[test]
fn master_background_shapes_are_suppressed_when_show_master_sp_is_explicitly_zero() {
    let bytes = build_master_background_shape_package(Some("0"));
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide_name = &names[0];
    let slide_shape_id = ObjectId::derive_shape(slide_name, 2);

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide_name).expect("resolves");
    assert_eq!(
        with_fills.scene.shapes.len(),
        1,
        "showMasterSp=\"0\" must suppress the master's own background \
         shape -- only the slide's own shape remains"
    );
    assert_eq!(with_fills.scene.shapes[0].id, slide_shape_id);
    assert_eq!(
        with_fills.fills.len(),
        1,
        "only the slide's own shape's fill should resolve"
    );
    assert_eq!(with_fills.fills[0].0, slide_shape_id);

    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    assert_eq!(
        px(20, 48),
        [0xFF, 0x00, 0x00, 0xFF],
        "the slide's own rect must still paint normally"
    );
    assert_eq!(
        px(150, 48),
        [0xFF, 0xFF, 0xFF, 0xFF],
        "with the master's own background shape suppressed, the right \
         half must fall back to the plain white default background, not \
         the master's own accent2 orange"
    );
}

// ---------------------------------------------------------------------
// RD-BG-2: a slideLayout's own top-level `p:spTree` non-placeholder
// shapes composite the same way a slideMaster's own do (RD-BG-1 above),
// stacked master-then-layout-then-slide (furthest back to nearest
// front), and -- unlike the master tier -- with NO `showMasterSp`-style
// opt-out: ECMA-376 defines no flag that hides a layout's own directly-
// authored content from a slide using it. Root-caused on
// `Test_Examples/pptx/oxpt_PB001-Input1.pptx` slide1: its own layout
// (`slideLayout2.xml`) authors a real decorative `p:pic` (plus a
// textbox, two connectors, and a second `p:pic`) directly in its own
// `p:spTree`, none of it a placeholder -- before this round, none of it
// painted at all (only RD-BG-1's *master* tier existed); see the
// dedicated real-fixture test below for that exact file.
// ---------------------------------------------------------------------

/// A minimal, complete package exercising all three tiers at once: a
/// master with a full-canvas `accent2` (orange) rect, a layout with a
/// full-canvas `accent4` (gold) rect, and a slide with a left-half-only
/// `accent1` (red) rect. Sampling the right half (reached only by the
/// master's and layout's own full-canvas rects, never the slide's) must
/// show the layout's own gold -- proving the layout tier now paints, and
/// that it paints *over* the master tier. Sampling the left half (reached
/// by all three) must show the slide's own red -- proving the slide still
/// paints topmost, over both background tiers. Together, the two samples
/// pin the full `master < layout < slide` stacking order end to end,
/// through the real public entry point, not just at the resolved-
/// structure level.
fn build_layout_background_shape_package(layout_show_master_sp_attr: Option<&str>) -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="1828800" cy="914400"/>
</p:presentation>"#;

    const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Slide Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent1"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    let show_attr = layout_show_master_sp_attr
        .map(|v| format!(" showMasterSp=\"{v}\""))
        .unwrap_or_default();
    let layout_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"{show_attr}>
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="6" name="Layout Background Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent4"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sldLayout>"#
    );

    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="3" name="Master Background Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent2"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;

    const MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="FF0000"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="FFFF00"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XML),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", layout_xml.as_bytes()),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ])
}

/// The positive case: no `showMasterSp` anywhere (ECMA default = show
/// everything) means all three tiers composite, in the correct
/// `master < layout < slide` stacking order.
#[test]
fn layout_background_shapes_composite_between_the_master_and_the_slides_own_shapes() {
    let bytes = build_layout_background_shape_package(None);
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);
    let slide_name = &names[0];

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide_name).expect("resolves");
    assert_eq!(
        with_fills.scene.shapes.len(),
        3,
        "master's own rect + layout's own rect + slide's own rect"
    );

    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (192, 96));
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    assert_eq!(
        px(20, 48),
        [0xFF, 0x00, 0x00, 0xFF],
        "left half: the slide's own red rect must win, painted over both \
         background tiers"
    );
    assert_eq!(
        px(150, 48),
        [0xFF, 0xC0, 0x00, 0xFF],
        "right half: the layout's own gold rect must win over the \
         master's own orange -- proving the layout tier now composites, \
         and paints on top of the master tier"
    );
}

/// The negative case, matching this exact real fixture's own authored
/// shape (`Test_Examples/pptx/oxpt_PB001-Input1.pptx`'s own
/// `slideLayout2.xml` sets `showMasterSp="0"` on itself): the layout's
/// own `@showMasterSp="0"` must suppress the MASTER's background shape
/// (the pre-existing RD-BG-1 gate, unchanged), but must NOT suppress the
/// layout's OWN background shape -- ECMA-376 has no analogous opt-out for
/// a layout's own directly-authored content, and this round's fix must
/// not accidentally invent one.
#[test]
fn layout_show_master_sp_zero_suppresses_only_the_master_tier_not_the_layouts_own_shapes() {
    let bytes = build_layout_background_shape_package(Some("0"));
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide_name = &names[0];

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide_name).expect("resolves");
    assert_eq!(
        with_fills.scene.shapes.len(),
        2,
        "master's own rect suppressed by showMasterSp=\"0\"; layout's own \
         rect and the slide's own rect remain"
    );

    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, _h, pixels) = decode_png(&png);
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    assert_eq!(
        px(20, 48),
        [0xFF, 0x00, 0x00, 0xFF],
        "left half: the slide's own red rect must still win"
    );
    assert_eq!(
        px(150, 48),
        [0xFF, 0xC0, 0x00, 0xFF],
        "right half: the layout's own gold rect must still paint even \
         though showMasterSp=\"0\" is set on the layout -- that flag \
         gates the MASTER's shapes only, never the layout's own"
    );
}

// ---------------------------------------------------------------------
// `a:grayscl`: a `p:pic`'s own `p:blipFill/a:blip` color-transform child
// (ECMA-376 `CT_Blip`'s `EG_ColorTransform` choice) converts the
// decoded image to grayscale at paint time. Root-caused on the exact
// real fixture the layout-tier tests above are also modeled on --
// `Test_Examples/pptx/oxpt_PB001-Input1.pptx` slide1: a title-slide deck
// whose main visual (a fruit-market photo) is authored entirely on its
// own slideLayout (`slideLayout2.xml`, a non-placeholder, `userDrawn="1"`
// `p:pic` with `<a:blip r:embed="rId2" cstate="print"><a:grayscl/></a:blip>`)
// -- real PowerPoint renders it in black-and-white; before this round's
// two-part fix (RD-BG-2 layout-tier compositing landing the picture at
// all, plus this `a:grayscl` read making it grayscale rather than the
// photo's own real saturated color), Xenon rendered nothing there at all.
// ---------------------------------------------------------------------

/// End-to-end proof against the real fixture: the layout's own photo now
/// paints (previously entirely missing, before RD-BG-2), and paints in
/// gray (R == G == B at every sampled interior pixel, not the photo's own
/// real saturated colors -- e.g. the banana cluster's own real yellow).
/// Also checks the resolved-structure level directly: exactly one image
/// among this slide's own resolved images carries `crop.grayscale ==
/// true` (the layout's photo), and the OTHER real picture this same
/// layout authors (`Bar_Bevel_2C_P.JPG`, the Barclays logo, no
/// `a:grayscl` of its own) carries `grayscale == false` -- proving the
/// flag is per-picture, not accidentally applied blanket to every image
/// this layout resolves.
#[test]
fn real_world_layout_photo_with_a_grayscl_blip_renders_grayscale_not_its_own_real_color() {
    let Some(bytes) = test_examples_pptx_or_skip("oxpt_PB001-Input1.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    // This fixture actually has two slides (`slide1.xml`, `slide2.xml`) --
    // the bug this whole round fixes is specific to slide 1's own layout
    // (`slideLayout2.xml`), so select that part by name rather than
    // assume it's the only slide or blindly trust index 0.
    let slide_name = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("oxpt_PB001-Input1.pptx has a slide1.xml part");

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide_name).expect("resolves");
    assert_eq!(
        with_fills.images.len(),
        2,
        "the layout's own two p:pic pictures (the fruit-market photo and \
         the Barclays logo) -- the slide itself authors no p:pic at all"
    );
    let grayscale_images: Vec<_> = with_fills
        .images
        .iter()
        .filter(|(_, _, crop)| crop.grayscale)
        .collect();
    assert_eq!(
        grayscale_images.len(),
        1,
        "exactly one of the layout's own two pictures authors a:grayscl \
         -- the fruit-market photo, not the Barclays logo"
    );

    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (1040, 720), "780x540pt @96dpi");
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // A handful of interior points well inside the photo's own resolved
    // device-space quad (device AABB roughly x in [44,725], y in
    // [178,528] at this render's own 1040x720 dimensions -- comfortably
    // inside on every side): each must be non-white (the photo now
    // paints at all, the RD-BG-2 half of this fix) AND R == G == B (the
    // a:grayscl half) -- if either half of this round's fix were
    // missing, one of these two assertions would fail (still-white
    // canvas with no RD-BG-2, or a saturated non-gray color with no
    // a:grayscl read).
    for &(x, y) in &[(150u32, 230u32), (400, 400), (600, 450), (300, 350)] {
        let p = px(x, y);
        assert!(
            p != [255, 255, 255, 255],
            "({x},{y}) must be real photo content, not the still-blank \
             white canvas RD-BG-2 fixes"
        );
        assert_eq!(
            (p[0], p[1]),
            (p[1], p[2]),
            "({x},{y}) must be gray (R == G == B), not the photo's own \
             real saturated color: {p:?}"
        );
    }
}

/// **The confirmed bug this run fixes**: `python-pptx_test_slides.pptx`
/// slide1's "Table 15" (`p:cNvPr id="16"`, `a:tblPr firstRow="1"
/// bandRow="1"`, `a:tableStyleId {5C22544A-7EE6-4342-B048-85BDC9FD1C3A}`
/// = "Medium Style 2 - Accent 1", hand-verified against the real
/// fixture's own raw XML) used to paint every cell's own background
/// completely blank — grid lines and text were already correct, only the
/// table-style-derived cell *fill* was missing
/// ([`crate::table_style`]'s own module doc comment has the resolution
/// this closes). Real PowerPoint paints the header row solid `accent1`
/// (the style's own `firstRow` part) and the one data row a lighter
/// `accent1` tint (the style's own `band1H` part, NOT `wholeTbl`'s own
/// different tint — proving the layering itself, not just "some accent1
/// shade").
///
/// Checked two ways: the resolved [`SlideSceneWithFills::
/// table_cell_fills`] entries directly (proves the resolution
/// wiring, independent of rasterization) and the actual rendered PNG's
/// own pixels at each cell's interior (proves paint order too — a
/// regression that resolved a fill but never reached the raster backend,
/// or painted it over the border instead of under, would still fail this
/// second half). `accent1` = `4F81BD` is this fixture's own real `ppt/
/// theme/theme1.xml` value, hand-extracted and cross-checked against
/// `crate::table_style`'s own real-fixture unit tests
/// (`table_style::tests::real_fixture_table_styles_xml`, byte-for-byte the
/// same real `ppt/tableStyles.xml`).
#[test]
fn real_world_table_cells_resolve_and_paint_their_own_tablestyle_fill() {
    use xenon_layout::color::{apply_color_transforms, ColorTransformOp};

    let Some(bytes) = test_examples_pptx_or_skip("python-pptx_test_slides.pptx") else {
        return;
    };
    let names = slide_part_names(&open_package(&bytes));
    assert_eq!(names.len(), 1, "python-pptx_test_slides.pptx has one slide");
    let slide1 = &names[0];

    let table_id = ObjectId::derive_shape(slide1, 16);
    let header_col0 = table_id.child_key(":tr0:tc0");
    let header_col1 = table_id.child_key(":tr0:tc1");
    let data_col0 = table_id.child_key(":tr1:tc0");
    let data_col1 = table_id.child_key(":tr1:tc1");

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    let cell_fill = |id: ObjectId| -> Option<(u8, u8, u8, u8)> {
        with_fills
            .table_cell_fills
            .iter()
            .find(|(cid, _)| *cid == id)
            .map(|(_, c)| (c.r, c.g, c.b, c.a))
    };

    let accent1 = (0x4F, 0x81, 0xBD);
    let header_expected = apply_color_transforms(accent1, &[]);
    // Row 1 is the table's only data row -- firstRow consumes row 0, so
    // the adjusted (0-based, header-excluded) data-row index is 0 ->
    // band1H, this style's own tint-40000 part
    // (`crate::table_style::resolve_cell_fill`'s own doc comment has the
    // full band-numbering account), NOT wholeTbl's own tint-20000.
    let data_expected = apply_color_transforms(accent1, &[ColorTransformOp::Tint(40_000)]);

    for id in [header_col0, header_col1] {
        let got = cell_fill(id).unwrap_or_else(|| panic!("{id:?} must resolve a fill"));
        assert_eq!(
            (got.0, got.1, got.2),
            (header_expected.r, header_expected.g, header_expected.b),
            "header row cell must resolve plain accent1 (firstRow's own part, no tint)"
        );
    }
    for id in [data_col0, data_col1] {
        let got = cell_fill(id).unwrap_or_else(|| panic!("{id:?} must resolve a fill"));
        assert_eq!(
            (got.0, got.1, got.2),
            (data_expected.r, data_expected.g, data_expected.b),
            "data row cell must resolve band1H's own accent1 tint 40000, not wholeTbl's tint 20000"
        );
        assert_ne!(
            (got.0, got.1, got.2),
            (
                apply_color_transforms(accent1, &[ColorTransformOp::Tint(20_000)]).r,
                apply_color_transforms(accent1, &[ColorTransformOp::Tint(20_000)]).g,
                apply_color_transforms(accent1, &[ColorTransformOp::Tint(20_000)]).b,
            ),
            "must genuinely differ from wholeTbl's own tint 20000, not just happen to look similar"
        );
    }

    // Real rasterization + paint order: sample each cell's own interior
    // (independently confirmed against the actual rendered PNG -- each of
    // "Col head 1"/"Col head 2"/"Cell text 1"/"Cell text 2" is short
    // enough that a point in the right ~10% of its own 215px-wide cell
    // never overlaps a glyph) and the border pixels (the task's own
    // explicit "fill painted over the borders" regression this guards
    // against -- see the border block further down for what those pixels
    // look like now that a table's grid paints at its true subpixel
    // position, and why the guarded property survives that change).
    let png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (960, 720));
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    assert_eq!(
        px(240, 445),
        [0x4F, 0x81, 0xBD, 0xFF],
        "header col0 interior pixel"
    );
    assert_eq!(
        px(450, 445),
        [0x4F, 0x81, 0xBD, 0xFF],
        "header col1 interior pixel"
    );
    let data_rgba = [data_expected.r, data_expected.g, data_expected.b, data_expected.a];
    assert_eq!(px(240, 495), data_rgba, "data col0 interior pixel");
    assert_eq!(px(450, 495), data_rgba, "data col1 interior pixel");
    // Borders: this pair of assertions used to demand one *pure black*
    // pixel per border (`px(150, 436)` / `px(150, 475)` == `[0,0,0,255]`),
    // which was correct while every hairline was snapped onto the pixel
    // grid. Updated deliberately -- not re-baselined -- for the run that
    // gave table grid lines their true subpixel position
    // (`xenon_raster::backend::StrokeStyle::subpixel_position`; real
    // PowerPoint antialiases a table's grid rather than snapping it, see
    // that field's own doc comment for the measured pixels). This table's
    // own top edge resolves to y = 435.599 device px, so a 1px border
    // centred there is [435.099, 436.099] exactly and PowerPoint paints it
    // from 435.25 (a line's two edges go UP to the next quarter pixel, see
    // `xenon_raster::backend::table_line_snap`): 75% of row 435 and 25% of
    // row 436, which is the export's own `(123, 161, 206)` over the fill
    // there to within a level. The
    // arithmetic is checkable by hand from the values below, which is the
    // point: each pixel is exactly `border over whatever was already
    // there`, at that coverage. The header/data divider is NOT a 1px line
    // any more: it is the style's `a:firstRow` bottom border, 3 pt (38100
    // EMU), which PowerPoint's own export draws as 4 px of pure white
    // centred on y = 474.53 (rows 473, 474 and 475 are [255, 255, 255]
    // there, row 472 [123, 161, 206], row 476 [243, 245, 249]); those two
    // pins were the 1px arithmetic (97% / 3%) until the engine drew the
    // style's border at its own width, and are updated to the export.
    //
    // **The property this test actually guards -- "the fill must paint
    // underneath the border, never over it" -- is preserved and, if
    // anything, checked harder**: every one of these four pixels is
    // strictly darker than the fill it sits on, which can only happen if
    // the border's ink went down last.
    assert_eq!(
        px(150, 435),
        [255, 255, 255, 255],
        "top border, majority share (75% coverage over the white above \
         the table): white, matching the export"
    );
    assert_eq!(
        px(150, 436),
        [123, 160, 205, 255],
        "top border, minority share (25%, the export's (123, 161, 206)) \
         composited over the header fill 0x4F81BD -- LIGHTER than that \
         fill, so the border painted over it, not under it"
    );
    assert_eq!(
        px(150, 474),
        [255, 255, 255, 255],
        "row divider: the 3 pt header separator is pure white, as in the export"
    );
    assert_eq!(
        px(150, 475),
        [255, 255, 255, 255],
        "row divider: still inside the 4 px white line, as in the export"
    );
    for (x, y, fill) in [(150u32, 436u32, [0x4F, 0x81, 0xBD]), (150, 475, [0xD0, 0xD8, 0xE8])] {
        let got = px(x, y);
        assert!(
            (0..3).all(|c| got[c] >= fill[c]) && (0..3).any(|c| got[c] > fill[c]),
            "border pixel ({x},{y}) must be lighter than the cell \
             fill {fill:?} underneath it (fill painted over the border \
             would make them equal); got {got:?}"
        );
    }
}

// ---------------------------------------------------------------------
// `Test_Examples/pptx/poi_bug68703.pptx` -- the fixture a downstream
// request root-caused a 35.881%-of-pixels discrepancy against a real
// PowerPoint 16.0 slide-1 export from: Xenon was painting the table's
// header row and first column in solid `accent1` blue with white bold
// text (a literal read of `ppt/tableStyles.xml`'s own `firstRow`/
// `firstCol` parts), while real PowerPoint paints the whole table with
// no style-derived color at all -- not even `wholeTbl`'s own perfectly
// well-formed fill -- letting the slide master's own background picture
// show straight through every cell. Root cause (`crate::table_style::
// tc_tx_style_uses_unsupported_font_choice`'s own doc comment has the
// full evidence trail): this fixture's `a:tcTxStyle` parts use the
// schema-legal-but-corpus-rare `a:font` choice instead of `a:fontRef` --
// the exact construct real Apache POI's own bug 68703 throws on
// (`IllegalArgumentException: Unexpected color choice
// CTFontCollectionImpl`), and the only construct in this engine's whole
// real-world corpus that does. `crate::table_style::read_table_style_
// list` now drops an entry using it entirely, so this table's style
// resolves to `None` (its `def` names the same, only, excluded entry) --
// exactly reproducing what real PowerPoint's own render shows.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/poi_bug68703.pptx` slide1's "Tabel 5"
/// (`p:cNvPr id="6"`), an 11-row/2-column table with `a:tblPr
/// firstRow="1" firstCol="1" bandRow="1"` and a `a:tableStyleId`
/// matching `ppt/tableStyles.xml`'s own single, `@def`-designated entry.
/// No cell in this table authors a direct `a:tcPr/a:fill` override
/// (hand-verified against the raw slide XML: every `a:tcPr` is
/// margin-only) so with the style entry excluded, every cell's fill must
/// resolve to `None` -- checked both via the resolved
/// [`SlideSceneWithFills::table_cell_fills`] (must be completely empty
/// for this slide, which has exactly one table) and via the actual
/// rendered pixels (proving paint order never substitutes some other
/// color when a fill fails to resolve). Pixel values are PowerPoint's
/// own COM-exported 960x720 pixels at the coordinates used (they were
/// originally captured from this engine's own CLI output instead, which
/// pinned a background-opacity bug green -- see the note at the two
/// `assert_eq!`s below) --
/// `(400, 318)` sits in the header row's left cell, clear of both the
/// "Standaardnederlands" glyphs and the grid lines; `(600, 318)` sits in
/// the header row's right cell, clear of "Vlaams". Both are well short of
/// `accent1` (`0x4F81BD`), the color a literal, unguarded read of
/// `firstRow`'s own `a:tcStyle/a:fill` would have painted there.
#[test]
fn real_world_poi_bug68703_table_resolves_no_style_fill_anywhere() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_bug68703.pptx") else {
        return;
    };
    let names = slide_part_names(&open_package(&bytes));
    assert_eq!(names.len(), 1, "poi_bug68703.pptx has one slide");
    let slide1 = &names[0];

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    assert!(
        with_fills.table_cell_fills.is_empty(),
        "no cell of this table should resolve a table-style-derived fill \
         at all -- got {:?}",
        with_fills.table_cell_fills
    );

    let png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (960, 720));
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    let accent1 = [0x4F, 0x81, 0xBD, 0xFF];
    let header_col0 = px(400, 318);
    let header_col1 = px(600, 318);
    assert_ne!(
        header_col0, accent1,
        "header row, first column (firstRow AND firstCol both true) must \
         not be painted this table style's own accent1 -- that exact cell \
         is what the original discrepancy showed solid blue"
    );
    assert_ne!(
        header_col1, accent1,
        "header row, second column (firstRow true, firstCol false) must \
         not be painted accent1 either"
    );
    // Exact values: the slide master's own background picture shows
    // straight through the fully transparent cell, unmodified by any
    // table-style fill -- not even `wholeTbl`'s own well-formed E8ECF4.
    //
    // `header_col1` was `[204, 220, 200]` when this test was written,
    // hand-verified against this engine's own CLI output. That value was
    // the background picture painted FULLY OPAQUE, i.e. it pinned a bug:
    // that picture's own `a:blip/a:alphaModFix amt=46000` went unread
    // (`crate::theme::bg_blip_alpha_mod_fix` now reads it), so the map
    // behind this table painted a saturated green instead of the pale
    // wash PowerPoint shows. The expected value now comes from
    // PowerPoint's own COM export of this slide rather than from our own
    // output -- at this exact pixel that export reads (232, 239, 230),
    // which this engine now reproduces exactly. The test is strictly
    // stronger for it: it went from pinning what we happened to paint to
    // pinning what PowerPoint paints.
    //
    // Both triples below are PowerPoint's own exported pixels at these
    // exact coordinates, replacing values this test originally captured
    // from this engine's own CLI output. The col1 value moved,
    // 204/220/200 -> 232/239/230, when the master's own
    // `p:bg/p:bgPr/a:blipFill/a:blip/a:alphaModFix amt="46000"` started
    // being read: that background picture is authored at 46% opacity,
    // so "bleeding through unmodified" was never what PowerPoint does
    // here. The old triple was this engine painting the map opaque, and
    // pinning it kept that bug green. What this test actually asserts --
    // that no table-style fill covers the cell -- is unaffected either
    // way, and the two `assert_ne!`s above check it directly.
    assert_eq!(
        header_col0, [255, 255, 255, 255],
        "header col0 interior: the slide's own white canvas, not \
         wholeTbl's E8ECF4 (232,236,244) or firstRow's accent1"
    );
    assert_eq!(
        header_col1, [232, 239, 230, 255],
        "header col1 interior: the slide master's own background picture \
         bleeding through at its own authored 46% opacity -- PowerPoint's \
         own exported pixel at (600, 318)"
    );
}

// ---------------------------------------------------------------------
// The real fixture this whole bullet-glyph fix's own ticket root-caused
// against real PowerPoint (COM automation pixel diff) -- the synthetic
// tests above (`synthetic_wingdings_raw_byte_bullet_paints_the_same_ink_
// as_a_directly_authored_black_small_square_bullet`) are what actually
// execute on every checkout/CI; this one only runs on a machine with
// `Test_Examples/` populated (see `test_examples_pptx_or_skip`'s own doc
// comment), but is kept as the direct, real-file confirmation this
// engine's own honesty rules ask for.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/oxpt_PB001-Input2.pptx` slide1's "TextBox 15"
/// shape (`p:cNvPr id="16"`) authors eight paragraphs; exactly five
/// (0-based indices 1, 2, 4, 5, 7) are bulleted, each `<a:buFont
/// typeface="Wingdings" pitchFamily="2" charset="2"/><a:buChar
/// char="§"/>` (hand-verified against the raw slide XML bytes via a hex
/// dump of the `buChar` attribute value: `63 68 61 72 3d 22 c2 a7 22`,
/// confirming `char="§"` really is the correct 2-byte UTF-8 encoding of
/// U+00A7, not a mojibake artifact of some intermediate tool). Proves the
/// real fixture's own bullet paragraphs resolve exactly the way this
/// fix's own narrow substitution (`known_symbol_font_bullet_glyph_
/// substitute`) expects, and that the full slide still renders end to
/// end with no panic through the real, unmodified
/// `render_slide_png_with_theme` production/CLI entry point.
#[test]
fn real_world_oxpt_pb001_input2_slide1_textbox15_resolves_its_five_wingdings_bullets_and_renders() {
    let Some(bytes) = test_examples_pptx_or_skip("oxpt_PB001-Input2.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("oxpt_PB001-Input2.pptx has a slide1.xml part");

    let textbox15_id = ObjectId::derive_shape(slide1, 16);

    let tree = lift_part_tree(&bytes, slide1);
    let bullets = resolve_slide_paragraph_bullets(&tree);
    let textbox15_bullets: Vec<_> = bullets
        .iter()
        .filter(|b| b.shape_id == textbox15_id)
        .collect();

    let bulleted_indices: Vec<u32> = textbox15_bullets
        .iter()
        .filter(|b| matches!(&b.kind, Some(BulletKind::Char(_))))
        .map(|b| b.paragraph_index)
        .collect();
    assert_eq!(
        bulleted_indices,
        vec![1, 2, 4, 5, 7],
        "exactly these five 0-based paragraph indices author a real \
         a:buChar bullet in this shape -- the other three (0, 3, 6, the \
         section headings) author no bullet at all: {textbox15_bullets:?}"
    );

    for b in textbox15_bullets
        .iter()
        .filter(|b| matches!(&b.kind, Some(BulletKind::Char(_))))
    {
        assert_eq!(
            b.kind,
            Some(BulletKind::Char("\u{00A7}".to_string())),
            "every one of this shape's five real bullets authors the \
             identical raw byte U+00A7 as its own a:buChar: {b:?}"
        );
        assert_eq!(
            b.font_typeface.as_deref(),
            Some("Wingdings"),
            "every one of this shape's five real bullets authors \
             a:buFont typeface=\"Wingdings\": {b:?}"
        );
    }

    // Render through the actual CLI entry point end to end on this exact
    // file -- the same real-file-through-the-real-command proof this
    // file's other real_world_* tests already require. This slide has
    // several other, deliberately out-of-scope differences from real
    // PowerPoint (drop-shadow blur intensity, border corner treatment --
    // this ticket's own stated scope boundary), so this only proves the
    // render completes and paints real ink, not a full pixel match.
    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert!(w > 0 && h > 0, "a real decoded canvas, got {w}x{h}");
    assert!(
        non_white_bbox(w, h, &pixels).is_some(),
        "this slide's own real content must paint real, non-blank ink"
    );
}

/// Round 8's confirmed bug, checked against the **real fixture** rather
/// than a hand-built package (`preset_geometry_shapes_round7.rs` covers
/// the hermetic side): `Test_Examples/pptx/lo_oox_ThemeShapesReference.
/// pptx` slide 1 authors exactly three preset geometries —
/// `flowChartMagneticDisk` ("Flowchart: Magnetic Disk 3", at
/// `558678,246507` + `1197386x1021184` EMU), `smileyFace` ("Smiley Face
/// 4", at `2666114,246507` + `1812367x1634247` EMU, `adj=4653`) and a
/// `rect` picture. Before this round both of the first two fell through
/// to the `PathKind::Rect` bounding-box fallback and painted as plain
/// filled rectangles.
///
/// Every expected value below is the corresponding pixel of a **real
/// PowerPoint 16.0 COM-automation export** of this same slide, rendered
/// at the same `points * 96/72` = 1280x720 device size this test renders
/// at — not a value read back out of this engine. The sample points are
/// deliberately all in *solid interior* regions (or in background), so
/// they are stable under the sub-pixel stroke-antialiasing difference
/// that accounts for this slide's whole remaining diff against that
/// export; the two stroke-only sub-paths are checked by scanning a small
/// window instead of pinning one row, for exactly that reason.
#[test]
fn real_world_theme_shapes_reference_slide1_paints_a_cylinder_and_a_face_not_two_rectangles() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_ThemeShapesReference.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (w, h),
        (1280, 720),
        "the same size the PowerPoint export uses"
    );
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    const WHITE: [u8; 4] = [255, 255, 255, 255];
    // The disk's own resolved fill (accent6 lumMod 40000 lumOff 60000).
    const DISK_FILL: [u8; 4] = [204, 216, 231, 255];
    // The smiley's own resolved fill (plain accent1).
    const FACE_FILL: [u8; 4] = [165, 181, 146, 255];

    // --- flowChartMagneticDisk: device box x 58.7..184.4, y 25.9..133.1.
    // Its top disk-face ellipse is centered (121.5, 43.75) with radii
    // (62.9, 17.9), so the box's own corners fall outside the cylinder.
    for (x, y, corner) in [
        (62, 28, "top-left"),
        (181, 28, "top-right"),
        (62, 128, "bottom-left"),
    ] {
        assert_eq!(
            px(x, y),
            WHITE,
            "disk: the {corner} corner of the shape's own bounding box \
             must stay background -- PowerPoint leaves it white here, and \
             the pre-fix Rect fallback filled it"
        );
    }
    assert_eq!(
        px(121, 90),
        DISK_FILL,
        "disk: the cylinder body is filled, byte-identical to the \
         PowerPoint export's own pixel"
    );
    // The stroke-only lip arc crosses x=121 at y ~= 61.6. Scanned rather
    // than pinned to one row: this engine antialiases a hairline across
    // two rows where PowerPoint snaps it to one, a pre-existing
    // whole-engine difference unrelated to this geometry.
    assert!(
        (58..=65).any(|y| {
            let p = px(121, y);
            u16::from(DISK_FILL[0]).abs_diff(u16::from(p[0])) > 20
        }),
        "disk: the stroke-only lip arc across the top face must be \
         painted near y=61 at mid-width -- the line that makes this read \
         as a drum instead of a rounded rectangle; a bounding-box \
         fallback cannot draw it at all"
    );

    // --- smileyFace: device box x 279.9..470.2, y 25.9..197.5; the face
    // is the inscribed ellipse, center (375.0, 111.7), radii (95.2, 85.8).
    for (x, y, corner) in [(283, 29, "top-left"), (466, 196, "bottom-right")] {
        assert_eq!(
            px(x, y),
            WHITE,
            "smiley: the {corner} corner of the shape's own bounding box \
             is outside the face ellipse and must stay background"
        );
    }
    assert_eq!(px(375, 112), FACE_FILL, "smiley: the face itself is filled");
    assert_eq!(
        px(375, 86),
        FACE_FILL,
        "smiley: the gap between the two eyes is plain face fill, not one \
         wide dark band"
    );
    // The eyes: `fill="darkenLess"`. PowerPoint's own export measures
    // #859275 = (133, 146, 117) here; 1/255 of tolerance absorbs the
    // last-bit rounding of this engine's linear-sRGB LUT.
    for (x, side) in [(344u32, "left"), (405, "right")] {
        let eye = px(x, 86);
        for (got, want, ch) in [(eye[0], 133u8, 'r'), (eye[1], 146, 'g'), (eye[2], 117, 'b')] {
            assert!(
                u16::from(got).abs_diff(u16::from(want)) <= 1,
                "smiley: the {side} eye's {ch} channel is {got}; the real \
                 PowerPoint export measures {want} there"
            );
        }
        assert!(
            eye[0] < FACE_FILL[0] && eye[1] < FACE_FILL[1] && eye[2] < FACE_FILL[2],
            "smiley: the {side} eye must be darker than the face on every \
             channel: {eye:?}"
        );
    }
    // The stroke-only mouth crosses x=375 at y ~= 164.6; scanned for the
    // same antialiasing reason as the disk's lip.
    assert!(
        (161..=169).any(|y| {
            let p = px(375, y);
            u16::from(FACE_FILL[0]).abs_diff(u16::from(p[0])) > 20
        }),
        "smiley: the stroke-only mouth must be painted near y=164 at \
         mid-width"
    );
}

/// `Test_Examples/pptx/poi_smartart-simple.pptx` slide 1's SmartArt
/// diagram (`ppt/diagrams/drawing1.xml`, the `dsp:drawing` pre-rendered
/// fallback): confirmed by hand against the real fixture's raw XML that
/// its fourth `dsp:sp` (an unlabeled ellipse, `modelId="{B0DF3F4E-...}"`)
/// authors `a:blipFill` directly on `dsp:spPr` instead of `a:solidFill`
/// (`r:embed="rId1"`, resolved through the DRAWING part's own
/// `ppt/diagrams/_rels/drawing1.xml.rels` -- `rId1 -> ../media/
/// image1.jpeg`, a real JPEG photo -- never the slide's rels, which
/// carries no such id at all). Before this round, `crate::diagram::
/// read_dsp_sp` only ever read a shape's *direct* `a:solidFill` child
/// (see that function's own pre-existing doc comment); a `dsp:sp` whose
/// direct fill was `a:blipFill` matched nothing and resolved no fill at
/// all, painting fully transparent (the slide's own white background
/// showing through) for this shape's entire device box -- measured
/// directly against a real PowerPoint 16.0 COM-export PNG of this same
/// fixture/slide: 34.808% of pixels differed by more than 20 on some
/// channel before this fix, 29.901% after (the residual is `def`'s own
/// separate, disclosed `a:gradFill` gap, out of this ticket's scope).
///
/// This test exercises the real, full production path
/// (`render_slide_png_with_theme`, the exact function `xenon-cli`'s own
/// `render` subcommand calls) end to end, not a hand-reconstructed
/// mirror, and checks actual painted pixel *content* inside the shape's
/// own resolved device box -- not merely "doesn't panic": real
/// photographic detail (pixel-to-pixel variation), not blank white and
/// not a fabricated flat solid-color guess either.
#[test]
fn real_world_poi_smartart_simple_slide1_diagram_ellipse_paints_its_blip_fill_photo_not_blank_or_a_solid_guess(
) {
    let Some(bytes) = test_examples_pptx_or_skip("poi_smartart-simple.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    assert_eq!(
        scene.diagrams.len(),
        1,
        "sanity: exactly one SmartArt diagram frame on this slide -- \
         otherwise this test would trivially pass for the wrong reason"
    );
    let (frame_id, dsp_shapes) = &scene.diagrams[0];
    assert_eq!(
        dsp_shapes.len(),
        4,
        "sanity: the drawing part's own dsp:spTree has four direct dsp:sp \
         children (abc/def/ghi + the unlabeled blipFill ellipse)"
    );
    let blip_shape = dsp_shapes
        .iter()
        .find(|s| s.fill_image_bytes.is_some())
        .expect(
            "sanity: exactly one of the four dsp:sp shapes must resolve a \
             real a:blipFill -- if this fails, the regression this test \
             guards against has come back",
        );
    assert!(
        !blip_shape
            .fill_image_bytes
            .as_ref()
            .expect("checked Some above")
            .is_empty(),
        "the resolved bytes must be the real embedded JPEG, not an empty \
         placeholder"
    );
    assert!(
        blip_shape.fill.is_none(),
        "a:blipFill and a:solidFill are mutually exclusive per ECMA's \
         EG_FillProperties choice group -- this shape must not also carry \
         a resolved solid fill"
    );

    let frame_shape = scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == *frame_id)
        .expect("the diagram frame itself resolves geometry");
    let (origin_x, origin_y, _, _) = frame_shape.device_aabb();
    let shape_x0 = origin_x + blip_shape.off_emu.0;
    let shape_y0 = origin_y + blip_shape.off_emu.1;
    let shape_x1 = shape_x0 + blip_shape.ext_emu.0;
    let shape_y1 = shape_y0 + blip_shape.ext_emu.1;

    let png_bytes = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    let x0 = xenon_layout::math::emu_to_px(shape_x0).max(0) as u32;
    let x1 = xenon_layout::math::emu_to_px(shape_x1).max(0) as u32;
    let y0 = xenon_layout::math::emu_to_px(shape_y0).max(0) as u32;
    let y1 = xenon_layout::math::emu_to_px(shape_y1).max(0) as u32;
    assert!(
        x1 <= w && y1 <= h && x0 + 4 < x1 && y0 + 4 < y1,
        "the shape's own device box ({x0},{y0})-({x1},{y1}) must lie \
         inside the {w}x{h} canvas and be wide/tall enough to sample"
    );

    // A 3x3 grid spanning the inner half of the ellipse's own bounding
    // square -- clear of the outer border/antialiasing ring and of the
    // "abc"/"def" circles' own overlap slivers (both confirmed, by direct
    // visual inspection of this fixture's real PowerPoint export, to only
    // clip this shape's own outer edge, never its center).
    let margin_x = (x1 - x0) / 4;
    let margin_y = (y1 - y0) / 4;
    let inner_w = (x1 - x0).saturating_sub(2 * margin_x);
    let inner_h = (y1 - y0).saturating_sub(2 * margin_y);
    let mut samples = Vec::new();
    for gy in 0..3u32 {
        for gx in 0..3u32 {
            let x = x0 + margin_x + gx * inner_w / 2;
            let y = y0 + margin_y + gy * inner_h / 2;
            samples.push(px(x.min(w - 1), y.min(h - 1)));
        }
    }
    assert!(
        samples.iter().any(|p| *p != [255, 255, 255, 255]),
        "not every sampled interior pixel is blank white -- the pre-fix \
         regression (no images entry at all for a dsp:sp blipFill) \
         painted 100% white here: {samples:?}"
    );
    let first = samples[0];
    assert!(
        samples.iter().any(|p| {
            i32::from(p[0]).abs_diff(i32::from(first[0])) > 8
                || i32::from(p[1]).abs_diff(i32::from(first[1])) > 8
                || i32::from(p[2]).abs_diff(i32::from(first[2])) > 8
        }),
        "real photographic content varies pixel-to-pixel across this 3x3 \
         grid spanning most of the shape's own box -- a fabricated flat \
         solid-fill guess would not vary at all: {samples:?}"
    );
}

// ---------------------------------------------------------------------
// MEDIA-REQ-5 / `docs/decisions/media-intake-005-wmf-vector-decode.md`:
// `crate::wmf::decode_wmf` (`crates/xenon-raster/src/wmf.rs`) promotes a
// narrow WMF record-opcode subset from the SPEC-17 hatch placeholder to a
// real vector decode. `Test_Examples/pptx/poi_customGeo.pptx` slide 28's
// `ppt/media/image6.wmf` is this decision doc's own real-world validation
// fixture: a 93-record, fully-in-scope file (SETWINDOWORG/EXT once,
// then solid CREATEBRUSHINDIRECT/CREATEPENINDIRECT/SELECTOBJECT/
// SETPOLYFILLMODE/POLYGON, ending DELETEOBJECTs + EOF) -- traced
// record-by-record during design, not assumed. No captured real-
// PowerPoint export exists for slide 28 (the corpus's own ground-truth
// PNGs are slide-1-only), so this is a structural/pixel-content check,
// not a pixel-diff-percentage regression test: before this decoder
// existed, this picture's own interior painted the fixed 32x32 amber/
// gray diagonal hatch tile (`crate::placeholder::metafile_placeholder`);
// this test confirms it now paints real content carrying the WMF file's
// own actual authored brush colors instead.
// ---------------------------------------------------------------------

/// `poi_customGeo.pptx` slide 28's own `image6.wmf` authors several solid
/// `META_CREATEBRUSHINDIRECT` fills with `COLORREF 0x00A3DBC9` (stored
/// `0x00BBGGRR` -- R=0xC9=201, G=0xDB=219, B=0xA3=163) and `COLORREF
/// 0x0068B7E2` (R=0xE2=226, G=0xB7=183, B=0x68=104), confirmed directly
/// from the real file's own bytes during this decision's design (see
/// `docs/decisions/media-intake-005-wmf-vector-decode.md`), not invented
/// -- neither is anywhere close to the hatch placeholder's own fixed
/// two-color palette (`[224,150,40]`/`[232,232,232]`), so a match proves
/// real WMF content painted, not a coincidental placeholder pixel.
#[test]
fn real_world_poi_customgeo_slide28_wmf_picture_paints_real_vector_content_not_the_hatch_placeholder(
) {
    let Some(bytes) = test_examples_pptx_or_skip("poi_customGeo.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide28 = names
        .iter()
        .find(|n| n.ends_with("slide28.xml"))
        .expect("poi_customGeo.pptx has a slide28.xml part")
        .clone();

    // `render_slide_png` (used by many other tests in this file) is the
    // *simple*, non-theme-aware path -- no fills, no images, every shape
    // painted as an unconditional black outline box only (see its own doc
    // comment). It would show a picture shape as a black-outlined empty
    // box regardless of what image (real or placeholder) backs it, so it
    // cannot distinguish this test's own question at all.
    // `render_slide_png_with_theme` is this crate's own documented
    // "current richest render entry point" -- the exact function the CLI
    // (`crates/xenon-core/examples/render_slide.rs`) itself calls, fills/
    // images/theme and all.
    let png_bytes =
        render_slide_png_with_theme(&bytes, &slide28, SCALE_FX_ONE).expect("slide28 renders");
    let (_w, _h, pixels) = decode_png(&png_bytes);

    // A structural check, not an exact-color prediction: `image6.wmf`'s own
    // picture shape is stretched from this decoder's own (up to 512px)
    // internal raster onto whatever device quad the slide authors it at,
    // which resamples/blends colors at every polygon edge -- predicting an
    // exact post-resample RGB triple turned out to be the wrong tool (see
    // this test's own git history: an earlier version asserted two specific
    // decoded brush colors verbatim and failed, not because the decoder was
    // wrong, but because resampling had shifted them). What *is* robust:
    // [`crate::placeholder::metafile_placeholder`]'s hatch is built from
    // exactly two fixed colors (amber `[224,150,40]`, gray `[232,232,232]`)
    // -- any resampling of it, however blended, can only ever produce
    // colors that lie *on the straight line segment between those two
    // points* in RGB space (a convex combination of two colors is
    // collinear with them). Real multi-shape vector art (this file's own
    // ~90 solid-brush polygons across a wide, non-collinear palette --
    // grays, blues, ambers) is not confined to that one segment. Counting
    // distinct quantized colors far off that segment distinguishes "the
    // decoder painted real content" from "the hatch placeholder painted,
    // just resampled" without needing to predict any single exact value.
    let hatch_on = [224.0f32, 150.0, 40.0];
    let hatch_off = [232.0f32, 232.0, 232.0];
    let dist_from_hatch_segment = |rgb: [f32; 3]| -> f32 {
        let d: [f32; 3] = std::array::from_fn(|i| hatch_off[i] - hatch_on[i]);
        let len2: f32 = d.iter().map(|v| v * v).sum();
        let t = if len2 > 0.0 {
            let dot: f32 = (0..3).map(|i| (rgb[i] - hatch_on[i]) * d[i]).sum();
            (dot / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let closest: [f32; 3] = std::array::from_fn(|i| hatch_on[i] + t * d[i]);
        (0..3).map(|i| (rgb[i] - closest[i]).powi(2)).sum::<f32>().sqrt()
    };

    let mut seen = std::collections::HashSet::new();
    let mut off_segment_colors = 0usize;
    for i in (0..pixels.len()).step_by(4) {
        let px = [pixels[i], pixels[i + 1], pixels[i + 2]];
        if px == [255, 255, 255] {
            continue; // background, not the picture's own content
        }
        if seen.insert(px) {
            let rgb_f = [f32::from(px[0]), f32::from(px[1]), f32::from(px[2])];
            if dist_from_hatch_segment(rgb_f) > 30.0 {
                off_segment_colors += 1;
            }
        }
    }

    assert!(
        off_segment_colors >= 8,
        "slide28 must contain at least 8 distinct non-background colors that are NOT a \
         resampled blend of the hatch placeholder's own two fixed colors (amber/gray) -- \
         found only {off_segment_colors} among {} distinct non-background colors total, \
         suggesting the hatch placeholder (or nothing) painted instead of image6.wmf's \
         own real, richly multi-colored polygon fills",
        seen.len()
    );
}

/// Same fixture, determinism (LR-INV-2): three independent renders of the
/// same WMF-bearing slide must be byte-identical PNGs.
#[test]
fn real_world_poi_customgeo_slide28_wmf_render_is_byte_identical_across_three_runs() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_customGeo.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide28 = names
        .iter()
        .find(|n| n.ends_with("slide28.xml"))
        .expect("poi_customGeo.pptx has a slide28.xml part")
        .clone();

    let a = render_slide_png_with_theme(&bytes, &slide28, SCALE_FX_ONE).expect("render 1");
    let b = render_slide_png_with_theme(&bytes, &slide28, SCALE_FX_ONE).expect("render 2");
    let c = render_slide_png_with_theme(&bytes, &slide28, SCALE_FX_ONE).expect("render 3");
    assert_eq!(a, b, "render 1 vs 2 must be byte-identical");
    assert_eq!(b, c, "render 2 vs 3 must be byte-identical");
}

/// Real-fixture, real-pixel proof for the `a:br` forced-line-break fix
/// (ECMA-376 §21.1.2.2.1 `CT_TextLineBreak`). `Test_Examples/pptx/
/// poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide1's title
/// placeholder ("Rectangle 2", `p:ph type="ctrTitle"`, `<p:cNvPr
/// id="2051"/>`, hand-verified directly against the raw slide XML) authors
/// one paragraph as `<a:r>Math 260</a:r><a:br><a:rPr .../></a:br><a:r>
/// Foundations of Geometry</a:r>`. Real PowerPoint (hand-verified 16.0 COM
/// export) renders this as two lines, "Math 260" then "Foundations of
/// Geometry", right-aligned. Before this fix, Xenon's `ResolvedTextRun`
/// dropped which run was `a:br` entirely, so `build_glyph_runs` /
/// `wrap_multi_run_paragraph` silently concatenated all three runs into
/// one string with no space or break at all ("Math 260Foundations of
/// Geometry") and wrapped it wherever `greedy_fill_lines` happened to land
/// -- not at the authored break.
#[test]
fn geomlec1_title_a_br_paints_two_distinct_lines_not_one_merged_run() {
    let Some(bytes) =
        test_examples_pptx_or_skip("poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx")
    else {
        return;
    };
    let part_name = "/ppt/slides/slide1.xml";
    let title_id = ObjectId::derive_shape(part_name, 2051);

    let scene = resolve_slide_scene_with_theme(&bytes, part_name).expect("resolves");

    // Model/resolve layers: this paragraph must lift/resolve to exactly
    // the three runs the raw XML authors, in document order, with the
    // middle one correctly flagged as a hard break -- the
    // `ResolvedTextRun::is_line_break` plumbing this fix adds.
    let title_runs: Vec<_> = scene
        .text_runs
        .iter()
        .filter(|r| r.shape_id == title_id && r.paragraph_index == 0)
        .collect();
    assert_eq!(
        title_runs.len(),
        3,
        "title paragraph must resolve to exactly 3 runs (text/break/text): {title_runs:?}"
    );
    assert_eq!(title_runs[0].text, "Math 260");
    assert!(!title_runs[0].is_line_break);
    assert_eq!(title_runs[1].text, "");
    assert!(
        title_runs[1].is_line_break,
        "the middle run is the paragraph's own <a:br/>: {:?}",
        title_runs[1]
    );
    assert_eq!(title_runs[2].text, "Foundations of Geometry");
    assert!(!title_runs[2].is_line_break);

    let color = title_runs[0].color;
    assert_eq!(
        title_runs[2].color, color,
        "both text runs share one resolved color (same rPr chain, no \
         direct color authored on either) -- sanity check before using it \
         as a pixel signature below"
    );

    let shape = scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == title_id)
        .expect("title shape is part of the resolved scene");
    let (emu_min_x, emu_min_y, emu_max_x, emu_max_y) = shape.device_aabb();
    let px = |emu: i64| -> i64 { xenon_layout::math::emu_to_px_scaled(emu, SCALE_FX_ONE) };
    let (min_x, min_y, max_x, max_y) =
        (px(emu_min_x), px(emu_min_y), px(emu_max_x), px(emu_max_y));

    let png_bytes =
        render_slide_png_with_theme(&bytes, part_name, SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);

    // Row-by-row ink profile, restricted to the title shape's own resolved
    // box: a row "has ink" when at least 3 of its own pixels there are an
    // *exact* match for the run's own resolved (opaque) text color -- real,
    // not a fuzzy background-vs-text heuristic, because a full-coverage
    // glyph-interior pixel composites to precisely `src_rgb` at
    // `src_a == 255` (standard alpha-over), and this fixture's own
    // background is a busy scanned-manuscript photo that a fuzzy
    // "non-background" test would trip on constantly.
    let row_ink_count = |y: i64| -> u32 {
        if y < 0 || y >= i64::from(height) {
            return 0;
        }
        let mut count = 0u32;
        for x in min_x.max(0)..max_x.min(i64::from(width)) {
            let i = ((y as u32 * width + x as u32) * 4) as usize;
            let p = &pixels[i..i + 4];
            if p[0] == color.r && p[1] == color.g && p[2] == color.b && p[3] == color.a {
                count += 1;
            }
        }
        count
    };

    // Contiguous ink rows, merging across small (<=3px) internal gaps so
    // one text line's own descenders/crossbars (real per-row gaps inside a
    // single line of glyphs) don't fracture it into spurious extra bands --
    // only a real inter-line gap survives as a band boundary.
    let mut bands: Vec<(i64, i64)> = Vec::new();
    let mut gap = 0i64;
    for y in min_y..=max_y {
        if row_ink_count(y) >= 3 {
            match bands.last_mut() {
                Some(last) if gap <= 3 => last.1 = y,
                _ => bands.push((y, y)),
            }
            gap = 0;
        } else {
            gap += 1;
        }
    }

    assert_eq!(
        bands.len(),
        2,
        "the real rendered PNG must show exactly two distinct rows of this \
         run's own resolved text color inside the title shape's own box -- \
         one merged run (the pre-fix bug) collapses to a different band \
         count here (the width check below also independently catches a \
         wrong split point that happened to still land on 2 bands): \
         bands={bands:?} box=({min_x},{min_y})-({max_x},{max_y}) \
         color={color:?}"
    );
    let line_gap = bands[1].0 - bands[0].1;
    assert!(
        line_gap > 5,
        "the two lines must be separated by a real inter-line gap, not \
         merely adjacent glyph rows of one wrapped line: {line_gap}px \
         (bands={bands:?})"
    );

    // The split point itself: "Math 260" is a much shorter string than
    // "Foundations of Geometry", so the first line's own ink must be
    // meaningfully narrower than the second's -- this is what actually
    // rules out "wrapped into 2 lines, but at the wrong character" (a bug
    // that would also produce exactly 2 bands with a real gap between
    // them).
    let band_width = |y0: i64, y1: i64| -> i64 {
        let mut lo = i64::MAX;
        let mut hi = i64::MIN;
        for y in y0.max(0)..=y1.min(i64::from(height) - 1) {
            for x in min_x.max(0)..max_x.min(i64::from(width)) {
                let i = ((y as u32 * width + x as u32) * 4) as usize;
                let p = &pixels[i..i + 4];
                if p[0] == color.r && p[1] == color.g && p[2] == color.b && p[3] == color.a {
                    lo = lo.min(x);
                    hi = hi.max(x);
                }
            }
        }
        (hi - lo).max(0)
    };
    let width0 = band_width(bands[0].0, bands[0].1);
    let width1 = band_width(bands[1].0, bands[1].1);
    assert!(
        width1 > width0 * 3 / 2,
        "\"Foundations of Geometry\" (line 2, {width1}px) must be \
         meaningfully wider than \"Math 260\" (line 1, {width0}px) -- a \
         wrong split point would not reproduce this ratio"
    );
}

/// `Test_Examples/pptx/lo_sd_tdf125551.pptx` slide 1 carries four
/// SmartArt `p:graphicFrame`s, each with a real
/// `ppt/diagrams/drawingN.xml` `dsp:drawing` fallback. The second one
/// ("Diagram 5", `drawing2.xml`) builds every one of its six chevrons
/// with a direct `a:gradFill` under `dsp:spPr` -- no `a:solidFill` and no
/// `a:blipFill` anywhere, those three being mutually exclusive arms of
/// ECMA-376's `EG_FillProperties` choice group. Before `dsp:sp` gradient
/// support those shapes resolved **no fill at all** and the frame painted
/// bare white: sampling PowerPoint's own export of this slide at the
/// first chevron's center gives `(121, 165, 232)`, where Xenon gave
/// `(255, 255, 255)`.
///
/// This asserts the actual painted color, not merely that rendering does
/// not panic: the pixel must be genuine ink (not the white background)
/// and must be blue-dominant, matching this file's own theme `accent1`
/// (`4F81BD`) that both gradient stops reference through their
/// `a:tint`/`a:shade`/`a:satMod` transform chains.
#[test]
fn smartart_dsp_grad_fill_paints_the_chevrons_real_theme_blue_not_bare_white() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf125551.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);

    // "Diagram 5"'s own p:xfrm off (368758, 3503821) plus its first
    // dsp:sp's own frame-relative a:xfrm off (-181300, 182575) and ext
    // (1208666 x 846066) -- the center of that shape's box, converted
    // from EMU to device pixels against this slide's own 9144000x6858000
    // sldSz. Computed from the returned canvas size rather than hardcoded
    // so a scale change cannot silently move the sample off the shape.
    const SLD_CX_EMU: i64 = 9_144_000;
    const SLD_CY_EMU: i64 = 6_858_000;
    let center_x_emu = 368_758 - 181_300 + 1_208_666 / 2;
    let center_y_emu = 3_503_821 + 182_575 + 846_066 / 2;
    let x = (center_x_emu * i64::from(w) / SLD_CX_EMU) as u32;
    let y = (center_y_emu * i64::from(h) / SLD_CY_EMU) as u32;
    assert!(x < w && y < h, "sample point {x},{y} inside {w}x{h}");
    let i = ((y * w + x) * 4) as usize;
    let p = &pixels[i..i + 4];

    assert_ne!(
        [p[0], p[1], p[2]],
        [255u8, 255, 255],
        "the first chevron's center must be painted, not the bare white \
         slide background (the pre-fix behavior: a:gradFill was the only \
         fill authored and no gradient was resolved for a dsp:sp)"
    );
    assert!(
        p[2] > p[0] && p[2] > 128,
        "the gradient's stops both reference theme accent1 (4F81BD), so \
         the painted pixel must be blue-dominant -- got \
         ({}, {}, {})",
        p[0],
        p[1],
        p[2]
    );
}

/// The same fixture's "Diagram 5" (`ppt/diagrams/drawing2.xml`) authors
/// all six of its nodes as `<a:xfrm rot="5400000">` -- 90 degrees, about
/// the box center, exactly as an ordinary `p:sp`'s identical `a:xfrm`
/// would mean it. A `dsp:sp`'s rotation used to be dropped on the floor
/// (`rot_60kdeg: 0, flip_h: false, flip_v: false`, hardcoded), so its six
/// chevrons painted in the wrong orientation: the first one's own
/// unrotated `off`/`ext` box even starts at device x=19px, *outside* its
/// own frame, which begins at x=38px.
///
/// Both sample points below were checked against PowerPoint's own export
/// before being written down, and each is reachable under exactly one of
/// the two placements:
///
/// * the **rotated-only** point sits in the bottom strip the rotated
///   (tall) box covers but the unrotated (wide) box never reaches;
///   PowerPoint paints it solid blue there, `(69, 131, 207)`.
/// * the **unrotated-only** point sits to the *left* of the frame's own
///   left edge -- somewhere only the unrotated box's overhang could ever
///   have reached. PowerPoint leaves it white.
#[test]
fn smartart_dsp_xfrm_rot_places_the_chevron_rotated_not_axis_aligned() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf125551.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);

    const SLD_CX_EMU: i64 = 9_144_000;
    const SLD_CY_EMU: i64 = 6_858_000;
    let at = |x_emu: i64, y_emu: i64| -> [u8; 3] {
        let x = (x_emu * i64::from(w) / SLD_CX_EMU) as u32;
        let y = (y_emu * i64::from(h) / SLD_CY_EMU) as u32;
        assert!(x < w && y < h, "sample {x},{y} inside {w}x{h}");
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };

    // Frame off (368758, 3503821) + shape off (-181300, 182575), ext
    // (1208666 x 846066) -> center (791791, 4109429). Rotated 90 the box
    // spans y [3505096, 4713762]; unrotated it spans y [3686396,
    // 4532462] and x [187458, 1396124].
    let rotated_only = at(791_791, 4_600_000);
    assert_ne!(
        rotated_only,
        [255u8, 255, 255],
        "the rotated box's own bottom strip must be painted -- an \
         unrotated placement never reaches y=4600000 (its box ends at \
         4532462). PowerPoint paints (69, 131, 207) here"
    );
    assert!(
        rotated_only[2] > rotated_only[0],
        "and it must be the chevron's blue gradient, got {rotated_only:?}"
    );

    let unrotated_only = at(250_000, 4_109_429);
    assert_eq!(
        unrotated_only,
        [255u8, 255, 255],
        "x=250000 is left of the frame's own left edge (368758) -- only \
         the dropped-rotation placement, whose box overhung to x=187458, \
         ever painted here. PowerPoint leaves it white"
    );
}

/// The same fixture's "Diagram 5" builds its six nodes as
/// `<a:prstGeom prst="chevron"><a:avLst/></a:prstGeom>`. `chevron` was
/// absent from `xenon_core::shape_kind::preset_name_kind`'s table, so it
/// fell through to the `PathKind::Rect` bounding-box fallback and each
/// node painted as a solid blue *square* where PowerPoint draws an arrow
/// band with a notch cut into its back edge.
///
/// The discriminator is the notch: a point inside it is *interior to the
/// shape's bounding box* but *outside the shape itself*, so the old
/// rectangle fallback painted it and the real geometry must not. Both
/// points below were read off PowerPoint's own export first — it leaves
/// the notch point white (254,254,254, i.e. white plus faint edge AA)
/// and paints the body point (124,167,234).
///
/// These nodes are rotated 90 degrees, so the notch opens toward the top
/// of the screen; the sample points are given in slide EMU and converted
/// against the returned canvas so the test states device-independent
/// geometry.
#[test]
fn smartart_chevron_preset_cuts_its_notch_instead_of_painting_a_bounding_box() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf125551.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);

    const SLD_CX_EMU: i64 = 9_144_000;
    const SLD_CY_EMU: i64 = 6_858_000;
    let at = |x_emu: i64, y_emu: i64| -> [u8; 3] {
        let x = (x_emu * i64::from(w) / SLD_CX_EMU) as u32;
        let y = (y_emu * i64::from(h) / SLD_CY_EMU) as u32;
        assert!(x < w && y < h, "sample {x},{y} inside {w}x{h}");
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };

    // Horizontally centered on the first chevron, ~2/3 of the way up its
    // rotated box: inside the notch PowerPoint cuts, and inside the
    // bounding box the old fallback filled.
    let notch = at(781_050, 3_886_200);
    assert!(
        notch.iter().all(|&c| c >= 250),
        "the chevron's notch must be left unpainted -- the pre-fix \
         PathKind::Rect fallback filled this point solid blue. \
         PowerPoint leaves it white; got {notch:?}"
    );

    // Straight below it, past the notch apex: solidly inside the band, so
    // this must still be painted (a notch cut too deep, or a shape that
    // vanished entirely, would fail here rather than pass quietly).
    let body = at(781_050, 4_076_700);
    assert!(
        body[2] > body[0] && body[2] > 128,
        "below the notch apex the chevron's own blue gradient body must \
         still paint; PowerPoint gives (124,167,234), got {body:?}"
    );
}

/// `Test_Examples/pptx/lo_sd_tdf149588_transparentSolidFill.pptx` slide 1
/// draws seven freeforms inside a group, every one of them outlined with
/// a 12pt (`w="152400"`) line whose color is fully transparent
/// (`<a:alpha val="0"/>`). PowerPoint paints none of those outlines.
///
/// Six spell it as `a:solidFill` and already resolved correctly — the
/// alpha survives into `ResolvedColor::a` and the backend honors it. The
/// seventh ("Freeform 17") spells it as `a:gradFill`, which
/// `resolve_shape_line_color_full` deliberately resolves no color from;
/// its caller then substituted the implicit *opaque black*, so that one
/// shape painted a 16px pure-black rectangle (its custGeom falls back to
/// a bounding box) right across the middle of the slide — about 31,000
/// stray pixels, on a near-black background where it read as a subtle
/// but plainly wrong frame.
///
/// The sample points are on that former outline's top, left and bottom
/// edges. PowerPoint gives the slide background (13,13,13) at all three.
#[test]
fn fully_transparent_grad_fill_line_paints_nothing_not_implicit_black() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf149588_transparentSolidFill.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);

    const SLD_CX_EMU: i64 = 12_192_000;
    const SLD_CY_EMU: i64 = 6_858_000;
    let at = |x_emu: i64, y_emu: i64| -> [u8; 3] {
        let x = (x_emu * i64::from(w) / SLD_CX_EMU) as u32;
        let y = (y_emu * i64::from(h) / SLD_CY_EMU) as u32;
        assert!(x < w && y < h, "sample {x},{y} inside {w}x{h}");
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };

    // "Freeform 17" resolves to device box (278,267)..(991,546); a 12pt
    // stroke centered on that outline covers these three points.
    for (label, x_emu, y_emu) in [
        ("top edge", 5_715_000_i64, 2_571_750_i64),
        ("left edge", 2_590_800, 3_810_000),
        ("bottom edge", 5_715_000, 5_219_700),
    ] {
        let px = at(x_emu, y_emu);
        assert!(
            px.iter().all(|&c| c < 40),
            "{label}: a fully transparent a:gradFill line must paint \
             nothing, leaving the slide's own near-black background \
             (PowerPoint gives (13,13,13)); got {px:?}"
        );
        assert!(
            px.iter().any(|&c| c > 5),
            "{label}: and it must be the real background, not the \
             opaque black (0,0,0) the implicit-line fallback used to \
             paint here; got {px:?}"
        );
    }
}

/// `Test_Examples/pptx/lo_sd_control_background_color.pptx` slide 1's
/// entire visible content is 26 ActiveX checkbox controls. Its
/// `p:spTree` is 214 bytes and holds **no shapes at all** -- every
/// control lives in `p:cSld/p:controls`, a *sibling* of `p:spTree`, each
/// wrapped in `mc:AlternateContent` whose `mc:Fallback` carries the
/// paintable `p:pic` preview. Nothing on that path reaches the lift's
/// `ShapeTree`, so none of it was reachable by any resolver in this
/// crate.
///
/// This asserts the previews are now **found and placed** from the real
/// file: 26 of them, each with the geometry its own `a:xfrm` authors.
///
/// Deliberately asserted at the resolver, not in pixels: these previews
/// are WMFs using records `xenon_raster::wmf` does not implement yet
/// (`META_EXTTEXTOUT`, `META_CREATEFONTINDIRECT`, `META_PATBLT`, ...), and
/// `resolve_slide_control_fallback_pictures` deliberately drops a preview
/// it cannot decode rather than substituting MEDIA-REQ-3's hatch (that
/// function's own doc comment has the measured reason). So today these
/// controls are located correctly and paint nothing; a pixel assertion
/// would be asserting the WMF decoder's current limits, not this lift.
#[test]
fn activex_control_fallback_previews_are_found_and_placed_from_p_controls() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_control_background_color.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let part_name = &names[0];
    let xml_limits = XmlLimits::default();

    // The slide's own `p:spTree` really is shape-free -- the premise of
    // the whole ticket, asserted rather than assumed.
    let tree = lift_part_tree(&bytes, part_name);
    assert!(
        tree.shapes.is_empty(),
        "this slide's p:spTree authors no shapes at all; every control          lives in p:cSld/p:controls"
    );

    let part = package.part(part_name).expect("part exists");
    let xml = part.xml(&xml_limits).expect("valid xml");
    let mut diags = Vec::new();
    let lifted = lift_part(xml, part_name, &mut diags)
        .expect("lifts without an internal-invariant error")
        .expect("shape-bearing part");

    let controls = xenon_core::image::resolve_slide_control_fallback_pictures(
        &lifted.csld_unknown,
        &package,
        part_name,
        &xml_limits,
    );
    assert_eq!(
        controls.len(),
        26,
        "all 26 mc:Fallback p:pic previews must resolve"
    );

    // The first control's own authored geometry, verbatim from the file.
    assert_eq!(controls[0].off_emu, (1_033_464, 1_192_213));
    assert_eq!(controls[0].ext_emu, (1_935_024, 517_317));
    // Every one must carry real bytes and a real, non-degenerate box.
    for (i, c) in controls.iter().enumerate() {
        assert!(!c.bytes.is_empty(), "control {i} resolved empty bytes");
        assert!(
            c.ext_emu.0 > 0 && c.ext_emu.1 > 0,
            "control {i} has a degenerate box {:?}",
            c.ext_emu
        );
    }
    // Distinct controls must get distinct ids (each fallback p:pic
    // carries its own p:cNvPr id, so these are real B.4 keys).
    let mut ids: Vec<_> = controls.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 26, "each control must key to its own ObjectId");
}

// ---------------------------------------------------------------------
// `a:objectDefaults/a:spDef`'s own `a:spPr` direct-fill precedence
// (SPEC-04 LR-A1 step 4, LR-REQ-21) -- the real fixture the
// `object_defaults_sp_def_has_any_direct_fill` guard in
// `xenon_core::theme` was root-caused against.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/poi_bug64693.pptx` slide1's "Content Placeholder 2"
/// (`p:cNvPr id="8"`) is, despite its name, a **genuinely
/// non-placeholder** text box: `<p:cNvSpPr txBox="1">` with an empty
/// `<p:nvPr/>` (no `p:ph` child at all), a `p:spPr` carrying only
/// `a:xfrm` (`a:off` 736258,2026606 / `a:ext` 10733557,4690459) plus
/// `a:prstGeom prst="rect"`, and **no `p:style` element whatsoever**. So
/// it resolves no fill from its own direct properties and no fill from a
/// style ref, is not a placeholder, and therefore reaches LR-A1 step 4 --
/// the theme's own `a:objectDefaults`.
///
/// That slide's chain is `slide1 -> slideLayout5 -> slideMaster3 ->
/// theme3.xml` (layout5's own rels name slideMaster3, *not* the package's
/// first master), and theme3's `a:objectDefaults/a:spDef` authors
/// `<a:spPr><a:noFill/><a:ln><a:noFill/></a:ln></a:spPr>` alongside a
/// boilerplate `<a:style><a:fillRef idx="1"><a:schemeClr val="accent1"/>
/// </a:fillRef>...</a:style>`, with that theme's `accent1` = `E9002F`.
///
/// Under ECMA precedence the `a:spPr/a:noFill` is the authored default
/// and the sibling `a:fillRef` is inert. Pre-fix Xenon read the
/// `a:fillRef` anyway and painted a solid `E9002F` rectangle across most
/// of the slide (measured against this engine's own render: 546420 px of
/// exactly `(233,0,47)`, bounding box matching that shape's authored
/// `a:off`/`a:ext` to within 0.3 px). Real PowerPoint leaves the shape
/// fully transparent -- its own export is `(255,255,255)` at every one of
/// the three interior sample points below, each chosen to sit inside the
/// shape's rect but clear of the CJK text above and of the OLE package
/// icon at `a:off` 5640388,3032125.
#[test]
fn real_world_poi_bug64693_sp_def_no_fill_beats_its_inert_accent1_fill_ref() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_bug64693.pptx") else {
        return;
    };
    let names = slide_part_names(&open_package(&bytes));
    assert_eq!(names.len(), 1, "poi_bug64693.pptx has one slide");
    let slide1 = &names[0];

    // theme3's own accent1, the color the inert `a:fillRef idx="1"` would
    // resolve to if the `a:noFill` guard were missing.
    let accent1 = (0xE9u8, 0x00u8, 0x2Fu8);

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    assert!(
        with_fills
            .fills
            .iter()
            .all(|(_, c)| (c.r, c.g, c.b) != accent1),
        "no shape on this slide may resolve theme3's accent1 (E9002F) as a \
         fill -- the objectDefaults spDef authors a:noFill; got {:?}",
        with_fills.fills
    );

    let png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!(h, 720, "16:9 deck renders 720 rows at scale 1.0");
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // EMU -> pixel, using this render's own width so the assertion does
    // not hard-code a canvas size.
    let at_emu = |ex: i64, ey: i64| -> [u8; 4] {
        let x = (ex * i64::from(w) / 12_192_000) as u32;
        let y = (ey * i64::from(h) / 6_858_000) as u32;
        px(x, y)
    };

    let red = [accent1.0, accent1.1, accent1.2, 0xFF];
    let white = [255u8, 255, 255, 255];
    for (label, ex, ey) in [
        ("right-low", 9_000_000i64, 6_000_000i64),
        ("left-low", 1_500_000, 6_300_000),
        ("mid-right", 9_500_000, 4_000_000),
    ] {
        let got = at_emu(ex, ey);
        assert_ne!(
            got, red,
            "{label}: interior of the txBox shape must not be painted \
             theme3's accent1 -- that is the exact regression this guard fixes"
        );
        assert_eq!(
            got, white,
            "{label}: real PowerPoint's own export is (255,255,255) here \
             -- the shape is fully transparent over the white slide"
        );
    }
}

/// The fixture that disproved the whole render-time reading of
/// `a:objectDefaults`. `Test_Examples/pptx/oxpt_PB001-Input2.pptx` slide1
/// holds "Rectangle 43" (`p:cNvPr id="44"`), the bar behind the heading
/// "Some of our top asset managers include":
///
/// ```xml
/// <p:sp><p:nvSpPr><p:cNvPr id="44" name="Rectangle 43"/>
///   <p:cNvSpPr/><p:nvPr/></p:nvSpPr>      <!-- no @txBox, no p:ph -->
///   <p:spPr><a:xfrm><a:off x="5105493" y="1205817"/>
///                   <a:ext cx="4430712" cy="307777"/></a:xfrm>
///          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
/// ```
///
/// That is the *textbook* LR-A1 step 4 case and the one this engine's
/// `a:objectDefaults` tier was built for: an ordinary non-placeholder,
/// non-text-box autoshape whose own `p:spPr` authors no fill element of
/// any kind and which carries no `p:style` either. Its chain is
/// `slide1 -> slideLayout20 -> slideMaster1 -> theme1.xml`, and that
/// theme authors `<a:objectDefaults><a:spDef><a:spPr bwMode="auto">
/// <a:solidFill><a:schemeClr val="bg2"/></a:solidFill>`, which through
/// that master's own `<p:clrMap ... bg2="lt2" .../>` lands on
/// `theme1`'s `<a:lt2><a:srgbClr val="00AEEF"/>` -- cyan.
///
/// **Real PowerPoint paints nothing there.** Measured against the COM
/// export (both 1040x720, the deck's own A4 `p:sldSz`
/// `cx="9906000" cy="6858000"` at 96 DPI): inside that shape's own rect
/// the export is 10272 px of `(255,255,255)` and **zero** px of
/// `(0,174,239)`, while pre-fix this engine painted 10204 px of exactly
/// `(0,174,239)` there (13308 across the whole slide, against the
/// export's 77, all of which belong to other content). Removing just
/// that one `<a:solidFill>` from a copy of the deck's own `theme1.xml`
/// and re-rendering turned the bar white and dropped the slide's blur
/// metric from 7.802 to 5.702 and raised SSIM from 0.8361 to 0.8466 --
/// so the cyan is sourced from this tier and nothing else.
///
/// This is the fourth real-file catch in a row pointing the same way
/// (`lo_sd_tdf89927` and `lo_sd_tdf106638`'s placeholders, and
/// `poi_bug65228`'s `a:txDef`-vs-`a:spDef` footer), and the first to hit
/// the tier's own designed case with no narrowing left to apply:
/// `a:objectDefaults` is **authoring-time** formatting that PowerPoint
/// bakes into a shape's own `p:spPr`/`p:style` when the shape is
/// inserted, not an inheritance tier any consumer re-applies at render
/// time. See `xenon_core::theme::collect_fills_with_chain`'s own doc
/// comment for the full account.
#[test]
fn real_world_oxpt_pb001_input2_a_plain_rect_never_takes_the_themes_object_defaults_fill() {
    let Some(bytes) = test_examples_pptx_or_skip("oxpt_PB001-Input2.pptx") else {
        return;
    };
    let names = slide_part_names(&open_package(&bytes));
    let slide1 = &names[0];

    let png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // EMU -> pixel through this render's own canvas, so the assertion
    // does not hard-code a scale. This deck's `p:sldSz` is A4
    // (9906000 x 6858000 EMU), which is 1040x720 px at 96 DPI.
    let at_emu = |ex: i64, ey: i64| -> [u8; 4] {
        let x = (ex * i64::from(w) / 9_906_000) as u32;
        let y = (ey * i64::from(h) / 6_858_000) as u32;
        px(x, y)
    };

    // theme1's lt2, which `bg2` maps to -- the exact cyan the
    // objectDefaults tier used to paint here.
    let cyan = [0x00u8, 0xAEu8, 0xEFu8, 0xFFu8];
    // Three interior samples inside "Rectangle 43"'s own rect
    // (off 5105493,1205817 / ext 4430712,307777), each kept clear of the
    // heading glyphs that start at the box's left inset.
    for (label, ex, ey) in [
        ("right-of-text", 9_400_000i64, 1_360_000i64),
        ("top-right", 9_300_000, 1_250_000),
        ("bottom-right", 9_450_000, 1_480_000),
    ] {
        let got = at_emu(ex, ey);
        assert_ne!(
            got, cyan,
            "{label}: Rectangle 43 is a plain fill-less autoshape; the theme's \
             own a:objectDefaults/a:spDef must not paint it -- that is the \
             regression this test pins"
        );
        assert_eq!(
            got, [255u8, 255, 255, 255],
            "{label}: real PowerPoint's own export is (255,255,255) across \
             this shape's interior -- it is genuinely unfilled"
        );
    }

    // And the bar as a whole: PowerPoint paints 77 exactly-(0,174,239) px
    // on this slide, none of them inside Rectangle 43; pre-fix this
    // engine painted 13308. Bound well under that block so a return of
    // the fill cannot hide, while leaving room for the slide's own
    // genuinely cyan content.
    let mut cyan_px = 0u32;
    for y in 0..h {
        for x in 0..w {
            if px(x, y) == cyan {
                cyan_px += 1;
            }
        }
    }
    assert!(
        cyan_px < 1_000,
        "pre-fix this slide carried a 10204-px solid (0,174,239) objectDefaults \
         bar (13308 px of that color slide-wide, against the PowerPoint \
         export's 77) -- got {cyan_px}"
    );
}

// ---------------------------------------------------------------------
// `a:pPr/a:defRPr` -- ECMA-376 §21.1.2.2.5's paragraph-level default run
// properties, the tier `xenon_core::text`'s own module header long
// recorded as an accepted narrowing.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/poi_bug63290.pptx` slide1 is the minimal deck that
/// makes that gap visible. Its one shape ("Textfeld 1", a non-placeholder
/// `<p:cNvSpPr txBox="1"/>` with no `p:style` at all) holds one paragraph:
///
/// ```xml
/// <a:pPr><a:defRPr lang="de-DE" sz="4000" ...>
///          <a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>
///        </a:defRPr></a:pPr>
/// <a:r><a:t>DefaultRunProperties </a:t></a:r>          <!-- NO a:rPr -->
/// <a:r><a:rPr lang="de-DE" sz="4000" ...>
///        <a:solidFill><a:srgbClr val="00FF00"/></a:solidFill>
///      </a:rPr><a:t>ExplicitRunProperties</a:t></a:r>
/// ```
///
/// The first run carries **no `a:rPr` whatsoever**, so both its size and
/// its color must come from the paragraph's own `a:defRPr`: 40pt red.
///
/// **Measured pre-fix** (this engine's own render vs the real PowerPoint
/// export, both 1280x720): Xenon painted **zero** red pixels where
/// PowerPoint paints 3963; the first run rendered in black at the 18pt
/// engine default, only 20 px tall (`y 335..354`) against PowerPoint's
/// 45 px (`y 342..386`); and because that run was too narrow, the second
/// run's own green glyphs started at `x 385` instead of PowerPoint's
/// `x 648` -- a ~263 px placement error that was a *consequence* of the
/// size bug, not an independent geometry fault. Hence the metric shape
/// this fixture showed: SSIM 0.956 (the slide is mostly white) yet
/// coverage 4.33% and spurious 93.57%.
#[test]
fn real_world_poi_bug63290_para_def_rpr_sizes_and_colors_a_run_with_no_rpr() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_bug63290.pptx") else {
        return;
    };
    let names = slide_part_names(&open_package(&bytes));
    assert_eq!(names.len(), 1, "poi_bug63290.pptx has one slide");
    let slide1 = &names[0];

    let png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (1280, 720));

    // Bounding box + count of every pixel within `tol` of `target`.
    let ink = |target: [u8; 3], tol: i32| -> Option<(u32, u32, u32, u32, u32)> {
        let (mut min_x, mut min_y, mut max_x, mut max_y, mut n) = (u32::MAX, u32::MAX, 0, 0, 0);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let d = (0..3)
                    .map(|c| (i32::from(pixels[i + c]) - i32::from(target[c])).abs())
                    .max()
                    .unwrap_or(i32::MAX);
                if d <= tol {
                    n += 1;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        (n > 0).then_some((min_x, min_y, max_x, max_y, n))
    };

    let (rx0, ry0, rx1, ry1, rn) =
        ink([0xFF, 0x00, 0x00], 60).expect("the a:rPr-less run must paint RED ink -- pre-fix there was none at all");
    let (gx0, gy0, gx1, gy1, _gn) =
        ink([0x00, 0xFF, 0x00], 60).expect("the explicit run must paint GREEN ink");

    // 1. Real red ink, in PowerPoint's own quantity (it paints 3963 px).
    assert!(
        rn > 2500,
        "expected a full 40pt word of red ink, got only {rn} px"
    );
    // 2. Same size as the green run: PowerPoint puts BOTH glyph bands at
    //    y 342..386. Equal band height is what actually proves the
    //    `a:defRPr@sz` tier resolved 40pt rather than the 18pt default
    //    (which rendered only ~20 px tall).
    let red_hgt = ry1 - ry0;
    let green_hgt = gy1 - gy0;
    assert!(
        red_hgt.abs_diff(green_hgt) <= 4,
        "the a:defRPr run (band height {red_hgt}) must render the same 40pt \
         size as the explicit run (band height {green_hgt}) -- a 2x gap here \
         is the pre-fix 18pt-vs-40pt bug"
    );
    assert!(
        red_hgt >= 35,
        "40pt glyphs occupy ~45 rows at this scale; {red_hgt} means the size \
         tier did not resolve"
    );
    // 3. Reading order and placement: red starts left of green, and green
    //    now begins near PowerPoint's own x 648 rather than the pre-fix
    //    x 385 the undersized first run caused.
    assert!(rx0 < gx0, "red run precedes green run");
    assert!(
        rx0.abs_diff(169) <= 25,
        "red ink should start near PowerPoint's own x=169, got {rx0}"
    );
    assert!(
        gx0.abs_diff(648) <= 30,
        "green ink should start near PowerPoint's own x=648, got {gx0} \
         (pre-fix it started at 385 because the first run was undersized)"
    );
    let _ = (rx1, gx1);
}

// ---------------------------------------------------------------------
// ECMA `CT_ObjectStyleDefaults` category split: a:txDef governs TEXT
// BOXES, a:spDef governs shapes.
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/poi_bug65228.pptx`'s `slideMaster1.xml` holds
/// "TextBox 24" (`p:cNvPr id="8"`) -- the copyright footer, a
/// `<p:cNvSpPr txBox="1"/>` whose `p:spPr` carries only `a:xfrm`,
/// `a:prstGeom` and an `a:ln`: **no fill element and no `p:style`**. It
/// therefore resolves nothing from its own direct properties, nothing
/// from a style ref, is not a placeholder, and reaches LR-A1 step 4.
///
/// That deck's theme authors BOTH categories:
/// `<a:spDef><a:spPr><a:solidFill><a:srgbClr val="000000"/>` and
/// `<a:txDef><a:spPr><a:noFill/>`. ECMA-376 §20.1.6.7 gives `a:txDef` to
/// text boxes; reading `a:spDef` for this shape painted a solid black
/// band.
///
/// **Measured pre-fix**: 20335 near-black pixels in one band spanning
/// `x 1442..2400, y 1369..1395`, whose EMU box back-converts to
/// `off(13733929, 13044251) ext(9126071, 246221)` -- that shape's own
/// authored `a:xfrm`, to the pixel. The real PowerPoint export shows
/// plain white there with (64,64,64) text.
///
/// **Post-fix, measured honestly**: 1925 near-black px remain in that
/// same box and the box is 66.5% white (it was ~0% white). The fill is
/// gone; what remains is the footer's own GLYPHS, which this engine
/// still renders pure black while PowerPoint renders them (64,64,64).
/// That residual is a separate run-color bug on master-inherited text
/// and is deliberately not covered here -- an initial version of this
/// test asserted "zero black on the slide" and failed for exactly that
/// reason, which is how the distinction was found.
#[test]
fn real_world_poi_bug65228_tx_def_leaves_the_master_text_box_footer_unfilled() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_bug65228.pptx") else {
        return;
    };
    let names = slide_part_names(&open_package(&bytes));
    assert_eq!(names.len(), 1, "poi_bug65228.pptx has one slide");
    let slide1 = &names[0];

    let png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);

    // The footer box, in pixels (its EMU a:xfrm back-converts here
    // exactly -- see this test's own doc comment).
    let (fx0, fy0, fx1, fy1) = (1442u32, 1369u32, 2400u32, 1395u32);
    let mut white = 0u32;
    let mut black = 0u32;
    let mut total = 0u32;
    for y in fy0..=fy1 {
        for x in fx0..=fx1 {
            let i = ((y * w + x) * 4) as usize;
            let (r, g, b) = (pixels[i], pixels[i + 1], pixels[i + 2]);
            total += 1;
            if r >= 245 && g >= 245 && b >= 245 {
                white += 1;
            }
            if r <= 30 && g <= 30 && b <= 30 {
                black += 1;
            }
        }
    }

    // THE FIX: the box is no longer FILLED. Pre-fix it was a solid
    // `a:spDef` black rectangle -- 20335 near-black px, essentially zero
    // white. Post-fix the slide background shows through and only the
    // footer's own glyphs remain dark.
    assert!(
        white * 2 > total,
        "the master's own txBox=\"1\" footer must take a:txDef (a:noFill),          leaving the slide background visible through it -- got only          {white}/{total} white px, which means it is still being filled"
    );
    assert!(
        black < 4_000,
        "pre-fix this box was 20335 near-black px of solid a:spDef fill;          only the footer's own glyphs may remain dark -- got {black}"
    );

    // DISCLOSED, NOT ASSERTED FIXED: real PowerPoint paints *zero* black
    // pixels anywhere on this slide (independently measured: 0 black,
    // 3558218 white) because its footer text is (64,64,64) dark grey.
    // This engine still renders that master-inherited run pure black, so
    // ~1925 px here remain darker than PowerPoint's. That is a separate,
    // still-open run-COLOR bug on master-inherited text -- unrelated to
    // the fill category this test covers, and deliberately not asserted
    // away here. The bound above is set to catch a regression of the
    // *fill* (a 20335-px block), not to bless the glyph color.

    // And the shape category must still work: this same deck's own
    // "Marz 2021..." homePlate carries a direct `a:solidFill` 7300BF,
    // which must still paint (proving the txDef split did not simply
    // disable the objectDefaults tier or the fill path generally).
    let mut purple = 0u32;
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if pixels[i].abs_diff(0x73) <= 12
                && pixels[i + 1] <= 12
                && pixels[i + 2].abs_diff(0xBF) <= 12
            {
                purple += 1;
            }
        }
    }
    assert!(
        purple > 50_000,
        "the slide's own directly-filled purple shape must still paint          (got {purple} px)"
    );
}

/// App K B.9's own driving fixture. `Test_Examples/pptx/lo_sd_cshapes.pptx`
/// slide 1 is a gallery of **186 shapes, every one an `a:custGeom`** with
/// zero `a:prstGeom` — LibreOffice's export of the preset catalogue,
/// written out longhand with each preset's `a:gdLst` intact and its
/// `a:pt` coordinates naming guides (`x="l"`, `y="x1"`) instead of
/// carrying numbers.
///
/// Before the guide evaluator only **12** of those resolved (the handful
/// with purely literal coordinates, a declared `<a:path w= h=>` box, one
/// sub-path and no curves); every other shape fell back to
/// `PathKind::Rect` and painted a plain square.
///
/// The count started at 72, when only straight-line freeforms with
/// literal coordinates resolved, and has been ratcheted up by one
/// capability at a time: multi-`<a:path>` support, Bezier flattening,
/// then `a:arcTo` with the `at2` guide op and the `wd32` built-in it
/// needed, then the nonzero-winding fill that lets a hole stay a hole.
///
/// Asserting the number rather than a floor is the point: this file *is*
/// `presetShapeDefinitions.xml` exported as custom geometry, so it is
/// the closest thing to a complete `custGeom` conformance corpus this
/// repo has. A drop means a capability regressed; an unexplained rise
/// means shapes are resolving for reasons nobody has looked at, which on
/// this code path means an outline that is *drawn* rather than an honest
/// bounding box — worth failing over in both directions.
#[test]
fn b9_guide_evaluator_resolves_the_predicted_custom_polygons_on_cshapes() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_cshapes.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let tree = lift_part_tree(&bytes, &names[0]);

    let (kinds, custom_paths) = xenon_core::shape_kind::slide_path_kinds(&tree);
    let polygons = kinds
        .iter()
        .filter(|(_, k)| matches!(k, xenon_raster::scene::PathKind::CustomPolygon { .. }))
        .count();
    assert_eq!(
        polygons, 181,
        "181 of this file's 186 `a:custGeom` shapes resolve to a real \
         outline. PowerPoint draws all 186, so 186 is the target and 5 is \
         the remaining shortfall -- named exactly below, because a \
         ratchet whose gap is unattributed stops being evidence.\n\
         \n\
         171 -> 181 is the out-of-line vertex storage: the vertices moved \
         from a fixed inline array in `PathKind` to an `ObjectId`-keyed \
         `CustomPath` side table, so no shape is refused for being too \
         complex any more.\n\
         \n\
         **The previous comment here mis-attributed the gap, and the \
         correction is worth keeping.** It claimed all 15 unresolved \
         shapes were bounded by the two declared capacities `and by \
         nothing else`, inferring that from raising the caps to 255/60 \
         (which took the count to 178). Removing the bound entirely \
         resolves only 10 of the 15, not all 15: the cap was never what \
         held the other 5 back. Raising a cap cannot distinguish `needs \
         more room` from `fails for another reason at any size`, so the \
         inference was not available from that experiment.\n\
         \n\
         The 5 that remain are ALL `a:arcTo` resolution failures, in two \
         groups, and none of them involve the vertex budget:\n\
         * `round2SameRect` and `round2DiagRect` author `adj2 = 0`, which \
           drives their corner radius guide to 0, so `<a:arcTo wR=0 \
           hR=0>`. A zero-radius arc is simply an unrounded corner -- it \
           contributes no vertices and the path continues -- but \
           `cust_geom_path` treats an empty arc as a degenerate shape and \
           rejects the WHOLE path rather than the single op.\n\
         * `circularArrow`, `leftCircularArrow` and \
           `leftRightCircularArrow` take their radii from the `rw1`/`rh1`/\
           `rw2`/`rh2` guide chain, which does not resolve, so the same \
           whole-shape rejection fires.\n\
         \n\
         Both are `a:arcTo` defects, not storage defects, and both are \
         out of scope for the side-table change that produced 181.\n\
         \n\
         Getting here from the previous 110 was: `a:arcTo` (the largest  \
         block), the `at2` guide op, the `wd32` built-in, routing a \
         multi-contour filled sub-path through the nonzero-winding fill \
         so a hole stays a hole, and treating a stroked single `moveTo` \
         + `lnTo` path as the line segment it is rather than a \
         degenerate fill."
    );

    // Every resolved polygon must be a real polygon: every contour within
    // the caps, the contour table consistent with the point list, and
    // never the degenerate all-zero vertex list an unresolved guide would
    // produce.
    for (_, k) in &kinds {
        let (Some(pts), Some(contours)) = (
            k.custom_polygon_local_points(&custom_paths),
            k.custom_polygon_contours(&custom_paths),
        ) else {
            continue;
        };
        let (n, n_contours) = (pts.len(), contours.len());
        assert!(
            n_contours >= 1,
            "a resolved polygon has at least one contour"
        );
        let total: usize = contours
            .iter()
            .map(|c| c.span())
            .sum();
        assert_eq!(
            total, n,
            "the contour table must exactly partition the point list -- a \
             mismatch means a contour slice would read another's vertices"
        );
        for c in contours.iter() {
            assert!(
                c.len >= 2,
                "a contour with {} vertices paints nothing and must have \
                 been dropped by the producer",
                c.len
            );
        }
        // Stored fractions are all-zero exactly when every local point is
        // the frame's own (-1, -1) corner; that is what a guide list
        // resolving to nothing would produce.
        assert!(
            pts[..n].iter().any(|&(x, y)| x != -1.0 || y != -1.0),
            "every vertex collapsed onto one corner -- guides silently \
             resolved to nothing, and the evaluator must fail the shape \
             instead of emitting a degenerate outline"
        );
    }
}

/// `p:cNvPr@hidden` — ECMA-376's "specifies whether this DrawingML
/// object shall be displayed". `Test_Examples/pptx/
/// lo_sd_hidden_group_shape.pptx` is 1159 bytes of slide: a single
/// `<p:grpSp>` carrying `<p:cNvPr name="HiddenGroup" hidden="1"/>`
/// around one red rectangle. PowerPoint renders a **blank slide**; this
/// engine painted the rectangle, displaying content the author
/// explicitly hid.
///
/// That is a **correctness** bug, not a fidelity gap, and it is worth
/// knowing how it hid for so long: ground truth is blank, so both ink
/// masks were degenerate and the fidelity composite scored it 1.35 —
/// rank 65 of 93, among the *best* fixtures in the group — until that
/// score gained a `blur_abs` term, whereupon it surfaced at rank 34.
///
/// Asserted on pixels rather than on the id list, because the id list
/// being right while something still paints is exactly the failure this
/// needs to exclude.
#[test]
fn cnvpr_hidden_suppresses_a_hidden_group_and_everything_inside_it() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_hidden_group_shape.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let tree = lift_part_tree(&bytes, &names[0]);

    // Both objects are hidden: the group by its own attribute, the
    // rectangle by inheritance from it.
    let hidden = xenon_core::shape_kind::slide_hidden_ids(&tree);
    assert_eq!(
        hidden.len(),
        2,
        "the HiddenGroup and the Rectangle inside it -- a flat filter \
         that missed the descendant would report 1"
    );

    let png = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, px) = decode_png(&png);
    assert!(w > 0 && h > 0);

    // The slide must be uniformly its own background: no rectangle, and
    // in particular nothing red (the hidden shape's own fill).
    let first = (px[0], px[1], px[2]);
    let mut reddish = 0usize;
    let mut differing = 0usize;
    for p in px.chunks_exact(4) {
        let (r, g, b) = (p[0], p[1], p[2]);
        if (r, g, b) != first {
            differing += 1;
        }
        if r > 128 && g < 100 && b < 100 {
            reddish += 1;
        }
    }
    assert_eq!(
        reddish, 0,
        "a shape marked hidden=\"1\" must paint nothing; {reddish} red \
         pixels means the hidden rectangle was still drawn"
    );
    assert_eq!(
        differing, 0,
        "PowerPoint renders this slide blank, so every pixel must be the \
         same background colour"
    );
}

/// `a:tr@h` is a MINIMUM row height, and a table stretches to fill its
/// own `p:graphicFrame`. `Test_Examples/pptx/
/// lo_sd_tdf144092-emptyShapeTextProps.pptx` authors two rows of
/// `h="370840"` (741680 EMU total) inside a frame of `cy="1925320"`, and
/// PowerPoint renders the table filling that frame with the surplus in
/// the LAST row -- measured 37px and 161px against a 202px frame. This
/// engine laid both rows out at their authored height and drew a table
/// less than half the height it should be.
///
/// The measured evidence for the distribution rule (and for why it is
/// neither proportional, nor an even split, nor authored-only) is in
/// `docs/PROGRESS.md`, from `poi_table_test2.pptx`.
///
/// Asserted on the painted body-row band rather than on row_y arithmetic,
/// because the arithmetic being right while nothing reaches the canvas is
/// exactly the failure to exclude.
#[test]
fn a_table_stretches_to_fill_its_graphic_frame_with_the_surplus_in_the_last_row() {
    let Some(bytes) =
        test_examples_pptx_or_skip("lo_sd_tdf144092-emptyShapeTextProps.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let png = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, px) = decode_png(&png);
    assert!(w >= 640 && h >= 480);

    // The body row's own fill, sampled down a column well inside the
    // table's first grid column.
    let x = (w / 3) as usize;
    let at = |y: usize| {
        let i = (y * w as usize + x) * 4;
        (px[i], px[i + 1], px[i + 2])
    };
    let body_rows = (0..h as usize)
        .filter(|&y| {
            let (r, g, b) = at(y);
            // the light-blue body fill, distinct from the darker header
            (200..=225).contains(&r) && (205..=230).contains(&g) && b > 225
        })
        .count();

    // Authored height is 370840 EMU; the frame is 1925320 EMU, so the last
    // row must be ~4x its authored height, not equal to it.
    let authored_px = 370_840_f64 * f64::from(h) / 6_858_000.0;
    assert!(
        f64::from(u32::try_from(body_rows).expect("fits")) > authored_px * 2.5,
        "the last row must absorb the frame's surplus: measured {body_rows}px          of body fill against an authored {authored_px:.0}px -- a row still          at its authored height means the table never stretched"
    );
}

/// Table grid lines take their colour from the table style's own
/// `a:tcBdr`, not from a hardcoded black.
///
/// `lo_sd_tdf144092-emptyShapeTextProps.pptx` uses "Medium Style 2 -
/// Accent 1", whose `a:wholeTbl/a:tcStyle/a:tcBdr` authors all six edges
/// as `<a:ln w="12700"><a:solidFill><a:schemeClr val="lt1"/>` -- a 1pt
/// WHITE rule. PowerPoint accordingly renders a white gap between the
/// two rows; this engine drew a black line there, which was the entire
/// residual left by the row-height fix (1.75% spurious, SSIM 0.9648).
///
/// Asserted as "no dark pixels anywhere strictly between the two row
/// fills", which is what a black rule would produce and a white one
/// cannot.
#[test]
fn table_grid_lines_take_their_colour_from_the_table_style_not_black() {
    let Some(bytes) =
        test_examples_pptx_or_skip("lo_sd_tdf144092-emptyShapeTextProps.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let png = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (w, h, px) = decode_png(&png);

    let x = (w / 3) as usize;
    let at = |y: usize| {
        let i = (y * w as usize + x) * 4;
        (px[i], px[i + 1], px[i + 2])
    };
    // Find the header band (the darkest blue fill) and the body band
    // below it, then look at everything between them.
    let is_header = |y: usize| {
        let (r, g, b) = at(y);
        r < 110 && g > 90 && b > 170
    };
    // The FIRST header run, not the last: a separate blue rectangle lower
    // on this slide shares the header's fill colour exactly, and taking
    // the maximum finds that instead of the table.
    let header_start = (0..h as usize)
        .find(|&y| is_header(y))
        .expect("expected a filled header row");
    let header_end = (header_start..h as usize)
        .take_while(|&y| is_header(y))
        .last()
        .expect("header run is non-empty");
    let body_start = ((header_end + 1)..h as usize)
        .find(|&y| {
            let (r, g, b) = at(y);
            (200..=225).contains(&r) && b > 225
        })
        .expect("expected a filled body row below the header");

    let mut dark = 0usize;
    for y in (header_end + 1)..body_start {
        let (r, g, b) = at(y);
        if r < 128 && g < 128 && b < 128 {
            dark += 1;
        }
    }
    assert_eq!(
        dark, 0,
        "the rule between the rows is `lt1` (white) in this table's own          style; {dark} dark pixels between y={header_end} and y={body_start}          means the hardcoded black grid line is still being drawn"
    );
}

// ---------------------------------------------------------------------
// `a:rPr/a:highlight`: the opaque box PowerPoint paints BEHIND a run's
// glyphs. Two corpus decks author one; both are covered here.
// ---------------------------------------------------------------------

/// Bounding box, pixel count, and longest solid horizontal run of every
/// pixel EXACTLY equal to `target`.
///
/// The run length is what makes these tests discriminating. A highlight
/// box is a solid band hundreds of pixels wide; glyph ink in the same
/// colour is sparse and anti-aliased, so it never produces a long run.
/// Measured on `poi_text-highlight.pptx` before the fix, the theme
/// accent4 colour already had 1054 pixels on the slide -- an entire
/// paragraph of accent4-coloured TEXT -- with a longest run of 10. A
/// test that only asked "are there accent4 pixels?" would have passed
/// against a renderer that painted no highlight at all.
fn exact_colour_stats(
    pixels: &[u8],
    w: u32,
    h: u32,
    target: [u8; 3],
) -> Option<(u32, u32, u32, u32, u32, u32)> {
    let (mut min_x, mut min_y, mut max_x, mut max_y, mut n, mut best_run) =
        (u32::MAX, u32::MAX, 0u32, 0u32, 0u32, 0u32);
    for y in 0..h {
        let mut run = 0u32;
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if pixels[i] == target[0] && pixels[i + 1] == target[1] && pixels[i + 2] == target[2] {
                n += 1;
                run += 1;
                best_run = best_run.max(run);
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            } else {
                run = 0;
            }
        }
    }
    (n > 0).then_some((min_x, min_y, max_x, max_y, n, best_run))
}

/// `Test_Examples/pptx/poi_text-highlight.pptx` slide1 holds three text
/// boxes: one whose single run carries `<a:highlight><a:srgbClr
/// val="FF0000"/></a:highlight>`, one carrying `<a:highlight>
/// <a:schemeClr val="accent4"/></a:highlight>`, and one with no
/// highlight whose TEXT is accent4-coloured.
///
/// Both highlight kinds matter: the literal one proves the box is
/// painted at all, the themed one proves `a:highlight` resolves through
/// the same theme lookup a text colour does rather than being read as a
/// raw literal (that deck's `a:clrScheme` gives `accent4 = 0F9ED5`).
///
/// **Measured before the fix**: zero `FF0000` pixels anywhere on the
/// slide, and accent4 present only as 1054 px of glyph ink. **After**:
/// 6309 px of red in one band at `x 210..510, y 240..267`, against the
/// real PowerPoint export's own 6713 px at `x 210..521, y 238..266` --
/// same left edge to the pixel, same band height to within one row, and
/// 3.5% narrower because this engine substitutes Carlito for the deck's
/// own (uninstalled) theme font.
#[test]
fn real_world_poi_text_highlight_paints_both_a_literal_and_a_themed_highlight_box() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_text-highlight.pptx") else {
        return;
    };
    let names = slide_part_names(&open_package(&bytes));
    let slide1 = &names[0];
    let png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (1280, 720));

    let (rx0, ry0, _rx1, ry1, rn, r_run) = exact_colour_stats(&pixels, w, h, [0xFF, 0x00, 0x00])
        .expect(
            "the a:srgbClr highlight must paint a real red box -- pre-fix there was not one \
             red pixel on this slide",
        );
    assert!(
        rn > 5000,
        "a full 18pt line of highlight is ~6300 px in PowerPoint's own export; {rn} px \
         means something much smaller than the box was painted"
    );
    assert!(
        r_run > 280,
        "the box must be one SOLID band (PowerPoint's own longest red run is 312 px); a \
         longest run of {r_run} means glyph ink, not a filled box"
    );
    assert!(
        rx0.abs_diff(210) <= 3,
        "the box must start at the text box's own left inset, where PowerPoint starts it \
         (x=210), got {rx0}"
    );
    let r_height = ry1 - ry0 + 1;
    assert!(
        (25..=33).contains(&r_height),
        "the box must span the painted face's own ascent-to-descent band -- ~29 rows at \
         18pt, and PowerPoint's own is 29 -- got {r_height}"
    );

    // accent4 = 0F9ED5 in this deck's own a:clrScheme.
    let (bx0, _by0, _bx1, _by1, bn, b_run) = exact_colour_stats(&pixels, w, h, [0x0F, 0x9E, 0xD5])
        .expect("the a:schemeClr highlight must resolve accent4 and paint it");
    assert!(
        b_run > 250,
        "the themed highlight must be a solid band too (PowerPoint's own longest accent4 \
         run is 325 px). Pre-fix this slide already had 1054 accent4 px from a \
         differently-coloured paragraph of TEXT, whose longest run was 10 -- so a run of \
         {b_run} is what actually separates 'box painted' from 'text happens to be blue'"
    );
    assert!(
        bn > 5000,
        "expected a full highlight band of accent4, got {bn} px"
    );
    assert!(
        bx0.abs_diff(210) <= 3,
        "the themed box shares the same left inset, got {bx0}"
    );
}

/// `Test_Examples/pptx/poi_highlight-test-case.pptx` slide1 authors six
/// highlighted spans across three shapes: two inside a single TABLE CELL
/// (`008000` green and `000080` navy) and two inside each of two text
/// boxes (`00FF00` and `FFFF00`).
///
/// The table half is the point of this test as distinct from
/// `real_world_poi_text_highlight_...` above: a table cell's runs never
/// reach `xenon_core::text`'s run resolver at all -- they are parsed by
/// `xenon_core::table` and painted through
/// `resolve_table_run_appearances`, a completely separate path that had
/// to learn `a:highlight` independently.
///
/// **Measured before the fix**: zero pixels of ALL FOUR colours.
/// **After**: 913 / 435 / 2030 / 828 px, against PowerPoint's own
/// 818 / 399 / 1617 / 774.
#[test]
fn real_world_poi_highlight_test_case_paints_highlight_boxes_in_a_table_cell_and_two_text_boxes() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_highlight-test-case.pptx") else {
        return;
    };
    let names = slide_part_names(&open_package(&bytes));
    let slide1 = &names[0];
    let png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (1280, 720));

    // (name, colour, PowerPoint's own pixel count, floor to assert)
    for (what, colour, ppt_n, floor) in [
        ("table cell, green a:srgbClr 008000", [0x00, 0x80, 0x00], 818u32, 500u32),
        ("table cell, navy a:srgbClr 000080", [0x00, 0x00, 0x80], 399, 250),
        ("text boxes, lime a:srgbClr 00FF00", [0x00, 0xFF, 0x00], 1617, 1000),
        ("text boxes, yellow a:srgbClr FFFF00", [0xFF, 0xFF, 0x00], 774, 450),
    ] {
        let (_x0, _y0, _x1, _y1, n, run) = exact_colour_stats(&pixels, w, h, colour)
            .unwrap_or_else(|| {
                panic!(
                    "{what}: not one pixel of this highlight colour -- pre-fix this was true \
                     of all four"
                )
            });
        assert!(
            n > floor,
            "{what}: expected a real box (PowerPoint paints {ppt_n} px), got {n}"
        );
        assert!(
            run > 15,
            "{what}: the box must be solid, not scattered anti-aliasing; longest run {run}"
        );
    }
}

/// `Test_Examples/pptx/poi_table_test2.pptx` slide1's "dolor sit" cell
/// (row 1, grid column 3, `gridSpan="2"`) authors three edge lines in its
/// own `a:tcPr`: `a:lnL w="76200"`, `a:lnR w="38100"` and
/// `a:lnB w="38100"`, all `accent2` + `lumMod 75000` -> `#C55A11`.
///
/// **Measured before the fix: not one pixel of that colour on the slide.**
/// Two independent bugs in the grid-boundary walk hid every one of them:
///
///  1. each boundary was segmented only by merge spans and then only the
///     segment's FIRST cell was asked about it (a hardcoded column 0 for
///     horizontal boundaries), so a line authored on row 1 of a boundary
///     that runs uninterrupted from row 0 was never consulted;
///  2. the cell across a boundary was probed at raw index `i-1`, which for
///     a spanned cell is an `hMerge` placeholder carrying an empty
///     `a:tcPr` -- the authoring lives on the span's origin cell.
///
/// Both had to be fixed for any of these three lines to appear, which is
/// why this test asserts all three edges rather than just "some orange".
/// The exact per-edge widths are the part that discriminates a real
/// per-edge read from one blanket border: `76200 EMU` is 8 px at this
/// scale and `38100` is 4 px, and PowerPoint's own export has exactly
/// that 8/4 split.
#[test]
fn real_world_poi_table_test2_paints_a_spanned_cells_own_three_tcpr_edge_lines() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_table_test2.pptx") else {
        return;
    };
    let names = slide_part_names(&open_package(&bytes));
    let slide1 = &names[0];
    let png = render_slide_png_with_theme(&bytes, slide1, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (1280, 720));

    let is_border = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        pixels[i] == 0xC5 && pixels[i + 1] == 0x5A && pixels[i + 2] == 0x11
    };

    // Every run of border pixels along the row through the middle of the
    // cell: expected to be exactly two, the thick lnL and the thin lnR.
    let mut runs: Vec<(u32, u32)> = Vec::new();
    let mut run_start: Option<u32> = None;
    for x in 0..w {
        match (is_border(x, 150), run_start) {
            (true, None) => run_start = Some(x),
            (false, Some(s)) => {
                runs.push((s, x - s));
                run_start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = run_start {
        runs.push((s, w - s));
    }
    assert_eq!(
        runs.len(),
        2,
        "expected exactly the cell's own lnL and lnR crossing y=150, got {runs:?} \
         (pre-fix this was empty -- all three lines were dropped)"
    );
    let (lnl_x, lnl_w) = runs[0];
    let (lnr_x, lnr_w) = runs[1];
    assert!(
        lnl_x.abs_diff(636) <= 1,
        "lnL must land on the cell's own left boundary, where PowerPoint puts it \
         (x=636), got {lnl_x}"
    );
    assert!(
        lnr_x.abs_diff(863) <= 1,
        "lnR must land on the SPANNED cell's real right boundary (x=863) -- \
         probing the hMerge placeholder one column left is exactly the bug this \
         pins, got {lnr_x}"
    );
    assert!(
        (7..=9).contains(&lnl_w),
        "lnL authors w=76200 EMU = 8px; a blanket border would make both edges \
         equal, got lnL={lnl_w} lnR={lnr_w}"
    );
    assert!(
        (3..=5).contains(&lnr_w),
        "lnR authors w=38100 EMU = 4px, half of lnL's, got lnR={lnr_w}"
    );
    assert!(
        lnl_w > lnr_w,
        "the two edges must keep their own distinct authored widths: \
         lnL={lnl_w} lnR={lnr_w}"
    );

    // lnB: a horizontal band under the cell, which the old hardcoded
    // "column 0" lookup could never have found.
    let band: Vec<u32> = (170..195).filter(|&y| is_border(700, y)).collect();
    assert!(
        (2..=4).contains(&band.len()),
        "lnB (w=38100 EMU) must paint a ~3px band under the cell at x=700; \
         PowerPoint's own is rows 180..182. got {band:?}"
    );
}

// ---------------------------------------------------------------------
// `a:pPr@indent` -- the paragraph's own FIRST line gets its own wrap box
// ---------------------------------------------------------------------

/// `Test_Examples/pptx/poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`
/// slide 14 -- the worst slide in this project's whole measured corpus
/// before this fix (29.35 blur against PowerPoint's own 960x720 export,
/// where LibreOffice scores 18.60), and entirely because of where its
/// body text broke.
///
/// The body is a bare `<p:ph idx="1"/>` placeholder with no `a:xfrm` of
/// its own, so its box comes from `slideMaster1.xml` (`off.x=457200`,
/// `ext.cx=8229600`), and a bare `<a:bodyPr>`, so both insets are the
/// ECMA default 91440 EMU. The master's own `bodyStyle` `lvl1pPr` carries
/// `marL="342900" indent="-342900"` -- a hanging indent -- while every
/// paragraph on the slide carries `<a:buNone/>`, so nothing consumes that
/// hanging space and the first line simply starts 342900 EMU (36px at
/// 960x720) to the left of its own continuation lines.
///
/// PowerPoint's export proves it: the first body line's ink runs
/// x=61..881px while lines 2 and 3 of the same paragraph start at x=96,
/// i.e. exactly `marL`. This engine used to wrap *every* line against the
/// narrower `marL` box (7703820 EMU = 808.8px). "makeITfair ist eine
/// Kampagne von europaeischen" measures 830.4px in Carlito at this
/// paragraph's own resolved 32pt -- over that 808.8px, under the 844.8px
/// the first line really has -- so "europaeischen" was pushed down and
/// the paragraph took 4 lines where PowerPoint takes 3, shifting
/// everything below it.
///
/// Asserted on the *rendered pixels* rather than on internal line
/// structures: the topmost body-text row band must reach past x=860,
/// which is unreachable for any line that ends before "europaeischen"
/// (that shorter line's own ink stops at x=635).
#[test]
fn real_world_hanging_indent_gives_a_paragraphs_first_line_its_own_wider_wrap_box() {
    let Some(bytes) = test_examples_pptx_or_skip(
        "poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx",
    ) else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide14 = names
        .iter()
        .find(|n| n.ends_with("slide14.xml"))
        .expect("slide14 exists");

    let png_bytes = render_slide_png_with_theme(&bytes, slide14, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    // sldSz 9144000x6858000 (4:3) / 9525 = 960x720 exactly.
    assert_eq!((w, h), (960, 720));

    let dark = |x: u32, y: u32| -> bool {
        let idx = ((y * w + x) * 4) as usize;
        pixels[idx] < 128 && pixels[idx + 1] < 128 && pixels[idx + 2] < 128
    };
    // The title ("Make IT fair!") occupies the top of the slide; the body
    // placeholder starts at master `off.y=1600200` = 168px. Scan from
    // there for the first row carrying body ink, then take that whole row
    // band's own horizontal extent. Columns are capped at 730 to stay
    // clear of the "makeITfair" logo picture (`off.x=7000875` = 735px),
    // which is the only other ink on this slide.
    const BODY_TOP: u32 = 168;
    const LOGO_LEFT: u32 = 730;
    let row_extent = |y: u32| -> Option<(u32, u32)> {
        let cols: Vec<u32> = (0..LOGO_LEFT).filter(|&x| dark(x, y)).collect();
        cols.first().map(|&lo| (lo, *cols.last().expect("non-empty")))
    };
    let first_body_row = (BODY_TOP..h)
        .find(|&y| row_extent(y).is_some())
        .expect("the body paragraph must paint some ink below the title");
    let band_end = (first_body_row..h)
        .find(|&y| row_extent(y).is_none())
        .unwrap_or(h);
    let (lo, hi) = (first_body_row..band_end)
        .filter_map(row_extent)
        .fold((u32::MAX, 0u32), |(a, b), (c, d)| (a.min(c), b.max(d)));

    assert!(
        (55..=70).contains(&lo),
        "the first line starts at `marL + indent` = 0, i.e. at the left          inset alone (PowerPoint's own export: x=61); got x={lo}"
    );
    assert!(
        hi > 860,
        "the first line must still carry \"europaeischen\" -- PowerPoint's          own export ends this line's ink at x=881, and wrapping it against          the narrower `marL` box instead ends it at x=635; got x={hi}"
    );
}

/// `Test_Examples/pptx/poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx`
/// slide11's red `roundRect` callouts -- the clamp half of the same
/// `a:pPr@indent` model
/// `real_world_hanging_indent_gives_a_paragraphs_first_line_its_own_wider_wrap_box`
/// exercises.
///
/// "Content Placeholder 6" (`cNvPr id="15"`, off `(5638800,2819400)` ext
/// `(1752600,685800)` = x 592..776, y 296..368 at 960x720) authors
/// `<a:pPr indent="-342900" algn="ctr">` with **no `@marL` at all**, plus
/// `<a:buNone/>` so nothing consumes the hang. Read literally that says
/// "start this line 342900 EMU (36px) to the LEFT of a 184px-wide box",
/// which PowerPoint does not do: its own export lays "Too little
/// studying" out as two ordinary centred lines, i.e. `marL + indent`
/// clamped at the text body's own left edge.
///
/// Without the clamp the first line is both shifted 36px left AND given
/// 36px of room it does not have, which is enough to keep "Too little
/// studying" on one line: measured, one band at cols 597..745 centred on
/// 671 instead of PowerPoint's two bands centred on 683.5/684.
#[test]
fn real_world_a_hanging_indent_with_no_left_margin_to_hang_from_is_clamped_at_the_box_edge() {
    let Some(bytes) =
        test_examples_pptx_or_skip("poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide11 = names
        .iter()
        .find(|n| n.ends_with("slide11.xml"))
        .expect("slide11 exists");

    let png_bytes = render_slide_png_with_theme(&bytes, slide11, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));

    // The callout is solid C00000 with FFFFFF bold text, so "white pixel
    // inside this box" is exactly "text pixel". Rows 296..302 and
    // 362..368 carry the roundRect's own light border and are excluded --
    // this test is about the two text lines between them.
    const BOX_L: u32 = 592;
    const BOX_R: u32 = 776;
    const TEXT_TOP: u32 = 303;
    const TEXT_BOT: u32 = 362;
    let white = |x: u32, y: u32| -> bool {
        let idx = ((y * w + x) * 4) as usize;
        pixels[idx] > 200 && pixels[idx + 1] > 200 && pixels[idx + 2] > 200
    };
    let row_extent = |y: u32| -> Option<(u32, u32)> {
        let cols: Vec<u32> = (BOX_L..BOX_R).filter(|&x| white(x, y)).collect();
        cols.first().map(|&lo| (lo, *cols.last().expect("non-empty")))
    };

    let mut bands: Vec<(u32, u32)> = Vec::new();
    let mut run: Option<u32> = None;
    for y in TEXT_TOP..TEXT_BOT {
        match (row_extent(y).is_some(), run) {
            (true, None) => run = Some(y),
            (false, Some(start)) => {
                bands.push((start, y - 1));
                run = None;
            }
            _ => {}
        }
    }
    if let Some(start) = run {
        bands.push((start, TEXT_BOT - 1));
    }

    assert_eq!(
        bands.len(),
        2,
        "PowerPoint wraps \"Too little studying\" onto two centred lines in          this 184px box; an unclamped -342900 EMU hang gives line 0 36px it          does not have and keeps it on one. got bands {bands:?}"
    );
    let box_mid = f64::from(BOX_L + BOX_R) / 2.0;
    for (top, bot) in bands {
        let (lo, hi) = (top..=bot)
            .filter_map(row_extent)
            .fold((u32::MAX, 0u32), |(a, b), (c, d)| (a.min(c), b.max(d)));
        let mid = f64::from(lo + hi) / 2.0;
        assert!(
            (mid - box_mid).abs() <= 6.0,
            "each line is centred in the box (PowerPoint's own two lines              centre on 683.5 and 684.0, box centre 684.0); rows {top}..{bot}              span {lo}..{hi}, centre {mid}"
        );
    }
}

/// `Test_Examples/pptx/poi_aascu.org_workarea_downloadasset.aspx_id=
/// 5864.pptx` slide 23 -- the pixel half of `a:pPr@algn` inside a table
/// cell.
///
/// That slide is one 9-column, 29-row colour-coded data table
/// (`p:graphicFrame` "Table 3", off `(304800,457200)` ext
/// `(8686802,6016133)`, which at 960x720 is x 32..944, y 48..679.6), and
/// every one of its 261 cells authors `<a:pPr algn="ctr" fontAlgn="b"/>`.
/// The table path read no paragraph alignment at all, so every number in
/// it painted flush against its own cell's left margin.
///
/// The last column ("RowMean", `a:gridCol w="1066799"` = x 832..944) is
/// the cleanest band to measure: black text on an unfilled white cell,
/// one short numeral per row. PowerPoint's own export centres each of
/// them on x=888.0/888.5 against that column's own 888.0 midline; ours
/// put every one at 843.0, a 45px error repeated down 26 rows.
///
/// The column's own horizontal grid lines run its full width, so a band
/// wider than half the column is a rule, not a numeral, and is skipped.
#[test]
fn real_world_a_table_cells_own_ctr_alignment_centres_its_text_in_the_cell() {
    let Some(bytes) =
        test_examples_pptx_or_skip("poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx")
    else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide23 = names
        .iter()
        .find(|n| n.ends_with("slide23.xml"))
        .expect("slide23 exists");

    let png_bytes = render_slide_png_with_theme(&bytes, slide23, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));

    // Inside the column, clear of its own left/right grid lines.
    const BOX_L: u32 = 834;
    const BOX_R: u32 = 942;
    const TOP: u32 = 115;
    const BOT: u32 = 295;
    let dark = |x: u32, y: u32| -> bool {
        let idx = ((y * w + x) * 4) as usize;
        let lum = (u32::from(pixels[idx]) * 299
            + u32::from(pixels[idx + 1]) * 587
            + u32::from(pixels[idx + 2]) * 114)
            / 1000;
        lum < 110
    };
    let row_extent = |y: u32| -> Option<(u32, u32)> {
        let cols: Vec<u32> = (BOX_L..BOX_R).filter(|&x| dark(x, y)).collect();
        cols.first().map(|&lo| (lo, *cols.last().expect("non-empty")))
    };

    let mut bands: Vec<(u32, u32)> = Vec::new();
    let mut run: Option<u32> = None;
    for y in TOP..BOT {
        match (row_extent(y).is_some(), run) {
            (true, None) => run = Some(y),
            (false, Some(start)) => {
                bands.push((start, y - 1));
                run = None;
            }
            _ => {}
        }
    }
    if let Some(start) = run {
        bands.push((start, BOT - 1));
    }

    let box_mid = f64::from(BOX_L + BOX_R) / 2.0;
    let mut numerals = 0;
    for (top, bot) in bands {
        let (lo, hi) = (top..=bot)
            .filter_map(row_extent)
            .fold((u32::MAX, 0u32), |(a, b), (c, d)| (a.min(c), b.max(d)));
        // A full-width band is one of the table's own horizontal rules.
        if hi - lo > (BOX_R - BOX_L) / 2 {
            continue;
        }
        numerals += 1;
        let mid = f64::from(lo + hi) / 2.0;
        assert!(
            (mid - box_mid).abs() <= 3.0,
            "every RowMean numeral is centred in its own cell (PowerPoint's              own export: 888.0/888.5, column midline 888.0; flush left is              843.0); rows {top}..{bot} span {lo}..{hi}, centre {mid}"
        );
    }
    assert!(
        numerals >= 7,
        "rows 2..10 of the School One block each carry one numeral in this          column; found {numerals}"
    );
}

/// `Test_Examples/pptx/poi_customGeo.pptx` slide48 -- the pixel half of
/// `crate`-side `ln_spc_reduction_scales_the_first_baselines_own_ascent`.
///
/// Its body placeholder (`<p:ph idx="1"/>`, `off.y=1905000` = 200px,
/// default `tIns=45720` = 4.8px) authors `<a:normAutofit fontScale="62500"
/// lnSpcReduction="20000"/>` and no `a:lnSpc` anywhere, so the default
/// pitch -- the one the first baseline's own winAscent term models -- is
/// the height actually in force, and PowerPoint's 20% line-spacing
/// reduction applies to it.
///
/// PowerPoint's own export starts the body's first text row at y=207.
/// With the first baseline's ascent left unreduced this engine started it
/// at y=213: the whole block, not one line, sat 6px low.
#[test]
fn real_world_autofit_ln_spc_reduction_lifts_the_whole_text_block_not_just_the_gaps() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_customGeo.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide48 = names
        .iter()
        .find(|n| n.ends_with("slide48.xml"))
        .expect("slide48 exists");

    let png_bytes = render_slide_png_with_theme(&bytes, slide48, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));

    // The blue title banner occupies rows 47..145; scanning from 160
    // reaches the body placeholder's own first text row and nothing else.
    const BODY_SCAN_TOP: u32 = 160;
    let dark_row = |y: u32| -> bool {
        (0..w).any(|x| {
            let idx = ((y * w + x) * 4) as usize;
            pixels[idx] < 128 && pixels[idx + 1] < 128 && pixels[idx + 2] < 128
        })
    };
    let first_body_row = (BODY_SCAN_TOP..h)
        .find(|&y| dark_row(y))
        .expect("the body placeholder must paint text below the title banner");

    let delta = i64::from(first_body_row) - 207;
    assert!(
        delta.abs() <= 2,
        "PowerPoint's own export starts this autofit-reduced body at y=207;          leaving the first baseline's ascent unreduced started it at y=213.          got y={first_body_row}"
    );
}

/// `lo_sd_tdf114848.pptx` slide5 authors a **direct**
/// `p:bg/p:bgPr/a:gradFill` whose shade geometry is `a:path path="shape"`,
/// with `p:bgPr@shadeToTitle="1"`. Before this run nothing read either:
/// `bg_grad_fill` requires an `a:lin`, the per-shape `a:path` reader is
/// `circle`-only, and the raster backend painted nothing for
/// `rect`/`shape` -- so the whole canvas came out the terminal white
/// default against PowerPoint's cream-to-tan ramp, which was this
/// slide's single largest error by far.
///
/// Both halves are asserted here because each is independently wrong on
/// its own: the **geometry** (the focus rectangle is the title
/// placeholder's inherited box, not the authored centred `a:fillToRect`)
/// and the **painting** (the ramp actually reaches the canvas).
#[test]
fn real_world_shape_path_background_gradient_shades_to_the_title_box() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide5 = names
        .iter()
        .find(|n| n.ends_with("slide5.xml"))
        .expect("slide5 present")
        .clone();

    let with_fills = resolve_slide_scene_with_theme(&bytes, &slide5).expect("resolves");
    let grad = with_fills
        .background_path_gradient
        .as_ref()
        .expect("slide5's own direct p:bgPr/a:gradFill with a:path must resolve");
    assert_eq!(
        grad.path_kind,
        xenon_raster::backend::GradientPathKind::Shape
    );
    // `shadeToTitle` replaced the authored `l=t=r=b=50000` (a degenerate
    // focus *point* at the slide's own centre) with the title
    // placeholder's box, inherited from the master: `457200, 274638`,
    // `8229600 x 1143000` EMU against a `9144000 x 6858000` slide, i.e.
    // insets `5000 / 4005 / 5000 / 79329` in Pct1000.
    assert_eq!(grad.fill_to_rect.l, 5_000);
    assert_eq!(grad.fill_to_rect.r, 5_000);
    assert_eq!(grad.fill_to_rect.t, 4_005);
    assert_eq!(grad.fill_to_rect.b, 79_329);

    let png_bytes = render_slide_png_with_theme(&bytes, &slide5, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    // Four points read straight off PowerPoint's own COM export of this
    // slide (`PPTX_PNG's/lo_sd_tdf114848/slide5.png`), each on clean
    // background: the mid-canvas plateau, the deep bottom band, the
    // left-margin ramp, and a point *above* the focus rectangle (which
    // is what pins the top edge to the title box's own top rather than
    // to a mirrored copy of the bottom ramp). A tolerance of 2 levels,
    // not equality: this engine samples the ramp at device pixel
    // centres, PowerPoint at its own sub-pixel convention.
    for (x, y, want) in [
        (480u32, 360u32, [246u8, 244, 231]),
        (480, 700, [212, 199, 164]),
        (5, 360, [218, 207, 175]),
        (20, 20, [242, 237, 217]),
    ] {
        let got = px(x, y);
        for ch in 0..3 {
            assert!(
                got[ch].abs_diff(want[ch]) <= 2,
                "({x}, {y}): PowerPoint exports {want:?}, got {got:?} -- a \
                 white canvas here is the un-painted background this test \
                 exists to catch"
            );
        }
    }
}

/// `lo_sd_tdf114848.pptx` slide5 reaches three presets through its own
/// `slideLayout4.xml` that fell through to the bounding-box
/// `PathKind::Rect` fallback: `flowChartMagneticDrum`,
/// `flowChartPunchedTape` and `wedgeRectCallout`. Each painted a plain
/// blue rectangle where PowerPoint draws a cylinder, a wavy ribbon and a
/// callout with a leader tail.
///
/// Every probe below is read off PowerPoint's own COM export of this
/// slide, and every one of them was *wrong in the opposite direction*
/// before this run — the bounding-box fallback filled in exactly the
/// corners the real outlines cut away, and drew no tail at all. Checking
/// shape-vs-background at those pixels is what makes the test fail on a
/// regression to the bounding box rather than merely drift.
#[test]
fn real_world_tdf114848_layout_presets_paint_their_real_outlines() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide5 = names
        .iter()
        .find(|n| n.ends_with("slide5.xml"))
        .expect("slide5 present")
        .clone();

    let png_bytes = render_slide_png_with_theme(&bytes, &slide5, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    // The shapes are a blue `a:fillRef`; the cream-to-tan background
    // never is, so "blue here" separates shape from canvas cleanly.
    let is_shape = |x: u32, y: u32| -> bool {
        let i = ((y * w + x) * 4) as usize;
        i32::from(pixels[i + 2]) > i32::from(pixels[i]) + 20 && pixels[i + 2] > 100
    };
    let px = |x: u32, y: u32| -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };

    // --- wedgeRectCallout: the leader tail, absent entirely before.
    // Its anchor is `adj1=204620`, `adj2=370030` of a `120 x 30` px box
    // at `(67.5, 435)`, i.e. device `(373, 561)` — far outside the
    // shape, which is what the family's unpinned guides are for.
    for (x, y) in [(270u32, 513u32), (350, 552)] {
        assert!(
            is_shape(x, y),
            "the callout's leader tail must be painted at ({x}, {y}) -- \
             PowerPoint paints it and the bounding-box fallback did not"
        );
    }

    // --- flowChartMagneticDrum: the cylinder's caps cut the box's own
    // corners away, and the near cap's lip is stroked across the body.
    for (x, y) in [(513u32, 551u32), (664, 634)] {
        assert!(
            !is_shape(x, y),
            "the drum's cap must cut the box corner at ({x}, {y}) away -- \
             the bounding-box fallback filled it in"
        );
    }
    assert_eq!(
        px(615, 592),
        [56, 93, 138],
        "the drum's near lip is stroked across the body at its own left \
         extreme (path x=4); without it the shape reads as a rounded \
         rectangle and this pixel is the plain fill"
    );

    // --- flowChartPunchedTape: the wave leaves three of the box's four
    // corners empty, while the crest at path (15,0) reaches the top edge.
    for (x, y) in [(724u32, 565u32), (896, 564), (726, 643)] {
        assert!(
            !is_shape(x, y),
            "the tape's wave must leave the box corner at ({x}, {y}) \
             empty -- the bounding-box fallback filled it in"
        );
    }
    assert!(
        is_shape(855, 566),
        "and its right crest must reach the box's own top edge"
    );
}

/// The legacy "symbol font raw byte" convention, end to end on the real
/// deck it was found in: `Test_Examples/pptx/poi_45541_Footer.pptx`
/// slide 8 (and its two byte-identical twins, `poi_45541_Header.pptx`
/// slide 8 and `poi_45545_Comment.pptx` slide 8).
///
/// That slide is one `p:graphicFrame` holding a `p:oleObj
/// progId="PowerPoint.Slide.8"` across the whole page. This engine never
/// decodes an OLE payload (`xenon_core::vml`'s own "recognize, don't
/// decode" posture), so every pixel of the feasibility matrix comes from
/// the legacy VML preview the slide's rels chain reaches,
/// `ppt/media/image2.wmf`. That metafile draws its 68 marks as
/// single-byte `META_EXTTEXTOUT` records through `Webdings` `LOGFONT`s
/// with `CharSet = SYMBOL_CHARSET`: 67 of byte `0x6E` (a filled disc in
/// Webdings' own glyph table) and one of `0x67` (a filled square). They
/// used to paint as the Latin-1 letters `n` and `g`.
///
/// **Every probe below is PowerPoint's own exported pixel**, read from
/// `PPTX_PNG's/poi_45541_Footer/slide8.png` — this render now matches
/// that export exactly, to the byte, at all eight of them, where the
/// pre-fix render differed at five.
#[test]
fn real_world_symbol_charset_metafile_bytes_paint_their_marks_not_their_letters() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_45541_Footer.pptx") else {
        return;
    };
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide8 = names
        .iter()
        .find(|n| n.ends_with("/slide8.xml"))
        .expect("the deck has a slide 8");

    let png_bytes = render_slide_png_with_theme(&bytes, slide8, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    let at = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };

    // The matrix's first feasibility dot. PowerPoint paints a 13x13 disc
    // of `#333399` centred on (379, 287); these three points run down its
    // own vertical midline, and the letter `n` this used to paint left
    // the top and bottom of that line as bare paper (253,253,254 and
    // 241,241,248 in the pre-fix render) while inking only its own
    // x-height band in the middle.
    assert_eq!(at(378, 287), [0x33, 0x33, 0x99], "the disc's own centre");
    assert_eq!(at(378, 282), [0x33, 0x33, 0x99], "and its top");
    assert_eq!(at(378, 292), [0x33, 0x33, 0x99], "and its bottom");
    // Two opposite corners of that same 13x13 box: a disc leaves them
    // bare, a square would not.
    assert_eq!(at(372, 281), [0xFF, 0xFF, 0xFF], "the box's top-left corner");
    assert_eq!(
        at(384, 293),
        [0xFF, 0xFF, 0xFF],
        "and its bottom-right corner"
    );

    // The legend's "Non-Feasible Structures" swatch -- the deck's one
    // byte `0x67`. PowerPoint paints a solid `#808080` square; the letter
    // `g` left all three of these points near-white (252, 230 and 255).
    for (x, y) in [(71u32, 648u32), (78, 655), (88, 662)] {
        assert_eq!(
            at(x, y),
            [0x80, 0x80, 0x80],
            "the legend swatch must be solid grey at ({x}, {y})"
        );
    }
}
