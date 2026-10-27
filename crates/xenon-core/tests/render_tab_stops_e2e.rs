//! Real-file pins for **tab stops**: where the text after a literal Tab starts.
//!
//! Two decks, both read from PowerPoint's own export (the numbers are the leftmost and rightmost dark-ink column of each text line, the
//! three channels' distance from white summing past 200):
//!
//! * `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide 4 -- four paragraphs that start `<a:t>\tPoint? </a:t>` (and `\t line ?`, `\t Segment ? `,
//!   `\tCongruence ? `) with `marL="0" defTabSz="914400"`: the Tab moves the pen to the first DEFAULT stop, 72 pt (96 px) from the text origin, so
//!   PowerPoint's lines start at x 181 / 192 / 190 / 179 where this engine (which deleted every Tab) started them 96 px to the left of that.
//! * `poi_customGeo.pptx` slide 46 -- `Field testing:<Tab>2012-2013` (and two more) under `<a:tabLst><a:tab pos="3200400" algn="l"/></a:tabLst>`: the
//!   dates start at the custom stop, 336 px from the text origin, and end at x 737 in all three lines.
//!
//! The rules themselves are measured on PowerPoint's own lab, `tools/ppt-calibration/gen_tab_decks.py` + `report_tabs.py` (28 cases): default stops every
//! `defTabSz` from the text origin, the next stop strictly past the pen, no default stop before a custom one, `marL` a stop, custom right and centre stops.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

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

/// `(leftmost, rightmost)` dark-ink column in rows `y0..y1`, or `None` for a blank band.
fn ink_extent(img: &(u32, u32, Vec<u8>), y0: u32, y1: u32) -> Option<(u32, u32)> {
    let (w, _, px) = img;
    let mut min_x = u32::MAX;
    let mut max_x = 0;
    for y in y0..y1 {
        for x in 0..*w {
            let i = ((y * w + x) * 4) as usize;
            let dist = 765 - (u32::from(px[i]) + u32::from(px[i + 1]) + u32::from(px[i + 2]));
            if dist > 200 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
    }
    (min_x != u32::MAX).then_some((min_x, max_x))
}

#[test]
fn real_world_geomlec1_slide4_leading_tabs_jump_to_the_default_stop() {
    let Some(bytes) =
        test_examples_pptx_or_skip("poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx")
    else {
        return;
    };
    let img = render_slide(&bytes, "slide4.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // (rows of one line, PowerPoint's leftmost and rightmost ink column). The engine had each of these 96 px (a stop, 72 pt) to the left.
    for ((y0, y1), (left, right)) in [
        ((245, 280), (181, 276)),
        ((327, 362), (192, 274)),
        ((410, 452), (190, 359)),
        ((494, 524), (179, 405)),
    ] {
        let (l, r) =
            ink_extent(&img, y0, y1).unwrap_or_else(|| panic!("no ink in rows {y0}..{y1}"));
        assert!(
            l.abs_diff(left) <= 4 && r.abs_diff(right) <= 4,
            "rows {y0}..{y1}: ink spans x {l}..{r}, PowerPoint's export has {left}..{right}"
        );
    }
}

#[test]
fn real_world_customgeo_slide46_tab_goes_to_the_authored_custom_stop() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_customGeo.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide46.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // The three dates end at x 737 / 738 / 737 in PowerPoint's export: a column that starts at the custom stop. Without the stop each line ran its
    // label into its date and ended at 629 / 705 / 696.
    for ((y0, y1), right) in [((270, 313), 737), ((337, 380), 738), ((404, 447), 737)] {
        let (_, r) =
            ink_extent(&img, y0, y1).unwrap_or_else(|| panic!("no ink in rows {y0}..{y1}"));
        assert!(
            r.abs_diff(right) <= 4,
            "rows {y0}..{y1}: the line ends at x {r}, PowerPoint's export has {right}"
        );
    }
}
