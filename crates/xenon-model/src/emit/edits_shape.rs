//! What an edit asks of a shape: the vocabulary for its transform, fill,
//! outline, adjustments, identity and effects.

/// What (if anything) one edit did to one of `a:xfrm`'s own `a:off`/`a:ext`
/// children — the exact same three-variant shape [`ColorEdit`](super::edits_text::ColorEdit) already
/// established for `RunProps::color` (untouched / freshly inserted /
/// replacing a known prior ordinal), needed independently for `a:off` and
/// `a:ext` since [`crate::edit::ShapeTransformEdit`] lets a caller set
/// either one alone, or both, in the same call.
///
/// Kept as its own, separately named enum rather than reusing [`ColorEdit`](super::edits_text::ColorEdit)
/// directly: the two enums' variants are structurally identical, but
/// [`ColorEdit`](super::edits_text::ColorEdit)'s own name and doc comment are color-specific, and
/// `emit_run_props`'s already-tested logic reads cleanest against a
/// color-named type — renaming it into a shared, generic name would touch
/// that already-working, already-tested path for no real reduction in
/// complexity (this module would still need two independently-tracked
/// values of the shared type, one per xfrm child, exactly as many call
/// sites as the two-enum version costs). A fresh, identically-shaped enum
/// costs one small duplicated definition and keeps every existing
/// color-path call site, test, and doc comment untouched — the safer
/// choice for a slice whose own hard requirement is "keep
/// `set_run_style_and_reserialize`'s own existing behavior and tests
/// completely unaffected."
#[derive(Debug, Clone, Copy)]
pub enum XfrmChildEdit {
    /// This edit did not touch this child at all -- it is exactly whatever
    /// it was before the edit (`None`, or a pre-existing
    /// [`crate::tree::PointEl`]/[`crate::tree::SizeEl`] untouched by this
    /// call).
    Untouched,
    /// This edit set a fresh value; the child was `None` before.
    Inserted,
    /// This edit replaced an already-authored child; carries that prior
    /// child's own captured ordinal (same meaning [`ColorEdit::Replaced`](super::edits_text::ColorEdit::Replaced)'s
    /// own doc comment already gives its own `ordinal`).
    Replaced {
        /// The prior `a:off`/`a:ext`'s own captured ordinal among
        /// `a:xfrm`'s typed children.
        ordinal: u32,
    },
}

/// Which of `a:xfrm`'s own three ATTRIBUTES (`rot`/`flipH`/`flipV`) one edit
/// touched — the attribute-level counterpart of [`XfrmChildEdit`]'s own
/// child-ELEMENT edit signal for `a:off`/`a:ext`. Needed as its own
/// explicit signal (rather than read back out of [`Xfrm::rot_60kdeg`](crate::tree::Xfrm::rot_60kdeg)/
/// `flip_h`/`flip_v`'s own current value, the way `build_run_props_start_tag`
/// reads `RunProps::sz`/`b`/`i`/`u`'s own `Option`-ness) because those three
/// `Xfrm` fields are typed as plain, always-populated values (SPEC-01's
/// attribute-lift table gives each of them a defined ECMA default rather
/// than an absent/present distinction worth modeling as `Option` — see
/// [`Xfrm`](crate::tree::Xfrm)'s own doc comment) — so "the field's current value" alone can
/// never distinguish "this edit just set rot to 0" from "rot was already 0
/// (or absent, defaulting to 0) and this edit never touched it at all", the
/// distinction `build_xfrm_start_tag` needs to decide whether to rewrite
/// each attribute or reproduce it byte-for-byte from the source. Three
/// independent bools, not one combined flag: [`crate::edit::ShapeTransformEdit`]
/// lets a caller touch any subset of `rot_60kdeg`/`flip_h`/`flip_v` in one
/// call, exactly like its own `off`/`ext` pair.
#[derive(Debug, Clone, Copy, Default)]
pub struct XfrmAttrsEdit {
    /// This edit touched `Xfrm::rot_60kdeg` (via [`Xfrm::set_rotation`](crate::tree::Xfrm::set_rotation)).
    pub rot: bool,
    /// This edit touched `Xfrm::flip_h` (via [`Xfrm::set_flip_h`](crate::tree::Xfrm::set_flip_h)).
    pub flip_h: bool,
    /// This edit touched `Xfrm::flip_v` (via [`Xfrm::set_flip_v`](crate::tree::Xfrm::set_flip_v)).
    pub flip_v: bool,
}

