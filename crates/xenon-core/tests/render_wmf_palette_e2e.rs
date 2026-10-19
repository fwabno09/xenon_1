//! Real-file pins for a WMF picture that carries a logical palette.
//!
//! `Test_Examples/pptx/poi_alterman_security.pptx` slide 16 shows a clip-art
//! picture of three people shaking hands, stored as `ppt/media/image5.wmf`: a
//! 776-record vector drawing (polygons, ellipses and three polylines, nearly
//! all in `PALETTERGB` brushes). Every record was one the decoder already knew
//! except four -- `META_CREATEPALETTE`, `META_SELECTPALETTE`,
//! `META_REALIZEPALETTE` and an all-zero `META_SETTEXTJUSTIFICATION` -- and one
//! pen style, `PS_INSIDEFRAME`. The decoder refuses a whole metafile on any
//! record it has not understood, so that one palette header was enough to turn
//! the entire picture into the amber-and-grey hatch placeholder.
//!
//! The expected colours are **read from PowerPoint's own export**
//! (`PPTX_PNG's/poi_alterman_security/slide16.png`). They are the drawing's
//! literal palette colours (`[255, 127, 127]` skin, `[0, 223, 255]` the
//! woman's jacket, `[127, 63, 0]` hair ...), so a correct decode reproduces
//! them exactly; the tolerance only has to absorb edge resampling, and each
//! point sits inside a flat patch.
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

/// Flat-colour points inside the picture, `(x, y, [r, g, b])` in the 960 x 720
/// export, one per distinct palette colour. Under the hatch placeholder every
/// one of them is amber, light grey or the slide background instead.
const PINS: [(u32, u32, [u8; 3]); 10] = [
    (655, 268, [255, 127, 127]),
    (684, 331, [127, 127, 127]),
    (705, 334, [255, 159, 159]),
    (707, 285, [95, 95, 95]),
    (728, 271, [191, 223, 255]),
    (742, 366, [63, 63, 63]),
    (756, 307, [0, 223, 255]),
    (772, 314, [0, 191, 223]),
    (777, 323, [191, 255, 191]),
    (799, 277, [127, 63, 0]),
];

#[test]
fn real_world_alterman_security_slide16_palette_wmf_paints_the_clip_art_not_the_hatch() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_alterman_security.pptx") else {
        return;
    };
    let (w, h, px) = render_slide(&bytes, "slide16.xml");
    assert_eq!((w, h), (960, 720));
    let mut misses = Vec::new();
    for (x, y, want) in PINS {
        let i = ((y * w + x) * 4) as usize;
        let got = [px[i], px[i + 1], px[i + 2]];
        if got.iter().zip(want).any(|(g, w)| g.abs_diff(w) > 6) {
            misses.push(format!(
                "({x}, {y}): got {got:?}, PowerPoint's export has {want:?}"
            ));
        }
    }
    assert!(
        misses.is_empty(),
        "the palette WMF fell back to the hatch placeholder, or drew the wrong colours:\n{}",
        misses.join("\n")
    );
}

/// LR-INV-2: the decode, the stretch and the PNG are byte-stable.
#[test]
fn real_world_alterman_security_slide16_render_is_byte_identical_across_runs() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_alterman_security.pptx") else {
        return;
    };
    let a = render_slide(&bytes, "slide16.xml");
    let b = render_slide(&bytes, "slide16.xml");
    assert_eq!(a, b);
}
