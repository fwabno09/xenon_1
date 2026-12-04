//! Adding a slide of a chosen kind: one that arrives with its boxes.
//!
//! [`add_slide_and_reserialize`](super::slide_add::add_slide_and_reserialize)
//! adds an empty slide on slide 1's layout. This is the other way to add
//! one: the caller names a KIND of slide ([`SlideLayoutKind`]), the deck's
//! own layout of that kind is found -- or built, when the deck has none --
//! and the new slide is given that layout's placeholders, empty.
//!
//! An empty placeholder says only what it is (`p:ph`): where it stands,
//! and how its text will look, come from the layout, its master and the
//! theme at the moment the slide is drawn. So the boxes line up with every
//! other slide of the kind, and follow the theme when it changes. A
//! renderer draws nothing for an empty placeholder; an editor shows its
//! "click to add" prompt over it.

use super::error::EditError;
use super::layout_kind::{
    find_layout, masters_of, FoundLayout, LayoutPlaceholder, MasterLayouts, PlaceholderRole,
    SlideLayoutKind,
};
use super::layout_new::{
    build_layout, highest_listed_id, layout_rels_xml, master_facts, master_with_layout, ph_xml,
    MasterFacts, FIRST_LAYOUT_ID, LAYOUT_CONTENT_TYPE, LAYOUT_REL_TYPE,
};
use super::notes::{
    mint_next_part_number, new_rels_xml, read_part_opt, rel_of_type, relative_target, rels_rows_of,
    PML_PART_NS,
};
use super::slide_add::{
    append_last_child, find_child_by_local_name, find_part_entry, max_numeric_rid, max_sldid,
    mint_next_slide_number, root_ns_prefix, SLIDE_CONTENT_TYPE,
};
use super::slide_lifecycle::{read_presentation_parts, reassemble_parts, slide_entries};
use super::title::rels_part_name;
use super::transition::attr_by_local;
use crate::lift::{NS_PML, NS_REL};
use crate::{content_types, rels};
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, OpcLimits, PartInventory};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

const PRES_PART: &str = "/ppt/presentation.xml";
const PRES_RELS_PART: &str = "/ppt/_rels/presentation.xml.rels";
const CT_PART: &str = "/[Content_Types].xml";

/// The package as one primitive call sees it, and what the call has
/// decided to write so far.
struct Draft<'a> {
    pptx: &'a [u8],
    inventory: PartInventory,
    limits: OpcLimits,
    /// Existing parts with new bytes, by part name.
    replaced: Vec<(String, Vec<u8>)>,
    /// New parts, by ZIP member name (no leading slash).
    appended: Vec<(String, Vec<u8>)>,
    /// `[Content_Types].xml` as it stands after the overrides added so far.
    content_types: Vec<u8>,
    changes: ChangeSet,
}

