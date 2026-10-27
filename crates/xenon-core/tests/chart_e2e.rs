//! Real-file end-to-end proof for the chart-rendering slice
//! (`xenon_core::chart` / `xenon_core::render::chart_paint_additions`):
//! every target fixture this task names renders with real, non-blank
//! chart geometry inside its own `p:graphicFrame` bounds — before this
//! slice, a `c:chart`-bearing frame was classified blanket-unpaintable
//! (`crate::shape_kind::slide_unpaintable_ids`) and its whole interior
//! rendered background-colored, the confirmed gap this slice closes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// See `render_e2e.rs`'s own identical helper's doc comment for the full
/// "ad hoc, untracked, not-rights-cleared local corpus, must degrade to a
/// graceful skip" rationale.
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/pptx/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md; this \
             test only runs on a machine that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let width = info.width;
    let height = info.height;
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

/// Count of non-white (any channel `<= 250`, tolerating antialiasing
/// fringe) pixels within `[x0, x1) x [y0, y1)` -- the coarse "is there
/// real ink here, not just background" proof every test below uses
/// rather than exact per-pixel geometry (that level of precision was
/// checked by hand during development against each fixture's own real
/// PowerPoint export, following the task's own stated tolerance for
/// non-pixel-exact chart geometry).
fn non_white_count(width: u32, pixels: &[u8], x0: u32, y0: u32, x1: u32, y1: u32) -> u32 {
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * width + x) * 4) as usize;
            let (r, g, b) = (pixels[i], pixels[i + 1], pixels[i + 2]);
            if r <= 250 || g <= 250 || b <= 250 {
                n += 1;
            }
        }
    }
    n
}

fn render_first_slide(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let package = Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    assert!(!names.is_empty(), "at least one slide part");
    let png_bytes = render_slide_png_with_theme(bytes, &names[0], SCALE_FX_ONE).expect("renders");
    decode_png(&png_bytes)
}

/// Every target fixture's own `p:graphicFrame` region (device px, scale
/// 1.0, hand-derived from the frame's own authored `p:xfrm` at 9525
/// EMU/px) must now contain substantial non-white ink -- before this
/// slice it was 100% background-colored.
/// REQ: CHT-REQ-1, CHT-REQ-7, CHT-REQ-13 (bar/column geometry on a real fixture)
#[test]
fn real_bar_chart_fixture_paints_real_ink_inside_the_frame() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_bar-chart.pptx") else {
        return;
    };
    // p:xfrm off (1524000, 1397000) ext (6096000, 4064000) EMU -> device
    // px (160, 147) .. (800, 574) at 9525 EMU/px.
    let (width, _height, pixels) = render_first_slide(&bytes);
    let ink = non_white_count(width, &pixels, 160, 147, 800, 574);
    let area = (800 - 160) * (574 - 147);
    assert!(
        ink * 20 > area,
        "expected the chart frame to be substantially painted (bars + \
         axis + legend), got {ink} non-white px of {area}"
    );
}

/// REQ: CHT-REQ-1, CHT-REQ-7, CHT-REQ-13 (pie wedge geometry on a real fixture)
#[test]
fn real_pie_chart_fixture_paints_real_ink_inside_the_frame() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_pie-chart.pptx") else {
        return;
    };
    let (width, _height, pixels) = render_first_slide(&bytes);
    let ink = non_white_count(width, &pixels, 160, 147, 800, 574);
    let area = (800 - 160) * (574 - 147);
    assert!(
        ink * 10 > area,
        "expected the pie frame to be substantially painted, got {ink} non-white px of {area}"
    );
}

/// REQ: CHT-REQ-1, CHT-REQ-7, CHT-REQ-13 (line geometry on a real fixture)
#[test]
fn real_line_chart_fixture_paints_real_ink_inside_the_frame() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_line-chart.pptx") else {
        return;
    };
    let (width, _height, pixels) = render_first_slide(&bytes);
    let ink = non_white_count(width, &pixels, 160, 147, 800, 574);
    assert!(ink > 200, "expected a real plotted line + axis + legend, got {ink} non-white px");
}

/// REQ: CHT-REQ-1, CHT-REQ-7, CHT-REQ-13 (scatter geometry on a real fixture)
#[test]
fn real_scatter_chart_fixture_paints_real_ink_inside_the_frame() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_scatter-chart.pptx") else {
        return;
    };
    let (width, _height, pixels) = render_first_slide(&bytes);
    let ink = non_white_count(width, &pixels, 160, 147, 800, 574);
    assert!(ink > 100, "expected real markers + axis + legend, got {ink} non-white px");
}

