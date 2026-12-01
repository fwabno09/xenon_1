//! Putting a theme into a document (`set_theme`).
//!
//! Writing the theme part is not enough. Decks -- every one exported from
//! Google Slides among them -- paint their design straight onto the slides:
//! a background on each, a colour on each run and shape, a typeface on each
//! run. A new theme part under those changes nothing that can be seen. So a
//! theme is applied in two halves:
//!
//! - **The design**: each master's theme gets the colours and faces, the
//!   master gets the page, the motif and the title and body styles, and
//!   slides and layouts stop overriding the page (a picture on a slide's
//!   own background is content, and stays).
//! - **What was painted on**: the first time, each colour is read for what
//!   it does -- ink, muted ink, a highlight colour, a panel, a rule -- and
//!   becomes a reference to the theme colour that does that job, and text
//!   faces become the theme's heading or body face.
//!
//! After that the document follows its theme, so picking another one is
//! only the first half, plus two small repairs to what was coloured by hand
//! since: a colour that is exactly one of the outgoing theme's follows on,
//! and text that the new page would hide becomes ink.
//!
//! Left as they are: pictures and their effects, highlights, shadows, text
//! lying on a picture, speaker notes and handouts.

use std::collections::{BTreeMap, BTreeSet};

use xenon_layout::color::apply_color_transforms;
use xenon_model::package::Package;
use xenon_xml::guard::XmlLimits;

use crate::theme::{
    color_ref_in, effective_clr_map, read_clr_map, read_color_scheme, resolve_scheme_color_name,
    ClrMap, ColorScheme, FillColorRef,
};
use crate::themes::{
    contrast, motif_pieces, rgb, theme_by_part_name, theme_part_name_of, DeckTheme, SLOTS,
};
use crate::xml_edit::{Doc, El, Node};

const PRESENTATION: &str = "/ppt/presentation.xml";
const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const DECOR: &str = "Xenon theme decor";
const COLOURS: [&str; 4] = ["srgbClr", "schemeClr", "sysClr", "prstClr"];
const FILLS: [&str; 6] = [
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
];
/// The built-in table styles that paint no cell: a table in one of them
/// is read on the page, and is given no fills.
const UNPAINTED_TABLES: [&str; 2] = [
    "{2D5ABB26-0587-4C30-8999-92F81FD0307C}",
    "{5940675A-B579-460E-94D1-54222C63F5DA}",
];
const ACCENTS: [&str; 6] = [
    "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
];

type Rgb = (u8, u8, u8);

/// A rewritten part, and the path of its root.
pub(crate) struct PartEdit {
    pub part: String,
    pub bytes: Vec<u8>,
    pub path: String,
}

/// What lies behind something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Behind {
    /// The page, or a panel: read like the page.
    Page,
    /// An accent, or ink used as a fill: text on it is page-coloured.
    Strong,
    /// A picture: what is on it is left as it was drawn.
    Picture,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    Text,
    Fill,
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn holds(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// Child coordinates of a group to the page's.
#[derive(Debug, Clone, Copy)]
struct Space {
    sx: f64,
    sy: f64,
    dx: f64,
    dy: f64,
}

impl Space {
    const PAGE: Space = Space {
        sx: 1.0,
        sy: 1.0,
        dx: 0.0,
        dy: 0.0,
    };

    fn place(&self, r: Rect) -> Rect {
        Rect {
            x: self.dx + r.x * self.sx,
            y: self.dy + r.y * self.sy,
            w: r.w * self.sx,
            h: r.h * self.sy,
        }
    }
}

/// The colours that stood out in the old design, the commonest first: the
/// first becomes accent 1, and so on.
#[derive(Debug, Default)]
struct Ranking {
    groups: Vec<Rgb>,
}

fn near(a: Rgb, b: Rgb) -> i32 {
    let d = |p: u8, q: u8| i32::from(p.abs_diff(q));
    d(a.0, b.0) + d(a.1, b.1) + d(a.2, b.2)
}

impl Ranking {
    fn from_counts(counts: &BTreeMap<Rgb, u32>) -> Ranking {
        let mut order: Vec<(Rgb, u32)> = counts.iter().map(|(c, n)| (*c, *n)).collect();
        order.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut groups: Vec<Rgb> = Vec::new();
        for (colour, _) in order {
            if groups.len() < ACCENTS.len() && groups.iter().all(|g| near(*g, colour) >= 90) {
                groups.push(colour);
            }
        }
        Ranking { groups }
    }

    fn accent(&self, colour: Rgb) -> &'static str {
        self.groups
            .iter()
            .zip(ACCENTS)
            .min_by_key(|(g, _)| near(**g, colour))
            .map_or(ACCENTS[0], |(_, slot)| slot)
    }
}

fn chroma((r, g, b): Rgb) -> u8 {
    r.max(g).max(b) - r.min(g).min(b)
}

fn stands_out(colour: Rgb) -> bool {
    chroma(colour) >= 60
}

/// What the parts being read share.
struct Old<'a> {
    scheme: &'a ColorScheme,
    map: ClrMap,
    paper: Rgb,
}

