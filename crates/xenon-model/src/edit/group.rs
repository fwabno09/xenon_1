//! The group / ungroup edit path.

use super::error::EditError;
use super::package::reassemble_with_edited_part;
use super::recording::{added_shape_node_path, deleted_shape_node_path};
use super::shape_lifecycle::mint_next_cnvpr_id;
use crate::emit::{
    emit_part_with_new_group, emit_part_with_ungrouped_group, shape_or_subtree_contains,
    XfrmAttrsEdit, XfrmChildEdit, XfrmEdit,
};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use crate::tree::{PointEmu, ShapeNode, SizeEmu, Xfrm};
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// Q16.16 fixed-point "1.0" — numerically identical to
/// `xenon_layout::affine::FX_ONE` (`65536`), duplicated here rather than
/// imported: this crate sits BELOW `xenon-layout` in this workspace's own
/// locked crate layering (SPEC-02: `opc <- model <- layout <- raster`, no
/// back edges — CLAUDE.md's own iron rule; this crate's own `Cargo.toml`
/// has no `xenon-layout` dependency at all, and adding one would invert
/// the layering [`ungroup_shapes_and_reserialize`] otherwise composes
/// correctly with). [`round_emu_local`]'s own doc comment carries the
/// matching duplication of App K B.46's rounding rule this constant is
/// used with.
const FX_ONE: i64 = 1 << 16;

/// Full circle in 60000ths of a degree (`360 * 60000`) — the same constant
/// `xenon_layout::affine::normalize_rot_60k` uses to normalize `@rot`
/// (necessarily duplicated, [`FX_ONE`]'s own doc comment); this module
/// only ever needs it for one check
/// ([`ungroup_shapes_and_reserialize`]'s own "is this group's own rotation
/// the ECMA identity" gate), not the full sin/cos table that function's
/// own module builds on top of it.
pub(super) const FULL_CIRCLE_60K_LOCAL: i64 = 21_600_000;

/// App K B.46's half-away-from-zero rounding rule — byte-for-byte the same
/// algorithm as `xenon_layout::math::round_emu` (that function's own doc
/// comment carries the full citation, including the documented
/// negative-branch deviation from the appendix's own literal pseudocode
/// this implementation also follows). Necessarily duplicated here rather
/// than imported — see [`FX_ONE`]'s own doc comment for why — so
/// [`group_shapes_and_reserialize`]/[`ungroup_shapes_and_reserialize`]'s
/// own child-coordinate-remap arithmetic agrees, value for value, with
/// `xenon_layout::affine::child_remap_transform` — the exact formula the
/// RENDERER composes group+child transforms with — rather than merely
/// being mathematically equivalent to it. This crate's own test suite
/// cross-checks this function against `xenon-layout`'s own published
/// worked values (the best available substitute for sharing the one
/// implementation directly).
///
/// # Panics
///
/// Same documented boundary as the original: panics if the rounded result
/// does not fit in `i64` — not reachable from real EMU-range geometry
/// (SPEC-14's ceilings), an internal invariant rather than a user-facing
/// failure mode. Matched exactly, deliberately, not softened into a
/// saturating/silent fallback: diverging from the original's own documented
/// behavior here would make this duplicate NOT byte-for-byte the same
/// algorithm, defeating the one reason it exists.
fn round_emu_local(num: i128, den: i128) -> i64 {
    debug_assert!(den > 0);
    let (q, r) = (num.div_euclid(den), num.rem_euclid(den));
    let bump: i128 = if num >= 0 {
        i128::from(r * 2 >= den)
    } else {
        i128::from(r * 2 > den)
    };
    i64::try_from(q + bump).unwrap_or_else(|_| {
        panic!("EMU overflow in round_emu_local({num}, {den}): ceilings should prevent this")
    })
}

