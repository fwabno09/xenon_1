//! The op set: its names and order, the original three, and the shape
//! lifecycle ops.

use super::*;

/// DM-REQ-17's own three ops, unchanged and still in the spec's listing
/// order, at the head of the set — plus whatever the sanctioned
/// additive growth has appended since.
///
/// **This test fired when `add_shape`/`delete_shape` landed, and that
/// was the point.** It was written as a flat equality against three
/// names to make any change to the op set a deliberate, visible act
/// rather than a silent one. What it must keep protecting is not the
/// number three — DM-REQ-17 explicitly provides for growth — but the
/// two things growth must not disturb: the original three are still
/// there, still spelled the same, still in the spec's own order, and
/// every addition is accounted for by name here.
#[test]
fn supported_ops_keeps_dm_req_17s_own_three_at_its_head_in_order() {
    assert_eq!(
        &SUPPORTED_OPS[..3],
        &["set_run_text", "set_shape_transform", "reset_all"],
        "DM-REQ-17's frozen three must stay exactly as the spec lists them"
    );
    assert_eq!(
        &SUPPORTED_OPS[3..],
        &[
            "add_shape",
            "delete_shape",
            "set_run_style",
            "set_paragraph_align",
            "set_shape_fill",
            "reorder_shape_z",
            "duplicate_shape",
            "set_shape_line",
            "insert_paragraph",
            "delete_paragraph",
            "insert_run",
            "delete_run",
            "set_run_hyperlink",
            "set_paragraph_bullet",
            "set_shape_shadow",
            "group_shapes",
            "ungroup_shapes",
            "set_slide_background",
            "add_title",
            "add_slide",
            "set_run_strike",
            "set_run_caps",
            "set_run_spacing",
            "set_run_baseline",
            "set_paragraph_level",
            "set_paragraph_indent",
            "set_paragraph_direction",
            "set_shape_text_anchor",
            "set_shape_text_wrap",
            "set_shape_text_inset",
            "set_run_font",
            "set_run_highlight",
            "delete_slide",
            "reorder_slide",
            "duplicate_slide",
            "set_shape_gradient",
            "set_shape_picture_fill",
            "set_paragraph_line_spacing",
            "set_paragraph_space_before",
            "set_paragraph_space_after",
            "set_shape_text_vertical",
            "set_shape_autofit",
            "set_run_underline",
            "set_paragraph_bullet_size",
            "set_paragraph_bullet_color",
            "set_paragraph_bullet_font",
            "set_shape_text_columns",
            "set_shape_text_anchor_center",
            "set_shape_line_dash",
            "set_shape_line_cap",
            "set_shape_line_join",
            "set_shape_line_arrows",
            "set_run_language",
            "set_shape_geometry",
            "set_shape_adjust",
            "set_shape_name",
            "set_shape_alt_text",
            "set_shape_soft_edge",
            "set_slide_size",
            "set_theme",
            "set_slide_hidden",
            "set_slide_name",
            "set_shape_hidden",
            "set_shape_fill_alpha",
            "set_shape_line_alpha",
            "set_slide_transition",
            "set_slide_advance",
            "set_slide_notes",
            "align_shapes",
            "distribute_shapes",
            // 0.21: what formatting part of a run is made of.
            "split_run",
            // 0.24: the crop tool.
            "set_picture_crop",
            // 0.25: steps back and forward.
            "undo",
            "redo",
            // 0.26: a picture from a file.
            "add_picture",
            // 0.28: tables.
            "add_table",
            "set_table_cell_text",
            "insert_table_row",
            "delete_table_row",
            "insert_table_column",
            "delete_table_column",
            "set_table_column_width",
            "set_table_row_height",
        ],
        "every addition beyond the frozen three is named here deliberately; \
             see OP_SET_VERSION for the obligations adding one carries"
    );
}

