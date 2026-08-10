//! App K B.9's 187-preset table, this slice's still-tiny opening corner:
//! which `p:spPr/a:prstGeom@prst` a shape declares, mapped to the
//! [`xenon_raster::scene::PathKind`] the raster backend can actually
//! paint distinctly (currently nine distinct geometries, thirteen
//! recognized `@prst` strings once aliases are counted — see that type's
//! own doc comment for the full scope statement and, in particular, why
//! `flowChartConnector`/`flowChartOr`/`flowChartSummingJunction` map onto
//! the identical `Ellipse` geometry, and `flowChartDecision` onto
//! `Diamond`, rather than getting their own `PathKind` variants each:
//! ECMA-376 defines each of those flowchart presets' own *filled* region
//! as literally the same path `ellipse`/`diamond` already use).
//! Everything else (`custGeom`, any of the other ~174 presets, or no
//! `prstGeom` at all) resolves to `PathKind::Rect` — the bounding box, an
//! honest under-approximation, never a fabricated outline.
//!
//! Same posture as [`crate::theme`]: `a:prstGeom` is not in
//! `xenon-model`'s P0 typed subset (it stays in `p:spPr`'s
//! `UnknownBag`), so this module scans the already-captured bag entry
//! rather than re-parsing the part's XML.

use xenon_model::object_id::ObjectId;
use xenon_model::tree::{ShapeNode, ShapeTree};
use xenon_raster::scene::PathKind;
use xenon_xml::emit::UnknownBag;

/// Scan a shape's `p:spPr` [`UnknownBag`] for its `a:prstGeom` child and
/// map its `@prst` to a [`PathKind`]. `None` if there is no `a:prstGeom`
/// at all (a legal, if unusual, state — e.g. a shape relying entirely on
/// a style-matrix effect reference); callers that need a kind regardless
/// should default to [`PathKind::Rect`] on `None`, same as
/// [`shape_path_kind`] does.
#[must_use]
pub fn prst_geom_kind(sp_pr_bag: &UnknownBag) -> Option<PathKind> {
    let prst_geom_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"prstGeom".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(prst_geom_bytes).ok()?;
    let prst = extract_own_attr(text, 0, "prst")?;
    Some(match prst.as_str() {
        // `flowChartConnector`'s own ECMA-376 preset-geometry definition
        // is the identical inscribed-circle path as `ellipse`. Verified
        // this round (against a real `presetShapeDefinitions.xml` copy,
        // see `xenon_raster::scene`'s own module doc comment for the
        // exact provenance note): `flowChartOr`/`flowChartSummingJunction`
        // both fill the *identical* inscribed-ellipse path too — each is
        // three sub-paths (the fill, `stroke="false"`; an internal `+`/
        // `x` decoration, `fill="none"`; and a stroke-only outline
        // repeat) and the fill sub-path is four `arcTo`s summing a full
        // circle, byte-for-byte the same guide-free arc geometry
        // `ellipse` itself uses — so the alias is exact for the filled
        // region; only the internal decoration line is honestly omitted
        // (this crate paints no internal flowchart glyphs, the same
        // scope this module's own doc comment already states for
        // `flowChartPredefinedProcess`'s internal bars).
        "ellipse" | "flowChartConnector" | "flowChartOr" | "flowChartSummingJunction" => {
            PathKind::Ellipse
        }
        // `flowChartDecision`'s own definition is the identical
        // edge-midpoint rhombus path as `diamond`.
        "diamond" | "flowChartDecision" => PathKind::Diamond,
        "rtTriangle" => PathKind::RightTriangle,
        "triangle" => PathKind::Triangle,
        // Four more no-`avLst` flowchart presets, each its own distinct
        // fixed polygon (verified this round — see
        // `xenon_raster::scene::PathKind`'s own doc comment for each
        // one's exact source vertices and provenance).
        "flowChartInputOutput" => PathKind::FlowChartInputOutput,
        "flowChartManualOperation" => PathKind::FlowChartManualOperation,
        "flowChartPreparation" => PathKind::FlowChartPreparation,
        "flowChartManualInput" => PathKind::FlowChartManualInput,
        _ => PathKind::Rect,
    })
}

