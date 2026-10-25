//! P0 typed tree (SPEC-01 §4/§17 reference listing, App K B.3 read-subset
//! rows; plan W3–4 scope: sp / pic / grpSp, txBody, xfrm — **plus cxnSp**,
//! joined later as [`ShapeNode::Connector`], reusing [`Shape`] itself per
//! SPEC-01 §17's own reference listing — **plus graphicFrame**, joined
//! next as its own dedicated [`ShapeNode::GraphicFrame`]/[`GraphicFrame`]
//! struct, see that type's own doc comment).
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
//! scalar-attribute subsets, **plus** `a:pPr`'s spacing/bullet/tab-stop
//! children and `a:bodyPr`'s autofit child. A typed [`ColorSpec`]/
//! [`FontFace`] joined next: `a:rPr`'s `a:solidFill`/`a:highlight`
//! ([`ColorSpec`]), `a:latin`/`a:ea`/`a:cs` ([`FontFace`]), and
//! `a:hlinkClick` ([`HlinkClick`], originally a mined `@r:id`-only copy,
//! later promoted to a full typed child), plus `a:pPr`'s `a:buClr`
//! ([`ColorSpec`]) — closing SPEC-01's `a:rPr`/`a:pPr` tables in full.
//! Every typed element carries its own [`UnknownBag`] (unmodeled
//! children, recorded anchors, byte-verbatim) and its unmodeled
//! attributes in recorded order (B.5 companion rule). Everything else —
//! `p:nvSpPr`, `p:blipFill`, `a:bodyPr`'s own `a:prstTxWarp` (SPEC-01's
//! own table declares this row unmodeled — an "A" grid state, not a gap),
//! `p:cxnSp`, foreign-namespace elements, … — stays in its parent's bag,
//! byte-verbatim; fields the model still wants from those regions
//! (`cnvpr_id`, `name`, `p:ph`, `r:embed`) are
//! **mined copies**: read out for the model, never a serialization source
//! (the bag bytes are; no v0.1 op rewrites them) — `a:hlinkClick@r:id` was
//! also mined-copy-only originally, then promoted to a full typed child
//! ([`HlinkClick`]) once a write primitive needed to reposition it, not
//! merely read it.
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
//!
//! [`LiftedPresentation`] is a separate, single-part lift of
//! `ppt/presentation.xml` (App K B.3's own `p:presentation` row) — not
//! part of the shape tree above, and not the full SPEC-01 `Document`/
//! `Presentation` object graph (per-slide `Slide` entities, `ObjectId`s,
//! DM-A2 validation) either; see that type's own doc comment for the
//! exact, deliberately narrower scope of this slice.

use crate::object_id::ObjectId;
// Re-exported (not just `use`d): xenon-layout consumes these typed-tree
// structs by value/field (ARCH-REQ-1 edge set allows xenon-layout ->
// xenon-model only, not xenon-xml directly) and needs to *name* the bag
// type to construct test fixtures — `UnknownBag::default()` — without its
// own xenon-xml dependency. Re-exporting here keeps that edge honest
// instead of quietly depending on transitive visibility.
pub use xenon_xml::emit::UnknownBag;
use xenon_xml::rawtree::RawAttr;
// Same posture, same reason, one new tenant (SPEC-08's first slice):
// `xenon-anim`'s own ARCH-REQ-1 edge is `xenon-anim -> xenon-model` only
// ("Pure model consumer", spec02.tex's crate-by-crate reference) — no
// direct `xenon-xml` edge at all, in either its `[dependencies]` or its
// own `tests/`' `[dev-dependencies]` (`layer_check.rs` scans both). A
// `LiftedPart::root_unknown`/`csld_unknown` bag entry (e.g. `p:timing`,
// captured verbatim per B.5/AC-INV-2) is exactly raw bytes today — nothing
// in this crate's own typed tree lifts it — so the only way a restricted
// consumer can walk *into* that entry's own structure at all is the same
// SEC-REQ-2-hardened front door this crate's own `lift`/`package` modules
// already run every part through (spec08.tex's own "no new parsing
// surface beyond the already-hardened XML layer" directive: a second,
// bespoke, un-hardened scanner in `xenon-anim` would be strictly worse,
// not a neutral alternative). Re-exporting `RawTree`/`XmlError`/
// `XmlLimits`/`attr_value` here changes nothing about how any of them
// behave — it only makes an already-public-facing type (`Part::xml`'s own
// return type is `Result<&RawTree, XmlError>`; `Part::xml` itself takes
// `&XmlLimits`) nameable by a caller this project's own layering rule
// restricts to a single `xenon-model` edge, the identical shape of
// concession the `UnknownBag` re-export above already made for
// `xenon-layout`.
pub use xenon_xml::guard::XmlLimits;
pub use xenon_xml::rawtree::{RawKind, RawTree, XmlError};
pub use xenon_xml::text::attr_value;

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

    /// **First-slice mutation primitive** — the shape-transform counterpart
    /// of [`RunProps::set_solid_fill_rgb`] (see that method's own doc
    /// comment for the full "mutate a value, then re-save" scope
    /// statement this crate's mutation surface follows; see
    /// [`crate::edit::set_shape_transform_and_reserialize`]'s own doc
    /// comment for that first slice's own scope: `a:off`/`a:ext` only, not
    /// yet `rot`/`flipH`/`flipV` — see [`Xfrm::set_rotation`]/
    /// [`Xfrm::set_flip_h`]/[`Xfrm::set_flip_v`] for the later slice that
    /// added those three).
    ///
    /// Sets this xfrm's `a:off@x,y` (EMU position). **Infallible** — unlike
    /// [`Xfrm::set_ext`]'s `cx`/`cy` (ECMA `ST_PositiveCoordinate`,
    /// non-negative by the format's own schema — see that method's own
    /// doc comment), `a:off`'s `x`/`y` are signed `ST_Coordinate` with no
    /// narrower documented range this crate can cite: a shape may
    /// legitimately be authored partially off the top/left edge of the
    /// slide (a real, common authoring pattern — bleed, off-canvas
    /// staging areas, animation start positions), so every `i64` is a
    /// legal value and there is nothing to reject.
    ///
    /// When [`Xfrm::off`] is already `Some`, `x`/`y` are mutated in place
    /// and the existing [`PointEl`]'s own captured `at`/`unknown_attrs`
    /// are left untouched — the new value re-emits at the exact same
    /// position among `a:xfrm`'s typed children, the same "reuse prior
    /// `ChildRef`, only the addressed value changes" posture
    /// [`RunProps::set_solid_fill_rgb`] already takes for
    /// [`ColorSpec::value`]. When [`Xfrm::off`] is `None`, a fresh
    /// [`PointEl`] is constructed with `unknown_attrs: vec![]` and `at`
    /// filled with this `Xfrm`'s own [`ChildRef`] — **not** meaningful
    /// placement provenance for a child that was never actually captured
    /// at any position (it didn't exist to be captured), purely a
    /// well-defined filler value, mirroring exactly
    /// [`RunProps::set_solid_fill_rgb`]'s own "no prior captured position
    /// to preserve" convention for a freshly-inserted [`ColorSpec`].
    /// Callers doing real re-emission (like
    /// [`crate::edit::set_shape_transform_and_reserialize`]) must record
    /// "did this xfrm have an off before calling this method" themselves,
    /// separately, before calling it — that fact is what decides where a
    /// freshly-inserted `a:off` belongs among `a:xfrm`'s other typed
    /// children, and this method has no way to hand it back out after the
    /// fact.
    pub fn set_off(&mut self, x: i64, y: i64) {
        match &mut self.off {
            Some(p) => {
                p.x = x;
                p.y = y;
            }
            None => {
                self.off = Some(PointEl {
                    x,
                    y,
                    unknown_attrs: Vec::new(),
                    at: self.at,
                });
            }
        }
    }

    /// Sets this xfrm's `a:ext@cx,cy` (EMU size). Same "mutate in place,
    /// reusing the existing [`SizeEl`]'s own captured `at`/`unknown_attrs`
    /// when [`Xfrm::ext`] was already `Some`, else construct a fresh one
    /// filled with this `Xfrm`'s own [`ChildRef`]" shape as
    /// [`Xfrm::set_off`] — see that method's own doc comment for the full
    /// reasoning, which applies here unchanged.
    ///
    /// **Unlike** [`Xfrm::set_off`], this one is fallible: `cx`/`cy` are
    /// ECMA `ST_PositiveCoordinate` (`a:ext`'s own attribute type, ECMA-376
    /// §20.1.7.6) — **non-negative by the format's own schema**, unlike
    /// `a:off`'s `x`/`y` (`ST_Coordinate`, signed — a shape may
    /// legitimately be authored partially off the slide's top/left edge,
    /// but never with a negative *size*). This constraint is **not**
    /// transcribed anywhere in this repo's own `specs/*.tex` files
    /// (confirmed by grep before writing this method) — flagged here as a
    /// general, well-established ECMA-376 schema constraint cited from the
    /// spec itself, not derived from this repo's own spec derivation the
    /// way [`RunProps::SZ_CENTIPT_RANGE`]'s own range check cites
    /// `spec01.tex` directly; there is nothing local to cite for this one,
    /// so this doc comment says so plainly rather than inventing a local
    /// citation that doesn't exist. REL-REQ-5 (“reject a nonsensical value
    /// cleanly rather than writing malformed XML”) applies exactly as it
    /// does for [`RunProps::set_size_centipt`]'s own out-of-range case.
    ///
    /// Deliberately **no upper bound** is enforced: ECMA's own upper bound
    /// for the underlying `ST_CoordinateUnqualified` lexical space is not
    /// cited anywhere in this repo and inventing one here would be
    /// extrapolating past what this crate can actually source (the same
    /// "don't invent past what's cited" posture [`BulletKind::AutoNum`]'s
    /// own doc comment already takes for `@type`'s vocabulary).
    ///
    /// Returns `true` and sets [`Xfrm::ext`] to the given `cx`/`cy` when
    /// both are non-negative; returns `false` and leaves [`Xfrm::ext`]
    /// completely untouched otherwise — never clamps or otherwise
    /// fabricates a substitute value, the same contract
    /// [`RunProps::set_size_centipt`] already documents for its own
    /// range check.
    #[must_use = "a false return means the value was rejected and Xfrm::ext was left unchanged \
                  -- ignoring it silently drops the edit"]
    pub fn set_ext(&mut self, cx: i64, cy: i64) -> bool {
        if cx < 0 || cy < 0 {
            return false;
        }
        match &mut self.ext {
            Some(s) => {
                s.cx = cx;
                s.cy = cy;
            }
            None => {
                self.ext = Some(SizeEl {
                    cx,
                    cy,
                    unknown_attrs: Vec::new(),
                    at: self.at,
                });
            }
        }
        true
    }

    /// Sets this xfrm's own `@rot` attribute (1/60000 degree, ECMA
    /// `ST_Angle`) — the attribute-level counterpart of [`Xfrm::set_off`]/
    /// [`Xfrm::set_ext`]'s own child-ELEMENT setters, added in the slice
    /// that lifted [`crate::edit::set_shape_transform_and_reserialize`]'s
    /// own stated "off/ext only, not yet rot/flipH/flipV" scope (see that
    /// function's own doc comment history). **Infallible**, same reasoning
    /// as [`Xfrm::set_off`]'s own `x`/`y`: this module's own doc comment
    /// already states "`rot` is 1/60000 deg, any i32 accepted;
    /// normalization is SPEC-04's" — this crate has no narrower documented
    /// range to reject against, and a full rotation wraps at 21,600,000
    /// (360*60000) rather than ever being out of bounds, so every `i32`
    /// (including negative — a real, common authoring pattern for
    /// counter-clockwise rotation) is accepted verbatim, unnormalized;
    /// SPEC-04's own resolution algorithm normalizes it, not this setter.
    ///
    /// Unlike [`Xfrm::set_off`]/[`Xfrm::set_ext`], there is no `Option`
    /// child to insert-or-mutate here — `@rot` lives directly on `a:xfrm`'s
    /// own start tag, so this is a plain field write; the caller
    /// ([`crate::edit::set_shape_transform_and_reserialize`]) is
    /// responsible for recording, separately, that this specific call
    /// touched `rot` (so the re-emit path knows to rebuild `a:xfrm`'s own
    /// start tag around it — see [`crate::emit::XfrmAttrsEdit`]'s own doc
    /// comment for why that signal can't be read back out of this field's
    /// current value alone, unlike a `RunProps`-style `Option<T>` field).
    pub fn set_rotation(&mut self, rot_60kdeg: i32) {
        self.rot_60kdeg = rot_60kdeg;
    }

    /// Sets this xfrm's own `@flipH` attribute (ECMA `ST_OnOff`,
    /// default `false`) — see [`Xfrm::set_rotation`]'s own doc comment for
    /// the shared "attribute, not child element; infallible; caller must
    /// separately record that this call touched it" reasoning, which
    /// applies here unchanged.
    pub fn set_flip_h(&mut self, flip_h: bool) {
        self.flip_h = flip_h;
    }

    /// Sets this xfrm's own `@flipV` attribute — see [`Xfrm::set_flip_h`]'s
    /// own doc comment; identical reasoning, the other axis.
    pub fn set_flip_v(&mut self, flip_v: bool) {
        self.flip_v = flip_v;
    }
}