/// **The additivity pin.** DM-REQ-17 permits the op set to grow
/// "additively"; this is what stops that word being a claim rather than
/// a property.
///
/// Every transaction a three-op caller could write must still parse to
/// exactly the same `TxnOp` it did before `add_shape`/`delete_shape`
/// existed. The expected values here are written out literally rather
/// than round-tripped, so a change to the *parser* cannot make this
/// test agree with itself.
#[test]
fn the_original_three_ops_parse_exactly_as_before() {
    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p2:r7","text":"unchanged"}}}}]}}"#
    ))
    .expect("set_run_text must still parse");
    assert_eq!(
        ops,
        vec![TxnOp::SetRunText {
            target: format!("{HEX}:p2:r7"),
            shape_hex: HEX.to_string(),
            paragraph: 2,
            run: 7,
            text: "unchanged".to_string(),
        }]
    );

    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","off_emu":{{"x":1,"y":-2}}}}}}]}}"#
    ))
    .expect("set_shape_transform must still parse");
    assert_eq!(
        ops,
        vec![TxnOp::SetShapeTransform {
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
            edit: ShapeTransformEdit {
                off: Some((1, -2)),
                ..ShapeTransformEdit::default()
            },
        }]
    );

    let ops =
        parse_transaction(r#"{"ops":[{"reset_all":{}}]}"#).expect("reset_all must still parse");
    assert_eq!(ops, vec![TxnOp::ResetAll]);

    // And the op-set version says growth happened, so a reader of the
    // constant and a reader of this test cannot disagree.
    assert_eq!(OP_SET_VERSION, "0.28");
    assert_eq!(
        &SUPPORTED_OPS[..3],
        &["set_run_text", "set_shape_transform", "reset_all"]
    );
}

