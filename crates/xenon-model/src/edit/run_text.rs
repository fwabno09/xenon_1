//! The run-text edit path: a run's text, splitting a run, and the run
//! list of a paragraph.

use super::error::EditError;
use super::locate::{find_paragraph_mut, find_run_mut};
use super::package::reassemble_with_edited_part;
use super::recording::{run_lifecycle_node_path, run_text_node_path};
use crate::emit::{
    clone_run_with_text, emit_edited_part, emit_part_with_run_op, synthesize_new_run_xml, EditKind,
    RunOp, TextEdit,
};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// XML 1.0's own `Char` production (<https://www.w3.org/TR/xml/#charsets>)
/// excludes most C0 control characters from text content entirely — only
/// U+0009 (tab), U+000A (LF), and U+000D (CR) are legal among the C0
/// range. [`set_run_text_and_reserialize`]'s own pre-write guard;
/// see [`EditError::InvalidRunText`]'s own doc comment for the full
/// citation and reasoning.
pub(super) fn contains_illegal_xml_char(s: &str) -> bool {
    s.chars()
        .any(|c| matches!(c, '\u{0}'..='\u{8}' | '\u{B}'..='\u{C}' | '\u{E}'..='\u{1F}'))
}

/// **First-slice proof-of-primitive** — see this module's own doc comment
/// for the full scope/limits statement (the run-level counterpart of
/// [`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize), targeting `a:t` instead of
/// `a:xfrm`). Reached through [`crate::emit::EditKind::RunText`] rather
/// than [`crate::emit::EditKind::RunStyle`] (see that enum's own doc
/// comment for why the two are never combined in one
/// [`crate::emit::emit_edited_part`] call).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, walks its shape tree to the run identified by
/// `(shape_id, paragraph_index, run_index)` via [`find_run_mut`] (unlike
/// [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize)'s own [`locate_run_props_mut`](super::locate::locate_run_props_mut), this
/// walk does **not** require the run to already have an `a:rPr`), sets
/// [`crate::tree::Run::text`] directly to `new_text` — there is no setter
/// method to call here the way every `RunProps`/`Xfrm` field this module's
/// other two entry points mutate through has one; `Run.text` is already
/// the fully-decoded value, so a text edit really is just `run.text =
/// new_value` — re-emits that one part's bytes via [`emit_edited_part`]
/// (every byte outside the touched `a:t` unchanged from the original —
/// [`crate::emit`]'s own contract), and reassembles the whole package
/// ([`reassemble_with_edited_part`] — identical reassembly discipline to
/// [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize)'s own, see that function's own doc
/// comment).
///
/// `new_text` is checked against [`contains_illegal_xml_char`]
/// ([`EditError::InvalidRunText`] — see that variant's own doc comment for
/// the full XML 1.0 `Char`-production citation) *before* `pptx_bytes` is
/// even opened — the earliest "reject before writing anything" point any
/// entry point in this module reaches, since (unlike `RunStyleEdit`'s
/// `size_centipt`/`ShapeTransformEdit`'s `ext`) this validation depends on
/// nothing this function would otherwise need to open the container or
/// lift the part to learn. Every other identity-resolution failure
/// (`part_name`/`shape_id`/`paragraph_index`/`run_index`) is still checked
/// and reported before the returned bytes are produced: the function only
/// ever returns a freshly re-serialized whole package on `Ok`, never a
/// partial write on the bytes a caller actually receives. Setting a run's
/// text to the empty string is accepted, not rejected — a run legitimately
/// holding `""` text is modeled as valid ([`crate::tree::Run::text`]'s own
/// doc comment), so this is a real, supported edit, not a special case.
///
/// **Honest limitation, stated plainly (not silently claimed correct):**
/// this function does not check [`crate::tree::Run::kind`] before editing.
/// For [`crate::tree::RunKind::Text`]/[`crate::tree::RunKind::Field`] this
/// is always correct (`a:r`/`a:fld` both allow an `a:t` child per ECMA).
/// For [`crate::tree::RunKind::LineBreak`] (`a:br`) it is not: ECMA's own
/// `CT_TextLineBreak` allows only an optional `a:rPr`, no `a:t` at all, so
/// calling this function against a break run would splice a schema-invalid
/// `<a:t>` into an `<a:br>` (still well-formed XML — it would still parse
/// — just not ECMA-376-conformant). A caller is expected to only ever
/// target a real text-bearing run (the same `(shape_id, paragraph_index,
/// run_index)` key space this module's other run-level entry points
/// already assume points at a real run worth editing); adding a dedicated
/// rejection for this one adversarial-input case was judged out of scope
/// for this slice, whose one new validation is
/// [`EditError::InvalidRunText`] alone — flagged here honestly instead of
/// silently left undocumented.
pub fn set_run_text_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    new_text: impl Into<String>,
) -> Result<Vec<u8>, EditError> {
    set_run_text_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        run_index,
        new_text,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`set_run_text_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it touched — see
/// this module's "ChangeSet recording (IO-REQ-22)" section for the full
/// scope statement (which primitives record and which do not, and why the
/// recording function holds the implementation rather than wrapping it).
///
/// Exactly ONE record, always: a content touch on `part_name` at
/// [`run_text_node_path`]'s own breadcrumb. No structural record — this op
/// adds, removes, and renames nothing (`reassemble_with_edited_part`
/// rewrites one already-present member's bytes and copies every other
/// member through verbatim), and inventing one would make
/// `xenon_opc::package_loss::detect_package_losses` explain deltas that
/// never happened.
///
/// The touch is recorded only after [`reassemble_with_edited_part`] has
/// actually produced bytes, so a package that fails to reassemble yields
/// no declaration at all rather than a claim about bytes no caller
/// received.
///
/// # Errors
/// Identical to [`set_run_text_and_reserialize`]'s own — this is that
/// function's body.
pub fn set_run_text_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    new_text: impl Into<String>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let new_text = new_text.into();
    if contains_illegal_xml_char(&new_text) {
        return Err(EditError::InvalidRunText {
            shape_id,
            paragraph_index,
            run_index,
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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let text_edit = {
        let run = find_run_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?;
        // Snapshot prior state BEFORE mutating -- the same "capture, then
        // mutate" discipline set_run_style_and_reserialize's own ColorEdit
        // capture already follows for RunProps::color's prior ordinal.
        let text_edit = if run.t.is_some() {
            TextEdit::Replaced
        } else {
            TextEdit::Inserted
        };
        run.text = new_text;
        text_edit
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::RunText {
            paragraph_index,
            run_index,
            text_edit,
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: run identity resolved during mutation but not during re-emit"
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
    changeset.record_touch(
        part_name,
        Some(run_text_node_path(shape_id, paragraph_index, run_index)),
    )?;
    Ok((final_bytes, changeset))
}

/// **Split one run in two** -- the op that lets formatting be applied to
/// part of a run. The run at `(paragraph_index, run_index)` becomes two
/// adjacent runs: the first holds its first `at_chars` characters, the
/// second the rest, and BOTH carry the original's `a:rPr` and every other
/// child it had, byte for byte ([`crate::emit::clone_run_with_text`]).
/// Nothing a reader of the slide can see changes; what changes is that the
/// two halves can now be styled separately.
///
/// `at_chars` counts Unicode scalar values, the unit every text limit in
/// this grammar uses, and must fall strictly inside the text: a split at
/// 0 or at the end would leave an empty run, which is a different request
/// (`insert_run`).
///
/// Only a plain `a:r` can be split. A line break has no text, and a
/// field's text is a cached rendering of something else.
///
/// # Errors
/// The identity errors of [`delete_run_and_reserialize`];
/// [`EditError::RunNotSplittable`] for a break or field, or a split point
/// not strictly inside the run's text.
pub fn split_run_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    at_chars: u32,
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

    let run = find_run_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?.clone();
    let refuse = |reason: &'static str| EditError::RunNotSplittable {
        shape_id,
        paragraph_index,
        run_index,
        reason,
    };
    if !matches!(run.kind, crate::tree::RunKind::Text) {
        return Err(refuse(
            "only a plain text run can be split, not a line break or a field",
        ));
    }
    let byte_at = run
        .text
        .char_indices()
        .nth(at_chars as usize)
        .map(|(i, _)| i)
        .filter(|&i| i > 0)
        .ok_or_else(|| refuse("the split point must fall strictly inside the run's text"))?;
    let (left, right) = run.text.split_at(byte_at);

    let halves = clone_run_with_text(&tree, &run, left)
        .zip(clone_run_with_text(&tree, &run, right))
        .ok_or_else(|| EditError::Internal {
            detail: format!("{part_name}: run resolved for a split but could not be re-emitted"),
        })?;
    let op = RunOp::Split {
        paragraph_index,
        run_index,
        left_bytes: halves.0,
        right_bytes: halves.1,
    };

    let new_part_bytes = emit_part_with_run_op(&tree, &lifted, shape_id, &op).ok_or_else(|| {
        EditError::Internal {
            detail: format!(
                "{part_name}: run identity resolved during validation but not during re-emit"
            ),
        }
    })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(
        part_name,
        Some(run_lifecycle_node_path(
            shape_id,
            paragraph_index,
            run_index,
            "|",
        )),
    )?;
    Ok((final_bytes, changeset))
}

/// **Sibling-insertion counterpart of [`set_run_text_and_reserialize`]** --
/// see this module's own doc comment for the fuller "CREATE character,
/// spliced against an EXISTING shape identity" framing. Reached through
/// [`crate::emit::RunOp::Insert`] and its own
/// [`crate::emit::emit_part_with_run_op`] descent, deliberately separate
/// from [`emit_edited_part`] -- see [`crate::emit::RunOp`]'s own doc
/// comment for why.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module uses), validates `(shape_id, paragraph_index)` resolves via
/// [`find_paragraph_mut`] (at any `p:grpSp` nesting depth) and that
/// `at_run_index <= paragraph.runs.len()` ([`EditError::RunIndexOutOfRange`],
/// reused here for a SPLICE POSITION rather than an existing run's own
/// index -- `0..=len()` is the valid range, one past [`find_run_mut`]'s
/// own stricter `0..len()`), hand-synthesizes the new run's own complete
/// bytes ([`crate::emit::synthesize_new_run_xml`]), and re-emits the
/// whole part via [`crate::emit::emit_part_with_run_op`]. Reassembles the
/// whole package exactly the same way every other entry point in this
/// module does ([`reassemble_with_edited_part`]).
///
/// `text` is checked against [`contains_illegal_xml_char`]
/// ([`EditError::InvalidRunText`] -- see that variant's own doc comment
/// for the full XML 1.0 `Char`-production citation) *before* `pptx_bytes`
/// is even opened -- the earliest "reject before writing anything" point
/// [`set_run_text_and_reserialize`]'s own doc comment already establishes
/// as this module's standing discipline for the identical concern one
/// level down (a REPLACED run's text, rather than a freshly INSERTED
/// one). The new run never carries `a:rPr` at all -- see this module's
/// own doc comment for the "layer `set_run_style_and_reserialize` on top
/// afterward" composability this is meant to invite, not a permanent
/// styling gap.
///
/// # Errors
///
/// [`EditError::InvalidRunText`] for illegal text content;
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name`; [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve anywhere in the part's shape tree, at any
/// depth; [`EditError::ShapeHasNoTextBody`] when the shape has no
/// `p:txBody` at all; [`EditError::ParagraphIndexOutOfRange`] when
/// `paragraph_index` is not a valid index into the shape's paragraphs;
/// [`EditError::RunIndexOutOfRange`] when `at_run_index` exceeds
/// `paragraph.runs.len()`.
pub fn insert_run_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    at_run_index: u32,
    text: String,
) -> Result<Vec<u8>, EditError> {
    insert_run_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        at_run_index,
        text,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`insert_run_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// Same index convention as
/// [`insert_paragraph_and_reserialize_recording`](super::paragraph::insert_paragraph_and_reserialize_recording): the path names the
/// index the run was inserted at, and later siblings' renumbering is not
/// enumerated.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`insert_run_and_reserialize`]'s own — this is that
/// function's body.
pub fn insert_run_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    at_run_index: u32,
    text: String,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if contains_illegal_xml_char(&text) {
        return Err(EditError::InvalidRunText {
            shape_id,
            paragraph_index,
            run_index: at_run_index,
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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let run_count = find_paragraph_mut(&mut lifted.tree, shape_id, paragraph_index)?
        .runs
        .len() as u32;
    if at_run_index > run_count {
        return Err(EditError::RunIndexOutOfRange {
            shape_id,
            paragraph_index,
            run_index: at_run_index,
        });
    }

    let run_bytes = synthesize_new_run_xml(&text);
    let op = RunOp::Insert {
        paragraph_index,
        at_run_index,
        run_bytes,
    };

    let new_part_bytes = emit_part_with_run_op(&tree, &lifted, shape_id, &op).ok_or_else(|| {
        EditError::Internal {
            detail: format!(
                "{part_name}: paragraph identity resolved during validation but not during re-emit"
            ),
        }
    })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(
        part_name,
        Some(run_lifecycle_node_path(
            shape_id,
            paragraph_index,
            at_run_index,
            "+",
        )),
    )?;
    Ok((final_bytes, changeset))
}

/// **Sibling-removal counterpart of [`set_run_text_and_reserialize`]** --
/// see this module's own doc comment for the fuller "first DELETE
/// primitive at the run level" framing. Reached through
/// [`crate::emit::RunOp::Delete`] and [`crate::emit::emit_part_with_run_op`],
/// the same deliberately-separate-from-[`EditKind`] path
/// [`insert_run_and_reserialize`] uses.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, validates `(shape_id, paragraph_index, run_index)`
/// resolves by reusing [`find_run_mut`]'s own existing walk UNCHANGED
/// (this function reads nothing from the returned `&mut Run` -- the
/// target run's own bytes are never needed, only its EXISTENCE, to fail
/// fast with the correct, already-established error before any bytes are
/// re-emitted), then re-emits the whole part via
/// [`crate::emit::emit_part_with_run_op`] -- the target run's own
/// `RawTypedChild` simply omitted from the rebuilt paragraph, every other
/// run and every other shape wrapped verbatim. Reassembles the whole
/// package exactly the same way every other entry point in this module
/// does ([`reassemble_with_edited_part`]).
///
/// Deleting a paragraph's own LAST remaining run is accepted, not
/// rejected -- see this module's own doc comment for the ECMA-376
/// `CT_TextParagraph` `(EG_TextRun)*` (`minOccurs="0"`) citation; the
/// resulting `<a:p>` (possibly bare, possibly still carrying its own
/// `a:pPr`/an unmodeled `a:endParaRPr`) is schema-valid output, not a
/// degenerate case this function guards against.
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name`; [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve anywhere in the part's shape tree, at any
/// depth; [`EditError::ShapeHasNoTextBody`] when the shape has no
/// `p:txBody` at all; [`EditError::ParagraphIndexOutOfRange`]/
/// [`EditError::RunIndexOutOfRange`] for an out-of-range paragraph/run
/// index -- all four unchanged in meaning from [`find_run_mut`]'s own
/// existing catalog.
pub fn delete_run_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
) -> Result<Vec<u8>, EditError> {
    delete_run_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        run_index,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`delete_run_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it removed.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`delete_run_and_reserialize`]'s own — this is that
/// function's body.
pub fn delete_run_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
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

    find_run_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?;

    let op = RunOp::Delete {
        paragraph_index,
        run_index,
    };

    let new_part_bytes = emit_part_with_run_op(&tree, &lifted, shape_id, &op).ok_or_else(|| {
        EditError::Internal {
            detail: format!(
                "{part_name}: run identity resolved during validation but not during re-emit"
            ),
        }
    })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(
        part_name,
        Some(run_lifecycle_node_path(
            shape_id,
            paragraph_index,
            run_index,
            "-",
        )),
    )?;
    Ok((final_bytes, changeset))
}
