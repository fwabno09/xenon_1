//! Real-found-file coverage for `xenon_core::presentation::{master_order,
//! notes_master_part}` (SPEC-01 `Presentation.masters`/`.notes_masters`,
//! the `r:id` -> real-part-name resolution step `docs/PROGRESS.md`'s own
//! Next list named as "not yet wired to either" until this file).
//!
//! **Kept as its own integration-test file, deliberately not appended to
//! the pre-existing `render_e2e.rs`**: at the time this was written, a
//! live concurrent instance held an in-flight, uncommitted diff to
//! `render_e2e.rs` (font-weight/glyph-rendering work, see
//! `docs/PROGRESS.md`'s own concurrency note for that run) — appending
//! here instead of there keeps this slice's own file set completely
//! disjoint from that instance's, the same "leave a live instance alone,
//! work in genuinely separate files" precedent this file's own history
//! already established (e.g. the sixty-eighth run's `fill.rs`/`lib.rs`
//! vs. a concurrent `text.rs`/`render.rs`).
//!
//! Same hermetic-skip posture `render_e2e.rs` uses for every
//! `Test_Examples`-dependent test (the twenty-seventh run's own fix): a
//! fresh checkout without the ad hoc, untracked, not-rights-cleared
//! `Test_Examples/` folder populated prints `SKIPPED: ...` and returns
//! early rather than panicking. The helper functions below are a
//! deliberately minimal, file-local copy of `render_e2e.rs`'s own
//! `repo_root`/`test_examples_pptx_or_skip` (not shared via a `mod` --
//! two independent Cargo integration-test binaries can't share a source
//! file without a `tests/common/mod.rs`-style refactor touching the very
//! file this one exists to avoid touching right now).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::presentation::{
    master_order, notes_master_part, typed_master_order, typed_notes_master, typed_slide_order,
};
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/pptx/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md; \
             this test only runs on a machine that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

/// Same hermetic-skip posture as [`test_examples_pptx_or_skip`], for the
/// sibling `Test_Examples/google_slides/` directory (used below for a real
/// multi-slide fixture; the `pptx/` directory's own files sampled while
/// writing this test are all single- or ambiguous-count decks, and
/// `google_slides/*_Nsl.pptx` filenames name their own slide count
/// directly, hand-verified against the raw XML/rels before use).
fn test_examples_google_slides_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root()
        .join("Test_Examples")
        .join("google_slides")
        .join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/google_slides/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md; \
             this test only runs on a machine that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

