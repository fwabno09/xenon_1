//! Duplicating a shape, on its own slide or onto another.

use super::error::EditError;
use super::package::{
    mint_fresh_relationship_id, reassemble_with_edited_part, reassemble_with_edited_parts,
};
use super::recording::added_shape_node_path;
use super::shape_lifecycle::mint_next_cnvpr_id;
use super::title::rels_part_name;
use crate::emit::{
    clone_graphic_frame_with_new_id, clone_picture_with_new_id, clone_shape_with_new_id,
    emit_part_with_appended_shape, emit_part_with_duplicated_shape,
};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use crate::rels;
use crate::tree::{GraphicFrame, Picture, Shape, ShapeNode};
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// **Shape-lifecycle primitive**, paired with
/// [`delete_shape_and_reserialize`](super::shape_lifecycle::delete_shape_and_reserialize) — see this module's own doc comment.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline shape every other entry point in
/// this module already uses), locates `shape_id` among the part's own
/// TOP-LEVEL `p:sp`/`p:cxnSp`/`p:pic`/`p:graphicFrame` nodes ONLY
/// (`lifted.tree.shapes`, no descent into any `p:grpSp` at all — see
/// "Scope, precisely" below), mints a fresh `p:cNvPr@id` strictly greater
/// than every `cNvPr@id` already present anywhere in the part's shape
/// tree ([`mint_next_cnvpr_id`] — the same minting
/// [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize) already established, reused as-is, at
/// any `p:grpSp` nesting depth, not just top-level), clones the target's
/// own complete byte span with only that minted id substituted in (one of
/// [`crate::emit::clone_shape_with_new_id`]/
/// [`crate::emit::clone_picture_with_new_id`]/
/// [`crate::emit::clone_graphic_frame_with_new_id`], matching the
/// target's own kind — see each function's own doc comment for why this
/// is a direct source-span splice, not a walk through this crate's own
/// typed-child machinery), inserts the clone as the target's own new NEXT
/// SIBLING
/// ([`crate::emit::emit_part_with_duplicated_shape`]), and reassembles
/// the whole package ([`reassemble_with_edited_part`] — identical
/// reassembly discipline to every other entry point in this module).
///
/// Returns the newly-created shape's own [`ObjectId`]
/// (`ObjectId::derive_shape(part_name, minted_id)`) ALONGSIDE the new
/// package bytes — the same "caller has nothing to address until this
/// call returns" shape [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s own doc comment
/// already establishes for its own CREATE primitive; a follow-up
/// [`set_run_text_and_reserialize`](super::run_text::set_run_text_and_reserialize)/[`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize)/
/// [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize) call against the returned id reaches
/// the clone, never the original, exactly as composably as every other
/// primitive in this module already layers.
///
/// **The clone is byte-for-byte identical to the original except its own
/// `p:cNvPr@id`.** `p:cNvPr@name` is deliberately left UNTOUCHED (both
/// shapes share the same authored name after this call) — a considered,
/// not an overlooked, choice: `p:cNvPr@name` is not identity in this
/// crate's own model (`""` is a legal, already-supported value —
/// [`crate::tree::Shape::name`]'s own doc comment), so two shapes sharing
/// one name is not itself invalid; real PowerPoint's own duplicate/paste
/// naming convention was considered and deliberately NOT reverse-
/// engineered here, since this crate does not type arbitrary
/// `a:prstGeom@prst` kind-for-kind at all (unlike
/// [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s own `default_shape_name`, which only
/// ever has to name one of the three shape kinds IT ITSELF chooses to
/// create) — fabricating a plausible-sounding but unverified default name
/// for an arbitrary EXISTING preset geometry this crate cannot even
/// inspect would be a worse guess than simply preserving what is already
/// there. A caller wanting a distinguishing name has no primitive for
/// that yet in this crate (the same honest "not yet built" posture
/// [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s own "Scope, precisely" section already
/// takes for shape-inside-a-group insertion).
///
/// # Scope, precisely (v1 boundaries — stated plainly, not silently
/// dropped, matching every other module in this crate's own "narrower
/// than the full addressable surface" posture)
///
/// - **`p:sp`/`p:cxnSp`/`p:pic`/`p:graphicFrame` only, as of the slice
///   that added `p:graphicFrame` alongside the pre-existing three** —
///   `p:grpSp` remains never a valid duplicate target, at any depth, left
///   open for a later slice (unlike [`delete_shape_and_reserialize`](super::shape_lifecycle::delete_shape_and_reserialize),
///   which accepts all five). `p:pic` was chosen before `p:graphicFrame`
///   among the three [`delete_shape_and_reserialize`](super::shape_lifecycle::delete_shape_and_reserialize)-only kinds
///   precisely BECAUSE its own extra obstacle — the `a:blip@r:embed`
///   relationship id a byte-for-byte clone would otherwise duplicate
///   verbatim — is a single, local, already-well-precedented problem
///   ([`crate::rels::append_relationship`]/[`mint_fresh_relationship_id`],
///   the same machinery [`set_run_hyperlink_and_reserialize`](super::hyperlink::set_run_hyperlink_and_reserialize) already
///   established for its own relationship-minting need). `p:graphicFrame`
///   turned out to need the SAME "single, local" treatment `p:sp`/
///   `p:cxnSp` already got, not `p:pic`'s: unlike `p:pic`, this primitive
///   never attempts to mint anything on a `p:graphicFrame`'s own behalf —
///   see this list's own "Relationship handling" paragraph below for why
///   that is a deliberate, narrower-than-`p:pic` choice, not an
///   oversight. `p:grpSp` alone remains open, for the genuinely different
///   reason this list's own next bullet gives — a recursive
///   every-descendant-needs-a-fresh-id obstacle no other kind in this
///   enum shares.
///   **Relationship handling**: a duplicated `p:pic` with a resolvable
///   `a:blip@r:embed` gets a FRESH relationship id, minted into the
///   part's own `.rels` file as a new row pointing at the SAME
///   `Type`/`Target` the original relationship already authored (never a
///   new media file, never the ORIGINAL id shared between two now-
///   independent shapes) — the same "always mint fresh, never share, even
///   on what could structurally get away with reuse" posture
///   [`set_run_hyperlink_and_reserialize`](super::hyperlink::set_run_hyperlink_and_reserialize)'s own doc comment already
///   states for its own hyperlink-replace case, chosen here for the
///   identical reason: two shapes sharing one relationship id would
///   entangle their future lifecycles (e.g. a later "prune this shape's
///   own now-unreferenced relationship on delete" primitive would have no
///   way to tell whether some OTHER shape still needs that same id) for no
///   real benefit over minting a second row at the same target. A `p:pic`
///   whose `a:blip@r:embed` does not resolve in the part's own `.rels`
///   file at all (no `.rels` file, or an id absent from it — a
///   pre-existing dangling reference this primitive did not create) is
///   left exactly as authored: the clone keeps the SAME (already-dangling)
///   id, and no `.rels` write happens at all — nothing real to clone from,
///   so nothing is fabricated. A `p:pic` with no `a:blip@r:embed` at all
///   (`image_rel: None` — the lift table's own required-field diagnostic
///   already flagged this on read) is cloned with its `p:blipFill`
///   reproduced byte-for-byte, untouched, same as every other unaddressed
///   child. A duplicated `p:graphicFrame`, by contrast, NEVER mints a
///   relationship row at all, whatever its own `a:graphic/a:graphicData`
///   internals happen to reference — [`crate::tree::GraphicFrame`]'s own
///   doc comment states why: chart/SmartArt/OLE each nest a
///   differently-shaped relationship reference (`c:chart r:id`, four
///   separate `dgm:relIds` attributes, `p:oleObj`'s own `r:id`/`r:link`,
///   …), with no single well-defined "the" rel id this crate's own P0
///   subset types generically the way `p:pic`'s single `a:blip@r:embed`
///   already is — so a duplicated `p:graphicFrame`'s entire
///   `a:graphic` subtree, whatever it references, is reproduced
///   byte-for-byte untouched, same as every other unaddressed child; the
///   clone and the original END UP SHARING whatever relationship id(s)
///   the original's internals happened to carry, a real, stated
///   consequence of not attempting a mint this crate cannot generically
///   perform, not a silently-dropped one.
/// - **TOP-LEVEL only, deliberately.** Explicitly does NOT attempt
///   duplicating a `p:grpSp`, or a `p:sp`/`p:cxnSp`/`p:pic`/
///   `p:graphicFrame` nested inside one, even though
///   [`delete_shape_and_reserialize`](super::shape_lifecycle::delete_shape_and_reserialize) (and every MUTATE-in-place entry
///   point above it) already reaches any `p:grpSp` nesting depth: a real,
///   deliberate v1 narrowing, not an oversight — cloning a group would
///   mean recursively re-minting a fresh id for every one of its own
///   descendants too (each of THEIR ids must also stay collision-safe), a
///   materially bigger primitive than a single-node byte-span clone; left
///   for a later slice.
/// - **No fill/line/text is regenerated or reasoned about at all** — the
///   clone is a literal byte copy of the original's own `p:spPr`/
///   `p:txBody`/`p:style`/everything else, so whatever the original
///   authored (styled or not, text-bearing or not) the clone authors
///   identically. There is nothing to configure here the way
///   [`NewShapeSpec`](super::shape_lifecycle::NewShapeSpec) configures a freshly-synthesized shape's own
///   initial state — a clone's initial state IS the original's current
///   state, by construction (the `a:blip@r:embed` id is the one deliberate
///   exception, per this list's own `p:pic` bullet above).
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve to a TOP-LEVEL `p:sp`/`p:cxnSp`/`p:pic`/
/// `p:graphicFrame` under this function's own (narrower-than-usual)
/// target-kind/depth rules above — see that variant's own doc comment.
/// [`EditError::Internal`] on a detected mismatch between this function's
/// own locate step and any of [`crate::emit::clone_shape_with_new_id`]'s,
/// [`crate::emit::clone_picture_with_new_id`]'s,
/// [`crate::emit::clone_graphic_frame_with_new_id`]'s, or
/// [`crate::emit::emit_part_with_duplicated_shape`]'s own independent
/// re-walk, never expected to fire in practice.
pub fn duplicate_shape_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Result<(Vec<u8>, ObjectId), EditError> {
    duplicate_shape_and_reserialize_recording(pptx_bytes, part_name, shape_id)
        .map(|(bytes, new_id, _changeset)| (bytes, new_id))
}

