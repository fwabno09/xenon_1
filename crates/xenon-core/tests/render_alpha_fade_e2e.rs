//! Real-file pin for how opaque a one-colour fade is: PowerPoint truncates a fade's 8-bit alpha, the engine used to round it.
//!
//! `Test_Examples/pptx/lo_oox_gradient-multistep-transparency.pptx` is a white rectangle, 1,024 px wide, over a blue rounded rectangle, filled with a five-stop
//! gradient (`a:lin ang="10800000"`) whose stops are all `bg1` and whose alpha runs 0, 38, 79, 100 and 100 percent from the right edge. PowerPoint's export of
//! it (`PPTX_PNG's/lo_oox_gradient-multistep-transparency/slide1.png`) is 0.62 / 0.49 / 0.26 of a code value (R / G / B) darker, on average, across the
//! ramp than the engine's was: in a row through the middle of the slide, over columns 440 to 1009, PowerPoint's mean is 177.168 / 196.314 / 230.435. Rounding
//! the alpha to nearest (the engine) gave 177.784 / 196.804 / 230.695. `tools/ppt-calibration/gen_alpha_ramp_decks.py` measures why: `floor(255 * alpha(t))`.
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

#[test]
fn real_world_lo_oox_gradient_multistep_transparency_fade_is_no_more_opaque_than_powerpoints() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_gradient-multistep-transparency.pptx")
    else {
        return;
    };
    let (w, h, px) = render_slide(&bytes, "slide1.xml");
    assert_eq!((w, h), (1280, 720));
    let (y, from, to) = (360_u32, 440_u32, 1010_u32);
    let mut sum = [0.0_f64; 3];
    for x in from..to {
        let i = ((y * w + x) * 4) as usize;
        for (c, s) in sum.iter_mut().enumerate() {
            *s += f64::from(px[i + c]);
        }
    }
    let n = f64::from(to - from);
    let mean = sum.map(|s| s / n);
    let powerpoint = [177.168, 196.314, 230.435];
    for c in 0..3 {
        assert!(
            (mean[c] - powerpoint[c]).abs() <= 0.2,
            "channel {c}: the ramp's mean is {:.3} where PowerPoint's export has {:.3} (the engine used to round the alpha and sat +0.6 / +0.5 / +0.3 above it)",
            mean[c],
            powerpoint[c]
        );
    }
}
