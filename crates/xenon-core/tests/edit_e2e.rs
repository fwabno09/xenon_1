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
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_core::text::{resolve_slide_run_styles, resolve_slide_text_runs};
use xenon_core::theme::{ClrMap, ColorScheme};
use xenon_layout::color::ResolvedColor;
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::edit::{
    set_run_color_and_reserialize, set_run_style_and_reserialize, RunStyleEdit,
};
use xenon_model::lift::lift_part;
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

/// Same graceful-skip posture `render_e2e.rs`'s own `test_examples_pptx_or_skip`
/// uses: `Test_Examples/` is an ad hoc, untracked, not-rights-cleared local
/// corpus, absent on a fresh checkout/CI — this test degrades to a loud
/// `SKIPPED:` rather than failing the suite when it isn't populated.
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
    if !path.exists() {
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
        let styles_before = resolve_slide_run_styles(&lifted.tree);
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

    let styles_after = resolve_slide_run_styles(&lifted.tree);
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
