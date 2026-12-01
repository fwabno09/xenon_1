//! The `"shape"` kind.

use super::query::{extract_top_level_string, query_error};
use super::MODELVIEW_VERSION;
use crate::error::{json_string, XnCode, XnError};
use xenon_model::tree::{PhRef, Shape, ShapeNode};
use xenon_xml::emit::UnknownBag;

/// Parse the `"shape"` query kind's own `object_id` field (App L C.6.2:
/// `shape{object_id}`) out of `query_json` (already known to name
/// `"kind":"shape"` by the time [`crate::engine::Engine::model_view`]
/// calls this — this function does not re-check `"kind"` itself). A
/// missing or non-string `"object_id"` is the "malformed ... params" half
/// of App L C.6.2's `E_QUERY` case, same posture
/// [`parse_diagnostics_filter`](super::diagnostics::parse_diagnostics_filter) already has for its own filter fields.
pub(crate) fn parse_shape_query(query_json: &str) -> Result<String, XnError> {
    match extract_top_level_string(query_json, "object_id").map_err(|r| query_error(&r))? {
        None => Err(query_error(
            "\"shape\" query requires an \"object_id\" field",
        )),
        Some(id) => Ok(id),
    }
}

/// App L C.6.2's `E_UNKNOWN_OBJECT`: `object_id` parsed fine but names no
/// shape on any slide this `Engine` holds.
pub(crate) fn unknown_object_error(object_id: &str) -> XnError {
    XnError::new(
        XnCode::UnknownObject,
        "model_view",
        format!("no shape with object_id {object_id:?} found on any slide"),
    )
}

/// One [`find_shape_by_id`] search outcome: either the real, answerable
/// `Shape`/`Connector` node (both lift to the identical
/// [`xenon_model::tree::Shape`] type — see [`ShapeNode`]'s own doc
/// comment), or an honest record that a *different* real shape-tree node
/// kind (`p:pic`/`p:grpSp`/`p:graphicFrame`) matched `object_id` instead.
/// Keeping the two apart is what lets
/// [`crate::engine::Engine::model_view_shape`] distinguish "no such
/// object" ([`unknown_object_error`], `E_UNKNOWN_OBJECT`) from "object
/// exists, this run's `\"shape\"` slice does not model that node kind yet"
/// (`E_QUERY`, same "recognized but not covered by this slice" honesty as
/// [`not_yet_implemented_error`](super::query::not_yet_implemented_error), just at object- rather than
/// kind-granularity) — never silently answering with fabricated/partial
/// fields for a struct shape (`Picture`/`GraphicFrame`/`GroupShape`, in
/// [`xenon_model::tree`]) this response was never designed against.
pub(crate) enum ShapeSearchResult<'a> {
    /// A `p:sp` or `p:cxnSp` node.
    Shape(&'a Shape),
    /// A `p:pic` node. The `"shape"` query answers for it -- a picture has
    /// a name, a box and a place in the drawing order like any shape, and a
    /// caller that cannot read those cannot select or move it. The `"text"`
    /// query does not: a picture holds no text.
    Picture(&'a xenon_model::tree::Picture),
    /// A `p:graphicFrame` node: a table, a chart or a diagram. The
    /// `"shape"` query answers for it the way it does for a picture.
    GraphicFrame(&'a xenon_model::tree::GraphicFrame),
    /// A `p:grpSp` node. The `"shape"` query answers for it too: a group
    /// is one thing to select and move.
    Group(&'a xenon_model::tree::GroupShape),
}

impl ShapeSearchResult<'_> {
    /// The node kind, as an error message names it.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            ShapeSearchResult::Shape(_) => "shape",
            ShapeSearchResult::Picture(_) => "picture",
            ShapeSearchResult::GraphicFrame(_) => "graphicFrame",
            ShapeSearchResult::Group(_) => "group",
        }
    }
}

