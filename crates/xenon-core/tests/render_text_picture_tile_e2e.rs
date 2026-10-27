//! Real-file pixel pins for a **picture-filled run of text** (`a:rPr/a:blipFill/a:tile`): the repeat period
//! PowerPoint paints it at.
//!
//! `Test_Examples/pptx/lo_oox_tdf139618_WordArtBitmapFill.pptx` fills both lines of "Happy Birthday" with a
//! 94 x 94 px JPEG that declares 150 DPI, tiled at 100%. Read off its own physical size the tile is
//! `94 / 150 * 96 = 60.16` px; PowerPoint's own export repeats it every **60.0** px: it makes the tile a bitmap
//! of whole pixels (the picture resampled down to 60 x 60) and lays that on the shape's exact top-left
//! (`75.60`, `75.55`). Correlating the export's glyph interiors with a trial period peaks at 60.000 (`0.3644`,
//! against `0.3547` at 60.125), and the interiors are 8.4 code values off the raw picture repeated at 60.16, 5.5
//! repeated at 60.0, and 1.8 off a 60 x 60 resampled tile. An engine that repeats the 60.16 px period drifts a
//! whole tile in six, so by the right-hand glyphs it paints another part of the pattern.
//!
//! The pins are **read from that export** (`PPTX_PNG's/.../slide1.png`), not from this engine, at sixty-four
//! points on the glyph interiors: every one is at least four pixels inside the glyph in BOTH the export and
//! this engine's render, so the colour there is the texture's alone, whatever the two glyph outlines do at
//! their edges (the outlines are another matter, and an open one on this slide). The pattern is a field of
//! saturated dots about twelve pixels across, so a point that lands on the wrong part of it is off by 50 code
//! values or more; 31 of the 64 were within 40 on every channel before the period was fixed.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

const WORD_ART: &str = "lo_oox_tdf139618_WordArtBitmapFill.pptx";

/// `Test_Examples/pptx/{name}`, or `None` with a loud `SKIPPED` line on a machine without the (untracked,
/// not-rights-cleared) local corpus -- the same helper `render_e2e.rs` carries, copied because
/// integration-test files are separate crates.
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

/// `(x, y, the export's RGB)`, sorted by row.
const TEXTURE_PINS: [(u32, u32, [u8; 3]); 64] = [
    (190, 80, [234, 140, 175]),
    (340, 99, [163, 182, 115]),
    (386, 103, [154, 130, 179]),
    (445, 109, [253, 96, 136]),
    (664, 113, [211, 175, 249]),
    (558, 117, [191, 189, 93]),
    (255, 121, [249, 96, 136]),
    (379, 124, [252, 243, 104]),
    (323, 127, [247, 237, 103]),
    (500, 130, [252, 242, 102]),
    (195, 134, [234, 135, 193]),
    (615, 137, [250, 138, 198]),
    (276, 143, [252, 141, 202]),
    (189, 149, [145, 129, 225]),
    (552, 155, [78, 215, 169]),
    (546, 163, [190, 174, 78]),
    (674, 185, [249, 97, 136]),
    (597, 239, [243, 237, 102]),
    (426, 262, [246, 237, 103]),
    (599, 283, [79, 245, 163]),
    (353, 292, [175, 225, 119]),
    (472, 297, [165, 124, 72]),
    (334, 302, [252, 96, 137]),
    (380, 305, [252, 242, 103]),
    (376, 308, [243, 232, 104]),
    (444, 311, [182, 121, 83]),
    (420, 314, [84, 132, 193]),
    (440, 317, [250, 161, 84]),
    (441, 321, [197, 165, 233]),
    (272, 325, [253, 141, 203]),
    (353, 329, [224, 176, 81]),
    (295, 333, [204, 166, 144]),
    (213, 339, [196, 173, 123]),
    (431, 343, [97, 185, 189]),
    (478, 348, [247, 96, 134]),
    (526, 353, [214, 170, 208]),
    (530, 359, [240, 157, 82]),
    (529, 365, [150, 130, 186]),
    (703, 370, [52, 232, 163]),
    (809, 374, [232, 102, 127]),
    (681, 378, [240, 156, 85]),
    (274, 383, [254, 141, 203]),
    (140, 387, [211, 174, 246]),
    (139, 391, [198, 128, 66]),
    (602, 395, [236, 135, 178]),
    (639, 400, [43, 148, 211]),
    (481, 404, [64, 184, 127]),
    (536, 409, [225, 129, 125]),
    (536, 413, [158, 250, 102]),
    (106, 417, [242, 158, 83]),
    (535, 421, [97, 177, 239]),
    (428, 425, [185, 204, 112]),
    (372, 428, [114, 140, 69]),
    (552, 431, [188, 172, 82]),
    (105, 435, [197, 164, 233]),
    (555, 438, [243, 135, 193]),
    (658, 442, [31, 162, 237]),
    (279, 446, [115, 116, 200]),
    (360, 450, [248, 156, 96]),
    (555, 453, [83, 242, 122]),
    (215, 459, [61, 165, 231]),
    (105, 465, [229, 231, 117]),
    (789, 480, [244, 128, 112]),
    (767, 524, [46, 166, 243]),
];

/// The texture on the glyph interiors lands where PowerPoint's does: the tile repeats at a whole-pixel period (60 px, not the 60.16 its
/// physical size works out to) from the shape's exact corner, so the pattern does not drift across the line. Every pin is within 30 code
/// values on every channel (the render is within 20 at all of them, mean 3.8) where the 60.16 px period missed 33 of the 64 by more than 40.
#[test]
fn real_world_word_art_picture_fill_repeats_at_powerpoints_whole_pixel_period() {
    let Some(bytes) = test_examples_pptx_or_skip(WORD_ART) else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (907, 605));
    let mut total_diff = 0u32;
    for (x, y, want) in TEXTURE_PINS {
        let got = px(&img, x, y);
        let worst = (0..3).map(|c| got[c].abs_diff(want[c])).max().unwrap_or(0);
        total_diff += u32::from(worst);
        assert!(
            worst <= 30,
            "({x}, {y}) is {got:?}, PowerPoint's export has {want:?}"
        );
    }
    let mean = f64::from(total_diff) / TEXTURE_PINS.len() as f64;
    assert!(
        mean <= 8.0,
        "mean worst-channel diff {mean:.1} against PowerPoint's export"
    );
}