impl Old<'_> {
    fn colour(&self, el: &El) -> Option<Rgb> {
        if !COLOURS.contains(&el.local()) {
            return None;
        }
        let mut bytes = Vec::new();
        el.write(&mut bytes);
        let found = color_ref_in(&String::from_utf8(bytes).ok()?)?;
        let base = match found.base {
            FillColorRef::Srgb(c) => c,
            FillColorRef::Scheme(name) => resolve_scheme_color_name(&name, &self.map, self.scheme)?,
        };
        let c = apply_color_transforms((base.r, base.g, base.b), &found.transforms);
        Some((c.r, c.g, c.b))
    }

    fn solid(&self, holder: &El) -> Option<Rgb> {
        self.colour(holder.child("solidFill")?.elements().next()?)
    }
}

/// How the parts of one document are to be repainted.
enum Pass<'a> {
    /// Counting what stands out, before anything is changed.
    Count(&'a mut BTreeMap<Rgb, u32>),
    /// The first theme.
    Restyle(&'a Ranking),
    /// A theme after a theme.
    Follow {
        from: &'static DeckTheme,
        to: &'static DeckTheme,
    },
}

struct Painter<'a, 'b> {
    old: Old<'a>,
    pass: &'b mut Pass<'a>,
    page: (f64, f64),
    /// Whether this is a chart or a diagram's drawing.
    drawing: bool,
    /// Where placeholders that say nothing of their own are.
    holders: Vec<(String, String, Rect)>,
}

#[derive(Debug, Clone, Copy)]
struct At {
    /// What its text sits on.
    behind: Behind,
    /// Whether it is a title, whose text takes the heading face.
    title: bool,
    /// A fill as large as the page is the page.
    whole_page: bool,
}

fn scheme_colour(slot: &str) -> El {
    El::new("a:schemeClr", &[("val", slot)])
}

fn solid(slot: &str) -> El {
    El::new("a:solidFill", &[]).with(scheme_colour(slot))
}

fn hex((r, g, b): Rgb) -> String {
    format!("{r:02X}{g:02X}{b:02X}")
}

fn number(el: &El, name: &str) -> Option<f64> {
    el.attr(name)?.trim().parse().ok()
}

fn rect_of(xfrm: &El, off: &str, ext: &str) -> Option<Rect> {
    let (o, e) = (xfrm.child(off)?, xfrm.child(ext)?);
    Some(Rect {
        x: number(o, "x")?,
        y: number(o, "y")?,
        w: number(e, "cx")?,
        h: number(e, "cy")?,
    })
}

fn placeholder(shape: &El) -> Option<(String, String)> {
    let nv = shape.elements().find(|e| e.local().starts_with("nv"))?;
    let ph = nv.path(&["nvPr", "ph"])?;
    Some((
        ph.attr("type").unwrap_or("body").to_string(),
        ph.attr("idx").unwrap_or("").to_string(),
    ))
}

fn is_title(shape: &El) -> bool {
    placeholder(shape).is_some_and(|(kind, _)| kind == "title" || kind == "ctrTitle")
}

fn is_decor(shape: &El) -> bool {
    shape
        .path(&["nvSpPr", "cNvPr"])
        .and_then(|c| c.attr("name"))
        .is_some_and(|name| name.starts_with(DECOR))
}

/// A face that says something a theme's would not: code, symbols.
fn keeps_its_face(face: &str) -> bool {
    let face = face.to_ascii_lowercase();
    face.is_empty()
        || face.starts_with('+')
        || [
            "wingdings",
            "webdings",
            "symbol",
            "courier",
            "consolas",
            "mono",
            "dings",
        ]
        .iter()
        .any(|word| face.contains(word))
}

impl Painter<'_, '_> {
    fn slot_for(&self, colour: Rgb, as_what: Use, at: At, ranking: &Ranking) -> &'static str {
        let against_page = contrast(colour, self.old.paper);
        match as_what {
            Use::Text if at.behind == Behind::Strong => "lt1",
            // Page-coloured text on the page was drawn for something this
            // cannot see. On a slide that was a background picture, which
            // has gone; in a chart or diagram it is a bar or a node.
            Use::Text if against_page < 1.3 && !stands_out(colour) => {
                match (self.drawing, at.title) {
                    (true, _) => "lt1",
                    (false, true) => "accent1",
                    (false, false) => "dk1",
                }
            }
            Use::Text if stands_out(colour) => ranking.accent(colour),
            Use::Text if against_page >= 7.0 => "dk1",
            Use::Text => "dk2",
            Use::Fill if at.whole_page => "lt1",
            Use::Fill if chroma(colour) >= 160 || (against_page >= 1.6 && stands_out(colour)) => {
                ranking.accent(colour)
            }
            Use::Fill if against_page < 1.04 => "lt1",
            Use::Fill if against_page < 1.6 => "lt2",
            Use::Fill if against_page >= 7.0 => "dk1",
            Use::Fill => "dk2",
            Use::Line if against_page >= 1.3 && stands_out(colour) => ranking.accent(colour),
            Use::Line => "dk2",
        }
    }

    /// One colour element, in the job it does.
    fn colour(&mut self, el: &mut El, as_what: Use, at: At) {
        if !COLOURS.contains(&el.local()) {
            return;
        }
        match &mut *self.pass {
            Pass::Count(counts) => {
                if let Some(c) = self.old.colour(el).filter(|c| stands_out(*c)) {
                    if contrast(c, self.old.paper) >= 1.6 || chroma(c) >= 160 {
                        // Text names a design's colour more surely than a fill.
                        *counts.entry(c).or_default() += if as_what == Use::Text { 3 } else { 1 };
                    }
                }
            }
            Pass::Restyle(ranking) => {
                let ranking = *ranking;
                let Some(colour) = self.old.colour(el) else {
                    return;
                };
                if at.behind == Behind::Picture && as_what == Use::Text {
                    // What it resolved to, so that the theme cannot move it.
                    if el.local() == "schemeClr" {
                        *el = El::new("a:srgbClr", &[("val", &hex(colour))]);
                    }
                    return;
                }
                let slot = self.slot_for(colour, as_what, at, ranking);
                let mut next = scheme_colour(slot);
                // How see-through it was is kept; tints and shades were
                // part of the colour it has been read as.
                for kept in el.elements().filter(|e| e.local().starts_with("alpha")) {
                    next.children.push(Node::El(kept.clone()));
                }
                // A faint rule stays faint, and can still be seen on a dark
                // page, as muted ink thinned rather than as the panel colour.
                if as_what == Use::Line
                    && slot == "dk2"
                    && next.children.is_empty()
                    && contrast(colour, self.old.paper) < 3.0
                {
                    next = next.with(El::new("a:alpha", &[("val", "40000")]));
                }
                *el = next;
            }
            Pass::Follow { from, to } => {
                if el.local() != "srgbClr" || el.elements().next().is_some() {
                    return;
                }
                let Some(colour) = el.attr("val").and_then(rgb) else {
                    return;
                };
                if let Some(i) = from.colors.iter().position(|c| rgb(c) == Some(colour)) {
                    *el = scheme_colour(SLOTS[i]);
                } else if as_what == Use::Text
                    && at.behind == Behind::Page
                    && rgb(to.colors[1]).is_some_and(|page| contrast(colour, page) < 2.0)
                {
                    *el = scheme_colour("dk1");
                }
            }
        }
    }

    /// `solidFill`, `gradFill`, `pattFill`, `buClr`, or a style reference.
    fn colours_in(&mut self, el: &mut El, as_what: Use, at: At) {
        for child in el.elements_mut() {
            if COLOURS.contains(&child.local()) {
                self.colour(child, as_what, at);
            } else if matches!(child.local(), "gsLst" | "gs" | "fgClr" | "bgClr") {
                self.colours_in(child, as_what, at);
            }
        }
    }

    fn restyling(&self) -> bool {
        matches!(self.pass, Pass::Restyle(_))
    }

    /// `rPr`, `defRPr` or `endParaRPr`.
    fn text_props(&mut self, el: &mut El, at: At) {
        let lit = el.child("highlight").is_some();
        let at = At {
            // Text on a highlight is text on a colour that is staying.
            behind: if lit { Behind::Picture } else { at.behind },
            ..at
        };
        let big = number(el, "sz").is_some_and(|sz| sz >= 2400.0);
        for child in el.elements_mut() {
            match child.local() {
                "solidFill" | "gradFill" => self.colours_in(child, Use::Text, at),
                "ln" | "uFill" | "uLn" => {
                    for fill in child.elements_mut() {
                        self.colours_in(fill, Use::Text, at);
                    }
                }
                "latin"
                    if self.restyling()
                        && !keeps_its_face(child.attr("typeface").unwrap_or("")) =>
                {
                    child.set(
                        "typeface",
                        if at.title || big { "+mj-lt" } else { "+mn-lt" },
                    );
                }
                _ => {}
            }
        }
    }

    /// Text that has to say its colour, because what is behind it is not
    /// what the text it inherits from expects.
    fn give_colour(body: &mut El, slot: &str) {
        for para in body.elements_mut().filter(|e| e.local() == "p") {
            for run in para
                .elements_mut()
                .filter(|e| matches!(e.local(), "r" | "fld"))
            {
                if run.child("rPr").is_none() {
                    run.insert_after(&[], El::new("a:rPr", &[]));
                }
                let Some(props) = run.child_mut("rPr") else {
                    continue;
                };
                if props.child("highlight").is_none()
                    && !props.elements().any(|e| FILLS.contains(&e.local()))
                {
                    props.insert_after(&["ln"], solid(slot));
                }
            }
        }
    }

    /// What a shape's own fill puts behind its text, if it has one.
    fn own_fill(&self, shape: &El, whole_page: bool) -> Option<Behind> {
        let classify = |c: Option<Rgb>, see_through: bool| match c {
            Some(c) if !see_through && !whole_page => {
                let strong = chroma(c) >= 160 || contrast(c, self.old.paper) >= 1.6;
                Some(if strong { Behind::Strong } else { Behind::Page })
            }
            Some(_) if whole_page => Some(Behind::Page),
            _ => None,
        };
        let faint = |holder: &El| {
            holder
                .child("alpha")
                .and_then(|a| number(a, "val"))
                .is_some_and(|v| v < 50_000.0)
        };
        let props = shape.child("spPr").or_else(|| shape.child("tcPr"));
        if let Some(fill) = props.and_then(|p| p.elements().find(|e| FILLS.contains(&e.local()))) {
            let first = match fill.local() {
                "noFill" => return None,
                "blipFill" => return Some(Behind::Picture),
                "solidFill" => fill.elements().next(),
                "gradFill" => fill
                    .path(&["gsLst", "gs"])
                    .and_then(|gs| gs.elements().next()),
                "pattFill" => fill.child("fgClr").and_then(|fg| fg.elements().next()),
                _ => None,
            }?;
            return match self.pass {
                // Later passes leave fills alone, so a hand-picked one is
                // simply not the page.
                Pass::Follow { .. } if first.local() != "schemeClr" => Some(Behind::Picture),
                _ => classify(self.old.colour(first), faint(first)),
            };
        }
        let styled = shape.path(&["style", "fillRef"])?;
        if styled.attr("idx") == Some("0") {
            return None;
        }
        let first = styled.elements().next()?;
        classify(self.old.colour(first), faint(first))
    }

    /// Where a shape is: its own answer, else its placeholder's.
    fn rect(&self, shape: &El, space: Space) -> Option<Rect> {
        let xfrm = match shape.local() {
            "graphicFrame" => shape.child("xfrm"),
            "grpSp" => shape.path(&["grpSpPr", "xfrm"]),
            _ => shape.path(&["spPr", "xfrm"]),
        };
        if let Some(rect) = xfrm.and_then(|x| rect_of(x, "off", "ext")) {
            return Some(space.place(rect));
        }
        let (kind, idx) = placeholder(shape)?;
        let family = |k: &str| {
            if k == "ctrTitle" {
                "title".to_string()
            } else {
                k.to_string()
            }
        };
        self.holders
            .iter()
            .find(|(k, i, _)| {
                !idx.is_empty() && *i == idx && (family(k) == family(&kind) || kind == "body")
            })
            .or_else(|| {
                self.holders
                    .iter()
                    .find(|(k, _, _)| family(k) == family(&kind))
            })
            .map(|(_, _, rect)| *rect)
    }

    /// A shape tree or group, back to front. `painted` is what has been
    /// drawn so far that something could lie on.
    fn tree(
        &mut self,
        tree: &mut El,
        space: Space,
        base: Behind,
        painted: &mut Vec<(Rect, Behind)>,
    ) {
        for shape in tree.elements_mut() {
            match shape.local() {
                "AlternateContent" => {
                    for branch in shape.elements_mut() {
                        self.tree(branch, space, base, painted);
                    }
                }
                "grpSp" => {
                    let mut inner = space;
                    if let Some(x) = shape.path(&["grpSpPr", "xfrm"]) {
                        if let (Some(out), Some(from)) =
                            (rect_of(x, "off", "ext"), rect_of(x, "chOff", "chExt"))
                        {
                            let scale =
                                |to: f64, of: f64| if of.abs() < 1.0 { 1.0 } else { to / of };
                            let (sx, sy) = (scale(out.w, from.w), scale(out.h, from.h));
                            inner = Space {
                                sx: space.sx * sx,
                                sy: space.sy * sy,
                                dx: space.dx + space.sx * (out.x - from.x * sx),
                                dy: space.dy + space.sy * (out.y - from.y * sy),
                            };
                        }
                    }
                    self.tree(shape, inner, base, painted);
                }
                "sp" | "cxnSp" | "pic" | "graphicFrame" if !is_decor(shape) => {
                    let rect = self.rect(shape, space);
                    let whole_page = shape.local() == "sp"
                        && rect.is_some_and(|r| {
                            r.w >= self.page.0 * 0.97 && r.h >= self.page.1 * 0.97
                        });
                    let own = if shape.local() == "pic" {
                        Some(Behind::Picture)
                    } else {
                        self.own_fill(shape, whole_page)
                    };
                    let under = rect
                        .and_then(|r| {
                            let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                            painted
                                .iter()
                                .rev()
                                .find(|(p, _)| p.holds(x, y))
                                .map(|(_, b)| *b)
                        })
                        .unwrap_or(base);
                    let at = At {
                        behind: own.unwrap_or(under),
                        title: is_title(shape),
                        whole_page,
                    };
                    self.inside(shape, at);
                    if self.restyling() && at.behind == Behind::Strong {
                        if let Some(body) = shape.child_mut("txBody") {
                            Self::give_colour(body, "lt1");
                        }
                    }
                    if let (Some(rect), Some(own)) = (rect, own) {
                        painted.push((rect, own));
                    }
                }
                _ => {}
            }
        }
    }

    /// Everything in a shape, a frame, a style list or a chart.
    fn inside(&mut self, el: &mut El, at: At) {
        match el.local() {
            "rPr" | "defRPr" | "endParaRPr" => self.text_props(el, at),
            "buClr" => self.colours_in(el, Use::Text, at),
            "fontRef" => self.colours_in(el, Use::Text, at),
            "fillRef" => self.colours_in(el, Use::Fill, at),
            "lnRef" => self.colours_in(el, Use::Line, at),
            "ln" | "lnL" | "lnR" | "lnT" | "lnB" | "lnTlToBr" | "lnBlToTr" => {
                for fill in el.elements_mut() {
                    self.colours_in(fill, Use::Line, at);
                }
            }
            "solidFill" | "gradFill" | "pattFill" => self.colours_in(el, Use::Fill, at),
            "tbl" => self.table(el, at),
            "blipFill" | "effectLst" | "effectDag" | "effectRef" | "highlight" | "extLst"
            | "sp3d" | "scene3d" => {}
            _ => {
                for child in el.elements_mut() {
                    self.inside(child, at);
                }
            }
        }
    }

    fn table(&mut self, table: &mut El, at: At) {
        let props = table.child("tblPr");
        let styled = props
            .and_then(|p| p.child("tableStyleId"))
            .is_some_and(|style| {
                let mut id = Vec::new();
                style.write(&mut id);
                let id = String::from_utf8_lossy(&id);
                !UNPAINTED_TABLES.iter().any(|plain| id.contains(plain))
            });
        let headed = props
            .and_then(|p| p.attr("firstRow"))
            .is_some_and(|v| v == "1" || v == "true");
        let first = self.restyling();
        for (index, row) in table
            .elements_mut()
            .filter(|e| e.local() == "tr")
            .enumerate()
        {
            for cell in row.elements_mut().filter(|e| e.local() == "tc") {
                let filled = cell
                    .child("tcPr")
                    .is_some_and(|p| p.elements().any(|e| FILLS.contains(&e.local())));
                let mut behind = self.own_fill(cell, false).unwrap_or(at.behind);
                let mut given = None;
                // A table style's bands are tints toward white, which a
                // dark theme's pale ink cannot be read on: say them.
                if first && styled && !filled {
                    let head = headed && index == 0;
                    behind = if head { Behind::Strong } else { Behind::Page };
                    given = Some(if head { "accent1" } else { "lt2" });
                }
                let at = At {
                    behind,
                    whole_page: false,
                    ..at
                };
                for child in cell.elements_mut() {
                    self.inside(child, at);
                }
                if !first {
                    continue;
                }
                if let Some(slot) = given {
                    if cell.child("tcPr").is_none() {
                        cell.insert_before(&["extLst"], El::new("a:tcPr", &[]));
                    }
                    if let Some(p) = cell.child_mut("tcPr") {
                        p.insert_before(&["headers", "extLst"], solid(slot));
                    }
                }
                if behind != Behind::Picture {
                    if let Some(body) = cell.child_mut("txBody") {
                        Self::give_colour(
                            body,
                            if behind == Behind::Strong {
                                "lt1"
                            } else {
                                "dk1"
                            },
                        );
                    }
                }
            }
        }
    }
}