/// The group child-to-parent coordinate remap's own linear (per-axis
/// scale) component — byte-for-byte the same computation as
/// `xenon_layout::affine`'s own private `axis_scale_fx` (necessarily
/// duplicated, [`FX_ONE`]'s own doc comment). `None` when `domain_ext`
/// (the `a:chExt` component being divided by) is `<= 0` — LR-A6's own
/// degenerate rule, the renderer's own scale-to-zero-with-diagnostic
/// clamp — [`ungroup_shapes_and_reserialize`] treats this as a named,
/// unsupported case ([`EditError::UngroupUnsupportedChildScale`]) rather
/// than silently inverting through a zero scale.
fn axis_scale_fx_local(range_ext: i64, domain_ext: i64) -> Option<i64> {
    if domain_ext <= 0 {
        None
    } else {
        Some(round_emu_local(
            i128::from(range_ext) * i128::from(FX_ONE),
            i128::from(domain_ext),
        ))
    }
}

/// Apply one already-resolved Q16.16 axis scale to one EMU value —
/// byte-for-byte the same computation as `xenon_layout::affine`'s own
/// private `fx_apply_1d` (necessarily duplicated, [`FX_ONE`]'s own doc
/// comment).
fn fx_apply_1d_local(scale_fx: i64, v: i64) -> i64 {
    round_emu_local(i128::from(scale_fx) * i128::from(v), i128::from(FX_ONE))
}

/// Whichever of `node`'s own five [`ShapeNode`] variants carries a
/// queryable `a:xfrm`, read uniformly — [`crate::tree::Shape`]/
/// [`crate::tree::Picture`]/[`crate::tree::GroupShape`] all wrap theirs in
/// a `p:spPr`/`p:grpSpPr` ([`crate::tree::SpPr::xfrm`]);
/// [`crate::tree::GraphicFrame`] carries its own `p:xfrm` as a direct
/// field instead, no `p:spPr` wrapper at all ([`crate::tree::GraphicFrame`]'s
/// own doc comment). `None` covers every "nothing to read" case uniformly:
/// no `p:spPr`/`p:grpSpPr` at all, or one present with no `a:xfrm` inside
/// it.
fn node_xfrm(node: &ShapeNode) -> Option<&Xfrm> {
    match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s.sp_pr.as_ref()?.xfrm.as_ref(),
        ShapeNode::Picture(p) => p.sp_pr.as_ref()?.xfrm.as_ref(),
        ShapeNode::GraphicFrame(gf) => gf.xfrm.as_ref(),
        ShapeNode::Group(g) => g.grp_sp_pr.as_ref()?.xfrm.as_ref(),
    }
}

/// The mutable counterpart of [`node_xfrm`] — same coverage, same `None`
/// cases, `&mut` throughout so [`ungroup_shapes_and_reserialize`] can call
/// [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`] against
/// whichever variant `node` actually is without a five-armed match at every
/// call site.
fn node_xfrm_mut(node: &mut ShapeNode) -> Option<&mut Xfrm> {
    match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s.sp_pr.as_mut()?.xfrm.as_mut(),
        ShapeNode::Picture(p) => p.sp_pr.as_mut()?.xfrm.as_mut(),
        ShapeNode::GraphicFrame(gf) => gf.xfrm.as_mut(),
        ShapeNode::Group(g) => g.grp_sp_pr.as_mut()?.xfrm.as_mut(),
    }
}

/// `node`'s own effective `a:off`/`a:ext` — [`node_xfrm`]'s own read, with
/// ECMA's own "absent defaults to 0" convention applied
/// ([`crate::tree::Xfrm::off_emu`]/[`crate::tree::Xfrm::ext_emu`]) when
/// `node` has no `a:xfrm` at all ([`node_xfrm`] returned `None`) —
/// [`group_shapes_and_reserialize`]'s own bounding-box computation reads
/// every target through this, the same "absent means the ECMA default, not
/// an error" posture this crate already takes for a shape-transform EDIT's
/// own untouched fields.
fn node_off_ext(node: &ShapeNode) -> (PointEmu, SizeEmu) {
    match node_xfrm(node) {
        Some(xfrm) => (xfrm.off_emu(), xfrm.ext_emu()),
        None => (PointEmu { x: 0, y: 0 }, SizeEmu { cx: 0, cy: 0 }),
    }
}

