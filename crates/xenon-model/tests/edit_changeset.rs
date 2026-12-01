//! Real-fixture suite for the IO-REQ-22 `ChangeSet` declarations the
//! recording write primitives in `xenon_model::edit` produce
//! (`set_run_text_and_reserialize_recording`,
//! `set_shape_transform_and_reserialize_recording`,
//! `add_slide_and_reserialize_recording`, and — since DM-REQ-17's op set
//! grew — `add_shape_and_reserialize_recording` and
//! `delete_shape_and_reserialize_recording`) — see that module's own
//! "ChangeSet recording (IO-REQ-22)" section for which primitives record
//! and which deliberately do not.
//!
//! Real, checked-in `corpus/00_smoke` fixtures only, driven through the
//! public `xenon_model::edit` entry points — the same "prove it on a real
//! corpus file, not a synthetic string" posture `edit_add_slide.rs`/
//! `lift_p0.rs`/`package_read.rs` already establish for this crate.
//!
//! The load-bearing question this file exists to answer is not "does a
//! `ChangeSet` come back" but **"does it describe THIS mutation"**. Every
//! assertion here is therefore either an exact whole-log comparison or a
//! deliberate contrast between two runs whose declarations must differ:
//! the same primitive against two different fixtures (which mint different
//! part names, `p:sldId@id`s and `r:id`s), the same fixture with different
//! run/paragraph coordinates, and the same fixture with different subsets
//! of transform fields applied. A canned or argument-echoing
//! implementation cannot satisfy the pairs.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::edit::{
    add_shape_and_reserialize_recording, add_slide_and_reserialize_recording,
    delete_paragraph_and_reserialize_recording, delete_run_and_reserialize_recording,
    delete_shape_and_reserialize_recording, duplicate_shape_and_reserialize_recording,
    insert_paragraph_and_reserialize, insert_paragraph_and_reserialize_recording,
    insert_run_and_reserialize_recording, reorder_shape_z_order_and_reserialize_recording,
    set_paragraph_alignment_and_reserialize_recording, set_run_hyperlink_and_reserialize_recording,
    set_run_style_and_reserialize_recording, set_run_text_and_reserialize_recording,
    set_shape_fill_and_reserialize_recording, set_shape_line_and_reserialize_recording,
    set_shape_transform_and_reserialize_recording, NewShapeKind, NewShapeSpec, RunStyleEdit,
    ShapeFillEdit, ShapeLineEdit, ShapeTransformEdit, ZOrderMove,
};
use xenon_model::edit::{
    add_title_and_reserialize_recording, group_shapes_and_reserialize_recording,
    set_paragraph_bullet_and_reserialize_recording, set_shape_shadow_and_reserialize_recording,
    set_slide_background_and_reserialize_recording, ungroup_shapes_and_reserialize_recording,
    ParagraphBulletEdit, ShapeShadowEdit, SlideBackgroundEdit,
};
use xenon_model::object_id::ObjectId;
use xenon_model::tree::AlignKind;
use xenon_opc::changeset::{ChangeSet, StructureChange, Touch};

/// `corpus/00_smoke/{name}` — same helper shape `edit_add_slide.rs`'s own
/// `corpus_pptx` already establishes (deliberately a local copy, not a
/// shared module: this workspace's own test files stay independently
/// editable, `container_loss_e2e.rs`'s own note on the same duplication).
fn corpus_pptx(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read fixture {name}: {e}"))
}

const SLIDE1_PART: &str = "/ppt/slides/slide1.xml";

/// `corpus/00_smoke/one-title.pptx` slide 1's own real title shape
/// (`p:cNvPr id="2"` — read out of
/// `tools/fixture-src/00_smoke/one-title/ppt/slides/slide1.xml` before
/// writing this file), holding one paragraph with one run.
/// `corpus/00_smoke/ascii-text.pptx`'s own single text box carries the
/// same authored id, checked the same way.
const SHAPE_CNVPR_ID: u32 = 2;

fn slide1_shape() -> ObjectId {
    ObjectId::derive_shape(SLIDE1_PART, SHAPE_CNVPR_ID)
}

/// Readable projection of a whole log, so a failed assertion prints the
/// entire declaration rather than a length mismatch.
fn touch_rows(cs: &ChangeSet) -> Vec<(&str, Option<&str>)> {
    cs.touches()
        .iter()
        .map(|Touch { part, node_path }| (part.as_str(), node_path.as_deref()))
        .collect()
}

// ------------------------------------------------------- set_run_text

