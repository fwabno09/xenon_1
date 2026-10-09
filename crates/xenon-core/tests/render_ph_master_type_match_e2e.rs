//! Real-`.pptx`-bytes, real-public-API end-to-end proof that the
//! layout→master placeholder link matches on `p:ph@type`, not on the
//! bare `p:ph@idx` the slide→layout link uses
//! (`xenon_layout::placeholder::idx_is_the_primary_key_at`).
//!
//! `Test_Examples/pptx/poi_customGeo.pptx` slide 42 is the measured
//! case. Its layout (`slideLayout5`) is a two-content layout whose
//! columns are `<p:ph sz="half" idx="2"/>` and
//! `<p:ph sz="quarter" idx="4"/>`; neither the slide's shapes nor the
//! layout's author `algn`, `a:bodyPr@anchor` or `a:spcBef` anywhere, so
//! all three have to resolve at the master. The master numbers its own
//! placeholders `body idx="1"`, `dt idx="2"`, `ftr idx="3"`,
//! `sldNum idx="4"` — layout numbering and master numbering are
//! independent, and here they collide. Matching on the bare idx handed
//! the right column the master's **slide-number** placeholder
//! (`algn="r"`, `anchor="ctr"`, `spcBef` `spcPts` 0) and the left column
//! its **date** placeholder (`algn="l"` — which happens to agree —
//! `anchor="ctr"`, `spcBef` 0). The type pass reaches `body idx="1"`
//! (`anchor="t"`, empty `a:lstStyle`), leaving `p:bodyStyle/a:lvl1pPr`'s
//! `algn="l"` and `spcBef` `spcPct` 20% to answer.
//!
//! Measured against PowerPoint's own 960×720 COM export of that slide
//! (`PPTX_PNG's/poi_customGeo/slide42.png`), isolating the body text's
//! ink (accent2 `lumMod` 75% — a dark red, sampled median RGB
//! (149, 55, 53)) and banding the rows. PowerPoint's right-column lines
//! *start* at their bullet indents and end ragged — x 534..629,
//! 560..865, 560..640, 534..709 … — while the pre-fix render ended every
//! one of them flush at x≈900, the content box's right text edge
//! ((4645025 + 4041775) EMU − 91440 rIns, / 9525 = 902.4 px). Both
//! facts are asserted here: no flush right edge, and a top-anchored
//! first line.
//!
//! A standalone file rather than an addition to `render_e2e.rs`, for the
//! reason `render_sldnum_placeholder_fallback_e2e.rs`'s own doc comment
//! gives: that file carries concurrent work from other processes, and
//! this project's precedent is to open a new file rather than touch one
//! mid-flight. The fixture-loading and PNG-decoding helpers are
//! deliberate self-contained duplicates for the same reason.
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

/// `Test_Examples/pptx/{name}` — the ad hoc, untracked, NOT-rights-cleared
/// local corpus (see `Test_Examples/README.md`): absent on a fresh
/// clone/CI by design, so this degrades to a loudly-announced skip rather
/// than a failure.
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/pptx/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md; \
             this test only runs on a machine that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

/// Decode PNG bytes to `(width, height, rgba8_pixels)` — test-side
/// verification of engine-produced bytes only (engine code never decodes).
fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let (width, height) = (info.width, info.height);
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

