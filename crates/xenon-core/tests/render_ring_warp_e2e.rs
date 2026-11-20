//! Real-file pin for the RING WordArt warps (`a:prstTxWarp prst="textRingInside"` / `"textRingOutside"`): the line is wrapped once round a ring, its first half on one arc and its
//! second half coming back mirrored along the other.
//!
//! `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide 2 holds eight WordArt words; the last two are "Ring Inside" and "Ring outside". The engine modelled the six wave and can presets
//! and drew these two as plain flat text, which carried 3.4 of the slide's 7.7 blur (rule 56 of `docs/PROGRESS.md`; measured on `tools/ppt-calibration/gen_warp_decks.py` with
//! `warp_cases_ring.json`). The pixels below are taken from PowerPoint's own export (`PPTX_PNG's/lo_sd_tdf114848_s2/slide1.png`), each at least three pixels inside what it names:
//! six where PowerPoint draws a ring letter and the flat text left white, six where the flat words used to be and PowerPoint has nothing.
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
fn real_world_tdf114848_slide2_ring_words_go_round_their_rings() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide2.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // a letter of the ring in PowerPoint's export (blue, 71..119 red), where the flat text left the page white
    for (x, y) in [
        (130, 560),
        (165, 561),
        (206, 560),
        (632, 560),
        (695, 551),
        (805, 563),
    ] {
        let got = rgb(&img, x, y);
        assert!(
            got[0] < 180 && got[2] > 150,
            "PowerPoint draws a ring letter at ({x}, {y}); the engine has {got:?}"
        );
    }
    // white in PowerPoint's export, where the flat "Ring Inside" / "Ring outside" used to be painted
    for (x, y) in [
        (32, 592),
        (183, 574),
        (302, 598),
        (530, 594),
        (711, 589),
        (818, 575),
    ] {
        let got = rgb(&img, x, y);
        assert!(
            got.iter().all(|&c| c >= 250),
            "PowerPoint leaves ({x}, {y}) white; the engine has {got:?}"
        );
    }
}