/// A real run-text edit on a real fixture declares EXACTLY one touch,
/// naming the real part and the real `(shape, paragraph, run)` coordinates
/// — and no structural record at all, because this op adds/removes/renames
/// nothing.
#[test]
fn set_run_text_declares_one_touch_naming_the_edited_run_and_no_structure() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();

    let (edited, changeset) = set_run_text_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        0,
        0,
        "Xenon Rocks",
    )
    .expect("set_run_text against a real fixture's real run must succeed");

    assert_ne!(
        edited, original,
        "sanity: the edit must have genuinely changed the package bytes"
    );
    assert_eq!(
        touch_rows(&changeset),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({})/txBody/p[0]/r[0]/t", shape_id.to_hex()).as_str())
        )]
    );
    assert!(
        changeset.structure().is_empty(),
        "a run-text edit adds/removes/renames nothing; declaring a \
         structural record would let the container detector explain a \
         delta that never happened"
    );
}

/// The declaration tracks the REAL run coordinates, not a hardcoded
/// `p[0]/r[0]`: compose a second real paragraph onto the same real shape
/// (`insert_paragraph_and_reserialize`, itself a real entry point), then
/// edit the run inside it. `p[1]` must appear in the node path.
///
/// This is the sharpest available "not canned" contrast for this primitive
/// on the checked-in corpus, whose every text-bearing shape ships with a
/// single one-run paragraph.
#[test]
fn set_run_text_node_path_follows_the_real_paragraph_and_run_indices() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();

    let two_paragraphs = insert_paragraph_and_reserialize(
        &original,
        SLIDE1_PART,
        shape_id,
        1,
        "second paragraph".to_string(),
    )
    .expect("inserting a real second paragraph must succeed");

    let (_, first) =
        set_run_text_and_reserialize_recording(&two_paragraphs, SLIDE1_PART, shape_id, 0, 0, "A")
            .expect("editing paragraph 0's run must succeed");
    let (_, second) =
        set_run_text_and_reserialize_recording(&two_paragraphs, SLIDE1_PART, shape_id, 1, 0, "B")
            .expect("editing paragraph 1's run must succeed");

    assert_eq!(
        first.touches()[0].node_path.as_deref(),
        Some(format!("shape({})/txBody/p[0]/r[0]/t", shape_id.to_hex()).as_str())
    );
    assert_eq!(
        second.touches()[0].node_path.as_deref(),
        Some(format!("shape({})/txBody/p[1]/r[0]/t", shape_id.to_hex()).as_str())
    );
    assert_ne!(
        first.touches()[0].node_path,
        second.touches()[0].node_path,
        "two edits at genuinely different coordinates must not produce the \
         same declaration"
    );
}

/// The part named in the touch is the part actually edited, not a constant:
/// the same primitive against a DIFFERENT fixture whose shape has a
/// different `ObjectId` produces a different declaration.
#[test]
fn set_run_text_declares_the_shape_identity_of_the_fixture_it_edited() {
    let one_title = corpus_pptx("one-title.pptx");
    let ascii = corpus_pptx("ascii-text.pptx");
    let shape_id = slide1_shape();

    let (_, from_one_title) =
        set_run_text_and_reserialize_recording(&one_title, SLIDE1_PART, shape_id, 0, 0, "A")
            .expect("one-title edit must succeed");
    let (_, from_ascii) =
        set_run_text_and_reserialize_recording(&ascii, SLIDE1_PART, shape_id, 0, 0, "A")
            .expect("ascii-text edit must succeed");

    // Both fixtures happen to author the same `p:cNvPr id` on the same part
    // name, so the derived ObjectId — and therefore the declaration — is
    // legitimately identical. Pinned deliberately: it documents that the
    // node path is a function of the resolved IDENTITY, not of the fixture
    // or of the text written.
    assert_eq!(touch_rows(&from_one_title), touch_rows(&from_ascii));
    assert_eq!(
        from_one_title.touches()[0].node_path.as_deref(),
        Some(format!("shape({})/txBody/p[0]/r[0]/t", shape_id.to_hex()).as_str())
    );
}

// ------------------------------------------------- set_shape_transform

/// One touch PER APPLIED FIELD, in the fixed `off, ext, rot, flipH, flipV`
/// order the primitive applies them in — an all-five edit is the full
/// table, ORDER included.
#[test]
fn set_shape_transform_declares_one_touch_per_applied_field_in_apply_order() {
    let original = corpus_pptx("ascii-text.pptx");
    let shape_id = slide1_shape();

    let (edited, changeset) = set_shape_transform_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        ShapeTransformEdit {
            off: Some((111_111, 222_222)),
            ext: Some((3_333_333, 444_444)),
            rot_60kdeg: Some(2_700_000),
            flip_h: Some(true),
            flip_v: Some(true),
        },
    )
    .expect("a real five-field transform on a real fixture must succeed");

    assert_ne!(edited, original, "sanity: bytes must really have changed");
    let hex = shape_id.to_hex();
    assert_eq!(
        touch_rows(&changeset),
        vec![
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/spPr/xfrm/off").as_str())
            ),
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/spPr/xfrm/ext").as_str())
            ),
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/spPr/xfrm@rot").as_str())
            ),
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/spPr/xfrm@flipH").as_str())
            ),
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/spPr/xfrm@flipV").as_str())
            ),
        ]
    );
    assert!(changeset.structure().is_empty());
}

