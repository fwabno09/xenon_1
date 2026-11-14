//! Real-file pin for a Wingdings bullet drawn as geometry (`a:buChar char="v"`).
//!
//! `Test_Examples/pptx/lo_sd_rightToLeftParagraph.pptx` authors a right-to-left paragraph (`algn="r" rtl="1"`, `marL` 36 pt, `indent` -36 pt) with
//! `<a:buFont typeface="Wingdings"/><a:buChar char="v"/>` at 28 pt. Wingdings' byte `0x76` is four small diamonds; PowerPoint's export has their ink at columns
//! 352 to 378 (the text's right edge, 333, is `marL` in from the 382.4 margin and the bullet hangs at the margin). The engine drew the plain letter "v" of its
//! stand-in face there, 15 px wide at columns 366 to 381.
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
    let slide = names
        .iter()
        .find(|n| n.ends_with(slide_file))
        .unwrap_or_else(|| panic!("{slide_file} present in {names:?}"));
    let png = render_slide_png_with_theme(bytes, slide, SCALE_FX_ONE).expect("renders");
    decode_png(&png)
}

/// `(leftmost, rightmost, topmost, bottommost)` dark-ink pixel among the columns `x0..x1` of rows `y0..y1`.
fn ink_box(
    img: &(u32, u32, Vec<u8>),
    y0: u32,
    y1: u32,
    x0: u32,
    x1: u32,
) -> Option<(u32, u32, u32, u32)> {
    let (w, _, px) = img;
    let (mut lo, mut hi, mut top, mut bottom) = (u32::MAX, 0, u32::MAX, 0);
    for y in y0..y1 {
        for x in x0..x1.min(*w) {
            let i = ((y * w + x) * 4) as usize;
            let dist = 765 - (u32::from(px[i]) + u32::from(px[i + 1]) + u32::from(px[i + 2]));
            if dist > 200 {
                lo = lo.min(x);
                hi = hi.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
            }
        }
    }
    (lo != u32::MAX).then_some((lo, hi, top, bottom))
}

#[test]
fn real_world_lo_sd_right_to_left_paragraph_wingdings_v_bullet_is_four_diamonds_at_the_margin() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_rightToLeftParagraph.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // Right of the text (which ends at 333): the mark. The export has it from 352 to 378.
    let (left, right, top, bottom) = ink_box(&img, 205, 270, 340, 392).expect("the bullet has ink");
    assert!(
        left.abs_diff(352) <= 2 && right.abs_diff(378) <= 2,
        "the export's bullet spans columns 352..378, got {left}..{right} (366..381 for the letter before)"
    );
    // Four diamonds make a mark about as tall as it is wide (1480 units against 1480), not a 15 x 16 letter's.
    let (w, h) = (right - left + 1, bottom - top + 1);
    assert!(
        w.abs_diff(27) <= 3 && h.abs_diff(27) <= 3,
        "the mark is about 27 x 27 px, got {w} x {h}"
    );
}
