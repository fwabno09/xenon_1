//! Lay out a SmartArt diagram whose drawing part carries no geometry.
//!
//! [`crate::diagram`] paints a diagram by reading `ppt/diagrams/drawingN.xml`
//! — the `dsp:sp` list PowerPoint writes as a *pre-rendered* copy of the
//! laid-out diagram, each shape already carrying its own `a:xfrm`. That is
//! the whole reason this engine can paint SmartArt at all without owning a
//! layout engine.
//!
//! Some files carry that part as an **empty shell**: a `dsp:spTree` with a
//! `dsp:nvGrpSpPr` and nothing else — 436 bytes, zero `dsp:sp`, zero
//! `a:xfrm`. `Test_Examples/pptx/lo_sd_table-list.pptx` is one, and it was
//! the corpus's single worst fixture at `blur_abs` 47.6 / coverage 0.00%:
//! PowerPoint draws a four-band diagram, this engine drew nothing at all.
//! The presence of the part is not the presence of geometry, and the
//! fallback chain [`crate::diagram`] documents (drawing part absent ->
//! unpainted) treats "present but empty" the same way.
//!
//! **What makes this tractable without a layout engine**: `data1.xml`
//! already contains the fully-resolved *presentation* tree. PowerPoint
//! writes one `dgm:pt type="pres"` per shape it will draw, carrying that
//! shape's `presName` (its layout node), its `presStyleLbl` (its style
//! label) and its `presStyleIdx`/`presStyleCnt`; `dgm:cxn type="presParOf"`
//! gives the parent/child structure and ordering, and `dgm:cxn
//! type="presOf"` maps each presentation node back to the data point whose
//! text it shows. So none of `layout1.xml`'s `dgm:forEach`/`dgm:presOf`
//! axis machinery — the genuinely engine-shaped half of SmartArt — has to
//! be evaluated. The tree, the names, the style labels and the text are
//! given. **Only the boxes are missing.**
//!
//! This module computes those boxes, for the layouts it is verified
//! against, from `layout1.xml`'s own `dgm:constrLst`, and resolves each
//! shape's colors from `colors1.xml` + `quickStyle1.xml`.
//!
//! # Deliberately a named list of layouts
//!
//! [`SUPPORTED_LAYOUT_URIS`] gates everything here. A diagram whose
//! `dgm:layoutDef@uniqueId` is not on it resolves **nothing** and the
//! frame stays unpainted, exactly as before this module existed.
//!
//! That gate is on each layout's own identity, not on the set of
//! algorithm names it uses, and the difference matters. Four of this
//! corpus's five empty-shell diagrams use only
//! `composite`/`lin`/`tx`/`sp` — the same four algorithms `hList3` uses —
//! yet `BracketList+Icon` needed a genuinely different machine underneath
//! them (unequal `fact`-driven `lin` distribution, cross-axis centring,
//! `op="gte"` between siblings, font-size-referenced lengths and
//! text-driven heights), `list1` reaches constraint types still
//! unimplemented, and `orgChart1` needs `hierRoot`/`hierChild`/`conn`.
//! An algorithm-name gate would have laid all four out confidently
//! wrong. A blank frame is an obvious failure; a wrong diagram looks
//! authoritative, so the gate refuses by default and
//! `diagram_layout_refuses_every_layout_it_has_not_been_verified_against`
//! plus
//! `real_world_lo_sd_smartart_org_chart2_is_refused_rather_than_laid_out_wrongly`
//! pin that refusal.
//!
//! # How the second layout's numbers were established
//!
//! Every constant this module carries for `BracketList+Icon` — the
//! font-size-to-length rate, the default side margin, the text-driven
//! height — is measured against geometry **PowerPoint itself wrote**:
//! opening the fixture in PowerPoint and re-saving it materialises
//! `ppt/diagrams/drawing1.xml` with a `dsp:sp` per shape, each carrying
//! the `a:xfrm` PowerPoint chose. Probe variants (font size driven to
//! five values, a `fact` doubled, margins added and removed, the theme
//! font swapped, a second paragraph added) then separate a mechanism
//! from a coincidence. None of it comes from this engine's own output.
//!
//! # Disclosed gap: text size
//!
//! `hList3` sizes text through `dgm:constr type="primFontSz"` (65pt here)
//! plus a `dgm:rule type="primFontSz" val="5"` that lets PowerPoint shrink
//! the run until it fits its box — real autofit, resolved iteratively
//! against the box's own margins, which are themselves `0.3 *
//! primFontSz`. This module implements the *constraint* half of that
//! ([`fit_font_size_centipt`]) and not the metric half: it never measures
//! a glyph. Measured against PowerPoint's own export of this fixture, that
//! lands the pillars' 65pt exactly and the roof at 53pt where PowerPoint
//! chose about 47pt. Text is ~1.7% of this slide's pixels, the boxes it
//! sits in are exact, and no other approximation here is load-bearing —
//! see this module's own e2e test, which pins the four box rectangles and
//! their fills against PowerPoint and deliberately does not pin glyphs.

use xenon_layout::color::{apply_color_transforms, ColorTransformOp, ResolvedColor};
use xenon_raster::scene::{CustomPath, PathKind};
use xenon_xml::rawtree::{RawKind, RawTree};

use xenon_model::tree::{AlignKind, AnchorKind};

use crate::diagram::{
    direct_child_by_local, element_attr_utf8, find_first_by_local_name, local_tag,
    read_txbody_paragraphs, DiagramBullet, DiagramParagraph, DiagramRun, ResolvedDiagramShape,
};
use crate::fonts::CARLITO_REGULAR;
use crate::text::{win_ascent_descent_ratios_pct1000, TextInsets};
use crate::theme::{
    color_ref_in, line_style_slot_width, resolve_scheme_color_name, ClrMap, ColorScheme,
    FillColorRef,
};

/// The `dgm:layoutDef@uniqueId`s this module is verified against, each
/// pinned by a real-file e2e test that reads its expected pixels out of
/// PowerPoint's own export:
///
/// * Office's "Table List" (`hList3`), which
///   `Test_Examples/pptx/lo_sd_table-list.pptx` authors.
/// * Office's "Vertical Bracket List" (`BracketList+Icon`), which
///   `Test_Examples/pptx/lo_sd_vertical-bracket-list.pptx` authors.
///
/// Every other layout is refused; see the module doc comment for why the
/// gate is on these URIs rather than on the algorithm names the layouts
/// use.
pub(crate) const SUPPORTED_LAYOUT_URIS: &[&str] = &[
    "urn:microsoft.com/office/officeart/2005/8/layout/hList3",
    "urn:diagrams.loki3.com/BracketList+Icon",
];

/// EMU per point of `primFontSz` when a **length** constraint
/// (`dgm:constr type="w"/"h" refType="primFontSz"`) resolves its
/// reference.
///
/// **Not `12700`** — a font size used as a length does *not* convert at
/// the ordinary 12700-EMU-per-point rate. Measured, not assumed: five
/// PowerPoint round-trips of `lo_sd_vertical-bracket-list.pptx` (its
/// drawing part re-materialised by PowerPoint itself, which writes the
/// geometry it chose) with the layout's own `primFontSz` driven to 19,
/// 40, 53, 65 and 73 points all land `parTx`'s height on
/// `0.55 * size * 36000` **to the EMU** (376200, 792000, 1049400,
/// 1287000, 1445400), and a sixth round-trip with the `fact` changed
/// from `0.55` to `1.1` doubles `desTx` to exactly `1.1 * 65 * 36000`
/// = 2574000. The same font size drives that file's *margin* constraints
/// (`tMarg`/`lMarg`, [`EMU_PER_POINT`]) at the ordinary 12700 rate in
/// the very same layout, so the two rates are genuinely different
/// conversions and not one misread.
///
/// 36000 EMU is one millimetre, i.e. PowerPoint resolves a length from a
/// font size at one millimetre per point. That reading is offered as a
/// mnemonic for the constant; what is *verified* is the arithmetic above.
const EMU_PER_PRIM_FONT_SZ_POINT: f64 = 36_000.0;

/// EMU per point, the ordinary conversion — what a `dgm:constr type=
/// "tMarg"/"bMarg"/"lMarg"/"rMarg" refType="primFontSz"` uses. Confirmed
/// against the same PowerPoint round-trips: at 65pt this layout's
/// `0.3 * primFontSz` margins come back as `lIns="247650"`, exactly
/// `0.3 * 65 * 12700`.
const EMU_PER_POINT: f64 = 12_700.0;

/// The `lMarg`/`rMarg` a diagram text node gets when its layout
/// definition declares none, as a factor of `primFontSz`.
///
/// Measured the same way as [`EMU_PER_PRIM_FONT_SZ_POINT`], and on two
/// independent nodes: `parTx` declares no `lMarg`/`rMarg` and PowerPoint
/// returns `lIns = rIns = 7112 * size_pt` at every one of the five sizes
/// probed (135128, 284480, 376936, 462280, 519176 — exact integers, no
/// rounding); deleting `desTx`'s own explicit `0.3` margins makes *it*
/// return the identical 462280 at 65pt. `7112 / 12700` is `0.56`
/// exactly. Adding an explicit `lMarg fact="0.1"` to `parTx` returns
/// `82550 = 0.1 * 65 * 12700`, so a declared margin still wins.
///
/// It is a measured default, not a documented one: no ECMA text is
/// claimed for it. It never fires for `hList3`, whose every text node
/// declares all four margins.
const DEFAULT_TX_SIDE_MARGIN_FACT: f64 = 0.56;