/// The contrast that rules out a canned five-row table: a move and a
/// rotate of the SAME shape in the SAME fixture must produce different,
/// one-row declarations naming the field each one actually wrote.
#[test]
fn set_shape_transform_declares_only_the_fields_actually_applied() {
    let original = corpus_pptx("ascii-text.pptx");
    let shape_id = slide1_shape();
    let hex = shape_id.to_hex();

    let (_, moved) = set_shape_transform_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        ShapeTransformEdit {
            off: Some((10, 20)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("a move-only transform must succeed");

    let (_, rotated) = set_shape_transform_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        ShapeTransformEdit {
            rot_60kdeg: Some(900_000),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("a rotate-only transform must succeed");

    assert_eq!(
        touch_rows(&moved),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({hex})/spPr/xfrm/off").as_str())
        )]
    );
    assert_eq!(
        touch_rows(&rotated),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({hex})/spPr/xfrm@rot").as_str())
        )]
    );
}

// -------------------------------------------------------------- add_slide

/// The full seven-record declaration for a real `add_slide` on
/// `one-title.pptx`, whose real `p:sldIdLst` holds one `p:sldId id="256"
/// r:id="rId2"` and whose real `presentation.xml.rels` holds `rId1`/`rId2`
/// (both read out of `tools/fixture-src/00_smoke/one-title/` before
/// writing this test). Every minted value below — `slide2`, `257`, `rId3`
/// — is therefore a fact about THIS fixture, computed during the call:
/// `add_slide_and_reserialize_recording` takes no arguments but the bytes.
#[test]
fn add_slide_declares_the_parts_rel_and_content_type_it_minted_for_one_title() {
    let original = corpus_pptx("one-title.pptx");

    let (edited, new_part, changeset) =
        add_slide_and_reserialize_recording(&original).expect("add_slide on a real fixture");

    assert_eq!(new_part, "/ppt/slides/slide2.xml");
    assert_ne!(edited, original);

    assert_eq!(
        touch_rows(&changeset),
        vec![
            ("/ppt/presentation.xml", Some("sldIdLst/sldId(257)")),
            (
                "/ppt/_rels/presentation.xml.rels",
                Some("Relationships/Relationship(rId3)")
            ),
            (
                "/[Content_Types].xml",
                Some("Types/Override(/ppt/slides/slide2.xml)")
            ),
        ]
    );
    assert_eq!(
        changeset.structure(),
        &[
            StructureChange::PartAdded {
                part: "/ppt/slides/slide2.xml".to_string()
            },
            StructureChange::PartAdded {
                part: "/ppt/slides/_rels/slide2.xml.rels".to_string()
            },
            StructureChange::RelAdded {
                part: "/ppt/_rels/presentation.xml.rels".to_string(),
                rel_id: "rId3".to_string()
            },
            StructureChange::ContentTypeChanged {
                key: "/ppt/slides/slide2.xml".to_string()
            },
        ]
    );
}

/// The same primitive against `three-slides.pptx` (real `p:sldId` ids
/// 256/257/258, real `rId1`..`rId4`) must declare `slide4`, `259`, `rId5`
/// — genuinely different values from the `one-title` run above, from an
/// identical call. This pair is the "it is really recording, not returning
/// a canned value" proof for the structural half of `ChangeSet`.
#[test]
fn add_slide_declares_different_minted_values_on_a_different_fixture() {
    let original = corpus_pptx("three-slides.pptx");

    let (_, new_part, changeset) =
        add_slide_and_reserialize_recording(&original).expect("add_slide on a real fixture");

    assert_eq!(new_part, "/ppt/slides/slide4.xml");
    assert_eq!(
        touch_rows(&changeset),
        vec![
            ("/ppt/presentation.xml", Some("sldIdLst/sldId(259)")),
            (
                "/ppt/_rels/presentation.xml.rels",
                Some("Relationships/Relationship(rId5)")
            ),
            (
                "/[Content_Types].xml",
                Some("Types/Override(/ppt/slides/slide4.xml)")
            ),
        ]
    );
    assert!(changeset.covers_part_added("/ppt/slides/slide4.xml"));
    assert!(changeset.covers_part_added("/ppt/slides/_rels/slide4.xml.rels"));
    assert!(
        !changeset.covers_part_added("/ppt/slides/slide2.xml"),
        "slide2 already existed in this fixture; declaring it added would \
         be a false claim"
    );
    assert_eq!(
        changeset.structure()[2],
        StructureChange::RelAdded {
            part: "/ppt/_rels/presentation.xml.rels".to_string(),
            rel_id: "rId5".to_string()
        }
    );
}

