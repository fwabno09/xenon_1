//! P0 typed tree (SPEC-01 §4/§17 reference listing, App K B.3 read-subset
//! rows; plan W3–4 scope: sp / pic / grpSp, txBody, xfrm).
//!
//! Shape of the data, stated once (the B.5 discipline every struct here
//! follows): an element is **typed** exactly when some part of it must be
//! re-writable from the model (the v0.1 mutation surface: `set_run_text`
//! rewrites `a:t` under `p:txBody`; `set_shape_transform` rewrites
//! `a:xfrm` under `p:spPr`/`p:grpSpPr`) or when it owns typed descendants.
//! Every typed element carries its own [`UnknownBag`] (unmodeled children,
//! recorded anchors, byte-verbatim) and its unmodeled attributes in
//! recorded order (B.5 companion rule). Everything else — `p:nvSpPr`,
//! `p:blipFill`, `a:rPr`, `a:bodyPr`, `p:cxnSp`, foreign-namespace
//! elements, … — stays in its parent's bag, byte-verbatim; fields the
//! model still wants from those regions (`cnvpr_id`, `name`, `p:ph`,
//! `r:embed`) are **mined copies**: read out for the model, never a
//! serialization source (the bag bytes are; no v0.1 op rewrites them).
//!
//! Absent-vs-empty decisions of record (SPEC-01 §18): `xfrm: None` =
//! inherit/degenerate rule, never a zero transform; `ph: None` = not a
//! placeholder; `Run.text == ""` is a legal empty run. Off/ext values
//! absent in source default to 0 through [`Xfrm::off_emu`]/
//! [`Xfrm::ext_emu`] while the `Option` fields keep the authored truth
//! for the writer.
//!
//! No serde anywhere on these types (DM-REQ-15); no `f32`/`f64` fields
//! (ARCH-REQ-18 / B.2); `String` fields are decoded authored values,
//! preserved verbatim including whitespace (field table).

use crate::object_id::ObjectId;
// Re-exported (not just `use`d): xenon-layout consumes these typed-tree
// structs by value/field (ARCH-REQ-1 edge set allows xenon-layout ->
// xenon-model only, not xenon-xml directly) and needs to *name* the bag
// type to construct test fixtures — `UnknownBag::default()` — without its
// own xenon-xml dependency. Re-exporting here keeps that edge honest
// instead of quietly depending on transitive visibility.
pub use xenon_xml::emit::UnknownBag;
use xenon_xml::rawtree::RawAttr;

/// A point in EMU (integer EMU everywhere — B.2/B.46 posture; no floats).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointEmu {
    /// X offset in EMU.
    pub x: i64,
    /// Y offset in EMU.
    pub y: i64,
}

/// A size in EMU. Negative extents are *preserved* in the model; clamping
/// is resolution's job (SPEC-01 field table / LR degenerate rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeEmu {
    /// Width in EMU.
    pub cx: i64,
    /// Height in EMU.
    pub cy: i64,
}

/// Provenance of one typed element: its parse-time ordinal among its
/// parent's typed children (the identity B.47 anchors reference — what
/// `TypedChild::ordinal` must report at write time) and its node index in
/// the part's `RawTree` at lift time. The node index is provenance for
/// tests and the writer's raw-span path; it is not model identity
/// (DM-REQ-14) and is meaningless after the raw tree is dropped
/// (IO-REQ-16 — the bytes, not the tree, are the authority).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildRef {
    /// Parse-time ordinal among typed siblings (0-based, document order).
    pub ordinal: u32,
    /// Arena index in the source `RawTree` at lift time.
    pub node: usize,
}

/// `a:off` / `a:chOff` — a typed leaf (B.3 xfrm row). A leaf with element
/// children in the source fails its trial lift and stays in the xfrm bag
/// instead, so a lifted leaf's content region is always empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointEl {
    /// `@x` in EMU, verbatim-typed (negative preserved).
    pub x: i64,
    /// `@y` in EMU.
    pub y: i64,
    /// Unmodeled attributes, recorded order (B.5 companion rule).
    pub unknown_attrs: Vec<RawAttr>,
    /// Provenance.
    pub at: ChildRef,
}

