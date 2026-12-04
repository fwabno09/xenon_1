//! The kinds of slide a new slide can be, and which of a deck's layouts is
//! which kind.
//!
//! A deck's layouts are whatever the tool that made it put there:
//! PowerPoint's eleven, Google Slides' eleven (a different eleven), one bare
//! layout, a designer's own. So a caller does not name a layout. It names a
//! KIND of slide ([`SlideLayoutKind`]), and [`find_layout`] answers with the
//! layout in THIS deck that is that kind -- or with none, and the caller
//! builds one (`layout_new`).

use super::error::EditError;
use super::notes::{read_part_opt, rels_rows_of};
use super::slide_add::{find_child_by_local_name, local_name};
use super::transition::attr_by_local;
use crate::rels;
use xenon_opc::container::{OpcLimits, PartInventory};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

/// A kind of new slide: which boxes it arrives with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlideLayoutKind {
    /// A large centred title with a subtitle under it: an opening slide.
    Title,
    /// A title and one box of text.
    TitleText,
    /// A title and two boxes of text side by side.
    TwoColumns,
    /// A title, a picture and a caption beside it.
    PictureCaption,
    /// No boxes at all.
    Blank,
}

impl SlideLayoutKind {
    /// Every kind, in the order a picker shows them.
    pub const ALL: [SlideLayoutKind; 5] = [
        SlideLayoutKind::Title,
        SlideLayoutKind::TitleText,
        SlideLayoutKind::TwoColumns,
        SlideLayoutKind::PictureCaption,
        SlideLayoutKind::Blank,
    ];

    /// The kind's name on the op surface.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            SlideLayoutKind::Title => "title",
            SlideLayoutKind::TitleText => "title_text",
            SlideLayoutKind::TwoColumns => "two_columns",
            SlideLayoutKind::PictureCaption => "picture_caption",
            SlideLayoutKind::Blank => "blank",
        }
    }

    /// The kind `name` spells, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<SlideLayoutKind> {
        SlideLayoutKind::ALL.into_iter().find(|k| k.name() == name)
    }

    /// The `p:sldLayout@type` values that say a layout is this kind.
    ///
    /// ECMA-376's `ST_SlideLayoutType`. A content placeholder (`obj`) takes
    /// text like a text one, so "title and content" is "title and text"
    /// here, and likewise for the two-column pair.
    pub(super) fn layout_types(self) -> &'static [&'static str] {
        match self {
            SlideLayoutKind::Title => &["title"],
            SlideLayoutKind::TitleText => &["tx", "obj"],
            SlideLayoutKind::TwoColumns => &["twoColTx", "twoObj"],
            SlideLayoutKind::PictureCaption => &["picTx"],
            SlideLayoutKind::Blank => &["blank"],
        }
    }

    /// The `p:sldLayout@type` a layout BUILT for this kind carries: the
    /// first of [`Self::layout_types`], so the next request for the kind
    /// finds the layout by its type and no second one is built.
    pub(super) fn own_layout_type(self) -> &'static str {
        self.layout_types().first().copied().unwrap_or("cust")
    }

    /// Whether a layout with these placeholders is this kind by what it
    /// holds, whatever it is called. The date, footer and slide number are
    /// on every layout and decide nothing.
    ///
    /// Deliberately strict: a layout with one box more or one box less is
    /// a different slide, and a slide that arrives with a stray box is
    /// worse than one built to order.
    pub(super) fn fits(self, placeholders: &[LayoutPlaceholder]) -> bool {
        let count =
            |role: PlaceholderRole| placeholders.iter().filter(|p| p.role() == role).count();
        if count(PlaceholderRole::Other) > 0 {
            return false;
        }
        let titles = count(PlaceholderRole::Title);
        let centred = count(PlaceholderRole::CentredTitle);
        let subtitles = count(PlaceholderRole::Subtitle);
        let texts = count(PlaceholderRole::Text);
        let pictures = count(PlaceholderRole::Picture);
        let one_title = titles + centred == 1;
        match self {
            SlideLayoutKind::Title => {
                texts == 0
                    && pictures == 0
                    && ((centred == 1 && titles == 0 && subtitles <= 1)
                        || (titles == 1 && centred == 0 && subtitles == 1))
            }
            SlideLayoutKind::TitleText => {
                one_title && texts == 1 && subtitles == 0 && pictures == 0
            }
            SlideLayoutKind::TwoColumns => {
                one_title && texts == 2 && subtitles == 0 && pictures == 0
            }
            SlideLayoutKind::PictureCaption => {
                pictures == 1
                    && subtitles == 0
                    && titles + centred <= 1
                    && texts <= 1
                    && titles + centred + texts >= 1
            }
            SlideLayoutKind::Blank => titles + centred + subtitles + texts + pictures == 0,
        }
    }
}