/// Which single `EG_FillProperties` choice (ECMA-376 §20.1.2.2.35
/// `CT_ShapeProperties`, `p:spPr`'s own direct fill slot) or
/// `EG_LineFillProperties` choice (§20.1.2.2.24 `CT_LineProperties`,
/// `a:ln`'s own NESTED one — [`LnProps::fill`]) is present — six element
/// names at the shape level, five at the line level (`a:ln` has no
/// `a:blipFill` choice: a line cannot carry a picture fill). Recorded by
/// IDENTITY ONLY, never decomposed further: this crate does not parse
/// `a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`'s own internals at
/// all (out of scope for [`crate::edit::set_shape_fill_and_reserialize`]/
/// [`crate::edit::set_shape_line_and_reserialize`]'s own v1 — see
/// [`crate::edit::ShapeFillEdit`]'s own doc comment) — this is just enough
/// to let a write path recognize which choice is already there, so it can
/// refuse to silently clobber one it does not understand
/// ([`crate::edit::EditError::UnsupportedExistingFill`]) rather than
/// replace it wholesale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillChoiceKind {
    /// `a:noFill` — an explicit "paint nothing here".
    NoFill,
    /// `a:solidFill` — this crate's other recognized, replaceable choice.
    Solid,
    /// `a:gradFill` — recognized by identity only, never read/replaced.
    Gradient,
    /// `a:blipFill` — shape-level only (never valid inside `a:ln`);
    /// recognized by identity only, never read/replaced.
    Picture,
    /// `a:pattFill` — recognized by identity only, never read/replaced.
    Pattern,
    /// `a:grpFill` — "inherit the group's own fill"; recognized by
    /// identity only, never read/replaced.
    Group,
}

/// One fill-choice child, typed just enough to say WHICH of the six (or,
/// nested under `a:ln`, five) `EG_FillProperties`/`EG_LineFillProperties`
/// choices is present plus its provenance among its own parent's typed
/// children — see [`FillChoiceKind`]'s own doc comment for why nothing
/// about the matched element's own content is captured beyond that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FillChoice {
    /// Which choice this is.
    pub kind: FillChoiceKind,
    /// Provenance -- for a [`FillChoice`] produced by
    /// [`crate::lift::scan_sp_pr_fill_and_ln`] (this type's own only
    /// producer, as of the slice that added it — see that function's own
    /// doc comment for why this is a throwaway JIT scan result, never a
    /// permanent [`SpPr`] field), `ordinal` carries no meaning at all
    /// (nothing reads it) — only `node` (the raw `RawTree` index) is
    /// live.
    pub at: ChildRef,
}

/// `a:ln` (ECMA-376 §20.1.2.2.24 `CT_LineProperties`): typed just enough
/// for [`crate::edit::set_shape_line_and_reserialize`]'s own v1 scope —
/// `@w` (line width, EMU; `ST_LineWidth`, an alias of the 32-bit
/// `ST_Coordinate32`, narrower than `a:off`/`a:ext`'s own 64-bit
/// `ST_Coordinate`/`ST_PositiveCoordinate` — [`LnProps::w_emu`] is still
/// typed `i64` here, matching this crate's own "integer EMU everywhere"
/// posture rather than introducing a narrower-width field purely to mirror
/// ECMA's own attribute type) and its own nested fill choice
/// ([`FillChoice`], `EG_LineFillProperties` — no `a:blipFill` at this
/// level, [`FillChoiceKind`]'s own doc comment). `@cap`/`@cmpd`/`@algn`
/// (this element's other ECMA attributes) and every other child
/// (`a:prstDash`/`a:custDash`, `a:round`/`a:bevel`/`a:miter`, `a:headEnd`/
/// `a:tailEnd`, `a:extLst`) are not in this primitive's own v1 subset and
/// stay in [`LnProps::unknown`]/[`LnProps::unknown_attrs`], byte-verbatim.
///
/// **Not a permanent [`SpPr`] field** (unlike `a:xfrm`/[`Xfrm`]) —
/// produced fresh, on demand, by [`crate::lift::scan_sp_pr_fill_and_ln`]
/// each time [`crate::edit::set_shape_line_and_reserialize`] runs, and
/// discarded afterward; see that function's own doc comment for the full
/// reasoning (typing `a:ln`/the fill choice permanently on [`SpPr`] would
/// remove them from [`SpPr::unknown`], silently breaking every existing
/// consumer that scans that bag directly for them —
/// `xenon_core::theme::resolve_shape_fill` and its stroke-color/-width/
/// -style siblings, discovered by this crate's own real-file render
/// verification, not by any compiler error). `at.ordinal` carries no
/// meaning here either, same as [`FillChoice::at`]'s own doc comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LnProps {
    /// `@w`; `None` = absent in source (ECMA's own default line width
    /// applies at resolution, never synthesized here).
    pub w_emu: Option<i64>,
    /// The nested fill choice, when present.
    pub fill: Option<FillChoice>,
    /// Unmodeled attributes (`@cap`/`@cmpd`/`@algn`), recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children, anchored.
    pub unknown: UnknownBag,
    /// Provenance (`at.node` only -- see this struct's own doc comment).
    pub at: ChildRef,
}

/// `p:spPr` / `p:grpSpPr`: the typed container that owns `a:xfrm` (the
/// `set_shape_transform` write path). Geometry, fills, and line
/// properties are not in the P0 subset — they stay in this bag.
///
/// **Fill/line are deliberately NOT typed here**, even though this crate
/// ships `set_shape_fill_and_reserialize`/`set_shape_line_and_reserialize`
/// write primitives for them ([`FillChoice`]/[`LnProps`]'s own doc
/// comments explain why: those two primitives instead call
/// [`crate::lift::scan_sp_pr_fill_and_ln`] for a throwaway, on-demand
/// view, never touching this struct or [`SpPr::unknown`] at all) — this
/// is a deliberate divergence from the `a:xfrm` precedent, not an
/// oversight; see [`crate::lift::scan_sp_pr_fill_and_ln`]'s own doc
/// comment for the full "why not just add two more typed fields" story.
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

impl SpPr {
    /// Returns this `p:spPr`'s [`Xfrm`], inserting a fresh default one
    /// first if [`SpPr::xfrm`] is currently `None` — the shape-transform
    /// counterpart of [`RunProps::set_solid_fill_rgb`]'s own "insert fresh
    /// when absent, mutate in place when present" posture, lifted one
    /// level up: `a:xfrm` itself (not just one of its own `a:off`/`a:ext`
    /// children) may need synthesizing first, since a real, common,
    /// schema-valid `p:sp`/`p:cxnSp` — placeholder shapes that inherit
    /// their position from their layout/master — legitimately authors
    /// `p:spPr` with no `a:xfrm` child at all.
    ///
    /// A freshly-inserted [`Xfrm`] carries `rot_60kdeg: 0`, `flip_h:
    /// false`, `flip_v: false` (ECMA's own stated defaults for those three
    /// attributes; a caller MAY go on to touch them via [`Xfrm::set_rotation`]/
    /// [`Xfrm::set_flip_h`]/[`Xfrm::set_flip_v`], in which case they land
    /// in the re-emitted `a:xfrm` explicitly rather than by omission — see
    /// [`crate::emit::XfrmAttrsEdit`]'s own doc comment for how the
    /// re-emit path tells "left at this constructor's own default,
    /// untouched" apart from "explicitly set to this same value" — but
    /// when a caller does NOT touch them, authoring them at their default
    /// rather than omitting them would make no observable difference, so
    /// this constructor omits them, the simpler, minimal-diff choice),
    /// `off: None`, `ext: None` (the caller applies
    /// [`Xfrm::set_off`]/[`Xfrm::set_ext`] against the returned reference
    /// next — this method never fabricates a value for a field the caller
    /// didn't ask to set), and `at: self.at` — this `SpPr`'s own
    /// [`ChildRef`], the identical "no prior captured position to
    /// preserve, purely a well-defined filler" convention
    /// [`Xfrm::set_off`]/[`Xfrm::set_ext`] already use one level down for
    /// their own freshly-created [`PointEl`]/[`SizeEl`].
    pub fn xfrm_or_insert(&mut self) -> &mut Xfrm {
        let at = self.at;
        self.xfrm.get_or_insert_with(|| Xfrm {
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
            off: None,
            ext: None,
            ch_off: None,
            ch_ext: None,
            unknown_attrs: Vec::new(),
            unknown: UnknownBag::default(),
            at,
        })
    }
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

/// A single ECMA `EG_ColorChoice` color-choice element's *base* value —
/// SPEC-01's `ColorSpec` type (named in the `a:rPr`/`a:pPr` field tables
/// but not itself given a worked grammar there), used by `a:rPr`'s
/// `a:solidFill`/`a:highlight` rows and `a:pPr`'s `a:buClr` row alike —
/// all three wrap exactly one of these six choices, never more than one,
/// per `EG_ColorChoice`'s own ECMA definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorValue {
    /// `a:schemeClr@val`, the scheme-slot name verbatim (e.g. `accent1`,
    /// `phClr`) — resolving it against a theme's color scheme + clrMap is
    /// `xenon-core::theme`'s job (`resolve_scheme_color_name`), not this
    /// crate's.
    Scheme(String),
    /// `a:srgbClr@val`, the six-hex-digit string verbatim (kept as
    /// authored text, not pre-parsed to RGB bytes — hex validation is
    /// resolution's job, the same division of labor [`RunProps::lang`]
    /// already follows for its own string field).
    Srgb(String),
    /// `a:sysClr@val` (the named system color) plus its `@lastClr`
    /// fallback hex (LR-A2: the only part of `sysClr` this engine ever
    /// actually resolves, since there is no live system-color source);
    /// both verbatim.
    Sys {
        /// `@val`.
        name: String,
        /// `@lastClr`; `None` = absent (an ECMA-conformant `sysClr`
        /// always carries it, but this crate types the lexical space,
        /// not a requirement, same posture every other field here
        /// follows).
        last_clr: Option<String>,
    },
    /// `a:prstClr@val`, the named preset color, verbatim.
    Preset(String),
    /// `a:hslClr@hue,@sat,@lum`, verbatim as authored (hue in 1/60000
    /// degree, sat/lum in Pct1000 — ECMA `CT_HslColor`).
    Hsl {
        /// `@hue`.
        hue: i32,
        /// `@sat`.
        sat: i32,
        /// `@lum`.
        lum: i32,
    },
    /// `a:scrgbClr@r,@g,@b`, verbatim as authored (each Pct1000 — ECMA
    /// `CT_ScRgbColor`).
    ScRgb {
        /// `@r`.
        r: i32,
        /// `@g`.
        g: i32,
        /// `@b`.
        b: i32,
    },
}