/// [`duplicate_shape_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// **The only op in `Engine`'s reachable set whose declaration is not
/// always one content touch**, and the reason is worth stating before the
/// code: duplicating a `p:pic` that carries an `r:embed` must give the
/// copy its own relationship, so this primitive rewrites the slide's
/// `.rels` part too and mints a fresh `r:id` in it. That is a *structural*
/// change in `ChangeSet`'s own vocabulary — a relationship was added — and
/// it is recorded as one ([`ChangeSet::record_rel_added`]) alongside a
/// content touch on the `.rels` member itself.
///
/// Both records matter for different reasons. The content touch is what
/// `xenon_opc::package_loss` needs to explain the `.rels` member's changed
/// bytes; without it, `xenon_core::container_loss::verify_no_silent_loss`
/// would see a modified part no record covers and refuse the whole
/// serialize with `E_SERIALIZE`. The `RelAdded` record is what an audit
/// reader needs to see *what* changed in it. Recording only the first
/// would pass the gate while telling a supervisor nothing; recording only
/// the second would tell the supervisor everything and fail the gate.
///
/// A duplicate that adds no relationship (every `p:sp`/`p:cxnSp`/
/// `p:graphicFrame`, and a `p:pic` with no `r:embed`) declares exactly the
/// one content touch its siblings do. **The shape of the log therefore
/// depends on what was duplicated**, which is precisely the property that
/// makes it evidence rather than decoration.
///
/// # Errors
/// Identical to [`duplicate_shape_and_reserialize`]'s own — this is that
/// function's body — plus [`EditError::ChangeSet`] on an
/// [`xenon_opc::changeset::MAX_CHANGESET_RECORDS`] breach, which at most
/// three records against a fresh log cannot reach.
pub fn duplicate_shape_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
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

    // Top-level Shape/Connector/Picture/GraphicFrame only -- v1 scope
    // (this function's own doc comment). A p:grpSp itself, or a match
    // nested inside one at any depth, is not found here at all and falls
    // through to ShapeNotFound below.
    enum DupTarget<'a> {
        SpOrCxn(&'a Shape),
        Pic(&'a Picture),
        GraphicFrame(&'a GraphicFrame),
    }
    let target = lifted
        .tree
        .shapes
        .iter()
        .find_map(|node| match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => {
                Some(DupTarget::SpOrCxn(s))
            }
            ShapeNode::Picture(p) if p.id == shape_id => Some(DupTarget::Pic(p)),
            ShapeNode::GraphicFrame(gf) if gf.id == shape_id => Some(DupTarget::GraphicFrame(gf)),
            _ => None,
        })
        .ok_or(EditError::ShapeNotFound { shape_id })?;

    let minted_id = mint_next_cnvpr_id(&lifted.tree.shapes);

    // A duplicated p:pic MAY also mint a fresh `.rels` row -- see this
    // function's own doc comment, "Relationship handling". Every other
    // target kind (p:sp/p:cxnSp/p:graphicFrame) never touches a second
    // part at all, so this stays `None` on that path unconditionally.
    let rels_name = rels_part_name(part_name);
    let mut new_rels_bytes: Option<Vec<u8>> = None;
    // Hoisted to sit beside its twin: `new_rels_bytes` and `fresh_rid` are
    // set together or not at all, and the ChangeSet built at the end of
    // this function needs the id to declare the relationship it minted.
    let mut fresh_rid: Option<String> = None;

    let new_shape_bytes = match target {
        DupTarget::SpOrCxn(shape) => {
            clone_shape_with_new_id(&tree, shape, minted_id).ok_or_else(|| EditError::Internal {
                detail: format!(
                    "{part_name}: shape {} resolved but its p:cNvPr could not be re-located to clone",
                    shape_id.to_hex()
                ),
            })?
        }
        DupTarget::Pic(picture) => {
            // Only a RESOLVABLE a:blip@r:embed earns a freshly-minted
            // relationship row -- `image_rel: None`, or an id absent from
            // the part's own (possibly nonexistent) .rels file, is left
            // exactly as authored (this function's own doc comment states
            // why: nothing real to clone from, so nothing is fabricated).
            if let Some(old_rid) = &picture.image_rel {
                let existing_rels_bytes: Option<Vec<u8>> = inventory
                    .members
                    .iter()
                    .find(|m| m.part_name().as_deref() == Some(rels_name.as_str()))
                    .map(|entry| read_member_bytes(pptx_bytes, entry, &opc_limits))
                    .transpose()?
                    .map(|m| m.bytes);
                if let Some(bytes) = &existing_rels_bytes {
                    let rels_tree = RawTree::parse(bytes, &xml_limits)?;
                    let mut mint_diags = Vec::new();
                    let rows = rels::parse_rels_tree(&rels_tree, part_name, &mut mint_diags);
                    if let Some(row) = rows.iter().find(|r| &r.id == old_rid) {
                        let minted_rid = mint_fresh_relationship_id(&rows);
                        new_rels_bytes = Some(rels::append_relationship(
                            &rels_tree,
                            &minted_rid,
                            &row.type_uri,
                            &row.target_raw,
                        ));
                        fresh_rid = Some(minted_rid);
                    }
                }
            }

            clone_picture_with_new_id(&tree, picture, minted_id, fresh_rid.as_deref())
                .ok_or_else(|| EditError::Internal {
                    detail: format!(
                        "{part_name}: shape {} resolved but its p:cNvPr could not be re-located to clone",
                        shape_id.to_hex()
                    ),
                })?
        }
        DupTarget::GraphicFrame(frame) => clone_graphic_frame_with_new_id(&tree, frame, minted_id)
            .ok_or_else(|| EditError::Internal {
                detail: format!(
                    "{part_name}: shape {} resolved but its p:cNvPr could not be re-located to clone",
                    shape_id.to_hex()
                ),
            })?,
    };

    let new_part_bytes = emit_part_with_duplicated_shape(&tree, &lifted, shape_id, new_shape_bytes)
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: shape identity resolved during clone but not during re-emit"
            ),
        })?;

    let final_bytes = match &new_rels_bytes {
        Some(rels_bytes) => reassemble_with_edited_parts(
            pptx_bytes,
            &inventory,
            &opc_limits,
            &[
                (part_name, new_part_bytes.as_slice()),
                (rels_name.as_str(), rels_bytes.as_slice()),
            ],
        )?,
        None => reassemble_with_edited_part(
            pptx_bytes,
            &inventory,
            &opc_limits,
            part_name,
            &new_part_bytes,
        )?,
    };

    let mut changeset = ChangeSet::new();
    changeset.record_touch(
        part_name,
        Some(added_shape_node_path(ObjectId::derive_shape(
            part_name, minted_id,
        ))),
    )?;
    // The rels half, recorded only when a relationship was really minted --
    // `fresh_rid` is `Some` exactly when `new_rels_bytes` was written, so
    // the two cannot disagree about whether the `.rels` part changed.
    if let Some(rid) = fresh_rid.as_deref() {
        changeset.record_touch(rels_name.as_str(), Some(format!("Relationship@Id={rid}")))?;
        changeset.record_rel_added(rels_name.as_str(), rid)?;
    }

    Ok((
        final_bytes,
        ObjectId::derive_shape(part_name, minted_id),
        changeset,
    ))
}

