//! Real-file regression coverage for `a:alphaModFix` on a **shape's own
//! fill blip** (`p:sp/p:spPr/a:blipFill/a:blip/a:alphaModFix@amt`,
//! `xenon_core::theme::shape_blip_fill_alpha_mod_fix` ->
//! `ImageCrop::alpha_pct1000` -> `xenon_raster::image::
//! apply_alpha_mod_fix`).
//!
//! A `p:pic`'s blip already reached that same paint-time scale through
//! `xenon_model::tree::Picture::alpha_mod_fix_pct1000`, but a `p:sp`'s
//! fill blip is never lifted into a `Picture` -- its `a:blipFill` lives
//! in the shape's own `p:spPr` `UnknownBag` and is read by the
//! `shape_blip_fill_rid`/`_grayscl`/`_tile` family. That family had no
//! opacity member, so a picture-filled *shape* painted its texture fully
//! opaque no matter what `a:alphaModFix` the file authored.
//!
//! `Test_Examples/pptx/poi_backgrounds.pptx` slide3 is the corpus's own
//! purpose-built case: over a sand-textured, tiled placeholder it puts
//! "Isosceles Triangle 3" (`<a:blip r:embed="rId3"><a:alphaModFix
//! amt="52000"/>`, a marble texture at 52% opacity) and "Oval 4"
//! (`amt="60000"`, a blue-noise texture at 60%). PowerPoint's own export
//! blends both with the sand behind them; before this fix both painted
//! as solid, opaque texture.
//!
//! **Where the expected numbers come from**: every asserted RGB triple
//! below is read out of PowerPoint's own COM-exported 960x720 PNG of
//! this same slide, at the same pixel -- never captured from this
//! engine's own output. Each sample sits well inside its shape and, at
//! the same coordinate, the *background* this render paints already
//! matches PowerPoint's exactly (the tiled placeholder behind them is
//! pixel-identical there), so the blend is the only variable the
//! assertion is measuring.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::render_slide_png_with_theme;
use xenon_layout::math::SCALE_FX_ONE;

/// `Test_Examples/pptx/{name}` -- this repo's own untracked, ad hoc,
/// not-rights-cleared local corpus (`Test_Examples/README.md`). Copied
/// (not imported -- integration test files are separate crates, no
/// shared `tests/common` module exists to import from) from
/// `render_bg_image_e2e.rs`'s own identically named/behaved helper:
/// `None`, with a `SKIPPED` message, rather than a panic, on a machine
/// that does not have this folder populated.
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("Test_Examples")
        .join("pptx")
        .join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/pptx/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md; this \
             test only runs on a machine that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

/// How far a sampled pixel may sit from PowerPoint's own exported value
/// before the test fails, per channel.
///
/// Deliberately loose enough to absorb the sub-unit rounding of two
/// chained integer composites (the tile's own sample, then the 52%/60%
/// opacity scale) and tight enough to be decisive: at every one of the
/// four sampled points the *unfixed* render is 36 to 85 away, six to
/// fourteen times this budget, so no plausible tightening or loosening
/// within an order of magnitude changes this test's verdict.
const TOL: i32 = 6;

/// `(x, y, PowerPoint's own exported RGB there, a label)`.
///
/// Two points inside the 52% triangle and two inside the 60% oval --
/// more than one each, because a single sample could sit on a spot where
/// texture and background happen to agree and would then pass even with
/// the blend missing. The parenthesised number in each label is that
/// point's own max-channel distance from PowerPoint *before* this fix,
/// recorded so a reader can see the test discriminates rather than
/// taking it on trust.
const SAMPLES: &[(u32, u32, [u8; 3], &str)] = &[
    (420, 560, [192, 170, 159], "triangle 52%, dark texture vein (was 85 off)"),
    (400, 560, [233, 217, 198], "triangle 52%, light marble (was 39 off)"),
    (752, 300, [217, 214, 215], "oval 60%, upper interior (was 36 off)"),
    (770, 400, [217, 215, 214], "oval 60%, lower interior (was 38 off)"),
];

/// The end-to-end check: rendering slide3 through the same entry point
/// the CLI uses must place the triangle's and the oval's interiors where
/// PowerPoint's own export puts them -- i.e. blended with the sand
/// texture behind, not painted over it.
#[test]
fn real_world_poi_backgrounds_slide3_shape_blip_fills_paint_at_their_authored_opacity() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("poi_backgrounds.pptx") else {
        return;
    };
    let png_bytes = render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide3.xml", SCALE_FX_ONE)
        .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (960, 720),
        "4:3 slide at scale 1.0 per its own sldSz -- the sample coordinates below are \
         in this exact device grid, and are meaningless in any other"
    );

    for &(x, y, expected, label) in SAMPLES {
        let i = ((y * width + x) * 4) as usize;
        let got = [pixels[i], pixels[i + 1], pixels[i + 2]];
        let worst = (0..3)
            .map(|c| (i32::from(got[c]) - i32::from(expected[c])).abs())
            .max()
            .expect("three channels");
        assert!(
            worst <= TOL,
            "({x}, {y}) {label}: PowerPoint's own export reads {expected:?} there; this \
             render reads {got:?}, off by {worst} (budget {TOL}). A value far lighter \
             than expected means the shape's a:blipFill painted opaque -- i.e. \
             a:alphaModFix was dropped somewhere between \
             theme::shape_blip_fill_alpha_mod_fix and image::apply_alpha_mod_fix"
        );
    }
}

/// The negative half, on the same slide: "Sun 5" is a plain
/// `a:solidFill` with `<a:alpha val="49000"/>` and no blip at all, and
/// the content placeholder behind everything is a tiled `a:blipFill`
/// with *no* `a:alphaModFix`. Neither may move when a blip-opacity read
/// is added -- an over-broad reader (one that scanned the whole
/// `a:blipFill` bytes, or defaulted a missing `amt` to 0) would wash out
/// the placeholder's own texture across the entire slide body.
///
/// Both expected values are PowerPoint's own exported pixels, same
/// export as `SAMPLES` above.
#[test]
fn real_world_poi_backgrounds_slide3_leaves_untagged_fills_at_full_opacity() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("poi_backgrounds.pptx") else {
        return;
    };
    let png_bytes = render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide3.xml", SCALE_FX_ONE)
        .expect("renders");
    let (width, _height, pixels) = decode_png(&png_bytes);

    for &(x, y, expected, label) in &[
        (300u32, 538u32, [218u8, 190, 151], "placeholder tile, no a:alphaModFix"),
        (212, 408, [223, 174, 152], "Sun 5, a:solidFill + a:alpha 49%"),
    ] {
        let i = ((y * width + x) * 4) as usize;
        let got = [pixels[i], pixels[i + 1], pixels[i + 2]];
        let worst = (0..3)
            .map(|c| (i32::from(got[c]) - i32::from(expected[c])).abs())
            .max()
            .expect("three channels");
        assert!(
            worst <= TOL,
            "({x}, {y}) {label}: PowerPoint reads {expected:?}, this render reads \
             {got:?}, off by {worst} (budget {TOL})"
        );
    }
}
