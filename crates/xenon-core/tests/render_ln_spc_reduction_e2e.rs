//! Real-file pins for how `a:normAutofit@lnSpcReduction` composes with an
//! authored percentage line spacing.
//!
//! `Test_Examples/pptx/poi_customGeo.pptx` slide 38's content placeholder
//! authors `<a:normAutofit fontScale="85000" lnSpcReduction="20000"/>` and
//! `<a:lnSpc><a:spcPct val="120000"/></a:lnSpc>` on every paragraph. PowerPoint
//! takes the reduction **off the percentage**: `120% - 20% = 100%` of the
//! 1.2 em line, so a wrapped line steps by 43.95 px at its 27 pt. This engine
//! placed the FIRST baseline that way (an earlier run measured it on this very
//! slide) but stepped every later line by `120% x (1 - 20%) = 96%`, 1.8 px too
//! little per line, which stacked into a 17 px drift by the last of ten lines.
//!
//! The expected values are **read from PowerPoint's own export**
//! (`PPTX_PNG's/poi_customGeo/slide38.png`): the top row of each text line's ink.
//! A line's ink top is set by its tallest glyph, identically in the export and
//! here (same advances, same size), so the pins allow three pixels.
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

/// The first row of every run of consecutive rows holding dark ink (the three
/// channels' distance from white summing past 200) within rows `y0..y1`.
fn ink_band_tops(img: &(u32, u32, Vec<u8>), y0: u32, y1: u32) -> Vec<u32> {
    let (w, _, px) = img;
    let mut tops = Vec::new();
    let mut in_band = false;
    for y in y0..y1 {
        let has_ink = (0..*w).any(|x| {
            let i = ((y * w + x) * 4) as usize;
            765 - (u32::from(px[i]) + u32::from(px[i + 1]) + u32::from(px[i + 2])) > 200
        });
        if has_ink && !in_band {
            tops.push(y);
        }
        in_band = has_ink;
    }
    tops
}

#[test]
fn real_world_customgeo_slide38_steps_its_lines_by_the_authored_percentage_less_the_reduction() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_customGeo.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide38.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // The export's line tops, top to bottom (rows 200..700 hold only the body
    // text; the title banner ends above row 150).
    let want = [206, 249, 316, 351, 395, 454, 497, 540, 583, 627];
    let got = ink_band_tops(&img, 200, 700);
    assert_eq!(
        got.len(),
        want.len(),
        "ten text lines expected, ink bands start at {got:?}"
    );
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!(
            g.abs_diff(w) <= 3,
            "line {i}: ink starts at row {g}, PowerPoint's export has {w} (all: {got:?})"
        );
    }
}