impl Draft<'_> {
    fn read(&self, part: &str) -> Result<Vec<u8>, EditError> {
        read_part_opt(self.pptx, &self.inventory, &self.limits, part)?.ok_or_else(|| {
            EditError::PartNotFound {
                name: part.to_string(),
            }
        })
    }

    fn rows(&self, part: &str) -> Result<Vec<rels::RawRel>, EditError> {
        rels_rows_of(self.pptx, &self.inventory, &self.limits, part)
    }

    /// A new part and its content-type override, declared.
    fn add_part(
        &mut self,
        part: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<(), EditError> {
        let member = part.trim_start_matches('/').to_string();
        if self.inventory.contains_member(&member) {
            return Err(EditError::NewPartNameCollision {
                name: part.to_string(),
            });
        }
        let tree = RawTree::parse(&self.content_types, &XmlLimits::default())?;
        self.content_types = content_types::append_override(&tree, part, content_type);
        self.appended.push((member, bytes));
        self.changes.record_part_added(part)?;
        self.changes.record_content_type_changed(part)?;
        self.changes
            .record_touch(CT_PART, Some(format!("Types/Override({part})")))?;
        Ok(())
    }

    /// A new part's own rels part, declared.
    fn add_rels(&mut self, part: &str, bytes: Vec<u8>) -> Result<(), EditError> {
        let rels_part = rels_part_name(part);
        self.appended
            .push((rels_part.trim_start_matches('/').to_string(), bytes));
        self.changes.record_part_added(rels_part)?;
        Ok(())
    }

    /// One more relationship on an existing part; returns its new id.
    fn add_relationship(
        &mut self,
        source: &str,
        type_uri: &str,
        target_part: &str,
    ) -> Result<String, EditError> {
        let rels_part = rels_part_name(source);
        let rows = self.rows(source)?;
        let rid = format!(
            "rId{}",
            max_numeric_rid(&rows).map_or(1, |m| m.saturating_add(1))
        );
        let target = relative_target(source, target_part);
        if find_part_entry(&self.inventory, &rels_part).is_some() {
            let tree = RawTree::parse(&self.read(&rels_part)?, &XmlLimits::default())?;
            let bytes = rels::append_relationship(&tree, &rid, type_uri, &target);
            self.replaced.push((rels_part.clone(), bytes));
            self.changes.record_touch(
                rels_part.clone(),
                Some(format!("Relationships/Relationship({rid})")),
            )?;
        } else {
            let bytes = new_rels_xml(&[(rid.as_str(), type_uri, target.as_str())]);
            self.appended
                .push((rels_part.trim_start_matches('/').to_string(), bytes));
            self.changes.record_part_added(rels_part.clone())?;
        }
        self.changes.record_rel_added(rels_part, rid.clone())?;
        Ok(rid)
    }

    fn finish(mut self) -> Result<(Vec<u8>, ChangeSet), EditError> {
        self.replaced
            .push((CT_PART.to_string(), std::mem::take(&mut self.content_types)));
        let replaced: Vec<(&str, &[u8])> = self
            .replaced
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let appended: Vec<(&str, &[u8])> = self
            .appended
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let bytes = reassemble_parts(
            self.pptx,
            &self.inventory,
            &self.limits,
            &replaced,
            &appended,
            &[],
        )?;
        Ok((bytes, self.changes))
    }
}

/// The page size `presentation.xml` states, in EMU; ECMA's own default
/// (a 4:3 page, 10 in by 7.5 in) where it states none.
fn page_size(pres_tree: &RawTree) -> (i64, i64) {
    let size = find_child_by_local_name(pres_tree, pres_tree.root_index(), b"sldSz");
    let get = |name: &[u8]| {
        size.and_then(|n| attr_by_local(pres_tree, n, name))
            .and_then(|v| v.trim().parse::<i64>().ok())
            .filter(|v| *v > 0)
    };
    (
        get(b"cx").unwrap_or(9_144_000),
        get(b"cy").unwrap_or(6_858_000),
    )
}

/// The master the slide at `slide_part` is built on, through its layout.
fn master_of_slide(draft: &Draft<'_>, slide_part: &str) -> Result<Option<String>, EditError> {
    let Some((_, layout)) = rel_of_type(&draft.rows(slide_part)?, slide_part, "/slideLayout")
    else {
        return Ok(None);
    };
    Ok(rel_of_type(&draft.rows(&layout)?, &layout, "/slideMaster").map(|(_, master)| master))
}

/// The masters a layout for the new slide may be looked for on, out of
/// `masters` (the new slide's own first).
///
/// A slide belongs to a design -- a master -- and one added beside it
/// should be of the same design: so only that master's layouts are looked
/// at, and a kind it lacks is built there rather than borrowed from a
/// different design. The exception is a master with no title and body of
/// its own: it gives a layout nothing to take after, so the deck's other
/// masters are looked at as well.
fn masters_to_search<'m>(
    draft: &Draft<'_>,
    masters: &'m [MasterLayouts],
) -> Result<&'m [MasterLayouts], EditError> {
    let Some(own) = masters.first() else {
        return Ok(masters);
    };
    let tree = RawTree::parse(&draft.read(&own.master)?, &XmlLimits::default())?;
    if master_facts(&tree).has_title_and_body() {
        Ok(masters.get(..1).unwrap_or(masters))
    } else {
        Ok(masters)
    }
}

