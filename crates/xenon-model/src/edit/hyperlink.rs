//! The hyperlink edit path: a run's link.

use crate::rels;
use crate::emit::{ChildEdit, ColorEdit, EditKind, HlinkEdit, emit_edited_part};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{OpcLimits, read_inventory, read_member_bytes};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;
use super::error::EditError;
use super::locate::locate_run_props_mut;
use super::package::{EMPTY_RELS_XML, mint_fresh_relationship_id, reassemble_with_edited_parts};
use super::recording::run_style_node_path;
use super::run_text::contains_illegal_xml_char;
use super::title::rels_part_name;

/// **Hyperlink WRITE primitive** -- sets, replaces, or removes a run's own
/// `a:rPr/a:hlinkClick@r:id`, the last of SPEC-01 §16's `a:rPr` table rows
/// to gain a write path (its own read side, [`crate::tree::HlinkClick`],
/// already types it as a real, positioned child -- see that struct's own
/// doc comment). Architecturally distinct from every entry point above it
/// in a way only `add_slide_and_reserialize` otherwise shares in this
/// module: `a:hlinkClick@r:id` is not the URL itself, only a relationship
/// id -- the actual URL lives in the PART'S OWN `.rels` file as a fresh
/// `<Relationship TargetMode="External">` row
/// ([`crate::rels::append_relationship_external`]), so this primitive
/// touches up to TWO parts in one call: the target slide part (always)
/// and its own `.rels` part (whenever `url` is `Some`, or `url` is `None`
/// and a prior relationship needs pruning) -- confirmed against how this
/// codebase's own EXISTING `r:embed` resolution already works before
/// designing this (`Package::rel_graph`'s own `edge(part_name, rid)`
/// lookup, `xenon_core::image::resolve_picture_bytes`'s own real call
/// site): a part's own `r:id` attributes always resolve against THAT SAME
/// part's own `.rels` file (`{dir}/_rels/{file}.rels`,
/// [`rels_part_name`]), a completely separate id space from
/// `presentation.xml`'s own `.rels` -- never the latter, regardless of
/// which part the id happens to be read from.
///
/// `url: None` removes the run's existing `a:hlinkClick` outright
/// ([`EditError::NoHyperlinkChangeRequested`] if it has none already) and
/// prunes the relationship row its own prior `@r:id` pointed at from the
/// part's own `.rels` file ([`crate::rels::remove_relationship`]) --
/// **always attempted**, not merely "probably": leaving an unreferenced
/// relationship behind is at worst inert ([`crate::rels::RelGraph`] never
/// treats an orphaned `Relationship` row as an error, only as simply never
/// navigated to), but this primitive prefers not to leave litter behind
/// when the cleanup is this cheap and this primitive is the only thing in
/// this crate that ever mints a hyperlink relationship in the first
/// place. `url: Some(u)` sets or replaces the hyperlink: `u` is validated
/// non-empty and free of XML 1.0 `Char`-illegal characters
/// ([`EditError::InvalidHyperlinkUrl`] -- full URL syntax validation is
/// explicitly out of scope, that variant's own doc comment states the
/// boundary precisely), a FRESH `rId{N}` is always minted
/// ([`mint_fresh_relationship_id`], scanning the part's own current
/// `.rels` rows) -- **never** reused, even when replacing an
/// already-authored hyperlink -- and, when replacing, the PRIOR
/// relationship row is pruned first, the identical cleanup the `None`
/// path performs, applied symmetrically: after this call, nothing
/// references the old `r:id` any more either way, so both cases get the
/// same treatment rather than only one of them being special-cased.
///
/// **Scope, precisely**: the target run must already have `a:rPr`
/// ([`EditError::RunHasNoProperties`], via [`locate_run_props_mut`] --
/// unchanged reach/meaning from every other run-level entry point in this
/// module; this primitive does not synthesize a fresh `a:rPr` for a run
/// that has none). A target run whose `a:rPr` already carries an
/// `a:hlinkClick` this primitive cannot type (missing `@r:id`, or bearing
/// `a:snd`/`a:extLst`) is rejected outright, in EITHER direction
/// ([`EditError::UnsupportedExistingHyperlink`] -- that variant's own doc
/// comment states why both directions need the guard). A REPLACE's own
/// fresh `a:hlinkClick` carries `@r:id` alone -- no other attribute the
/// prior one may have authored (`@tooltip`, `@action`, …) is preserved, a
/// stated wholesale-replace limitation
/// ([`crate::tree::HlinkClick::unknown_attrs`]'s own doc comment). A
/// `.rels` part that does not exist yet at all (a target part with zero
/// prior relationships -- unusual for a real slide, which almost always
/// already references its own layout, but not assumed) is synthesized
/// fresh, minimal, and schema-valid on a `url: Some(...)` call
/// ([`EMPTY_RELS_XML`]); a `url: None` call against a part with no `.rels`
/// file simply has nothing to prune, a no-op on that side (the run-level
/// removal itself still proceeds).
///
/// # Errors
///
/// [`EditError::InvalidHyperlinkUrl`] before `pptx_bytes` is even opened;
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` (unchanged meaning); every run-locate
/// failure [`locate_run_props_mut`] already raises
/// ([`EditError::ShapeNotFound`]/[`EditError::ShapeHasNoTextBody`]/
/// [`EditError::ParagraphIndexOutOfRange`]/
/// [`EditError::RunIndexOutOfRange`]/[`EditError::RunHasNoProperties`]);
/// [`EditError::UnsupportedExistingHyperlink`]/
/// [`EditError::NoHyperlinkChangeRequested`] per this function's own doc
/// comment above; [`EditError::Internal`] on a detected mismatch between
/// this function's own locate step and [`emit_edited_part`]'s own
/// independent re-walk, never expected to fire in practice.
pub fn set_run_hyperlink_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    url: Option<String>,
) -> Result<Vec<u8>, EditError> {
    set_run_hyperlink_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        run_index,
        url,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`set_run_hyperlink_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// **The richest log shape of any op `Engine` reaches**, and deliberately
