//! The new-slide path: adding a slide to the presentation.

use super::error::EditError;
use super::slide_lifecycle::{slide_entries, slide_rels_part_name};
use crate::lift::{NS_PML, NS_REL};
use crate::{content_types, rels};
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{
    read_inventory, read_member_bytes, read_member_raw_bytes, MemberEntry, OpcLimits, PartInventory,
};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

/// [`add_slide_and_reserialize`]'s own fixed bootstrap slide body -- the
/// exact bytes of `corpus/00_smoke/minimal.pptx`'s own real
/// `ppt/slides/slide1.xml` (its own only slide, and confirmed
/// byte-identical to `corpus/00_smoke/three-slides.pptx`'s own
/// `ppt/slides/slide1.xml` too -- both read directly, byte for byte,
/// before writing this constant, not guessed): a `p:sld` with a
/// completely empty `p:spTree` (just the required `p:nvGrpSpPr`/
/// `p:grpSpPr` shell, no shapes at all) and a `p:clrMapOvr/
/// a:masterClrMapping` inheriting the slide master's own color map -- the
/// smallest real, schema-valid, PowerPoint-authored empty slide this
/// engine's own checked-in corpus has. `tests/edit_add_slide.rs`'s own
/// `new_slide_bootstrap_matches_the_real_minimal_pptx_fixture_exactly`
/// test re-reads that same fixture at test time and asserts byte equality
/// against this constant, so any future transcription drift is caught
/// automatically, not merely claimed correct here.
const NEW_SLIDE_BOOTSTRAP_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sld>
"#;

/// [`add_slide_and_reserialize`]'s own fixed content-type string for a
/// slide part -- must stay in sync with `crate::package::ROLE_CONTENT_TYPES`'s
/// own private `"slide"` row (that table is private to `package`, so this
/// is an independently-duplicated copy of the same ECMA-fixed string, not
/// a shared symbol -- the same small-fixed-constant duplication posture
/// `xenon_model::emit::underline_kind_str`'s own doc comment already takes
/// elsewhere in this crate).
pub(super) const SLIDE_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";

