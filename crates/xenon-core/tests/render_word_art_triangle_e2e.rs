//! Real-file pins for **`textTriangleInverted` WordArt**.
//!
//! `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide 1 sets "Test solid line border; text fill" in a 54 pt Cambria line under `a:prstTxWarp
//! prst="textTriangleInverted"`: in PowerPoint's export (960 x 720) the line's top is flat and its bottom is a point -- the baseline runs from y = 649 at
//! the left, down to y = 680 under the middle of the shape, and back up to 650 on the right. This engine did not model the preset and painted the line flat
//! (a baseline at y = 675 everywhere, 4.47 blur over the line's region; 3.02 with the warp).
//!
//! The envelope itself is pinned against PowerPoint's own layout of a row of H's in `xenon-raster`'s `triangle_envelopes_match_the_stems_powerpoint_laid_out`;
//! this pins it on the real slide: the lowest dark ink row (any channel under 150) in windows along the line, read from the export
//! (`PPTX_PNG's/lo_sd_tdf114848/slide1.png`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

const DECK: &str = "lo_sd_tdf114848.pptx";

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

/// The lowest row in `[606, 715)` holding a pixel with a channel under 150 inside columns `[x0, x1)`.
fn lowest_dark_row(img: &(u32, u32, Vec<u8>), x0: u32, x1: u32) -> u32 {
    (606..715)
        .rev()
        .find(|&y| {
            (x0..x1).any(|x| {
                let i = ((y * img.0 + x) * 4) as usize;
                img.2[i].min(img.2[i + 1]).min(img.2[i + 2]) < 150
            })
        })
        .expect("some ink in the window")
}

#[test]
fn real_world_triangle_inverted_line_has_a_point_for_a_bottom_edge() {
    let Some(bytes) = test_examples_pptx_or_skip(DECK) else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // (window, PowerPoint's lowest dark row): the baseline climbs from 680 in the middle to 649 and 650 at the two ends. The flat render had 675 in all
    // four, so the ends were 25 rows low and the middle 5 high.
    for ((x0, x1), want) in [
        ((80, 150), 649),
        ((200, 260), 659),
        ((440, 520), 680),
        ((800, 870), 650),
    ] {
        let got = lowest_dark_row(&img, x0, x1);
        assert!(
            got.abs_diff(want) <= 4,
            "lowest ink in columns {x0}..{x1} is row {got}, PowerPoint's export has {want}"
        );
    }
}
