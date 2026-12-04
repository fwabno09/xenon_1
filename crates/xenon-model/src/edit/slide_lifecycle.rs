//! The slide-lifecycle path: deleting, reordering and duplicating slides.

use super::error::EditError;
use super::notes::{
    mint_next_part_number, new_rels_xml, owned_notes_page, read_part_opt, rel_of_type,
    relative_target, rels_rows_of, retarget_relationship, NOTES_SLIDE_CONTENT_TYPE,
};
use super::slide_add::{
    find_child_by_local_name, find_part_entry, local_name, max_numeric_rid, max_sldid,
    mint_next_slide_number, root_ns_prefix, SLIDE_CONTENT_TYPE,
};
use super::title::rels_part_name;
use crate::lift::{NS_PML, NS_REL};
use crate::{content_types, rels};
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{
    read_inventory, read_member_bytes, read_member_raw_bytes, OpcLimits, PartInventory,
};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

/// One `p:sldId` entry, resolved.
///
/// `p:sldIdLst` is the presentation ORDER; the slide parts themselves are
/// named independently (`slide3.xml` can legitimately be the first slide),
/// so every lifecycle primitive here works from this list rather than from
/// part names. That is the same separation [`mint_next_slide_number`]'s
/// own doc comment already draws between the two numbering spaces.
pub(super) struct SlideEntry {
    /// The `p:sldId` element's own node in presentation.xml's tree.
    node: usize,
    /// `r:id`, the relationship this entry points through.
    rid: String,
    /// The slide part that relationship resolves to.
    pub(super) part_name: String,
}

/// Every slide in presentation order, each resolved through
/// `presentation.xml.rels` to the part it actually names.
///
/// # Errors
/// [`EditError::SlideRelationshipBroken`] for a `p:sldId` whose `r:id` is
/// absent from the rels part or whose target does not resolve — the deck
/// is inconsistent, and the right answer is to say so rather than to
/// silently skip the entry and renumber every slide after it.
pub(super) fn slide_entries(
    pres_tree: &RawTree,
    sldidlst_node: usize,
    pres_rels_tree: &RawTree,
) -> Result<Vec<SlideEntry>, EditError> {
    let mut diags = Vec::new();
    let rows = rels::parse_rels_tree(pres_rels_tree, "/ppt/presentation.xml", &mut diags);

    let RawKind::Element { children, .. } = &pres_tree.node(sldidlst_node).kind else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    for &child in children {
        let RawKind::Element { name, attrs, .. } = &pres_tree.node(child).kind else {
            continue;
        };
        if local_name(name) != b"sldId" {
            continue;
        }
        // `p:sldId` carries two `id`-shaped attributes -- the bare `@id`
        // and the namespaced `r:id`. Only the latter names a
        // relationship, so match on the PREFIXED spelling rather than the
        // local name, which both share.
        let rid = attrs
            .iter()
            .find(|a| a.name.ends_with(b":id"))
            .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
            .map(str::to_string);
        let Some(rid) = rid else {
            continue;
        };

        let part_name = rows
            .iter()
            .find(|r| r.id == rid)
            .and_then(|r| rels::resolve_target("/ppt/presentation.xml", &r.target_raw))
            .ok_or_else(|| EditError::SlideRelationshipBroken { rid: rid.clone() })?;

        out.push(SlideEntry {
            node: child,
            rid,
            part_name,
        });
    }
    Ok(out)
}

/// Presentation.xml, its rels and `[Content_Types].xml`, read and parsed
/// together — the three parts every slide-lifecycle primitive starts from.
pub(super) struct PresentationParts {
    pub(super) pres_bytes: Vec<u8>,
    pub(super) pres_rels_bytes: Vec<u8>,
    pub(super) ct_bytes: Vec<u8>,
}

/// Read the three package-level parts, erroring by name if one is absent.
pub(super) fn read_presentation_parts(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
) -> Result<PresentationParts, EditError> {
    let read = |name: &str| -> Result<Vec<u8>, EditError> {
        let entry = find_part_entry(inventory, name).ok_or_else(|| EditError::PartNotFound {
            name: name.to_string(),
        })?;
        Ok(read_member_bytes(pptx_bytes, entry, opc_limits)?.bytes)
    };
    Ok(PresentationParts {
        pres_bytes: read("/ppt/presentation.xml")?,
        pres_rels_bytes: read("/ppt/_rels/presentation.xml.rels")?,
        ct_bytes: read("/[Content_Types].xml")?,
    })
}