/// A part being worked on.
struct Part {
    name: String,
    before: Doc,
    doc: Doc,
}

fn read(package: &Package, limits: &XmlLimits, name: &str) -> Result<Part, String> {
    let doc = package
        .part(name)
        .and_then(|part| part.xml(limits).ok())
        .and_then(Doc::read)
        .ok_or_else(|| format!("{name} cannot be read as XML"))?;
    Ok(Part {
        name: name.to_string(),
        before: doc.clone(),
        doc,
    })
}

fn related(package: &Package, source: &str, kind: &str) -> Vec<String> {
    package
        .rel_graph()
        .edges_from(source)
        .into_iter()
        .filter(|e| e.type_uri.ends_with(kind))
        .filter_map(|e| e.navigable_target().map(str::to_string))
        .collect()
}

/// One master and everything that answers to it.
struct Family {
    master: String,
    scheme: ColorScheme,
    map: ClrMap,
}

/// The built-in theme this document has, if it has one.
pub(crate) fn current_theme(package: &Package, limits: &XmlLimits) -> Option<&'static DeckTheme> {
    let master = related(package, PRESENTATION, "/slideMaster")
        .into_iter()
        .next()?;
    let theme = related(package, &master, "/theme").into_iter().next()?;
    let doc = Doc::read(package.part(&theme)?.xml(limits).ok()?)?;
    theme_by_part_name(doc.root.attr("name")?)
}