/// One color-choice wrapper (`a:solidFill`/`a:highlight`/`a:buClr`): its
/// base [`ColorValue`] plus provenance among its own parent's typed
/// children. Deliberately **not** independently decomposed into
/// typed/bag at this depth (the same "read-only value projection, no
/// further split" posture [`SpacingSpec`] already established for its own
/// wrapped leaf) — **with one deliberate difference from that
/// precedent**: the matched color element is *not* required to be
/// childless. Real-world decks routinely wrap an `a:schemeClr` in its own
/// LR-A2 transform-op children (`a:tint`/`a:shade`/`a:lumMod`/`a:lumOff`/
/// `a:satMod`/`a:hueMod`/`a:alpha`/`a:alphaMod`/`a:alphaOff`) —
/// `xenon-core::theme`'s entire color-transform pipeline exists to
/// resolve exactly this shape — so requiring childlessness the way
/// [`SpacingSpec`]'s wrapped `a:spcPct`/`a:spcPts` leaves do (true
/// ECMA-conformant childless leaves; a child there is a genuine anomaly)
/// would make this row untypable for most themed colors actually found in
/// the wild. Those transform-op children, when present, are simply not
/// reflected in [`ColorSpec::value`] — resolving them stays
/// `xenon-core::theme`'s job over the original bytes; this wrapper's own
/// span still round-trips verbatim via `at` regardless of what this
/// projection captures, the same loss-free guarantee every other
/// read-only projection in this crate relies on. Flagged as a deliberate,
/// spec-reading judgement call, not a transcription of any explicit
/// SPEC-01 wording — SPEC-01 names the `ColorSpec` type but does not
/// itself define its shape or this childless-vs-not distinction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorSpec {
    /// The base color value.
    pub value: ColorValue,
    /// Provenance.
    pub at: ChildRef,
}

/// `a:latin`/`a:ea`/`a:cs` (SPEC-01 `a:rPr` table's combined "a:latin/ea/
/// cs@typeface" row, ECMA `CT_TextFont`): a childless leaf with a required
/// `@typeface`; `@panose`/`@pitchFamily`/`@charset` (its other ECMA
/// attributes) stay in `unknown_attrs`, not separately named since the
/// table only names `@typeface`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFace {
    /// `@typeface`, verbatim.
    pub typeface: String,
    /// Unmodeled attributes, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Provenance.
    pub at: ChildRef,
}

/// `a:rPr/a:hlinkClick` (SPEC-01 `a:rPr` table's hyperlink row, ECMA
/// `CT_Hyperlink`), promoted from a mined-`@r:id`-only copy to a real
/// typed, positioned child (as of the slice that added
/// [`crate::edit::set_run_hyperlink_and_reserialize`]) — the write
/// primitive needs a [`ChildRef`] to know where among `a:rPr`'s own typed
/// children a replaced/freshly-inserted `a:hlinkClick` belongs, the exact
/// same requirement [`ColorSpec`]'s own doc comment already establishes
/// for `a:solidFill`/`a:highlight`. A childless leaf with a required
/// `@r:id`, the same shape [`FontFace`]'s own doc comment states for
/// `@typeface` — [`crate::lift::hlink_click_fields`]'s own trial requires
/// BOTH: `@r:id` is itself OPTIONAL on ECMA's own `CT_Hyperlink` (an
/// action-only hyperlink, e.g. `action="ppaction://hlinksldjump"`, carries
/// no relationship at all), and `CT_Hyperlink` additionally allows two
/// optional children (`a:snd`, `a:extLst`) this crate does not model — an
/// `a:hlinkClick` missing `@r:id`, or carrying either child, fails the
/// trial and stays raw in [`RunProps::unknown`] instead, same "preserve
/// authored value beats a lossy guess" posture every other typed leaf
/// here follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HlinkClick {
    /// `@r:id`, verbatim — a relationship id, resolved via the rel graph
    /// against the OWNING PART's own `.rels` file, never interpreted here
    /// (RT class V, same posture [`Picture::image_rel`]'s own doc comment
    /// already takes for its own mined relationship id).
    pub r_id: String,
    /// Unmodeled attributes (`@invalidUrl`, `@action`, `@tgtFrame`,
    /// `@tooltip`, `@history`, `@highlightClick`, `@endSnd`), recorded
    /// order. **Not** reproduced by
    /// [`crate::edit::set_run_hyperlink_and_reserialize`]'s own Insert/
    /// Replace path — that primitive always writes a fresh `a:hlinkClick`
    /// carrying `@r:id` alone (a stated, wholesale-replace limitation, the
    /// same posture [`crate::edit::SlideBackgroundEdit`]'s own doc comment
    /// already takes for `p:bg`'s own wholesale content replacement) —
    /// this field still exists for READ-side fidelity (a caller inspecting
    /// an untouched, mined [`RunProps::hlink_click`] can see what else was
    /// authored) and because an UNTOUCHED `a:hlinkClick` still round-trips
    /// its own complete original bytes verbatim regardless (via its own
    /// captured [`ChildRef`], never reconstructed from these fields at
    /// all).
    pub unknown_attrs: Vec<RawAttr>,
    /// Provenance.
    pub at: ChildRef,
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
/// `a:latin`/`a:ea`/`a:cs@typeface` ([`FontFace`]), `a:solidFill`/
/// `a:highlight` ([`ColorSpec`]), and `a:hlinkClick` ([`HlinkClick`], the
/// table's remaining four rows) are typed, closing out SPEC-01's `a:rPr`
/// table in full: all three needed a typed representation this crate now
/// has (see those types' own doc comments) — `hlinkClick` originally
/// landed as a mined-`@r:id`-only copy, then was promoted to a full
/// [`HlinkClick`] child ([`HlinkClick`]'s own doc comment states exactly
/// why/when). Full resolution of a resolved hyperlink target is the rel
/// graph's job, never this crate's.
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
    /// `a:latin`.
    pub latin: Option<FontFace>,
    /// `a:ea`.
    pub ea: Option<FontFace>,
    /// `a:cs`.
    pub cs: Option<FontFace>,
    /// `a:solidFill`.
    pub color: Option<ColorSpec>,
    /// `a:highlight`.
    pub highlight: Option<ColorSpec>,
    /// `a:hlinkClick`, typed — see [`HlinkClick`]'s own doc comment for
    /// exactly which authored shapes lift into this field vs. stay raw in
    /// [`RunProps::unknown`] instead.
    pub hlink_click: Option<HlinkClick>,
    /// Unmodeled attributes, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (`a:ln`, the non-solid fill choices, `a:effectLst`/
    /// `a:effectDag`, `a:uLnTx`/`a:uLn`, `a:uFillTx`/`a:uFill`, `a:sym`, an
    /// `a:hlinkClick` that failed [`HlinkClick`]'s own trial (missing
    /// `@r:id`, or carrying `a:snd`/`a:extLst`), `a:hlinkMouseOver`,
    /// `a:extLst`, …), anchored.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

impl RunProps {
    /// **First-slice mutation primitive** (not part of SPEC-07's frozen
    /// `apply_transaction` op set — see [`crate::edit::set_run_color_and_reserialize`]'s
    /// own doc comment for the full scope statement of the standalone
    /// "mutate a value, then re-save" proof this method exists to serve).
    ///
    /// Sets this run's `a:solidFill/a:srgbClr@val` to the given RGB
    /// triple. Deliberately takes real `r`/`g`/`b: u8` channels rather
    /// than a pre-formatted hex string: every one of the 16.7M possible
    /// `(r, g, b)` combinations is representable this way, and there is
    /// no separate "is this valid hex" validation step to get wrong or
    /// accidentally skip — invalid input is unrepresentable by
    /// construction, the disciplined shape REL-REQ-5 asks for.
    ///
    /// When this run already had a color ([`RunProps::color`] was
    /// `Some`), that [`ColorSpec::at`] provenance is reused — the new
    /// value re-emits at the exact same position among `a:rPr`'s typed
    /// children. When it was `None`, `at` is filled with this
    /// `RunProps`'s own [`ChildRef`] purely so the field has a
    /// well-defined value: it is **not** meaningful placement provenance
    /// for a child that was never actually captured at any position (it
    /// didn't exist to be captured). Callers doing real re-emission
    /// (like [`crate::edit::set_run_color_and_reserialize`]) must record
    /// "did this run have a color before calling this method" themselves,
    /// separately, before calling it — that fact is what decides where a
    /// freshly-inserted `a:solidFill` belongs among `a:rPr`'s other typed
    /// children, and this method has no way to hand it back out after
    /// the fact.
    pub fn set_solid_fill_rgb(&mut self, r: u8, g: u8, b: u8) {
        let hex = format!("{r:02X}{g:02X}{b:02X}");
        let at = self.color.as_ref().map_or(self.at, |c| c.at);
        self.color = Some(ColorSpec {
            value: ColorValue::Srgb(hex),
            at,
        });
    }

    /// Sets this run's `a:hlinkClick@r:id` to `r_id` — the hyperlink
    /// counterpart of [`RunProps::set_solid_fill_rgb`] one field over
    /// (identical "reuse prior [`ChildRef`], only the addressed value
    /// changes" posture — see that method's own doc comment for the full
    /// reasoning, which applies here unchanged). `r_id` is a bare
    /// relationship id string (e.g. `"rId7"`); this method neither mints
    /// nor validates it — [`crate::edit::set_run_hyperlink_and_reserialize`]
    /// owns minting a fresh, collision-free id against the target part's
    /// own `.rels` file before ever calling this method, a concern this
    /// crate's read/mutate-only [`crate::tree`] module has no business
    /// owning (relationship ids are minted and resolved entirely against
    /// `.rels` XML / the rel graph, never interpreted here — the same
    /// "mined copy… never interpreted here" posture [`HlinkClick::r_id`]'s
    /// own doc comment already takes for the READ side). Always starts a
    /// fresh [`HlinkClick::unknown_attrs`] (`vec![]`) even when replacing
    /// an already-authored one — [`HlinkClick::unknown_attrs`]'s own doc
    /// comment states why the write side never attempts to carry those
    /// forward.
    pub fn set_hlink_click(&mut self, r_id: String) {
        let at = self.hlink_click.as_ref().map_or(self.at, |h| h.at);
        self.hlink_click = Some(HlinkClick {
            r_id,
            unknown_attrs: Vec::new(),
            at,
        });
    }