/// **This module's biggest, most novel primitive**: every entry point
/// above this one touches exactly ONE existing part (this module's own
/// top-of-file doc comment, [`add_slide_and_reserialize`]'s own paragraph
/// there). This one touches FIVE at once -- see that paragraph for the
/// full architectural picture; this doc comment covers the algorithm and
/// v1 scope.
///
/// Algorithm, in order:
///
/// 1. **New part-name allocation**: [`mint_next_slide_number`] scans every
///    currently-inventoried `ppt/slides/slideN.xml` member and mints
///    `max(N) + 1` (never `count + 1` -- see that function's own doc
///    comment).
/// 2. **presentation.xml**: [`find_child_by_local_name`] locates
///    `p:sldIdLst` among the root's own direct children
///    ([`EditError::PresentationHasNoSldIdLst`] if absent -- v1 scope,
///    stated plainly, see that variant's own doc comment);
///    [`max_sldid`] mints the new `p:sldId@id` (`max + 1`, or `256` --
///    ECMA-376's own convention, real-world observed -- when
///    `p:sldIdLst` is present but genuinely empty); [`root_ns_prefix`]
///    resolves this file's OWN chosen prefix for the presentationml and
///    relationships namespaces (never hardcoded `"p"`/`"r"` --
///    [`EditError::PresentationMissingNamespaceDeclaration`] if either is
///    undeclared).
/// 3. **presentation.xml.rels**: reuses [`rels::parse_rels_tree`] (this
///    crate's own existing read-side rels-row parser) to scan every
///    existing `Relationship@Id` and mint the next `rIdN` (this part's own
///    independent id space -- relationship ids are scoped per-part, never
///    global, ECMA-376's own construction).
/// 4. **`[Content_Types].xml`**: read and parsed, ready for
///    [`content_types::append_override`] below.
/// 5. **`/ppt/slides/_rels/slide1.xml.rels`**: v1 always reuses SLIDE 1's
///    own `slideLayout` relationship (never a caller-chosen layout --
///    stated out-of-scope plainly, this module's own top-of-file doc
///    comment) -- its `Type`/`Target` attribute values are read out
///    **verbatim** (already-escaped raw bytes, [`rels::RawRel`]'s own
///    doc comment) and reused byte-for-byte in the brand-new slide's own
///    `.rels` file, needing no re-escaping at all
///    ([`EditError::Slide1HasNoLayoutRelationship`] if slide 1 itself has
///    none). A package with no `slide1.xml` part gives the first slide
///    in presentation order instead ([`layout_donor`]).
/// 6. Every changed/new part's bytes are built:
///    [`append_last_child`] splices the new `p:sldId` into
///    `p:sldIdLst`; [`rels::append_relationship`] splices the new
///    `Relationship` into `presentation.xml.rels`;
///    [`content_types::append_override`] splices the new `Override` into
///    `[Content_Types].xml`; the brand-new slide's own two parts are
///    built from scratch ([`NEW_SLIDE_BOOTSTRAP_XML`] verbatim, and a
///    freshly-formatted `.rels` file around the verbatim-copied layout
///    relationship).
/// 7. [`reassemble_with_new_slide`] reassembles the whole package.
///
/// # Scope, precisely (v1 boundaries -- stated plainly, matching every
/// other entry point's own "narrower than the full addressable surface"
/// posture)
///
/// - **No parameters beyond `pptx_bytes`.** Three real decisions are
///   fixed, not caller-chosen: the new slide always reuses SLIDE 1's own
///   layout; the new `p:sldId` is always APPENDED at the end of
///   `p:sldIdLst` (never inserted at a caller-chosen position); the new
///   slide's own content is always [`NEW_SLIDE_BOOTSTRAP_XML`] (no initial
///   shapes/text at all -- a caller wanting content composes
///   [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)/[`insert_paragraph_and_reserialize`](super::paragraph::insert_paragraph_and_reserialize) on
///   top of the returned part name afterward, the same "layer an existing
///   primitive on top" composability this module's own doc comment
///   already promises throughout).
/// - **`p:sldIdLst` must already exist** on `presentation.xml`'s own root
///   -- this primitive never synthesizes one from nothing (ECMA makes it
///   optional; every real deck this primitive is actually for -- one that
///   already has a slide to add another one alongside -- already has a
///   real one). See [`EditError::PresentationHasNoSldIdLst`]'s own doc
///   comment.
/// - **Namespace-prefix-aware, not namespace-URI-agnostic**: this
///   function reads the file's own `xmlns`/`xmlns:*` declarations rather
///   than hardcoding `"p"`/`"r"`, but does not defend against the
///   (vanishingly unlikely, never observed) case of the relationships
///   namespace declared as the UNPREFIXED DEFAULT namespace on
///   `p:presentation`'s own root while the numeric `p:sldId@id` attribute
///   also stays unprefixed -- a real file doing this would already
///   collide `id`/`r:id` into the same bare attribute name on every
///   OTHER `r:id`-bearing element it has too, so this is believed
///   unreachable in practice, flagged here rather than silently assumed
///   impossible.
///
/// # Errors
///
/// [`EditError::PartNotFound`] if `/ppt/presentation.xml`,
/// `/ppt/_rels/presentation.xml.rels`, `/[Content_Types].xml`, or the
/// `.rels` part of the slide the layout is taken from ([`layout_donor`])
/// is missing;
/// [`EditError::PresentationHasNoSldIdLst`]/
/// [`EditError::PresentationMissingNamespaceDeclaration`]/
/// [`EditError::Slide1HasNoLayoutRelationship`] for the three v1-boundary
/// checks above; [`EditError::NewPartNameCollision`] for the defensive,
/// believed-unreachable freshly-minted-name-collision guard (see that
/// variant's own doc comment).
pub fn add_slide_and_reserialize(pptx_bytes: &[u8]) -> Result<(Vec<u8>, String), EditError> {
    add_slide_and_reserialize_recording(pptx_bytes)
        .map(|(bytes, part_name, _changeset)| (bytes, part_name))
}