/// The page a part paints for itself, as its colour or as a picture.
fn own_page(root: &El, old: &Old<'_>) -> Option<(Behind, Rgb)> {
    let bg = root.path(&["cSld", "bg"])?;
    if let Some(props) = bg.child("bgPr") {
        if props.child("blipFill").is_some() {
            return Some((Behind::Picture, old.paper));
        }
        if let Some(c) = old.solid(props) {
            return Some((Behind::Page, c));
        }
        let stop = props
            .path(&["gradFill", "gsLst", "gs"])?
            .elements()
            .next()?;
        return old.colour(stop).map(|c| (Behind::Page, c));
    }
    old.colour(bg.child("bgRef")?.elements().next()?)
        .map(|c| (Behind::Page, c))
}

fn holders_of(root: &El) -> Vec<(String, String, Rect)> {
    let Some(tree) = root.path(&["cSld", "spTree"]) else {
        return Vec::new();
    };
    tree.elements()
        .filter_map(|shape| {
            let (kind, idx) = placeholder(shape)?;
            let rect = rect_of(shape.path(&["spPr", "xfrm"])?, "off", "ext")?;
            Some((kind, idx, rect))
        })
        .collect()
}

/// A background that is not a slide's own picture.
fn clear_page(root: &mut El, keep_picture: bool) {
    let Some(c_sld) = root.child_mut("cSld") else {
        return;
    };
    if keep_picture && c_sld.path(&["bg", "bgPr", "blipFill"]).is_some() {
        return;
    }
    c_sld.remove(&["bg"]);
}

