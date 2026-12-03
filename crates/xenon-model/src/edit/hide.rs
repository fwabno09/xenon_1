//! A copy of the document with some shapes left out of the picture.
//!
//! An editor that shows a shape following the pointer needs two pictures
//! the document itself never has: the slide without that shape, and the
//! shape without the slide. Both come from rendering a COPY of the
//! document in which some of the slide's shapes are marked hidden -- the
//! same `hidden="1"` the hide-shape edit writes, which the renderer
//! already leaves out. The copy is made here.
//!
//! **Not an edit.** Nothing is recorded, no change set is produced, and
//! the document the copy was made from is not touched: the bytes returned
//! are for one render and are then thrown away.

use super::error::EditError;
use super::locate::{find_any_node, first_child_element, splice_node};
use super::package::reassemble_with_edited_part;
use super::slide_add::local_name;
use crate::emit::IdentityWrite;
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

/// The document with every shape in `shape_ids` -- shapes of the slide
/// `part_name`, of any kind and at any depth -- marked hidden.
///
/// One pass over the package however many shapes are named: the slide's
/// part is rewritten once per shape (a shape's id does not depend on
/// whether it is hidden, so each is still found after the one before it
/// was marked) and the package is put back together once, at the end.
/// A shape named twice is hidden once; a shape already hidden stays so.
///
/// # Errors
///
/// [`EditError::PartNotFound`] and [`EditError::PartNotShapeBearing`] for
/// a part that is not a slide of this document,
/// [`EditError::ShapeNotFound`] for an id that names no shape on it, and
/// the usual package and XML errors.
pub fn with_shapes_hidden(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_ids: &[ObjectId],
) -> Result<Vec<u8>, EditError> {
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
    let mut part = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?.bytes;

    let hide = IdentityWrite {
        hidden: Some(true),
        ..IdentityWrite::default()
    };
    for &shape_id in shape_ids {
        let tree = RawTree::parse(&part, &xml_limits)?;
        let mut diags = Vec::new();
        let lifted = lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| {
            EditError::PartNotShapeBearing {
                name: part_name.to_string(),
            }
        })?;
        let element = find_any_node(&lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?
            .at()
            .node;
        let missing = || EditError::Internal {
            detail: format!("{part_name}: shape {} has no p:cNvPr", shape_id.to_hex()),
        };
        let nv = first_child_element(&tree, element).ok_or_else(missing)?;
        let cnvpr = first_child_element(&tree, nv)
            .filter(|&c| {
                matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_name(name) == b"cNvPr")
            })
            .ok_or_else(missing)?;
        let hidden = crate::emit::cnvpr_with_identity(&tree, cnvpr, &hide);
        part = splice_node(&tree, cnvpr, &hidden);
    }

    reassemble_with_edited_part(pptx_bytes, &inventory, &opc_limits, part_name, &part)
}