/// PowerPoint's own actual auto-naming convention for a freshly-synthesized
/// group with no caller-supplied name (there is no [`NewShapeSpec::name`](super::shape_lifecycle::NewShapeSpec::name)-
/// style override for [`group_shapes_and_reserialize`] — its own signature,
/// unlike [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s, has no room for one) — mirrors
/// `default_shape_name`'s own naming pattern for the three
/// [`NewShapeKind`](super::shape_lifecycle::NewShapeKind) variants, one more shape kind.
fn default_group_name(cnvpr_id: u32) -> String {
    format!("Group {cnvpr_id}")
}

/// Whether `shape_id` exists ANYWHERE among `shapes` (top-level or nested
/// inside any depth of `p:grpSp`) — used only to distinguish "does not
/// exist in this part's shape tree at all"
/// ([`EditError::GroupTargetNotFound`]/[`EditError::UngroupTargetNotFound`])
/// from "exists, but nested" ([`EditError::GroupTargetNotTopLevel`]/
/// [`EditError::UngroupTargetNotTopLevel`]) once a direct top-level lookup
/// has already failed. Delegates to [`shape_or_subtree_contains`] (widened
/// to `pub(crate)` for this reuse) rather than a second, independently
/// written recursive walk — the exact "the splice logic exists in exactly
/// one place" posture this crate already follows elsewhere (this module's
/// own doc comment, [`reassemble_with_edited_part`]'s own doc comment).
fn found_anywhere(shapes: &[ShapeNode], shape_id: ObjectId) -> bool {
    shapes
        .iter()
        .any(|n| shape_or_subtree_contains(n, shape_id))
}

