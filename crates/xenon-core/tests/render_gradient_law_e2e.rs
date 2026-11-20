//! Real-file pins for PowerPoint's GRADIENT laws (rule 59 of `docs/PROGRESS.md`, measured on `tools/ppt-calibration/gen_gradient_law_decks.py`):
//!
//! * a MIRRORED two-colour gradient (three stops, the outer two at the ends and of one colour) is eased in both halves like a plain two-colour one --
//!   `poi_aascu...5864` slide 32's `000076 / 0000FF / 000076` backdrop, which the engine blended straight and so painted up to 21 levels too dark;
//! * `a:lin@scaled="1"` turns the gradient's axis to the one a square's gradient has when it is stretched to the box -- `poi_themes` slide 10,
//!   `poi_backgrounds` slide 3 and `poi_63200`, all at 45 degrees in boxes that are not square, where the engine kept the authored angle;
//! * a translucent segment between two colours is three straight pieces of premultiplied colour -- `poi_backgrounds` slide 2.
//!
//! Every pixel is read from PowerPoint's own export (`PPTX_PNG's/<deck>/slideN.png`) on a flat stretch of the gradient, where the engine used to be 4 to
//! 21 levels off on at least one channel; it is within 2 on every channel now.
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

/// Every pin within two levels of PowerPoint's own pixel on every channel.
fn assert_pins(deck: &str, slide_file: &str, size: (u32, u32), pins: &[(u32, u32, [u8; 3])]) {
    let Some(bytes) = test_examples_pptx_or_skip(deck) else {
        return;
    };
    let img = render_slide(&bytes, slide_file);
    assert_eq!((img.0, img.1), size);
    for &(x, y, want) in pins {
        let i = ((y * img.0 + x) * 4) as usize;
        let got = [img.2[i], img.2[i + 1], img.2[i + 2]];
        let worst = (0..3).map(|c| got[c].abs_diff(want[c])).max().unwrap_or(0);
        assert!(
            worst <= 2,
            "{deck} {slide_file} ({x}, {y}) is {got:?}, PowerPoint's export has {want:?}"
        );
    }
}

#[test]
fn real_world_aascu_slide32_mirrored_backdrop_is_eased_in_both_halves() {
    assert_pins(
        "poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx",
        "slide32.xml",
        (960, 720),
        // the straight blend had 239, 240, 205, 201, 188 and 192 in the blue channel here
        &[
            (883, 446, [0, 0, 251]),
            (710, 355, [0, 0, 251]),
            (291, 253, [0, 0, 226]),
            (45, 242, [0, 0, 221]),
            (755, 597, [0, 0, 202]),
            (509, 586, [0, 0, 208]),
        ],
    );
}

#[test]
fn real_world_scaled_45_degree_gradients_follow_their_boxes_diagonals() {
    assert_pins(
        "poi_themes.pptx",
        "slide10.xml",
        (960, 720),
        &[
            (738, 33, [142, 183, 200]),
            (929, 115, [126, 174, 194]),
            (153, 717, [124, 173, 193]),
            (34, 599, [139, 181, 199]),
            (863, 14, [137, 180, 198]),
            (299, 684, [118, 170, 191]),
        ],
    );
    assert_pins(
        "poi_backgrounds.pptx",
        "slide3.xml",
        (960, 720),
        &[
            (191, 82, [127, 159, 168]),
            (737, 77, [104, 141, 160]),
            (436, 137, [117, 152, 173]),
            (509, 57, [112, 149, 159]),
            (70, 52, [153, 181, 191]),
            (352, 45, [129, 161, 172]),
        ],
    );
    assert_pins(
        "poi_63200.pptx",
        "slide1.xml",
        (1280, 720),
        &[
            (163, 404, [72, 118, 202]),
            (646, 166, [65, 113, 202]),
            (543, 127, [73, 118, 202]),
            (232, 500, [62, 112, 202]),
        ],
    );
}

#[test]
fn real_world_backgrounds_slide2_translucent_gradient_is_three_straight_pieces() {
    assert_pins(
        "poi_backgrounds.pptx",
        "slide2.xml",
        (960, 720),
        &[
            (883, 446, [175, 178, 161]),
            (145, 413, [172, 165, 199]),
            (391, 424, [203, 179, 193]),
            (783, 275, [155, 136, 167]),
            (537, 264, [162, 136, 178]),
            (291, 253, [146, 128, 178]),
        ],
    );
}
