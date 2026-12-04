//! The speaker-notes edit path.

use super::error::EditError;
use super::locate::{splice_at, splice_node};
use super::package::reassemble_with_edited_part;
use super::run_text::contains_illegal_xml_char;
use super::slide_add::{
    append_last_child, find_child_by_local_name, find_part_entry, local_name, max_numeric_rid,
    root_ns_prefix,
};
use super::slide_lifecycle::{
    insert_after_element, read_presentation_parts, reassemble_parts, slide_entries,
};
use super::title::rels_part_name;
use super::transition::attr_by_local;
use crate::lift::{NS_PML, NS_REL};
use crate::{content_types, rels};
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits, PartInventory};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

const NOTES_SLIDE_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide";

const NOTES_MASTER_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster";

const THEME_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme";

pub(super) const NOTES_SLIDE_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml";

const NOTES_MASTER_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml";

const THEME_CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.theme+xml";

const PRES_PART: &str = "/ppt/presentation.xml";

const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// The three namespaces every part this path creates declares, with the
/// prefixes PowerPoint itself uses.
pub(super) const PML_PART_NS: &str =
    "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
     xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";

/// One part's bytes, or `None` when the package has no such part.
pub(super) fn read_part_opt(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    part_name: &str,
) -> Result<Option<Vec<u8>>, EditError> {
    match find_part_entry(inventory, part_name) {
        Some(entry) => Ok(Some(
            read_member_bytes(pptx_bytes, entry, opc_limits)?.bytes,
        )),
        None => Ok(None),
    }
}

/// The rows of `part_name`'s own rels part, empty when it has none.
pub(super) fn rels_rows_of(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    part_name: &str,
) -> Result<Vec<rels::RawRel>, EditError> {
    let Some(bytes) = read_part_opt(
        pptx_bytes,
        inventory,
        opc_limits,
        &rels_part_name(part_name),
    )?
    else {
        return Ok(Vec::new());
    };
    let tree = RawTree::parse(&bytes, &XmlLimits::default())?;
    let mut diags = Vec::new();
    Ok(rels::parse_rels_tree(&tree, part_name, &mut diags))
}

/// The first internal relationship whose type ends with `type_suffix`, as
/// `(rId, resolved part name)`.
pub(super) fn rel_of_type(
    rows: &[rels::RawRel],
    source: &str,
    type_suffix: &str,
) -> Option<(String, String)> {
    rows.iter()
        .filter(|r| matches!(r.mode, rels::RelMode::Internal) && r.type_uri.ends_with(type_suffix))
        .find_map(|r| rels::resolve_target(source, &r.target_raw).map(|p| (r.id.clone(), p)))
}

/// The next unused number for parts named `{prefix}N.xml`: one past the
/// highest present, never a count -- the same gap-tolerant rule
/// [`mint_next_slide_number`](super::slide_add::mint_next_slide_number) uses for slides.
pub(super) fn mint_next_part_number(inventory: &PartInventory, prefix: &str) -> u32 {
    inventory
        .members
        .iter()
        .filter_map(|m| m.part_name())
        .filter_map(|name| {
            let digits = name.strip_prefix(prefix)?.strip_suffix(".xml")?;
            (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                .then(|| digits.parse::<u32>().ok())
                .flatten()
        })
        .max()
        .map_or(1, |m| m.saturating_add(1))
}

/// A relationship target from one part to another, relative to the
/// source's folder, as every rels part in a PowerPoint file spells it
/// (`../slides/slide3.xml` from a notes slide).
pub(super) fn relative_target(from_part: &str, to_part: &str) -> String {
    let from_dir: Vec<&str> = from_part
        .trim_start_matches('/')
        .rsplit_once('/')
        .map_or_else(Vec::new, |(d, _)| d.split('/').collect());
    let to: Vec<&str> = to_part.trim_start_matches('/').split('/').collect();
    let common = from_dir.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut out: Vec<&str> = vec![".."; from_dir.len() - common];
    out.extend(&to[common..]);
    out.join("/")
}

/// A complete rels part holding exactly `rows` (`(Id, Type, Target)`).
pub(super) fn new_rels_xml(rows: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Relationships xmlns=\"{RELS_NS}\">"
    );
    for (id, ty, target) in rows {
        out.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{}\"/>",
            crate::emit::escape_attr_value(target)
        ));
    }
    out.push_str("</Relationships>");
    out.into_bytes()
}