impl XfrmAttrsEdit {
    /// True when at least one of the three attributes was touched — the
    /// gate [`emit_xfrm`](super::xfrm::emit_xfrm) uses to decide whether `a:xfrm`'s own start tag
    /// needs rebuilding at all (an all-`false` value means the existing
    /// "reuse the whole element verbatim via [`wrap_element`](super::raw::wrap_element)" path stays
    /// completely unchanged, exactly as it was before this type existed).
    pub(super) fn touched_any(self) -> bool {
        self.rot || self.flip_h || self.flip_v
    }
}

/// Bundles both `a:xfrm` children's own edit signals, its own three
/// attributes' edit signal, plus `a:xfrm` itself's own pre-edit state,
/// threaded from [`crate::edit::set_shape_transform_and_reserialize`]
/// (which captures all of this BEFORE mutating, the same "snapshot prior
/// state before mutating" pattern that module's own
/// `set_run_color_and_reserialize` already uses for [`ColorEdit`](super::edits_text::ColorEdit)) down to
/// [`emit_sp_pr`](super::xfrm::emit_sp_pr)/[`emit_xfrm`](super::xfrm::emit_xfrm).
#[derive(Debug, Clone, Copy)]
pub struct XfrmEdit {
    /// The edit signal for `a:off`.
    pub off: XfrmChildEdit,
    /// The edit signal for `a:ext`.
    pub ext: XfrmChildEdit,
    /// The edit signal for `a:xfrm`'s own `rot`/`flipH`/`flipV`
    /// attributes — see [`XfrmAttrsEdit`]'s own doc comment.
    pub attrs: XfrmAttrsEdit,
    /// `Some(prior xfrm's own captured ordinal)` when `a:xfrm` itself
    /// already existed on this shape's `p:spPr` before this edit (rebuild
    /// in place at that slot, reusing its own original start/end tag bytes
    /// verbatim when `attrs` is untouched, or rebuilding just the start tag
    /// via `build_xfrm_start_tag` when it isn't — see [`emit_xfrm`](super::xfrm::emit_xfrm)'s own
    /// doc comment); `None` when `a:xfrm` itself is being freshly inserted
    /// into `p:spPr`'s own content (no prior ordinal to preserve, and no
    /// original tag bytes to reuse either — the same `ColorEdit::Inserted`-
    /// style "ordinal: None" posture, generalized here to the parent
    /// `a:xfrm` element itself, one level up from where [`ColorEdit`](super::edits_text::ColorEdit)
    /// applies it to `a:solidFill`).
    pub xfrm_ordinal: Option<u32>,
}

/// New value for `p:spPr`'s own direct fill-choice slot — the resolved,
/// already-validated payload [`crate::edit::set_shape_fill_and_reserialize`]
/// threads through [`EditKind::ShapeFill`](super::edit_kind::EditKind::ShapeFill) down to
/// `render_fill_bytes`/[`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill). `Copy` (a fixed `[u8; 6]`,
/// never a `String`) so [`EditKind`](super::edit_kind::EditKind) itself can keep its own established
/// `Copy` derive — `emit_sp_tree`/`emit_group`'s own loop-based
/// recursive descent already depends on `edit_kind: EditKind` being `Copy`
/// (each is called with `edit_kind` passed by value, potentially more than
/// once per loop, across sibling shapes) — see
/// `crate::edit::rgb_hex_bytes`'s own doc comment for the upstream
/// validation guaranteeing every `Solid` payload is exactly six uppercase
/// ASCII hex digits by construction, so this conversion is lossless.
// NOT `Copy`: a gradient carries its stops. It was `Copy` while every
// variant was a scalar; the enum is moved exactly once per edit, so the
// marker bought nothing worth contorting the type to keep.
#[derive(Debug, Clone)]
pub enum FillWrite {
    /// Write an explicit `<a:noFill/>`.
    NoFill,
    /// Write `<a:solidFill><a:srgbClr val="..."/></a:solidFill>` with this
    /// uppercase hex RGB value.
    Solid([u8; 6]),
    /// Write an `<a:blipFill>` referencing an already-added image part
    /// through this relationship id, using this `r:embed` attribute
    /// spelling (the owning part's own prefix for the relationships
    /// namespace — which is not guaranteed to be `r`).
    Picture {
        /// e.g. `r:embed`.
        embed_attr: String,
        /// e.g. `rId3`.
        rid: String,
    },
    /// Write an `<a:gradFill>` from this spec.
    ///
    /// Owned rather than borrowed: a borrow would put a lifetime on
    /// [`EditKind`](super::edit_kind::EditKind) and every signature that carries one, to save moving
    /// a handful of stops exactly once.
    Gradient(GradientWrite),
}

