//! Real-file pins for **Century Gothic set at its own advance widths**.
//!
//! `Test_Examples/pptx/poi_themes.pptx` slide 4 ("Austin" theme, Century Gothic for both theme fonts) has a green bold-italic title, "Austin Theme", and white
//! regular text in a green box. In PowerPoint's own export (960 x 720) the title's ink runs from x = 119 to x = 459 and the box text's from x = 524 to
//! x = 767 (243 px wide). This engine set both in Liberation Sans at one uniform ratio (`1.025`): the title ended at x = 478, 19 px too long (Liberation Sans
//! Bold Italic is 2.6% WIDER than Century Gothic Bold Italic, the ratio widened it a further 2.5%), and the box text came out 230 px wide, 5% too narrow (the
//! regular cut is 4.3% NARROWER than Century Gothic's); LibreOffice, which has the real face, matched PowerPoint. The stand-in is now Liberation Sans set at
//! the real face's own advances, and its pairs are not kerned (the real files have no kerning data at all).
//!
//! The pins are **read from that export** (`PPTX_PNG's/poi_themes/slide4.png`): the extreme columns holding the title's green ink and the box text's white ink.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

const DECK: &str = "poi_themes.pptx";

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

fn px(img: &(u32, u32, Vec<u8>), x: u32, y: u32) -> [u8; 3] {
    let i = ((y * img.0 + x) * 4) as usize;
    [img.2[i], img.2[i + 1], img.2[i + 2]]
}

/// The leftmost and rightmost columns inside `[x0, x1) x [y0, y1)` holding a pixel `ink` accepts.
fn ink_columns(
    img: &(u32, u32, Vec<u8>),
    (x0, y0, x1, y1): (u32, u32, u32, u32),
    ink: impl Fn([u8; 3]) -> bool,
) -> (u32, u32) {
    let mut cols = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| ink(px(img, x, y)))
        .map(|(x, _)| x);
    let first = cols.next().expect("some ink in the window");
    let (lo, hi) = cols.fold((first, first), |(lo, hi), x| (lo.min(x), hi.max(x)));
    (lo, hi)
}

/// The title is as wide as PowerPoint's: its green ink ends at x = 459 in the export (the parent render ended at 478, 19 px too long).
#[test]
fn real_world_century_gothic_bold_italic_title_is_as_wide_as_powerpoints() {
    let Some(bytes) = test_examples_pptx_or_skip(DECK) else {
        return;
    };
    let img = render_slide(&bytes, "slide4.xml");
    assert_eq!((img.0, img.1), (960, 720));
    let (left, right) = ink_columns(&img, (60, 150, 700, 260), |[r, g, b]| {
        b < 120 && g > 140 && r < 190
    });
    assert!(
        left.abs_diff(119) <= 2,
        "title ink starts at {left}, PowerPoint's at 119"
    );
    assert!(
        right.abs_diff(459) <= 4,
        "title ink ends at {right}, PowerPoint's at 459"
    );
}

/// The regular text in the green box is as wide as PowerPoint's: 243 px of white ink from x = 524 (the parent render's was 230 px, 5% narrow).
#[test]
fn real_world_century_gothic_regular_text_is_as_wide_as_powerpoints() {
    let Some(bytes) = test_examples_pptx_or_skip(DECK) else {
        return;
    };
    let img = render_slide(&bytes, "slide4.xml");
    let (left, right) = ink_columns(&img, (495, 470, 795, 580), |[r, g, b]| {
        r.min(g).min(b) > 225
    });
    assert!(
        left.abs_diff(524) <= 4,
        "box text starts at {left}, PowerPoint's at 524"
    );
    assert!(
        (right - left).abs_diff(243) <= 3,
        "box text is {} px wide, PowerPoint's is 243",
        right - left
    );
}