/// REQ: CHT-REQ-1, CHT-REQ-7, CHT-REQ-13 (radar geometry on a real fixture)
#[test]
fn real_radar_chart_fixture_paints_real_ink_inside_the_frame() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_radar-chart.pptx") else {
        return;
    };
    let (width, _height, pixels) = render_first_slide(&bytes);
    let ink = non_white_count(width, &pixels, 160, 147, 800, 574);
    assert!(ink > 200, "expected a real radar polygon + spokes + labels, got {ink} non-white px");
}

/// The three multi-shape fixtures (chart is a smaller part of a busier
/// slide) -- proves the chart-shaped hole in each one is now painted,
/// not that the whole slide is.
/// REQ: CHT-REQ-3, CHT-REQ-7, CHT-REQ-13 (chart paints over a non-white slide background)
#[test]
fn real_chart_slide_bg_fixture_paints_the_chart_region() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_chart-slide-bg.pptx") else {
        return;
    };
    let (width, height, pixels) = render_first_slide(&bytes);
    // Sample a generous central region of the 1280x720 slide rather than
    // hand-deriving the exact frame rect -- this fixture's own chart
    // frame occupies most of the slide's central area.
    let ink = non_white_count(width, &pixels, width / 6, height / 4, width * 5 / 6, height * 3 / 4);
    assert!(
        ink > 500,
        "expected the chart's own bar geometry to paint real ink in the slide's central region, got {ink}"
    );
}

/// REQ: CHT-REQ-3, CHT-REQ-13 (URI classification plus rel resolution finds exactly one frame)
#[test]
fn real_bar_chart_fixture_resolves_exactly_one_chart_frame() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_bar-chart.pptx") else {
        return;
    };
    let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    let part = package.part(&names[0]).expect("slide part");
    let tree = part.xml(&XmlLimits::default()).expect("parses");
    let mut diags = Vec::new();
    let lifted = xenon_model::lift::lift_part(tree, &names[0], &mut diags)
        .expect("lifts")
        .expect("shape-bearing");
    let charts = xenon_core::shape_kind::slide_chart_frames(&lifted.tree);
    assert_eq!(charts.len(), 1, "exactly one chart frame on this fixture's own slide1");
}

// ---------------------------------------------------------------------
// 3-D bar charts (`c:bar3DChart`). Before these rendered, a 3-D chart
// frame painted nothing at all: the two worst-scoring slides in the
// corpus were blank charts.
// ---------------------------------------------------------------------

fn render_slide_n(bytes: &[u8], n: u32) -> (u32, u32, Vec<u8>) {
    let png_bytes = xenon_core::render::render_slide_by_index(bytes, Some(n), None, Some("png"))
        .expect("renders");
    decode_png(&png_bytes)
}

/// Pixels within `tol` (every channel) of `(r, g, b)` inside the region.
fn colour_count(
    width: u32,
    pixels: &[u8],
    region: (u32, u32, u32, u32),
    rgb: (u8, u8, u8),
    tol: i32,
) -> u32 {
    let (x0, y0, x1, y1) = region;
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * width + x) * 4) as usize;
            let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).abs();
            if d(pixels[i], rgb.0) <= tol && d(pixels[i + 1], rgb.1) <= tol && d(pixels[i + 2], rgb.2) <= tol {
                n += 1;
            }
        }
    }
    n
}

/// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 5: 21
/// `accent1` (`2DA2BF`) columns in right-angle-axes 3-D. Every bar shows
/// three faces in PowerPoint's own export -- front `2CA1BF`, top `227C91`,
/// side `1C687A` -- and all three must be there in quantity.
/// REQ: CHT-REQ-1, CHT-REQ-7, CHT-REQ-13 (3-D bar geometry on a real fixture)
#[test]
fn real_bar3d_column_chart_paints_front_top_and_side_faces() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx")
    else {
        return;
    };
    let (width, _h, pixels) = render_slide_n(&bytes, 5);
    // The plot's inner rectangle: x 100..915, y 112..535 at 96 dpi.
    let plot = (100, 112, 915, 535);
    let front = colour_count(width, &pixels, plot, (0x2D, 0xA2, 0xBF), 4);
    let top = colour_count(width, &pixels, plot, (0x22, 0x7A, 0x90), 5);
    let side = colour_count(width, &pixels, plot, (0x1D, 0x68, 0x7A), 5);
    // PowerPoint's own export: 93,654 front, 2,425 top, 28,214 side.
    assert!(front > 60_000, "front faces: {front} px");
    assert!(side > 15_000, "side faces: {side} px");
    assert!(top > 800, "top faces: {top} px");
}