/// Applying `add_slide` twice in a row keeps minting forward (`slide2`
/// then `slide3` on `one-title.pptx`), so each call's declaration is a
/// function of the package it was handed, not of a call counter or of the
/// original document.
#[test]
fn a_second_add_slide_declares_the_next_minted_values_not_a_repeat() {
    let original = corpus_pptx("one-title.pptx");

    let (once, first_part, first_cs) =
        add_slide_and_reserialize_recording(&original).expect("first add_slide");
    let (_, second_part, second_cs) =
        add_slide_and_reserialize_recording(&once).expect("second add_slide");

    assert_eq!(first_part, "/ppt/slides/slide2.xml");
    assert_eq!(second_part, "/ppt/slides/slide3.xml");
    assert_eq!(
        first_cs.touches()[0].node_path.as_deref(),
        Some("sldIdLst/sldId(257)")
    );
    assert_eq!(
        second_cs.touches()[0].node_path.as_deref(),
        Some("sldIdLst/sldId(258)")
    );
    assert!(second_cs.covers_part_added("/ppt/slides/slide3.xml"));
    assert!(
        !second_cs.covers_part_added("/ppt/slides/slide2.xml"),
        "the second call must not re-declare the first call's new part"
    );
}

// ------------------------------------ byte-only entry points still agree

/// The long-standing byte-only entry points delegate to the recording ones
/// and drop the log — so for all three primitives the bytes a caller gets
/// must be IDENTICAL either way. This is the guard on the refactor itself:
/// the recording variants now hold the implementations, and nothing about
/// the produced package may depend on which door a caller came through.
#[test]
fn byte_only_entry_points_return_exactly_the_recording_ones_bytes() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();

    let (recorded_text, _) =
        set_run_text_and_reserialize_recording(&original, SLIDE1_PART, shape_id, 0, 0, "Hi")
            .expect("recording run-text edit");
    let plain_text = xenon_model::edit::set_run_text_and_reserialize(
        &original,
        SLIDE1_PART,
        shape_id,
        0,
        0,
        "Hi",
    )
    .expect("byte-only run-text edit");
    assert_eq!(recorded_text, plain_text);

    let edit = ShapeTransformEdit {
        off: Some((42, 43)),
        ..ShapeTransformEdit::default()
    };
    let (recorded_xfrm, _) =
        set_shape_transform_and_reserialize_recording(&original, SLIDE1_PART, shape_id, edit)
            .expect("recording transform edit");
    let plain_xfrm = xenon_model::edit::set_shape_transform_and_reserialize(
        &original,
        SLIDE1_PART,
        shape_id,
        edit,
    )
    .expect("byte-only transform edit");
    assert_eq!(recorded_xfrm, plain_xfrm);

    let (recorded_slide, recorded_name, _) =
        add_slide_and_reserialize_recording(&original).expect("recording add_slide");
    let (plain_slide, plain_name) =
        xenon_model::edit::add_slide_and_reserialize(&original).expect("byte-only add_slide");
    assert_eq!(recorded_slide, plain_slide);
    assert_eq!(recorded_name, plain_name);
}

/// A failed mutation declares nothing: the recording primitives return
/// their `ChangeSet` only alongside `Ok` bytes (the type itself is the
/// guarantee — `Result<(Vec<u8>, ChangeSet), _>` has no Err-side log), and
/// the rejection a caller sees must be the SAME through either door.
#[test]
fn a_rejected_mutation_reports_the_same_error_through_both_entry_points() {
    let original = corpus_pptx("one-title.pptx");
    let bogus = ObjectId::derive_shape(SLIDE1_PART, 99_999);

    let recording_err =
        set_run_text_and_reserialize_recording(&original, SLIDE1_PART, bogus, 0, 0, "x")
            .expect_err("an unknown shape id must be rejected");
    let byte_only_err =
        xenon_model::edit::set_run_text_and_reserialize(&original, SLIDE1_PART, bogus, 0, 0, "x")
            .expect_err("an unknown shape id must be rejected");

    assert_eq!(recording_err, byte_only_err);
    assert!(
        matches!(
            recording_err,
            xenon_model::edit::EditError::ShapeNotFound { .. }
        ),
        "expected ShapeNotFound, got {recording_err:?}"
    );
}

// ------------------------------------------- add_shape / delete_shape

/// The spec a creation test can reuse: a plain rectangle with real
/// geometry, so nothing here depends on a default that does not exist.
fn a_rectangle() -> NewShapeSpec {
    NewShapeSpec {
        kind: NewShapeKind::Rectangle,
        off: (914_400, 914_400),
        ext: (1_828_800, 914_400),
        text: Some("declared".to_string()),
        name: Some("Declared Rect".to_string()),
    }
}

