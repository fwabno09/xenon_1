//! `model_view`'s shape view: everything the engine resolves about one
//! shape.

use super::arrange::upright_box;
use super::Engine;
use crate::error::XnError;
use crate::model_view::{ShapeFillView, ShapeSearchResult, ShapeXfrmView};
use crate::theme::{
    effective_clr_map, read_clr_map, read_color_scheme, resolve_shape_fill,
    resolve_shape_fill_full, shape_style_fill_ref,
};
use xenon_layout::placeholder::{resolve_placeholder_xfrm, PlaceholderLevel};
use xenon_layout::scene::resolve_scene_with_chain;
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{ShapeNode, ShapeTree};
use xenon_verify::diagnostic::hex16;
use xenon_xml::emit::UnknownBag;
use xenon_xml::guard::XmlLimits;

/// `model_view_shape`'s own slide->layout, layout->master, master->theme
/// rel-type-URI suffixes — a fresh copy of `crate::render`'s own private
/// `SLIDE_LAYOUT_REL_SUFFIX`/`SLIDE_MASTER_REL_SUFFIX`/`THEME_REL_SUFFIX`
/// constants, not an import: `render.rs` is a hot file under fast-moving
/// concurrent edit this round (out of scope to touch, per this run's own
/// brief), so this is a deliberate, disclosed duplication of three literal
/// string constants rather than a promotion of anything from there.
pub(super) const SHAPE_SLIDE_LAYOUT_REL_SUFFIX: &str = "/slideLayout";

pub(super) const SHAPE_SLIDE_MASTER_REL_SUFFIX: &str = "/slideMaster";

pub(super) const SHAPE_THEME_REL_SUFFIX: &str = "/theme";

/// [`crate::render`]'s own private `find_rel_target`, reimplemented here
/// (not imported — see [`SHAPE_SLIDE_LAYOUT_REL_SUFFIX`]'s own doc
/// comment) over the identical public [`xenon_model::rels::RelGraph`]
/// surface: the target part name of the first edge from `source` whose
/// relationship `Type` URI ends with `suffix` and that actually navigates.
pub(super) fn shape_find_rel_target(
    package: &Package,
    source: &str,
    suffix: &str,
) -> Option<String> {
    package
        .rel_graph()
        .edges_from(source)
        .into_iter()
        .find(|e| e.type_uri.ends_with(suffix))
        .and_then(|e| e.navigable_target())
        .map(String::from)
}