/// `poi_LIBRE_OFFICE-100610-0.pptx` slide 8: a horizontal 3-D bar chart
/// (four series, one category) in the right-hand chart frame. The blue
/// series (`5B9BD5`) and its side face must both be painted there.
/// REQ: CHT-REQ-1, CHT-REQ-7, CHT-REQ-13 (horizontal 3-D bars on a real fixture)
#[test]
fn real_bar3d_horizontal_chart_paints_its_bars() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_LIBRE_OFFICE-100610-0.pptx") else {
        return;
    };
    let (width, _h, pixels) = render_slide_n(&bytes, 8);
    // The right-hand chart frame: x 670..1210, y 269..665.
    let frame = (670, 269, 1210, 665);
    let front = colour_count(width, &pixels, frame, (0x5B, 0x9B, 0xD5), 4);
    let side = colour_count(width, &pixels, frame, (0x3A, 0x63, 0x88), 5);
    // PowerPoint's own export: 24,222 front and 1,181 side pixels.
    assert!(front > 15_000, "blue front face: {front} px");
    assert!(side > 700, "blue side face: {side} px");
}

/// `poi_LIBRE_OFFICE-100610-0.pptx` slide 8's `c:pie3DChart`, in the
/// left-hand chart frame: the four slices in their own `c:dPt` colours
/// (not the deck theme's accents), and the orange slice's side band in
/// the darkest shade the band's lighting reaches (`5E3212`, 0.40 of the
/// slice colour).
/// REQ: CHT-REQ-1, CHT-REQ-7, CHT-REQ-13 (3-D pie geometry on a real fixture)
#[test]
fn real_pie3d_chart_paints_its_slices_and_shaded_band() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_LIBRE_OFFICE-100610-0.pptx") else {
        return;
    };
    let (width, _h, pixels) = render_slide_n(&bytes, 8);
    // The left-hand chart frame: x 26..584, y 294..698.
    let frame = (26, 294, 584, 698);
    let blue = colour_count(width, &pixels, frame, (0x5A, 0x99, 0xD3), 4);
    let orange = colour_count(width, &pixels, frame, (0xE9, 0x7B, 0x30), 4);
    let band = colour_count(width, &pixels, frame, (0x5E, 0x32, 0x12), 4);
    let grey_plot = colour_count(width, &pixels, frame, (0xD9, 0xD9, 0xD9), 1);
    // PowerPoint's own export: 10,342 blue, 25,860 orange, 5,872 dark band
    // and 29,601 plot-area grey pixels.
    assert!(blue > 8_000, "blue slice: {blue} px");
    assert!(orange > 18_000, "orange slice: {orange} px");
    assert!(band > 3_000, "orange band, darkest shade: {band} px");
    assert!(grey_plot > 20_000, "plot area fill: {grey_plot} px");
}

