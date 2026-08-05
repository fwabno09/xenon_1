//! SPEC-16's first real acceptance-fixture protocol test for **TXT-FIT-1**
//! (`SPEC-16 S9`, `FONT-REQ-5`) — the autofit-scale acceptance row.
//! `font_conformance.rs` (this same directory) already covers a partial
//! instance of TXT-GLY-1; this file is a sibling, not an extension of it,
//! because it exercises a genuinely different mechanism
//! (`xenon_core::text`'s `a:normAutofit/@fontScale` relay) rather than
//! glyph shaping.
//!
//! **What this proves and does not prove — read before extending or
//! citing it.** Every SPEC-16 S9 row is written against a PowerPoint-
//! captured oracle (SPEC-13 CO-REQ-11) — **no such capture infrastructure
//! exists in this environment** (no licensed PowerPoint runner, no
//! capture VM; `docs/PROGRESS.md`'s own standing "CI has never run"
//! note). This test therefore does **not** claim TXT-FIT-1 passes in
//! full. It also does not, and cannot yet, exercise the *other* half of
//! FONT-REQ-5's own claim ("engine LR-A5 scale vs oracle-observed
//! effective scale within ±2.5%") because **this engine has no dynamic
//! LR-A5 autofit computation at all** — `xenon_core::text`'s own doc
//! comment states plainly that `a:normAutofit/@fontScale` is *relayed
//! verbatim* from whatever PowerPoint itself already baked into the
//! source XML, never computed here from real box-overflow. What *is*
//! proven, honestly and for real, against two new real corpus fixtures:
//!
//! 1. **Per-run, per-paragraph, shape-scoped scale application, in
//!    document order**, against a real fixture with two sibling shapes on
//!    one slide — one authored with `a:normAutofit fontScale="55500"`
//!    across two paragraphs of differently-sized runs, one with no
//!    autofit at all. The real engine pipeline (`xenon_core::text::
//!    resolve_slide_text_runs`, the exact function the render path calls)
//!    must scale *only* the first shape's own two runs (correctly, in
//!    order, with real half-away-from-zero rounding on the one non-exact
//!    quotient) while leaving the second shape's own two runs completely
//!    untouched, despite both being resolved in the very same call — the
//!    shape-scoping half of this claim has, until this test, only ever
//!    been exercised against hand-built synthetic trees inside
//!    `crates/xenon-core/src/text.rs`'s own unit tests, never a real
//!    parsed `.pptx`.
//! 2. **The scale reaches the actual shaped glyph stream, not just the
//!    numeric `sz_centipt` field** — the scaled shape's own run has a
//!    strictly smaller total glyph advance (summed EMU) than the
//!    unscaled control shape's textually-identical run.
//! 3. **A real, physically smaller rendered ink footprint** — the real
//!    CLI render entry point (`render_slide_by_index`) paints the
//!    autofit shape's identical text with a strictly smaller non-white
//!    bounding box (height *and* width) than its unscaled sibling, and
//!    repeat renders stay byte-identical.
//! 4. **No cross-call state leakage** — resolving a different, textually
//!    distinct real fixture into an already-populated result binding
//!    correctly overwrites it with the new fixture's own runs, not a
//!    stale mix (the standing "overwriting an already-populated value"
//!    test-coverage discipline this project's history requires).
//!
//! The two fixtures (`corpus/02_text/txt-fit-fontscale-shape-scope-
//! baseline.pptx`, `corpus/02_text/txt-fit-fontscale-render-shrink-
//! baseline.pptx`, manifests + expectation files alongside them) both
//! hand-author their own `a:normAutofit/@fontScale` — there is no CO-
//! REQ-11 capture to read one from (see each fixture's own manifest
//! `notes` field for the full honesty statement). The expectation files
//! use SPEC-13's own pre-existing closed-set `stored_font_scale` claim
//! kind for the first time in this repository (no new schema needed,
//! unlike `font_conformance.rs`'s own `glyph_advance_sequence` addition).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::render_slide_by_index;
use xenon_core::text::resolve_slide_text_runs;
use xenon_core::theme::{ClrMap, ColorScheme};
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{Shape, ShapeNode, ShapeTree};
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_pptx(bucket: &str, name: &str) -> Vec<u8> {
    fs::read(repo_root().join("corpus").join(bucket).join(name))
        .unwrap_or_else(|e| panic!("read corpus fixture {bucket}/{name}: {e}"))
}

