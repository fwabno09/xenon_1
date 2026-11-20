//! Real-file pins for PowerPoint's 3-D shape shading (rule 60 of `docs/PROGRESS.md`; `xenon_raster::light3d`, measured on
//! `tools/ppt-calibration/gen_3d_decks.py`): a shape under `a:scene3d` is LIT by its rig and material, and its `a:sp3d` bevel shaded.
//!
//! * `poi_customGeo` slide 47 -- SmartArt boxes under the `chilly` rig: `translucentPowder` headers with a `softRound` bevel (the orange header's face
//!   is `FF964F` in PowerPoint's export; drawn flat it was the fill's own `FF6600`) and `dkEdge` bodies (the rig's blue lifts `D5E6EC` to `D5E4F6`);
//! * `poi_60810` slide 13 -- SmartArt boxes under `threePt` in the default material with a circle bevel: the yellow `F2B005` reads `FFBC09`, and the
//!   bevel's top edge is brighter still;
//! * `poi_customGeo` slides 41 and 44 -- a title banner that takes the THEME's third effect style (the `threePt` rig turned 20 degrees and a 5 pt x 2 pt
//!   circle bevel) through `p:style/a:effectRef idx="3"`: its gradient is lit, `3B7CC9` becoming `4286D6`.
//!
//! Every pixel is PowerPoint's own (`PPTX_PNG's/<deck>/slideN.png`), on a flat stretch of a lit face where the unlit engine was 8 to 79 levels off.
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

/// Every pin within two levels of PowerPoint's own pixel on every channel.
fn assert_pins(img: &(u32, u32, Vec<u8>), what: &str, pins: &[(u32, u32, [u8; 3])]) {
    for &(x, y, want) in pins {
        let got = rgb(img, x, y);
        let worst = (0..3).map(|c| got[c].abs_diff(want[c])).max().unwrap_or(0);
        assert!(
            worst <= 2,
            "{what} ({x}, {y}) is {got:?}, PowerPoint's export has {want:?}"
        );
    }
}

#[test]
fn real_world_customgeo_slide47_smartart_boxes_are_lit_by_their_rig_and_material() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_customGeo.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide47.xml");
    assert_eq!((img.0, img.1), (960, 720));
    assert_pins(
        &img,
        "customGeo slide 47",
        &[
            // translucentPowder headers: the unlit fills were FF6600, 00B050 and 92D050
            (783, 191, [255, 150, 79]),
            (844, 191, [255, 150, 79]),
            (722, 209, [255, 150, 79]),
            (298, 210, [79, 201, 137]),
            (434, 210, [79, 201, 137]),
            (524, 199, [181, 224, 137]),
            // dkEdge bodies under the bluish rig: the unlit faces had 236, 221 and 211 in the blue channel
            (110, 420, [213, 228, 246]),
            (250, 420, [213, 228, 246]),
            (390, 420, [212, 240, 230]),
            (530, 520, [237, 246, 220]),
            (110, 620, [213, 228, 246]),
            (660, 620, [237, 246, 220]),
        ],
    );
}

#[test]
fn real_world_60810_slide13_bevelled_boxes_are_lit_and_their_top_edge_is_brighter() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_60810.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide13.xml");
    assert_eq!((img.0, img.1), (960, 540));
    // the faces: F2B005 unlit
    assert_pins(
        &img,
        "60810 slide 13",
        &[
            (73, 271, [255, 188, 9]),
            (195, 271, [255, 188, 9]),
            (256, 271, [255, 188, 9]),
            (366, 271, [255, 188, 9]),
            (488, 271, [255, 188, 9]),
            (100, 296, [255, 188, 9]),
        ],
    );
    // the bevel's top edge catches the main light: PowerPoint has 223 in the green channel in the box's first row, against the face's 188
    let (edge, face) = (rgb(&img, 100, 261), rgb(&img, 100, 271));
    assert!(
        edge[1] >= face[1] + 12,
        "the top bevel row {edge:?} is brighter than the face {face:?}"
    );
}

#[test]
fn real_world_customgeo_banners_take_the_themes_light_and_bevel_through_their_effect_ref() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_customGeo.pptx") else {
        return;
    };
    for (slide_file, pins) in [
        (
            "slide44.xml",
            [(57u32, 39u32), (179, 39), (301, 39), (423, 39)],
        ),
        ("slide41.xml", [(153, 50), (275, 50), (397, 50), (519, 50)]),
    ] {
        let img = render_slide(&bytes, slide_file);
        assert_eq!((img.0, img.1), (960, 720));
        let pins: Vec<(u32, u32, [u8; 3])> =
            pins.iter().map(|&(x, y)| (x, y, [66, 134, 214])).collect();
        // the banner's gradient, unlit, has 3B7CC9 here
        assert_pins(&img, slide_file, &pins);
    }
}
