//! Real-file end-to-end proof for the SmartArt dsp-fallback render slice
//! (`xenon_core::diagram`): `Test_Examples/pptx/
//! lo_oox_smartart-groupshape.pptx` slide1's `p:graphicFrame` (id 4,
//! "Diagram 3", nested in the identity-mapped `p:grpSp` "Group 5")
//! carries `a:graphicData uri=".../drawingml/2006/diagram"` and
//! `dgm:relIds r:dm="rId2"` -> `ppt/diagrams/data1.xml`, whose
//! `dgm:extLst/dsp:dataModelExt@relId="rId6"` resolves (against the
//! slide part's own rels — `ppt/diagrams` has no `_rels` in this file)
//! to the PowerPoint-embedded pre-rendered drawing part
//! `ppt/diagrams/drawing1.xml`. That part's `dsp:spTree` holds two
//! ordinary DrawingML `dsp:sp` rects (`prstGeom prst="rect"`,
//! `a:solidFill schemeClr accent1`, frame-relative EMU offsets), which
//! this slice paints; before it, the frame was classified blanket-
//! unpaintable (`crate::shape_kind::slide_unpaintable_ids`) and filtered
//! out of the scene entirely, so both rect centers rendered background
//! white (the confirmed bug: ~227k differing pixels against PowerPoint's
//! own export, ~226.9k of them inside this frame's region).
//!
//! Sample-point derivation (all EMU, scale 1.0 = 9525 EMU/px):
//! - frame device rect: off (2032000, 719666), ext 8128000x5418667 (the
//!   parent group's own xfrm is identity: off==chOff, ext==chExt);
//! - rect A: frame + dsp off (1980406, 661), ext 4167187x2500312 ->
//!   device (4012406, 720327), center (6095999, 1970483) EMU ->
//!   px (~640, ~207);
//! - rect B: same x/ext, dsp off y 2917692 -> device y 3637358, center
//!   (6095999, 4887514) EMU -> px (~640, ~513);
//! - theme1.xml accent1 = srgbClr 4472C4 -> RGBA (68, 114, 196, 255).
//!
//! Both center samples sit in flat fill clear of the "A"/"B" glyphs, so
//! they prove fill paint, not glyph coverage. Text placement is pinned
//! separately, and against PowerPoint's own export, by
//! [`real_smartart_fixture_centres_its_dsp_text_where_powerpoint_does`].
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// See `render_e2e.rs`'s own identical helper's doc comment for the full
/// "ad hoc, untracked, not-rights-cleared local corpus, must degrade to a
/// graceful skip" rationale (`Test_Examples/README.md`) — duplicated here
/// rather than imported (integration-test binaries cannot share source
/// across `tests/*.rs` files without a `tests/common/` refactor neither
/// needs, the same established posture every other fixture-reading test
/// file in this crate already follows).
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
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
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let width = info.width;
    let height = info.height;
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

/// theme1.xml `a:accent1` (`srgbClr val="4472C4"`), resolved opaque.
const ACCENT1: [u8; 4] = [0x44, 0x72, 0xC4, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

#[test]
fn real_smartart_fixture_paints_the_embedded_dsp_rects() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_smartart-groupshape.pptx") else {
        return;
    };
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "exactly one slide part");
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (1280, 720),
        "the declared 12192000x6858000 EMU slide at 9525 EMU/px"
    );

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    assert_eq!(
        px(640, 207),
        ACCENT1,
        "rect A's center must paint the dsp fallback's own resolved \
         accent1 fill -- before this slice the whole diagram frame was \
         filtered out of the scene and this pixel was background white"
    );
    assert_eq!(
        px(640, 513),
        ACCENT1,
        "rect B's center -- same accent1 fill, second dsp:sp"
    );
    assert_eq!(
        px(300, 207),
        WHITE,
        "inside the frame but left of both dsp rects: still background \
         white -- the slice paints the dsp shapes' own authored boxes, \
         never a blanket fill of the whole frame"
    );
}

/// PowerPoint's own 960x720 export of `lo_sd_bnc862510_5.pptx` at the
/// three sample points below, read out of that PNG -- **not** captured
/// from this engine's output, so this test can fail rather than only
/// ever certifying whatever we happen to paint.
const PPT_PANEL_INTERIOR: u8 = 247;

