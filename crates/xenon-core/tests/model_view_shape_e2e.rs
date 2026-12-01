//! Real end-to-end proof for [`xenon_core::engine::Engine::model_view`]'s
//! `"shape"` query kind (App L C.6.2: `shape{object_id}`; App F.372's
//! annotated response walk pins the exact field set).
//!
//! **What this file is actually for.** Every field in the `"shape"`
//! response is either read straight off a real, already-lifted
//! [`xenon_model::tree::Shape`] (`cnvpr_id`/`name`/`placeholder`), derived
//! from a real, independently-callable resolver
//! ([`xenon_layout::scene::resolve_scene_with_chain`] for `xfrm`/
//! `z_index`, [`xenon_core::theme::resolve_shape_fill_full`] for `fill`),
//! or scanned straight off the shape's own raw `p:spPr` bag (`geometry`).
//! This file proves those wires actually hold together on real corpus
//! fixtures: it queries `Engine::model_view` for a real shape's
//! `object_id` (computed the same normative way `xenon_model::object_id::
//! ObjectId::derive_shape` documents its own formula, not hand-copied from
//! a fixture dump) and checks the response against what an *independent*
//! call to the same underlying resolvers computes for the identical
//! shape — never against a value only this file invented.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_core::theme::{read_clr_map, read_color_scheme, resolve_shape_fill_full};
use xenon_layout::scene::resolve_scene_with_chain;
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_opc::container::{read_inventory, read_member_bytes, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_xml::emit::UnknownBag;
use xenon_xml::guard::XmlLimits;

fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(corpus_path(name)).unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

fn open_engine(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("open a real, valid deck through the Engine facade")
}

/// Same real container round-trip helper `model_view_diagnostics_e2e.rs`
/// already documents (duplicated for the same reason stated there: no
/// test-support crate exists in this workspace).
fn with_replaced_member(original: &[u8], target_name: &str, new_bytes: Vec<u8>) -> Vec<u8> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(original, &limits).expect("read a real fixture's inventory");
    let mut members = Vec::with_capacity(inventory.members.len());
    let mut replaced = false;
    for entry in &inventory.members {
        if entry.name_raw == target_name.as_bytes() {
            replaced = true;
            members.push(compress_member(entry.name_raw.clone(), &new_bytes));
        } else {
            let raw = read_member_raw_bytes(original, entry, &limits)
                .unwrap_or_else(|e| panic!("raw-copy member {:?}: {e}", entry.name_raw));
            members.push(RawMember {
                name: entry.name_raw.clone(),
                method: entry.method,
                crc32: entry.crc32,
                compressed: raw.bytes,
                uncompressed_size: entry.uncompressed_size,
            });
        }
    }
    assert!(
        replaced,
        "target member {target_name:?} was not found in the real archive's own inventory"
    );
    write_zip(&members).expect("reassemble a real, structurally valid ZIP/OPC container")
}

/// The B.4 shape-id formula, applied here exactly as
/// [`ObjectId::derive_shape`]'s own doc comment states it — this file
/// never hand-copies a hex string out of a fixture dump.
fn expected_shape_id(part_name: &str, cnvpr_id: u32) -> String {
    ObjectId::derive_shape(part_name, cnvpr_id).to_hex()
}

/// What the resolver says of one shape: its paint index, offset, extent,
/// rotation and the two flips.
type ResolvedShapeFacts = (usize, (i64, i64), (i64, i64), i64, bool, bool);

/// The real, independent resolution this file cross-checks
/// `model_view`'s own `"shape"` response against: open `pptx_bytes` fresh
/// (a second, separate `Package::open`, not anything `Engine` retains),
/// lift `slide_part`, resolve its slide->layout->master chain by hand, and
/// return `resolve_scene_with_chain`'s own resolved entry for `object_id`
/// plus `resolve_shape_fill_full`'s own resolved color for the same
/// shape's `p:spPr` bag — the two real resolvers App L C.6.2's own field
/// list traces back to.
struct IndependentResolution {
    resolved_shape: Option<ResolvedShapeFacts>,
    fill: Option<(u8, u8, u8, u8)>,
}

