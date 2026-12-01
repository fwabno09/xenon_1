//! The shape-line edit path: a shape's outline.

use super::background::parse_rgb_hex;
use super::error::EditError;
use super::fill::rgb_hex_bytes;
use super::locate::find_shape;
use super::package::reassemble_with_edited_part;
use super::recording::shape_pr_node_path;
use crate::emit::{
    emit_edited_part, DashKind, EditKind, LineCapKind, LineEndWrite, LineJoinKind, LnWrite,
};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use crate::tree::FillChoiceKind;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// One shape's line (`a:ln`) edit request for
/// [`set_shape_line_and_reserialize`] -- unlike [`ShapeFillEdit`](super::fill::ShapeFillEdit)/
/// [`SlideBackgroundEdit`](super::background::SlideBackgroundEdit), a plain all-`Option` struct in the same
/// "any subset, all combinable in one call" shape [`RunStyleEdit`](super::run_style::RunStyleEdit)/
/// [`ShapeTransformEdit`](super::transform::ShapeTransformEdit) already establish: `width_emu` and `rgb_hex`
/// are two genuinely independent `CT_LineProperties` concerns (an
/// attribute and a nested child -- [`crate::emit::LnWrite`]'s own doc
/// comment), so "set the width alone", "set the color alone", or both
/// together in one call/one re-save are all real, useful shapes this
/// primitive supports -- not the single indivisible choice
/// [`ShapeFillEdit`](super::fill::ShapeFillEdit)'s own two variants represent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShapeLineEdit {
    /// New solid RGB line color (`a:ln/a:solidFill/a:srgbClr@val`),
    /// case-insensitive six-hex-digit input ([`parse_rgb_hex`] -- the
    /// identical validation rule [`ShapeFillEdit::Solid`](super::fill::ShapeFillEdit::Solid)/
    /// [`SlideBackgroundEdit::Solid`](super::background::SlideBackgroundEdit::Solid) already commit to); `None` leaves
    /// the line's own fill child untouched. `Some` with an invalid hex
    /// fails the whole call with [`EditError::InvalidLineColor`].
    pub rgb_hex: Option<String>,
    /// New `a:ln@w` (line width, EMU; ECMA `ST_LineWidth`); `None` leaves
    /// `@w` untouched. `Some(w)` with `w < 0` fails the whole call with
    /// [`EditError::InvalidLineWidth`] -- see that variant's own doc
    /// comment for why no narrower upper bound is enforced.
    pub width_emu: Option<i64>,
    /// New `a:ln@cap` -- how the stroke's two ends are drawn.
    pub cap: Option<LineCapKind>,
    /// New `a:prstDash@val` -- the dash pattern.
    pub dash: Option<DashKind>,
    /// New join choice child -- how two segments meet at a corner.
    pub join: Option<LineJoinKind>,
    /// New `a:headEnd` -- the marker at the line's start.
    pub head_end: Option<LineEndWrite>,
    /// New `a:tailEnd` -- the marker at the line's end.
    pub tail_end: Option<LineEndWrite>,
}

impl ShapeLineEdit {
    /// True when every field is `None` -- no actual change requested.
    fn is_empty(&self) -> bool {
        self.rgb_hex.is_none()
            && self.width_emu.is_none()
            && self.cap.is_none()
            && self.dash.is_none()
            && self.join.is_none()
            && self.head_end.is_none()
            && self.tail_end.is_none()
    }
}

/// **First-slice proof-of-primitive** -- see this module's own doc
/// comment for the general "mutate a value, then re-save" posture every
/// entry point in this module shares. Targets `p:spPr/a:ln` (ECMA-376
/// §20.1.2.2.24 `CT_LineProperties`) -- schema-positioned as
/// `p:spPr`'s own next sequence slot immediately after the fill choice
/// (`EG_FillProperties?, ln?, EG_EffectProperties?, …` -- see
/// [`set_shape_fill_and_reserialize`](super::fill::set_shape_fill_and_reserialize)'s own doc comment for the fuller
/// sequence this is a part of).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, then calls [`crate::lift::scan_sp_pr_fill_and_ln`]
/// against the target shape's own `p:spPr` node -- purely, when `rgb_hex`
/// is `Some`, to REJECT an already-recognized-as-unsupported existing
/// nested fill choice up front (see
/// [`set_shape_fill_and_reserialize`](super::fill::set_shape_fill_and_reserialize)'s own doc comment for why this is a
/// throwaway, on-demand scan, never a permanent model field, one schema
/// level up). "Up to 2 levels of fresh-vs-replace nesting" (this
/// primitive's own defining shape) -- whether `a:ln` itself is pre-
/// existing or freshly inserted, and, independently, whether ITS OWN
/// nested fill child is -- is instead resolved entirely inside
/// [`crate::emit::emit_sp_pr_ln`]/[`crate::emit::emit_ln`]
/// ([`crate::emit::LnFillEdit`]'s own doc comment), which re-run the
/// identical scan against the same immutable `tree` to decide it (safe,
/// deterministic); re-emits via [`crate::emit::emit_edited_part`] with
/// [`crate::emit::EditKind::ShapeLine`] -- see those two functions' own
/// doc comments for the exact splice mechanics.
///
/// A pre-existing `a:ln` whose own nested fill choice is
/// `a:noFill`/`a:solidFill` is freely replaced by a `Some(rgb_hex)` edit
/// (this crate's other recognized/replaceable pair, the same two
/// [`set_shape_fill_and_reserialize`](super::fill::set_shape_fill_and_reserialize) itself recognizes at the level
/// above -- `a:noFill` is not treated as "unsupported" here: turning an
/// explicit "no line color" back into a solid one is exactly the kind of
/// edit this primitive exists to make). A pre-existing `a:ln` whose own
/// nested fill choice is anything else (`a:gradFill`/`a:pattFill`/
/// `a:grpFill` -- `a:blipFill` is not a legal `EG_LineFillProperties`
/// choice at all, ECMA `CT_LineProperties`'s own narrower five-way group)
/// is rejected with [`EditError::UnsupportedExistingLineFill`] rather
/// than silently overwritten, the identical REL-REQ-5 posture
/// [`set_shape_fill_and_reserialize`](super::fill::set_shape_fill_and_reserialize)'s own
/// [`EditError::UnsupportedExistingFill`] already establishes one schema
/// level up -- this check is only ever reached when `rgb_hex` is `Some`
/// (a width-only edit never inspects, and therefore never rejects on,
/// `a:ln`'s own existing fill child at all).
///
/// # Errors
///
/// [`EditError::NoLineChangeRequested`] when `line` has both fields
/// `None`, checked *before* `pptx_bytes` is even opened -- the same
/// earliest-possible "reject before writing anything" point
/// [`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize)'s own
/// [`EditError::NoTransformChangeRequested`] check already establishes
/// (also first). [`EditError::InvalidLineColor`] when `rgb_hex` is `Some`
/// with an invalid hex value, checked next, still before `pptx_bytes` is
/// opened. [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`]/
/// [`EditError::ShapeNotFound`]/[`EditError::ShapeHasNoSpPr`] for the
/// usual identity-resolution failures (unchanged meaning from every other
/// entry point in this module). [`EditError::InvalidLineWidth`] when
/// `width_emu` is `Some(w)` with `w < 0`, checked after the target shape
/// is found (matching [`EditError::InvalidExtent`]'s own established
/// positioning). [`EditError::UnsupportedExistingLineFill`] per this
/// function's own doc comment above.
pub fn set_shape_line_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    line: ShapeLineEdit,
) -> Result<Vec<u8>, EditError> {
    set_shape_line_and_reserialize_recording(pptx_bytes, part_name, shape_id, line)
        .map(|(bytes, _changeset)| bytes)
}

