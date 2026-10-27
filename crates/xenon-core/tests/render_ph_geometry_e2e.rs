//! Real-file pixel pins for a placeholder that **inherits its geometry** from its layout.
//!
//! `Test_Examples/pptx/lo_sd_customshape-bitmapfill-srcrect.pptx` slide 1 is one `p:pic` with `<p:ph idx="1"/>` and an empty `p:spPr`
//! (a picture dropped into a content placeholder). Its layout's placeholder 1 carries the box AND `a:prstGeom prst="roundRect"` (`adj` 10813):
//! PowerPoint's own export clips the red picture to that rounded rectangle, its four corners white. This engine took the box from the layout
//! but read the geometry only from the slide's own `p:spPr`, found none and drew the picture square-cornered.
//!
//! The pins are **read from that export** (`PPTX_PNG's/.../slide1.png`, 1285 x 718): twelve pixels in the corners of the picture's bounding box
//! (`x` 650..1226, `y` 140..560), outside the rounded corners, which are white there, and seven well inside it, which are red.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

const DECK: &str = "lo_sd_customshape-bitmapfill-srcrect.pptx";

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

/// White in the export: the picture box's corners, outside the rounded corners.
const WHITE: [(u32, u32); 12] = [
    (650, 140),
    (1226, 140),
    (650, 560),
    (1226, 560),
    (653, 143),
    (1223, 143),
    (653, 557),
    (1223, 557),
    (662, 152),
    (1214, 152),
    (662, 548),
    (1214, 548),
];

/// Red in the export: well inside the picture.
const RED: [(u32, u32); 7] = [
    (938, 350),
    (680, 170),
    (1196, 170),
    (680, 530),
    (1196, 530),
    (700, 150),
    (1176, 150),
];

/// The picture is clipped to its LAYOUT placeholder's rounded rectangle.
#[test]
fn real_world_picture_placeholder_takes_its_layouts_rounded_rectangle() {
    let Some(bytes) = test_examples_pptx_or_skip(DECK) else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (1285, 718));
    for (x, y) in WHITE {
        let got = px(&img, x, y);
        assert!(
            got.iter().all(|&c| c >= 240),
            "({x}, {y}) is {got:?}: PowerPoint's export is white outside the rounded corner"
        );
    }
    for (x, y) in RED {
        let got = px(&img, x, y);
        assert!(
            got[0] >= 240 && got[1] <= 30 && got[2] <= 30,
            "({x}, {y}) is {got:?}: PowerPoint's export is red inside the picture"
        );
    }
}
