//! Building a slide layout a deck does not have.
//!
//! A deck exported from Google Slides has no "picture with caption"
//! layout; a deck made from one bare layout has none of the five kinds. So
//! when [`find_layout`](super::layout_kind::find_layout) comes back empty,
//! the layout is built here, on one of the deck's own masters, and the deck
//! keeps it: the next slide of that kind finds it by its type.
//!
//! **What a built layout says, and what it leaves to the master.** Where
//! the master has a title and a body placeholder, the layout's boxes are
//! placed from those -- the same margins, the same band for the title --
//! and say nothing about fonts, sizes or colours, so they follow the master
//! and its theme, now and when the theme is changed. Where the master has
//! none, the boxes are placed from the page size by the proportions of
//! PowerPoint's own blank presentation, and give the two things there is
//! then nobody else to give: a size, and the theme's heading or body face
//! by reference. A colour is never written: that is the theme's.

use super::layout_kind::{placeholder_nodes, LayoutPlaceholder, SlideLayoutKind};
use super::notes::{new_rels_xml, relative_target, PML_PART_NS};
use super::slide_add::{append_last_child, find_child_by_local_name};
use super::slide_lifecycle::insert_after_element;
use super::transition::attr_by_local;
use xenon_xml::rawtree::{RawKind, RawTree};

pub(super) const LAYOUT_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml";

pub(super) const LAYOUT_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout";

const MASTER_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster";

/// The smallest id a slide master or a slide layout may carry
/// (`ST_SlideMasterId` / `ST_SlideLayoutId`): the two share one id space,
/// which starts where slide ids end.
pub(super) const FIRST_LAYOUT_ID: u64 = 2_147_483_648;

/// A box on the slide, in EMU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Frame {
    x: i64,
    y: i64,
    cx: i64,
    cy: i64,
}

impl Frame {
    /// The part of this box from `from` to `to` of its width, both in
    /// hundredths.
    fn columns(self, from: i64, to: i64) -> Frame {
        Frame {
            x: self.x + self.cx * from / 100,
            cx: self.cx * (to - from) / 100,
            ..self
        }
    }

    /// The box at these ten-thousandths of a page `w` by `h`.
    fn of_page((w, h): (i64, i64), x: i64, y: i64, cx: i64, cy: i64) -> Frame {
        Frame {
            x: w * x / 10_000,
            y: h * y / 10_000,
            cx: w * cx / 10_000,
            cy: h * cy / 10_000,
        }
    }
}

/// What a new layout takes from the master it is built on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct MasterFacts {
    /// The master's title placeholder's box, when it has one that says
    /// where it is.
    title: Option<Frame>,
    /// The master's body placeholder's box, likewise.
    body: Option<Frame>,
    /// The size of the master's title text, in hundredths of a point,
    /// where the master states one.
    title_sz: Option<i64>,
}

impl MasterFacts {
    /// Whether a layout on this master can leave both its title and its
    /// text to the master.
    pub(super) fn has_title_and_body(&self) -> bool {
        self.title.is_some() && self.body.is_some()
    }
}

/// An attribute as a whole number.
fn int_attr(tree: &RawTree, node: usize, name: &[u8]) -> Option<i64> {
    attr_by_local(tree, node, name).and_then(|v| v.trim().parse().ok())
}

/// `shape`'s own `a:xfrm` as a box; none unless it gives all four numbers
/// and a real size.
fn frame_of(tree: &RawTree, shape: usize) -> Option<Frame> {
    let xfrm = find_child_by_local_name(tree, shape, b"spPr")
        .and_then(|p| find_child_by_local_name(tree, p, b"xfrm"))?;
    let off = find_child_by_local_name(tree, xfrm, b"off")?;
    let ext = find_child_by_local_name(tree, xfrm, b"ext")?;
    let frame = Frame {
        x: int_attr(tree, off, b"x")?,
        y: int_attr(tree, off, b"y")?,
        cx: int_attr(tree, ext, b"cx")?,
        cy: int_attr(tree, ext, b"cy")?,
    };
    (frame.cx > 0 && frame.cy > 0).then_some(frame)
}