/// **Second CREATE primitive** (as of this slice) — see this module's own
/// doc comment for the full arithmetic reasoning
/// ([`group_shapes_and_reserialize`]'s own paragraph there) and
/// [`ungroup_shapes_and_reserialize`]'s own doc comment for its
/// mathematical inverse.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module already uses), resolves every one of `shape_ids` to a TOP-LEVEL
/// [`crate::tree::ShapeNode`] on the named part's own `p:spTree`
/// ([`EditError::GroupTargetNotFound`]/[`EditError::GroupTargetNotTopLevel`]
/// otherwise), computes the axis-aligned union bounding box of every
/// target's own [`node_off_ext`] (each span, independently, corner-order-
/// normalized so a target authored with a negative `a:ext` component still
/// contributes its true left/right or top/bottom edge —
/// [`crate::tree::SizeEmu`]'s own doc comment: "negative extents are
/// preserved in the model"), clamped to at least `1` EMU on each axis
/// (LR-A6's own degenerate-scale rule: a zero-or-negative `a:chExt`
/// component would clamp the renderer's own child-remap scale to zero on
/// that axis, collapsing every child to a single point — since this
/// function always sets `a:chExt` numerically equal to its own `a:ext`,
/// floor-clamping the computed extent to `1` keeps the remap's own scale
/// exactly `FX_ONE` on both axes regardless of how degenerate the input
/// bounding box was, at the cost of the group's own reported size being at
/// least `1` EMU wider/taller than the true bounding box in that specific
/// degenerate case — a deliberately conservative, "always exactly
/// position-preserving" choice over a numerically-truer but occasionally-
/// degenerate one), mints a fresh `p:cNvPr@id` strictly greater than every
/// `cNvPr@id` already present anywhere in the part's shape tree
/// ([`mint_next_cnvpr_id`], the same helper [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)
/// already uses, reused verbatim — its own doc comment's "unique across
/// the WHOLE slide" reasoning applies identically to a freshly-minted
/// GROUP id), and hands all of this to
/// [`crate::emit::emit_part_with_new_group`] to actually splice the bytes:
/// every target's own byte span moved, completely unmodified, inside a
/// freshly-synthesized `p:grpSp` at the position of the earliest target
/// among the part's own top-level siblings, every other top-level sibling
/// left untouched. The whole package is reassembled exactly the same way
/// every other entry point in this module does
/// ([`reassemble_with_edited_part`]).
///
/// Returns the newly-created group's own [`ObjectId`]
/// (`ObjectId::derive_shape(part_name, minted_id)`) ALONGSIDE the new
/// package bytes — the same "the caller has no way to name the thing it
/// just asked this function to create" reasoning
/// [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s own doc comment already gives for its
/// own analogous return shape.
///
/// # Scope, precisely (v1 boundaries — stated plainly, not silently
/// dropped, matching every other module in this crate's own "narrower
/// than the full addressable surface" posture)
///
/// - **`shape_ids` must have at least 2 entries, no duplicates** — checked,
///   and rejected with a named error
///   ([`EditError::TooFewGroupTargets`]/[`EditError::DuplicateGroupTarget`]),
///   entirely before `pptx_bytes` is even opened, the same earliest-
///   possible "reject before writing anything" point
///   [`set_run_text_and_reserialize`](super::run_text::set_run_text_and_reserialize)'s own doc comment already
///   establishes as this module's standing discipline.
/// - **Every target must already be a TOP-LEVEL `p:spTree` child** — not
///   nested inside any existing `p:grpSp`
///   ([`EditError::GroupTargetNotTopLevel`]). Grouping an already-nested
///   shape into a second, different group is a real, separate feature for
///   a later slice.
/// - **Any [`ShapeNode`] kind may be a target** (`p:sp`/`p:cxnSp`/`p:pic`/
///   `p:graphicFrame`/`p:grpSp` all structurally support being a `p:grpSp`
///   child per ECMA's own `EG_ShapeGroupElements` choice group) — unlike
///   [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)/[`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize)'s
///   own `p:sp`/`p:cxnSp`-only restriction, this function never edits a
///   target's own content at all, only relocates its already-valid,
///   unmodified byte span — there is no kind-specific structural risk the
///   way an in-place content mutation would have, so no kind restriction is
///   needed.
/// - **No caller-supplied name.** The new group is always auto-named
///   PowerPoint-style ([`default_group_name`]) — this function's own fixed
///   signature has no room for a [`NewShapeSpec::name`](super::shape_lifecycle::NewShapeSpec::name)-style override.
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::TooFewGroupTargets`]/
/// [`EditError::DuplicateGroupTarget`] for the two pre-flight checks above;
/// [`EditError::GroupTargetNotFound`]/[`EditError::GroupTargetNotTopLevel`]
/// per target once the part is open.
pub fn group_shapes_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_ids: &[ObjectId],
) -> Result<(Vec<u8>, ObjectId), EditError> {
    group_shapes_and_reserialize_recording(pptx_bytes, part_name, shape_ids)
        .map(|(bytes, group_id, _changeset)| (bytes, group_id))
}

/// [`group_shapes_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// **One touch, naming the group that now exists.** The members are moved
/// into it, not edited: their own identities, properties and relative
/// order survive, so they get no records of their own — the same reasoning
/// [`ungroup_shapes_and_reserialize_recording`] applies in the other
/// direction. The new group's id is returned and named in the log, so an
/// audit reader can join the record to the id a caller went on to target.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`group_shapes_and_reserialize`]'s own.
pub fn group_shapes_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_ids: &[ObjectId],
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
    if shape_ids.len() < 2 {
        return Err(EditError::TooFewGroupTargets {
            count: shape_ids.len(),
        });
    }
    for i in 0..shape_ids.len() {
        for j in (i + 1)..shape_ids.len() {
            if shape_ids[i] == shape_ids[j] {
                return Err(EditError::DuplicateGroupTarget {
                    shape_id: shape_ids[i],
                });
            }
        }
    }

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    // **Validated in two passes, and the order is deliberate.** Pass one
    // asks whether each target is a real top-level node at all; pass two
    // asks whether each one has a position of its own. A request with
    // problems of both kinds reports the structural one first, because it
    // is the one a caller cannot fix within the request: a nested target
    // has to be ungrouped out of its current group, while a missing
    // position is one `set_shape_transform` away. One interleaved loop
    // would instead report whichever problem happened to sit on the
    // earliest-listed target, making the error depend on the caller's
    // list order rather than on what is actually wrong.
    let mut nodes: Vec<(ObjectId, &ShapeNode)> = Vec::with_capacity(shape_ids.len());
    for &shape_id in shape_ids {
        let Some(node) = lifted.tree.shapes.iter().find(|n| n.id() == shape_id) else {
            let nested = found_anywhere(&lifted.tree.shapes, shape_id);
            return Err(if nested {
                EditError::GroupTargetNotTopLevel { shape_id }
            } else {
                EditError::GroupTargetNotFound { shape_id }
            });
        };
        nodes.push((shape_id, node));
    }
    // Checked BEFORE `node_off_ext`, whose `(0, 0)` answer for a node with
    // no transform would otherwise enter the union below as if it were a
    // measured position. See `EditError::GroupTargetHasNoXfrm`.
    for &(shape_id, node) in &nodes {
        if node_xfrm(node).is_none() {
            return Err(EditError::GroupTargetHasNoXfrm { shape_id });
        }
    }

    let mut min_x = i64::MAX;
    let mut min_y = i64::MAX;
    let mut max_x = i64::MIN;
    let mut max_y = i64::MIN;
    for &(_, node) in &nodes {
        let (off, ext) = node_off_ext(node);
        let (x0, x1) = (off.x, off.x.saturating_add(ext.cx));
        let (lo_x, hi_x) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        min_x = min_x.min(lo_x);
        max_x = max_x.max(hi_x);
        let (y0, y1) = (off.y, off.y.saturating_add(ext.cy));
        let (lo_y, hi_y) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
        min_y = min_y.min(lo_y);
        max_y = max_y.max(hi_y);
    }

    let off = (min_x, min_y);
    let ext = (
        max_x.saturating_sub(min_x).max(1),
        max_y.saturating_sub(min_y).max(1),
    );

    let minted_id = mint_next_cnvpr_id(&lifted.tree.shapes);
    let name = default_group_name(minted_id);

    let new_part_bytes =
        emit_part_with_new_group(&tree, &lifted, shape_ids, minted_id, &name, off, ext)
            .ok_or_else(|| EditError::Internal {
                detail: format!(
                    "{part_name}: group targets resolved during validation but not during \
                     re-emit"
                ),
            })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let created = ObjectId::derive_shape(part_name, minted_id);
    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(added_shape_node_path(created)))?;
    Ok((final_bytes, created, changeset))
}

