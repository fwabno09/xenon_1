//! Real-`.pptx`-bytes, real-public-API end-to-end proof for this round's
//! fix: a `p:pic` (picture shape) whose own `p:spPr/a:prstGeom` is
//! `prst="roundRect"` must have its *image content*, not just its
//! fill/stroke outline, clipped to the rounded rectangle -- not painted
//! as a plain axis-aligned square with hard corners.
//!
//! `Test_Examples/pptx/lo_oox_preset-adjust-value.pptx` slide1's only
//! shape is exactly this case: a `p:pic` at EMU `off=(4246852,3538033)`,
//! `ext=(650296,650296)` (a 650296x650296 EMU *square*, since
//! `noChangeAspect="1"`), `prstGeom prst="roundRect"` with an authored
//! `<a:gd name="adj" fmla="val 11587"/>` (0.11587 as ECMA's own
//! `adj/100000` fraction), filled by `ppt/media/image1.png` -- a real,
//! opaque, uncropped (`a:stretch/a:fillRect`, no `a:srcRect`), *solid
//! red* 64x64 PNG, no transparency anywhere in it. That solid fill is
//! what makes this fixture such a clean discriminator: every corner
//! pixel this shape's own straight bounding square covers but its
//! rounded outline does not must show through to the slide's own
//! background (`slideMaster1.xml`'s `p:bg/p:bgRef/a:schemeClr
//! val="bg1"`, mapped `bg1 -> lt1 -> sysClr window lastClr="FFFFFF"` --
//! opaque white, confirmed by reading `ppt/theme/theme1.xml`'s own
//! `a:clrScheme` and `slideMaster1.xml`'s own `p:clrMap` directly), not
//! the image's own uniform red -- there is no other color either fill
//! could plausibly produce that would make a false pass here.
//!
//! Before this round's fix, `RasterBackend::fill_quad_image` (always a
//! full axis-aligned-in-the-shape's-own-quad rectangle) painted this
//! picture's image unconditionally for `PathKind::RoundRect`, the one
//! remaining gap `RasterBackend::fill_quad_polygon_image`'s own doc
//! comment named after `0a02d75` closed every straight-edge preset's
//! identical gap -- every corner pixel below was solid red, not white.
//! `RasterBackend::fill_quad_round_rect_image` (this round's addition,
//! reusing `quad_round_rect_path`, the exact same corner-radius geometry
//! `RasterBackend::fill_quad_round_rect`'s own fill/stroke outline
//! already computes) fixes it.
//!
//! Slide size is a stock 4:3 `9144000x6858000` EMU
//! (`ppt/presentation.xml`'s own `p:sldSz`), which is exactly `960x720`
//! device px at the default `SCALE_FX_ONE` (`EMU / 9525`) this test
//! renders at -- the same resolution the real-PowerPoint COM-automation
//! ground truth this bug was originally diagnosed against used.
//!
//! Corner-radius math (device px, `quad_round_rect_path`'s own formula):
//! `off_x = 4246852/9525 = 445.99`, `off_y = 3538033/9525 = 371.49`,
//! `ext = 650296/9525 = 68.27` (both axes, a square shape), so
//! `len_x = len_y = 34.14` (half-extents) and `r_device = 0.11587 * 2 *
//! 34.14 = 7.91px`. Each corner sample point below is the shape's own
//! bounding-square corner pixel, at Euclidean distance ~11.2-11.5px from
//! that corner's own arc center -- a >=3.2px margin *outside* the 7.91px
//! radius, comfortably clear of the ~1px antialiasing band around the
//! arc's true edge, so these are unambiguous "clipped away" samples, not
//! boundary-adjacent guesses. Edge-midpoint and center samples are
//! likewise several px clear of every corner's own arc.
//!
//! Deliberately a **brand-new file**, not an addition to `render_e2e.rs`
//! (this project's own established precedent for real-file end-to-end
//! coverage) -- `render_e2e.rs` is a live concurrent instance's own
//! in-progress file this round, so this file's own fixture-loading/PNG-
//! decoding helpers are self-contained duplicates of that established
//! pattern (`presentation_order.rs`'s own doc comment already argues the
//! same "integration-test binaries can't import each other's private
//! items" point), not a shared import.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::render_slide_by_index;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// `Test_Examples/pptx/{name}` -- or a loud `SKIPPED:` + `None` if the ad
/// hoc, untracked, not-rights-cleared local corpus isn't populated on
/// this machine (see `Test_Examples/README.md`).
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
    if !path.exists() {
        // `XENON_REQUIRE_TEST_EXAMPLES`, opt-in: turns a missing-corpus skip
        // into a hard failure instead of a silent pass -- see `render_e2e.rs`'s
        // own `test_examples_file_or_skip` for the full rationale.
        if std::env::var_os("XENON_REQUIRE_TEST_EXAMPLES").is_some() {
            panic!(
                "Test_Examples/pptx/{name} not present, but XENON_REQUIRE_TEST_EXAMPLES is set \
                 -- refusing to silently skip a real-fixture test (see \
                 Test_Examples/README.md; unset this env var on a machine that legitimately \
                 lacks the corpus)"
            );
        }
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
    let width = info.width;
    let height = info.height;
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

fn px(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

const WHITE: [u8; 4] = [255, 255, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];

#[test]
fn real_world_roundrect_picture_clips_its_image_to_the_rounded_corners_not_the_full_square() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_preset-adjust-value.pptx") else {
        return;
    };

    let png_bytes =
        render_slide_by_index(&bytes, Some(1), None, None).expect("slide1 renders to PNG");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!((width, height), (960, 720), "stock 4:3 slide at 1x scale");

    // The four bounding-square corner pixels: this round's fix must cut
    // these away to the slide's own opaque-white background, not the
    // picture's own solid-red image content -- see this file's own doc
    // comment for the full corner-radius derivation and margin argument.
    for (name, x, y) in [
        ("top-left", 446, 371),
        ("top-right", 514, 371),
        ("bottom-left", 446, 439),
        ("bottom-right", 514, 439),
    ] {
        assert_eq!(
            px(&pixels, width, x, y),
            WHITE,
            "{name} corner ({x},{y}) must be clipped away by the rounded \
             arc and show the slide's own white background, not the \
             picture's own solid-red image content"
        );
    }

    // Edge midpoints and the shape's own center: several px clear of
    // every corner's own arc, must still show the picture's real image
    // content -- proves this is a genuine curved *clip*, not a shrunken
    // rectangle or a fully-blanked shape.
    for (name, x, y) in [
        ("top-edge-midpoint", 480, 373),
        ("bottom-edge-midpoint", 480, 438),
        ("left-edge-midpoint", 448, 406),
        ("right-edge-midpoint", 512, 406),
        ("center", 480, 406),
    ] {
        assert_eq!(
            px(&pixels, width, x, y),
            RED,
            "{name} ({x},{y}) must still show the picture's own solid-red \
             image content"
        );
    }
}
