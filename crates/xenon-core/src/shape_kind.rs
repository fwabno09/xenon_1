//! App K B.9's 187-preset table, this slice's still-tiny opening corner:
//! which `p:spPr/a:prstGeom@prst` a shape declares, mapped to the
//! [`xenon_raster::scene::PathKind`] the raster backend can actually
//! paint distinctly (currently fourteen distinct geometries, twenty-one
//! recognized `@prst` strings once aliases are counted — see that type's
//! own doc comment for the full scope statement and, in particular, why
//! `flowChartConnector`/`flowChartOr`/`flowChartSummingJunction` map onto
//! the identical `Ellipse` geometry, `flowChartDecision`/`flowChartSort`
//! onto `Diamond`, `flowChartExtract` onto `Triangle`, and
//! `flowChartOfflineStorage` onto `FlowChartMerge`, rather than getting
//! their own `PathKind` variant each: ECMA-376 defines each of those
//! flowchart presets' own *filled* region as literally the same path its
//! target geometry already uses).
//! Everything else (`custGeom`, any of the other ~166 presets, or no
//! `prstGeom` at all) resolves to `PathKind::Rect` — the bounding box, an
//! honest under-approximation, never a fabricated outline.
//!
//! Same posture as [`crate::theme`]: `a:prstGeom` is not in
//! `xenon-model`'s P0 typed subset (it stays in `p:spPr`'s
//! `UnknownBag`), so this module scans the already-captured bag entry
//! rather than re-parsing the part's XML.