fn shape_scope_fixture_bytes() -> Vec<u8> {
    corpus_pptx("02_text", "txt-fit-fontscale-shape-scope-baseline.pptx")
}

fn render_shrink_fixture_bytes() -> Vec<u8> {
    corpus_pptx("02_text", "txt-fit-fontscale-render-shrink-baseline.pptx")
}

/// Same open/enumerate/lift sequence every other `*_e2e.rs`/`font_
/// conformance.rs` file in this crate already carries its own copy of
/// (Rust integration-test binaries cannot share private helpers across
/// files). Returns the discovered slide part's own name alongside the
/// lifted tree so callers can independently recompute each shape's
/// [`ObjectId`] via [`ObjectId::derive_shape`] rather than hardcoding an
/// opaque hash.
fn lift_part_tree_with_name(bytes: &[u8]) -> (String, ShapeTree) {
    let package =
        Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let names = xenon_core::render::slide_part_names(&package);
    assert_eq!(names.len(), 1, "fixture must have exactly one slide part");
    let part_name = names[0].clone();
    let xml_limits = XmlLimits::default();
    let part = package.part(&part_name).expect("part exists");
    let tree = part.xml(&xml_limits).expect("valid xml");
    let mut diags = Vec::new();
    let lifted = xenon_model::lift::lift_part(tree, &part_name, &mut diags)
        .expect("lifts without an internal-invariant error")
        .expect("shape-bearing part")
        .tree;
    (part_name, lifted)
}

fn nth_shape(tree: &ShapeTree, index: usize) -> &Shape {
    let ShapeNode::Shape(shape) = &tree.shapes[index] else {
        panic!("tree.shapes[{index}] is not a plain p:sp shape");
    };
    shape
}

/// The fixture's own authored texts, pinned so a future edit to the
/// fixture source is caught immediately, by name, rather than as a
/// confusing downstream size/count mismatch.
const AUTOFIT_PARA0_TEXT: &str = "Falcon";
const AUTOFIT_PARA1_TEXT: &str = "Heavy";

/// `a:normAutofit@fontScale="55500"` (55.5%) authored on the first
/// shape only.
const FONT_SCALE_PCT1000: i64 = 55_500;

/// The fixture's two runs' own authored `a:rPr@sz`.
const PARA0_ORIGINAL_SZ: i32 = 3300;
const PARA1_ORIGINAL_SZ: i32 = 1800;

/// `round_half_away_from_zero(3300 * 55500 / 100000)` =
/// `round_half_away_from_zero(1831.5)` = `1832` — the one genuinely
/// non-exact quotient in this fixture (see the from-scratch
/// recomputation test below, which does not call the engine's own
/// `round_emu`).
const PARA0_SCALED_SZ: i32 = 1832;

/// `round_half_away_from_zero(1800 * 55500 / 100000)` =
/// `round_half_away_from_zero(999.0)` = `999` — exact quotient, included
/// as a clean contrast against [`PARA0_SCALED_SZ`]'s real rounding case.
const PARA1_SCALED_SZ: i32 = 999;

/// The one place this test independently recomputes the shape-scope
/// fixture's own scaled-size arithmetic from scratch — rational i128
/// arithmetic, not a call to `xenon_layout::math::round_emu` — so
/// [`PARA0_SCALED_SZ`]/[`PARA1_SCALED_SZ`] are provably not just
/// "whatever the engine happens to return today" copied verbatim into a
/// second location (the same discipline `font_conformance.rs`'s own
/// `expected_advance_emu_constant_matches_a_from_scratch_round_emu_
/// recomputation` test already established for the glyph-advance
/// claim).
fn hand_round_half_away_from_zero(original_sz_centipt: i32, scale_pct1000: i64) -> i32 {
    let num = i128::from(original_sz_centipt) * i128::from(scale_pct1000);
    let den = 100_000i128;
    let q = num / den;
    let r = num % den;
    let rounded = if r * 2 >= den { q + 1 } else { q };
    i32::try_from(rounded).expect("fits i32 for these small test values")
}