/// [`add_slide_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it added and
/// touched — see this module's "ChangeSet recording (IO-REQ-22)" section
/// for the full scope statement.
///
/// This is the only entry point in this module that changes the package's
/// PART SET at all, so it is the only one whose declaration exercises the
/// structural half of [`ChangeSet`]. Seven records, in the order the
/// function's own numbered steps produce the facts they name:
///
/// 1. `PartAdded` — the new `/ppt/slides/slideN.xml` (step 1's minted name)
/// 2. `PartAdded` — its own `/ppt/slides/_rels/slideN.xml.rels`
/// 3. `Touch` on `/ppt/presentation.xml` naming the minted `p:sldId@id`
///    (step 2)
/// 4. `RelAdded` on `/ppt/_rels/presentation.xml.rels` naming the minted
///    `r:id` (step 3)
/// 5. `Touch` on that same `.rels` part (step 3)
/// 6. `ContentTypeChanged` naming the new slide's own override key (step 4)
/// 7. `Touch` on `/[Content_Types].xml` (step 4)
///
/// **Why both a structural record and a touch for the rels part and for
/// `[Content_Types].xml`.** `ChangeSet::covers_part_content_change`
/// deliberately does NOT let a `RelAdded`/`ContentTypeChanged` record
/// explain a raw content delta on any part (see that method's own
/// exhaustive `match`, and `xenon_opc::changeset`'s own test
/// `rel_and_content_type_records_do_not_cover_unrelated_part_content_changes`):
/// those two variants name a semantic edge/key, not the bytes of whatever
/// part happens to store it. Both parts really do change bytes here, so
/// both need their own touch as well — omitting either one leaves a
/// genuine unexplained delta at the container layer, which is exactly the
/// zero-silent-loss failure IO-A4 step 6 exists to catch. The pair is not
/// redundancy: the structural record says *what edge/key changed*, the
/// touch says *whose bytes moved*.
///
/// Every value in records 1-6 is minted during this call from the input
/// package's own current state (`mint_next_slide_number`, `max_sldid`,
/// `max_numeric_rid`) — none of them is knowable from the arguments, which
/// are only `pptx_bytes`.
///
/// # Errors
/// Identical to [`add_slide_and_reserialize`]'s own — this is that
/// function's body.
pub fn add_slide_and_reserialize_recording(
    pptx_bytes: &[u8],
) -> Result<(Vec<u8>, String, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;

    // ---- 1. New part-name allocation.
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
    // IO-REQ-22 records 1-2 (this function's own doc comment): the two
    // freshly minted part names, recorded here rather than at the end so
    // the declaration is built from each fact at the point this function
    // decides it. Both are written in OPC part-name lookup form
    // (leading `/`), the form `MemberEntry::part_name` produces and
    // therefore the only form `xenon_opc::package_loss` can match against
    // -- NOT the bare ZIP member name these two locals otherwise carry.
    let new_slide_rels_part = format!("/{new_slide_rels_member}");
    changeset.record_part_added(new_slide_part.clone())?;
    changeset.record_part_added(new_slide_rels_part)?;

    // ---- 2. presentation.xml: locate p:sldIdLst, mint the new p:sldId,
    // resolve this file's own namespace-prefix convention.
    let pres_entry = find_part_entry(&inventory, "/ppt/presentation.xml").ok_or_else(|| {
        EditError::PartNotFound {
            name: "/ppt/presentation.xml".to_string(),
        }
    })?;
    let pres_member = read_member_bytes(pptx_bytes, pres_entry, &opc_limits)?;
    let pres_tree = RawTree::parse(&pres_member.bytes, &xml_limits)?;
    let sldidlst_node = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldIdLst")
        .ok_or_else(|| EditError::PresentationHasNoSldIdLst {
        part_name: "/ppt/presentation.xml".to_string(),
    })?;
    let new_sldid = max_sldid(&pres_tree, sldidlst_node).map_or(256, |m| m.saturating_add(1));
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
    // IO-REQ-22 record 3: the one node under presentation.xml that gains a
    // child, named with the `p:sldId@id` value actually minted above.
    changeset.record_touch(
        "/ppt/presentation.xml",
        Some(format!("sldIdLst/sldId({new_sldid})")),
    )?;

    // ---- 3. presentation.xml.rels: mint the new rId (this part's own
    // independent id space).
    let pres_rels_entry = find_part_entry(&inventory, "/ppt/_rels/presentation.xml.rels")
        .ok_or_else(|| EditError::PartNotFound {
            name: "/ppt/_rels/presentation.xml.rels".to_string(),
        })?;
    let pres_rels_member = read_member_bytes(pptx_bytes, pres_rels_entry, &opc_limits)?;
    let pres_rels_tree = RawTree::parse(&pres_rels_member.bytes, &xml_limits)?;
    let mut diags = Vec::new();
    let pres_rels_rows =
        rels::parse_rels_tree(&pres_rels_tree, "/ppt/presentation.xml", &mut diags);
    let new_pres_rid = max_numeric_rid(&pres_rels_rows).map_or(1, |m| m.saturating_add(1));
    let new_pres_rid_str = format!("rId{new_pres_rid}");
    // IO-REQ-22 records 4-5: the semantic edge (which `r:id` appeared, on
    // which part's rel set) AND the byte-level touch on the `.rels` part
    // that stores it -- see this function's own doc comment for why a
    // `RelAdded` alone cannot explain that part's content delta.
    changeset.record_rel_added(
        "/ppt/_rels/presentation.xml.rels",
        new_pres_rid_str.as_str(),
    )?;
    changeset.record_touch(
        "/ppt/_rels/presentation.xml.rels",
        Some(format!("Relationships/Relationship({new_pres_rid_str})")),
    )?;

    // ---- 4. [Content_Types].xml.
    let ct_entry = find_part_entry(&inventory, "/[Content_Types].xml").ok_or_else(|| {
        EditError::PartNotFound {
            name: "/[Content_Types].xml".to_string(),
        }
    })?;
    let ct_member = read_member_bytes(pptx_bytes, ct_entry, &opc_limits)?;
    let ct_tree = RawTree::parse(&ct_member.bytes, &xml_limits)?;
    // IO-REQ-22 records 6-7: the content-type key that changed, and the
    // touch on the part that stores it (same pairing reasoning as records
    // 4-5 above).
    changeset.record_content_type_changed(new_slide_part.as_str())?;
    changeset.record_touch(
        "/[Content_Types].xml",
        Some(format!("Types/Override({new_slide_part})")),
    )?;

    // ---- 5. Reuse slide 1's own slideLayout relationship verbatim (v1
    // boundary: always slide 1, which [`layout_donor`] names).
    let (donor, donor_rels) = layout_donor(&inventory, &pres_tree, sldidlst_node, &pres_rels_tree);
    let slide1_rels_entry = find_part_entry(&inventory, &donor_rels)
        .ok_or(EditError::PartNotFound { name: donor_rels })?;
    let slide1_rels_member = read_member_bytes(pptx_bytes, slide1_rels_entry, &opc_limits)?;
    let slide1_rels_tree = RawTree::parse(&slide1_rels_member.bytes, &xml_limits)?;
    let slide1_rels_rows = rels::parse_rels_tree(&slide1_rels_tree, &donor, &mut diags);
    let layout_rel = slide1_rels_rows
        .iter()
        .find(|r| r.type_uri.rsplit('/').next() == Some("slideLayout"))
        .ok_or(EditError::Slide1HasNoLayoutRelationship)?;

    // ---- 6. Build every new/changed part's bytes.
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
    // "\n    " (4-space indent): cosmetic only, matching p:sldIdLst's own
    // real one-p:sldId-per-line indent depth in every corpus/00_smoke
    // fixture (one level deeper than presentation.xml.rels'/
    // [Content_Types].xml's own 2-space rows, since p:sldIdLst itself
    // already sits one level inside p:presentation) -- see
    // rels::append_relationship's own doc comment for why this is purely
    // cosmetic, never required for well-formedness.
    let sldid_elem =
        format!("\n    <{sldid_tag} id=\"{new_sldid}\" {rid_attr}=\"{new_pres_rid_str}\"/>");
    let new_pres_xml = append_last_child(&pres_tree, sldidlst_node, sldid_elem.as_bytes());

    let new_pres_rels_xml = rels::append_relationship(
        &pres_rels_tree,
        &new_pres_rid_str,
        rels::SLIDE_RELATIONSHIP_TYPE,
        &format!("slides/slide{slide_num}.xml"),
    );

    let new_ct_xml = content_types::append_override(&ct_tree, &new_slide_part, SLIDE_CONTENT_TYPE);

    let new_slide_rels_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n  \
         <Relationship Id=\"rId1\" Type=\"{}\" Target=\"{}\"/>\n\
         </Relationships>\n",
        layout_rel.type_uri, layout_rel.target_raw
    );

    // ---- 7. Reassemble.
    let final_bytes = reassemble_with_new_slide(
        pptx_bytes,
        &inventory,
        &opc_limits,
        [
            ("/ppt/presentation.xml", new_pres_xml.as_slice()),
            (
                "/ppt/_rels/presentation.xml.rels",
                new_pres_rels_xml.as_slice(),
            ),
            ("/[Content_Types].xml", new_ct_xml.as_slice()),
        ],
        [
            (
                new_slide_rels_member.as_str(),
                new_slide_rels_xml.as_bytes(),
            ),
            (new_slide_member.as_str(), NEW_SLIDE_BOOTSTRAP_XML),
        ],
    )?;

    Ok((final_bytes, new_slide_part, changeset))
}