/// The bullet mark PowerPoint's own diagram engine puts on a bulleted
/// SmartArt paragraph: U+2022 BULLET, in the run's own face.
///
/// **Read off PowerPoint's own output, and specifically NOT inherited
/// from the deck**: the re-materialised drawing part for
/// `lo_sd_vertical-bracket-list` carries `<a:buChar char="•"/>` with no
/// `a:buFont` beside it, while that deck's own `slideMaster1.xml`
/// authors U+2013 EN DASH in Arial for its level-2 body style. Editing
/// the master's `a:lvl2pPr` changes neither the mark nor the indent, so
/// the master text styles are not the source and this is the diagram
/// engine's own default.
const DIAGRAM_BULLET_CHAR: char = '\u{2022}';

/// The quantum PowerPoint snaps a bulleted diagram paragraph's `marL`
/// to: 57150 EMU, one sixteenth of an inch.
const BULLET_INDENT_QUANTUM_EMU: f64 = 57_150.0;

/// The largest `marL` PowerPoint will use, 285750 EMU (5/16 inch).
/// Every resolved size at or above 28pt saturates here — which is every
/// size either verified layout actually reaches.
const BULLET_INDENT_CAP_EMU: i64 = 285_750;

/// `marL` as a factor of the resolved size, before quantisation.
///
/// Fitted to fifteen PowerPoint round-trips of
/// `lo_sd_vertical-bracket-list` at resolved sizes 10/12/14/16/18/19/20/
/// 22/25/28/30/45/53/65/73 pt, whose `marL` values come back as exact
/// multiples of [`BULLET_INDENT_QUANTUM_EMU`]:
///
/// ```text
///   sz   10  12  14  16  18  19  20  22  25  28  30  45  53  65  73
///   marL  1q  2q  2q  3q  3q  3q  4q  4q  4q  5q  5q  5q  5q  5q  5q
/// ```
///
/// `round(0.8 * size / q)` reproduces **fourteen of the fifteen**. The
/// one it misses is 10pt, where PowerPoint uses 1q and this gives 2q;
/// no single factor can fit both that point and 20pt's 4q under any
/// rounding, so something else changes below about 12pt and is left
/// unmodelled rather than papered over. A 10pt diagram label is 13
/// device px tall; every size this module's two layouts reach saturates
/// at the cap regardless.
const BULLET_INDENT_FACT: f64 = 0.8;

/// A box in frame-relative EMU: `(x, y, w, h)`.
type Box4 = (i64, i64, i64, i64);

/// One `dgm:pt type="pres"` — a shape PowerPoint intends to draw, with
/// everything about it except its geometry.
#[derive(Debug, Clone)]
struct PresNode {
    /// `@modelId`, the id `presParOf`/`presOf` connections reference.
    model_id: String,
    /// `dgm:prSet@presName` — the `dgm:layoutNode@name` this shape came
    /// from, and the join key against `layout1.xml`.
    pres_name: String,
    /// `dgm:prSet@presStyleLbl` — the `dgm:styleLbl` name to look up in
    /// both `colors1.xml` and `quickStyle1.xml`. `None` for a pure
    /// container node (`presStyleCnt="0"`, e.g. `composite`/`pillars`),
    /// which paints nothing itself.
    style_lbl: Option<String>,
    /// Child `presParOf` targets, already sorted by the connection's own
    /// `@srcOrd` so document order is layout order.
    children: Vec<usize>,
    /// The text this shape shows, resolved through `presOf` to a data
    /// point's own `dgm:t`. Empty for a shape that shows none.
    paragraphs: Vec<DiagramParagraph>,
}

/// One `dgm:constr`: a size or an edge offset, expressed as a multiple
/// of something else — one of the parent's own two dimensions, the
/// resolved font size, or a **sibling's** own resolved dimension.
#[derive(Debug, Clone, PartialEq)]
struct Constr {
    /// `@type` — `w`/`h`/`t`/`l`.
    kind: ConstrKind,
    /// `@refType` (plus `@refFor`/`@refForName`) — what `fact` multiplies.
    reference: ConstrRef,
    /// `@fact`, defaulting to `1.0` when absent (ECMA's own default).
    fact: f64,
    /// `@op="gte"` — a floor rather than an assignment. `hList3` has
    /// none; `BracketList+Icon` uses three of them to make the brace at
    /// least as tall as the taller of the two text boxes beside it.
    gte: bool,
}

/// What a [`Constr`]'s `fact` multiplies.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ConstrRef {
    /// `refType="w"`/`"h"` with no `refForName` — the **parent's** own
    /// width/height.
    Parent(RefDim),
    /// `refType="primFontSz"` — a length derived from a font size at
    /// [`EMU_PER_PRIM_FONT_SZ_POINT`].
    ///
    /// The payload is `@refForName`: **whose** font size, which is not
    /// always the constrained node's own. `BracketList+Icon` sizes the
    /// brace with `forName="bracket" refForName="parTx"`, and the brace
    /// declares no `primFontSz` of its own at all — so reading the
    /// constrained node's size here resolves nothing and the brace
    /// silently falls back to the whole row's height. (It did, until the
    /// brace was actually painted and showed a 427px bracket beside a
    /// 147px band.)
    PrimFontSz(Option<String>),
    /// `refType="w"`/`"h"` plus `refFor="ch" refForName="<name>"` — a
    /// **sibling's** own already-resolved width/height.
    Sibling(RefDim, String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConstrKind {
    Width,
    Height,
    Top,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RefDim {
    Width,
    Height,
}

/// The layout algorithms this module implements. Anything else makes
/// [`layout_alg`] return `None`, which refuses the whole diagram rather
/// than guessing at one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Alg {
    /// `composite` — children are placed independently, each by its own
    /// `t`/`l`/`w`/`h` constraints against this node's box.
    Composite,
    /// `lin` — children are laid end to end along one axis, which
    /// `dgm:param type="linDir"` names. See [`layout_children`].
    Linear(Axis),
    /// `tx` — a leaf that shows text. No children to place.
    Text,
    /// `sp` — a leaf that is pure shape/space. No children, no text.
    Space,
}

/// Which way a `lin` node stacks its children — `dgm:param
/// type="linDir"`, whose four values are `fromL`/`fromR` (horizontal)
/// and `fromT`/`fromB` (vertical), defaulting to `fromL`.
///
/// Only the forward directions are implemented; a `fromR`/`fromB` node
/// refuses the whole diagram rather than stacking backwards by
/// guesswork. Neither verified layout reaches one: both wrap their
/// direction choice in a `dgm:choose` whose `norm` (left-to-right)
/// branch is the forward one, and [`layout_alg`]'s first-match search
/// takes that branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    /// `fromL` — children left to right, each centred vertically.
    Horizontal,
    /// `fromT` — children top to bottom, each centred horizontally.
    Vertical,
}