    /// Sets this run's `a:rPr@b` (bold). Simpler than
    /// [`RunProps::set_solid_fill_rgb`]: `@b` is one of `a:rPr`'s own
    /// *attributes*, not a child element, so there is no [`ChildRef`]/
    /// position bookkeeping to do here at all — XML attributes are
    /// unordered (unlike `a:rPr`'s schema-ordered typed children), so the
    /// emit side is free to rebuild the attribute list without any of the
    /// placement care [`RunProps::set_solid_fill_rgb`] needs. See
    /// [`crate::emit::build_run_props_start_tag`] for where this field
    /// actually reaches the output bytes.
    pub fn set_bold(&mut self, bold: bool) {
        self.bold = Some(bold);
    }

    /// Sets this run's `a:rPr@i` (italic). See [`RunProps::set_bold`]'s own
    /// doc comment — identical shape, no position bookkeeping needed.
    pub fn set_italic(&mut self, italic: bool) {
        self.italic = Some(italic);
    }

    /// Sets this run's `a:rPr/a:highlight` to a solid sRGB colour.
    ///
    /// Same "reuse the prior [`ChildRef`] when there was one" posture as
    /// [`RunProps::set_solid_fill_rgb`] one field over -- only the
    /// addressed value changes, so a replaced child keeps its position
    /// among its siblings.
    pub fn set_highlight_rgb(&mut self, r: u8, g: u8, b: u8) {
        let hex = format!("{r:02X}{g:02X}{b:02X}");
        let at = self.highlight.as_ref().map_or(self.at, |c| c.at);
        self.highlight = Some(ColorSpec {
            value: ColorValue::Srgb(hex),
            at,
        });
    }

    /// Sets this run's `a:rPr/a:latin@typeface`, verbatim. Same "reuse the
    /// prior [`ChildRef`] when there was one" posture as
    /// [`RunProps::set_solid_fill_rgb`]: only the addressed value changes,
    /// so a replaced child keeps its position among its siblings.
    pub fn set_latin_typeface(&mut self, typeface: String) {
        let (at, unknown_attrs) = match self.latin.take() {
            Some(face) => (face.at, face.unknown_attrs),
            None => (self.at, Vec::new()),
        };
        self.latin = Some(FontFace {
            typeface,
            unknown_attrs,
            at,
        });
    }

    /// Sets this run's `a:rPr@strike`. Same "no position bookkeeping"
    /// shape as [`RunProps::set_bold`] -- an attribute, not a child, so
    /// there is no [`ChildRef`] to carry forward.
    pub fn set_strike(&mut self, strike: StrikeKind) {
        self.strike = Some(strike);
    }

    /// Sets this run's `a:rPr@cap`. See [`RunProps::set_strike`].
    pub fn set_caps(&mut self, caps: CapsKind) {
        self.caps = Some(caps);
    }

    /// Sets this run's `a:rPr@spc` (letter spacing/tracking) in
    /// centipoints. Negative tightens; ECMA bounds neither direction, so
    /// unlike [`RunProps::set_size_centipt`] this is infallible.
    pub fn set_tracking_centipt(&mut self, spc: i32) {
        self.tracking_centipt = Some(spc);
    }

    /// Sets this run's `a:rPr@baseline` in Pct1000 (positive =
    /// superscript, negative = subscript, `0` = on the baseline).
    /// Infallible for the same reason as
    /// [`RunProps::set_tracking_centipt`].
    pub fn set_baseline_pct1000(&mut self, baseline: i32) {
        self.baseline_pct1000 = Some(baseline);
    }

    /// Sets this run's `a:rPr@u` to the given full [`UnderlineKind`]. The
    /// fuller primitive underlying [`RunProps::set_underline`]'s simple
    /// on/off convenience form — same "no position bookkeeping" shape as
    /// [`RunProps::set_bold`]/[`RunProps::set_italic`].
    pub fn set_underline_kind(&mut self, kind: UnderlineKind) {
        self.underline = Some(kind);
    }

    /// Sets this run's `a:rPr@lang` -- the language its text is written
    /// in, as an IETF tag (`"en-GB"`, `"de-DE"`, `"zh-Hans"`).
    ///
    /// **What this is for, since nothing in this engine renders
    /// differently because of it.** `@lang` is what a consumer's
    /// spell-checker, hyphenator and screen reader read; PowerPoint
    /// writes it on every run it creates, and a deck assembled by a tool
    /// that omits it gets spell-checked against whatever language the
    /// reader's copy happens to default to. It is metadata, and it is
    /// metadata every other editor lets you set.
    ///
    /// The value is written verbatim; this engine does not validate it
    /// against BCP 47, because the format does not either
    /// (`ST_Lang` is `xsd:string`) and a deck in the wild may carry a
    /// tag no table of ours knows.
    pub fn set_lang(&mut self, lang: String) {
        self.lang = Some(lang);
    }

    /// Sets this run's underline on/off in the same simple boolean shape
    /// [`RunProps::set_bold`]/[`RunProps::set_italic`] already take:
    /// `true` -> [`UnderlineKind::Single`] (the standard "turn underline
    /// on" case); `false` -> [`UnderlineKind::None`], an *explicit* "no
    /// underline" (`@u="none"` at emit time), not simply clearing the
    /// field back to `None`/absent. This is a deliberate choice, kept
    /// consistent with `set_bold false` / `set_italic false`: those two
    /// also write an explicit `Some(false)` (emitted as `@b="0"`/`@i="0"`)
    /// rather than removing the attribute, so a caller turning a style
    /// *off* always gets an explicit, authored "off" in the output, not a
    /// silently-absent attribute that would instead inherit through the
    /// paragraph/list-style/placeholder chain (SPEC-01 §16 posture this
    /// struct's own doc comment already discusses). Delegates to
    /// [`RunProps::set_underline_kind`].
    pub fn set_underline(&mut self, underline: bool) {
        self.set_underline_kind(if underline {
            UnderlineKind::Single
        } else {
            UnderlineKind::None
        });
    }

    /// Sets this run's `a:rPr@sz` (font size, centipoints). Same "no
    /// position bookkeeping" shape as [`RunProps::set_bold`]/
    /// [`RunProps::set_italic`]/[`RunProps::set_underline_kind`] — `@sz` is
    /// another one of `a:rPr`'s own plain *attributes*, not a child
    /// element, so [`crate::emit::build_run_props_start_tag`] rebuilds it
    /// the identical substitute-in-place-or-omit-or-append way it already
    /// does for `b`/`i`/`u` (see that function's own doc comment).
    ///
    /// **Unlike** `set_bold`/`set_italic`/`set_underline_kind`, this one is
    /// fallible: `bold: bool` and `UnderlineKind`'s 18 named variants are
    /// both types whose entire value space is already legal ECMA input (no
    /// validation step to get wrong or skip, the same "unrepresentable by
    /// construction" shape [`RunProps::set_solid_fill_rgb`]'s own doc
    /// comment already establishes for its `u8` RGB channels) — `centipt:
    /// i32` has no such luck: SPEC-01's own field table (the
    /// `CharacterProps.*` row, transcribing ECMA `ST_TextFontSize`) gives
    /// this attribute a real, narrower legal range, `100..=400_000`
    /// centipoints (1pt through 4000pt), that plain `i32` does not enforce
    /// on its own. REL-REQ-5 asks for "reject a nonsensical value cleanly
    /// rather than writing malformed XML" — a value outside that range
    /// would round-trip as syntactically well-formed but ECMA-nonconformant
    /// XML if written anyway, so this method validates at the one point a
    /// fresh value actually enters the model (a caller-supplied edit, not
    /// an already-authored value being read back — [`crate::lift`]'s own
    /// read side deliberately does **not** range-check `sz_centipt`,
    /// "preserve authored value beats a lossy guess"/"type the lexical
    /// space, don't range-validate at lift" — this setter's stricter
    /// posture is for *new* values a caller is about to write, not for
    /// values already sitting in a file this crate is just carrying
    /// through).
    ///
    /// Returns `true` and sets [`RunProps::sz_centipt`] to `Some(centipt)`
    /// when `centipt` is in range; returns `false` and leaves
    /// [`RunProps::sz_centipt`] completely untouched otherwise — never
    /// clamps or otherwise fabricates a substitute value (REL-REQ-5:
    /// degrade gracefully, never fabricate). Callers that want a named,
    /// reportable error instead of a bare `bool` (e.g.
    /// [`crate::edit::set_run_style_and_reserialize`]) check this return
    /// value themselves and translate a `false` into their own error type.
    #[must_use = "a false return means the value was rejected and RunProps::sz_centipt was left \
                  unchanged -- ignoring it silently drops the edit"]
    pub fn set_size_centipt(&mut self, centipt: i32) -> bool {
        if !Self::SZ_CENTIPT_RANGE.contains(&centipt) {
            return false;
        }
        self.sz_centipt = Some(centipt);
        true
    }

    /// `a:rPr@sz`'s ECMA-legal range, `ST_TextFontSize`: SPEC-01's own
    /// `CharacterProps.*` field-table row states it plainly — "size in
    /// centipoints u32, valid 100..=400000" — 1pt through 4000pt.
    /// [`RunProps::set_size_centipt`]'s own range check, named so the bound
    /// is stated in exactly one place rather than repeated as a magic
    /// literal at every call/test site that needs it.
    pub const SZ_CENTIPT_RANGE: core::ops::RangeInclusive<i32> = 100..=400_000;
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

/// A percentage-or-point value: SPEC-01 §16 gives this exact two-way
/// ECMA choice — a `*Pct@val` child (Pct1000, thousandths of a percent;
/// `100000` = 100%) or a `*Pts@val` child (centipoints) — to **both**
/// `a:pPr`'s spacing row (`a:lnSpc`/`a:spcBef`/`a:spcAft`, each
/// independently wrapping one of `a:spcPct`/`a:spcPts`) and its
/// bullet-size row (`a:buSzPct`/`a:buSzPts`, un-wrapped direct siblings of
/// `a:pPr` instead), so one type serves both shapes: only the *value*
/// differs, never the choice's own structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PctOrPts {
    /// `*Pct@val`, Pct1000.
    Pct(i32),
    /// `*Pts@val`, centipoints.
    Pts(i32),
}