/// Build the layout for `kind` and put it in the draft: the layout part
/// and its rels, the master's list entry and relationship, the override.
///
/// It goes on the first master (in the order given) that has a title and
/// a body placeholder for its boxes to take after, or on the first master
/// when none has. Its id is one past every master's and layout's in the
/// deck: the two kinds share one id space.
fn create_layout(
    draft: &mut Draft<'_>,
    masters: &[MasterLayouts],
    pres_tree: &RawTree,
    kind: SlideLayoutKind,
) -> Result<FoundLayout, EditError> {
    let xml_limits = XmlLimits::default();
    let master_list =
        find_child_by_local_name(pres_tree, pres_tree.root_index(), b"sldMasterIdLst");
    let mut top_id = highest_listed_id(pres_tree, master_list).unwrap_or(0);
    let mut chosen: Option<(usize, MasterFacts)> = None;
    let mut trees = Vec::with_capacity(masters.len());
    for (i, master) in masters.iter().enumerate() {
        let tree = RawTree::parse(&draft.read(&master.master)?, &xml_limits)?;
        let list = find_child_by_local_name(&tree, tree.root_index(), b"sldLayoutIdLst");
        top_id = top_id.max(highest_listed_id(&tree, list).unwrap_or(0));
        let facts = master_facts(&tree);
        let better = match chosen {
            None => true,
            Some((_, held)) => !held.has_title_and_body() && facts.has_title_and_body(),
        };
        if better {
            chosen = Some((i, facts));
        }
        trees.push(tree);
    }
    let (Some((at, facts)), Some(first)) = (chosen, masters.first()) else {
        return Err(EditError::PartNotFound {
            name: "/ppt/slideMasters/slideMaster1.xml".to_string(),
        });
    };
    let master = masters
        .get(at)
        .map_or(first.master.as_str(), |m| m.master.as_str());
    let master_tree = trees.get(at).ok_or_else(|| EditError::Internal {
        detail: "the chosen master was not read".to_string(),
    })?;

    let number = mint_next_part_number(&draft.inventory, "/ppt/slideLayouts/slideLayout");
    let layout_part = format!("/ppt/slideLayouts/slideLayout{number}.xml");
    let built = build_layout(kind, facts, page_size(pres_tree));
    draft.add_part(&layout_part, built.xml, LAYOUT_CONTENT_TYPE)?;
    draft.add_rels(&layout_part, layout_rels_xml(&layout_part, master))?;

    let rid = draft.add_relationship(master, LAYOUT_REL_TYPE, &layout_part)?;
    let id = top_id.max(FIRST_LAYOUT_ID).saturating_add(1);
    let missing = || EditError::PartMissingNamespaceDeclaration {
        part_name: master.to_string(),
    };
    let p = root_ns_prefix(master_tree, NS_PML).ok_or_else(missing)?;
    let r = root_ns_prefix(master_tree, NS_REL);
    let new_master =
        master_with_layout(master_tree, &p, r.as_deref(), id, &rid).ok_or_else(missing)?;
    draft.replaced.push((master.to_string(), new_master));
    draft
        .changes
        .record_touch(master, Some(format!("sldLayoutIdLst/sldLayoutId({id})")))?;

    Ok(FoundLayout {
        part: layout_part,
        placeholders: built.placeholders,
    })
}

/// What a slide's placeholder of each role is named, PowerPoint's way.
fn placeholder_name(role: PlaceholderRole) -> &'static str {
    match role {
        PlaceholderRole::Title | PlaceholderRole::CentredTitle => "Title",
        PlaceholderRole::Subtitle => "Subtitle",
        PlaceholderRole::Picture => "Picture Placeholder",
        PlaceholderRole::Text => "Text Placeholder",
        PlaceholderRole::Footer | PlaceholderRole::Other => "Placeholder",
    }
}