/// The slide a new slide takes its layout from, and that slide's `.rels`
/// part: `/ppt/slides/slide1.xml`, as it always has been, wherever the
/// package has that part.
///
/// **A package without one used to be refused.** Slide parts are named
/// independently of presentation order and a number is never minted
/// twice ([`mint_next_slide_number`]), so a deck whose `slide1.xml` was
/// deleted has none for good -- and from then on could not be given a
/// slide at all. Such a deck now gives the layout of its first slide in
/// presentation order: the slide anyone looking at it calls "slide 1".
/// Every package that was accepted before is answered exactly as before.
///
/// Where the first slide cannot be resolved either, the names returned
/// are still `slide1.xml`'s, so the refusal that follows reads as it
/// always did.
fn layout_donor(
    inventory: &PartInventory,
    pres_tree: &RawTree,
    sldidlst_node: usize,
    pres_rels_tree: &RawTree,
) -> (String, String) {
    const SLIDE_1: &str = "/ppt/slides/slide1.xml";
    const SLIDE_1_RELS: &str = "/ppt/slides/_rels/slide1.xml.rels";
    let first = || {
        let slides = slide_entries(pres_tree, sldidlst_node, pres_rels_tree).ok()?;
        slides.into_iter().next().map(|slide| slide.part_name)
    };
    match first() {
        Some(slide) if find_part_entry(inventory, SLIDE_1_RELS).is_none() => {
            let rels = slide_rels_part_name(&slide);
            (slide, rels)
        }
        _ => (SLIDE_1.to_string(), SLIDE_1_RELS.to_string()),
    }
}