/// [`prst_geom_kind`], defaulted to [`PathKind::Rect`] when absent or
/// unparseable — the convenience callers building a `(id, PathKind)`
/// table actually want (no `prstGeom` is not a failure, just "rect").
#[must_use]
pub fn shape_path_kind(sp_pr_bag: &UnknownBag) -> PathKind {
    prst_geom_kind(sp_pr_bag).unwrap_or(PathKind::Rect)
}

/// Every shape in `tree` whose `prstGeom` resolves to something other
/// than the default [`PathKind::Rect`] (i.e. currently: every `ellipse`)
/// — deliberately not a full `(id, kind)` table for every shape, since
/// [`xenon_raster::scene::build_scene_with_kinds`] already treats
/// "absent from the table" as `Rect`, so listing rect shapes explicitly
/// would be redundant work for the same result. Descends into groups
/// (a group's children may have their own `prstGeom` independent of the
/// group's).
#[must_use]
pub fn slide_path_kinds(tree: &ShapeTree) -> Vec<(ObjectId, PathKind)> {
    let mut out = Vec::new();
    collect_kinds(&tree.shapes, &mut out);
    out
}

fn collect_kinds(nodes: &[ShapeNode], out: &mut Vec<(ObjectId, PathKind)>) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    if let Some(kind) = prst_geom_kind(&sp_pr.unknown) {
                        if kind != PathKind::Rect {
                            out.push((s.id, kind));
                        }
                    }
                }
            }
            ShapeNode::Group(g) => collect_kinds(&g.children, out),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// Every [`ShapeNode::GraphicFrame`] id in `tree` (descending into groups)
/// -- shapes that must never receive a painted fill or stroke.
///
/// `CT_GraphicalObjectFrame` (ECMA's underlying type for `p:graphicFrame`)
/// has no `p:spPr` at all -- not "empty", *absent* -- so there is no
/// fill/line property a `GraphicFrame` could ever carry, in this deck or
/// any other (see [`xenon_model::tree::GraphicFrame`]'s own doc comment).
/// That is categorically different from e.g. [`ShapeNode::Picture`], whose
/// underlying `CT_Picture` *does* have a real `p:spPr` (this engine simply
/// doesn't resolve a picture's own stroke yet, a scoped-and-documented
/// gap elsewhere, not a structural impossibility) -- so only `GraphicFrame`
/// belongs in this list. A renderer that paints the resolved-geometry
/// hairline default for every shape regardless of kind (the pre-this-fix
/// behavior [`crate::render::render_slide_png_with_theme`] had) fabricates
/// pixels for a node type the model layer itself documents as paint-less;
/// this is the id list that lets the render path skip those shapes
/// specifically while still resolving (and exposing) their geometry.
#[must_use]
pub fn slide_unpaintable_ids(tree: &ShapeTree) -> Vec<ObjectId> {
    let mut out = Vec::new();
    collect_unpaintable(&tree.shapes, &mut out);
    out
}

