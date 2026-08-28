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

/// **The same `a:outerShdw` one namespace over: a `dsp:sp`'s own, on the
/// drawing-part path.**
///
/// `Test_Examples/pptx/lo_sd_bnc862510_5.pptx` ships a real
/// `ppt/diagrams/drawing1.xml`, and each of its three `dsp:sp` carries,
/// directly under `dsp:spPr`:
///
/// ```text
/// <a:effectLst><a:outerShdw blurRad="40000" dist="23000" dir="5400000"
///   rotWithShape="0">
///   <a:srgbClr val="000000"><a:alpha val="35000"/></a:srgbClr>
/// </a:outerShdw></a:effectLst>
/// ```
///
/// `dir="5400000"` is 90 degrees — **straight down, no horizontal
/// component at all** — which is what makes this fixture the useful
/// second case: `lo_sd_fill-color-list`'s six shadows are all at 45
/// degrees, so a `dist`/`dir` decomposition that swapped or dropped one
/// component would still look plausible there and cannot here.
///
/// **Measured off PowerPoint's own 960x720 COM export.** The middle
/// `dsp:sp` is the `rect` at dsp-local off (1016000, 0), ext
/// 5407508x2032000, inside a frame at slide off (740780, 1397000) — so
/// its bottom edge lands at device y 360.0 and its right edge at x 752.1.
/// Below that bottom edge, at x = 500, that export reads 181, 188, 208,
/// 226, 242, 250, 254 for y 361..367 and white from 368: a neutral grey
/// ramp seven rows deep. This engine rendered pure white on every one of
/// them, because no diagram code path read `a:effectLst` at all.
///
/// The values themselves are not asserted (`blurRad / 2.5` in
/// `xenon_raster::render::paint_outer_shadow` against the `blurRad /
/// 2.83` a fit to this very ramp gives — the raster layer's own shared
/// constant, not this slice's); what is asserted is that the ramp is
/// there, is grey, decays outward, and stops inside PowerPoint's own
/// depth.
#[test]
fn real_world_lo_sd_bnc862510_5_paints_its_dsp_sp_outer_shadow() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_bnc862510_5.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (960, 720),
        "the declared 9144000x6858000 EMU slide at 9525 EMU/px"
    );
    let rgb = |x: u32, y: u32| -> [u8; 3] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };

    let x = 500;
    // **The band's own bottom edge, found rather than assumed**: its
    // `a:ln` is an opaque `accent3` green, the one row here that is not
    // neutral. Scanning for it is what keeps this test independent of the
    // band's own interior colour -- which is exactly what changed under
    // it once `a:alpha` was read (see the assertion just below).
    let bottom_edge = (340..380)
        .rev()
        .find(|&y| {
            let [r, g, b] = rgb(x, y);
            g > r && g > b
        })
        .expect("the band's own accent3 bottom line");
    assert_eq!(
        bottom_edge, 360,
        "the middle dsp:sp is at dsp-local off y=0, ext cy=2032000, in a frame at \
         slide y=1397000, so its bottom edge lands on device row 360"
    );
    // **The band's own interior, at PowerPoint's own value.** Its fill is
    // `<a:schemeClr val="lt1"><a:alpha val="90000"/>`, and PowerPoint's
    // export reads (247, 247, 247) for every row from 352 up to that
    // green line: 90%-opaque white over the shadow behind it. This engine
    // read `a:schemeClr@val` and nothing else, so it painted an opaque
    // (255, 255, 255) and the shadow did not show through at all. That is
    // also why this test can no longer find the shadow by scanning for
    // "the first neutral grey row" -- the band's own interior is neutral
    // grey now, correctly.
    for y in [352u32, 355, 358] {
        assert_eq!(
            rgb(x, y),
            [247, 247, 247],
            "({x}, {y}) inside the band: PowerPoint's own export reads \
             (247, 247, 247) there -- lt1 at 90% alpha over this shape's own \
             shadow. (255, 255, 255) means the a:alpha on the fill's schemeClr \
             was dropped and the fill painted opaque."
        );
    }
    let first_grey = bottom_edge + 1;
    let mut prev = rgb(x, first_grey)[0];
    let mut last_grey = first_grey;
    for y in (first_grey + 1)..380 {
        let [r, g, b] = rgb(x, y);
        assert!(
            r == g && g == b,
            "({x}, {y}): a 35%-black shadow over white is neutral grey; got {:?}",
            [r, g, b]
        );
        if r == 255 {
            break;
        }
        assert!(
            r >= prev,
            "({x}, {y}): the shadow must decay downward, away from the band; {r} is \
             darker than {prev} one row up"
        );
        prev = r;
        last_grey = y;
    }
    assert!(
        last_grey - first_grey <= 8,
        "the shadow spans y {first_grey}..{last_grey}; PowerPoint's own export spans \
         361..367, seven rows. dist=23000 EMU at dir=90 degrees is (0, +2.415px), so \
         the ramp belongs immediately below the band's own bottom edge and must die \
         within PowerPoint's own depth."
    );
    assert!(
        (0..height).all(|y| rgb(900, y) == [255, 255, 255]),
        "x = 900 is past the frame's own right edge and past every shadow in \
         PowerPoint's own export"
    );
}