/// `rels_xml` with one relationship's `Target` replaced, every other byte
/// kept -- how a copied part is re-pointed at its own copy.
pub(super) fn retarget_relationship(
    rels_xml: &[u8],
    rid: &str,
    target: &str,
) -> Result<Vec<u8>, EditError> {
    let tree = RawTree::parse(rels_xml, &XmlLimits::default())?;
    let RawKind::Element { children, .. } = &tree.root().kind else {
        return Ok(rels_xml.to_vec());
    };
    let row = children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { attrs, .. }
            if attrs.iter().any(|a| a.name == b"Id" && a.value_raw == rid.as_bytes()))
    });
    Ok(match row {
        Some(node) => crate::emit::part_with_rewritten_attrs(
            &tree,
            node,
            &[(
                b"Target" as &[u8],
                crate::emit::AttrEdit::Set(crate::emit::escape_attr_value(target).into_bytes()),
            )],
        ),
        None => rels_xml.to_vec(),
    })
}

/// Notes text as `a:p` elements, one per line. A blank line is an empty
/// paragraph, so the text reads back with its blank lines intact.
fn notes_paragraphs_xml(text: &str, a: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::new();
    for line in text.split('\n') {
        if line.is_empty() {
            out.push_str(&format!("<{a}p/>"));
        } else {
            out.push_str(&format!(
                "<{a}p><{a}r><{a}t>{}</{a}t></{a}r></{a}p>",
                crate::emit::escape_attr_value(line)
            ));
        }
    }
    out
}

/// `prefix` followed by a colon, or nothing for the default namespace.
fn qualify(prefix: &str) -> String {
    if prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}:")
    }
}

/// The notes body placeholder on a notes slide: the `p:sp` whose
/// `p:ph@type` is `body`.
fn notes_body_shape(tree: &RawTree) -> Option<usize> {
    let c_sld = find_child_by_local_name(tree, tree.root_index(), b"cSld")?;
    let sp_tree = find_child_by_local_name(tree, c_sld, b"spTree")?;
    let RawKind::Element { children, .. } = &tree.node(sp_tree).kind else {
        return None;
    };
    children.iter().copied().find(|&sp| {
        let is_sp = matches!(&tree.node(sp).kind, RawKind::Element { name, .. } if local_name(name) == b"sp");
        is_sp
            && find_child_by_local_name(tree, sp, b"nvSpPr")
                .and_then(|nv| find_child_by_local_name(tree, nv, b"nvPr"))
                .and_then(|nv_pr| find_child_by_local_name(tree, nv_pr, b"ph"))
                .and_then(|ph| attr_by_local(tree, ph, b"type"))
                .as_deref()
                == Some("body")
    })
}

/// **Read a notes slide's speaker notes**: the text of its body
/// placeholder, one line per paragraph, or `None` when it has none.
///
/// A line break inside a paragraph (`a:br`) reads as a new line too, so
/// written back it becomes a paragraph of its own -- the one thing that
/// does not survive a read-and-write round trip.
#[must_use]
pub fn read_notes_text(tree: &RawTree) -> Option<String> {
    let sp = notes_body_shape(tree)?;
    let tx_body = find_child_by_local_name(tree, sp, b"txBody")?;
    let RawKind::Element { children, .. } = &tree.node(tx_body).kind else {
        return None;
    };
    let mut lines = Vec::new();
    for &p in children {
        if !matches!(&tree.node(p).kind, RawKind::Element { name, .. } if local_name(name) == b"p")
        {
            continue;
        }
        let mut line = String::new();
        collect_paragraph_text(tree, p, &mut line);
        lines.push(line);
    }
    Some(lines.join("\n"))
}