/// `a:ext` / `a:chExt` — a typed leaf (B.3 xfrm row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeEl {
    /// `@cx` in EMU.
    pub cx: i64,
    /// `@cy` in EMU.
    pub cy: i64,
    /// Unmodeled attributes, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Provenance.
    pub at: ChildRef,
}

/// `a:xfrm` (SPEC-01 attribute-lift table): typed attrs rot/flipH/flipV,
/// typed leaves off/ext (+ chOff/chExt on groups), everything else in the
/// bag. `rot` is 1/60000 deg, any i32 accepted; normalization is
/// SPEC-04's (INV-5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Xfrm {
    /// `@rot` in 1/60000 degree, as authored.
    pub rot_60kdeg: i32,
    /// `@flipH` (default false).
    pub flip_h: bool,
    /// `@flipV` (default false).
    pub flip_v: bool,
    /// `a:off`; `None` = absent in source (defaults to 0/0 via
    /// [`Xfrm::off_emu`], the field-table default).
    pub off: Option<PointEl>,
    /// `a:ext`; `None` = absent in source (0/0 ⇒ degenerate rule at
    /// resolution, not here).
    pub ext: Option<SizeEl>,
    /// `a:chOff` (group child space, "exactly as authored").
    pub ch_off: Option<PointEl>,
    /// `a:chExt` (group child space).
    pub ch_ext: Option<SizeEl>,
    /// Unmodeled attributes, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children, anchored (App K B.5/B.47).
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

impl Xfrm {
    /// The offset with the ECMA default applied (absent ⇒ 0/0).
    pub fn off_emu(&self) -> PointEmu {
        self.off
            .as_ref()
            .map_or(PointEmu { x: 0, y: 0 }, |p| PointEmu { x: p.x, y: p.y })
    }

    /// The extent with the ECMA default applied (absent ⇒ 0/0).
    pub fn ext_emu(&self) -> SizeEmu {
        self.ext
            .as_ref()
            .map_or(SizeEmu { cx: 0, cy: 0 }, |s| SizeEmu { cx: s.cx, cy: s.cy })
    }
}

/// `p:spPr` / `p:grpSpPr`: the typed container that owns `a:xfrm` (the
/// `set_shape_transform` write path). Geometry, fills, and line
/// properties are not in the P0 subset — they stay in this bag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpPr {
    /// The 2D transform; `None` = absent in source (inherit/degenerate
    /// rule — never synthesized).
    pub xfrm: Option<Xfrm>,
    /// Unmodeled attributes (e.g. `@bwMode`), recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (prstGeom, fills, ln, effects, …), anchored.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// Placeholder reference, mined from `p:nvSpPr/p:nvPr/p:ph` (B.3 row:
/// inheritance key for SPEC-04 §4). Mined copy — the authored bytes live
/// in the shape's bag with the rest of `nvSpPr`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhRef {
    /// `@type` verbatim (e.g. `title`, `body`); `None` = absent (a
    /// `body`-typed placeholder by ECMA default — resolution's concern).
    pub ph_type: Option<String>,
    /// `@idx`; `None` = absent or unparseable (the latter diagnosed).
    pub idx: Option<u32>,
}

/// Run kind (SPEC-01 §18 enumeration reference).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunKind {
    /// `a:r` — plain text run.
    Text,
    /// `a:br` — a run-position hard break; never a character in
    /// `Run.text` (TextBody invariant: no `\n` ever appears there).
    LineBreak,
    /// `a:fld` — field run; layout renders the cached text (B.3 row).
    Field {
        /// `@type` verbatim (e.g. `slidenum`); `None` = absent.
        ftype: Option<String>,
        /// `@id` GUID verbatim (round-trips exactly).
        guid: String,
    },
}