use xenon_model::object_id::ObjectId;
use xenon_model::tree::{ShapeNode, ShapeTree};
use xenon_raster::scene::{PathKind, HEXAGON_DEFAULT_ADJ, ROUND_RECT_DEFAULT_ADJ};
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
        // edge-midpoint rhombus path as `diamond`. `flowChartSort`
        // (round 3) is a *third* alias onto the same geometry: its own
        // pathLst has three sub-paths (this rhombus with `stroke="false"`
        // as the fill, an unrelated internal horizontal decoration line
        // with `fill="none"`, and a repeat of this same rhombus with
        // `fill="none"` supplying the actual stroke) — same "fill
        // sub-path aliases a geometry this module already has" pattern
        // as `flowChartMerge`/`flowChartOfflineStorage` below, verified
        // against the same real `presetShapeDefinitions.xml` copy.
        "diamond" | "flowChartDecision" | "flowChartSort" => PathKind::Diamond,
        "rtTriangle" => PathKind::RightTriangle,
        // `flowChartExtract` (round 3) is an alias onto `triangle`'s own
        // default apex-top-center geometry: its own single-sub-path
        // pathLst (`<a:path w="2" h="2">`: `(0,2)`→bottom-left, `(1,0)`→
        // apex, `(2,2)`→bottom-right) is the identical triangle, just
        // starting from a different vertex in the closed loop — the same
        // three points, same resulting fill.
        "triangle" | "flowChartExtract" => PathKind::Triangle,
        // Four more no-`avLst` flowchart presets, each its own distinct
        // fixed polygon (verified this round — see
        // `xenon_raster::scene::PathKind`'s own doc comment for each
        // one's exact source vertices and provenance).
        "flowChartInputOutput" => PathKind::FlowChartInputOutput,
        "flowChartManualOperation" => PathKind::FlowChartManualOperation,
        "flowChartPreparation" => PathKind::FlowChartPreparation,
        "flowChartManualInput" => PathKind::FlowChartManualInput,
        // Round 3: five *more* distinct no-`avLst` polygons, plus the two
        // aliases (`flowChartSort`/`flowChartExtract`, above) onto
        // round-1 geometry — see `xenon_raster::scene::PathKind`'s own
        // doc comment on each variant for exact source vertices and
        // provenance (a freshly-fetched, independently-verified copy of
        // the real `presetShapeDefinitions.xml`, not the same round-2
        // fetch reused from memory).
        "dodecagon" => PathKind::Dodecagon,
        "flowChartOffpageConnector" => PathKind::FlowChartOffpageConnector,
        "flowChartPunchedCard" => PathKind::FlowChartPunchedCard,
        // `flowChartOfflineStorage`'s own main fill sub-path is byte-
        // identical to `flowChartMerge`'s single sub-path (see
        // `xenon_raster::scene::PathKind::FlowChartMerge`'s own doc
        // comment) — both alias the same variant.
        "flowChartMerge" | "flowChartOfflineStorage" => PathKind::FlowChartMerge,
        "flowChartCollate" => PathKind::FlowChartCollate,
        // Round 4, and the two entries here that were *not* verified
        // against a real `presetShapeDefinitions.xml` copy the way rounds
        // 2 and 3 were: vendoring/transcribing that file is blocked in
        // this repo pending a human licence decision, so both geometries
        // are hand-derived from first principles instead — each
        // derivation is written out in full in the corresponding
        // `xenon_raster::scene::PathKind` variant's own doc comment, and
        // each is corroborated empirically against a real
        // PowerPoint-rendered reference bitmap.
        //
        // `pentagon` is the regular apex-at-top pentagon; ECMA-376's
        // separate right-pointing "pentagon arrow" is a *different*
        // preset name (`homePlate`) and stays unmapped, so there is no
        // ambiguity to resolve here.
        "pentagon" => PathKind::Pentagon,
        // `roundRect` is the first preset this module maps that carries a
        // real adjust value, so it is also the first that reads
        // `a:avLst` rather than only `@prst` -- an empty or absent
        // `a:avLst` (what both PowerPoint and Google Slides emit for an
        // unmodified rounded rectangle) means "use the preset's own
        // default", never "no rounding".
        "roundRect" => PathKind::RoundRect {
            adj: extract_adj(text).unwrap_or(ROUND_RECT_DEFAULT_ADJ),
        },
        // Round 5, same blocked-licence posture as round 4 (both
        // geometries hand-derived from first principles, each derivation
        // written out in the corresponding `xenon_raster::scene::PathKind`
        // variant's own doc comment) — but corroborated this round against
        // purpose-built PowerPoint-rendered bitmaps at seven different
        // aspect ratios rather than against a single reference slide.
        //
        // `hexagon` is the second preset here to read `a:avLst` (after
        // `roundRect`), and the first whose adjust value is a fraction of
        // `ss = min(w, h)` *and* controls a polygon vertex rather than a
        // radius — which is exactly why it could not be mapped in earlier
        // rounds and why the raster layer grew an aspect-aware vertex path
        // for it. An empty or absent `a:avLst` (what PowerPoint and Google
        // Slides both emit for an unmodified hexagon) means the preset's
        // own default inset, never zero.
        "hexagon" => PathKind::Hexagon {
            adj: extract_adj(text).unwrap_or(HEXAGON_DEFAULT_ADJ),
        },
        "star5" => PathKind::Star5,
        // `line` is the highest-count unsupported preset in the audited
        // corpus, and the only one here that is not a closed region at
        // all: it is a single open segment, so it must never receive the
        // fill (or the four-edge rectangular outline) the `Rect` fallback
        // below would otherwise give it. It carries no adjust value.
        "line" => PathKind::Line,
        _ => PathKind::Rect,
    })
}

