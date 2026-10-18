//! Real-file pixel pins for `a:path path="circle"` gradients whose focus is
//! **not** the middle of the tile (the focal case of
//! `xenon_raster::backend::radial_gradient_shader`).
//!
//! `Test_Examples/pptx/poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` is the
//! one deck in the corpus whose slides draw such a background: the layout's
//! `p:bgRef idx="1002"` resolves to the "Concourse" theme's second
//! `bgFillStyleLst` entry, `<a:path path="circle"><a:fillToRect l="65000"
//! b="98000"/></a:path>`, over a 4:3 slide with no `a:tileRect`. PowerPoint's
//! own export of slides 2 and 3 (identical backgrounds) is a light glow in the
//! top-right corner falling off to black at the far corner. The expected greys
//! below are **read from that export** (`PPTX_PNG's/.../slide3.png`), not from
//! this engine; the concentric model this engine used before missed them by
//! up to 69 code values.
//!
//! Each pin allows three code values: the render samples the ladder through a
//! 64-step table, and the export is itself 8-bit.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

const GEOMLEC1: &str = "poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx";

/// `Test_Examples/pptx/{name}`, or `None` with a loud `SKIPPED` line on a
/// machine without the (untracked, not-rights-cleared) local corpus -- the
/// same helper `render_e2e.rs` carries, copied because integration-test files
/// are separate crates.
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

/// `(x, y, the export's grey)` -- samples on the top edge, the right edge, the
/// left edge and the bottom-right of the bottom edge, every one clear of the
/// slide's own text, picture and corner graphic in the export.
const GEOMLEC1_BACKGROUND_PINS: [(u32, u32, u8); 26] = [
    (0, 0, 0),
    (60, 0, 17),
    (120, 0, 34),
    (240, 0, 67),
    (360, 0, 100),
    (480, 0, 134),
    (576, 0, 160),
    (700, 0, 166),
    (800, 0, 171),
    (959, 0, 179),
    (940, 0, 178),
    (940, 120, 172),
    (940, 240, 165),
    (940, 330, 153),
    (940, 450, 109),
    (940, 600, 53),
    (940, 719, 9),
    (10, 0, 3),
    (10, 120, 22),
    (10, 240, 31),
    (10, 330, 32),
    (10, 450, 28),
    (10, 600, 16),
    (720, 719, 62),
    (900, 719, 25),
    (959, 719, 0),
];

fn assert_geomlec1_background(slide_file: &str) {
    let Some(bytes) = test_examples_pptx_or_skip(GEOMLEC1) else {
        return;
    };
    let img = render_slide(&bytes, slide_file);
    assert_eq!((img.0, img.1), (960, 720));
    for (x, y, want) in GEOMLEC1_BACKGROUND_PINS {
        let got = px(&img, x, y);
        for (c, v) in got.into_iter().enumerate() {
            assert!(
                v.abs_diff(want) <= 3,
                "{slide_file} ({x}, {y}) channel {c} is {v}, PowerPoint's export has {want}"
            );
        }
    }
}

/// Slide 3: the focus is the slide's top-right corner (the focus rectangle's
/// right and top edges), the last ring is the circle through the slide's
/// corners, and each pixel's gradient parameter is its fraction of the way from
/// the focus to that circle along the ray through it. On the top edge that makes
/// `pos=40000` land at exactly `x = 576`.
#[test]
fn real_world_geomlec1_slide3_background_follows_powerpoints_off_centre_circle_focus() {
    assert_geomlec1_background("slide3.xml");
}

/// Slide 2 has the same layout background and so the same export.
#[test]
fn real_world_geomlec1_slide2_background_follows_powerpoints_off_centre_circle_focus() {
    assert_geomlec1_background("slide2.xml");
}