/// One run (`a:r` / `a:br` / `a:fld`). Run properties (`a:rPr`) are not
/// in the P0 subset: they stay in this bag until the rPr attribute-lift
/// table lands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// What kind of run this is.
    pub kind: RunKind,
    /// Decoded text content of `a:t` (refs resolved, no normalization,
    /// `""` legal); the *cached* text for fields; always `""` for breaks.
    pub text: String,
    /// Provenance of the typed `a:t` child; `None` when the source has no
    /// `a:t` (breaks always; fields/runs without cached text).
    pub t: Option<ChildRef>,
    /// Unmodeled attributes on the run element itself.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (`a:rPr`, …), anchored.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// One paragraph (`a:p`). Paragraph properties (`a:pPr`) and
/// `a:endParaRPr` are not in the P0 subset: they stay in this bag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paragraph {
    /// Runs in document order. Run indices in run identity keys
    /// (`:pN:rM`) are indices into this vector.
    pub runs: Vec<Run>,
    /// Unmodeled attributes.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children, anchored.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// `p:txBody` (the `set_run_text` write path). `a:bodyPr` and
/// `a:lstStyle` are not in the P0 subset: they stay in this bag until the
/// bodyPr attribute-lift table lands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBody {
    /// Paragraphs in document order (identity keys `:pN` index this).
    pub paragraphs: Vec<Paragraph>,
    /// Unmodeled attributes.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children, anchored.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// `p:sp` — generic shape (B.3 `Shape::Generic` row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    /// Derived identity (SPEC-01 §5 / B.4).
    pub id: ObjectId,
    /// The authored `cNvPr@id`, verbatim — stored beside the derived id
    /// because it must round-trip exactly (§17 note). Mined copy.
    pub cnvpr_id: u32,
    /// Authored `cNvPr@name` (`""` allowed; not identity). Mined copy.
    pub name: String,
    /// Placeholder link; `None` = not a placeholder (§18). Mined copy.
    pub ph: Option<PhRef>,
    /// `p:spPr` (typed: owns the xfrm write path).
    pub sp_pr: Option<SpPr>,
    /// `p:txBody` (typed: owns the run-text write path).
    pub body: Option<TextBody>,
    /// Unmodeled attributes on `p:sp`.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (`p:nvSpPr`, `p:style`, `p:extLst`, …), anchored.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// `p:pic` — picture (B.3 row: blip `r:embed` resolves via part rels;
/// bytes never decoded, D14). `p:blipFill` stays in the bag; the rel ids
/// are mined copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Derived identity.
    pub id: ObjectId,
    /// Authored `cNvPr@id`, verbatim. Mined copy.
    pub cnvpr_id: u32,
    /// Authored `cNvPr@name`. Mined copy.
    pub name: String,
    /// Placeholder link (`p:nvPicPr/p:nvPr/p:ph`); `None` = not a
    /// placeholder (§18) — a "picture placeholder" prompt in the layout/
    /// master is itself a `p:sp`, never a `p:pic` (real ECMA-376 layouts
    /// only ever place picture-placeholder *prompts* as generic shapes;
    /// the actual `p:pic` only appears once content is inserted on a
    /// slide), so this field exists purely so a slide-side `p:pic` can
    /// look itself up in that `p:sp` placeholder chain the same way
    /// [`Shape::ph`] does — never so a `p:pic` is itself searched as a
    /// placeholder *candidate* (`xenon_layout::placeholder`'s own
    /// candidate scan is `p:sp`-only, unchanged by this field). Mined
    /// copy.
    pub ph: Option<PhRef>,
    /// `a:blip@r:embed` relationship id, verbatim; `None` + diagnostic
    /// when absent (the lift table marks it required). Mined copy.
    pub image_rel: Option<String>,
    /// `a:blip@r:link` (external media; never fetched — MEDIA-REQ-6
    /// posture). Mined copy.
    pub image_link: Option<String>,
    /// `p:spPr` (typed: owns the xfrm write path).
    pub sp_pr: Option<SpPr>,
    /// Unmodeled attributes.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (`p:nvPicPr`, `p:blipFill`, …), anchored.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// `p:grpSp` — group shape (B.3 row). Children live in child coordinate