/// What a placeholder is for, as far as choosing a layout and filling a
/// slide go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PlaceholderRole {
    /// `title`.
    Title,
    /// `ctrTitle`: the opening slide's centred title.
    CentredTitle,
    /// `subTitle`.
    Subtitle,
    /// `body`, or a content placeholder (`obj`, also the meaning of no
    /// type at all): somewhere text goes.
    Text,
    /// `pic`.
    Picture,
    /// `dt`, `ftr`, `sldNum`, `hdr`: on every layout, and never copied to a
    /// new slide (PowerPoint adds them only when asked to show them).
    Footer,
    /// A chart, table, diagram, media or clip-art placeholder.
    Other,
}

/// One placeholder of a layout: what its `p:ph` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LayoutPlaceholder {
    /// `p:ph@type`; none means a content placeholder.
    pub(super) ph_type: Option<String>,
    /// `p:ph@idx`, as written.
    pub(super) idx: Option<String>,
    /// `p:ph@sz`, as written.
    pub(super) sz: Option<String>,
    /// `p:ph@orient`, as written.
    pub(super) orient: Option<String>,
}

impl LayoutPlaceholder {
    /// A placeholder with a type and an index and nothing else.
    pub(super) fn new(ph_type: Option<&str>, idx: Option<u32>) -> LayoutPlaceholder {
        LayoutPlaceholder {
            ph_type: ph_type.map(str::to_string),
            idx: idx.map(|i| i.to_string()),
            sz: None,
            orient: None,
        }
    }

    pub(super) fn role(&self) -> PlaceholderRole {
        match self.ph_type.as_deref() {
            Some("title") => PlaceholderRole::Title,
            Some("ctrTitle") => PlaceholderRole::CentredTitle,
            Some("subTitle") => PlaceholderRole::Subtitle,
            None | Some("body" | "obj") => PlaceholderRole::Text,
            Some("pic") => PlaceholderRole::Picture,
            Some("dt" | "ftr" | "sldNum" | "hdr") => PlaceholderRole::Footer,
            Some(_) => PlaceholderRole::Other,
        }
    }
}

/// The placeholders on a layout or master part, in the order they are
/// drawn. Placeholders are direct children of the shape tree (ECMA does
/// not allow one inside a group), so only those are looked at.
pub(super) fn placeholders_of(tree: &RawTree) -> Vec<LayoutPlaceholder> {
    placeholder_nodes(tree)
        .into_iter()
        .map(|(_, ph)| LayoutPlaceholder {
            ph_type: attr_by_local(tree, ph, b"type"),
            idx: attr_by_local(tree, ph, b"idx"),
            sz: attr_by_local(tree, ph, b"sz"),
            orient: attr_by_local(tree, ph, b"orient"),
        })
        .collect()
}

/// Each placeholder on a part as `(its shape's node, its p:ph node)`.
pub(super) fn placeholder_nodes(tree: &RawTree) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let Some(sp_tree) = find_child_by_local_name(tree, tree.root_index(), b"cSld")
        .and_then(|c| find_child_by_local_name(tree, c, b"spTree"))
    else {
        return out;
    };
    let RawKind::Element { children, .. } = &tree.node(sp_tree).kind else {
        return out;
    };
    for &shape in children {
        let RawKind::Element {
            children: parts, ..
        } = &tree.node(shape).kind
        else {
            continue;
        };
        // The non-visual block is each shape kind's first child, under a
        // different name for each: nvSpPr, nvPicPr, nvGraphicFramePr.
        let ph = parts
            .iter()
            .copied()
            .filter(|&n| {
                matches!(&tree.node(n).kind, RawKind::Element { name, .. }
                    if local_name(name).starts_with(b"nv"))
            })
            .find_map(|nv| find_child_by_local_name(tree, nv, b"nvPr"))
            .and_then(|nv_pr| find_child_by_local_name(tree, nv_pr, b"ph"));
        if let Some(ph) = ph {
            out.push((shape, ph));
        }
    }
    out
}

/// One slide master and its layouts, in the order the master lists them.
pub(super) struct MasterLayouts {
    /// The master's part name.
    pub(super) master: String,
    /// Its layouts' part names.
    pub(super) layouts: Vec<String>,
}

/// A layout a new slide can be built on.
pub(super) struct FoundLayout {
    /// The layout's part name.
    pub(super) part: String,
    /// Its placeholders.
    pub(super) placeholders: Vec<LayoutPlaceholder>,
}