fn independently_resolve(
    pptx_bytes: &[u8],
    slide_part: &str,
    object_id: ObjectId,
) -> IndependentResolution {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(pptx_bytes, &opc_limits, &xml_limits).expect("open the real package");

    let slide_tree = package
        .part(slide_part)
        .expect("real slide part exists")
        .xml(&xml_limits)
        .expect("real slide XML parses");
    let mut diags = Vec::new();
    let lifted = lift_part(slide_tree, slide_part, &mut diags)
        .expect("lift succeeds")
        .expect("slide part is shape-bearing");

    let layout_name = package
        .rel_graph()
        .edges_from(slide_part)
        .into_iter()
        .find(|e| e.type_uri.ends_with("/slideLayout"))
        .and_then(|e| e.navigable_target())
        .map(String::from);
    let layout_tree = layout_name.as_deref().and_then(|n| {
        let part = package.part(n)?;
        let tree = part.xml(&xml_limits).ok()?;
        let mut diags = Vec::new();
        lift_part(tree, n, &mut diags)
            .ok()
            .flatten()
            .map(|l| l.tree)
    });
    let master_name = layout_name.as_deref().and_then(|ln| {
        package
            .rel_graph()
            .edges_from(ln)
            .into_iter()
            .find(|e| e.type_uri.ends_with("/slideMaster"))
            .and_then(|e| e.navigable_target())
            .map(String::from)
    });
    let master_tree = master_name.as_deref().and_then(|n| {
        let part = package.part(n)?;
        let tree = part.xml(&xml_limits).ok()?;
        let mut diags = Vec::new();
        lift_part(tree, n, &mut diags)
            .ok()
            .flatten()
            .map(|l| l.tree)
    });
    let theme_name = master_name.as_deref().and_then(|m| {
        package
            .rel_graph()
            .edges_from(m)
            .into_iter()
            .find(|e| e.type_uri.ends_with("/theme"))
            .and_then(|e| e.navigable_target())
            .map(String::from)
    });
    let theme_raw = theme_name
        .as_deref()
        .and_then(|n| package.part(n))
        .and_then(|p| p.xml(&xml_limits).ok());

    let master_map = master_name
        .as_deref()
        .and_then(|m| package.part(m))
        .and_then(|p| p.xml(&xml_limits).ok())
        .and_then(read_clr_map)
        .unwrap_or_default();
    let clr_map = xenon_core::theme::effective_clr_map(Some(slide_tree), &master_map);
    let scheme = theme_name
        .as_deref()
        .and_then(|t| package.part(t))
        .and_then(|p| p.xml(&xml_limits).ok())
        .and_then(read_color_scheme)
        .unwrap_or_default();

    let (slide_w, slide_h) = xenon_core::presentation::slide_size_emu(&package, &xml_limits)
        .unwrap_or((
            xenon_core::presentation::DEFAULT_SLIDE_W_EMU,
            xenon_core::presentation::DEFAULT_SLIDE_H_EMU,
        ));
    let scene = resolve_scene_with_chain(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        slide_w,
        slide_h,
    );
    let resolved_shape = scene
        .shapes
        .iter()
        .enumerate()
        .find(|(_, rs)| rs.id == object_id)
        .map(|(i, rs)| {
            (
                i,
                rs.local_off,
                rs.local_ext,
                rs.rot_60kdeg,
                rs.flip_h,
                rs.flip_v,
            )
        });

    // Find the same shape's own `p:spPr` bag to independently call
    // `resolve_shape_fill_full` -- a small, local recursive search over
    // the just-lifted tree (top-level only is enough for every real
    // fixture this file uses).
    fn find(
        nodes: &[xenon_model::tree::ShapeNode],
        id: ObjectId,
    ) -> Option<&xenon_model::tree::Shape> {
        for n in nodes {
            if let xenon_model::tree::ShapeNode::Shape(s)
            | xenon_model::tree::ShapeNode::Connector(s) = n
            {
                if s.id == id {
                    return Some(s);
                }
            }
        }
        None
    }
    let empty_bag = UnknownBag::default();
    let fill = find(&lifted.tree.shapes, object_id).and_then(|shape| {
        let sp_pr_bag = shape.sp_pr.as_ref().map_or(&empty_bag, |sp| &sp.unknown);
        resolve_shape_fill_full(
            &shape.unknown,
            sp_pr_bag,
            theme_raw,
            &clr_map,
            &scheme,
            None,
        )
        .map(|c| (c.r, c.g, c.b, c.a))
    });

    IndependentResolution {
        resolved_shape,
        fill,
    }
}

