//! Real-file pins for a character of a legacy symbol font (`a:sym`) in a TEXT run.
//!
//! `Test_Examples/pptx/lo_sd_tdf106638.pptx` slide 1 authors, on a 20 pt red line,
//! `<a:r><a:rPr ...><a:sym typeface="Wingdings"/></a:rPr><a:t>U+F0E0 </a:t></a:r>` followed by a second run with the sentence. U+F0E0 is
//! Wingdings' right arrow. No bundled face has a glyph for the private-use character, so the engine drew `.notdef` (a box) 20.8 px wide and
//! began the sentence 7 px before PowerPoint does; the sentence is **the whole width of the line's error**.
//!
//! The expected values are **read from PowerPoint's export** (`PPTX_PNG's/lo_sd_tdf106638/slide1.png`, 960 x 720, 9525 EMU a pixel): in the
//! rows of the red line the first ink after the bullet (x 35..41) is the arrow, columns 72..94, and the sentence's first ink column is 105. The
//! arrow's advance is the real font's, 2006/2048 em = 26.17 px at 20 pt, and the space after it is the run's own latin face's (Arial 7.41 px);
//! the line origin is 70.2 px (`marL` 36 pt past the box's left inset). The engine draws the arrow from DejaVu Sans, whose shape is not
//! Wingdings' (IoU 0.72 against the export's arrow), so the arrow pins are loose and the sentence's position is tight.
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

/// The red ink's column runs in rows `y0..y1`: maximal groups of columns holding red ink, split where a gap of `gap` or more columns has none.
fn red_ink_runs(img: &(u32, u32, Vec<u8>), y0: u32, y1: u32, gap: u32) -> Vec<(u32, u32)> {
    let (w, _, px) = img;
    let mut cols = Vec::new();
    for x in 0..*w {
        let mut ink = 0u32;
        for y in y0..y1 {
            let i = ((y * w + x) * 4) as usize;
            // Red text on white: green and blue fall, red stays.
            ink += 255 - u32::from(px[i + 1]);
        }
        if ink > 40 {
            cols.push(x);
        }
    }
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for x in cols {
        match runs.last_mut() {
            Some((_, end)) if x - *end < gap => *end = x,
            _ => runs.push((x, x)),
        }
    }
    runs
}

#[test]
fn real_world_lo_sd_tdf106638_wingdings_arrow_run_puts_the_sentence_where_powerpoint_does() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf106638.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (960, 720));
    let runs = red_ink_runs(&img, 240, 290, 4);
    // The bullet, the arrow, then the sentence's words: the export has (35,41), (72,94), (105,235), ...
    assert!(runs.len() >= 3, "bullet, arrow and sentence: {runs:?}");
    let (arrow, sentence) = (runs[1], runs[2]);
    assert!(
        (66..=76).contains(&arrow.0) && (88..=98).contains(&arrow.1),
        "the arrow spans columns 72..94 in the export, got {arrow:?} (a box 72..87 before)"
    );
    assert!(
        (103..=107).contains(&sentence.0),
        "the sentence starts at column 105 in the export, got {sentence:?} (98 before)"
    );
}