/// The first-level default text size under `list` (an `a:lstStyle` or one
/// of the master's `p:txStyles` lists).
fn level_one_size(tree: &RawTree, list: Option<usize>) -> Option<i64> {
    let level = find_child_by_local_name(tree, list?, b"lvl1pPr")?;
    let props = find_child_by_local_name(tree, level, b"defRPr")?;
    int_attr(tree, props, b"sz").filter(|sz| *sz > 0)
}

/// Read off a master what a layout built on it needs.
pub(super) fn master_facts(tree: &RawTree) -> MasterFacts {
    let mut facts = MasterFacts::default();
    let mut seen_title = false;
    let mut seen_body = false;
    for (shape, ph) in placeholder_nodes(tree) {
        match attr_by_local(tree, ph, b"type").as_deref() {
            Some("title") if !seen_title => {
                seen_title = true;
                facts.title = frame_of(tree, shape);
                let own = find_child_by_local_name(tree, shape, b"txBody")
                    .and_then(|b| find_child_by_local_name(tree, b, b"lstStyle"));
                facts.title_sz = level_one_size(tree, own);
            }
            Some("body") if !seen_body => {
                seen_body = true;
                facts.body = frame_of(tree, shape);
            }
            _ => {}
        }
    }
    if facts.title_sz.is_none() {
        let styles = find_child_by_local_name(tree, tree.root_index(), b"txStyles")
            .and_then(|s| find_child_by_local_name(tree, s, b"titleStyle"));
        facts.title_sz = level_one_size(tree, styles);
    }
    facts
}

/// `value` to the nearest whole point, in hundredths, kept within bounds.
fn whole_points(value: i64, least: i64, most: i64) -> i64 {
    ((value + 50) / 100 * 100).clamp(least, most)
}

/// One box of a layout being built.
struct Slot {
    ph: LayoutPlaceholder,
    name: &'static str,
    /// Where it is; none leaves that to the master's own placeholder.
    frame: Option<Frame>,
    /// `a:bodyPr@anchor`, when the layout says where the text sits.
    anchor: Option<&'static str>,
    /// Its first-level list style: `a:lvl1pPr`'s attributes (each with a
    /// space before it) and its children. Both empty = no list style.
    level: (String, String),
}

/// What every kind's layout is cut from: the page and the master.
struct Plan {
    page: (i64, i64),
    facts: MasterFacts,
}

impl Plan {
    /// The band the title stands in: the master's, or PowerPoint's own
    /// proportions on this page.
    fn title_band(&self) -> Frame {
        self.facts
            .title
            .unwrap_or_else(|| Frame::of_page(self.page, 688, 532, 8625, 1933))
    }

    /// The area under the title: the master's body box, or PowerPoint's
    /// own proportions on this page.
    fn body_area(&self) -> Frame {
        self.facts
            .body
            .unwrap_or_else(|| Frame::of_page(self.page, 688, 2662, 8625, 6345))
    }

    /// The size of a title: the master's, or where it gives none (or has
    /// no title to give one to), PowerPoint's 44 pt on a 7.5 in page in
    /// proportion to this one.
    fn title_sz(&self) -> i64 {
        match (self.facts.title, self.facts.title_sz) {
            (Some(_), Some(sz)) => sz,
            _ => whole_points(self.page.1 * 4400 / 6_858_000, 2000, 6000),
        }
    }

    /// A list style's run defaults for a box the master does not style:
    /// a size, and the theme's face by reference. Nothing where the master
    /// has the placeholder to inherit from.
    fn text_defaults(inherits: bool, sz: i64, face: &str) -> String {
        if inherits {
            String::new()
        } else {
            format!("<a:defRPr sz=\"{sz}\"><a:latin typeface=\"{face}\"/></a:defRPr>")
        }
    }

