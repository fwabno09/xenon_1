//! Real-file pins for the WordArt LINE FIT (rule 58 of `docs/PROGRESS.md`): a warped line is laid out at its authored size, its INK is stretched edge to edge onto the
//! shape's exact rectangle, and every point hangs between the band's two guide paths at their arc-length fraction -- 48/49 of a path PowerPoint cuts short.
//!
//! Three corpus slides carry the shapes; the pixels and columns below are PowerPoint's own (`PPTX_PNG's/<deck>/slideN.png`), each one where the engine used to disagree:
//!
//! * `lo_oox_tdf139618_WordArtBitmapFill.pptx`: "Happy" over "Birthday" under `textDeflateInflate`. The engine fitted the lines' ADVANCE to the frame and kept every
//!   letter upright, so "Birthday" began 15 px inside the frame and its letters stood where PowerPoint's lean.
//! * `lo_sd_tdf114848.pptx` slide 1: one line under `textTriangleInverted` in an 8467318 EMU frame, whose straight top path PowerPoint cuts to 48/49: the letters lean
//!   further left the further along they are, 18 px by the end of the line.
//! * `lo_sd_tdf114848.pptx` slide 2: six words under the wave and can presets, each starting ON its frame's left edge.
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

/// Ink of any colour: at least 60 levels off white, summed over the three channels a third each.
fn is_ink(px: [u8; 3]) -> bool {
    px.iter().map(|&c| 255 - u32::from(c)).sum::<u32>() > 180
}

#[test]
fn real_world_tdf139618_happy_birthday_fills_its_frame_and_leans() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_tdf139618_WordArtBitmapFill.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (907, 605));
    // inside a letter of PowerPoint's (picture-filled), where the engine left the page white: the "B" and the "H" begin at the frame's own left edge
    for (x, y) in [
        (178, 106),
        (178, 147),
        (145, 434),
        (145, 336),
        (79, 400),
        (79, 460),
        (79, 340),
    ] {
        let got = rgb(&img, x, y);
        assert!(
            is_ink(got),
            "PowerPoint draws a letter at ({x}, {y}); the engine has {got:?}"
        );
    }
    // white in PowerPoint's export, where the engine's upright letters used to stand
    for (x, y) in [
        (224, 270),
        (435, 220),
        (395, 302),
        (230, 405),
        (230, 345),
        (441, 340),
        (440, 410),
    ] {
        let got = rgb(&img, x, y);
        assert!(
            got.iter().all(|&c| c >= 250),
            "PowerPoint leaves ({x}, {y}) white; the engine has {got:?}"
        );
    }
}

#[test]
fn real_world_tdf114848_slide1_triangle_line_leans_along_its_cut_short_top_path() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // white in PowerPoint's export (to within its soft shadow's 4 levels), where the upright letters of the line's second half used to be painted dark blue
    for (x, y) in [
        (844, 630),
        (811, 619),
        (712, 632),
        (679, 628),
        (903, 614),
        (474, 613),
        (652, 639),
    ] {
        let got = rgb(&img, x, y);
        assert!(
            got.iter().all(|&c| c >= 225),
            "PowerPoint leaves ({x}, {y}) white; the engine has {got:?}"
        );
    }
    // and a letter where the page used to show
    let got = rgb(&img, 466, 639);
    assert!(
        is_ink(got) && got[2] > got[0],
        "PowerPoint draws a letter at (466, 639); the engine has {got:?}"
    );
}

#[test]
fn real_world_tdf114848_slide2_words_start_on_their_frames_left_edges() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide2.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // (word, the frame's top row, the first inked column of the word in PowerPoint's export): the engine's advance-fitted words began 2 to 3 px later
    for (word, top, first) in [
        ("Text Wave 1", 67u32, 67u32),
        ("Text Wave 2", 195, 59),
        ("Double Wave 1", 45, 584),
        ("Double Wave 2", 203, 608),
        ("Can Up", 390, 67),
        ("Can Down", 382, 562),
    ] {
        let rows = top.saturating_sub(4)..top + 101;
        let got = (first - 6..first + 54)
            .find(|&x| rows.clone().any(|y| is_ink(rgb(&img, x, y))))
            .unwrap_or_else(|| panic!("{word}: no ink near its frame's left edge"));
        assert!(
            got.abs_diff(first) <= 1,
            "{word} starts at column {first} in PowerPoint's export; the engine starts it at {got}"
        );
    }
}
