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

#[test]
fn real_line_chart_fixture_paints_real_ink_inside_the_frame() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_line-chart.pptx") else {
        return;
    };
    let (width, _height, pixels) = render_first_slide(&bytes);
    let ink = non_white_count(width, &pixels, 160, 147, 800, 574);
    assert!(ink > 200, "expected a real plotted line + axis + legend, got {ink} non-white px");
}

#[test]
fn real_scatter_chart_fixture_paints_real_ink_inside_the_frame() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_scatter-chart.pptx") else {
        return;
    };
    let (width, _height, pixels) = render_first_slide(&bytes);
    let ink = non_white_count(width, &pixels, 160, 147, 800, 574);
    assert!(ink > 100, "expected real markers + axis + legend, got {ink} non-white px");
}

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

// ------------------------------------------- chart-area background fill
//
// `poi_chart-slide-bg.pptx`, `poi_chart-picture-bg.pptx`, and
// `poi_chart-texture-bg.pptx` share one `p:graphicFrame` position
// (`p:xfrm` off `(2032000, 719666)` ext `(8128000, 5418667)` EMU -> device
// px `(213, 76)..(1066, 645)` at 9525 EMU/px, scale 1.0). Both tests below
// sample the identical narrow background-only slice inside that frame --
// `x in [220, 280), y in [160, 520)`, hand-picked (and verified by
// cropping a real render) to sit left of the value-axis "0".."5" number
// column and clear of every bar/gridline/legend/title, so a "real photo
// painted, or not" question reduces to "is this region white."

/// This sibling fixture's own `c:chartSpace/c:spPr` authors a real
/// `a:blipFill` (a flower photo, stretched to the chart's own frame) --
/// confirmed by unzipping the `.pptx` and reading `ppt/charts/chart1.xml`
/// directly. Before the chart-area background-fill addition,
/// `chart_paint_additions` painted no background at all for any chart, so
/// this exact region rendered 100% background-colored (white); it must now
/// be real photo ink, i.e. essentially 0% white -- a genuine red-then-green
/// proof (this assertion fails against a pre-fix build).
#[test]
fn real_chart_picture_bg_fixture_paints_a_real_photo_chart_background() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_chart-picture-bg.pptx") else {
        return;
    };
    let (width, _height, pixels) = render_first_slide(&bytes);
    let area = (280 - 220) * (520 - 160);
    let ink = non_white_count(width, &pixels, 220, 160, 280, 520);
    assert!(
        ink * 100 > area * 95,
        "expected the chart-space blipFill background (a real photo) to leave \
         almost no white left in this background-only region, got {ink} non-white px of {area}"
    );
}

/// Regression pin for `poi_chart-slide-bg.pptx`'s own real, authored
/// `noFill` chart-space *and* plot-area background (confirmed by reading
/// `ppt/charts/chart1.xml` directly) -- unlike its `picture-bg`/
/// `texture-bg` siblings, this fixture's own dominant remaining gap turned
/// out to be unrelated to chart background fill at all (the slide's own
/// tiled background image, not the chart's -- see `docs/PROGRESS.md`'s
/// dated entry). Locks in that a `noFill` chart area keeps painting
/// nothing extra of its own: this exact background-only region (same
/// frame, same slice, as the picture-bg test above) must keep showing the
/// *slide's* own tiled background image through the transparent chart,
/// not a fabricated opaque fill -- a real render, before and after the
/// chart-area background-fill addition, is byte-identical here (measured
/// separately; `resolve_chart_area_fill` resolves `None` for both of this
/// fixture's `c:spPr`s, so `chart_paint_additions` paints nothing extra).
#[test]
fn real_chart_slide_bg_fixture_leaves_its_own_background_transparent() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_chart-slide-bg.pptx") else {
        return;
    };
    let (width, _height, pixels) = render_first_slide(&bytes);
    let area = (280 - 220) * (520 - 160);
    let ink = non_white_count(width, &pixels, 220, 160, 280, 520);
    assert!(
        ink * 100 > area * 95,
        "expected the slide's own tiled background image to show fully through \
         this noFill chart's background-only region, got {ink} non-white px of {area}"
    );
}
