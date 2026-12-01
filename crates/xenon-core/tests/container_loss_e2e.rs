//! Real-file end-to-end proof for `xenon_core::container_loss::
//! verify_no_silent_loss` — SPEC-03 IO-A4's container-level zero-silent-
//! loss detector, wired into a real (non-test) `xenon-core` function this
//! round. See that module's own doc comment for the full scope statement.
//!
//! Deliberately NOT routed through `xenon-cli`: no CLI command exists yet
//! that produces edited `.pptx` bytes at all (`xenon-cli/src/main.rs`'s own
//! module doc comment: "No `verify`/`inspect`/`edit`/`serialize`/...
//! commands"), so a real corpus fixture plus a real `xenon_model::edit::
//! *_and_reserialize` write primitive is the strongest real-file proof
//! available for this slice — the same posture round 2's own
//! `package_loss_e2e.rs` already took for the same reason.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::container_loss::verify_no_silent_loss;
use xenon_model::edit::{
    set_run_text_and_reserialize, set_shape_transform_and_reserialize, ShapeTransformEdit,
};
use xenon_model::object_id::ObjectId;
use xenon_opc::changeset::ChangeSet;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// `corpus/00_smoke/{name}` — the formal, synthetic, Apache-2.0,
/// manifest-tracked fixture set (D19), always present. A local helper
/// (not imported from `edit_e2e.rs`'s own identical-looking one) —
/// deliberately standalone, the same "own file, own helpers" posture this
/// workspace's own concurrently-edited test files already use to avoid
/// sharing code across files that may be independently in flight.
fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(repo_root().join("corpus").join("00_smoke").join(name))
        .unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

const SLIDE1_PART: &str = "/ppt/slides/slide1.xml";

/// `corpus/00_smoke/one-title.pptx` slide 1's own real title shape
/// (`p:cNvPr id="2"`, confirmed against the real fixture's own
/// `ppt/slides/slide1.xml` before writing this test — see
/// `tools/fixture-src/00_smoke/one-title/ppt/slides/slide1.xml`), holding
/// one paragraph's one run, `<a:t>Hello Xenon</a:t>`.
const ONE_TITLE_SHAPE_CNVPR_ID: u32 = 2;

/// A real edit (`set_run_text_and_reserialize`, this crate's own first
/// write primitive) on a real corpus fixture (`one-title.pptx`), declared
/// via a real `ChangeSet` touch, must pass the container-level detector
/// clean — the genuinely-edited-and-explained case.
#[test]
fn real_fixture_real_edit_with_covering_touch_is_zero_silent_loss() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = ObjectId::derive_shape(SLIDE1_PART, ONE_TITLE_SHAPE_CNVPR_ID);

    let edited =
        set_run_text_and_reserialize(&original, SLIDE1_PART, shape_id, 0, 0, "Xenon Rocks")
            .expect("set_run_text_and_reserialize against a real fixture's real run must succeed");
    assert_ne!(
        edited, original,
        "sanity: the edit must have genuinely changed the package bytes"
    );

    let mut changeset = ChangeSet::new();
    changeset
        .record_touch(SLIDE1_PART, Some("p:sld/.../a:r/a:t".to_string()))
        .expect("within the record limit");

    verify_no_silent_loss(&original, &edited, &changeset)
        .expect("a real, declared edit must be zero-silent-loss");
}

