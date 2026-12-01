//! `Engine::serialize`.

use super::*;

/// The headline pin, through the real public entry point: open a real
/// `.pptx` with `Engine::open` and re-emit it with `Engine::serialize`
/// — the result is the original file, byte for byte, for every
/// `00_smoke` fixture. Four different fixtures of four different sizes
/// also rule out a stub that returns one memorized blob.
#[test]
fn serialize_reproduces_every_smoke_fixture_byte_for_byte() {
    for name in SMOKE_FIXTURES {
        let original = smoke_fixture_bytes(name);
        let mut engine = open_bytes(&original);
        let (bytes, _loss) = engine.serialize().expect("serialize must succeed");
        assert_byte_identical(name, &bytes, &original);
    }
}

/// SPEC-03's own write-path sentence: "Repeated serialization of an
/// unchanged engine is byte-identical; `serialize` never rebases the
/// as-opened baseline." Both halves are checked — pass 2 equals pass 1
/// *and* pass 2 still equals the original input, so a hypothetical
/// implementation that quietly re-baselined onto its own previous
/// output would fail the second assertion even while passing the
/// first. The loss summary must be stable across calls too.
#[test]
fn repeated_serialize_on_an_unchanged_engine_is_byte_identical() {
    for name in SMOKE_FIXTURES {
        let original = smoke_fixture_bytes(name);
        let mut engine = open_bytes(&original);
        let (first, first_loss) = engine.serialize().expect("serialize pass 1");
        let (second, second_loss) = engine.serialize().expect("serialize pass 2");
        assert_byte_identical(&format!("{name}: pass 2 vs pass 1"), &second, &first);
        assert_byte_identical(&format!("{name}: pass 2 vs original"), &second, &original);
        assert_eq!(first_loss, second_loss, "{name}: loss summary drifted");
    }
}