/// A real shape creation declares EXACTLY one content touch, naming the
/// part and the id the call itself returned — and **no structural record**,
/// because no package member was added.
///
/// The structural half is the assertion that matters most here. Adding a
/// shape *feels* structural, and `ChangeSet::record_part_added` is right
/// there; using it would make `xenon_opc::package_loss` validate coverage
/// against a package change that never happened.
#[test]
fn add_shape_declares_one_touch_naming_the_created_id_and_no_structure() {
    let original = corpus_pptx("one-title.pptx");

    let (edited, new_id, changeset) =
        add_shape_and_reserialize_recording(&original, SLIDE1_PART, a_rectangle())
            .expect("a real shape creation on a real fixture");

    assert_ne!(edited, original, "the bytes must actually have changed");
    assert_eq!(
        touch_rows(&changeset),
        vec![(
            SLIDE1_PART,
            Some(format!("spTree/shape({})+", new_id.to_hex()).as_str())
        )],
        "one touch, naming the part and the id this very call returned"
    );
    assert!(
        changeset.structure().is_empty(),
        "adding a shape adds no package member, so it declares no structural change"
    );
    assert!(
        changeset.covers_part_content_change(SLIDE1_PART),
        "the declaration must be the one container_loss actually consults"
    );
}

/// A real shape deletion declares EXACTLY one content touch naming the
/// shape that is gone, and no structural record.
#[test]
fn delete_shape_declares_one_touch_naming_the_removed_id_and_no_structure() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();

    let (edited, changeset) =
        delete_shape_and_reserialize_recording(&original, SLIDE1_PART, shape_id)
            .expect("a real shape deletion on a real fixture");

    assert_ne!(edited, original);
    assert_eq!(
        touch_rows(&changeset),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({})-", shape_id.to_hex()).as_str())
        )],
        "one touch, naming the removed shape and marking it removed"
    );
    assert!(changeset.structure().is_empty());
}

/// **The declarations must describe THIS mutation, not a canned one.**
///
/// The contrast is two *sequential* creations on the same document. The
/// first mints one `cNvPr@id`, the second mints the next, so their logs
/// must differ — and an implementation that returned a fixed record, or
/// one assembled from the call's arguments (identical for both calls
/// here), cannot satisfy that.
///
/// **What this test deliberately does NOT contrast, and why.** An earlier
/// draft compared the same creation across two different fixtures and
/// asserted the minted ids differ. They do not, and the reason is worth
/// recording where the next person will look: SPEC-01 App. B.4 derives a
/// shape's `ObjectId` from `part_name + "#cNvPr:" + dec(id)` and nothing
/// else — no document identity enters the key. Two decks whose
/// `/ppt/slides/slide1.xml` each hold one shape with `cNvPr@id="2"` will
/// therefore mint the same id for a new shape, and that is correct:
/// `ObjectId` is unique *within* a document, which is the scope every
/// consumer of it uses it at. The draft's assertion was wrong about the
/// design, not finding a bug in it.
#[test]
fn shape_lifecycle_declarations_distinguish_what_actually_happened() {
    let original = corpus_pptx("one-title.pptx");

    let (after_first, first_id, first_log) =
        add_shape_and_reserialize_recording(&original, SLIDE1_PART, a_rectangle())
            .expect("first creation");
    let (_, second_id, second_log) =
        add_shape_and_reserialize_recording(&after_first, SLIDE1_PART, a_rectangle())
            .expect("second creation, on the document the first produced");

    assert_ne!(
        first_id, second_id,
        "a second creation must mint a fresh id, not reuse the first"
    );
    assert_ne!(
        touch_rows(&first_log),
        touch_rows(&second_log),
        "two identical calls on successive documents must declare different ids"
    );

    // Create then delete the very same id: same part, same shape, opposite
    // markers, so a log cannot read identically for the two.
    let (_, delete_log) =
        delete_shape_and_reserialize_recording(&after_first, SLIDE1_PART, first_id)
            .expect("deletion of the shape just created");

    let add_path = format!("spTree/shape({})+", first_id.to_hex());
    let delete_path = format!("shape({})-", first_id.to_hex());
    assert_ne!(add_path, delete_path);
    assert_eq!(
        touch_rows(&first_log),
        vec![(SLIDE1_PART, Some(add_path.as_str()))]
    );
    assert_eq!(
        touch_rows(&delete_log),
        vec![(SLIDE1_PART, Some(delete_path.as_str()))]
    );
}

/// A refused mutation returns no log at all — the "returned only on `Ok`"
/// discipline, checked on the new pair rather than assumed from the old.
#[test]
fn a_refused_shape_lifecycle_call_hands_back_no_declaration() {
    let original = corpus_pptx("one-title.pptx");

    let err = delete_shape_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        ObjectId::derive_shape(SLIDE1_PART, 9999),
    );
    assert!(err.is_err(), "deleting a shape that is not there must fail");

    let mut bad = a_rectangle();
    bad.ext = (-1, 10);
    let err = add_shape_and_reserialize_recording(&original, SLIDE1_PART, bad);
    assert!(err.is_err(), "a negative extent must be refused");
}

// --------------------------------------------- style / order / duplicate