/// Contiguous row bands of body-ink pixels inside the pixel window, each
/// as `(y0, y1, x_min, x_max)`. The ink test isolates the body text's
/// dark red (accent2 `lumMod` 75%) from the slide's white background,
/// navy title band and grey logos: red clearly dominant over both other
/// channels, and not so dark as to catch the title's shadow.
fn ink_bands(
    pixels: &[u8],
    w: usize,
    x_range: (usize, usize),
    y_range: (usize, usize),
) -> Vec<(usize, usize, usize, usize)> {
    let is_ink = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        let (r, g, b) = (
            i32::from(pixels[i]),
            i32::from(pixels[i + 1]),
            i32::from(pixels[i + 2]),
        );
        r > 90 && r - g > 40 && r - b > 40
    };
    let mut bands: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut open: Option<(usize, usize, usize)> = None; // (y0, x_min, x_max)
    for y in y_range.0..y_range.1 {
        let mut lo = usize::MAX;
        let mut hi = 0_usize;
        for x in x_range.0..x_range.1 {
            if is_ink(x, y) {
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
        match (lo != usize::MAX, open.as_mut()) {
            (true, Some(o)) => {
                o.1 = o.1.min(lo);
                o.2 = o.2.max(hi);
            }
            (true, None) => open = Some((y, lo, hi)),
            (false, Some(_)) => {
                let (y0, xl, xh) = open.take().expect("open band");
                bands.push((y0, y - 1, xl, xh));
            }
            (false, None) => {}
        }
    }
    if let Some((y0, xl, xh)) = open {
        bands.push((y0, y_range.1 - 1, xl, xh));
    }
    bands
}

/// The right column is `<p:ph sz="quarter" idx="4"/>`, the same number
/// the master gave its `sldNum`. Its paragraphs must come out
/// left-aligned and top-anchored, from the master's `body idx="1"` and
/// `p:bodyStyle`, not right-aligned and centred from the `sldNum`.
#[test]
fn real_world_poi_custom_geo_s42_right_column_inherits_body_not_the_sldnum_sharing_its_idx() {
    let Some(pptx) = test_examples_pptx_or_skip("poi_customGeo.pptx") else {
        return;
    };
    let package =
        Package::open(&pptx, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let names = slide_part_names(&package);
    let slide42 = names
        .iter()
        .find(|n| n.ends_with("slides/slide42.xml"))
        .expect("fixture has slide42");
    let png_bytes =
        render_slide_png_with_theme(&pptx, slide42, SCALE_FX_ONE).expect("slide 42 renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (w, h),
        (960, 720),
        "9144000×6858000 EMU at scale 1.0 (9525 EMU/px) must be 960×720"
    );
    // The right content box is off (4645025, 2174875) ext (4041775,
    // 4149725) EMU = x[487.7, 912.0], y[228.3, 664.0] px. Window the scan
    // to x >= 480 (right of the left column) and y in [230, 650) — below
    // the `idx="3"` sub-heading above the box, above the footer logos
    // that overlap its last rows.
    let bands = ink_bands(&pixels, w as usize, (480, w as usize), (230, 650));
    assert!(
        bands.len() >= 8,
        "expected the right column's ~10 text rows; found {} ink bands: {bands:?}",
        bands.len()
    );
    // Right alignment's signature: every line's ink ends flush at the
    // box's right text edge ((4645025 + 4041775 - 91440) / 9525 = 902.4).
    // PowerPoint's export has lines ending at 629, 640, 637, 709, 745 …
    let flush: Vec<_> = bands.iter().filter(|b| b.3 >= 890).collect();
    let ragged: Vec<_> = bands.iter().filter(|b| b.3 <= 760).collect();
    assert!(
        ragged.len() >= 4,
        "left-aligned paragraphs must leave several lines ending well short \
         of the box's right text edge (PowerPoint's own export ends five of \
         them at x <= 745); found {} such lines out of {} — {} end flush at \
         x >= 890, which is the right-alignment signature of inheriting the \
         master sldNum's algn=\"r\" through the colliding idx=4. Bands: \
         {bands:?}",
        ragged.len(),
        bands.len(),
        flush.len()
    );
    // Top anchoring: the master's `body idx="1"` is `anchor="t"`, the
    // `sldNum` is `anchor="ctr"`. Centring this 10-line block inside the
    // 436px box pushed its first line from y~241 down to y~281.
    let first = bands.first().expect("at least one band");
    assert!(
        first.0 <= 258,
        "the first right-column line must sit near the box top (tIns 4.8px \
         below y=228.3, plus p:bodyStyle's 20% spcBef); PowerPoint's export \
         puts it at y=243. Found y0={} — a first line pushed this far down \
         is the vertical-centring signature of inheriting the master \
         sldNum's anchor=\"ctr\". Bands: {bands:?}",
        first.0
    );
}

/// The left column, `<p:ph sz="half" idx="2"/>`, collides with the
/// master's `dt idx="2"` instead — whose `algn="l"` happens to agree with
/// the correct answer, which is why only its *vertical* symptoms showed.
/// `p:bodyStyle`'s `spcBef` of 20% has to survive the `dt`'s `spcPts` 0,
/// and the block has to be top-anchored: PowerPoint's export runs the
/// column's twelve rows from y=241 to y=647, while centring it with no
/// inter-paragraph space compressed that to y=262..629.
#[test]
fn real_world_poi_custom_geo_s42_left_column_keeps_body_style_spc_bef_over_the_dt_sharing_its_idx()
{
    let Some(pptx) = test_examples_pptx_or_skip("poi_customGeo.pptx") else {
        return;
    };
    let package =
        Package::open(&pptx, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let names = slide_part_names(&package);
    let slide42 = names
        .iter()
        .find(|n| n.ends_with("slides/slide42.xml"))
        .expect("fixture has slide42");
    let png_bytes =
        render_slide_png_with_theme(&pptx, slide42, SCALE_FX_ONE).expect("slide 42 renders");
    let (w, _h, pixels) = decode_png(&png_bytes);
    // Left box: off (457200, 2174875) ext (4040188, 4149725) EMU =
    // x[48.0, 472.1], y[228.3, 664.0] px.
    let bands = ink_bands(&pixels, w as usize, (0, 480), (230, 660));
    assert!(
        bands.len() >= 8,
        "expected the left column's ~10 text rows; found {} ink bands: {bands:?}",
        bands.len()
    );
    let first = bands.first().expect("at least one band");
    let last = bands.last().expect("at least one band");
    assert!(
        first.0 <= 255,
        "the left column must be top-anchored (master body idx=\"1\" is \
         anchor=\"t\"; the dt idx=\"2\" sharing its idx is anchor=\"ctr\"). \
         PowerPoint's export starts it at y=241; found y0={}. Bands: \
         {bands:?}",
        first.0
    );
    assert!(
        last.1 >= 640,
        "with p:bodyStyle's 20% spcBef restored the twelve rows must reach \
         the bottom of the box as PowerPoint's export does (last ink row \
         y=647); the dt's spcPts-0 spcBef compressed them to y=629. Found \
         y1={}. Bands: {bands:?}",
        last.1
    );
}