/// The parts `list`'s entries name, in the list's order: each child's
/// `r:id` looked up in `rows` and resolved against `source`.
pub(super) fn listed_parts(
    tree: &RawTree,
    list: Option<usize>,
    rows: &[rels::RawRel],
    source: &str,
) -> Vec<String> {
    let Some(RawKind::Element { children, .. }) = list.map(|n| &tree.node(n).kind) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &child in children {
        let RawKind::Element { attrs, .. } = &tree.node(child).kind else {
            continue;
        };
        // An entry has two id-shaped attributes, `id` and `r:id`; only the
        // prefixed one names a relationship.
        let part = attrs
            .iter()
            .find(|a| a.name.ends_with(b":id"))
            .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
            .and_then(|rid| rows.iter().find(|r| r.id == rid))
            .filter(|r| matches!(r.mode, rels::RelMode::Internal))
            .and_then(|r| rels::resolve_target(source, &r.target_raw));
        if let Some(part) = part {
            if !out.contains(&part) {
                out.push(part);
            }
        }
    }
    out
}

/// Every internal relationship of `rows` whose type ends with
/// `type_suffix`, resolved, in file order.
fn related_parts(rows: &[rels::RawRel], source: &str, type_suffix: &str) -> Vec<String> {
    let mut out = Vec::new();
    for row in rows {
        if !matches!(row.mode, rels::RelMode::Internal) || !row.type_uri.ends_with(type_suffix) {
            continue;
        }
        if let Some(part) = rels::resolve_target(source, &row.target_raw) {
            if !out.contains(&part) {
                out.push(part);
            }
        }
    }
    out
}

/// The layouts of the master at `master`, as its `p:sldLayoutIdLst` orders
/// them; a master with no such list answers with its layout relationships
/// in file order.
pub(super) fn layouts_of_master(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    master: &str,
) -> Result<Vec<String>, EditError> {
    let rows = rels_rows_of(pptx_bytes, inventory, opc_limits, master)?;
    let Some(bytes) = read_part_opt(pptx_bytes, inventory, opc_limits, master)? else {
        return Ok(Vec::new());
    };
    let tree = RawTree::parse(&bytes, &XmlLimits::default())?;
    let list = find_child_by_local_name(&tree, tree.root_index(), b"sldLayoutIdLst");
    let listed = listed_parts(&tree, list, &rows, master);
    Ok(if listed.is_empty() {
        related_parts(&rows, master, "/slideLayout")
    } else {
        listed
    })
}

/// Every slide master of the deck with its layouts, in the order
/// `presentation.xml` lists the masters.
pub(super) fn masters_of(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    pres_tree: &RawTree,
    pres_rows: &[rels::RawRel],
) -> Result<Vec<MasterLayouts>, EditError> {
    const PRES: &str = "/ppt/presentation.xml";
    let list = find_child_by_local_name(pres_tree, pres_tree.root_index(), b"sldMasterIdLst");
    let mut masters = listed_parts(pres_tree, list, pres_rows, PRES);
    if masters.is_empty() {
        masters = related_parts(pres_rows, PRES, "/slideMaster");
    }
    let mut out = Vec::with_capacity(masters.len());
    for master in masters {
        let layouts = layouts_of_master(pptx_bytes, inventory, opc_limits, &master)?;
        out.push(MasterLayouts { master, layouts });
    }
    Ok(out)
}