/// `set_run_style` declares one touch PER APPLIED FIELD, in
/// [`RunStyleEdit`]'s own field order, and nothing for a field left
/// `None`.
///
/// The two-call contrast is what gives this teeth: a caller that only
/// bolded and a caller that only resized both rewrote one part, and a
/// single whole-part touch could not tell them apart.
#[test]
fn set_run_style_declares_one_touch_per_applied_field() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();

    let (_, all_fields) = set_run_style_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            color_rgb: Some((1, 2, 3)),
            bold: Some(true),
            italic: Some(false),
            underline: Some(true),
            size_centipt: Some(2400),
            ..RunStyleEdit::default()
        },
    )
    .expect("a five-field style edit");
    let hex = shape_id.to_hex();
    assert_eq!(
        touch_rows(&all_fields),
        vec![
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/txBody/p[0]/r[0]/rPr/solidFill").as_str())
            ),
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/txBody/p[0]/r[0]/rPr@b").as_str())
            ),
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/txBody/p[0]/r[0]/rPr@i").as_str())
            ),
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/txBody/p[0]/r[0]/rPr@u").as_str())
            ),
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/txBody/p[0]/r[0]/rPr@sz").as_str())
            ),
        ]
    );
    assert!(all_fields.structure().is_empty());

    let (_, bold_only) = set_run_style_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            bold: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("a one-field style edit");
    assert_eq!(
        touch_rows(&bold_only),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({hex})/txBody/p[0]/r[0]/rPr@b").as_str())
        )],
        "a field left None must produce no record at all"
    );
}

/// Alignment declares a touch in BOTH directions — setting it and clearing
/// it. Clearing restores inheritance, which is a real change to the
/// document, not an absence of one.
#[test]
fn set_paragraph_alignment_declares_a_touch_when_clearing_too() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();
    let expected = format!("shape({})/txBody/p[0]/pPr@algn", shape_id.to_hex());

    let (set_bytes, set_log) = set_paragraph_alignment_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        0,
        Some(AlignKind::Center),
    )
    .expect("setting an alignment");
    assert_eq!(
        touch_rows(&set_log),
        vec![(SLIDE1_PART, Some(expected.as_str()))]
    );

    let (_, cleared_log) = set_paragraph_alignment_and_reserialize_recording(
        &set_bytes,
        SLIDE1_PART,
        shape_id,
        0,
        None,
    )
    .expect("clearing it again");
    assert_eq!(
        touch_rows(&cleared_log),
        vec![(SLIDE1_PART, Some(expected.as_str()))],
        "a clear is a change and must be declared"
    );
}

/// Fill declares one touch for a solid colour and for an explicit
/// `a:noFill` alike — both write the same slot.
#[test]
fn set_shape_fill_declares_one_touch_for_either_variant() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();
    let expected = format!("shape({})/spPr/fill", shape_id.to_hex());

    for fill in [
        ShapeFillEdit::Solid {
            rgb_hex: "00FF00".to_string(),
        },
        ShapeFillEdit::None,
    ] {
        let (_, log) =
            set_shape_fill_and_reserialize_recording(&original, SLIDE1_PART, shape_id, fill)
                .expect("a fill edit");
        assert_eq!(
            touch_rows(&log),
            vec![(SLIDE1_PART, Some(expected.as_str()))]
        );
        assert!(log.structure().is_empty());
    }
}

/// A z-order move declares the DIRECTION it was asked for, so two
/// different moves on the same shape produce two different records.
#[test]
fn reorder_z_declares_the_direction_it_was_asked_for() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();
    let hex = shape_id.to_hex();

    let (_, front) = reorder_shape_z_order_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        ZOrderMove::ToFront,
    )
    .expect("a z-order move");
    let (_, back) = reorder_shape_z_order_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        ZOrderMove::ToBack,
    )
    .expect("the opposite move");

    assert_eq!(
        touch_rows(&front),
        vec![(SLIDE1_PART, Some(format!("shape({hex})@z:front").as_str()))]
    );
    assert_eq!(
        touch_rows(&back),
        vec![(SLIDE1_PART, Some(format!("shape({hex})@z:back").as_str()))]
    );
    assert_ne!(
        touch_rows(&front),
        touch_rows(&back),
        "opposite moves must not declare the same thing"
    );
}

/// Duplicating a plain shape declares one content touch and no structural
/// change — no relationship was minted because none was needed.
///
/// The `p:pic` case (which DOES mint one, and is the only reachable op
/// that records a `StructureChange`) needs a fixture carrying an embedded
/// image; `corpus/00_smoke` has none, so that arm is exercised by
/// `duplicate_shape_and_reserialize_recording`'s own doc comment and by
/// the `xenon-model` suite's picture tests rather than claimed here. This
/// test asserts the arm it can actually reach, and says which one it
/// cannot.
#[test]
fn duplicating_a_plain_shape_declares_a_touch_and_no_structure() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();

    let (_, new_id, log) =
        duplicate_shape_and_reserialize_recording(&original, SLIDE1_PART, shape_id)
            .expect("duplicating a real shape");

    assert_ne!(new_id, shape_id, "the copy must have its own identity");
    assert_eq!(
        touch_rows(&log),
        vec![(
            SLIDE1_PART,
            Some(format!("spTree/shape({})+", new_id.to_hex()).as_str())
        )],
        "one touch, naming the copy"
    );
    assert!(
        log.structure().is_empty(),
        "a shape with no image relationship mints none, so nothing structural"
    );
}

