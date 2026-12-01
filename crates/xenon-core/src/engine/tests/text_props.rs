//! Paragraph and body properties: schema order, units, and the parts
//! each op declares.

use super::*;

/// **The three spacing children land in ECMA's own sequence.**
///
/// `CT_TextParagraphProperties` is an `xsd:sequence`: `a:lnSpc`,
/// `a:spcBef`, `a:spcAft`, then the bullet slots and `a:tabLst`.
/// Writing `a:spcAft` ahead of `a:lnSpc` yields a file PowerPoint
/// refuses to open -- a failure no attribute-level check would see,
/// so the order is asserted rather than assumed.
#[test]
fn paragraph_spacing_lands_in_schema_order() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    let txn = format!(
        r#"{{"ops":[
                {{"set_paragraph_space_after":{{"target":"{shape}:p0","points":6}}}},
                {{"set_paragraph_line_spacing":{{"target":"{shape}:p0","percent":150}}}},
                {{"set_paragraph_space_before":{{"target":"{shape}:p0","points":12}}}}
            ]}}"#
    );
    engine
        .apply_transaction(&txn)
        .expect("all three must apply");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");

    // Whole percent and whole points become the document's own
    // Pct1000 and centipoints.
    assert!(
        xml.contains(r#"<a:lnSpc><a:spcPct val="150000"/></a:lnSpc>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<a:spcBef><a:spcPts val="1200"/></a:spcBef>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<a:spcAft><a:spcPts val="600"/></a:spcAft>"#),
        "{xml}"
    );

    // Applied in the reverse of schema order above, so this fails
    // unless the emitter imposes the order itself.
    let ln = xml.find("<a:lnSpc>").expect("a:lnSpc");
    let bef = xml.find("<a:spcBef>").expect("a:spcBef");
    let aft = xml.find("<a:spcAft>").expect("a:spcAft");
    assert!(
        ln < bef && bef < aft,
        "a:lnSpc < a:spcBef < a:spcAft:\n{xml}"
    );
}

/// **Every one of the five later ops declares what it touched.**
///
/// A regression test for a gap these shipped with: the ops wrote
/// correct XML while recording no `ChangeSet` touch at all, so
/// `apply_transaction` reported `"dirty_parts":[]` for a transaction
/// that had just rewritten the slide. The bytes were right and the
/// audit trail said nothing happened -- which is exactly the half of
/// DM-REQ-17 ("must extend the ChangeSet mapping") that is easy to
/// forget, because nothing about the document looks wrong.
#[test]
fn the_five_later_ops_declare_the_part_they_dirty() {
    let shape = "5329802510274a490de252469825e827";
    for (txn, what) in [
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_line_spacing":{{"target":"{shape}:p0","percent":150}}}}]}}"#
            ),
            "line spacing",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_space_before":{{"target":"{shape}:p0","points":12}}}}]}}"#
            ),
            "space before",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_space_after":{{"target":"{shape}:p0","points":6}}}}]}}"#
            ),
            "space after",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_text_vertical":{{"target":"{shape}","vert":"rotate270"}}}}]}}"#
            ),
            "text direction",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_autofit":{{"target":"{shape}","autofit":"shrink"}}}}]}}"#
            ),
            "autofit",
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

/// `a:bodyPr` takes the direction ATTRIBUTE and the autofit CHILD in
/// one call, each in its own slot.
#[test]
fn body_properties_take_direction_and_autofit_together() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    let txn = format!(
        r#"{{"ops":[
                {{"set_shape_text_vertical":{{"target":"{shape}","vert":"rotate270"}}}},
                {{"set_shape_autofit":{{"target":"{shape}","autofit":"shrink"}}}}
            ]}}"#
    );
    engine.apply_transaction(&txn).expect("both must apply");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(xml.contains(r#"<a:bodyPr vert="vert270">"#), "{xml}");
    assert!(xml.contains("<a:normAutofit/>"), "{xml}");

    // **Written bare on purpose.** `@fontScale`/`@lnSpcReduction` are
    // a consumer's cached layout result, not an authoring choice;
    // inventing them would pin a scale this engine never computed.
    assert!(
        !xml.contains("fontScale"),
        "normAutofit must not carry an invented scale:\n{xml}"
    );

    // The second op did not erase the first -- the attribute and the
    // child live in different slots of the same element, and each op
    // rebuilds that element.
    assert!(
        xml.contains("vert=\"vert270\"") && xml.contains("<a:normAutofit/>"),
        "both survive one another:\n{xml}"
    );
}

/// Spacing is a CHOICE in the document, so it is a choice in the
/// grammar: naming both units, or neither, is refused rather than
/// resolved by a precedence rule no one would remember.
#[test]
fn spacing_refuses_both_units_and_neither() {
    let shape = "5329802510274a490de252469825e827";
    for (txn, why) in [
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_line_spacing":{{"target":"{shape}:p0","percent":150,"points":12}}}}]}}"#
            ),
            "both percent and points",
        ),
        (
            format!(r#"{{"ops":[{{"set_paragraph_line_spacing":{{"target":"{shape}:p0"}}}}]}}"#),
            "neither",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_space_before":{{"target":"{shape}:p0","points":99999}}}}]}}"#
            ),
            "a points value past the ceiling",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_autofit":{{"target":"{shape}","autofit":"maybe"}}}}]}}"#
            ),
            "an autofit mode that does not exist",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_text_vertical":{{"target":"{shape}","vert":"sideways"}}}}]}}"#
            ),
            "a direction that does not exist",
        ),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        assert!(
            engine.apply_transaction(&txn).is_err(),
            "{why} must be refused"
        );
    }
}

