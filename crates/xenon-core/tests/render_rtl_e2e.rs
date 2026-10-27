//! Real-file pins for the horizontal geometry of `rtl="1"` paragraphs.
//!
//! `Test_Examples/pptx/poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx`'s
//! master authors `<p:bodyStyle><a:lvl1pPr marL="365760" indent="-256032"
//! algn="r" rtl="1">` (and the same flags at every level, `marL="621792"
//! indent="-228600"` at level 2), so every body paragraph in its 11 text
//! slides is a right-to-left paragraph. PowerPoint's own export lays one out
//! **mirrored**: the paragraph's start edge is the RIGHT edge, so `marL` is
//! the inset of the text from the right, the hanging bullet sits to the RIGHT
//! of the text (its right edge at `marL + indent` from the right), and
//! `algn="r"` stays physical -- text flush against that right boundary. This
//! engine drew every such paragraph left-to-right: bullets at the left, text
//! flush against the unmirrored right edge, `marL` ignored on the right.
//!
//! The expected values are **read from that export**
//! (`PPTX_PNG's/.../slide11.png`), not from this engine: for each text line,
//! the rightmost dark pixel -- the text's right edge, or the bullet's on the
//! first line of a bulleted paragraph. Box `x 48..912` of a 960 px slide, the
//! default 9.6 px insets, so the text area is `57.6 .. 902.4`:
//!
//! * level 1: text right edge `902.4 - 38.4 = 864.0`, bullet right edge
//!   `902.4 - 11.5 = 890.9`;
//! * level 2 (`marL` 60.8 px, `indent` -24 px): text `841.6`, bullet `865.6`.
//!
//! Ink ends a few pixels inside those figures (side bearings), identically in
//! the export and here, and each pin allows three.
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

/// `(leftmost, rightmost)` dark-ink column in rows `y0..y1`, or `None` for a
/// blank band. Ink is the same "dark-ish" threshold the export was read with:
/// the three channels' distance from white summing past 200.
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

/// Slide 11: three bulleted paragraphs (level 1, level 1, level 2). Row bands
/// hold one text line each (`162..199`, `209..244`, `342..378`, `410..445`,
/// `455..490`, `500..535` in the export); the value is the export's rightmost
/// ink column in that band.
#[test]
fn real_world_geomlec1_slide11_rtl_paragraphs_hang_their_bullets_off_the_right_edge() {
    let Some(bytes) =
        test_examples_pptx_or_skip("poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx")
    else {
        return;
    };
    let img = render_slide(&bytes, "slide11.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // (band, what, the export's rightmost ink column, tolerance). The level-2
    // bullet is U+25E6 in `Verdana`, which this engine draws from another
    // face: the mark's right EDGE is placed exactly (865.6) but its ink ends a
    // few pixels short of PowerPoint's, so that one pin allows six. The last
    // pin's line is 350 px wide where the export's is 355: the exact advances
    // left it 3 px short (836) and setting them in master units moves it one
    // more (835), so it allows five. The pin is about where the line HANGS
    // from the right edge, which the mirror fixes; the line's own width is
    // the part this slide does not explain.
    for ((y0, y1), what, want, tol) in [
        ((158, 205), "level 1, first line: the bullet", 887, 3),
        ((205, 250), "level 1, second line: the text", 860, 3),
        ((338, 384), "level 1, underlined line: the bullet", 887, 3),
        ((405, 451), "level 2, first line: the bullet", 863, 6),
        ((452, 497), "level 2, second line: the text", 840, 3),
        ((497, 542), "level 2, third line: the text", 839, 5),
    ] {
        let (_, right) =
            ink_extent(&img, y0, y1).unwrap_or_else(|| panic!("{what}: no ink in rows {y0}..{y1}"));
        assert!(
            right.abs_diff(want) <= tol,
            "{what}: rightmost ink at x={right}, PowerPoint's export has {want}"
        );
    }
}

/// The rightmost dark-ink column in rows `y0..y1` among the columns left of `x_max` -- a bulleted first line's TEXT edge, the mark standing to its right.
fn ink_right_of_text(img: &(u32, u32, Vec<u8>), y0: u32, y1: u32, x_max: u32) -> Option<u32> {
    let (w, _, px) = img;
    (y0..y1)
        .flat_map(|y| (0..x_max.min(*w)).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let i = ((y * w + x) * 4) as usize;
            765 - (u32::from(px[i]) + u32::from(px[i + 1]) + u32::from(px[i + 2])) > 200
        })
        .map(|(x, _)| x)
        .max()
}