// ------------------------------- text structure / line / hyperlink

const SLIDE1_RELS: &str = "/ppt/slides/_rels/slide1.xml.rels";

/// Paragraph and run lifecycle each declare one touch naming the index
/// they acted at, marked `+` or `-`.
#[test]
fn paragraph_and_run_lifecycle_declare_the_index_they_acted_at() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();
    let hex = shape_id.to_hex();

    let (after_insert, log) = insert_paragraph_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        1,
        "second".to_string(),
    )
    .expect("inserting a paragraph");
    assert_eq!(
        touch_rows(&log),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({hex})/txBody/p[1]+").as_str())
        )]
    );

    let (_, log) =
        delete_paragraph_and_reserialize_recording(&after_insert, SLIDE1_PART, shape_id, 1)
            .expect("deleting it again");
    assert_eq!(
        touch_rows(&log),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({hex})/txBody/p[1]-").as_str())
        )]
    );

    let (after_run, log) = insert_run_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        0,
        1,
        "x".to_string(),
    )
    .expect("inserting a run");
    assert_eq!(
        touch_rows(&log),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({hex})/txBody/p[0]/r[1]+").as_str())
        )]
    );

    let (_, log) = delete_run_and_reserialize_recording(&after_run, SLIDE1_PART, shape_id, 0, 1)
        .expect("deleting it again");
    assert_eq!(
        touch_rows(&log),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({hex})/txBody/p[0]/r[1]-").as_str())
        )]
    );
}

/// The line op splits colour and width, the same way the run-style op
/// splits its five fields.
#[test]
fn set_shape_line_declares_one_touch_per_applied_field() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();
    let hex = shape_id.to_hex();

    let (_, both) = set_shape_line_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: Some("0033CC".to_string()),
            width_emu: Some(38100),
            ..Default::default()
        },
    )
    .expect("a two-field line edit");
    assert_eq!(
        touch_rows(&both),
        vec![
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/spPr/ln/solidFill").as_str())
            ),
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/spPr/ln@w").as_str())
            ),
        ]
    );

    let (_, width_only) = set_shape_line_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: None,
            width_emu: Some(12700),
            ..Default::default()
        },
    )
    .expect("a one-field line edit");
    assert_eq!(
        touch_rows(&width_only),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({hex})/spPr/ln@w").as_str())
        )],
        "a field left None must produce no record"
    );
}

/// **The hyperlink op is the only one that can record `RelRemoved`, and
/// the only one whose log shape has four distinct forms.** Each is
/// asserted here against the table in its own doc comment.
#[test]
fn the_hyperlink_op_declares_relationships_added_and_removed() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();

    let rel_rows = |cs: &ChangeSet| -> Vec<(&'static str, String)> {
        cs.structure()
            .iter()
            .filter_map(|c| match c {
                StructureChange::RelAdded { rel_id, .. } => Some(("added", rel_id.clone())),
                StructureChange::RelRemoved { rel_id, .. } => Some(("removed", rel_id.clone())),
                _ => None,
            })
            .collect()
    };

    // Set on a run with no link: one addition, and the rels member touched.
    let (with_link, first) = set_run_hyperlink_and_reserialize_recording(
        &original,
        SLIDE1_PART,
        shape_id,
        0,
        0,
        Some("https://example.com/one".to_string()),
    )
    .expect("setting a first link");
    let added = rel_rows(&first);
    assert_eq!(added.len(), 1, "exactly one addition: {added:?}");
    assert_eq!(added[0].0, "added");
    assert!(
        first.touches().iter().any(|t| t.part == SLIDE1_RELS),
        "the rels member's changed bytes must be explained by a touch"
    );
    assert!(
        first.covers_part_content_change(SLIDE1_RELS),
        "and it must be the declaration container_loss actually consults"
    );

    // Replace: a removal of the OLD rid, then an addition of the new one.
    let (replaced_bytes, replaced) = set_run_hyperlink_and_reserialize_recording(
        &with_link,
        SLIDE1_PART,
        shape_id,
        0,
        0,
        Some("https://example.com/two".to_string()),
    )
    .expect("replacing the link");
    let rows = rel_rows(&replaced);
    assert_eq!(rows.len(), 2, "a replace is both, not one: {rows:?}");
    assert_eq!(rows[0].0, "removed");
    assert_eq!(
        rows[0].1, added[0].1,
        "the rid removed is the one added before"
    );
    assert_eq!(rows[1].0, "added");

    // Clear: a removal and nothing else.
    let (_, cleared) = set_run_hyperlink_and_reserialize_recording(
        &replaced_bytes,
        SLIDE1_PART,
        shape_id,
        0,
        0,
        None,
    )
    .expect("clearing the link");
    let rows = rel_rows(&cleared);
    assert_eq!(rows.len(), 1, "one removal: {rows:?}");
    assert_eq!(rows[0].0, "removed");
    assert_eq!(rows[0].1, rel_rows(&replaced)[1].1, "the rid it had");
}