/// **Mathematical inverse of [`group_shapes_and_reserialize`]** — see this
/// module's own doc comment for the full arithmetic reasoning and stated
/// v1 scope. [`crate::loss::EditOpKind::ShapesUngrouped`] is this
/// primitive's own loss-detector contract — a positional
/// splice-congruence argument, not the byte-span multiset
/// [`crate::loss::EditOpKind::ShapesGrouped`] uses for the CREATE
/// direction one level up (that variant's own doc comment states plainly
/// why the multiset argument does not extend to this function: dissolving
/// a group genuinely rewrites every promoted child's own `a:off`/`a:ext`,
/// see this doc comment's own paragraph below for exactly how) — see
/// [`crate::loss::EditOpKind::ShapesUngrouped`]'s own doc comment for the
/// full argument.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module already uses), resolves `group_id` to a TOP-LEVEL
/// [`crate::tree::ShapeNode::Group`] on the named part's own `p:spTree`
/// ([`EditError::UngroupTargetNotFound`]/[`EditError::UngroupTargetNotTopLevel`]
/// otherwise), reads its own `p:grpSpPr/a:xfrm`
/// ([`EditError::UngroupGroupHasNoXfrm`] if absent), validates its own
/// `rot`/`flipH`/`flipV` are all at the ECMA identity
/// ([`EditError::UngroupUnsupportedGroupTransform`] otherwise) and that its
/// own child-coordinate remap scale is uniform and strictly positive on
/// both axes ([`EditError::UngroupUnsupportedChildScale`] otherwise —
/// [`axis_scale_fx_local`]'s own doc comment for the exact fixed-point
/// computation, byte-for-byte the same one
/// `xenon_layout::affine::child_remap_transform` itself performs), then
/// validates EVERY child has its own `a:xfrm` to rewrite
/// ([`EditError::UngroupChildHasNoXfrm`] otherwise) — all of this read-only
/// validation completing, and any of it free to fail, entirely BEFORE this
/// function mutates a single child's `a:off`/`a:ext`.
///
/// Once validated, mutates each child's own [`Xfrm`] in place via
/// [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`] — the SAME
/// two setters [`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize) already uses, reused
/// verbatim — to the position [`fx_apply_1d_local`] (the group's own
/// resolved scale and translation, applied exactly the way
/// `xenon_layout::affine::child_remap_transform`'s own `apply_point`/
/// `apply_linear` would) computes from that child's own PRIOR `a:off`/
/// `a:ext`. `a:rot`/`flipH`/`flipV`, `p:txBody`, and everything else about
/// each child is never touched — the v1 "uniform, identity-group-rotation"
/// scope this module's own doc comment states is exactly what makes this
/// safe: a uniform scale commutes with a child's own rotation regardless of
/// its value, so leaving it byte-for-byte unchanged while only rewriting
/// `a:off`/`a:ext` is provably exact under that scope, not an
/// approximation. Hands the whole thing to
/// [`crate::emit::emit_part_with_ungrouped_group`] to actually splice the
/// bytes: every child's own (possibly rewritten) element promoted to a
/// fresh top-level `p:spTree` child, in original relative order, at the
/// position the group itself used to occupy; the group's own `p:grpSp`
/// wrapper — its own `p:nvGrpSpPr` (id/name/non-visual properties),
/// `p:grpSpPr`'s own content beyond `a:xfrm`, and any unknown content
/// recorded as a direct child of `p:grpSp` itself — is discarded entirely,
/// a real and inherent fidelity boundary of dissolving a group (stated
/// honestly, not silently claimed lossless): once the group itself ceases
/// to exist, there is no surviving element for content that was uniquely
/// attached to the WRAPPER, rather than to one of its children, to
/// reattach to. The whole package is reassembled exactly the same way every
/// other entry point in this module does ([`reassemble_with_edited_part`]).
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself; the six group/child validation
/// failures named above; [`EditError::InvalidExtent`] in the rare case a
/// child's own PRIOR `a:ext` was itself already negative (an
/// adversarial/malformed-input case — [`crate::tree::SizeEmu`]'s own doc
/// comment: negative extents are preserved, not rejected, at lift time)
/// and the computed new extent is therefore also negative — the same named
/// error, and the same ECMA `a:ext`/`ST_PositiveCoordinate` reasoning,
/// [`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize)'s own doc comment already gives
/// for its own analogous case.
pub fn ungroup_shapes_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    group_id: ObjectId,
) -> Result<Vec<u8>, EditError> {
    ungroup_shapes_and_reserialize_recording(pptx_bytes, part_name, group_id)
        .map(|(bytes, _changeset)| bytes)
}

