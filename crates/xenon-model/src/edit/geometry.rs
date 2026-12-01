//! A shape's geometry: its adjustment handles, its identity (name, alt
//! text, hidden) and its preset shape.

use super::error::EditError;
use super::locate::{find_any_node, find_shape, first_child_element, splice_node};
use super::package::reassemble_with_edited_part;
use super::recording::shape_pr_node_path;
use super::slide_add::local_name;
use crate::emit::{emit_edited_part, AdjustWrite, EditKind, IdentityWrite};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

/// Which `a:avLst` guides a preset defines -- **asked of PowerPoint,
/// not recalled.**
///
/// A preset's guide names are whatever `presetShapeDefinitions.xml`
/// says, and the authoritative reader of that file is PowerPoint
/// itself. This table was produced by inserting one of every
/// `msoAutoShapeType`, nudging every adjustment the application
/// reported off its own default (it writes an `a:gd` only for a guide
/// that is NOT at its default), saving, and reading `@prst` and
/// `a:gd@name` back out of the XML -- twice, once nudging up and once
/// down, because an adjustment already at the end of its pin range
/// will not move in one direction. 177 presets answered.
///
/// The four `curvedConnector*` rows come from elsewhere, because
/// `Shapes.AddShape` cannot make a connector: they are
/// `xenon_core::shape_kind`'s own reads, each of which cites the same
/// real `presetShapeDefinitions.xml`.
///
/// **This is an ECMA fact, not a rendering one.** `triangle` has an
/// `adj`; this engine's renderer ignores it and draws a fixed triangle.
/// The op accepts it anyway, because its job is to write a file
/// PowerPoint will honour, and refusing a real handle because our own
/// preview is coarse would be the wrong trade. What the preview does
/// and does not show is the panel's business to disclose.
///
/// **`None` means "not in the table", and is treated as "accept".** The
/// table covers the presets `set_shape_geometry` can produce; a deck
/// may carry any of ECMA's hundreds, and refusing a guide on one nobody
/// has checked would break working documents.
///
/// An EMPTY slice is a positive statement: that preset was checked and
/// has no adjustment handles at all.
///
/// `xenon-core`'s own
/// `the_adjust_guide_table_covers_what_the_renderer_reads` holds this
/// against `shape_kind`'s own reads, which is the only place the two
/// can be compared (this crate sits below that one).
#[must_use]
pub fn preset_adjust_guides(prst: &str) -> Option<&'static [&'static str]> {
    preset_adjust_guides_table(prst)
}

/// The default value of every handle of the presets above that have MORE
/// THAN ONE, in the preset's own order -- `None` for a preset with one
/// handle or none, where a single written guide is already the whole set.
///
/// Needed because PowerPoint writes a multi-handle preset's guides as a
/// complete set and refuses a file where one is missing (see
/// `crate::emit::emit_sp_pr_adjust`). Asked of PowerPoint, not recalled:
/// insert the preset, move ONE handle, save, and the others are saved at
/// their defaults -- `snip2SameRect` 16667 and 0, both arrows 50000 and
/// 50000. The two curved connectors cannot be inserted through COM, so
/// theirs are ECMA's own `presetShapeDefinitions` values (50000 each).
#[must_use]
pub fn preset_adjust_defaults(prst: &str) -> Option<&'static [(&'static str, i32)]> {
    Some(match prst {
        "snip2SameRect" => &[("adj1", 16_667), ("adj2", 0)],
        "leftArrow" | "rightArrow" => &[("adj1", 50_000), ("adj2", 50_000)],
        "curvedConnector4" => &[("adj1", 50_000), ("adj2", 50_000)],
        "curvedConnector5" => &[("adj1", 50_000), ("adj2", 50_000), ("adj3", 50_000)],
        _ => return None,
    })
}

fn preset_adjust_guides_table(prst: &str) -> Option<&'static [&'static str]> {
    Some(match prst {
        "roundRect" | "snip1Rect" | "triangle" | "smileyFace" => &["adj"],
        "snip2SameRect" | "leftArrow" | "rightArrow" => &["adj1", "adj2"],
        "curvedConnector3" => &["adj1"],
        "curvedConnector4" => &["adj1", "adj2"],
        "curvedConnector5" => &["adj1", "adj2", "adj3"],
        // Checked and handle-less. `curvedConnector2` is here on
        // `shape_kind`'s own authority: it "alone has no avLst at all".
        "rect"
        | "ellipse"
        | "rtTriangle"
        | "diamond"
        | "dodecagon"
        | "curvedConnector2"
        | "flowChartProcess"
        | "flowChartDecision"
        | "flowChartInputOutput"
        | "flowChartConnector"
        | "flowChartOr"
        | "flowChartSummingJunction"
        | "flowChartExtract"
        | "flowChartSort"
        | "flowChartCollate"
        | "flowChartMerge"
        | "flowChartOfflineStorage"
        | "flowChartOffpageConnector"
        | "flowChartManualInput"
        | "flowChartManualOperation"
        | "flowChartPreparation"
        | "flowChartPunchedCard"
        | "flowChartMagneticDisk" => &[],
        _ => return None,
    })
}

