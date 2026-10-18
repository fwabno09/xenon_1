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
//! A **two-colour** gradient -- exactly two stops, at `pos=0` and
//! `pos=100000` -- takes the same blend with no `a:gamma` marker at all; the
//! last two tests pin `poi_themes` slide 3 (a centred circle) and
//! `poi_backgrounds` slide 4 (two plain linear fills), whose expected values
//! are likewise read from PowerPoint's export.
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

/// `poi_themes` slide 3's layout background: `p:bgRef idx="1003"` -> the
/// Office theme's third `bgFillStyleLst` entry, a **two-stop** `a:path
/// path="circle"` gradient (`bg2` + `tint 80%` + `satMod 300%` at `pos=0`,
/// `bg2` + `shade 30%` + `satMod 200%` at `pos=100000`), centred. It carries
/// **no `a:gamma` anywhere** -- and PowerPoint's export blends it through the
/// same sigma S-curve as the legacy gradients above: solving each channel for
/// the blend weight in a 2.2-power space gives the same weight on R, G and B
/// to three decimals, and it matches the erf bell to 0.001 at twenty radii.
/// Plain interpolation misses these samples by up to 14 code values (the
/// ring at `d = 240` is 208 where the export has 222).
///
/// Every sample is on a row or column clear of the slide's own text, at the
/// stated distance `d` from the centre `(480, 360)`; the last ring (`d = 600`)
/// is the circle through the slide's corners.
#[test]
fn real_world_poi_themes_slide3_centred_two_stop_circle_follows_the_sigma_curve() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_themes.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide3.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // (x, y, the export's own RGB)
    for (x, y, want) in [
        (400, 360, [248, 243, 217]),
        (300, 360, [235, 231, 206]),
        (630, 360, [240, 235, 211]),
        (720, 360, [222, 218, 195]),
        (200, 360, [212, 208, 186]),
        (810, 360, [197, 193, 174]),
        (100, 360, [183, 179, 161]),
        (900, 360, [171, 168, 151]),
        (950, 360, [160, 156, 141]),
        (480, 60, [206, 202, 181]),
        (480, 650, [209, 205, 184]),
        (850, 650, [159, 156, 141]),
        (2, 2, [143, 140, 127]),
    ] {
        assert_near(
            px(&img, x, y),
            want,
            1,
            &format!("ring sample at ({x}, {y})"),
        );
    }
}

/// `poi_backgrounds` slide 4's two rectangles (`Rectangle 5` at the top,
/// `Rectangle 6` bottom-right): direct **two-stop** `a:lin ang="5400000"`
/// fills, `tx2` at `pos=0` to `bg1` at `pos=100000`, no `a:gamma`. Same
/// finding as the circle above, on an ordinary linear fill: the export's
/// per-channel weight in a 2.2-power space agrees across R, G and B and
/// follows the erf bell (0.501 / 0.497 / 0.502 against 0.500 at the midpoint;
/// plain sRGB gives 0.696 / 0.648 / 0.600 -- three different weights for one
/// blend). The control is `poi_backgrounds` slide 3's three-stop ramp, which
/// stays plain sRGB, in `real_world_poi_backgrounds_ordinary_gradient_stays_
/// plain_srgb` above.
#[test]
fn real_world_poi_backgrounds_slide4_two_stop_rectangles_follow_the_sigma_curve() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_backgrounds.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide4.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // Rectangle 5: x 0..784, y 0..128; column 770 is clear of its own text.
    for (y, want) in [
        (20, [78, 99, 138]),
        (40, [128, 139, 164]),
        (64, [187, 191, 203]),
        (90, [231, 233, 236]),
        (110, [249, 249, 250]),
    ] {
        assert_near(px(&img, 770, y), want, 2, &format!("Rectangle 5 at y={y}"));
    }
    // Rectangle 6: x 552..960, y 488..720; column 950.
    for (y, want) in [
        (526, [81, 101, 139]),
        (570, [142, 150, 172]),
        (604, [187, 191, 203]),
        (637, [221, 223, 228]),
        (670, [242, 243, 245]),
    ] {
        assert_near(px(&img, 950, y), want, 2, &format!("Rectangle 6 at y={y}"));
    }
}
