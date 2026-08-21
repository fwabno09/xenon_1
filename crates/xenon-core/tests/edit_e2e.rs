//! Real-file end-to-end proof for the engine's first-ever "mutate a value,
//! then re-save a valid .pptx" primitive
//! (`xenon_model::edit::{set_run_color_and_reserialize,
//! set_run_style_and_reserialize}` — see that module's own doc comment for
//! its explicit first-slice scope statement).
//!
//! This is the strongest evidence this slice can offer: a real,
//! already-used-elsewhere-in-this-repo's-tests fixture
//! (`Test_Examples/pptx/poi_pptx2svg.pptx`), one real run's color changed
//! to a deliberately unusual RGB value not already authored anywhere in
//! the file, re-saved, then proven correct through **two independent,
//! completely unmodified, real engine read paths** that have no idea this
//! file was ever edited:
//!
//! (a) `Package::open` + `lift_part` + `xenon_core::text::
//!     resolve_slide_text_runs` — the model-level color resolver;
//! (b) `xenon_core::render::render_slide_png_with_theme` — the real raster
//!     entry point, decoding actual output pixels to confirm the target
//!     run's own glyphs paint in the new color.
//!
//! [`real_file_edit_sets_bold_italic_underline_together_and_resolves_and_renders_the_change`]
//! extends the same real-file discipline to the bold/italic/underline
//! slice this module gained afterward: the same fixture's same target run
//! (originally authoring none of the three), all three set together in
//! one [`set_run_style_and_reserialize`] call, proven through the same two
//! independent read paths — (a) `xenon_core::text::resolve_slide_run_styles`
//! (the model-level bold/italic/underline resolver) and (b) a real render,
//! pixel evidence.
//!
//! [`real_file_edit_sets_font_size_and_resolves_and_renders_the_change`]
//! extends the same real-file discipline again, this time to the font-size
//! slice (`RunProps::set_size_centipt`/`RunStyleEdit::size_centipt`): the
//! same fixture's same target run, its *already-authored* `sz="2000"`
//! flipped first much larger then much smaller, each proven through the
//! same two independent read paths —
//!
//! (a) `xenon_core::text::resolve_slide_text_runs`'s own
//!     `ResolvedTextRun::sz_centipt` (the field that actually carries a
//!     run's resolved size, confirmed scaled by this shape's own authored
//!     `a:normAutofit` factor exactly like every other run on it — not a
//!     special case this edit introduces);
//! (b) a real render, pixel evidence scoped to the target run's own owning
//!     shape (not the whole image): the shape's own resolved device-space
//!     box, read via the real, unmodified `xenon_core::render::
//!     resolve_slide_scene_with_theme` + `xenon_layout::math::
//!     emu_to_px_scaled` (the exact conversion the renderer itself uses,
//!     not a reimplemented one), crops the ink count to the one shape the
//!     edited run lives in.
//!
//! [`real_file_edit_sets_run_text_and_resolves_and_renders_the_change`]
//! extends the same real-file discipline to this module's newest slice —
//! `xenon_model::edit::set_run_text_and_reserialize`, the standalone
//! precursor to the frozen `set_run_text` op — changing the SAME target
//! run's own TEXT CONTENT (not styling) to a deliberately different-length
//! replacement string, proven through the same two independent read
//! paths: (a) `xenon_core::text::resolve_slide_text_runs`'s own
//! `ResolvedTextRun::text` (exact string match, not merely "changed");
//! (b) a real render, pixel evidence scoped to the target run's own owning
//! shape — a materially different-length string changes how much ink (and,
//! since this shape wraps text, how many lines) paint within that shape's
//! own resolved box, real measured evidence the new characters are what
//! actually painted, not just that the edit "succeeded."
//!
//! [`real_file_group_nested_edit_sets_run_text_and_resolves_and_renders_the_change`]
//! is this module's first real-file proof of the task that extended all four
//! edit kinds' own reach through `p:grpSp` (`xenon_model::edit::find_shape_mut`/
//! `xenon_model::emit::emit_group`'s own doc comments) -- every test above
//! this one targets a TOP-LEVEL shape; this one targets a real, nested `p:sp`
//! inside a real `p:grpSp` on a second real fixture
//! (`Test_Examples/pptx/lo_sd_group.pptx`), through the exact same
//! `set_run_text_and_reserialize` entry point, proven through the same
//! two-independent-real-read-path discipline every test in this module uses.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{
    render_slide_png_with_theme, resolve_slide_scene_with_theme, slide_part_names,
};
use xenon_core::text::{resolve_slide_run_styles, resolve_slide_text_runs};
use xenon_core::theme::{bg_solid_fill, ClrMap, ColorScheme, FillColorRef, FontScheme};
use xenon_layout::color::ResolvedColor;
use xenon_layout::math::{emu_to_px_scaled, SCALE_FX_ONE};
use xenon_model::edit::{
    add_shape_and_reserialize, delete_shape_and_reserialize, duplicate_shape_and_reserialize,
    set_run_color_and_reserialize, set_run_style_and_reserialize, set_run_text_and_reserialize,
    set_shape_transform_and_reserialize, set_slide_background_and_reserialize, NewShapeKind,
    NewShapeSpec, RunStyleEdit, ShapeTransformEdit, SlideBackgroundEdit,
};
use xenon_model::lift::lift_part;
use xenon_model::loss::{detect_losses, EditOpKind, EditTarget};
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_raster::backend::TextDecoration;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// `corpus/00_smoke/{name}` -- the formal, synthetic, Apache-2.0,
/// manifest-tracked fixture set (D19), always present (unlike
/// `Test_Examples/`, which needs a graceful skip): safe to read
/// unconditionally, the same posture `render_e2e.rs`'s own `corpus_pptx`
/// helper already establishes for that file.
fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(repo_root().join("corpus").join("00_smoke").join(name))
        .unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