#[test]
fn hand_rolled_rounding_matches_the_pinned_scaled_size_constants() {
    assert_eq!(
        hand_round_half_away_from_zero(PARA0_ORIGINAL_SZ, FONT_SCALE_PCT1000),
        PARA0_SCALED_SZ,
        "3300 * 55.5% = 1831.5, half-away-from-zero rounds to 1832"
    );
    assert_eq!(
        hand_round_half_away_from_zero(PARA1_ORIGINAL_SZ, FONT_SCALE_PCT1000),
        PARA1_SCALED_SZ,
        "1800 * 55.5% = 999.0 exactly, no rounding needed"
    );
}

/// Both new expectation files (checked in alongside their fixtures, meant
/// for human review per SPEC-13's own documented format) must textually
/// mention every pinned number this test enforces — the same cheap,
/// dependency-free drift guard `font_conformance.rs`'s own consistency
/// test already established.
#[test]
fn checked_in_expectation_files_are_textually_consistent_with_this_tests_own_pinned_constants() {
    let shape_scope_path = repo_root()
        .join("corpus")
        .join("02_text")
        .join("txt-fit-fontscale-shape-scope-baseline.expect.json");
    let shape_scope_text = fs::read_to_string(&shape_scope_path)
        .unwrap_or_else(|e| panic!("read expectation file {}: {e}", shape_scope_path.display()));
    for needle in [
        FONT_SCALE_PCT1000.to_string(),
        PARA0_SCALED_SZ.to_string(),
        PARA1_SCALED_SZ.to_string(),
        PARA0_ORIGINAL_SZ.to_string(),
        PARA1_ORIGINAL_SZ.to_string(),
    ] {
        assert!(
            shape_scope_text.contains(&needle),
            "shape-scope expectation file must mention {needle}"
        );
    }
    assert!(shape_scope_text.contains(AUTOFIT_PARA0_TEXT));
    assert!(shape_scope_text.contains(AUTOFIT_PARA1_TEXT));

    let render_path = repo_root()
        .join("corpus")
        .join("02_text")
        .join("txt-fit-fontscale-render-shrink-baseline.expect.json");
    let render_text = fs::read_to_string(&render_path)
        .unwrap_or_else(|e| panic!("read expectation file {}: {e}", render_path.display()));
    assert!(render_text.contains(&FONT_SCALE_PCT1000.to_string()));
}

/// Structural check (order/shape-scoping, not just presence): exactly
/// two shapes, each with exactly two paragraphs of exactly one run,
/// lifted in authored document order with the exact authored text and
/// size.
#[test]
fn shape_scope_fixture_lifts_to_two_shapes_two_paragraphs_one_run_each_in_order() {
    let (_part_name, tree) = lift_part_tree_with_name(&shape_scope_fixture_bytes());
    assert_eq!(tree.shapes.len(), 2, "fixture authors exactly two shapes");

    // Both shapes author identical original sizes/text at the lift level
    // -- `a:normAutofit` scaling is applied later, during
    // `resolve_slide_text_runs`, never during the lift itself -- so both
    // shapes are expected to carry the same unscaled [3300, 1800] pair
    // here regardless of which one goes on to be scaled.
    let expected_sizes = [PARA0_ORIGINAL_SZ, PARA1_ORIGINAL_SZ];
    for shape_index in 0..2usize {
        let shape = nth_shape(&tree, shape_index);
        let body = shape.body.as_ref().expect("shape has a text body");
        assert_eq!(
            body.paragraphs.len(),
            2,
            "shape {shape_index} is authored with exactly two paragraphs"
        );
        for (p_index, expected_sz) in expected_sizes.iter().enumerate() {
            let runs = &body.paragraphs[p_index].runs;
            assert_eq!(
                runs.len(),
                1,
                "shape {shape_index} paragraph {p_index} is authored with exactly one run"
            );
            assert_eq!(
                runs[0].r_pr.as_ref().and_then(|p| p.sz_centipt),
                Some(*expected_sz),
                "shape {shape_index} paragraph {p_index}'s own authored a:rPr@sz must survive the lift unchanged"
            );
        }
    }
    let shape0 = nth_shape(&tree, 0);
    let shape0_body = shape0.body.as_ref().unwrap();
    assert_eq!(shape0_body.paragraphs[0].runs[0].text, AUTOFIT_PARA0_TEXT);
    assert_eq!(shape0_body.paragraphs[1].runs[0].text, AUTOFIT_PARA1_TEXT);
    let shape1 = nth_shape(&tree, 1);
    let shape1_body = shape1.body.as_ref().unwrap();
    assert_eq!(shape1_body.paragraphs[0].runs[0].text, AUTOFIT_PARA0_TEXT);
    assert_eq!(shape1_body.paragraphs[1].runs[0].text, AUTOFIT_PARA1_TEXT);
}