/// The `val N` payload of the `<a:gd name="adj" .../>` child of an
/// `a:prstGeom`'s own `a:avLst`, or `None` when there is no such child
/// (an empty `<a:avLst/>`, an absent one, a differently-named guide, or
/// any `fmla` this narrow reader does not recognize) — callers substitute
/// the preset's own documented default in that case.
///
/// Deliberately narrow: it recognizes only the literal `fmla="val N"`
/// form, which is the only form an `a:avLst` adjust value ever takes in
/// practice (the *computed* `gdLst` formulas — `*/`, `pin`, `+-`, … —
/// live in the preset's own definition, not in a deck's `a:avLst`). An
/// unrecognized or out-of-range value yields `None` rather than a
/// partially-parsed number, so a malformed deck falls back to the
/// preset default instead of rendering an arbitrary radius (REL-REQ-5:
/// no panic, and no fabricated value either).
///
/// Only the *first* `adj`-named guide is read. Presets with several
/// adjust values name them `adj1`/`adj2`/… and are not mapped by this
/// module at all yet, so there is no multi-guide case to get wrong here.
fn extract_adj(prst_geom_text: &str) -> Option<i32> {
    let mut search_from = 0usize;
    while let Some(rel) = prst_geom_text[search_from..].find("<a:gd ") {
        let tag_start = search_from + rel;
        search_from = tag_start + "<a:gd ".len();
        if extract_own_attr(prst_geom_text, tag_start, "name").as_deref() != Some("adj") {
            continue;
        }
        let fmla = extract_own_attr(prst_geom_text, tag_start, "fmla")?;
        return fmla.strip_prefix("val ")?.trim().parse::<i32>().ok();
    }
    None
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
    use xenon_model::tree::{ChildRef, Shape, SpPr};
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

    /// `star5` used to be this test's own "still-unmapped preset" example;
    /// round 5 implements it, so the example moved to `star7` — a preset
    /// that really is still unmapped, and one whose name a sloppy prefix
    /// or substring match against `star5` would wrongly catch.
    #[test]
    fn prst_geom_kind_reads_rect_and_other_presets_as_rect() {
        let rect_bag = bag_with(br#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&rect_bag), Some(PathKind::Rect));
        let star7_bag = bag_with(br#"<a:prstGeom prst="star7"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&star7_bag), Some(PathKind::Rect));
        // `homePlate` is ECMA's right-pointing "pentagon arrow" and
        // `heptagon` a genuinely different polygon -- neither may be
        // caught by this round's `hexagon`/`pentagon` arms.
        let home_plate = bag_with(br#"<a:prstGeom prst="homePlate"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&home_plate), Some(PathKind::Rect));
        let heptagon = bag_with(br#"<a:prstGeom prst="heptagon"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&heptagon), Some(PathKind::Rect));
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

    /// Round-3 addition: `flowChartSort`/`flowChartExtract` are two more
    /// aliases onto round-1 geometry (`Diamond`/`Triangle` respectively)
    /// -- verified against the same real `presetShapeDefinitions.xml`
    /// copy as this round's five brand-new kinds (see this module's own
    /// doc comment on the `match` arms for the exact provenance).
    #[test]
    fn prst_geom_kind_reads_the_round3_aliases_onto_existing_geometry() {
        let sort = bag_with(br#"<a:prstGeom prst="flowChartSort"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&sort), Some(PathKind::Diamond));
        let extract = bag_with(br#"<a:prstGeom prst="flowChartExtract"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&extract), Some(PathKind::Triangle));
    }

    /// Round-3 addition, same "pins each preset name to its *own
    /// specific* `PathKind`" bar as the round-2 test above: five brand
    /// new distinct fixed polygons, plus `flowChartOfflineStorage`'s own
    /// alias onto `FlowChartMerge` (proven separately from
    /// `flowChartMerge` itself, since a bug that only wired one of the
    /// two names correctly would otherwise slip through).
    #[test]
    fn prst_geom_kind_reads_each_round3_polygon_to_its_own_distinct_kind() {
        let dodecagon = bag_with(br#"<a:prstGeom prst="dodecagon"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&dodecagon), Some(PathKind::Dodecagon));
        let offpage =
            bag_with(br#"<a:prstGeom prst="flowChartOffpageConnector"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&offpage),
            Some(PathKind::FlowChartOffpageConnector)
        );
        let punched_card =
            bag_with(br#"<a:prstGeom prst="flowChartPunchedCard"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&punched_card),
            Some(PathKind::FlowChartPunchedCard)
        );
        let merge = bag_with(br#"<a:prstGeom prst="flowChartMerge"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&merge), Some(PathKind::FlowChartMerge));
        let offline_storage =
            bag_with(br#"<a:prstGeom prst="flowChartOfflineStorage"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&offline_storage),
            Some(PathKind::FlowChartMerge),
            "flowChartOfflineStorage's own main fill sub-path is byte-identical \
             to flowChartMerge's -- both alias the same variant"
        );
        let collate = bag_with(br#"<a:prstGeom prst="flowChartCollate"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&collate), Some(PathKind::FlowChartCollate));
    }

    /// RED-then-green proof for this round's two additions, deliberately
    /// written in the form that *compiles against the pre-change API* so
    /// the initial failure was a real assertion failure (both presets
    /// silently falling back to `Rect`) rather than merely a
    /// missing-variant compile error. Kept as a regression guard: the
    /// exact-value tests below would still pass if someone reintroduced
    /// a `Rect` fallback under a new name, this one would not.
    #[test]
    fn prst_geom_kind_does_not_fall_back_to_rect_for_round_rect_or_pentagon() {
        let round_rect = bag_with(br#"<a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>"#);
        assert_ne!(
            prst_geom_kind(&round_rect),
            Some(PathKind::Rect),
            "roundRect must not silently render as a sharp-cornered rectangle"
        );
        let pentagon = bag_with(br#"<a:prstGeom prst="pentagon"><a:avLst/></a:prstGeom>"#);
        assert_ne!(
            prst_geom_kind(&pentagon),
            Some(PathKind::Rect),
            "pentagon must not silently render as a rectangle"
        );
    }

    /// RED-then-green proof for round 5's three additions, written in the
    /// form that compiles against the *pre-change* API (no new variant
    /// named) so the initial failure was a real assertion failure — all
    /// three presets silently falling back to `Rect` — rather than a
    /// missing-variant compile error. Kept as a regression guard.
    #[test]
    fn prst_geom_kind_does_not_fall_back_to_rect_for_hexagon_star5_or_line() {
        let hexagon = bag_with(br#"<a:prstGeom prst="hexagon"><a:avLst/></a:prstGeom>"#);
        assert_ne!(
            prst_geom_kind(&hexagon),
            Some(PathKind::Rect),
            "hexagon must not silently render as a rectangle"
        );
        let star5 = bag_with(br#"<a:prstGeom prst="star5"><a:avLst/></a:prstGeom>"#);
        assert_ne!(
            prst_geom_kind(&star5),
            Some(PathKind::Rect),
            "star5 must not silently render as a rectangle"
        );
        let line = bag_with(br#"<a:prstGeom prst="line"><a:avLst/></a:prstGeom>"#);
        assert_ne!(
            prst_geom_kind(&line),
            Some(PathKind::Rect),
            "line must not silently render as a filled/stroked rectangle -- it \
             has no fill region at all, only a single stroked segment"
        );
    }

    /// Round 4: both new presets pinned to their own *specific* kind, and
    /// `roundRect`'s empty-`avLst` case pinned to the preset's own
    /// documented default adjust value rather than to zero (a zero
    /// radius would render sharp corners — the very bug this round
    /// fixes — while still being a non-`Rect` `PathKind`, so the
    /// `assert_ne!` guard above cannot catch it and this must).
    #[test]
    fn prst_geom_kind_reads_round4_presets_to_their_own_distinct_kinds() {
        let pentagon = bag_with(br#"<a:prstGeom prst="pentagon"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&pentagon), Some(PathKind::Pentagon));
        let empty_av = bag_with(br#"<a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&empty_av),
            Some(PathKind::RoundRect {
                adj: ROUND_RECT_DEFAULT_ADJ
            }),
            "an empty a:avLst means the preset's own default radius, not zero"
        );
        let no_av = bag_with(br#"<a:prstGeom prst="roundRect"/>"#);
        assert_eq!(
            prst_geom_kind(&no_av),
            Some(PathKind::RoundRect {
                adj: ROUND_RECT_DEFAULT_ADJ
            }),
            "an absent a:avLst behaves identically to an empty one"
        );
    }

    /// A deck-authored, non-default `adj` must actually reach the
    /// `PathKind` — a reader that recognized `roundRect` but always
    /// returned the default would pass every other test in this file.
    #[test]
    fn prst_geom_kind_reads_a_non_default_round_rect_adjust_value() {
        let bag = bag_with(
            br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 25000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&bag),
            Some(PathKind::RoundRect { adj: 25_000 })
        );
    }

    /// Adversarial `a:avLst` content must never panic and must never
    /// yield a half-parsed radius: every one of these falls back to the
    /// preset default (REL-REQ-5). Includes a *differently-named* guide
    /// (`adj2`) that must not be mistaken for `adj` by a substring match,
    /// and a non-`val` formula this narrow reader deliberately declines.
    #[test]
    fn prst_geom_kind_round_rect_survives_adversarial_adjust_values() {
        for xml in [
            br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val "/></a:avLst></a:prstGeom>"#.as_slice(),
            br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val abc"/></a:avLst></a:prstGeom>"#.as_slice(),
            br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 99999999999999999999"/></a:avLst></a:prstGeom>"#.as_slice(),
            br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="*/ ss 1 2"/></a:avLst></a:prstGeom>"#.as_slice(),
            br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj2" fmla="val 25000"/></a:avLst></a:prstGeom>"#.as_slice(),
            br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd/></a:avLst></a:prstGeom>"#.as_slice(),
        ] {
            let bag = bag_with(xml);
            assert_eq!(
                prst_geom_kind(&bag),
                Some(PathKind::RoundRect {
                    adj: ROUND_RECT_DEFAULT_ADJ
                }),
                "malformed adj must fall back to the preset default, not a \
                 partially-parsed or fabricated radius: {}",
                String::from_utf8_lossy(xml)
            );
        }
    }

    /// Out-of-range values are *preserved* here rather than clamped --
    /// the clamp is the raster layer's own `pin 0 adj 50000` step, so a
    /// deck's authored value survives a model round-trip unmodified.
    /// This pins that division of responsibility so a later "helpful"
    /// clamp added here would be caught.
    #[test]
    fn prst_geom_kind_round_rect_preserves_out_of_range_adj_for_the_raster_layer_to_clamp() {
        let big = bag_with(
            br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 90000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&big),
            Some(PathKind::RoundRect { adj: 90_000 })
        );
        let negative = bag_with(
            br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val -5000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&negative),
            Some(PathKind::RoundRect { adj: -5_000 })
        );
    }

    /// Document-position/no-overwrite bar, same as the round-1 and
    /// round-3 tests above: this round's two kinds interleaved with rect
    /// and no-`prstGeom` shapes, plus *two* `roundRect`s carrying
    /// genuinely different adjust values — a bug that resolved `adj`
    /// once and reused it for every subsequent `roundRect` would pass
    /// every other test in this file and fail here.
    #[test]
    fn slide_path_kinds_distinguishes_every_round4_kind_at_its_own_document_position() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("c#1", Some(br#"<a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>"#)),
                shape_node("c#2", Some(br#"<a:prstGeom prst="rect"/>"#)),
                shape_node("c#3", Some(br#"<a:prstGeom prst="pentagon"><a:avLst/></a:prstGeom>"#)),
                shape_node("c#4", None),
                shape_node(
                    "c#5",
                    Some(
                        br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 40000"/></a:avLst></a:prstGeom>"#,
                    ),
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert_eq!(
            slide_path_kinds(&tree),
            vec![
                (
                    ObjectId::from_key("c#1"),
                    PathKind::RoundRect {
                        adj: ROUND_RECT_DEFAULT_ADJ
                    }
                ),
                (ObjectId::from_key("c#3"), PathKind::Pentagon),
                (
                    ObjectId::from_key("c#5"),
                    PathKind::RoundRect { adj: 40_000 }
                ),
            ],
            "each shape keeps its own document position and its own adj -- \
             the second roundRect must not inherit the first one's radius"
        );
    }

    /// Round 5: all three new presets pinned to their own *specific*
    /// kind, and `hexagon`'s empty-`avLst` case pinned to the preset's own
    /// documented default inset rather than to zero (a zero inset renders
    /// a plain rectangle — the very bug this round fixes — while still
    /// being a non-`Rect` `PathKind`, so the `assert_ne!` guard above
    /// cannot catch it and this must).
    #[test]
    fn prst_geom_kind_reads_round5_presets_to_their_own_distinct_kinds() {
        let empty_av = bag_with(br#"<a:prstGeom prst="hexagon"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&empty_av),
            Some(PathKind::Hexagon {
                adj: HEXAGON_DEFAULT_ADJ
            }),
            "an empty a:avLst means the preset's own default inset, not zero"
        );
        let no_av = bag_with(br#"<a:prstGeom prst="hexagon"/>"#);
        assert_eq!(
            prst_geom_kind(&no_av),
            Some(PathKind::Hexagon {
                adj: HEXAGON_DEFAULT_ADJ
            }),
            "an absent a:avLst behaves identically to an empty one"
        );
        let star5 = bag_with(br#"<a:prstGeom prst="star5"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&star5), Some(PathKind::Star5));
        let line = bag_with(br#"<a:prstGeom prst="line"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&line), Some(PathKind::Line));
    }

    /// A deck-authored, non-default hexagon `adj` must reach the
    /// `PathKind` (a reader that recognized `hexagon` but always returned
    /// the default would pass every other test here), and an out-of-range
    /// one must be *preserved* rather than clamped — the clamp is the
    /// raster layer's own geometric `0..=maxAdj` step, so a deck's
    /// authored value survives a model round-trip unmodified. Same
    /// division of responsibility `roundRect` already documents.
    #[test]
    fn prst_geom_kind_reads_and_preserves_a_non_default_hexagon_adjust_value() {
        let bag = bag_with(
            br#"<a:prstGeom prst="hexagon"><a:avLst><a:gd name="adj" fmla="val 12500"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(prst_geom_kind(&bag), Some(PathKind::Hexagon { adj: 12_500 }));
        let big = bag_with(
            br#"<a:prstGeom prst="hexagon"><a:avLst><a:gd name="adj" fmla="val 90000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(prst_geom_kind(&big), Some(PathKind::Hexagon { adj: 90_000 }));
        // Adversarial values fall back to the preset default, never to a
        // partially-parsed number (REL-REQ-5).
        for xml in [
            br#"<a:prstGeom prst="hexagon"><a:avLst><a:gd name="adj" fmla="val abc"/></a:avLst></a:prstGeom>"#.as_slice(),
            br#"<a:prstGeom prst="hexagon"><a:avLst><a:gd name="adj" fmla="*/ ss 1 2"/></a:avLst></a:prstGeom>"#.as_slice(),
            br#"<a:prstGeom prst="hexagon"><a:avLst><a:gd name="vf" fmla="val 115470"/></a:avLst></a:prstGeom>"#.as_slice(),
        ] {
            assert_eq!(
                prst_geom_kind(&bag_with(xml)),
                Some(PathKind::Hexagon {
                    adj: HEXAGON_DEFAULT_ADJ
                }),
                "malformed or differently-named guide must fall back to the \
                 preset default: {}",
                String::from_utf8_lossy(xml)
            );
        }
    }

    /// Document-position/no-overwrite bar, same as every earlier round's
    /// test: this round's three kinds interleaved with rect and
    /// no-`prstGeom` shapes, plus *two* `hexagon`s carrying genuinely
    /// different adjust values — a bug that resolved `adj` once and reused
    /// it for every subsequent `hexagon` would pass every other test in
    /// this file and fail here. `line` is included specifically because it
    /// arrives as a `ShapeNode::Connector`, a different node variant from
    /// the `ShapeNode::Shape` every other preset here uses.
    #[test]
    fn slide_path_kinds_distinguishes_every_round5_kind_at_its_own_document_position() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("d#1", Some(br#"<a:prstGeom prst="hexagon"><a:avLst/></a:prstGeom>"#)),
                shape_node("d#2", Some(br#"<a:prstGeom prst="rect"/>"#)),
                shape_node("d#3", Some(br#"<a:prstGeom prst="star5"><a:avLst/></a:prstGeom>"#)),
                shape_node("d#4", None),
                connector_node("d#5", br#"<a:prstGeom prst="line"><a:avLst/></a:prstGeom>"#),
                shape_node(
                    "d#6",
                    Some(
                        br#"<a:prstGeom prst="hexagon"><a:avLst><a:gd name="adj" fmla="val 40000"/></a:avLst></a:prstGeom>"#,
                    ),
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert_eq!(
            slide_path_kinds(&tree),
            vec![
                (
                    ObjectId::from_key("d#1"),
                    PathKind::Hexagon {
                        adj: HEXAGON_DEFAULT_ADJ
                    }
                ),
                (ObjectId::from_key("d#3"), PathKind::Star5),
                (ObjectId::from_key("d#5"), PathKind::Line),
                (
                    ObjectId::from_key("d#6"),
                    PathKind::Hexagon { adj: 40_000 }
                ),
            ],
            "each shape keeps its own document position and its own adj -- \
             the second hexagon must not inherit the first one's inset, and \
             the line must be found on a Connector node"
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

    /// A `p:cxnSp`-shaped node — the variant every `line` preset actually
    /// arrives on, and a different `ShapeNode` arm from [`shape_node`]'s.
    fn connector_node(id_key: &str, prst_geom: &[u8]) -> ShapeNode {
        let ShapeNode::Shape(shape) = shape_node(id_key, Some(prst_geom)) else {
            unreachable!("shape_node always builds a Shape")
        };
        ShapeNode::Connector(shape)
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

    /// Round-3 counterpart of the test above: this round's five brand-new
    /// kinds plus both of its new aliases onto existing geometry
    /// (`flowChartSort`->`Diamond`, `flowChartOfflineStorage`->
    /// `FlowChartMerge`), eight shapes total, each at its own distinct
    /// document position, interleaved with rect/no-`prstGeom` shapes that
    /// must stay excluded -- same overwrite/ordering bar as the round-1
    /// test: a bug that let an earlier shape's resolved kind leak onto a
    /// later, genuinely different shape would fail this, not just a
    /// "some non-Rect kind was found somewhere" check.
    #[test]
    fn slide_path_kinds_distinguishes_every_round3_kind_at_its_own_document_position() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("b#1", Some(br#"<a:prstGeom prst="dodecagon"/>"#)),
                shape_node("b#2", Some(br#"<a:prstGeom prst="rect"/>"#)),
                shape_node(
                    "b#3",
                    Some(br#"<a:prstGeom prst="flowChartOffpageConnector"/>"#),
                ),
                shape_node("b#4", None),
                shape_node("b#5", Some(br#"<a:prstGeom prst="flowChartPunchedCard"/>"#)),
                shape_node("b#6", Some(br#"<a:prstGeom prst="flowChartMerge"/>"#)),
                shape_node("b#7", Some(br#"<a:prstGeom prst="flowChartCollate"/>"#)),
                shape_node("b#8", Some(br#"<a:prstGeom prst="flowChartSort"/>"#)),
                shape_node(
                    "b#9",
                    Some(br#"<a:prstGeom prst="flowChartOfflineStorage"/>"#),
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let kinds = slide_path_kinds(&tree);
        assert_eq!(
            kinds,
            vec![
                (ObjectId::from_key("b#1"), PathKind::Dodecagon),
                (
                    ObjectId::from_key("b#3"),
                    PathKind::FlowChartOffpageConnector
                ),
                (ObjectId::from_key("b#5"), PathKind::FlowChartPunchedCard),
                (ObjectId::from_key("b#6"), PathKind::FlowChartMerge),
                (ObjectId::from_key("b#7"), PathKind::FlowChartCollate),
                (ObjectId::from_key("b#8"), PathKind::Diamond),
                (ObjectId::from_key("b#9"), PathKind::FlowChartMerge),
            ],
            "every round-3 shape (five new kinds plus two new aliases) must \
             keep its own document position and its own correct kind -- \
             rect/no-prstGeom shapes excluded"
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
}