/// One `a:pPr` spacing child (`a:lnSpc`/`a:spcBef`/`a:spcAft`): its
/// resolved [`PctOrPts`] value plus provenance among `a:pPr`'s typed
/// children. The wrapper element itself carries no ECMA-defined
/// attributes (`CT_TextSpacing` is a pure one-child container) and is not
/// independently decomposed into typed/bag here — its whole span,
/// whatever it contains, is preserved verbatim via this `ChildRef` at the
/// `a:pPr` capture (the emit side reconstructs typed children from their
/// raw source span, never from re-serialized model fields — B.5), so
/// nothing is lost by keeping only a read-only value projection at this
/// depth rather than a further nested `UnknownBag`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpacingSpec {
    /// The resolved value.
    pub value: PctOrPts,
    /// Provenance.
    pub at: ChildRef,
}

/// `a:buSzPct`/`a:buSzPts` (SPEC-01 §16 `a:pPr` table's "bullet size"
/// row): same [`PctOrPts`]-plus-provenance shape as [`SpacingSpec`], named
/// separately since these two are direct, un-wrapped `a:pPr` children
/// (the leaf with `@val` *is* the matched element, not a further child of
/// a wrapper) — see [`SpacingSpec`]'s own doc comment for why no nested
/// `UnknownBag` is kept at this depth either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BulletSize {
    /// The resolved value.
    pub value: PctOrPts,
    /// Provenance.
    pub at: ChildRef,
}

/// `a:buNone` / `a:buChar` / `a:buAutoNum` (SPEC-01 §16 `a:pPr` table's
/// "bullet" row, an ECMA choice of exactly one). `a:buAutoNum@type` is
/// typed as a plain `String` (RT class V — verbatim, no canonicalization,
/// same posture [`RunProps::lang`] already takes) rather than an invented
/// closed enum: SPEC-01's own table gives this whole row "enum+payload"
/// for the *outer* choice only, unlike `@u`'s explicit "enum(17)" or
/// `@algn`'s "enum(l,ctr,r,...)" — there is no table-given lexical space
/// for `@type`'s own real ECMA `ST_TextAutonumberScheme` vocabulary (~20
/// named schemes) to transcribe, so inventing one here would be
/// extrapolating past what SPEC-01 actually specifies. Flagged as a
/// spec-reading judgement call, not a transcription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BulletKind {
    /// `a:buNone` (explicit: this paragraph has no bullet).
    None,
    /// `a:buChar@char` (a literal bullet glyph; `String` rather than
    /// `char` since an authored glyph may be more than one Unicode
    /// scalar, e.g. a combining sequence).
    Char(String),
    /// `a:buAutoNum@type[,@startAt]` (an auto-numbered bullet).
    AutoNum {
        /// `@type`, verbatim.
        scheme: String,
        /// `@startAt`; `None` = absent (ECMA default 1, not synthesized
        /// here — no table-given default to transcribe, same posture
        /// `startAt`'s sibling fields in this struct already take).
        start_at: Option<i32>,
    },
}

/// `a:pPr`'s own bullet-kind child, resolved plus provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bullet {
    /// The resolved kind.
    pub kind: BulletKind,
    /// Unmodeled attributes on the matched element, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Provenance.
    pub at: ChildRef,
}

/// `a:buFont@typeface` (SPEC-01 §16 `a:pPr` table's "bullet face" half of
/// the combined "bullet face/color" row — `a:buClr`, the color half, is
/// typed separately as a [`ColorSpec`], [`ParaProps::bullet_clr`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulletFont {
    /// `@typeface`, verbatim.
    pub typeface: String,
    /// Unmodeled attributes, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Provenance.
    pub at: ChildRef,
}

/// `a:tab@algn` (`ST_TextTabAlignType`, 4 named values). Not itself named
/// as its own SPEC-01 row (`a:tabLst` is given only as an opaque "Vec"),
/// so no default is asserted here — absent stays `None` rather than
/// synthesizing ECMA's own schema default (`l`), the same "don't
/// synthesize past what SPEC-01's own table states" posture every field
/// here without a table-given default follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAlignKind {
    /// `l`.
    Left,
    /// `ctr`.
    Center,
    /// `r`.
    Right,
    /// `dec`.
    Decimal,
}

/// One `a:tabLst` entry (`a:tab`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabStop {
    /// `@pos` in EMU.
    pub pos: i64,
    /// `@algn`; `None` = absent.
    pub algn: Option<TabAlignKind>,
    /// Unmodeled attributes, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Provenance (an internal ordinal among `a:tab` entries — `a:tabLst`
    /// itself is not decomposed into typed/bag at this depth, see
    /// [`SpacingSpec`]'s own doc comment for why that's still
    /// loss-free — so this `ChildRef` is read-only provenance, not a
    /// capture-time anchor).
    pub at: ChildRef,
}

/// `a:tabLst` (SPEC-01 §16 `a:pPr` table): its tab stops in document
/// order, plus provenance among `a:pPr`'s typed children. A single
/// unparseable `a:tab`, or any non-`a:tab` element child, fails the whole
/// list back to `a:pPr`'s bag (same "preserve authored value beats a
/// lossy guess" posture every other typed element here follows);
/// interleaved whitespace between `<a:tab/>` entries is harmless and not
/// separately tracked, since `a:tabLst`'s own span round-trips verbatim
/// one level up regardless of what this read-only projection records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabList {
    /// Tab stops in document order.
    pub stops: Vec<TabStop>,
    /// Provenance.
    pub at: ChildRef,
}

/// `a:pPr` (SPEC-01 §16 attribute-lift table): the scalar-attribute
/// subset [`RunProps`] took of `a:rPr` (see that struct's own doc comment
/// for the "every field `Option`, even where the table names a fixed
/// terminal default" judgement call, which applies identically here:
/// `@algn`'s "l (chain)" and `@lvl`'s "0" are both really chain-resolved
/// through the same paragraph/`lstStyle`/placeholder/layout/master
/// text-style chain `a:rPr`'s own fields resolve through, so eagerly
/// substituting the terminal default at lift time would destroy the same
/// "authored here vs. inherited" distinction) — **plus**, as of this
/// slice, its spacing/bullet/tab-stop *children*: `a:lnSpc`/`a:spcBef`/
/// `a:spcAft` ([`ParaProps::line_spacing`]/`space_before`/`space_after`),
/// `a:buNone`/`a:buChar`/`a:buAutoNum` ([`ParaProps::bullet`]),
/// `a:buSzPct`/`a:buSzPts` ([`ParaProps::bullet_size`]), `a:buFont`
/// ([`ParaProps::bullet_font`]), and `a:tabLst` ([`ParaProps::tab_lst`]).
///
/// `a:buClr` (the table's one remaining row) is typed **as of this
/// slice**, [`ParaProps::bullet_clr`] — the same [`ColorSpec`]
/// [`RunProps`]'s own `a:solidFill`/`a:highlight` rows use, closing
/// SPEC-01's `a:pPr` table in full.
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
    /// `a:lnSpc`.
    pub line_spacing: Option<SpacingSpec>,
    /// `a:spcBef`.
    pub space_before: Option<SpacingSpec>,
    /// `a:spcAft`.
    pub space_after: Option<SpacingSpec>,
    /// `a:buNone`/`a:buChar`/`a:buAutoNum`; `None` = inherit (absent),
    /// same "absent means inherit, not a synthesized value" posture the
    /// table's own "inherit" default names.
    pub bullet: Option<Bullet>,
    /// `a:buSzPct`/`a:buSzPts`.
    pub bullet_size: Option<BulletSize>,
    /// `a:buFont`.
    pub bullet_font: Option<BulletFont>,
    /// `a:buClr` (the color half of the combined "bullet face/color"
    /// table row — see [`BulletFont`]'s own doc comment for the other
    /// half).
    pub bullet_clr: Option<ColorSpec>,
    /// `a:tabLst`.
    pub tab_lst: Option<TabList>,
    /// Unmodeled attributes, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (out-of-subset elements, `a:buClrTx` — the
    /// "follow text" alternative at the same slot, a legitimate choice but
    /// not itself `ColorSpec`-shaped, same posture as an unresolved
    /// `a:gradFill`/`a:blipFill` sibling of `a:solidFill` — …), anchored.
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

/// `a:normAutofit` / `a:spAutoFit` / `a:noAutofit` (SPEC-01 §16
/// `a:bodyPr` table's two autofit rows — one underlying ECMA choice
/// group, split across two table rows since `a:normAutofit` carries its
/// own sub-attributes). [`AutofitKind::Normal`]'s own
/// `font_scale_pct1000`/`ln_spc_reduction_pct1000` synthesize the table's
/// own stated `100000`/`0` default when the attribute itself is absent on
/// an authored `<a:normAutofit/>` — a literal, non-chain, table-given
/// default local to *this* occurrence (not resolved through any
/// inheritance chain), the same posture [`Xfrm::rot_60kdeg`] already
/// takes for `@rot` — unlike the chain-sensitive fields elsewhere in this
/// crate that stay `Option` with no synthesized fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutofitKind {
    /// `a:noAutofit`.
    None,
    /// `a:spAutoFit`.
    Shape,
    /// `a:normAutofit`.
    Normal {
        /// `@fontScale` in Pct1000; absent defaults to `100000` (100%).
        font_scale_pct1000: i32,
        /// `@lnSpcReduction` in Pct1000; absent defaults to `0`.
        ln_spc_reduction_pct1000: i32,
    },
}

/// `a:bodyPr`'s own autofit child, resolved plus provenance among
/// `a:bodyPr`'s typed children (the wrapper/leaf itself is not
/// independently decomposed into typed/bag at this depth — see
/// [`SpacingSpec`]'s own doc comment for why that's still loss-free).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Autofit {
    /// The resolved kind.
    pub kind: AutofitKind,
    /// Provenance.
    pub at: ChildRef,
}

/// `a:bodyPr` (SPEC-01 §16 attribute-lift table): the scalar-attribute
/// subset [`RunProps`]/[`ParaProps`] took of `a:rPr`/`a:pPr` — **plus**,
/// as of this slice, its autofit child ([`BodyPr::autofit`],
/// `a:normAutofit`/`a:spAutoFit`/`a:noAutofit`).
///
/// `a:prstTxWarp` (the table's one remaining row) stays deliberately
/// **not** typed — SPEC-01's own table marks this row `U (declared
/// A-row)`, i.e. explicitly declared unmodeled by the spec itself (an
/// Appendix-G "A" grid state), not a gap this slice left behind. It stays
/// in [`BodyPr::unknown`] wholesale.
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
    /// `a:normAutofit`/`a:spAutoFit`/`a:noAutofit`.
    pub autofit: Option<Autofit>,
    /// Unmodeled attributes, recorded order.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (`a:prstTxWarp`, …), anchored — see this
    /// struct's own doc comment for why `a:prstTxWarp` stays opaque.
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
    /// typed attributes fail their trial. Boxed: `BodyPr` grew past
    /// `clippy::large_enum_variant`'s threshold against `ShapeNode`'s
    /// other variants once this slice's autofit child joined its scalar
    /// fields — boxing here (rather than `ShapeNode::Shape` itself, which
    /// would ripple through every exhaustive match on it across
    /// `xenon-core`/`xenon-layout`) keeps the fix local to the one field
    /// that actually grew, with zero call sites outside this crate to
    /// update (`body_pr` is not read anywhere else yet).
    pub body_pr: Option<Box<BodyPr>>,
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

