//! Real-file pixel pins for **a metafile played back the way GDI does**.
//!
//! `Test_Examples/pptx/poi_45541_Header.pptx` slide 8 (and its two byte-identical twins) is one OLE frame over the whole slide whose preview is a 38 KB
//! standard Windows metafile (`image2.wmf`, window 2938 x 2203). PowerPoint's export (960 x 720) shows what GDI does with it at the pixels it is shown in:
//! the 1 px table rules are crisp single rows and columns of pure black (the polylines' pen is 4 logical units, 1.3 px, drawn 1 px wide on the ROUNDED
//! device coordinate), a 12-unit red frame is exactly 4 px wide (a rectangle's corners are rounded to device pixels first, its pen centred on `L`, `T`,
//! `R - 1` and `B - 1`, an even width putting the extra pixel on the low side), a `PS_NULL` polygon fills whole pixels, and a `Webdings` dot is a disc whose
//! rows are the em (13 px at 13 ppem) with a baseline on a whole row. This engine anti-aliased every one of them at fractional positions (3.74 blur, 1.74
//! now).
//!
//! The pins are **read from that export** (`PPTX_PNG's/poi_45541_Header/slide8.png`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

const DECK: &str = "poi_45541_Header.pptx";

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

const WHITE: [u8; 3] = [255, 255, 255];
const BLACK: [u8; 3] = [0, 0, 0];
const RED: [u8; 3] = [255, 0, 0];
/// The dark dots' `(51, 51, 153)`.
const DOT: [u8; 3] = [51, 51, 153];

fn assert_px(img: &(u32, u32, Vec<u8>), x: u32, y: u32, want: [u8; 3], tol: u8, what: &str) {
    let got = px(img, x, y);
    for c in 0..3 {
        assert!(
            got[c].abs_diff(want[c]) <= tol,
            "{what}: ({x}, {y}) is {got:?}, PowerPoint's export has {want:?}"
        );
    }
}

/// The table's 1 px rules are single pure-black rows (x = 176 is clear of the labels): y = 418, 452, 486 and 520, white on both sides.
#[test]
fn real_world_metafile_polyline_rules_are_crisp_single_rows() {
    let Some(bytes) = test_examples_pptx_or_skip(DECK) else {
        return;
    };
    let img = render_slide(&bytes, "slide8.xml");
    assert_eq!((img.0, img.1), (960, 720));
    for y in [418, 452, 486, 520] {
        assert_px(&img, 176, y - 1, WHITE, 0, "above a rule");
        assert_px(&img, 176, y, BLACK, 0, "a rule");
        assert_px(&img, 176, y + 1, WHITE, 0, "below a rule");
    }
    // ... and the vertical ones, single columns at x = 402, 452 and 597 (read at y = 436, inside a cell row).
    // (the export's vertical rules bleed 2..5 levels into the column to their right, hence the tolerance)
    for x in [402, 452, 597] {
        assert_px(&img, x - 1, 436, WHITE, 0, "left of a rule");
        assert_px(&img, x, 436, BLACK, 6, "a vertical rule");
        assert_px(&img, x + 1, 436, WHITE, 6, "right of a rule");
    }
}

/// The 12-unit red frame is four pixels wide on every side: columns 352..=355 and 549..=552, rows 264..=267 and 567..=570 (the engine's frame sat one pixel
/// off on the left and top and two on the right and bottom).
#[test]
fn real_world_metafile_red_frame_is_four_pixels_wide_on_whole_pixels() {
    let Some(bytes) = test_examples_pptx_or_skip(DECK) else {
        return;
    };
    let img = render_slide(&bytes, "slide8.xml");
    assert_px(&img, 351, 400, WHITE, 0, "left of the frame");
    assert_px(&img, 352, 400, RED, 2, "the frame's first column");
    assert_px(&img, 355, 400, RED, 0, "the frame's last column");
    assert_px(&img, 356, 400, WHITE, 1, "inside the frame");
    assert_px(&img, 548, 400, WHITE, 0, "inside the frame, right");
    assert_px(&img, 549, 400, RED, 5, "the right band's first column");
    assert_px(&img, 552, 400, RED, 0, "the right band's last column");
    assert_px(&img, 553, 400, WHITE, 5, "right of the frame");
    assert_px(&img, 450, 263, WHITE, 0, "above the frame");
    assert_px(&img, 450, 264, RED, 0, "the top band's first row");
    assert_px(&img, 450, 267, RED, 0, "the top band's last row");
    assert_px(&img, 450, 566, WHITE, 0, "above the bottom band");
    assert_px(&img, 450, 567, RED, 0, "the bottom band's first row");
    assert_px(&img, 450, 570, RED, 0, "the bottom band's last row");
    assert_px(&img, 450, 571, WHITE, 0, "below the frame");
}

/// A `PS_NULL`, black-brush polygon (the table's right-hand 3 px border, vertices x = 2842..2851) fills the whole columns 929..=931 and nothing else (the
/// column to its left is the 50% grey of the shaded cells, the export's own edge pixels 5 and 246 levels off black and white).
#[test]
fn real_world_metafile_null_pen_polygon_fills_whole_pixels() {
    let Some(bytes) = test_examples_pptx_or_skip(DECK) else {
        return;
    };
    let img = render_slide(&bytes, "slide8.xml");
    assert_px(
        &img,
        928,
        432,
        [128, 128, 128],
        2,
        "the shaded cell left of the border",
    );
    for x in 929..=931 {
        assert_px(&img, x, 432, BLACK, 6, "the 3 px border");
    }
    assert_px(&img, 932, 432, WHITE, 12, "right of the border");
}

/// A `Webdings` dot at 13 ppem: the dot at x = 420..434 has exactly the 13 rows 281..=293 (its baseline is the whole row 291), solid through the middle.
#[test]
fn real_world_metafile_webdings_dot_has_whole_pixel_rows() {
    let Some(bytes) = test_examples_pptx_or_skip(DECK) else {
        return;
    };
    let img = render_slide(&bytes, "slide8.xml");
    assert_px(&img, 427, 280, WHITE, 0, "above the dot");
    assert_px(&img, 427, 281, DOT, 0, "the dot's first row");
    assert_px(&img, 427, 293, DOT, 0, "the dot's last row");
    assert_px(&img, 427, 294, WHITE, 0, "below the dot");
    // The disc's middle row is solid from x = 421 to 433 and is a column wider on the right than the em (ClearType's coverage).
    for x in 422..=432 {
        assert_px(&img, x, 287, DOT, 0, "inside the dot");
    }
    assert_px(&img, 418, 287, WHITE, 0, "left of the dot");
    assert_px(&img, 436, 287, WHITE, 0, "right of the dot");
}