/// `poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx` slides 6 and 7:
/// two four-series `c:barChart`s that author no series fill at all (every
/// `c:ser` has no `c:spPr`) and carry `<c:style val="12"/>`. Style 12 is
/// column 4 of PowerPoint's own chart-style gallery -- the `accent2`
/// monochromatic family -- so PowerPoint paints four steps of one accent
/// instead of cycling `accent1..accent4`. This deck's `theme3` has
/// `accent3` = `FFFFFF` and `accent4` = `000000`, so the accent cycle
/// paints series 3 invisible and series 4 black; the measured colours
/// below are read straight out of PowerPoint's own COM exports of both
/// slides (identical palette on each, and matched to a series by the
/// painted area each one covers):
///
/// | series | fill      | transform of `accent2` `9F2936` |
/// |--------|-----------|---------------------------------|
/// | 0      | `7C1E28`  | `a:shade` 58000                 |
/// | 1      | `942632`  | `a:shade` 86000                 |
/// | 2      | `B16F73`  | `a:tint`  86000                 |
/// | 3      | `CFB0B1`  | `a:tint`  58000                 |
///
/// PowerPoint's own slide-6 export covers 23,658 / 28,336 / 49,783 /
/// 11,792 px with those four, and slide 7's 32,122 / 31,319 / 36,886 /
/// 5,831.
/// REQ: CHT-REQ-6 (automatic series colour from `c:style`)
#[test]
fn real_chart_style_12_paints_the_accent2_monochrome_ramp() {
    let Some(bytes) =
        test_examples_pptx_or_skip("poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx")
    else {
        return;
    };
    // The `p:graphicFrame`s: slide 6 x 272..888 y 144..624, slide 7
    // x 272..912 y 176..608.
    for (slide, frame, floor) in [(6u32, (272, 144, 888, 624), 5_000u32), (7, (272, 176, 912, 608), 3_000)] {
        let (width, _h, pixels) = render_slide_n(&bytes, slide);
        for (label, rgb) in [
            ("series 0, shade 58%", (0x7C, 0x1E, 0x28)),
            ("series 1, shade 86%", (0x94, 0x26, 0x32)),
            ("series 2, tint 86%", (0xB1, 0x6F, 0x73)),
            ("series 3, tint 58%", (0xCF, 0xB0, 0xB1)),
        ] {
            let n = colour_count(width, &pixels, frame, rgb, 0);
            assert!(n > floor, "slide {slide} {label}: {n} px of exactly {rgb:02X?}");
        }
        // The accent cycle's own `accent4` = `000000` series covered
        // 14,093 px of slide 6's frame and 6,592 of slide 7's before this
        // fix; afterwards the only black left is axis/label ink.
        let black = colour_count(width, &pixels, frame, (0x00, 0x00, 0x00), 0);
        assert!(black < 6_000, "slide {slide} leftover black series: {black} px");
    }
}

/// **The same override governs the chart's COLOURS**, and that is what a
/// theme override is usually written for.
///
/// `lo_oox_chart-theme-override.pptx` is about nothing else: its
/// `ppt/theme/themeOverride1.xml` differs from the deck's own
/// `theme1.xml` in exactly one slot -- `accent1`, `4472C4` -> `FF0000` --
/// and PowerPoint's own export draws the bars **red**. Resolving the
/// series fill against the slide's scheme drew them theme blue.
///
/// This pins the override's own slot, the slide theme's own slot, and
/// the fact that they disagree -- a fixture whose two schemes happened to
/// agree would pass whichever one the renderer read.
/// REQ: CHT-REQ-9 (chart text style)
#[test]
fn a_charts_own_theme_override_supplies_its_colour_scheme() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_chart-theme-override.pptx") else {
        return;
    };
    let limits = XmlLimits::default();
    let package = Package::open(&bytes, &OpcLimits::default(), &limits).expect("opens");

    let slide_theme = package
        .part("ppt/theme/theme1.xml")
        .expect("the deck's own theme")
        .xml(&limits)
        .expect("parses");
    let slide_scheme = xenon_core::theme::read_color_scheme(slide_theme).expect("has a scheme");
    let slide_accent1 = slide_scheme.slot("accent1").expect("accent1");

    let mut checked = 0;
    for part in slide_part_names(&package) {
        let tree = package.part(&part).expect("slide part").xml(&limits).expect("parses");
        let mut diags = Vec::new();
        let Some(lifted) = xenon_model::lift::lift_part(tree, &part, &mut diags).expect("lifts")
        else {
            continue;
        };
        for (_id, rid) in xenon_core::shape_kind::slide_chart_frames(&lifted.tree) {
            let Some(chart) = xenon_core::chart::load_chart(&package, &part, &rid, &limits) else {
                continue;
            };
            let scheme = chart
                .theme_override_scheme
                .as_ref()
                .expect("this deck's one chart relates to a themeOverride");
            let accent1 = scheme.slot("accent1").expect("the override's own accent1");
            assert_eq!(
                (accent1.r, accent1.g, accent1.b),
                (0xFF, 0x00, 0x00),
                "themeOverride1.xml's own accent1 is FF0000"
            );
            assert_ne!(
                (accent1.r, accent1.g, accent1.b),
                (slide_accent1.r, slide_accent1.g, slide_accent1.b),
                "the two schemes must disagree, or this fixture proves nothing"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 1, "exactly one chart frame in this deck");
}

/// A chart part may carry its **own** theme, and the font slot the
/// renderer must read is that one, not the slide's.
///
/// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` is the real
/// case: nine themes, whose `+mn-lt` slots are Calibri, Arial *and*
/// Lucida Sans Unicode depending which master a slide hangs off, plus a
/// `themeOverride1.xml` that `ppt/charts/chart3.xml` relates to directly.
/// Reading the slide's answer for a chart that overrode it would pick a
/// different face, so this pins the two apart: `chart3.xml` resolves
/// `Calibri` from its own override, and every other chart part in the
/// deck -- which declares no override -- resolves `None` here and falls
/// through to the slide's own theme at paint time.
/// REQ: CHT-REQ-9 (chart text style)
#[test]
fn a_charts_own_theme_override_supplies_its_minor_latin_slot() {
    let Some(bytes) =
        test_examples_pptx_or_skip("poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx")
    else {
        return;
    };
    let limits = XmlLimits::default();
    let package = Package::open(&bytes, &OpcLimits::default(), &limits).expect("opens");
    let mut with_override = 0;
    let mut without_override = 0;
    for part in slide_part_names(&package) {
        let tree = package.part(&part).expect("slide part").xml(&limits).expect("parses");
        let mut diags = Vec::new();
        let Some(lifted) = xenon_model::lift::lift_part(tree, &part, &mut diags).expect("lifts")
        else {
            continue;
        };
        for (_id, rid) in xenon_core::shape_kind::slide_chart_frames(&lifted.tree) {
            let Some(chart) = xenon_core::chart::load_chart(&package, &part, &rid, &limits) else {
                continue;
            };
            match chart.theme_override_minor_latin.as_deref() {
                Some(face) => {
                    assert_eq!(face, "Calibri", "themeOverride1.xml's own +mn-lt slot");
                    with_override += 1;
                }
                None => without_override += 1,
            }
        }
    }
    assert_eq!(
        with_override, 1,
        "exactly one chart part of this deck relates to a themeOverride"
    );
    assert!(
        without_override >= 6,
        "the deck's other chart frames declare no override at all, got {without_override}"
    );
}

/// Σ (255 - the mean of the channels) over the NEUTRAL pixels (channels within 25 of one another: black text, not the teal bars) of the region -- the
/// ink of the labels in it, in grey levels.
fn neutral_ink(width: u32, pixels: &[u8], region: (u32, u32, u32, u32)) -> f64 {
    let (x0, y0, x1, y1) = region;
    let mut ink = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * width + x) * 4) as usize;
            let (r, g, b) = (pixels[i], pixels[i + 1], pixels[i + 2]);
            if r.max(g).max(b) - r.min(g).min(b) < 25 {
                ink += 255.0 - (f64::from(r) + f64::from(g) + f64::from(b)) / 3.0;
            }
        }
    }
    ink
}

/// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 5: a 3-D column chart in Lucida Sans Unicode, bold 14 pt data labels (`dLbls`
/// `b="1"`) and bold category labels (`catAx` `b="1"`, turned 45 degrees). Lucida has no bold file: PowerPoint smears the regular face a pixel to the right
/// and keeps its advances (`tools/ppt-calibration/report_chart_bold.py`), where this renderer set the labels in DejaVu Sans Bold -- wider, and 19% and 55%
/// more ink than PowerPoint's export in the two regions below (`PPTX_PNG's/poi_aascu..._5864/slide5.png`: 667 118 and 893 255 grey levels).
/// REQ: CHT-REQ-1 (chart text weight on a real fixture)
#[test]
fn real_lucida_bold_chart_text_is_the_regular_face_smeared_not_the_dejavu_bold() {
    let Some(bytes) =
        test_examples_pptx_or_skip("poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx")
    else {
        return;
    };
    let (w, h, pixels) = render_slide_n(&bytes, 5);
    assert_eq!((w, h), (960, 720));
    // (region, PowerPoint's ink, the least and the most of it this renderer may have). The data labels are the regular smeared 1 px (1.025 of PowerPoint's
    // at this commit); the category labels are turned and stay the regular, unsmeared (0.926: PowerPoint's bold adds 18% there).
    for (region, powerpoint, least, most) in [
        ((70, 95, 640, 250), 667_118.0, 0.95, 1.08),
        ((330, 548, 960, 640), 893_255.0, 0.85, 1.05),
    ] {
        let ink = neutral_ink(w, &pixels, region);
        assert!(
            (least * powerpoint..=most * powerpoint).contains(&ink),
            "ink in {region:?} is {ink:.0} grey levels, PowerPoint's export has {powerpoint:.0} ({:.3}x)",
            ink / powerpoint
        );
    }
}
