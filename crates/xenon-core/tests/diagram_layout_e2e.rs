//! Real-file coverage for laying out a SmartArt diagram whose drawing
//! part carries no geometry (`xenon_core::diagram_layout`).
//!
//! `Test_Examples/pptx/lo_sd_table-list.pptx` ships
//! `ppt/diagrams/drawing1.xml` as a 436-byte empty shell — a `dsp:spTree`
//! holding a `dsp:nvGrpSpPr` and nothing else, zero `dsp:sp`, zero
//! `a:xfrm`. The engine's whole SmartArt path reads that part, so this
//! frame painted nothing at all and the slide was the corpus's worst
//! fixture at `blur_abs` 47.616 with 0.00% of PowerPoint's own ink
//! covered.
//!
//! The layout (`hList3`, "Table List") is four bands: a `roof` across the
//! top 30%, a `pillars` row from 30% to 93% split equally among its
//! children, and a `base` across the bottom 7%. Those fractions are the
//! layout definition's own `dgm:constr` values, and the presentation tree
//! that says which node is which is already resolved inside `data1.xml`.
//!
//! **Every expected value below is read out of PowerPoint's own
//! COM-exported 960x720 PNG of this slide, at the same pixel** — never
//! captured from this engine's output.
//!
//! What this file deliberately does NOT pin is glyphs. Diagram text is
//! still painted top-left rather than centred in its shape — a
//! pre-existing, disclosed first-slice gap in the shared diagram text
//! path (`xenon_core::render`'s own note), unrelated to geometry, and
//! shared with every diagram the drawing-part path already renders. The
//! sample points below all sit in flat fill, clear of any glyph, so they
//! measure the boxes and their colours and nothing else.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::render_slide_png_with_theme;
use xenon_layout::math::SCALE_FX_ONE;

/// `Test_Examples/pptx/{name}` — this repo's own untracked, ad hoc,
/// not-rights-cleared local corpus (`Test_Examples/README.md`). Copied
/// (not imported — integration test files are separate crates, no shared
/// `tests/common` module exists) from `render_e2e.rs`'s own identically
/// named helper: `None`, with a `SKIPPED` message, rather than a panic,
/// on a machine without the corpus populated.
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
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

/// `(x, y, PowerPoint's own exported RGB there, label)`.
///
/// The frame is 640x426.7 device px at (160, 146.7), so `roof` spans
/// y 147..274, `pillars` y 277..542 split at x 480, and `base`
/// y 543..573. Two points per band, on both sides of the pillar split,
/// so a diagram that resolved only one band — or divided the row
/// unequally — could not pass. `dkBgShp` is `accent1` (4F81BD) shaded to
/// 80%; `node1` is `accent1` untouched.
const BANDS: &[(u32, u32, [u8; 3], &str)] = &[
    (250, 165, [71, 116, 171], "roof, left of centre (dkBgShp)"),
    (700, 165, [71, 116, 171], "roof, right of centre (dkBgShp)"),
    (250, 520, [79, 129, 189], "pillar1, the left half of the row (node1)"),
    (700, 520, [79, 129, 189], "pillarX, the right half of the row (node1)"),
    (400, 558, [71, 116, 171], "base, the bottom 7% band (dkBgShp)"),
];

/// Points outside the frame, which must stay the slide's own white
/// however the diagram is laid out. A layout that sized its root to
/// anything but the frame's own `a:ext` would bleed into at least one of
/// these.
const OUTSIDE: &[(u32, u32, &str)] = &[
    (400, 140, "above the frame's top edge"),
    (400, 600, "below the frame's bottom edge"),
    (120, 300, "left of the frame's left edge"),
];

#[test]
fn real_world_lo_sd_table_list_lays_out_hlist3_from_its_layout_definition() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_table-list.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (960, 720),
        "4:3 slide at scale 1.0 per its own sldSz -- the sample coordinates below are \
         in this exact device grid and are meaningless in any other"
    );
    let px = |x: u32, y: u32| -> [u8; 3] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };

    for &(x, y, expected, label) in BANDS {
        assert_eq!(
            px(x, y),
            expected,
            "({x}, {y}) {label}: PowerPoint's own export reads {expected:?} there. \
             Plain white means the diagram resolved no shapes at all -- the drawing \
             part is an empty shell, so this band exists only if \
             diagram_layout::synthesize_diagram_shapes laid it out."
        );
    }
    for &(x, y, label) in OUTSIDE {
        assert_eq!(
            px(x, y),
            [255, 255, 255],
            "({x}, {y}) {label}: must stay the slide's own white -- the laid-out \
             diagram may not extend past the graphic frame's own a:ext"
        );
    }
}

/// The refusal, pinned on a real file rather than a synthetic one.
///
/// `lo_sd_smartart-org-chart2.pptx` is also an empty-shell diagram and
/// also reaches the fallback, but its layout is `orgChart1`, which needs
/// the `hierRoot`/`hierChild`/`conn` algorithm family this module does
/// not implement. It must keep painting nothing.
///
/// That is a deliberate choice, not an oversight: a blank frame is an
/// obvious failure a reader can see, while a diagram laid out by the
/// wrong algorithm looks authoritative and would have to be disbelieved
/// pixel by pixel. The gate is on the layout's own `uniqueId` rather than
/// on the algorithm names it happens to use, because four of this
/// corpus's five empty-shell diagrams name only algorithms `hList3` also
/// uses while still needing constraint machinery this module lacks.
#[test]
fn real_world_lo_sd_smartart_org_chart2_is_refused_rather_than_laid_out_wrongly() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_smartart-org-chart2.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!((width, height), (960, 720));
    let non_white = pixels
        .chunks_exact(4)
        .filter(|p| p[0..3] != [255, 255, 255])
        .count();
    assert_eq!(
        non_white, 0,
        "an orgChart1 diagram must resolve NO shapes -- painting it with the four \
         algorithms hList3 needs would place every node confidently wrong. If this \
         starts failing because org charts were genuinely implemented, replace this \
         test with real pixel pins against PowerPoint; do not simply delete it."
    );
}