/// Remove one element from its parent, by splicing its own source span
/// out of the document.
///
/// The same technique [`rels::remove_relationship`] uses, generalized to
/// any node: every other byte in the part is untouched, so nothing but
/// the removed element can differ. Whitespace that preceded the element
/// stays, which is cosmetically imperfect and semantically irrelevant --
/// the alternative, guessing how much surrounding whitespace "belonged"
/// to the element, risks eating a sibling's indent.
fn remove_element(tree: &RawTree, node: usize) -> Vec<u8> {
    let src = tree.src();
    let span = tree.node(node).span;
    let mut out = Vec::with_capacity(src.len());
    out.extend_from_slice(&src[..span.start]);
    out.extend_from_slice(&src[span.end..]);
    out
}

/// Rewrite `parent`'s element children into `order`, leaving every other
/// byte of the part alone.
///
/// Each child is reproduced from its own source bytes verbatim, so this
/// MOVES elements without rewriting them. The region replaced runs from
/// the first child's start to the last child's end; the separator between
/// them is taken from whatever already sits between the first two
/// children, so a file indented one way does not come back indented
/// another.
fn reorder_children(tree: &RawTree, nodes_in_new_order: &[usize]) -> Vec<u8> {
    let src = tree.src();
    if nodes_in_new_order.len() < 2 {
        return src.to_vec();
    }

    // The region to replace is bounded by the children's CURRENT extent,
    // which is their span order in the source -- not the new order.
    let mut spans: Vec<(usize, usize)> = nodes_in_new_order
        .iter()
        .map(|&n| {
            let span = tree.node(n).span;
            (span.start, span.end)
        })
        .collect();
    spans.sort_unstable();
    let region_start = spans[0].0;
    let region_end = spans[spans.len() - 1].1;

    // Whatever separates the first two children today -- usually a
    // newline and an indent.
    let separator = &src[spans[0].1..spans[1].0];

    let mut out = Vec::with_capacity(src.len());
    out.extend_from_slice(&src[..region_start]);
    for (i, &node) in nodes_in_new_order.iter().enumerate() {
        if i > 0 {
            out.extend_from_slice(separator);
        }
        let span = tree.node(node).span;
        out.extend_from_slice(&src[span.start..span.end]);
    }
    out.extend_from_slice(&src[region_end..]);
    out
}

/// Reassemble a package with parts replaced, added and removed.
///
/// The general form of `reassemble_with_new_slide`, whose fixed-size
/// `[_; 3]`/`[_; 2]` arrays fit exactly one caller. Clean parts are
/// raw-copied at the ZIP-member level (original compressed bytes, method
/// and CRC32 untouched -- IO-REQ-7), in the original member order
/// (IO-INV-5), with removed members simply not emitted.
pub(super) fn reassemble_parts(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    replaced: &[(&str, &[u8])],
    appended: &[(&str, &[u8])],
    removed: &[&str],
) -> Result<Vec<u8>, EditError> {
    let mut members = Vec::with_capacity(inventory.members.len() + appended.len());
    for entry in &inventory.members {
        let entry_name = entry.part_name();
        let name = entry_name.as_deref();
        if name.is_some_and(|n| removed.contains(&n)) {
            continue;
        }
        match name.and_then(|n| replaced.iter().find(|pair| pair.0 == n).map(|pair| pair.1)) {
            Some(new_bytes) => members.push(compress_member(entry.name_raw.clone(), new_bytes)),
            None => {
                let raw = read_member_raw_bytes(pptx_bytes, entry, opc_limits)?;
                members.push(RawMember {
                    name: entry.name_raw.clone(),
                    method: entry.method,
                    crc32: entry.crc32,
                    compressed: raw.bytes,
                    uncompressed_size: entry.uncompressed_size,
                });
            }
        }
    }
    for pair in appended {
        members.push(compress_member(pair.0.as_bytes().to_vec(), pair.1));
    }
    Ok(write_zip(&members)?)
}