/// Depth-first search of `nodes` (a slide's own top-level
/// [`xenon_model::tree::ShapeTree::shapes`], or a group's own `children`)
/// for the node whose derived [`xenon_model::object_id::ObjectId::to_hex`]
/// equals `target_hex`. Recurses into [`ShapeNode::Group`] (SPEC-01's own
/// nesting — a target object can legally sit inside any depth of groups);
/// every other kind is a leaf for this search. `target_hex` is compared
/// case-sensitively against the derived id's own canonical (lowercase)
/// rendering — callers normalize their own input first (see
/// [`crate::engine::Engine::model_view_shape`]).
pub(crate) fn find_shape_by_id<'a>(
    nodes: &'a [ShapeNode],
    target_hex: &str,
) -> Option<ShapeSearchResult<'a>> {
    for node in nodes {
        if node.id().to_hex() == target_hex {
            return Some(match node {
                ShapeNode::Shape(s) | ShapeNode::Connector(s) => ShapeSearchResult::Shape(s),
                ShapeNode::Picture(p) => ShapeSearchResult::Picture(p),
                ShapeNode::GraphicFrame(gf) => ShapeSearchResult::GraphicFrame(gf),
                ShapeNode::Group(g) => ShapeSearchResult::Group(g),
            });
        }
        if let ShapeNode::Group(g) = node {
            if let Some(found) = find_shape_by_id(&g.children, target_hex) {
                return Some(found);
            }
        }
    }
    None
}

/// The `"shape"` query kind's resolved `xfrm` fields (App F.372's
/// annotated `"shape"` response walk: `off`, `ext`, `rot_60kdeg`,
/// `flip_h`, `flip_v`, `provenance`) — a plain value bag
/// [`crate::engine::Engine::model_view_shape`] fills in from
/// [`xenon_layout::scene::ResolvedShape`] (the values: guaranteed
/// identical to what [`xenon_layout::scene::resolve_scene_with_chain`]
/// itself computed for this shape, since that is exactly where they come
/// from) plus a `provenance` derived separately (own `a:xfrm` vs. a
/// matched placeholder's, at layout or master level — see that method's
/// own doc comment for the derivation, since
/// [`xenon_layout::scene::resolve_scene_with_chain`] does not itself tag
/// provenance).
pub(crate) struct ShapeXfrmView {
    pub(crate) off: (i64, i64),
    pub(crate) ext: (i64, i64),
    pub(crate) rot_60kdeg: i64,
    pub(crate) flip_h: bool,
    pub(crate) flip_v: bool,
    /// One of `"slide"`, `"layout"`, `"master"`.
    pub(crate) provenance: &'static str,
}

/// The `"shape"` query kind's resolved `geometry` fields (App F.372:
/// `{kind, preset, adjust}`). `kind` is one of `"preset"` (an `a:prstGeom`
/// child), `"custom"` (an `a:custGeom` child, no `a:prstGeom`), or
/// `"none"` (neither — a legal, if unusual, state: e.g. a shape relying
/// entirely on a style-matrix effect reference, [`prst_geom_kind`]'s own
/// doc comment names the same case). `"none"` is reported honestly rather
/// than defaulted to `"preset"`/`"rect"` the way
/// [`crate::shape_kind::shape_path_kind`]'s *raster-path-selection*
/// fallback does — that default is a documented under-approximation for
/// "what should the raster backend paint", a different question from "what
/// did the document actually author", which is this field's job.
///
/// [`prst_geom_kind`]: crate::shape_kind::prst_geom_kind
pub(crate) struct ShapeGeometryView {
    pub(crate) kind: &'static str,
    pub(crate) preset: Option<String>,
    /// `<a:avLst><a:gd name="..." fmla="val N"/>...</a:avLst>` guides, in
    /// document order — empty (not merely absent) for a `kind:"preset"`
    /// shape with no guide overrides (an authored empty `<a:avLst/>`, or
    /// no `<a:avLst>` at all — ECMA's own "every guide takes its preset
    /// default" case).
    pub(crate) adjust: Vec<(String, i64)>,
}

/// The `"shape"` query kind's resolved `fill` fields (App F.372:
/// `{resolved, provenance}`). `resolved` is `None` when nothing resolved —
/// deliberately not distinguished further (an authored `a:noFill`, an
/// unmodeled `a:gradFill`/`a:blipFill`/`a:pattFill`, or truly no fill
/// authored anywhere in the chain this scope reads all collapse to the
/// same "nothing to report" answer, since none of
/// [`crate::theme::resolve_shape_fill`]/[`crate::theme::
/// resolve_shape_fill_full`] — the two calls this view is built from —
/// expose which case fired). `provenance` is `"own"` (the shape's own
/// direct/literal fill resolved), `"theme.fillStyleLst[N]"` (the
/// `p:style/a:fillRef` style-matrix tier resolved instead), or `"none"`
/// (nothing resolved).
pub(crate) struct ShapeFillView {
    pub(crate) resolved: Option<(u8, u8, u8, u8)>,
    pub(crate) provenance: String,
}