/// `ascii-text.pptx`'s single real shape ("TextBox 1", `cNvPr id="2"`):
/// its own `a:xfrm` (not inherited), its own `a:prstGeom prst="rect"` with
/// an empty `a:avLst`, an explicit `a:noFill`, and real, non-empty text.
/// Every field is checked against the real authored XML
/// (`tools/fixture-src/00_smoke/ascii-text/ppt/slides/slide1.xml`), and
/// `xfrm`/`fill` are additionally cross-checked against a fully
/// independent resolution.
#[test]
fn model_view_shape_matches_real_document_content_for_ascii_text_textbox() {
    let bytes = corpus_pptx("ascii-text.pptx");
    let slide_part = "/ppt/slides/slide1.xml";
    let object_id = expected_shape_id(slide_part, 2);

    let mut engine = open_engine(&bytes);
    let response = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{object_id}"}}"#))
        .expect("query a real shape's object_id");

    assert!(
        response.contains(r#""modelview_version":"0.1","kind":"shape""#),
        "{response}"
    );
    assert!(
        response.contains(&format!(r#""object_id":"{object_id}""#)),
        "{response}"
    );
    assert!(response.contains(r#""cnvpr_id":2"#), "{response}");
    assert!(response.contains(r#""name":"TextBox 1""#), "{response}");
    assert!(response.contains(r#""placeholder":null"#), "{response}");
    assert!(
        response.contains(
            r#""xfrm":{"off":{"x":914400,"y":914400},"ext":{"cx":6096000,"cy":1143000},"rot_60kdeg":0,"flip_h":false,"flip_v":false,"provenance":"slide"}"#
        ),
        "{response}"
    );
    assert!(
        response.contains(r#""geometry":{"kind":"preset","preset":"rect","adjust":{}}"#),
        "{response}"
    );
    assert!(
        response.contains(r#""fill":{"resolved":null,"provenance":"none"}"#),
        "an explicit <a:noFill/> resolves to nothing at this scope: {response}"
    );
    assert!(response.contains(r#""has_text":true"#), "{response}");
    assert!(
        response.contains(r#""z_index":0"#),
        "the only shape on the slide: {response}"
    );
    assert!(response.contains(r#""diagnostic_ids":[]"#), "{response}");
    assert!(
        response.contains(r#""source":{"part":"/ppt/slides/slide1.xml"}"#),
        "{response}"
    );

    // Cross-check against a fully independent resolution.
    let oid = ObjectId::derive_shape(slide_part, 2);
    let independent = independently_resolve(&bytes, slide_part, oid);
    let (z, off, ext, rot, fh, fv) = independent
        .resolved_shape
        .expect("resolve_scene_with_chain must independently resolve this shape too");
    assert_eq!(z, 0);
    assert_eq!(off, (914400, 914400));
    assert_eq!(ext, (6096000, 1143000));
    assert_eq!(rot, 0);
    assert!(!fh && !fv);
    assert_eq!(
        independent.fill, None,
        "resolve_shape_fill_full must independently agree that nothing resolves"
    );
}

/// `anim-timing.pptx`'s two real shapes on slide 1: "Title 1" (a `title`
/// placeholder with NO matching layout/master placeholder at all --
/// `anim-timing`'s own layout and master are both empty `spTree`s, see
/// `tools/fixture-src/00_smoke/anim-timing/ppt/slideLayouts/
/// slideLayout1.xml` -- so its `xfrm`/`z_index` must both be `null`, the
/// "diagnosed or skipped, never a fabricated origin" rule), and
/// "Rectangle 2" (its own real `a:xfrm`, no placeholder, real empty text).
/// Because "Title 1" never resolves into the scene at all, "Rectangle 2"
/// is the *only* entry `resolve_scene_with_chain` ever places -- proving
/// `z_index` reflects the resolved scene's own position, not raw document
/// order (document order would have called it z_index 1).
#[test]
fn model_view_shape_reports_null_xfrm_for_an_orphaned_placeholder_and_correct_z_index_for_its_sibling(
) {
    let bytes = corpus_pptx("anim-timing.pptx");
    let slide_part = "/ppt/slides/slide1.xml";

    let mut engine = open_engine(&bytes);

    let title_id = expected_shape_id(slide_part, 2);
    let title_response = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{title_id}"}}"#))
        .expect("query the orphaned title placeholder");
    assert!(
        title_response.contains(r#""name":"Title 1""#),
        "{title_response}"
    );
    assert!(
        title_response.contains(r#""placeholder":{"type":"title","idx":null}"#),
        "{title_response}"
    );
    assert!(
        title_response.contains(r#""xfrm":null"#),
        "no matching layout/master placeholder exists in this real fixture: {title_response}"
    );
    assert!(
        title_response.contains(r#""z_index":null"#),
        "xfrm and z_index must be null together: {title_response}"
    );
    assert!(
        title_response.contains(r#""has_text":true"#),
        "{title_response}"
    );

    let rect_id = expected_shape_id(slide_part, 3);
    let rect_response = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{rect_id}"}}"#))
        .expect("query the real Rectangle 2 shape");
    assert!(
        rect_response.contains(r#""name":"Rectangle 2""#),
        "{rect_response}"
    );
    assert!(
        rect_response.contains(r#""placeholder":null"#),
        "{rect_response}"
    );
    assert!(
        rect_response.contains(
            r#""xfrm":{"off":{"x":1000000,"y":3000000},"ext":{"cx":2000000,"cy":1000000},"rot_60kdeg":0,"flip_h":false,"flip_v":false,"provenance":"slide"}"#
        ),
        "{rect_response}"
    );
    assert!(
        rect_response.contains(r#""z_index":0"#),
        "Rectangle 2 is the ONLY shape that resolves into the scene (Title 1 is skipped), \
         so it must be z_index 0, not 1: {rect_response}"
    );
    assert!(
        rect_response.contains(r#""has_text":false"#),
        "a bare <a:endParaRPr/> paragraph carries no run: {rect_response}"
    );
    assert!(
        rect_response.contains(r#""geometry":{"kind":"preset","preset":"rect","adjust":{}}"#),
        "{rect_response}"
    );

    // Cross-check both against the independent resolver.
    let independent_title =
        independently_resolve(&bytes, slide_part, ObjectId::derive_shape(slide_part, 2));
    assert_eq!(independent_title.resolved_shape, None);
    let independent_rect =
        independently_resolve(&bytes, slide_part, ObjectId::derive_shape(slide_part, 3));
    assert_eq!(
        independent_rect.resolved_shape,
        Some((
            0,
            (1_000_000, 3_000_000),
            (2_000_000, 1_000_000),
            0,
            false,
            false
        ))
    );
}

/// `one-title.pptx`'s single real shape ("Title 1"): no own `a:xfrm`, but
/// its layout (`tools/fixture-src/00_smoke/one-title/ppt/slideLayouts/
/// slideLayout1.xml`) has a *matching* title placeholder with a real
/// `a:xfrm` -- so `provenance` must read `"layout"`, and the inherited
/// numbers must be exactly the layout's own authored `off`/`ext`, not the
/// slide's (which has none) or a fabricated default.
#[test]
fn model_view_shape_inherits_xfrm_from_the_real_matching_layout_placeholder() {
    let bytes = corpus_pptx("one-title.pptx");
    let slide_part = "/ppt/slides/slide1.xml";
    let object_id = expected_shape_id(slide_part, 2);

    let mut engine = open_engine(&bytes);
    let response = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{object_id}"}}"#))
        .expect("query the real Title 1 placeholder");

    assert!(
        response.contains(
            r#""xfrm":{"off":{"x":914400,"y":457200},"ext":{"cx":10363200,"cy":1143000},"rot_60kdeg":0,"flip_h":false,"flip_v":false,"provenance":"layout"}"#
        ),
        "the layout's own real Title 1 placeholder xfrm, at PlaceholderLevel::Layout: {response}"
    );
    assert!(response.contains(r#""z_index":0"#), "{response}");

    let independent =
        independently_resolve(&bytes, slide_part, ObjectId::derive_shape(slide_part, 2));
    assert_eq!(
        independent.resolved_shape,
        Some((0, (914400, 457200), (10363200, 1143000), 0, false, false))
    );
}

/// A real diagnostic, correlated to the real shape it was raised against:
/// the same off-slide-shape injection technique
/// `model_view_diagnostics_e2e.rs` uses, but here proving the `"shape"`
/// kind's own `diagnostic_ids` field -- not the `"diagnostics"` kind --
/// correctly narrows to the diagnostics whose `object_id` equals the
/// queried shape's, on a real `verify()`-produced report.
#[test]
fn model_view_shape_diagnostic_ids_matches_a_real_off_slide_finding_on_this_shape_only() {
    let original = corpus_pptx("ascii-text.pptx");
    let slide_part_raw = "ppt/slides/slide1.xml"; // OPC member name form (no leading slash)
    let limits = OpcLimits::default();
    let inventory = read_inventory(&original, &limits).expect("read the real fixture's inventory");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw == slide_part_raw.as_bytes())
        .expect("ascii-text.pptx has a slide1.xml member");
    let xml_bytes = read_member_bytes(&original, entry, &limits)
        .expect("decode the real slide1.xml")
        .bytes;
    let xml = String::from_utf8(xml_bytes).expect("slide1.xml is UTF-8");
    // Push the real TextBox 1 shape (cNvPr id="2") off the negative-x edge
    // -- same off-slide-defect shape the diagnostics e2e suite injects,
    // applied here to the *real, already-authored* shape instead of a
    // freshly-inserted one, so its ObjectId is the same one `model_view`
    // computes for the un-mutated fixture.
    let mutated = xml.replacen(
        r#"<a:off x="914400" y="914400"/>"#,
        r#"<a:off x="-9144000" y="914400"/>"#,
        1,
    );
    assert_ne!(mutated, xml, "the injection must actually change the bytes");
    let derived = with_replaced_member(&original, slide_part_raw, mutated.into_bytes());

    let mut engine = open_engine(&derived);
    let report = engine.verify("{}").expect("verify the derived deck");
    assert_eq!(
        report.matches(r#""class":"off-slide""#).count(),
        1,
        "exactly one shape was pushed off slide: {report}"
    );
    // This shape's own run also authors no direct `a:latin`, so it also
    // inherits `ascii-text.pptx`'s own real theme minor-latin slot
    // (`Calibri`) and genuinely substitutes to Carlito -- a second, real,
    // separate diagnostic `detect_font_substitution` reports against this
    // *same* `object_id`, alongside the off-slide finding. `diagnostic_ids`
    // therefore names two ids, not one.
    assert_eq!(
        report.matches(r#""class":"font-substitution""#).count(),
        1,
        "the same shape's own inherited Calibri genuinely substitutes to Carlito: {report}"
    );

    let object_id = expected_shape_id("/ppt/slides/slide1.xml", 2);
    let response = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{object_id}"}}"#))
        .expect("query the now off-slide shape");
    assert!(
        !response.contains(r#""diagnostic_ids":[]"#),
        "the real off-slide diagnostic on THIS shape must be listed: {response}"
    );
    // Extract every id this response names (plural now: off-slide AND
    // font-substitution both key on this same shape's object_id) and
    // confirm each is a verbatim substring of the real verify() report --
    // the same byte-identity proof `model_view_diagnostics_e2e.rs` makes
    // for the "diagnostics" kind, here for the "shape" kind's own
    // correlation. A naive "grab up to the first `]`" extraction would
    // silently treat a two-element array as one comma-glued id; splitting
    // on `,` at this flat (no nested braces/brackets) array level avoids
    // that.
    let ids_start = response
        .find(r#""diagnostic_ids":["#)
        .expect("diagnostic_ids array")
        + r#""diagnostic_ids":["#.len();
    let ids_end = response[ids_start..]
        .find(']')
        .expect("diagnostic_ids array close")
        + ids_start;
    let ids_json = &response[ids_start..ids_end];
    assert!(!ids_json.is_empty(), "{response}");
    let ids: Vec<&str> = ids_json.split(',').map(|s| s.trim_matches('"')).collect();
    assert_eq!(
        ids.len(),
        2,
        "this shape carries exactly two real diagnostics (off-slide, font-substitution): {response}"
    );
    for id in &ids {
        assert!(
            report.contains(&format!(r#""diagnostic_id":"{id}""#)),
            "the shape response's diagnostic_id must be a real id out of the verify() report:\n\
             id: {id}\nreport: {report}"
        );
    }
}

/// App L C.6.2's `E_UNKNOWN_OBJECT`: a well-formed but non-existent
/// `object_id`, against a real, opened deck.
#[test]
fn model_view_shape_unknown_object_id_is_e_unknown_object() {
    let mut engine = open_engine(&corpus_pptx("ascii-text.pptx"));
    let err = engine
        .model_view(r#"{"kind":"shape","object_id":"00000000000000000000000000000000"}"#)
        .expect_err("a well-formed but non-existent object_id must be rejected");
    assert_eq!(err.code(), 7);
    assert_eq!(err.name(), "E_UNKNOWN_OBJECT");
}

/// A `"shape"` query with no `object_id` field at all is a malformed
/// request (App L C.6.2: `E_QUERY`), not a panic or a silent `E_UNKNOWN_
/// OBJECT`.
#[test]
fn model_view_shape_missing_object_id_is_e_query() {
    let mut engine = open_engine(&corpus_pptx("ascii-text.pptx"));
    let err = engine
        .model_view(r#"{"kind":"shape"}"#)
        .expect_err("a shape query with no object_id must be rejected");
    assert_eq!(err.code(), 11);
    assert_eq!(err.name(), "E_QUERY");
}
