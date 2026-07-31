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

use xenon_core::presentation::{master_order, notes_master_part};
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

/// `lo_sd_cshapes.pptx`: a real LibreOffice-produced deck whose
/// `ppt/presentation.xml` authors both a `p:sldMasterIdLst` (one entry,
/// `r:id="rId1"`) and a `p:notesMasterIdLst` (one entry, `r:id="rId3"`),
/// hand-verified directly against the raw XML/rels
/// (`unzip -p ... ppt/presentation.xml` / `ppt/_rels/presentation.xml.rels`)
/// before writing this test: `rId1` -> `ppt/slideMasters/slideMaster1.xml`,
/// `rId3` -> `ppt/notesMasters/notesMaster1.xml`, both real parts present
/// in the package (confirmed via the same raw listing).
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
}