/// Delete the slide at `slide_index` (0-based, presentation order).
///
/// Removes all four things that make a slide exist, rather than only the
/// visible one: its `p:sldId` entry, the relationship that entry pointed
/// through, the slide part itself together with its own `_rels` part, and
/// its `[Content_Types].xml` override. Leaving any of them behind
/// produces a package that opens but is wrong -- an orphaned override is
/// the kind of thing a validator catches and a renderer silently ignores.
///
/// **Other slides keep their part names.** Deleting slide 2 does not
/// renumber `slide3.xml` to `slide2.xml`: part names are not an ordering
/// and renaming them would break every relationship that points at them
/// from elsewhere. The gap this leaves is expected --
/// [`mint_next_slide_number`] already scans for the real maximum rather
/// than assuming `count + 1` for exactly this reason.
///
/// # Errors
/// [`EditError::CannotDeleteLastSlide`] for the only slide in the deck;
/// [`EditError::SlideIndexOutOfRange`] past the end;
/// [`EditError::PartNotFound`] for a package missing presentation.xml,
/// its rels or the content-type map;
/// [`EditError::PresentationHasNoSldIdLst`] for one with no slide list;
/// [`EditError::SlideRelationshipBroken`] for an inconsistent deck.
pub fn delete_slide_and_reserialize_recording(
    pptx_bytes: &[u8],
    slide_index: u32,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let parts = read_presentation_parts(pptx_bytes, &inventory, &opc_limits)?;
    let pres_tree = RawTree::parse(&parts.pres_bytes, &xml_limits)?;
    let pres_rels_tree = RawTree::parse(&parts.pres_rels_bytes, &xml_limits)?;
    let ct_tree = RawTree::parse(&parts.ct_bytes, &xml_limits)?;

    let sldidlst_node = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldIdLst")
        .ok_or_else(|| EditError::PresentationHasNoSldIdLst {
        part_name: "/ppt/presentation.xml".to_string(),
    })?;
    let entries = slide_entries(&pres_tree, sldidlst_node, &pres_rels_tree)?;

    let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
    if count <= 1 {
        return Err(EditError::CannotDeleteLastSlide);
    }
    let target = entries
        .get(slide_index as usize)
        .ok_or(EditError::SlideIndexOutOfRange {
            index: slide_index,
            count,
        })?;

    // The slide's own `_rels` part, if it has one. A slide without rels
    // is unusual but legal, so its absence is not an error -- it just
    // means there is one fewer member to drop.
    let rels_part = slide_rels_part_name(&target.part_name);
    let has_rels = find_part_entry(&inventory, &rels_part).is_some();

    let new_pres_xml = remove_element(&pres_tree, target.node);
    let new_pres_rels_xml = rels::remove_relationship(&pres_rels_tree, &target.rid);
    let mut new_ct_xml = content_types::remove_override(&ct_tree, &target.part_name);

    // The slide's own notes page goes with it: left behind, it would point
    // back at a slide that no longer exists.
    let notes = owned_notes_page(pptx_bytes, &inventory, &opc_limits, &target.part_name)?;
    if let Some((notes_part, _)) = &notes {
        let tree = RawTree::parse(&new_ct_xml, &xml_limits)?;
        new_ct_xml = content_types::remove_override(&tree, notes_part);
    }

    changeset.record_touch("/ppt/presentation.xml", Some("sldIdLst".to_string()))?;
    changeset.record_rel_removed("/ppt/_rels/presentation.xml.rels", target.rid.clone())?;
    changeset.record_part_removed(target.part_name.clone())?;
    if has_rels {
        changeset.record_part_removed(rels_part.clone())?;
    }
    changeset.record_content_type_changed(target.part_name.clone())?;

    let mut removed = vec![target.part_name.as_str()];
    if has_rels {
        removed.push(rels_part.as_str());
    }
    if let Some((notes_part, notes_rels)) = &notes {
        removed.push(notes_part.as_str());
        changeset.record_part_removed(notes_part.clone())?;
        changeset.record_content_type_changed(notes_part.clone())?;
        if let Some(rels) = notes_rels {
            removed.push(rels.as_str());
            changeset.record_part_removed(rels.clone())?;
        }
    }
    let final_bytes = reassemble_parts(
        pptx_bytes,
        &inventory,
        &opc_limits,
        &[
            ("/ppt/presentation.xml", new_pres_xml.as_slice()),
            (
                "/ppt/_rels/presentation.xml.rels",
                new_pres_rels_xml.as_slice(),
            ),
            ("/[Content_Types].xml", new_ct_xml.as_slice()),
        ],
        &[],
        &removed,
    )?;

    Ok((final_bytes, changeset))
}

