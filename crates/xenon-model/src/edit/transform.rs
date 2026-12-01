//! The shape-transform edit path: where a shape is, how big, how turned.

use super::error::EditError;
use super::locate::{find_frame_xfrm_mut, find_transform_container_mut};
use super::package::reassemble_with_edited_part;
use super::recording::shape_xfrm_node_path;
use crate::emit::{emit_edited_part, EditKind, XfrmAttrsEdit, XfrmChildEdit, XfrmEdit};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use crate::tree::Xfrm;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// Apply one [`ShapeTransformEdit`] to `xfrm`, returning the
/// [`XfrmEdit`] the emitter needs to rewrite exactly what changed.
/// `xfrm_ordinal` is the element's own position among its siblings, or
/// `None` when it was inserted for this edit. Shared by every kind of
/// transform container: `p:spPr`, `p:grpSpPr` and a frame's `p:xfrm`.
fn apply_transform_edit(
    xfrm: &mut Xfrm,
    xfrm_ordinal: Option<u32>,
    edit: &ShapeTransformEdit,
    shape_id: ObjectId,
) -> Result<XfrmEdit, EditError> {
    // Snapshot prior state BEFORE mutating -- the "capture, then mutate"
    // discipline set_run_style_and_reserialize's ColorEdit capture follows.
    let prior_off_ordinal = xfrm.off.as_ref().map(|p| p.at.ordinal);
    let prior_ext_ordinal = xfrm.ext.as_ref().map(|s| s.at.ordinal);

    let off_edit = match edit.off {
        None => XfrmChildEdit::Untouched,
        Some((x, y)) => {
            xfrm.set_off(x, y);
            match prior_off_ordinal {
                Some(ordinal) => XfrmChildEdit::Replaced { ordinal },
                None => XfrmChildEdit::Inserted,
            }
        }
    };

    let ext_edit = match edit.ext {
        None => XfrmChildEdit::Untouched,
        Some((cx, cy)) => {
            if !xfrm.set_ext(cx, cy) {
                return Err(EditError::InvalidExtent { shape_id, cx, cy });
            }
            match prior_ext_ordinal {
                Some(ordinal) => XfrmChildEdit::Replaced { ordinal },
                None => XfrmChildEdit::Inserted,
            }
        }
    };

    // rot/flipH/flipV are a:xfrm's own ATTRIBUTES, not child elements --
    // infallible, and the only signal emit.rs needs is "did this call
    // touch this attribute at all" (XfrmAttrsEdit's own doc comment).
    let mut attrs_edit = XfrmAttrsEdit::default();
    if let Some(rot) = edit.rot_60kdeg {
        xfrm.set_rotation(rot);
        attrs_edit.rot = true;
    }
    if let Some(flip_h) = edit.flip_h {
        xfrm.set_flip_h(flip_h);
        attrs_edit.flip_h = true;
    }
    if let Some(flip_v) = edit.flip_v {
        xfrm.set_flip_v(flip_v);
        attrs_edit.flip_v = true;
    }

    Ok(XfrmEdit {
        off: off_edit,
        ext: ext_edit,
        attrs: attrs_edit,
        xfrm_ordinal,
    })
}