/// space; flattening happens at scene build (B.6), never here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupShape {
    /// Derived identity.
    pub id: ObjectId,
    /// Authored `cNvPr@id`, verbatim. Mined copy.
    pub cnvpr_id: u32,
    /// Authored `cNvPr@name`. Mined copy.
    pub name: String,
    /// `p:grpSpPr` (typed: owns the group xfrm incl. chOff/chExt).
    pub grp_sp_pr: Option<SpPr>,
    /// Child shapes in document (attachment/z) order.
    pub children: Vec<ShapeNode>,
    /// Unmodeled attributes.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (`p:nvGrpSpPr`, out-of-subset kinds, too-deep
    /// subtrees, …), anchored.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// One node of the shape tree (P0 subset: the B.3 rows for `p:sp`,
/// `p:pic`, `p:grpSp`; `p:cxnSp` and `p:graphicFrame` are preserved
/// unknown until their tickets land — DM-REQ-8: subset membership changes
/// what can be *said*, never whether content *survives*).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapeNode {
    /// `p:sp`.
    Shape(Shape),
    /// `p:pic`.
    Picture(Picture),
    /// `p:grpSp`.
    Group(GroupShape),
}

impl ShapeNode {
    /// The node's derived identity.
    pub fn id(&self) -> ObjectId {
        match self {
            ShapeNode::Shape(s) => s.id,
            ShapeNode::Picture(p) => p.id,
            ShapeNode::Group(g) => g.id,
        }
    }

    /// The node's provenance.
    pub fn at(&self) -> ChildRef {
        match self {
            ShapeNode::Shape(s) => s.at,
            ShapeNode::Picture(p) => p.at,
            ShapeNode::Group(g) => g.at,
        }
    }

    /// The node's own unknown-children bag.
    pub fn unknown_bag(&self) -> &UnknownBag {
        match self {
            ShapeNode::Shape(s) => &s.unknown,
            ShapeNode::Picture(p) => &p.unknown,
            ShapeNode::Group(g) => &g.unknown,
        }
    }
}

/// `p:spTree` — the root group of one part (B.3 row). Its `p:nvGrpSpPr` /
/// `p:grpSpPr` are not in the P0 subset and stay in the bag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeTree {
    /// Top-level shapes in document (attachment/z) order.
    pub shapes: Vec<ShapeNode>,
    /// Unmodeled attributes on `p:spTree`.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children, anchored.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// The P0 lift of one shape-bearing part: the typed spine `root → p:cSld
/// → p:spTree → shapes`, with a bag at every typed level so capture +
/// emit reproduce the part's content regions byte-for-byte (the headline
/// suite pin). Root attributes (namespace decls included) are not
/// re-modeled: the writer keeps the original root verbatim (B.5 companion
/// rule), so only the bags matter here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiftedPart {
    /// The part name (lookup form) the lift keyed identities off.
    pub part_name: String,
    /// Arena index of the part's root element at lift time.
    pub root_node: usize,
    /// Root-level unmodeled children (`p:clrMapOvr`, `p:timing`, …; the
    /// prolog/epilog outside the root element round-trip with the part
    /// bytes, not through this bag).
    pub root_unknown: UnknownBag,
    /// Provenance of `p:cSld` (the root's single typed child).
    pub csld: ChildRef,
    /// Unmodeled attributes on `p:cSld` (e.g. `@name` on layouts).
    pub csld_unknown_attrs: Vec<RawAttr>,
    /// `p:cSld`-level unmodeled children (`p:bg`, …), anchored.
    pub csld_unknown: UnknownBag,
    /// The shape tree.
    pub tree: ShapeTree,
}
