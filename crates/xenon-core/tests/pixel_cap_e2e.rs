//! Real end-to-end proof for the SPEC-14 "Ceiling quick-reference" table's
//! "render pixels" row (16384px/edge, 2^28px area, error-detail key
//! `pixel_cap`) and App H's A10 abuse case ("allocation storms / ceiling
//! probing"): a hostile `p:sldSz` that resolves to a valid-but-oversized
//! canvas must be rejected by the *actual* engine entry point --
//! [`render_slide_png_with_theme`], the exact function `xenon-cli`'s
//! `render` subcommand and `crates/xenon-core/examples/render_slide.rs`
//! both call -- before any pixel buffer is ever allocated, not just at
//! some lower-level `xenon-raster` unit test.
//!
//! **Kept as its own new integration-test file, not appended to
//! `render_e2e.rs`/`edit_e2e.rs`**: both are named as live, actively-
//! changing concurrent-work files for this run's own batch (see this
//! run's own commit message); this file touches neither -- it only calls
//! `xenon_core::render::render_slide_png_with_theme`, an already-stable
//! public function, unchanged by this run.
//!
//! **Real container, not a hand-rolled byte string**: the deck is
//! assembled from `tools/fixture-src/00_smoke/minimal`'s own checked-in
//! part sources (byte for byte, for every part except `ppt/
//! presentation.xml`, whose `p:sldSz` this test substitutes) through
//! `xenon_opc::writer`'s real ZIP/OPC assembly -- so a failure here can
//! only be about the pixel-cap ceiling, never about this test's own
//! container plumbing.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, RenderSlideError};
use xenon_opc::writer::{compress_member, write_zip};
use xenon_raster::raster::RasterError;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Every part `tools/fixture-src/00_smoke/minimal` provides, verified
/// directly against that directory's own listing before writing this
/// test, except `ppt/presentation.xml` (built separately below since
/// it's the one part this test mutates).
const OTHER_MEMBERS: &[&str] = &[
    "[Content_Types].xml",
    "_rels/.rels",
    "ppt/_rels/presentation.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    "ppt/slideLayouts/slideLayout1.xml",
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    "ppt/slideMasters/slideMaster1.xml",
    "ppt/slides/_rels/slide1.xml.rels",
    "ppt/slides/slide1.xml",
    "ppt/theme/theme1.xml",
];

const ORIGINAL_SLD_SZ: &str = r#"<p:sldSz cx="12192000" cy="6858000"/>"#;

/// Build a minimal, otherwise-legitimate `.pptx` -- every part identical
/// to the checked-in `tools/fixture-src/00_smoke/minimal` sources except
/// `ppt/presentation.xml`'s `p:sldSz`, replaced with `sld_sz_xml`.
fn build_pptx_with_sld_sz(sld_sz_xml: &str) -> Vec<u8> {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("minimal");
    let mut members = Vec::new();
    for rel in OTHER_MEMBERS {
        let path = src.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        members.push(compress_member(rel.as_bytes().to_vec(), &bytes));
    }

    let presentation_src = src.join("ppt").join("presentation.xml");
    let original = fs::read(&presentation_src)
        .unwrap_or_else(|e| panic!("read {}: {e}", presentation_src.display()));
    let original = String::from_utf8(original).expect("presentation.xml is UTF-8");
    assert!(
        original.contains(ORIGINAL_SLD_SZ),
        "fixture-src/00_smoke/minimal/ppt/presentation.xml's own p:sldSz text \
         ({ORIGINAL_SLD_SZ:?}) not found verbatim -- fixture drifted, update this test"
    );
    let mutated = original.replace(ORIGINAL_SLD_SZ, sld_sz_xml);
    members.push(compress_member(
        b"ppt/presentation.xml".to_vec(),
        mutated.as_bytes(),
    ));

    write_zip(&members).expect("write_zip assembles a valid container")
}

#[test]
fn baseline_fixture_with_the_original_sld_sz_still_renders() {
    // Control: reassembling the exact same minimal deck through this
    // test's own zip-assembly path (rather than reading the checked-in
    // corpus/00_smoke/minimal.pptx directly) must still render -- proves
    // any rejection seen below is caused by the oversized p:sldSz this
    // test substitutes, not by some difference between this test's own
    // assembly and the real fixture packer.
    let pptx = build_pptx_with_sld_sz(ORIGINAL_SLD_SZ);
    let png = render_slide_png_with_theme(
        &pptx,
        "/ppt/slides/slide1.xml",
        xenon_layout::math::SCALE_FX_ONE,
    )
    .expect("the unmodified minimal deck renders");
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n", "must be a real PNG");
}

/// The real, previously-missing hardening gap this run closes: nothing
/// between a hostile `p:sldSz` and the real pixel-buffer allocation
/// checked *anything* before this run (confirmed by grep across the
/// workspace, and by the sabotage-then-revert this run's own commit
/// message documents). 20000x720 px (`cx`/`cy` in EMU, 9525 EMU/px at
/// scale 1.0): an extreme aspect ratio no legitimate authoring tool would
/// ever produce -- PowerPoint's own UI caps a slide edge at 56in (roughly
/// 5,376px at 96 DPI) -- but nothing in this engine's XML parsing enforces
/// that UI-only limit, so a hand-crafted deck can declare whatever
/// `p:sldSz` it likes (SEC-REQ-1: declared sizes are untrusted). This
/// value's *area* (14.4M px) sits far under the 268.4M `MAX_RENDER_AREA_PX`
/// ceiling -- it is caught only by the ceiling's per-edge half, proving
/// that half load-bearing on the real, full engine path (not merely a
/// `xenon-raster`-crate-internal unit test, and not merely redundant with
/// the area half).
#[test]
fn hostile_sld_sz_is_rejected_at_the_pixel_cap_not_rendered() {
    let cx = 20_000i64 * 9525; // 20000px
    let cy = 720i64 * 9525; // 720px
    let pptx = build_pptx_with_sld_sz(&format!(r#"<p:sldSz cx="{cx}" cy="{cy}"/>"#));

    let err = render_slide_png_with_theme(
        &pptx,
        "/ppt/slides/slide1.xml",
        xenon_layout::math::SCALE_FX_ONE,
    )
    .expect_err("a 20000x720px canvas must be rejected, not rendered");

    let RenderSlideError::Raster(detail) = err else {
        panic!("expected RenderSlideError::Raster, got {err:?}");
    };
    assert_eq!(
        detail,
        RasterError::PixelCap.to_string(),
        "must fail specifically at the named pixel_cap ceiling, not some other raster error \
         (e.g. a real, uncontrolled PixmapAllocation failure would mean the ceiling never ran)"
    );
}

// The "boundary is inclusive" property (exactly `MAX_RENDER_EDGE_PX` must
// still render, one past it must not) is proven cheaply and exhaustively
// by `xenon-raster::raster`'s own `check_pixel_cap` unit tests, which
// never allocate a real pixel buffer -- deliberately not re-proven here
// through the full engine path, which would mean actually allocating a
// real 16384x16384 RGBA8 canvas (1 GiB) just to exercise a property that
// pure boundary arithmetic already covers for free.