/// Move the slide at `from` to position `to` (both 0-based, presentation
/// order).
///
/// **Nothing but `p:sldIdLst` changes.** No part is added, removed or
/// renamed, and no relationship is touched: slide order lives entirely in
/// that one list, and every `p:sldId` element is moved by its own source
/// bytes rather than rebuilt. That makes this the one lifecycle op whose
/// output differs from its input in a single element's position.
///
/// # Errors
/// [`EditError::SlideIndexOutOfRange`] for either index past the end,
/// plus the package-shape errors
/// [`delete_slide_and_reserialize_recording`] documents.
pub fn reorder_slide_and_reserialize_recording(
    pptx_bytes: &[u8],
    from: u32,
    to: u32,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let parts = read_presentation_parts(pptx_bytes, &inventory, &opc_limits)?;
    let pres_tree = RawTree::parse(&parts.pres_bytes, &xml_limits)?;
    let pres_rels_tree = RawTree::parse(&parts.pres_rels_bytes, &xml_limits)?;

    let sldidlst_node = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldIdLst")
        .ok_or_else(|| EditError::PresentationHasNoSldIdLst {
        part_name: "/ppt/presentation.xml".to_string(),
    })?;
    let entries = slide_entries(&pres_tree, sldidlst_node, &pres_rels_tree)?;
    let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);

    for index in [from, to] {
        if index >= count {
            return Err(EditError::SlideIndexOutOfRange { index, count });
        }
    }

    let mut order: Vec<usize> = entries.iter().map(|e| e.node).collect();
    let moved = order.remove(from as usize);
    order.insert(to as usize, moved);

    let new_pres_xml = reorder_children(&pres_tree, &order);
    changeset.record_touch("/ppt/presentation.xml", Some("sldIdLst".to_string()))?;

    let final_bytes = reassemble_parts(
        pptx_bytes,
        &inventory,
        &opc_limits,
        &[("/ppt/presentation.xml", new_pres_xml.as_slice())],
        &[],
        &[],
    )?;

    Ok((final_bytes, changeset))
}

