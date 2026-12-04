//! The style, order, structure, slide and decoration ops.

use super::*;

/// The five style/order ops parse their whole field sets.
#[test]
fn the_style_and_order_ops_parse_their_field_sets() {
    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"set_run_style":{{"target":"{HEX}:p1:r2","bold":true,"italic":false,"underline":true,"size_centipt":2400,"color_rgb":"ff8800"}}}}]}}"#
    ))
    .expect("a full set_run_style must parse");
    assert_eq!(
        ops,
        vec![TxnOp::SetRunStyle {
            target: format!("{HEX}:p1:r2"),
            shape_hex: HEX.to_string(),
            paragraph: 1,
            run: 2,
            edit: RunStyleEdit {
                color_rgb: Some((0xFF, 0x88, 0x00)),
                bold: Some(true),
                italic: Some(false),
                underline: Some(true),
                size_centipt: Some(2400),
                ..RunStyleEdit::default()
            },
        }]
    );

    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"set_paragraph_align":{{"target":"{HEX}:p0","align":"center"}}}}]}}"#
    ))
    .expect("set_paragraph_align must parse");
    assert_eq!(
        ops,
        vec![TxnOp::SetParagraphAlign {
            target: format!("{HEX}:p0"),
            shape_hex: HEX.to_string(),
            paragraph: 0,
            align: Some(AlignKind::Center),
        }]
    );

    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"set_shape_fill":{{"target":"{HEX}","fill":{{"solid":"00FF00"}}}}}}]}}"#
    ))
    .expect("a solid fill must parse");
    assert_eq!(
        ops,
        vec![TxnOp::SetShapeFill {
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
            fill: ShapeFillEdit::Solid {
                rgb_hex: "00FF00".to_string()
            },
        }]
    );

    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"reorder_shape_z":{{"target":"{HEX}","direction":"front"}}}}]}}"#
    ))
    .expect("reorder_shape_z must parse");
    assert_eq!(
        ops,
        vec![TxnOp::ReorderShapeZ {
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
            direction: ZOrderMove::ToFront,
        }]
    );

    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"duplicate_shape":{{"target":"{HEX}"}}}}]}}"#
    ))
    .expect("duplicate_shape must parse");
    assert_eq!(
        ops,
        vec![TxnOp::DuplicateShape {
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
            to_slide: None,
        }]
    );
}

/// 0.21: `split_run` names a run and a point strictly inside it.
#[test]
fn op_set_0_21_adds_split_run() {
    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"split_run":{{"target":"{HEX}:p1:r2","at":5}}}}]}}"#
    ))
    .expect("split_run parses");
    match &ops[0] {
        TxnOp::SplitRun {
            paragraph, run, at, ..
        } => assert_eq!((*paragraph, *run, *at), (1, 2, 5)),
        other => panic!("expected split_run, got {}", other.name()),
    }
    let err = parse_transaction(&format!(
        r#"{{"ops":[{{"split_run":{{"target":"{HEX}:p0:r0","at":0}}}}]}}"#
    ))
    .expect_err("a split at 0 is refused");
    assert_eq!(err.name(), "E_MUTATION_REJECTED", "{}", err.record());
    assert!(SUPPORTED_OPS.contains(&"split_run"));
}

/// The 0.20 additions: a line is a shape kind, and a duplicate can be
/// told which slide to land on. Both are additive -- every transaction
/// that parsed before parses to the value it did.
#[test]
fn op_set_0_20_adds_a_line_kind_and_a_duplicate_destination() {
    let ops = parse_transaction(
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"line","off_emu":{"x":5,"y":6},"ext_emu":{"cx":100,"cy":0}}}]}"#,
    )
    .expect("a flat line parses");
    let TxnOp::AddShape { spec, .. } = &ops[0] else {
        panic!("expected add_shape");
    };
    assert_eq!(spec.kind, NewShapeKind::Line);
    assert_eq!(spec.ext, (100, 0), "a horizontal line has no height");
    assert_eq!(spec.text, None);

    // No length at all, and text on a line, are both refused.
    for bad in [
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"line","off_emu":{"x":0,"y":0},"ext_emu":{"cx":0,"cy":0}}}]}"#,
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"line","off_emu":{"x":0,"y":0},"ext_emu":{"cx":9,"cy":9},"text":"x"}}]}"#,
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"line","off_emu":{"x":0,"y":0},"ext_emu":{"cx":-1,"cy":9}}}]}"#,
    ] {
        let err = parse_transaction(bad).expect_err("must be refused");
        assert_eq!(err.name(), "E_MUTATION_REJECTED", "{}", err.record());
    }
    // A zero extent is still refused for the kinds it always was.
    parse_transaction(
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":100,"cy":0}}}]}"#,
    )
    .expect_err("a flat rectangle is still nothing");

    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"duplicate_shape":{{"target":"{HEX}","slide":2}}}}]}}"#
    ))
    .expect("a destination parses");
    assert_eq!(
        ops,
        vec![TxnOp::DuplicateShape {
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
            to_slide: Some(2),
        }]
    );
    assert_eq!(ops[0].destination_slide_index(), Some(2));
    assert!(SUPPORTED_SHAPE_KINDS.contains(&"line"));
}

