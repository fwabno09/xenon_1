//! Real-world proof that `xenon_core::presentation::slide_order` recovers
//! true presentation order (SPEC-01 `Presentation.slide_ids`, INV-6
//! "document order") on a deck large enough to make
//! `xenon_core::render::slide_part_names`'s lexicographic-string-sort
//! stopgap's ordering bug directly, concretely observable.
//!
//! A separate file from `render_e2e.rs` on purpose: this iteration's own
//! collision-avoidance target was `xenon-core::render.rs`/`xenon-cli`/
//! `render_e2e.rs` (a same-session concurrent instance's own live
//! rendering-pipeline work, see `docs/PROGRESS.md`) -- `slide_order`
//! itself lives in `xenon-core::presentation`, a file that instance never
//! touched, and this test file is new, so neither can collide with
//! anything the other side is doing.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::cancel::CancelHandle;
use xenon_core::presentation::{slide_order, slide_size_emu};
use xenon_core::render::{
    render_all_slides, render_slide_by_index, render_slide_png_with_theme, slide_part_names,
};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// `Test_Examples/{subdir}/{name}` -- or a loud `SKIPPED:` + `None` if the
/// ad hoc, untracked, not-rights-cleared local corpus isn't populated on
/// this machine.
///
/// Deliberately duplicated from (rather than shared with) `render_e2e.rs`'s
/// own identically-shaped helper: integration-test binaries can't import
/// each other's private items, and `docs/PROGRESS.md`'s forty-fourth run
/// is a concrete, documented reminder of why the `subdir` parameter must
/// stay explicit rather than hardcoded -- a previous test hardcoded to
/// `Test_Examples/pptx/` silently `SKIPPED:`-ed and reported a pass for
/// two full iterations on a machine that had its fixture the whole time,
/// just filed under `Test_Examples/google_slides/` instead. This helper's
/// own caller below is checked with `--nocapture` before being trusted,
/// not merely assumed to run.
fn test_examples_file_or_skip(subdir: &str, name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join(subdir).join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/{subdir}/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md; this \
             test only runs on a machine that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

#[test]
fn real_world_100_slide_deck_lexicographic_sort_misorders_slides_but_sldidlst_order_is_correct() {
    let Some(bytes) =
        test_examples_file_or_skip("google_slides", "gslides_026_long_outline_100sl.pptx")
    else {
        return;
    };
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let limits = XmlLimits::default();

    let lexicographic = slide_part_names(&package);
    let true_order = slide_order(&package, &limits).expect("sldIdLst resolves on a real file");

    assert_eq!(
        lexicographic.len(),
        100,
        "fixture must have exactly 100 slide-typed parts"
    );
    assert_eq!(
        true_order.len(),
        100,
        "every one of the 100 sldIdLst entries must resolve to a real part"
    );

    // The bug, demonstrated directly: plain lexicographic string sort
    // orders "ppt/slides/slide10.xml" right after "slide1.xml" (and
    // before "slide2.xml", "slide3.xml", ...) because '1' < '2' at the
    // first differing byte -- position 1 (0-based) is slide10, not
    // slide2, on this real 100-slide file.
    assert!(
        lexicographic[1].ends_with("slide10.xml"),
        "lexicographic[1] = {} (expected the lexicographic-sort bug to \
         surface slide10.xml here)",
        lexicographic[1]
    );
    assert!(
        lexicographic[2].ends_with("slide100.xml"),
        "lexicographic[2] = {}",
        lexicographic[2]
    );

    // The fix: sldIdLst-resolved order is the true, correct ascending
    // presentation sequence slide1.xml, slide2.xml, ..., slide100.xml --
    // exactly matching this file's own real sldIdLst/rels content (rId2
    // -> slide1.xml, rId3 -> slide2.xml, ... in strict sequence, confirmed
    // independently via `unzip`/`grep` before writing this assertion).
    for (i, name) in true_order.iter().enumerate() {
        let expected_num = i + 1;
        assert!(
            name.ends_with(&format!("slide{expected_num}.xml")),
            "true_order[{i}] = {name}, expected it to end with slide{expected_num}.xml"
        );
    }

    assert_ne!(
        lexicographic, true_order,
        "the two orderings must actually differ on this fixture -- otherwise this \
         test would not be exercising the bug it claims to"
    );
}

/// The wiring fix: `render_slide_by_index`/`render_all_slides` (the two
/// actual `xenon-cli` entry points) must address slides via
/// `slide_order`'s true order, not `slide_part_names`'s lexicographic
/// stopgap the test above proves is wrong once a deck has >= 10 slides.
///
/// **Deliberately a different fixture from the test above**:
/// `gslides_026_long_outline_100sl.pptx`'s every slide is a single
/// `TextBox` with an `xfrm`/`prstGeom` but no `a:solidFill`/`a:ln` at all
/// (only its *text*, which this engine never renders, differs slide to
/// slide) — every one of its 100 slides therefore resolves and paints
/// identically (a blank white canvas), so comparing rendered PNG bytes on
/// that fixture would pass trivially regardless of which slide was
/// actually selected, proving nothing. `gslides_033_shape_gallery_11sl.
/// pptx` (11 slides, still >= 10) instead has a real, distinct fill color
/// per slide (hand-verified against the raw XML: slide2's first
/// `srgbClr` is `99CC33`, slide10's is the different `CC9933`), so a
/// wrong-slide selection produces genuinely different, checkable pixels.
#[test]
fn render_entry_points_use_true_presentation_order_not_lexicographic() {
    let Some(bytes) =
        test_examples_file_or_skip("google_slides", "gslides_033_shape_gallery_11sl.pptx")
    else {
        return;
    };
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let limits = XmlLimits::default();

    let lexicographic = slide_part_names(&package);
    let true_order = slide_order(&package, &limits).expect("sldIdLst resolves on a real file");
    assert_eq!(lexicographic.len(), 11);
    assert_eq!(true_order.len(), 11);
    assert_ne!(
        true_order[1], lexicographic[1],
        "sanity: the two orderings' second entries must differ on this fixture \
         (true_order[1] should be slide2.xml, lexicographic[1] should be slide10.xml)"
    );
    assert!(true_order[1].ends_with("slide2.xml"), "{}", true_order[1]);
    assert!(
        lexicographic[1].ends_with("slide10.xml"),
        "{}",
        lexicographic[1]
    );

    let expected =
        render_slide_png_with_theme(&bytes, &true_order[1], SCALE_FX_ONE).expect("renders");
    let wrong_slide_would_be =
        render_slide_png_with_theme(&bytes, &lexicographic[1], SCALE_FX_ONE).expect("renders");
    assert_ne!(
        expected, wrong_slide_would_be,
        "sanity: slide2.xml and slide10.xml must actually render different pixels on \
         this fixture, or a wrong-slide selection wouldn't be detectable below"
    );

    let via_index =
        render_slide_by_index(&bytes, Some(2), None, None).expect("render_slide_by_index renders");
    assert_eq!(
        via_index, expected,
        "render_slide_by_index(.., Some(2), ..) must render true_order[1] (slide2.xml), \
         not lexicographic[1] (slide10.xml)"
    );

    let outcomes = render_all_slides(&bytes, None, None, false, &CancelHandle::new().token())
        .expect("renders all");
    assert_eq!(outcomes.len(), 11, "all 11 slide-typed parts attempted");
    let second = outcomes[1]
        .result
        .as_ref()
        .expect("slide 2 renders without error");
    assert_eq!(
        second, &expected,
        "render_all_slides's second outcome must also match true_order[1], not \
         lexicographic[1]"
    );
}

/// Regression proof for the presentation.rs typed-lift refactor (forty-
/// ninth run): `slide_order`/`slide_size_emu` moved from an independent
/// raw-XML walk onto `xenon_model::lift::lift_presentation`, but
/// `LiftedPresentation::slide_ids` alone can't distinguish "`p:sldIdLst`
/// structurally absent" from "present but empty" (both mine to an empty
/// `Vec`) -- `slide_order`'s own doc comment says the *absent* case must
/// stay `None` (the documented trigger callers use to fall back to
/// `slide_part_names`'s lexicographic stopgap), not silently become
/// `Some(vec![])`. This is a real, found file exercising exactly that:
/// zero `ppt/slides/slideN.xml` parts and no `p:sldIdLst` element
/// anywhere in `ppt/presentation.xml` at all (`unzip -p
/// Test_Examples/pptx/python-pptx_no-slides.pptx ppt/presentation.xml |
/// grep -c sldIdLst` -> `0`, confirmed before writing this assertion).
#[test]
fn slide_order_is_none_when_sldidlst_is_structurally_absent_on_a_real_zero_slide_file() {
    let Some(bytes) = test_examples_file_or_skip("pptx", "python-pptx_no-slides.pptx") else {
        return;
    };
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let limits = XmlLimits::default();

    assert_eq!(
        slide_part_names(&package).len(),
        0,
        "this fixture must genuinely have zero slide-typed parts"
    );
    assert_eq!(
        slide_order(&package, &limits),
        None,
        "sldIdLst is structurally absent on this real file -- slide_order must return \
         None (the documented fallback-to-slide_part_names trigger), not Some(vec![])"
    );

    // slide_size_emu must still resolve independently -- both functions now
    // share `office_document_tree`'s rel-graph resolution +
    // `lift_presentation`, so this also proves that sharing didn't
    // accidentally couple the two functions' success paths together.
    assert_eq!(
        slide_size_emu(&package, &limits),
        Some((9_144_000, 6_858_000)),
        "p:sldSz is present on this file even though p:sldIdLst is not"
    );
}