/// [`crate::render`]'s own private `try_lift_named_part`, reimplemented
/// here for the same reason [`shape_find_rel_target`]'s doc comment
/// states: best-effort lift of a shape-bearing part by name, `None` on any
/// failure (missing part, parse error, no `p:cSld/p:spTree` spine, or the
/// internal-invariant lift error) — a missing or malformed layout/master
/// must degrade the placeholder chain, not fail the whole query, the same
/// posture [`resolve_scene_with_chain`]'s own `Option<&ShapeTree>`
/// parameters already assume.
pub(super) fn shape_try_lift_named_part(
    package: &Package,
    part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<ShapeTree> {
    let part = package.part(part_name)?;
    let tree = part.xml(xml_limits).ok()?;
    let mut diags = Vec::new();
    lift_part(tree, part_name, &mut diags)
        .ok()
        .flatten()
        .map(|lifted| lifted.tree)
}

/// [`crate::render`]'s own private `read_clr_map_for`, reimplemented here
/// for the same reason [`shape_find_rel_target`]'s doc comment states.
pub(super) fn shape_read_clr_map_for(
    package: &Package,
    master_part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<crate::theme::ClrMap> {
    let part = package.part(master_part_name)?;
    let tree = part.xml(xml_limits).ok()?;
    read_clr_map(tree)
}

impl Engine {
    /// The `"shape"` query kind's response body (App L C.6.2:
    /// `shape{object_id}`; App F.372's annotated walk pins the exact field
    /// set — see [`crate::model_view::shape_response_json`]'s own doc
    /// comment). Searches every slide (in [`Engine::ordered_slide_part_
    /// names`] presentation order — this run's scope line, same as
    /// [`Engine::model_view_diagnostics`]'s own "document + slide"
    /// scoping, not slideLayouts/slideMasters) for the `p:sp`/`p:cxnSp`
    /// node whose derived id's canonical lowercase-hex rendering equals
    /// `query_json`'s own `object_id` ([`crate::model_view::
    /// find_shape_by_id`], case-folded once here via
    /// [`str::to_lowercase`] so an uppercase-hex caller still matches —
    /// [`xenon_model::object_id::ObjectId::to_hex`] itself only ever
    /// produces lowercase).
    ///
    /// **Never triggers layout.** [`resolve_scene_with_chain`] is the same
    /// pure, geometry-only function App L C.6.2's own text names ("`model_
    /// view` never triggers layout except `kind:"text"` with
    /// `resolved:true`") — no rasterization, no text shaping, just the
    /// P0 shape tree's own transforms.
    ///
    /// **`xfrm`'s provenance, derived (not itself computed by
    /// [`resolve_scene_with_chain`]).** [`resolve_scene_with_chain`]
    /// resolves a shape's own `a:xfrm` first (checked here via `shape.
    /// sp_pr`'s own `xfrm` field, `"slide"`); only when that is absent
    /// does it consult [`resolve_placeholder_xfrm`]'s slide->layout->
    /// master walk — so calling that same function again here, on the
    /// same `ph`/`layout_tree`/`master_tree` inputs, is guaranteed to
    /// report the identical level that produced the values already read
    /// off `resolve_scene_with_chain`'s own output (never a second,
    /// possibly-disagreeing placeholder match).
    ///
    /// **`fill`'s scope, stated plainly.** [`resolve_shape_fill`]/
    /// [`resolve_shape_fill_full`] resolve the shape's own direct fill and
    /// `p:style/a:fillRef` style-matrix tier only — **no placeholder-chain
    /// fill inheritance** (unlike `xfrm`): a shape whose own fill is
    /// unauthored and whose `p:style` is absent reports `resolved:null`
    /// even when its matching layout/master placeholder has a real fill,
    /// the same "position/size only" narrowing [`resolve_scene_with_
    /// chain`]'s own module doc comment already states for xfrm
    /// inheritance's color/style siblings. `parent_group_fill` is always
    /// `None` here (no ancestor-group fill inheritance tracked by this
    /// slice's top-level, recursive-but-flat search).
    ///
    /// # Errors
    /// `E_QUERY` when `query_json` names no `object_id` string field, or
    /// when `object_id` matches a real shape-tree node of a kind this
    /// slice does not answer (`p:pic`/`p:grpSp`/`p:graphicFrame` — see
    /// [`crate::model_view::ShapeSearchResult::Unsupported`](crate::model_view::ShapeSearchResult::Unsupported)'s own doc
    /// comment). `E_UNKNOWN_OBJECT` when `object_id` matches no shape-tree
    /// node on any slide at all.
    pub(super) fn model_view_shape(&self, query_json: &str) -> Result<String, XnError> {
        let object_id = crate::model_view::parse_shape_query(query_json)?;
        let target_hex = object_id.to_lowercase();

        for part_name in self.ordered_slide_part_names() {
            let Some(part) = self.package.part(&part_name) else {
                continue;
            };
            let Ok(slide_raw) = part.xml(&self.xml_limits) else {
                continue;
            };
            let mut diags = Vec::new();
            let Ok(Some(lifted)) = lift_part(slide_raw, &part_name, &mut diags) else {
                continue;
            };
            let Some(found) = crate::model_view::find_shape_by_id(&lifted.tree.shapes, &target_hex)
            else {
                continue;
            };
            // What the rest of this function reads off its target, taken
            // from whichever kind of node the target is. A picture answers
            // this query the way a shape does: it has a name, a box, a place
            // in the drawing order and a `p:spPr` of the very same type. It
            // has no text body, which is the one thing that differs.
            struct ShapeFacts<'a> {
                id: ObjectId,
                cnvpr_id: u32,
                name: &'a str,
                ph: &'a Option<xenon_model::tree::PhRef>,
                sp_pr: &'a Option<xenon_model::tree::SpPr>,
                body: &'a Option<xenon_model::tree::TextBody>,
                unknown: &'a UnknownBag,
                at: xenon_model::tree::ChildRef,
                /// The node's own authored transform, wherever its kind
                /// keeps it (`p:spPr`, a frame's `p:xfrm`, `p:grpSpPr`).
                own_xfrm: Option<&'a xenon_model::tree::Xfrm>,
                /// For a group: every object inside it, at any depth -- what
                /// its box on the slide is the union of.
                members: Vec<ObjectId>,
                is_group: bool,
                /// For a graphic frame: what it holds (see `"frame"`).
                frame: Option<&'static str>,
                /// For a picture: its `a:srcRect` (see `"crop"`).
                crop: Option<xenon_model::tree::SrcRect>,
            }
            fn member_ids(nodes: &[ShapeNode], out: &mut Vec<ObjectId>) {
                for node in nodes {
                    out.push(node.id());
                    if let ShapeNode::Group(g) = node {
                        member_ids(&g.children, out);
                    }
                }
            }
            let no_body: Option<xenon_model::tree::TextBody> = None;
            let no_sp_pr: Option<xenon_model::tree::SpPr> = None;
            let no_ph: Option<xenon_model::tree::PhRef> = None;
            let shape = match found {
                ShapeSearchResult::Shape(s) => ShapeFacts {
                    id: s.id,
                    cnvpr_id: s.cnvpr_id,
                    name: &s.name,
                    ph: &s.ph,
                    sp_pr: &s.sp_pr,
                    body: &s.body,
                    unknown: &s.unknown,
                    at: s.at,
                    own_xfrm: s.sp_pr.as_ref().and_then(|sp| sp.xfrm.as_ref()),
                    members: Vec::new(),
                    is_group: false,
                    frame: None,
                    crop: None,
                },
                ShapeSearchResult::Picture(p) => ShapeFacts {
                    id: p.id,
                    cnvpr_id: p.cnvpr_id,
                    name: &p.name,
                    ph: &p.ph,
                    sp_pr: &p.sp_pr,
                    body: &no_body,
                    unknown: &p.unknown,
                    at: p.at,
                    own_xfrm: p.sp_pr.as_ref().and_then(|sp| sp.xfrm.as_ref()),
                    members: Vec::new(),
                    is_group: false,
                    frame: None,
                    crop: Some(p.src_rect),
                },
                // A table, chart or diagram: no `p:spPr` (so no geometry or
                // fill of the kind a shape has) and no text body of its own.
                ShapeSearchResult::GraphicFrame(gf) => ShapeFacts {
                    id: gf.id,
                    cnvpr_id: gf.cnvpr_id,
                    name: &gf.name,
                    ph: &gf.ph,
                    sp_pr: &no_sp_pr,
                    body: &no_body,
                    unknown: &gf.unknown,
                    at: gf.at,
                    own_xfrm: gf.xfrm.as_ref(),
                    members: Vec::new(),
                    is_group: false,
                    frame: Some(match gf.graphic_ref.as_ref().map(|g| g.uri.as_str()) {
                        Some(uri) if uri.ends_with("/table") => "table",
                        Some(uri) if uri.ends_with("/chart") => "chart",
                        Some(uri) if uri.ends_with("/diagram") => "diagram",
                        _ => "other",
                    }),
                    crop: None,
                },
                ShapeSearchResult::Group(g) => {
                    let mut members = Vec::new();
                    member_ids(&g.children, &mut members);
                    ShapeFacts {
                        id: g.id,
                        cnvpr_id: g.cnvpr_id,
                        name: &g.name,
                        ph: &no_ph,
                        sp_pr: &no_sp_pr,
                        body: &no_body,
                        unknown: &g.unknown,
                        at: g.at,
                        own_xfrm: g.grp_sp_pr.as_ref().and_then(|sp| sp.xfrm.as_ref()),
                        members,
                        is_group: true,
                        frame: None,
                        crop: None,
                    }
                }
            };

            // The slide->layout->master->theme chain, best-effort at every
            // hop (a missing/malformed part degrades the chain rather than
            // failing the whole query — same posture `render.rs`'s own
            // identical chain already established).
            let layout_name =
                shape_find_rel_target(&self.package, &part_name, SHAPE_SLIDE_LAYOUT_REL_SUFFIX);
            let layout_tree = layout_name
                .as_deref()
                .and_then(|n| shape_try_lift_named_part(&self.package, n, &self.xml_limits));
            let master_name = layout_name.as_deref().and_then(|ln| {
                shape_find_rel_target(&self.package, ln, SHAPE_SLIDE_MASTER_REL_SUFFIX)
            });
            let master_tree = master_name
                .as_deref()
                .and_then(|n| shape_try_lift_named_part(&self.package, n, &self.xml_limits));
            let theme_name = master_name
                .as_deref()
                .and_then(|m| shape_find_rel_target(&self.package, m, SHAPE_THEME_REL_SUFFIX));
            let theme_raw = theme_name
                .as_deref()
                .and_then(|n| self.package.part(n))
                .and_then(|p| p.xml(&self.xml_limits).ok());

            let master_map = master_name
                .as_deref()
                .and_then(|m| shape_read_clr_map_for(&self.package, m, &self.xml_limits))
                .unwrap_or_default();
            let clr_map = effective_clr_map(Some(slide_raw), &master_map);
            let scheme = theme_name
                .as_deref()
                .and_then(|t| self.package.part(t))
                .and_then(|p| p.xml(&self.xml_limits).ok())
                .and_then(read_color_scheme)
                .unwrap_or_default();

            // xfrm + z_index: resolved once, from the same pure geometry
            // function every other consumer of "the resolved scene" uses.
            let (slide_w, slide_h) = self.slide_size_emu();
            let scene = resolve_scene_with_chain(
                &lifted.tree,
                layout_tree.as_ref(),
                master_tree.as_ref(),
                slide_w,
                slide_h,
            );
            // `(usize, &ResolvedShape)` is `Copy` (both components are),
            // so `resolved_entry` can be `.map`ped twice below without
            // re-searching `scene.shapes` a second time.
            let resolved_entry = scene
                .shapes
                .iter()
                .enumerate()
                .find(|(_, rs)| rs.id == shape.id);
            let z_index = resolved_entry.map(|(i, _)| i);
            // On the slide: the object's own resolved box, or -- for a group,
            // which the resolved scene walks into rather than lists -- the
            // union of its members' boxes.
            let bounds = {
                let mut acc: Option<(i64, i64, i64, i64)> = None;
                for rs in scene.shapes.iter().filter(|rs| {
                    if shape.is_group {
                        shape.members.contains(&rs.id)
                    } else {
                        rs.id == shape.id
                    }
                }) {
                    for (x, y) in rs.device_corners() {
                        acc = Some(match acc {
                            None => (x, y, x, y),
                            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                        });
                    }
                }
                acc.map(|(x0, y0, x1, y1)| (x0, y0, x1 - x0, y1 - y0))
            };
            let placed = (!shape.is_group)
                .then(|| scene.shapes.iter().find(|rs| rs.id == shape.id))
                .flatten()
                .map(|rs| upright_box(rs.device_corners()));
            // A group is not in the resolved scene's list; its transform is
            // read from its own `p:grpSpPr` instead.
            let group_xfrm = if shape.is_group {
                shape.own_xfrm.map(|x| {
                    let off = x.off_emu();
                    let ext = x.ext_emu();
                    ShapeXfrmView {
                        off: (off.x, off.y),
                        ext: (ext.cx, ext.cy),
                        rot_60kdeg: i64::from(x.rot_60kdeg),
                        flip_h: x.flip_h,
                        flip_v: x.flip_v,
                        provenance: "slide",
                    }
                })
            } else {
                None
            };
            let xfrm_data = group_xfrm.or_else(|| {
                resolved_entry.map(|(_, rs)| {
                    let provenance: &'static str = if shape.own_xfrm.is_some() {
                        "slide"
                    } else {
                        match shape.ph.as_ref().and_then(|ph| {
                            resolve_placeholder_xfrm(ph, layout_tree.as_ref(), master_tree.as_ref())
                        }) {
                            Some((_, PlaceholderLevel::Layout)) => "layout",
                            Some((_, PlaceholderLevel::Master)) => "master",
                            // Unreachable in practice: `resolved_entry`
                            // being `Some` means `resolve_scene_with_chain`
                            // itself found a value along exactly this same
                            // own-xfrm-then-placeholder-chain path. Kept as
                            // a named, non-panicking fallback rather than
                            // an `unwrap` (this crate's own `clippy::
                            // unwrap_used` deny) in case that invariant is
                            // ever violated by a future change on either
                            // side.
                            None => "layout",
                        }
                    };
                    ShapeXfrmView {
                        off: rs.local_off,
                        ext: rs.local_ext,
                        rot_60kdeg: rs.rot_60kdeg,
                        flip_h: rs.flip_h,
                        flip_v: rs.flip_v,
                        provenance,
                    }
                })
            });

            // geometry: a direct, un-inherited read of this shape's own
            // `p:spPr` bag (App L C.6.2's field list; see `crate::model_
            // view::ShapeGeometryView`'s own doc comment for the scope
            // line).
            let empty_bag = UnknownBag::default();
            let sp_pr_bag = shape.sp_pr.as_ref().map_or(&empty_bag, |sp| &sp.unknown);
            let geometry = crate::model_view::shape_geometry_from_sp_pr_bag(sp_pr_bag);

            // fill: own tier first, then the style-matrix tier — see this
            // method's own doc comment for the deliberately-not-inherited
            // scope.
            let own_fill = resolve_shape_fill(sp_pr_bag, &clr_map, &scheme);
            let full_fill = resolve_shape_fill_full(
                shape.unknown,
                sp_pr_bag,
                theme_raw,
                &clr_map,
                &scheme,
                None,
            );
            let fill = if let Some(c) = own_fill {
                ShapeFillView {
                    resolved: Some((c.r, c.g, c.b, c.a)),
                    provenance: "own".to_string(),
                }
            } else if let Some(c) = full_fill {
                let provenance = match shape_style_fill_ref(shape.unknown) {
                    Some(r) => format!("theme.fillStyleLst[{}]", r.idx),
                    None => "theme.fillStyleLst".to_string(),
                };
                ShapeFillView {
                    resolved: Some((c.r, c.g, c.b, c.a)),
                    provenance,
                }
            } else {
                ShapeFillView {
                    resolved: None,
                    provenance: "none".to_string(),
                }
            };

            // has_text: any paragraph carrying a run with real (non-empty)
            // text -- an authored-but-empty `p:txBody` (every run's own
            // `Run::text == ""`, e.g. a bare `<a:endParaRPr/>` paragraph)
            // reports `false`, not `true`: "fetch kind:\"text\" for
            // content" (App F.372) is honest only when there is content to
            // fetch.
            let has_text = shape.body.as_ref().is_some_and(|b| {
                b.paragraphs
                    .iter()
                    .any(|p| p.runs.iter().any(|r| !r.text.is_empty()))
            });

            // diagnostic_ids: the same already-retained `last_report`
            // `model_view`'s own `"diagnostics"` kind filters (`Engine::
            // model_view_diagnostics`'s own doc comment) -- never a fresh
            // `verify()` call from inside `model_view` (App L C.6.2:
            // "Responses are assembled from the model + sidecars only").
            let diagnostic_ids: Vec<String> =
                self.last_report.as_ref().map_or_else(Vec::new, |r| {
                    r.diagnostics
                        .iter()
                        .filter(|d| d.object_id == shape.id)
                        .map(|d| hex16(d.diagnostic_id))
                        .collect()
                });

            return Ok(crate::model_view::shape_response_json(
                &shape.id.to_hex(),
                shape.cnvpr_id,
                shape.name,
                crate::shape_kind::node_is_hidden(slide_raw, shape.at.node),
                shape.ph.as_ref(),
                xfrm_data.as_ref(),
                bounds,
                shape.frame,
                placed,
                shape
                    .crop
                    .map(|c| (c.l_pct1000, c.t_pct1000, c.r_pct1000, c.b_pct1000)),
                &geometry,
                &fill,
                has_text,
                z_index,
                &diagnostic_ids,
                &part_name,
            ));
        }

        Err(crate::model_view::unknown_object_error(&object_id))
    }
}
