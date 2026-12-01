//! The `"shape"` kind: finding the shape, its geometry, the response.

use super::*;

#[test]
fn find_shape_by_id_matches_a_top_level_sp() {
    let target = bare_shape("slide#1", 2, "Title 1");
    let target_hex = target.id.to_hex();
    let other = bare_shape("slide#2", 3, "Other");
    let nodes = vec![ShapeNode::Shape(other), ShapeNode::Shape(target)];
    match find_shape_by_id(&nodes, &target_hex) {
        Some(ShapeSearchResult::Shape(s)) => assert_eq!(s.name, "Title 1"),
        _ => panic!("expected a Shape match"),
    }
}

/// `p:cxnSp` shares the identical `Shape` struct (see [`ShapeNode`]'s
/// own doc comment) — a connector must be just as answerable as a
/// plain `p:sp`.
#[test]
fn find_shape_by_id_matches_a_connector() {
    let target = bare_shape("slide#cxn", 5, "Connector 1");
    let target_hex = target.id.to_hex();
    let nodes = vec![ShapeNode::Connector(target)];
    match find_shape_by_id(&nodes, &target_hex) {
        Some(ShapeSearchResult::Shape(s)) => assert_eq!(s.cnvpr_id, 5),
        _ => panic!("expected a Shape match via Connector"),
    }
}

#[test]
fn find_shape_by_id_recurses_into_nested_groups() {
    let target = bare_shape("slide#inner", 7, "Inner");
    let target_hex = target.id.to_hex();
    let inner_group = bare_group("slide#g2", vec![ShapeNode::Shape(target)]);
    let outer_group = bare_group("slide#g1", vec![ShapeNode::Group(inner_group)]);
    let nodes = vec![ShapeNode::Group(outer_group)];
    match find_shape_by_id(&nodes, &target_hex) {
        Some(ShapeSearchResult::Shape(s)) => assert_eq!(s.name, "Inner"),
        _ => panic!("expected the nested Shape to be found"),
    }
}

#[test]
fn find_shape_by_id_reports_unsupported_node_kinds_honestly() {
    let pic = bare_picture("slide#pic");
    let pic_hex = pic.id.to_hex();
    let frame = bare_graphic_frame("slide#frame");
    let frame_hex = frame.id.to_hex();
    let group = bare_group("slide#grp", vec![]);
    let group_hex = group.id.to_hex();
    let nodes = vec![
        ShapeNode::Picture(pic),
        ShapeNode::GraphicFrame(frame),
        ShapeNode::Group(group),
    ];
    assert!(matches!(
        find_shape_by_id(&nodes, &pic_hex),
        Some(ShapeSearchResult::Picture(_))
    ));
    assert!(matches!(
        find_shape_by_id(&nodes, &frame_hex),
        Some(ShapeSearchResult::GraphicFrame(_))
    ));
    assert!(matches!(
        find_shape_by_id(&nodes, &group_hex),
        Some(ShapeSearchResult::Group(_))
    ));
}

#[test]
fn find_shape_by_id_returns_none_when_nothing_matches() {
    let nodes = vec![ShapeNode::Shape(bare_shape("slide#1", 2, "A"))];
    assert!(find_shape_by_id(&nodes, "0000000000000000000000000000000000").is_none());
}