/// The core protocol test: resolving the whole slide in one call must
/// scale only the first (autofit) shape's own two runs, in order, and
/// must leave the second (control) shape's own two runs completely
/// untouched — the shape-scoping half of TXT-FIT-1/FONT-REQ-5's claim,
/// against a real fixture rather than a synthetic tree.
#[test]
fn resolve_slide_text_runs_scales_only_the_autofit_shapes_own_runs_in_order() {
    let (part_name, tree) = lift_part_tree_with_name(&shape_scope_fixture_bytes());
    let runs = resolve_slide_text_runs(&tree, &ClrMap::default(), &ColorScheme::default());
    assert_eq!(
        runs.len(),
        4,
        "two shapes, two paragraphs each, one run each -- exactly four resolved entries"
    );

    let autofit_shape_id = ObjectId::derive_shape(&part_name, 2);
    let control_shape_id = ObjectId::derive_shape(&part_name, 3);
    assert_ne!(
        autofit_shape_id, control_shape_id,
        "sanity: the two authored cNvPr ids must derive to distinct ObjectIds"
    );

    // Document order: shape A's two runs, then shape B's two runs.
    assert_eq!(runs[0].shape_id, autofit_shape_id);
    assert_eq!(runs[0].paragraph_index, 0);
    assert_eq!(runs[0].run_index, 0);
    assert_eq!(runs[0].text, AUTOFIT_PARA0_TEXT);
    assert_eq!(
        runs[0].sz_centipt, PARA0_SCALED_SZ,
        "shape A's first run must be scaled by the shape's own fontScale, rounded half-away-from-zero"
    );

    assert_eq!(runs[1].shape_id, autofit_shape_id);
    assert_eq!(runs[1].paragraph_index, 1);
    assert_eq!(runs[1].run_index, 0);
    assert_eq!(runs[1].text, AUTOFIT_PARA1_TEXT);
    assert_eq!(
        runs[1].sz_centipt, PARA1_SCALED_SZ,
        "shape A's second run must also be scaled, by the same shape-level factor"
    );

    assert_eq!(runs[2].shape_id, control_shape_id);
    assert_eq!(runs[2].paragraph_index, 0);
    assert_eq!(runs[2].run_index, 0);
    assert_eq!(runs[2].text, AUTOFIT_PARA0_TEXT);
    assert_eq!(
        runs[2].sz_centipt, PARA0_ORIGINAL_SZ,
        "shape B has no a:normAutofit at all -- its own run must pass through completely \
         unscaled, despite being resolved in the very same call right after shape A's scaled runs"
    );

    assert_eq!(runs[3].shape_id, control_shape_id);
    assert_eq!(runs[3].paragraph_index, 1);
    assert_eq!(runs[3].run_index, 0);
    assert_eq!(runs[3].text, AUTOFIT_PARA1_TEXT);
    assert_eq!(
        runs[3].sz_centipt, PARA1_ORIGINAL_SZ,
        "shape B's second run must also stay unscaled -- no leakage from shape A's fontScale"
    );

    // The scale must reach the actual shaped glyph stream, not just the
    // numeric sz_centipt field: the scaled run's total glyph advance
    // (summed EMU) must be strictly smaller than the unscaled control
    // run's, for textually identical runs ("Heavy" in both shapes).
    let scaled_total_advance: i64 = runs[1].glyphs_emu.iter().map(|g| g.x_advance).sum();
    let unscaled_total_advance: i64 = runs[3].glyphs_emu.iter().map(|g| g.x_advance).sum();
    assert!(
        !runs[1].glyphs_emu.is_empty() && !runs[3].glyphs_emu.is_empty(),
        "both 'Heavy' runs must actually shape to a non-empty glyph list"
    );
    assert!(
        scaled_total_advance < unscaled_total_advance,
        "the autofit-scaled run's total glyph advance ({scaled_total_advance} EMU) must be \
         strictly smaller than the textually-identical unscaled control run's \
         ({unscaled_total_advance} EMU) -- the scale must reach real shaped output, not just \
         the sz_centipt field"
    );
}