/// `p:blipFill/a:srcRect` — the source-image crop rectangle (ECMA-376
/// `CT_RelativeRect`), each side an `ST_Percentage` in Pct1000
/// (thousandths of a percent, `100_000` = 100%) measured inward from that
/// side of the *source image's own bounds*, absent = `0` (ECMA's own
/// default: that side is not cropped at all). A field can legally be
/// **negative** — the crop rectangle then extends *past* the source
/// image's own edge on that side (real authored decks do this, e.g.
/// `t="52941" b="-17647"`), which a renderer honors by sampling beyond the
/// image's own bounds (this engine's own raster backend already pads
/// out-of-bounds sampling to the nearest edge pixel via
/// `SpreadMode::Pad`, the same behavior real PowerPoint's own edge
/// handling degrades to for this case).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SrcRect {
    /// Left inset, Pct1000 of the source image's own width.
    pub l_pct1000: i32,
    /// Top inset, Pct1000 of the source image's own height.
    pub t_pct1000: i32,
    /// Right inset, Pct1000 of the source image's own width.
    pub r_pct1000: i32,
    /// Bottom inset, Pct1000 of the source image's own height.
    pub b_pct1000: i32,
}

/// `p:pic` — picture (B.3 row: blip `r:embed` resolves via part rels).
/// `p:blipFill` stays in the bag apart from [`Self::src_rect`]; the rel
/// ids are mined copies. **At this model layer, bytes are never
/// decoded** — `image_rel`/`image_link` are mined relationship-id/link
/// strings only, never resolved to media-part content here (D14's own
/// model/engine split). This is no longer the *whole engine's* posture,
/// though: SPEC-17 MEDIA-REQ-1's own raster-image row has since been
/// promoted from "not decoded" to "decoded" for **PNG only**, at the
/// `xenon-core`/`xenon-raster` layers, at render time
/// (`docs/decisions/media-intake-001-png-raster-decode.md`) —
/// `xenon_core::image::resolve_slide_images` resolves this struct's own
/// `image_rel` to the target media part's raw bytes, and
/// `xenon_raster::image::decode_png` decodes and paints them. This
/// struct itself, and this crate as a whole, still carries only the
/// mined reference, never the decoded pixels.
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
    /// `p:blipFill/a:srcRect`, already defaulted (each side `0` when the
    /// element or that specific attribute is absent — [`SrcRect`]'s own
    /// doc comment). Mined copy; `p:blipFill` itself otherwise stays
    /// entirely in [`Self::unknown`].
    pub src_rect: SrcRect,
    /// `p:blipFill/a:blip/a:grayscl` presence — ECMA-376 `CT_Blip`'s own
    /// `EG_ColorTransform` choice group (real siblings: `a:biLevel`,
    /// `a:duotone`, `a:alphaModFix`, `a:alphaModOff` — real-file need,
    /// `Test_Examples/pptx/oxpt_PB001-Input1.pptx` slide1's own layout
    /// picture, `<a:blip r:embed="rId2" cstate="print"><a:grayscl/></a:blip>`).
    /// `true` only for a direct `<a:grayscl/>` child; `false` for its
    /// absence *or* for any of the other, unrecognized `EG_ColorTransform`
    /// choices — narrow first slice, this specific element only. Mined
    /// copy (a presence bit, not a further-structured value — `a:grayscl`
    /// itself has no attributes); `a:blip` otherwise stays entirely in
    /// [`Self::unknown`], same posture [`Self::src_rect`]'s own doc
    /// comment already states for `a:srcRect`.
    pub grayscale: bool,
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

/// `p:graphicFrame`'s `a:graphic/a:graphicData@uri` (SPEC-01's
/// `GraphicFrame.graphic_ref: GraphicRef`, "URI + rel Id; internals
/// preserved-opaque in v0.1"). **Only `uri` is typed here** — the field
/// table's "+ rel Id" half has no single well-defined extraction across
/// arbitrary graphic-data kinds: a chart nests `<c:chart r:id="…"/>`, a
/// SmartArt diagram nests `<dgm:relIds r:dm="…" r:lo="…" r:qs="…"
/// r:cs="…"/>` (four ids, not one), a table (`a:tbl`) has no relationship
/// at all, and OLE/other vendor extensions vary again — picking "the" rel
/// id generically, without parsing internals (which "preserved-opaque in
/// v0.1" rules out), would mean guessing which child's attribute the field
/// table means. A registry-disciplined spec edit should either narrow the
/// type to `uri`-only or name the specific per-kind extraction; until then
/// this struct follows the honest subset, and `a:graphic`'s full subtree —
/// including whatever rel-id-bearing child it has — stays bag-preserved
/// wholesale on [`GraphicFrame::unknown`], so no content survives worse
/// than before this type existed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicRef {
    /// `a:graphicData@uri`, verbatim. Mined copy.
    pub uri: String,
}

/// One `a:tbl` (DrawingML table), mined out of a `p:graphicFrame` whose
/// `graphic_ref.uri` is the table graphic-data URI — [`GraphicFrame::table`]'s
/// own doc comment states the "mined copy, not a serialization source"
/// posture this struct follows; see that field for the full scope
/// statement. Column count is `col_widths_emu.len()`; a row's own cell
/// count may legitimately differ from it (a malformed/unusual deck) —
/// consumers index defensively, never assuming the two agree, same as the
/// pre-existing `xenon-core::table::RawTable` raw-byte scanner (a
/// downstream crate this one cannot depend on or doc-link to — ARCH-REQ-1
/// — described here only in prose) this type mirrors the scope of; see
/// [`GraphicFrame::table`] for why the two nonetheless coexist rather than
/// one replacing the other.
///
/// **Typed here** (this v0.1 slice's whole scope, deliberately narrow —
/// Gaps.md §10 / SPEC-01 §7, SPEC-05):
/// 1. the grid: column widths (`a:tblGrid/a:gridCol@w`) and row heights
///    (`a:tr@h`), both EMU, authored values used verbatim (never
///    reconciled against the graphic frame's own `p:xfrm/a:ext`, never
///    recomputed from content);
/// 2. each cell's own plain text, grouped by paragraph and run
///    (`a:tc/a:txBody/a:p/a:r` — `a:t`'s decoded text content, plus a
///    directly-authored `a:rPr@sz` when present).
///
/// **Still opaque** (all deliberate, none silently dropped — every byte
/// named below still survives verbatim in [`GraphicFrame::unknown`], this
/// struct just does not additionally expose it in typed form):
/// - `a:tblPr@firstRow`/`@bandRow`/`a:tableStyleId` and the `tblStyleLst`
///   part it points into — no banding, no theme-derived cell colors typed.
/// - `a:tcPr` entirely — no per-cell fill, no borders-per-side, no
///   vertical anchor, no cell margins.
/// - `gridSpan`/`rowSpan`/`hMerge`/`vMerge` — merged cells are read as
///   however many plain `a:tc` elements are actually present; no cell
///   spans multiple grid positions in this type.
/// - `a:br`/`a:fld` inside a paragraph, and every `a:rPr` attribute other
///   than `@sz` (color, bold, italic, font, …) — only `a:r`'s own text and
///   `@sz` are mined; a run's full [`Run`]/[`RunProps`] typed form is not
///   reused here (see [`GraphicFrame::table`]'s own doc comment for why).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// `a:tblGrid/a:gridCol@w`, in document order, EMU, verbatim.
    pub col_widths_emu: Vec<i64>,
    /// `a:tr` elements, in document order.
    pub rows: Vec<TableRow>,
}

/// One `a:tr`, mined as part of [`Table`] — see that struct's own doc
/// comment for exact scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRow {
    /// `a:tr@h`, EMU, verbatim; `0` if absent/unparseable (defensive
    /// degrade, never a fabricated non-zero default — REL-REQ-5 posture,
    /// same choice `xenon-core::table::RawTableRow::height_emu` already
    /// makes for the identical field).
    pub height_emu: i64,
    /// `a:tc` elements, in document order.
    pub cells: Vec<TableCell>,
}

/// One `a:tc`, mined as part of [`Table`]. Absent `a:txBody` (legal, if
/// unusual) mines as zero paragraphs, never an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCell {
    /// `a:txBody/a:p` elements, each holding its own `a:r` runs, both in
    /// document order.
    pub paragraphs: Vec<Vec<TableRun>>,
}

/// One `a:r` inside a table cell's paragraph, mined as part of [`Table`].
/// A run with no `a:t` at all mines as an empty-text entry rather than
/// being dropped — structurally present, just nothing to shape (mirrors
/// [`Paragraph::runs`]'s own posture for an equivalent case at the
/// slide-body level).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRun {
    /// `a:t`'s own decoded text content (the same
    /// [`xenon_xml::text::element_text`] decode every typed [`Run::text`]
    /// already goes through, applied here to a table's own `a:t` instead).
    pub text: String,
    /// This run's own directly-authored `a:rPr@sz` (hundredths of a
    /// point), or `None` when absent/unparseable — no chain resolution
    /// (`p:lstStyle`/theme/placeholder), "directly authored or nothing," a
    /// deliberately narrower posture than [`RunProps`]'s own `sz` field
    /// (which SPEC-01 does resolve through inheritance for slide-body
    /// text) since a table cell's own inheritance chain is out of this
    /// slice's scope entirely.
    pub sz_centipt: Option<i32>,
}

