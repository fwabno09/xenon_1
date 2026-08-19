//! Real-file end-to-end proof that `Engine`'s API-REQ-17 session log is a
//! TRUE declaration of what the engine's mutations did to the bytes — not
//! merely a plausible-looking record.
//!
//! The judge here is not this file's own opinion. It is
//! `xenon_core::container_loss::verify_no_silent_loss`, SPEC-03 IO-A4's
//! container-level zero-silent-loss detector, which re-opens both packages,
//! joins their part sets, byte-compares every common part, and demands a
//! covering `ChangeSet` record for every single delta it finds
//! (`E_SERIALIZE` naming each unexplained one otherwise). It has no idea an
//! `Engine` exists. Feeding it `Engine::document_bytes()` and
//! `Engine::last_changeset()` therefore asks the one question that matters:
//! **does the log account for exactly the bytes that actually moved?**
//!
//! The negative direction is what rules out a canned or lucky log: the
//! declaration produced by one real mutation, checked against the bytes
//! produced by a DIFFERENT real mutation, must be rejected — with the real
//! part names in the message.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::container_loss::verify_no_silent_loss;
use xenon_core::engine::{Blob, Engine};
use xenon_model::edit::ShapeTransformEdit;
use xenon_model::object_id::ObjectId;

/// `corpus/00_smoke/{name}` — the same helper shape `container_loss_e2e.rs`
/// and `edit_e2e.rs` already establish (own file, own helper, per this
/// workspace's own concurrently-edited-test-files posture).
fn corpus_pptx(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

fn open_engine(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("open a real corpus fixture")
}

const SLIDE1_PART: &str = "/ppt/slides/slide1.xml";

/// `corpus/00_smoke/one-title.pptx` slide 1's own real title shape
/// (`p:cNvPr id="2"`, read out of `tools/fixture-src/00_smoke/one-title/
/// ppt/slides/slide1.xml`).
fn one_title_shape() -> ObjectId {
    ObjectId::derive_shape(SLIDE1_PART, 2)
}

/// The headline claim: after a real structural mutation through the real
/// `Engine` surface, IO-A4 finds ZERO unexplained deltas between the opened
/// document and the session's current bytes.
///
/// `add_slide` is the strongest case available — it adds two parts, rewrites
/// `presentation.xml`, its `.rels`, and `[Content_Types].xml`. Five real
/// byte-level deltas across five real parts, every one of which has to be
/// covered by a record the mutation itself produced.
#[test]
fn add_slide_through_the_engine_declares_every_byte_delta_it_caused() {
    let original = corpus_pptx("one-title.pptx");
    let mut engine = open_engine(&original);

    let new_part = engine.add_slide().expect("add_slide on a real fixture");
    assert_eq!(new_part, "/ppt/slides/slide2.xml");
    assert_ne!(
        engine.document_bytes(),
        original.as_slice(),
        "sanity: the mutation must really have changed the package bytes"
    );

    verify_no_silent_loss(&original, engine.document_bytes(), engine.last_changeset()).expect(
        "every delta add_slide caused must be covered by the ChangeSet it \
         recorded",
    );
}

/// Same claim for the content-only op: one real run edited, one real part
/// rewritten, one recorded touch, zero unexplained deltas.
#[test]
fn set_run_text_through_the_engine_declares_every_byte_delta_it_caused() {
    let original = corpus_pptx("one-title.pptx");
    let mut engine = open_engine(&original);

    engine
        .set_run_text(SLIDE1_PART, one_title_shape(), 0, 0, "Xenon Rocks")
        .expect("a real run edit on a real fixture");

    verify_no_silent_loss(&original, engine.document_bytes(), engine.last_changeset())
        .expect("the recorded touch must cover the one real content delta");
}

/// Two different mutations in ONE session: the accumulated log must cover
/// both. If `ChangeSet::append` dropped either half, or if the second
/// mutation's record replaced the first, the parts declared by the lost
/// half would come back as unexplained deltas here.
#[test]
fn two_mutations_in_one_session_are_both_declared() {
    let original = corpus_pptx("one-title.pptx");
    let mut engine = open_engine(&original);

    engine.add_slide().expect("add_slide");
    engine
        .set_shape_transform(
            SLIDE1_PART,
            one_title_shape(),
            ShapeTransformEdit {
                off: Some((987_654, 123_456)),
                ..ShapeTransformEdit::default()
            },
        )
        .expect("a real transform after a real add_slide");

    assert_eq!(engine.slide_count(), 2);
    verify_no_silent_loss(&original, engine.document_bytes(), engine.last_changeset())
        .expect("both mutations' deltas must be covered by the accumulated log");
}

/// **The not-canned proof.** Two engines, same fixture, two genuinely
/// different mutations. Check `add_slide`'s BYTES against `set_run_text`'s
/// LOG: the detector must reject it, naming the real parts `add_slide`
/// changed and `set_run_text` never claimed. A log that were a constant, or
/// that were reconstructed from anything other than the mutation that
/// actually ran, could not fail this way.
#[test]
fn one_mutations_log_does_not_explain_a_different_mutations_bytes() {
    let original = corpus_pptx("one-title.pptx");

    let mut adder = open_engine(&original);
    adder.add_slide().expect("add_slide");

    let mut texter = open_engine(&original);
    texter
        .set_run_text(SLIDE1_PART, one_title_shape(), 0, 0, "Xenon Rocks")
        .expect("run edit");

    // Sanity: each log really does satisfy its OWN bytes (proven by the
    // two tests above) — so any failure below is about the MISMATCH, not
    // about either log being broken.
    let err = verify_no_silent_loss(&original, adder.document_bytes(), texter.last_changeset())
        .expect_err("a run-text log must not explain an add_slide's package");

    assert_eq!(err.code(), 9);
    assert_eq!(err.name(), "E_SERIALIZE");
    let msg = err.message();
    assert!(
        msg.contains("/ppt/slides/slide2.xml"),
        "the new slide part must be reported unexplained: {msg}"
    );
    assert!(
        msg.contains("/ppt/presentation.xml"),
        "the rewritten presentation part must be reported unexplained: {msg}"
    );
    // IO-A4 step 5's semantic row diff (`xenon_opc::content_rel_model`)
    // now explains this delta as its own precise
    // `ContentTypeOverrideAdded` finding rather than folding it into a raw
    // `[Content_Types].xml` byte-content finding — so the message names
    // the added Override row itself, not the literal part name.
    assert!(
        msg.contains("content-type override added: /ppt/slides/slide2.xml"),
        "the new slide's content-type override must be reported unexplained: {msg}"
    );

    // And the reverse direction, which is not symmetric: `add_slide`'s log
    // never touches `/ppt/slides/slide1.xml`, so it cannot explain the
    // run-text edit's one content delta either.
    let reverse = verify_no_silent_loss(&original, texter.document_bytes(), adder.last_changeset())
        .expect_err("an add_slide log must not explain a run-text edit");
    assert_eq!(reverse.name(), "E_SERIALIZE");
    assert!(
        reverse.message().contains(SLIDE1_PART),
        "the edited slide part must be reported unexplained: {}",
        reverse.message()
    );
}

/// After `reset_mutations` the session holds the opened bytes again and an
/// empty log — and an empty log is exactly the right declaration for a
/// document with no deltas. IO-A4 agrees.
#[test]
fn after_reset_mutations_the_empty_log_matches_the_restored_document() {
    let original = corpus_pptx("one-title.pptx");
    let mut engine = open_engine(&original);

    engine.add_slide().expect("add_slide");
    engine.reset_mutations();

    assert!(engine.last_changeset().touches().is_empty());
    verify_no_silent_loss(&original, engine.document_bytes(), engine.last_changeset())
        .expect("a reset session has no deltas to explain");
}

/// The stale-log case `reset_mutations` must not create: if the reset
/// restored the bytes but left the log populated, THIS would still pass
/// (an over-declaring log explains deltas that no longer exist) — so the
/// test above is deliberately paired with an emptiness assertion rather
/// than relying on the detector alone. Here the complementary risk is
/// covered instead: a reset that emptied the log but left the MUTATED
/// bytes in place would leave every one of `add_slide`'s deltas
/// unexplained. Proven by construction against the mutated bytes.
#[test]
fn an_emptied_log_does_not_explain_bytes_a_reset_should_have_discarded() {
    let original = corpus_pptx("one-title.pptx");
    let mut engine = open_engine(&original);
    engine.add_slide().expect("add_slide");
    let mutated = engine.document_bytes().to_vec();

    engine.reset_mutations();

    let err = verify_no_silent_loss(&original, &mutated, engine.last_changeset())
        .expect_err("an empty log cannot explain a mutated package");
    assert_eq!(err.name(), "E_SERIALIZE");
    assert!(err.message().contains("/ppt/slides/slide2.xml"));
}
