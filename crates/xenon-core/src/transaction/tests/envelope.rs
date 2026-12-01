//! The envelope, targets and field errors.

use super::*;

#[test]
fn parses_spec07s_own_worked_example_shape() {
    // SPEC-07 §"Interfaces (summary)"'s own listing, verbatim modulo
    // the placeholder id.
    let json =
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"Q3 Revenue"}}}}]}}"#);
    assert_eq!(
        one_op(&json),
        TxnOp::SetRunText {
            target: format!("{HEX}:p0:r0"),
            shape_hex: HEX.to_string(),
            paragraph: 0,
            run: 0,
            text: "Q3 Revenue".to_string(),
        }
    );
}

/// Indexes past the single digit the worked example uses, so this is a
/// real parse and not a "the example happens to end in 0" coincidence.
#[test]
fn parses_multi_digit_paragraph_and_run_indexes() {
    let json = format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p12:r345","text":""}}}}]}}"#);
    match one_op(&json) {
        TxnOp::SetRunText { paragraph, run, .. } => {
            assert_eq!((paragraph, run), (12, 345));
        }
        other => panic!("wrong op: {other:?}"),
    }
}

#[test]
fn parses_every_set_shape_transform_field_together() {
    let json = format!(
        r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","off_emu":{{"x":1,"y":-2}},"ext_emu":{{"cx":3,"cy":4}},"rot_60kdeg":-5400000,"flip_h":true,"flip_v":false}}}}]}}"#
    );
    assert_eq!(
        one_op(&json),
        TxnOp::SetShapeTransform {
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
            edit: ShapeTransformEdit {
                off: Some((1, -2)),
                ext: Some((3, 4)),
                rot_60kdeg: Some(-5_400_000),
                flip_h: Some(true),
                flip_v: Some(false),
            },
        }
    );
}

/// Every field is optional individually (App. L C.2's own `?` marks) —
/// one alone is a legal op.
#[test]
fn a_single_transform_field_is_enough() {
    let json =
        format!(r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","flip_v":true}}}}]}}"#);
    match one_op(&json) {
        TxnOp::SetShapeTransform { edit, .. } => {
            assert_eq!(edit.flip_v, Some(true));
            assert!(edit.off.is_none() && edit.ext.is_none() && edit.rot_60kdeg.is_none());
        }
        other => panic!("wrong op: {other:?}"),
    }
}

#[test]
fn parses_reset_all_and_a_multi_op_transaction_in_order() {
    assert_eq!(one_op(r#"{"ops":[{"reset_all":{}}]}"#), TxnOp::ResetAll);
    let json = format!(
        r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"a"}}}},{{"set_shape_transform":{{"target":"{HEX}","flip_h":true}}}}]}}"#
    );
    let ops = parse_transaction(&json).unwrap();
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0].name(), "set_run_text");
    assert_eq!(ops[1].name(), "set_shape_transform");
    assert_eq!(ops[1].target(), Some(HEX));
    assert_eq!(ops[1].shape_hex(), Some(HEX));
    assert_eq!(TxnOp::ResetAll.target(), None);
    assert_eq!(TxnOp::ResetAll.shape_hex(), None);
}