/// Find `text`'s element start (`text` is expected to begin with `<`,
/// possibly with a leading `<?xml`-free, whitespace-free unknown-bag
/// entry span — [`xenon_xml::emit::UnknownChild::bytes`]'s own doc
/// comment: "the child's exact source bytes ... verbatim") and return its
/// **local** name (namespace prefix, if any, stripped) — `"prstGeom"` for
/// `<a:prstGeom ...>`, never the raw `"a:prstGeom"`. `None` when `text`
/// does not start with a `<` at all (defensive; every real
/// [`xenon_xml::emit::UnknownChild::bytes`] entry does).
///
/// **Deliberately not [`crate::shape_kind`]'s own private
/// `element_local_name`** — that helper is not `pub`, and this module may
/// not edit `shape_kind.rs` to change that (this run's own scope line);
/// this is a fresh, independent implementation of the identical "read the
/// tag name, strip any namespace prefix" idea, over the same
/// [`xenon_xml::emit::UnknownBag`] entry shape, not a shared one — see
/// this module's own doc comment for why a second small scanner here is
/// an accepted, disclosed tradeoff rather than a drift risk (the two never
/// call into each other, and each has its own tests).
pub(super) fn xml_local_element_name(text: &str) -> Option<&str> {
    let after_lt = text.strip_prefix('<')?;
    let end = after_lt.find(|c: char| c.is_whitespace() || c == '/' || c == '>')?;
    let full = &after_lt[..end];
    Some(match full.rfind(':') {
        Some(i) => &full[i + 1..],
        None => full,
    })
}

/// `text`'s own opening tag span, `<...>` inclusive of the closing `>`
/// (which for a self-closing element is the `/>` itself) — the substring
/// [`xml_tag_attr_value`] scans, so an attribute-shaped substring that
/// happens to appear inside a *child* element or text content later in
/// `text` can never be mistaken for one of this element's own attributes.
fn xml_opening_tag(text: &str) -> &str {
    match text.find('>') {
        Some(i) => &text[..=i],
        None => text,
    }
}