fn follow_master_map(root: &mut El) {
    if let Some(over) = root.child_mut("clrMapOvr") {
        if over.child("masterClrMapping").is_none() {
            over.children = vec![Node::El(El::new("a:masterClrMapping", &[]))];
        }
    }
}

/// `pPr` levels: their default text takes `slot` and, given one, a face.
fn set_levels(list: &mut El, slot: &str, face: Option<&str>) {
    for level in list.elements_mut() {
        let name = level.local();
        if name != "defPPr" && !(name.starts_with("lvl") && name.ends_with("pPr")) {
            continue;
        }
        if level.child("defRPr").is_none() {
            level.insert_before(&["extLst"], El::new("a:defRPr", &[]));
        }
        let Some(props) = level.child_mut("defRPr") else {
            continue;
        };
        props.remove(&FILLS);
        props.insert_after(&["ln"], solid(slot));
        if let Some(face) = face {
            match props.child_mut("latin") {
                Some(latin) => latin.set("typeface", face),
                None => props.insert_before(
                    &[
                        "ea",
                        "cs",
                        "sym",
                        "hlinkClick",
                        "hlinkMouseOver",
                        "rtl",
                        "extLst",
                    ],
                    El::new("a:latin", &[("typeface", face)]),
                ),
            }
        }
    }
}

