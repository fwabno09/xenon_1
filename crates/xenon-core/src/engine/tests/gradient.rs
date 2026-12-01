//! Gradient fills.

use super::*;

/// A gradient reaches the document in the schema's own child order.
///
/// `CT_GradientFillProperties` is an `xsd:sequence`: `a:gsLst` first,
/// then the `a:lin`/`a:path` choice. Emitting them the other way
/// round produces a file PowerPoint refuses to open — a failure no
/// amount of "the attributes are all there" would catch, so the order
/// is asserted rather than assumed.
#[test]
fn a_gradient_reaches_the_document_in_schema_order() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    let txn = format!(
        r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}",
               "stops":[{{"pos_pct1000":0,"color_rgb":"FF3B30"}},
                        {{"pos_pct1000":100000,"color_rgb":"0A84FF"}}],
               "angle_60kdeg":5400000}}}}]}}"#
    );
    engine
        .apply_transaction(&txn)
        .expect("the gradient must apply");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(xml.contains(r#"<a:gradFill rotWithShape="1">"#), "{xml}");
    assert!(
        xml.contains(r#"<a:gs pos="0"><a:srgbClr val="FF3B30"/></a:gs>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<a:lin ang="5400000" scaled="0"/>"#),
        "{xml}"
    );

    let stops_at = xml.find("<a:gsLst>").expect("a stop list");
    let shape_at = xml.find("<a:lin ").expect("a linear shape");
    assert!(stops_at < shape_at, "a:gsLst must precede a:lin:\n{xml}");
}

/// Omitting the angle asks for a radial gradient, not a default one.
#[test]
fn a_gradient_with_no_angle_is_radial() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    let txn = format!(
        r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}",
               "stops":[{{"pos_pct1000":0,"color_rgb":"FFFFFF"}},
                        {{"pos_pct1000":100000,"color_rgb":"000000"}}]}}}}]}}"#
    );
    engine.apply_transaction(&txn).expect("apply");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(xml.contains(r#"<a:path path="circle">"#), "{xml}");
    assert!(
        !xml.contains("<a:lin "),
        "radial must not also write a:lin:\n{xml}"
    );
}

/// **A gradient this engine wrote is not permanent.**
///
/// The fill primitives refuse to overwrite a fill they cannot read.
/// Applied naively that rule would make a gradient a one-way door —
/// the same corner `group_shapes`/`ungroup_shapes` had to be dug out
/// of — so the guard asks "could we have written this?" instead of
/// "which tag is it?". This walks the whole round trip.
#[test]
fn a_gradient_this_engine_wrote_can_be_replaced() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    let linear = format!(
        r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}",
               "stops":[{{"pos_pct1000":0,"color_rgb":"FF0000"}},
                        {{"pos_pct1000":100000,"color_rgb":"0000FF"}}],
               "angle_60kdeg":5400000}}}}]}}"#
    );
    let radial = format!(
        r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}",
               "stops":[{{"pos_pct1000":0,"color_rgb":"FFFFFF"}},
                        {{"pos_pct1000":50000,"color_rgb":"34C759"}},
                        {{"pos_pct1000":100000,"color_rgb":"000000"}}]}}}}]}}"#
    );
    let solid = format!(
        r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"112233"}}}}}}]}}"#
    );

    engine
        .apply_transaction(&linear)
        .expect("solid-ish -> gradient");
    engine
        .apply_transaction(&radial)
        .expect("gradient -> gradient");
    engine.apply_transaction(&solid).expect("gradient -> solid");
    engine
        .apply_transaction(&linear)
        .expect("solid -> gradient again");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(
        xml.contains("<a:gradFill"),
        "ends on the last gradient:\n{xml}"
    );
    assert!(
        !xml.contains("<a:solidFill><a:srgbClr val=\"112233\"/>"),
        "the solid it replaced must be gone:\n{xml}"
    );
}

/// **An authored gradient is still refused**, which is the other half
/// of the claim above: the guard discriminates on CONTENT, so it has
/// to say no to a gradient carrying anything this engine cannot
/// write. A guard that said yes to everything would pass the test
/// above and be worthless.
///
/// The fixture is built by hand rather than by this engine, precisely
/// because this engine cannot produce the thing being tested.
#[test]
fn an_authored_gradient_is_not_overwritten() {
    let shape = "5329802510274a490de252469825e827";

    // A gradient with theme colours, a luminance modifier and a tile
    // rectangle -- all legal, none of it in this engine's vocabulary.
    let authored = concat!(
        r#"<a:gradFill rotWithShape="1"><a:gsLst>"#,
        r#"<a:gs pos="0"><a:schemeClr val="accent1"><a:lumMod val="60000"/></a:schemeClr></a:gs>"#,
        r#"<a:gs pos="100000"><a:schemeClr val="accent2"/></a:gs>"#,
        r#"</a:gsLst><a:lin ang="2700000" scaled="1"/><a:tileRect l="5000"/></a:gradFill>"#,
    );
    let mut engine = fixture_with_shape_fill(authored);

    for txn in [
        format!(
            r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}",
                   "stops":[{{"pos_pct1000":0,"color_rgb":"FF0000"}},
                            {{"pos_pct1000":100000,"color_rgb":"0000FF"}}],
                   "angle_60kdeg":0}}}}]}}"#
        ),
        format!(
            r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"112233"}}}}}}]}}"#
        ),
    ] {
        let err = engine
            .apply_transaction(&txn)
            .expect_err("an unreadable gradient must not be overwritten");
        assert!(
            err.message().contains("cannot read all of it"),
            "the refusal should say why: {}",
            err.message()
        );
    }

    // And the authored gradient is still there, untouched.
    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(
        xml.contains("a:schemeClr"),
        "theme colours survived:\n{xml}"
    );
    assert!(xml.contains("a:tileRect"), "the tile rect survived:\n{xml}");
}

/// A gradient must describe something writable: two or more stops,
/// not more than the cap, positions in range, colours well-formed.
#[test]
fn a_malformed_gradient_is_refused() {
    let shape = "5329802510274a490de252469825e827";
    for (stops, why) in [
        (
            r#"[{"pos_pct1000":0,"color_rgb":"FF0000"}]"#,
            "one stop is not a gradient",
        ),
        (
            r#"[{"pos_pct1000":0,"color_rgb":"FF0000"},{"pos_pct1000":200000,"color_rgb":"00FF00"}]"#,
            "a position past 100000",
        ),
        (
            r#"[{"pos_pct1000":0,"color_rgb":"ZZZ"},{"pos_pct1000":100000,"color_rgb":"00FF00"}]"#,
            "a colour that is not six hex digits",
        ),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        let txn = format!(
            r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}","stops":{stops}}}}}]}}"#
        );
        assert!(
            engine.apply_transaction(&txn).is_err(),
            "{why} must be refused"
        );
    }
}
