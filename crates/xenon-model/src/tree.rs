//! P0 typed tree (SPEC-01 §4/§17 reference listing, App K B.3 read-subset
//! rows; plan W3–4 scope: sp / pic / grpSp, txBody, xfrm).
//!
//! Shape of the data, stated once (the B.5 discipline every struct here
//! follows): an element is **typed** exactly when some part of it must be
//! re-writable from the model (the v0.1 mutation surface: `set_run_text`
//! rewrites `a:t` under `p:txBody`; `set_shape_transform` rewrites
//! `a:xfrm` under `p:spPr`/`p:grpSpPr`) or when it owns typed descendants
//! **or when SPEC-01's own attribute-lift tables (§16) name it** — `a:rPr`
//! joined this second category as of [`RunProps`] (its scalar-attribute
//! subset only; no mutation op touches it yet, same as `a:xfrm`'s
//! rot/flipH/flipV before any writer existed); [`ParaProps`] (`a:pPr`) and
//! [`BodyPr`] (`a:bodyPr`) followed the identical pattern next — their own
//! scalar-attribute subsets only, same incremental slice size. Every typed
//! element carries its own [`UnknownBag`] (unmodeled children, recorded
//! anchors, byte-verbatim) and its unmodeled attributes in recorded order
//! (B.5 companion rule). Everything else — `p:nvSpPr`, `p:blipFill`,
//! `a:pPr`'s spacing/bullet/tab children, `a:bodyPr`'s autofit children,
//! `p:cxnSp`, foreign-namespace elements, … — stays in its parent's bag,
//! byte-verbatim; fields the model still wants from those regions
//! (`cnvpr_id`, `name`, `p:ph`, `r:embed`) are **mined copies**: read out
//! for the model, never a serialization source (the bag bytes are; no
//! v0.1 op rewrites them).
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

/// `@u` (SPEC-01 §16 `a:rPr` table, ECMA `ST_TextUnderlineType`). All 18
/// named values are modeled (the spec table's own "enum(17)" undercounts
/// by one against the actual ECMA vocabulary — flagged in `docs/
/// PROGRESS.md` rather than silently "rounded" to 17 by dropping one);
/// App K/appG's own rendering note ("17 ECMA styles collapse to \{none,
/// single, double\} ... full set preserved") is a *raster*-layer
/// approximation, not license to lose fidelity here in the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnderlineKind {
    /// `none`.
    None,
    /// `words` (underline words only, not the spaces between).
    Words,
    /// `sng`.
    Single,
    /// `dbl`.
    Double,
    /// `heavy`.
    Heavy,
    /// `dotted`.
    Dotted,
    /// `dottedHeavy`.
    DottedHeavy,
    /// `dash`.
    Dash,
    /// `dashHeavy`.
    DashHeavy,
    /// `dashLong`.
    DashLong,
    /// `dashLongHeavy`.
    DashLongHeavy,
    /// `dotDash`.
    DotDash,
    /// `dotDashHeavy`.
    DotDashHeavy,
    /// `dotDotDash`.
    DotDotDash,
    /// `dotDotDashHeavy`.
    DotDotDashHeavy,
    /// `wavy`.
    Wavy,
    /// `wavyHeavy`.
    WavyHeavy,
    /// `wavyDbl`.
    WavyDouble,
}

/// `@strike` (SPEC-01 §16 `a:rPr` table, ECMA `ST_TextStrikeType`, 3
/// values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrikeKind {
    /// `noStrike`.
    NoStrike,
    /// `sngStrike`.
    SingleStrike,
    /// `dblStrike`.
    DoubleStrike,
}

/// `@cap` (SPEC-01 §16 `a:rPr` table, ECMA `ST_TextCapsType`, 3 values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapsKind {
    /// `none`.
    None,
    /// `small`.
    Small,
    /// `all`.
    All,
}

/// `@algn` (SPEC-01 §16 `a:pPr` table, ECMA `ST_TextAlignType`, 7 named
/// values — the table's own "enum(l,ctr,r,just,dist,...)" undercounts the
/// actual ECMA vocabulary by omitting `justLow`, the same "count the real
/// lexical space, don't round to the table's own listing" posture
/// [`UnderlineKind`]'s doc comment already flags for `@u`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignKind {
    /// `l`.
    Left,
    /// `ctr`.
    Center,
    /// `r`.
    Right,
    /// `just`.
    Justify,
    /// `justLow`.
    JustifyLow,
    /// `dist`.
    Distribute,
    /// `thaiDist`.
    ThaiDistribute,
}

/// `@anchor` (SPEC-01 §16 `a:bodyPr` table, ECMA `ST_TextAnchoringType`, 5
/// values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorKind {
    /// `t`.
    Top,
    /// `ctr`.
    Center,
    /// `b`.
    Bottom,
    /// `just`.
    Justify,
    /// `dist`.
    Distribute,
}

/// `@wrap` (SPEC-01 §16 `a:bodyPr` table, ECMA `ST_TextWrappingType`, 2
/// values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrapKind {
    /// `square`.
    Square,
    /// `none`.
    None,
}

