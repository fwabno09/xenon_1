//! The paragraph edit paths: inserting and deleting paragraphs, their
//! alignment and their other properties.

use super::error::EditError;
use super::locate::find_shape;
use super::package::reassemble_with_edited_part;
use super::recording::{paragraph_lifecycle_node_path, paragraph_props_node_path};
use super::run_text::contains_illegal_xml_char;
use crate::emit::{
    emit_edited_part, emit_part_with_paragraph_op, synthesize_new_paragraph_xml, AlignEdit,
    EditKind, ParaPropsEdit, ParagraphOp,
};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use crate::tree::AlignKind;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// **Paragraph-lifecycle CREATE primitive** — see this module's own doc
/// comment for the full "straddles both families" scope/limits statement.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module uses), locates the target shape via [`find_shape`] (read-only —
/// this function never mutates an existing model field, module doc
/// comment), confirms it has a `p:txBody`
/// ([`EditError::ShapeHasNoTextBody`] otherwise), validates `at_index`
/// against `0..=body.paragraphs.len()`
/// ([`EditError::ParagraphInsertIndexOutOfRange`] otherwise), hand-
/// synthesizes a brand-new `<a:p>` from `text`
/// ([`crate::emit::synthesize_new_paragraph_xml`] — genuinely new bytes
/// with no prior source span to slice, the same shape
/// [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s own new `<p:sp>` already has), and
/// splices it into the target `p:txBody` at `at_index`
/// ([`crate::emit::emit_part_with_paragraph_op`], `0..=len()` splice
/// semantics — `at_index == body.paragraphs.len()` appends as the new
/// last paragraph). The whole package is reassembled exactly the same way
/// every other entry point in this module does
/// ([`reassemble_with_edited_part`]).
///
/// `text` is checked against [`contains_illegal_xml_char`]
/// ([`EditError::InvalidParagraphText`]) *before* `pptx_bytes` is even
/// opened — the same earliest-possible "reject before writing anything"
/// point [`set_run_text_and_reserialize`](super::run_text::set_run_text_and_reserialize)'s own doc comment already
/// establishes as this module's standing discipline. Every other
/// identity-resolution failure (`part_name`/`shape_id`/`at_index`) is
/// still checked and reported before the returned bytes are produced: the
/// function only ever returns a freshly re-serialized whole package on
/// `Ok`, never a partial write on the bytes a caller actually receives.
/// Setting `text` to the empty string is accepted, not rejected — a
/// paragraph legitimately holding a run with `""` text is modeled as
/// valid ([`crate::tree::Run::text`]'s own doc comment), so this is a
/// real, supported call, not a special case.
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::InvalidParagraphText`]
/// for an illegal `text`; [`EditError::ShapeNotFound`] when `shape_id`
/// does not resolve anywhere in the part's shape tree, at any `p:grpSp`
/// nesting depth; [`EditError::ShapeHasNoTextBody`] when the found shape
/// has no `p:txBody` at all (out of scope for v1 — module doc comment);
/// [`EditError::ParagraphInsertIndexOutOfRange`] when `at_index` is
/// outside `0..=body.paragraphs.len()`.
pub fn insert_paragraph_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    at_index: u32,
    text: String,
) -> Result<Vec<u8>, EditError> {
    insert_paragraph_and_reserialize_recording(pptx_bytes, part_name, shape_id, at_index, text)
        .map(|(bytes, _changeset)| bytes)
}

/// [`insert_paragraph_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// **The path names the index the paragraph was inserted AT**, which is
/// its index in the resulting document — `0..=len` splice semantics mean
/// an insert at `len` appends. Every later sibling's index shifted by one
/// as a consequence; the log does not enumerate those, because they were
/// not edited, only renumbered, and listing them would drown the one real
/// change in noise.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`insert_paragraph_and_reserialize`]'s own — this is that
/// function's body.
pub fn insert_paragraph_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    at_index: u32,
    text: String,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if contains_illegal_xml_char(&text) {
        return Err(EditError::InvalidParagraphText { shape_id, at_index });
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

    let shape =
        find_shape(&lifted.tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;
    let body = shape
        .body
        .as_ref()
        .ok_or(EditError::ShapeHasNoTextBody { shape_id })?;
    if at_index as usize > body.paragraphs.len() {
        return Err(EditError::ParagraphInsertIndexOutOfRange { shape_id, at_index });
    }

    let new_paragraph_bytes = synthesize_new_paragraph_xml(&text);

    let new_part_bytes = emit_part_with_paragraph_op(
        &tree,
        &lifted,
        shape_id,
        ParagraphOp::Insert {
            at_index,
            new_paragraph_bytes: &new_paragraph_bytes,
        },
    )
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
    changeset.record_touch(
        part_name,
        Some(paragraph_lifecycle_node_path(shape_id, at_index, "+")),
    )?;
    Ok((final_bytes, changeset))
}

/// **Paragraph-lifecycle DELETE primitive** — see this module's own doc
/// comment for the full scope/limits statement.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, locates the target shape via [`find_shape`] (read-only
/// — this function never mutates an existing model field either;
/// deletion happens entirely at emit time by omission, module doc
/// comment), confirms it has a `p:txBody`
/// ([`EditError::ShapeHasNoTextBody`] otherwise), validates
/// `paragraph_index` against `0..body.paragraphs.len()`
/// ([`EditError::ParagraphIndexOutOfRange`] otherwise), refuses to remove
/// a shape's own LAST remaining paragraph
/// ([`EditError::CannotDeleteLastParagraph`] — see that variant's own doc
/// comment for the ECMA-376 `CT_TextBody` `a:p minOccurs="1"` reasoning),
/// and re-emits the whole part via
/// [`crate::emit::emit_part_with_paragraph_op`] with the target
/// paragraph's own [`crate::emit::RawTypedChild`] simply never pushed
/// (module doc comment: `emit_children`'s own documented anchor-
/// projection rule handles the rest). The whole package is reassembled
/// exactly the same way every other entry point in this module does
/// ([`reassemble_with_edited_part`]).
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself; [`EditError::ShapeNotFound`]
/// when `shape_id` does not resolve anywhere in the part's shape tree, at
/// any `p:grpSp` nesting depth; [`EditError::ShapeHasNoTextBody`] when the
/// found shape has no `p:txBody` at all;
/// [`EditError::ParagraphIndexOutOfRange`] when `paragraph_index` is
/// outside `0..body.paragraphs.len()`;
/// [`EditError::CannotDeleteLastParagraph`] when `body.paragraphs.len() ==
/// 1` (checked only once `paragraph_index` is already confirmed to name
/// that one remaining paragraph).
pub fn delete_paragraph_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
) -> Result<Vec<u8>, EditError> {
    delete_paragraph_and_reserialize_recording(pptx_bytes, part_name, shape_id, paragraph_index)
        .map(|(bytes, _changeset)| bytes)
}