/// The next unused `/ppt/slides/slideN.xml` part-name number: `max(N) + 1`
/// among every CURRENTLY-INVENTORIED `ppt/slides/slideN.xml` member (never
/// `count + 1` -- a deck could have gaps from a prior delete-slide
/// operation once one exists, the exact same "gaps are real, count+1 would
/// risk colliding with a surviving higher id" reasoning
/// [`mint_next_cnvpr_id`](super::shape_lifecycle::mint_next_cnvpr_id)'s own doc comment already gives for shape ids,
/// applied here to slide PART NAMES instead). Scans `inventory` directly
/// (ZIP member names via [`MemberEntry::part_name`]), not `p:sldIdLst` --
/// a deliberately different scan from [`max_sldid`]'s own: a slide part
/// can exist in the package without (yet) being linked into `p:sldIdLst`
/// at all (this function's own output, on every call PRIOR to this one's
/// own caller reassembling the package, is proof of that), so the two
/// numbering spaces (slide PART names vs. `p:sldId@id` VALUES) are
/// independent and must be scanned independently -- conflating them could
/// silently skip a legitimate part-name slot or collide with an orphaned
/// one. Returns `1` when no `ppt/slides/slideN.xml` member exists at all
/// (a package with zero slide parts -- degenerate, but handled rather than
/// panicking, REL-REQ-5).
pub(super) fn mint_next_slide_number(inventory: &PartInventory) -> u32 {
    let mut max: Option<u32> = None;
    for member in &inventory.members {
        let Some(name) = member.part_name() else {
            continue;
        };
        let Some(rest) = name.strip_prefix("/ppt/slides/slide") else {
            continue;
        };
        let Some(digits) = rest.strip_suffix(".xml") else {
            continue;
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(n) = digits.parse::<u32>() {
            max = Some(max.map_or(n, |m| m.max(n)));
        }
    }
    max.map_or(1, |m| m.saturating_add(1))
}

/// Part lookup by lookup-form name against `inventory` -- the same
/// `.find(|m| m.part_name().as_deref() == Some(name))` pattern every
/// other entry point in this module already inlines once each; factored
/// out here since [`add_slide_and_reserialize`] alone needs it four times
/// (`presentation.xml`, its own `.rels`, `[Content_Types].xml`, and
/// `slide1.xml.rels`) -- the same "factor out once >= 2 call sites need
/// the identical lookup" precedent [`reassemble_with_edited_part`](super::package::reassemble_with_edited_part)'s own
/// doc comment already states for itself.
pub(super) fn find_part_entry<'a>(
    inventory: &'a PartInventory,
    name: &str,
) -> Option<&'a MemberEntry> {
    inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(name))
}