#[test]
fn parse_shape_query_extracts_object_id() {
    assert_eq!(
        parse_shape_query(r#"{"kind":"shape","object_id":"abc123"}"#).unwrap(),
        "abc123"
    );
}

#[test]
fn parse_shape_query_requires_object_id() {
    let err = parse_shape_query(r#"{"kind":"shape"}"#).unwrap_err();
    assert_eq!(err.code(), 11);
    assert_eq!(err.name(), "E_QUERY");
    assert!(err.message().contains("object_id"));
}

#[test]
fn parse_shape_query_rejects_a_non_string_object_id() {
    assert!(parse_shape_query(r#"{"object_id":5}"#).is_err());
}

#[test]
fn unknown_object_error_is_e_unknown_object() {
    let err = unknown_object_error("deadbeef");
    assert_eq!(err.code(), 7);
    assert_eq!(err.name(), "E_UNKNOWN_OBJECT");
    assert!(err.message().contains("deadbeef"));
}

#[test]
fn geometry_reads_a_real_prst_geom_with_empty_av_lst() {
    // The exact span xenon-model's own lift captures for
    // `corpus/00_smoke/ascii-text.pptx`'s "TextBox 1" shape.
    let bag = bag_with_span(r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
    let geom = shape_geometry_from_sp_pr_bag(&bag);
    assert_eq!(geom.kind, "preset");
    assert_eq!(geom.preset.as_deref(), Some("rect"));
    assert!(geom.adjust.is_empty());
}

#[test]
fn geometry_reads_guides_out_of_a_non_empty_av_lst() {
    let bag = bag_with_span(
        r#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 16667"/></a:avLst></a:prstGeom>"#,
    );
    let geom = shape_geometry_from_sp_pr_bag(&bag);
    assert_eq!(geom.kind, "preset");
    assert_eq!(geom.preset.as_deref(), Some("roundRect"));
    assert_eq!(geom.adjust, vec![("adj".to_string(), 16667)]);
}

#[test]
fn geometry_reads_multiple_guides_in_document_order() {
    let bag = bag_with_span(
        r#"<a:prstGeom prst="chevron"><a:avLst><a:gd name="adj1" fmla="val 100"/><a:gd name="adj2" fmla="val 200"/></a:avLst></a:prstGeom>"#,
    );
    let geom = shape_geometry_from_sp_pr_bag(&bag);
    assert_eq!(
        geom.adjust,
        vec![("adj1".to_string(), 100), ("adj2".to_string(), 200)]
    );
}

#[test]
fn geometry_recognizes_cust_geom() {
    let bag = bag_with_span(r#"<a:custGeom><a:pathLst/></a:custGeom>"#);
    let geom = shape_geometry_from_sp_pr_bag(&bag);
    assert_eq!(geom.kind, "custom");
    assert_eq!(geom.preset, None);
    assert!(geom.adjust.is_empty());
}

#[test]
fn geometry_is_none_when_no_geometry_child_is_present() {
    // The exact state `one-title.pptx`'s "Title 1" shape's own empty
    // `<p:spPr/>` produces: no captured children at all.
    let bag = UnknownBag::default();
    let geom = shape_geometry_from_sp_pr_bag(&bag);
    assert_eq!(geom.kind, "none");
    assert_eq!(geom.preset, None);
    assert!(geom.adjust.is_empty());
}

/// A `noFill`/other non-geometry sibling entry in the same bag must
/// not be mistaken for `prstGeom`/`custGeom`, and the real geometry
/// entry must still be found regardless of its position among them.
#[test]
fn geometry_skips_unrelated_bag_entries() {
    let mut bag = UnknownBag::default();
    bag.push(xenon_xml::emit::Anchor::AtStart, br#"<a:noFill/>"#.to_vec());
    bag.push(
        xenon_xml::emit::Anchor::AtEnd,
        br#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#.to_vec(),
    );
    let geom = shape_geometry_from_sp_pr_bag(&bag);
    assert_eq!(geom.kind, "preset");
    assert_eq!(geom.preset.as_deref(), Some("ellipse"));
}

#[test]
fn xml_local_element_name_strips_the_namespace_prefix() {
    assert_eq!(
        xml_local_element_name(r#"<a:prstGeom prst="rect">"#),
        Some("prstGeom")
    );
    assert_eq!(xml_local_element_name(r#"<a:noFill/>"#), Some("noFill"));
    assert_eq!(xml_local_element_name("not xml"), None);
}

#[test]
fn xml_tag_attr_value_handles_both_quote_styles() {
    assert_eq!(
        xml_tag_attr_value(r#"<a:prstGeom prst="rect">"#, "prst"),
        Some("rect".to_string())
    );
    assert_eq!(
        xml_tag_attr_value(r#"<a:gd name='adj' fmla='val 5'/>"#, "name"),
        Some("adj".to_string())
    );
    assert_eq!(xml_tag_attr_value(r#"<a:prstGeom>"#, "prst"), None);
}

#[test]
fn shape_response_json_reports_null_xfrm_and_z_index_together() {
    let geom = ShapeGeometryView {
        kind: "none",
        preset: None,
        adjust: vec![],
    };
    let fill = ShapeFillView {
        resolved: None,
        provenance: "none".to_string(),
    };
    let json = shape_response_json(
        "abc123",
        2,
        "Orphan",
        false,
        None,
        None,
        None,
        None,
        None,
        None,
        &geom,
        &fill,
        false,
        None,
        &[],
        "/ppt/slides/slide1.xml",
    );
    assert!(json.contains("\"xfrm\":null"));
    assert!(json.contains("\"z_index\":null"));
    assert!(json.contains("\"placeholder\":null"));
}

#[test]
fn shape_response_json_reports_exact_field_shape_for_a_resolved_shape() {
    let geom = ShapeGeometryView {
        kind: "preset",
        preset: Some("rect".to_string()),
        adjust: vec![],
    };
    let fill = ShapeFillView {
        resolved: Some((0xFF, 0xFF, 0xFF, 0xFF)),
        provenance: "theme.fillStyleLst[0]".to_string(),
    };
    let xfrm = ShapeXfrmView {
        off: (838200, 365125),
        ext: (10515600, 1325563),
        rot_60kdeg: 0,
        flip_h: false,
        flip_v: false,
        provenance: "slide",
    };
    let ph = PhRef {
        ph_type: Some("title".to_string()),
        idx: None,
    };
    let diags = vec!["9900aabb00000000000000000000000".to_string()];
    let json = shape_response_json(
        "a3f09c1e5b7d2246889a0c4d1e2f3a4b",
        4,
        "Title 3",
        true,
        Some(&ph),
        Some(&xfrm),
        Some((838200, 365125, 10515600, 1325563)),
        None,
        None,
        None,
        &geom,
        &fill,
        true,
        Some(2),
        &diags,
        "/ppt/slides/slide1.xml",
    );
    assert_eq!(
        json,
        "{\"modelview_version\":\"0.1\",\"kind\":\"shape\",\
             \"object_id\":\"a3f09c1e5b7d2246889a0c4d1e2f3a4b\",\"cnvpr_id\":4,\
             \"name\":\"Title 3\",\"hidden\":true,\"placeholder\":{\"type\":\"title\",\"idx\":null},\
             \"xfrm\":{\"off\":{\"x\":838200,\"y\":365125},\
             \"ext\":{\"cx\":10515600,\"cy\":1325563},\"rot_60kdeg\":0,\
             \"flip_h\":false,\"flip_v\":false,\"provenance\":\"slide\"},\
             \"bounds\":{\"x\":838200,\"y\":365125,\"cx\":10515600,\"cy\":1325563},\"frame\":null,\"placed\":null,\"crop\":null,\
             \"geometry\":{\"kind\":\"preset\",\"preset\":\"rect\",\"adjust\":{}},\
             \"fill\":{\"resolved\":{\"kind\":\"solid\",\"srgb\":\"FFFFFF\",\"alpha\":255},\
             \"provenance\":\"theme.fillStyleLst[0]\"},\"has_text\":true,\"z_index\":2,\
             \"diagnostic_ids\":[\"9900aabb00000000000000000000000\"],\
             \"source\":{\"part\":\"/ppt/slides/slide1.xml\"}}"
    );
}