fn design_master(root: &mut El, theme: &DeckTheme, page: (i64, i64)) {
    if let Some(c_sld) = root.child_mut("cSld") {
        let fill = if theme.shaded {
            let stop = |pos, slot| El::new("a:gs", &[("pos", pos)]).with(scheme_colour(slot));
            El::new("a:gradFill", &[("rotWithShape", "1")])
                .with(
                    El::new("a:gsLst", &[])
                        .with(stop("0", "lt1"))
                        .with(stop("100000", "lt2")),
                )
                .with(El::new("a:lin", &[("ang", "5400000"), ("scaled", "0")]))
        } else {
            solid("lt1")
        };
        c_sld.remove(&["bg"]);
        let props = El::new("p:bgPr", &[])
            .with(fill)
            .with(El::new("a:effectLst", &[]));
        c_sld.insert_before(&["spTree"], El::new("p:bg", &[]).with(props));

        let mut top_id = 1u32;
        highest_id(c_sld, &mut top_id);
        if let Some(tree) = c_sld.child_mut("spTree") {
            tree.children
                .retain(|n| !matches!(n, Node::El(e) if is_decor(e)));
            let first = tree
                .children
                .iter()
                .rposition(
                    |n| matches!(n, Node::El(e) if matches!(e.local(), "nvGrpSpPr" | "grpSpPr")),
                )
                .map_or(0, |i| i + 1);
            let pieces = motif_pieces(theme.motif, page.0, page.1);
            for (at, (number, piece)) in (first..).zip((1u32..).zip(pieces)) {
                let id = top_id.saturating_add(number).to_string();
                let name = format!("{DECOR} {number}");
                let (x, y, w, h) = (
                    piece.x.to_string(),
                    piece.y.to_string(),
                    piece.w.max(1).to_string(),
                    piece.h.max(1).to_string(),
                );
                let mut look = El::new("p:spPr", &[])
                    .with(
                        El::new("a:xfrm", &[])
                            .with(El::new("a:off", &[("x", &x), ("y", &y)]))
                            .with(El::new("a:ext", &[("cx", &w), ("cy", &h)])),
                    )
                    .with(
                        El::new("a:prstGeom", &[("prst", piece.geom)])
                            .with(El::new("a:avLst", &[])),
                    );
                look = match piece.line {
                    Some(width) => look.with(El::new("a:noFill", &[])).with(
                        El::new("a:ln", &[("w", &width.to_string())]).with(solid(piece.slot)),
                    ),
                    None => look
                        .with(solid(piece.slot))
                        .with(El::new("a:ln", &[]).with(El::new("a:noFill", &[]))),
                };
                let shape = El::new("p:sp", &[])
                    .with(
                        El::new("p:nvSpPr", &[])
                            .with(El::new("p:cNvPr", &[("id", &id), ("name", &name)]))
                            .with(El::new("p:cNvSpPr", &[]))
                            .with(El::new("p:nvPr", &[("userDrawn", "1")])),
                    )
                    .with(look);
                tree.children.insert(at, Node::El(shape));
            }
        }
    }
    if let Some(map) = root.child_mut("clrMap") {
        for (name, slot) in [
            ("bg1", "lt1"),
            ("tx1", "dk1"),
            ("bg2", "lt2"),
            ("tx2", "dk2"),
        ] {
            map.set(name, slot);
        }
        for slot in &SLOTS[4..] {
            map.set(slot, slot);
        }
    }
    if root.child("txStyles").is_none() {
        root.insert_before(&["extLst"], El::new("p:txStyles", &[]));
    }
    if let Some(styles) = root.child_mut("txStyles") {
        for (list, slot, face) in [
            ("titleStyle", "accent1", "+mj-lt"),
            ("bodyStyle", "dk1", "+mn-lt"),
            ("otherStyle", "dk1", "+mn-lt"),
        ] {
            if styles.child(list).is_none() {
                let level = El::new("a:lvl1pPr", &[]);
                let new = El::new(&format!("p:{list}"), &[]).with(level);
                styles.insert_before(
                    match list {
                        "titleStyle" => &["bodyStyle", "otherStyle", "extLst"],
                        "bodyStyle" => &["otherStyle", "extLst"],
                        _ => &["extLst"],
                    },
                    new,
                );
            }
            if let Some(list) = styles.child_mut(list) {
                set_levels(list, slot, Some(face));
            }
        }
    }
}

fn highest_id(el: &El, top: &mut u32) {
    if el.local() == "cNvPr" {
        if let Some(id) = el.attr("id").and_then(|v| v.parse::<u32>().ok()) {
            *top = (*top).max(id);
        }
    }
    for child in el.elements() {
        highest_id(child, top);
    }
}