/// Find the first direct child of `parent` whose local name (bytes after
/// the last `:` in its own tag name, prefix stripped) equals `local` --
/// used to locate `p:sldIdLst` among `presentation.xml`'s own root
/// children. Matched by LOCAL NAME only, the same simple, deliberately
/// non-namespace-resolving match `xenon_model::rels`/
/// `xenon_model::content_types`'s own `local_name` helpers already use for
/// OPC/presentation-level infrastructure elements -- **not**
/// `xenon_model::lift`'s own heavier `NsIndex`/`Family` true-namespace
/// resolution. Reasonable here for the same reason it already is in those
/// two modules: a real-world `p:presentation` element declares exactly one
/// namespace alias for the presentationml namespace and uses it
/// consistently throughout the one part, so a colon-stripped local-name
/// match is unambiguous in practice, and this function only ever needs to
/// locate ONE specific, well-known element, not resolve arbitrary
/// DrawingML content the way `xenon_model::lift` genuinely must.
pub(super) fn find_child_by_local_name(
    tree: &RawTree,
    parent: usize,
    local: &[u8],
) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(parent).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_name(name) == local)
    })
}

/// Element-local name: bytes after the last `:` (prefix stripped) --
/// independently duplicated from `xenon_model::rels`/
/// `xenon_model::content_types`'s own identical private helpers (a third
/// copy, not a shared one -- the same "small fixed helper, independently
/// duplicated per module" posture `xenon_model::emit::underline_kind_str`'s
/// own doc comment already takes elsewhere in this crate).
pub(super) fn local_name(name: &[u8]) -> &[u8] {
    match name.iter().rposition(|&b| b == b':') {
        Some(colon) => name.get(colon + 1..).unwrap_or(b""),
        None => name,
    }
}

/// Highest existing `p:sldId@id` numeric value among `sldidlst_node`'s own
/// `p:sldId` children, or `None` when it has none (either genuinely empty,
/// or every child's own `id` is absent/unparseable) -- this primitive's
/// own minimal, single-purpose scan. Deliberately NOT
/// `crate::lift::lift_presentation`, which mines the WHOLE presentation
/// part (slide size, master ids, notes-master id, the full `r:id`
/// namespace-family resolution) -- none of which this primitive needs,
/// and mining it would still leave this function needing its own separate
/// walk anyway, since [`crate::tree::LiftedPresentation`] does not expose
/// `p:sldIdLst`'s own node index at all (`p:sldId@id` is a bare,
/// unprefixed attribute -- always literally named `id`, no namespace
/// alias ever renames it -- so no namespace-family resolution is needed
/// to read it correctly, unlike `r:id`, see [`root_ns_prefix`]'s own doc
/// comment for where that same file's `r:id` convention IS resolved
/// properly).
pub(super) fn max_sldid(tree: &RawTree, sldidlst_node: usize) -> Option<u32> {
    let RawKind::Element { children, .. } = &tree.node(sldidlst_node).kind else {
        return None;
    };
    let mut max: Option<u32> = None;
    for &child in children {
        let RawKind::Element { name, attrs, .. } = &tree.node(child).kind else {
            continue;
        };
        if local_name(name) != b"sldId" {
            continue;
        }
        let Some(id) = attrs
            .iter()
            .find(|a| a.name == b"id")
            .and_then(|a| core::str::from_utf8(&a.value_raw).ok())
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        max = Some(max.map_or(id, |m| m.max(id)));
    }
    max
}