/// **An empty `<a:effectLst/>` is a declaration of no effects, and must
/// stay one.**
///
/// `lo_oox_smartart-groupshape.pptx`'s two `dsp:sp` each author exactly
/// `<a:effectLst/>` — no `a:outerShdw` child — and so do
/// `poi_smartart-simple`'s four and `poi_smartart-rotated-text`'s nine.
/// PowerPoint draws no shadow on any of them, and neither may this
/// engine: reading "an effect list is present" as "a shadow is present"
/// would smear a grey fringe around fourteen shapes across three
/// fixtures that PowerPoint leaves clean. This test is the guard against
/// the version of the effect reader that fabricates rather than resolves.
///
/// The two sample columns are 8px outside rect A's own left and right
/// edges (the rect spans device x 421..857 at y 207), clear of the
/// shape's own antialiased edge, where a 40000-EMU-blurred shadow would
/// be plainly visible if one were painted.
#[test]
fn dsp_sp_empty_effect_lst_paints_no_shadow() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_smartart-groupshape.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, _height, pixels) = decode_png(&png_bytes);
    let rgb = |x: u32, y: u32| -> [u8; 3] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };
    for &(x, y, label) in &[
        (413u32, 207u32, "8px left of rect A"),
        (865, 207, "8px right of rect A"),
        (413, 513, "8px left of rect B"),
        (865, 513, "8px right of rect B"),
    ] {
        assert_eq!(
            rgb(x, y),
            [255, 255, 255],
            "({x}, {y}) {label}: this dsp:sp authors an EMPTY <a:effectLst/>, which \
             is ECMA's own way of saying it has no effects. PowerPoint's export is \
             white here and so must this be -- a grey pixel means the reader treated \
             the element's presence as a shadow."
        );
    }
}

/// **A `dsp:sp`'s fill colour is a colour, not a scheme name -- and its
/// runs carry their own.**
///
/// `poi_smartart-simple.pptx`'s four-ellipse Venn is where both readings
/// are visible at once, and PowerPoint's own 189x113 COM export is where
/// every number below is read.
///
/// **The translucent fill.** Two of its ellipses author
/// `<a:schemeClr val="accent4"><a:alpha val="50000"/>...</a:schemeClr>`.
/// This engine's dsp reader returned `a:schemeClr@val` and discarded
/// everything else on the element, so the `a:alpha` never existed and the
/// ellipse painted a flat, opaque `accent4` = `FFC000` -- which also hid
/// the gradient ellipse and the picture ellipse it overlaps. PowerPoint's
/// export reads **(255, 223, 127)** across that ellipse's flat interior:
/// `FFC000` at half coverage over the slide's white, to the byte. Four
/// sample points, all in flat fill clear of the `abc` glyphs.
///
/// **The run colour.** The middle ellipse's `def` label authors
/// `<a:rPr sz="1100" b="1" i="1"><a:solidFill><a:schemeClr val="bg1"/>
/// </a:solidFill></a:rPr>`, and PowerPoint paints it white on the dark
/// gradient -- its own `dsp:txBody` run colour, which outranks the
/// shape-wide `dsp:style/a:fontRef` tier. A run's `a:rPr` was read for
/// `@sz` and nothing else, so this engine painted the label in the
/// fontRef's near-black instead. Counted rather than sampled, because a
/// glyph edge at this scale is one antialiased pixel: inside the label's
/// own `dsp:txXfrm` box, PowerPoint's export has **zero** pixels darker
/// than 90 on every channel. This engine had 53.
#[test]
fn real_world_poi_smartart_simple_reads_dsp_fill_alpha_and_run_color() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_smartart-simple.pptx") else {
        return;
    };
    let png_bytes = render_slide_png_with_theme(&bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
        .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (189, 113),
        "the declared 1800225x1079500 EMU slide at 9525 EMU/px -- every coordinate \
         below is in this exact device grid"
    );
    let rgb = |x: u32, y: u32| -> [u8; 3] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };

    for &(x, y) in &[(40u32, 15u32), (38, 18), (45, 14), (35, 20)] {
        assert_eq!(
            rgb(x, y),
            [255, 223, 127],
            "({x}, {y}) inside the top accent4 ellipse: PowerPoint's own export \
             reads (255, 223, 127) there -- FFC000 at the a:alpha val=\"50000\" the \
             fill authors, over white. (255, 192, 0) is that same accent4 painted \
             opaque, i.e. the colour's own transform chain dropped."
        );
    }

    // The `def` label's own `dsp:txXfrm` is off (954881, 281939) ext
    // 187960x375920, inside a frame at slide off (-212725, 69850) -- so
    // device x 78..98, y 37..76.
    let dark = (37..77u32)
        .flat_map(|y| (78..99u32).map(move |x| (x, y)))
        .filter(|&(x, y)| rgb(x, y).iter().all(|&c| c < 90))
        .count();
    assert_eq!(
        dark, 0,
        "PowerPoint paints the `def` label white (its own a:rPr/a:solidFill), so its \
         text box holds no near-black pixel at all. {dark} of them means the run's \
         own colour was ignored and the shape-wide a:fontRef tier painted the label \
         instead."
    );
}

