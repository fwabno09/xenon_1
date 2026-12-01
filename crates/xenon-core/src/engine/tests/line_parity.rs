//! Line style, language, bullets, underline and columns.

use super::*;

/// **Every one of the five line/language ops declares what it
/// dirtied.** The guard two batches running have needed.
#[test]
fn the_line_and_language_ops_declare_the_part_they_dirty() {
    let shape = "5329802510274a490de252469825e827";
    for (txn, what) in [
        (
            format!(
                r#"{{"ops":[{{"set_shape_line_dash":{{"target":"{shape}","dash":"dash"}}}}]}}"#
            ),
            "dash",
        ),
        (
            format!(r#"{{"ops":[{{"set_shape_line_cap":{{"target":"{shape}","cap":"round"}}}}]}}"#),
            "cap",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_line_join":{{"target":"{shape}","join":"bevel"}}}}]}}"#
            ),
            "join",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_line_arrows":{{"target":"{shape}","tail":"triangle"}}}}]}}"#
            ),
            "arrows",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_run_language":{{"target":"{shape}:p0:r0","lang":"de-DE"}}}}]}}"#
            ),
            "language",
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

/// **`a:ln`'s children land in ECMA's own sequence.**
///
/// `CT_LineProperties` runs: the fill choice, the dash choice, the
/// join choice, `a:headEnd`, `a:tailEnd`, `a:extLst`. Six ops write
/// into that one element in whatever order a caller sends them, and
/// `emit_ln` rebuilds its whole content rather than splicing -- so
/// the order is this engine's to get right, and a wrong one is a
/// file PowerPoint refuses to open.
#[test]
fn line_style_lands_in_schema_order() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    // Deliberately the reverse of schema order.
    let txn = format!(
        r#"{{"ops":[
                {{"set_shape_line_arrows":{{"target":"{shape}","head":"oval","tail":"triangle","tail_size":"large"}}}},
                {{"set_shape_line_join":{{"target":"{shape}","join":"bevel"}}}},
                {{"set_shape_line_dash":{{"target":"{shape}","dash":"dash"}}}},
                {{"set_shape_line":{{"target":"{shape}","color_rgb":"0033CC","width_emu":38100}}}},
                {{"set_shape_line_cap":{{"target":"{shape}","cap":"round"}}}}
            ]}}"#
    );
    engine.apply_transaction(&txn).expect("all five must apply");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");

    assert!(xml.contains(r#"<a:prstDash val="dash"/>"#), "{xml}");
    assert!(xml.contains("<a:bevel/>"), "{xml}");
    assert!(xml.contains(r#"<a:headEnd type="oval"/>"#), "{xml}");
    assert!(
        xml.contains(r#"<a:tailEnd type="triangle" w="lg" len="lg"/>"#),
        "one size sets both @w and @len:\n{xml}"
    );
    assert!(xml.contains(r#"cap="rnd""#), "{xml}");

    let fill = xml
        .find("<a:solidFill><a:srgbClr val=\"0033CC\"")
        .expect("the line fill");
    let dash = xml.find("<a:prstDash").expect("a:prstDash");
    let join = xml.find("<a:bevel/>").expect("a:bevel");
    let head = xml.find("<a:headEnd").expect("a:headEnd");
    let tail = xml.find("<a:tailEnd").expect("a:tailEnd");
    assert!(
        fill < dash && dash < join && join < head && head < tail,
        "fill < prstDash < join < headEnd < tailEnd:\n{xml}"
    );
}

/// **A style edit keeps the colour and width it was not asked
/// about**, and vice versa.
///
/// Two separate hazards in one test, because this batch introduced
/// both. `a:ln`'s start tag became an edit-sourced attribute table,
/// which is the shape that erased untouched attributes when
/// `a:bodyPr` got one; and its CONTENT is now rebuilt rather than
/// reused, which is the shape that could drop a child nobody
/// mentioned. Sent one transaction at a time, so each op sees the
/// previous one's output.
#[test]
fn a_line_style_edit_keeps_what_it_was_not_asked_about() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    for op in [
        format!(
            r#"{{"set_shape_line":{{"target":"{shape}","color_rgb":"0033CC","width_emu":38100}}}}"#
        ),
        format!(r#"{{"set_shape_line_dash":{{"target":"{shape}","dash":"dot"}}}}"#),
        format!(r#"{{"set_shape_line_cap":{{"target":"{shape}","cap":"square"}}}}"#),
        format!(r#"{{"set_shape_line_join":{{"target":"{shape}","join":"round"}}}}"#),
        format!(r#"{{"set_shape_line_arrows":{{"target":"{shape}","tail":"arrow"}}}}"#),
    ] {
        engine
            .apply_transaction(&format!(r#"{{"ops":[{op}]}}"#))
            .unwrap_or_else(|e| panic!("{op} must apply: {e}"));
    }

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    for fragment in [
        r#"w="38100""#,
        r#"cap="sq""#,
        r#"<a:srgbClr val="0033CC"/>"#,
        r#"<a:prstDash val="dot"/>"#,
        "<a:round/>",
        r#"<a:tailEnd type="arrow"/>"#,
    ] {
        assert!(xml.contains(fragment), "{fragment} did not survive:\n{xml}");
    }
}

/// Each line op's own closed vocabulary, refused rather than
/// written -- plus the one shape of request that looks reasonable
/// and is not: a marker size with no marker to attach it to.
#[test]
fn the_line_ops_refuse_what_is_not_in_their_vocabularies() {
    let shape = "5329802510274a490de252469825e827";
    for (txn, why) in [
        (
            format!(
                r#"{{"ops":[{{"set_shape_line_dash":{{"target":"{shape}","dash":"dotty"}}}}]}}"#
            ),
            "a dash pattern that does not exist",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_line_cap":{{"target":"{shape}","cap":"pointy"}}}}]}}"#
            ),
            "a cap that does not exist",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_line_join":{{"target":"{shape}","join":"sharp"}}}}]}}"#
            ),
            "a join that does not exist",
        ),
        (
            format!(r#"{{"ops":[{{"set_shape_line_arrows":{{"target":"{shape}"}}}}]}}"#),
            "neither head nor tail",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_line_arrows":{{"target":"{shape}","tail_size":"large"}}}}]}}"#
            ),
            "a size for a marker the call does not create",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_line_arrows":{{"target":"{shape}","tail":"triangle","tail_size":"huge"}}}}]}}"#
            ),
            "a marker size that does not exist",
        ),
        (
            format!(r#"{{"ops":[{{"set_run_language":{{"target":"{shape}:p0:r0","lang":""}}}}]}}"#),
            "a language with no tag",
        ),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        assert!(
            engine.apply_transaction(&txn).is_err(),
            "{why} must be refused"
        );
    }
}

/// `@lang` is written, and the run's other attributes survive it.
///
/// The second half matters because adding `lang` to
/// `build_run_props_start_tag`'s table put a NINTH row in the one
/// place in this engine where a table row and a document attribute
/// have to agree about presence.
#[test]
fn language_is_written_without_disturbing_the_run() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    let txn = format!(
        r#"{{"ops":[
                {{"set_run_style":{{"target":"{shape}:p0:r0","bold":true,"size_centipt":4400}}}},
                {{"set_run_language":{{"target":"{shape}:p0:r0","lang":"de-DE"}}}}
            ]}}"#
    );
    engine.apply_transaction(&txn).expect("both must apply");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(xml.contains(r#"lang="de-DE""#), "{xml}");
    assert!(xml.contains(r#"b="1""#), "the bold survives:\n{xml}");
    assert!(xml.contains(r#"sz="4400""#), "the size survives:\n{xml}");
}

/// The same six children, written one transaction at a time.
///
/// Not a duplicate of the test above. There, every child is fresh in
/// one pass and keeps the order the emitter appended it in; here each
/// op meets siblings that already carry ordinals from the previous
/// serialize, which is the path `merged_content` orders rather than
/// the path that just appends -- and it is how the viewer sends them,
/// one control at a time.
#[test]
fn bullet_presentation_survives_one_op_at_a_time() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    for op in [
        format!(r#"{{"set_paragraph_bullet":{{"target":"{shape}:p0","bullet":{{"char":"-"}}}}}}"#),
        format!(
            r#"{{"set_paragraph_bullet_font":{{"target":"{shape}:p0","typeface":"Wingdings"}}}}"#
        ),
        format!(r#"{{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":80}}}}"#),
        format!(
            r#"{{"set_paragraph_bullet_color":{{"target":"{shape}:p0","color_rgb":"FF3B30"}}}}"#
        ),
    ] {
        engine
            .apply_transaction(&format!(r#"{{"ops":[{op}]}}"#))
            .unwrap_or_else(|e| panic!("{op} must apply: {e}"));
    }

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");

    // Every one of the four survives the three that followed it --
    // the erase-the-previous-op failure mode the `a:bodyPr`
    // attribute table shipped with, one element level down.
    for fragment in [
        r#"<a:buClr><a:srgbClr val="FF3B30"/></a:buClr>"#,
        r#"<a:buSzPct val="80000"/>"#,
        r#"<a:buFont typeface="Wingdings"/>"#,
        r#"<a:buChar"#,
    ] {
        assert!(xml.contains(fragment), "{fragment} missing:\n{xml}");
    }

    let clr = xml.find("<a:buClr>").expect("a:buClr");
    let sz = xml.find("<a:buSzPct").expect("a:buSzPct");
    let font = xml.find("<a:buFont").expect("a:buFont");
    let bullet = xml.find("<a:buChar").expect("a:buChar");
    assert!(
        clr < sz && sz < font && font < bullet,
        "schema order holds across transactions too:\n{xml}"
    );
}

/// **The underline vocabulary past on/off.**
///
/// `set_run_style{underline:true}` writes `sng`; the other fifteen
/// ECMA styles had no op at all, although the model has carried all
/// eighteen since the `a:rPr` lift. Each accepted spelling is tried
/// against the engine rather than against a copy of the table, so a
/// name that is listed but unparseable fails here.
#[test]
fn underline_reaches_the_full_ecma_vocabulary() {
    let shape = "5329802510274a490de252469825e827";

    let mut engine = open_real_fixture("one-title.pptx");
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_underline":{{"target":"{shape}:p0:r0","underline":"double"}}}}]}}"#
        ))
        .expect("a double underline must apply");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(xml.contains(r#"u="dbl""#), "{xml}");

    for (spelling, _) in crate::transaction::SUPPORTED_UNDERLINES {
        let mut engine = open_real_fixture("one-title.pptx");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_underline":{{"target":"{shape}:p0:r0","underline":"{spelling}"}}}}]}}"#
            ))
            .unwrap_or_else(|e| panic!("{spelling} is offered but refused: {e}"));
    }
}

/// Columns and block-centring are `a:bodyPr` attributes like the
/// insets, and must survive one another the way the direction and
/// autofit ops already do.
#[test]
fn columns_and_block_centring_share_body_pr() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    let txn = format!(
        r#"{{"ops":[
                {{"set_shape_text_columns":{{"target":"{shape}","count":2,"gap_emu":228600}}}},
                {{"set_shape_text_anchor_center":{{"target":"{shape}","center":true}}}},
                {{"set_shape_text_inset":{{"target":"{shape}","left_emu":91440}}}}
            ]}}"#
    );
    engine
        .apply_transaction(&txn)
        .expect("all three must apply");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    // Each op rebuilds the whole start tag, so this is the guard
    // against the erase-the-previous-op bug the inset table had.
    for attr in [
        r#"numCol="2""#,
        r#"spcCol="228600""#,
        r#"anchorCtr="1""#,
        r#"lIns="91440""#,
    ] {
        assert!(xml.contains(attr), "{attr} missing:\n{xml}");
    }
}

/// Each parity op's own range, refused rather than written.
///
/// `a:buSzPct` is `ST_TextBulletSizePercent` (25%..=400%) and
/// `@numCol` is 1..=16 -- narrower than the spacing ranges next door,
/// so reusing those would have let a caller author a schema-invalid
/// slide that opens nowhere.
#[test]
fn the_parity_ops_refuse_values_outside_their_ranges() {
    let shape = "5329802510274a490de252469825e827";
    for (txn, why) in [
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":0}}}}]}}"#
            ),
            "a bullet of no size (that is set_paragraph_bullet none)",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":500}}}}]}}"#
            ),
            "a bullet past 400%",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":80,"points":12}}}}]}}"#
            ),
            "both units at once",
        ),
        (
            format!(r#"{{"ops":[{{"set_shape_text_columns":{{"target":"{shape}","count":0}}}}]}}"#),
            "no columns at all",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_text_columns":{{"target":"{shape}","count":99}}}}]}}"#
            ),
            "more columns than ECMA allows",
        ),
        (
            format!(r#"{{"ops":[{{"set_shape_text_columns":{{"target":"{shape}"}}}}]}}"#),
            "neither count nor gap",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_run_underline":{{"target":"{shape}:p0:r0","underline":"squiggly"}}}}]}}"#
            ),
            "an underline style that does not exist",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_bullet_font":{{"target":"{shape}:p0","typeface":""}}}}]}}"#
            ),
            "a bullet font with no name",
        ),
        (
            // Doubled hashes: the colour itself carries the
            // quote-hash sequence that closes a single-hash raw
            // string, which is exactly the mistake this case is
            // here to catch a caller making.
            format!(
                r##"{{"ops":[{{"set_paragraph_bullet_color":{{"target":"{shape}:p0","color_rgb":"#FF0000"}}}}]}}"##
            ),
            "a colour with a leading hash",
        ),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        assert!(
            engine.apply_transaction(&txn).is_err(),
            "{why} must be refused"
        );
    }
}