/// The prefix a `xmlns`/`xmlns:*` declaration on `tree`'s own ROOT element
/// binds to one of `candidates` (always [`NS_PML`]/[`NS_REL`]'s own
/// `[Transitional, Strict]` pair at the one real call site) -- `Some("")`
/// for the unprefixed DEFAULT namespace (`xmlns="…"`, no colon at all),
/// `Some(prefix)` for a `xmlns:prefix="…"` declaration, `None` when
/// neither spelling is declared on the root at all. Used instead of
/// hardcoding `"p"`/`"r"` so [`add_slide_and_reserialize`]'s own freshly
/// authored `p:sldId`/`r:id` stay consistent with whatever alias THIS
/// file actually chose -- see [`EditError::PresentationMissingNamespaceDeclaration`]'s
/// own doc comment for why an absent declaration is a hard error rather
/// than a guessed fallback (REL-REQ-5: never fabricate a substitute).
pub(super) fn root_ns_prefix(tree: &RawTree, candidates: &[&[u8]]) -> Option<String> {
    tree.root_ns_decls().into_iter().find_map(|a| {
        if !candidates.contains(&a.value_raw.as_slice()) {
            return None;
        }
        if a.name == b"xmlns" {
            return Some(String::new());
        }
        let prefix = a.name.strip_prefix(b"xmlns:")?;
        core::str::from_utf8(prefix).ok().map(str::to_string)
    })
}

/// Highest existing numeric suffix among `rows`' own `Relationship@Id`
/// values matching the canonical `"rId" + digits` convention (ECMA-376's
/// own real-world observed convention -- every writer this engine has
/// ever seen, PowerPoint/LibreOffice/python-pptx alike, uses exactly this
/// shape), or `None` when no row matches it at all. An id NOT matching
/// this convention (a custom non-numeric relationship id, legal per OPC's
/// own `ST_RelationshipId` -- any `xsd:ID` token -- but never actually
/// observed in this engine's own corpus) is simply ignored when computing
/// the floor, the same tolerant "best-effort against a real-world
/// convention, not the full legal grammar" posture this crate's read side
/// already takes in several places (e.g. [`parse_rgb_hex`](super::background::parse_rgb_hex)'s own six-hex-
/// digit acceptance, narrower than every legal CSS color spelling).
pub(super) fn max_numeric_rid(rows: &[rels::RawRel]) -> Option<u32> {
    rows.iter()
        .filter_map(|r| r.id.strip_prefix("rId"))
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|s| s.parse::<u32>().ok())
        .max()
}