/// A diagram shape's `a:outerShdw` is a real drop shadow, and a
/// translucent shape shows its own shadow *through* its fill.
///
/// `Test_Examples/pptx/lo_sd_bnc862510_5.pptx` slide 1 is one
/// `p:graphicFrame` -> `ppt/diagrams/drawing1.xml`, two `dsp:sp`: a
/// `pie` and, over it, a `rect` at `a:off (1016000, 0)` `a:ext
/// 5407508x2032000`, whose `dsp:spPr` authors
///
/// ```text
/// <a:solidFill><a:schemeClr val="lt1"><a:alpha val="90000"/> ...
/// <a:effectLst><a:outerShdw blurRad="40000" dist="23000" dir="5400000"
///   rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="35000"/>
/// ```
///
/// with `theme1.xml`'s `a:lt1` = `sysClr window lastClr="FFFFFF"`. So the
/// panel is *white at 90% opacity* over a 35%-black shadow of its own
/// silhouette, and PowerPoint's export reads 247 across the panel's whole
/// interior -- not 255. Before diagram shapes carried their `a:outerShdw`
/// the interior painted a flat 255 and the shadow band outside the panel
/// was absent entirely, worth 1.19 of this fixture's `blur_abs`.
///
/// Sample-point derivation (all EMU, scale 1.0 = 9525 EMU/px):
/// - frame `p:xfrm` off (740780, 1397000) ext 6423508x2032000 ->
///   device x 77.8..752.1, y 146.7..360.0 px;
/// - the panel `dsp:sp` starts at frame + 1016000 EMU -> x 184.4 px, and
///   runs to the frame's own right edge, full frame height;
/// - (700, 330) and (700, 170) are both well inside that box, clear of
///   the `dsp:txXfrm` text on the left half and >20px from every edge, so
///   neither samples a glyph, the `accent3` outline, or the blur ramp;
/// - (600, 420) is 60px BELOW the panel's bottom edge -- far outside
///   `dist` 23000 EMU (2.4px) plus `blurRad` 40000 EMU (4.2px), so it
///   pins that the shadow stays local instead of washing the slide.
#[test]
fn a_translucent_diagram_panel_shows_its_own_outer_shadow_through_its_fill() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_bnc862510_5.pptx") else {
        return;
    };
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (960, 720),
        "the declared 9144000x6858000 EMU slide at 9525 EMU/px"
    );
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    for (x, y) in [(700u32, 330u32), (700, 170)] {
        let got = px(x, y);
        assert_eq!(
            got,
            [
                PPT_PANEL_INTERIOR,
                PPT_PANEL_INTERIOR,
                PPT_PANEL_INTERIOR,
                255
            ],
            "({x}, {y}) is inside a 90%-opaque `lt1` panel that casts a \
             35%-black `a:outerShdw`: PowerPoint's own export reads \
             {PPT_PANEL_INTERIOR} there, because the shadow shows through \
             the fill. A flat 255 here means the diagram shape's \
             `a:effectLst` was dropped again"
        );
    }
    assert_eq!(
        px(600, 420),
        WHITE,
        "60px below the panel: `dist` 23000 + `blurRad` 40000 EMU is \
         under 7px, so the shadow must not reach here"
    );
}

/// The white-glyph ink box inside `(x0, y0)..=(x1, y1)`, as the two sums
/// `(min_x + max_x, min_y + max_y)` — twice the ink's own center, in
/// integers, so a half-pixel center needs no float comparison.
///
/// "White" is `min(R, G, B) > 200`, which separates the `lt1` glyph fill
/// from the `accent1` band it sits on (`min` there is 0x44) in both
/// PowerPoint's export and this engine's. The window must stay clear of
/// each band's own white outline, hence the inset corners at the call
/// site.
fn white_ink_center_sums(
    pixels: &[u8],
    width: u32,
    rect: (u32, u32, u32, u32),
) -> (u32, u32) {
    let (x0, y0, x1, y1) = rect;
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (u32::MAX, 0u32, u32::MAX, 0u32);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let i = ((y * width + x) * 4) as usize;
            if pixels[i].min(pixels[i + 1]).min(pixels[i + 2]) > 200 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    assert!(min_x <= max_x, "no white ink at all in {rect:?}");
    (min_x + max_x, min_y + max_y)
}

/// **Where PowerPoint puts a diagram label, measured off its own export.**
///
/// Each `dsp:sp` here authors `a:bodyPr anchor="ctr" lIns="247650"
/// tIns="247650" ...`, `a:pPr algn="ctr"` with `a:lnSpc spcPct="90000"`,
/// and a `dsp:txXfrm` equal to its own box. In PowerPoint's own 1280x720
/// COM export of this slide the `A` glyph's white ink spans x 617..663,
/// y 176..231 and the `B` glyph's x 624..659, y 483..537 — i.e. centered
/// horizontally on the band (x center 640.0, the band's own center) and
/// sitting 3.5px ABOVE the band's vertical center (203.5 against 207.0),
/// which is what centering a `lnSpc`-scaled line box whose baseline is
/// one winDescent above its bottom edge produces.
///
/// **Every number below is read out of that PNG at that pixel**, never
/// captured from this engine. The centers are compared with a 3px
/// tolerance because this engine shapes against Carlito where PowerPoint
/// used Calibri, and the two disagree on `A`'s advance by ~1px a side.
///
/// Before diagram text was placed in its own text box at all, this
/// render put `A`'s ink at x 432..480, y 108..163 — 184px left and 68px
/// up, nowhere near the tolerance, so this test discriminates the fix
/// from its absence by two orders of magnitude.
#[test]
fn real_smartart_fixture_centres_its_dsp_text_where_powerpoint_does() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_smartart-groupshape.pptx") else {
        return;
    };
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!((width, height), (1280, 720));

    // (window inset inside the band, PowerPoint's own (x, y) center sums,
    // label). Band A is y 77..337, band B y 383..643, both x 422..858.
    let cases: &[((u32, u32, u32, u32), (u32, u32), &str)] = &[
        ((426, 81, 854, 333), (1280, 407), "the A band's own glyph"),
        ((426, 387, 854, 639), (1283, 1020), "the B band's own glyph"),
    ];
    for &(rect, (want_x, want_y), label) in cases {
        let (got_x, got_y) = white_ink_center_sums(&pixels, width, rect);
        assert!(
            got_x.abs_diff(want_x) <= 6 && got_y.abs_diff(want_y) <= 6,
            "{label}: ink center sums (min+max) are ({got_x}, {got_y}); \
             PowerPoint's own export reads ({want_x}, {want_y}). Tolerance is \
             6 (3px of center). A top-left-anchored render reads (912, 271) \
             for the A band."
        );
    }
}
