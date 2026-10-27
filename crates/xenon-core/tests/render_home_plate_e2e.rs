//! Real-file pins for **`homePlate`'s own text rectangle** in a SmartArt drawing.
//!
//! `Test_Examples/pptx/poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide 9 is four SmartArt `homePlate`s (`<a:avLst/>`: the preset's own default `adj`, rotated
//! 180 degrees so the point faces left) holding 24 pt bold lines in Lucida Sans Unicode, centred. PowerPoint sets that text in the preset's own text rectangle
//! (`r = ir = (x1 + r) / 2`: half of the point's depth off the pointed side), which is not the whole box the layout engine writes into `dsp:txXfrm`: its second
//! line in the first box ("point to another.") is centred 12 px to the right of where the box's whole width centres it -- `dx1 / 4`, `dx1 = ss / 2` = 48.2 px
//! there, which is also how the default `adj` was measured: 50000, not the 16667 the engine used to carry. The third box's first line stops before "at"
//! (`3- A circle can be drawn centered` / `at any point and with any chosen`) where the engine, with 13 pt more room, took the word onto the line.
//!
//! The numbers below are the white text pixels (every channel over 190) inside `x` in `[246, 752)` of PowerPoint's own export
//! (`PPTX_PNG's/poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1_s9/slide9.png`); `[246, 752)` keeps the boxes' own white outlines out.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

const DECK: &str = "poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx";

/// `Test_Examples/pptx/{name}`, or `None` with a loud `SKIPPED` line on a machine without the (untracked, not-rights-cleared) local corpus --
/// the same helper `render_e2e.rs` carries, copied because integration-test files are separate crates.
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
    let slide = names
        .iter()
        .find(|n| n.ends_with(slide_file))
        .unwrap_or_else(|| panic!("{slide_file} present in {names:?}"));
    let png = render_slide_png_with_theme(bytes, slide, SCALE_FX_ONE).expect("renders");
    decode_png(&png)
}

/// The leftmost and rightmost column in `[246, 752)` holding a white text pixel (every channel over 190) in the rows `y0..=y1`.
fn white_ink_extent(img: &(u32, u32, Vec<u8>), y0: u32, y1: u32) -> (u32, u32) {
    let white = |x: u32, y: u32| {
        let i = ((y * img.0 + x) * 4) as usize;
        img.2[i] > 190 && img.2[i + 1] > 190 && img.2[i + 2] > 190
    };
    let cols: Vec<u32> = (246..752)
        .filter(|&x| (y0..=y1).any(|y| white(x, y)))
        .collect();
    (
        *cols.first().expect("ink in the rows"),
        *cols.last().expect("ink in the rows"),
    )
}

#[test]
fn real_world_smartart_home_plate_text_is_set_in_the_presets_own_text_rectangle() {
    let Some(bytes) = test_examples_pptx_or_skip(DECK) else {
        return;
    };
    let img = render_slide(&bytes, "slide9.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // The first box's second line, "point to another.": PowerPoint's ink runs x 374..630. With the box's whole width as its text rectangle the line sat
    // 12 px to the left (362..618): the same 257 px of ink, centred on the wrong column.
    let (left, right) = white_ink_extent(&img, 203, 232);
    assert!(
        left.abs_diff(374) <= 3 && right.abs_diff(630) <= 3,
        "'point to another.' spans x {left}..{right}, PowerPoint's export has 374..630"
    );
    // The third box's first line, "3- A circle can be drawn centered": it ends at x 743 in PowerPoint's export, and at 749 when "at" fits as well.
    let (_, right) = white_ink_extent(&img, 374, 398);
    assert!(
        right.abs_diff(743) <= 3,
        "the third box's first line ends at x {right}, PowerPoint's export has 743 (\"at\" belongs on the next line)"
    );
}