/// A presentation's own defaults: text in a plain text box is ink.
fn design_presentation(root: &mut El) {
    if root.child("defaultTextStyle").is_none() {
        let mut list = El::new("p:defaultTextStyle", &[]);
        for level in 1..=9 {
            list = list.with(El::new(&format!("a:lvl{level}pPr"), &[]));
        }
        root.insert_before(&["modifyVerifier", "extLst"], list);
    }
    if let Some(list) = root.child_mut("defaultTextStyle") {
        set_levels(list, "dk1", None);
    }
}

fn design_theme(root: &mut El, theme: &DeckTheme) {
    let name = theme_part_name_of(theme);
    root.set("name", &name);
    if let Some(scheme) = root.path_mut(&["themeElements", "clrScheme"]) {
        scheme.set("name", &name);
        for (slot, value) in SLOTS.iter().zip(theme.colors) {
            if let Some(holder) = scheme.child_mut(slot) {
                holder.children = vec![Node::El(El::new("a:srgbClr", &[("val", value)]))];
            }
        }
    }
    if let Some(fonts) = root.path_mut(&["themeElements", "fontScheme"]) {
        fonts.set("name", &name);
        for (which, face) in [("majorFont", theme.heading), ("minorFont", theme.body)] {
            if let Some(latin) = fonts.path_mut(&[which, "latin"]) {
                latin.set("typeface", face);
            }
        }
    }
}

/// A part that is painted by walking it, and whose master decides how.
struct Job {
    part: usize,
    family: usize,
    /// The layout (for a slide), as an index into the parts.
    layout: Option<usize>,
    kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Master,
    Layout,
    Slide,
    /// A chart, or a diagram's drawing.
    Drawing,
}

