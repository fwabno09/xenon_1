//! Soft edges and shadows, adjustment guides, identity and geometry.

use super::*;

/// **A soft edge and a shadow share one element and survive each
/// other.**
///
/// `a:effectLst` holds both, and until this batch the shadow op
/// rebuilt the whole element from its own payload -- so writing a
/// shadow onto a shape that had any other effect deleted it. The
/// two ops are sent in both orders here, because "the new one
/// preserves the old" and "the old one preserves the new" are
/// different claims and the bug was in the second direction.
#[test]
fn a_soft_edge_and_a_shadow_survive_each_other() {
    let shape = "5329802510274a490de252469825e827";
    for (first, second, order) in [
        (
            format!(r#"{{"set_shape_soft_edge":{{"target":"{shape}","radius_emu":76200}}}}"#),
            format!(
                r#"{{"set_shape_shadow":{{"target":"{shape}","shadow":{{"color_rgb":"000000","alpha_pct1000":40000,"blur_emu":50800,"dist_emu":38100,"direction_60kdeg":2700000}}}}}}"#
            ),
            "soft edge then shadow",
        ),
        (
            format!(
                r#"{{"set_shape_shadow":{{"target":"{shape}","shadow":{{"color_rgb":"000000","alpha_pct1000":40000,"blur_emu":50800,"dist_emu":38100,"direction_60kdeg":2700000}}}}}}"#
            ),
            format!(r#"{{"set_shape_soft_edge":{{"target":"{shape}","radius_emu":76200}}}}"#),
            "shadow then soft edge",
        ),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        for op in [&first, &second] {
            engine
                .apply_transaction(&format!(r#"{{"ops":[{op}]}}"#))
                .unwrap_or_else(|e| panic!("{order}: {op} must apply: {e}"));
        }
        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(
            xml.contains(r#"<a:softEdge rad="76200"/>"#),
            "{order}: the soft edge is missing:\n{xml}"
        );
        assert!(
            xml.contains("<a:outerShdw"),
            "{order}: the shadow is missing:\n{xml}"
        );
        // CT_EffectList's sequence puts outerShdw before softEdge,
        // whichever order the caller asked in.
        let shdw = xml.find("<a:outerShdw").expect("a:outerShdw");
        let soft = xml.find("<a:softEdge").expect("a:softEdge");
        assert!(
            shdw < soft,
            "{order}: a:outerShdw must precede a:softEdge:\n{xml}"
        );
        assert_eq!(
            xml.matches("<a:effectLst").count(),
            1,
            "{order}: one effect list:\n{xml}"
        );
    }
}

/// `null` removes the effect, and removing the last one removes the
/// element rather than leaving an empty `<a:effectLst/>`.
#[test]
fn a_null_radius_removes_the_soft_edge_and_the_empty_list_with_it() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_soft_edge":{{"target":"{shape}","radius_emu":76200}}}}]}}"#
        ))
        .expect("set it");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    assert!(part_text(&bytes, "/ppt/slides/slide1.xml").contains("<a:softEdge"));

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_soft_edge":{{"target":"{shape}","radius_emu":null}}}}]}}"#
        ))
        .expect("clearing it is a real request");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(!xml.contains("<a:softEdge"), "{xml}");
    assert!(
        !xml.contains("<a:effectLst"),
        "the last effect went, so the list should have gone with it:\n{xml}"
    );
}

/// The field is required but nullable, and the radius is bounded by
/// the format rather than by this engine.
#[test]
fn the_soft_edge_op_refuses_a_missing_field_and_a_negative_radius() {
    let shape = "5329802510274a490de252469825e827";
    for (txn, why) in [
        (
            format!(r#"{{"ops":[{{"set_shape_soft_edge":{{"target":"{shape}"}}}}]}}"#),
            "no radius_emu at all (null is how you remove it)",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_soft_edge":{{"target":"{shape}","radius_emu":-1}}}}]}}"#
            ),
            "a negative radius -- a:softEdge@rad is ST_PositiveCoordinate",
        ),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        assert!(
            engine.apply_transaction(&txn).is_err(),
            "{why} must be refused"
        );
    }
}