/// `p:graphicFrame` — charts/tables/SmartArt/OLE frames (SPEC-01 §7,
/// `GraphicFrame.graphic_ref`). Internals stay entirely bag-preserved
/// (`a:graphic` in full, [`GraphicRef`]'s own doc comment explains why
/// only `uri` is mined out) — v0.1 types only enough to place the frame:
/// identity, placeholder link, and its own `p:xfrm`. Unlike every other P0
/// shape kind, that `p:xfrm` is a **direct child**, not nested in a
/// `p:spPr` — ECMA's `CT_GraphicalObjectFrame` has no `p:spPr`/fill/line
/// choice group at all, so there is deliberately no `sp_pr` field here and
/// nothing paints for a `GraphicFrame` yet; only its bounds participate in
/// layout (geometry/scene resolution), the same "framed; internals opaque"
/// posture SPEC-01's own edge-case table names for an unknown graphic URI.
/// **Exception, added on top of that posture rather than replacing it**:
/// [`GraphicFrame::table`] additionally mines a table's own grid/cell-text
/// content in typed form — see that field's own doc comment for exactly
/// what changes and what does not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicFrame {
    /// Derived identity.
    pub id: ObjectId,
    /// Authored `cNvPr@id`, verbatim. Mined copy.
    pub cnvpr_id: u32,
    /// Authored `cNvPr@name`. Mined copy.
    pub name: String,
    /// Placeholder link (`p:nvGraphicFramePr/p:nvPr/p:ph`); `None` = not a
    /// placeholder. Mined copy — same "look itself up in the layout/master
    /// `p:sp` placeholder chain, never itself a placeholder candidate"
    /// posture as [`Picture::ph`] (a layout-side table/chart placeholder
    /// *prompt* is itself a generic `p:sp`; the real `p:graphicFrame` only
    /// appears once content is inserted on a slide).
    pub ph: Option<PhRef>,
    /// The frame's own 2D transform (typed via the shared [`Xfrm`], not
    /// wrapped in [`SpPr`] — see this struct's own doc comment for why).
    /// `None` = absent in source (ECMA marks it required, but this stays
    /// `Option` like every other xfrm site — never synthesized).
    pub xfrm: Option<Xfrm>,
    /// The graphic's own mined `uri` (see [`GraphicRef`]'s own doc
    /// comment); `None` when `a:graphic/a:graphicData@uri` is absent or
    /// unparseable (an anomaly worth a diagnostic — the frame still lifts,
    /// framed).
    pub graphic_ref: Option<GraphicRef>,
    /// The graphic's own mined [`Table`] content — see that struct's own
    /// doc comment for the exact typed-vs-opaque scope split. `None` in
    /// three cases, deliberately not distinguished by this field alone: (1)
    /// this frame is not a table at all (a chart/SmartArt/OLE frame — the
    /// overwhelmingly common case, since most `GraphicFrame`s are not
    /// tables) — the expected shape, never diagnosed as an anomaly (see
    /// `build_graphic_frame`'s own doc comment in `crates/xenon-model/src/
    /// lift.rs`, which stays kind-agnostic about `uri` on purpose and so
    /// cannot itself tell this case apart from the next two); (2) it has an
    /// `a:graphicData` but no `a:tbl` child to mine; or (3) it has one but
    /// `a:tblGrid` contains zero parseable `a:gridCol` entries (nothing to
    /// lay a grid out with) — never a half-built [`Table`] with an empty
    /// grid, same "never a fabricated non-empty shell" posture as every
    /// other `Option`-typed field in this module. Cases (2) and (3) *are*
    /// distinguished from case (1) — a diagnostic, not a richer enum, marks
    /// the difference — but one layer up, not here: this crate cannot
    /// itself know which `uri` string means "table" (that classification
    /// is downstream — [`GraphicRef`]'s own doc comment states the
    /// identical reasoning for why `uri` stays an opaque string in this
    /// crate), so the layer that already owns that classification does the
    /// diagnosing instead (this project's `xenon-core::shape_kind::
    /// slide_malformed_table_frame_ids` classification, reported by
    /// `xenon-core::verify::collect_malformed_table_diagnostics` — a
    /// downstream crate this one cannot depend on or doc-link to —
    /// ARCH-REQ-1 — described here only in prose, the identical posture
    /// `xenon-core::table`'s own mention two paragraphs down already takes).
    ///
    /// **This field is a MINED COPY, exactly like `graphic_ref.uri` above
    /// — it changes nothing about round-trip.** `a:graphic` in full,
    /// including this exact `a:tbl` subtree byte-for-byte, still sits
    /// entirely inside [`GraphicFrame::unknown`] below: the lift's own
    /// `build_graphic_frame` never calls `capture_children` on anything
    /// under `a:graphic` (only `p:xfrm` is a capture candidate for this
    /// struct), so nothing is removed from the bag to make room for this
    /// field — [`crate::emit`]'s reconstruction path
    /// (`emit_group_child_with_rewritten_xfrm` and every other
    /// `GraphicFrame` emit site) reads only `xfrm`/`graphic_ref`/`unknown`
    /// to rebuild `p:graphicFrame` bytes; `table` is never consulted
    /// there, so it cannot desync emission even if a future edit changed
    /// it (no edit op does, in this slice). A reader who wants the table's
    /// grid/cell text can now read this field directly instead of
    /// re-parsing `unknown`'s raw bytes (this project's pre-existing
    /// `xenon-core::table` byte-scanner does exactly that re-parse today,
    /// kept as-is rather than switched over in this slice — see that
    /// module's own doc comment).
    pub table: Option<Table>,
    /// `p:graphicFrame/a:graphic/a:graphicData/p:oleObj@spid`, mined
    /// separately from [`Self::graphic_ref`] rather than folded into
    /// [`GraphicRef`] itself — that struct's own doc comment explains why
    /// it deliberately stays kind-agnostic (`uri` only): `spid` is
    /// `CT_OleObject`'s own attribute (ECMA-376 §19.3.2.4), meaningful
    /// only for the one OLE/embedded-object sub-kind, not something every
    /// `a:graphicData` child has an equivalent of. `None` covers both "not
    /// an OLE frame at all" (a chart/table/SmartArt/unrecognized
    /// extension — `p:oleObj` only ever exists inside an OLE-classified
    /// `a:graphicData` to begin with, so this is `None` for every other
    /// kind unconditionally, not a case this field's own reader needs to
    /// gate on) and "an OLE frame whose own `p:oleObj` has no `spid`, or
    /// an undecodable one" (rare — every real `Test_Examples/pptx/
    /// poi_45541_Footer.pptx`-family fixture authors one).
    ///
    /// PowerPoint's own bridge from this value to a renderable preview
    /// picture is the pre-OOXML VML compatibility layer: a slide's own
    /// `vmlDrawing` relationship, when present, authors a `<v:shape
    /// id="…">` whose `id` matches this `spid` verbatim, wrapping a
    /// `<v:imagedata o:relid="…">` that resolves — through the VML part's
    /// OWN separate `.rels` file — to the real image PowerPoint shows in
    /// this frame's place (`p:oleObj`'s own `p:embed`/`p:link`/`r:id`
    /// name only the opaque OLE payload itself, never a renderable
    /// picture). See `xenon_core::vml`'s own module doc comment for the
    /// full mechanism and `xenon_core::image::resolve_slide_ole_preview_images`
    /// for where this field is actually consumed.
    pub ole_spid: Option<String>,
    /// Unmodeled attributes.
    pub unknown_attrs: Vec<RawAttr>,
    /// Unmodeled children (`p:nvGraphicFramePr`, `a:graphic` in full, …),
    /// anchored.
    pub unknown: UnknownBag,
    /// Provenance.
    pub at: ChildRef,
}

/// One node of the shape tree (P0 subset: the B.3 rows for `p:sp`,
/// `p:pic`, `p:grpSp`; `p:cxnSp` joined as [`ShapeNode::Connector`], and
/// `p:graphicFrame` joined as [`ShapeNode::GraphicFrame`] — DM-REQ-8:
/// subset membership changes what can be *said*, never whether content
/// *survives*).
///
/// **`Connector` reuses [`Shape`] itself, rather than a dedicated struct**
/// — a literal transcription of SPEC-01 §17's own core-model reference
/// listing (`pub enum ShapeNode { Shape(Shape), Group(GroupShape),
/// Connector(Shape), Picture(Picture), GraphicFrame(GraphicFrame) }`), not
/// this crate's own invention: `p:cxnSp`'s ECMA shape (`CT_Connector`:
/// `p:nvCxnSpPr`, `p:spPr`, `p:style?`, `p:extLst?`) is exactly the same
/// "id/name/placeholder-link/spPr" shape [`Shape`] already types for
/// `p:sp`, minus a `p:txBody` (`CT_Connector` has none — [`Shape::body`]
/// is always `None` for a lifted connector, never omitted from the type,
/// so every existing `Shape`-shaped consumer keeps working unchanged). The
/// one real structural difference, `p:nvCxnSpPr/p:cNvCxnSpPr`'s own
/// `a:stCxn`/`a:endCxn` connection-site anchors, has no SPEC-01 field-table
/// row at all (not named anywhere in this crate's own reference listing)
/// — those two elements stay bag-preserved wholesale inside [`Shape::
/// unknown`], mined by nothing, same "not yet named by the spec, so not
/// yet typed" posture every other out-of-subset child in this crate
/// follows. `GraphicFrame`, by contrast, **is** its own dedicated struct
/// (see its own doc comment) since it has no `p:spPr`/`p:txBody` at all —
/// nothing to gain from reusing [`Shape`]'s shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapeNode {
    /// `p:sp`.
    Shape(Shape),
    /// `p:pic`.
    Picture(Picture),
    /// `p:grpSp`.
    Group(GroupShape),
    /// `p:cxnSp` — see this enum's own doc comment for why this variant
    /// wraps [`Shape`] rather than a dedicated struct.
    Connector(Shape),
    /// `p:graphicFrame` — see [`GraphicFrame`]'s own doc comment.
    GraphicFrame(GraphicFrame),
}

impl ShapeNode {
    /// The node's derived identity.
    pub fn id(&self) -> ObjectId {
        match self {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => s.id,
            ShapeNode::Picture(p) => p.id,
            ShapeNode::Group(g) => g.id,
            ShapeNode::GraphicFrame(gf) => gf.id,
        }
    }

    /// The node's provenance.
    pub fn at(&self) -> ChildRef {
        match self {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => s.at,
            ShapeNode::Picture(p) => p.at,
            ShapeNode::Group(g) => g.at,
            ShapeNode::GraphicFrame(gf) => gf.at,
        }
    }