// ------------------------ bullet / background / shadow / group / title

/// Bullets, background and shadow each declare exactly one content touch,
/// for every variant -- the explicit "none" forms included, because each
/// writes a real override rather than removing a slot.
#[test]
fn decoration_ops_declare_one_touch_for_every_variant() {
    let original = corpus_pptx("one-title.pptx");
    let shape_id = slide1_shape();
    let hex = shape_id.to_hex();

    for bullet in [
        ParagraphBulletEdit::None,
        ParagraphBulletEdit::Char { ch: '\u{2022}' },
        ParagraphBulletEdit::AutoNum {
            scheme: "arabicPeriod".to_string(),
        },
    ] {
        let (_, log) = set_paragraph_bullet_and_reserialize_recording(
            &original,
            SLIDE1_PART,
            shape_id,
            0,
            bullet.clone(),
        )
        .unwrap_or_else(|e| panic!("bullet {bullet:?}: {e}"));
        assert_eq!(
            touch_rows(&log),
            vec![(
                SLIDE1_PART,
                Some(format!("shape({hex})/txBody/p[0]/pPr/bullet").as_str())
            )],
            "{bullet:?}"
        );
    }

    for fill in [
        SlideBackgroundEdit::Solid {
            rgb_hex: "112233".to_string(),
        },
        SlideBackgroundEdit::None,
    ] {
        let (_, log) = set_slide_background_and_reserialize_recording(&original, SLIDE1_PART, fill)
            .expect("a background edit");
        // The one record in this module that names no shape: a background
        // belongs to the slide.
        assert_eq!(touch_rows(&log), vec![(SLIDE1_PART, Some("cSld/bg"))]);
    }

    let shadow = ShapeShadowEdit {
        rgb_hex: "000000".to_string(),
        alpha_pct1000: 40_000,
        blur_emu: 38_100,
        dist_emu: 25_400,
        direction_60kdeg: 2_700_000,
    };
    let (with_shadow, log) =
        set_shape_shadow_and_reserialize_recording(&original, SLIDE1_PART, shape_id, Some(shadow))
            .expect("adding a shadow");
    let expected = format!("shape({hex})/spPr/effectLst/outerShdw");
    assert_eq!(
        touch_rows(&log),
        vec![(SLIDE1_PART, Some(expected.as_str()))]
    );
    let (_, log) =
        set_shape_shadow_and_reserialize_recording(&with_shadow, SLIDE1_PART, shape_id, None)
            .expect("removing it again");
    assert_eq!(
        touch_rows(&log),
        vec![(SLIDE1_PART, Some(expected.as_str()))],
        "a removal is a change and must be declared"
    );
}

/// Group declares the group it created; ungroup declares the group it
/// dissolved. Neither declares the members, which were re-parented, not
/// edited.
#[test]
fn group_and_ungroup_declare_the_group_and_not_its_members() {
    // Two positioned shapes: `group_shapes` refuses position-less members.
    let original = corpus_pptx("one-title.pptx");
    let make = |bytes: &[u8]| {
        add_shape_and_reserialize_recording(
            bytes,
            SLIDE1_PART,
            NewShapeSpec {
                kind: NewShapeKind::Rectangle,
                off: (0, 0),
                ext: (100, 100),
                text: None,
                name: None,
            },
        )
        .expect("a positioned shape")
    };
    let (one, a, _) = make(&original);
    let (two, b, _) = make(&one);

    let (grouped, group_id, log) =
        group_shapes_and_reserialize_recording(&two, SLIDE1_PART, &[a, b]).expect("grouping");
    assert_eq!(
        touch_rows(&log),
        vec![(
            SLIDE1_PART,
            Some(format!("spTree/shape({})+", group_id.to_hex()).as_str())
        )],
        "one touch, naming the new group and not its members"
    );

    let (_, log) = ungroup_shapes_and_reserialize_recording(&grouped, SLIDE1_PART, group_id)
        .expect("a group this op built must be dissolvable");
    assert_eq!(
        touch_rows(&log),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({})-", group_id.to_hex()).as_str())
        )]
    );
}

/// `add_title` declares the title it created, the same record an
/// `add_shape` makes.
#[test]
fn add_title_declares_the_title_it_created() {
    // A blank slide, so there is no existing title to conflict with.
    let (with_slide, new_part, _) =
        add_slide_and_reserialize_recording(&corpus_pptx("one-title.pptx")).expect("a fresh slide");
    let (_, title_id, log) =
        add_title_and_reserialize_recording(&with_slide, &new_part, "Agenda".to_string())
            .expect("a title on the new slide");
    assert_eq!(
        touch_rows(&log),
        vec![(
            new_part.as_str(),
            Some(format!("spTree/shape({})+", title_id.to_hex()).as_str())
        )]
    );
}