/// Everything this module needs out of the four diagram parts, resolved
/// into one shape per drawable presentation node.
///
/// `frame_ext_emu` is the `p:graphicFrame`'s own `a:ext` — the box the
/// root `composite` node fills, and the thing every `refType="w"`/`"h"`
/// fraction below is ultimately a fraction of. Returned boxes are
/// **frame-relative**, the same convention
/// [`ResolvedDiagramShape::off_emu`] already documents for the drawing
/// part's own `a:xfrm`, so the caller anchors them identically.
///
/// Returns an empty vector — never a partial or approximated diagram —
/// when the layout is not one of [`SUPPORTED_LAYOUT_URIS`], when any node uses an
/// algorithm or constraint this module does not implement, or when the
/// data part carries no presentation tree at all.
#[allow(clippy::too_many_arguments)]
pub(crate) fn synthesize_diagram_shapes(
    data_tree: &RawTree,
    layout_tree: &RawTree,
    colors_tree: &RawTree,
    quick_style_tree: &RawTree,
    frame_ext_emu: (i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    theme_tree: Option<&RawTree>,
) -> Vec<ResolvedDiagramShape> {
    // The gate. Checked before anything else is read, so an unsupported
    // diagram costs one attribute lookup and produces nothing.
    let Some(layout_def) = find_first_by_local_name(layout_tree, layout_tree.root_index(), b"layoutDef")
    else {
        return Vec::new();
    };
    let Some(uri) = element_attr_utf8(layout_tree, layout_def, b"uniqueId") else {
        return Vec::new();
    };
    if !SUPPORTED_LAYOUT_URIS.contains(&uri.as_str()) {
        return Vec::new();
    }

    let (nodes, root) = match read_pres_tree(data_tree, layout_tree) {
        Some(v) => v,
        None => return Vec::new(),
    };

    // The root presentation node fills the frame exactly: `hList3`'s own
    // `composite` layout node declares no `w`/`h` of its own, and ECMA's
    // default for a root is the whole extent it was given.
    let mut placed: Vec<(usize, Box4)> = Vec::new();
    if !layout_children(
        layout_tree,
        &nodes,
        root,
        (0, 0, frame_ext_emu.0, frame_ext_emu.1),
        &mut placed,
    ) {
        return Vec::new(); // an unimplemented alg/constraint anywhere refuses everything
    }

    let mut out = Vec::new();
    for (idx, r#box) in placed {
        let node = &nodes[idx];
        // A container (`presStyleCnt="0"`, no `presStyleLbl`) exists only
        // to position its children; it has no shape of its own. Skipping
        // it is what keeps `composite`/`pillars` from painting two
        // invisible full-frame rectangles over everything.
        let Some(lbl) = node.style_lbl.as_deref() else {
            continue;
        };
        // The shape this layout node declares. **Read, not assumed** —
        // and a preset with no path in this engine paints NOTHING rather
        // than falling back to a rectangle: a 32x147px outlined
        // rectangle where PowerPoint draws a brace is exactly the
        // confidently-wrong output this module's gate exists to prevent.
        // Such a node still takes part in the layout, so its siblings
        // land where they belong; only its ink is withheld.
        let Some((kind, custom_path)) = shape_kind(layout_tree, &node.pres_name, r#box)
        else {
            continue;
        };
        // `quickStyle1.xml`'s `a:fillRef@idx="0"` is ECMA's "no fill"
        // style-matrix slot, the exact mirror of the `a:lnRef` check
        // below. `BracketList+Icon` uses it for both `revTx` (an
        // invisible box that exists only to position a label) and
        // `parChTrans1D1` (the brace, which is a stroke and nothing
        // else), and `colors1.xml` still names a `fillClrLst` colour for
        // each — so without this check both would paint a solid
        // rectangle PowerPoint does not draw.
        let fill = if style_label_fill_ref_idx(quick_style_tree, lbl) == Some(0) {
            None
        } else {
            style_label_color(colors_tree, lbl, b"fillClrLst", clr_map, scheme)
        };
        // `quickStyle1.xml`'s `a:lnRef@idx="0"` is ECMA's "no line" slot.
        // `hList3` uses it for `dkBgShp` (the roof and base bands, which
        // really do paint edge to edge with no outline) and `idx="2"` for
        // `node1`, so this single check is what keeps the roof from
        // gaining an outline PowerPoint does not draw.
        let ln_ref_idx = style_label_line_ref_idx(quick_style_tree, lbl);
        let line = if ln_ref_idx == Some(0) {
            None
        } else {
            style_label_color(colors_tree, lbl, b"linClrLst", clr_map, scheme)
        };
        // ...and that same `a:lnRef@idx` also names the theme
        // `a:lnStyleLst` entry the stroke's WIDTH comes from -- exactly
        // the two-step an ordinary `p:style/a:lnRef` already takes
        // through `line_style_slot_width`. `idx="2"` on both this
        // layout's stroked labels resolves to `w="25400"`, and that is
        // the width PowerPoint bakes into the `dsp:sp` it writes when it
        // re-materialises this fixture's drawing part -- so the value is
        // confirmed against PowerPoint's own output, not merely derived.
        let line_width_emu = line.and_then(|_| {
            let idx = u32::try_from(ln_ref_idx?).ok()?;
            line_style_slot_width(theme_tree?, idx)
        });
        // Text color: `colors1.xml`'s own `dgm:txFillClrLst` when it names
        // one, else `quickStyle1.xml`'s `a:fontRef` child color. `hList3`
        // authors the first for `dkBgShp` and the second for `node1`, so
        // both paths are exercised by the one fixture.
        let text_color = style_label_color(colors_tree, lbl, b"txFillClrLst", clr_map, scheme)
            .or_else(|| style_label_font_color(quick_style_tree, lbl, clr_map, scheme));

        // A node whose height is text-driven (`<dgm:rule type="h">`) does
        // **not** shrink its font to fit that height: the box was sized
        // to the font, so shrinking to fit is a loop that only ever
        // shrinks. `hList3` declares no `h` rule anywhere and keeps the
        // constraint-only fit unchanged.
        let sz = if layout_node_relaxes_height(layout_tree, &node.pres_name) {
            #[allow(clippy::cast_possible_truncation)]
            prim_font_sz_anywhere(layout_tree, &node.pres_name).map(|v| (v * 100.0).round() as i32)
        } else {
            fit_font_size_centipt(
                layout_tree,
                &node.pres_name,
                r#box.3,
                i64::try_from(node.paragraphs.len()).unwrap_or(1),
            )
        };
        // The layout's own `lMarg`/`rMarg`/`tMarg`/`bMarg`, now that a
        // label can be flush to one side rather than centred: `parTx`
        // right-aligns its number against `rMarg`, so an inset that is
        // wrong by 39px moves visible ink by 39px. For a `ctr`-aligned,
        // `ctr`-anchored label -- every `hList3` one -- equal opposite
        // insets cancel exactly, so reading them changes nothing there.
        #[allow(clippy::cast_precision_loss)]
        let margin_sz_pt = sz.map_or(0.0, |c| f64::from(c) / 100.0);
        let insets = TextInsets {
            l: side_margin_emu(layout_tree, &node.pres_name, b"lMarg", margin_sz_pt),
            r: side_margin_emu(layout_tree, &node.pres_name, b"rMarg", margin_sz_pt),
            t: side_margin_emu(layout_tree, &node.pres_name, b"tMarg", margin_sz_pt),
            b: side_margin_emu(layout_tree, &node.pres_name, b"bMarg", margin_sz_pt),
            ..TextInsets::default()
        };
        let bullet = paragraph_bullet(layout_tree, &node.pres_name, sz);
        let paragraphs = node
            .paragraphs
            .iter()
            .map(|para| DiagramParagraph {
                align: para.align,
                line_spacing_pct1000: para.line_spacing_pct1000,
                bullet,
                runs: para
                    .runs
                    .iter()
                    .map(|r| DiagramRun {
                        text: r.text.clone(),
                        // A directly authored `a:rPr@sz` still wins: it is
                        // an explicit size, not something the layout's own
                        // `primFontSz` constraint is entitled to override.
                        sz_centipt: r.sz_centipt.or(sz),
                    })
                    .collect(),
            })
            .collect();

        out.push(ResolvedDiagramShape {
            off_emu: (r#box.0, r#box.1),
            ext_emu: (r#box.2, r#box.3),
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
            // `shape_kind` above: the layout node's own `dgm:shape@type`
            // through the one shared preset table, with an unrecognised
            // preset refusing this shape outright rather than becoming a
            // rectangle.
            kind,
            custom_path,
            fill,
            fill_image_bytes: None,
            fill_image_grayscale: false,
            gradient: None,
            line,
            line_width_emu,
            text_color,
            // No drawing part means no `dsp:txXfrm` to read: the node's
            // own box IS its text box here.
            text_box_emu: None,
            // **`anchor: Center`.** Every text node of both verified
            // layouts anchors its label vertically centred, and that is
            // not an inference: PowerPoint's own re-materialised
            // `dsp:sp`s for both fixtures carry `a:bodyPr@anchor="ctr"`
            // on every one of them -- including `BracketList+Icon`'s
            // `parTx`, whose `dgm:alg type="tx"` declares no anchoring
            // parameter at all.
            //
            // The four margins are `insets` above, resolved from the
            // layout's own `lMarg`/`rMarg`/`tMarg`/`bMarg` constraints.
            text_insets: TextInsets {
                anchor: AnchorKind::Center,
                ..insets
            },
            paragraphs,
        });
    }
    out
}

/// Read `data1.xml`'s presentation tree: every `dgm:pt type="pres"`, wired
/// up by `dgm:cxn type="presParOf"` and given its text by `dgm:cxn
/// type="presOf"`.
///
/// Returns the node arena plus the index of the root — the one
/// presentation node that is never any `presParOf`'s destination. `None`
/// when there are no presentation points at all, or when the connections
/// do not yield exactly one root (a malformed or cyclic tree, which is
/// refused rather than repaired).
fn read_pres_tree(data_tree: &RawTree, layout_tree: &RawTree) -> Option<(Vec<PresNode>, usize)> {
    let pt_lst = find_first_by_local_name(data_tree, data_tree.root_index(), b"ptLst")?;
    let RawKind::Element { children, .. } = &data_tree.node(pt_lst).kind else {
        return None;
    };

    let mut nodes: Vec<PresNode> = Vec::new();
    // Data points keyed by modelId -> their own `dgm:t` element, so a
    // `presOf` can find the text. The element index rather than parsed
    // paragraphs, because a paragraph's default alignment is a property
    // of the *presentation* node showing it ([`tx_align`]) and that is
    // not known until the `presOf` connection is read below.
    let mut data_text: Vec<(String, usize)> = Vec::new();

    for &pt in children {
        let RawKind::Element { name, .. } = &data_tree.node(pt).kind else {
            continue;
        };
        if local_tag(name) != b"pt" {
            continue;
        }
        let Some(model_id) = element_attr_utf8(data_tree, pt, b"modelId") else {
            continue;
        };
        let pr_set = direct_child_by_local(data_tree, pt, b"prSet");
        let is_pres = element_attr_utf8(data_tree, pt, b"type").as_deref() == Some("pres");
        if is_pres {
            let Some(pr_set) = pr_set else { continue };
            let Some(pres_name) = element_attr_utf8(data_tree, pr_set, b"presName") else {
                continue;
            };
            nodes.push(PresNode {
                model_id,
                pres_name,
                style_lbl: element_attr_utf8(data_tree, pr_set, b"presStyleLbl"),
                children: Vec::new(),
                paragraphs: Vec::new(),
            });
        } else {
            // `dgm:t` has exactly an `a:bodyPr`/`a:lstStyle`/`a:p*` body —
            // the same grammar `dsp:txBody` has, so it is read by the same
            // reader rather than by a second copy of it.
            // A `dgm:t` paragraph authors no `a:pPr@algn` at all (this
            // fixture's are bare `<a:p><a:r>...`), so the default handed
            // in here is what every line of a synthesized diagram gets:
            // `ctr`, the `dgm:alg type="tx"` algorithm's own default
            // horizontal alignment. See `synthesize_diagram_shapes`'s own
            // `text_insets` comment for the evidence.
            // The 90% line spacing is the same default: a `dgm:t`
            // authors no `a:lnSpc` either, and PowerPoint's own diagram
            // engine puts `<a:spcPct val="90000"/>` on every paragraph of
            // every drawing part it generates
            // ([`DiagramParagraph::line_spacing_pct1000`]). Confirmed on
            // this very fixture: at 90% the `ctr`-anchored 65pt pillar
            // label's baseline lands within 0.3px of PowerPoint's own
            // export, where 100% lands 5px low.
            if let Some(t) = direct_child_by_local(data_tree, pt, b"t") {
                data_text.push((model_id, t));
            }
        }
    }
    if nodes.is_empty() {
        return None;
    }

    let index_of = |id: &str, nodes: &[PresNode]| nodes.iter().position(|n| n.model_id == id);

    let cxn_lst = find_first_by_local_name(data_tree, data_tree.root_index(), b"cxnLst")?;
    let RawKind::Element { children, .. } = &data_tree.node(cxn_lst).kind else {
        return None;
    };
    // `(parent, child, srcOrd)` collected first, then sorted: `dgm:cxn`
    // elements are not required to appear in `srcOrd` order, and for
    // `hList3` the ordering is what puts `pillar1` left of `pillarX`.
    let mut links: Vec<(usize, usize, i64)> = Vec::new();
    let mut has_parent = vec![false; nodes.len()];
    for &cxn in children {
        let RawKind::Element { name, .. } = &data_tree.node(cxn).kind else {
            continue;
        };
        if local_tag(name) != b"cxn" {
            continue;
        }
        let ty = element_attr_utf8(data_tree, cxn, b"type");
        let (Some(src), Some(dest)) = (
            element_attr_utf8(data_tree, cxn, b"srcId"),
            element_attr_utf8(data_tree, cxn, b"destId"),
        ) else {
            continue;
        };
        match ty.as_deref() {
            Some("presParOf") => {
                let (Some(p), Some(c)) = (index_of(&src, &nodes), index_of(&dest, &nodes)) else {
                    continue;
                };
                let ord = element_attr_utf8(data_tree, cxn, b"srcOrd")
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0);
                links.push((p, c, ord));
                has_parent[c] = true;
            }
            Some("presOf") => {
                // src is the DATA point, dest is the presentation node.
                let Some(d) = index_of(&dest, &nodes) else {
                    continue;
                };
                if let Some(&(_, t)) = data_text.iter().find(|(id, _)| *id == src) {
                    // The layout-derived alignment is the DEFAULT here,
                    // not an override: a `dgm:t` paragraph that authors
                    // its own `a:pPr@algn` still wins. Neither verified
                    // fixture authors one, which is precisely why it must
                    // not be overwritten on no evidence.
                    let paras = read_txbody_paragraphs(
                        data_tree,
                        t,
                        tx_align(layout_tree, &nodes[d].pres_name),
                        90_000,
                    );
                    if !paras.iter().all(|p| p.runs.is_empty()) {
                        nodes[d].paragraphs = paras;
                    }
                }
            }
            _ => {}
        }
    }
    links.sort_by_key(|&(p, _, ord)| (p, ord));
    for (p, c, _) in links {
        nodes[p].children.push(c);
    }

    let mut roots = (0..nodes.len()).filter(|&i| !has_parent[i]);
    let root = roots.next()?;
    if roots.next().is_some() {
        return None; // more than one root: not a tree this module will guess at
    }
    Some((nodes, root))
}

/// Place `parent`'s children inside `parent_box` and recurse, appending
/// `(node index, box)` for `parent` itself and everything under it.
///
/// Returns `false` — refusing the whole diagram — the moment any node
/// uses an algorithm or a constraint form this module does not implement.
/// The caller discards a partial result rather than painting it.
fn layout_children(
    layout_tree: &RawTree,
    nodes: &[PresNode],
    parent: usize,
    parent_box: Box4,
    out: &mut Vec<(usize, Box4)>,
) -> bool {
    out.push((parent, parent_box));
    let kids = &nodes[parent].children;
    if kids.is_empty() {
        return true;
    }
    let Some(alg) = layout_alg(layout_tree, &nodes[parent].pres_name) else {
        return false;
    };
    let boxes: Vec<Box4> = match alg {
        Alg::Text | Alg::Space => return false, // a leaf algorithm with children: unmodelled
        Alg::Composite => {
            // Each child independently positioned by the constraints the
            // PARENT declares for it (`for="ch" forName="<child>"`) —
            // ECMA puts a child's own size/offset in its parent's
            // `constrLst`, which is why the lookup is keyed on both names.
            let mut v = Vec::with_capacity(kids.len());
            for &k in kids {
                let cs = child_constraints(layout_tree, &nodes[k].pres_name);
                v.push(apply_constraints(parent_box, &cs));
            }
            v
        }
        Alg::Linear(axis) => linear_boxes(layout_tree, nodes, parent, parent_box, axis),
    };
    for (&k, b) in kids.iter().zip(boxes) {
        if !layout_children(layout_tree, nodes, k, b, out) {
            return false;
        }
    }
    true
}

/// The `lin` algorithm: give every child its own constrained extent
/// along the stacking axis and across it, then pack them end to end from
/// the parent's own start edge, each **centred** on the cross axis.
///
/// Three things this has to get right, all of them observable:
///
/// * **Unequal, `fact`-driven extents.** `BracketList+Icon`'s row
///   declares `w` factors 0.25 / 0.05 / 0.02 / 0.68 for its four
///   children, which sum to exactly 1. `hList3`'s row instead declares
///   `refType="w"` with no `fact` for *both* of its children, i.e. each
///   asks for the whole row, summing to 2. One rule covers both: scale
///   every request by `parent / sum(requests)` — which leaves the first
///   layout untouched and divides the second in half, exactly the equal
///   division this function used to special-case.
/// * **Cross-axis centring.** PowerPoint's own re-materialised geometry
///   for `lo_sd_vertical-bracket-list` puts all three of that row's
///   boxes' centres on the frame's own vertical centre (2032000 EMU of
///   4064000) despite their three different heights. `hList3`'s children
///   are full-height, for which centring is the identity, so this
///   generalises that layout rather than changing it.
/// * **`op="gte"` between siblings.** The brace's height is `>=` both
///   text boxes'. Resolved by a bounded fixed-point sweep (a chain of
///   `gte`s can be as long as the sibling list), never by assuming an
///   order.
fn linear_boxes(
    layout_tree: &RawTree,
    nodes: &[PresNode],
    parent: usize,
    parent_box: Box4,
    axis: Axis,
) -> Vec<Box4> {
    let kids = &nodes[parent].children;
    let (parent_along, parent_cross) = match axis {
        Axis::Horizontal => (parent_box.2, parent_box.3),
        Axis::Vertical => (parent_box.3, parent_box.2),
    };
    let (along_kind, cross_kind) = match axis {
        Axis::Horizontal => (ConstrKind::Width, ConstrKind::Height),
        Axis::Vertical => (ConstrKind::Height, ConstrKind::Width),
    };

    let all: Vec<Vec<Constr>> = kids
        .iter()
        .map(|&k| child_constraints(layout_tree, &nodes[k].pres_name))
        .collect();

    let mut along: Vec<i64> = Vec::with_capacity(kids.len());
    let mut cross: Vec<i64> = Vec::with_capacity(kids.len());
    for (i, &k) in kids.iter().enumerate() {
        let name = nodes[k].pres_name.as_str();
        let sz_pt = prim_font_sz_anywhere(layout_tree, name);
        along.push(
            direct_extent(layout_tree, &all[i], along_kind, parent_box, name)
                .unwrap_or(parent_along),
        );
        let mut c = direct_extent(layout_tree, &all[i], cross_kind, parent_box, name)
            .unwrap_or(parent_cross);
        // `<dgm:rule type="h" val="INF"/>`: this node's height constraint
        // yields to its own text. That rule is the whole mechanism by
        // which a list row grows for the label inside it, and it is what
        // separates the two verified layouts -- `hList3` declares no `h`
        // rule anywhere, so no box of it is text-driven and nothing about
        // it moves.
        if cross_kind == ConstrKind::Height
            && layout_node_relaxes_height(layout_tree, &nodes[k].pres_name)
        {
            c = c.max(text_height_requirement_emu(
                layout_tree,
                &nodes[k],
                sz_pt,
            ));
        }
        cross.push(c);
    }

    // `op="gte"` floors between siblings, swept to a fixed point.
    for _ in 0..kids.len() {
        let before = cross.clone();
        for i in 0..kids.len() {
            for c in all[i].iter().filter(|c| c.gte && c.kind == cross_kind) {
                let ConstrRef::Sibling(dim, name) = &c.reference else {
                    continue;
                };
                let Some(j) = kids.iter().position(|&k| nodes[k].pres_name == *name) else {
                    continue;
                };
                let source = match (dim, axis) {
                    (RefDim::Height, Axis::Horizontal) | (RefDim::Width, Axis::Vertical) => cross[j],
                    _ => along[j],
                };
                #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
                let floor = (source as f64 * c.fact).round() as i64;
                cross[i] = cross[i].max(floor);
            }
        }
        if cross == before {
            break;
        }
    }

    // Pack along the axis, scaling the requests to the parent's own
    // extent. Positions are accumulated from the running SUM rather than
    // from each scaled width, so rounding cannot drift across a row.
    let total: i64 = along.iter().sum();
    let mut edges: Vec<i64> = Vec::with_capacity(kids.len() + 1);
    let mut running = 0i64;
    edges.push(0);
    for a in &along {
        running = running.saturating_add(*a);
        edges.push(if total > 0 {
            i64::try_from(i128::from(running) * i128::from(parent_along) / i128::from(total))
                .unwrap_or(parent_along)
        } else {
            0
        });
    }

    (0..kids.len())
        .map(|i| {
            let start = edges[i];
            let extent = edges[i + 1] - edges[i];
            let off_cross = (parent_cross - cross[i]) / 2;
            match axis {
                Axis::Horizontal => (
                    parent_box.0 + start,
                    parent_box.1 + off_cross,
                    extent,
                    cross[i],
                ),
                Axis::Vertical => (
                    parent_box.0 + off_cross,
                    parent_box.1 + start,
                    cross[i],
                    extent,
                ),
            }
        })
        .collect()
}

/// One dimension of a child, from the non-`gte` constraints declared
/// for it. `None` when none of them names this dimension, which leaves
/// ECMA's own default (the parent's own extent) to the caller.
///
/// `own_name` is only the fallback subject of a `primFontSz` reference
/// that names no `@refForName` of its own.
fn direct_extent(
    layout_tree: &RawTree,
    cs: &[Constr],
    kind: ConstrKind,
    parent_box: Box4,
    own_name: &str,
) -> Option<i64> {
    let mut out = None;
    for c in cs.iter().filter(|c| c.kind == kind && !c.gte) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let v = match &c.reference {
            ConstrRef::Parent(RefDim::Width) => (parent_box.2 as f64 * c.fact).round() as i64,
            ConstrRef::Parent(RefDim::Height) => (parent_box.3 as f64 * c.fact).round() as i64,
            ConstrRef::PrimFontSz(ref_for) => {
                let who = ref_for.as_deref().unwrap_or(own_name);
                let sz = prim_font_sz_anywhere(layout_tree, who)?;
                (sz * c.fact * EMU_PER_PRIM_FONT_SZ_POINT).round() as i64
            }
            // A sibling reference without `gte` would be a plain
            // equality this module has no evidence for; left to the
            // caller's default rather than guessed at.
            ConstrRef::Sibling(..) => continue,
        };
        out = Some(v);
    }
    out
}

/// The height this node's own text needs: its top and bottom margins
/// plus one line box per paragraph.
///
/// The line box is the **same** model
/// [`crate::render::diagram_shape_glyph_runs`] already places text with —
/// `lnSpc% * (winAscent + winDescent) * size`, the bundled font's own
/// OS/2 metrics — so a box sized here is a box that box's own text
/// exactly fills. Measured against PowerPoint's own re-materialised
/// geometry for `lo_sd_vertical-bracket-list`: predicted 1402221 EMU for
/// the `desTx` band against PowerPoint's 1407656, a gap of 0.57 device
/// px at 96 dpi.
///
/// **No wrapping.** Every paragraph counts as exactly one line: this
/// module measures no glyph, so it cannot know a run is too wide for its
/// box. PowerPoint answers that by *shrinking the font* (a probe with
/// ten digits in place of one drops 65pt to 19pt), which is the metric
/// half of autofit [`fit_font_size_centipt`] already discloses it does
/// not implement.
fn text_height_requirement_emu(
    layout_tree: &RawTree,
    node: &PresNode,
    sz_pt: Option<f64>,
) -> i64 {
    let lines = i64::try_from(node.paragraphs.len()).unwrap_or(0);
    if lines == 0 {
        return 0;
    }
    let Some(sz_pt) = sz_pt else { return 0 };
    let margins = side_margin_emu(layout_tree, &node.pres_name, b"tMarg", sz_pt)
        + side_margin_emu(layout_tree, &node.pres_name, b"bMarg", sz_pt);
    let Some((asc, desc)) = win_ascent_descent_ratios_pct1000(CARLITO_REGULAR) else {
        return margins;
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let size_emu = (sz_pt * EMU_PER_POINT).round() as i64;
    // `DiagramParagraph::line_spacing_pct1000`'s own 90% default: every
    // `a:pPr` in every SmartArt drawing part in this corpus authors it,
    // and a `dgm:t` that authors none gets the same engine default.
    let line = i128::from(size_emu) * i128::from(asc + desc) * 90_000 / 100_000 / 100_000;
    margins + i64::try_from(i128::from(lines) * line).unwrap_or(0)
}

/// One `dgm:constr type="{side}"` declared **on** the layout node called
/// `name` (`@for` absent, i.e. "for myself"), in EMU. Falls back to
/// [`DEFAULT_TX_SIDE_MARGIN_FACT`] for an undeclared `lMarg`/`rMarg` and
/// to zero for an undeclared `tMarg`/`bMarg`.
///
/// The two fallbacks differ because only the first is measured: an
/// undeclared side margin comes back as `0.56 * primFontSz`
/// ([`DEFAULT_TX_SIDE_MARGIN_FACT`] has the probe), while every node in
/// both verified layouts declares its own `tMarg`/`bMarg`, so an
/// undeclared one has no measurement behind it and stays zero rather
/// than becoming a fabricated number.
fn side_margin_emu(layout_tree: &RawTree, name: &str, side: &[u8], sz_pt: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let v = (side_margin_fact(layout_tree, name, side) * sz_pt * EMU_PER_POINT).round() as i64;
    v
}

/// [`side_margin_emu`]'s own factor, before it is multiplied by a size.
///
/// Needed on its own by [`fit_font_size_centipt`]: the margins that
/// bound a text fit are themselves multiples of the size being solved
/// for, so the fit is an equation in the FACTORS, not in any particular
/// size's EMU.
fn side_margin_fact(layout_tree: &RawTree, name: &str, side: &[u8]) -> f64 {
    let declared = layout_node_by_name(layout_tree, name)
        .and_then(|n| direct_child_by_local(layout_tree, n, b"constrLst"))
        .and_then(|list| {
            let RawKind::Element { children, .. } = &layout_tree.node(list).kind else {
                return None;
            };
            children.iter().copied().find(|&c| {
                element_attr_utf8(layout_tree, c, b"type").as_deref()
                    == std::str::from_utf8(side).ok()
                    && element_attr_utf8(layout_tree, c, b"for").is_none()
            })
        })
        .and_then(|c| element_attr_utf8(layout_tree, c, b"fact"))
        .and_then(|f| f.parse::<f64>().ok());
    match declared {
        Some(f) => f,
        None if side == b"lMarg" || side == b"rMarg" => DEFAULT_TX_SIDE_MARGIN_FACT,
        None => 0.0,
    }
}

/// The bullet a text node's paragraphs carry, or `None` for an
/// unbulleted one.
///
/// A `dgm:alg type="tx"` node turns bullets on with `<dgm:param
/// type="stBulletLvl" val="N"/>` — "bullet outline levels N and
/// deeper". `BracketList+Icon`'s `desTx` declares `val="1"` and shows
/// **descendant** text, which PowerPoint writes back at `lvl="1"`, so it
/// is bulleted; its `parTx` declares no such param and comes back
/// `<a:buNone/>`. Raising the same param to `val="9"` in a round-trip
/// turns the mark off while changing nothing else, which is what pins
/// the comparison as `level >= stBulletLvl` rather than mere presence.
///
/// Only a `des`-axis node's own first descendant level (1) is modelled;
/// a deeper outline would need per-point depth this module does not
/// track, and gets no bullet rather than a guessed one.
fn paragraph_bullet(layout_tree: &RawTree, name: &str, sz_centipt: Option<i32>) -> Option<DiagramBullet> {
    let node = layout_node_by_name(layout_tree, name)?;
    if direct_child_by_local(layout_tree, node, b"presOf")
        .and_then(|p| element_attr_utf8(layout_tree, p, b"axis"))
        .as_deref()
        != Some("des")
    {
        return None;
    }
    let alg = find_first_by_local_name(layout_tree, node, b"alg")?;
    let start_lvl = alg_param(layout_tree, alg, "stBulletLvl")?
        .parse::<i64>()
        .ok()?;
    if start_lvl > 1 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let sz_pt = f64::from(sz_centipt?) / 100.0;
    #[allow(clippy::cast_possible_truncation)]
    let quantised = ((BULLET_INDENT_FACT * sz_pt * EMU_PER_POINT / BULLET_INDENT_QUANTUM_EMU)
        .round()
        * BULLET_INDENT_QUANTUM_EMU)
        .round() as i64;
    Some(DiagramBullet {
        ch: DIAGRAM_BULLET_CHAR,
        mar_l_emu: quantised.clamp(0, BULLET_INDENT_CAP_EMU),
    })
}

/// Whether the layout node called `name` carries `<dgm:rule type="h">` —
/// ECMA's own "this height constraint may be relaxed" marker, which for
/// a text node means "grow to fit the label".
fn layout_node_relaxes_height(layout_tree: &RawTree, name: &str) -> bool {
    let Some(node) = layout_node_by_name(layout_tree, name) else {
        return false;
    };
    let Some(list) = direct_child_by_local(layout_tree, node, b"ruleLst") else {
        return false;
    };
    let RawKind::Element { children, .. } = &layout_tree.node(list).kind else {
        return false;
    };
    children
        .iter()
        .any(|&c| element_attr_utf8(layout_tree, c, b"type").as_deref() == Some("h"))
}

/// `parent_box` narrowed by one child's own constraint set. An absent
/// constraint takes ECMA's own default: full width, full height, flush to
/// the parent's top-left.
fn apply_constraints(parent_box: Box4, cs: &[Constr]) -> Box4 {
    let (px, py, pw, ph) = parent_box;
    let (mut w, mut h, mut t, mut l) = (pw, ph, 0i64, 0i64);
    for c in cs.iter().filter(|c| !c.gte) {
        let base = match &c.reference {
            ConstrRef::Parent(RefDim::Width) => pw,
            ConstrRef::Parent(RefDim::Height) => ph,
            // `composite` is `hList3`'s root and only `hList3`'s root,
            // and every constraint it declares is a parent fraction. A
            // font-size or sibling reference here is left to the ECMA
            // default rather than modelled on no evidence.
            ConstrRef::PrimFontSz(..) | ConstrRef::Sibling(..) => continue,
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let v = (base as f64 * c.fact).round() as i64;
        match c.kind {
            ConstrKind::Width => w = v,
            ConstrKind::Height => h = v,
            ConstrKind::Top => t = v,
            ConstrKind::Left => l = v,
        }
    }
    (px + l, py + t, w, h)
}

/// Find `<dgm:layoutNode name="{name}">` anywhere in the layout
/// definition. Layout node names are unique within a `dgm:layoutDef`, so
/// a first-match search is exact rather than merely convenient.
fn layout_node_by_name(layout_tree: &RawTree, name: &str) -> Option<usize> {
    fn walk(tree: &RawTree, node: usize, name: &str) -> Option<usize> {
        let RawKind::Element {
            name: elem, children, ..
        } = &tree.node(node).kind
        else {
            return None;
        };
        if local_tag(elem) == b"layoutNode"
            && element_attr_utf8(tree, node, b"name").as_deref() == Some(name)
        {
            return Some(node);
        }
        children.iter().find_map(|&c| walk(tree, c, name))
    }
    walk(layout_tree, layout_tree.root_index(), name)
}

/// The `dgm:alg@type` of the layout node called `name`, mapped to the
/// four algorithms this module implements. `None` for any other
/// algorithm — including the `hierRoot`/`hierChild`/`conn` family an
/// org chart needs — which refuses the whole diagram.
///
/// A `dgm:choose`/`dgm:if` wrapper around the algorithm (as `hList3`'s
/// own `pillars` node has, selecting `linDir` by text direction) is
/// searched through: both branches of that particular choice are `lin`,
/// and a first-match search finds the `norm`/left-to-right one, which is
/// the branch this module implements.
fn layout_alg(layout_tree: &RawTree, name: &str) -> Option<Alg> {
    let node = layout_node_by_name(layout_tree, name)?;
    let alg = find_first_by_local_name(layout_tree, node, b"alg")?;
    match element_attr_utf8(layout_tree, alg, b"type")?.as_str() {
        "composite" => Some(Alg::Composite),
        // `linDir` is a `dgm:param` child of the `dgm:alg` element
        // itself, so it is read off the very branch of the `dgm:choose`
        // that was selected above, never off the other one. Absent means
        // ECMA's own `fromL`.
        "lin" => match alg_param(layout_tree, alg, "linDir").as_deref() {
            None | Some("fromL") => Some(Alg::Linear(Axis::Horizontal)),
            Some("fromT") => Some(Alg::Linear(Axis::Vertical)),
            _ => None,
        },
        "tx" => Some(Alg::Text),
        "sp" => Some(Alg::Space),
        _ => None,
    }
}

/// `<dgm:param type="{name}" val="...">`'s `@val`, from the direct
/// children of one `dgm:alg` element.
fn alg_param(layout_tree: &RawTree, alg: usize, name: &str) -> Option<String> {
    let RawKind::Element { children, .. } = &layout_tree.node(alg).kind else {
        return None;
    };
    children.iter().copied().find_map(|c| {
        (local_tag(match &layout_tree.node(c).kind {
            RawKind::Element { name, .. } => name,
            _ => return None,
        }) == b"param"
            && element_attr_utf8(layout_tree, c, b"type").as_deref() == Some(name))
        .then(|| element_attr_utf8(layout_tree, c, b"val"))
        .flatten()
    })
}

/// The horizontal alignment a `dgm:alg type="tx"` node gives its text.
///
/// The `tx` algorithm has two separate alignment parameters and which
/// one applies is decided by the node's own `dgm:presOf@axis`:
/// `desTxLTRAlign` (default `l`) for a node showing **descendant** text,
/// `parTxLTRAlign` (default `ctr`) for anything else. Both verified
/// layouts confirm the split against PowerPoint's own output:
/// `BracketList+Icon`'s `parTx` (`axis="self"`, explicit
/// `parTxLTRAlign="r"`) comes back `algn="r"` and its `desTx`
/// (`axis="des"`, no param) comes back `algn="l"`, while all three
/// `hList3` labels — `axis="self"` and the compound
/// `axis="ch desOrSelf"`, neither of them a plain `des` — come back
/// centred.
fn tx_align(layout_tree: &RawTree, name: &str) -> AlignKind {
    let Some(node) = layout_node_by_name(layout_tree, name) else {
        return AlignKind::Center;
    };
    let descendant_text = direct_child_by_local(layout_tree, node, b"presOf")
        .and_then(|p| element_attr_utf8(layout_tree, p, b"axis"))
        .as_deref()
        == Some("des");
    let param = find_first_by_local_name(layout_tree, node, b"alg").and_then(|alg| {
        alg_param(
            layout_tree,
            alg,
            if descendant_text {
                "desTxLTRAlign"
            } else {
                "parTxLTRAlign"
            },
        )
    });
    match param.as_deref() {
        Some("l") => AlignKind::Left,
        Some("r") => AlignKind::Right,
        Some("ctr") => AlignKind::Center,
        _ if descendant_text => AlignKind::Left,
        _ => AlignKind::Center,
    }
}

/// Every constraint declared anywhere in the layout definition *for* the
/// node named `child` — every `<dgm:constr for="ch"|"des"
/// forName="{child}">` whose `@type` and `@refType` this module models.
///
/// **Not scoped to the child's own parent, and it cannot be.** ECMA lets
/// an *ancestor* declare a descendant's constraint with `for="des"`, and
/// `BracketList+Icon`'s root does exactly that for all three heights in
/// the row two levels below it. `dgm:layoutNode@name` is unique within a
/// `dgm:layoutDef` — the same uniqueness [`prim_font_sz_anywhere`]
/// already relies on — so a whole-definition search for one `forName`
/// finds exactly the constraints an ancestor walk would have, without
/// needing a parent link the raw tree does not carry. It changes nothing
/// for `hList3`, whose every geometry constraint is declared by the
/// node's own parent.
///
/// A constraint form outside the modelled set is skipped rather than
/// refused: `hList3`'s `primFontSz` entries live in these same lists and
/// are read separately by [`fit_font_size_centipt`], so treating an
/// unmodelled *geometry* constraint as fatal would refuse the layout
/// this module exists to draw. What is genuinely unmodelled — a whole
/// algorithm — is caught by [`layout_alg`] instead.
fn child_constraints(layout_tree: &RawTree, child: &str) -> Vec<Constr> {
    let mut nodes = Vec::new();
    collect_constrs_for(layout_tree, layout_tree.root_index(), child, &mut nodes);
    let mut out = Vec::new();
    for c in nodes {
        let Some(kind) = element_attr_utf8(layout_tree, c, b"type").and_then(|t| match t.as_str() {
            "w" => Some(ConstrKind::Width),
            "h" => Some(ConstrKind::Height),
            "t" => Some(ConstrKind::Top),
            "l" => Some(ConstrKind::Left),
            _ => None,
        }) else {
            continue;
        };
        let ref_type = element_attr_utf8(layout_tree, c, b"refType");
        let ref_for_name = element_attr_utf8(layout_tree, c, b"refForName");
        let reference = match (ref_type.as_deref(), ref_for_name) {
            (Some("w"), None) => ConstrRef::Parent(RefDim::Width),
            (Some("h"), None) => ConstrRef::Parent(RefDim::Height),
            (Some("w"), Some(n)) => ConstrRef::Sibling(RefDim::Width, n),
            (Some("h"), Some(n)) => ConstrRef::Sibling(RefDim::Height, n),
            (Some("primFontSz"), rf) => ConstrRef::PrimFontSz(rf),
            _ => continue,
        };
        let fact = element_attr_utf8(layout_tree, c, b"fact")
            .and_then(|f| f.parse::<f64>().ok())
            .unwrap_or(1.0);
        out.push(Constr {
            kind,
            reference,
            fact,
            gte: element_attr_utf8(layout_tree, c, b"op").as_deref() == Some("gte"),
        });
    }
    out
}

/// Every `<dgm:constr for="ch"|"des" forName="{child}">` element in the
/// definition, in document order (outermost `constrLst` first, which is
/// the order [`direct_extent`]'s last-wins rule depends on).
fn collect_constrs_for(tree: &RawTree, node: usize, child: &str, out: &mut Vec<usize>) {
    let RawKind::Element { name, children, .. } = &tree.node(node).kind else {
        return;
    };
    if local_tag(name) == b"constr"
        && element_attr_utf8(tree, node, b"forName").as_deref() == Some(child)
        && matches!(
            element_attr_utf8(tree, node, b"for").as_deref(),
            Some("ch") | Some("des")
        )
    {
        out.push(node);
        return;
    }
    for &c in children {
        collect_constrs_for(tree, c, child, out);
    }
}

/// The font size for the shape named `pres_name`, in hundredths of a
/// point, or `None` when the layout declares no `primFontSz` for it.
///
/// PowerPoint starts from the declared `primFontSz` and shrinks until
/// the text fits its box, down to the `dgm:rule type="primFontSz"
/// val="5"` floor. The bound it shrinks against is the **same** line
/// model [`text_height_requirement_emu`] sizes a text-driven box with,
/// and [`crate::render::diagram_shape_glyph_runs`] paints text with:
/// `n_lines * lnSpc * (winAscent + winDescent) * size` plus the layout's
/// own `tMarg`/`bMarg`, all of which are themselves multiples of the
/// size being solved for — so the fit is one division by a factor, and
/// the answer is **floored to a whole point**.
///
/// **Measured, not assumed.** Driving `lo_sd_table-list`'s graphic frame
/// through six extents and reading back the `sz` PowerPoint itself wrote
/// into the drawing part it re-materialises:
///
/// ```text
///   roof box   this bound   PowerPoint   floor   round
///    48.0pt      28.258        28pt        28      28
///    72.0pt      42.387        42pt        42      42
///    84.0pt      49.452        49pt        49      49
///    96.0pt      56.516        56pt        56      57  <- round is wrong
///   108.0pt      63.581        63pt        63      64  <- round is wrong
///   120.0pt      70.645        65pt (capped at the declared primFontSz)
///   144.0pt      84.774        65pt (capped)
/// ```
///
/// Seven for seven on `floor`, and the declared-size cap confirmed
/// twice. The previous bound here was a flat `1.8 * size <= box_h`,
/// standing in for "1.2 em plus two 0.3-em margins"; it lands 53pt on
/// that 96pt box where PowerPoint lands 56, and the commit that
/// introduced it recorded PowerPoint's choice as "about 47pt" — inferred
/// from ink rather than read, and wrong in the other direction.
///
/// Still no glyph is measured, so a run too *wide* for its box is not
/// shrunk (PowerPoint drops 65pt to 19pt for a ten-digit label) — see
/// the module doc comment.
fn fit_font_size_centipt(
    layout_tree: &RawTree,
    pres_name: &str,
    box_h_emu: i64,
    lines: i64,
) -> Option<i32> {
    // `primFontSz` for a node is declared by an ANCESTOR of it, as
    // `for="ch"`/`for="des"` plus `forName="<this node>"` -- both forms
    // appear in `hList3`. `dgm:layoutNode@name` is unique within a
    // `dgm:layoutDef`, so the constraint that names this node is unique
    // too, and scanning the whole definition for it finds exactly the
    // one an ancestor walk would have found -- without needing a parent
    // link the raw tree does not carry.
    let declared = prim_font_sz_anywhere(layout_tree, pres_name)?;
    #[allow(clippy::cast_precision_loss)]
    let box_h_pt = box_h_emu as f64 / EMU_PER_POINT;
    let Some((asc, desc)) = win_ascent_descent_ratios_pct1000(CARLITO_REGULAR) else {
        return None;
    };
    // Per point of the size being solved for: two margins plus one line
    // box per paragraph.
    #[allow(clippy::cast_precision_loss)]
    let per_pt = side_margin_fact(layout_tree, pres_name, b"tMarg")
        + side_margin_fact(layout_tree, pres_name, b"bMarg")
        + (lines.max(1) as f64) * 0.9 * ((asc + desc) as f64 / 100_000.0);
    if per_pt <= 0.0 {
        return None;
    }
    let fitted = (box_h_pt / per_pt).floor().min(declared).max(5.0);
    #[allow(clippy::cast_possible_truncation)]
    Some((fitted * 100.0).round() as i32)
}

/// The `val` of the one `<dgm:constr type="primFontSz" forName="{name}"
/// val="...">` anywhere in the layout definition.
///
/// A constraint carrying a literal `val` gives its value directly. A
/// constraint carrying `refType="primFontSz" refForName="<other>"
/// op="equ"` instead -- "the same size that other node got" -- is
/// followed to that other node, which is how `hList3` gives every
/// `pillarX` the size it declared once for `pillar1`. Without that hop
/// `pillarX` resolves no size at all and its text renders at the
/// engine's default while `pillar1`'s renders at 65pt, which is exactly
/// what the first render of this fixture showed.
///
/// `depth` bounds the reference chain so a file whose constraints
/// reference each other in a cycle terminates with `None` rather than
/// recursing forever.
fn prim_font_sz_anywhere(layout_tree: &RawTree, for_name: &str) -> Option<f64> {
    prim_font_sz_resolved(layout_tree, for_name, 4)
}

fn prim_font_sz_resolved(layout_tree: &RawTree, for_name: &str, depth: u8) -> Option<f64> {
    if depth == 0 {
        return None;
    }
    let found = find_prim_font_sz_constr(layout_tree, layout_tree.root_index(), for_name)?;
    if let Some(v) = element_attr_utf8(layout_tree, found, b"val").and_then(|v| v.parse::<f64>().ok())
    {
        return Some(v);
    }
    if element_attr_utf8(layout_tree, found, b"refType").as_deref() != Some("primFontSz") {
        return None;
    }
    let target = element_attr_utf8(layout_tree, found, b"refForName")?;
    prim_font_sz_resolved(layout_tree, &target, depth - 1)
}

/// The `<dgm:constr type="primFontSz" forName="{for_name}">` node itself,
/// wherever in the layout definition it is declared.
fn find_prim_font_sz_constr(tree: &RawTree, node: usize, for_name: &str) -> Option<usize> {
    let RawKind::Element { name, children, .. } = &tree.node(node).kind else {
        return None;
    };
    if local_tag(name) == b"constr"
        && element_attr_utf8(tree, node, b"type").as_deref() == Some("primFontSz")
        && element_attr_utf8(tree, node, b"forName").as_deref() == Some(for_name)
    {
        return Some(node);
    }
    children
        .iter()
        .find_map(|&c| find_prim_font_sz_constr(tree, c, for_name))
}

/// `<dgm:styleLbl name="{lbl}">`'s first color in the list named `list`
/// (`fillClrLst`/`linClrLst`/`txFillClrLst`), resolved through the same
/// [`resolve_scheme_color_name`] + [`apply_color_transforms`] chain every
/// other color in this engine goes through.
///
/// Only the list's **first** entry is read. ECMA lets a color list cycle
/// across siblings via `meth`/`presStyleIdx`, but every list this layout's
/// own `colors1.xml` authors holds exactly one color with `meth="repeat"`,
/// where every index resolves to that same single color — so the cycling
/// machinery would be untested code. A list with two or more entries
/// would need it; this returns the first, which is what `repeat` gives
/// for index 0 and a disclosed narrowing for anything else.
fn style_label_color(
    colors_tree: &RawTree,
    lbl: &str,
    list: &[u8],
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let node = style_label_node(colors_tree, lbl)?;
    let lst = direct_child_by_local(colors_tree, node, list)?;
    let RawKind::Element { children, .. } = &colors_tree.node(lst).kind else {
        return None;
    };
    let first = *children.first()?;
    let span = colors_tree.bytes(colors_tree.node(first).span);
    resolve_color_span(std::str::from_utf8(span).ok()?, clr_map, scheme)
}

/// `<dgm:styleLbl name="{lbl}">/dgm:style/a:fontRef`'s own color child,
/// the fallback text color when `colors1.xml` names none.
fn style_label_font_color(
    quick_style_tree: &RawTree,
    lbl: &str,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let node = style_label_node(quick_style_tree, lbl)?;
    let style = direct_child_by_local(quick_style_tree, node, b"style")?;
    let font_ref = direct_child_by_local(quick_style_tree, style, b"fontRef")?;
    let span = quick_style_tree.bytes(quick_style_tree.node(font_ref).span);
    resolve_color_span(std::str::from_utf8(span).ok()?, clr_map, scheme)
}

/// The `PathKind` for the layout node called `name`, from its own
/// `<dgm:shape @type>` through the one shared preset table
/// ([`crate::shape_kind::preset_name_kind`]).
///
/// `None` — paint nothing at all — for a preset name the table does not
/// recognise. [`preset_name_kind`] answers `Rect` for anything unknown,
/// which is the right *fallback* for a `dsp:sp` whose geometry
/// PowerPoint already resolved but the wrong one here: this module is
/// deciding what to draw, and drawing a rectangle where PowerPoint draws
/// a `leftBrace` is a confidently wrong diagram. The test is
/// deliberately "the table returned `Rect` for something not literally
/// named `rect`", so a preset that genuinely *is* a rectangle under
/// another name (`flowChartProcess`) is withheld too — an error in the
/// conservative direction, and one no verified layout reaches.
///
/// A node with no `dgm:shape` at all, or one with no `@type`, keeps
/// `Rect` — the same honest default the drawing-part path documents for
/// an absent `a:prstGeom`.
fn shape_kind(
    layout_tree: &RawTree,
    name: &str,
    r#box: Box4,
) -> Option<(PathKind, Option<CustomPath>)> {
    let Some(node) = layout_node_by_name(layout_tree, name) else {
        return Some((PathKind::Rect, None));
    };
    let Some(shape) = find_first_by_local_name(layout_tree, node, b"shape") else {
        return Some((PathKind::Rect, None));
    };
    let Some(prst) = element_attr_utf8(layout_tree, shape, b"type") else {
        return Some((PathKind::Rect, None));
    };
    if prst == "leftBrace" {
        // `leftBrace` has no `PathKind` of its own: it paints as this
        // shape’s own `CustomPolygon`, which only `diagram_paint_additions`
        // can key, because that variant indexes the `custom_paths` side
        // table by an `ObjectId` not assigned until then. `PathKind::Rect`
        // here is inert -- `ResolvedDiagramShape::custom_path` takes
        // precedence wherever it is `Some`, and that field’s own doc
        // comment records the contract.
        return left_brace_polyline(layout_tree, shape, r#box)
            .map(|path| (PathKind::Rect, Some(path)));
    }
    match crate::shape_kind::preset_name_kind(&prst, "") {
        PathKind::Rect if prst != "rect" => None,
        kind => Some((kind, None)),
    }
}

/// How many straight segments each of `leftBrace`'s four quarter-arcs is
/// flattened into. At this fixture's 32x147 device-pixel brace the
/// horizontal radius is 16px, so the worst-case sagitta is
/// `r * (1 - cos(90/8/2 deg))` = 0.08px — under a tenth of a pixel, and
/// well inside the rasteriser's own antialiasing.
const BRACE_ARC_SEGMENTS: usize = 8;

/// ECMA-376's `leftBrace` preset, evaluated for one box and flattened
/// into the stroke-only open polyline [`PathKind::CustomPolygon`]
/// already paints for a callout's leader line.
///
/// The preset is two `a:lnTo`s and four quarter `a:arcTo`s, and its
/// guide list is followed literally:
///
/// ```text
/// a2 = pin 0 adj2 100000     y1 = ss * a1 / 100000
/// q3 = min(100000-a2, a2)/2  y3 = h * a2 / 100000
/// maxAdj1 = q3 * h / ss      y4 = y3 + y1
/// a1 = pin 0 adj1 maxAdj1    ss = min(w, h),  wd2 = w/2
/// ```
///
/// with the path `(r,b)` -> arc -> `(hc,y4)` -> arc -> arc ->
/// `(hc,y1)` -> arc -> `(r,t)`. Each `a:arcTo` is resolved the way
/// ECMA defines it: the ellipse centre is placed so the current point
/// sits at `stAng` on radii `(wR, hR)`, then the sweep runs to
/// `stAng + swAng`.
///
/// **Checked landmark by landmark against PowerPoint's own export of
/// this fixture** rather than trusted from the algebra: at `adj1=0.35`
/// in a 32x147px box that puts the tip on the box's left edge at
/// mid-height, both stems on the vertical centre line `hc` (x 336 in
/// the export, where the brace's own stroke reads x 335..337), and both
/// ends on the box's top-right and bottom-right corners (x 352, the
/// rightmost brace ink in the export).
///
/// `dgm:adj@val` is a **fraction** where DrawingML's `a:gd` is per
/// 100000: this layout's `val="0.35"` is the `adj1="35000"` PowerPoint
/// writes into the `a:prstGeom` when it re-materialises the drawing
/// part.
fn left_brace_polyline(
    layout_tree: &RawTree,
    shape: usize,
    r#box: Box4,
) -> Option<CustomPath> {
    #[allow(clippy::cast_precision_loss)]
    let (w, h) = (r#box.2 as f64, r#box.3 as f64);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let adj = |idx: &str, default: f64| -> f64 {
        direct_child_by_local(layout_tree, shape, b"adjLst")
            .and_then(|lst| {
                let RawKind::Element { children, .. } = &layout_tree.node(lst).kind else {
                    return None;
                };
                children.iter().copied().find(|&c| {
                    element_attr_utf8(layout_tree, c, b"idx").as_deref() == Some(idx)
                })
            })
            .and_then(|c| element_attr_utf8(layout_tree, c, b"val"))
            .and_then(|v| v.parse::<f64>().ok())
            .map_or(default, |v| v * 100_000.0)
    };
    let a2 = adj("2", 50_000.0).clamp(0.0, 100_000.0);
    let ss = w.min(h);
    let q2 = (100_000.0 - a2).min(a2);
    let max_adj1 = q2 / 2.0 * h / ss;
    let a1 = adj("1", 8_333.0).clamp(0.0, max_adj1);
    let (y1, y3) = (ss * a1 / 100_000.0, h * a2 / 100_000.0);
    let (y4, wd2) = (y3 + y1, w / 2.0);

    // group8 moved `CustomPolygon`’s vertices out of the kind and into
    // the `CustomPath` side table, where they are a `Vec` rather than a
    // fixed `CUSTOM_POLYGON_MAX_POINTS` array -- so this accumulates
    // directly and keeps its own count for the contour `len`.
    let mut pts: Vec<(i32, i32)> = Vec::new();
    let mut n = 0usize;
    let mut push = |x: f64, y: f64, n: &mut usize| {
        #[allow(clippy::cast_possible_truncation)]
        {
            pts.push((
                (x / w * 100_000.0).round() as i32,
                (y / h * 100_000.0).round() as i32,
            ));
        }
        *n += 1;
    };
    // `(cx, cy, start_deg, sweep_deg)` — the four arcs, each already
    // resolved to its own centre by the rule above, in path order.
    let arcs = [
        (w, h - y1, 90.0f64, 90.0f64),
        (0.0, y4, 0.0, -90.0),
        (0.0, y3 - y1, 90.0, -90.0),
        (w, y1, 180.0, 90.0),
    ];
    push(w, h, &mut n); // moveTo (r, b)
    for (i, &(cx, cy, start, sweep)) in arcs.iter().enumerate() {
        // The two `a:lnTo`s sit between arcs 1-2 and 3-4.
        if i == 1 {
            push(wd2, y4, &mut n);
        } else if i == 3 {
            push(wd2, y1, &mut n);
        }
        for s in 1..=BRACE_ARC_SEGMENTS {
            #[allow(clippy::cast_precision_loss)]
            let t = s as f64 / BRACE_ARC_SEGMENTS as f64;
            let a = (start + sweep * t).to_radians();
            push(cx + wd2 * a.cos(), cy + y1 * a.sin(), &mut n);
        }
    }
    let contours = vec![xenon_raster::scene::CustomContour {
        // `len` is a `u32` in the side-table representation.
        len: u32::try_from(n).ok()?,
        sub: 0,
        // The preset’s own second `<a:path fill="none">` -- the brace is
        // a stroke and nothing else, which is also why its style label
        // carries `a:fillRef@idx="0"`.
        fill: xenon_raster::scene::PathFillMode::None,
        stroke: true,
        // Open: the first and last points are the box’s bottom-right and
        // top-right corners, and a closing edge between them would draw
        // a line down the brace’s open side that PowerPoint does not.
        closed: false,
    }];
    Some(CustomPath { pts, contours })
}

/// `<dgm:styleLbl name="{lbl}">/dgm:style/a:fillRef@idx`. `Some(0)` is
/// ECMA's "no fill" style-matrix slot — the fill-side twin of
/// [`style_label_line_ref_idx`].
fn style_label_fill_ref_idx(quick_style_tree: &RawTree, lbl: &str) -> Option<i64> {
    let node = style_label_node(quick_style_tree, lbl)?;
    let style = direct_child_by_local(quick_style_tree, node, b"style")?;
    let fill_ref = direct_child_by_local(quick_style_tree, style, b"fillRef")?;
    element_attr_utf8(quick_style_tree, fill_ref, b"idx")?
        .parse::<i64>()
        .ok()
}

/// `<dgm:styleLbl name="{lbl}">/dgm:style/a:lnRef@idx`. `Some(0)` is
/// ECMA's "no line" style-matrix slot.
fn style_label_line_ref_idx(quick_style_tree: &RawTree, lbl: &str) -> Option<i64> {
    let node = style_label_node(quick_style_tree, lbl)?;
    let style = direct_child_by_local(quick_style_tree, node, b"style")?;
    let ln_ref = direct_child_by_local(quick_style_tree, style, b"lnRef")?;
    element_attr_utf8(quick_style_tree, ln_ref, b"idx")?
        .parse::<i64>()
        .ok()
}

/// `<dgm:styleLbl name="{lbl}">` in a colors or quickStyle part. Both
/// parts key their entries the same way, so one lookup serves both.
fn style_label_node(tree: &RawTree, lbl: &str) -> Option<usize> {
    fn walk(tree: &RawTree, node: usize, lbl: &str) -> Option<usize> {
        let RawKind::Element {
            name: elem,
            children,
            ..
        } = &tree.node(node).kind
        else {
            return None;
        };
        if local_tag(elem) == b"styleLbl"
            && element_attr_utf8(tree, node, b"name").as_deref() == Some(lbl)
        {
            return Some(node);
        }
        children.iter().find_map(|&c| walk(tree, c, lbl))
    }
    walk(tree, tree.root_index(), lbl)
}

/// One color element's raw span -> a resolved color, through
/// [`color_ref_in`]'s existing grammar (base color plus its ordered
/// `a:tint`/`a:shade`/`a:alpha`/... transform chain) and the same
/// [`apply_color_transforms`] every other color site uses.
///
/// A `phClr` — the style-matrix placeholder — resolves to `None` here
/// rather than to a fabricated color: in a diagram the real color always
/// comes from `colors1.xml`, and a `phClr` reaching this function means
/// the caller asked the wrong part.
fn resolve_color_span(span: &str, clr_map: &ClrMap, scheme: &ColorScheme) -> Option<ResolvedColor> {
    let r#ref = color_ref_in(span)?;
    let base = match &r#ref.base {
        FillColorRef::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme)?,
        FillColorRef::Srgb(rgb) => *rgb,
    };
    let ops: Vec<ColorTransformOp> = r#ref.transforms.clone();
    Some(apply_color_transforms((base.r, base.g, base.b), &ops))
}