/// API-REQ-28 forward compatibility: a field this slice does not know
/// must not fail the op — but only *inside* an op, never as the op name.
#[test]
fn unknown_fields_inside_an_op_are_ignored_but_unknown_op_names_are_not() {
    let json = format!(
        r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"a","future":{{"nested":[1,2]}}}}}}],"future":true}}"#
    );
    assert_eq!(one_op(&json).name(), "set_run_text");

    // **The example op name is derived, not written down.** This test
    // has now been broken twice by its own example becoming real:
    // `set_run_style` first, then `set_run_font`. Each time the guard
    // fired correctly and each time the fix was to pick another name
    // that would eventually go the same way. Deriving one that is
    // absent by construction ends that cycle without weakening
    // anything -- the assertions below still prove an unknown op name
    // is refused, which is the only thing this test is about.
    let absent = {
        let mut candidate = String::from("set_nothing_this_grammar_knows");
        while SUPPORTED_OPS.contains(&candidate.as_str()) {
            candidate.push('_');
        }
        candidate
    };
    let err =
        parse_transaction(&format!(r#"{{"ops":[{{"{absent}":{{"target":"x"}}}}]}}"#)).unwrap_err();
    assert_eq!(err.code(), 1);
    assert_eq!(err.name(), "E_INVALID_ARG");
    assert!(err.message().contains("unknown op"));
    assert!(err.record().contains("\"supported_ops\":[\"set_run_text\""));
}

/// Envelope-shaped mistakes are all `E_INVALID_ARG` (code 1).
#[test]
fn malformed_envelopes_are_invalid_arg() {
    for bad in [
        "",
        "not json",
        "[]",
        r#"{"ops":5}"#,
        r#"{"ops":{}}"#,
        r#"{"nope":[]}"#,
        r#"{"ops":[5]}"#,
        r#"{"ops":[{}]}"#,
        r#"{"ops":[{"reset_all":{},"set_run_text":{}}]}"#,
        r#"{"ops":[{"reset_all":5}]}"#,
        r#"{"ops":[]} trailing"#,
    ] {
        let err = parse_transaction(bad).unwrap_err();
        assert_eq!(err.code(), 1, "{bad:?} must be E_INVALID_ARG");
    }
    // An empty op list is legal JSON and a legal (no-op) transaction.
    assert!(parse_transaction(r#"{"ops":[]}"#).unwrap().is_empty());
}

/// Field-level type and target-shape mistakes, also `E_INVALID_ARG`.
#[test]
fn bad_fields_and_targets_are_invalid_arg() {
    for bad in [
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0"}}}}]}}"#),
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":5}}}}]}}"#),
        r#"{"ops":[{"set_run_text":{"target":"nothex:p0:r0","text":"a"}}]}"#.to_string(),
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0","text":"a"}}}}]}}"#),
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:q0:r0","text":"a"}}}}]}}"#),
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p+0:r0","text":"a"}}}}]}}"#),
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p:r0","text":"a"}}}}]}}"#),
        format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p99999999999:r0","text":"a"}}}}]}}"#
        ),
        format!(r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","flip_h":"yes"}}}}]}}"#),
        format!(r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","rot_60kdeg":1.5}}}}]}}"#),
        format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","rot_60kdeg":3000000000}}}}]}}"#
        ),
        format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","off_emu":{{"x":1}}}}}}]}}"#
        ),
        format!(r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","off_emu":5}}}}]}}"#),
        format!(r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}0"}}}}]}}"#),
    ] {
        let err = parse_transaction(&bad).unwrap_err();
        assert_eq!(err.code(), 1, "{bad:?} must be E_INVALID_ARG");
    }
}

/// The distinct recognized-but-not-implemented target form — same
/// catalog code as a malformed target, different message, exactly the
/// `model_view` precedent.
#[test]
fn a_bare_object_id_run_target_gets_its_own_distinct_message() {
    let json = format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}","text":"a"}}}}]}}"#);
    let err = parse_transaction(&json).unwrap_err();
    assert_eq!(err.code(), 1);
    assert!(
        err.message().contains("recognized but not resolvable"),
        "unexpected message: {}",
        err.message()
    );
    assert!(err.record().contains("expected_target_form"));

    let malformed =
        parse_transaction(r#"{"ops":[{"set_run_text":{"target":"not-an-id","text":"a"}}]}"#)
            .unwrap_err();
    assert_eq!(malformed.code(), err.code());
    assert_ne!(
        malformed.message(),
        err.message(),
        "the two target failures must be distinguishable by message"
    );
}

/// DM-REQ-17's own value rules are refusals (code 8), not grammar
/// errors — the split this module's doc comment states.
#[test]
fn dm_req_17_value_violations_are_mutation_rejected() {
    let long: String = "x".repeat(MAX_RUN_TEXT_CHARS + 1);
    let cases = [
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"{long}"}}}}]}}"#),
        format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","ext_emu":{{"cx":0,"cy":5}}}}}}]}}"#
        ),
        format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","ext_emu":{{"cx":5,"cy":-1}}}}}}]}}"#
        ),
        format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","ext_emu":{{"cx":5,"cy":{}}}}}}}]}}"#,
            MAX_EXTENT_EMU + 1
        ),
        format!(r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}"}}}}]}}"#),
        format!(
            r#"{{"ops":[{{"reset_all":{{}}}},{{"set_shape_transform":{{"target":"{HEX}","flip_h":true}}}}]}}"#
        ),
    ];
    // Identified by index, not by echoing the payload: case 0 is a
    // 100k-char string and printing it on failure buries the actual
    // assertion under 100 kB of `x`.
    for (index, bad) in cases.iter().enumerate() {
        let err = parse_transaction(bad).unwrap_err();
        assert_eq!(err.code(), 8, "case {index} must be E_MUTATION_REJECTED");
        assert_eq!(err.name(), "E_MUTATION_REJECTED");
        assert!(err.record().contains("\"errors\":[{\"op_index\":"));
    }
    // The exact boundary, both sides: 100k chars is fine, 100k+1 is not.
    let exact: String = "x".repeat(MAX_RUN_TEXT_CHARS);
    let json =
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"{exact}"}}}}]}}"#);
    assert!(parse_transaction(&json).is_ok());
    // ...and the ceiling counts chars, not bytes: 100k 4-byte chars is
    // 400 kB of UTF-8 and still legal.
    let wide: String = "\u{1f600}".repeat(MAX_RUN_TEXT_CHARS);
    let json =
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"{wide}"}}}}]}}"#);
    assert!(parse_transaction(&json).is_ok());
}