/// The five ops of the 0.18 growth parse to exactly the values the
/// engine needs -- an effect's defaults filled in, each op leaving
/// the other half of `TransitionWrite` empty so the primitive keeps
/// what the slide has.
#[test]
fn the_visibility_transparency_and_transition_ops_parse() {
    let one = |json: &str| {
        let mut ops = parse_transaction(&format!(r#"{{"ops":[{json}]}}"#))
            .unwrap_or_else(|e| panic!("{json}: {e}"));
        assert_eq!(ops.len(), 1);
        ops.remove(0)
    };

    assert_eq!(
        one(&format!(
            r#"{{"set_shape_hidden":{{"target":"{HEX}","hidden":true}}}}"#
        )),
        TxnOp::SetShapeIdentity {
            op: IdentityOp::Hidden,
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
            edit: IdentityWrite {
                hidden: Some(true),
                ..IdentityWrite::default()
            },
        }
    );
    assert_eq!(
        one(&format!(
            r#"{{"set_shape_line_alpha":{{"target":"{HEX}","alpha_pct1000":0}}}}"#
        )),
        TxnOp::SetShapeAlpha {
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
            which: AlphaTarget::Line,
            alpha_pct1000: 0,
        }
    );
    assert_eq!(
        one(r#"{"set_slide_transition":{"slide":2,"effect":"push"}}"#),
        TxnOp::SetSlideTransition {
            op: TransitionOp::Effect,
            slide: 2,
            edit: TransitionWrite {
                effect: Some(TransitionEffect::Push {
                    toward: TransitionSide::Left,
                }),
                ..TransitionWrite::default()
            },
        },
        "a push with no direction travels left, ECMA's default"
    );
    assert_eq!(
        one(
            r#"{"set_slide_transition":{"slide":0,"effect":"split","direction":"vertical_in","speed":"medium"}}"#
        ),
        TxnOp::SetSlideTransition {
            op: TransitionOp::Effect,
            slide: 0,
            edit: TransitionWrite {
                effect: Some(TransitionEffect::Split {
                    vertical: true,
                    inward: true,
                }),
                speed: Some(TransitionSpeed::Medium),
                ..TransitionWrite::default()
            },
        }
    );
    assert_eq!(
        one(r#"{"set_slide_advance":{"slide":1,"after_ms":null}}"#),
        TxnOp::SetSlideTransition {
            op: TransitionOp::Advance,
            slide: 1,
            edit: TransitionWrite {
                advance_after_ms: Some(None),
                ..TransitionWrite::default()
            },
        },
        "null is a request to stop the timer, not an absent field"
    );
}

/// The 0.19 ops: notes, and the two arrange ops with their defaults
/// for `relative_to` (one target aligns to the slide; fewer than three
/// distribute across it).
#[test]
fn the_notes_and_arrange_ops_parse() {
    let one = |json: &str| {
        let mut ops = parse_transaction(&format!(r#"{{"ops":[{json}]}}"#))
            .unwrap_or_else(|e| panic!("{json}: {e}"));
        ops.remove(0)
    };
    assert_eq!(
        one(r#"{"set_slide_notes":{"slide":2,"text":""}}"#),
        TxnOp::SetSlideNotes {
            slide: 2,
            text: String::new()
        }
    );
    let other = "f".repeat(32);
    assert_eq!(
        one(&format!(
            r#"{{"align_shapes":{{"targets":["{HEX}"],"align":"middle"}}}}"#
        )),
        TxnOp::ArrangeShapes {
            op: ArrangeOp::Align(AlignEdge::Middle),
            targets: vec![HEX.to_string()],
            to_slide: true,
        }
    );
    assert_eq!(
        one(&format!(
            r#"{{"align_shapes":{{"targets":["{HEX}","{other}"],"align":"left"}}}}"#
        )),
        TxnOp::ArrangeShapes {
            op: ArrangeOp::Align(AlignEdge::Left),
            targets: vec![HEX.to_string(), other.clone()],
            to_slide: false,
        }
    );
    assert_eq!(
        one(&format!(
            r#"{{"distribute_shapes":{{"targets":["{HEX}","{other}"],"direction":"vertical"}}}}"#
        )),
        TxnOp::ArrangeShapes {
            op: ArrangeOp::Distribute { vertical: true },
            targets: vec![HEX.to_string(), other],
            to_slide: true,
        }
    );
    assert!(
        parse_transaction(&format!(
            r#"{{"ops":[{{"align_shapes":{{"targets":["{HEX}","{HEX}"],"align":"left"}}}}]}}"#
        ))
        .is_err(),
        "a shape named twice"
    );
}

/// `add_shape` parses every field, including the two optional ones, and
/// `None` text stays `None` — it is a different document from `Some("")`
/// (no `p:txBody` at all versus a deliberately empty run).
#[test]
fn add_shape_parses_its_whole_field_set() {
    let ops = parse_transaction(
        r#"{"ops":[{"add_shape":{"slide":3,"kind":"ellipse","off_emu":{"x":10,"y":-20},"ext_emu":{"cx":30,"cy":40},"text":"hi","name":"Blob"}}]}"#,
    )
    .expect("a full add_shape must parse");
    assert_eq!(
        ops,
        vec![TxnOp::AddShape {
            slide: 3,
            spec: NewShapeSpec {
                kind: NewShapeKind::Ellipse,
                off: (10, -20),
                ext: (30, 40),
                text: Some("hi".to_string()),
                name: Some("Blob".to_string()),
            },
        }]
    );

    let ops = parse_transaction(
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
    )
    .expect("the optional fields must really be optional");
    let TxnOp::AddShape { spec, .. } = &ops[0] else {
        panic!("expected an AddShape, got {:?}", ops[0]);
    };
    assert_eq!(spec.text, None, "absent text is None, never Some(\"\")");
    assert_eq!(spec.name, None);

    let ops = parse_transaction(
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1},"text":""}}]}"#,
    )
    .expect("an explicitly empty text is legal");
    let TxnOp::AddShape { spec, .. } = &ops[0] else {
        panic!("expected an AddShape");
    };
    assert_eq!(
        spec.text,
        Some(String::new()),
        "an explicit empty string must not collapse to None"
    );
}

/// `add_shape`'s own refusals, each with the split DM-REQ-17 draws:
/// shape/type problems are `E_INVALID_ARG`, value-range violations are
/// `E_MUTATION_REJECTED`.
#[test]
fn add_shape_refuses_bad_kinds_extents_and_missing_geometry() {
    let invalid_arg = [
        // unknown kind
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"triangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
        // no slide
        r#"{"ops":[{"add_shape":{"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
        // negative slide index
        r#"{"ops":[{"add_shape":{"slide":-1,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
        // geometry is required on a creation, unlike on an edit
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","ext_emu":{"cx":1,"cy":1}}}]}"#,
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0}}}]}"#,
        // a pair missing a member
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
    ];
    for txn in invalid_arg {
        let err = parse_transaction(txn).expect_err("must be refused: {txn}");
        assert_eq!(
            err.code(),
            XnCode::InvalidArg.as_i32(),
            "{txn} should be E_INVALID_ARG, got {}",
            err.record()
        );
    }

    let rejected = [
        // DM-REQ-17's extent rule is 0 < c, so zero is out
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":0,"cy":1}}}]}"#,
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":-5}}}]}"#,
        // and 2^40 is the ceiling
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1099511627777,"cy":1}}}]}"#,
    ];
    for txn in rejected {
        let err = parse_transaction(txn).expect_err("must be refused");
        assert_eq!(
            err.code(),
            XnCode::MutationRejected.as_i32(),
            "{txn} should be E_MUTATION_REJECTED, got {}",
            err.record()
        );
    }
}