    fn title(&self) -> Slot {
        let inherits = self.facts.title.is_some();
        Slot {
            ph: LayoutPlaceholder::new(Some("title"), None),
            name: "Title 1",
            frame: (!inherits).then(|| self.title_band()),
            anchor: (!inherits).then_some("ctr"),
            level: (
                String::new(),
                Plan::text_defaults(inherits, self.title_sz(), "+mj-lt"),
            ),
        }
    }

    /// A box of text at `frame` (none = the master's own body box).
    /// `plain` text has no bullet and no hanging indent -- a caption, a
    /// subtitle -- and may be `centred`.
    fn text(
        &self,
        ph_type: &str,
        idx: u32,
        frame: Option<Frame>,
        plain: bool,
        centred: bool,
    ) -> Slot {
        let inherits = self.facts.body.is_some();
        let sz = whole_points(self.page.1 * 2800 / 6_858_000, 1200, 4000);
        let run = Plan::text_defaults(inherits, sz, "+mn-lt");
        let align = if centred { " algn=\"ctr\"" } else { "" };
        let level = if plain {
            (
                format!(" marL=\"0\" indent=\"0\"{align}"),
                format!("<a:buNone/>{run}"),
            )
        } else if inherits {
            (String::new(), String::new())
        } else {
            (
                " marL=\"228600\" indent=\"-228600\"".to_string(),
                format!("<a:buFont typeface=\"Arial\"/><a:buChar char=\"\u{2022}\"/>{run}"),
            )
        };
        Slot {
            ph: LayoutPlaceholder::new(Some(ph_type), Some(idx)),
            name: if ph_type == "subTitle" {
                "Subtitle 2"
            } else {
                "Text Placeholder 2"
            },
            frame: frame.or_else(|| (!inherits).then(|| self.body_area())),
            anchor: None,
            level,
        }
    }

    /// The opening slide's two boxes: a title a third larger than the
    /// master's, standing on the middle of the page, and a subtitle under
    /// it -- PowerPoint's own proportions.
    fn title_slide(&self) -> Vec<Slot> {
        let big = whole_points(self.title_sz() * 136 / 100, 2400, 8000);
        let face = Plan::text_defaults(self.facts.title.is_some(), big, "+mj-lt");
        let run = if face.is_empty() {
            format!("<a:defRPr sz=\"{big}\"/>")
        } else {
            face
        };
        vec![
            Slot {
                ph: LayoutPlaceholder::new(Some("ctrTitle"), None),
                name: "Title 1",
                frame: Some(Frame::of_page(self.page, 1250, 1637, 7500, 3481)),
                anchor: Some("b"),
                level: (" algn=\"ctr\"".to_string(), run),
            },
            self.text(
                "subTitle",
                1,
                Some(Frame::of_page(self.page, 1250, 5252, 7500, 2414)),
                true,
                true,
            ),
        ]
    }

    fn slots(&self, kind: SlideLayoutKind) -> Vec<Slot> {
        let area = self.body_area();
        match kind {
            SlideLayoutKind::Title => self.title_slide(),
            SlideLayoutKind::TitleText => {
                vec![self.title(), self.text("body", 1, None, false, false)]
            }
            SlideLayoutKind::TwoColumns => {
                let mut right = self.text("body", 2, Some(area.columns(52, 100)), false, false);
                right.name = "Text Placeholder 3";
                vec![
                    self.title(),
                    self.text("body", 1, Some(area.columns(0, 48)), false, false),
                    right,
                ]
            }
            SlideLayoutKind::PictureCaption => {
                let mut caption = self.text("body", 2, Some(area.columns(62, 100)), true, false);
                caption.name = "Text Placeholder 3";
                let picture = Slot {
                    ph: LayoutPlaceholder::new(Some("pic"), Some(1)),
                    name: "Picture Placeholder 2",
                    frame: Some(area.columns(0, 58)),
                    anchor: None,
                    level: (
                        " marL=\"0\" indent=\"0\"".to_string(),
                        "<a:buNone/>".to_string(),
                    ),
                };
                vec![self.title(), picture, caption]
            }
            SlideLayoutKind::Blank => Vec::new(),
        }
    }
}