/// `@vert` (SPEC-01 §16 `a:bodyPr` table, ECMA `ST_TextVerticalType`, 7
/// values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VertKind {
    /// `horz`.
    Horz,
    /// `vert`.
    Vert,
    /// `vert270`.
    Vert270,
    /// `wordArtVert`.
    WordArtVert,
    /// `eaVert`.
    EaVert,
    /// `mongolianVert`.
    MongolianVert,
    /// `wordArtVertRtl`.
    WordArtVertRtl,
}

/// `a:rPr` (SPEC-01 §16 attribute-lift table), the subset of attributes
/// this run's own scope covers: scalar attributes only. Every field is
/// `Option` even where the table's own "Default" column names a fixed
/// ECMA terminal value (`u`: none, `strike`: noStrike, `spc`/`baseline`:
/// 0, `cap`: none) rather than saying "chain" the way `sz`/`b`/`i` do —
/// **a deliberate reading, not a transcription of the table's own
/// wording**: every one of these attributes lives on the same `a:rPr`
/// element and resolves through the identical run-properties
/// inheritance chain in real ECMA-376 semantics (paragraph `a:pPr/
/// a:defRPr`, then `p:lstStyle` levels, then the placeholder/layout/
/// master text-style chain), so treating only `sz`/`b`/`i` as
/// chain-sensitive and the rest as model-level fixed defaults would
/// silently destroy the "was this authored here, or does it come from
/// somewhere up the chain" distinction resolution needs for every field
/// alike — the exact distinction `Xfrm`'s own `off`/`ext` already
/// preserve as `Option` for the same reason (module-doc "no defaults
/// synthesized here" posture). Flagged honestly as a spec-reading
/// judgement call, not asserted as the only possible one.
///
/// `a:latin`/`a:ea`/`a:cs@typeface`, `a:solidFill`, `a:highlight`, and
/// `a:hlinkClick@r:id` (the table's remaining rows) are deliberately
/// **not** typed this slice — the first three need a typed `ColorSpec`/
/// font-family representation this crate doesn't have yet (color
/// resolution today lives entirely in `xenon-core::theme`'s raw-XML
/// scan, per that module's own doc comment), and `hlinkClick` needs a
/// typed `RelId`; all stay in [`RunProps::unknown`] wholesale, same
/// honest incremental-slice posture every prior rendering-track gap in
/// `docs/PROGRESS.md` has used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunProps {
    /// `@sz` in centipoints (hundredths of a point).
    pub sz_centipt: Option<i32>,
    /// `@b`.
    pub bold: Option<bool>,
    /// `@i`.
    pub italic: Option<bool>,
    /// `@u`.
    pub underline: Option<UnderlineKind>,
    /// `@strike`.
    pub strike: Option<StrikeKind>,
    /// `@spc` in centipoints (letter-spacing/tracking).
    pub tracking_centipt: Option<i32>,
    /// `@baseline` in Pct1000 (positive = superscript, negative =
    /// subscript, by ECMA convention).
    pub baseline_pct1000: Option<i32>,
    /// `@cap`.
    pub caps: Option<CapsKind>,
    /// `@lang`, verbatim (RT class V — no canonicalization).
    pub lang: Option<String>,
    /// `@altLang`, verbatim (RT class V).
    pub alt_lang: Option<String>,
    /// Unmodeled attributes, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (`a:latin`/`a:ea`/`a:cs`, `a:solidFill`,
    /// `a:highlight`, `a:hlinkClick`, …), anchored — see this struct's
    /// own doc comment for why these stay opaque this slice.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// One run (`a:r` / `a:br` / `a:fld`). Run properties (`a:rPr`) are
/// typed for their scalar-attribute subset ([`RunProps`], SPEC-01 §16);
/// `a:rPr`'s font-family/color/hyperlink children stay in `RunProps`'s
/// own bag until those need their own typed representation.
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
    /// `a:rPr`, typed (its scalar-attribute subset); `None` when the
    /// source has no `a:rPr`, or its typed attributes fail their trial
    /// (an authored-but-unparseable value stays in [`Run::unknown`]
    /// verbatim instead — "preserve authored value beats a lossy guess",
    /// same rule [`Xfrm`]'s own trial-lift already follows).
    pub r_pr: Option<RunProps>,
    /// Unmodeled attributes on the run element itself.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (`a:rPr` only when it failed its trial), anchored.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// `a:pPr` (SPEC-01 §16 attribute-lift table), the subset of attributes