/// Scan `tag` (an opening-tag span, [`xml_opening_tag`]) for
/// `attr="value"` or `attr='value'` and return `value` verbatim (no entity
/// decoding — every real attribute value this function is used against,
/// `@prst`/`@name`/`@fmla`, is ECMA-376 plain-token-or-numeric grammar with
/// no XML entities ever legally embedded). **Narrow, disclosed scanning**
/// (this module's own doc comment's "no general XML parser" posture, same
/// technique [`crate::shape_kind`]'s own `extract_own_attr` already uses
/// one crate-private level down, freshly written here — see
/// [`xml_local_element_name`]'s own doc comment for why this is a second,
/// independent implementation rather than a shared one): a hypothetical
/// attribute whose name is a *suffix* of `attr` (e.g. a fictitious
/// `xprst="q"` while searching for `prst=`) would false-match; every real
/// attribute name this function is ever searched for (`prst`, `name`,
/// `fmla`) is not a suffix of any other real `a:prstGeom`/`a:gd` attribute
/// in ECMA-376, so this narrowing is never actually reachable against real
/// documents.
pub(super) fn xml_tag_attr_value(tag: &str, attr: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{attr}={quote}");
        if let Some(start) = tag.find(&needle) {
            let value_start = start + needle.len();
            let rest = &tag[value_start..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

/// Scan `prst_geom_text` (a captured `<a:prstGeom>...</a:prstGeom>` span,
/// self-closing or not) for every `<a:gd name="..." fmla="..."/>` guide
/// (ECMA-376 `CT_GeomGuide`, `a:avLst`'s own children), in document order.
/// **`fmla`'s value is read as "the last whitespace-separated token,
/// parsed as `i64`"** — exact for the overwhelmingly common authored form
/// `fmla="val N"` (every guide override PowerPoint itself ever authors),
/// and a disclosed narrowing (not a crash) for the eleven other ECMA-376
/// formula operators (`"*/ N"`, `"+- N"`, `"abs N"`, ...): those still
/// yield *a* trailing operand, just not literally "this guide's own
/// value" the way `"val N"` gives. A guide whose `fmla` has no trailing
/// integer token at all (malformed authoring) is skipped, not fabricated
/// as `0`.
fn xml_av_lst_guides(prst_geom_text: &str) -> Vec<(String, i64)> {
    let mut guides = Vec::new();
    let mut search_from = 0usize;
    while let Some(rel) = prst_geom_text[search_from..].find("<a:gd") {
        let gd_start = search_from + rel;
        let after = gd_start + "<a:gd".len();
        let is_real_start = matches!(
            prst_geom_text.as_bytes().get(after),
            Some(b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>')
        );
        if !is_real_start {
            search_from = after;
            continue;
        }
        let Some(tag_end_rel) = prst_geom_text[gd_start..].find('>') else {
            break;
        };
        let tag_end = gd_start + tag_end_rel + 1;
        let tag = &prst_geom_text[gd_start..tag_end];
        if let (Some(name), Some(fmla)) = (
            xml_tag_attr_value(tag, "name"),
            xml_tag_attr_value(tag, "fmla"),
        ) {
            if let Some(value) = fmla.split_whitespace().last().and_then(|t| t.parse().ok()) {
                guides.push((name, value));
            }
        }
        search_from = tag_end;
    }
    guides
}

/// [`ShapeGeometryView`]'s own builder: scan `sp_pr_bag` (a shape's own
/// `p:spPr` [`UnknownBag`] — `prstGeom`/`custGeom` are not in
/// `xenon-model`'s P0 typed [`xenon_model::tree::SpPr`] subset, same "not
/// yet named by the spec, so not yet typed" posture
/// [`crate::shape_kind`]'s own module doc comment already states) for its
/// `a:prstGeom` or `a:custGeom` child.
pub(crate) fn shape_geometry_from_sp_pr_bag(sp_pr_bag: &UnknownBag) -> ShapeGeometryView {
    for entry in sp_pr_bag.entries() {
        let Ok(text) = std::str::from_utf8(&entry.bytes) else {
            continue;
        };
        match xml_local_element_name(text) {
            Some("prstGeom") => {
                let preset = xml_tag_attr_value(xml_opening_tag(text), "prst");
                let adjust = xml_av_lst_guides(text);
                return ShapeGeometryView {
                    kind: "preset",
                    preset,
                    adjust,
                };
            }
            Some("custGeom") => {
                return ShapeGeometryView {
                    kind: "custom",
                    preset: None,
                    adjust: Vec::new(),
                };
            }
            _ => {}
        }
    }
    ShapeGeometryView {
        kind: "none",
        preset: None,
        adjust: Vec::new(),
    }
}

/// The `"shape"` query kind's response body (App L C.6.2 grammar; App
/// F.372's annotated walk pins the exact field set/names this function
/// reproduces: `object_id`, `cnvpr_id`, `name`, `placeholder{type,idx}`,
/// `xfrm{off,ext,rot_60kdeg,flip_h,flip_v,provenance}`,
/// `geometry{kind,preset,adjust}`, `fill{resolved,provenance}`,
/// `has_text`, `z_index`, `diagnostic_ids[]`, `source{part}`), alongside
/// the `modelview_version`/`kind` envelope every response carries.
/// Every input is already resolved by the caller
/// ([`crate::engine::Engine::model_view_shape`]) — this function only
/// formats, the same "input-gathering/output-formatting split"
/// [`document_response_json`](super::document::document_response_json)'s own doc comment already names.
///
/// `xfrm`/`z_index` are `null` together, never one without the other: both
/// come from the same [`xenon_layout::scene::resolve_scene_with_chain`]
/// lookup, and a shape absent from that resolved scene (SPEC-04's own
/// "diagnosed or skipped, never placed at a fabricated origin" rule for a
/// shape with no `a:xfrm` anywhere in its own-or-placeholder chain) has
/// neither a transform nor a z-order position to report.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shape_response_json(
    object_id_hex: &str,
    cnvpr_id: u32,
    name: &str,
    hidden: bool,
    placeholder: Option<&PhRef>,
    xfrm: Option<&ShapeXfrmView>,
    bounds: Option<(i64, i64, i64, i64)>,
    frame: Option<&str>,
    placed: Option<(i64, i64, i64, i64, i64)>,
    crop: Option<(i32, i32, i32, i32)>,
    geometry: &ShapeGeometryView,
    fill: &ShapeFillView,
    has_text: bool,
    z_index: Option<usize>,
    diagnostic_ids: &[String],
    part_name: &str,
) -> String {
    let placeholder_json = match placeholder {
        None => "null".to_string(),
        Some(ph) => {
            let ty = ph
                .ph_type
                .as_deref()
                .map_or_else(|| "null".to_string(), json_string);
            let idx = ph.idx.map_or_else(|| "null".to_string(), |i| i.to_string());
            format!("{{\"type\":{ty},\"idx\":{idx}}}")
        }
    };
    let xfrm_json = match xfrm {
        None => "null".to_string(),
        Some(x) => format!(
            "{{\"off\":{{\"x\":{},\"y\":{}}},\"ext\":{{\"cx\":{},\"cy\":{}}},\
             \"rot_60kdeg\":{},\"flip_h\":{},\"flip_v\":{},\"provenance\":{}}}",
            x.off.0,
            x.off.1,
            x.ext.0,
            x.ext.1,
            x.rot_60kdeg,
            x.flip_h,
            x.flip_v,
            json_string(x.provenance)
        ),
    };
    // Where the object is ON THE SLIDE, in slide EMUs, after every group it
    // sits in has been applied: the smallest upright box round it. `xfrm`
    // is in the coordinates of the object's own parent (a group's child
    // space), which is what a transform op takes; this is what a caller
    // drawing an outline over the slide needs.
    // "placed": the object as it lies on the slide -- its box unturned
    // about its own centre, and its whole turning, groups included.
    // "bounds" is the upright box round that.
    let placed_json = placed.map_or_else(
        || "null".to_string(),
        |(x, y, cx, cy, rot)| {
            format!("{{\"x\":{x},\"y\":{y},\"cx\":{cx},\"cy\":{cy},\"rot_60kdeg\":{rot}}}")
        },
    );
    // "crop": a picture's `a:srcRect`, each side in thousandths of a
    // percent of the image, inward from that edge; null for anything
    // that is not a picture.
    let crop_json = crop.map_or_else(
        || "null".to_string(),
        |(l, t, r, b)| format!("{{\"l\":{l},\"t\":{t},\"r\":{r},\"b\":{b}}}"),
    );
    let bounds_json = bounds.map_or_else(
        || "null".to_string(),
        |(x, y, cx, cy)| format!("{{\"x\":{x},\"y\":{y},\"cx\":{cx},\"cy\":{cy}}}"),
    );
    // What a graphic frame holds -- "table", "chart", "diagram" or
    // "other" -- read from its `a:graphicData@uri`; `null` for anything that
    // is not a frame. A caller needs it because the kinds behave differently:
    // a table's size comes from its columns and rows, so stretching its
    // frame changes nothing on the slide, while a chart fills its frame.
    let frame_json = frame.map_or_else(|| "null".to_string(), json_string);
    let adjust_json = {
        let entries: Vec<String> = geometry
            .adjust
            .iter()
            .map(|(k, v)| format!("{}:{v}", json_string(k)))
            .collect();
        format!("{{{}}}", entries.join(","))
    };
    let preset_json = geometry
        .preset
        .as_deref()
        .map_or_else(|| "null".to_string(), json_string);
    let geometry_json = format!(
        "{{\"kind\":{},\"preset\":{preset_json},\"adjust\":{adjust_json}}}",
        json_string(geometry.kind)
    );
    let fill_resolved_json = match fill.resolved {
        None => "null".to_string(),
        Some((r, g, b, a)) => format!(
            "{{\"kind\":\"solid\",\"srgb\":{},\"alpha\":{a}}}",
            json_string(&format!("{r:02X}{g:02X}{b:02X}"))
        ),
    };
    let fill_json = format!(
        "{{\"resolved\":{fill_resolved_json},\"provenance\":{}}}",
        json_string(&fill.provenance)
    );
    let diagnostic_ids_json: Vec<String> = diagnostic_ids.iter().map(|d| json_string(d)).collect();
    format!(
        "{{\"modelview_version\":\"{MODELVIEW_VERSION}\",\"kind\":\"shape\",\"object_id\":{},\"cnvpr_id\":{cnvpr_id},\
         \"name\":{},\"hidden\":{hidden},\"placeholder\":{placeholder_json},\"xfrm\":{xfrm_json},\
         \"bounds\":{bounds_json},\"frame\":{frame_json},\"placed\":{placed_json},\"crop\":{crop_json},\
         \"geometry\":{geometry_json},\"fill\":{fill_json},\"has_text\":{has_text},\
         \"z_index\":{},\"diagnostic_ids\":[{}],\"source\":{{\"part\":{}}}}}",
        json_string(object_id_hex),
        json_string(name),
        z_index.map_or_else(|| "null".to_string(), |z| z.to_string()),
        diagnostic_ids_json.join(","),
        json_string(part_name),
    )
}