/// so: this is the only one that can both ADD and REMOVE a relationship,
/// and which of the two (or both) happened depends on what the run already
/// carried:
///
/// | request | prior link | records |
/// |---|---|---|
/// | set a URL | none | slide touch, rels touch, `RelAdded` |
/// | set a URL | some | slide touch, rels touch, `RelRemoved` + `RelAdded` |
/// | clear | some | slide touch, rels touch, `RelRemoved` |
/// | clear | none | *refused* — `NoHyperlinkChangeRequested` |
///
/// The replace case records BOTH, because both really happened: the write
/// path prunes the old relationship and appends a fresh one with a newly
/// minted `r:id` rather than editing the target in place. A log that
/// recorded only the addition would leave a supervisor unable to explain
/// why an `r:id` they had seen before had vanished.
///
/// The `.rels` content touch is what `xenon_opc::package_loss` needs to
/// explain that member's changed bytes; the structural records are what an
/// audit reader needs to see what changed in it. Both, for the reason
/// [`duplicate_shape_and_reserialize_recording`](super::shape_copy::duplicate_shape_and_reserialize_recording)'s own doc comment gives at
/// length.
///
/// # Errors
/// Identical to [`set_run_hyperlink_and_reserialize`]'s own — this is that
/// function's body.
pub fn set_run_hyperlink_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    url: Option<String>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if let Some(u) = &url {
        if u.is_empty() || contains_illegal_xml_char(u) {
            return Err(EditError::InvalidHyperlinkUrl {
                shape_id,
                paragraph_index,
                run_index,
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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let run_props = locate_run_props_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?;
    let rpr_node = run_props.at.node;
    let prior = run_props
        .hlink_click
        .as_ref()
        .map(|h| (h.r_id.clone(), h.at.ordinal));

    if prior.is_none() && crate::lift::scan_rpr_has_hlink_click(&tree, rpr_node) {
        return Err(EditError::UnsupportedExistingHyperlink {
            shape_id,
            paragraph_index,
            run_index,
        });
    }

    let rels_name = rels_part_name(part_name);
    let existing_rels_bytes: Option<Vec<u8>> = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(rels_name.as_str()))
        .map(|entry| read_member_bytes(pptx_bytes, entry, &opc_limits))
        .transpose()?
        .map(|m| m.bytes);

    let hlink_edit: HlinkEdit;
    let new_rels_bytes: Option<Vec<u8>>;
    // `minted_rid` is `Some` exactly when a relationship was appended, and
    // `prior` already holds the one (if any) that was pruned -- so the two
    // together describe the rels change completely, in all four cases the
    // doc comment's table lists.
    let mut minted_rid: Option<String> = None;

    match &url {
        None => {
            let Some((old_rid, _)) = &prior else {
                return Err(EditError::NoHyperlinkChangeRequested {
                    shape_id,
                    paragraph_index,
                    run_index,
                });
            };
            run_props.hlink_click = None;
            hlink_edit = HlinkEdit::Removed;
            new_rels_bytes = match &existing_rels_bytes {
                Some(bytes) => {
                    let rels_tree = RawTree::parse(bytes, &xml_limits)?;
                    Some(rels::remove_relationship(&rels_tree, old_rid))
                }
                None => None,
            };
        }
        Some(new_url) => {
            let base_bytes = existing_rels_bytes
                .clone()
                .unwrap_or_else(|| EMPTY_RELS_XML.to_vec());
            let base_tree = RawTree::parse(&base_bytes, &xml_limits)?;
            let mut mint_diags = Vec::new();
            let rows = rels::parse_rels_tree(&base_tree, part_name, &mut mint_diags);
            let fresh_rid = mint_fresh_relationship_id(&rows);
            // Hoisted out of this arm so the ChangeSet built at the end of
            // the function can declare the relationship that was minted.
            minted_rid = Some(fresh_rid.clone());

            hlink_edit = match &prior {
                Some((_, ordinal)) => HlinkEdit::Replaced { ordinal: *ordinal },
                None => HlinkEdit::Inserted,
            };
            run_props.set_hlink_click(fresh_rid.clone());

            let pruned_bytes = match &prior {
                Some((old_rid, _)) => rels::remove_relationship(&base_tree, old_rid),
                None => base_bytes,
            };
            let pruned_tree = RawTree::parse(&pruned_bytes, &xml_limits)?;
            let appended = rels::append_relationship_external(
                &pruned_tree,
                &fresh_rid,
                rels::HYPERLINK_RELATIONSHIP_TYPE,
                new_url,
            );
            new_rels_bytes = Some(appended);
        }
    }

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::RunStyle {
            paragraph_index,
            run_index,
            color_edit: ColorEdit::Untouched,
            hlink_edit,
            highlight_edit: ChildEdit::Untouched,
            latin_edit: ChildEdit::Untouched,
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: run identity resolved during mutation but not during re-emit"
        ),
    })?;

    let mut edits: Vec<(&str, &[u8])> = vec![(part_name, &new_part_bytes)];
    if let Some(bytes) = &new_rels_bytes {
        edits.push((rels_name.as_str(), bytes.as_slice()));
    }
    let final_bytes = reassemble_with_edited_parts(pptx_bytes, &inventory, &opc_limits, &edits)?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(
        part_name,
        Some(run_style_node_path(
            shape_id,
            paragraph_index,
            run_index,
            "/hlinkClick",
        )),
    )?;
    if new_rels_bytes.is_some() {
        changeset.record_touch(rels_name.as_str(), Some("Relationships".to_string()))?;
    }
    // Order matters for readability, not correctness: a removal then an
    // addition reads as the replacement it is.
    if let Some((old_rid, _)) = &prior {
        changeset.record_rel_removed(rels_name.as_str(), old_rid.as_str())?;
    }
    if let Some(rid) = minted_rid.as_deref() {
        changeset.record_rel_added(rels_name.as_str(), rid)?;
    }
    Ok((final_bytes, changeset))
}