/// **The adjust-guide table covers every guide the renderer reads.**
///
/// `xenon_model::edit::preset_adjust_guides` is what the FORMAT
/// defines, asked of PowerPoint (see that function's own doc
/// comment). `shape_kind` is what this RENDERER honours, which is a
/// subset: `triangle` has an `adj` the renderer ignores. Containment
/// is therefore the invariant worth pinning, and it is the one that
/// matters -- a guide the renderer reads but the table omits would
/// be a real, working handle that `set_shape_adjust` refuses.
///
/// The model crate sits below this one and cannot see `shape_kind`,
/// so here is the only place the two can be compared at all.
#[test]
fn the_adjust_guide_table_covers_what_the_renderer_reads() {
    use crate::shape_kind::preset_name_kind;
    let mut honoured = 0usize;
    let with = |guide: &str| format!(r#"<a:gd name="{guide}" fmla="val 31234"/>"#);
    for preset in crate::transaction::SUPPORTED_GEOMETRIES {
        let Some(defined) = xenon_model::edit::preset_adjust_guides(preset) else {
            panic!("{preset} is offered by set_shape_geometry but unknown to the guide table");
        };
        let bare = preset_name_kind(preset, "");
        for guide in ["adj", "adj1", "adj2", "adj3"] {
            if preset_name_kind(preset, &with(guide)) != bare {
                honoured += 1;
                assert!(
                    defined.contains(&guide),
                    "{preset}/{guide} changes what the renderer draws, but the \
                         guide table does not list it -- set_shape_adjust would \
                         refuse a handle that works"
                );
            }
        }
    }
    // Containment is vacuous if the renderer honours nothing. It
    // honours eight guides across six presets today.
    assert!(
        honoured >= 8,
        "only {honoured} guides reached the renderer; this test is not \
             exercising what it claims to"
    );
}

/// The handle moves, and the guides it was not asked about survive.
#[test]
fn an_adjust_writes_one_guide_and_keeps_the_others() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    let txn = format!(
        r#"{{"ops":[
                {{"set_shape_geometry":{{"target":"{shape}","preset":"snip2SameRect"}}}},
                {{"set_shape_adjust":{{"target":"{shape}","adj1":40000}}}},
                {{"set_shape_adjust":{{"target":"{shape}","adj2":12345}}}}
            ]}}"#
    );
    engine
        .apply_transaction(&txn)
        .expect("all three must apply");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    // The second adjust did not erase the first: separate ops, one
    // `a:avLst`, and only the named guide is rewritten.
    assert!(
        xml.contains(r#"<a:gd name="adj1" fmla="val 40000"/>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<a:gd name="adj2" fmla="val 12345"/>"#),
        "{xml}"
    );
    assert_eq!(xml.matches("<a:avLst").count(), 1, "one guide list:\n{xml}");
    // And the geometry itself is untouched by an adjust.
    assert!(
        xml.contains(r#"<a:prstGeom prst="snip2SameRect">"#),
        "{xml}"
    );
}

/// A guide the shape's own preset does not define is refused.
///
/// Written, it would be an `a:gd` no consumer reads, and the op
/// would be reporting a success nothing acts on -- the failure mode
/// several ops in this engine genuinely have and this one need not.
#[test]
fn an_adjust_guide_the_preset_does_not_define_is_refused() {
    let shape = "5329802510274a490de252469825e827";
    for (setup, op, why) in [
        (
            "ellipse",
            r#""adj":30000"#,
            "an ellipse has no adjustment handle at all",
        ),
        (
            "roundRect",
            r#""adj2":30000"#,
            "a rounded rectangle has adj, not adj2",
        ),
        (
            "snip2SameRect",
            r#""adj3":30000"#,
            "snip2SameRect has adj1 and adj2, not adj3",
        ),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_geometry":{{"target":"{shape}","preset":"{setup}"}}}}]}}"#
            ))
            .expect("the setup geometry applies");
        assert!(
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_shape_adjust":{{"target":"{shape}",{op}}}}}]}}"#
                ))
                .is_err(),
            "{why}"
        );
    }

    // And naming no guide at all.
    let mut engine = open_real_fixture("one-title.pptx");
    assert!(
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_adjust":{{"target":"{shape}"}}}}]}}"#
            ))
            .is_err(),
        "an adjust that names no guide must be refused"
    );
}

