//! Real-`.pptx`-bytes, real-public-API end-to-end proof for the
//! hundred-fourteenth run's flagged sldNum-geometry follow-up
//! (`docs/PROGRESS.md`: "a genuinely missing 41px slide-number '1'
//! (sldNum geometry needs layout-idx-10 → master-idx-4 type-fallback
//! matching)"): `Test_Examples/pptx/lo_sd_tdf106638.pptx` slide 1's
//! slide-number placeholder authors `p:ph type="sldNum" idx="10"` on
//! both the slide and its layout with no `a:xfrm` at either level; the
//! only geometry in the chain sits on the master's sldNum placeholder,
//! which carries `idx="4"` — so exact-idx matching alone
//! (`xenon_layout::placeholder::match_placeholder_shape` before the
//! fix) resolved no geometry at all and the shape painted nothing,
//! while real PowerPoint's own 960×720 COM export paints the "1" at
//! ~(912,684)px (master xfrm off (8688388, 6515100) EMU / 9525 EMU-per-px
//! = (912.2, 684.0); glyph core sampled from that export at
//! x∈[923,926], y∈[692,703], a dark navy). LR-A1 step 3's own wording —
//! "idx-first, then type-compatible (LR-REQ-23)" — read as the
//! per-level fallback chain it says it is, recovers the master's xfrm:
//! idx=10 misses at the master level, the type pass (sldNum ↔ sldNum,
//! exact class) finds idx=4.
//!
//! Deliberately a **brand-new file**, not an addition to
//! `render_e2e.rs` — that file has other live, concurrent work in
//! flight as this file is being written (confirmed via `git status`
//! immediately before starting), and this project's own established
//! precedent (`stroke_existence_fallback_e2e.rs`'s doc comment, the
//! eighty-ninth run's `edit_xfrm_attr_overwrite.rs`) is to open a new
//! standalone file rather than touch one mid-flight from another
//! process. The fixture-loading/PNG-decoding helpers are intentionally
//! self-contained duplicates of `render_e2e.rs`'s, not a shared import,
//! for the same reason.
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

/// `Test_Examples/pptx/{name}` — the ad hoc, untracked, NOT-rights-cleared
/// local corpus (see `Test_Examples/README.md` and `render_e2e.rs`'s
/// identically-shaped helper): absent on a fresh clone/CI by design, so
/// this degrades to a loudly-announced skip rather than a failure.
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
             not-rights-cleared local corpus -- see Test_Examples/README.md; \
             this test only runs on a machine that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

/// Decode PNG bytes to `(width, height, rgba8_pixels)` — test-side
/// verification of engine-produced bytes only (engine code never decodes),
/// same posture as `render_e2e.rs`'s identically-shaped helper.
fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let width = info.width;
    let height = info.height;
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

/// The whole chain end to end through the real public entry point: the
/// slide-number "1" (a `a:fld type="slidenum"` whose live computed
/// ordinal for slide 1 *is* "1") must paint dark glyph pixels inside the
/// master-inherited placeholder box near (912,684) in the 960×720
/// scale-1.0 render — the box PowerPoint's own export uses. Before the
/// idx-then-type fallback this region was empty (the shape had no
/// resolvable geometry and painted nothing at all — the run-114 diff's
/// "41px missing").
#[test]
fn real_world_lo_sd_tdf106638_slide1_paints_the_sldnum_one_at_the_masters_geometry() {
    let Some(pptx) = test_examples_pptx_or_skip("lo_sd_tdf106638.pptx") else {
        return;
    };
    let package =
        Package::open(&pptx, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let names = slide_part_names(&package);
    let slide1 = names
        .iter()
        .find(|n| n.ends_with("slides/slide1.xml"))
        .expect("fixture has slide1");
    let png_bytes =
        render_slide_png_with_theme(&pptx, slide1, SCALE_FX_ONE).expect("slide 1 renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (w, h),
        (960, 720),
        "9144000×6858000 EMU at scale 1.0 (9525 EMU/px) must be 960×720"
    );
    // Master xfrm off (8688388, 6515100) ext (258762, 254000) EMU / 9525
    // = box x[912.2, 939.3], y[684.0, 710.7]. Scan the box plus a small
    // margin for anchoring/font-metric differences vs PowerPoint (whose
    // export puts the glyph core at x∈[923,926], y∈[692,703]).
    let (x0, x1, y0, y1) = (900_usize, 950_usize, 676_usize, 715_usize);
    let mut dark = 0_usize;
    for y in y0..y1.min(h as usize) {
        for x in x0..x1.min(w as usize) {
            let i = (y * w as usize + x) * 4;
            let rgb_sum =
                u32::from(pixels[i]) + u32::from(pixels[i + 1]) + u32::from(pixels[i + 2]);
            if rgb_sum < 450 {
                dark += 1;
            }
        }
    }
    assert!(
        dark >= 6,
        "the slide-number \"1\" must paint dark glyph pixels inside the \
         master-inherited box near (912,684); found {dark} dark pixels in \
         x[{x0},{x1}) y[{y0},{y1}) — an empty region here is exactly the \
         pre-fallback bug (sldNum idx=10 orphaned at the master's idx=4)"
    );
}