fn collect_unpaintable(nodes: &[ShapeNode], out: &mut Vec<ObjectId>) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => out.push(gf.id),
            ShapeNode::Group(g) => collect_unpaintable(&g.children, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// Recognized `a:graphicData@uri` for `p:oleObj`-bearing OLE/embedded-
/// object graphic frames (ECMA-376's own registered graphic-type URI for
/// this kind) — the one [`GraphicFrame`] "unpaintable" sub-kind (see
/// [`slide_unpaintable_ids`]'s own doc comment) SPEC-17's own asset-class
/// table calls for an explicit "framed placeholder (GraphicFrame bounds)"
/// instead of silence (its "OLE/embedded objects" row). Recognized purely
/// from this already-mined [`xenon_model::tree::GraphicRef::uri`] string —
/// never by inspecting the OLE payload itself, which stays preserved-
/// opaque per that same table row ("placeholder render = bounds + type
/// label from the relationship, never from parsing the payload").
///
/// [`GraphicFrame`]: xenon_model::tree::GraphicFrame
pub const OLE_OBJECT_GRAPHIC_DATA_URI: &str =
    "http://schemas.openxmlformats.org/presentationml/2006/ole";

/// Every [`ShapeNode::GraphicFrame`] id in `tree` (descending into groups)
/// whose own `graphic_ref.uri` is exactly [`OLE_OBJECT_GRAPHIC_DATA_URI`]
/// — a strict *subset* of [`slide_unpaintable_ids`]'s own return value
/// (every id returned here also appears there: every `GraphicFrame` is
/// unpaintable by the bare stroke/fill mechanism that function's own doc
/// comment explains, OLE-classified ones included). The render pipeline
/// (`xenon_core::render::resolve_slide_render_inputs`) uses this narrower
/// list to keep *these specific* shapes in the scene rather than dropping
/// them outright the way every other `GraphicFrame` kind still is, routing
/// them instead to `xenon_raster`'s own dedicated OLE-placeholder paint
/// step. A `graphic_ref` that is `None` or names some other URI (chart,
/// SmartArt, table, an unrecognized extension, an absent/unparseable
/// `a:graphicData@uri`, ...) is never returned here — those keep today's
/// pre-existing "resolved geometry, never painted" behavior completely
/// unchanged; this function's whole job is picking out the one sub-kind
/// this round adds explicit placeholder rendering for, not reclassifying
/// every `GraphicFrame` kind at once.
#[must_use]
pub fn slide_ole_object_ids(tree: &ShapeTree) -> Vec<ObjectId> {
    let mut out = Vec::new();
    collect_ole_objects(&tree.shapes, &mut out);
    out
}

fn collect_ole_objects(nodes: &[ShapeNode], out: &mut Vec<ObjectId>) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => {
                if gf
                    .graphic_ref
                    .as_ref()
                    .is_some_and(|r| r.uri == OLE_OBJECT_GRAPHIC_DATA_URI)
                {
                    out.push(gf.id);
                }
            }
            ShapeNode::Group(g) => collect_ole_objects(&g.children, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// Local element name PowerPoint uses to mark a `p:pic` as a video
/// (ECMA-376's `EG_Media` choice group inside `CT_ApplicationNonVisualDrawingProps`
/// / `p:nvPicPr/p:nvPr`): `a:videoFile`, carrying the video relationship
/// id on its own `r:link`. Confirmed against a real captured fixture this
/// round (`Test_Examples/pptx/poi_EmbeddedVideo.pptx`'s own
/// `ppt/slides/slide1.xml`: `<p:nvPr><a:videoFile r:link="rId2"/>…`) —
/// namespaced `a:` (drawingml), *not* `p:` like its `p:nvPr`/`p:ph`
/// siblings, a detail easy to get wrong by guessing rather than checking a
/// real file.
const VIDEO_FILE_LOCAL_NAME: &[u8] = b"videoFile";

/// Every [`ShapeNode::Picture`] id in `tree` (descending into groups)
/// whose own `p:nvPicPr` bag entry carries a nested [`VIDEO_FILE_LOCAL_NAME`]
/// marker — SPEC-17's "Video" asset-class row / the v1.9 "Video/audio"
/// per-format-policy subsection ("the stored `p:videoFile`/`p:audioFile`
/// relationship... are preserved; v0.1 renders the placeholder glyph +
/// bounds (never the posterFrame pixels -- that would require decode)").
/// Before this function existed, a video-bearing `p:pic` was resolved and
/// painted exactly like any other picture: its `p:blipFill`'s poster-frame
/// blip (a real, often-decodable PNG/JPEG) went through the ordinary
/// image-decode dispatch, so a video was **indistinguishable from an
/// ordinary picture** in the rendered output (`docs/Gaps.tex`'s own SPEC-17
/// finding) — this is the recognition half that lets the raster layer
/// route these shapes to a dedicated placeholder instead.
///
/// Detected purely by scanning the already-captured `p:nvPicPr` bag
/// entry's raw bytes for a nested element with this local name (never
/// re-parsing the part's XML, same posture [`prst_geom_kind`]'s own doc
/// comment already establishes for this module) — `a:videoFile`'s own
/// `r:link` target is never resolved or fetched here (MEDIA-REQ-6:
/// external media links are never fetched; this function only needs the
/// marker's *presence*, not its value, to decide which placeholder a
/// picture routes to).
///
/// A picture with no `p:nvPicPr` bag entry at all, or one whose bytes
/// don't contain the marker, is never returned here — keeps today's
/// pre-existing "resolve+paint the poster image like any other picture"
/// behavior completely unchanged for every non-video `p:pic`.
#[must_use]
pub fn slide_video_object_ids(tree: &ShapeTree) -> Vec<ObjectId> {
    let mut out = Vec::new();
    collect_video_objects(&tree.shapes, &mut out);
    out
}

fn collect_video_objects(nodes: &[ShapeNode], out: &mut Vec<ObjectId>) {
    for node in nodes {
        match node {
            ShapeNode::Picture(p) => {
                if picture_is_video(&p.unknown) {
                    out.push(p.id);
                }
            }
            ShapeNode::Group(g) => collect_video_objects(&g.children, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// `true` iff one of `unknown`'s bag entries is itself a whole `p:nvPicPr`
/// subtree (the only place [`build_pic`](xenon_model::lift) ever puts it —
/// `p:pic`'s only *typed* child is `p:spPr`, so `p:nvPicPr` always lands in
/// the bag verbatim, full subtree included) and that entry's bytes contain
/// a nested [`VIDEO_FILE_LOCAL_NAME`] element anywhere within.
fn picture_is_video(unknown: &UnknownBag) -> bool {
    unknown
        .entries()
        .iter()
        .filter(|e| element_local_name(&e.bytes) == Some(b"nvPicPr".as_slice()))
        .any(|e| contains_nested_element(&e.bytes, VIDEO_FILE_LOCAL_NAME))
}

/// Scan `blob` (an already-materialized, already-bounded single bag
/// entry's own bytes — never a whole part's XML, and never a second,
/// unbounded re-parse of the source document) for any nested `<…>` open
/// tag whose local (prefix-stripped) name equals `local_name`, at any
/// depth. A plain linear byte scan for `<` starts, re-using
/// [`element_local_name`]'s own start-of-tag parsing at each candidate
/// offset; a closing tag (`</…>`) never matches (`element_local_name`
/// returns `Some(b"")` for one, which cannot equal a non-empty
/// `local_name`), so this can only ever find real open/self-closing
/// element tags, never a coincidental substring inside an attribute value
/// (XML forbids a literal, unescaped `<` inside one).
fn contains_nested_element(blob: &[u8], local_name: &[u8]) -> bool {
    let mut i = 0;
    while i < blob.len() {
        if blob[i] == b'<' && element_local_name(&blob[i..]) == Some(local_name) {
            return true;
        }
        i += 1;
    }
    false
}

/// The local (prefix-stripped) element name of one `<tag …>`-starting
/// byte span, or `None` if `bytes` does not start with a `<` tag open.
/// Same helper as `crate::theme`'s (kept separate rather than shared —
/// both are tiny, single-purpose, and a future `xenon-model` typed read
/// path retires both raw-XML halves together, per each module's own
/// scope note).
fn element_local_name(bytes: &[u8]) -> Option<&[u8]> {
    let rest = bytes.strip_prefix(b"<")?;
    let end = rest.iter().position(|&b| {
        b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b'/' || b == b'>'
    })?;
    let name = &rest[..end];
    Some(match name.iter().rposition(|&b| b == b':') {
        Some(colon) => &name[colon + 1..],
        None => name,
    })
}

/// The value of `attr` on the tag opening at `tag_start` (0 = the whole
/// span starts with the tag, as `prst_geom_kind` calls it — `a:prstGeom`
/// is always the root of its own captured span).
fn extract_own_attr(text: &str, tag_start: usize, attr: &str) -> Option<String> {
    let attrs_end = text[tag_start..].find(['>', '/'])? + tag_start;
    let tag_text = &text[tag_start..attrs_end];
    let needle = format!("{attr}=\"");
    let attr_start = tag_text.find(&needle)? + needle.len();
    let rest = &tag_text[attr_start..];
    let attr_end = rest.find('"')?;
    Some(rest[..attr_end].to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_model::tree::{ChildRef, Picture, Shape, SpPr};
    use xenon_xml::emit::Anchor;

    fn at() -> ChildRef {
        ChildRef {
            ordinal: 0,
            node: 0,
        }
    }

    fn bag_with(xml: &[u8]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    #[test]
    fn prst_geom_kind_reads_ellipse() {
        let bag = bag_with(br#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&bag), Some(PathKind::Ellipse));
    }

    #[test]
    fn prst_geom_kind_reads_rect_and_other_presets_as_rect() {
        let rect_bag = bag_with(br#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&rect_bag), Some(PathKind::Rect));
        let star_bag = bag_with(br#"<a:prstGeom prst="star5"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&star_bag), Some(PathKind::Rect));
    }

    #[test]
    fn prst_geom_kind_reads_diamond() {
        let bag = bag_with(br#"<a:prstGeom prst="diamond"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&bag), Some(PathKind::Diamond));
    }

    #[test]
    fn prst_geom_kind_reads_right_triangle() {
        let bag = bag_with(br#"<a:prstGeom prst="rtTriangle"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&bag), Some(PathKind::RightTriangle));
    }

    #[test]
    fn prst_geom_kind_reads_triangle() {
        let bag = bag_with(br#"<a:prstGeom prst="triangle"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&bag), Some(PathKind::Triangle));
    }

    /// `flowChartConnector`/`flowChartDecision` reuse `ellipse`/`diamond`'s
    /// own geometry verbatim (see this module's own doc comment) rather
    /// than getting a dedicated `PathKind` variant each.
    #[test]
    fn prst_geom_kind_reads_flow_chart_synonyms_onto_their_shared_geometry() {
        let connector =
            bag_with(br#"<a:prstGeom prst="flowChartConnector"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&connector), Some(PathKind::Ellipse));
        let decision = bag_with(br#"<a:prstGeom prst="flowChartDecision"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&decision), Some(PathKind::Diamond));
    }

    /// Round-2 addition: `flowChartOr`/`flowChartSummingJunction` are two
    /// *more* flowchart presets whose own filled region is the identical
    /// inscribed-ellipse arc geometry `ellipse`/`flowChartConnector`
    /// already paint (verified against a real `presetShapeDefinitions.xml`
    /// copy this round — see this module's own doc comment on the
    /// `match` arm itself for the exact provenance).
    #[test]
    fn prst_geom_kind_reads_the_second_pair_of_ellipse_synonyms() {
        let or_bag = bag_with(br#"<a:prstGeom prst="flowChartOr"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&or_bag), Some(PathKind::Ellipse));
        let summing_junction =
            bag_with(br#"<a:prstGeom prst="flowChartSummingJunction"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&summing_junction), Some(PathKind::Ellipse));
    }

    /// Round-2 addition: four more no-`avLst` flowchart presets, each its
    /// own distinct fixed polygon (see `xenon_raster::scene::PathKind`'s
    /// own doc comment for each one's verified source vertices) — this
    /// pins each preset name to its *own specific* `PathKind`, not just
    /// "some non-`Rect` kind", so a bug that collapsed all four onto one
    /// variant (or mixed up which name maps to which) would fail here.
    #[test]
    fn prst_geom_kind_reads_each_new_flow_chart_polygon_to_its_own_distinct_kind() {
        let input_output =
            bag_with(br#"<a:prstGeom prst="flowChartInputOutput"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&input_output),
            Some(PathKind::FlowChartInputOutput)
        );
        let manual_operation =
            bag_with(br#"<a:prstGeom prst="flowChartManualOperation"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&manual_operation),
            Some(PathKind::FlowChartManualOperation)
        );
        let preparation =
            bag_with(br#"<a:prstGeom prst="flowChartPreparation"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&preparation),
            Some(PathKind::FlowChartPreparation)
        );
        let manual_input =
            bag_with(br#"<a:prstGeom prst="flowChartManualInput"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&manual_input),
            Some(PathKind::FlowChartManualInput)
        );
    }

    #[test]
    fn prst_geom_kind_none_without_a_prst_geom_element() {
        let bag = bag_with(br#"<a:custGeom><a:avLst/></a:custGeom>"#);
        assert_eq!(prst_geom_kind(&bag), None);
    }

    #[test]
    fn shape_path_kind_defaults_to_rect_when_absent() {
        let bag = bag_with(br#"<a:custGeom><a:avLst/></a:custGeom>"#);
        assert_eq!(shape_path_kind(&bag), PathKind::Rect);
    }

    fn shape_node(id_key: &str, prst_geom: Option<&[u8]>) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: prst_geom.map_or_else(UnknownBag::new, bag_with),
                at: at(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    #[test]
    fn slide_path_kinds_lists_only_non_rect_shapes() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("a#1", Some(br#"<a:prstGeom prst="rect"/>"#)),
                shape_node("a#2", Some(br#"<a:prstGeom prst="ellipse"/>"#)),
                shape_node("a#3", None),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let kinds = slide_path_kinds(&tree);
        assert_eq!(kinds, vec![(ObjectId::from_key("a#2"), PathKind::Ellipse)]);
    }

    /// STRUCTURE/ORDER, not just presence: five shapes, five *distinct*
    /// non-default kinds (including both `flowChart*` synonyms) in
    /// document order, interleaved with rect/no-`prstGeom` shapes that
    /// must be excluded -- a bug that e.g. always returned the first
    /// distinct kind it found for every subsequent shape too (an
    /// "overwriting" bug in the sense this project's own standing rules
    /// name: a later shape's own real, different value silently getting
    /// clobbered by an earlier one that happened to already be resolved)
    /// would still pass a test that only checked "the vector is
    /// non-empty" or "contains at least one Diamond".
    #[test]
    fn slide_path_kinds_distinguishes_every_new_kind_at_its_own_document_position() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("a#1", Some(br#"<a:prstGeom prst="triangle"/>"#)),
                shape_node("a#2", Some(br#"<a:prstGeom prst="rect"/>"#)),
                shape_node("a#3", Some(br#"<a:prstGeom prst="diamond"/>"#)),
                shape_node("a#4", Some(br#"<a:prstGeom prst="rtTriangle"/>"#)),
                shape_node("a#5", None),
                shape_node("a#6", Some(br#"<a:prstGeom prst="flowChartConnector"/>"#)),
                shape_node("a#7", Some(br#"<a:prstGeom prst="flowChartDecision"/>"#)),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let kinds = slide_path_kinds(&tree);
        assert_eq!(
            kinds,
            vec![
                (ObjectId::from_key("a#1"), PathKind::Triangle),
                (ObjectId::from_key("a#3"), PathKind::Diamond),
                (ObjectId::from_key("a#4"), PathKind::RightTriangle),
                (ObjectId::from_key("a#6"), PathKind::Ellipse),
                (ObjectId::from_key("a#7"), PathKind::Diamond),
            ],
            "each shape must keep its own document position and its own \
             specific, distinct kind -- rect/no-prstGeom shapes excluded, \
             every other shape's own value distinct and correct"
        );
    }

    fn graphic_frame_node(id_key: &str) -> ShapeNode {
        graphic_frame_node_with_uri(id_key, None)
    }

    fn graphic_frame_node_with_uri(id_key: &str, uri: Option<&str>) -> ShapeNode {
        ShapeNode::GraphicFrame(xenon_model::tree::GraphicFrame {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            xfrm: None,
            graphic_ref: uri.map(|u| xenon_model::tree::GraphicRef { uri: u.to_string() }),
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    fn group_node(id_key: &str, children: Vec<ShapeNode>) -> ShapeNode {
        ShapeNode::Group(xenon_model::tree::GroupShape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            grp_sp_pr: None,
            children,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    #[test]
    fn slide_unpaintable_ids_lists_only_graphic_frames_including_nested_in_groups() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("a#1", Some(br#"<a:prstGeom prst="rect"/>"#)),
                graphic_frame_node("a#2"),
                group_node(
                    "a#3",
                    vec![graphic_frame_node("a#4"), shape_node("a#5", None)],
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let mut ids = slide_unpaintable_ids(&tree);
        ids.sort();
        let mut expected = vec![ObjectId::from_key("a#2"), ObjectId::from_key("a#4")];
        expected.sort();
        assert_eq!(ids, expected);
    }

    /// STRUCTURE, not just presence: five graphic frames -- one OLE, one
    /// chart, one with no `graphic_ref` at all, one OLE nested inside a
    /// group, one whose `uri` is a near-miss (same string plus a trailing
    /// character) -- interleaved with an ordinary shape. Only the two
    /// genuinely-OLE ids may come back, and the "OLE nested in a group"
    /// case proves group descent actually reaches this classification (an
    /// implementation that only checked `tree.shapes` top-level entries
    /// would still pass a test with no nested case).
    #[test]
    fn slide_ole_object_ids_recognizes_only_the_ole_graphic_data_uri_including_nested_in_groups() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("a#1", Some(br#"<a:prstGeom prst="rect"/>"#)),
                graphic_frame_node_with_uri("a#2", Some(OLE_OBJECT_GRAPHIC_DATA_URI)),
                graphic_frame_node_with_uri(
                    "a#3",
                    Some("http://schemas.openxmlformats.org/drawingml/2006/chart"),
                ),
                graphic_frame_node_with_uri("a#4", None),
                group_node(
                    "a#5",
                    vec![graphic_frame_node_with_uri(
                        "a#6",
                        Some(OLE_OBJECT_GRAPHIC_DATA_URI),
                    )],
                ),
                graphic_frame_node_with_uri(
                    "a#7",
                    Some(&format!("{OLE_OBJECT_GRAPHIC_DATA_URI}x")),
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let mut ids = slide_ole_object_ids(&tree);
        ids.sort();
        let mut expected = vec![ObjectId::from_key("a#2"), ObjectId::from_key("a#6")];
        expected.sort();
        assert_eq!(
            ids, expected,
            "only the two exact-URI OLE graphic frames (one top-level, one \
             nested in a group) may be classified as OLE -- the chart URI, \
             the absent graphic_ref, and the near-miss URI must all be \
             excluded"
        );
    }

    /// Every id [`slide_ole_object_ids`] returns must also appear in
    /// [`slide_unpaintable_ids`]'s own return value -- the subset
    /// relationship both functions' own doc comments claim, checked as a
    /// real property rather than only asserted in prose.
    #[test]
    fn slide_ole_object_ids_is_always_a_subset_of_slide_unpaintable_ids() {
        let tree = ShapeTree {
            shapes: vec![
                graphic_frame_node_with_uri("a#1", Some(OLE_OBJECT_GRAPHIC_DATA_URI)),
                graphic_frame_node_with_uri(
                    "a#2",
                    Some("http://schemas.openxmlformats.org/drawingml/2006/chart"),
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let ole_ids = slide_ole_object_ids(&tree);
        let unpaintable_ids = slide_unpaintable_ids(&tree);
        assert!(
            !ole_ids.is_empty(),
            "sanity: this fixture has a real OLE frame"
        );
        for id in &ole_ids {
            assert!(
                unpaintable_ids.contains(id),
                "{id:?} is classified OLE but missing from slide_unpaintable_ids"
            );
        }
    }

    /// A `p:pic` node whose `unknown` bag carries exactly one entry: a
    /// whole `<p:nvPicPr>…</p:nvPicPr>` subtree with `nv_pr_inner` spliced
    /// into its `<p:nvPr>` -- the same "bag entry is the full captured
    /// child, nested content included verbatim" shape `build_pic`'s own
    /// real lift produces (`capture_children`'s own doc comment).
    fn picture_node(id_key: &str, nv_pr_inner: &[u8]) -> ShapeNode {
        let mut nv_pic_pr = Vec::new();
        nv_pic_pr.extend_from_slice(br#"<p:cNvPr id="2" name="p"/><p:cNvPicPr/><p:nvPr>"#);
        nv_pic_pr.extend_from_slice(nv_pr_inner);
        nv_pic_pr.extend_from_slice(b"</p:nvPr>");
        let mut wrapped = Vec::new();
        wrapped.extend_from_slice(b"<p:nvPicPr>");
        wrapped.extend_from_slice(&nv_pic_pr);
        wrapped.extend_from_slice(b"</p:nvPicPr>");
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, wrapped);
        ShapeNode::Picture(Picture {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 2,
            name: String::new(),
            ph: None,
            image_rel: None,
            image_link: None,
            sp_pr: None,
            unknown_attrs: vec![],
            unknown: bag,
            at: at(),
        })
    }

    /// STRUCTURE, not just presence: a plain picture, a real video marker,
    /// an audio marker (must NOT be classified video), a video marker
    /// nested inside a group (proves group descent actually reaches this
    /// classification), and a near-miss local name (`videoFileFoo`, must
    /// NOT match) -- interleaved so an implementation that matched too
    /// broadly (e.g. any `nvPicPr` at all, or a plain substring search
    /// unaware of tag boundaries) would fail here.
    #[test]
    fn slide_video_object_ids_recognizes_only_the_a_video_file_marker_including_nested_in_groups() {
        let plain = br#"<a:hlinkClick r:id=""/>"#;
        let video = br#"<a:videoFile r:link="rId2"/>"#;
        let audio = br#"<a:audioFile r:link="rId5"/>"#;
        let near_miss = br#"<a:videoFileFoo r:link="rId6"/>"#;
        let tree = ShapeTree {
            shapes: vec![
                picture_node("a#1", plain),
                picture_node("a#2", video),
                picture_node("a#3", audio),
                group_node("a#4", vec![picture_node("a#5", video)]),
                picture_node("a#6", near_miss),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let mut ids = slide_video_object_ids(&tree);
        ids.sort();
        let mut expected = vec![ObjectId::from_key("a#2"), ObjectId::from_key("a#5")];
        expected.sort();
        assert_eq!(
            ids, expected,
            "only the two genuine a:videoFile-bearing pictures (one \
             top-level, one nested in a group) may be classified as video \
             -- the plain picture, the audio marker, and the near-miss \
             local name must all be excluded"
        );
    }

    #[test]
    fn slide_video_object_ids_empty_for_a_picture_with_no_nv_pic_pr_bag_entry() {
        let tree = ShapeTree {
            shapes: vec![ShapeNode::Picture(Picture {
                id: ObjectId::from_key("a#1"),
                cnvpr_id: 1,
                name: String::new(),
                ph: None,
                image_rel: None,
                image_link: None,
                sp_pr: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            })],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert_eq!(
            slide_video_object_ids(&tree),
            Vec::new(),
            "an empty bag (no nvPicPr entry at all) must never panic and \
             must never be classified as video"
        );
    }

    /// Scope-boundary check: a `videoFile`-named marker living in some
    /// *other* bag entry (not the `nvPicPr` one) must not trigger a false
    /// positive -- proves this function specifically targets the mined
    /// `nvPicPr` entry, not "any bag entry contains this substring
    /// anywhere."
    #[test]
    fn slide_video_object_ids_ignores_a_marker_outside_the_nv_pic_pr_entry() {
        let mut bag = UnknownBag::new();
        bag.push(
            Anchor::AtStart,
            br#"<p:nvPicPr><p:cNvPr id="2" name="p"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>"#.to_vec(),
        );
        // A second, unrelated bag entry that happens to mention the exact
        // marker text -- must never be scanned by this function at all.
        bag.push(
            Anchor::AtEnd,
            br#"<p:extLst><a:videoFile r:link="rId9"/></p:extLst>"#.to_vec(),
        );
        let tree = ShapeTree {
            shapes: vec![ShapeNode::Picture(Picture {
                id: ObjectId::from_key("a#1"),
                cnvpr_id: 1,
                name: String::new(),
                ph: None,
                image_rel: None,
                image_link: None,
                sp_pr: None,
                unknown_attrs: vec![],
                unknown: bag,
                at: at(),
            })],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert_eq!(
            slide_video_object_ids(&tree),
            Vec::new(),
            "a videoFile marker outside the nvPicPr bag entry must not be \
             classified as video"
        );
    }
}