/// `undo` and `redo` parse alone, are refused beside anything else,
/// and the envelope's `undo_group` is a short string or nothing.
#[test]
fn undo_and_redo_are_sole_ops_and_the_group_is_a_short_string() {
    assert_eq!(
        parse_transaction(r#"{"ops":[{"undo":{}}]}"#).unwrap(),
        vec![TxnOp::Undo]
    );
    assert_eq!(
        parse_transaction(r#"{"ops":[{"redo":{}}]}"#).unwrap(),
        vec![TxnOp::Redo]
    );
    assert_eq!(TxnOp::Undo.target(), None);
    assert_eq!(TxnOp::Redo.shape_hex(), None);
    let mixed = format!(
        r#"{{"ops":[{{"undo":{{}}}},{{"set_shape_transform":{{"target":"{HEX}","flip_h":true}}}}]}}"#
    );
    assert_eq!(parse_transaction(&mixed).unwrap_err().code(), 8);
    assert_eq!(
        parse_transaction(r#"{"ops":[{"redo":{}},{"undo":{}}]}"#)
            .unwrap_err()
            .code(),
        8
    );
    assert_eq!(
        parse_transaction(r#"{"ops":[{"undo":true}]}"#)
            .unwrap_err()
            .code(),
        1
    );

    assert_eq!(parse_undo_group(r#"{"ops":[]}"#).unwrap(), None);
    assert_eq!(
        parse_undo_group(r#"{"ops":[],"undo_group":null}"#).unwrap(),
        None
    );
    assert_eq!(
        parse_undo_group(r#"{"ops":[],"undo_group":"typing-7"}"#).unwrap(),
        Some("typing-7".to_string())
    );
    let long = "g".repeat(MAX_UNDO_GROUP_CHARS + 1);
    for bad in [
        r#"{"ops":[],"undo_group":5}"#.to_string(),
        r#"{"ops":[],"undo_group":""}"#.to_string(),
        format!(r#"{{"ops":[],"undo_group":"{long}"}}"#),
    ] {
        assert_eq!(parse_undo_group(&bad).unwrap_err().code(), 1, "{bad}");
    }
}

/// `reset_all` alone is fine; the refusal above is specifically about
/// sharing a transaction — asserted so that test cannot pass for the
/// wrong reason.
#[test]
fn reset_all_alone_is_accepted() {
    assert_eq!(
        parse_transaction(r#"{"ops":[{"reset_all":{}}]}"#)
            .unwrap()
            .len(),
        1
    );
}

/// Duplicate keys resolve last-wins, the same rule every other JSON
/// argument parser in this crate documents.
#[test]
fn duplicate_fields_resolve_to_the_last_occurrence() {
    let json = format!(
        r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"first","text":"last"}}}}]}}"#
    );
    match one_op(&json) {
        TxnOp::SetRunText { text, .. } => assert_eq!(text, "last"),
        other => panic!("wrong op: {other:?}"),
    }
}