/// The standing "overwriting an already-populated value, not just
/// filling an absent one" test-coverage discipline: resolve a different,
/// textually distinct real fixture (the already-existing, already-
/// approved `00_smoke/ascii-text.pptx` pangram) into a `let mut` binding
/// first, then resolve this module's own shape-scope fixture into the
/// same binding -- the second, overwriting call must reflect only the
/// second fixture's own four runs, not a stale mix of the first
/// fixture's one 55-glyph pangram run.
#[test]
fn resolving_the_shape_scope_fixture_into_an_already_populated_binding_fully_overwrites_it() {
    let pangram_bytes = corpus_pptx("00_smoke", "ascii-text.pptx");
    let (_pangram_part, pangram_tree) = lift_part_tree_with_name(&pangram_bytes);
    let mut runs =
        resolve_slide_text_runs(&pangram_tree, &ClrMap::default(), &ColorScheme::default());
    assert_eq!(runs.len(), 1);
    assert!(
        runs[0].text.starts_with("The quick brown fox"),
        "sanity: the first call really did resolve the pangram fixture"
    );
    assert_eq!(
        runs[0].glyphs_emu.len(),
        55,
        "the pangram's own 55 characters"
    );

    // Overwrite, not append: same binding, different fixture.
    let (part_name, tree) = lift_part_tree_with_name(&shape_scope_fixture_bytes());
    runs = resolve_slide_text_runs(&tree, &ClrMap::default(), &ColorScheme::default());

    assert_eq!(
        runs.len(),
        4,
        "the overwritten result must reflect only the second fixture's own four runs, not a \
         stale mix with the pangram's one run"
    );
    let autofit_shape_id = ObjectId::derive_shape(&part_name, 2);
    assert_eq!(runs[0].shape_id, autofit_shape_id);
    assert_eq!(runs[0].text, AUTOFIT_PARA0_TEXT);
    assert_eq!(runs[0].sz_centipt, PARA0_SCALED_SZ);
    assert!(
        !runs
            .iter()
            .any(|r| r.text.starts_with("The quick brown fox")),
        "no trace of the first fixture's pangram text may survive the overwrite"
    );
}

/// Same PNG-decoding helper `font_conformance.rs`'s own copy provides
/// (each `*_e2e.rs`/`font_conformance*.rs` file in this crate carries its
/// own small copy -- Rust integration-test binaries cannot share private
/// helpers across files).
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

