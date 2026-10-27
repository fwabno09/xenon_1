//! Real-file pixel pins for a **shape's picture fill that is cropped**: `a:stretch/a:fillRect` on a `p:sp`.
//!
//! `Test_Examples/pptx/lo_sd_tdf134210.pptx` slide 1 is an ellipse (81 px) filled with a 156 x 238 portrait:
//! `<a:srcRect/>` and `<a:stretch><a:fillRect t="-26000" b="-26000"/></a:stretch>`. The picture is stretched over a rect 52% taller than the
//! ellipse and the ellipse shows its middle: PowerPoint's own export is the head and shoulders. This engine read neither `a:srcRect` nor
//! `a:fillRect` off a shape's fill, so it painted the whole portrait squashed into the circle (the suit and tie, the face half the size).
//!
//! The pins are **read from that export** (`PPTX_PNG's/.../slide1.png`, 960 x 720): fourteen points inside the circle where the export is smooth
//! (a 5 x 5 spread under 8 code values) and the uncropped render was 50 to 180 code values off. Each must now be within 20 on every channel; the
//! render is within 9 at all of them.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

const DECK: &str = "lo_sd_tdf134210.pptx";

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

/// `(x, y, the export's RGB)`.
const PINS: [(u32, u32, [u8; 3]); 14] = [
    (478, 324, [215, 183, 157]),
    (485, 325, [225, 200, 186]),
    (488, 327, [233, 215, 205]),
    (483, 329, [227, 206, 193]),
    (486, 330, [232, 213, 203]),
    (489, 331, [229, 208, 196]),
    (450, 375, [171, 163, 144]),
    (506, 377, [165, 163, 146]),
    (508, 378, [162, 159, 141]),
    (509, 379, [162, 159, 140]),
    (458, 384, [93, 51, 20]),
    (460, 387, [87, 47, 17]),
    (475, 390, [56, 26, 12]),
    (471, 394, [94, 52, 32]),
];

/// The portrait is cropped by the fill rect: the circle shows the head and shoulders, as PowerPoint's does.
#[test]
fn real_world_shape_picture_fill_is_cropped_by_its_stretch_fill_rect() {
    let Some(bytes) = test_examples_pptx_or_skip(DECK) else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (960, 720));
    for (x, y, want) in PINS {
        let got = px(&img, x, y);
        for c in 0..3 {
            assert!(
                got[c].abs_diff(want[c]) <= 20,
                "({x}, {y}) is {got:?}, PowerPoint's export has {want:?}"
            );
        }
    }
}
