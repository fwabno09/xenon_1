//! Real-file pins for where PowerPoint breaks a line that sits within a hair of
//! the box edge.
//!
//! PowerPoint lays text out in whole *master units* (1/576 inch, 1/8 pt,
//! 1587.5 EMU): each glyph's advance is a whole number of them, so a line is as
//! wide as the sum of its *rounded* advances, not of the exact ones. Measured
//! the exact way, three slides of the corpus broke a line on the wrong side of
//! the edge:
//!
//! * `poi_customGeo` slide 5 -- "the state board of education shall adopt" fits
//!   by 129 EMU (0.014 px) measured exactly, and PowerPoint wraps "adopt";
//! * `poi_2411-Performance_Up` slide 35 -- "Swap is disk-based Extension of
//!   RAM" is over by 0.12 px exactly, and PowerPoint keeps "RAM" on the line;
//! * `poi_60810` slide 19 -- "CONNECTION TO GLOBAL TALENT PROGRAMMES/R200" is
//!   over by 0.36 px exactly, and PowerPoint keeps it on one line.
//!
//! The expected values are **read from PowerPoint's own export** (`PPTX_PNG's`):
//! the right-hand extent of every row of text, which a wrong break moves by
//! 40 to 130 px. Rows are found as runs of rows holding dark ink; the pins allow
//! four pixels, far under the distance a moved word travels.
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

fn is_dark(px: &[u8], i: usize) -> bool {
    765 - (u32::from(px[i]) + u32::from(px[i + 1]) + u32::from(px[i + 2])) > 150
}

/// `(first row, rows past the last, left-most dark column, right-most dark
/// column)` of every run of consecutive rows holding dark ink within rows
/// `y0..y1` and columns `x0..x1`.
fn ink_bands(
    img: &(u32, u32, Vec<u8>),
    x0: u32,
    x1: u32,
    y0: u32,
    y1: u32,
) -> Vec<(u32, u32, u32, u32)> {
    let (w, h, px) = img;
    let mut out = Vec::new();
    let mut band: Option<(u32, u32, u32)> = None; // (start row, left, right)
    for y in y0..y1.min(*h) {
        let mut row_left = u32::MAX;
        let mut row_right = 0;
        for x in x0..x1.min(*w) {
            if is_dark(px, ((y * w + x) * 4) as usize) {
                row_left = row_left.min(x);
                row_right = row_right.max(x);
            }
        }
        let has_ink = row_left != u32::MAX;
        match (&mut band, has_ink) {
            (None, true) => band = Some((y, row_left, row_right)),
            (Some((_, l, r)), true) => {
                *l = (*l).min(row_left);
                *r = (*r).max(row_right);
            }
            (Some((start, l, r)), false) => {
                out.push((*start, y, *l, *r));
                band = None;
            }
            (None, false) => {}
        }
    }
    if let Some((start, l, r)) = band {
        out.push((start, y1.min(*h), l, r));
    }
    out
}

fn assert_right_edges(got: &[(u32, u32, u32, u32)], want: &[u32], what: &str) {
    assert_eq!(
        got.len(),
        want.len(),
        "{what}: {} rows of text expected, found {got:?}",
        want.len()
    );
    for (i, (band, w)) in got.iter().zip(want).enumerate() {
        assert!(
            band.3.abs_diff(*w) <= 4,
            "{what}: row {i} ends at column {}, PowerPoint's export has {w} (all: {got:?})",
            band.3
        );
    }
}

#[test]
fn real_world_customgeo_slide5_wraps_adopt_onto_the_third_line() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_customGeo.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide5.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // The export's eight rows of body text (the banner ends above row 200 and
    // the citation starts at row 621). Row two ends at 747 because "adopt" is
    // not on it; unrounded it ended at 877 with the word still there.
    let rows = ink_bands(&img, 0, 960, 200, 612);
    assert_right_edges(
        &rows,
        &[676, 747, 809, 857, 790, 864, 728, 232],
        "customGeo s5",
    );
}

#[test]
fn real_world_2411_slide35_keeps_ram_on_the_first_bullet_line() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_2411-Performance_Up.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide35.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // The four bullet rows right of the vertical logo. "RAM" ends the first
    // one at column 899; unrounded it wrapped to a row of its own and the
    // first row ended at 796.
    let rows = ink_bands(&img, 180, 940, 140, 395);
    assert_right_edges(&rows, &[899, 897, 499, 878], "2411 s35");
}

#[test]
fn real_world_60810_slide19_keeps_its_heading_on_one_line() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_60810.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide19.xml");
    assert_eq!((img.0, img.1), (960, 540));
    // The export has nothing between the top decoration (ends row 59) and
    // row 90. Unrounded, the last word of the bottom-anchored title wrapped
    // onto a line of its own, which pushed a short word up into rows 60..75.
    let rows = ink_bands(&img, 0, 960, 62, 90);
    assert!(
        rows.is_empty(),
        "a word of the title wrapped onto its own line, ink rows {rows:?}"
    );
}