/// **Copy one top-level shape onto another slide** -- what `duplicate_shape`
/// becomes when it is told where to put the copy. With `dest_part_name`
/// equal to `part_name` this IS [`duplicate_shape_and_reserialize_recording`]
/// and nothing else.
///
/// The copy is the source shape's own bytes with a `p:cNvPr@id` minted for
/// the destination ([`crate::emit::clone_shape_with_new_id`], the very clone
/// the same-slide duplicate makes), appended as the destination slide's
/// last top-level shape ([`crate::emit::emit_part_with_appended_shape`]).
/// The source part is not touched.
///
/// # Scope, precisely
///
/// - **`p:sp` and `p:cxnSp` only.** A picture or a graphic frame lives on
///   relationships of the slide it is on; carrying one to another slide
///   means carrying those too, which this primitive does not do --
///   [`EditError::ShapeNotCopyable`], not a broken copy.
/// - **No relationship references inside the shape.** A picture fill
///   (`r:embed`), a link (`r:id`) or anything else in the relationships
///   namespace would arrive pointing at a relationship the destination
///   slide does not have. Refused for the same reason.
/// - **No prefix the destination cannot read.** A shape may use a namespace
///   prefix declared on its own slide's root element (an `mc:` or `p14:`
///   extension, say). Unless the copy declares that prefix itself, it is
///   only well-formed on a destination whose root binds the same prefix to
///   the same namespace; otherwise the copy is refused rather than written
///   as XML that no longer parses.
/// - **Top-level shapes only**, as for the same-slide duplicate.
///
/// # Errors
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for either
/// part; [`EditError::ShapeNotFound`] when `shape_id` names no top-level
/// node of the source; [`EditError::ShapeNotCopyable`] for the three
/// refusals above; [`EditError::ChangeSet`] on a ceiling breach one record
/// cannot reach.
pub fn copy_shape_to_part_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    dest_part_name: &str,
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
    if dest_part_name == part_name {
        return duplicate_shape_and_reserialize_recording(pptx_bytes, part_name, shape_id);
    }
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let inventory = read_inventory(pptx_bytes, &opc_limits)?;

    let read_part = |name: &str| -> Result<Vec<u8>, EditError> {
        let entry = inventory
            .members
            .iter()
            .find(|m| m.part_name().as_deref() == Some(name))
            .ok_or_else(|| EditError::PartNotFound {
                name: name.to_string(),
            })?;
        Ok(read_member_bytes(pptx_bytes, entry, &opc_limits)?.bytes)
    };

    let src_bytes = read_part(part_name)?;
    let src_tree = RawTree::parse(&src_bytes, &xml_limits)?;
    let mut diags = Vec::new();
    let src_lifted = lift_part(&src_tree, part_name, &mut diags)?.ok_or_else(|| {
        EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        }
    })?;

    let not_copyable = |reason: &'static str| EditError::ShapeNotCopyable { shape_id, reason };
    let mut shape: Option<&Shape> = None;
    for node in &src_lifted.tree.shapes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => shape = Some(s),
            ShapeNode::Picture(p) if p.id == shape_id => {
                return Err(not_copyable(
                    "a picture is tied to its own slide's relationships and cannot be copied to another slide yet",
                ));
            }
            ShapeNode::GraphicFrame(gf) if gf.id == shape_id => {
                return Err(not_copyable(
                    "a table, chart or diagram frame is tied to its own slide's relationships and cannot be copied to another slide yet",
                ));
            }
            _ => {}
        }
    }
    let shape = shape.ok_or(EditError::ShapeNotFound { shape_id })?;

    let dst_bytes = read_part(dest_part_name)?;
    let dst_tree = RawTree::parse(&dst_bytes, &xml_limits)?;
    let dst_lifted = lift_part(&dst_tree, dest_part_name, &mut diags)?.ok_or_else(|| {
        EditError::PartNotShapeBearing {
            name: dest_part_name.to_string(),
        }
    })?;

    let minted_id = mint_next_cnvpr_id(&dst_lifted.tree.shapes);
    let copy = clone_shape_with_new_id(&src_tree, shape, minted_id).ok_or_else(|| {
        EditError::Internal {
            detail: format!(
                "{part_name}: shape {} resolved but its p:cNvPr could not be re-located to clone",
                shape_id.to_hex()
            ),
        }
    })?;

    // What the copy leans on that its own bytes do not carry.
    let src_root = root_start_tag(&src_bytes);
    let dst_root = root_start_tag(&dst_bytes);
    let copy_text = String::from_utf8_lossy(&copy);
    for prefix in used_namespace_prefixes(&copy_text) {
        if prefix == "xml" || copy_text.contains(&format!("xmlns:{prefix}=")) {
            continue;
        }
        let from = declared_namespace(&src_root, &prefix);
        if from.as_deref() == Some(RELATIONSHIPS_NS) {
            return Err(not_copyable(
                "it refers to a relationship of its own slide (a picture fill or a link) and cannot be copied to another slide yet",
            ));
        }
        if from.is_none() || from != declared_namespace(&dst_root, &prefix) {
            return Err(not_copyable(
                "it uses a namespace prefix the destination slide does not declare the same way",
            ));
        }
    }

    let new_part_bytes = emit_part_with_appended_shape(&dst_tree, &dst_lifted, copy);
    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        dest_part_name,
        &new_part_bytes,
    )?;

    let new_id = ObjectId::derive_shape(dest_part_name, minted_id);
    let mut changeset = ChangeSet::new();
    changeset.record_touch(dest_part_name, Some(added_shape_node_path(new_id)))?;
    Ok((final_bytes, new_id, changeset))
}