/// **A name does not clobber an alt text, and neither clobbers the
/// id.**
///
/// `p:cNvPr` is the one element three different ops write: these
/// two, and `duplicate_shape`'s own `@id` rewrite. The identity
/// start tag is built from the EDIT rather than from a lifted
/// struct, which is the shape that erased untouched attributes when
/// `a:bodyPr` first got one.
#[test]
fn name_and_alt_text_do_not_erase_one_another() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    for op in [
        format!(r#"{{"set_shape_name":{{"target":"{shape}","name":"Headline"}}}}"#),
        format!(
            r#"{{"set_shape_alt_text":{{"target":"{shape}","description":"The talk's title","title":"Title"}}}}"#
        ),
        format!(r#"{{"set_shape_name":{{"target":"{shape}","name":"Headline 2"}}}}"#),
    ] {
        engine
            .apply_transaction(&format!(r#"{{"ops":[{op}]}}"#))
            .unwrap_or_else(|e| panic!("{op} must apply: {e}"));
    }

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(xml.contains(r#"name="Headline 2""#), "{xml}");
    assert!(
        xml.contains(r#"descr="The talk&apos;s title""#)
            || xml.contains(r#"descr="The talk's title""#),
        "the alt text survived the later rename:\n{xml}"
    );
    assert!(xml.contains(r#"title="Title""#), "{xml}");
    // The shape still has its authored id -- an identity edit must
    // not touch the one attribute that is an identifier.
    assert!(xml.contains(r#"<p:cNvPr id="2""#), "{xml}");
}

/// An empty string CLEARS, and is accepted -- a decorative shape
/// should be able to have no description.
#[test]
fn an_empty_alt_text_clears_rather_than_being_refused() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_alt_text":{{"target":"{shape}","description":"something"}}}}]}}"#
        ))
        .expect("set it");
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_alt_text":{{"target":"{shape}","description":""}}}}]}}"#
        ))
        .expect("clearing it is a real request, not a malformed op");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(xml.contains(r#"descr="""#), "{xml}");
    assert!(!xml.contains(r#"descr="something""#), "{xml}");
}

/// Each of the three declares the part it dirtied.
#[test]
fn the_adjust_and_identity_ops_declare_the_part_they_dirty() {
    let shape = "5329802510274a490de252469825e827";
    for (txn, what) in [
        (
            format!(
                r#"{{"ops":[
                        {{"set_shape_geometry":{{"target":"{shape}","preset":"roundRect"}}}},
                        {{"set_shape_adjust":{{"target":"{shape}","adj":25000}}}}
                    ]}}"#
            ),
            "adjust",
        ),
        (
            format!(r#"{{"ops":[{{"set_shape_name":{{"target":"{shape}","name":"Boxy"}}}}]}}"#),
            "name",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_alt_text":{{"target":"{shape}","description":"d"}}}}]}}"#
            ),
            "alt text",
        ),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        let result = engine.apply_transaction(&txn).expect("applies");
        assert!(
            result.contains("/ppt/slides/slide1.xml"),
            "{what} rewrote the slide but declared no dirty part: {result}"
        );
    }
}

/// **Every preset this op accepts is one the renderer draws.**
///
/// `SUPPORTED_GEOMETRIES` is narrower than ECMA's own `ST_ShapeType`
/// precisely so that accepting a value means showing it, and that
/// promise is only worth making if something checks it. An
/// unrecognized preset falls through `shape_kind`'s own
/// `_ => PathKind::Rect` arm, so a name that drifted out of that
/// match would start drawing as a rectangle while the op reported
/// success.
#[test]
fn the_geometry_vocabulary_is_what_the_renderer_draws() {
    use xenon_raster::scene::PathKind;
    // The two whose CORRECT drawing is the plain rectangle, so the
    // fallback is the right answer rather than a miss.
    // `PathKind::Rect`'s own doc comment says so for the second.
    let rect_by_design = ["rect", "flowChartProcess"];
    for preset in crate::transaction::SUPPORTED_GEOMETRIES {
        let kind = crate::shape_kind::preset_name_kind(preset, "");
        if rect_by_design.contains(preset) {
            assert_eq!(
                kind,
                PathKind::Rect,
                "{preset} is listed as drawing a plain rectangle"
            );
        } else {
            assert_ne!(
                kind,
                PathKind::Rect,
                "{preset} is offered but falls through to the rectangle \
                     fallback; either shape_kind lost it or it belongs in \
                     rect_by_design"
            );
        }
    }
}

/// Changing the shape keeps everything that is not the shape.
#[test]
fn changing_the_geometry_keeps_the_rest_of_the_shape() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    let txn = format!(
        r#"{{"ops":[
                {{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"FF3B30"}}}}}},
                {{"set_shape_line":{{"target":"{shape}","color_rgb":"0033CC","width_emu":38100}}}},
                {{"set_shape_geometry":{{"target":"{shape}","preset":"ellipse"}}}}
            ]}}"#
    );
    engine
        .apply_transaction(&txn)
        .expect("all three must apply");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");

    assert!(
        xml.contains(r#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#),
        "{xml}"
    );
    // The old preset is gone, not left beside the new one: ECMA has
    // exactly one geometry slot.
    assert!(
        !xml.contains(r#"prst="rect""#),
        "the old geometry survived:\n{xml}"
    );
    assert_eq!(
        xml.matches("<a:prstGeom").count(),
        1,
        "exactly one geometry:\n{xml}"
    );
    // And the slot's neighbours are untouched.
    for fragment in [
        r#"<a:srgbClr val="FF3B30"/>"#,
        r#"<a:srgbClr val="0033CC"/>"#,
        r#"w="38100""#,
    ] {
        assert!(xml.contains(fragment), "{fragment} did not survive:\n{xml}");
    }

    // ECMA's sequence is xfrm?, geometry?, fill?, ln? -- so the new
    // geometry has to land between the transform and the fill, not
    // wherever the walk happened to put it.
    let sp_pr = xml.find("<p:spPr>").expect("p:spPr");
    let tail = &xml[sp_pr..];
    let geom = tail.find("<a:prstGeom").expect("a:prstGeom");
    let fill = tail.find("<a:solidFill").expect("a:solidFill");
    let ln = tail.find("<a:ln ").expect("a:ln");
    assert!(geom < fill && fill < ln, "geometry < fill < ln:\n{xml}");
}

/// A preset this engine cannot draw is refused, not written.
#[test]
fn an_undrawable_geometry_is_refused() {
    let shape = "5329802510274a490de252469825e827";
    for (preset, why) in [
        ("cloud", "a real ECMA preset this renderer has no path for"),
        ("notAShape", "not a preset at all"),
        ("", "no preset named"),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        let txn = format!(
            r#"{{"ops":[{{"set_shape_geometry":{{"target":"{shape}","preset":"{preset}"}}}}]}}"#
        );
        assert!(
            engine.apply_transaction(&txn).is_err(),
            "{why} must be refused"
        );
    }
}