/// **Write one shape's adjustment guides** — the yellow handle every
/// editor puts on a rounded rectangle's corner or a smiley's mouth.
///
/// Targets `p:spPr/a:prstGeom/a:avLst` (ECMA-376 §20.1.9.5
/// `CT_GeomGuideList`). Guides this call does not name keep whatever
/// the document had, verbatim — see
/// [`crate::emit::emit_sp_pr_adjust`] for why they are carried as whole
/// elements rather than re-rendered.
///
/// # Errors
///
/// [`EditError::ShapeHasNoPresetGeometry`] for a shape with no
/// `a:prstGeom`; [`EditError::AdjustGuideNotOnPreset`] for a guide its
/// preset does not define; plus the usual lookup, package and XML
/// errors.
pub fn set_shape_adjust_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: AdjustWrite,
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
        // Read the preset off the document rather than asking the
        // caller for it: the caller would have to have read it first,
        // and could be wrong by the time the edit lands.
        let preset = crate::emit::shape_preset_name(&tree, sp_pr.at.node)
            .ok_or(EditError::ShapeHasNoPresetGeometry { shape_id })?;
        if let Some(defined) = preset_adjust_guides(&preset) {
            for (guide, _) in edit.named() {
                if !defined.contains(&guide) {
                    return Err(EditError::AdjustGuideNotOnPreset {
                        shape_id,
                        preset,
                        guide: guide.to_string(),
                        defined,
                    });
                }
            }
        }
    };

    let new_part_bytes =
        emit_edited_part(&tree, &lifted, shape_id, &EditKind::ShapeAdjust { edit }).ok_or_else(
            || EditError::Internal {
                detail: format!(
                    "{part_name}: shape identity resolved during lookup but not during re-emit"
                ),
            },
        )?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    for (guide, _) in edit.named() {
        changeset.record_touch(
            part_name,
            Some(shape_pr_node_path(shape_id, &format!("/geometry/{guide}"))),
        )?;
    }
    Ok((final_bytes, changeset))
}

/// **Write one shape's `p:cNvPr` identity attributes** — its name in an
/// editor's selection list (`@name`) and its alt text (`@descr`,
/// `@title`).
///
/// **Mostly not drawn, and not meant to be.** `@descr` is what a screen
/// reader announces for a picture or a diagram; every major editor has a
/// pane for it and a checker that complains when it is missing. `@name`
/// is what the Selection Pane lists. A deck assembled by a tool that
/// writes neither is one nobody can navigate by ear. `@hidden` is the
/// exception: a hidden shape is not drawn at all.
///
/// **Every node kind**, not just `p:sp`: a picture is where alt text
/// matters most, and a group or a picture is as hideable as a shape.
/// ECMA puts the same `p:cNvPr` first inside each kind's own `p:nvXxPr`
/// wrapper, and only that one element is rewritten, so the node's kind
/// never needs to be known.
///
/// # Errors
///
/// The usual lookup, package and XML errors. A shape whose `p:cNvPr`
/// cannot be located yields [`EditError::Internal`] — ECMA makes it a
/// required child, so its absence is malformed input rather than an
/// expected case.
pub fn set_shape_identity_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: IdentityWrite,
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
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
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
    let new_cnvpr = crate::emit::cnvpr_with_identity(&tree, cnvpr, &edit);
    let new_part_bytes = splice_node(&tree, cnvpr, &new_cnvpr);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    let local = |node: usize| match &tree.node(node).kind {
        RawKind::Element { name, .. } => String::from_utf8_lossy(local_name(name)).into_owned(),
        _ => String::new(),
    };
    let (kind, wrapper) = (local(element), local(nv));
    let path = |leaf: &str| {
        Some(format!(
            "/{kind}[{}]/{wrapper}/cNvPr{leaf}",
            shape_id.to_hex()
        ))
    };
    if edit.name.is_some() {
        changeset.record_touch(part_name, path("@name"))?;
    }
    if edit.descr.is_some() {
        changeset.record_touch(part_name, path("@descr"))?;
    }
    if edit.title.is_some() {
        changeset.record_touch(part_name, path("@title"))?;
    }
    if edit.hidden.is_some() {
        changeset.record_touch(part_name, path("@hidden"))?;
    }
    Ok((final_bytes, changeset))
}

/// **Change one shape's preset geometry** — the write behind every
/// editor's "Change Shape": the box stays where it is, keeps its size,
/// fill, outline and text, and becomes an ellipse instead of a
/// rectangle.
///
/// Targets `p:spPr`'s own `EG_Geometry` slot (ECMA-376 §20.1.9.18
/// `CT_PresetGeometry2D`), the slot between `a:xfrm` and the fill —
/// [`crate::emit::emit_sp_pr_geometry`] has the placement rules and the
/// reason the new geometry carries an empty `a:avLst`.
///
/// **`preset` is written as given and is NOT validated here.** The
/// caller validates: `xenon_core::transaction` holds the accepted set,
/// because that set is "what this engine's renderer can draw", which is
/// a renderer fact and not a model one. This primitive would otherwise
/// need a second copy of a list that belongs upstream.
///
/// # Errors
///
/// [`EditError::ShapeNotFound`] when `shape_id` names no shape in the
/// part; [`EditError::ShapeHasNoSpPr`] when it has no `p:spPr` to hold
/// a geometry; plus the usual package and XML errors.
pub fn set_shape_geometry_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    preset: String,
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
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    {
        let shape = find_shape(&lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        shape
            .sp_pr
            .as_ref()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ShapeGeometry { preset },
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
    // The SLOT, not the tag written into it -- the same naming the
    // fill slot one line over uses, and for the same reason.
    changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/geometry")))?;
    Ok((final_bytes, changeset))
}