/// [`delete_paragraph_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it removed.
///
/// The path names the index the paragraph occupied **before** the delete —
/// the only index at which it ever existed, and the one the caller named.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`delete_paragraph_and_reserialize`]'s own — this is that
/// function's body.
pub fn delete_paragraph_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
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

    let shape =
        find_shape(&lifted.tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;
    let body = shape
        .body
        .as_ref()
        .ok_or(EditError::ShapeHasNoTextBody { shape_id })?;
    if paragraph_index as usize >= body.paragraphs.len() {
        return Err(EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index,
        });
    }
    if body.paragraphs.len() == 1 {
        return Err(EditError::CannotDeleteLastParagraph { shape_id });
    }

    let new_part_bytes = emit_part_with_paragraph_op(
        &tree,
        &lifted,
        shape_id,
        ParagraphOp::Delete { paragraph_index },
    )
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
    changeset.record_touch(
        part_name,
        Some(paragraph_lifecycle_node_path(
            shape_id,
            paragraph_index,
            "-",
        )),
    )?;
    Ok((final_bytes, changeset))
}

/// **Paragraph-alignment WRITE primitive** -- the write-side counterpart of
/// the already-shipped, already-tested READ side
/// (`xenon_core::text::resolve_slide_paragraph_aligns`, `xenon_core::render`'s
/// own `apply_paragraph_alignment`/`justify_line` -- confirmed against
/// `xenon-core/src/render.rs`'s own `"algn"`-tagged doc comments before
/// designing this primitive, so [`AlignKind`] reuses the read side's own
/// `xenon_model::tree::AlignKind` type directly, matching its vocabulary
/// exactly rather than drifting) -- the last missing half of SPEC-01 §16's
/// `a:pPr@algn` row.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module uses), walks its shape tree (at any nesting depth inside zero or
/// more `p:grpSp` ancestors, [`find_shape`]'s own doc comment) to the
/// `p:sp`/`p:cxnSp` identified by `shape_id`, confirms it has a `p:txBody`
/// ([`EditError::ShapeHasNoTextBody`] otherwise), and validates
/// `paragraph_index` against `0..body.paragraphs.len()`
/// ([`EditError::ParagraphIndexOutOfRange`] otherwise) -- a purely
/// READ-ONLY validation walk, mirroring
/// [`insert_paragraph_and_reserialize`]/[`delete_paragraph_and_reserialize`]'s
/// own posture (module doc comment): this primitive never mutates any
/// EXISTING model field either. `align` -- the new target `@algn` value,
/// `None` meaning "remove the attribute entirely, reverting to inherited/
/// default alignment" -- is threaded straight through to
/// [`emit_edited_part`] as [`crate::emit::EditKind::ParagraphAlign`](crate::emit::EditKind::ParagraphAlign)'s own
/// payload, unchanged; `crate::emit::emit_paragraph_align` (that
/// variant's own handler) re-derives "existing `a:pPr` to rebuild" vs.
/// "none at all" by reading [`crate::tree::Paragraph::props`] itself at
/// emit time -- see [`crate::emit::EditKind::ParagraphAlign`](crate::emit::EditKind::ParagraphAlign)'s own doc
/// comment for why no model mutation is needed here the way
/// [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize)'s own `sz`/`b`/`i`/`u` rebuild needs
/// one.
///
/// When the target paragraph's `a:pPr` is present in the raw XML but
/// [`lift_part`]'s own attribute trial failed on it,
/// [`crate::tree::Paragraph::props`] reads `None` -- indistinguishable,
/// from the lifted model alone, from a genuinely `a:pPr`-less paragraph
/// (that field's own doc comment states the ambiguity plainly).
/// Fresh-inserting a brand-new `<a:pPr algn="..."/>` in that case would
/// produce a second, schema-invalid `a:pPr` sibling to the one already
/// preserved verbatim in the paragraph's own unknown-child bag. This
/// primitive guards against exactly that: when `align` is `Some` and the
/// lifted model says `props: None`, it re-checks the RAW XML directly
/// ([`crate::lift::paragraph_has_ppr_element`]) and fails with
/// [`EditError::ParagraphHasUnparseableProperties`] rather than risk
/// corrupting the output. An `align: None` request never needs this
/// guard: leaving an unparseable-but-preserved `a:pPr` exactly as authored
/// already satisfies "no explicit `@algn` reachable through the typed
/// field" -- there is nothing for this primitive to insert, so nothing
/// can collide.
///
/// # Scope, precisely
///
/// Single attribute, no nested elements, no choice groups -- this
/// primitive reads and writes `a:pPr@algn` alone.
/// [`crate::tree::ParaProps`]'s own other scalar attributes (`@lvl`/
/// `@marL`/`@marR`/`@indent`/`@rtl`/`@defTabSz`) and its spacing/bullet/
/// tab-stop children are untouched, passed through 100% verbatim
/// regardless of which branch this call takes (existing-`a:pPr` rebuild:
/// `crate::emit::build_para_align_start_tag`'s own attribute-by-
/// attribute passthrough; fresh insert: nothing else to author onto a
/// brand-new element in the first place).
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name`; [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve anywhere in the part's shape tree, at any
/// `p:grpSp` nesting depth; [`EditError::ShapeHasNoTextBody`] when the
/// found shape has no `p:txBody` at all;
/// [`EditError::ParagraphIndexOutOfRange`] when `paragraph_index` is not a
/// valid index into the shape's paragraphs;
/// [`EditError::ParagraphHasUnparseableProperties`] per the guard stated
/// above.
pub fn set_paragraph_alignment_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    align: Option<AlignKind>,
) -> Result<Vec<u8>, EditError> {
    set_paragraph_alignment_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        align,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`set_paragraph_alignment_and_reserialize`]'s own implementation,
/// additionally returning the IO-REQ-22 [`ChangeSet`] declaring what it
/// touched.
///
/// **One touch, and `align: None` still produces it.** Passing `None`
/// REMOVES `a:pPr@algn`, restoring inheritance from the layout/master
/// chain — that is a real, deliberate change to the document, not an
/// absence of one, and a log that stayed silent about it would make a
/// deinherit indistinguishable from a no-op. The node path is the same in
/// both directions because the same attribute slot is what changed.
///
/// No structural record: one existing member rewritten, every other copied
/// through verbatim.
///
/// # Errors
/// Identical to [`set_paragraph_alignment_and_reserialize`]'s own — this is
/// that function's body.
pub fn set_paragraph_alignment_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    align: Option<AlignKind>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    set_paragraph_props_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        ParaPropsEdit {
            align: match align {
                Some(a) => AlignEdit::Set(a),
                None => AlignEdit::Clear,
            },
            ..ParaPropsEdit::default()
        },
    )
}

/// Write any subset of `a:pPr`'s scalar attributes on one paragraph.
///
/// The general form of [`set_paragraph_alignment_and_reserialize_recording`],
/// which is now a thin wrapper over this: `@algn` was the first attribute
/// here to get an op, and when `@lvl`/`@marL`/`@indent`/`@rtl` followed
/// there was no reason for each to re-walk the package, re-lift the part
/// and re-run the same guard separately.
///
/// **Everything this does not name is preserved byte for byte** — the
/// other `a:pPr` attributes, and all of its children (`a:lnSpc`/
/// `a:spcBef`/`a:spcAft`, the bullet choice, `a:tabLst`), which this
/// primitive never reads and never writes.
///
/// # Errors
/// The identity failures [`set_paragraph_alignment_and_reserialize`]
/// documents, plus [`EditError::NoStyleChangeRequested`] for an edit that
/// names no attribute at all, and [`EditError::ParagraphLevelOutOfRange`]
/// for a `level` above ECMA's own 0–8 outline depth.
pub fn set_paragraph_props_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    edit: ParaPropsEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if edit.is_empty() {
        return Err(EditError::NoStyleChangeRequested {
            shape_id,
            paragraph_index,
            run_index: 0,
        });
    }
    // The one attribute here with a range ECMA actually states. Checked
    // before anything is written, so an out-of-range level fails the whole
    // call rather than landing a partial edit -- the same posture
    // `RunStyleEdit::size_centipt` already takes.
    if let Some(level) = edit.level {
        if level > 8 {
            return Err(EditError::ParagraphLevelOutOfRange {
                shape_id,
                paragraph_index,
                level,
            });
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

    let shape =
        find_shape(&lifted.tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;
    let body = shape
        .body
        .as_ref()
        .ok_or(EditError::ShapeHasNoTextBody { shape_id })?;
    let para = body.paragraphs.get(paragraph_index as usize).ok_or(
        EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index,
        },
    )?;

    // Read-only, on-demand raw-XML re-check -- see
    // EditError::ParagraphHasUnparseableProperties's own doc comment for
    // why this is needed at all, and set_shape_line_and_reserialize's own
    // identical JIT-scan comment above for why calling this here (rather
    // than inside emit_edited_part's own EditKind::ParagraphAlign handler)
    // is safe and deliberate. Only reached when align is actually Some --
    // a None request is satisfied by leaving whatever a:pPr already
    // exists exactly as authored, so it never needs this guard.
    if edit.needs_an_element()
        && para.props.is_none()
        && crate::lift::paragraph_has_ppr_element(&tree, para.at.node)
    {
        return Err(EditError::ParagraphHasUnparseableProperties {
            shape_id,
            paragraph_index,
        });
    }

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ParagraphProps {
            paragraph_index,
            // Cloned rather than moved: the ChangeSet records below read
            // `edit` again to say which fields were written, and the
            // struct stopped being `Copy` when it gained an owned bullet
            // typeface.
            edit: edit.clone(),
        },
    )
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

    // One touch per attribute this edit actually wrote. `AlignEdit::Clear`
    // produces one too: removing `@algn` restores inheritance, which is a
    // real change to the document, and a log that stayed silent about it
    // would make a deinherit indistinguishable from a no-op.
    let mut changeset = ChangeSet::new();
    let path = |leaf: &str| Some(paragraph_props_node_path(shape_id, paragraph_index, leaf));
    if edit.align != AlignEdit::Untouched {
        changeset.record_touch(part_name, path("@algn"))?;
    }
    if edit.level.is_some() {
        changeset.record_touch(part_name, path("@lvl"))?;
    }
    if edit.margin_l.is_some() {
        changeset.record_touch(part_name, path("@marL"))?;
    }
    if edit.indent.is_some() {
        changeset.record_touch(part_name, path("@indent"))?;
    }
    if edit.rtl.is_some() {
        changeset.record_touch(part_name, path("@rtl"))?;
    }
    // The three spacing CHILDREN. Named with a leading slash, the way
    // every other child-element touch in this module is, so a reader of
    // the log can tell an attribute from an element at a glance.
    if edit.line_spacing.is_some() {
        changeset.record_touch(part_name, path("/lnSpc"))?;
    }
    if edit.space_before.is_some() {
        changeset.record_touch(part_name, path("/spcBef"))?;
    }
    if edit.space_after.is_some() {
        changeset.record_touch(part_name, path("/spcAft"))?;
    }
    // The three bullet-presentation children. `a:buSzPct` and
    // `a:buSzPts` are one slot in ECMA's sequence, so they share one
    // touch under the name of the slot rather than of the tag written
    // into it -- the same reason the autofit choice is logged
    // `/autofit` and not `/normAutofit`.
    if edit.bullet_size.is_some() {
        changeset.record_touch(part_name, path("/buSz"))?;
    }
    if edit.bullet_color.is_some() {
        changeset.record_touch(part_name, path("/buClr"))?;
    }
    if edit.bullet_font.is_some() {
        changeset.record_touch(part_name, path("/buFont"))?;
    }
    Ok((final_bytes, changeset))
}