/// this paragraph's own scope covers: scalar attributes only — the same
/// incremental slice [`RunProps`] took of `a:rPr` (see that struct's own
/// doc comment for the "every field `Option`, even where the table names a
/// fixed terminal default" judgement call, which applies identically
/// here: `@algn`'s "l (chain)" and `@lvl`'s "0" are both really chain-
/// resolved through the same paragraph/`lstStyle`/placeholder/layout/
/// master text-style chain `a:rPr`'s own fields resolve through, so
/// eagerly substituting the terminal default at lift time would destroy
/// the same "authored here vs. inherited" distinction).
///
/// `a:lnSpc`/`a:spcBef`/`a:spcAft` (spacing), the bullet family
/// (`a:buNone`/`a:buChar`/`a:buAutoNum`/`a:buSzPct`/`a:buSzPts`/
/// `a:buFont`/`a:buClr`), and `a:tabLst` (the table's remaining rows, all
/// *children*, not attributes of `a:pPr` itself) are deliberately **not**
/// typed this slice — `a:buClr` needs the same typed `ColorSpec`
/// [`RunProps`]'s own `a:solidFill`/`a:highlight` rows are waiting on, and
/// the rest would be a materially larger slice than "the element's own
/// scalar attributes"; they stay in [`ParaProps::unknown`] wholesale, same
/// honest incremental-slice posture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParaProps {
    /// `@algn`.
    pub align: Option<AlignKind>,
    /// `@lvl`, 0–8 (ECMA caps outline depth at 9 levels; parsed as `u8`
    /// per the lift table's own type column — an authored value outside
    /// 0–8 still parses and is preserved, same "type the lexical space,
    /// don't range-validate at lift" posture every other numeric field
    /// here follows, e.g. `RunProps::sz_centipt`).
    pub level: Option<u8>,
    /// `@marL` in EMU.
    pub margin_l: Option<i64>,
    /// `@marR` in EMU.
    pub margin_r: Option<i64>,
    /// `@indent` in EMU (negative = hanging indent, preserved as
    /// authored).
    pub indent: Option<i64>,
    /// `@rtl`.
    pub rtl: Option<bool>,
    /// `@defTabSz` in EMU.
    pub def_tab_sz: Option<i64>,
    /// Unmodeled attributes, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (spacing, bullet family, `a:tabLst`, …),
    /// anchored — see this struct's own doc comment for why these stay
    /// opaque this slice.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// One paragraph (`a:p`). Paragraph properties (`a:pPr`) are typed for
/// their scalar-attribute subset ([`ParaProps`], SPEC-01 §16);
/// `a:endParaRPr` is not in the P0 subset and stays in this bag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paragraph {
    /// `a:pPr`, typed (its scalar-attribute subset); `None` when the
    /// source has no `a:pPr`, or its typed attributes fail their trial
    /// (same "preserve authored value beats a lossy guess" rule
    /// [`Run::r_pr`] already follows).
    pub props: Option<ParaProps>,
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

/// `a:bodyPr` (SPEC-01 §16 attribute-lift table), the subset of attributes
/// this text body's own scope covers: scalar attributes only — the same
/// incremental slice [`RunProps`]/[`ParaProps`] took of `a:rPr`/`a:pPr`.
///
/// `a:normAutofit@fontScale,@lnSpcReduction`, `a:spAutoFit`/`a:noAutofit`
/// (the autofit-mode choice), and `a:prstTxWarp` (the table's remaining
/// rows, all *children*, not attributes of `a:bodyPr` itself) are
/// deliberately **not** typed this slice — a materially different shape
/// (a choice-group child with its own attributes, not a scalar attribute
/// of `a:bodyPr` itself) than this slice's scope; they stay in
/// [`BodyPr::unknown`] wholesale, same honest incremental-slice posture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BodyPr {
    /// `@lIns` in EMU.
    pub inset_l: Option<i64>,
    /// `@tIns` in EMU.
    pub inset_t: Option<i64>,
    /// `@rIns` in EMU.
    pub inset_r: Option<i64>,
    /// `@bIns` in EMU.
    pub inset_b: Option<i64>,
    /// `@anchor`.
    pub anchor: Option<AnchorKind>,
    /// `@anchorCtr`.
    pub anchor_ctr: Option<bool>,
    /// `@wrap`.
    pub wrap: Option<WrapKind>,
    /// `@vert`.
    pub vert: Option<VertKind>,
    /// `@numCol`.
    pub num_col: Option<u8>,
    /// `@spcCol`. The lift table's own type column reads plain "i64" for
    /// this row (unlike the insets row's explicit "i64 EMU") — ECMA's
    /// underlying `ST_Coordinate32` is EMU, consistent with every other
    /// spacing-shaped field in this table, but flagged here since the
    /// table itself doesn't spell the unit out for this specific row.
    pub spc_col: Option<i64>,
    /// Unmodeled attributes, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (autofit family, `a:prstTxWarp`, …), anchored —
    /// see this struct's own doc comment for why these stay opaque this
    /// slice.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// `p:txBody` (the `set_run_text` write path). `a:bodyPr` is typed for its
/// scalar-attribute subset ([`BodyPr`], SPEC-01 §16); `a:lstStyle` is not
/// in the P0 subset and stays in this bag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBody {
    /// `a:bodyPr`, typed (its scalar-attribute subset); `None` when the
    /// source has no `a:bodyPr` at all (SPEC-01 §18: absent ⇒ the
    /// defaults table applies at resolution, not synthesized here) or its
    /// typed attributes fail their trial.
    pub body_pr: Option<BodyPr>,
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