/// **`wrap="square"` means what it says.**
///
/// Every one of the 245 `a:bodyPr` elements across this corpus's SmartArt
/// drawing parts authors `wrap="square"`, and the diagram glyph builder
/// ignored all of them: one line per paragraph, however far past its own
/// box it ran.
///
/// `lo_sd_bnc862510_5.pptx`'s middle `dsp:sp` carries the label `Text was
/// expanded` in a `dsp:txXfrm` of off (1016000, 0) ext 2703754x2032000 --
/// device x 184..469, y 147..360 inside this slide's frame. Measured
/// inside exactly that window, PowerPoint's own 960x720 export puts the
/// label's near-black ink in **two** vertically separated row bands,
/// spanning rows 54..164 and columns 28..254 of the window (227px wide).
/// This engine painted **one** band, rows 86..131, columns 0..285 -- the
/// full width of the window and clipped by it at both ends, because the
/// line simply ran on.
///
/// The row-band count is the assertion that separates wrapped from
/// unwrapped; the ink box is what keeps a wrap at the wrong width from
/// passing it. The +/-4px tolerance covers this engine's Carlito
/// substitute for the document's Calibri, which `g2c_effective_font`
/// reports as metric-exact but which still antialiases its own way.
#[test]
fn real_world_lo_sd_bnc862510_5_wraps_its_dsp_label_where_powerpoint_does() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_bnc862510_5.pptx") else {
        return;
    };
    let png_bytes = render_slide_png_with_theme(&bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
        .expect("renders");
    let (width, _height, pixels) = decode_png(&png_bytes);
    let is_ink = |x: u32, y: u32| -> bool {
        let i = ((y * width + x) * 4) as usize;
        pixels[i].max(pixels[i + 1]).max(pixels[i + 2]) < 100
    };

    let (x0, y0, x1, y1) = (184u32, 147u32, 469u32, 360u32);
    let ink_rows: Vec<u32> = (y0..y1)
        .filter(|&y| (x0..x1).any(|x| is_ink(x, y)))
        .collect();
    assert!(!ink_rows.is_empty(), "the label paints no ink at all");
    let bands = 1 + ink_rows.windows(2).filter(|w| w[1] - w[0] > 1).count();
    assert_eq!(
        bands, 2,
        "PowerPoint's own export breaks `Text was expanded` across two lines inside \
         its own box; {bands} band(s) of ink rows means it painted as one line that \
         ran past the box instead"
    );

    let ink_cols: Vec<u32> = (x0..x1)
        .filter(|&x| (y0..y1).any(|y| is_ink(x, y)))
        .collect();
    let (first, last) = (ink_cols[0] - x0, ink_cols[ink_cols.len() - 1] - x0);
    let (row_first, row_last) = (ink_rows[0] - y0, ink_rows[ink_rows.len() - 1] - y0);
    assert!(
        first.abs_diff(28) <= 4 && last.abs_diff(254) <= 4,
        "the label's ink spans columns {first}..{last} of its box; PowerPoint's own \
         export spans 28..254. Reaching column 0 or 285 is the unwrapped line \
         clipped by the window."
    );
    assert!(
        row_first.abs_diff(54) <= 4 && row_last.abs_diff(164) <= 4,
        "the label's ink spans rows {row_first}..{row_last} of its box; PowerPoint's \
         own export spans 54..164 -- two lines centred in the box, not one"
    );
}
