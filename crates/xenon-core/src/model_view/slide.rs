//! The `"slide"` kind.

use super::query::{extract_top_level_integer, query_error};
use super::MODELVIEW_VERSION;
use crate::error::{json_string, XnError};
use crate::presentation::SlideLayout;
use xenon_model::edit::SlideTransitionView;
use xenon_model::tree::ShapeNode;

/// Parse and validate the `"slide"` query kind's own required field
/// (App L C.6.2: `slide{index}`) out of `query_json` (already known to name
/// `"kind":"slide"` by the time [`crate::engine::Engine::model_view`] calls
/// this — this function does not re-check `"kind"` itself). Unlike every
/// `"diagnostics"` filter field ([`parse_diagnostics_filter`](super::diagnostics::parse_diagnostics_filter)), `"index"` is
/// not optional — `slide{index}` names it as the kind's one positional
/// parameter, not a filter with a sensible default — so a missing field is
/// itself a malformed-params case, the same `E_QUERY` catalog code
/// [`query_error`] already gives a missing/wrong-typed field (App L C.6.2's
/// own error list for `model_view` reads "`E_QUERY` (unknown kind/params —
/// `details.supported` lists them)"; a required param that never arrived is
/// the "unknown ... params" half of that same case). A present-but-negative
/// `"index"` is a value, not a type error — [`extract_top_level_integer`]
/// hands it back rather than failing to parse, exactly as it already does
/// for `"diagnostics"`'s `slide`/`offset`/`limit` fields — and is rejected
/// here with the same `E_QUERY` code rather than being reinterpreted or
/// silently clamped to `0`.
///
/// **Not `E_RANGE` even though the field is a slide index.** A negative or
/// absent `"index"` never named a real number of slides to compare against
/// (there is nothing to be "out of range" *of* yet); `E_RANGE`, with its
/// `details.slide_count` shape, is reserved for a well-formed non-negative
/// index that is merely too large for *this* deck — that check needs the
/// real slide count and so is
/// [`crate::engine::Engine::model_view_slide`]'s own job, once this
/// function has handed back a genuine `u32`.
pub(crate) fn parse_slide_index(query_json: &str) -> Result<u32, XnError> {
    match extract_top_level_integer(query_json, "index").map_err(|r| query_error(&r))? {
        None => Err(query_error(
            "\"index\" is required for the \"slide\" query kind",
        )),
        Some(n) => u32::try_from(n).map_err(|_| {
            query_error(&format!(
                "\"index\" must fit a non-negative 32-bit slide index, got {n}"
            ))
        }),
    }
}

/// A slide's own two identity facts, read off its part's root.
///
/// `hidden` is `p:sld@show` inverted: ECMA's default when the attribute
/// is absent is SHOWN, so absent reads `false` here. `name` is
/// `p:cSld@name`, `None` when unauthored -- distinct from `Some("")`,
/// which is an authored empty name and is reported as one.
/// What a slide is painted on, as the `"slide"` view reports it:
/// `"background":{"kind":..,"srgb":..}`.
///
/// `kind` is `"solid"`, `"gradient"` or `"picture"`. `srgb` is ONE colour
/// that stands for it: the fill itself for a solid, the mean of the stops
/// for a gradient, and `null` for a picture -- whose colours the engine
/// would have to decode the image to know, and does not pretend to.
///
/// **Why the view reports it.** An editor that lays a text field over a
/// shape has to put something behind the letters, and the right thing is
/// what the slide itself puts there. Without this it could only guess
/// from the text's own colour -- light text, so a dark field -- which
/// turned the field black under yellow text on a white slide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SlideBackgroundView {
    pub(crate) kind: &'static str,
    pub(crate) srgb: Option<(u8, u8, u8)>,
}

impl SlideBackgroundView {
    /// What an unauthored background resolves to: opaque white
    /// ([`crate::theme::resolve_slide_background`]'s own default).
    pub(crate) const WHITE: Self = Self {
        kind: "solid",
        srgb: Some((255, 255, 255)),
    };

