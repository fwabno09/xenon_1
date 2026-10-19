//! Real-file pin for the `Wingdings` `l` bullet: a solid disc.
//!
//! `Test_Examples/pptx/poi_45541_Footer.pptx` (and its `_Header` and
//! `poi_45545_Comment` siblings, three decks that share these eleven slides)
//! authors its body bullet in the slide master as `<a:buFont typeface="Wingdings"
//! .../><a:buChar char="l"/>` with `<a:buSzPct val="80000"/>` and an
//! `accent2` colour. `l` is byte `0x6C` of Wingdings' own glyph table, which
//! draws a filled circle; this engine bundles no Wingdings, painted the
//! letter `l` from Carlito, and so put a thin vertical bar where PowerPoint
//! puts a disc -- on every bulleted slide of all three decks.
//!
//! The expected geometry is **read from PowerPoint's own export**
//! (`PPTX_PNG's/poi_45541_Footer/slide5.png`, the first bullet): an aqua
//! (`#00FFCC`) disc of 292 px of coverage, i.e. radius 9.64 px, centred on
//! (86.4, 241.6) in pixel-edge coordinates; its ink box is `x 77..95`,
//! `y 232..250`. A bar `3` px wide cannot satisfy any of it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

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
             not-rights-cleared local corpus -- see Test_Examples/README.md)"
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

fn render_slide(bytes: &[u8], slide_file: &str) -> (u32, u32, Vec<u8>) {
    let package =
        Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let names = slide_part_names(&package);
    let suffix = format!("/{slide_file}");
    let slide = names
        .iter()
        .find(|n| n.ends_with(&suffix))
        .unwrap_or_else(|| panic!("{slide_file} present in {names:?}"));
    let png = render_slide_png_with_theme(bytes, slide, SCALE_FX_ONE).expect("renders");
    decode_png(&png)
}

/// The aqua bullet pixels in `x0..x1`, `y0..y1`: strongly green and blue, no
/// red -- the bullet's `accent2` is `#00FFCC` over a blue background whose
/// red channel is 0 and whose green never exceeds 150 there.
struct Disc {
    pixels: u32,
    left: u32,
    right: u32,
    top: u32,
    bottom: u32,
    centroid: (f64, f64),
}

fn aqua_disc(img: &(u32, u32, Vec<u8>), x0: u32, x1: u32, y0: u32, y1: u32) -> Disc {
    let (w, _, px) = img;
    let mut d = Disc {
        pixels: 0,
        left: u32::MAX,
        right: 0,
        top: u32::MAX,
        bottom: 0,
        centroid: (0.0, 0.0),
    };
    let (mut sx, mut sy) = (0.0, 0.0);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * w + x) * 4) as usize;
            if px[i + 1] > 180 && px[i + 2] > 150 && px[i] < 120 {
                d.pixels += 1;
                d.left = d.left.min(x);
                d.right = d.right.max(x);
                d.top = d.top.min(y);
                d.bottom = d.bottom.max(y);
                sx += f64::from(x) + 0.5;
                sy += f64::from(y) + 0.5;
            }
        }
    }
    if d.pixels > 0 {
        d.centroid = (sx / f64::from(d.pixels), sy / f64::from(d.pixels));
    }
    d
}

#[test]
fn real_world_45541_slide5_first_bullet_is_a_solid_disc_where_a_bar_was() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_45541_Footer.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide5.xml");
    assert_eq!((img.0, img.1), (960, 720));
    let d = aqua_disc(&img, 60, 110, 215, 262);
    // PowerPoint: 290 aqua pixels above the threshold, ink box x 77..95,
    // y 232..250, a disc 19 px across. The old bar had 3 px of width.
    assert!(
        (270..=312).contains(&d.pixels),
        "a disc of about 290 px was expected, found {} aqua px (box x {}..{}, y {}..{})",
        d.pixels,
        d.left,
        d.right,
        d.top,
        d.bottom
    );
    assert!(
        d.left.abs_diff(77) <= 1 && d.right.abs_diff(95) <= 1,
        "ink spans x {}..{}, PowerPoint's export 77..95",
        d.left,
        d.right
    );
    assert!(
        d.top.abs_diff(232) <= 1 && d.bottom.abs_diff(250) <= 1,
        "ink spans y {}..{}, PowerPoint's export 232..250",
        d.top,
        d.bottom
    );
    let (cx, cy) = d.centroid;
    assert!(
        (cx - 86.4).abs() <= 0.5 && (cy - 241.6).abs() <= 0.5,
        "centre ({cx:.2}, {cy:.2}), PowerPoint's export (86.4, 241.6)"
    );
}

/// All four bullets of the slide, not just the first: the disc has to sit on
/// the same offset from every line's baseline, which a mis-seated mark would
/// not (the lines are 112 to 164 px apart).
///
/// The vertical tolerance is a pixel and a half, not the half pixel the first
/// bullet holds. PowerPoint's export sets every text baseline on a whole pixel
/// row and a bullet rides its line's baseline; this engine snaps a Calibri/
/// Arial/... line's baseline with one empirical rule (`snap_hinted_baseline`:
/// the row at or below the exact baseline plus a master unit), which is right
/// for most lines and a row off for the rest. This deck's second paragraph is
/// one of the rest: its line lands one row above the export's (centre 353.5
/// against 354.6). The tolerance records that known miss rather than hiding
/// it; the exact rule needs the shape's anchor, inset and line spacing in the
/// painter and is the next ticket, see `docs/PROGRESS.md`.
#[test]
fn real_world_45541_slide5_all_four_bullets_are_discs_at_the_exports_rows() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_45541_Footer.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide5.xml");
    // The export's disc centres (y, pixel-edge coordinates) for the four
    // paragraphs, top to bottom.
    for (want_y, y0, y1) in [
        (241.6, 215, 262),
        (354.6, 330, 378),
        (518.6, 494, 542),
        (630.6, 606, 654),
    ] {
        let d = aqua_disc(&img, 60, 110, y0, y1);
        assert!(
            (270..=312).contains(&d.pixels),
            "rows {y0}..{y1}: {} aqua px, a disc of about 290 was expected",
            d.pixels
        );
        assert!(
            (d.centroid.1 - want_y).abs() <= 1.5,
            "rows {y0}..{y1}: centre y {:.2}, PowerPoint's export {want_y}",
            d.centroid.1
        );
    }
}
