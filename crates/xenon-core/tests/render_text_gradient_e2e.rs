//! Real-file pin for GRADIENT-filled text: a run's `a:rPr/a:gradFill` is one gradient laid over the run's whole line (or, for a line a WordArt warp bends, over the frame), not a
//! flat colour.
//!
//! `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide 2 fills its eight WordArt words with a five-stop vertical gradient (light, light, dark, light, light at 0 / 9 / 50 / 79 /
//! 100 %, `a:lin ang="5400000"`); the engine painted every letter in the gradient's mean colour, `[108, 147, 216]`. Rule 57 of `docs/PROGRESS.md`, measured on
//! `tools/ppt-calibration/gen_text_gradient_decks.py`. The pixels below are PowerPoint's own export (`PPTX_PNG's/lo_sd_tdf114848_s2/slide1.png`), each at least four pixels
//! inside a letter in both renders: dark where the gradient's middle falls, light at its ends, 45 or more levels from the flat colour.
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

fn rgb(img: &(u32, u32, Vec<u8>), x: u32, y: u32) -> [u8; 3] {
    let i = ((y * img.0 + x) * 4) as usize;
    [img.2[i], img.2[i + 1], img.2[i + 2]]
}

#[test]
fn real_world_tdf114848_slide2_wordart_letters_carry_their_gradient() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide2.xml");
    assert_eq!((img.0, img.1), (960, 720));
    for (x, y, want) in [
        (60, 577, [37, 86, 171]),
        (76, 436, [16, 68, 157]),
        (224, 618, [173, 202, 252]),
        (306, 435, [10, 62, 153]),
        (335, 436, [16, 68, 157]),
        (636, 609, [159, 194, 255]),
        (699, 612, [164, 196, 254]),
        (881, 282, [163, 196, 254]),
    ] {
        let got = rgb(&img, x, y);
        assert!(
            got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 16),
            "the gradient at ({x}, {y}): PowerPoint has {want:?}, the engine {got:?}"
        );
    }
}