/// Copy the slide at `slide_index`, inserting the copy directly after it.
///
/// The copy is byte-for-byte the source slide's own part, and its `_rels`
/// part is a byte-for-byte copy too -- so the duplicate inherits the same
/// layout, the same images and the same hyperlinks, by pointing at the
/// same targets rather than by copying them. That is what makes this
/// cheap and also what bounds it: a duplicate SHARES the source's
/// referenced parts, which is correct for layouts and media and is the
/// behaviour PowerPoint's own duplicate has.
///
/// **The copy's shapes get new [`ObjectId`](crate::object_id::ObjectId)s for free.** `derive_shape`
/// keys on `(part_name, cNvPr id)`, and the copy is a different part, so
/// identical `cNvPr` ids inside it resolve to different objects. Nothing
/// has to be renumbered.
///
/// Returns the new slide's part name alongside the bytes.
///
/// # Errors
/// [`EditError::SlideIndexOutOfRange`] past the end,
/// [`EditError::NewPartNameCollision`] if the minted name is somehow
/// taken, plus the package-shape errors
/// [`delete_slide_and_reserialize_recording`] documents.
pub fn duplicate_slide_and_reserialize_recording(
    pptx_bytes: &[u8],
    slide_index: u32,
) -> Result<(Vec<u8>, String, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let parts = read_presentation_parts(pptx_bytes, &inventory, &opc_limits)?;
    let pres_tree = RawTree::parse(&parts.pres_bytes, &xml_limits)?;
    let pres_rels_tree = RawTree::parse(&parts.pres_rels_bytes, &xml_limits)?;
    let ct_tree = RawTree::parse(&parts.ct_bytes, &xml_limits)?;

    let sldidlst_node = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldIdLst")
        .ok_or_else(|| EditError::PresentationHasNoSldIdLst {
        part_name: "/ppt/presentation.xml".to_string(),
    })?;
    let entries = slide_entries(&pres_tree, sldidlst_node, &pres_rels_tree)?;
    let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
    let source = entries
        .get(slide_index as usize)
        .ok_or(EditError::SlideIndexOutOfRange {
            index: slide_index,
            count,
        })?;

    // ---- The source's own bytes, and its rels if it has any.
    let source_entry =
        find_part_entry(&inventory, &source.part_name).ok_or_else(|| EditError::PartNotFound {
            name: source.part_name.clone(),
        })?;
    let source_xml = read_member_bytes(pptx_bytes, source_entry, &opc_limits)?.bytes;

    let source_rels_part = slide_rels_part_name(&source.part_name);
    let source_rels_xml = match find_part_entry(&inventory, &source_rels_part) {
        Some(entry) => Some(read_member_bytes(pptx_bytes, entry, &opc_limits)?.bytes),
        None => None,
    };

    // ---- New names, ids and relationship.
    let slide_num = mint_next_slide_number(&inventory);
    let new_slide_part = format!("/ppt/slides/slide{slide_num}.xml");
    let new_slide_member = format!("ppt/slides/slide{slide_num}.xml");
    let new_slide_rels_member = format!("ppt/slides/_rels/slide{slide_num}.xml.rels");
    if inventory.contains_member(&new_slide_member)
        || inventory.contains_member(&new_slide_rels_member)
    {
        return Err(EditError::NewPartNameCollision {
            name: new_slide_part,
        });
    }

    let new_sldid = max_sldid(&pres_tree, sldidlst_node).map_or(256, |m| m.saturating_add(1));
    // Same minting rule `add_slide` uses: one past the highest numeric
    // rId already in the part, never count+1 -- a rels part can have gaps.
    let mut rid_diags = Vec::new();
    let pres_rels_rows =
        rels::parse_rels_tree(&pres_rels_tree, "/ppt/presentation.xml", &mut rid_diags);
    let new_rid = format!(
        "rId{}",
        max_numeric_rid(&pres_rels_rows).map_or(1, |m| m.saturating_add(1))
    );
    let p_prefix = root_ns_prefix(&pres_tree, NS_PML).ok_or_else(|| {
        EditError::PresentationMissingNamespaceDeclaration {
            part_name: "/ppt/presentation.xml".to_string(),
        }
    })?;
    let r_prefix = root_ns_prefix(&pres_tree, NS_REL).ok_or_else(|| {
        EditError::PresentationMissingNamespaceDeclaration {
            part_name: "/ppt/presentation.xml".to_string(),
        }
    })?;
    let sldid_tag = if p_prefix.is_empty() {
        "sldId".to_string()
    } else {
        format!("{p_prefix}:sldId")
    };
    let rid_attr = if r_prefix.is_empty() {
        "id".to_string()
    } else {
        format!("{r_prefix}:id")
    };

    changeset.record_part_added(new_slide_part.clone())?;
    if source_rels_xml.is_some() {
        changeset.record_part_added(format!("/{new_slide_rels_member}"))?;
    }
    changeset.record_rel_added("/ppt/_rels/presentation.xml.rels", new_rid.clone())?;
    changeset.record_touch(
        "/ppt/presentation.xml",
        Some(format!("sldIdLst/sldId({new_sldid})")),
    )?;
    changeset.record_content_type_changed(new_slide_part.clone())?;

    // ---- Insert the new p:sldId directly after the source's own.
    let new_elem = format!("<{sldid_tag} id=\"{new_sldid}\" {rid_attr}=\"{new_rid}\"/>");
    let new_pres_xml = insert_after_element(&pres_tree, source.node, new_elem.as_bytes());

    let new_pres_rels_xml = rels::append_relationship(
        &pres_rels_tree,
        &new_rid,
        rels::SLIDE_RELATIONSHIP_TYPE,
        &format!("slides/slide{slide_num}.xml"),
    );
    let mut new_ct_xml =
        content_types::append_override(&ct_tree, &new_slide_part, SLIDE_CONTENT_TYPE);

    // A notes page is the one thing a duplicate must NOT share: two slides
    // pointing at one notes page is a package PowerPoint repairs on open.
    // The copy gets its own copy of the page, pointed back at the copy.
    let mut copy_rels_xml = source_rels_xml.clone();
    let mut notes_copy: Option<(String, Vec<u8>, String, Vec<u8>)> = None;
    let source_rows = rels_rows_of(pptx_bytes, &inventory, &opc_limits, &source.part_name)?;
    if let Some((notes_rid, notes_part)) =
        rel_of_type(&source_rows, &source.part_name, "/notesSlide")
    {
        if let Some(notes_xml) = read_part_opt(pptx_bytes, &inventory, &opc_limits, &notes_part)? {
            let num = mint_next_part_number(&inventory, "/ppt/notesSlides/notesSlide");
            let copy = format!("/ppt/notesSlides/notesSlide{num}.xml");
            let notes_rows = rels_rows_of(pptx_bytes, &inventory, &opc_limits, &notes_part)?;
            let copy_rels = match read_part_opt(
                pptx_bytes,
                &inventory,
                &opc_limits,
                &rels_part_name(&notes_part),
            )? {
                Some(bytes) => match rel_of_type(&notes_rows, &notes_part, "/slide") {
                    Some((rid, _)) => retarget_relationship(
                        &bytes,
                        &rid,
                        &relative_target(&copy, &new_slide_part),
                    )?,
                    None => bytes,
                },
                None => new_rels_xml(&[(
                    "rId1",
                    rels::SLIDE_RELATIONSHIP_TYPE,
                    &relative_target(&copy, &new_slide_part),
                )]),
            };
            if let Some(rels_xml) = &copy_rels_xml {
                copy_rels_xml = Some(retarget_relationship(
                    rels_xml,
                    &notes_rid,
                    &relative_target(&new_slide_part, &copy),
                )?);
            }
            let tree = RawTree::parse(&new_ct_xml, &xml_limits)?;
            new_ct_xml = content_types::append_override(&tree, &copy, NOTES_SLIDE_CONTENT_TYPE);
            changeset.record_part_added(copy.clone())?;
            changeset.record_part_added(rels_part_name(&copy))?;
            changeset.record_content_type_changed(copy.clone())?;
            notes_copy = Some((
                copy.trim_start_matches('/').to_string(),
                notes_xml,
                rels_part_name(&copy).trim_start_matches('/').to_string(),
                copy_rels,
            ));
        }
    }

    let mut appended: Vec<(&str, &[u8])> = vec![(new_slide_member.as_str(), source_xml.as_slice())];
    if let Some(rels_xml) = &copy_rels_xml {
        appended.push((new_slide_rels_member.as_str(), rels_xml.as_slice()));
    }
    if let Some((member, xml, rels_member, rels_xml)) = &notes_copy {
        appended.push((member.as_str(), xml.as_slice()));
        appended.push((rels_member.as_str(), rels_xml.as_slice()));
    }

    let final_bytes = reassemble_parts(
        pptx_bytes,
        &inventory,
        &opc_limits,
        &[
            ("/ppt/presentation.xml", new_pres_xml.as_slice()),
            (
                "/ppt/_rels/presentation.xml.rels",
                new_pres_rels_xml.as_slice(),
            ),
            ("/[Content_Types].xml", new_ct_xml.as_slice()),
        ],
        &appended,
        &[],
    )?;

    Ok((final_bytes, new_slide_part, changeset))
}