/// `lo_sd_cshapes.pptx`: a real LibreOffice-produced deck whose
/// `ppt/presentation.xml` authors both a `p:sldMasterIdLst` (one entry,
/// `r:id="rId1"`) and a `p:notesMasterIdLst` (one entry, `r:id="rId3"`),
/// hand-verified directly against the raw XML/rels
/// (`unzip -p ... ppt/presentation.xml` / `ppt/_rels/presentation.xml.rels`)
/// before writing this test: `rId1` -> `ppt/slideMasters/slideMaster1.xml`,
/// `rId3` -> `ppt/notesMasters/notesMaster1.xml`, both real parts present
/// in the package (confirmed via the same raw listing). This same deck's
/// one slide, `ppt/slides/slide1.xml`, also authors a per-slide
/// `p:notesSlide` relationship (`rId2` -> `ppt/notesSlides/notesSlide1.xml`,
/// confirmed the same way against `ppt/slides/_rels/slide1.xml.rels`) --
/// real-file evidence for `Slide.notes_ref`
/// ([`xenon_core::presentation::NotesSlide`]), distinct from this same
/// deck's own presentation-level notes-master link exercised above.
#[test]
fn real_world_lo_sd_cshapes_resolves_both_master_and_notes_master_parts() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_cshapes.pptx") else {
        return;
    };
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let limits = XmlLimits::default();

    let masters = master_order(&package, &limits).expect("sldMasterIdLst resolves");
    assert_eq!(masters.len(), 1, "exactly one p:sldMasterId entry");
    assert!(
        masters[0].ends_with("slideMaster1.xml"),
        "masters[0] = {}",
        masters[0]
    );
    assert!(
        package.part(&masters[0]).is_some(),
        "resolved master part {} must actually exist in the package",
        masters[0]
    );

    let notes_master = notes_master_part(&package, &limits)
        .expect("notesMasterIdLst resolves on this real found file");
    assert!(
        notes_master.ends_with("notesMaster1.xml"),
        "notes_master = {notes_master}"
    );
    assert!(
        package.part(&notes_master).is_some(),
        "resolved notes-master part {notes_master} must actually exist in the package"
    );

    // Typed counterparts must resolve the identical part names, each with
    // a real, non-degenerate ObjectId attached (independently
    // recomputed, not just "it's Some").
    let typed_masters =
        typed_master_order(&package, &limits).expect("sldMasterIdLst resolves (typed)");
    assert_eq!(typed_masters.len(), masters.len());
    for (typed, untyped) in typed_masters.iter().zip(masters.iter()) {
        assert_eq!(&typed.part_name, untyped);
        assert_eq!(typed.id, ObjectId::derive_part(untyped));
    }

    let typed_notes = typed_notes_master(&package, &limits)
        .expect("notesMasterIdLst resolves on this real found file (typed)");
    assert_eq!(typed_notes.part_name, notes_master);
    assert_eq!(typed_notes.id, ObjectId::derive_part(&notes_master));

    // The one slide's own per-slide `p:notesSlide` link (SPEC-01
    // `Slide.notes`, distinct from the presentation-level notes-master link
    // asserted above) must resolve to the real, package-present
    // `notesSlide1.xml` part.
    let slides = typed_slide_order(&package, &limits).expect("sldIdLst resolves");
    assert_eq!(slides.len(), 1, "this fixture has exactly one slide");
    let notes_ref = slides[0]
        .notes_ref
        .as_ref()
        .expect("this real found file's one slide authors a resolving p:notesSlide edge");
    assert!(
        notes_ref.part_name.ends_with("notesSlide1.xml"),
        "notes_ref.part_name = {}",
        notes_ref.part_name
    );
    assert!(
        package.part(&notes_ref.part_name).is_some(),
        "resolved notes-slide part {} must actually exist in the package",
        notes_ref.part_name
    );
    assert_eq!(
        notes_ref.id,
        ObjectId::derive_part(&notes_ref.part_name),
        "NotesSlide.id must be exactly ObjectId::derive_part(part_name)"
    );
}

/// `gslides_001_minimal_outline_3sl.pptx`: a real Google-Slides-exported
/// deck with three slides, hand-verified directly against the raw XML/rels
/// (`unzip -p ... ppt/presentation.xml` / `ppt/_rels/presentation.xml.rels`)
/// before writing this test: `p:sldIdLst` has three entries in document
/// order (`rId2`, `rId3`, `rId4`) resolving via this part's own rels to
/// `slides/slide1.xml`, `slides/slide2.xml`, `slides/slide3.xml`
/// respectively, all three real parts present in the package.
#[test]
fn real_world_gslides_minimal_outline_resolves_three_slides_in_order_with_distinct_ids() {
    let Some(bytes) =
        test_examples_google_slides_pptx_or_skip("gslides_001_minimal_outline_3sl.pptx")
    else {
        return;
    };
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let limits = XmlLimits::default();

    let slides = typed_slide_order(&package, &limits).expect("sldIdLst resolves");
    assert_eq!(slides.len(), 3, "gslides_001 has three p:sldId entries");

    assert!(
        slides[0].part_name.ends_with("slide1.xml"),
        "{}",
        slides[0].part_name
    );
    assert!(
        slides[1].part_name.ends_with("slide2.xml"),
        "{}",
        slides[1].part_name
    );
    assert!(
        slides[2].part_name.ends_with("slide3.xml"),
        "{}",
        slides[2].part_name
    );

    for slide in &slides {
        assert!(
            package.part(&slide.part_name).is_some(),
            "resolved slide part {} must actually exist in the package",
            slide.part_name
        );
        assert_eq!(
            slide.id,
            ObjectId::derive_part(&slide.part_name),
            "Slide.id must be exactly ObjectId::derive_part(part_name)"
        );
    }

    // Each of the three slides must get a distinct id -- not collapsed to
    // one value by some bug.
    assert_ne!(slides[0].id, slides[1].id);
    assert_ne!(slides[1].id, slides[2].id);
    assert_ne!(slides[0].id, slides[2].id);
}