/// The parts as rewritten for `theme`. `slides` are the slide parts, in
/// order.
pub(crate) fn themed_parts(
    package: &Package,
    limits: &XmlLimits,
    slides: &[String],
    page: (i64, i64),
    theme: &'static DeckTheme,
) -> Result<Vec<PartEdit>, String> {
    let from = current_theme(package, limits);

    let mut families: Vec<Family> = Vec::new();
    let mut parts: Vec<Part> = Vec::new();
    let mut jobs: Vec<Job> = Vec::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut themes: BTreeSet<String> = BTreeSet::new();

    for master in related(package, PRESENTATION, "/slideMaster") {
        let theme_part = related(package, &master, "/theme")
            .into_iter()
            .next()
            .ok_or_else(|| format!("{master} has no theme"))?;
        let tree = |name: &str| {
            package
                .part(name)
                .and_then(|p| p.xml(limits).ok())
                .ok_or_else(|| format!("{name} cannot be read as XML"))
        };
        let scheme = read_color_scheme(tree(&theme_part)?)
            .ok_or_else(|| format!("{theme_part} has no colours"))?;
        let map =
            read_clr_map(tree(&master)?).ok_or_else(|| format!("{master} has no colour map"))?;
        themes.insert(theme_part);
        let family = families.len();
        families.push(Family {
            master: master.clone(),
            scheme,
            map,
        });
        let mut add = |name: String, kind: Kind| -> Result<(), String> {
            seen.insert(name.clone(), parts.len());
            jobs.push(Job {
                part: parts.len(),
                family,
                layout: None,
                kind,
            });
            parts.push(read(package, limits, &name)?);
            Ok(())
        };
        add(master.clone(), Kind::Master)?;
        for layout in related(package, &master, "/slideLayout") {
            add(layout, Kind::Layout)?;
        }
    }
    if families.is_empty() {
        return Err("this document has no slide master to carry a theme".to_string());
    }

    for slide in slides {
        let layout = related(package, slide, "/slideLayout").into_iter().next();
        let layout_at = layout.as_ref().and_then(|name| seen.get(name).copied());
        let family = layout_at
            .and_then(|at| jobs.iter().find(|j| j.part == at))
            .map_or(0, |j| j.family);
        jobs.push(Job {
            part: parts.len(),
            family,
            layout: layout_at,
            kind: Kind::Slide,
        });
        parts.push(read(package, limits, slide)?);
        for kind in ["/chart", "/diagramDrawing"] {
            for drawing in related(package, slide, kind) {
                if seen.contains_key(&drawing) {
                    continue;
                }
                // A chart this reader cannot follow keeps its colours.
                if let Ok(part) = read(package, limits, &drawing) {
                    seen.insert(drawing, parts.len());
                    jobs.push(Job {
                        part: parts.len(),
                        family,
                        layout: None,
                        kind: Kind::Drawing,
                    });
                    parts.push(part);
                }
            }
        }
    }

    // Each part's starting point, read before any part changes.
    let mut pages: Vec<(Behind, Rgb)> = Vec::new();
    let mut maps: Vec<ClrMap> = Vec::new();
    for job in &jobs {
        let family = &families[job.family];
        let master_at = seen.get(&family.master).copied();
        let chain = [Some(job.part), job.layout, master_at];
        let map_of = |at: usize| {
            let tree = package
                .part(&parts[at].name)
                .and_then(|p| p.xml(limits).ok());
            effective_clr_map(tree, &family.map)
        };
        let map = match job.kind {
            Kind::Master | Kind::Drawing => family.map.clone(),
            Kind::Layout | Kind::Slide => map_of(job.part),
        };
        let found = chain.into_iter().flatten().find_map(|at| {
            let old = Old {
                scheme: &family.scheme,
                map: if at == job.part {
                    map.clone()
                } else {
                    map_of(at)
                },
                paper: (255, 255, 255),
            };
            let (behind, colour) = own_page(&parts[at].before.root, &old)?;
            // Only a slide's own picture is content; a design's is replaced.
            let own_picture =
                behind == Behind::Picture && at == job.part && job.kind == Kind::Slide;
            Some((
                if own_picture {
                    Behind::Picture
                } else {
                    Behind::Page
                },
                colour,
            ))
        });
        pages.push(found.unwrap_or((Behind::Page, (255, 255, 255))));
        maps.push(map);
    }

    #[allow(clippy::cast_precision_loss)]
    let page_f = (page.0 as f64, page.1 as f64);
    let holders: Vec<Vec<(String, String, Rect)>> = jobs
        .iter()
        .map(|job| {
            let mut all = job
                .layout
                .map_or_else(Vec::new, |at| holders_of(&parts[at].before.root));
            if let Some(&at) = seen.get(&families[job.family].master) {
                all.extend(holders_of(&parts[at].before.root));
            }
            all
        })
        .collect();

    let ranking;
    let mut passes: Vec<Pass<'_>> = Vec::new();
    let mut counts: BTreeMap<Rgb, u32> = BTreeMap::new();
    match from {
        Some(from) => passes.push(Pass::Follow { from, to: theme }),
        None => {
            let mut pass = Pass::Count(&mut counts);
            // Counting works on copies, and changes nothing. Only slides
            // vote: they are what is looked at.
            for (index, job) in jobs.iter().enumerate() {
                if job.kind != Kind::Slide {
                    continue;
                }
                let mut painter = Painter {
                    old: Old {
                        scheme: &families[job.family].scheme,
                        map: maps[index].clone(),
                        paper: pages[index].1,
                    },
                    pass: &mut pass,
                    page: page_f,
                    drawing: false,
                    holders: holders[index].clone(),
                };
                let mut copy = parts[job.part].before.root.clone();
                if let Some(tree) = copy.path_mut(&["cSld", "spTree"]) {
                    painter.tree(tree, Space::PAGE, pages[index].0, &mut Vec::new());
                }
            }
            ranking = Ranking::from_counts(&counts);
            passes.push(Pass::Restyle(&ranking));
        }
    }

    if let Some(pass) = passes.first_mut() {
        // What the master and layout draw, as a slide's shapes lie on it.
        let mut drawn: BTreeMap<usize, Vec<(Rect, Behind)>> = BTreeMap::new();
        for (index, job) in jobs.iter().enumerate() {
            let mut painter = Painter {
                old: Old {
                    scheme: &families[job.family].scheme,
                    map: maps[index].clone(),
                    paper: pages[index].1,
                },
                pass: &mut *pass,
                page: page_f,
                drawing: job.kind == Kind::Drawing,
                holders: holders[index].clone(),
            };
            let plain = At {
                behind: Behind::Page,
                title: false,
                whole_page: false,
            };
            let root = &mut parts[job.part].doc.root;
            if job.kind == Kind::Drawing {
                painter.inside(root, plain);
                continue;
            }
            let mut painted: Vec<(Rect, Behind)> = match job.kind {
                Kind::Master => Vec::new(),
                Kind::Layout => seen
                    .get(&families[job.family].master)
                    .and_then(|at| drawn.get(at))
                    .cloned()
                    .unwrap_or_default(),
                _ => job
                    .layout
                    .and_then(|at| drawn.get(&at))
                    .cloned()
                    .unwrap_or_default(),
            };
            let started = painted.len();
            if let Some(tree) = root.path_mut(&["cSld", "spTree"]) {
                painter.tree(tree, Space::PAGE, pages[index].0, &mut painted);
                // An empty placeholder is not drawn on the slides over it.
                if job.kind != Kind::Slide {
                    let empty: Vec<Rect> = tree
                        .elements()
                        .filter(|shape| placeholder(shape).is_some())
                        .filter_map(|shape| painter.rect(shape, Space::PAGE))
                        .collect();
                    let mut own = painted.split_off(started);
                    own.retain(|(rect, _)| !empty.contains(rect));
                    painted.append(&mut own);
                    drawn.insert(job.part, painted);
                }
            }
            if let Some(styles) = root.child_mut("txStyles") {
                painter.inside(styles, plain);
            }
        }
    }

    // The design itself.
    for job in &jobs {
        let part = &mut parts[job.part];
        match job.kind {
            Kind::Master => design_master(&mut part.doc.root, theme, page),
            Kind::Layout | Kind::Slide => {
                clear_page(&mut part.doc.root, job.kind == Kind::Slide);
                follow_master_map(&mut part.doc.root);
            }
            Kind::Drawing => {}
        }
    }
    let mut presentation = read(package, limits, PRESENTATION)?;
    design_presentation(&mut presentation.doc.root);
    parts.push(presentation);
    for name in &themes {
        let mut part = read(package, limits, name)?;
        design_theme(&mut part.doc.root, theme);
        parts.push(part);
    }

    Ok(parts
        .into_iter()
        .filter(|part| part.doc != part.before)
        .map(|mut part| {
            part.doc.declare("a", NS_A);
            if part.name.starts_with("/ppt/slide") || part.name == PRESENTATION {
                part.doc.declare("p", NS_P);
            }
            PartEdit {
                path: format!("/{}", part.doc.root.local()),
                bytes: part.doc.write(),
                part: part.name,
            }
        })
        .collect())
}