/// [`ungroup_shapes_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it removed.
///
/// **One touch, naming the group that no longer exists.** Its former
/// children survive with their own identities intact and are promoted into
/// the group's parent; they are not edited, only re-parented, so they get
/// no records of their own — the same "renumbered, not edited" reasoning
/// [`insert_paragraph_and_reserialize_recording`](super::paragraph::insert_paragraph_and_reserialize_recording) applies to its later
/// siblings.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`ungroup_shapes_and_reserialize`]'s own.
pub fn ungroup_shapes_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    group_id: ObjectId,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let group_idx = match lifted.tree.shapes.iter().position(|n| n.id() == group_id) {
        Some(i) if matches!(lifted.tree.shapes[i], ShapeNode::Group(_)) => i,
        Some(_) => return Err(EditError::UngroupTargetNotFound { group_id }),
        None => {
            let nested = found_anywhere(&lifted.tree.shapes, group_id);
            return Err(if nested {
                EditError::UngroupTargetNotTopLevel { group_id }
            } else {
                EditError::UngroupTargetNotFound { group_id }
            });
        }
    };

    let (sx, sy, tx, ty) = {
        let ShapeNode::Group(group) = &lifted.tree.shapes[group_idx] else {
            return Err(EditError::Internal {
                detail: format!("{part_name}: ungroup target lost its Group kind"),
            });
        };
        let xfrm = group
            .grp_sp_pr
            .as_ref()
            .and_then(|sp| sp.xfrm.as_ref())
            .ok_or(EditError::UngroupGroupHasNoXfrm { group_id })?;

        let rot_is_identity = i64::from(xfrm.rot_60kdeg).rem_euclid(FULL_CIRCLE_60K_LOCAL) == 0;
        if !rot_is_identity || xfrm.flip_h || xfrm.flip_v {
            return Err(EditError::UngroupUnsupportedGroupTransform { group_id });
        }

        let off = xfrm.off_emu();
        let ext = xfrm.ext_emu();
        let ch_off = xfrm.ch_off.as_ref().map_or((0i64, 0i64), |p| (p.x, p.y));
        let ch_ext = xfrm.ch_ext.as_ref().map_or((0i64, 0i64), |s| (s.cx, s.cy));

        let sx = axis_scale_fx_local(ext.cx, ch_ext.0);
        let sy = axis_scale_fx_local(ext.cy, ch_ext.1);
        let (sx, sy) = match (sx, sy) {
            (Some(sx), Some(sy)) if sx == sy && sx > 0 => (sx, sy),
            _ => return Err(EditError::UngroupUnsupportedChildScale { group_id }),
        };
        let tx = off.x.saturating_sub(fx_apply_1d_local(sx, ch_off.0));
        let ty = off.y.saturating_sub(fx_apply_1d_local(sy, ch_off.1));
        (sx, sy, tx, ty)
    };

    // Read-only pass: every child must already have its own a:xfrm --
    // checked, and any failure reported, entirely before the mutating pass
    // below touches anything (this module's own "reject before writing
    // anything" discipline).
    {
        let ShapeNode::Group(group) = &lifted.tree.shapes[group_idx] else {
            return Err(EditError::Internal {
                detail: format!("{part_name}: ungroup target lost its Group kind"),
            });
        };
        for child in &group.children {
            if node_xfrm(child).is_none() {
                return Err(EditError::UngroupChildHasNoXfrm {
                    group_id,
                    child_id: child.id(),
                });
            }
        }
    }

    let child_edits = {
        let ShapeNode::Group(group) = &mut lifted.tree.shapes[group_idx] else {
            return Err(EditError::Internal {
                detail: format!("{part_name}: ungroup target lost its Group kind"),
            });
        };
        let mut child_edits: Vec<XfrmEdit> = Vec::with_capacity(group.children.len());
        for child in &mut group.children {
            let child_id = child.id();
            let Some(xfrm) = node_xfrm_mut(child) else {
                return Err(EditError::Internal {
                    detail: format!(
                        "{part_name}: group child {} lost its xfrm between validation and \
                         mutation",
                        child_id.to_hex()
                    ),
                });
            };
            let xfrm_ordinal = Some(xfrm.at.ordinal);
            let prior_off_ordinal = xfrm.off.as_ref().map(|p| p.at.ordinal);
            let prior_ext_ordinal = xfrm.ext.as_ref().map(|s| s.at.ordinal);

            let prior_off = xfrm.off_emu();
            let prior_ext = xfrm.ext_emu();
            let new_off_x = fx_apply_1d_local(sx, prior_off.x).saturating_add(tx);
            let new_off_y = fx_apply_1d_local(sy, prior_off.y).saturating_add(ty);
            let new_ext_cx = fx_apply_1d_local(sx, prior_ext.cx);
            let new_ext_cy = fx_apply_1d_local(sy, prior_ext.cy);

            xfrm.set_off(new_off_x, new_off_y);
            let off_edit = match prior_off_ordinal {
                Some(ordinal) => XfrmChildEdit::Replaced { ordinal },
                None => XfrmChildEdit::Inserted,
            };

            if !xfrm.set_ext(new_ext_cx, new_ext_cy) {
                return Err(EditError::InvalidExtent {
                    shape_id: child_id,
                    cx: new_ext_cx,
                    cy: new_ext_cy,
                });
            }
            let ext_edit = match prior_ext_ordinal {
                Some(ordinal) => XfrmChildEdit::Replaced { ordinal },
                None => XfrmChildEdit::Inserted,
            };

            child_edits.push(XfrmEdit {
                off: off_edit,
                ext: ext_edit,
                attrs: XfrmAttrsEdit::default(),
                xfrm_ordinal,
            });
        }
        child_edits
    };

    let new_part_bytes = emit_part_with_ungrouped_group(&tree, &lifted, group_id, &child_edits)
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: ungroup target resolved during mutation but not during re-emit"
            ),
        })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(deleted_shape_node_path(group_id)))?;
    Ok((final_bytes, changeset))
}
