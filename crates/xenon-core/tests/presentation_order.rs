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

use xenon_core::presentation::slide_order;
use xenon_core::render::slide_part_names;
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