/// `/ppt/slides/slideN.xml` -> `/ppt/slides/_rels/slideN.xml.rels`.
pub(super) fn slide_rels_part_name(slide_part: &str) -> String {
    match slide_part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{slide_part}.rels"),
    }
}

/// Insert `insert_bytes` as a new sibling directly after `node`,
/// reproducing whatever indentation already precedes `node` so the result
/// reads like the rest of the file.
pub(super) fn insert_after_element(tree: &RawTree, node: usize, insert_bytes: &[u8]) -> Vec<u8> {
    let src = tree.src();
    let span = tree.node(node).span;

    // The run of whitespace immediately before this element -- its own
    // newline and indent. Reused verbatim so the inserted sibling lands
    // at the same depth, the same way `append_last_child` hardcodes one.
    let mut lead_start = span.start;
    while lead_start > 0 && matches!(src[lead_start - 1], b' ' | b'\t' | b'\r' | b'\n') {
        lead_start -= 1;
    }
    let lead = &src[lead_start..span.start];

    let mut out = Vec::with_capacity(src.len() + insert_bytes.len() + lead.len());
    out.extend_from_slice(&src[..span.end]);
    out.extend_from_slice(lead);
    out.extend_from_slice(insert_bytes);
    out.extend_from_slice(&src[span.end..]);
    out
}
