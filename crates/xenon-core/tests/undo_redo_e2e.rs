//! `undo` and `redo`, end to end through the transaction grammar: each
//! steps the WHOLE document (bytes, slide count, theme, the change log the
//! save-time loss check reads) between versions; a run of transactions
//! sharing an `undo_group` is one step; a new edit throws the redo away;
//! and a refused transaction is no step at all.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};

fn open_three_slides() -> (Engine, Vec<u8>) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join("three-slides.pptx");
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let engine = Engine::open(
        &[Blob {
            name: "document",
            bytes: &bytes,
        }],
        "{}",
    )
    .expect("open three-slides.pptx");
    (engine, bytes)
}

fn add_box(x: i64) -> String {
    format!(
        r#"{{"ops":[{{"add_shape":{{"slide":0,"kind":"rectangle","off_emu":{{"x":{x},"y":100}},"ext_emu":{{"cx":500000,"cy":500000}}}}}}]}}"#
    )
}

fn grouped(txn: &str, group: &str) -> String {
    // `{"ops":[...]}` -> `{"ops":[...],"undo_group":"<group>"}`
    format!(r#"{},"undo_group":"{group}"}}"#, &txn[..txn.len() - 1])
}

fn shape_count(engine: &mut Engine) -> usize {
    let view = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("slide view");
    view.matches(r#""object_id""#).count()
}

const UNDO: &str = r#"{"ops":[{"undo":{}}]}"#;
const REDO: &str = r#"{"ops":[{"redo":{}}]}"#;

#[test]
fn undo_and_redo_step_through_every_version() {
    let (mut engine, opened) = open_three_slides();
    assert!(!engine.can_undo() && !engine.can_redo());
    let base = shape_count(&mut engine);

    engine.apply_transaction(&add_box(100)).unwrap();
    let one = engine.document_bytes().to_vec();
    engine
        .apply_transaction(r#"{"ops":[{"add_slide":{}}]}"#)
        .unwrap();
    let two = engine.document_bytes().to_vec();
    assert_eq!(engine.slide_count(), 4);
    assert!(engine.can_undo() && !engine.can_redo());

    let result = engine.apply_transaction(UNDO).unwrap();
    assert!(result.contains(r#""op":"undo""#), "{result}");
    assert!(
        result.contains("/ppt/slides/slide1.xml"),
        "every slide is dirty: {result}"
    );
    assert_eq!(engine.document_bytes(), one.as_slice());
    assert_eq!(engine.slide_count(), 3);
    assert_eq!(shape_count(&mut engine), base + 1);
    assert!(engine.can_redo());

    engine.apply_transaction(UNDO).unwrap();
    assert_eq!(engine.document_bytes(), opened.as_slice());
    assert!(engine.is_as_opened());
    assert_eq!(shape_count(&mut engine), base);
    assert!(!engine.can_undo());
    let err = engine.apply_transaction(UNDO).unwrap_err();
    assert_eq!(err.code(), 8, "nothing to undo is a refusal");
    assert!(err.to_string().contains("nothing to undo"), "{err}");

    engine.apply_transaction(REDO).unwrap();
    assert_eq!(engine.document_bytes(), one.as_slice());
    engine.apply_transaction(REDO).unwrap();
    assert_eq!(engine.document_bytes(), two.as_slice());
    assert_eq!(engine.slide_count(), 4);
    assert!(!engine.can_redo());
    assert_eq!(engine.apply_transaction(REDO).unwrap_err().code(), 8);
}

#[test]
fn a_new_edit_after_an_undo_throws_the_redo_away() {
    let (mut engine, _) = open_three_slides();
    engine.apply_transaction(&add_box(100)).unwrap();
    engine.apply_transaction(UNDO).unwrap();
    assert!(engine.can_redo());
    engine.apply_transaction(&add_box(200)).unwrap();
    assert!(!engine.can_redo());
    assert_eq!(engine.apply_transaction(REDO).unwrap_err().code(), 8);
}

#[test]
fn transactions_sharing_a_group_are_one_step() {
    let (mut engine, opened) = open_three_slides();
    let base = shape_count(&mut engine);
    for x in [100, 200, 300] {
        engine
            .apply_transaction(&grouped(&add_box(x), "typing-1"))
            .unwrap();
    }
    // A different group starts a step of its own.
    engine
        .apply_transaction(&grouped(&add_box(400), "typing-2"))
        .unwrap();
    assert_eq!(shape_count(&mut engine), base + 4);

    engine.apply_transaction(UNDO).unwrap();
    assert_eq!(shape_count(&mut engine), base + 3);
    engine.apply_transaction(UNDO).unwrap();
    assert_eq!(
        engine.document_bytes(),
        opened.as_slice(),
        "the whole group in one step"
    );

    // After an undo, the same group name no longer joins anything: the
    // step it belonged to is gone.
    engine
        .apply_transaction(&grouped(&add_box(100), "typing-2"))
        .unwrap();
    engine
        .apply_transaction(&grouped(&add_box(200), "typing-2"))
        .unwrap();
    engine.apply_transaction(UNDO).unwrap();
    assert_eq!(engine.document_bytes(), opened.as_slice());
}

#[test]
fn a_refused_transaction_is_not_a_step() {
    let (mut engine, _) = open_three_slides();
    engine.apply_transaction(&add_box(100)).unwrap();
    let after = engine.document_bytes().to_vec();
    let refused = engine.apply_transaction(
        r#"{"ops":[{"delete_shape":{"target":"0123456789abcdef0123456789abcdef"}}]}"#,
    );
    assert!(refused.is_err());
    assert_eq!(engine.document_bytes(), after.as_slice());
    engine.apply_transaction(UNDO).unwrap();
    assert!(
        engine.is_as_opened(),
        "one undo takes back the one real step"
    );
    // A bad group is refused before anything is applied.
    let bad = engine.apply_transaction(&format!(
        r#"{},"undo_group":5}}"#,
        &add_box(1)[..add_box(1).len() - 1]
    ));
    assert_eq!(bad.unwrap_err().code(), 1);
    assert!(engine.is_as_opened());
    assert!(!engine.can_undo());
}

#[test]
fn themes_discard_all_and_the_original_look_are_steps_too() {
    let (mut engine, opened) = open_three_slides();
    engine.apply_transaction(&add_box(100)).unwrap();
    let boxed = engine.document_bytes().to_vec();
    engine
        .apply_transaction(r#"{"ops":[{"set_theme":{"id":"espresso"}}]}"#)
        .unwrap();
    assert!(engine.can_restore_look());
    let themed = engine.document_bytes().to_vec();

    // Undo the theme: no theme, and nothing to go back to.
    engine.apply_transaction(UNDO).unwrap();
    assert_eq!(engine.document_bytes(), boxed.as_slice());
    assert!(!engine.can_restore_look());
    assert!(engine.deck_theme().is_none());
    // Redo it: the theme, and the way back to the original look, return.
    engine.apply_transaction(REDO).unwrap();
    assert_eq!(engine.document_bytes(), themed.as_slice());
    assert!(engine.can_restore_look());
    assert_eq!(engine.deck_theme().map(|t| t.id), Some("espresso"));

    // Back to the original look, then undo that.
    engine
        .apply_transaction(r#"{"ops":[{"set_theme":{"id":"original"}}]}"#)
        .unwrap();
    assert!(!engine.can_restore_look());
    engine.apply_transaction(UNDO).unwrap();
    assert_eq!(engine.document_bytes(), themed.as_slice());
    assert!(engine.can_restore_look());

    // Discard all changes is one step back as well.
    engine
        .apply_transaction(r#"{"ops":[{"reset_all":{}}]}"#)
        .unwrap();
    assert_eq!(engine.document_bytes(), opened.as_slice());
    engine.apply_transaction(UNDO).unwrap();
    assert_eq!(engine.document_bytes(), themed.as_slice());
}

/// The change log travels with the bytes: a document saved after an undo
/// passes the save's own loss check, which compares the bytes against
/// what the log says was done.
#[test]
fn a_document_saved_after_undo_and_redo_passes_the_loss_check() {
    let (mut engine, _) = open_three_slides();
    engine.apply_transaction(&add_box(100)).unwrap();
    engine.apply_transaction(&add_box(200)).unwrap();
    engine.apply_transaction(UNDO).unwrap();
    let (bytes, loss) = engine.serialize().expect("serialize after undo");
    assert!(!bytes.is_empty(), "{loss}");
    engine.apply_transaction(REDO).unwrap();
    engine.serialize().expect("serialize after redo");
    engine.apply_transaction(UNDO).unwrap();
    engine.apply_transaction(UNDO).unwrap();
    engine.serialize().expect("serialize back at the start");
}

#[test]
fn an_undo_must_be_sent_alone() {
    let (mut engine, _) = open_three_slides();
    engine.apply_transaction(&add_box(100)).unwrap();
    let mixed = r#"{"ops":[{"undo":{}},{"add_slide":{}}]}"#;
    assert_eq!(engine.apply_transaction(mixed).unwrap_err().code(), 8);
    assert_eq!(engine.slide_count(), 3);
    assert!(engine.can_undo() && !engine.can_redo());
}