/// A gradient to write into a fill slot.
///
/// **Narrower than ECMA on purpose.** `CT_GradientFillProperties` allows
/// any `EG_ColorChoice` per stop, a `@flip`, a `@rotWithShape`, a
/// `a:tileRect`, and either `a:lin` or `a:path` with a `a:fillToRect`.
/// This writes sRGB stops and one of two shapes, which is the subset a
/// caller can describe through the op grammar — and, critically, the
/// subset [`gradient_is_recognized`] can read back, which is what lets a
/// gradient this crate wrote be REPLACED later instead of becoming
/// permanent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradientWrite {
    /// Two or more stops, in the order given.
    pub stops: Vec<GradientStopWrite>,
    /// Linear at an angle, or radial from the centre.
    pub kind: GradientKindWrite,
}

/// One gradient stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradientStopWrite {
    /// `a:gs@pos`, ECMA `ST_PositiveFixedPercentage` — 0..=100000, where
    /// 100000 is 100%.
    pub pos_pct1000: i32,
    /// Six uppercase hex digits, already validated.
    pub rgb_hex: [u8; 6],
}

/// Which of the two gradient shapes to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientKindWrite {
    /// `<a:lin ang="..." scaled="0"/>` — a linear sweep. The angle is in
    /// 60000ths of a degree, clockwise from "left to right", ECMA's own
    /// `ST_PositiveFixedAngle`.
    Linear {
        /// `a:lin@ang`.
        angle_60kdeg: i32,
    },
    /// `<a:path path="circle">` filling to the shape's centre — a radial
    /// burst.
    Radial,
}

/// New value for `a:ln`'s own two independently-settable fields
/// ([`crate::edit::ShapeLineEdit`]'s own doc comment): `w_emu` maps to
/// `a:ln`'s own `@w` ATTRIBUTE (ECMA `ST_LineWidth`, an alias of
/// `ST_Coordinate32` — EMU, narrower than `a:off`/`a:ext`'s own 64-bit
/// `ST_Coordinate`/`ST_PositiveCoordinate`, though
/// [`crate::edit::EditError::InvalidLineWidth`], matching
/// [`crate::edit::EditError::InvalidExtent`]'s own established precedent,
/// only ever rejects a NEGATIVE value — see that variant's own doc comment
/// for why no narrower upper bound is enforced either); `rgb_hex` maps to
/// a nested `a:solidFill/a:srgbClr@val` CHILD, one schema level deeper —
/// see [`LnFillEdit`]'s own doc comment for that child's own independent
/// edit signal. `None` in either field means "this call left that field
/// untouched", not "clear it" — [`crate::edit::ShapeLineEdit`]'s own two
/// fields are independently optional for exactly this reason.
#[derive(Debug, Clone, Copy)]
pub struct LnWrite {
    /// New `@w`, when this edit touches it.
    pub w_emu: Option<i64>,
    /// New solid RGB color, when this edit touches it.
    pub rgb_hex: Option<[u8; 6]>,
    /// New `@cap`, when this edit touches it.
    pub cap: Option<LineCapKind>,
    /// New `a:prstDash@val`, when this edit touches it.
    pub dash: Option<DashKind>,
    /// New join CHOICE child, when this edit touches it.
    pub join: Option<LineJoinKind>,
    /// New `a:headEnd`, when this edit touches it.
    pub head_end: Option<LineEndWrite>,
    /// New `a:tailEnd`, when this edit touches it.
    pub tail_end: Option<LineEndWrite>,
}