fn collect_paragraph_text(tree: &RawTree, node: usize, out: &mut String) {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return;
    };
    for &c in children {
        let RawKind::Element { name, .. } = &tree.node(c).kind else {
            continue;
        };
        match local_name(name) {
            b"r" | b"fld" => {
                if let Some(t) = find_child_by_local_name(tree, c, b"t") {
                    if let RawKind::Element { children, .. } = &tree.node(t).kind {
                        for &text in children {
                            let raw = tree.bytes(tree.node(text).span);
                            match &tree.node(text).kind {
                                RawKind::Text | RawKind::Ref => {
                                    out.push_str(
                                        &xenon_xml::text::attr_value(raw).unwrap_or_default(),
                                    );
                                }
                                RawKind::CData => {
                                    let s = String::from_utf8_lossy(raw);
                                    out.push_str(
                                        s.trim_start_matches("<![CDATA[").trim_end_matches("]]>"),
                                    );
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            b"br" => out.push('\n'),
            _ => {}
        }
    }
}

/// A notes slide's bytes with its body placeholder's paragraphs replaced
/// by `text` -- the placeholder's `a:bodyPr`/`a:lstStyle` kept, every other
/// shape on the page (the slide image, a slide number) untouched. A page
/// with no body placeholder gains one.
fn notes_with_text(tree: &RawTree, text: &str) -> Vec<u8> {
    let a = qualify(&root_ns_prefix(tree, crate::lift::NS_DML).unwrap_or_else(|| "a".to_string()));
    let p = qualify(&root_ns_prefix(tree, NS_PML).unwrap_or_else(|| "p".to_string()));
    let mut paras = notes_paragraphs_xml(text, &a);
    if paras.is_empty() {
        paras = format!("<{a}p/>");
    }

    if let Some(sp) = notes_body_shape(tree) {
        if let Some(tx_body) = find_child_by_local_name(tree, sp, b"txBody") {
            let keep = |local: &[u8]| {
                find_child_by_local_name(tree, tx_body, local)
                    .map(|n| String::from_utf8_lossy(tree.bytes(tree.node(n).span)).into_owned())
            };
            let body_pr = keep(b"bodyPr").unwrap_or_else(|| format!("<{a}bodyPr/>"));
            let lst_style = keep(b"lstStyle").unwrap_or_default();
            let RawKind::Element {
                name,
                start_tag,
                empty_form,
                ..
            } = &tree.node(tx_body).kind
            else {
                return tree.src().to_vec();
            };
            let tag = tree.bytes(*start_tag);
            let open = if *empty_form {
                tag.strip_suffix(b"/>").unwrap_or(tag).trim_ascii_end()
            } else {
                tag.strip_suffix(b">").unwrap_or(tag)
            };
            let mut new = open.to_vec();
            new.push(b'>');
            new.extend_from_slice(body_pr.as_bytes());
            new.extend_from_slice(lst_style.as_bytes());
            new.extend_from_slice(paras.as_bytes());
            new.extend_from_slice(b"</");
            new.extend_from_slice(name);
            new.push(b'>');
            return splice_node(tree, tx_body, &new);
        }
        // A body placeholder with no text body: give it one, after its
        // shape properties, where CT_Shape puts it.
        let after = find_child_by_local_name(tree, sp, b"spPr")
            .map_or_else(|| tree.node(sp).span.end, |n| tree.node(n).span.end);
        let tx = format!("<{p}txBody><{a}bodyPr/><{a}lstStyle/>{paras}</{p}txBody>");
        return splice_at(tree.src(), after, after, tx.as_bytes());
    }

    // No body placeholder at all: append one as the last shape.
    let Some(sp_tree) = find_child_by_local_name(tree, tree.root_index(), b"cSld")
        .and_then(|c| find_child_by_local_name(tree, c, b"spTree"))
    else {
        return tree.src().to_vec();
    };
    let next_id = max_cnvpr_id_in(tree, sp_tree).saturating_add(1);
    let sp = format!(
        "<{p}sp><{p}nvSpPr><{p}cNvPr id=\"{next_id}\" name=\"Notes Placeholder {next_id}\"/>\
         <{p}cNvSpPr><{a}spLocks noGrp=\"1\"/></{p}cNvSpPr><{p}nvPr><{p}ph type=\"body\" idx=\"1\"/></{p}nvPr>\
         </{p}nvSpPr><{p}spPr/><{p}txBody><{a}bodyPr/><{a}lstStyle/>{paras}</{p}txBody></{p}sp>"
    );
    append_last_child(tree, sp_tree, sp.as_bytes())
}

/// The highest `cNvPr@id` anywhere under `node`.
fn max_cnvpr_id_in(tree: &RawTree, node: usize) -> u32 {
    let mut max = 1;
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if let RawKind::Element { name, children, .. } = &tree.node(n).kind {
            if local_name(name) == b"cNvPr" {
                if let Some(id) = attr_by_local(tree, n, b"id").and_then(|v| v.parse::<u32>().ok())
                {
                    max = max.max(id);
                }
            }
            stack.extend(children.iter().copied());
        }
    }
    max
}

/// A fresh notes slide holding `text`: the slide-image placeholder and the
/// notes body placeholder, as PowerPoint's own notes pages have, both
/// taking their position from the notes master.
fn new_notes_slide_xml(text: &str) -> Vec<u8> {
    let paras = notes_paragraphs_xml(text, "a:");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<p:notes {PML_PART_NS}>\
         <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/>\
         </p:nvGrpSpPr><p:grpSpPr/>\
         <p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide Image Placeholder 1\"/><p:cNvSpPr>\
         <a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr>\
         <p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>\
         <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes Placeholder 2\"/><p:cNvSpPr>\
         <a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr>\
         </p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody></p:sp>\
         </p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"
    )
    .into_bytes()
}

/// A minimal notes master: the slide image and the notes body on a
/// portrait page, the theme's own colours, and a notes text style of 12 pt
/// in the theme's body font at five indent levels.
///
/// Laid out where PowerPoint lays its own out (asked of PowerPoint: give a
/// slide notes in a deck that had none, save, read the notes master): the
/// body at (685800, 4400550) sized 5486400 x 3600450 on the 6858000 x
/// 9144000 notes page, and the slide image in the band above it, fitted to
/// the deck's own aspect ratio -- PowerPoint's exact box for a 16:9 deck.
/// Headers, footers, the date and the page number are left out: they are
/// optional, and a deck that wants them can add them in PowerPoint.
fn new_notes_master_xml(slide_cx: i64, slide_cy: i64) -> Vec<u8> {
    let (box_x, box_y, box_w, box_h) = (685_800_i64, 1_143_000_i64, 5_486_400_i64, 3_086_100_i64);
    let (w, h) = if slide_cx > 0 && slide_cy > 0 && box_w * slide_cy > box_h * slide_cx {
        (box_h * slide_cx / slide_cy, box_h)
    } else if slide_cx > 0 && slide_cy > 0 {
        (box_w, box_w * slide_cy / slide_cx)
    } else {
        (box_w, box_h)
    };
    let (x, y) = (box_x + (box_w - w) / 2, box_y + (box_h - h) / 2);
    let mut levels = String::new();
    for level in 1..=5 {
        levels.push_str(&format!(
            "<a:lvl{level}pPr marL=\"{}\" algn=\"l\" defTabSz=\"914400\" rtl=\"0\" eaLnBrk=\"1\" \
             latinLnBrk=\"0\" hangingPunct=\"1\"><a:defRPr sz=\"1200\" kern=\"1200\"><a:solidFill>\
             <a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/>\
             <a:ea typeface=\"+mn-ea\"/><a:cs typeface=\"+mn-cs\"/></a:defRPr></a:lvl{level}pPr>",
            (level - 1) * 457_200
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<p:notesMaster {PML_PART_NS}>\
         <p:cSld><p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg><p:spTree>\
         <p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>\
         <p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide Image Placeholder 1\"/><p:cNvSpPr>\
         <a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr>\
         <p:ph type=\"sldImg\" idx=\"2\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/>\
         <a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/>\
         <a:ln w=\"12700\"><a:solidFill><a:prstClr val=\"black\"/></a:solidFill></a:ln></p:spPr></p:sp>\
         <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes Placeholder 2\"/><p:cNvSpPr>\
         <a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" sz=\"quarter\" idx=\"3\"/></p:nvPr>\
         </p:nvSpPr><p:spPr><a:xfrm><a:off x=\"685800\" y=\"4400550\"/><a:ext cx=\"5486400\" cy=\"3600450\"/>\
         </a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr><p:txBody>\
         <a:bodyPr vert=\"horz\" lIns=\"91440\" tIns=\"45720\" rIns=\"91440\" bIns=\"45720\" rtlCol=\"0\"/>\
         <a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p></p:txBody></p:sp></p:spTree></p:cSld>\
         <p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" \
         accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" \
         folHlink=\"folHlink\"/><p:notesStyle>{levels}</p:notesStyle></p:notesMaster>"
    )
    .into_bytes()
}

/// The theme a new notes master should share: the presentation's own, or
/// failing that its first slide master's -- PowerPoint gives a new notes
/// master a byte-for-byte copy of the deck's theme.
fn deck_theme_part(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    pres_rows: &[rels::RawRel],
) -> Result<Option<String>, EditError> {
    if let Some((_, theme)) = rel_of_type(pres_rows, PRES_PART, "/theme") {
        return Ok(Some(theme));
    }
    let Some((_, master)) = rel_of_type(pres_rows, PRES_PART, "/slideMaster") else {
        return Ok(None);
    };
    let master_rows = rels_rows_of(pptx_bytes, inventory, opc_limits, &master)?;
    Ok(rel_of_type(&master_rows, &master, "/theme").map(|(_, p)| p))
}

/// **Set one slide's speaker notes** -- the text of its notes page's body
/// placeholder.
///
/// A slide that already has a notes page keeps it: only the body
/// placeholder's paragraphs are replaced, its own formatting and every
/// other shape on the page untouched. A slide with none gains one, and a
/// deck with no notes master gains that too, built the way PowerPoint
/// builds its own (asked of PowerPoint: give a slide notes in a deck that
/// never had any, save, read the parts back):
///
/// - a notes master with its own theme part, a byte-for-byte copy of the
///   deck's theme, listed in `p:notesMasterIdLst` and related from
///   `presentation.xml`;
/// - a notes slide related to the slide and to the notes master, and
///   related FROM the slide;
/// - a content-type override for each new part.
///
/// Each line of `text` becomes a paragraph. Empty text on a slide that
/// has no notes changes nothing; on a slide that has some, it clears them
/// and keeps the page.
///
/// # Errors
///
/// [`EditError::InvalidNotesText`] for a character XML cannot carry;
/// [`EditError::SlideIndexOutOfRange`] past the end;
/// [`EditError::PresentationHasNoTheme`] when a notes master must be
/// created and the deck has no theme to give it; plus the package-shape
/// errors [`delete_slide_and_reserialize_recording`](super::slide_lifecycle::delete_slide_and_reserialize_recording) documents.
pub fn set_slide_notes_and_reserialize_recording(
    pptx_bytes: &[u8],
    slide_index: u32,
    text: &str,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if contains_illegal_xml_char(text) {
        return Err(EditError::InvalidNotesText { slide_index });
    }
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let parts = read_presentation_parts(pptx_bytes, &inventory, &opc_limits)?;
    let pres_tree = RawTree::parse(&parts.pres_bytes, &xml_limits)?;
    let pres_rels_tree = RawTree::parse(&parts.pres_rels_bytes, &xml_limits)?;
    let sldidlst_node = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldIdLst")
        .ok_or_else(|| EditError::PresentationHasNoSldIdLst {
        part_name: PRES_PART.to_string(),
    })?;
    let entries = slide_entries(&pres_tree, sldidlst_node, &pres_rels_tree)?;
    let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
    let slide = entries
        .get(slide_index as usize)
        .ok_or(EditError::SlideIndexOutOfRange {
            index: slide_index,
            count,
        })?;
    let slide_part = slide.part_name.clone();

    // ---- A notes page already: replace its text and stop.
    let slide_rows = rels_rows_of(pptx_bytes, &inventory, &opc_limits, &slide_part)?;
    if let Some((_, notes_part)) = rel_of_type(&slide_rows, &slide_part, "/notesSlide") {
        let bytes =
            read_part_opt(pptx_bytes, &inventory, &opc_limits, &notes_part)?.ok_or_else(|| {
                EditError::PartNotFound {
                    name: notes_part.clone(),
                }
            })?;
        let tree = RawTree::parse(&bytes, &xml_limits)?;
        let new_notes = notes_with_text(&tree, text);
        let final_bytes = reassemble_with_edited_part(
            pptx_bytes,
            &inventory,
            &opc_limits,
            &notes_part,
            &new_notes,
        )?;
        changeset.record_touch(&notes_part, Some("/notes/body".to_string()))?;
        return Ok((final_bytes, changeset));
    }
    if text.is_empty() {
        return Ok((pptx_bytes.to_vec(), changeset));
    }

    // ---- No notes page: create one, and the notes master if need be.
    let mut ct_xml = parts.ct_bytes.clone();
    let mut pres_xml = parts.pres_bytes.clone();
    let mut pres_rels_xml = parts.pres_rels_bytes.clone();
    let mut appended: Vec<(String, Vec<u8>)> = Vec::new();
    let mut pres_changed = false;

    let mut diags = Vec::new();
    let pres_rows = rels::parse_rels_tree(&pres_rels_tree, PRES_PART, &mut diags);
    let existing_master = rel_of_type(&pres_rows, PRES_PART, "/notesMaster")
        .map(|(_, p)| p)
        .filter(|p| find_part_entry(&inventory, p).is_some());
    let master_part = match existing_master {
        Some(master) => master,
        None => {
            let theme_src = deck_theme_part(pptx_bytes, &inventory, &opc_limits, &pres_rows)?
                .ok_or(EditError::PresentationHasNoTheme)?;
            let theme_bytes = read_part_opt(pptx_bytes, &inventory, &opc_limits, &theme_src)?
                .ok_or(EditError::PresentationHasNoTheme)?;
            let master_num = mint_next_part_number(&inventory, "/ppt/notesMasters/notesMaster");
            let theme_num = mint_next_part_number(&inventory, "/ppt/theme/theme");
            let master = format!("/ppt/notesMasters/notesMaster{master_num}.xml");
            let theme = format!("/ppt/theme/theme{theme_num}.xml");

            let (slide_cx, slide_cy) = find_child_by_local_name(
                &pres_tree,
                pres_tree.root_index(),
                b"sldSz",
            )
            .map_or((12_192_000, 6_858_000), |n| {
                let get = |k: &[u8]| attr_by_local(&pres_tree, n, k).and_then(|v| v.parse().ok());
                (
                    get(b"cx").unwrap_or(12_192_000),
                    get(b"cy").unwrap_or(6_858_000),
                )
            });
            appended.push((
                master.trim_start_matches('/').to_string(),
                new_notes_master_xml(slide_cx, slide_cy),
            ));
            appended.push((
                rels_part_name(&master).trim_start_matches('/').to_string(),
                new_rels_xml(&[("rId1", THEME_REL_TYPE, &relative_target(&master, &theme))]),
            ));
            appended.push((theme.trim_start_matches('/').to_string(), theme_bytes));

            // presentation.xml.rels gains the master, presentation.xml lists it.
            let rid = format!(
                "rId{}",
                max_numeric_rid(&pres_rows).map_or(1, |m| m.saturating_add(1))
            );
            pres_rels_xml = rels::append_relationship(
                &pres_rels_tree,
                &rid,
                NOTES_MASTER_REL_TYPE,
                &relative_target(PRES_PART, &master),
            );
            let p = qualify(&root_ns_prefix(&pres_tree, NS_PML).ok_or_else(|| {
                EditError::PresentationMissingNamespaceDeclaration {
                    part_name: PRES_PART.to_string(),
                }
            })?);
            let r = qualify(&root_ns_prefix(&pres_tree, NS_REL).ok_or_else(|| {
                EditError::PresentationMissingNamespaceDeclaration {
                    part_name: PRES_PART.to_string(),
                }
            })?);
            let list = format!(
                "<{p}notesMasterIdLst><{p}notesMasterId {r}id=\"{rid}\"/></{p}notesMasterIdLst>"
            );
            // CT_Presentation: sldMasterIdLst, notesMasterIdLst?, ...
            let anchor =
                find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldMasterIdLst");
            pres_xml = match anchor {
                Some(node) => insert_after_element(&pres_tree, node, list.as_bytes()),
                None => {
                    let at = tree_first_child_start(&pres_tree, pres_tree.root_index());
                    splice_at(pres_tree.src(), at, at, list.as_bytes())
                }
            };
            // `p:notesSz` is required; a deck that omitted it gets
            // PowerPoint's own default portrait page.
            let reparsed = RawTree::parse(&pres_xml, &xml_limits)?;
            if find_child_by_local_name(&reparsed, reparsed.root_index(), b"notesSz").is_none() {
                if let Some(sld_sz) =
                    find_child_by_local_name(&reparsed, reparsed.root_index(), b"sldSz")
                {
                    let notes_sz = format!("<{p}notesSz cx=\"6858000\" cy=\"9144000\"/>");
                    pres_xml = insert_after_element(&reparsed, sld_sz, notes_sz.as_bytes());
                }
            }
            pres_changed = true;

            let ct_tree = RawTree::parse(&ct_xml, &xml_limits)?;
            ct_xml = content_types::append_override(&ct_tree, &master, NOTES_MASTER_CONTENT_TYPE);
            let ct_tree = RawTree::parse(&ct_xml, &xml_limits)?;
            ct_xml = content_types::append_override(&ct_tree, &theme, THEME_CONTENT_TYPE);

            changeset.record_part_added(master.clone())?;
            changeset.record_part_added(rels_part_name(&master))?;
            changeset.record_part_added(theme.clone())?;
            changeset.record_rel_added("/ppt/_rels/presentation.xml.rels", rid)?;
            changeset.record_touch(PRES_PART, Some("notesMasterIdLst".to_string()))?;
            changeset.record_content_type_changed(master.clone())?;
            changeset.record_content_type_changed(theme)?;
            master
        }
    };

    // The notes slide, related to its slide and to the master.
    let notes_num = mint_next_part_number(&inventory, "/ppt/notesSlides/notesSlide");
    let notes_part = format!("/ppt/notesSlides/notesSlide{notes_num}.xml");
    appended.push((
        notes_part.trim_start_matches('/').to_string(),
        new_notes_slide_xml(text),
    ));
    appended.push((
        rels_part_name(&notes_part)
            .trim_start_matches('/')
            .to_string(),
        new_rels_xml(&[
            (
                "rId1",
                NOTES_MASTER_REL_TYPE,
                &relative_target(&notes_part, &master_part),
            ),
            (
                "rId2",
                rels::SLIDE_RELATIONSHIP_TYPE,
                &relative_target(&notes_part, &slide_part),
            ),
        ]),
    ));
    let ct_tree = RawTree::parse(&ct_xml, &xml_limits)?;
    ct_xml = content_types::append_override(&ct_tree, &notes_part, NOTES_SLIDE_CONTENT_TYPE);

    // And the slide relates its notes page.
    let slide_rels = rels_part_name(&slide_part);
    let notes_target = relative_target(&slide_part, &notes_part);
    let slide_rid = format!(
        "rId{}",
        max_numeric_rid(&slide_rows).map_or(1, |m| m.saturating_add(1))
    );
    let mut replaced: Vec<(String, Vec<u8>)> = Vec::new();
    match read_part_opt(pptx_bytes, &inventory, &opc_limits, &slide_rels)? {
        Some(bytes) => {
            let tree = RawTree::parse(&bytes, &xml_limits)?;
            replaced.push((
                slide_rels.clone(),
                rels::append_relationship(&tree, &slide_rid, NOTES_SLIDE_REL_TYPE, &notes_target),
            ));
            changeset.record_rel_added(slide_rels.clone(), slide_rid)?;
        }
        None => {
            appended.push((
                slide_rels.trim_start_matches('/').to_string(),
                new_rels_xml(&[(
                    slide_rid.as_str(),
                    NOTES_SLIDE_REL_TYPE,
                    notes_target.as_str(),
                )]),
            ));
            changeset.record_part_added(slide_rels.clone())?;
        }
    }

    changeset.record_part_added(notes_part.clone())?;
    changeset.record_part_added(rels_part_name(&notes_part))?;
    changeset.record_content_type_changed(notes_part)?;

    replaced.push(("/[Content_Types].xml".to_string(), ct_xml));
    if pres_changed {
        replaced.push((PRES_PART.to_string(), pres_xml));
        replaced.push((
            "/ppt/_rels/presentation.xml.rels".to_string(),
            pres_rels_xml,
        ));
    }
    let replaced_refs: Vec<(&str, &[u8])> = replaced
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let appended_refs: Vec<(&str, &[u8])> = appended
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let final_bytes = reassemble_parts(
        pptx_bytes,
        &inventory,
        &opc_limits,
        &replaced_refs,
        &appended_refs,
        &[],
    )?;
    Ok((final_bytes, changeset))
}

/// The byte offset just inside `node`'s start tag: where a first child
/// goes.
fn tree_first_child_start(tree: &RawTree, node: usize) -> usize {
    match &tree.node(node).kind {
        RawKind::Element { start_tag, .. } => start_tag.end,
        _ => tree.node(node).span.start,
    }
}

/// The notes page `slide_part` owns, if any: `(notes part, its rels part
/// if present)`, counted as OWNED only when the notes page's own `slide`
/// relationship points back at `slide_part`. A notes page another slide
/// still points to is shared, and is left alone.
pub(super) fn owned_notes_page(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    slide_part: &str,
) -> Result<Option<(String, Option<String>)>, EditError> {
    let rows = rels_rows_of(pptx_bytes, inventory, opc_limits, slide_part)?;
    let Some((_, notes)) = rel_of_type(&rows, slide_part, "/notesSlide") else {
        return Ok(None);
    };
    if find_part_entry(inventory, &notes).is_none() {
        return Ok(None);
    }
    let notes_rows = rels_rows_of(pptx_bytes, inventory, opc_limits, &notes)?;
    let back = rel_of_type(&notes_rows, &notes, "/slide").map(|(_, p)| p);
    if back.as_deref() != Some(slide_part) {
        return Ok(None);
    }
    let notes_rels = rels_part_name(&notes);
    let has_rels = find_part_entry(inventory, &notes_rels).is_some();
    Ok(Some((notes, has_rels.then_some(notes_rels))))
}

/// Open one named part and parse it — the three-line preamble every
/// primitive in this module starts with, factored out for the two
/// slide-level ones that need nothing else from it.
pub(super) fn open_part_tree(
    pptx_bytes: &[u8],
    part_name: &str,
) -> Result<(RawTree, PartInventory, OpcLimits), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let entry = find_part_entry(&inventory, part_name).ok_or_else(|| EditError::PartNotFound {
        name: part_name.to_string(),
    })?;
    let member = read_member_bytes(pptx_bytes, entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;
    let _ = pptx_bytes;
    Ok((tree, inventory, opc_limits))
}