/// One shape's transform edit request: any subset of these two fields, both
/// combinable in a single [`set_shape_transform_and_reserialize`] call/one
/// re-save — the same "simultaneously or just alone" shape
/// [`RunStyleEdit`](super::run_style::RunStyleEdit) already establishes for run-level edits, one level up.
/// `Default` gives the all-`None` "nothing selected" starting point, which
/// [`set_shape_transform_and_reserialize`] itself treats as
/// [`EditError::NoTransformChangeRequested`], not a silent no-op success —
/// see that variant's own doc comment for the REL-REQ-5 reasoning.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShapeTransformEdit {
    /// New position, `(x, y)` in EMU
    /// ([`crate::tree::Xfrm::set_off`]'s own `(x, y)` shape); `None`
    /// leaves position untouched.
    pub off: Option<(i64, i64)>,
    /// New size, `(cx, cy)` in EMU ([`crate::tree::Xfrm::set_ext`]'s own
    /// `(cx, cy)` shape); `None` leaves size untouched. A negative `cx`/
    /// `cy` fails the whole call with [`EditError::InvalidExtent`] — see
    /// that variant's own doc comment ([`crate::tree::Xfrm::set_ext`]'s
    /// own ECMA `ST_PositiveCoordinate` reasoning), the same "invalid
    /// value fails the whole call" posture
    /// [`RunStyleEdit::size_centipt`](super::run_style::RunStyleEdit::size_centipt)'s own doc comment already documents
    /// for its own out-of-range case (unlike `off`, whose plain `(i64,
    /// i64)` shape has no invalid value to reject in the first place —
    /// [`crate::tree::Xfrm::set_off`] is infallible).
    pub ext: Option<(i64, i64)>,
    /// New rotation, in 1/60000 degree
    /// ([`crate::tree::Xfrm::set_rotation`]'s own unit); `None` leaves
    /// `@rot` untouched. Infallible, same reasoning as `off` — see
    /// [`crate::tree::Xfrm::set_rotation`]'s own doc comment for why every
    /// `i32` (including negative) is accepted.
    pub rot_60kdeg: Option<i32>,
    /// New horizontal-flip flag ([`crate::tree::Xfrm::set_flip_h`]);
    /// `None` leaves `@flipH` untouched.
    pub flip_h: Option<bool>,
    /// New vertical-flip flag ([`crate::tree::Xfrm::set_flip_v`]); `None`
    /// leaves `@flipV` untouched.
    pub flip_v: Option<bool>,
}

impl ShapeTransformEdit {
    /// True when every field is `None` — no actual change requested.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.off.is_none()
            && self.ext.is_none()
            && self.rot_60kdeg.is_none()
            && self.flip_h.is_none()
            && self.flip_v.is_none()
    }
}

/// **First-slice proof-of-primitive** — see this module's own doc comment
/// for the full scope/limits statement (the shape-level counterpart of
/// [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize)'s own run-level one). This is the
/// first SHAPE-level (not run-level) entry point this module ships: every
/// prior mutation this crate offers targets one text run's own `a:rPr`;
/// this one targets one shape's own `p:spPr/a:xfrm` instead — a genuinely
/// different tree level, reached through
/// [`crate::emit::EditKind::ShapeTransform`] rather than
/// [`crate::emit::EditKind::RunStyle`] (see that enum's own doc comment
/// for why the two are never combined in one [`crate::emit::emit_edited_part`]
/// call).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, walks its shape tree (at any nesting depth inside zero
/// or more `p:grpSp` ancestors, `find_shape_mut`'s own doc comment) to
/// the `p:sp`/`p:cxnSp` identified by `shape_id`, applies whichever fields
/// of `edit` are `Some`
/// (any subset of position/size/rotation/flipH/flipV, in one call —
/// [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`]/
/// [`crate::tree::Xfrm::set_rotation`]/[`crate::tree::Xfrm::set_flip_h`]/
/// [`crate::tree::Xfrm::set_flip_v`], reached through
/// [`crate::tree::SpPr::xfrm_or_insert`]), re-emits that one part's bytes
/// via [`emit_edited_part`] (every byte outside the touched `a:xfrm`
/// unchanged from the original — [`crate::emit`]'s own contract), and
/// reassembles the whole package
/// ([`reassemble_with_edited_part`] — identical reassembly discipline to
/// [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize)'s own, see that function's own doc
/// comment).
///
/// `edit.is_empty()` (every field `None`) is
/// [`EditError::NoTransformChangeRequested`] rather than a quiet `Ok`
/// no-op — see that variant's own doc comment. Every other
/// identity-resolution failure (`part_name`/`shape_id`, and
/// [`EditError::ShapeHasNoSpPr`] when the found shape has no `p:spPr` at
/// all) is checked and reported *before* any field of `edit` is applied to
/// the returned bytes — an invalid identity, or an out-of-range
/// `edit.ext` ([`EditError::InvalidExtent`]), fails the whole call: the
/// function only ever returns a freshly re-serialized whole package on
/// `Ok`, never a partial apply of some fields and not others on the bytes
/// a caller actually receives.
pub fn set_shape_transform_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: ShapeTransformEdit,
) -> Result<Vec<u8>, EditError> {
    set_shape_transform_and_reserialize_recording(pptx_bytes, part_name, shape_id, edit)
        .map(|(bytes, _changeset)| bytes)
}