impl LnWrite {
    /// True when this edit writes one of `a:ln`'s own CHILD elements
    /// past the fill choice, which is what sends `emit_ln` down the
    /// rebuild path rather than the ordinal-anchored merge.
    pub(crate) fn touches_children(&self) -> bool {
        self.dash.is_some()
            || self.join.is_some()
            || self.head_end.is_some()
            || self.tail_end.is_some()
    }
}

/// One shape's `a:avLst` adjustment guides, by ECMA name.
///
/// Four named fields rather than a map, because ECMA names them
/// `adj`, `adj1`, `adj2`, `adj3` and no preset in this engine's own
/// drawable set reaches further. A fifth would be a field, not a
/// redesign.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AdjustWrite {
    /// `<a:gd name="adj" …>`.
    pub adj: Option<i32>,
    /// `<a:gd name="adj1" …>`.
    pub adj1: Option<i32>,
    /// `<a:gd name="adj2" …>`.
    pub adj2: Option<i32>,
    /// `<a:gd name="adj3" …>`.
    pub adj3: Option<i32>,
}

impl AdjustWrite {
    /// True when this edit writes nothing at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.adj.is_none() && self.adj1.is_none() && self.adj2.is_none() && self.adj3.is_none()
    }

    /// The guides this edit writes, in ECMA's own order.
    pub(crate) fn named(&self) -> impl Iterator<Item = (&'static str, i32)> + '_ {
        [
            ("adj", self.adj),
            ("adj1", self.adj1),
            ("adj2", self.adj2),
            ("adj3", self.adj3),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|v| (name, v)))
    }

    /// This edit's value for one guide name, if it writes it.
    pub(crate) fn value_for(&self, name: &[u8]) -> Option<i32> {
        match name {
            b"adj" => self.adj,
            b"adj1" => self.adj1,
            b"adj2" => self.adj2,
            b"adj3" => self.adj3,
            _ => None,
        }
    }
}

/// One shape's `p:cNvPr` identity attributes.
///
/// NOT `Copy`: three owned strings. [`EditKind`](super::edit_kind::EditKind) gave up its own `Copy`
/// derive two batches ago, so this costs nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdentityWrite {
    /// `@name` — what the shape is called in an editor's selection
    /// list. Not an identifier: ECMA puts no uniqueness rule on it, and
    /// this engine's own object ids are derived elsewhere entirely.
    pub name: Option<String>,
    /// `@descr` — the alt text a screen reader announces.
    pub descr: Option<String>,
    /// `@title` — the alt-text title. Separate from `descr` because
    /// PowerPoint's own Alt Text pane has had both; a caller may set
    /// either alone.
    pub title: Option<String>,
    /// `@hidden` — the Selection Pane's eye. `Some(true)` writes
    /// `hidden="1"`; `Some(false)` REMOVES the attribute rather than
    /// writing `"0"`, because that is what PowerPoint itself leaves
    /// behind when a shape is shown again (asked of PowerPoint: hide a
    /// shape, show it, save -- the attribute is gone).
    pub hidden: Option<bool>,
}

impl IdentityWrite {
    /// True when this edit writes nothing at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.name.is_none() && self.descr.is_none() && self.title.is_none() && self.hidden.is_none()
    }
}

/// `a:prstDash@val` (ECMA `ST_PresetLineDashVal`), all eleven presets.
///
/// **Here rather than in [`crate::tree`], deliberately.** That module is
/// the LIFT model: a type there is a claim that this engine reads the
/// thing out of a document and round-trips it. `a:prstDash` is not
/// lifted -- it stays in [`LnProps::unknown`](crate::tree::LnProps::unknown), byte-verbatim, exactly as
/// that struct's own doc comment says. These four enums are write-only
/// vocabularies, so they live beside [`LnWrite`], which is the only
/// thing that uses them. The same reasoning keeps [`FillWrite`] and
/// [`GradientWrite`] in this file.
///
/// `xenon_raster::backend::DashPattern` is the same vocabulary one
/// direction over, and is NOT reused here: this crate sits below the
/// raster crate, and the two are read/write counterparts over disjoint
/// concerns -- the same read/write split `underline_kind_str`'s own doc
/// comment already describes for `a:rPr@u`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashKind {
    /// `solid`.
    Solid,
    /// `dot`.
    Dot,
    /// `dash`.
    Dash,
    /// `lgDash`.
    LgDash,
    /// `dashDot`.
    DashDot,
    /// `lgDashDot`.
    LgDashDot,
    /// `lgDashDotDot`.
    LgDashDotDot,
    /// `sysDash`.
    SysDash,
    /// `sysDot`.
    SysDot,
    /// `sysDashDot`.
    SysDashDot,
    /// `sysDashDotDot`.
    SysDashDotDot,
}