    /// The node's own unknown-children bag.
    pub fn unknown_bag(&self) -> &UnknownBag {
        match self {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => &s.unknown,
            ShapeNode::Picture(p) => &p.unknown,
            ShapeNode::Group(g) => &g.unknown,
            ShapeNode::GraphicFrame(gf) => &gf.unknown,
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
    /// `p:cSld`-level unmodeled children (`p:custDataLst`, `p:controls`,
    /// `p:extLst`, …), anchored. `p:bg` itself is no longer among these —
    /// see [`LiftedPart::bg`]'s own doc comment.
    pub csld_unknown: UnknownBag,
    /// `p:cSld/p:bg` (ECMA-376 `CT_Background`), when present — a SIBLING
    /// of `p:spTree` at this same `p:cSld` level (`CT_CommonSlideData`'s
    /// own fixed sequence: `bg?, spTree, custDataLst?, controls?,
    /// extLst?` — `p:bg`, when authored, is always `p:cSld`'s own FIRST
    /// child, strictly before `p:spTree`), not a descendant of it the way
    /// every shape/run this crate's other typed fields address is.
    /// Promoted out of [`LiftedPart::csld_unknown`] into this dedicated
    /// slot for [`crate::edit::set_slide_background_and_reserialize`]:
    /// this crate's "typed exactly when some part of it must be
    /// re-writable from the model" rule ([`tree`](self)'s own module doc)
    /// is satisfied by the first clause alone, the same way `a:xfrm`
    /// joined the typed subset for [`set_shape_transform_and_reserialize`].
    ///
    /// Provenance only — this crate does **not** further type `p:bgPr`'s
    /// own `EG_FillProperties` fill choice (`a:noFill`/`a:solidFill`/
    /// `a:gradFill`/`a:blipFill`/`a:pattFill`) or `p:bgRef`'s style-matrix
    /// `@idx`/color child at all: every write this crate currently offers
    /// through this field replaces `p:bg`'s entire content wholesale
    /// (ECMA's own `CT_Background` choice group — `bgPr` XOR `bgRef` —
    /// makes a partial edit of whichever one was there incoherent), so
    /// there is no per-field bag/anchor bookkeeping the way [`SpPr`]/
    /// [`RunProps`] need for their own, genuinely mutable-in-part,
    /// sub-structure. `None` when this part's `p:cSld` has no `p:bg`
    /// child at all (ECMA marks it `minOccurs="0"` on
    /// `CT_CommonSlideData`) — a real, common case (background inherited
    /// from the layout/master chain, spec04.tex's own "slide `p:bg` ->
    /// layout `p:bg` -> master `p:bg` -> default (white)" resolution
    /// order), not an error.
    pub bg: Option<ChildRef>,
    /// The shape tree.
    pub tree: ShapeTree,
}

/// One `p:sldIdLst/p:sldId` entry (App K B.3's "`p:sldMasterIdLst`/
/// `p:sldIdLst` -> ordered id lists; `r:id` resolves via part rels" row),
/// mined read-only from the presentation part — see [`LiftedPresentation`]'s
/// own doc comment for why this stays a mined copy rather than a claimed,
/// bag-owning element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideIdRef {
    /// `p:sldId@id`, the bare numeric slide id (distinct from `@r:id`;
    /// nothing in SPEC-01 uses this value for anything normative — mined
    /// alongside `r_id` for completeness). `None` when absent or
    /// unparseable.
    pub id: Option<u32>,
    /// `p:sldId@r:id`: the relationship id that resolves, via the owning
    /// part's own rels — a separate step this type deliberately does not
    /// take (INV-5 "references, not values; the model never resolves",
    /// the same posture [`Picture::image_rel`] already follows for its own
    /// relationship id) — to a real slide part. `None` when absent
    /// (an authoring anomaly: ECMA requires it) or when the attribute
    /// cannot be resolved to the officeDocument relationships namespace at
    /// all; see [`crate::lift::lift_presentation`]'s own diagnostic for
    /// that case.
    pub r_id: Option<String>,
    /// Provenance: ordinal among sibling `p:sldId` entries in document
    /// order (the INV-6 ordering this type exists to preserve) and the
    /// node index into the source tree.
    pub at: ChildRef,
}

/// One `p:sldMasterIdLst/p:sldMasterId` entry — the exact `p:sldIdLst/
/// p:sldId` sibling row from App K B.3's "ordered id lists; `r:id`
/// resolves via part rels" mining recipe, applied to the master-id list
/// instead of the slide-id list. Kept as its own type rather than a type
/// alias for [`SlideIdRef`]: the two lists are mined from different
/// elements under a different field
/// (`Presentation.masters`, not `Presentation.slide_ids`), and a reader
/// following `LiftedPresentation::master_ids` shouldn't have to
/// cross-reference `SlideIdRef`'s own doc comment (which talks about
/// slides) to know what this value is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideMasterIdRef {
    /// `p:sldMasterId@id` (`ST_SlideMasterId`, ECMA's own reserved range
    /// starts at `0x80000000`/2147483648 — well within `u32`). `None` when
    /// absent or unparseable.
    pub id: Option<u32>,
    /// `p:sldMasterId@r:id`: the relationship id, resolved via the owning
    /// part's own rels — a separate step this type deliberately does not
    /// take (INV-5), same posture as [`SlideIdRef::r_id`]. `None` when
    /// absent (an authoring anomaly: ECMA requires it) or unresolvable to
    /// the relationships namespace.
    pub r_id: Option<String>,
    /// Provenance: ordinal among sibling `p:sldMasterId` entries in
    /// document order, and the node index into the source tree.
    pub at: ChildRef,
}

/// The presentation part's single optional `p:notesMasterIdLst/
/// p:notesMasterId` entry. **No bare numeric `id` field**, unlike
/// [`SlideIdRef`]/[`SlideMasterIdRef`]: ECMA's `CT_NotesMasterIdListEntry`
/// carries only `r:id` — there is no numeric `id` attribute on this
/// element at all (confirmed against the schema, and against 19 real
/// `p:notesMasterId` occurrences scanned across `Test_Examples/pptx`
/// while scoping this type: every one carries `r:id` alone). Adding a
/// permanently-`None` `id` field here to mirror the other two types would
/// misrepresent the schema, so it is simply omitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesMasterIdRef {
    /// `p:notesMasterId@r:id`, same resolution posture as
    /// [`SlideIdRef::r_id`]. `None` when absent (ECMA requires it) or
    /// unresolvable to the relationships namespace.
    pub r_id: Option<String>,
    /// Provenance: the node index into the source tree (no ordinal field:
    /// ECMA's `CT_NotesMasterIdList` allows at most one `notesMasterId`
    /// child, so there is nothing to be the Nth of).
    pub at: ChildRef,
}

/// The lift of `ppt/presentation.xml` (App K B.3's `p:presentation ->
/// Presentation` row): [`slide_size`](LiftedPresentation::slide_size),
/// [`slide_ids`](LiftedPresentation::slide_ids),
/// [`master_ids`](LiftedPresentation::master_ids), and
/// [`notes_master_id`](LiftedPresentation::notes_master_id) typed per
/// SPEC-01 §4's field table (`Presentation.slide_size`/`.slide_ids`/
/// `.masters`/`.notes_masters`), everything else on the root
/// (`p:notesSz`, `p:defaultTextStyle`, `p:embeddedFontLst`, …) preserved
/// wholesale in one root-level [`UnknownBag`] — **not** individually
/// claimed/captured the way shape-tree elements are (see this type's own
/// "mined copies" paragraph below for why `p:sldSz`/`p:sldIdLst`/
/// `p:sldMasterIdLst`/`p:notesMasterIdLst` themselves are included in
/// that same bag, not excluded from it).
///
/// **`p:defaultTextStyle` specifically stays unqueryable through *this*
/// type**, but is no longer unqueryable crate-wide: `xenon_core::text::
/// default_text_style_algn` now reads it for paragraph-alignment
/// resolution (the `Test_Examples/pptx/poi_45541_Footer.pptx` slide1
/// non-placeholder-shape fixture bug its own doc comment has the pixel
/// evidence for) — via a direct `RawTree` walk over the officeDocument
/// part's own tree (`xenon_core::presentation::presentation_raw_tree`),
/// never through this lift. Same posture the master `p:txStyles` tiers
/// (`xenon_core::text::master_tx_style_algn` and siblings) already have:
/// also never lifted into a typed `xenon-model` field, also read by a
/// direct `RawTree` walk from `xenon-core` instead. `p:defaultTextStyle`
/// would still be a reasonable future addition to this type's own field
/// table, mirroring `p:txStyles`, if a caller ever needs more of it than
/// alignment (size/font/color, the same narrow slice `ResolvedRunStyle`'s
/// own doc comment already discloses as unread for the master tier too).
///
/// **Deliberately narrower than the full SPEC-01 `Document`/`Presentation`
/// object graph** (the §4 reference listing's `masters: Vec<MasterId>`/
/// `notes_masters: Vec<NotesMasterId>` as real identity types resolved
/// into the object graph, `theme_by_master`, per-slide `Slide` entities
/// with `ObjectId`s and `layout_ref`, the DM-A2 validation pass) — that
/// remains open, a separate and larger ticket (`docs/PROGRESS.md`'s own
/// Next list). `master_ids`/`notes_master_id` below are a first, narrow
/// slice toward those two fields specifically — bare mined id/`r:id`
/// pairs, the exact same "reference, not a resolved value" posture
/// `slide_ids` already established for `Presentation.slide_ids` — **not**
/// the real `MasterId`/`NotesMasterId` object-graph types themselves,
/// which would need `ObjectId`s and actual part resolution this type
/// still deliberately doesn't do. This type only lifts the single part
/// `ppt/presentation.xml` on its own, the same one-part-at-a-time scope
/// [`crate::lift::lift_part`] already keeps for slide-bearing parts;
/// nothing here resolves an `r:id` to an actual part or `ObjectId`
/// (`xenon_core::presentation::slide_order` already does that resolution
/// step for `slide_ids`, imperatively, over a `Package`'s rel graph — a
/// natural future caller of `master_ids`/`notes_master_id` too, not yet
/// wired to either).
///
/// **`slide_size`/`slide_ids`/`master_ids`/`notes_master_id` are all mined
/// copies** (RT class V, the same posture [`Picture::image_rel`]/
/// `a:hlinkClick@r:id` already use), not claimed typed children: none has
/// a v0.1 mutation op that would ever rewrite it, so this crate's own
/// "typed when re-writable, or owns typed descendants, or a field table
/// names it" rule ([`tree`](self)'s module doc) is satisfied here by the
/// third clause alone — SPEC-01's field table names all four rows
/// (directly for `slide_size`/`slide_ids`; `master_ids`/`notes_master_id`
/// as the mined-reference precursor to the field table's `masters`/
/// `notes_masters` rows). `p:sldSz`/`p:sldIdLst`/`p:sldMasterIdLst`/
/// `p:notesMasterIdLst` themselves therefore stay wholesale in `unknown`,
/// byte-preserved regardless of whether the mined read below succeeds —
/// the same "bytes are authoritative even when the model can't use them"
/// discipline INV-1 requires everywhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiftedPresentation {
    /// The part name (lookup form) this lift was keyed to.
    pub part_name: String,
    /// Arena index of the root `p:presentation` element at lift time.
    pub root_node: usize,
    /// `p:sldSz@cx`/`@cy` (`Presentation.slide_size`); `None` when absent
    /// or unparseable — an authoring anomaly for a required ECMA
    /// attribute (SPEC-15's own compatibility note records that
    /// PowerPoint itself defaults an absent `p:sldSz` to 16:9 rather than
    /// treating it as an error; this type does not synthesize that
    /// default — callers needing it should use
    /// `xenon_core::presentation::DEFAULT_SLIDE_W_EMU`/`_H_EMU` the same
    /// way `xenon_core::presentation::slide_size_emu` already does, or
    /// their own documented fallback).
    pub slide_size: Option<SizeEmu>,
    /// `p:sldIdLst/p:sldId` in document order (`Presentation.slide_ids`,
    /// INV-6); may be empty — a valid, if degenerate, zero-slide deck is
    /// a named SPEC-01 edge case, not an error.
    pub slide_ids: Vec<SlideIdRef>,
    /// `p:sldMasterIdLst/p:sldMasterId` in document order (the mined-copy
    /// precursor to `Presentation.masters`); may be empty — ECMA does not
    /// structurally require this list either, mirroring `slide_ids`'s own
    /// zero-entry posture rather than treating an empty/absent list as an
    /// error.
    pub master_ids: Vec<SlideMasterIdRef>,
    /// The presentation part's single optional `p:notesMasterIdLst/
    /// p:notesMasterId` (the mined-copy precursor to
    /// `Presentation.notes_masters`); `None` covers both "no
    /// `p:notesMasterIdLst` at all" and "present but its one child
    /// absent/unparseable" — this slice does not need to distinguish those
    /// two cases (nothing downstream consumes this field yet, unlike
    /// `slide_ids`, whose absent-vs-empty distinction
    /// `xenon_core::presentation::slide_order`'s fallback trigger already
    /// depends on — see the fiftieth run's own account in
    /// `docs/PROGRESS.md`); revisit if a future caller ever needs the
    /// distinction.
    pub notes_master_id: Option<NotesMasterIdRef>,
    /// Every child of the root element, unclaimed (see this type's own
    /// doc comment for why `p:sldSz`/`p:sldIdLst`/`p:sldMasterIdLst`/
    /// `p:notesMasterIdLst` are included here too, not excluded as
    /// "already typed").
    pub unknown: UnknownBag,
    /// Unmodeled attributes on the root `p:presentation` element itself.
    pub unknown_attrs: Vec<RawAttr>,
}