/// An error inside `add_shape` must name `add_shape`, not the op whose
/// parser happens to share the helper.
#[test]
fn a_field_error_names_the_op_it_actually_came_from() {
    let err = parse_transaction(
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":"nope","y":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
    )
    .expect_err("a non-integer coordinate must be refused");
    // The MESSAGE, not the whole record: every refusal's `details` names
    // the full supported-op list, so a record-wide search for another
    // op's name always hits and would prove nothing.
    let message = err.message().to_string();
    assert!(
        message.contains("add_shape.off_emu.x"),
        "the message must name the op AND the field: {message}"
    );
    assert!(
        !message.contains("set_shape_transform"),
        "the message must not blame a different op: {message}"
    );
}

/// `delete_shape` takes the same bare-hex target `set_shape_transform`
/// does, and rejects the composite run form for the same reason.
#[test]
fn delete_shape_takes_a_bare_shape_target_only() {
    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"delete_shape":{{"target":"{HEX}"}}}}]}}"#
    ))
    .expect("a bare shape target must parse");
    assert_eq!(
        ops,
        vec![TxnOp::DeleteShape {
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
        }]
    );

    for bad in [
        format!(r#"{{"ops":[{{"delete_shape":{{"target":"{HEX}:p0:r0"}}}}]}}"#),
        r#"{"ops":[{"delete_shape":{"target":"not-a-hex"}}]}"#.to_string(),
        r#"{"ops":[{"delete_shape":{}}]}"#.to_string(),
    ] {
        let err = parse_transaction(&bad).expect_err("must be refused");
        assert_eq!(
            err.code(),
            XnCode::InvalidArg.as_i32(),
            "{bad}: {}",
            err.record()
        );
    }
}

/// An unknown op name still lists what *is* accepted — now five names,
/// so the discovery surface grew with the op set rather than going
/// stale.
#[test]
fn an_unknown_op_lists_the_whole_current_op_set() {
    let err = parse_transaction(r#"{"ops":[{"teleport_shape":{}}]}"#)
        .expect_err("an unknown op must be refused");
    let record = err.record();
    for op in SUPPORTED_OPS {
        assert!(
            record.contains(op),
            "the refusal must name {op} as available: {record}"
        );
    }
    // And the version of the set that answered, so a caller comparing
    // two deployments can tell which list is newer.
    assert!(
        record.contains(&format!(r#""op_set_version":"{OP_SET_VERSION}""#)),
        "the refusal must say which op-set revision answered: {record}"
    );
}

/// `add_slide`'s two optional fields (op set 0.27): a kind of slide, by
/// one of five names, and the slide the new one is to match.
#[test]
fn add_slide_takes_a_kind_of_slide_and_a_slide_to_match() {
    use xenon_model::edit::SlideLayoutKind;
    // The names the parser takes are the kinds the model knows, in the
    // model's own order: the list a refusal shows cannot come apart from
    // what is accepted.
    let names: Vec<&str> = SlideLayoutKind::ALL.iter().map(|k| k.name()).collect();
    assert_eq!(names, SUPPORTED_SLIDE_LAYOUTS);

    for (name, kind) in SUPPORTED_SLIDE_LAYOUTS.iter().zip(SlideLayoutKind::ALL) {
        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"add_slide":{{"layout":"{name}","near":4}}}}]}}"#
        ))
        .expect(name);
        let asked = NewSlide {
            layout: Some(kind),
            near: Some(4),
        };
        assert_eq!(ops, vec![TxnOp::AddSlide(asked)], "{name}");
    }
    // A kind with no slide named: the engine matches the last slide.
    let ops = parse_transaction(r#"{"ops":[{"add_slide":{"layout":"blank"}}]}"#).expect("alone");
    let asked = NewSlide {
        layout: Some(SlideLayoutKind::Blank),
        near: None,
    };
    assert_eq!(ops, vec![TxnOp::AddSlide(asked)]);

    for (body, says) in [
        // A layout's display name is not a kind: decks name their layouts
        // as they please.
        (r#"{"layout":"Title Slide"}"#, "supported_layouts"),
        (r#"{"layout":7}"#, "layout"),
        (r#"{"near":0}"#, "means nothing without"),
        (r#"{"layout":"title","near":-1}"#, "0-based"),
        (r#"{"layout":"title","near":"2"}"#, "near"),
    ] {
        let refused =
            parse_transaction(&format!(r#"{{"ops":[{{"add_slide":{body}}}]}}"#)).expect_err(body);
        assert!(
            refused.record().contains(says),
            "{body}: {}",
            refused.record()
        );
    }
}
