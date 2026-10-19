//! Real-file pin for PowerPoint's grid-fitted text: capitals 15 rows, baseline on a row.
//!
//! `Test_Examples/google_slides/gslides_002_text_heavy_4sl.pptx` slide 1's third text box is
//! `Ledger kernel chalk cobalt jetty signal.` in Calibri 18 pt (24 px to the em), black-ish
//! `#333333`, at `y = 2100000` EMU. **PowerPoint's own export** (`PPTX_PNG's/
//! gslides_002_text_heavy_4sl/slide1.png`) draws the leading `L` with its stem on rows
//! `232..=246` -- exactly 15, the top row and the bottom row both fully inked and the rows above
//! and below it empty -- the interpreter's height for Calibri at 24 px. Carlito, unhinted and
//! 0.0070 em taller, drew it 15.5 rows from 232.25 to 247.75, soft at both ends.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn test_examples_or_skip(rel: &str) -> Option<Vec<u8>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("Test_Examples")
        .join(rel);
    if !path.exists() {
        println!("SKIPPED: Test_Examples/{rel} not present (ad hoc, untracked, not-rights-cleared local corpus)");
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {rel}: {e}")))
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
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
    decode_png(&render_slide_png_with_theme(bytes, slide, SCALE_FX_ONE).expect("renders"))
}

/// Ink coverage of one pixel against the `#333333` text colour on a white page.
fn coverage(img: &(u32, u32, Vec<u8>), x: u32, y: u32) -> f64 {
    let i = ((y * img.0 + x) * 4) as usize;
    let grey = f64::from(img.2[i]);
    (255.0 - grey) / (255.0 - 51.0)
}

/// The text-colour stem of the line's first glyph: the column of `x0..x1` with the most ink in
/// `y0..y1` -- the `L`'s vertical bar.
fn stem_column(img: &(u32, u32, Vec<u8>), x0: u32, x1: u32, y0: u32, y1: u32) -> u32 {
    (x0..x1)
        .max_by(|&a, &b| {
            let ink = |x: u32| (y0..y1).map(|y| coverage(img, x, y)).sum::<f64>();
            ink(a).partial_cmp(&ink(b)).unwrap()
        })
        .unwrap()
}

#[test]
fn real_world_calibri_18pt_capital_l_is_exactly_15_rows_on_crisp_edges() {
    let Some(bytes) = test_examples_or_skip("google_slides/gslides_002_text_heavy_4sl.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!(
        (img.0, img.1),
        (1280, 720),
        "the deck's own 16:9 sldSz at 96 DPI"
    );
    let x = stem_column(&img, 58, 68, 226, 252);
    // The export: rows 232..=246 are the stem (0.96-1.0), row 231 and row 247 are bare paper.
    for y in 232..=246 {
        assert!(
            coverage(&img, x, y) >= 0.9,
            "row {y} of the stem is inked: {:.3}",
            coverage(&img, x, y)
        );
    }
    assert!(
        coverage(&img, x, 231) <= 0.05,
        "row 231 (above the capital) is bare: {:.3}",
        coverage(&img, x, 231)
    );
    assert!(
        coverage(&img, x, 247) <= 0.05,
        "row 247 (below the baseline) is bare: {:.3}",
        coverage(&img, x, 247)
    );
}
