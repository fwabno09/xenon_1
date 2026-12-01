//! The `"text"` kind: the query and the response.

use super::*;

#[test]
fn parse_text_query_extracts_object_id() {
    assert_eq!(
        parse_text_query(r#"{"kind":"text","object_id":"abc123"}"#).unwrap(),
        "abc123"
    );
}

#[test]
fn parse_text_query_requires_object_id() {
    let err = parse_text_query(r#"{"kind":"text"}"#).unwrap_err();
    assert_eq!(err.code(), 11);
    assert_eq!(err.name(), "E_QUERY");
    assert!(err.message().contains("\"text\""));
    assert!(err.message().contains("object_id"));
}

#[test]
fn parse_text_query_rejects_a_non_string_object_id() {
    assert!(parse_text_query(r#"{"object_id":5}"#).is_err());
}

#[test]
fn align_kind_wire_str_matches_the_ecma_lexical_space() {
    assert_eq!(align_kind_wire_str(AlignKind::Left), "l");
    assert_eq!(align_kind_wire_str(AlignKind::Center), "ctr");
    assert_eq!(align_kind_wire_str(AlignKind::Right), "r");
    assert_eq!(align_kind_wire_str(AlignKind::Justify), "just");
    assert_eq!(align_kind_wire_str(AlignKind::JustifyLow), "justLow");
    assert_eq!(align_kind_wire_str(AlignKind::Distribute), "dist");
    assert_eq!(align_kind_wire_str(AlignKind::ThaiDistribute), "thaiDist");
}

#[test]
fn text_decoration_wire_str_matches_the_three_way_collapse() {
    assert_eq!(text_decoration_wire_str(TextDecoration::None), "none");
    assert_eq!(text_decoration_wire_str(TextDecoration::Single), "single");
    assert_eq!(text_decoration_wire_str(TextDecoration::Double), "double");
}

#[test]
fn text_response_json_reports_exact_field_shape_for_one_paragraph_one_run() {
    let json = text_response_json(
        "a3f09c1e5b7d2246889a0c4d1e2f3a4b",
        &[TextParagraphView {
            index: 0,
            align: "ctr",
            align_provenance: "master.titleStyle.lvl1".to_string(),
            bullet: TextBulletView::None,
            runs: vec![TextRunView {
                key: "a3f09c1e5b7d2246889a0c4d1e2f3a4b:p0:r0".to_string(),
                text: "Quarterly Review".to_string(),
                sz_centipt: 4400,
                bold: true,
                italic: false,
                underline: "none",
                strike: "none",
                color: (0, 0, 0, 255),
                typeface: Some("Calibri Light".to_string()),
                highlight: Some((255, 233, 74)),
            }],
        }],
    );
    assert_eq!(
        json,
        "{\"modelview_version\":\"0.1\",\"kind\":\"text\",\
             \"object_id\":\"a3f09c1e5b7d2246889a0c4d1e2f3a4b\",\"paragraphs\":[\
             {\"index\":0,\"props\":{\"align\":\"ctr\",\"provenance\":{\"align\":\"master.titleStyle.lvl1\"}},\
             \"runs\":[{\"key\":\"a3f09c1e5b7d2246889a0c4d1e2f3a4b:p0:r0\",\
             \"text\":\"Quarterly Review\",\"props\":{\"sz_centipt\":4400,\"b\":true,\"i\":false,\
             \"u\":\"none\",\"strike\":\"none\",\
             \"color\":{\"kind\":\"solid\",\"srgb\":\"000000\",\"alpha\":255}},\
             \"typeface\":\"Calibri Light\",\"highlight\":\"FFE94A\"}],\"bullet\":\"none\"}]}"
    );
    assert!(
        !json.contains("\"font\""),
        "font-substitution provenance is out of scope this run and must not be fabricated: {json}"
    );
}

#[test]
fn text_response_json_reports_an_empty_runs_array_for_a_run_less_paragraph() {
    let json = text_response_json(
        "00000000000000000000000000000000",
        &[TextParagraphView {
            index: 0,
            align: "l",
            align_provenance: "default".to_string(),
            runs: vec![],
            bullet: TextBulletView::Char("\u{2022}".to_string()),
        }],
    );
    assert!(json.contains("\"runs\":[]"), "{json}");
    // The bullet is reported in the words `set_paragraph_bullet` takes.
    assert!(
        json.contains("\"runs\":[],\"bullet\":{\"char\":\"\u{2022}\"}}"),
        "{json}"
    );
}

#[test]
fn text_response_json_reports_multiple_paragraphs_in_order() {
    let json = text_response_json(
        "00000000000000000000000000000000",
        &[
            TextParagraphView {
                index: 0,
                align: "l",
                align_provenance: "own".to_string(),
                runs: vec![],
                bullet: TextBulletView::None,
            },
            TextParagraphView {
                index: 1,
                align: "ctr",
                align_provenance: "lstStyle".to_string(),
                runs: vec![],
                bullet: TextBulletView::AutoNum("arabicPeriod".to_string()),
            },
        ],
    );
    assert!(
        json.contains("\"bullet\":{\"auto_num\":\"arabicPeriod\"}"),
        "{json}"
    );
    let first = json.find("\"index\":0").expect("first paragraph present");
    let second = json.find("\"index\":1").expect("second paragraph present");
    assert!(
        first < second,
        "paragraphs must stay in document order: {json}"
    );
}