/// A slide carrying `placeholders`, each one empty: it says what it is,
/// and takes its place and its look from the layout.
///
/// The date, footer and slide number are left on the layout, as
/// PowerPoint leaves them unless it is asked to show them.
fn slide_xml(placeholders: &[LayoutPlaceholder]) -> Vec<u8> {
    let mut shapes = String::new();
    let mut id = 1u32;
    for ph in placeholders {
        let role = ph.role();
        if role == PlaceholderRole::Footer {
            continue;
        }
        id += 1;
        shapes.push_str(&format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{} {}\"/><p:cNvSpPr>\
             <a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr>{}</p:nvPr></p:nvSpPr><p:spPr/>\
             <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p>\
             </p:txBody></p:sp>",
            placeholder_name(role),
            id - 1,
            ph_xml(ph),
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<p:sld {PML_PART_NS}>\
         <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/>\
         </p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/>\
         <a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{shapes}\
         </p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"
    )
    .into_bytes()
}

/// The layout for a new slide of `kind` beside the slide whose part is
/// `beside` (none in a deck with no slides): one of the deck's own, or one
/// built for it.
fn layout_for(
    draft: &mut Draft<'_>,
    pres_tree: &RawTree,
    pres_rows: &[rels::RawRel],
    beside: Option<&str>,
    kind: SlideLayoutKind,
) -> Result<FoundLayout, EditError> {
    // The deck's masters, the one the new slide should match first.
    let mut masters = masters_of(
        draft.pptx,
        &draft.inventory,
        &draft.limits,
        pres_tree,
        pres_rows,
    )?;
    let own_master = match beside {
        Some(slide) => master_of_slide(draft, slide)?,
        None => None,
    };
    if let Some(at) = masters
        .iter()
        .position(|m| Some(&m.master) == own_master.as_ref())
    {
        masters[..=at].rotate_right(1);
    }
    let searched = masters_to_search(draft, &masters)?;
    match find_layout(draft.pptx, &draft.inventory, &draft.limits, searched, kind)? {
        Some(layout) => Ok(layout),
        None => create_layout(draft, &masters, pres_tree, kind),
    }
}

/// `presentation.xml` and its rels as the call read them: what the deck
/// lists, and where its slide list is.
struct Listing<'t> {
    pres: &'t RawTree,
    rels: &'t RawTree,
    rows: &'t [rels::RawRel],
    sldidlst: usize,
}

/// List the new slide at `slide_part` at the end of the deck, through a
/// new relationship of `presentation.xml`; both declared.
fn list_slide(
    draft: &mut Draft<'_>,
    listing: &Listing<'_>,
    slide_part: &str,
) -> Result<(), EditError> {
    let no_prefix = || EditError::PresentationMissingNamespaceDeclaration {
        part_name: PRES_PART.to_string(),
    };
    let rid = format!(
        "rId{}",
        max_numeric_rid(listing.rows).map_or(1, |m| m.saturating_add(1))
    );
    let sld_id = max_sldid(listing.pres, listing.sldidlst).map_or(256, |m| m.saturating_add(1));
    let p = root_ns_prefix(listing.pres, NS_PML).ok_or_else(no_prefix)?;
    let r = root_ns_prefix(listing.pres, NS_REL).ok_or_else(no_prefix)?;
    let qualified = |prefix: &str, name: &str| {
        if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}:{name}")
        }
    };
    let entry = format!(
        "<{} id=\"{sld_id}\" {}=\"{rid}\"/>",
        qualified(&p, "sldId"),
        qualified(&r, "id"),
    );
    draft.replaced.push((
        PRES_PART.to_string(),
        append_last_child(listing.pres, listing.sldidlst, entry.as_bytes()),
    ));
    draft.replaced.push((
        PRES_RELS_PART.to_string(),
        rels::append_relationship(
            listing.rels,
            &rid,
            rels::SLIDE_RELATIONSHIP_TYPE,
            &relative_target(PRES_PART, slide_part),
        ),
    ));
    draft
        .changes
        .record_touch(PRES_PART, Some(format!("sldIdLst/sldId({sld_id})")))?;
    draft
        .changes
        .record_rel_added(PRES_RELS_PART, rid.clone())?;
    draft.changes.record_touch(
        PRES_RELS_PART,
        Some(format!("Relationships/Relationship({rid})")),
    )?;
    Ok(())
}