/// `<p:ph .../>` for `ph`, attributes in PowerPoint's order.
pub(super) fn ph_xml(ph: &LayoutPlaceholder) -> String {
    let mut out = String::from("<p:ph");
    for (name, value) in [
        ("type", &ph.ph_type),
        ("orient", &ph.orient),
        ("sz", &ph.sz),
        ("idx", &ph.idx),
    ] {
        if let Some(value) = value {
            out.push_str(&format!(
                " {name}=\"{}\"",
                crate::emit::escape_attr_value(value)
            ));
        }
    }
    out.push_str("/>");
    out
}

fn slot_xml(slot: &Slot, id: usize) -> String {
    let place = slot.frame.map_or_else(
        || "<p:spPr/>".to_string(),
        |f| {
            format!(
                "<p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>\
                 <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr>",
                f.x, f.y, f.cx, f.cy
            )
        },
    );
    let anchor = slot
        .anchor
        .map_or_else(String::new, |a| format!(" anchor=\"{a}\""));
    let (attrs, children) = &slot.level;
    let list = if attrs.is_empty() && children.is_empty() {
        "<a:lstStyle/>".to_string()
    } else {
        format!("<a:lstStyle><a:lvl1pPr{attrs}>{children}</a:lvl1pPr></a:lstStyle>")
    };
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/>\
         </p:cNvSpPr><p:nvPr>{}</p:nvPr></p:nvSpPr>{place}<p:txBody><a:bodyPr{anchor}/>{list}\
         <a:p><a:endParaRPr lang=\"en-US\"/></a:p></p:txBody></p:sp>",
        slot.name,
        ph_xml(&slot.ph),
    )
}

/// What a layout of each kind is called in the deck.
fn layout_name(kind: SlideLayoutKind) -> &'static str {
    match kind {
        SlideLayoutKind::Title => "Title Slide",
        SlideLayoutKind::TitleText => "Title and Text",
        SlideLayoutKind::TwoColumns => "Two Columns",
        SlideLayoutKind::PictureCaption => "Picture with Caption",
        SlideLayoutKind::Blank => "Blank",
    }
}

/// A layout that has been built and is not yet in the package.
pub(super) struct BuiltLayout {
    /// The layout part's own bytes.
    pub(super) xml: Vec<u8>,
    /// What a slide on it carries.
    pub(super) placeholders: Vec<LayoutPlaceholder>,
}

/// The layout part for `kind` on a master with these `facts`, for a page
/// `page` EMU wide and high.
pub(super) fn build_layout(
    kind: SlideLayoutKind,
    facts: MasterFacts,
    page: (i64, i64),
) -> BuiltLayout {
    let slots = Plan { page, facts }.slots(kind);
    let shapes: String = slots
        .iter()
        .enumerate()
        .map(|(i, slot)| slot_xml(slot, i + 2))
        .collect();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n\
         <p:sldLayout {PML_PART_NS} type=\"{}\" preserve=\"1\"><p:cSld name=\"{}\"><p:spTree>\
         <p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
         <p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/>\
         <a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{shapes}\
         </p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>",
        kind.own_layout_type(),
        layout_name(kind),
    );
    BuiltLayout {
        xml: xml.into_bytes(),
        placeholders: slots.into_iter().map(|s| s.ph).collect(),
    }
}

/// The rels part of a layout at `layout` on the master at `master`.
pub(super) fn layout_rels_xml(layout: &str, master: &str) -> Vec<u8> {
    new_rels_xml(&[("rId1", MASTER_REL_TYPE, &relative_target(layout, master))])
}