/// Non-white bounding box restricted to a closed pixel rectangle
/// `[x0, x1) x [y0, y1)` -- lets one rendered slide hold two side-by-side
/// shapes and measure each one's own *interior* ink independently.
///
/// **Why interior, not the shape's full box**: this render pipeline
/// currently paints a hardcoded default hairline stroke around *every*
/// shape that does not resolve its own line color (`xenon_core::render`'s
/// own `SlideSceneWithFills::strokes` doc comment: "shapes without a
/// resolvable line color at any chain level are simply absent, and the
/// renderer keeps its existing hardcoded-black stroke default for
/// them") -- an explicit `a:ln><a:noFill/>` does not suppress this, only
/// `ShapeNode::GraphicFrame` (which has no `p:spPr` at all) is filtered
/// out of it. Both this fixture's shapes are plain `p:sp` rects, so both
/// get this same default border, sitting almost exactly at each shape's
/// own box edge -- a naive whole-box (or whole-half-of-image) non-white
/// scan would measure that identical, size-independent border rectangle
/// on both sides and never see the real text ink underneath it at all
/// (confirmed empirically while developing this test: a whole-box scan
/// returned the *identical* 473x121px bounding box for both the scaled
/// and unscaled shape). Insetting well inside the box excludes the
/// border and leaves only the genuine glyph ink.
fn non_white_bbox_in_rect(
    width: u32,
    height: u32,
    pixels: &[u8],
    x0: u32,
    x1: u32,
    y0: u32,
    y1: u32,
) -> Option<(u32, u32, u32, u32)> {
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;
    for y in y0..y1.min(height) {
        for x in x0..x1.min(width) {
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
    if found {
        Some((min_x, min_y, max_x, max_y))
    } else {
        None
    }
}

/// One shape's own authored EMU box (matching this fixture's own
/// `a:xfrm`), converted to a pixel rectangle via the documented RN-INV-2
/// mapping ([`xenon_layout::math::emu_to_px`]), inset by [`BORDER_INSET_PX`]
/// on every side to exclude the default hairline border described on
/// [`non_white_bbox_in_rect`].
const BORDER_INSET_PX: i64 = 12;

fn shape_interior_px_rect(
    off_x_emu: i64,
    off_y_emu: i64,
    ext_cx_emu: i64,
    ext_cy_emu: i64,
) -> (u32, u32, u32, u32) {
    let x0 = xenon_layout::math::emu_to_px(off_x_emu) + BORDER_INSET_PX;
    let y0 = xenon_layout::math::emu_to_px(off_y_emu) + BORDER_INSET_PX;
    let x1 = xenon_layout::math::emu_to_px(off_x_emu + ext_cx_emu) - BORDER_INSET_PX;
    let y1 = xenon_layout::math::emu_to_px(off_y_emu + ext_cy_emu) - BORDER_INSET_PX;
    (
        u32::try_from(x0).expect("positive"),
        u32::try_from(y0).expect("positive"),
        u32::try_from(x1).expect("positive"),
        u32::try_from(y1).expect("positive"),
    )
}

/// Ties the arithmetic-level proof above to something actually
/// observable: the real render pipeline (`render_slide_by_index`, the
/// exact function `xenon render`'s CLI entry point calls) must paint the
/// autofit shape's identical text with a strictly smaller non-white
/// bounding box -- both height and width -- than its unscaled sibling
/// shape's, and repeat renders must stay byte-identical.
#[test]
fn real_cli_render_entry_point_paints_the_autofit_shape_with_smaller_ink_than_its_unscaled_sibling()
{
    let bytes = render_shrink_fixture_bytes();
    let png_bytes = render_slide_by_index(&bytes, Some(1), None).expect("the fixture must render");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        width, 1280,
        "default 12,192,000 EMU slide width renders at 1280px at scale 1.0"
    );
    assert_eq!(
        height, 720,
        "default 6,858,000 EMU slide height renders at 720px at scale 1.0"
    );

    // The fixture's own two authored `a:xfrm` boxes (see slide1.xml):
    // "TextBox Scaled" at off (457200, 914400) ext (4500000, 1143000);
    // "TextBox Unscaled Control" at off (7000000, 914400), same extent.
    let (lx0, ly0, lx1, ly1) = shape_interior_px_rect(457_200, 914_400, 4_500_000, 1_143_000);
    let (rx0, ry0, rx1, ry1) = shape_interior_px_rect(7_000_000, 914_400, 4_500_000, 1_143_000);

    let left_bbox = non_white_bbox_in_rect(width, height, &pixels, lx0, lx1, ly0, ly1);
    let right_bbox = non_white_bbox_in_rect(width, height, &pixels, rx0, rx1, ry0, ry1);

    let (blx0, bly0, blx1, bly1) = left_bbox
        .expect("the autofit shape's own text must paint ink inside its own interior region");
    let (brx0, bry0, brx1, bry1) = right_bbox
        .expect("the control shape's own text must paint ink inside its own interior region");
    assert!(
        blx1 > blx0 && bly1 > bly0,
        "left ink must occupy a real area"
    );
    assert!(
        brx1 > brx0 && bry1 > bry0,
        "right ink must occupy a real area"
    );

    let left_height = bly1 - bly0;
    let right_height = bry1 - bry0;
    let left_width = blx1 - blx0;
    let right_width = brx1 - brx0;
    assert!(
        left_height < right_height,
        "the autofit-scaled shape's ink bounding-box height ({left_height}px) must be strictly \
         smaller than the unscaled control's ({right_height}px) for identical authored text"
    );
    assert!(
        left_width < right_width,
        "the autofit-scaled shape's ink bounding-box width ({left_width}px) must be strictly \
         smaller than the unscaled control's ({right_width}px) for identical authored text"
    );

    // Render-level determinism (RN-INV-1's own claim, exercised again
    // here through a second, independent fixture): repeat renders must
    // be byte-identical PNGs.
    for _ in 0..5 {
        let again = render_slide_by_index(&bytes, Some(1), None).expect("re-render");
        assert_eq!(
            again, png_bytes,
            "render must be byte-identical on repeat invocation"
        );
    }
}
