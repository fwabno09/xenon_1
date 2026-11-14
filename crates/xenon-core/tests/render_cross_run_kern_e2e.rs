//! Real-file pin for kerning across the boundary of two adjacent runs of one face.
//!
//! `Test_Examples/pptx/lo_sd_rightToLeftParagraph.pptx` authors its 28 pt bold word as two runs, `<a:t>T</a:t>` and `<a:t>ext</a:t>`, that differ only in
//! `smtClean="0"` (a proofing flag). PowerPoint's export sets "Text" in the width of the kerned word: its leftmost ink column is x = 271 (right edge 333,
//! the paragraph being right to left with `marL` 36 pt). The engine shaped each run alone, kerned nothing across `T`-`e`, and started the word at 267. The
//! same deck with the two runs merged renders at 271, which is what found it.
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

/// `(leftmost, rightmost)` dark-ink column in rows `y0..y1` among the columns `x0..x1`.
fn ink_extent(img: &(u32, u32, Vec<u8>), y0: u32, y1: u32, x0: u32, x1: u32) -> Option<(u32, u32)> {
    let (w, _, px) = img;
    let mut lo = u32::MAX;
    let mut hi = 0;
    for y in y0..y1 {
        for x in x0..x1.min(*w) {
            let i = ((y * w + x) * 4) as usize;
            let dist = 765 - (u32::from(px[i]) + u32::from(px[i + 1]) + u32::from(px[i + 2]));
            if dist > 200 {
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
    }
    (lo != u32::MAX).then_some((lo, hi))
}

#[test]
fn real_world_lo_sd_right_to_left_paragraph_t_ext_kerns_across_its_run_boundary() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_rightToLeftParagraph.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // The text sits left of the bullet (the export: x 352..378); rows 205..270 hold the one line.
    let (left, right) = ink_extent(&img, 205, 270, 232, 345).expect("the word has ink");
    assert!(
        left.abs_diff(271) <= 1,
        "the word starts at column 271 in the export, got {left} (267 before)"
    );
    assert!(
        right.abs_diff(333) <= 1,
        "the word ends at column 333 in the export, got {right}"
    );
}
