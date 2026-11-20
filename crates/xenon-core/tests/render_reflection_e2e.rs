//! Real-file pin for PowerPoint's TEXT reflection: a run's `a:effectLst/a:reflection` mirrors each line of its text about the baseline and fades the copy with a linear alpha ramp.
//!
//! `Test_Examples/pptx/poi_themes.pptx` slide 9 is the Treck theme's section header: its master's `p:titleStyle` authors `<a:reflection blurRad="12700" stA="48000" endA="300" endPos="55000"
//! dir="5400000" sy="-90000" algn="bl" rotWithShape="0"/>`, so PowerPoint paints a faint mirrored copy of the title's lower half under the baseline (rule 55 of `docs/PROGRESS.md`,
//! measured on `tools/ppt-calibration/gen_text_reflection_decks.py`). The engine drew nothing there. The pixels below are the column of a letter stem that PowerPoint's export and the
//! engine's (Carlito's, not Franklin Gothic's) title share: against PowerPoint's own export (`PPTX_PNG's/poi_themes_s9/slide1.png`) the engine was 64, 50, 37, 23 and 11 levels dark of it
//! at these rows, and is within 3 with the reflection.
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
fn real_world_treck_title_reflects_under_its_baseline_as_powerpoint_draws_it() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_themes.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide9.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // PowerPoint's export, column 276 (a letter stem both fonts have), rows below the title's baseline (row 362): the faded mirror image
    for (y, want) in [
        (364, [159, 142, 122]),
        (368, [147, 131, 113]),
        (372, [136, 121, 106]),
        (376, [123, 108, 96]),
        (380, [111, 96, 86]),
    ] {
        let got = rgb(&img, 276, y);
        assert!(
            got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 5),
            "the title's reflection at (276, {y}): PowerPoint has {want:?}, the engine {got:?}"
        );
    }
    // and the effect ends where PowerPoint's ramp does: the rows past its end are the plain background in both
    let below = rgb(&img, 276, 388);
    assert!(
        below
            .iter()
            .zip([100u8, 85, 77])
            .all(|(g, w)| g.abs_diff(w) <= 3),
        "no reflection ink past the ramp's end: the engine has {below:?}"
    );
}