/// **A wrapped, bulleted right-to-left paragraph's FIRST line stops one space inside the margin its other lines end on.** PowerPoint's export of this
/// slide: the first body paragraph's first line ("Thankfully, the 5th postulate is equivalent") has its last ink at x = 850 where its second line ends at
/// 860, and the second wrapped paragraph's ("Given a line D and a point P not on that") at 827 where the next ends at 840 -- about 0.3 em (a space of
/// the 28 pt face, 10 to 13 px) of step. This engine hung the break space past the margin there as it does on every other line and ended both lines flush
/// with the rest (862, 839). The same step in PowerPoint's own lab, the bullet face and margins irrelevant: `tools/ppt-calibration/gen_bullet_decks.py`.
#[test]
fn real_world_geomlec1_slide11_rtl_first_lines_stop_one_space_inside_the_right_margin() {
    let Some(bytes) =
        test_examples_pptx_or_skip("poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx")
    else {
        return;
    };
    let img = render_slide(&bytes, "slide11.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // (rows of the first line, the columns left of its mark, the export's rightmost TEXT ink column).
    for ((y0, y1), x_max, want, what) in [
        (
            (158, 205),
            870,
            850,
            "level 1: 'Thankfully, the 5th postulate is equivalent'",
        ),
        (
            (405, 451),
            845,
            827,
            "level 2: 'Given a line D and a point P not on that'",
        ),
    ] {
        let right = ink_right_of_text(&img, y0, y1, x_max)
            .unwrap_or_else(|| panic!("{what}: no text ink in rows {y0}..{y1}"));
        assert!(
            right.abs_diff(want) <= 3,
            "{what}: the text ends at x={right}, PowerPoint's export has {want}"
        );
    }
}

/// `lo_sd_rightToLeftParagraph`: a LibreOffice-authored text box
/// (`x 232..392` px, default insets) whose one paragraph is
/// `<a:pPr marL="457200" indent="-457200" algn="r" rtl="1">` with a
/// `Wingdings` `v` bullet -- the same mirrored geometry on an independent
/// producer. In PowerPoint's export the text `Text` ends at `x = 332`
/// (`382.4 - 48 = 334.4` less a side bearing) and the bullet mark begins at
/// `x = 353`, so columns `336..350` carry **no ink at all**; drawn
/// left-to-right the text runs flush to the right edge across that gap.
#[test]
fn real_world_lo_sd_right_to_left_paragraph_leaves_a_gap_between_text_and_its_right_hand_bullet() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_rightToLeftParagraph.pptx") else {
        return;
    };
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let names = slide_part_names(&package);
    let png = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let img = decode_png(&png);
    assert_eq!((img.0, img.1), (960, 720));
    let (left, right) = ink_extent(&img, 215, 255).expect("the paragraph paints ink");
    // The text starts at x = 271 in the export (ours is within a few pixels:
    // a substitute face), and its mark ends at 378.
    assert!(
        left.abs_diff(271) <= 6 && right.abs_diff(378) <= 6,
        "ink spans x={left}..{right}, the export's spans 271..378"
    );
    for x in 336..350 {
        assert!(
            ink_extent_cols(&img, 215, 255, x).is_none(),
            "column {x} must be empty between the text and its bullet"
        );
    }
}

/// `Some` when column `x` holds any dark ink in rows `y0..y1`.
fn ink_extent_cols(img: &(u32, u32, Vec<u8>), y0: u32, y1: u32, x: u32) -> Option<()> {
    let (w, _, px) = img;
    (y0..y1).find_map(|y| {
        let i = ((y * w + x) * 4) as usize;
        let dist = 765 - (u32::from(px[i]) + u32::from(px[i + 1]) + u32::from(px[i + 2]));
        (dist > 200).then_some(())
    })
}