/// The output is a real package, not merely a byte string that happens
/// to match: feed `serialize`'s bytes straight back into
/// `Engine::open` and ask the reopened engine the same `"meta"`
/// question. Nothing here trusts the byte comparison above — this path
/// would still hold for a writer that produced a *different* but
/// equally valid archive.
#[test]
fn serialized_bytes_reopen_through_engine_open_with_identical_meta() {
    for name in SMOKE_FIXTURES {
        let original = smoke_fixture_bytes(name);
        let mut engine = open_bytes(&original);
        let before = engine
            .model_view(r#"{"kind":"meta"}"#)
            .expect("meta before serialize");
        let (bytes, _loss) = engine.serialize().expect("serialize must succeed");

        let mut reopened = open_bytes(&bytes);
        let after = reopened
            .model_view(r#"{"kind":"meta"}"#)
            .expect("meta after reopening serialized bytes");
        assert_eq!(
            after, before,
            "{name}: reopened package reports different meta"
        );
    }
}

/// ORDER, checked structurally rather than inferred from the byte
/// comparison: the members of the serialized archive appear in the
/// input's member order with the same names, methods, CRCs and
/// declared sizes (IO-REQ-9 / IO-INV-5 — "original slots ... this
/// module does not reorder"). A writer that sorted its members, or
/// dropped/duplicated one, fails here with the offending index named.
#[test]
fn serialize_preserves_member_order_and_identity_for_every_fixture() {
    let limits = OpcLimits::default();
    for name in SMOKE_FIXTURES {
        let original = smoke_fixture_bytes(name);
        let mut engine = open_bytes(&original);
        let (bytes, _loss) = engine.serialize().expect("serialize must succeed");

        let before = read_inventory(&original, &limits).expect("inventory of the original");
        let after = read_inventory(&bytes, &limits).expect("inventory of the serialized bytes");
        assert_eq!(
            before.members.len(),
            after.members.len(),
            "{name}: member count changed"
        );
        for (i, (b, a)) in before.members.iter().zip(after.members.iter()).enumerate() {
            assert_eq!(
                String::from_utf8_lossy(&b.name_raw),
                String::from_utf8_lossy(&a.name_raw),
                "{name}: member {i} reordered or renamed"
            );
            assert_eq!(b.method, a.method, "{name}: member {i} method changed");
            assert_eq!(b.crc32, a.crc32, "{name}: member {i} CRC changed");
            assert_eq!(
                b.uncompressed_size, a.uncompressed_size,
                "{name}: member {i} declared size changed"
            );
        }
    }
}

/// The other half of the loss summary's honesty: an edited document
/// must not be handed a summary claiming it was never edited.
///
/// The assertion is deliberately in two parts. First the *bytes* are
/// checked to actually carry the edit -- without that, a passing mode
/// string would only prove a label changed. Then the mode is checked to
/// have moved off `"unedited-verbatim"` and onto
/// `"edited-reserialized"`, while `"detector":"not-run"` is asserted to
/// have *survived*: the fix relabels what happened and must not quietly
/// upgrade "no detector ran" into an implied clean bill of health.
#[test]
fn serialize_after_an_edit_stops_claiming_the_document_is_unedited() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape_id = one_title_shape();

    let (_before, unedited_loss) = engine.serialize().expect("serialize must succeed");
    assert!(
        unedited_loss.contains(r#""mode":"unedited-verbatim""#),
        "an untouched document is still verbatim: {unedited_loss}"
    );

    engine
        .set_run_text(SLIDE1_PART, shape_id, 0, 0, "Xenon Rocks")
        .expect("a real run edit on a real fixture");
    let (bytes, edited_loss) = engine.serialize().expect("serialize must succeed");

    // The edit is really in the emitted package, not merely in some
    // in-memory field -- the claim the mode string is about.
    let mut reopened = open_bytes(&bytes);
    let text = reopened
        .model_view(&format!(
            r#"{{"kind":"text","object_id":"{}"}}"#,
            shape_id.to_hex()
        ))
        .expect("the re-opened package must answer a text query");
    assert!(
        text.contains("Xenon Rocks"),
        "the serialized bytes must carry the edit: {text}"
    );

    assert_eq!(
        edited_loss,
        r#"{"explained":[],"unexplained":[],"detector":"not-run","mode":"edited-reserialized"}"#
    );
    assert!(
        edited_loss.contains(r#""detector":"not-run""#),
        "relabelling the mode must not quietly claim a detector ran"
    );
}

/// The loss summary's exact bytes and field order (an exact match, not
/// a `.contains` check — the same posture `crate::error`'s own
/// record-shape test uses).
#[test]
fn serialize_returns_the_exact_unedited_loss_summary() {
    let original = smoke_fixture_bytes("minimal");
    let mut engine = open_bytes(&original);
    let (_bytes, loss) = engine.serialize().expect("serialize must succeed");
    assert_eq!(
        loss,
        r#"{"explained":[],"unexplained":[],"detector":"not-run","mode":"unedited-verbatim"}"#
    );
}

/// The honesty pin, kept as its own named test so that deleting it is
/// a visible act: the two empty arrays are a structural consequence of
/// the verbatim write path, NOT the output of a loss detector, and the
/// payload has to keep saying so. An implementation that started
/// returning a bare `{"explained":[],"unexplained":[]}` would be
/// claiming a clean detector run it never performed, and fails here.
#[test]
fn the_loss_summary_never_silently_claims_a_detector_result() {
    let original = smoke_fixture_bytes("three-slides");
    let mut engine = open_bytes(&original);
    let (_bytes, loss) = engine.serialize().expect("serialize must succeed");
    assert!(
        loss.contains(r#""detector":"not-run""#),
        "loss summary must disclaim the detector it never ran, got: {loss}"
    );
}

/// App L C.2's "leaves engine state unchanged", checked with reads
/// *interleaved* between two `serialize` calls rather than back to
/// back: a serialize must not disturb the read surface, and a read
/// must not disturb the next serialize. The closing assertion is the
/// load-bearing one — an implementation that consumed or rebased its
/// retained baseline during the first call cannot still produce the
/// original bytes after an intervening `model_view`.
#[test]
fn serialize_leaves_the_engine_usable_and_answering_identically() {
    let original = smoke_fixture_bytes("three-slides");
    let mut engine = open_bytes(&original);
    let count_before = engine.slide_count();
    let meta_before = engine
        .model_view(r#"{"kind":"meta"}"#)
        .expect("meta before serialize");
    assert_eq!(count_before, 3, "fixture sanity: three-slides has 3 slides");

    let (_bytes, _loss) = engine.serialize().expect("first serialize must succeed");

    assert_eq!(engine.slide_count(), count_before);
    assert_eq!(
        engine
            .model_view(r#"{"kind":"meta"}"#)
            .expect("meta after serialize"),
        meta_before
    );

    let (again, _loss) = engine
        .serialize()
        .expect("serialize must still work after intervening reads");
    assert_byte_identical("three-slides: serialize after reads", &again, &original);
}