/// `a:ln@cap` (ECMA `ST_LineCap`) — how a stroke's two ends are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCapKind {
    /// `flat`.
    Flat,
    /// `rnd`.
    Round,
    /// `sq`.
    Square,
}

/// `a:ln`'s own join CHOICE child (`EG_LineJoinProperties`) — how two
/// segments meet at a corner. A choice of three empty elements, not an
/// attribute, which is why it goes through the content rebuild rather
/// than the start tag.
///
/// `a:miter` also carries an optional `@lim`; this engine's renderer
/// fixes the miter limit at 8.0 (see `xenon_raster::backend::LineJoin`),
/// so writing a limit here would author a number nothing in this
/// pipeline reads. `<a:miter/>` bare is what gets written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineJoinKind {
    /// `a:round`.
    Round,
    /// `a:bevel`.
    Bevel,
    /// `a:miter`.
    Miter,
}

/// `a:headEnd@type`/`a:tailEnd@type` (ECMA `ST_LineEndType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEndKind {
    /// `none`.
    None,
    /// `triangle`.
    Triangle,
    /// `stealth`.
    Stealth,
    /// `diamond`.
    Diamond,
    /// `oval`.
    Oval,
    /// `arrow`.
    Arrow,
}

/// `a:headEnd@w`/`@len` (ECMA `ST_LineEndWidth`/`ST_LineEndLength`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEndSize {
    /// `sm`.
    Small,
    /// `med`.
    Medium,
    /// `lg`.
    Large,
}

/// One of `a:ln`'s two line-end children, whole.
///
/// `kind` is required and the two sizes are not: ECMA defaults both when
/// absent, and a caller who only wants an arrowhead should not have to
/// name its proportions. Written as one element, so the pair travels
/// together rather than as two independent attribute writes that could
/// land on different elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineEndWrite {
    /// `@type`.
    pub kind: LineEndKind,
    /// `@w`, when named.
    pub width: Option<LineEndSize>,
    /// `@len`, when named.
    pub length: Option<LineEndSize>,
}

/// What [`crate::edit::set_shape_line_and_reserialize`] did to `a:ln`'s
/// own nested fill-choice CHILD — [`XfrmChildEdit`]'s own three-variant
/// "untouched / freshly inserted / replacing a known prior ordinal" shape,
/// mirrored one schema level deeper (`a:ln`'s own child). This one
/// genuinely needs `Untouched` (unlike `p:spPr`'s own direct fill slot,
/// which [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill) derives implicitly from whether
/// [`crate::lift::scan_sp_pr_fill_and_ln`] found an existing one — that
/// slot is always written, never independently optional):
/// [`crate::edit::ShapeLineEdit::rgb_hex`] IS independently optional, so a
/// line-width-only edit genuinely never touches this child at all. Kept
/// as its own separately-named type rather than reusing [`XfrmChildEdit`]
/// directly — the same "one small duplicated definition, not a shared
/// generic name, so each type stays legible against its own concern"
/// reasoning [`XfrmChildEdit`]'s own doc comment already gives for not
/// reusing [`ColorEdit`](super::edits_text::ColorEdit). `ordinal`, when it appears here, is a REAL,
/// meaningful ordinal (unlike `crate::tree::FillChoice::at`'s/
/// `crate::tree::LnProps::at`'s own filler one) — `a:ln`'s own nested fill
/// child is spliced through the
/// normal typed/[`emit_children`](xenon_xml::emit::emit_children) merge, scoped entirely to `a:ln`'s own
/// [`LnProps::unknown`](crate::tree::LnProps::unknown) bag, which nothing outside this crate's own
/// write-time JIT scan ever reads (see
/// [`crate::lift::scan_sp_pr_fill_and_ln`]'s own doc comment) — only
/// `p:spPr`'s own TOP-level splice needed to abandon the typed/bag system
/// entirely, one level up.
#[derive(Debug, Clone, Copy)]
pub enum LnFillEdit {
    /// This edit did not touch `a:ln`'s own fill child at all.
    Untouched,
    /// This edit set a fresh color; the fill child was `None` before (or
    /// `a:ln` itself is being freshly synthesized — see
    /// `emit_fresh_ln`'s own doc comment for how this variant is
    /// realized differently in that case: no child at all, rather than
    /// verbatim reuse).
    Inserted,
    /// This edit replaced an already-recognized fill choice
    /// (`a:noFill`/`a:solidFill`) at this captured ordinal.
    Replaced {
        /// The prior fill choice's own captured ordinal.
        ordinal: u32,
    },
}