/// Splice `insert_bytes` in as a new LAST child of the element at
/// `elem_node`, operating directly on `tree`'s own original whole-document
/// byte buffer at a single insertion offset rather than reconstructing the
/// document level by level -- the identical technique (and identical
/// reasoning) as `crate::content_types`/`crate::rels`'s own private
/// copies of this same function (independently duplicated a third time
/// here rather than newly shared across modules -- see either of their
/// own doc comments for the full explanation); correct here for the exact
/// same reason: `p:sldIdLst` has no lifted/typed model in this crate, so a
/// plain "one new child appended at the end" edit has nothing to merge or
/// re-anchor.
pub(super) fn append_last_child(tree: &RawTree, elem_node: usize, insert_bytes: &[u8]) -> Vec<u8> {
    let src = tree.src();
    let RawKind::Element {
        start_tag,
        end_tag,
        empty_form,
        name,
        ..
    } = &tree.node(elem_node).kind
    else {
        // Unreachable on any node index this function is ever handed (its
        // one caller always passes a node index resolved by
        // `find_child_by_local_name`, which only ever returns element
        // indices) -- total rather than panicking (REL-REQ-5).
        return src.to_vec();
    };
    if *empty_form {
        let tag_bytes = tree.bytes(*start_tag);
        let close_at = start_tag.start + tag_bytes.len().saturating_sub(2);
        let mut out = Vec::with_capacity(src.len() + insert_bytes.len() + name.len() + 3);
        out.extend_from_slice(&src[..close_at]);
        out.push(b'>');
        out.extend_from_slice(insert_bytes);
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
        out.extend_from_slice(&src[start_tag.start + tag_bytes.len()..]);
        out
    } else {
        let end = end_tag.unwrap_or(*start_tag);
        // Trim trailing whitespace-only bytes off the "before" slice
        // (e.g. the "\n  " every real fixture authors right before its
        // own closing tag) and let them follow `insert_bytes` instead of
        // precede it -- purely a relocation of already-present bytes
        // (nothing fabricated, nothing dropped), but it means
        // `insert_bytes`' own leading `"\n    "` (see
        // `add_slide_and_reserialize`'s own `sldid_elem` comment) lands
        // directly after the PREVIOUS `p:sldId`'s own closing `/>` rather
        // than after an orphaned blank line, so the appended row reads as
        // a normally-indented line, and the ORIGINAL pre-closing-tag
        // whitespace still ends up exactly where it always was:
        // immediately before the closing tag.
        let trimmed_end = {
            let mut i = end.start;
            while i > start_tag.end && src[i - 1].is_ascii_whitespace() {
                i -= 1;
            }
            i
        };
        let mut out = Vec::with_capacity(src.len() + insert_bytes.len());
        out.extend_from_slice(&src[..trimmed_end]);
        out.extend_from_slice(insert_bytes);
        out.extend_from_slice(&src[trimmed_end..]);
        out
    }
}

/// Reassemble a whole `.pptx` ZIP for [`add_slide_and_reserialize`]: THREE
/// existing parts rewritten (`replaced`, each a `(part name, new bytes)`
/// pair), TWO brand-new parts appended (`appended`, each a `(ZIP member
/// name -- no leading slash, new bytes)` pair, in document order per
/// `xenon_opc::writer`'s own pinned member-order rule -- this function's
/// own chosen order, the new slide's own `.rels` BEFORE the slide part
/// itself, matches every existing part/`.rels` pair's own relative member
/// order in every real `corpus/00_smoke` fixture (re-checked directly via
/// `unzip -l` against all four checked-in fixtures while fixing this
/// comment: every single one, slides/layouts/masters alike, stores the
/// `_rels/*.rels` entry immediately before the part it describes, never
/// the reverse -- an earlier revision of this comment asserted the
/// opposite order from an unverified assumption rather than a real check;
/// this function's own `appended` argument order was corrected to match
/// once the real fixtures were actually inspected). Purely cosmetic
/// either way -- ZIP member physical order carries no OPC semantic
/// weight, parts are located by name via the central directory, never by
/// position (proven by [`add_slide_and_reserialize`]'s own re-parse tests
/// passing regardless of this order) -- but matching real authoring
/// convention is free and closer to what a real PowerPoint save produces.
/// Every other existing part is raw-copied at the ZIP-member level, byte
/// for byte -- the multi-part sibling of [`reassemble_with_edited_part`](super::package::reassemble_with_edited_part)'s
/// own single-part contract (see this module's own top-of-file doc
/// comment for exactly how the two differ).
fn reassemble_with_new_slide(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    replaced: [(&str, &[u8]); 3],
    appended: [(&str, &[u8]); 2],
) -> Result<Vec<u8>, EditError> {
    let mut members = Vec::with_capacity(inventory.members.len() + appended.len());
    for entry in &inventory.members {
        let entry_name = entry.part_name();
        let new_bytes = entry_name
            .as_deref()
            .and_then(|n| replaced.iter().find(|pair| pair.0 == n).map(|pair| pair.1));
        if let Some(new_bytes) = new_bytes {
            members.push(compress_member(entry.name_raw.clone(), new_bytes));
        } else {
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
    for pair in appended {
        members.push(compress_member(pair.0.as_bytes().to_vec(), pair.1));
    }
    Ok(write_zip(&members)?)
}