    fn json(self) -> String {
        let srgb = self.srgb.map_or_else(
            || "null".to_string(),
            |(r, g, b)| format!("\"{r:02X}{g:02X}{b:02X}\""),
        );
        format!("{{\"kind\":{},\"srgb\":{srgb}}}", json_string(self.kind))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SlideIdentity<'a> {
    /// `p:cSld@name`, verbatim (already unescaped by the parser).
    pub name: Option<&'a str>,
    /// `p:sld@show` is a false value.
    pub hidden: bool,
}

/// The `"slide"` query kind's response body (App L C.6.2: "`slide` \{index\}
/// (shape tree with ObjectIds, resolved bounds if layout has run, authored
/// properties)"), the second of API-REQ-4/5's six named kinds this `Engine`
/// slice answers.
///
/// **Reading the three-clause spec prose into real fields, the same way
/// [`document_response_json`](super::document::document_response_json)'s own doc comment reads "counts, sizes, part
/// inventory summary":**
/// - **"shape tree with ObjectIds"** -> `shapes`: one entry per top-level
///   [`ShapeNode`] on the slide, each carrying its own derived
///   [`xenon_model::object_id::ObjectId`] (hex) and its OOXML element name
///   (`node_kind`: `"sp"`/`"pic"`/`"grpSp"`/`"cxnSp"`/`"graphicFrame"` — the
///   B.3 row names `xenon_model::tree`'s own doc comments already use
///   throughout). `p:grpSp` nodes additionally carry their own `children`
///   array, built the same way recursively, so a group nested inside a
///   group still round-trips as a real tree instead of being flattened one
///   level deep. **This is deliberately the address list, not the
///   per-shape record**: xfrm, fill, geometry, placeholder linkage, and
///   text presence are the `"shape"` query kind's own job (App L C.6.2's
///   own next-named kind, and Appendix F's "Reading a ModelView response"
///   walk names those exact fields for it) — duplicating them here would
///   give a caller two homes for the same fact the day either one changes,
///   which is exactly the trap [`document_response_json`](super::document::document_response_json)'s own doc comment
///   already avoided for `"meta"`/`"document"`'s shared
///   `slide_count`/`slide_size_emu` pair.
/// - **"resolved bounds if layout has run"** -> omitted entirely, always,
///   by this slice. App L C.6.2's own `model_view` Notes state
///   "`model_view` never triggers layout except `kind:"text"` with
///   `resolved:true`", and this `Engine` retains no layout cache from any
///   *other* call that could have populated one first
///   ([`crate::engine::Engine::compile_timeline`]'s own doc comment: "There
///   is no cache — every call recompiles"). "If layout has run" therefore
///   never holds anywhere in this `Engine` today, so the honest response
///   omits the field rather than inventing a `null`/`false` placeholder for
///   a condition that cannot currently be true — the same "no fabricated
///   placeholder fields" posture [`document_response_json`](super::document::document_response_json)'s own doc
///   comment already states.
/// - **"authored properties"** -> `layout_ref`: the slide's own authored
///   `p:sldLayout` relationship, `null` when the edge is absent or does not
///   resolve ([`crate::presentation::Slide::layout_ref`]'s own doc comment:
///   three distinct dangling reasons collapse to `None` there, and DM-A2
///   step 2's own dedicated diagnostics are how a caller tells them apart —
///   not this kind, the same "diagnostics live in their own home" posture
///   `"diagnostics"` itself exists for).
///
/// `object_id`/`part_name` are the slide's own identity — the same
/// [`xenon_model::object_id::ObjectId::derive_part`] every other per-part
/// identity in this crate uses ([`crate::presentation::Slide::id`] is
/// derived identically), so a caller that already has this slide's id from
/// `"document"` or from `typed_slide_order` reads the identical hex string
/// back here.
///
/// `slide_size_emu` is **not** a per-slide fact (OOXML has no `p:sldSz`
/// override at the slide level — one `p:sldSz`, deck-wide), but is included
/// anyway, the same reasoning [`document_response_json`](super::document::document_response_json)'s own doc comment
/// already gives for restating it alongside `"meta"`: it is obtained by the
/// caller handing this function the exact value
/// [`crate::engine::Engine::slide_size_emu`] itself returns, never
/// re-derived here, so a caller reading `Engine::slide_size_emu()` directly
/// and one reading it out of a `"slide"` response can never be told two
/// different numbers — the identical non-divergence argument, extended to a
/// third call site.
///
/// Field order and shape are pinned exactly by this module's and
/// `crate::engine`'s own tests, the same posture every other
/// `model_view` response in this module already documents.
// One argument per field of the response, in the response's own order.
#[allow(clippy::too_many_arguments)]
pub(crate) fn slide_response_json(
    index: u32,
    object_id_hex: &str,
    part_name: &str,
    slide_size_emu: (i64, i64),
    identity: SlideIdentity<'_>,
    transition: Option<&SlideTransitionView>,
    notes: Option<&str>,
    background: SlideBackgroundView,
    layout_ref: Option<&SlideLayout>,
    shapes: &[ShapeNode],
) -> String {
    let (cx, cy) = slide_size_emu;
    let layout_ref_json = match layout_ref {
        Some(layout) => format!(
            "{{\"object_id\":{},\"part_name\":{}}}",
            json_string(&layout.id.to_hex()),
            json_string(&layout.part_name)
        ),
        None => "null".to_string(),
    };
    let mut shapes_json = String::new();
    for (i, node) in shapes.iter().enumerate() {
        if i > 0 {
            shapes_json.push(',');
        }
        shapes_json.push_str(&shape_node_summary_json(node));
    }
    let name_json = identity
        .name
        .map_or_else(|| "null".to_string(), json_string);
    let transition_json = transition.map_or_else(|| "null".to_string(), transition_json);
    let notes_json = notes.map_or_else(|| "null".to_string(), json_string);
    let background_json = background.json();
    format!(
        "{{\"modelview_version\":\"{MODELVIEW_VERSION}\",\"kind\":\"slide\",\"index\":{index},\
         \"object_id\":{},\"part_name\":{},\"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}},\
         \"name\":{name_json},\"hidden\":{},\"transition\":{transition_json},\"notes\":{notes_json},\
         \"background\":{background_json},\
         \"layout_ref\":{layout_ref_json},\"shapes\":[{shapes_json}]}}",
        json_string(object_id_hex),
        json_string(part_name),
        identity.hidden
    )
}

/// A slide's transition as the `"slide"` view reports it: `null` when the
/// slide has none, else every fact `set_slide_transition` and
/// `set_slide_advance` can set, in their own vocabulary, so what a caller
/// reads is what it can write back.
fn transition_json(t: &SlideTransitionView) -> String {
    let opt = |v: Option<String>| v.unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"effect\":{},\"direction\":{},\"through_black\":{},\"speed\":{},\
         \"advance_on_click\":{},\"advance_after_ms\":{}}}",
        json_string(&t.effect),
        opt(t.direction.map(json_string)),
        t.through_black,
        json_string(t.speed.name()),
        t.advance_on_click,
        opt(t.advance_after_ms.map(|ms| ms.to_string())),
    )
}