/// [`set_shape_transform_and_reserialize`]'s own implementation,
/// additionally returning the IO-REQ-22 [`ChangeSet`] declaring what it
/// touched — see this module's "ChangeSet recording (IO-REQ-22)" section
/// for the full scope statement.
///
/// **One touch per APPLIED field, not one per call**, in the fixed order
/// `off`, `ext`, `rot`, `flipH`, `flipV` — the same order this function's
/// own body applies them in, and the same order [`ShapeTransformEdit`]
/// declares its fields in. A caller that moved a shape and a caller that
/// rotated it both changed exactly one part's bytes, and a single
/// whole-part touch could not tell those two apart in an audit trail;
/// [`crate::loss::EditOpKind`] already splits the same five fields into
/// five separate ops for the identical reason (see
/// [`crate::loss::EditOpKind::ShapeOffsetSet`]'s own doc comment). Fields
/// left `None` produce no record at all, so the log never claims a field
/// was written that was not.
///
/// Still no structural record, for [`set_run_text_and_reserialize_recording`](super::run_text::set_run_text_and_reserialize_recording)'s
/// own reason: this op rewrites one existing member and copies every other
/// through verbatim.
///
/// # Errors
/// Identical to [`set_shape_transform_and_reserialize`]'s own — this is
/// that function's body. In particular `edit.is_empty()` is still
/// [`EditError::NoTransformChangeRequested`], so the "no fields applied,
/// therefore an empty `ChangeSet`" case is unreachable rather than
/// silently successful.
pub fn set_shape_transform_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: ShapeTransformEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if edit.is_empty() {
        return Err(EditError::NoTransformChangeRequested { shape_id });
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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let xfrm_edit = if let Some(frame_xfrm) = find_frame_xfrm_mut(&mut lifted.tree.shapes, shape_id)
    {
        // A `p:graphicFrame` -- a table, a chart, a diagram -- carries its
        // own `p:xfrm` directly, with no `p:spPr` round it. The schema
        // requires one; a frame without it has no position to change.
        let xfrm = frame_xfrm
            .as_mut()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        let xfrm_ordinal = Some(xfrm.at.ordinal);
        apply_transform_edit(xfrm, xfrm_ordinal, &edit, shape_id)?
    } else {
        // `find_transform_container_mut` rather than `find_shape_mut`: this
        // op addresses a `p:grpSp`'s own `p:grpSpPr` and a `p:pic`'s
        // `p:spPr` as well as a `p:sp`/`p:cxnSp`'s -- see that function's
        // own doc comment.
        let sp_pr = find_transform_container_mut(&mut lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?
            .as_mut()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        // Captured BEFORE an `a:xfrm` is inserted: whether there was one
        // decides between rewriting it in place and inserting a fresh one.
        let xfrm_ordinal = sp_pr.xfrm.as_ref().map(|x| x.at.ordinal);
        apply_transform_edit(sp_pr.xfrm_or_insert(), xfrm_ordinal, &edit, shape_id)?
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ShapeTransform { xfrm_edit },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during mutation but not during re-emit"
        ),
    })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    // Built from `xfrm_edit` -- the record this function's own mutation
    // block produced while applying the edit -- NOT from the caller's
    // `edit` argument. The two agree today, but only one of them is
    // evidence of what was actually written: `XfrmChildEdit::Untouched` is
    // set by the same `match` arm that decides not to call
    // `Xfrm::set_off`/`set_ext` at all, and `XfrmAttrsEdit`'s three flags
    // by the same `if let Some(..)` blocks that call the attribute
    // setters. A future field whose application became conditional on
    // something beyond "the caller passed Some" would keep this log honest
    // for free; re-reading `edit` here would not.
    let mut changeset = ChangeSet::new();
    if !matches!(xfrm_edit.off, XfrmChildEdit::Untouched) {
        changeset.record_touch(part_name, Some(shape_xfrm_node_path(shape_id, "/off")))?;
    }
    if !matches!(xfrm_edit.ext, XfrmChildEdit::Untouched) {
        changeset.record_touch(part_name, Some(shape_xfrm_node_path(shape_id, "/ext")))?;
    }
    if xfrm_edit.attrs.rot {
        changeset.record_touch(part_name, Some(shape_xfrm_node_path(shape_id, "@rot")))?;
    }
    if xfrm_edit.attrs.flip_h {
        changeset.record_touch(part_name, Some(shape_xfrm_node_path(shape_id, "@flipH")))?;
    }
    if xfrm_edit.attrs.flip_v {
        changeset.record_touch(part_name, Some(shape_xfrm_node_path(shape_id, "@flipV")))?;
    }
    Ok((final_bytes, changeset))
}