/// **`align: null` and an absent `align` are different things**, and
/// the grammar must keep them apart: `null` means "remove the
/// attribute, restore inheritance", while omitting the field is a
/// malformed op. Collapsing the two would make a typo silently perform
/// a deinherit.
#[test]
fn a_null_alignment_clears_it_while_an_absent_one_is_malformed() {
    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"set_paragraph_align":{{"target":"{HEX}:p0","align":null}}}}]}}"#
    ))
    .expect("an explicit null must parse");
    let TxnOp::SetParagraphAlign { align, .. } = &ops[0] else {
        panic!("expected SetParagraphAlign");
    };
    assert_eq!(
        *align, None,
        "null means clear, and reaches the engine as None"
    );

    let err = parse_transaction(&format!(
        r#"{{"ops":[{{"set_paragraph_align":{{"target":"{HEX}:p0"}}}}]}}"#
    ))
    .expect_err("an absent align must be refused, not treated as null");
    assert_eq!(err.code(), XnCode::InvalidArg.as_i32(), "{}", err.record());
}

/// `set_shape_fill` takes two differently-shaped values, and the string
/// one is not a colour.
#[test]
fn set_shape_fill_accepts_a_solid_object_or_the_none_string() {
    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"set_shape_fill":{{"target":"{HEX}","fill":"none"}}}}]}}"#
    ))
    .expect(r#""none" must parse"#);
    let TxnOp::SetShapeFill { fill, .. } = &ops[0] else {
        panic!("expected SetShapeFill");
    };
    assert!(matches!(fill, ShapeFillEdit::None));

    for bad in [
        format!(r#"{{"ops":[{{"set_shape_fill":{{"target":"{HEX}","fill":"transparent"}}}}]}}"#),
        format!(r#"{{"ops":[{{"set_shape_fill":{{"target":"{HEX}"}}}}]}}"#),
        format!(r#"{{"ops":[{{"set_shape_fill":{{"target":"{HEX}","fill":{{}}}}}}]}}"#),
    ] {
        assert!(parse_transaction(&bad).is_err(), "must be refused: {bad}");
    }
}

/// Colours are six bare hex digits. A `#` prefix is REFUSED rather than
/// stripped: two accepted spellings for one value leaves a caller
/// unsure which is canonical, and the write primitives accept only one.
#[test]
fn colours_are_six_bare_hex_digits_and_a_hash_prefix_is_refused() {
    for good in ["000000", "ffffff", "AbCdEf"] {
        let txn = format!(
            r#"{{"ops":[{{"set_run_style":{{"target":"{HEX}:p0:r0","color_rgb":"{good}"}}}}]}}"#
        );
        assert!(parse_transaction(&txn).is_ok(), "{good} must be accepted");
    }
    for bad in ["#ffffff", "fff", "ffffffff", "gggggg", ""] {
        let txn = format!(
            r#"{{"ops":[{{"set_run_style":{{"target":"{HEX}:p0:r0","color_rgb":"{bad}"}}}}]}}"#
        );
        let err = parse_transaction(&txn).expect_err("must be refused: {bad}");
        assert_eq!(
            err.code(),
            XnCode::MutationRejected.as_i32(),
            "{bad}: {}",
            err.record()
        );
    }
}

/// An all-absent `set_run_style` is a refusal, not a silent success —
/// the same rule `set_shape_transform` already applies.
#[test]
fn a_run_style_naming_no_field_is_refused() {
    let err = parse_transaction(&format!(
        r#"{{"ops":[{{"set_run_style":{{"target":"{HEX}:p0:r0"}}}}]}}"#
    ))
    .expect_err("an empty style edit must be refused");
    assert_eq!(err.code(), XnCode::MutationRejected.as_i32());
    assert!(err.message().contains("at least one"), "{}", err.message());
}

/// The paragraph target is this grammar's third form, and it is
/// distinct from both neighbours: a run target has one segment too
/// many, a bare shape id one too few.
#[test]
fn the_paragraph_target_form_is_distinct_from_shape_and_run_targets() {
    assert_eq!(
        parse_paragraph_target(&format!("{HEX}:p3")).expect("valid"),
        (HEX.to_string(), 3)
    );
    for bad in [
        format!("{HEX}:p0:r0"),
        HEX.to_string(),
        format!("{HEX}:r0"),
        format!("{HEX}:p+0"),
        format!("{HEX}:pX"),
    ] {
        assert!(
            parse_paragraph_target(&bad).is_err(),
            "{bad} must not parse as a paragraph target"
        );
    }
}

/// Unknown enum values list what *is* accepted, the same discovery
/// shape unknown op names and shape kinds already use.
#[test]
fn unknown_alignments_and_directions_list_the_accepted_values() {
    let err = parse_transaction(&format!(
        r#"{{"ops":[{{"set_paragraph_align":{{"target":"{HEX}:p0","align":"middle"}}}}]}}"#
    ))
    .expect_err("an unknown alignment must be refused");
    for name in SUPPORTED_ALIGNMENTS {
        assert!(err.record().contains(name), "{}", err.record());
    }

    let err = parse_transaction(&format!(
        r#"{{"ops":[{{"reorder_shape_z":{{"target":"{HEX}","direction":"up"}}}}]}}"#
    ))
    .expect_err("an unknown direction must be refused");
    for name in SUPPORTED_Z_DIRECTIONS {
        assert!(err.record().contains(name), "{}", err.record());
    }
}

/// The six text-structure / line / hyperlink ops parse their field
/// sets, across all three target forms.
#[test]
fn the_structure_ops_parse_across_all_three_target_forms() {
    // Shape target + index, because the paragraph does not exist yet.
    assert_eq!(
        parse_transaction(&format!(
            r#"{{"ops":[{{"insert_paragraph":{{"target":"{HEX}","at":2,"text":"hi"}}}}]}}"#
        ))
        .expect("insert_paragraph"),
        vec![TxnOp::InsertParagraph {
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
            at: 2,
            text: "hi".to_string(),
        }]
    );
    // Paragraph target, because it does.
    assert_eq!(
        parse_transaction(&format!(
            r#"{{"ops":[{{"delete_paragraph":{{"target":"{HEX}:p3"}}}}]}}"#
        ))
        .expect("delete_paragraph"),
        vec![TxnOp::DeleteParagraph {
            target: format!("{HEX}:p3"),
            shape_hex: HEX.to_string(),
            paragraph: 3,
        }]
    );
    // Paragraph target + index, one level down from insert_paragraph.
    assert_eq!(
        parse_transaction(&format!(
            r#"{{"ops":[{{"insert_run":{{"target":"{HEX}:p1","at":0,"text":"x"}}}}]}}"#
        ))
        .expect("insert_run"),
        vec![TxnOp::InsertRun {
            target: format!("{HEX}:p1"),
            shape_hex: HEX.to_string(),
            paragraph: 1,
            at: 0,
            text: "x".to_string(),
        }]
    );
    // Run target.
    assert_eq!(
        parse_transaction(&format!(
            r#"{{"ops":[{{"delete_run":{{"target":"{HEX}:p1:r4"}}}}]}}"#
        ))
        .expect("delete_run"),
        vec![TxnOp::DeleteRun {
            target: format!("{HEX}:p1:r4"),
            shape_hex: HEX.to_string(),
            paragraph: 1,
            run: 4,
        }]
    );
    assert_eq!(
        parse_transaction(&format!(
            r#"{{"ops":[{{"set_shape_line":{{"target":"{HEX}","color_rgb":"0033CC","width_emu":38100}}}}]}}"#
        ))
        .expect("set_shape_line"),
        vec![TxnOp::SetShapeLine {
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
            line: ShapeLineEdit {
                rgb_hex: Some("0033CC".to_string()),
                width_emu: Some(38100),
                // Spelled out rather than `..default()`: this is the
                // additivity pin, and it asserts that the four style
                // fields a later batch added stay untouched by the
                // original op.
                cap: None,
                dash: None,
                join: None,
                head_end: None,
                tail_end: None,
            },
        }]
    );
    assert_eq!(
        parse_transaction(&format!(
            r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{HEX}:p0:r0","url":"https://example.com"}}}}]}}"#
        ))
        .expect("set_run_hyperlink"),
        vec![TxnOp::SetRunHyperlink {
            target: format!("{HEX}:p0:r0"),
            shape_hex: HEX.to_string(),
            paragraph: 0,
            run: 0,
            url: Some("https://example.com".to_string()),
        }]
    );
}

/// **The op-to-target-form mapping is not interchangeable**, and this
/// is what stops a caller silently addressing the wrong thing: an op
/// that names an existing node takes that node's target, and an op that
/// creates one takes its parent's plus an index.
#[test]
fn each_structure_op_accepts_only_its_own_target_form() {
    let shape = HEX.to_string();
    let para = format!("{HEX}:p0");
    let run = format!("{HEX}:p0:r0");

    // Each row: op, the ONE target form it accepts, and the two it must not.
    let cases: [(&str, &str, [&str; 2]); 4] = [
        ("delete_paragraph", &para, [&shape, &run]),
        ("delete_run", &run, [&shape, &para]),
        ("insert_paragraph", &shape, [&para, &run]),
        ("insert_run", &para, [&shape, &run]),
    ];
    for (op, good, bad_forms) in cases {
        let extra = if op.starts_with("insert") {
            r#","at":0,"text":"t""#
        } else {
            ""
        };
        let ok = format!(r#"{{"ops":[{{"{op}":{{"target":"{good}"{extra}}}}}]}}"#);
        if let Err(e) = parse_transaction(&ok) {
            panic!("{op} must accept {good}: {}", e.record());
        }
        for bad in bad_forms {
            let txn = format!(r#"{{"ops":[{{"{op}":{{"target":"{bad}"{extra}}}}}]}}"#);
            assert!(
                parse_transaction(&txn).is_err(),
                "{op} must not accept the target form {bad}"
            );
        }
    }
}

/// `url: null` removes, an absent `url` is malformed, and an empty
/// string is rejected as a value — three distinct outcomes that a
/// laxer grammar would collapse into one.
#[test]
fn a_hyperlink_url_distinguishes_null_absent_and_empty() {
    let ops = parse_transaction(&format!(
        r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{HEX}:p0:r0","url":null}}}}]}}"#
    ))
    .expect("null must parse as a removal");
    let TxnOp::SetRunHyperlink { url, .. } = &ops[0] else {
        panic!("expected SetRunHyperlink");
    };
    assert_eq!(*url, None);

    let absent = parse_transaction(&format!(
        r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{HEX}:p0:r0"}}}}]}}"#
    ))
    .expect_err("an absent url must be malformed");
    assert_eq!(absent.code(), XnCode::InvalidArg.as_i32());

    let empty = parse_transaction(&format!(
        r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{HEX}:p0:r0","url":""}}}}]}}"#
    ))
    .expect_err("an empty url must be rejected as a value");
    assert_eq!(empty.code(), XnCode::MutationRejected.as_i32());
    assert!(empty.message().contains("use null"), "{}", empty.message());
}

/// `set_shape_line` refuses an empty edit and a negative width, the
/// same value discipline every other optional-fielded op follows.
#[test]
fn set_shape_line_refuses_an_empty_edit_and_a_negative_width() {
    let empty = parse_transaction(&format!(
        r#"{{"ops":[{{"set_shape_line":{{"target":"{HEX}"}}}}]}}"#
    ))
    .expect_err("an edit naming nothing must be refused");
    assert_eq!(empty.code(), XnCode::MutationRejected.as_i32());

    let negative = parse_transaction(&format!(
        r#"{{"ops":[{{"set_shape_line":{{"target":"{HEX}","width_emu":-1}}}}]}}"#
    ))
    .expect_err("a negative width must be refused");
    assert_eq!(negative.code(), XnCode::MutationRejected.as_i32());
}

/// An insert index is an ordinal: negative is a caller mistake with its
/// own message, not a conversion failure reported later.
#[test]
fn a_negative_insert_index_is_refused_as_an_index() {
    for txn in [
        format!(r#"{{"ops":[{{"insert_paragraph":{{"target":"{HEX}","at":-1,"text":"x"}}}}]}}"#),
        format!(r#"{{"ops":[{{"insert_run":{{"target":"{HEX}:p0","at":-1,"text":"x"}}}}]}}"#),
    ] {
        let err = parse_transaction(&txn).expect_err("must be refused");
        assert_eq!(err.code(), XnCode::InvalidArg.as_i32(), "{}", err.record());
        assert!(
            err.message().contains("0-based index"),
            "the message must say what was wrong: {}",
            err.message()
        );
    }
}

/// The seven slide/group/bullet/shadow ops parse their field sets.
#[test]
fn the_slide_group_and_decoration_ops_parse() {
    assert_eq!(
        parse_transaction(r#"{"ops":[{"add_slide":{}}]}"#).expect("add_slide"),
        vec![TxnOp::AddSlide(NewSlide::default())]
    );
    assert_eq!(
        parse_transaction(r#"{"ops":[{"add_title":{"slide":2,"text":"Agenda"}}]}"#)
            .expect("add_title"),
        vec![TxnOp::AddTitle {
            slide: 2,
            text: "Agenda".to_string()
        }]
    );
    assert_eq!(
        parse_transaction(
            r#"{"ops":[{"set_slide_background":{"slide":0,"fill":{"solid":"102030"}}}]}"#
        )
        .expect("set_slide_background"),
        vec![TxnOp::SetSlideBackground {
            slide: 0,
            fill: SlideBackgroundEdit::Solid {
                rgb_hex: "102030".to_string()
            },
        }]
    );
    let other = "fedcba9876543210fedcba9876543210";
    assert_eq!(
        parse_transaction(&format!(
            r#"{{"ops":[{{"group_shapes":{{"targets":["{HEX}","{other}"]}}}}]}}"#
        ))
        .expect("group_shapes"),
        vec![TxnOp::GroupShapes {
            targets: vec![HEX.to_string(), other.to_string()]
        }]
    );
    assert_eq!(
        parse_transaction(&format!(
            r#"{{"ops":[{{"set_paragraph_bullet":{{"target":"{HEX}:p0","bullet":{{"char":"\u2022"}}}}}}]}}"#
        ))
        .expect("a glyph bullet"),
        vec![TxnOp::SetParagraphBullet {
            target: format!("{HEX}:p0"),
            shape_hex: HEX.to_string(),
            paragraph: 0,
            bullet: ParagraphBulletEdit::Char { ch: '\u{2022}' },
        }]
    );
    assert_eq!(
        parse_transaction(&format!(
            r#"{{"ops":[{{"set_shape_shadow":{{"target":"{HEX}","shadow":{{"color_rgb":"000000","alpha_pct1000":40000,"blur_emu":38100,"dist_emu":25400,"direction_60kdeg":2700000}}}}}}]}}"#
        ))
        .expect("a shadow"),
        vec![TxnOp::SetShapeShadow {
            target: HEX.to_string(),
            shape_hex: HEX.to_string(),
            shadow: Some(ShapeShadowEdit {
                rgb_hex: "000000".to_string(),
                alpha_pct1000: 40_000,
                blur_emu: 38_100,
                dist_emu: 25_400,
                direction_60kdeg: 2_700_000,
            }),
        }]
    );
}

/// `group_shapes`'s count and distinctness rules are properties of the
/// REQUEST, so they are refused before the document is consulted.
#[test]
fn group_shapes_refuses_fewer_than_two_and_repeated_targets() {
    let one = format!(r#"{{"ops":[{{"group_shapes":{{"targets":["{HEX}"]}}}}]}}"#);
    let err = parse_transaction(&one).expect_err("one member is not a group");
    assert_eq!(
        err.code(),
        XnCode::MutationRejected.as_i32(),
        "{}",
        err.record()
    );

    let twice = format!(r#"{{"ops":[{{"group_shapes":{{"targets":["{HEX}","{HEX}"]}}}}]}}"#);
    let err = parse_transaction(&twice).expect_err("the same shape twice");
    assert_eq!(
        err.code(),
        XnCode::MutationRejected.as_i32(),
        "{}",
        err.record()
    );
    assert!(err.message().contains("twice"), "{}", err.message());

    let empty = r#"{"ops":[{"group_shapes":{"targets":[]}}]}"#;
    assert!(
        parse_transaction(empty).is_err(),
        "an empty list is not a group"
    );
}

/// A bullet glyph is exactly one Unicode scalar value. A combining
/// sequence is refused rather than silently truncated to its first
/// scalar, which would write a different glyph than the one asked for.
#[test]
fn a_multi_scalar_bullet_glyph_is_refused_not_truncated() {
    let txn = format!(
        r#"{{"ops":[{{"set_paragraph_bullet":{{"target":"{HEX}:p0","bullet":{{"char":"e\u0301"}}}}}}]}}"#
    );
    let err = parse_transaction(&txn).expect_err("two scalars must be refused");
    assert_eq!(
        err.code(),
        XnCode::MutationRejected.as_i32(),
        "{}",
        err.record()
    );
}

/// `add_slide` takes no fields but must still be an object — the same
/// rule `reset_all` follows, because `{"add_slide":true}` is a typo.
#[test]
fn add_slide_must_still_be_an_object() {
    assert!(parse_transaction(r#"{"ops":[{"add_slide":true}]}"#).is_err());
    assert!(parse_transaction(r#"{"ops":[{"add_slide":{}}]}"#).is_ok());
}