/// One `"shapes"` entry — see [`slide_response_json`]'s own doc comment for
/// why this is deliberately an address (id + OOXML element name + real tree
/// structure for groups), not a per-shape record. Recurses into each
/// [`ShapeNode::Group`]'s own `children` in document order, the same
/// depth-first descent into `p:grpSp` `crate::engine`'s own (private)
/// `find_shape_by_hex` already uses to resolve transaction targets — not a
/// second traversal that could disagree about ordering.
fn shape_node_summary_json(node: &ShapeNode) -> String {
    let object_id = json_string(&node.id().to_hex());
    match node {
        ShapeNode::Shape(_) => format!("{{\"object_id\":{object_id},\"node_kind\":\"sp\"}}"),
        ShapeNode::Picture(_) => format!("{{\"object_id\":{object_id},\"node_kind\":\"pic\"}}"),
        ShapeNode::Connector(_) => {
            format!("{{\"object_id\":{object_id},\"node_kind\":\"cxnSp\"}}")
        }
        ShapeNode::GraphicFrame(_) => {
            format!("{{\"object_id\":{object_id},\"node_kind\":\"graphicFrame\"}}")
        }
        ShapeNode::Group(group) => {
            let mut children_json = String::new();
            for (i, child) in group.children.iter().enumerate() {
                if i > 0 {
                    children_json.push(',');
                }
                children_json.push_str(&shape_node_summary_json(child));
            }
            format!(
                "{{\"object_id\":{object_id},\"node_kind\":\"grpSp\",\"children\":[{children_json}]}}"
            )
        }
    }
}