/// An attribute-only paragraph edit still reuses `a:pPr`'s content
/// byte for byte.
///
/// Spacing made this emitter capable of rebuilding children, and the
/// cheap path had to stay cheap: a level or indent edit must not
/// start re-serializing a bullet it was not asked to touch. Pinned
/// by giving the paragraph a bullet first and checking it comes back
/// identical.
#[test]
fn an_attribute_only_paragraph_edit_leaves_the_children_alone() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_paragraph_bullet":{{"target":"{shape}:p0","bullet":{{"char":"\u2022"}}}}}}]}}"#
        ))
        .expect("give the paragraph a bullet");
    let (before, _loss) = engine.serialize().expect("serialize");
    let bullet_before = part_text(&before, "/ppt/slides/slide1.xml")
        .split("<a:buChar")
        .nth(1)
        .map(|t| t.split('>').next().unwrap_or("").to_string())
        .expect("a bullet");

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_paragraph_level":{{"target":"{shape}:p0","level":2}}}}]}}"#
        ))
        .expect("an attribute-only edit");

    let (after, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&after, "/ppt/slides/slide1.xml");
    let bullet_after = xml
        .split("<a:buChar")
        .nth(1)
        .map(|t| t.split('>').next().unwrap_or("").to_string())
        .expect("the bullet survives");
    assert_eq!(
        bullet_before, bullet_after,
        "an attribute edit must not rewrite the bullet child"
    );
    assert!(
        xml.contains(r#"lvl="2""#),
        "and the attribute landed:\n{xml}"
    );
}

/// **Every one of the six parity ops declares what it dirtied.**
///
/// The same guard `the_five_later_ops_declare_the_part_they_dirty`
/// keeps one batch back, for the same reason: an op can write
/// perfect XML and record no `ChangeSet` touch, and nothing about
/// the resulting document looks wrong -- only the audit trail is
/// silent. That gap shipped once; this is what stops it shipping
/// again.
#[test]
fn the_six_parity_ops_declare_the_part_they_dirty() {
    let shape = "5329802510274a490de252469825e827";
    for (txn, what) in [
        (
            format!(
                r#"{{"ops":[{{"set_run_underline":{{"target":"{shape}:p0:r0","underline":"double"}}}}]}}"#
            ),
            "underline style",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":80}}}}]}}"#
            ),
            "bullet size",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_bullet_color":{{"target":"{shape}:p0","color_rgb":"FF3B30"}}}}]}}"#
            ),
            "bullet colour",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_bullet_font":{{"target":"{shape}:p0","typeface":"Wingdings"}}}}]}}"#
            ),
            "bullet font",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_text_columns":{{"target":"{shape}","count":2,"gap_emu":228600}}}}]}}"#
            ),
            "text columns",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_text_anchor_center":{{"target":"{shape}","center":true}}}}]}}"#
            ),
            "block centring",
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

/// **The three bullet-presentation children land in ECMA's own
/// sequence, among the spacing children that precede them.**
///
/// `CT_TextParagraphProperties` runs `a:lnSpc`, `a:spcBef`,
/// `a:spcAft`, then bullet COLOUR, bullet SIZE, bullet TYPEFACE,
/// then the bullet choice itself and `a:tabLst`. Six separate ops
/// write into that one sequence, in whatever order a caller sends
/// them; getting the order wrong yields a file PowerPoint refuses to
/// open, which no attribute-level check would notice.
#[test]
fn bullet_presentation_lands_in_schema_order() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    // Deliberately the reverse of schema order, and interleaved with
    // the spacing children and the bullet choice, so this fails
    // unless the emitter imposes the order itself.
    let txn = format!(
        r#"{{"ops":[
                {{"set_paragraph_bullet":{{"target":"{shape}:p0","bullet":{{"char":"-"}}}}}},
                {{"set_paragraph_bullet_font":{{"target":"{shape}:p0","typeface":"Wingdings"}}}},
                {{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":80}}}},
                {{"set_paragraph_bullet_color":{{"target":"{shape}:p0","color_rgb":"FF3B30"}}}},
                {{"set_paragraph_space_after":{{"target":"{shape}:p0","points":6}}}}
            ]}}"#
    );
    engine.apply_transaction(&txn).expect("all five must apply");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");

    assert!(
        xml.contains(r#"<a:buClr><a:srgbClr val="FF3B30"/></a:buClr>"#),
        "{xml}"
    );
    assert!(xml.contains(r#"<a:buSzPct val="80000"/>"#), "{xml}");
    assert!(xml.contains(r#"<a:buFont typeface="Wingdings"/>"#), "{xml}");

    let aft = xml.find("<a:spcAft>").expect("a:spcAft");
    let clr = xml.find("<a:buClr>").expect("a:buClr");
    let sz = xml.find("<a:buSzPct").expect("a:buSzPct");
    let font = xml.find("<a:buFont").expect("a:buFont");
    let bullet = xml.find("<a:buChar").expect("a:buChar");
    assert!(
        aft < clr && clr < sz && sz < font && font < bullet,
        "a:spcAft < a:buClr < a:buSzPct < a:buFont < a:buChar:\n{xml}"
    );
}
