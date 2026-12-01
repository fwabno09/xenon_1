//! The later ops, end to end in the serialized bytes.

use super::*;

/// **Every one of the twelve later ops reaches the document.**
///
/// Applied as one transaction against one shape, then read back out of
/// the re-serialized package. "Applied" in the result JSON is not the
/// claim being checked here -- an op can report success and still
/// write nothing, which is exactly what happened while these were
/// being built (see the next test) -- so this asserts the bytes.
#[test]
fn the_twelve_later_ops_all_land_in_the_serialized_bytes() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";

    let txn = format!(
        r#"{{"ops":[
                {{"set_run_font":{{"target":"{shape}:p0:r0","typeface":"Georgia"}}}},
                {{"set_run_highlight":{{"target":"{shape}:p0:r0","color_rgb":"FFFF00"}}}},
                {{"set_run_strike":{{"target":"{shape}:p0:r0","strike":"double"}}}},
                {{"set_run_caps":{{"target":"{shape}:p0:r0","caps":"all"}}}},
                {{"set_run_spacing":{{"target":"{shape}:p0:r0","spacing_centipt":150}}}},
                {{"set_run_baseline":{{"target":"{shape}:p0:r0","baseline_pct1000":30000}}}},
                {{"set_paragraph_level":{{"target":"{shape}:p0","level":2}}}},
                {{"set_paragraph_indent":{{"target":"{shape}:p0","margin_l_emu":457200,"indent_emu":-228600}}}},
                {{"set_paragraph_direction":{{"target":"{shape}:p0","rtl":true}}}},
                {{"set_shape_text_anchor":{{"target":"{shape}","anchor":"bottom"}}}},
                {{"set_shape_text_wrap":{{"target":"{shape}","wrap":false}}}},
                {{"set_shape_text_inset":{{"target":"{shape}","left_emu":228600,"bottom_emu":45720}}}}
            ]}}"#
    );
    let result = engine
        .apply_transaction(&txn)
        .expect("all twelve must apply");
    for op in [
        "set_run_font",
        "set_run_highlight",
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
    ] {
        assert!(
            result.contains(op),
            "{op} missing from the result: {result}"
        );
    }

    let xml = slide_one_xml(&mut engine);
    for (what, want) in [
        ("font", r#"<a:latin typeface="Georgia"/>"#),
        (
            "highlight",
            r#"<a:highlight><a:srgbClr val="FFFF00"/></a:highlight>"#,
        ),
        ("strike", r#"strike="dblStrike""#),
        ("caps", r#"cap="all""#),
        ("spacing", r#"spc="150""#),
        ("baseline", r#"baseline="30000""#),
        ("level", r#"lvl="2""#),
        ("left margin", r#"marL="457200""#),
        ("hanging indent", r#"indent="-228600""#),
        ("direction", r#"rtl="1""#),
        ("anchor", r#"anchor="b""#),
        ("wrap", r#"wrap="none""#),
        ("left inset", r#"lIns="228600""#),
        ("bottom inset", r#"bIns="45720""#),
    ] {
        assert!(
            xml.contains(want),
            "{what} ({want}) is not in the document:\n{xml}"
        );
    }

    // ECMA's `CT_TextCharacterProperties` sequence: the fill comes
    // first, then `a:highlight`, then `a:latin`. A fresh child has no
    // ordinal of its own, so getting this right is a real property of
    // the insert logic rather than something document order gives for
    // free.
    let highlight_at = xml.find("<a:highlight>").expect("a highlight");
    let latin_at = xml.find("<a:latin").expect("a latin");
    assert!(
        highlight_at < latin_at,
        "a:highlight must precede a:latin per ECMA child order:\n{xml}"
    );
}

/// **A later op must not erase an earlier one's attributes.**
///
/// This is a regression test for a bug these ops shipped with for
/// about an hour. The `a:bodyPr` start-tag rebuilder works from a
/// table of the attributes the EDIT names -- unlike the `a:rPr` one,
/// whose table is built from the fully-lifted properties and so
/// already holds every current value. Matching an existing attribute
/// against that table by name alone marked it handled and then wrote
/// nothing for it, deleting it: three ops in a row each erased the
/// previous one's work and only the last survived, while all three
/// reported success.
///
/// Pinned as its own test rather than folded into the one above
/// because the bug needs SEQUENTIAL edits to appear at all -- applied
/// in a single pass over one element, every attribute is present in
/// the same table and nothing is dropped.
#[test]
fn sequential_body_prop_edits_do_not_erase_each_other() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";

    for txn in [
        format!(
            r#"{{"ops":[{{"set_shape_text_anchor":{{"target":"{shape}","anchor":"bottom"}}}}]}}"#
        ),
        format!(r#"{{"ops":[{{"set_shape_text_wrap":{{"target":"{shape}","wrap":false}}}}]}}"#),
        format!(
            r#"{{"ops":[{{"set_shape_text_inset":{{"target":"{shape}","left_emu":228600}}}}]}}"#
        ),
    ] {
        engine.apply_transaction(&txn).expect("each op applies");
    }

    let xml = slide_one_xml(&mut engine);
    // All three, not just the last.
    assert!(
        xml.contains(r#"anchor="b""#),
        "the FIRST op's attribute survived:\n{xml}"
    );
    assert!(
        xml.contains(r#"wrap="none""#),
        "the SECOND op's attribute survived:\n{xml}"
    );
    assert!(
        xml.contains(r#"lIns="228600""#),
        "the THIRD op's attribute survived:\n{xml}"
    );
}

/// The same erasure question one element over, for `a:pPr`.
///
/// That rebuilder was written with the guard from the start, so this
/// has never failed -- which is the reason to have it: the two tables
/// are separate code, and the one without a test is the one that
/// regresses.
#[test]
fn sequential_paragraph_prop_edits_do_not_erase_each_other() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";

    for txn in [
        format!(r#"{{"ops":[{{"set_paragraph_level":{{"target":"{shape}:p0","level":3}}}}]}}"#),
        format!(
            r#"{{"ops":[{{"set_paragraph_direction":{{"target":"{shape}:p0","rtl":true}}}}]}}"#
        ),
        format!(
            r#"{{"ops":[{{"set_paragraph_indent":{{"target":"{shape}:p0","margin_l_emu":457200}}}}]}}"#
        ),
    ] {
        engine.apply_transaction(&txn).expect("each op applies");
    }

    let xml = slide_one_xml(&mut engine);
    assert!(
        xml.contains(r#"lvl="3""#),
        "the FIRST op's attribute survived:\n{xml}"
    );
    assert!(
        xml.contains(r#"rtl="1""#),
        "the SECOND op's attribute survived:\n{xml}"
    );
    assert!(
        xml.contains(r#"marL="457200""#),
        "the THIRD op's attribute survived:\n{xml}"
    );
}

/// Each new op refuses a request that names no value, rather than
/// succeeding silently — the rule every op in this grammar follows.
#[test]
fn the_later_ops_refuse_an_edit_that_names_nothing() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";

    for (txn, why) in [
        (
            format!(r#"{{"ops":[{{"set_shape_text_inset":{{"target":"{shape}"}}}}]}}"#),
            "no inset named",
        ),
        (
            format!(r#"{{"ops":[{{"set_paragraph_indent":{{"target":"{shape}:p0"}}}}]}}"#),
            "no margin or indent named",
        ),
        (
            format!(r#"{{"ops":[{{"set_run_font":{{"target":"{shape}:p0:r0","typeface":""}}}}]}}"#),
            "an empty typeface",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_level":{{"target":"{shape}:p0","level":12}}}}]}}"#
            ),
            "an out-of-range outline level",
        ),
    ] {
        assert!(
            engine.apply_transaction(&txn).is_err(),
            "{why} must be refused, not accepted"
        );
    }
}
