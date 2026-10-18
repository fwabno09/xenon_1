//! Real-file pixel pins for the legacy gamma-sigma gradient shading
//! (`xenon_layout::color::GradientInterpolation::GammaSigma`).
//!
//! `Test_Examples/pptx/poi_45541_Footer.pptx` (and its siblings `_Header` and
//! `poi_45545_Comment`, 33 ground-truth slides between them) is the one
//! family in the corpus whose master draws its gradients from
//! `<a:gamma/><a:shade val="..."/><a:invGamma/>` stops. PowerPoint's own
//! export of it is not the straight sRGB ramp every other gradient in the
//! corpus matches: it is a gamma-2.2 blend with an erf S-curve weight, and
//! plain interpolation was off by up to 18 code values on the background and
//! 36 on the title banner. The expected values below are **read from that
//! export** (`PPTX_PNG's/poi_45541_Footer/slide5.png`), not from this engine.
//!
//! Each pin allows a couple of code values: the S-curve here is a 257-entry
//! table, the render samples gradient positions at pixel centres, and the
//! export is itself 8-bit. The plain-sRGB reading misses the same rows by
//! 10 to 36, so the tolerance cannot hide a regression to it.
//!
//! `poi_backgrounds` slide 3 is the control: an ordinary three-stop
//! `tint`/`satMod` background (no `a:gamma` anywhere) that already matched the
//! export to within one code value and must keep doing so.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// `Test_Examples/pptx/{name}`, or `None` with a loud `SKIPPED` line on a
/// machine without the (untracked, not-rights-cleared) local corpus -- the
/// same helper `render_e2e.rs` carries, copied because integration-test files
/// are separate crates.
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

fn assert_near(got: [u8; 3], want: [u8; 3], tol: i32, what: &str) {
    for c in 0..3 {
        assert!(
            (i32::from(got[c]) - i32::from(want[c])).abs() <= tol,
            "{what}: got {got:?}, PowerPoint's export has {want:?} (tolerance {tol})"
        );
    }
}

/// The master background: a vertical two-stop gradient, `0066CC` to its
/// gamma-wrapped `shade 46275`. Column `x = 3` is clear of every master shape
/// (the nearest, `Rectangle 2`, starts at `x = 40`), so each row is one
/// background sample.
#[test]
fn real_world_poi_45541_background_ramp_follows_powerpoints_gamma_sigma_curve() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_45541_Footer.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide5.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // (row, the export's own RGB at x = 3)
    for (y, want) in [
        (0, [0, 102, 204]),
        (80, [0, 101, 201]),
        (160, [0, 97, 195]),
        (240, [0, 92, 184]),
        (320, [0, 85, 169]),
        (400, [0, 75, 151]),
        (480, [0, 65, 131]),
        (560, [0, 57, 114]),
        (640, [0, 50, 101]),
        (719, [0, 47, 94]),
    ] {
        assert_near(px(&img, 3, y), want, 2, &format!("background at y={y}"));
    }
}

/// `Rectangle 5`, the title banner: a horizontal two-stop gradient from `bg1`
/// to `bg1` gamma-shaded to 15.294%. Row 84 sits above the title text, so each
/// column is one banner sample. Plain interpolation misses these by up to 36.
#[test]
fn real_world_poi_45541_title_banner_follows_powerpoints_gamma_sigma_curve() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_45541_Footer.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide5.xml");
    // (column, the export's own blue at y = 84); red is 0 throughout.
    for (x, want_blue) in [
        (100, 204),
        (180, 200),
        (260, 194),
        (340, 185),
        (420, 172),
        (500, 155),
        (580, 134),
        (660, 111),
        (740, 88),
        (820, 65),
        (900, 45),
    ] {
        let got = px(&img, x, 84);
        assert!(
            (i32::from(got[2]) - want_blue).abs() <= 3,
            "banner at x={x}: blue {} vs the export's {want_blue}",
            got[2]
        );
    }
}

/// The control. `poi_backgrounds` slide 3's layout background is an ordinary
/// three-stop `accent1` ramp (`tint`/`satMod`, no `a:gamma`), which PowerPoint
/// draws as plain sRGB -- so it must NOT take the gamma-sigma path.
#[test]
fn real_world_poi_backgrounds_ordinary_gradient_stays_plain_srgb() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_backgrounds.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide3.xml");
    for (y, want) in [
        (0, [79, 129, 189]),
        (120, [117, 156, 205]),
        (240, [156, 182, 221]),
        (360, [194, 209, 237]),
        (480, [205, 217, 240]),
        (600, [214, 224, 242]),
        (719, [225, 232, 245]),
    ] {
        assert_near(px(&img, 4, y), want, 1, &format!("background at y={y}"));
    }
}