/// New value for `p:spPr`'s own `EG_EffectProperties` slot
/// ([`crate::edit::set_shape_shadow_and_reserialize`]'s own payload,
/// threaded through [`EditKind::ShapeShadow`](super::edit_kind::EditKind::ShapeShadow) down to
/// `render_effect_lst_bytes`/[`emit_sp_pr_effect`](super::effect::emit_sp_pr_effect)) — `Copy`, the same
/// "fixed-width fields only, never a `String`" reason [`FillWrite`]'s own
/// doc comment already gives, so [`EditKind`](super::edit_kind::EditKind) itself keeps its own
/// established `Copy` derive. `rgb_hex` is a validated `[u8; 6]`, never a
/// `String` — see `crate::edit::rgb_hex_bytes`'s own doc comment for the
/// upstream guarantee making this conversion lossless.
#[derive(Debug, Clone, Copy)]
pub struct ShadowWrite {
    /// `a:outerShdw`'s own color choice child, `a:srgbClr@val`.
    pub rgb_hex: [u8; 6],
    /// `a:srgbClr/a:alpha@val` — thousandths of a percent (ECMA
    /// `ST_PositiveFixedPercentage`, `0..=100_000`), always written (this
    /// primitive's `alpha_pct1000` is a required field, never independently
    /// optional the way [`LnWrite::rgb_hex`] is — see
    /// [`crate::edit::ShapeShadowEdit::alpha_pct1000`]'s own doc comment).
    pub alpha_pct1000: u32,
    /// `a:outerShdw@blurRad`, EMU (ECMA `ST_PositiveCoordinate`).
    pub blur_emu: i64,
    /// `a:outerShdw@dist`, EMU (ECMA `ST_PositiveCoordinate`).
    pub dist_emu: i64,
    /// `a:outerShdw@dir`, 60,000ths of a degree (ECMA
    /// `ST_PositiveFixedAngle`).
    pub direction_60kdeg: u32,
}

/// What an effects edit does to `a:effectLst`'s own `a:outerShdw` slot.
///
/// Three states because all three are real and only one of them is a
/// value: leave the slot alone, remove what is there, or write this.
/// The same shape [`AlignEdit`](super::edits_text::AlignEdit) takes for `a:pPr@algn` one element
/// over, and for the same reason -- an `Option<Option<T>>` would say
/// it and read as a puzzle at every use site.
#[derive(Debug, Clone, Copy, Default)]
pub enum ShadowEdit {
    /// This edit does not speak to the shadow.
    #[default]
    Untouched,
    /// Remove `a:outerShdw`.
    Clear,
    /// Write this shadow.
    Set(ShadowWrite),
}

/// The same three states for `a:effectLst`'s own `a:softEdge` slot.
///
/// `a:softEdge` has exactly one attribute, `rad` (ECMA
/// `ST_PositiveCoordinate`, EMU) -- no colour tier, unlike every other
/// effect -- so the `Set` arm carries a bare radius.
#[derive(Debug, Clone, Copy, Default)]
pub enum SoftEdgeEdit {
    /// This edit does not speak to the soft edge.
    #[default]
    Untouched,
    /// Remove `a:softEdge`.
    Clear,
    /// Write a soft edge of this radius, in EMU.
    Set {
        /// `a:softEdge@rad`.
        radius_emu: i64,
    },
}
