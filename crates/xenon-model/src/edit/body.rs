//! The body-properties edit path: how a text body sits in its shape.

use crate::emit::{BodyPropsEdit, EditKind, emit_edited_part};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{OpcLimits, read_inventory, read_member_bytes};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;
use super::error::EditError;
use super::locate::find_shape;
use super::package::reassemble_with_edited_part;
use super::recording::body_props_node_path;

/// Write any subset of one shape's `a:bodyPr` scalar attributes —
/// `@anchor`, `@wrap`, and the four text insets.
///
/// **This edits the box, not the text.** Every paragraph, run and
/// character in the shape is passed through byte for byte; so are
/// `a:bodyPr`'s own children (the autofit choice, `a:prstTxWarp`) and any
/// attribute this edit does not name.
///
/// **A shape with no `a:bodyPr` is refused rather than given one.**
/// `CT_TextBody` requires the element, so a text body without one is
/// already malformed, and the right response to a malformed document here
/// is to say so — not to repair it as a side effect of an unrelated edit.
/// [`EditError::ShapeHasNoBodyProps`] names that case specifically.
///
/// # Errors
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name`; [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve at any `p:grpSp` depth;
/// [`EditError::ShapeHasNoTextBody`] for a shape with no `p:txBody`;
/// [`EditError::ShapeHasNoBodyProps`] per the paragraph above; and
/// [`EditError::NoStyleChangeRequested`] for an edit naming no attribute.
pub fn set_body_props_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: BodyPropsEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if edit.is_empty() {
        return Err(EditError::NoStyleChangeRequested {
            shape_id,
            paragraph_index: 0,
            run_index: 0,
        });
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

    // Resolved before emitting, so the two "cannot do this" cases are
    // reported as themselves rather than as the emitter's generic
    // Internal "resolved during validation but not during re-emit".
    let shape =
        find_shape(&lifted.tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;
    let body = shape
        .body
        .as_ref()
        .ok_or(EditError::ShapeHasNoTextBody { shape_id })?;
    if body.body_pr.is_none() {
        return Err(EditError::ShapeHasNoBodyProps { shape_id });
    }

    let new_part_bytes = emit_edited_part(&tree, &lifted, shape_id, &EditKind::BodyProps { edit })
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: shape identity resolved during validation but not during re-emit"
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
    let path = |leaf: &str| Some(body_props_node_path(shape_id, leaf));
    if edit.anchor.is_some() {
        changeset.record_touch(part_name, path("@anchor"))?;
    }
    if edit.wrap.is_some() {
        changeset.record_touch(part_name, path("@wrap"))?;
    }
    if edit.inset_l.is_some() {
        changeset.record_touch(part_name, path("@lIns"))?;
    }
    if edit.inset_t.is_some() {
        changeset.record_touch(part_name, path("@tIns"))?;
    }
    if edit.inset_r.is_some() {
        changeset.record_touch(part_name, path("@rIns"))?;
    }
    if edit.inset_b.is_some() {
        changeset.record_touch(part_name, path("@bIns"))?;
    }
    if edit.vert.is_some() {
        changeset.record_touch(part_name, path("@vert"))?;
    }
    if edit.num_col.is_some() {
        changeset.record_touch(part_name, path("@numCol"))?;
    }
    if edit.spc_col.is_some() {
        changeset.record_touch(part_name, path("@spcCol"))?;
    }
    if edit.anchor_ctr.is_some() {
        changeset.record_touch(part_name, path("@anchorCtr"))?;
    }
    if edit.autofit.is_some() {
        changeset.record_touch(part_name, path("/autofit"))?;
    }
    Ok((final_bytes, changeset))
}