/// Same graceful-skip posture `render_e2e.rs`'s own `test_examples_pptx_or_skip`
/// uses: `Test_Examples/` is an ad hoc, untracked, not-rights-cleared local
/// corpus, absent on a fresh checkout/CI — this test degrades to a loud
/// `SKIPPED:` rather than failing the suite when it isn't populated.
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
    if !path.exists() {
        // `XENON_REQUIRE_TEST_EXAMPLES`, opt-in: turns a missing-corpus skip
        // into a hard failure instead of a silent pass -- see `render_e2e.rs`'s
        // own `test_examples_file_or_skip` for the full rationale.
        if std::env::var_os("XENON_REQUIRE_TEST_EXAMPLES").is_some() {
            panic!(
                "Test_Examples/pptx/{name} not present, but XENON_REQUIRE_TEST_EXAMPLES is set \
                 -- refusing to silently skip a real-fixture test (unset this env var on a \
                 machine that legitimately lacks the corpus)"
            );
        }
        println!(
            "SKIPPED: Test_Examples/pptx/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- this test only runs on a machine \
             that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

fn open_package(bytes: &[u8]) -> Package {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens")
}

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

/// Count pixels whose RGB channels match `target` exactly (alpha ignored:
/// fully-opaque fills always paint `a == 255` in this raster backend, but
/// the RGB match is the actual claim under test).
fn count_pixels_matching(pixels: &[u8], target: (u8, u8, u8)) -> usize {
    pixels
        .chunks_exact(4)
        .filter(|p| (p[0], p[1], p[2]) == target)
        .count()
}

/// `Test_Examples/pptx/poi_pptx2svg.pptx` slide 1, "Content Placeholder 4"
/// (`p:cNvPr id="5"`), its own first paragraph's first run: `<a:rPr
/// lang="en-US" sz="2000" dirty="0"/>` — self-closing, **no** `a:solidFill`
/// at all (hand-verified against the fixture's raw `ppt/slides/slide1.xml`
/// before writing this test). This is deliberately the harder of the two
/// cases (`crates/xenon-model/src/emit.rs`'s self-closing-tag-conversion
/// path, not a same-position replace) — the from-scratch synthetic suite
/// in `crates/xenon-model/tests/edit.rs` covers the "replace an existing
/// color" case directly; this real-file test covers "insert a fresh one".
const TARGET_CNVPR_ID: u32 = 5;
const TARGET_PARAGRAPH: u32 = 0;
const TARGET_RUN: u32 = 0;
/// An unusual, deliberately-chosen RGB value that does not already occur
/// anywhere else in this fixture's authored colors (so any pixel painted
/// in it can only have come from this edit).
const NEW_RGB: (u8, u8, u8) = (37, 149, 221);

#[test]
fn real_file_edit_resolves_and_renders_the_new_run_color() {
    let Some(original) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };

    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let shape_id = ObjectId::derive_shape(&slide1, TARGET_CNVPR_ID);

    // Sanity: confirm the fixture really doesn't already authored this
    // exact color anywhere on the slide before the edit (so a match after
    // the edit is unambiguous proof, not a coincidence).
    let original_render = render_slide_png_with_theme(&original, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (_, _, original_pixels) = decode_png(&original_render);
    assert_eq!(
        count_pixels_matching(&original_pixels, NEW_RGB),
        0,
        "fixture precondition: NEW_RGB must not already appear anywhere on the \
         original render, or a post-edit match would not be unambiguous proof"
    );

    let edited = set_run_color_and_reserialize(
        &original,
        &slide1,
        shape_id,
        TARGET_PARAGRAPH,
        TARGET_RUN,
        NEW_RGB,
    )
    .unwrap_or_else(|e| panic!("edit must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    // The model-level color resolver, via a completely fresh open/lift of
    // the edited bytes -- the engine's own real read path, unaware this
    // file was ever edited.
    let edited_package = open_package(&edited);
    assert!(
        edited_package.diagnostics().is_empty(),
        "unexpected diagnostics opening the edited package: {:?}",
        edited_package.diagnostics()
    );
    let part = edited_package.part(&slide1).expect("slide1 part present");
    let tree = xenon_xml::rawtree::RawTree::parse(part.bytes(), &XmlLimits::default())
        .expect("edited slide1 parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, &slide1, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");

    let text_runs =
        resolve_slide_text_runs(&lifted.tree, &ClrMap::default(), &ColorScheme::default());
    let target_run = text_runs
        .iter()
        .find(|r| {
            r.shape_id == shape_id
                && r.paragraph_index == TARGET_PARAGRAPH
                && r.run_index == TARGET_RUN
        })
        .expect("target run resolves after the edit");
    assert_eq!(
        target_run.color,
        ResolvedColor {
            r: NEW_RGB.0,
            g: NEW_RGB.1,
            b: NEW_RGB.2,
            a: 255,
        },
        "resolve_slide_text_runs must report the newly-set color"
    );
    assert_eq!(
        target_run.text, "The Paragraphs and Rich Formatting portion of the ",
        "the run's own text must be completely unchanged by a color-only edit"
    );

    // -------------------------------------------------------- proof (b)
    // The real, unmodified raster entry point -- render the edited bytes
    // and confirm real pixels now paint in the new color. This exercises
    // the entire existing read/layout/shape/raster pipeline against
    // freshly-written bytes with zero special-casing for having been
    // edited.
    let edited_render = render_slide_png_with_theme(&edited, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("edited render must succeed: {e}"));
    let (width, height, edited_pixels) = decode_png(&edited_render);
    assert_eq!(
        (width, height),
        {
            let (ow, oh, _) = decode_png(&original_render);
            (ow, oh)
        },
        "a color-only edit must not change the rendered slide's own pixel dimensions"
    );
    let matching = count_pixels_matching(&edited_pixels, NEW_RGB);
    assert!(
        matching > 0,
        "expected at least one rendered pixel painted in the new RGB {NEW_RGB:?} \
         after the edit; found none"
    );
}

/// Count pixels whose RGB differs from `background` — a coarse "how much
/// ink is painted" measure. `background` is sampled fresh from each
/// render's own corner pixel by the caller, not hardcoded here, since this
/// fixture's real authored background fill is not a value this test needs
/// to know in advance.
fn count_non_background_pixels(pixels: &[u8], background: (u8, u8, u8)) -> usize {
    pixels
        .chunks_exact(4)
        .filter(|p| (p[0], p[1], p[2]) != background)
        .count()
}

/// `Test_Examples/pptx/poi_pptx2svg.pptx` slide 1's SAME target run as
/// [`real_file_edit_resolves_and_renders_the_new_run_color`] above
/// (`TARGET_CNVPR_ID`/`TARGET_PARAGRAPH`/`TARGET_RUN` — self-closing
/// `<a:rPr lang="en-US" sz="2000" dirty="0"/>`, none of `b`/`i`/`u`
/// authored at all), this time bold+italic+underline set together in one
/// [`set_run_style_and_reserialize`] call — the combinable-edit slice this
/// module gained after the color-only first slice, proven through the
/// same two independent, completely unmodified, real engine read paths:
///
/// (a) `Package::open` + `lift_part` + `xenon_core::text::
///     resolve_slide_run_styles` — the model-level bold/italic/underline
///     resolver (plus a `resolve_slide_text_runs` check that the run's own
///     TEXT is completely unchanged by a style-only edit);
/// (b) `xenon_core::render::render_slide_png_with_theme` — a real render,
///     proven changed by (i) a strict increase in total painted
///     ("non-background") pixels — bold strictly thickens glyph strokes
///     (the same fact `xenon-raster`'s own
///     `fill_glyph_path_with_a_bold_stroke_width_paints_strictly_more_ink_than_fill_alone`
///     test already established at the backend layer) and underline paints
///     an entirely new decoration rect that painted zero pixels before, so
///     the combined edit can only ever add ink, never remove it — and
///     (ii) the raw pixel buffers no longer matching at all. Underline
///     specifically DOES have a real, already-wired render path
///     (`xenon-raster` commit 1f0cd34's own underline/strikethrough
///     painting, reached here through the unmodified
///     `resolve_slide_run_styles` -> `text_run_to_glyph_run` ->
///     `GlyphRunPaint::underline` chain) — so this is real visual proof
///     for all three properties together, not merely a model-level
///     round-trip claim for the one that can't be seen.
#[test]
fn real_file_edit_sets_bold_italic_underline_together_and_resolves_and_renders_the_change() {
    let Some(original) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };

    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let shape_id = ObjectId::derive_shape(&slide1, TARGET_CNVPR_ID);

    // Sanity: confirm the target run really authors none of b/i/u before
    // the edit, checked live (not just asserted in a comment) so a future
    // fixture change fails loudly instead of silently making this test
    // meaningless.
    {
        let tree = xenon_xml::rawtree::RawTree::parse(
            package.part(&slide1).expect("slide1 part present").bytes(),
            &XmlLimits::default(),
        )
        .expect("slide1 parses");
        let mut diags = Vec::new();
        let lifted = lift_part(&tree, &slide1, &mut diags)
            .expect("lift_part must not hit E_INTERNAL")
            .expect("shape-bearing");
        let styles_before = resolve_slide_run_styles(&lifted.tree, &FontScheme::default());
        let before = styles_before
            .iter()
            .find(|s| {
                s.shape_id == shape_id
                    && s.paragraph_index == TARGET_PARAGRAPH
                    && s.run_index == TARGET_RUN
            })
            .expect("target run resolves before the edit");
        assert!(
            !before.bold,
            "fixture precondition: target run must start not-bold"
        );
        assert!(
            !before.italic,
            "fixture precondition: target run must start not-italic"
        );
        assert_eq!(
            before.underline,
            TextDecoration::None,
            "fixture precondition: target run must start with no underline"
        );
    }

    let original_render = render_slide_png_with_theme(&original, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);

    let edited = set_run_style_and_reserialize(
        &original,
        &slide1,
        shape_id,
        TARGET_PARAGRAPH,
        TARGET_RUN,
        RunStyleEdit {
            bold: Some(true),
            italic: Some(true),
            underline: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .unwrap_or_else(|e| panic!("edit must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    let edited_package = open_package(&edited);
    assert!(
        edited_package.diagnostics().is_empty(),
        "unexpected diagnostics opening the edited package: {:?}",
        edited_package.diagnostics()
    );
    let part = edited_package.part(&slide1).expect("slide1 part present");
    let tree = xenon_xml::rawtree::RawTree::parse(part.bytes(), &XmlLimits::default())
        .expect("edited slide1 parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, &slide1, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");

    let styles_after = resolve_slide_run_styles(&lifted.tree, &FontScheme::default());
    let target_style = styles_after
        .iter()
        .find(|s| {
            s.shape_id == shape_id
                && s.paragraph_index == TARGET_PARAGRAPH
                && s.run_index == TARGET_RUN
        })
        .expect("target run resolves after the edit");
    assert!(
        target_style.bold,
        "resolve_slide_run_styles must report bold == true"
    );
    assert!(
        target_style.italic,
        "resolve_slide_run_styles must report italic == true"
    );
    assert_eq!(
        target_style.underline,
        TextDecoration::Single,
        "resolve_slide_run_styles must report a single underline"
    );

    let text_runs =
        resolve_slide_text_runs(&lifted.tree, &ClrMap::default(), &ColorScheme::default());
    let target_run = text_runs
        .iter()
        .find(|r| {
            r.shape_id == shape_id
                && r.paragraph_index == TARGET_PARAGRAPH
                && r.run_index == TARGET_RUN
        })
        .expect("target run text resolves after the edit");
    assert_eq!(
        target_run.text, "The Paragraphs and Rich Formatting portion of the ",
        "the run's own text must be completely unchanged by a style-only edit"
    );

    // -------------------------------------------------------- proof (b)
    let edited_render = render_slide_png_with_theme(&edited, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("edited render must succeed: {e}"));
    let (width, height, edited_pixels) = decode_png(&edited_render);
    assert_eq!(
        (width, height),
        (orig_w, orig_h),
        "a style-only edit must not change the rendered slide's own pixel dimensions"
    );

    let background = (original_pixels[0], original_pixels[1], original_pixels[2]);
    let ink_before = count_non_background_pixels(&original_pixels, background);
    let ink_after = count_non_background_pixels(&edited_pixels, background);
    assert!(
        ink_after > ink_before,
        "expected strictly more painted (non-background) pixels after adding \
         bold+underline to the target run; before={ink_before} after={ink_after}"
    );

    assert_ne!(
        original_pixels, edited_pixels,
        "the rendered pixels must actually change after a bold/italic/underline edit"
    );
}

/// The target run's own owning shape's resolved device-space pixel box
/// `(x_min, y_min, x_max, y_max)` — the real, unmodified
/// `resolve_slide_scene_with_theme` (production geometry resolution,
/// placeholder-chain-aware, the same function `render_slide_png_with_theme`
/// itself calls internally) plus `emu_to_px_scaled` (the exact EMU-to-px
/// conversion `xenon-raster`'s own renderer uses for every resolved
/// quantity it paints, `crates/xenon-raster/src/render.rs`'s own
/// `px_dimension`/quad-building call sites) — never a reimplemented or
/// guessed layout, so this crop always matches whatever the renderer
/// actually painted for this exact shape.
fn shape_px_aabb(pptx_bytes: &[u8], part_name: &str, shape_id: ObjectId) -> (u32, u32, u32, u32) {
    let scene_info = resolve_slide_scene_with_theme(pptx_bytes, part_name)
        .unwrap_or_else(|e| panic!("resolve_slide_scene_with_theme must succeed: {e}"));
    let shape = scene_info
        .scene
        .shapes
        .iter()
        .find(|s| s.id == shape_id)
        .expect("target shape resolves in the scene");
    let (min_x, min_y, max_x, max_y) = shape.device_aabb();
    (
        emu_to_px_scaled(min_x, SCALE_FX_ONE).max(0) as u32,
        emu_to_px_scaled(min_y, SCALE_FX_ONE).max(0) as u32,
        emu_to_px_scaled(max_x, SCALE_FX_ONE).max(0) as u32,
        emu_to_px_scaled(max_y, SCALE_FX_ONE).max(0) as u32,
    )
}

/// Count pixels whose RGB differs from `background`, restricted to the
/// axis-aligned box `(x_min, y_min, x_max, y_max)` (pixel coordinates,
/// `x_max`/`y_max` exclusive) — the same "how much ink is painted" measure
/// [`count_non_background_pixels`] already uses, scoped to one shape's own
/// resolved region instead of the whole image, so a change to one run's
/// font size is measured against the one shape that run actually lives in,
/// not diluted by (or confused with) every other shape on the slide.
fn count_non_background_pixels_in_box(
    pixels: &[u8],
    width: u32,
    height: u32,
    background: (u8, u8, u8),
    (x_min, y_min, x_max, y_max): (u32, u32, u32, u32),
) -> u64 {
    let mut count = 0u64;
    for y in y_min..y_max.min(height) {
        for x in x_min..x_max.min(width) {
            let idx = ((y * width + x) * 4) as usize;
            let p = (pixels[idx], pixels[idx + 1], pixels[idx + 2]);
            if p != background {
                count += 1;
            }
        }
    }
    count
}

/// `Test_Examples/pptx/poi_pptx2svg.pptx` slide 1's SAME target run as
/// [`real_file_edit_resolves_and_renders_the_new_run_color`] above
/// (`TARGET_CNVPR_ID`/`TARGET_PARAGRAPH`/`TARGET_RUN` — self-closing
/// `<a:rPr lang="en-US" sz="2000" dirty="0"/>`, an *already-authored*
/// `sz="2000"` this time, the "flip an existing value" case
/// `crates/xenon-model/tests/edit.rs`'s own
/// `round_trip_flips_an_already_authored_sz_value_in_place` covers
/// synthetically), this time its font size changed — first much larger,
/// then, from the same original bytes, much smaller — via
/// [`set_run_style_and_reserialize`]'s `size_centipt` field, proven through
/// the same two independent, completely unmodified, real engine read paths
/// every other test in this module uses:
///
/// (a) `Package::open` + `lift_part` + `xenon_core::text::
///     resolve_slide_text_runs` — the model-level resolver, whose
///     `ResolvedTextRun::sz_centipt` is the field that actually carries a
///     run's resolved size (not `resolve_slide_run_styles`, which only
///     carries bold/italic/underline/strike/baseline-shift). This shape
///     authors a real `a:normAutofit` shrink (confirmed live below: the
///     original authored `sz="2000"` resolves to `1700`, a 0.85 factor),
///     so the edited authored value is expected to resolve through that
///     *same* factor, not a bare pass-through — proving the edit reaches
///     the model through the engine's own real resolution chain, not just
///     a byte-level XML check;
/// (b) `xenon_core::render::render_slide_png_with_theme` — a real render,
///     proven changed by a strict increase (growing the run to `sz="6000"`)
///     or strict decrease (shrinking it to `sz="300"`) in total painted
///     ("non-background") pixels *within the edited run's own owning
///     shape's resolved box* ([`shape_px_aabb`]/
///     [`count_non_background_pixels_in_box`] — real production geometry
///     resolution, not a guessed crop), against that exact same original
///     count from the same starting bytes: a materially larger glyph
///     paints strictly more ink, a materially smaller one strictly less —
///     real, measured, size-direction-correct pixel evidence, not merely
///     "the rendered bytes differ somewhere."
#[test]
fn real_file_edit_sets_font_size_and_resolves_and_renders_the_change() {
    let Some(original) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };

    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let shape_id = ObjectId::derive_shape(&slide1, TARGET_CNVPR_ID);

    // Fixture precondition, checked live: the target run really does
    // already author sz="2000" and resolve (through this shape's own
    // authored a:normAutofit shrink) to sz_centipt 1700, not the bare 2000
    // -- so this test's own later "flip to 6000/300" assertions compare
    // against a real, measured baseline, not an assumed one.
    let original_resolved_sz = {
        let tree = xenon_xml::rawtree::RawTree::parse(
            package.part(&slide1).expect("slide1 part present").bytes(),
            &XmlLimits::default(),
        )
        .expect("slide1 parses");
        let mut diags = Vec::new();
        let lifted = lift_part(&tree, &slide1, &mut diags)
            .expect("lift_part must not hit E_INTERNAL")
            .expect("shape-bearing");
        let text_runs =
            resolve_slide_text_runs(&lifted.tree, &ClrMap::default(), &ColorScheme::default());
        let before = text_runs
            .iter()
            .find(|r| {
                r.shape_id == shape_id
                    && r.paragraph_index == TARGET_PARAGRAPH
                    && r.run_index == TARGET_RUN
            })
            .expect("target run resolves before the edit");
        before.sz_centipt
    };
    assert_eq!(
        original_resolved_sz, 1700,
        "fixture precondition: the target run's authored sz=\"2000\" must resolve to 1700 \
         (this shape's own real a:normAutofit fontScale, 85%) before this test's own edits"
    );

    let original_render = render_slide_png_with_theme(&original, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);
    let background = (original_pixels[0], original_pixels[1], original_pixels[2]);
    let shape_box = shape_px_aabb(&original, &slide1, shape_id);
    let original_ink_in_shape =
        count_non_background_pixels_in_box(&original_pixels, orig_w, orig_h, background, shape_box);

    // ---------------------------------------------------------- GROW case
    let grown = set_run_style_and_reserialize(
        &original,
        &slide1,
        shape_id,
        TARGET_PARAGRAPH,
        TARGET_RUN,
        RunStyleEdit {
            size_centipt: Some(6000),
            ..RunStyleEdit::default()
        },
    )
    .unwrap_or_else(|e| panic!("grow edit must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    let grown_package = open_package(&grown);
    assert!(
        grown_package.diagnostics().is_empty(),
        "unexpected diagnostics opening the grown package: {:?}",
        grown_package.diagnostics()
    );
    let grown_part = grown_package.part(&slide1).expect("slide1 part present");
    let grown_tree = xenon_xml::rawtree::RawTree::parse(grown_part.bytes(), &XmlLimits::default())
        .expect("grown slide1 parses");
    let mut grown_diags = Vec::new();
    let grown_lifted = lift_part(&grown_tree, &slide1, &mut grown_diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(
        grown_diags.is_empty(),
        "unexpected lift diagnostics: {grown_diags:?}"
    );
    let grown_text_runs = resolve_slide_text_runs(
        &grown_lifted.tree,
        &ClrMap::default(),
        &ColorScheme::default(),
    );
    let grown_run = grown_text_runs
        .iter()
        .find(|r| {
            r.shape_id == shape_id
                && r.paragraph_index == TARGET_PARAGRAPH
                && r.run_index == TARGET_RUN
        })
        .expect("target run resolves after the grow edit");
    assert_eq!(
        grown_run.sz_centipt, 5100,
        "resolve_slide_text_runs must report sz_centipt scaled through this shape's own \
         85% normAutofit factor (6000 authored -> 5100 resolved), not the bare authored value"
    );
    assert_eq!(
        grown_run.text, "The Paragraphs and Rich Formatting portion of the ",
        "the run's own text must be completely unchanged by a size-only edit"
    );

    // -------------------------------------------------------- proof (b)
    let grown_render = render_slide_png_with_theme(&grown, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("grown render must succeed: {e}"));
    let (grown_w, grown_h, grown_pixels) = decode_png(&grown_render);
    assert_eq!(
        (grown_w, grown_h),
        (orig_w, orig_h),
        "a size-only edit must not change the rendered slide's own pixel dimensions"
    );
    let grown_ink_in_shape =
        count_non_background_pixels_in_box(&grown_pixels, grown_w, grown_h, background, shape_box);
    assert!(
        grown_ink_in_shape > original_ink_in_shape,
        "expected strictly more painted (non-background) pixels within the target run's \
         own owning shape after growing it from sz=2000 to sz=6000; \
         before={original_ink_in_shape} after={grown_ink_in_shape}"
    );

    // -------------------------------------------------------- SHRINK case
    // From the SAME original bytes (not the grown ones) -- an independent
    // edit, proving the direction of the pixel-count change tracks the
    // direction of the size change, not just "any edit adds ink."
    let shrunk = set_run_style_and_reserialize(
        &original,
        &slide1,
        shape_id,
        TARGET_PARAGRAPH,
        TARGET_RUN,
        RunStyleEdit {
            size_centipt: Some(300),
            ..RunStyleEdit::default()
        },
    )
    .unwrap_or_else(|e| panic!("shrink edit must succeed: {e}"));

    let shrunk_package = open_package(&shrunk);
    assert!(
        shrunk_package.diagnostics().is_empty(),
        "unexpected diagnostics opening the shrunk package: {:?}",
        shrunk_package.diagnostics()
    );
    let shrunk_part = shrunk_package.part(&slide1).expect("slide1 part present");
    let shrunk_tree =
        xenon_xml::rawtree::RawTree::parse(shrunk_part.bytes(), &XmlLimits::default())
            .expect("shrunk slide1 parses");
    let mut shrunk_diags = Vec::new();
    let shrunk_lifted = lift_part(&shrunk_tree, &slide1, &mut shrunk_diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(
        shrunk_diags.is_empty(),
        "unexpected lift diagnostics: {shrunk_diags:?}"
    );
    let shrunk_text_runs = resolve_slide_text_runs(
        &shrunk_lifted.tree,
        &ClrMap::default(),
        &ColorScheme::default(),
    );
    let shrunk_run = shrunk_text_runs
        .iter()
        .find(|r| {
            r.shape_id == shape_id
                && r.paragraph_index == TARGET_PARAGRAPH
                && r.run_index == TARGET_RUN
        })
        .expect("target run resolves after the shrink edit");
    assert_eq!(
        shrunk_run.sz_centipt, 255,
        "resolve_slide_text_runs must report sz_centipt scaled through this shape's own \
         85% normAutofit factor (300 authored -> 255 resolved)"
    );

    let shrunk_render = render_slide_png_with_theme(&shrunk, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("shrunk render must succeed: {e}"));
    let (shrunk_w, shrunk_h, shrunk_pixels) = decode_png(&shrunk_render);
    assert_eq!(
        (shrunk_w, shrunk_h),
        (orig_w, orig_h),
        "a size-only edit must not change the rendered slide's own pixel dimensions"
    );
    let shrunk_ink_in_shape = count_non_background_pixels_in_box(
        &shrunk_pixels,
        shrunk_w,
        shrunk_h,
        background,
        shape_box,
    );
    assert!(
        shrunk_ink_in_shape < original_ink_in_shape,
        "expected strictly fewer painted (non-background) pixels within the target run's \
         own owning shape after shrinking it from sz=2000 to sz=300; \
         before={original_ink_in_shape} after={shrunk_ink_in_shape}"
    );

    assert_ne!(
        original_pixels, grown_pixels,
        "the rendered pixels must actually change after growing the run's font size"
    );
    assert_ne!(
        original_pixels, shrunk_pixels,
        "the rendered pixels must actually change after shrinking the run's font size"
    );
}

/// `Test_Examples/pptx/poi_pptx2svg.pptx` slide 1's "Right Arrow 2" shape
/// (`p:cNvPr id="3"`), the first-ever SHAPE-level (not run-level) real-file
/// proof this module ships — every test above this one edits a text run's
/// own `a:rPr`; this one edits the shape's own `p:spPr/a:xfrm` via
/// [`set_shape_transform_and_reserialize`]. The fixture's own real,
/// already-authored `<a:xfrm><a:off x="1775044" y="6157207"/><a:ext
/// cx="1317844" cy="484632"/></a:xfrm>` (hand-verified directly against the
/// fixture's raw `ppt/slides/slide1.xml` before writing this test — see
/// `TARGET_ORIGINAL_OFF`/`TARGET_ORIGINAL_EXT` below) is moved AND resized
/// in one [`set_shape_transform_and_reserialize`] call, proven through the
/// same two-independent-real-read-path discipline every test in this
/// module uses:
///
/// (a) `Package::open` + `lift_part` — the model-level read path, confirming
///     the shape's own resolved `a:off`/`a:ext` (via [`crate::tree::Xfrm::
///     off_emu`]/`ext_emu`, reached through `ShapeNode::Shape`/`sp_pr`/
///     `xfrm`) are exactly the new values, and that every OTHER shape on
///     the slide (proven via [`resolve_slide_scene_with_theme`]'s own full
///     scene, not just the one target) keeps the exact same resolved
///     device-space box it had before the edit;
/// (b) `xenon_core::render::render_slide_png_with_theme` — a real render,
///     proven changed by real pixel evidence scoped to the shape's own
///     resolved device-space box **at each of its two positions**
///     ([`resolve_slide_scene_with_theme`] + `xenon_layout::math::
///     emu_to_px_scaled`, the exact conversion the renderer itself uses,
///     not a reimplemented one, the same [`shape_px_aabb`] helper every
///     size-edit test above already uses): the arrow's own ink is present
///     in its ORIGINAL box before the edit and gone (or drastically
///     reduced — antialiasing/neighboring shapes can leave a stray pixel
///     or two) after; conversely, its NEW box has essentially no ink
///     before the edit (nothing else occupies that region) and real ink
///     after — real, measured, direction-correct proof the shape actually
///     moved, not merely "some pixels somewhere changed."
#[test]
fn real_file_edit_moves_and_resizes_a_shape_and_resolves_and_renders_the_change() {
    let Some(original) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };

    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let shape_id = ObjectId::derive_shape(&slide1, 3);

    const TARGET_ORIGINAL_OFF: (i64, i64) = (1_775_044, 6_157_207);
    const TARGET_ORIGINAL_EXT: (i64, i64) = (1_317_844, 484_632);
    const TARGET_NEW_OFF: (i64, i64) = (500_000, 500_000);
    const TARGET_NEW_EXT: (i64, i64) = (2_000_000, 800_000);

    // Fixture precondition, checked live (not just asserted in a comment):
    // the target shape really does already author exactly this a:xfrm
    // before this test's own edit.
    {
        let tree = xenon_xml::rawtree::RawTree::parse(
            package.part(&slide1).expect("slide1 part present").bytes(),
            &XmlLimits::default(),
        )
        .expect("slide1 parses");
        let mut diags = Vec::new();
        let lifted = lift_part(&tree, &slide1, &mut diags)
            .expect("lift_part must not hit E_INTERNAL")
            .expect("shape-bearing");
        let shape = lifted
            .tree
            .shapes
            .iter()
            .find_map(|n| match n {
                xenon_model::tree::ShapeNode::Shape(s)
                | xenon_model::tree::ShapeNode::Connector(s)
                    if s.id == shape_id =>
                {
                    Some(s)
                }
                _ => None,
            })
            .expect("target shape resolves before the edit");
        let xfrm = shape
            .sp_pr
            .as_ref()
            .expect("shape has p:spPr")
            .xfrm
            .as_ref()
            .expect("shape has a:xfrm");
        assert_eq!(
            (xfrm.off_emu().x, xfrm.off_emu().y),
            TARGET_ORIGINAL_OFF,
            "fixture precondition: Right Arrow 2's own authored a:off"
        );
        assert_eq!(
            (xfrm.ext_emu().cx, xfrm.ext_emu().cy),
            TARGET_ORIGINAL_EXT,
            "fixture precondition: Right Arrow 2's own authored a:ext"
        );
    }

    let original_render = render_slide_png_with_theme(&original, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);
    let background = (original_pixels[0], original_pixels[1], original_pixels[2]);

    let original_box = shape_px_aabb(&original, &slide1, shape_id);

    let edited = set_shape_transform_and_reserialize(
        &original,
        &slide1,
        shape_id,
        ShapeTransformEdit {
            off: Some(TARGET_NEW_OFF),
            ext: Some(TARGET_NEW_EXT),
            ..ShapeTransformEdit::default()
        },
    )
    .unwrap_or_else(|e| panic!("shape-transform edit must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    let edited_package = open_package(&edited);
    assert!(
        edited_package.diagnostics().is_empty(),
        "unexpected diagnostics opening the edited package: {:?}",
        edited_package.diagnostics()
    );
    let part = edited_package.part(&slide1).expect("slide1 part present");
    let tree = xenon_xml::rawtree::RawTree::parse(part.bytes(), &XmlLimits::default())
        .expect("edited slide1 parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, &slide1, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    let shape = lifted
        .tree
        .shapes
        .iter()
        .find_map(|n| match n {
            xenon_model::tree::ShapeNode::Shape(s) | xenon_model::tree::ShapeNode::Connector(s)
                if s.id == shape_id =>
            {
                Some(s)
            }
            _ => None,
        })
        .expect("target shape resolves after the edit");
    let xfrm = shape
        .sp_pr
        .as_ref()
        .expect("shape still has p:spPr")
        .xfrm
        .as_ref()
        .expect("shape still has a:xfrm");
    assert_eq!(
        (xfrm.off_emu().x, xfrm.off_emu().y),
        TARGET_NEW_OFF,
        "the model must resolve the shape's own new position"
    );
    assert_eq!(
        (xfrm.ext_emu().cx, xfrm.ext_emu().cy),
        TARGET_NEW_EXT,
        "the model must resolve the shape's own new size"
    );

    // Every OTHER shape on the slide must resolve to the exact same
    // device-space box it had before the edit -- proven through the real,
    // full scene resolver, not just checked in isolation for the target.
    let original_scene = resolve_slide_scene_with_theme(&original, &slide1)
        .unwrap_or_else(|e| panic!("original scene resolve must succeed: {e}"));
    let edited_scene = resolve_slide_scene_with_theme(&edited, &slide1)
        .unwrap_or_else(|e| panic!("edited scene resolve must succeed: {e}"));
    assert_eq!(
        original_scene.scene.shapes.len(),
        edited_scene.scene.shapes.len(),
        "a shape-transform edit must not add or remove any shape"
    );
    for before in &original_scene.scene.shapes {
        if before.id == shape_id {
            continue;
        }
        let after = edited_scene
            .scene
            .shapes
            .iter()
            .find(|s| s.id == before.id)
            .expect("every other shape must still resolve after the edit");
        assert_eq!(
            before.device_aabb(),
            after.device_aabb(),
            "shape {:?}: must resolve to the exact same device-space box, unaffected by an \
             edit targeting a completely different shape",
            before.id
        );
    }

    // -------------------------------------------------------- proof (b)
    let edited_render = render_slide_png_with_theme(&edited, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("edited render must succeed: {e}"));
    let (edited_w, edited_h, edited_pixels) = decode_png(&edited_render);
    assert_eq!(
        (edited_w, edited_h),
        (orig_w, orig_h),
        "a shape-transform edit must not change the rendered slide's own pixel dimensions"
    );

    let new_box = shape_px_aabb(&edited, &slide1, shape_id);
    assert_ne!(
        original_box, new_box,
        "the shape's own resolved device-space box must actually change"
    );

    let ink_old_box_before = count_non_background_pixels_in_box(
        &original_pixels,
        orig_w,
        orig_h,
        background,
        original_box,
    );
    let ink_old_box_after = count_non_background_pixels_in_box(
        &edited_pixels,
        edited_w,
        edited_h,
        background,
        original_box,
    );
    let ink_new_box_before =
        count_non_background_pixels_in_box(&original_pixels, orig_w, orig_h, background, new_box);
    let ink_new_box_after =
        count_non_background_pixels_in_box(&edited_pixels, edited_w, edited_h, background, new_box);

    assert!(
        ink_old_box_before > 0,
        "sanity: the arrow's own ORIGINAL box must have real ink before the edit"
    );
    assert!(
        ink_old_box_after < ink_old_box_before,
        "expected strictly less ink in the arrow's OWN ORIGINAL box after moving it away; \
         before={ink_old_box_before} after={ink_old_box_after}"
    );
    assert!(
        ink_new_box_after > ink_new_box_before,
        "expected strictly more ink in the arrow's OWN NEW box after moving it there; \
         before={ink_new_box_before} after={ink_new_box_after}"
    );
    assert!(
        ink_new_box_after > 0,
        "sanity: the arrow's own NEW box must have real ink after the edit"
    );

    assert_ne!(
        original_pixels, edited_pixels,
        "the rendered pixels must actually change after moving and resizing the shape"
    );
}

/// `Test_Examples/pptx/poi_pptx2svg.pptx` slide 1's SAME target run as
/// [`real_file_edit_resolves_and_renders_the_new_run_color`] above
/// (`TARGET_CNVPR_ID`/`TARGET_PARAGRAPH`/`TARGET_RUN` — self-closing
/// `<a:rPr lang="en-US" sz="2000" dirty="0"/>`, whose own `a:t` carries the
/// fixture's real pangram-shaped text), this time the run's own TEXT
/// CONTENT changed via [`set_run_text_and_reserialize`] — the standalone
/// precursor to the frozen `set_run_text` op this crate's own
/// `xenon_model::edit` module doc comment already names — proven through
/// the same two independent, completely unmodified, real engine read
/// paths every other test in this module uses:
///
/// (a) `Package::open` + `lift_part` + `xenon_core::text::
///     resolve_slide_text_runs` — the model-level text resolver, confirming
///     the resolved text is EXACTLY the new string (not merely "changed");
/// (b) `xenon_core::render::render_slide_png_with_theme` — a real render,
///     proven changed by (i) a strictly different total painted-pixel
///     count within the run's own owning shape's own resolved box (the
///     new text is deliberately a different length from the original, so
///     word-wrapping/line count visibly changes too — a real, observable
///     side effect this specific fixture's own text-wrapping feature would
///     otherwise mask) and (ii) the raw pixel buffers no longer matching
///     at all.
#[test]
fn real_file_edit_sets_run_text_and_resolves_and_renders_the_change() {
    let Some(original) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };

    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let shape_id = ObjectId::derive_shape(&slide1, TARGET_CNVPR_ID);

    const NEW_TEXT: &str =
        "REPLACED: the quick brown fox jumps over the lazy dog, again and again, many times over!";

    // Sanity: confirm the fixture's own original text before the edit,
    // checked live (not just asserted in a comment), and that the
    // replacement is deliberately a different length.
    let original_text = {
        let tree = xenon_xml::rawtree::RawTree::parse(
            package.part(&slide1).expect("slide1 part present").bytes(),
            &XmlLimits::default(),
        )
        .expect("slide1 parses");
        let mut diags = Vec::new();
        let lifted = lift_part(&tree, &slide1, &mut diags)
            .expect("lift_part must not hit E_INTERNAL")
            .expect("shape-bearing");
        let text_runs =
            resolve_slide_text_runs(&lifted.tree, &ClrMap::default(), &ColorScheme::default());
        let before = text_runs
            .iter()
            .find(|r| {
                r.shape_id == shape_id
                    && r.paragraph_index == TARGET_PARAGRAPH
                    && r.run_index == TARGET_RUN
            })
            .expect("target run resolves before the edit");
        before.text.clone()
    };
    assert_ne!(
        original_text, NEW_TEXT,
        "fixture precondition: the replacement text must actually differ from the original"
    );
    assert_ne!(
        original_text.len(),
        NEW_TEXT.len(),
        "fixture precondition: the replacement text must be a different length, so \
         word-wrapping/line count visibly changes too, not merely different characters"
    );

    let original_render = render_slide_png_with_theme(&original, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);
    let background = (original_pixels[0], original_pixels[1], original_pixels[2]);
    let shape_box = shape_px_aabb(&original, &slide1, shape_id);
    let original_ink_in_shape =
        count_non_background_pixels_in_box(&original_pixels, orig_w, orig_h, background, shape_box);

    let edited = set_run_text_and_reserialize(
        &original,
        &slide1,
        shape_id,
        TARGET_PARAGRAPH,
        TARGET_RUN,
        NEW_TEXT,
    )
    .unwrap_or_else(|e| panic!("edit must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    let edited_package = open_package(&edited);
    assert!(
        edited_package.diagnostics().is_empty(),
        "unexpected diagnostics opening the edited package: {:?}",
        edited_package.diagnostics()
    );
    let part = edited_package.part(&slide1).expect("slide1 part present");
    let tree = xenon_xml::rawtree::RawTree::parse(part.bytes(), &XmlLimits::default())
        .expect("edited slide1 parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, &slide1, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");

    let text_runs =
        resolve_slide_text_runs(&lifted.tree, &ClrMap::default(), &ColorScheme::default());
    let target_run = text_runs
        .iter()
        .find(|r| {
            r.shape_id == shape_id
                && r.paragraph_index == TARGET_PARAGRAPH
                && r.run_index == TARGET_RUN
        })
        .expect("target run resolves after the edit");
    assert_eq!(
        target_run.text, NEW_TEXT,
        "resolve_slide_text_runs must report exactly the newly-set text"
    );

    // -------------------------------------------------------- proof (b)
    let edited_render = render_slide_png_with_theme(&edited, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("edited render must succeed: {e}"));
    let (edited_w, edited_h, edited_pixels) = decode_png(&edited_render);
    assert_eq!(
        (edited_w, edited_h),
        (orig_w, orig_h),
        "a text-only edit must not change the rendered slide's own pixel dimensions"
    );

    let edited_ink_in_shape = count_non_background_pixels_in_box(
        &edited_pixels,
        edited_w,
        edited_h,
        background,
        shape_box,
    );
    assert_ne!(
        edited_ink_in_shape, original_ink_in_shape,
        "expected a different amount of painted ink within the target run's own owning \
         shape after replacing its text with a different-length string; \
         before={original_ink_in_shape} after={edited_ink_in_shape}"
    );

    assert_ne!(
        original_pixels, edited_pixels,
        "the rendered pixels must actually change after a text edit"
    );
}

/// `Test_Examples/pptx/lo_sd_group.pptx` slide 1's `p:grpSp id="5"`
/// ("Group 4"), containing a real, nested `p:sp` `id="6"` ("Freeform 5")
/// with real, human-authored text ("Old IT" / "Expense/cost center" /
/// "Tactical", hand-verified directly against the fixture's raw
/// `ppt/slides/slide1.xml` before writing this test) — the first real-file
/// proof of the task that extended all four edit kinds' own reach through
/// `p:grpSp`: every test above this one in this module targets a TOP-LEVEL
/// shape; this one targets a shape one `p:grpSp` level deep, through the
/// exact same [`set_run_text_and_reserialize`] entry point, no new API
/// surface.
///
/// **Honest note on the real fixture's own structure**, checked directly
/// against the raw XML, not assumed from the task description: slide 1 of
/// this fixture actually has TWO separate top-level `p:grpSp` groups —
/// `id="11"` ("Group 10", containing `id="12"`/`id="13"`/`id="14"`,
/// unrelated "Values"/"Enablers"/"Capabilities" content) and `id="5"`
/// ("Group 4", containing `id="6"`/`id="7"`) — and no group nests inside
/// another group anywhere on this slide. `id="6"` ("Freeform 5") really is
/// present with exactly the text this doc comment names, nested one level
/// inside a real `p:grpSp` (`id="5"`), which is what this test needs; the
/// two-levels-deep case is already covered by the synthetic fixture in
/// `crates/xenon-model/tests/edit.rs`
/// (`round_trip_group_nested_two_levels_deep_run_text_edit_proves_genuine_recursion`).
///
/// Proven through the same two independent, completely unmodified, real
/// engine read paths every other test in this module uses:
///
/// (a) `Package::open` + `lift_part` + `xenon_core::text::
///     resolve_slide_text_runs` — the model-level text resolver (already
///     recursion-aware for READING, `collect_text_runs`'s own
///     `ShapeNode::Group` arm predates this task — what this test actually
///     proves is the NEW *write*-side reach lands correctly, confirmed
///     through that same already-existing read path);
/// (b) `xenon_core::render::render_slide_png_with_theme` — a real render,
///     proven changed by real pixel evidence scoped to the shape's own
///     resolved device-space box, through the group's own transform
///     ([`shape_px_aabb`] — the exact same helper every top-level
///     transform/size test above already uses, here proving it also
///     resolves correctly for a shape reached through a group). **Not**
///     [`count_non_background_pixels_in_box`] — checked live, and flagged
///     honestly rather than silently swapped without explanation: `id="6"`
///     ("Freeform 5") authors a real, opaque `a:solidFill val="FF0000"`
///     covering almost its entire own box, so nearly every pixel inside it
///     already counts as "non-background" against the page's own
///     background regardless of the text painted on top — the before/after
///     "non-background" counts came out bit-for-bit equal (41412 either
///     way) even though the two renders are provably different. This test
///     instead uses [`count_differing_pixels_in_box`], a direct before/
///     after pixel-value comparison scoped to the same box, which needs no
///     assumption about what "background" means inside a filled shape.
#[test]
fn real_file_group_nested_edit_sets_run_text_and_resolves_and_renders_the_change() {
    let Some(original) = test_examples_pptx_or_skip("lo_sd_group.pptx") else {
        return;
    };

    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let shape_id = ObjectId::derive_shape(&slide1, 6);

    const GROUP_TARGET_PARAGRAPH: u32 = 0;
    const GROUP_TARGET_RUN: u32 = 0;
    const NEW_TEXT: &str = "XENON GROUP EDIT";

    // Fixture precondition, checked live (not just asserted in a comment):
    // the target shape's own first run really does start as "Old IT", and
    // shape 6 really is NOT a top-level shape on p:spTree at all -- it is
    // only reachable by descending into a p:grpSp, confirming this is a
    // genuine test of the group-nested reach this task adds, not something
    // the pre-existing top-level-only find_shape_mut could already do.
    let original_text = {
        let tree = xenon_xml::rawtree::RawTree::parse(
            package.part(&slide1).expect("slide1 part present").bytes(),
            &XmlLimits::default(),
        )
        .expect("slide1 parses");
        let mut diags = Vec::new();
        let lifted = lift_part(&tree, &slide1, &mut diags)
            .expect("lift_part must not hit E_INTERNAL")
            .expect("shape-bearing");
        assert!(
            !lifted.tree.shapes.iter().any(|n| n.id() == shape_id),
            "fixture precondition: shape 6 must NOT be a top-level shape on p:spTree -- \
             it must only be reachable through a p:grpSp"
        );
        let text_runs =
            resolve_slide_text_runs(&lifted.tree, &ClrMap::default(), &ColorScheme::default());
        let before = text_runs
            .iter()
            .find(|r| {
                r.shape_id == shape_id
                    && r.paragraph_index == GROUP_TARGET_PARAGRAPH
                    && r.run_index == GROUP_TARGET_RUN
            })
            .expect("target run resolves before the edit, through the group");
        before.text.clone()
    };
    assert_eq!(
        original_text, "Old IT",
        "fixture precondition: shape 6's own first run's text"
    );

    let original_render = render_slide_png_with_theme(&original, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);
    let shape_box = shape_px_aabb(&original, &slide1, shape_id);

    let edited = set_run_text_and_reserialize(
        &original,
        &slide1,
        shape_id,
        GROUP_TARGET_PARAGRAPH,
        GROUP_TARGET_RUN,
        NEW_TEXT,
    )
    .unwrap_or_else(|e| panic!("group-nested edit must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    let edited_package = open_package(&edited);
    assert!(
        edited_package.diagnostics().is_empty(),
        "unexpected diagnostics opening the edited package: {:?}",
        edited_package.diagnostics()
    );
    let part = edited_package.part(&slide1).expect("slide1 part present");
    let tree = xenon_xml::rawtree::RawTree::parse(part.bytes(), &XmlLimits::default())
        .expect("edited slide1 parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, &slide1, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");

    let text_runs =
        resolve_slide_text_runs(&lifted.tree, &ClrMap::default(), &ColorScheme::default());
    let target_run = text_runs
        .iter()
        .find(|r| {
            r.shape_id == shape_id
                && r.paragraph_index == GROUP_TARGET_PARAGRAPH
                && r.run_index == GROUP_TARGET_RUN
        })
        .expect("target run resolves after the edit, through the group");
    assert_eq!(
        target_run.text, NEW_TEXT,
        "resolve_slide_text_runs must report exactly the newly-set text"
    );

    // Every OTHER shape on the slide -- including its own group sibling
    // (id 7, "New IT", same p:grpSp) and the whole SEPARATE sibling group
    // (id 11 and its own children) -- must resolve to the exact same
    // device-space box, unaffected by an edit targeting one shape nested
    // inside a completely different group.
    let original_scene = resolve_slide_scene_with_theme(&original, &slide1)
        .unwrap_or_else(|e| panic!("original scene resolve must succeed: {e}"));
    let edited_scene = resolve_slide_scene_with_theme(&edited, &slide1)
        .unwrap_or_else(|e| panic!("edited scene resolve must succeed: {e}"));
    assert_eq!(
        original_scene.scene.shapes.len(),
        edited_scene.scene.shapes.len(),
        "a text-only edit must not add or remove any shape"
    );
    for before in &original_scene.scene.shapes {
        if before.id == shape_id {
            continue;
        }
        let after = edited_scene
            .scene
            .shapes
            .iter()
            .find(|s| s.id == before.id)
            .expect("every other shape must still resolve after the edit");
        assert_eq!(
            before.device_aabb(),
            after.device_aabb(),
            "shape {:?}: must resolve to the exact same device-space box, unaffected by an \
             edit targeting a completely different (group-nested) shape",
            before.id
        );
    }

    // -------------------------------------------------------- proof (b)
    let edited_render = render_slide_png_with_theme(&edited, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("edited render must succeed: {e}"));
    let (edited_w, edited_h, edited_pixels) = decode_png(&edited_render);
    assert_eq!(
        (edited_w, edited_h),
        (orig_w, orig_h),
        "a text-only edit must not change the rendered slide's own pixel dimensions"
    );

    let diff_in_shape_box = count_differing_pixels_in_box(
        &original_pixels,
        &edited_pixels,
        edited_w,
        edited_h,
        shape_box,
    );
    assert!(
        diff_in_shape_box > 0,
        "expected at least one differing pixel within the target run's own owning \
         (group-nested) shape's resolved box after replacing its text; got 0 -- the new \
         text apparently painted nowhere inside the shape's own box"
    );

    assert_ne!(
        original_pixels, edited_pixels,
        "the rendered pixels must actually change after a group-nested text edit"
    );
}

/// Count pixel positions within the axis-aligned box `(x_min, y_min,
/// x_max, y_max)` (pixel coordinates, `x_max`/`y_max` exclusive) whose RGB
/// differs between two same-dimensioned pixel buffers — a direct before/
/// after comparison, unlike [`count_non_background_pixels_in_box`] (which
/// assumes the box's own "background" is the whole image's own corner-
/// sampled color): that assumption breaks for a shape whose own fill
/// already occupies almost the entire box (see
/// [`real_file_group_nested_edit_sets_run_text_and_resolves_and_renders_the_change`]'s
/// own doc comment for the real case that motivated this), where nearly
/// every in-box pixel already reads "non-background" before AND after,
/// making that measure blind to a real change. This measure needs no such
/// assumption — it is exactly right regardless of what the shape's own
/// fill is.
fn count_differing_pixels_in_box(
    before: &[u8],
    after: &[u8],
    width: u32,
    height: u32,
    (x_min, y_min, x_max, y_max): (u32, u32, u32, u32),
) -> u64 {
    let mut count = 0u64;
    for y in y_min..y_max.min(height) {
        for x in x_min..x_max.min(width) {
            let idx = ((y * width + x) * 4) as usize;
            if before[idx..idx + 4] != after[idx..idx + 4] {
                count += 1;
            }
        }
    }
    count
}

/// RN-REQ-16 extended to text — the exact gap this run closes, flagged
/// honestly by the eighty-seventh/eighty-ninth runs' own `docs/
/// PROGRESS.md` entries: a shape's own outline already rotated correctly
/// through the real render pipeline, but before this fix its own text ran
/// off into invisibility (confirmed via the real `xenon` CLI: rendering
/// this exact fixture rotated 90 degrees produced a completely blank
/// canvas — the shape's own text landed at a device-space `y` position
/// well above the canvas's own top edge, silently clipped away by the
/// rasterizer).
///
/// Uses the committed `corpus/00_smoke/ascii-text.pptx` fixture (D19,
/// always present — unlike `Test_Examples/`, no graceful skip is needed)
/// and the already-proven [`set_shape_transform_and_reserialize`]
/// primitive to rotate its one real shape 90 degrees, exactly the same
/// fixture and angle the eighty-seventh run's own real-CLI evidence used
/// for the write primitive itself. Rather than a hand-derived pixel-
/// position oracle, this compares the SAME rotated shape rendered with
/// its real authored text against the identical rotated shape with its
/// text emptied (via the already-proven [`set_run_text_and_reserialize`]
/// primitive) — the real, unmodified [`render_slide_png_with_theme`]
/// entry point, twice, differing only in whether the shape's one run has
/// any text at all. This isolates exactly the property under test (does
/// this shape's own TEXT paint visible ink once rotated?) from the
/// already-correct, unrelated outline-rotation behavior, which is
/// present identically in both renders and therefore cancels out of the
/// comparison.
#[test]
fn real_file_rotated_shapes_own_text_paints_visible_ink_not_smeared_off_canvas() {
    let original = corpus_pptx("ascii-text.pptx");
    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let shape_id = ObjectId::derive_shape(&slide1, 2);

    let rotated = set_shape_transform_and_reserialize(
        &original,
        &slide1,
        shape_id,
        ShapeTransformEdit {
            rot_60kdeg: Some(5_400_000), // 90 degrees clockwise
            ..ShapeTransformEdit::default()
        },
    )
    .unwrap_or_else(|e| panic!("shape-transform edit must succeed: {e}"));

    // The rotated shape's own true device AABB (RN-REQ-16's already-
    // correct geometry, unaffected by this fix) -- a wide, short local
    // box (6096000 x 1143000 EMU) rotated 90 degrees must become
    // genuinely NARROW and TALL in device space, the fixture precondition
    // this test's own "text must land inside a narrow box" reasoning
    // depends on.
    let (min_x, min_y, max_x, max_y) = shape_px_aabb(&rotated, &slide1, shape_id);
    assert!(
        max_x > min_x && max_y > min_y,
        "rotated shape's own device AABB must be non-degenerate: ({min_x},{min_y})..\
         ({max_x},{max_y})"
    );
    assert!(
        (max_y - min_y) > (max_x - min_x) * 2,
        "a wide/short box rotated 90 degrees must become genuinely tall/narrow in \
         device space (fixture precondition, unrelated to this fix): \
         width={} height={}",
        max_x - min_x,
        max_y - min_y
    );

    let rotated_no_text = set_run_text_and_reserialize(&rotated, &slide1, shape_id, 0, 0, "")
        .unwrap_or_else(|e| panic!("run-text edit must succeed: {e}"));

    let rotated_png = render_slide_png_with_theme(&rotated, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("rotated render must succeed: {e}"));
    let rotated_no_text_png = render_slide_png_with_theme(&rotated_no_text, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("rotated (no text) render must succeed: {e}"));

    let (w, h, rotated_pixels) = decode_png(&rotated_png);
    let (w2, h2, rotated_no_text_pixels) = decode_png(&rotated_no_text_png);
    assert_eq!(
        (w, h),
        (w2, h2),
        "both renders share the same slide dimensions"
    );
    let background = (rotated_pixels[0], rotated_pixels[1], rotated_pixels[2]);

    let with_text_ink = count_non_background_pixels(&rotated_pixels, background);
    let without_text_ink = count_non_background_pixels(&rotated_no_text_pixels, background);

    // `without_text_ink` is just the shape's own already-correct rotated
    // outline (a thin hairline rectangle) -- a small, roughly-constant
    // amount of ink regardless of this fix. The discriminating property
    // this test exists to prove: with the real authored pangram text
    // ("The quick brown fox jumps over the lazy dog 0123456789.")
    // restored, ink must increase SUBSTANTIALLY, not just by a stray
    // antialiasing pixel or two -- proving the text itself is genuinely,
    // visibly painted on the rotated shape, not silently clipped away
    // (the exact old bug, confirmed by this same test failing before this
    // fix landed -- see this test's own doc comment). `1.5x` is a real,
    // empirically-measured floor (this fixture's own actual ratio is
    // ~2.25x, `with_text=4810 without_text=2142` -- re-measured directly
    // against this real fixture, not assumed), not a round guessed number.
    assert!(
        with_text_ink > without_text_ink + without_text_ink / 2,
        "a rotated shape's own real text must paint substantially more ink than its bare \
         rotated outline alone: with_text={with_text_ink} without_text={without_text_ink}"
    );

    // And, the same property stated the other way around: the majority of
    // the WITH-TEXT render's own ink must fall inside the shape's own true
    // rotated device AABB (a generous margin tolerates the font's own
    // ascent/descent overshoot past the box's own exact edges) -- not
    // smeared axis-aligned far outside it, the exact old bug's own
    // geometric signature (see this crate's `xenon_raster::render`'s own
    // `glyph_run_paints_inside_its_own_rotated_shapes_true_device_aabb_not_smeared_axis_aligned`
    // unit test for the same property proven at the library level).
    const MARGIN_PX: u32 = 20;
    let (bx_min, by_min, bx_max, by_max) = (
        min_x.saturating_sub(MARGIN_PX),
        min_y.saturating_sub(MARGIN_PX),
        (max_x + MARGIN_PX).min(w),
        (max_y + MARGIN_PX).min(h),
    );
    let ink_inside_aabb = count_non_background_pixels_in_box(
        &rotated_pixels,
        w,
        h,
        background,
        (bx_min, by_min, bx_max, by_max),
    );
    assert!(
        ink_inside_aabb * 2 > u64::try_from(with_text_ink).unwrap_or(0),
        "the majority of a rotated shape's own text ink must fall inside its true rotated \
         device AABB (+- {MARGIN_PX}px margin): inside={ink_inside_aabb} total={with_text_ink}"
    );
}

/// `xenon_model::loss::detect_losses` (SPEC-03 Algorithm IO-A4) against a
/// REAL, tracked, always-present corpus fixture (`corpus/00_smoke/
/// ascii-text.pptx`, D19) rather than a synthetic hand-built one -- the
/// same fixture and the same 90-degree rotation edit
/// [`real_file_rotated_shapes_own_text_paints_visible_ink_not_smeared_off_canvas`]
/// already proves renders correctly, run instead through the loss
/// detector: a completely clean explained/unexplained result is expected
/// on genuine `.pptx` bytes, not just the synthetic ZIP fixtures
/// `crates/xenon-model/tests/loss.rs` otherwise relies on entirely.
#[test]
fn real_file_shape_rotation_edit_is_a_clean_explained_result_under_the_loss_detector() {
    let original = corpus_pptx("ascii-text.pptx");
    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let shape_id = ObjectId::derive_shape(&slide1, 2);

    let rotated = set_shape_transform_and_reserialize(
        &original,
        &slide1,
        shape_id,
        ShapeTransformEdit {
            rot_60kdeg: Some(5_400_000), // 90 degrees clockwise
            ..ShapeTransformEdit::default()
        },
    )
    .unwrap_or_else(|e| panic!("shape-transform edit must succeed: {e}"));

    let summary = detect_losses(
        &original,
        &rotated,
        &slide1,
        Some(EditTarget::Shape { shape_id }),
        &[EditOpKind::ShapeRotationSet],
    )
    .unwrap_or_else(|e| panic!("detect_losses must succeed against a real fixture: {e}"));

    assert!(
        summary.unexplained.is_empty(),
        "a real-file rotation edit must be fully explained by its own contract, found \
         unexplained rows: {:?}",
        summary.unexplained
    );
    assert!(
        !summary.explained.is_empty(),
        "detect_losses must have found and explained a real structural delta, not \
         trivially passed on an empty one"
    );
}

// ---------------------------------------------- add-shape real-file e2e tests
//
// `xenon_model::edit::add_shape_and_reserialize` -- this crate's first-ever
// CREATE primitive (every write primitive proven above this section only
// ever MUTATES a run/shape that already exists on a real fixture; this one
// instead inserts a brand-new one). Same real-file, two-independent-read-
// path discipline every test above this section already uses.

/// `corpus/00_smoke/ascii-text.pptx` (D19, always present) already
/// authors exactly one real shape, `p:cNvPr id="2"` ("TextBox 1", at
/// `a:off x="914400" y="914400"` / `a:ext cx="6096000" cy="1143000"`,
/// hand-verified directly against the fixture's raw `ppt/slides/
/// slide1.xml` before writing this test) -- so the correct minted id here
/// is deterministically `3`. The new shape is placed at `y=3_500_000`,
/// well clear of the existing shape's own `y` range
/// (`914_400..2_057_400`), so the two never overlap in device space --
/// the pixel evidence below depends on that non-overlap to be
/// unambiguous.
#[test]
fn real_file_add_shape_inserts_and_renders_a_new_rectangle_on_ascii_text_pptx() {
    let original = corpus_pptx("ascii-text.pptx");
    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    const NEW_OFF: (i64, i64) = (1_000_000, 3_500_000);
    const NEW_EXT: (i64, i64) = (3_000_000, 1_500_000);
    const NEW_TEXT: &str = "Brand New Shape";

    let original_render = render_slide_png_with_theme(&original, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);
    let background = (original_pixels[0], original_pixels[1], original_pixels[2]);

    let (edited, new_id) = add_shape_and_reserialize(
        &original,
        &slide1,
        NewShapeSpec {
            kind: NewShapeKind::Rectangle,
            off: NEW_OFF,
            ext: NEW_EXT,
            text: Some(NEW_TEXT.to_string()),
            name: None,
        },
    )
    .unwrap_or_else(|e| panic!("add_shape_and_reserialize must succeed: {e}"));

    assert_eq!(
        new_id,
        ObjectId::derive_shape(&slide1, 3),
        "this fixture's own existing max cNvPr id is 2, so the minted id must be 3"
    );

    // -------------------------------------------------------- proof (a)
    // The model-level read path, via a completely fresh open/lift of the
    // edited bytes -- the engine's own real read path, unaware this file
    // was ever edited.
    let edited_package = open_package(&edited);
    assert!(
        edited_package.diagnostics().is_empty(),
        "unexpected diagnostics opening the edited package: {:?}",
        edited_package.diagnostics()
    );
    let part = edited_package.part(&slide1).expect("slide1 part present");
    let tree = xenon_xml::rawtree::RawTree::parse(part.bytes(), &XmlLimits::default())
        .expect("edited slide1 parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, &slide1, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    let new_shape = lifted
        .tree
        .shapes
        .iter()
        .find_map(|n| match n {
            xenon_model::tree::ShapeNode::Shape(s) if s.id == new_id => Some(s),
            _ => None,
        })
        .expect("the newly-created shape must be findable at the top level after the edit");
    assert_eq!(new_shape.cnvpr_id, 3);
    assert_eq!(new_shape.name, "Rectangle 3");
    let xfrm = new_shape
        .sp_pr
        .as_ref()
        .expect("has p:spPr")
        .xfrm
        .as_ref()
        .expect("has a:xfrm");
    assert_eq!((xfrm.off_emu().x, xfrm.off_emu().y), NEW_OFF);
    assert_eq!((xfrm.ext_emu().cx, xfrm.ext_emu().cy), NEW_EXT);
    assert_eq!(
        new_shape.body.as_ref().unwrap().paragraphs[0].runs[0].text,
        NEW_TEXT
    );

    // The pre-existing shape must resolve completely unaffected, through
    // the SAME model-level text resolver every earlier test in this file
    // uses -- proof this create primitive does not perturb what was
    // already on the slide.
    let text_runs =
        resolve_slide_text_runs(&lifted.tree, &ClrMap::default(), &ColorScheme::default());
    let pre_existing = text_runs
        .iter()
        .find(|r| r.shape_id == ObjectId::derive_shape(&slide1, 2))
        .expect("pre-existing shape's own run still resolves");
    assert_eq!(
        pre_existing.text, "The quick brown fox jumps over the lazy dog 0123456789.",
        "the pre-existing shape's own text must be completely unchanged"
    );

    // Full-scene proof: exactly one shape added, the pre-existing one's
    // own resolved device box completely unchanged.
    let original_scene = resolve_slide_scene_with_theme(&original, &slide1)
        .unwrap_or_else(|e| panic!("original scene resolve must succeed: {e}"));
    let edited_scene = resolve_slide_scene_with_theme(&edited, &slide1)
        .unwrap_or_else(|e| panic!("edited scene resolve must succeed: {e}"));
    assert_eq!(
        edited_scene.scene.shapes.len(),
        original_scene.scene.shapes.len() + 1,
        "exactly one shape must have been added"
    );
    let pre_existing_id = ObjectId::derive_shape(&slide1, 2);
    let before_box = original_scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == pre_existing_id)
        .expect("pre-existing shape resolves in the original scene")
        .device_aabb();
    let after_box = edited_scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == pre_existing_id)
        .expect("pre-existing shape still resolves in the edited scene")
        .device_aabb();
    assert_eq!(
        before_box, after_box,
        "the pre-existing shape's own resolved device box must be completely unaffected"
    );

    // -------------------------------------------------------- proof (b)
    let edited_render = render_slide_png_with_theme(&edited, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("edited render must succeed: {e}"));
    let (edited_w, edited_h, edited_pixels) = decode_png(&edited_render);
    assert_eq!(
        (edited_w, edited_h),
        (orig_w, orig_h),
        "adding a shape must not change the rendered slide's own pixel dimensions"
    );

    let new_shape_box = shape_px_aabb(&edited, &slide1, new_id);
    let ink_before = count_non_background_pixels_in_box(
        &original_pixels,
        orig_w,
        orig_h,
        background,
        new_shape_box,
    );
    let ink_after = count_non_background_pixels_in_box(
        &edited_pixels,
        edited_w,
        edited_h,
        background,
        new_shape_box,
    );
    assert_eq!(
        ink_before, 0,
        "sanity: nothing occupied the new shape's own box before the edit"
    );
    assert!(
        ink_after > 0,
        "expected real painted ink (the new shape's own text glyphs -- it authors no \
         fill/line of its own, so the renderer paints no outline for it) within its own \
         resolved box after the edit; got 0"
    );

    assert_ne!(
        original_pixels, edited_pixels,
        "the rendered pixels must actually change after adding a shape"
    );
}

/// `corpus/00_smoke/minimal.pptx` (D19, always present) has a
/// completely EMPTY `p:spTree` -- zero shapes at all (hand-verified
/// directly against the fixture's raw `ppt/slides/slide1.xml` before
/// writing this test: only `p:nvGrpSpPr`/`p:grpSpPr`, no `p:sp` anywhere)
/// -- the real, tracked example [`mint_next_cnvpr_id`]'s own doc comment
/// in `xenon-model/src/edit.rs` cites for its own "mint 2, not 1" rule.
/// This is the real-fixture counterpart of `xenon-model`'s own synthetic
/// `add_shape_on_an_empty_shape_tree_mints_id_2_not_1` test, extended all
/// the way through a real render: the ORIGINAL render must be
/// (essentially) pure background everywhere, since there is nothing on
/// the slide to paint; the EDITED render must show real ink exactly where
/// the newly-inserted shape now sits.
#[test]
fn real_file_add_shape_on_a_shapeless_slide_paints_where_there_was_nothing() {
    let original = corpus_pptx("minimal.pptx");
    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    // Fixture precondition, checked live: genuinely zero shapes.
    {
        let tree = xenon_xml::rawtree::RawTree::parse(
            package.part(&slide1).expect("slide1 part present").bytes(),
            &XmlLimits::default(),
        )
        .expect("slide1 parses");
        let mut diags = Vec::new();
        let lifted = lift_part(&tree, &slide1, &mut diags)
            .expect("lift_part must not hit E_INTERNAL")
            .expect("shape-bearing (even with zero shapes -- p:cSld/p:spTree is still present)");
        assert!(
            lifted.tree.shapes.is_empty(),
            "fixture precondition: minimal.pptx's own slide1 must have zero shapes"
        );
    }

    const NEW_OFF: (i64, i64) = (2_000_000, 2_000_000);
    const NEW_EXT: (i64, i64) = (4_000_000, 2_000_000);

    let original_render = render_slide_png_with_theme(&original, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);
    let background = (original_pixels[0], original_pixels[1], original_pixels[2]);
    assert_eq!(
        count_non_background_pixels(&original_pixels, background),
        0,
        "fixture precondition: an empty slide must render as pure background everywhere"
    );

    let (edited, new_id) = add_shape_and_reserialize(
        &original,
        &slide1,
        NewShapeSpec {
            kind: NewShapeKind::Ellipse,
            off: NEW_OFF,
            ext: NEW_EXT,
            text: Some("Hello Empty Slide".to_string()),
            name: None,
        },
    )
    .unwrap_or_else(|e| panic!("add_shape_and_reserialize must succeed: {e}"));

    assert_eq!(
        new_id,
        ObjectId::derive_shape(&slide1, 2),
        "an empty shape tree must mint id 2, never 1 (id 1 is the tree root's own cNvPr)"
    );

    let edited_render = render_slide_png_with_theme(&edited, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("edited render must succeed: {e}"));
    let (edited_w, edited_h, edited_pixels) = decode_png(&edited_render);
    assert_eq!((edited_w, edited_h), (orig_w, orig_h));

    let ink_after = count_non_background_pixels(&edited_pixels, background);
    assert!(
        ink_after > 0,
        "expected real painted ink somewhere in the render after adding a shape to a \
         previously completely empty slide; got 0"
    );

    let new_shape_box = shape_px_aabb(&edited, &slide1, new_id);
    let ink_in_new_box = count_non_background_pixels_in_box(
        &edited_pixels,
        edited_w,
        edited_h,
        background,
        new_shape_box,
    );
    assert!(
        ink_in_new_box > 0,
        "the new ink must specifically fall within the new shape's own resolved device box"
    );

    assert_ne!(original_pixels, edited_pixels);
}

/// **Round-trip usability proof, extended all the way through a real
/// render**: the shape [`add_shape_and_reserialize`] creates on a REAL
/// fixture must be a genuinely first-class, addressable member of the
/// model -- concretely proved by layering an EXISTING, independent write
/// primitive ([`set_run_text_and_reserialize`]) on top of it, against the
/// id [`add_shape_and_reserialize`] itself returned, on the RESULT bytes
/// of the create call, and then confirming the SECOND edit's own effect
/// is visible in a real render too (not just resolvable at the model
/// level -- the same "two independent real read paths" discipline every
/// other test in this file applies to a plain mutation, applied here to
/// a CREATE followed by a MUTATE).
#[test]
fn real_file_add_shape_then_set_run_text_and_reserialize_renders_the_replacement() {
    let original = corpus_pptx("ascii-text.pptx");
    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    let (created, new_id) = add_shape_and_reserialize(
        &original,
        &slide1,
        NewShapeSpec {
            kind: NewShapeKind::TextBox,
            off: (1_000_000, 3_500_000),
            ext: (4_000_000, 1_500_000),
            text: Some("Short".to_string()),
            name: None,
        },
    )
    .unwrap_or_else(|e| panic!("add_shape_and_reserialize must succeed: {e}"));

    let created_render = render_slide_png_with_theme(&created, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("created render must succeed: {e}"));
    let (cw, ch, created_pixels) = decode_png(&created_render);
    let background = (created_pixels[0], created_pixels[1], created_pixels[2]);
    let shape_box = shape_px_aabb(&created, &slide1, new_id);
    let ink_short =
        count_non_background_pixels_in_box(&created_pixels, cw, ch, background, shape_box);

    const REPLACED_TEXT: &str =
        "A substantially longer replacement string that wraps across multiple lines";
    let retyped = set_run_text_and_reserialize(&created, &slide1, new_id, 0, 0, REPLACED_TEXT)
        .unwrap_or_else(|e| panic!("set_run_text_and_reserialize must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    let retyped_package = open_package(&retyped);
    let part = retyped_package.part(&slide1).expect("slide1 part present");
    let tree = xenon_xml::rawtree::RawTree::parse(part.bytes(), &XmlLimits::default())
        .expect("retyped slide1 parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, &slide1, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    let text_runs =
        resolve_slide_text_runs(&lifted.tree, &ClrMap::default(), &ColorScheme::default());
    let target_run = text_runs
        .iter()
        .find(|r| r.shape_id == new_id && r.paragraph_index == 0 && r.run_index == 0)
        .expect("target run resolves after the follow-up edit");
    assert_eq!(target_run.text, REPLACED_TEXT);

    // -------------------------------------------------------- proof (b)
    let retyped_render = render_slide_png_with_theme(&retyped, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("retyped render must succeed: {e}"));
    let (rw, rh, retyped_pixels) = decode_png(&retyped_render);
    assert_eq!((rw, rh), (cw, ch));
    let ink_replaced =
        count_non_background_pixels_in_box(&retyped_pixels, rw, rh, background, shape_box);

    assert_ne!(
        ink_short, ink_replaced,
        "a materially different (longer, multi-line) replacement string must paint a \
         different amount of ink within the same shape's own box; short={ink_short} \
         replaced={ink_replaced}"
    );
    assert_ne!(
        created_pixels, retyped_pixels,
        "the rendered pixels must actually change after the follow-up text edit"
    );
}

// -------------------------------------------- slide-background real-file e2e test
//
// `xenon_model::edit::set_slide_background_and_reserialize` -- this
// crate's first write primitive to touch `p:cSld`'s OWN direct children
// (`p:bg`, a SIBLING of `p:spTree`) rather than reaching into `p:spTree`
// itself. Same real-file, two-independent-read-path discipline every test
// above this section already uses: (a) `xenon_core::theme::bg_solid_fill`,
// the engine's own already-existing, completely independent
// slide-background color reader (predates this task, proven directly
// against a real `p:bgPr/a:solidFill` in `theme.rs`'s own test suite
// already), unaware this file was ever edited; (b) a real render, pixel
// evidence that the canvas's own background actually changed, with the
// pre-existing shape's own text ink still painting on top of it.

/// `corpus/00_smoke/ascii-text.pptx` (D19, always present) has no `p:bg`
/// at all on its own slide1 (hand-verified directly against the
/// fixture's raw `ppt/slides/slide1.xml`, and confirmed live below) --
/// so this exercises the FRESH-INSERT path specifically (the trickier of
/// this cluster's two splice shapes -- see
/// `xenon_model::emit::emit_part_with_bg`'s own doc comment) on a real,
/// already-used-elsewhere-in-this-suite fixture, not just a synthetic
/// one.
#[test]
fn real_file_background_edit_resolves_and_renders_the_new_color_over_existing_ink() {
    let original = corpus_pptx("ascii-text.pptx");
    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");

    // Fixture precondition, checked live: genuinely no p:bg yet.
    let original_tree = xenon_xml::rawtree::RawTree::parse(
        package.part(&slide1).expect("slide1 part present").bytes(),
        &XmlLimits::default(),
    )
    .expect("slide1 parses");
    let mut diags = Vec::new();
    let original_lifted = lift_part(&original_tree, &slide1, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    assert!(
        original_lifted.bg.is_none(),
        "fixture precondition: ascii-text.pptx's own slide1 must have no p:bg yet"
    );

    const NEW_HEX: &str = "7F3FBF";
    const NEW_RGB: (u8, u8, u8) = (0x7F, 0x3F, 0xBF);

    let original_render = render_slide_png_with_theme(&original, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);
    assert_eq!(
        count_pixels_matching(&original_pixels, NEW_RGB),
        0,
        "sanity: this unusual color must not already occur anywhere in the original render"
    );

    let edited = set_slide_background_and_reserialize(
        &original,
        &slide1,
        SlideBackgroundEdit::Solid {
            rgb_hex: NEW_HEX.to_string(),
        },
    )
    .unwrap_or_else(|e| panic!("set_slide_background_and_reserialize must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    // The model-level read path: xenon_core::theme's own already-existing,
    // completely independent slide-background reader, unaware this file
    // was ever edited.
    let edited_package = open_package(&edited);
    assert!(
        edited_package.diagnostics().is_empty(),
        "unexpected diagnostics opening the edited package: {:?}",
        edited_package.diagnostics()
    );
    let edited_tree = xenon_xml::rawtree::RawTree::parse(
        edited_package
            .part(&slide1)
            .expect("slide1 part present")
            .bytes(),
        &XmlLimits::default(),
    )
    .expect("edited slide1 parses");
    let resolved_fill = bg_solid_fill(&edited_tree)
        .expect("bg_solid_fill must resolve a direct color after the edit");
    assert_eq!(
        resolved_fill.base,
        FillColorRef::Srgb(xenon_core::theme::Rgb {
            r: 0x7F,
            g: 0x3F,
            b: 0xBF,
        }),
        "the engine's own independent background reader must see exactly the color this \
         primitive wrote"
    );

    let mut diags = Vec::new();
    let edited_lifted = lift_part(&edited_tree, &slide1, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    assert!(
        edited_lifted.bg.is_some(),
        "p:bg must now resolve as a typed child of the re-lifted part"
    );

    // The pre-existing shape's own text must resolve completely
    // unaffected, through the SAME model-level text resolver every
    // earlier test in this file uses.
    let text_runs = resolve_slide_text_runs(
        &edited_lifted.tree,
        &ClrMap::default(),
        &ColorScheme::default(),
    );
    let pre_existing = text_runs
        .iter()
        .find(|r| r.shape_id == ObjectId::derive_shape(&slide1, 2))
        .expect("pre-existing shape's own run still resolves");
    assert_eq!(
        pre_existing.text, "The quick brown fox jumps over the lazy dog 0123456789.",
        "the pre-existing shape's own text must be completely unchanged"
    );

    // -------------------------------------------------------- proof (b)
    let edited_render = render_slide_png_with_theme(&edited, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("edited render must succeed: {e}"));
    let (edited_w, edited_h, edited_pixels) = decode_png(&edited_render);
    assert_eq!(
        (edited_w, edited_h),
        (orig_w, orig_h),
        "changing the background must not change the rendered slide's own pixel dimensions"
    );

    let bg_pixel_count = count_pixels_matching(&edited_pixels, NEW_RGB);
    let total_pixels = (edited_w as usize) * (edited_h as usize);
    assert!(
        bg_pixel_count > total_pixels / 2,
        "the new background color must cover most of the canvas; got {bg_pixel_count} of \
         {total_pixels} pixels"
    );
    assert!(
        bg_pixel_count < total_pixels,
        "the pre-existing shape's own text must still paint SOME ink on top of the new \
         background -- not every pixel can be the flat background color; got {bg_pixel_count} \
         of {total_pixels}"
    );
    assert_ne!(
        original_pixels, edited_pixels,
        "the rendered pixels must actually change after the edit"
    );

    // Reverting to None must remove the direct fill again -- proving
    // SlideBackgroundEdit::None genuinely clears it, not merely a
    // stuck-on-the-last-color no-op.
    let reverted =
        set_slide_background_and_reserialize(&edited, &slide1, SlideBackgroundEdit::None)
            .unwrap_or_else(|e| panic!("revert to None must succeed: {e}"));
    let reverted_render = render_slide_png_with_theme(&reverted, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("reverted render must succeed: {e}"));
    let (_, _, reverted_pixels) = decode_png(&reverted_render);
    assert_eq!(
        count_pixels_matching(&reverted_pixels, NEW_RGB),
        0,
        "after reverting to None, the custom background color must be completely gone from \
         the render"
    );
}

// --------------------------------------------- delete/duplicate real-file e2e

/// `corpus/00_smoke/ascii-text.pptx` slide 1's only shape ("TextBox 1",
/// `p:cNvPr id="2"`) deleted via [`delete_shape_and_reserialize`], proven
/// through two independent, completely unmodified, real engine read
/// paths:
///
/// (a) `Package::open` + `lift_part` + `xenon_model::index::ModelIndex` --
///     the deleted shape's own id must no longer resolve anywhere in the
///     re-lifted part, nor in the resolved scene;
/// (b) `xenon_core::render::render_slide_png_with_theme` -- a real
///     render, proven changed by the shape's own resolved bounding box
///     (measured from the ORIGINAL scene, since the deleted shape no
///     longer resolves in the edited one to measure it from) going from
///     real painted ink to ZERO painted ink.
#[test]
fn real_file_delete_shape_removes_it_from_the_model_and_the_render() {
    let original = corpus_pptx("ascii-text.pptx");
    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let target_id = ObjectId::derive_shape(&slide1, 2);

    let original_render = render_slide_png_with_theme(&original, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);
    let background = (original_pixels[0], original_pixels[1], original_pixels[2]);
    let target_box = shape_px_aabb(&original, &slide1, target_id);
    let ink_before = count_non_background_pixels_in_box(
        &original_pixels,
        orig_w,
        orig_h,
        background,
        target_box,
    );
    assert!(
        ink_before > 0,
        "sanity: the target shape's own text must paint real ink before the edit"
    );

    let edited = delete_shape_and_reserialize(&original, &slide1, target_id)
        .unwrap_or_else(|e| panic!("delete_shape_and_reserialize must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    let edited_package = open_package(&edited);
    assert!(
        edited_package.diagnostics().is_empty(),
        "unexpected diagnostics opening the edited package: {:?}",
        edited_package.diagnostics()
    );
    let part = edited_package.part(&slide1).expect("slide1 part present");
    let tree = xenon_xml::rawtree::RawTree::parse(part.bytes(), &XmlLimits::default())
        .expect("edited slide1 parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, &slide1, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    assert!(
        xenon_model::index::ModelIndex::build(&lifted)
            .get(target_id)
            .is_none(),
        "the deleted shape must no longer resolve anywhere in the re-lifted part"
    );

    let edited_scene = resolve_slide_scene_with_theme(&edited, &slide1)
        .unwrap_or_else(|e| panic!("edited scene resolve must succeed: {e}"));
    assert!(
        edited_scene.scene.shapes.iter().all(|s| s.id != target_id),
        "the deleted shape must not appear in the resolved scene either"
    );

    // -------------------------------------------------------- proof (b)
    let edited_render = render_slide_png_with_theme(&edited, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("edited render must succeed: {e}"));
    let (edited_w, edited_h, edited_pixels) = decode_png(&edited_render);
    assert_eq!(
        (edited_w, edited_h),
        (orig_w, orig_h),
        "deleting a shape must not change the rendered slide's own pixel dimensions"
    );
    let ink_after = count_non_background_pixels_in_box(
        &edited_pixels,
        edited_w,
        edited_h,
        background,
        target_box,
    );
    assert_eq!(
        ink_after, 0,
        "the deleted shape's own former box must now be pure background -- no ink left \
         painted there"
    );
    assert_ne!(
        original_pixels, edited_pixels,
        "the rendered pixels must actually change after deleting the shape"
    );
}

/// The same fixture's same shape DUPLICATED via
/// [`duplicate_shape_and_reserialize`], the clone then moved to a
/// deliberately different position via
/// [`set_shape_transform_and_reserialize`] against the RETURNED id (the
/// same "layer an existing primitive on top of a freshly-created id"
/// composability [`add_shape_and_reserialize`]'s own e2e coverage already
/// proves, here proven for duplicate's own returned id instead) -- moving
/// the clone, rather than leaving it stacked exactly on top of the
/// original (an exact structural copy authors the identical `a:off`/
/// `a:ext`, by design), is what makes the render-level proof meaningful:
/// two shapes occupying the identical box would look pixel-identical to
/// one.
#[test]
fn real_file_duplicate_shape_then_move_the_clone_renders_two_separate_shapes() {
    let original = corpus_pptx("ascii-text.pptx");
    let package = open_package(&original);
    let slide1 = slide_part_names(&package)
        .into_iter()
        .find(|n| n.ends_with("slide1.xml"))
        .expect("slide1 present");
    let original_id = ObjectId::derive_shape(&slide1, 2);

    let original_render = render_slide_png_with_theme(&original, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);
    let background = (original_pixels[0], original_pixels[1], original_pixels[2]);

    let (duplicated, new_id) = duplicate_shape_and_reserialize(&original, &slide1, original_id)
        .unwrap_or_else(|e| panic!("duplicate_shape_and_reserialize must succeed: {e}"));
    assert_eq!(
        new_id,
        ObjectId::derive_shape(&slide1, 3),
        "this fixture's own existing max cNvPr id is 2, so the minted id must be 3"
    );

    // A deliberately different box, far from the original shape's own
    // authored position (914400, 914400) / (6096000, 1143000) -- see
    // ascii-text.pptx's own slide1.xml, hand-verified before writing this
    // test.
    const MOVED_OFF: (i64, i64) = (914_400, 4_500_000);
    let moved = set_shape_transform_and_reserialize(
        &duplicated,
        &slide1,
        new_id,
        ShapeTransformEdit {
            off: Some(MOVED_OFF),
            ..ShapeTransformEdit::default()
        },
    )
    .unwrap_or_else(|e| panic!("moving the clone via its own returned id must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    let moved_package = open_package(&moved);
    assert!(
        moved_package.diagnostics().is_empty(),
        "unexpected diagnostics opening the edited package: {:?}",
        moved_package.diagnostics()
    );
    let scene = resolve_slide_scene_with_theme(&moved, &slide1)
        .unwrap_or_else(|e| panic!("scene resolve must succeed: {e}"));
    assert_eq!(
        scene.scene.shapes.len(),
        2,
        "exactly one shape must have been added by the duplicate"
    );
    let original_still = scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == original_id)
        .expect("original shape still resolves");
    let clone_now = scene
        .scene
        .shapes
        .iter()
        .find(|s| s.id == new_id)
        .expect("cloned shape resolves under its own returned id");
    assert_ne!(
        original_still.device_aabb(),
        clone_now.device_aabb(),
        "after the move, the clone's own resolved box must differ from the original's"
    );

    // -------------------------------------------------------- proof (b)
    let moved_render = render_slide_png_with_theme(&moved, &slide1, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("moved render must succeed: {e}"));
    let (moved_w, moved_h, moved_pixels) = decode_png(&moved_render);
    assert_eq!((moved_w, moved_h), (orig_w, orig_h));

    let original_box = shape_px_aabb(&moved, &slide1, original_id);
    let clone_box = shape_px_aabb(&moved, &slide1, new_id);

    let ink_before_at_clone_box =
        count_non_background_pixels_in_box(&original_pixels, orig_w, orig_h, background, clone_box);
    let ink_after_at_clone_box =
        count_non_background_pixels_in_box(&moved_pixels, moved_w, moved_h, background, clone_box);
    assert_eq!(
        ink_before_at_clone_box, 0,
        "sanity: nothing occupied the clone's own NEW box before the edit"
    );
    assert!(
        ink_after_at_clone_box > 0,
        "the moved clone must paint real ink in its own new box"
    );

    let ink_after_at_original_box = count_non_background_pixels_in_box(
        &moved_pixels,
        moved_w,
        moved_h,
        background,
        original_box,
    );
    assert!(
        ink_after_at_original_box > 0,
        "the ORIGINAL shape's own box must still paint ink too -- duplicating and moving the \
         clone must not have moved the original itself"
    );

    assert_ne!(
        original_pixels, moved_pixels,
        "the rendered pixels must actually change"
    );
}