/// The layout of `kind` in this deck, if it has one.
///
/// `masters` is searched in the order given -- the caller puts the master
/// the new slide should match first. Within a master, a layout that SAYS
/// it is the kind (`p:sldLayout@type`) is taken before one that merely
/// holds the right boxes ([`SlideLayoutKind::fits`]); a layout with any
/// other type is never taken for its boxes, since its author called it
/// something else.
pub(super) fn find_layout(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    masters: &[MasterLayouts],
    kind: SlideLayoutKind,
) -> Result<Option<FoundLayout>, EditError> {
    for master in masters {
        let mut by_boxes: Option<FoundLayout> = None;
        for layout in &master.layouts {
            let Some(bytes) = read_part_opt(pptx_bytes, inventory, opc_limits, layout)? else {
                continue;
            };
            let tree = RawTree::parse(&bytes, &XmlLimits::default())?;
            let placeholders = placeholders_of(&tree);
            let found = || FoundLayout {
                part: layout.clone(),
                placeholders: placeholders.clone(),
            };
            // `cust` is a type that names nothing: "the author's own".
            let said = attr_by_local(&tree, tree.root_index(), b"type").filter(|t| t != "cust");
            match said {
                Some(t) if kind.layout_types().contains(&t.as_str()) => return Ok(Some(found())),
                Some(_) => {}
                None if by_boxes.is_none() && kind.fits(&placeholders) => by_boxes = Some(found()),
                None => {}
            }
        }
        if by_boxes.is_some() {
            return Ok(by_boxes);
        }
    }
    Ok(None)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn ph(ph_type: Option<&str>) -> LayoutPlaceholder {
        LayoutPlaceholder::new(ph_type, None)
    }

    #[test]
    fn every_kind_has_a_name_that_reads_back() {
        for kind in SlideLayoutKind::ALL {
            assert_eq!(SlideLayoutKind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(SlideLayoutKind::from_name("Title"), None);
        assert_eq!(SlideLayoutKind::from_name(""), None);
    }

    #[test]
    fn a_layout_is_a_kind_by_the_boxes_it_holds() {
        let footer = [ph(Some("dt")), ph(Some("ftr")), ph(Some("sldNum"))];
        let with_footer = |mut boxes: Vec<LayoutPlaceholder>| {
            boxes.extend(footer.iter().cloned());
            boxes
        };
        let title_slide = with_footer(vec![ph(Some("ctrTitle")), ph(Some("subTitle"))]);
        let title_text = with_footer(vec![ph(Some("title")), ph(Some("body"))]);
        let title_content = with_footer(vec![ph(Some("title")), ph(None)]);
        let two = with_footer(vec![ph(Some("title")), ph(Some("body")), ph(None)]);
        let picture = with_footer(vec![ph(Some("title")), ph(Some("pic")), ph(Some("body"))]);
        let nothing = with_footer(vec![]);

        let kinds_of = |boxes: &[LayoutPlaceholder]| -> Vec<SlideLayoutKind> {
            SlideLayoutKind::ALL
                .into_iter()
                .filter(|k| k.fits(boxes))
                .collect()
        };
        assert_eq!(kinds_of(&title_slide), [SlideLayoutKind::Title]);
        assert_eq!(kinds_of(&title_text), [SlideLayoutKind::TitleText]);
        assert_eq!(kinds_of(&title_content), [SlideLayoutKind::TitleText]);
        assert_eq!(kinds_of(&two), [SlideLayoutKind::TwoColumns]);
        assert_eq!(kinds_of(&picture), [SlideLayoutKind::PictureCaption]);
        assert_eq!(kinds_of(&nothing), [SlideLayoutKind::Blank]);
    }

    /// One box more or less is a different slide: a title alone is not a
    /// title slide, a title with three texts is not two columns, and a
    /// chart placeholder rules a layout out of every kind.
    #[test]
    fn near_misses_are_no_kind_at_all() {
        let none =
            |boxes: &[LayoutPlaceholder]| SlideLayoutKind::ALL.into_iter().all(|k| !k.fits(boxes));
        assert!(none(&[ph(Some("title"))]));
        assert!(none(&[ph(Some("body"))]));
        assert!(none(&[
            ph(Some("title")),
            ph(Some("subTitle")),
            ph(Some("body"))
        ]));
        assert!(none(&[ph(Some("title")), ph(None), ph(None), ph(None)]));
        assert!(none(&[ph(Some("title")), ph(Some("chart"))]));
        assert!(none(&[ph(Some("pic")), ph(Some("pic")), ph(Some("title"))]));
    }

    #[test]
    fn placeholders_are_read_off_a_layout_part() {
        let xml = br#"<p:sldLayout xmlns:a="a" xmlns:p="p" type="picTx"><p:cSld name="x"><p:spTree>
            <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>
            <p:sp><p:nvSpPr><p:cNvPr id="2" name="t"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>
            <p:sp><p:nvSpPr><p:cNvPr id="3" name="d"/><p:cNvSpPr/><p:nvPr userDrawn="1"/></p:nvSpPr><p:spPr/></p:sp>
            <p:pic><p:nvPicPr><p:cNvPr id="4" name="p"/><p:cNvPicPr/><p:nvPr><p:ph type="pic" idx="13" sz="half"/></p:nvPr></p:nvPicPr><p:blipFill/><p:spPr/></p:pic>
            <p:sp><p:nvSpPr><p:cNvPr id="5" name="b"/><p:cNvSpPr/><p:nvPr><p:ph idx="1" orient="vert"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>
            </p:spTree></p:cSld></p:sldLayout>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let found = placeholders_of(&tree);
        assert_eq!(found.len(), 3, "the decoration is not a placeholder");
        assert_eq!(found[0], LayoutPlaceholder::new(Some("title"), None));
        assert_eq!(found[1].ph_type.as_deref(), Some("pic"));
        assert_eq!(found[1].idx.as_deref(), Some("13"));
        assert_eq!(found[1].sz.as_deref(), Some("half"));
        assert_eq!(found[2].ph_type, None);
        assert_eq!(found[2].orient.as_deref(), Some("vert"));
        assert_eq!(found[2].role(), PlaceholderRole::Text);
    }
}