/// The highest `id` among `list`'s entries (a `p:sldMasterIdLst` or a
/// `p:sldLayoutIdLst`).
pub(super) fn highest_listed_id(tree: &RawTree, list: Option<usize>) -> Option<u64> {
    let RawKind::Element { children, .. } = &tree.node(list?).kind else {
        return None;
    };
    children
        .iter()
        .filter_map(|&c| match &tree.node(c).kind {
            RawKind::Element { attrs, .. } => attrs
                .iter()
                .find(|a| a.name == b"id")
                .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
                .and_then(|v| v.trim().parse::<u64>().ok()),
            _ => None,
        })
        .max()
}

/// `master` with one more layout in its list: a `p:sldLayoutId` carrying
/// `id` and pointing through relationship `rid`. A master with no list yet
/// gains one where the schema puts it, straight after `p:clrMap`. None
/// when the master has neither a list nor anything to put one after.
///
/// `p` and `r` are the master's own prefixes for the presentation and the
/// relationships namespaces. `r` is none when the master declares no
/// relationships namespace (it has had nothing to point at): the new
/// entry then declares it for itself.
pub(super) fn master_with_layout(
    tree: &RawTree,
    p: &str,
    r: Option<&str>,
    id: u64,
    rid: &str,
) -> Option<Vec<u8>> {
    let tag = |name: &str| {
        if p.is_empty() {
            name.to_string()
        } else {
            format!("{p}:{name}")
        }
    };
    let entry = match r {
        Some(r) if !r.is_empty() => {
            format!("<{} id=\"{id}\" {r}:id=\"{rid}\"/>", tag("sldLayoutId"))
        }
        _ => format!(
            "<{} id=\"{id}\" r:id=\"{rid}\" xmlns:r=\"http://schemas.openxmlformats.org/\
             officeDocument/2006/relationships\"/>",
            tag("sldLayoutId")
        ),
    };
    let root = tree.root_index();
    if let Some(list) = find_child_by_local_name(tree, root, b"sldLayoutIdLst") {
        return Some(append_last_child(tree, list, entry.as_bytes()));
    }
    let list = format!("<{0}>{entry}</{0}>", tag("sldLayoutIdLst"));
    // CT_SlideMaster: cSld, clrMap, sldLayoutIdLst?, ...
    let after = find_child_by_local_name(tree, root, b"clrMap")
        .or_else(|| find_child_by_local_name(tree, root, b"cSld"))?;
    Some(insert_after_element(tree, after, list.as_bytes()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_xml::guard::XmlLimits;

    const WIDE: (i64, i64) = (12_192_000, 6_858_000);

    fn parsed(xml: &[u8]) -> RawTree {
        RawTree::parse(xml, &XmlLimits::default()).expect("the built part is well-formed XML")
    }

    fn writes_a_colour(xml: &str) -> bool {
        ["solidFill", "schemeClr", "srgbClr", "gradFill"]
            .iter()
            .any(|c| xml.contains(c))
    }

    fn built(kind: SlideLayoutKind, facts: MasterFacts, page: (i64, i64)) -> (String, BuiltLayout) {
        let layout = build_layout(kind, facts, page);
        let xml = String::from_utf8(layout.xml.clone()).expect("utf-8");
        parsed(xml.as_bytes());
        (xml, layout)
    }

    fn master(shapes: &str, styles: &str) -> RawTree {
        parsed(
            format!(
                "<p:sldMaster xmlns:a=\"a\" xmlns:p=\"p\"><p:cSld><p:spTree>{shapes}</p:spTree>\
                 </p:cSld><p:clrMap/>{styles}</p:sldMaster>"
            )
            .as_bytes(),
        )
    }

    fn placeholder(ph: &str, frame: (i64, i64, i64, i64), list: &str) -> String {
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"x\"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr>\
             </p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/>\
             </a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle>{list}</a:lstStyle><a:p/>\
             </p:txBody></p:sp>",
            frame.0, frame.1, frame.2, frame.3
        )
    }

    #[test]
    fn a_master_says_where_its_title_and_body_are_and_how_big_its_title_is() {
        let shapes = placeholder(
            "<p:ph type=\"title\"/>",
            (100, 200, 9000, 1000),
            "<a:lvl1pPr><a:defRPr sz=\"2800\"/></a:lvl1pPr>",
        ) + &placeholder(
            "<p:ph type=\"body\" idx=\"1\"/>",
            (100, 1500, 9000, 3000),
            "",
        );
        let styles = "<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz=\"1400\"/></a:lvl1pPr>\
                      </p:titleStyle></p:txStyles>";
        let facts = master_facts(&master(&shapes, styles));
        let frame = |x, y, cx, cy| Some(Frame { x, y, cx, cy });
        assert_eq!(facts.title, frame(100, 200, 9000, 1000));
        assert_eq!(facts.body, frame(100, 1500, 9000, 3000));
        assert_eq!(
            facts.title_sz,
            Some(2800),
            "the placeholder's own size, not txStyles'"
        );
        assert!(facts.has_title_and_body());

        let bare = master_facts(&master("", styles));
        assert_eq!((bare.title, bare.body), (None, None));
        assert_eq!(bare.title_sz, Some(1400));
        assert!(!bare.has_title_and_body());
    }

    /// On a master that has the placeholders, a built layout places its
    /// boxes and says nothing about how the text looks.
    #[test]
    fn on_a_full_master_the_boxes_inherit_their_look() {
        let facts = MasterFacts {
            title: Some(Frame {
                x: 300_000,
                y: 400_000,
                cx: 8_000_000,
                cy: 600_000,
            }),
            body: Some(Frame {
                x: 300_000,
                y: 1_200_000,
                cx: 8_000_000,
                cy: 3_000_000,
            }),
            title_sz: Some(2800),
        };
        let (xml, layout) = built(SlideLayoutKind::TwoColumns, facts, (9_144_000, 5_143_500));
        assert!(xml.contains("type=\"twoColTx\""));
        assert!(
            !xml.contains("<a:defRPr"),
            "no size or face of its own: {xml}"
        );
        assert!(!writes_a_colour(&xml), "and never a colour");
        // The title is the master's; the two columns split the master's
        // body box with a gap between them.
        assert!(xml.contains("<p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:spPr/>"));
        assert!(xml
            .contains("<a:off x=\"300000\" y=\"1200000\"/><a:ext cx=\"3840000\" cy=\"3000000\"/>"));
        assert!(xml.contains(
            "<a:off x=\"4460000\" y=\"1200000\"/><a:ext cx=\"3840000\" cy=\"3000000\"/>"
        ));
        assert_eq!(
            layout.placeholders,
            [
                LayoutPlaceholder::new(Some("title"), None),
                LayoutPlaceholder::new(Some("body"), Some(1)),
                LayoutPlaceholder::new(Some("body"), Some(2)),
            ]
        );

        // The opening slide's title is a third larger than the master's.
        let (title, _) = built(SlideLayoutKind::Title, facts, (9_144_000, 5_143_500));
        assert!(
            title.contains("<a:lvl1pPr algn=\"ctr\"><a:defRPr sz=\"3800\"/></a:lvl1pPr>"),
            "{title}"
        );
        assert!(!writes_a_colour(&title));
    }

    /// On a master with no placeholders there is nothing to inherit, so
    /// every box says where it is, how big its text is, and which of the
    /// theme's two faces it is set in.
    #[test]
    fn on_a_bare_master_every_box_is_placed_and_sized() {
        for kind in SlideLayoutKind::ALL {
            let (xml, layout) = built(kind, MasterFacts::default(), WIDE);
            assert!(!writes_a_colour(&xml), "{kind:?} writes no colour");
            let boxes = xml.matches("<p:sp>").count();
            assert_eq!(boxes, layout.placeholders.len());
            assert_eq!(
                xml.matches("<a:xfrm><a:off").count(),
                boxes + 1,
                "{kind:?}: {xml}"
            );
            assert_eq!(
                xml.matches("<a:defRPr sz=").count(),
                xml.matches("typeface=\"+m").count()
            );
        }
        let (title, _) = built(SlideLayoutKind::Title, MasterFacts::default(), WIDE);
        // PowerPoint's own title slide on this page: 60 pt, standing on
        // the middle of the page.
        assert!(
            title.contains("<a:off x=\"1524000\" y=\"1122654\"/>"),
            "{title}"
        );
        assert!(
            title.contains(
                "<a:lvl1pPr algn=\"ctr\"><a:defRPr sz=\"6000\"><a:latin typeface=\"+mj-lt\"/>\
                 </a:defRPr></a:lvl1pPr>"
            ),
            "{title}"
        );
        assert!(title.contains("<a:bodyPr anchor=\"b\"/>"));
        assert!(title
            .contains("marL=\"0\" indent=\"0\" algn=\"ctr\"><a:buNone/><a:defRPr sz=\"2800\">"));

        let (text, _) = built(SlideLayoutKind::TitleText, MasterFacts::default(), WIDE);
        assert!(
            text.contains("<a:bodyPr anchor=\"ctr\"/>"),
            "a title sits in the middle of its band"
        );
        assert!(
            text.contains("<a:buChar char=\"\u{2022}\"/><a:defRPr sz=\"2800\">"),
            "{text}"
        );
    }

    #[test]
    fn a_picture_layout_has_a_picture_box_and_a_plain_caption() {
        let (xml, layout) = built(
            SlideLayoutKind::PictureCaption,
            MasterFacts::default(),
            WIDE,
        );
        assert!(xml.contains("type=\"picTx\""));
        assert!(xml.contains("<p:ph type=\"pic\" idx=\"1\"/>"));
        assert!(xml.contains(
            "<a:lstStyle><a:lvl1pPr marL=\"0\" indent=\"0\"><a:buNone/></a:lvl1pPr></a:lstStyle>"
        ));
        assert!(xml.contains("<p:ph type=\"body\" idx=\"2\"/>"));
        assert_eq!(layout.placeholders.len(), 3);
    }

    #[test]
    fn a_master_gains_a_layout_entry_where_the_schema_puts_it() {
        let with_list = parsed(
            b"<p:sldMaster xmlns:p=\"p\" xmlns:r=\"r\"><p:cSld/><p:clrMap/><p:sldLayoutIdLst>\
              <p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst><p:txStyles/>\
              </p:sldMaster>",
        );
        let list = find_child_by_local_name(&with_list, with_list.root_index(), b"sldLayoutIdLst");
        assert_eq!(highest_listed_id(&with_list, list), Some(2_147_483_649));
        let out = master_with_layout(&with_list, "p", Some("r"), 2_147_483_650, "rId9")
            .and_then(|b| String::from_utf8(b).ok())
            .expect("a master");
        parsed(out.as_bytes());
        assert!(
            out.contains(
                "r:id=\"rId1\"/><p:sldLayoutId id=\"2147483650\" r:id=\"rId9\"/>\
                 </p:sldLayoutIdLst><p:txStyles/>"
            ),
            "{out}"
        );

        let without =
            parsed(b"<p:sldMaster xmlns:p=\"p\"><p:cSld/><p:clrMap/><p:txStyles/></p:sldMaster>");
        let out = master_with_layout(&without, "p", None, FIRST_LAYOUT_ID + 1, "rId1")
            .and_then(|b| String::from_utf8(b).ok())
            .expect("a master");
        parsed(out.as_bytes());
        assert!(
            out.contains(
                "<p:clrMap/><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\" xmlns:r="
            ),
            "{out}"
        );
        assert!(
            out.ends_with("</p:sldLayoutIdLst><p:txStyles/></p:sldMaster>"),
            "{out}"
        );
    }
}