/// The officeDocument relationships namespace: what an `r:embed`/`r:id`
/// attribute's prefix is bound to.
const RELATIONSHIPS_NS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The root element's own start tag (from its `<` to its `>`), where a
/// part declares the namespace prefixes its content uses. Empty when the
/// bytes hold no element at all.
fn root_start_tag(part_bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(part_bytes);
    let mut from = 0;
    while let Some(lt) = text[from..].find('<') {
        let at = from + lt;
        match text[at + 1..].chars().next() {
            // The XML declaration, a comment, a doctype: not the root.
            Some('?' | '!') => from = at + 1,
            Some(_) => {
                let end = text[at..].find('>').map_or(text.len(), |e| at + e + 1);
                return text[at..end].to_string();
            }
            None => break,
        }
    }
    String::new()
}

/// The namespace a start tag binds `prefix` to, if it declares it.
fn declared_namespace(start_tag: &str, prefix: &str) -> Option<String> {
    let needle = format!("xmlns:{prefix}=");
    let at = start_tag.find(&needle)? + needle.len();
    let quote = start_tag[at..].chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &start_tag[at + 1..];
    Some(rest[..rest.find(quote)?].to_string())
}

/// Every namespace prefix a fragment of markup uses, on an element name or
/// an attribute name, in first-seen order without repeats. Text content and
/// attribute values are skipped, so a colon in a sentence is not a prefix.
fn used_namespace_prefixes(fragment: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut note = |name: &str| {
        if let Some((prefix, _)) = name.split_once(':') {
            if !prefix.is_empty() && prefix != "xmlns" && !found.iter().any(|p| p == prefix) {
                found.push(prefix.to_string());
            }
        }
    };
    let bytes = fragment.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // Inside a tag: its name, then its attributes.
        i += 1;
        if i < bytes.len() && bytes[i] == b'/' {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        note(&fragment[name_start..i]);
        while i < bytes.len() && bytes[i] != b'>' {
            if bytes[i] == b'"' || bytes[i] == b'\'' {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                i += 1;
                continue;
            }
            if bytes[i].is_ascii_whitespace() || bytes[i] == b'/' {
                i += 1;
                continue;
            }
            let attr_start = i;
            while i < bytes.len()
                && bytes[i] != b'='
                && bytes[i] != b'>'
                && !bytes[i].is_ascii_whitespace()
            {
                i += 1;
            }
            note(&fragment[attr_start..i]);
            if i < bytes.len() && bytes[i] == b'=' {
                i += 1;
            }
        }
    }
    found
}