/// The SAME real edit on the SAME real fixture, this time with NO covering
/// `ChangeSet` record at all — the exact silent-loss scenario the whole
/// mechanism exists to catch. Must fail as `E_SERIALIZE`, and the message
/// must name the one real part that actually changed and report exactly
/// one unexplained delta (every other one of this fixture's real parts
/// stayed byte-identical, `set_run_text_and_reserialize`'s own
/// part-granularity clean/dirty guarantee).
#[test]
fn real_fixture_real_edit_without_a_changeset_is_caught_as_silent_loss() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = ObjectId::derive_shape(SLIDE1_PART, ONE_TITLE_SHAPE_CNVPR_ID);

    let edited =
        set_run_text_and_reserialize(&original, SLIDE1_PART, shape_id, 0, 0, "Xenon Rocks")
            .expect("set_run_text_and_reserialize against a real fixture's real run must succeed");

    let err = verify_no_silent_loss(&original, &edited, &ChangeSet::new()).expect_err(
        "an undeclared real edit against a real fixture must be caught, not silently accepted",
    );
    assert_eq!(err.code(), 9);
    assert_eq!(err.name(), "E_SERIALIZE");
    assert!(
        err.message().contains(SLIDE1_PART),
        "message must name the actually-changed real part: {}",
        err.message()
    );
    assert!(
        err.message().contains("1 unexplained delta"),
        "exactly one real part must differ (part-granularity clean/dirty): {}",
        err.message()
    );
}

/// A `ChangeSet` touch on a real but UNRELATED part of the same real
/// fixture (`ppt/presentation.xml`, never touched by this edit) must NOT
/// cover the real change on `slide1.xml` — proves the wiring checks
/// PART-SPECIFIC coverage against a real multi-part package, not merely
/// "some touch was recorded somewhere".
#[test]
fn real_fixture_touch_on_a_different_real_part_does_not_cover_the_edit() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = ObjectId::derive_shape(SLIDE1_PART, ONE_TITLE_SHAPE_CNVPR_ID);

    let edited =
        set_run_text_and_reserialize(&original, SLIDE1_PART, shape_id, 0, 0, "Xenon Rocks")
            .expect("set_run_text_and_reserialize against a real fixture's real run must succeed");

    let mut changeset = ChangeSet::new();
    changeset
        .record_touch("/ppt/presentation.xml", None)
        .expect("within the record limit");

    let err = verify_no_silent_loss(&original, &edited, &changeset).expect_err(
        "a touch on an unrelated real part must not cover the real change on slide1.xml",
    );
    assert_eq!(err.name(), "E_SERIALIZE");
}

/// A second real op (`set_shape_transform_and_reserialize`), a second real
/// fixture (`ascii-text.pptx`, whose slide 1 own real `TextBox 1` shape
/// carries a real, non-degenerate `a:xfrm`) — guards against the first
/// test's own proof being an accident of one specific write primitive.
#[test]
fn real_fixture_real_transform_edit_with_covering_touch_is_zero_silent_loss() {
    let original = corpus_pptx("ascii-text.pptx");
    // `ppt/slides/slide1.xml`'s own real `p:cNvPr id="2"` ("TextBox 1") --
    // confirmed against `tools/fixture-src/00_smoke/ascii-text/ppt/slides/
    // slide1.xml` before writing this test.
    let shape_id = ObjectId::derive_shape(SLIDE1_PART, 2);

    let edit = ShapeTransformEdit {
        off: Some((1_828_800, 1_828_800)),
        ..Default::default()
    };
    let edited = set_shape_transform_and_reserialize(&original, SLIDE1_PART, shape_id, edit)
        .expect(
            "set_shape_transform_and_reserialize against a real fixture's real shape must succeed",
        );
    assert_ne!(
        edited, original,
        "sanity: the transform edit must genuinely change the bytes"
    );

    let mut changeset = ChangeSet::new();
    changeset
        .record_touch(SLIDE1_PART, Some("p:sld/.../a:xfrm/a:off".to_string()))
        .expect("within the record limit");
    verify_no_silent_loss(&original, &edited, &changeset)
        .expect("a real, declared transform edit must be zero-silent-loss");

    // And without the touch, the same real edit is caught again.
    let err = verify_no_silent_loss(&original, &edited, &ChangeSet::new())
        .expect_err("the same undeclared real transform edit must be caught");
    assert_eq!(err.name(), "E_SERIALIZE");
    assert!(err.message().contains(SLIDE1_PART));
}
