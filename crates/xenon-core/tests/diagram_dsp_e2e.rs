//! Real-file end-to-end proof for the SmartArt dsp-fallback render slice
//! (`xenon_core::diagram`): `Test_Examples/pptx/
//! lo_oox_smartart-groupshape.pptx` slide1's `p:graphicFrame` (id 4,
//! "Diagram 3", nested in the identity-mapped `p:grpSp` "Group 5")
//! carries `a:graphicData uri=".../drawingml/2006/diagram"` and
//! `dgm:relIds r:dm="rId2"` -> `ppt/diagrams/data1.xml`, whose
//! `dgm:extLst/dsp:dataModelExt@relId="rId6"` resolves (against the
//! slide part's own rels — `ppt/diagrams` has no `_rels` in this file)
//! to the PowerPoint-embedded pre-rendered drawing part
//! `ppt/diagrams/drawing1.xml`. That part's `dsp:spTree` holds two
//! ordinary DrawingML `dsp:sp` rects (`prstGeom prst="rect"`,
//! `a:solidFill schemeClr accent1`, frame-relative EMU offsets), which
//! this slice paints; before it, the frame was classified blanket-
//! unpaintable (`crate::shape_kind::slide_unpaintable_ids`) and filtered
//! out of the scene entirely, so both rect centers rendered background
//! white (the confirmed bug: ~227k differing pixels against PowerPoint's
//! own export, ~226.9k of them inside this frame's region).
//!
//! Sample-point derivation (all EMU, scale 1.0 = 9525 EMU/px):
//! - frame device rect: off (2032000, 719666), ext 8128000x5418667 (the
//!   parent group's own xfrm is identity: off==chOff, ext==chExt);
//! - rect A: frame + dsp off (1980406, 661), ext 4167187x2500312 ->
//!   device (4012406, 720327), center (6095999, 1970483) EMU ->
//!   px (~640, ~207);
//! - rect B: same x/ext, dsp off y 2917692 -> device y 3637358, center
//!   (6095999, 4887514) EMU -> px (~640, ~513);
//! - theme1.xml accent1 = srgbClr 4472C4 -> RGBA (68, 114, 196, 255).
//!
//! Both center samples sit far from the slice's own top-left-inset text
//! ("A"/"B", sz 6500 — the disclosed not-yet-centered first-slice text
//! placement), so they prove fill paint, not glyph coverage.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// See `render_e2e.rs`'s own identical helper's doc comment for the full
/// "ad hoc, untracked, not-rights-cleared local corpus, must degrade to a
/// graceful skip" rationale (`Test_Examples/README.md`) — duplicated here
/// rather than imported (integration-test binaries cannot share source
/// across `tests/*.rs` files without a `tests/common/` refactor neither
/// needs, the same established posture every other fixture-reading test
/// file in this crate already follows).
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
    if !path.exists() {
        // `XENON_REQUIRE_TEST_EXAMPLES`, opt-in: turns a missing-corpus skip
        // into a hard failure instead of a silent pass -- see `render_e2e.rs`'s
        // own `test_examples_file_or_skip` for the full rationale.
        if std::env::var_os("XENON_REQUIRE_TEST_EXAMPLES").is_some() {
            panic!(
                "Test_Examples/pptx/{name} not present, but XENON_REQUIRE_TEST_EXAMPLES is set \
                 -- refusing to silently skip a real-fixture test (see \
                 Test_Examples/README.md; unset this env var on a machine that legitimately \
                 lacks the corpus)"
            );
        }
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

/// theme1.xml `a:accent1` (`srgbClr val="4472C4"`), resolved opaque.
const ACCENT1: [u8; 4] = [0x44, 0x72, 0xC4, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

#[test]
fn real_smartart_fixture_paints_the_embedded_dsp_rects() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_smartart-groupshape.pptx") else {
        return;
    };
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "exactly one slide part");
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (1280, 720),
        "the declared 12192000x6858000 EMU slide at 9525 EMU/px"
    );

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    assert_eq!(
        px(640, 207),
        ACCENT1,
        "rect A's center must paint the dsp fallback's own resolved \
         accent1 fill -- before this slice the whole diagram frame was \
         filtered out of the scene and this pixel was background white"
    );
    assert_eq!(
        px(640, 513),
        ACCENT1,
        "rect B's center -- same accent1 fill, second dsp:sp"
    );
    assert_eq!(
        px(300, 207),
        WHITE,
        "inside the frame but left of both dsp rects: still background \
         white -- the slice paints the dsp shapes' own authored boxes, \
         never a blanket fill of the whole frame"
    );
}