/// **Add a slide of `kind`** at the end of the deck; returns the new
/// package, the new slide's part name, and the declaration of what changed.
///
/// The slide is built on a layout of that kind belonging to the master of
/// the slide at `near` (0-based, presentation order; the last slide when
/// none is named), so the new slide is of the same design as the one it is
/// added beside. A master with no such layout gains one -- see
/// [`layout_new`](super::layout_new) for how it is built -- and keeps it:
/// asking for the same kind again finds it. Only a master with no title
/// and body of its own sends the search on to the deck's other masters.
///
/// The slide carries one empty placeholder for each of the layout's
/// (title, text, picture; never the date, footer or slide number).
///
/// **What is declared.** Always: the slide part and its rels (`PartAdded`),
/// its content type, the new `p:sldId` and the relationship behind it.
/// When a layout had to be built, also: the layout part and its rels, its
/// content type, the master's new relationship and its new
/// `p:sldLayoutId`. Each rewritten part carries a touch as well, for the
/// reason [`add_slide_and_reserialize_recording`](super::slide_add::add_slide_and_reserialize_recording) gives: a structural
/// record names an edge or a key, not the bytes of the part that stores it.
///
/// # Errors
/// [`EditError::SlideIndexOutOfRange`] for a `near` past the last slide;
/// [`EditError::PartNotFound`] for a package missing `presentation.xml`,
/// its rels, the content-type map, a slide master, or a part one of those
/// names; [`EditError::PresentationHasNoSldIdLst`] and
/// [`EditError::PresentationMissingNamespaceDeclaration`] as
/// [`add_slide_and_reserialize`](super::slide_add::add_slide_and_reserialize) gives them;
/// [`EditError::PartMissingNamespaceDeclaration`] for a master a layout
/// cannot be listed on; [`EditError::NewPartNameCollision`] for the
/// believed-unreachable case of a freshly minted name already in use.
pub fn add_layout_slide_and_reserialize_recording(
    pptx_bytes: &[u8],
    kind: SlideLayoutKind,
    near: Option<u32>,
) -> Result<(Vec<u8>, String, ChangeSet), EditError> {
    let limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let inventory = read_inventory(pptx_bytes, &limits)?;
    let parts = read_presentation_parts(pptx_bytes, &inventory, &limits)?;
    let mut draft = Draft {
        pptx: pptx_bytes,
        inventory,
        limits,
        replaced: Vec::new(),
        appended: Vec::new(),
        content_types: parts.ct_bytes,
        changes: ChangeSet::new(),
    };

    let pres_tree = RawTree::parse(&parts.pres_bytes, &xml_limits)?;
    let pres_rels_tree = RawTree::parse(&parts.pres_rels_bytes, &xml_limits)?;
    let no_list = || EditError::PresentationHasNoSldIdLst {
        part_name: PRES_PART.to_string(),
    };
    let sldidlst = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldIdLst")
        .ok_or_else(no_list)?;
    let slides = slide_entries(&pres_tree, sldidlst, &pres_rels_tree)?;
    let count = u32::try_from(slides.len()).unwrap_or(u32::MAX);
    if let Some(index) = near.filter(|n| *n >= count) {
        return Err(EditError::SlideIndexOutOfRange { index, count });
    }
    let beside = match near {
        Some(n) => slides.get(n as usize),
        None => slides.last(),
    };

    let mut diags = Vec::new();
    let pres_rows = rels::parse_rels_tree(&pres_rels_tree, PRES_PART, &mut diags);
    let beside = beside.map(|slide| slide.part_name.as_str());
    let layout = layout_for(&mut draft, &pres_tree, &pres_rows, beside, kind)?;

    // The slide itself, on that layout.
    let number = mint_next_slide_number(&draft.inventory);
    let slide_part = format!("/ppt/slides/slide{number}.xml");
    draft.add_part(
        &slide_part,
        slide_xml(&layout.placeholders),
        SLIDE_CONTENT_TYPE,
    )?;
    let slide_rels = new_rels_xml(&[(
        "rId1",
        LAYOUT_REL_TYPE,
        &relative_target(&slide_part, &layout.part),
    )]);
    draft.add_rels(&slide_part, slide_rels)?;

    let listing = Listing {
        pres: &pres_tree,
        rels: &pres_rels_tree,
        rows: &pres_rows,
        sldidlst,
    };
    list_slide(&mut draft, &listing, &slide_part)?;

    let (bytes, changes) = draft.finish()?;
    Ok((bytes, slide_part, changes))
}