/// [`set_shape_line_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it touched.
///
/// **One touch per applied field** — colour and width are independent, the
/// same split [`set_run_style_and_reserialize_recording`](super::run_style::set_run_style_and_reserialize_recording) makes across its
/// five. A caller that only changed the width and a caller that only
/// changed the colour both rewrote one part.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`set_shape_line_and_reserialize`]'s own — this is that
/// function's body, `NoLineChangeRequested` included.
pub fn set_shape_line_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    line: ShapeLineEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if line.is_empty() {
        return Err(EditError::NoLineChangeRequested { shape_id });
    }
    let rgb_hex_bytes_opt = match &line.rgb_hex {
        Some(rgb_hex) => match parse_rgb_hex(rgb_hex) {
            Some(normalized) => Some(rgb_hex_bytes(&normalized)),
            None => {
                return Err(EditError::InvalidLineColor {
                    shape_id,
                    rgb_hex: rgb_hex.clone(),
                });
            }
        },
        None => None,
    };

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

    {
        let shape = find_shape(&lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        let sp_pr = shape
            .sp_pr
            .as_ref()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        // Read-only, on-demand scan -- see set_shape_fill_and_reserialize's
        // own identical comment for why calling this here AND again inside
        // emit_edited_part's own EditKind::ShapeLine handler is safe and
        // deliberate (crate::lift::scan_sp_pr_fill_and_ln's own doc
        // comment has the full story). Only reached when rgb_hex is
        // actually being set -- a width-only edit never inspects, and
        // therefore never rejects on, a:ln's own existing fill child at
        // all (this function's own doc comment states this explicitly).
        if rgb_hex_bytes_opt.is_some() {
            let (_, existing_ln) = crate::lift::scan_sp_pr_fill_and_ln(&tree, sp_pr.at.node);
            if let Some(existing_fill) = existing_ln.and_then(|ln| ln.fill) {
                match existing_fill.kind {
                    FillChoiceKind::NoFill | FillChoiceKind::Solid => {}
                    other => {
                        return Err(EditError::UnsupportedExistingLineFill {
                            shape_id,
                            kind: other,
                        });
                    }
                }
            }
        }
    };

    if let Some(w) = line.width_emu {
        if w < 0 {
            return Err(EditError::InvalidLineWidth {
                shape_id,
                width_emu: w,
            });
        }
    }

    let write = LnWrite {
        w_emu: line.width_emu,
        rgb_hex: rgb_hex_bytes_opt,
        cap: line.cap,
        dash: line.dash,
        join: line.join,
        head_end: line.head_end,
        tail_end: line.tail_end,
    };
    let w_touched = line.width_emu.is_some();

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ShapeLine { write, w_touched },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during lookup but not during re-emit"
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
    if line.rgb_hex.is_some() {
        changeset.record_touch(
            part_name,
            Some(shape_pr_node_path(shape_id, "/ln/solidFill")),
        )?;
    }
    if line.width_emu.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln@w")))?;
    }
    if line.cap.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln@cap")))?;
    }
    // The dash and join CHOICES are logged under the name of the SLOT,
    // not of the tag written into it -- a caller reading the log wants
    // "this edit set the join", not to have to know that a round join is
    // spelled `a:round`. The same reason the autofit choice one element
    // over is logged `/autofit`.
    if line.dash.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln/dash")))?;
    }
    if line.join.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln/join")))?;
    }
    if line.head_end.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln/headEnd")))?;
    }
    if line.tail_end.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln/tailEnd")))?;
    }
    Ok((final_bytes, changeset))
}
