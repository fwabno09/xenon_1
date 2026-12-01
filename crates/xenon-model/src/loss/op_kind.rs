//! [`EditOpKind`]: every edit the detector knows the contract of.

use crate::object_id::ObjectId;

/// The op surface this detector carries a typed delta contract for --
/// enumerated from [`crate::edit::RunStyleEdit`]'s five combinable fields
/// (`color_rgb`/`bold`/`italic`/`underline`/`size_centipt`, each split into
/// its own variant here rather than folded into one coarse `RunStyleSet`,
/// matching how this crate already ships them as independently settable
/// fields), [`crate::edit::set_run_text_and_reserialize`]'s own text-only
/// op, and [`crate::edit::ShapeTransformEdit`]'s five combinable fields
/// (`off`/`ext`/`rot_60kdeg`/`flip_h`/`flip_v`, `flip_h`/`flip_v` split into
/// two variants rather than one `ShapeFlipSet` for the same reason --
/// [`crate::edit::ShapeTransformEdit`] lets a caller touch either axis
/// alone). Deliberately not scoped to only the three ops SPEC-07 itself
/// currently freezes (`set_run_text`/`set_shape_transform`/`reset_all`) --
/// this crate has already shipped more granular ops than that, and this
/// detector should be usable against every one of them today.
///
/// **The four shape/paragraph-level ops below join the same scheme.**
/// [`crate::edit::set_shape_fill_and_reserialize`],
/// [`crate::edit::set_shape_line_and_reserialize`],
/// [`crate::edit::set_shape_shadow_and_reserialize`] and
/// [`crate::edit::set_paragraph_alignment_and_reserialize`] are contractible
/// for a reason worth naming rather than assuming: each one **REJECTS**
/// pre-existing content it does not recognize instead of silently
/// overwriting it (`EditError::UnsupportedExistingFill`/
/// `UnsupportedExistingLineFill`/`UnsupportedExistingEffect`/
/// `ParagraphHasUnparseableProperties`, each variant's own doc comment).
/// That rejection is what bounds the set of shapes their output can take:
/// a fill edit can only ever land on a slot that was absent, `a:noFill`, or
/// `a:solidFill` — never `a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`,
/// which never reach the emitter at all — so the contract below can
/// enumerate the reachable delta shapes exhaustively instead of
/// approximating them. Field-granularity follows the same rule the run/
/// transform ops already set: [`crate::edit::ShapeLineEdit`]'s two
/// independently-optional fields (`rgb_hex`/`width_emu`) get two variants,
/// while [`crate::edit::ShapeFillEdit`] (an indivisible `Solid`-or-`None`
/// choice) and [`crate::edit::ShapeShadowEdit`] (every field required, whole
/// slot replaced wholesale — that type's own doc comment) get one each.
///
/// **A fifth op joins the same "rejects unrecognized pre-existing content"
/// scheme**: [`crate::edit::set_paragraph_bullet_and_reserialize`]
/// ([`EditOpKind::ParagraphBulletSet`]) rejects an unparseable pre-existing
/// `a:pPr` exactly the way [`crate::edit::set_paragraph_alignment_and_reserialize`]
/// does (`EditError::ParagraphBulletHasUnparseableProperties`, a distinct
/// variant from that op's own `ParagraphHasUnparseableProperties` — two
/// different guards, not a typo), and its own bullet-choice write surface
/// (`a:buNone`/`a:buChar`/`a:buAutoNum`, [`crate::emit::BulletWrite`]) is
/// exactly as closed as [`EditOpKind::ShapeFillSet`]'s two-tag fill choice —
/// `a:buBlip` (ECMA's fourth `EG_TextBullet` member) is never written by
/// this primitive and is not [`crate::tree::BulletKind`]-typed on the READ
/// side either, so this contract, like [`EditOpKind::ShapeFillSet`]'s own
/// doc comment states for its narrower-than-ECMA fill vocabulary, only ever
/// needs to recognize the three tags the primitive can actually produce.
///
/// **Three more ops cover this crate's first DELETE primitives**
/// ([`EditOpKind::RunDeleted`]/[`EditOpKind::ParagraphDeleted`]/
/// [`EditOpKind::ShapeDeleted`], for
/// [`crate::edit::delete_run_and_reserialize`]/
/// [`crate::edit::delete_paragraph_and_reserialize`]/
/// [`crate::edit::delete_shape_and_reserialize`]) — a structurally
/// DIFFERENT shape of contract from every op above: a deletion's own delta
/// is a single [`DeltaKind::ElementRemoved`](super::types::DeltaKind::ElementRemoved) row at the target's own PARENT
/// path (`removed_kind` never recurses into what it removes, unlike
/// [`emit_inserted_subtree`](super::diff::emit_inserted_subtree)), so there is no per-attribute/per-child
/// vocabulary to enumerate at all. The real constraint these three carry
/// instead is POSITIONAL, not vocabulary-shaped — see each variant's own
/// doc comment, and the module doc comment's "remaining single-part
/// primitives this module still does not contract" paragraph for the
/// shared `align_children` limitation this soundness argument turns on.
///
/// [`contract_covers`](super::contracts::contract_covers) matches this enum EXHAUSTIVELY (no wildcard arm):
/// adding a variant here without adding its own delta contract there is a
/// compile error, the mechanical form of App K B.20's own "adding a
/// whitelist op without its delta contract fails the build" requirement.
///
/// **Not [`Copy`]** — [`EditOpKind::ShapesGrouped`]'s own `shape_ids: Vec<
/// ObjectId>` field is the first non-`Copy` payload this enum carries, so
/// the derive list drops `Copy` (added by that variant's own round) in
/// favor of `Clone` alone; [`detect_losses`](super::detect::detect_losses)'s own one call site that used
/// to copy an `&EditOpKind` out of `applied_ops` now clones it instead
/// (`contract_covers` itself is unaffected — it still takes an owned
/// `EditOpKind` by value, same signature as before).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditOpKind {
    /// [`crate::tree::RunProps::set_solid_fill_rgb`]. Contract: an
    /// attribute-value change on the target run's own
    /// `a:rPr/a:solidFill/a:srgbClr@val`; OR, if no color was authored at
    /// all before, a fresh `a:solidFill` insertion under `a:rPr`; OR, if a
    /// non-sRGB color choice (`a:schemeClr`/`a:sysClr`/`a:prstClr`/
    /// `a:scrgbClr`/`a:hslClr`) was authored before (`set_solid_fill_rgb`
    /// always writes a fresh `a:srgbClr`, regardless of what was there),
    /// the old color-choice element's removal alongside the new
    /// `a:srgbClr`'s insertion, both under `a:solidFill`.
    RunColorSet,
    /// [`crate::tree::RunProps::set_bold`]. Contract: an attribute
    /// add/change on the target run's own `a:rPr@b`.
    RunBoldSet,
    /// [`crate::tree::RunProps::set_italic`]. Contract: an attribute
    /// add/change on the target run's own `a:rPr@i`.
    RunItalicSet,
    /// [`crate::tree::RunProps::set_underline`]/`set_underline_kind`.
    /// Contract: an attribute add/change on the target run's own
    /// `a:rPr@u`.
    RunUnderlineSet,
    /// [`crate::tree::RunProps::set_size_centipt`]. Contract: an attribute
    /// add/change on the target run's own `a:rPr@sz`.
    RunSizeSet,
    /// [`crate::tree::RunProps::set_strike`]. Contract: an attribute
    /// add/change on the target run's own `a:rPr@strike`.
    RunStrikeSet,
    /// [`crate::tree::RunProps::set_caps`]. Contract: an attribute
    /// add/change on the target run's own `a:rPr@cap`.
    RunCapsSet,
    /// [`crate::tree::RunProps::set_tracking_centipt`]. Contract: an
    /// attribute add/change on the target run's own `a:rPr@spc`.
    RunTrackingSet,
    /// [`crate::tree::RunProps::set_baseline_pct1000`]. Contract: an
    /// attribute add/change on the target run's own `a:rPr@baseline`.
    RunBaselineSet,
    /// [`crate::tree::RunProps::set_highlight_rgb`], or the highlight's
    /// removal ([`crate::edit::RunStyleEdit::highlight_clear`]). Contract:
    /// the fresh `a:highlight` under the target run's own `a:rPr`, its
    /// `a:srgbClr` child, and -- when one was already there -- the old
    /// colour choice's removal; or, for a removal, the one `a:highlight`
    /// under that `a:rPr` going and nothing else. The same shape as
    /// [`EditOpKind::RunColorSet`] one slot over, because it is the same
    /// `<wrapper><a:srgbClr val=.../></wrapper>` write at a different
    /// element.
    RunHighlightSet,
    /// [`crate::tree::RunProps::set_latin_typeface`]. Contract: an
    /// `a:latin` insertion under the target run's own `a:rPr`, or an
    /// attribute change on an existing `a:latin@typeface`.
    RunFontSet,
    /// [`crate::edit::set_run_text_and_reserialize`]. Contract: exactly one
    /// text-node content change under the target run's own `a:t`; OR, if
    /// the run had no `a:t` at all before, a fresh `a:t` insertion directly
    /// under the run (`a:r`/`a:br`/`a:fld`) itself.
    RunTextSet,
    /// [`crate::tree::Xfrm::set_off`]. Contract: an attribute-value change
    /// on the target shape's own `a:xfrm/a:off@x`/`@y`; OR, if `a:xfrm`
    /// already existed but `a:off` did not, a fresh `a:off` insertion under
    /// it; OR, if `a:xfrm` itself did not exist at all, its own fresh
    /// insertion under `p:spPr` (shared with every other shape-transform
    /// op below — a freshly-created `a:xfrm` bundles whatever subset of
    /// off/ext/rot/flipH/flipV this call touched into one new element; see
    /// [`crate::emit`]'s own `emit_xfrm` doc comment for why untouched
    /// attributes are omitted rather than written at their default on that
    /// path).
    ShapeOffsetSet,
    /// [`crate::tree::Xfrm::set_ext`]. Contract: the `a:ext` counterpart of
    /// [`EditOpKind::ShapeOffsetSet`] — an attribute-value change on
    /// `a:xfrm/a:ext@cx`/`@cy`; OR a fresh `a:ext` insertion under an
    /// already-existing `a:xfrm`; OR a fresh `a:xfrm` insertion (shared
    /// shape, see [`EditOpKind::ShapeOffsetSet`]'s own doc comment).
    ShapeExtentSet,
    /// [`crate::tree::Xfrm::set_rotation`]. Contract: an attribute
    /// add/change on the target shape's own `a:xfrm@rot`; OR a fresh
    /// `a:xfrm` insertion (shared shape, see
    /// [`EditOpKind::ShapeOffsetSet`]'s own doc comment).
    ShapeRotationSet,
    /// [`crate::tree::Xfrm::set_flip_h`]. Contract: an attribute
    /// add/change on `a:xfrm@flipH`; OR a fresh `a:xfrm` insertion (shared
    /// shape).
    ShapeFlipHSet,
    /// [`crate::tree::Xfrm::set_flip_v`]. Contract: an attribute
    /// add/change on `a:xfrm@flipV`; OR a fresh `a:xfrm` insertion (shared
    /// shape).
    ShapeFlipVSet,
    /// [`crate::edit::set_shape_fill_and_reserialize`] --
    /// `p:spPr`'s own direct `EG_FillProperties` slot, ONE variant for both
    /// [`crate::edit::ShapeFillEdit::Solid`] and
    /// [`crate::edit::ShapeFillEdit::None`] (that type is an indivisible
    /// choice, not a combinable field set).
    ///
    /// Contract, tracking `crate::emit::emit_sp_pr_fill`'s own three real
    /// output shapes: (a) the slot was empty, so a whole `a:noFill` or
    /// `a:solidFill`/`a:srgbClr` subtree is fresh-inserted under `p:spPr`;
    /// (b) the slot held the OTHER recognized choice, so the old one is
    /// removed and the new one inserted at the same place; (c) the slot
    /// already held an `a:solidFill` and only its own color child changes
    /// (`@val` on a matched `a:srgbClr`, or the removal of a non-sRGB
    /// `EG_ColorChoice` alongside a fresh `a:srgbClr` — the identical shape
    /// [`EditOpKind::RunColorSet`] already contracts one level down, since
    /// both go through `crate::emit::render_solid_fill_bytes`).
    ///
    /// Only `a:noFill`/`a:solidFill` are accepted as the REMOVED tag
    /// (`is_replaceable_fill_choice_tag`): the primitive rejects a
    /// pre-existing `a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill` with
    /// `EditError::UnsupportedExistingFill` before emitting anything, so a
    /// delta removing one of those is by construction NOT this op's doing
    /// and must stay unexplained.
    ///
    /// **Deliberately NOT covered** (so it lands in
    /// [`LossSummary::unexplained`](super::types::LossSummary::unexplained), which is the honest answer): content
    /// nested inside a replaced `a:solidFill` that the wholesale rewrite
    /// discards — e.g. an `a:alpha`/`a:lumMod` child of the previous
    /// `a:srgbClr`. That is real, silent fidelity loss, and this contract
    /// declines to launder it.
    ShapeFillSet,
    /// [`crate::edit::set_shape_line_and_reserialize`]'s own
    /// [`crate::edit::ShapeLineEdit::rgb_hex`] field --
    /// `p:spPr/a:ln`'s own nested `EG_LineFillProperties` slot.
    ///
    /// Contract: a fresh `a:ln` insertion under `p:spPr` (shared with
    /// [`EditOpKind::ShapeLineWidthSet`] — ONE call inserting a brand-new
    /// `a:ln` bundles whichever of the two fields it touched into that one
    /// element, exactly the way a fresh `a:xfrm` bundles the transform
    /// fields; see [`EditOpKind::ShapeOffsetSet`]'s own doc comment and
    /// [`emit_inserted_subtree`](super::diff::emit_inserted_subtree)'s "Why this exists" section for why the
    /// SHARED clause alone can never explain the other field's attribute);
    /// OR a fresh `a:solidFill` insertion / recognized-fill-choice removal
    /// under `a:ln`; OR the `a:srgbClr` insertion / non-sRGB colour-choice
    /// removal under that `a:solidFill`; OR an `@val` touch on
    /// `a:ln/a:solidFill/a:srgbClr`.
    ///
    /// Same rejection-bounded reasoning as [`EditOpKind::ShapeFillSet`]:
    /// `EditError::UnsupportedExistingLineFill` keeps
    /// `a:gradFill`/`a:pattFill`/`a:grpFill` out of the emitter entirely,
    /// so only `a:noFill`/`a:solidFill` are reachable removals.
    ShapeLineColorSet,
    /// [`crate::edit::set_shape_line_and_reserialize`]'s own
    /// [`crate::edit::ShapeLineEdit::width_emu`] field. Contract: an
    /// attribute add/change on `p:spPr/a:ln@w`; OR a fresh `a:ln` insertion
    /// (shared with [`EditOpKind::ShapeLineColorSet`], see there).
    ShapeLineWidthSet,
    /// [`crate::edit::set_shape_line_and_reserialize`]'s own four STYLE
    /// fields -- `cap`, `dash`, `join` and the two line ends. Contract:
    /// an attribute add/change on `p:spPr/a:ln@cap`; the insertion of
    /// `a:prstDash`/`a:round`/`a:bevel`/`a:miter`/`a:headEnd`/
    /// `a:tailEnd` under `a:ln`, everything inside them, and the removal
    /// of whatever each replaced (`a:custDash` included, since it shares
    /// the dash CHOICE slot with `a:prstDash`); OR a fresh `a:ln`
    /// insertion, shared with the two above.
    ///
    /// **Wider than the colour and width contracts next door, and for a
    /// reason worth stating.** Those two rewrite one attribute or splice
    /// one child at a known ordinal. These four cannot: the merge
    /// `emit_children` performs has no way to REMOVE a bag entry, and
    /// every one of these children lives in the bag, so
    /// `crate::emit::rebuild_ln_content` rebuilds `a:ln`'s whole content
    /// in ECMA's own sequence instead. A rebuild can legitimately show
    /// up as a child moving, so the contract has to admit a removal
    /// anywhere in that fixed, closed set -- which it can afford to,
    /// because the set IS fixed and closed: `CT_LineProperties` has no
    /// other children than these, the fill choice and `a:extLst`.
    ///
    /// A PREFIX clause for the same reason
    /// [`EditOpKind::ShapeGradientSet`] has one: `a:headEnd`'s own
    /// attributes sit beneath a node that is itself fresh.
    ShapeLineStyleSet,
    /// [`crate::edit::set_shape_geometry_and_reserialize_recording`].
    /// Contract: the fresh `a:prstGeom` under the target shape's own
    /// `p:spPr`, everything inside it, and the removal of the geometry
    /// it replaced -- `a:custGeom` included, since the two share ECMA's
    /// one `EG_Geometry` slot.
    ///
    /// A PREFIX clause, for [`EditOpKind::ShapeGradientSet`]'s reason:
    /// the new `a:avLst` is a row beneath a node that is itself fresh.
    /// What the old geometry's own `a:avLst` held is NOT a loss under
    /// this contract and is not meant to be -- adjustment guides are
    /// named per preset, so carrying `roundRect`'s corner radius onto a
    /// `smileyFace`'s mouth curve would be meaningless. The op drops
    /// them deliberately; see
    /// `crate::emit::emit_sp_pr_geometry`'s own doc comment.
    ShapeGeometrySet,
    /// [`crate::edit::set_shape_adjust_and_reserialize_recording`] --
    /// the yellow handle. Contract: within the target shape's own
    /// `p:spPr/a:prstGeom`, the `a:avLst` and the `a:gd` elements under
    /// it, inserted, removed or their `@name`/`@fmla` changed.
    ///
    /// **`@prst` itself is deliberately NOT in the contract.** This op
    /// rebuilds the geometry element in place and keeps its start tag
    /// byte for byte, so a delta naming `@prst` means something went
    /// wrong -- it is exactly the failure this contract should report
    /// rather than excuse.
    ShapeAdjustSet,
    /// [`crate::edit::set_shape_identity_and_reserialize_recording`].
    /// Contract: an attribute add/change on the target shape's own
    /// `p:nvSpPr/p:cNvPr@name`, `@descr` or `@title`.
    ///
    /// No insertion clause: `p:cNvPr` is a required child in ECMA, this
    /// op never creates one, and a shape without it is refused before
    /// any bytes are produced.
    ///
    /// `@id` is NOT here, which matters: that attribute is what
    /// `duplicate_shape` rewrites, and the two ops touch the same
    /// element. A delta naming `@id` under this op would be this op
    /// having changed a shape's identity, and the contract says so by
    /// not covering it.
    ShapeIdentitySet,
    /// [`crate::edit::set_shape_soft_edge_and_reserialize_recording`].
    /// Contract: `a:effectLst` itself inserted or removed under the
    /// target shape's own `p:spPr`, and `a:softEdge` inserted, removed
    /// or its `@rad` changed inside it.
    ///
    /// **`a:outerShdw` is NOT in this contract, deliberately.** The two
    /// effects share one element and one emitter, and a soft-edge edit
    /// carries the shadow across verbatim -- so a delta naming
    /// `a:outerShdw` under this op would be precisely the bug the
    /// rebuild was written to stop, and the contract reports it rather
    /// than excusing it. The same holds in reverse for
    /// [`EditOpKind::ShapeShadowSet`], which has never covered
    /// `a:softEdge`.
    ShapeSoftEdgeSet,
    /// [`crate::edit::set_picture_crop_and_reserialize_recording`].
    /// Contract: `a:srcRect` inserted or removed under the target
    /// picture's own `p:blipFill`, or its `@l`/`@t`/`@r`/`@b` changed.
    /// Nothing else of `p:blipFill` -- the image reference above all --
    /// is covered: a crop that moved `a:blip` would be reported.
    PictureCropSet,
    /// [`crate::edit::set_slide_show_and_reserialize_recording`].
    /// Contract: an attribute add/change on the slide's own
    /// `p:sld@show` -- one attribute on the part's root element, one
    /// tree level ABOVE [`EditTarget::Part`](super::types::EditTarget::Part)'s own `p:cSld` anchor.
    SlideShowSet,
    /// [`crate::edit::set_slide_name_and_reserialize_recording`].
    /// Contract: an attribute add/change on the slide's own
    /// `p:cSld@name`, which IS [`EditTarget::Part`](super::types::EditTarget::Part)'s own anchor.
    SlideNameSet,
    /// [`crate::edit::set_shape_identity_and_reserialize_recording`] with
    /// `hidden` set. Contract: `@hidden` added, changed or removed on the
    /// target shape's own `p:cNvPr` -- and nothing else there, so a hide
    /// that also renamed the shape is reported rather than absorbed.
    ShapeHiddenSet,
    /// [`crate::edit::set_shape_alpha_and_reserialize_recording`] on the
    /// FILL. Contract: under whichever colour element sits in
    /// `p:spPr/a:solidFill`, an `a:alpha` inserted or removed, an
    /// `a:alphaMod`/`a:alphaOff` removed, or `a:alpha@val` changed. The
    /// colour's own `@val` is deliberately NOT covered: this op never
    /// changes which colour it is.
    ShapeFillAlphaSet,
    /// The same, on the OUTLINE: `p:spPr/a:ln/a:solidFill`.
    ShapeLineAlphaSet,
    /// [`crate::edit::set_slide_notes_and_reserialize_recording`] on a
    /// slide that already has a notes page -- the in-place text edit,
    /// anchored at the NOTES part's own `p:cSld` ([`EditTarget::Part`](super::types::EditTarget::Part)).
    /// Contract: anything inside a shape's `p:txBody` (the body
    /// placeholder's paragraphs being replaced), a `p:txBody` inserted
    /// into a shape that had none, or a `p:sp` appended to `p:spTree`
    /// (a notes page with no body placeholder gains one). Creating a
    /// notes page where there was none adds whole parts, which is the
    /// container layer's business, not this part-level detector's.
    SlideNotesSet,
    /// [`crate::edit::set_slide_transition_and_reserialize_recording`].
    /// Contract, at the slide's ROOT (one level above
    /// [`EditTarget::Part`](super::types::EditTarget::Part)'s `p:cSld` anchor, as for
    /// [`EditOpKind::SlideShowSet`]): `p:transition` inserted or removed
    /// there; an `mc:AlternateContent` removed there (PowerPoint's wrapped
    /// form, which the primitive replaces with the plain element); or any
    /// change inside `p:transition` itself -- its effect element, its
    /// attributes, all of it being the op's own business.
    SlideTransitionSet,
    /// [`crate::edit::set_shape_shadow_and_reserialize`] -- `p:spPr`'s own
    /// `EG_EffectProperties` slot, ONE variant covering both the
    /// `Some(edit)` write and the `None` removal
    /// ([`crate::edit::ShapeShadowEdit`]'s own doc comment: every field is
    /// required and the whole slot is replaced wholesale, so there is no
    /// combinable-field split to make).
    ///
    /// Contract, tracking `crate::emit::render_effect_lst_bytes`'s own
    /// single output shape (`<a:effectLst><a:outerShdw blurRad dist dir>
    /// <a:srgbClr val><a:alpha val/></a:srgbClr></a:outerShdw>
    /// </a:effectLst>`): an `a:effectLst` insertion or removal under
    /// `p:spPr`; an `a:outerShdw` insertion or removal under it; a
    /// `blurRad`/`dist`/`dir` touch, `a:srgbClr` insertion, or colour-choice
    /// removal on `a:outerShdw`; a `@val` touch or `a:alpha` insertion on
    /// its `a:srgbClr`; a `@val` touch on that `a:alpha`.
    ///
    /// **Deliberately NOT covered**: the removal of any OTHER
    /// `CT_EffectList` child (`a:glow`/`a:reflection`/`a:softEdge`/…) that a
    /// pre-existing `a:effectLst` happened to carry. The primitive's own doc
    /// comment states plainly that such content "is discarded, not merged
    /// with" — so the detector reports it, rather than the contract quietly
    /// absorbing a documented wholesale-discard into `explained`. See
    /// `detects_a_wholesale_discarded_sibling_effect_as_unexplained` in
    /// `crates/xenon-model/tests/loss.rs`.
    ShapeShadowSet,
    /// [`crate::edit::set_paragraph_alignment_and_reserialize`] -- the one
    /// op in this enum anchored at [`EditTarget::Paragraph`](super::types::EditTarget::Paragraph) rather than a
    /// run or a shape.
    ///
    /// Contract: an attribute add/change/REMOVE on the target paragraph's
    /// own `a:pPr@algn` (removal is a first-class case here, unlike every
    /// other op in this enum — `align: None` means "delete the attribute,
    /// revert to inherited", that primitive's own doc comment); OR, if the
    /// paragraph had no `a:pPr` at all and `align` was `Some`, a fresh
    /// `a:pPr` insertion directly under `a:p`
    /// (`crate::emit::synthesize_para_props_xml`, which authors exactly one
    /// attribute onto it — so the fresh element's own decomposed
    /// `AttributeAdded{algn}` row is covered by the same `@algn` clause,
    /// with nothing else riding along).
    ParagraphAlignSet,
    /// [`crate::edit::set_paragraph_props_and_reserialize_recording`] with
    /// `level` set. Contract: an attribute add/change on the target
    /// paragraph's own `a:pPr@lvl`; OR, if the paragraph had no `a:pPr`
    /// at all, a fresh one directly under `a:p`.
    ///
    /// The fresh-element clause is exact for the same reason
    /// [`EditOpKind::ParagraphAlignSet`]'s is: each of these ops sets
    /// exactly one field of `ParaPropsEdit`, so the element
    /// `synthesize_para_props_xml` authors carries exactly that one
    /// attribute and nothing rides along with it.
    ParagraphLevelSet,
    /// [`crate::edit::set_paragraph_props_and_reserialize_recording`] with
    /// `margin_l` and/or `indent` set. Contract: an attribute add/change
    /// on `a:pPr@marL` or `a:pPr@indent`; OR a fresh `a:pPr`.
    ///
    /// **Two attributes, one variant**, unlike the field-per-variant rule
    /// the run/transform ops follow. They are one op here because they are
    /// one concept -- a paragraph's indentation is the pair, and setting
    /// a hanging indent means writing both -- so splitting them would
    /// describe a granularity this op does not actually offer.
    ParagraphIndentSet,
    /// [`crate::edit::set_paragraph_props_and_reserialize_recording`] with
    /// `rtl` set. Contract: an attribute add/change on `a:pPr@rtl`; OR a
    /// fresh `a:pPr`.
    ParagraphDirectionSet,
    /// [`crate::edit::set_paragraph_props_and_reserialize_recording`] with
    /// one of the three spacing CHILDREN set. Contract: the fresh
    /// `a:lnSpc`/`a:spcBef`/`a:spcAft` under the target paragraph's own
    /// `a:pPr`, everything inside it, the removal of the one it replaced,
    /// and -- when the paragraph had no `a:pPr` -- a fresh one.
    ///
    /// A PREFIX clause like [`EditOpKind::ShapeGradientSet`]'s, and for
    /// the same reason: the wrapper's one child (`a:spcPct` or
    /// `a:spcPts`) and its `@val` are rows beneath a node that is itself
    /// fresh, so nothing under it can be a loss.
    ParagraphSpacingSet,
    /// [`crate::edit::set_paragraph_props_and_reserialize_recording`]
    /// with one of the three bullet-PRESENTATION children set.
    /// Contract: the fresh `a:buSzPct`/`a:buSzPts`/`a:buClr`/`a:buFont`
    /// under the target paragraph's own `a:pPr`, everything inside it,
    /// the removal of the one it replaced, and -- when the paragraph had
    /// no `a:pPr` -- a fresh one.
    ///
    /// **One variant for three ops**, the same call
    /// [`EditOpKind::ParagraphSpacingSet`] makes one slot over and for
    /// the same reason: three `a:pPr` children written by one
    /// orchestrator, one [`crate::emit::ParaPropsEdit`] field each, and
    /// no delta row reachable from one op that the other two's clauses
    /// would wrongly excuse (each op sets exactly its own field; the
    /// emitter writes only fields that are `Some`).
    ///
    /// Distinct from [`EditOpKind::ParagraphBulletSet`], which is the
    /// bullet CHOICE itself (`a:buNone`/`a:buChar`/`a:buAutoNum`) --
    /// what the bullet IS, rather than how it is drawn. The two are
    /// separate slots in ECMA's own sequence and separate ops here.
    ///
    /// A PREFIX clause, for [`EditOpKind::ShapeGradientSet`]'s reason:
    /// `a:buClr`'s colour child and its `@val` are rows beneath a node
    /// that is itself fresh, so nothing under it can be a loss.
    ParagraphBulletStyleSet,
    /// [`crate::edit::set_shape_gradient_and_reserialize_recording`].
    /// Contract: the fresh `a:gradFill` under the target shape's own
    /// `p:spPr`, everything inside it, and — when the shape already had a
    /// replaceable fill — that fill's removal.
    ///
    /// **This is the first contract here with a PREFIX clause rather
    /// than an enumerated path set**, and the reason is that a gradient's
    /// shape is not fixed: it carries between two and
    /// [`crate::edit::MAX_GRADIENT_STOPS`] `a:gs` children, so the row
    /// paths run `…/a:gsLst#0/a:gs#0`, `#1`, … with no bound this enum
    /// could write down. Enumerating a fixed set would make the contract
    /// wrong for every gradient but the two-stop case.
    ///
    /// The prefix clause is sound for the same reason the enumerated
    /// insertion contracts are: the whole subtree is FRESH. Nothing under
    /// a node that did not exist in the before-document can be a loss,
    /// because there was nothing there to lose. What bounds this op is
    /// the node the prefix is anchored to — `p:spPr`'s own single fill
    /// slot — not the shape of what was written into it.
    ShapeGradientSet,
    /// [`crate::edit::set_shape_picture_fill_and_reserialize_recording`].
    /// Contract, within the EDITED part: the fresh `a:blipFill` under
    /// the target shape's own `p:spPr`, everything inside it, and the
    /// removal of a replaceable fill it displaced.
    ///
    /// The media part, the relationship and the content-type `Default`
    /// this op also writes are in OTHER parts, which this detector does
    /// not see — it compares one part's before and after. They are
    /// declared in the [`xenon_opc::changeset::ChangeSet`] instead, which
    /// is the surface that covers cross-part structure.
    ShapePictureSet,
    /// [`crate::edit::set_body_props_and_reserialize_recording`].
    /// Contract: an attribute add/change on the target shape's own
    /// `p:txBody/a:bodyPr`, limited to the ten scalar attributes
    /// [`crate::edit::BodyPropsEdit`] can write, plus its autofit child.
    ///
    /// **One variant for every `a:bodyPr` op**, unlike the
    /// field-per-variant rule the run/transform ops follow. They all
    /// rewrite one element's start tag through one orchestrator, and the
    /// attribute list below is already exhaustive -- splitting it per op
    /// would restate the same closed set many times over without
    /// narrowing anything, since no delta row can name an attribute
    /// `BodyPropsEdit` cannot write.
    ///
    /// No fresh-element clause: a shape whose `p:txBody` has no
    /// `a:bodyPr` is REFUSED
    /// ([`crate::edit::EditError::ShapeHasNoBodyProps`]) rather than given
    /// one, so this op can never insert an element.
    BodyPropsSet,
    /// [`crate::edit::set_paragraph_bullet_and_reserialize`] -- the
    /// paragraph-level, CHILD-ELEMENT-choice-group counterpart of
    /// [`EditOpKind::ParagraphAlignSet`]'s own attribute-choice contract, one
    /// tree level down: `a:pPr`'s own `EG_TextBullet` slot rather than
    /// `a:pPr@algn` itself.
    ///
    /// Contract, tracking `crate::emit::emit_para_props_with_bullet`'s own
    /// three real output shapes (mirroring [`EditOpKind::ShapeFillSet`]'s own
    /// "(a)/(b)/(c)" structure one tree level over): (a) the target
    /// paragraph had no `a:pPr` at all, so a whole fresh `<a:pPr>` wrapping
    /// exactly one bullet-choice child (`a:buNone`/`a:buChar`/`a:buAutoNum`)
    /// is inserted directly under `a:p`
    /// (`crate::emit::synthesize_fresh_p_pr_xml`); (b) `a:pPr` already
    /// existed with NO bullet-choice child of its own yet, so one of the
    /// same three tags is freshly inserted under it; (c) `a:pPr` already
    /// carried a bullet-choice child, so either its own `@char`/`@type`
    /// value changes in place (same tag, [`crate::emit::BulletWrite::Char`]/
    /// [`crate::emit::BulletWrite::AutoNum`] replacing a same-kind prior
    /// value) or the OLD tag is removed and a DIFFERENT one of the three
    /// inserted in its place (a kind change, e.g. `a:buChar` -> `a:buNone`).
    ///
    /// Only `a:buNone`/`a:buChar`/`a:buAutoNum` are recognized as the
    /// REMOVED tag in case (c) (`is_bullet_choice_tag`): ECMA's fourth
    /// `EG_TextBullet` member, `a:buBlip`, is never written by this
    /// primitive AND is not itself [`crate::tree::BulletKind`]-typed on the
    /// read side (`crate::tree::ParaProps::bullet`'s own doc comment lists
    /// only the three this contract names), so a pre-existing `a:buBlip`
    /// can never legitimately be the tag this op's own delta removes — the
    /// same "narrower than the full ECMA choice group, and that narrowness
    /// is what makes the contract exhaustive" reasoning
    /// [`EditOpKind::ShapeFillSet`]'s own doc comment already gives for
    /// `a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`.
    ParagraphBulletSet,
    /// [`crate::edit::delete_run_and_reserialize`] -- this crate's first
    /// DELETE-shaped op in this enum; see [`EditOpKind`]'s own doc comment
    /// ("Three more ops cover this crate's first DELETE primitives") for how
    /// its contract shape differs structurally from every REPLACE/INSERT op
    /// above it.
    ///
    /// Contract: a single [`DeltaKind::ElementRemoved`](super::types::DeltaKind::ElementRemoved) row, tag
    /// `a:r`/`a:br`/`a:fld` (`is_run_like_tag`, the same three tags
    /// [`resolve_target_path`](super::target::resolve_target_path)'s own `EditTarget::Run` walk already treats
    /// as "run-like", `find_run_in_shape`'s own doc comment), anchored
    /// directly at [`EditTarget::Paragraph`](super::types::EditTarget::Paragraph)'s own resolved `a:p` path (the
    /// removed run's own PARENT, `removed_kind`'s own single-row,
    /// non-recursive shape).
    ///
    /// **Positional soundness boundary, stated plainly (not silently
    /// assumed general)**: this contract is sound ONLY when the deleted run
    /// was the LAST run-like child of its own exact tag among the target
    /// paragraph's children — i.e. `run_index` named the highest
    /// [`child_paths`](super::tree_helpers::child_paths)-numbered `a:r#k`/`a:br#k`/`a:fld#k` sibling of its
    /// own tag. `align_children`'s own tag-only `ChildSig` signature (see
    /// the module doc comment's "remaining single-part primitives" paragraph)
    /// means a deletion from the MIDDLE of a same-tag run instead pairs the
    /// deleted run's own former slot with its shifted successor, diffing two
    /// genuinely different runs' content against each other rather than
    /// reporting one clean removal — real, correct `delete_run_and_reserialize`
    /// behavior that this contract does not yet recognize. This is a
    /// coverage gap (extra rows land in `unexplained` that a smarter,
    /// content-aware diff would not produce), never a silent-loss risk: no
    /// call this contract mis-explains ever explains something that did NOT
    /// happen, only under-explains a real, harmless mid-list shift.
    RunDeleted,
    /// [`crate::edit::delete_paragraph_and_reserialize`] -- the paragraph-
    /// level counterpart of [`EditOpKind::RunDeleted`], one tree level up.
    ///
    /// Contract: a single [`DeltaKind::ElementRemoved`](super::types::DeltaKind::ElementRemoved) row, tag `a:p`,
    /// anchored at `{target_path}/p:txBody#0` -- [`EditTarget::Shape`](super::types::EditTarget::Shape)'s own
    /// resolved path names the shape, so the removed paragraph's own PARENT
    /// (`p:txBody`, one level further in, the same
    /// [`find_paragraph_in_shape`](super::target::find_paragraph_in_shape) reaches for [`EditTarget::Paragraph`](super::types::EditTarget::Paragraph)
    /// resolution) is a fixed one-segment extension of it -- `p:txBody` is
    /// itself always the shape's own sole occurrence of that tag (one
    /// `p:txBody` per `p:sp`/`p:cxnSp`, [`contract_covers`](super::contracts::contract_covers)'s own
    /// "ONLY occurrence of its own tag" invariant comment), so `#0` is
    /// always correct regardless of which shape.
    ///
    /// **Same positional soundness boundary as [`EditOpKind::RunDeleted`]**,
    /// one tree level up: sound only when `paragraph_index` named the LAST
    /// `a:p` among the shape's own paragraphs. See that variant's own doc
    /// comment for the full `align_children`/`ChildSig` reasoning,
    /// identical here.
    ParagraphDeleted,
    /// [`crate::edit::delete_shape_and_reserialize`] -- the shape-level
    /// counterpart of [`EditOpKind::RunDeleted`]/[`EditOpKind::ParagraphDeleted`],
    /// one tree level up again, and this enum's only op anchored at a
    /// target whose own resolved path names the REMOVED element itself
    /// rather than its parent.
    ///
    /// Contract: a single [`DeltaKind::ElementRemoved`](super::types::DeltaKind::ElementRemoved) row, tag
    /// `p:sp`/`p:cxnSp`/`p:pic`/`p:grpSp`/`p:graphicFrame`
    /// (`is_shape_node_tag` -- every [`crate::tree::ShapeNode`] variant
    /// `delete_shape_and_reserialize`'s own "Scope, precisely" section
    /// documents as a valid target, [`crate::tree::ShapeNode`]'s own
    /// variant list), anchored at `parent_path``(target_path)` --
    /// [`EditTarget::Shape`](super::types::EditTarget::Shape) resolves to the shape's OWN path (correct: the
    /// shape still exists in the BEFORE tree this resolution walks,
    /// [`resolve_target_path`](super::target::resolve_target_path)'s own doc comment), so this op's own contract
    /// is the one place in this module that steps UP one path segment from
    /// `target_path` rather than reading directly at it or one segment
    /// DOWN, to reach the removed shape's own PARENT (`p:spTree` for a
    /// top-level shape, or the containing `p:grpSp` at whatever depth
    /// `find_shape_in`'s own recursive walk found it -- `delete_shape_and_reserialize`'s
    /// own "any nesting depth" reach, its own doc comment).
    ///
    /// **Same positional soundness boundary as [`EditOpKind::RunDeleted`]/
    /// [`EditOpKind::ParagraphDeleted`]**: sound only when the deleted shape
    /// was the LAST child of its own exact tag among its own immediate
    /// parent's children (top-level or within one `p:grpSp`). See
    /// [`EditOpKind::RunDeleted`]'s own doc comment for the full
    /// `align_children`/`ChildSig` reasoning, identical here.
    ShapeDeleted,
    /// [`crate::edit::insert_paragraph_and_reserialize`] -- this module's
    /// first CREATE-shaped (INSERT) op, closing the gap the module doc
    /// comment's own "remaining single-part primitives" paragraph names:
    /// extending the three DELETE ops' own trailing-position soundness
    /// argument to INSERTION by pinning down the fresh element's own exact
    /// `#k` breadcrumb index via a payload field, rather than leaving it
    /// unrecoverable.
    ///
    /// `at_index` is the SAME `at_index` the real
    /// `insert_paragraph_and_reserialize` call used -- the caller-known
    /// splice position, not rediscovered here. Anchored at
    /// [`EditTarget::Shape`](super::types::EditTarget::Shape)'s own resolved path (the target SHAPE, not the
    /// txBody -- one level shallower than [`EditOpKind::ParagraphDeleted`]'s
    /// own anchor, since this contract needs to name the FRESH paragraph's
    /// own `#k`-suffixed path itself, which [`EditOpKind::ParagraphDeleted`]
    /// never needs to).
    ///
    /// Contract, tracking [`crate::emit::synthesize_new_paragraph_xml`]'s
    /// own fixed `<a:p><a:r><a:t>{text}</a:t></a:r></a:p>` output shape,
    /// decomposed by [`emit_inserted_subtree`](super::diff::emit_inserted_subtree) into: a
    /// [`DeltaKind::ElementInserted`](super::types::DeltaKind::ElementInserted) row for `a:p` at `p:txBody`'s own
    /// path; one for `a:r` at the fresh `a:p#{at_index}`'s own path; one
    /// for `a:t` at that `a:r#0`'s own path; and, when `text` is non-empty,
    /// one [`DeltaKind::TextChanged`](super::types::DeltaKind::TextChanged) row (`before` empty) for that `a:t`'s
    /// own fresh content. No attributes are ever authored on any of the
    /// three fresh elements, so [`emit_inserted_subtree`](super::diff::emit_inserted_subtree)'s own
    /// per-attribute rows never fire here.
    ///
    /// **Positional soundness boundary, stated plainly (not silently
    /// assumed general), the INSERT-side mirror of
    /// [`EditOpKind::ParagraphDeleted`]'s own**: THIS clause set (the
    /// `delta.path`/`delta.kind` formulas [`contract_covers`](super::contracts::contract_covers)'s own
    /// `ParagraphInserted` arm checks against a delta the ORDINARY
    /// `align_children`-driven walk produced) is sound only when
    /// `at_index == body.paragraphs.len()` at call time -- i.e. the fresh
    /// paragraph became the shape's own new LAST paragraph, so no
    /// pre-existing `a:p` shifts position at all; a MIDDLE insertion would
    /// instead pair each shifted pre-existing paragraph against its own new
    /// same-tag neighbor under `align_children`'s own tag-only
    /// `ChildSig` signature, producing the identical cascade of spurious
    /// content deltas [`EditOpKind::RunDeleted`]'s own doc comment already
    /// describes for a mid-list DELETE.
    ///
    /// **A LATER round closes the MIDDLE-splice case anyway** — not by
    /// widening this clause set (which remains genuinely trailing-only, as
    /// just stated), but by never routing a middle-position insertion
    /// through `align_children` at all: [`detect_losses`](super::detect::detect_losses)'s own
    /// [`locate_spliced_child_by_position`](super::splice::locate_spliced_child_by_position) precheck locates the fresh
    /// `a:p` directly BY POSITION (the caller-supplied `at_index` itself,
    /// no `align_children` guessing needed for this ONE element),
    /// verifies the byte-exact "virtual splice, remainder" congruence
    /// [`EditOpKind::ShapeDuplicated`]'s own precheck already establishes,
    /// and — ONLY then — reuses THIS clause set as a pure content-shape
    /// validator against the fresh subtree's own [`emit_inserted_subtree`](super::diff::emit_inserted_subtree)
    /// decomposition, not against anything `align_children` produced. So
    /// `insert_paragraph_and_reserialize`'s full `0..=len()` range is sound
    /// end-to-end at the [`detect_losses`](super::detect::detect_losses) level, even though this one
    /// clause set, read in isolation, still only ever matches a trailing
    /// delta — see the module doc comment's own "A LATER round closes that
    /// MIDDLE-splice-position gap" paragraph for the full argument.
    ParagraphInserted {
        /// The 0-based paragraph index the fresh `<a:p>` was spliced at --
        /// the same index [`locate_spliced_child_by_position`](super::splice::locate_spliced_child_by_position) locates the
        /// fresh element BY, at any position; only when [`contract_covers`](super::contracts::contract_covers)'s
        /// own clause set above is consulted directly against an
        /// `align_children`-produced delta (rather than through that
        /// precheck) must it separately equal the shape's own pre-call
        /// paragraph count.
        at_index: u32,
    },
    /// [`crate::edit::insert_run_and_reserialize`] -- the run-level
    /// counterpart of [`EditOpKind::ParagraphInserted`], one tree level
    /// down, sharing its own trailing-position-only soundness boundary and
    /// `#k`-pinning-via-payload design exactly.
    ///
    /// `at_run_index` is the SAME `at_run_index` the real
    /// `insert_run_and_reserialize` call used. Anchored at
    /// [`EditTarget::Paragraph`](super::types::EditTarget::Paragraph)'s own resolved `a:p` path (one level
    /// shallower than [`EditOpKind::RunDeleted`]'s own `a:p`-anchor, for the
    /// identical reason [`EditOpKind::ParagraphInserted`]'s own doc comment
    /// gives one level up).
    ///
    /// Contract, tracking [`crate::emit::synthesize_new_run_xml`]'s own
    /// fixed `<a:r><a:t>{text}</a:t></a:r>` output shape (**no `a:rPr` at
    /// all** -- that function's own doc comment: "layer
    /// [`crate::edit::set_run_style_and_reserialize`] on top afterward"):
    /// an [`DeltaKind::ElementInserted`](super::types::DeltaKind::ElementInserted) row for `a:r` at the target
    /// paragraph's own path; one for `a:t` at the fresh `a:r#k`'s own path;
    /// and, when `text` is non-empty, one [`DeltaKind::TextChanged`](super::types::DeltaKind::TextChanged) row
    /// (`before` empty) for that `a:t`'s own fresh content.
    ///
    /// **Two positional soundness boundaries, both stated plainly**, for
    /// THIS clause set specifically (the formulas [`contract_covers`](super::contracts::contract_covers)'s own
    /// `RunInserted` arm checks against a delta the ORDINARY
    /// `align_children`-driven walk produced): (1) the same trailing-only
    /// boundary [`EditOpKind::ParagraphInserted`]'s own doc comment states
    /// -- `at_run_index` must equal the paragraph's own pre-call
    /// `EG_TextRun`-child count (`a:r`/`a:br`/`a:fld` together, this
    /// crate's own combined run-index space, [`EditTarget::Run::run_index`](super::types::EditTarget::Run::run_index)'s
    /// own doc comment); (2) this contract additionally requires every
    /// PRE-EXISTING run-like child of the target paragraph to be `a:r`
    /// specifically, never `a:br`/`a:fld` -- because the fresh run's own
    /// `#k` (a PER-TAG count, [`child_paths`](super::tree_helpers::child_paths)'s own scheme) is computed
    /// here as `at_run_index` directly, which only equals the true
    /// pre-existing `a:r`-specific count when `at_run_index`'s own COMBINED
    /// count and the tag-specific `a:r` count coincide -- true whenever no
    /// `a:br`/`a:fld` sibling is mixed in.
    ///
    /// **A LATER round closes the MIDDLE-splice case for (1) anyway**, the
    /// identical [`locate_spliced_child_by_position`](super::splice::locate_spliced_child_by_position)-based technique
    /// [`EditOpKind::ParagraphInserted`]'s own doc comment describes, one
    /// tree level down (a target PARAGRAPH's own direct children, not a
    /// target SHAPE's own `p:txBody` children) -- so
    /// `insert_run_and_reserialize`'s full `0..=len()` range is sound
    /// end-to-end at the [`detect_losses`](super::detect::detect_losses) level for boundary (1), even
    /// though this clause set, read in isolation, still only ever matches a
    /// trailing delta. Boundary (2) is NOT separately re-checked by that
    /// precheck and still applies exactly as stated: when an `a:br`/`a:fld`
    /// is mixed in, [`locate_spliced_child_by_position`](super::splice::locate_spliced_child_by_position)'s own returned
    /// path carries the fresh run's own TRUE tag-specific `#k` (computed
    /// from the real AFTER-tree structure, not assumed), which then simply
    /// fails to match this clause set's own `at_run_index`-assuming `new_r`
    /// formula -- the precheck falls through safely rather than needing a
    /// second, separate guard for this case.
    /// [`crate::edit::split_run_and_reserialize_recording`]: one `a:r`
    /// became two adjacent ones that differ from it only in their text,
    /// which joined is the original's. Anchored at
    /// [`EditTarget::Paragraph`](super::types::EditTarget::Paragraph), like [`Self::RunInserted`].
    ///
    /// **Established entirely by [`detect_losses`](super::detect::detect_losses)'s own precheck**, never
    /// by a per-delta match: a split changes how many children the
    /// paragraph has, and the precheck verifies the whole shape of the
    /// change at once -- every other child untouched, each half the
    /// original in all but text, the text conserved. A paragraph that
    /// passes has its children exempted from the ordinary walk; one that
    /// does not is walked and reported like any other change.
    RunSplit {
        /// The 0-based index of the run that was split, in this crate's
        /// combined `a:r`/`a:br`/`a:fld` index space.
        run_index: u32,
    },
    RunInserted {
        /// The 0-based run index (this crate's own combined
        /// `a:r`/`a:br`/`a:fld` index space) the fresh `<a:r>` was spliced
        /// at -- the same index [`locate_spliced_child_by_position`](super::splice::locate_spliced_child_by_position)
        /// locates the fresh element BY, at any position (boundary (1)
        /// above); boundary (2) (every pre-existing run must be
        /// `a:r`-tagged) still applies regardless of position.
        at_run_index: u32,
    },
    /// [`crate::edit::set_slide_background_and_reserialize`] -- this
    /// module's first op anchored at [`EditTarget::Part`](super::types::EditTarget::Part) rather than any
    /// shape/paragraph/run, and the ONE write primitive this module's own
    /// doc comment's careful per-primitive accounting had, until this
    /// round, left completely unmentioned (neither contracted, nor listed
    /// among the "architecturally outside this narrowing" pair, nor among
    /// the "remaining single-part primitives this module still does not
    /// contract" eight) -- a real gap, not a deliberately-scoped exclusion,
    /// closed here.
    ///
    /// Contract, tracking [`crate::emit::emit_part_with_bg`]'s own two
    /// cases (that function's own doc comment) and
    /// [`crate::emit::synthesize_bg_pr_xml`]'s own two-shape write surface
    /// (`<p:bgPr><a:solidFill><a:srgbClr val="{hex}"/></a:solidFill></p:bgPr>`
    /// or `<p:bgPr><a:noFill/></p:bgPr>`), mirroring
    /// [`EditOpKind::ShapeFillSet`]'s own "(a)/(b)/(c)" structure two tree
    /// levels up (`p:cSld/p:bg/p:bgPr` rather than `p:spPr` directly): (a)
    /// no `p:bg` existed at all, so a whole fresh `<p:bg><p:bgPr>...</p:bgPr></p:bg>`
    /// subtree is inserted as `p:cSld`'s own new FIRST child; (b) `p:bg`
    /// existed holding `p:bgRef` (not `p:bgPr`) -- a different tag, so
    /// `p:bgRef` is removed and a fresh `p:bgPr` subtree inserted in its
    /// place, both anchored at `p:bg`'s own path; (c) `p:bg` existed
    /// already holding `p:bgPr` -- same tag, so [`diff_element`](super::diff::diff_element) recurses
    /// INTO it, and the same `a:noFill`/`a:solidFill`/`a:srgbClr@val`
    /// replace-shape [`EditOpKind::ShapeFillSet`]'s own contract already
    /// covers applies one level down, reusing `is_replaceable_fill_choice_tag`/
    /// `is_color_choice_tag` directly -- **not** a second, independently
    /// written closed-choice-tag check.
    ///
    /// **Deliberately NOT covered** (so it lands in
    /// [`LossSummary::unexplained`](super::types::LossSummary::unexplained), the honest answer, matching
    /// [`EditOpKind::ShapeFillSet`]'s own "deliberately NOT covered"
    /// precedent): unlike [`crate::edit::set_shape_fill_and_reserialize`],
    /// `set_slide_background_and_reserialize` has NO
    /// `UnsupportedExistingFill`-style rejection guard at all -- it
    /// unconditionally overwrites whatever `p:bgPr` content was already
    /// there, including a pre-existing `a:gradFill`/`a:blipFill`/
    /// `a:pattFill` this contract's own `is_replaceable_fill_choice_tag`
    /// gate does not recognize as a removable tag. A call replacing one of
    /// those leaves its own removal unexplained -- narrower than what the
    /// primitive itself can legally overwrite, stated honestly rather than
    /// silently widened to match.
    SlideBackgroundSet,
    /// [`crate::edit::add_shape_and_reserialize`] -- this module's first op
    /// closing the "no PRE-EXISTING identity to anchor against at all"
    /// obstacle the module doc comment's own "remaining single-part
    /// primitives" paragraph named for `add_shape_and_reserialize`/
    /// `add_title_and_reserialize` together, for THIS primitive's own
    /// single write path (always a fresh top-level insertion -- unlike
    /// [`EditOpKind::TitlePlaceholderInserted`]'s own sibling primitive,
    /// there is no pre-existing-target REPLACE branch here at all,
    /// [`crate::edit::add_shape_and_reserialize`]'s own doc comment: "There
    /// is no `ShapeNotFound`-shaped error here at all -- this function
    /// never looks for a PRE-EXISTING shape").
    ///
    /// Anchored at [`EditTarget::Part`](super::types::EditTarget::Part) (`p:cSld`'s own path, the same
    /// resolution [`EditOpKind::SlideBackgroundSet`] already uses for
    /// `p:bg`) -- `sp_tree` below is `p:cSld`'s OTHER required-cardinality-
    /// one child, `p:spTree` (ECMA `CT_CommonSlideData`: `name?, bg?,
    /// spTree, ...` -- `spTree` occurs exactly once, same `#0` reasoning
    /// [`EditOpKind::SlideBackgroundSet`]'s own doc comment already gives
    /// for `p:bg`). `new_sp` is the fresh `<p:sp>`'s own `#k`-pinned path,
    /// `at_sp_index` the count of PRE-EXISTING `p:sp`-tagged `p:spTree`
    /// children -- the SAME role [`EditOpKind::ParagraphInserted::at_index`]/
    /// [`EditOpKind::RunInserted::at_run_index`] already play, pinning down
    /// the `#k` breadcrumb `target_path`'s own resolution scheme has no
    /// side channel for (the module doc comment's own "This round closes"
    /// paragraph). Unlike those two payloads, this one carries no TRAILING-
    /// splice precondition for the caller to violate:
    /// [`crate::edit::add_shape_and_reserialize`] takes no index parameter
    /// at all and always appends via
    /// [`crate::emit::emit_part_with_appended_shape`] (that function's own
    /// doc comment: the fresh shape "becomes the tree's new LAST child,
    /// full stop"), so the fresh `p:sp` is always the LAST child of
    /// `p:spTree` overall and therefore always the LAST `p:sp`-tagged child
    /// specifically, regardless of what other `is_shape_node_tag` kinds
    /// (`p:pic`/`p:cxnSp`/`p:graphicFrame`/`p:grpSp`) happen to be
    /// interspersed among the pre-existing siblings -- a strictly simpler
    /// soundness argument than [`EditOpKind::RunInserted`]'s own "every
    /// pre-existing run-like child must be `a:r`-tagged" caveat, since
    /// `at_sp_index` here is already a PER-TAG count, never a combined one.
    /// An incorrect `at_sp_index` claim still just fails to explain the
    /// real delta (the same safe-failure shape
    /// `detects_a_wrong_at_index_claim_for_paragraph_inserted_as_unexplained`
    /// already proves one level up), never silently over-claims.
    ///
    /// Contract, tracking [`crate::emit::synthesize_new_shape_xml`]'s own
    /// fixed output shape (that function's own doc comment enumerates every
    /// element/attribute it can ever write) at the same
    /// [`emit_inserted_subtree`](super::diff::emit_inserted_subtree)-decomposed, per-attribute granularity
    /// every other fresh-subtree contract in this module already uses: one
    /// [`DeltaKind::ElementInserted`](super::types::DeltaKind::ElementInserted) row each for `p:sp` (at `sp_tree`),
    /// `p:nvSpPr`/`p:spPr`/`p:txBody` (at `new_sp` -- `p:txBody` only when
    /// `spec.text` was `Some`, that function's own `if let Some(text)`
    /// branch), `p:cNvPr`/`p:cNvSpPr`/`p:nvPr` (at `new_sp`'s own
    /// `p:nvSpPr`), `a:xfrm`/`a:prstGeom` (at `new_sp`'s own `p:spPr`),
    /// `a:off`/`a:ext` (at that `a:xfrm`), `a:avLst` (at that
    /// `a:prstGeom`), and, when `p:txBody` is present, `a:bodyPr`/`a:p` (at
    /// `p:txBody`), `a:r` (at that `a:p`), `a:t` (at that `a:r`); one
    /// [`DeltaKind::AttributeAdded`](super::types::DeltaKind::AttributeAdded) row each for `p:cNvPr@id`/`@name`, and
    /// (only when `spec.kind` is [`crate::edit::NewShapeKind::TextBox`])
    /// `p:cNvSpPr@txBox`, `a:off@x`/`@y`, `a:ext@cx`/`@cy`,
    /// `a:prstGeom@prst`; and, when `spec.text` was non-empty, one
    /// [`DeltaKind::TextChanged`](super::types::DeltaKind::TextChanged) row (`before` empty) for the fresh
    /// `a:t`'s own content.
    ShapeInserted {
        /// The count of `p:sp`-tagged `p:spTree` children that existed
        /// BEFORE this call -- the fresh `<p:sp>`'s own `#k`-pinned index.
        at_sp_index: u32,
    },
    /// [`crate::edit::add_shape_and_reserialize`] with
    /// [`crate::edit::NewShapeKind::Line`]: one fresh `<p:cxnSp>` appended
    /// to `p:spTree`. Anchored and indexed exactly as
    /// [`Self::ShapeInserted`] is, by the per-tag count of `p:cxnSp`
    /// children that existed before. The contract tracks
    /// [`crate::emit::synthesize_new_connector_xml`]'s fixed output one
    /// element and one attribute at a time: `p:cxnSp`; `p:nvCxnSpPr` with
    /// `p:cNvPr@id`/`@name`, `p:cNvCxnSpPr`, `p:nvPr`; `p:spPr` with
    /// `a:xfrm` (`a:off@x`/`@y`, `a:ext@cx`/`@cy`), `a:prstGeom@prst` and
    /// its `a:avLst`, and `a:ln@w` with `a:solidFill/a:srgbClr@val`.
    ConnectorInserted {
        /// The count of `p:cxnSp`-tagged `p:spTree` children before.
        at_cxn_index: u32,
    },
    /// [`crate::edit::add_picture_and_reserialize_recording`], seen from
    /// the slide: one fresh top-level `p:pic` appended to `p:spTree`,
    /// indexed by the per-tag count of `p:pic` children before. The
    /// contract is the node and everything under it (the image itself is
    /// a new package part, which the container check accounts for).
    PictureInserted {
        /// The count of `p:pic`-tagged `p:spTree` children before.
        at_pic_index: u32,
    },
    /// [`crate::edit::copy_shape_to_part_and_reserialize_recording`], seen
    /// from the DESTINATION part (the source is not touched and has no
    /// delta to explain): one top-level shape that did not exist, with
    /// whatever it holds. Unlike every synthesized subtree above, what is
    /// under the new node is not this crate's fixed output -- it is another
    /// shape's markup, carried over -- so the contract is the node and
    /// everything beneath it, and nothing anywhere else.
    ShapeCopiedIn {
        /// True for a `p:cxnSp`, false for a `p:sp`.
        connector: bool,
        /// The per-tag count of that kind among `p:spTree`'s children
        /// before the copy arrived.
        at_index: u32,
    },
    /// [`crate::edit::add_title_and_reserialize`]'s own fresh-insert branch
    /// ONLY (no pre-existing `p:ph@type="title"` shape found) -- that
    /// function's own OTHER branch, replacing an already-existing title
    /// placeholder's own `p:txBody` in place, is a genuinely different
    /// shape of edit (a REPLACE at a caller-found existing shape, not a
    /// fresh top-level insertion) and remains un-contracted, an explicit
    /// scope boundary rather than silently folded in here.
    ///
    /// Structurally the SAME shape of contract as
    /// [`EditOpKind::ShapeInserted`], one tree level identical (both reach
    /// [`crate::emit::emit_part_with_appended_shape`] directly, that
    /// function's own doc comment: "the same append mechanism
    /// `add_shape_and_reserialize` itself uses") -- anchored at
    /// [`EditTarget::Part`](super::types::EditTarget::Part) the same way, `sp_tree`/`new_sp`/`at_sp_index`
    /// carrying the identical meaning [`EditOpKind::ShapeInserted`]'s own
    /// doc comment already states (a PER-TAG `p:sp` count, immune to
    /// interspersed non-`p:sp` shape-node siblings, with the identical
    /// "always appends, no caller-chosen splice position at all"
    /// unconditional-trailing argument).
    ///
    /// The fresh subtree's own SHAPE differs, tracking
    /// [`crate::emit::synthesize_new_title_placeholder_xml`]'s own fixed
    /// output (that function's own doc comment) rather than
    /// [`crate::emit::synthesize_new_shape_xml`]'s: no `a:xfrm`/
    /// `a:prstGeom` at all (a real title placeholder inherits position from
    /// its own layout chain, never authors it on the slide), `p:cNvSpPr`
    /// carries a fresh `a:spLocks` CHILD (`noGrp="1"`) rather than
    /// `add_shape_and_reserialize`'s own optional `txBox` ATTRIBUTE,
    /// `p:nvPr` carries a fresh `p:ph` child (`type="title"`), and
    /// `p:txBody` is ALWAYS present (`text: String`, not
    /// `Option<&str>` -- [`crate::emit::synthesize_new_txbody_xml`] is
    /// called unconditionally), so the fresh `a:t` row is never absent the
    /// way [`EditOpKind::ShapeInserted`]'s own can be. One
    /// [`DeltaKind::ElementInserted`](super::types::DeltaKind::ElementInserted) row each for `p:sp` (at `sp_tree`),
    /// `p:nvSpPr`/`p:spPr`/`p:txBody` (at `new_sp`), `p:cNvPr`/`p:cNvSpPr`/
    /// `p:nvPr` (at `new_sp`'s own `p:nvSpPr`), `a:spLocks` (at that
    /// `p:cNvSpPr`), `p:ph` (at that `p:nvPr`), `a:bodyPr`/`a:p` (at
    /// `p:txBody`), `a:r` (at that `a:p`), `a:t` (at that `a:r`); one
    /// [`DeltaKind::AttributeAdded`](super::types::DeltaKind::AttributeAdded) row each for `p:cNvPr@id`/`@name`
    /// (`@name` always the literal `"Title 1"`), `a:spLocks@noGrp`,
    /// `p:ph@type`; and, when `text` is non-empty, one
    /// [`DeltaKind::TextChanged`](super::types::DeltaKind::TextChanged) row (`before` empty) for the fresh
    /// `a:t`'s own content. `p:spPr` itself is a bare, childless,
    /// attribute-less element (`<p:spPr/>`) -- its own
    /// [`DeltaKind::ElementInserted`](super::types::DeltaKind::ElementInserted) row at `new_sp` is the whole
    /// contribution, no descent beneath it.
    TitlePlaceholderInserted {
        /// The count of `p:sp`-tagged `p:spTree` children that existed
        /// BEFORE this call -- the fresh `<p:sp>`'s own `#k`-pinned index,
        /// the identical role [`EditOpKind::ShapeInserted::at_sp_index`]
        /// plays.
        at_sp_index: u32,
    },
    /// [`crate::edit::reorder_shape_z_order_and_reserialize`] -- a LATER
    /// round's own addition, and a genuinely DIFFERENT shape of contract
    /// from every op above: every other variant in this enum is verified by
    /// [`contract_covers`](super::contracts::contract_covers) matching individual [`Delta`](super::diff::Delta) rows against a
    /// resolved `target_path` breadcrumb; this one is instead verified by
    /// [`detect_losses`](super::detect::detect_losses) itself, BEFORE any [`Delta`](super::diff::Delta) row for the affected
    /// sibling list is ever produced (this module's own doc comment, "A
    /// LATER round closes the z-order obstacle" paragraph, states the full
    /// reasoning -- summarized here against this variant specifically).
    ///
    /// **Why `align_children` cannot verify a reorder, restated concretely
    /// against this op.** `align_children`'s own `ChildSig` keys purely
    /// on tag name. A same-tag z-order permutation, e.g. `[A,B,C] ->
    /// [A,C,B]`, still has an IDENTICAL `ChildSig` sequence before and after
    /// (`[p:sp, p:sp, p:sp]`, since every sibling shares one tag) --
    /// `align_children`'s greedy LCS backtrack matches `b_sigs[1]`
    /// (originally `B`) against `a_sigs[1]` (now `C`) purely because both
    /// carry the same tag, then [`diff_element`](super::diff::diff_element) recurses INTO that pairing
    /// as if it were "the same element, content changed" -- cascading
    /// spurious `AttributeChanged`/`TextChanged` deltas (a `p:cNvPr@id`
    /// "changing" from `B`'s id to `C`'s, `B`'s own text "changing" to
    /// `C`'s own text, ...) for what is actually two unrelated, individually
    /// UNCHANGED shapes. Unlike [`EditOpKind::RunDeleted`]/
    /// [`EditOpKind::ParagraphDeleted`]/[`EditOpKind::ShapeDeleted`]/
    /// [`EditOpKind::ParagraphInserted`]/[`EditOpKind::RunInserted`]'s own
    /// trailing-position soundness argument (only the LAST same-tag sibling
    /// is immune, since nothing after it shifts), a reorder has no
    /// equivalent safe position at all: EVERY sibling the moved shape
    /// crosses is itself pre-existing, unchanged content that collides with
    /// the moved shape's own identity under a tag-only signature, trailing
    /// position included.
    ///
    /// **The real soundness argument: byte-span multiset equality, not
    /// positional matching.** [`crate::edit::reorder_shape_z_order_and_reserialize`]'s
    /// own doc comment guarantees every affected sibling's own bytes are
    /// reused 100% verbatim -- a reorder never touches a single byte
    /// belonging to any shape's own content, only which array position
    /// each one's already-existing span gets concatenated at. That means
    /// the affected container's (the moved shape's own immediate parent --
    /// `p:spTree`, or one `p:grpSp`'s own `children`) direct children form
    /// the exact same MULTISET of raw byte spans (start-tag through
    /// end-tag, or a self-closing element's own whole span, for an element
    /// child; a leaf node's own full span otherwise) before and after --
    /// only their ORDER differs. That is checkable WITHOUT establishing any
    /// per-child identity at all, sidestepping `align_children` entirely
    /// rather than trying to out-smart it.
    ///
    /// **Mechanism**: [`detect_losses`](super::detect::detect_losses) locates `shape_id`'s own immediate
    /// parent container in both the before- and after-tree
    /// ([`find_shape_container`](super::target::find_shape_container), built on the same walk
    /// [`find_shape_node`](super::target::find_shape_node) already performs to locate the shape itself, one
    /// level up), collects each container's own direct children's outer
    /// spans ([`element_outer_content`](super::tree_helpers::element_outer_content)), sorts and compares the two
    /// `Vec<&[u8]>`s ([`container_children_multiset_equal`](super::tree_helpers::container_children_multiset_equal)) -- all of this
    /// BEFORE the generic [`diff_element`](super::diff::diff_element) walk over the whole part even
    /// starts. Only when the multiset check holds does [`diff_element`](super::diff::diff_element)
    /// skip descending into that ONE container's own children entirely
    /// (the container's own attributes, and everything OUTSIDE that one
    /// container, still diff normally, completely unaffected); when it does
    /// NOT hold, no suppression happens at all and the ordinary,
    /// still-`align_children`-limited walk runs -- a pure safety net that
    /// only ever SUPPRESSES a diff it has independently proven
    /// byte-identical, never hides a real one. Concretely: a genuine
    /// concurrent edit landing on one of the reordered siblings' own
    /// content (this variant's own contract does not, and structurally
    /// cannot, launder that) breaks the multiset equality, so no
    /// suppression occurs and whatever `align_children` produces is left
    /// to fall through to [`LossSummary::unexplained`](super::types::LossSummary::unexplained) exactly as
    /// undecorated as it would be with no `EditOpKind` at all -- see
    /// `shapes_reordered_with_corrupted_content_still_reports_loss` in
    /// `crates/xenon-model/tests/loss.rs` for the real, executed proof this
    /// is not over-forgiving.
    ///
    /// **Contract in [`contract_covers`](super::contracts::contract_covers)**: this variant's own arm always
    /// returns `false`. That is not an oversight -- by the time a [`Delta`](super::diff::Delta)
    /// row ever reaches [`contract_covers`](super::contracts::contract_covers), the multiset-equality case has
    /// ALREADY produced zero rows for the affected container (nothing left
    /// to explain there), and the multiset-INEQUALITY case is exactly the
    /// negative test above, which this contract must NOT explain away by
    /// broadly accepting "anything under this container" -- doing so would
    /// silently swallow the one real-loss case this whole mechanism exists
    /// to catch. This variant's entire soundness argument lives in
    /// [`detect_losses`](super::detect::detect_losses)'s own pre-check, never in a per-delta pattern
    /// match; the `false` arm exists solely so [`contract_covers`](super::contracts::contract_covers)'s own
    /// documented EXHAUSTIVE match still compiles for this variant.
    ///
    /// **Scope, matching [`find_shape_container`](super::target::find_shape_container)'s own reach**: this
    /// contract only ever verifies a reorder whose moved shape is a `p:sp`/
    /// `p:cxnSp`, at any `p:grpSp` nesting depth -- the same reach
    /// [`find_shape_node`](super::target::find_shape_node) already has (see that function's own doc
    /// comment). A reorder of a `p:pic`/`p:graphicFrame`/`p:grpSp` shape
    /// itself is a real gap this variant does not close (`find_shape_node`'s
    /// own pre-existing limitation, not a new one introduced here) -- stated
    /// honestly rather than silently assumed to work.
    ShapesReordered {
        /// The moved shape's own identity -- [`find_shape_container`](super::target::find_shape_container)'s own
        /// lookup key, resolved against `touched_part` the same way every
        /// other [`ObjectId`]-carrying variant in this enum resolves it.
        shape_id: ObjectId,
    },
    /// [`crate::edit::group_shapes_and_reserialize`] -- a TWO-LEVEL
    /// counterpart of [`EditOpKind::ShapesReordered`]'s own byte-span
    /// multiset soundness argument, not a third instance of the same one.
    /// See the module doc comment's "closes the create-a-group half"
    /// paragraph for the short version; the full argument follows.
    ///
    /// **Why `align_children` cannot verify a group creation either.**
    /// [`crate::edit::group_shapes_and_reserialize`]'s own doc comment
    /// guarantees every targeted shape's own element span is relocated
    /// with ZERO modification (`raw_bytes(tree, node.at().node)` in
    /// `crate::emit::emit_sp_tree_with_group`, spliced verbatim into a
    /// freshly-synthesized `<p:grpSp>` by
    /// `crate::emit::synthesize_new_group_xml`) -- but unlike a reorder,
    /// `p:spTree`'s own DIRECT CHILD LIST genuinely changes shape: it loses
    /// `shape_ids.len()` same-tagged children and gains ONE
    /// differently-tagged one (`p:grpSp`) at the earliest target's own
    /// position (that function's own "at the position of the earliest
    /// target" contract). That is a removal+insertion, not a permutation --
    /// `align_children`'s own tag-only `ChildSig` LCS has the identical
    /// false-pairing risk [`EditOpKind::ShapesReordered`]'s own doc comment
    /// already proved for a same-tag swap, just triggered here by a
    /// deletion crossing an unrelated same-tag sibling (any target that
    /// is not the earliest one) or by a coincidental `p:grpSp`-tagged
    /// bystander (an already-existing, unrelated group elsewhere in
    /// `p:spTree`) absorbing the LCS match instead of a clean insertion.
    ///
    /// **The real soundness argument: a two-level, "unwrap the new group"
    /// byte-span multiset equality.** [`detect_losses`](super::detect::detect_losses) locates `p:spTree`
    /// in both trees ([`find_by_tag_suffix`](super::target::find_by_tag_suffix)) and the fresh group's own
    /// node in the AFTER tree by `group_id` ([`find_direct_group_child`](super::target::find_direct_group_child)),
    /// then compares `p:spTree`'s own BEFORE direct-children multiset
    /// against a VIRTUAL AFTER multiset built by substituting, in place of
    /// the new `p:grpSp`'s own single span, its own direct children's
    /// spans MINUS its two always-synthesized wrapper children
    /// (`p:nvGrpSpPr`/`p:grpSpPr` -- `crate::emit::synthesize_new_group_xml`'s
    /// own doc comment: hand-synthesized from scratch, never sliced from
    /// any source span, so they carry no pre-existing content a
    /// byte-identity check could even be applied to -- this is the "accept
    /// the wrapper's own new content unconditionally" half of the
    /// argument: there is no soundness risk in never comparing it at all,
    /// since nothing PRE-EXISTING is being explained away by that
    /// omission) ([`container_children_multiset_equal_with_group_unwrapped`](super::tree_helpers::container_children_multiset_equal_with_group_unwrapped)).
    /// This is STRICTLY STRONGER than checking only "the group's own
    /// children equal `shape_ids`' own before-spans" in isolation: because
    /// "unwrapping" substitutes into the SAME sorted-multiset comparison
    /// [`EditOpKind::ShapesReordered`]'s own [`container_children_multiset_equal`](super::tree_helpers::container_children_multiset_equal)
    /// already uses, applied to `p:spTree`'s WHOLE child list rather than a
    /// restricted subset, this one check simultaneously proves (a) every
    /// relocated shape's own bytes are unchanged (mirroring
    /// [`EditOpKind::ShapesReordered`]'s own argument) AND (b) every OTHER,
    /// non-targeted `p:spTree` sibling is untouched -- a concurrent edit
    /// landing on a BYSTANDER sibling (not one of `shape_ids`) breaks this
    /// multiset equality exactly as surely as a concurrent edit landing on
    /// a targeted one does, closing the gap a narrower "only check the
    /// `shape_ids` subset" reading would otherwise leave open.
    /// `shape_ids.len()` is checked against the fresh group's own
    /// non-wrapper child count as a cheap early bail before the
    /// `O(n log n)` sort-and-compare runs.
    ///
    /// **Mechanism, mirroring [`EditOpKind::ShapesReordered`]'s own
    /// suppress-and-fall-through shape.** Only when the multiset check
    /// holds does [`detect_losses`](super::detect::detect_losses) add `p:spTree`'s own BEFORE-tree node
    /// index to the SAME `suppress_children_of` list
    /// [`EditOpKind::ShapesReordered`] populates, skipping
    /// `align_children`'s descent into `p:spTree`'s own children
    /// entirely for that one container (its own attributes, and every
    /// container OUTSIDE `p:spTree`, still diff normally). When the check
    /// does NOT hold -- the group node does not resolve, the child count
    /// mismatches, or the multiset differs -- no suppression happens at
    /// all, and the ordinary, still-`align_children`-limited walk runs:
    /// the honest, unexplained-loss answer for a genuine concurrent edit,
    /// exactly the same fallback posture [`EditOpKind::ShapesReordered`]'s
    /// own doc comment states. See
    /// `shapes_grouped_with_corrupted_content_still_reports_loss` in
    /// `crates/xenon-model/tests/loss.rs` for the real, executed proof.
    ///
    /// **Contract in [`contract_covers`](super::contracts::contract_covers)**: always `false`, for the
    /// identical reason [`EditOpKind::ShapesReordered`]'s own arm states --
    /// by the time a [`Delta`](super::diff::Delta) row would reach [`contract_covers`](super::contracts::contract_covers), the
    /// sound case has already produced ZERO rows for `p:spTree`'s own
    /// children at all (nothing left to explain there, wrapper content
    /// included), and the unsound case must not be explained away by
    /// broadly accepting "anything under `p:spTree`". This variant's
    /// entire soundness argument lives in [`detect_losses`](super::detect::detect_losses)'s own
    /// pre-check; the `false` arm exists solely so [`contract_covers`](super::contracts::contract_covers)'s
    /// own documented EXHAUSTIVE match still compiles for this variant.
    ///
    /// **Why this does NOT extend to
    /// [`crate::edit::ungroup_shapes_and_reserialize`]** -- stated here
    /// because an earlier investigation this round confirmed it, not
    /// because anything below attempts it. Dissolving a group genuinely
    /// REWRITES each promoted child's own `a:off`/`a:ext` to compensate for
    /// the dissolved group's own coordinate transform
    /// (`ungroup_shapes_and_reserialize`'s own doc comment,
    /// [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`] --
    /// the SAME two setters [`crate::edit::set_shape_transform_and_reserialize`]
    /// uses for a genuine content edit). A promoted child's own bytes are
    /// therefore provably NOT identical to what the group used to carry --
    /// the byte-span-multiset premise this variant and
    /// [`EditOpKind::ShapesReordered`] both depend on does not hold for
    /// that direction at all.
    ///
    /// **A LATER round closes this direction too, via a different
    /// argument.** The byte-span-multiset premise above genuinely does not
    /// apply to dissolving a group — that reasoning stands unmodified.
    /// [`EditOpKind::ShapesUngrouped`] closes ungrouping anyway, through
    /// positional splice-congruence rather than a multiset: see that
    /// variant's own doc comment for the full argument.
    ///
    /// **Scope**: every target named by `shape_ids` must already be a
    /// TOP-LEVEL `p:spTree` child, per
    /// [`crate::edit::group_shapes_and_reserialize`]'s own v1 boundary --
    /// this contract never looks past `p:spTree`'s own direct children (no
    /// nested-`p:grpSp` recursion the way [`find_shape_container`](super::target::find_shape_container)'s own
    /// reach needs for a reorder), matching that primitive's own reach
    /// exactly rather than a wider one nothing in this op surface can
    /// produce.
    ShapesGrouped {
        /// Every target shape's own identity, as passed to
        /// [`crate::edit::group_shapes_and_reserialize`] -- used only for
        /// the cheap `shape_ids.len()` early-bail count check
        /// ([`detect_losses`](super::detect::detect_losses)'s own pre-check; the multiset comparison
        /// itself needs no per-id lookup, see that check's own reasoning
        /// above for why).
        shape_ids: Vec<ObjectId>,
        /// The freshly-created group's own identity --
        /// [`crate::edit::group_shapes_and_reserialize`]'s own returned
        /// `ObjectId`, [`find_direct_group_child`](super::target::find_direct_group_child)'s own lookup key.
        group_id: ObjectId,
    },
    /// [`crate::edit::ungroup_shapes_and_reserialize`] -- the DISSOLVE
    /// direction [`EditOpKind::ShapesGrouped`]'s own doc comment names, in
    /// its own "Why this does NOT extend to
    /// `ungroup_shapes_and_reserialize`" section, as genuinely out of reach
    /// for a byte-span-multiset argument: dissolving a group REWRITES every
    /// promoted child's own `a:off`/`a:ext` to compensate for the dissolved
    /// group's own coordinate transform
    /// (`ungroup_shapes_and_reserialize`'s own doc comment,
    /// [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`]), so a
    /// promoted child's own bytes are provably NOT identical to what the
    /// group used to carry -- [`EditOpKind::ShapesReordered`]/
    /// [`EditOpKind::ShapesGrouped`]'s shared premise (every affected
    /// element's own bytes are reused 100% verbatim) does not hold for this
    /// direction at all. This variant closes it anyway, through a
    /// genuinely DIFFERENT soundness argument: **positional
    /// splice-congruence**, not a byte-span multiset.
    ///
    /// **Why `align_children` still cannot verify this directly, restated
    /// for THIS direction.** Dissolving a group is, like creating one, a
    /// removal-plus-insertion at the `p:spTree` level (`p:spTree` loses the
    /// dissolved `p:grpSp` and gains `child_ids.len()` freshly-promoted
    /// top-level children at that same position) -- `align_children`'s own
    /// tag-only `ChildSig` has the identical false-pairing risk
    /// [`EditOpKind::ShapesGrouped`]'s own doc comment already proves for the
    /// CREATE direction, one direction over. Worse here: EVERY promoted
    /// child's own content genuinely DOES change (its own `a:off`/`a:ext`),
    /// so even a correctly-identified pairing would still need its own
    /// dedicated contract -- this variant supplies both the pairing AND the
    /// contract, neither reusable from [`EditOpKind::ShapesGrouped`] as-is.
    ///
    /// **The real soundness argument: positional splice-congruence, derived
    /// from the writer's own documented behavior, then independently
    /// VERIFIED rather than trusted.**
    /// `crate::emit::emit_sp_tree_with_ungrouped_group`'s own doc comment
    /// states plainly: every `p:spTree` sibling other than the dissolved
    /// group keeps its own exact position, unmodified; the group's own
    /// children are promoted, in their own ORIGINAL RELATIVE ORDER, into
    /// exactly the group's former slot, nowhere else. That is a
    /// deterministic claim about what the real writer does -- not a guess
    /// `align_children` would have to reconstruct after the fact, the way
    /// it does for every op this module's own doc comment already lists as
    /// vulnerable to the same-tag-sibling ambiguity. [`detect_losses`](super::detect::detect_losses)'s own
    /// precheck does not simply trust that claim: it SPLICES the dissolved
    /// group's own BEFORE-tree children into its own before-slot among
    /// `p:spTree`'s BEFORE-tree children
    /// ([`splice_group_children_into_sp_tree`](super::tree_helpers::splice_group_children_into_sp_tree)), then requires the
    /// resulting VIRTUAL list to match `p:spTree`'s own REAL AFTER-tree
    /// children exactly, position for position, in both length and tag
    /// ([`same_tag_sequence`](super::tree_helpers::same_tag_sequence)) -- a purely structural gate any genuine
    /// concurrent structural edit elsewhere in `p:spTree` (a dropped/added/
    /// reordered sibling, a corrupted tag) cannot pass. Only once that
    /// congruence holds is virtual[i] paired against the real after-tree's
    /// own child at position i DIRECTLY -- no `align_children`
    /// tag-matching, no LCS backtrack, nothing left to guess, since the
    /// congruence check just performed is the proof the pairing is correct.
    ///
    /// **Mechanism.** For each paired position, the ordinary [`diff_element`](super::diff::diff_element)
    /// walk runs UNCHANGED (empty `suppress_children_of` for this one call --
    /// a full structural descent is exactly what this precheck wants), and
    /// every resulting [`Delta`](super::diff::Delta) must match
    /// [`ungroup_child_delta_conforms`](super::tree_helpers::ungroup_child_delta_conforms)'s own narrow, per-child `a:xfrm`-only
    /// contract, branched by the promoted child's own tag exactly the way
    /// `crate::emit::emit_group_child_with_rewritten_xfrm`'s own match is
    /// branched (`p:spPr`'s own `a:xfrm` for `p:sp`/`p:cxnSp`/`p:pic`, a
    /// direct `p:xfrm` for `p:graphicFrame`, `p:grpSpPr`'s own `a:xfrm` for a
    /// nested `p:grpSp` child). This works cleanly BECAUSE `diff_element`'s
    /// own recursive descent needs no positional soundness argument at ALL
    /// below the top pairing: within one already-correctly-paired shape's
    /// own subtree, `a:xfrm`'s own children (`a:off`/`a:ext`/`a:chOff`/
    /// `a:chExt`) each occur at most once, so `align_children`'s own
    /// same-tag-sibling ambiguity never arises there, and a nested group's
    /// own further children -- untouched, byte-identical, by
    /// `emit_group_child_with_rewritten_xfrm`'s own `Group` arm -- diff to
    /// nothing regardless of how `align_children` happens to pair
    /// identical content. Only when EVERY delta from EVERY pair conforms
    /// does this add `p:spTree`'s own BEFORE-tree node index to the SAME
    /// `suppress_children_of` list [`EditOpKind::ShapesReordered`]/
    /// [`EditOpKind::ShapesGrouped`] already populate (so the top-level
    /// [`diff_element`](super::diff::diff_element) walk below never redescends into `p:spTree`'s own
    /// children at all) AND stages every individual per-child [`Delta`](super::diff::Delta)
    /// directly into [`LossSummary::explained`](super::types::LossSummary::explained) -- this op's own deltas are
    /// never routed through [`contract_covers`](super::contracts::contract_covers) at all, unlike every
    /// REPLACE/INSERT op earlier in this enum. Any failure at any step --
    /// the group does not resolve as a `p:spTree` direct child, the count
    /// mismatches, the tag sequence does not match position-for-position, or
    /// even ONE delta among all the per-pair diffs fails to conform --
    /// aborts the WHOLE op's own contribution: no suppression, nothing
    /// pre-explained, so the ordinary, still-`align_children`-limited walk
    /// covers it exactly as it would with no [`EditOpKind::ShapesUngrouped`]
    /// op present at all -- the honest, unexplained-loss answer for a
    /// genuine concurrent edit. See
    /// `ungroup_with_corrupted_content_still_reports_loss` in
    /// `crates/xenon-model/tests/loss.rs` for the real, executed proof this
    /// is not over-forgiving.
    ///
    /// **Contract in [`contract_covers`](super::contracts::contract_covers)**: always `false`, for the
    /// identical reason [`EditOpKind::ShapesReordered`]'s/
    /// [`EditOpKind::ShapesGrouped`]'s own arms are -- by the time a
    /// [`Delta`](super::diff::Delta) row would reach [`contract_covers`](super::contracts::contract_covers), the sound case has
    /// already left ZERO rows for `p:spTree`'s own children unexplained
    /// (every one it DOES produce was pre-explained directly by the
    /// mechanism above), and the unsound case must not be explained away by
    /// broadly accepting "anything under `p:spTree`". This variant's entire
    /// soundness argument lives in [`detect_losses`](super::detect::detect_losses)'s own precheck; the
    /// `false` arm exists solely so [`contract_covers`](super::contracts::contract_covers)'s own documented
    /// EXHAUSTIVE match still compiles for this variant.
    ///
    /// **Scope, matching [`crate::edit::ungroup_shapes_and_reserialize`]'s
    /// own v1 boundary**: `group_id` must resolve to a TOP-LEVEL `p:spTree`
    /// direct child ([`find_direct_group_child`](super::target::find_direct_group_child)'s own reach -- never
    /// nested, the identical restriction [`EditOpKind::ShapesGrouped`]'s own
    /// doc comment states for its CREATE direction); `rot`/`flipH`/`flipV`
    /// are never touched by the real primitive and therefore never covered
    /// by [`ungroup_child_delta_conforms`](super::tree_helpers::ungroup_child_delta_conforms) either -- see
    /// `ungroup_with_corrupted_content_still_reports_loss`'s own choice to
    /// corrupt a nested group's own `a:rot` specifically, proving a
    /// concurrent edit landing there is NOT silently absorbed.
    ShapesUngrouped {
        /// The dissolved group's own former identity --
        /// [`crate::edit::ungroup_shapes_and_reserialize`]'s own `group_id`
        /// parameter, [`find_direct_group_child`](super::target::find_direct_group_child)'s own BEFORE-tree lookup
        /// key (the AFTER-tree lookup [`EditOpKind::ShapesGrouped::group_id`]'s
        /// own doc comment describes, one direction reversed).
        group_id: ObjectId,
        /// Every promoted child's own identity, as they existed inside the
        /// dissolved group -- used only for the cheap non-wrapper child
        /// COUNT early-bail
        /// ([`splice_group_children_into_sp_tree`](super::tree_helpers::splice_group_children_into_sp_tree)'s own
        /// `expected_child_count` parameter) before the positional-pairing
        /// walk runs; the per-pair diff itself needs no per-id lookup, the
        /// identical "count only" role
        /// [`EditOpKind::ShapesGrouped::shape_ids`]'s own doc comment
        /// already states one direction over.
        child_ids: Vec<ObjectId>,
    },
    /// [`crate::edit::duplicate_shape_and_reserialize`] — this module's own
    /// "remaining primitives this module still does not contract" paragraph
    /// named `duplicate_shape_and_reserialize` for a DIFFERENT reason than
    /// the trailing-position problem every INSERT contract above solves:
    /// the clone's own content is an UNBOUNDED copy of whatever the
    /// original shape happens to carry, not a small fixed-shape output
    /// [`emit_inserted_subtree`](super::diff::emit_inserted_subtree) could enumerate the way a freshly-
    /// SYNTHESIZED shape's own fixed template allows (that paragraph's own
    /// reasoning, restated here rather than silently dropped). **This round
    /// closes it anyway — not by enumerating the clone's own content at
    /// all, but by never needing to**: the clone is
    /// [`crate::emit::clone_shape_with_new_id`]'s own literal BYTE-SPAN
    /// copy of the original, substituting only `p:cNvPr@id` (that
    /// function's own doc comment, verbatim: "byte-for-byte identical to
    /// the original except its own `p:cNvPr@id`"), so this contract never
    /// inspects the clone's own internals structurally — it pairs the
    /// ORIGINAL (before-tree) directly against the CLONE (after-tree)
    /// positionally (no `align_children` guesswork, the identical "pair
    /// by known identity, not by tag-only LCS" posture
    /// [`EditOpKind::ShapesUngrouped`]'s own per-pair walk already
    /// established one container level up) and requires the resulting
    /// [`diff_element`](super::diff::diff_element) walk to produce EXACTLY one delta: an
    /// [`DeltaKind::AttributeChanged`](super::types::DeltaKind::AttributeChanged) on `id` at the clone's own
    /// `p:cNvPr`. Any other delta between original and clone — this
    /// primitive is never supposed to produce one, but a genuinely
    /// corrupted output might — fails this op's own contribution entirely
    /// (the honest, unexplained-loss answer for that case, matching every
    /// other precheck in this module).
    ///
    /// **The container-level insertion itself is a THIRD soundness
    /// argument, distinct from every one above** ([`EditOpKind::
    /// ShapesReordered`]/[`EditOpKind::ShapesGrouped`]'s own byte-span
    /// MULTISET — the sibling COUNT never changes for either of those —
    /// and [`EditOpKind::ShapesUngrouped`]'s own positional-splice
    /// congruence against a VIRTUAL reconstruction of a specific known
    /// shape). Here the container's own direct-children COUNT genuinely
    /// grows by exactly one, at a position this contract does NOT need to
    /// predict in advance (unlike [`EditOpKind::ParagraphInserted`]/
    /// [`EditOpKind::RunInserted`]/[`EditOpKind::ShapeInserted`]'s own
    /// TRAILING-only payload-pinned index): [`detect_losses`](super::detect::detect_losses)'s own
    /// precheck locates the fresh clone directly by `new_id` among the
    /// AFTER-tree container's own children, removes it from that list, and
    /// requires the REMAINDER to equal the BEFORE-tree container's own
    /// children exactly, byte-for-byte, position for position — sound for
    /// an insertion at ANY position, not only a trailing one, because the
    /// clone's own identity (not a guessed index) is what locates it. The
    /// `false` arm in [`contract_covers`](super::contracts::contract_covers) exists solely so that function's
    /// own documented EXHAUSTIVE match still compiles for this variant —
    /// this variant's entire soundness argument lives in
    /// [`detect_losses`](super::detect::detect_losses)'s own precheck, the same posture
    /// [`EditOpKind::ShapesReordered`]/[`EditOpKind::ShapesGrouped`]/
    /// [`EditOpKind::ShapesUngrouped`] already established.
    ///
    /// # Scope, precisely (this round)
    ///
    /// [`find_shape_node`](super::target::find_shape_node)/[`find_shape_container`](super::target::find_shape_container)'s own stated reach is
    /// `p:sp`/`p:cxnSp` only (their own doc comments) — this contract
    /// inherits that reach UNCHANGED rather than widening either walk, so
    /// it covers exactly [`crate::edit::duplicate_shape_and_reserialize`]'s
    /// own `p:sp`/`p:cxnSp` target kinds. `p:pic`/`p:graphicFrame` targets
    /// remain genuinely uncontracted by this round: `p:graphicFrame`'s own
    /// single-splice case is structurally identical to `p:sp`/`p:cxnSp`'s
    /// (real, buildable future work, simply not yet reached because the
    /// locate helpers do not walk that tag at all today), while a `p:pic`
    /// target additionally has TWO real shapes depending on its own
    /// `a:blip@r:embed` resolvability — a resolvable embed mints a FRESH
    /// `.rels` row (that function's own doc comment, "Relationship
    /// handling"), the same multi-part shape this module's own doc comment
    /// already states is architecturally outside [`detect_losses`](super::detect::detect_losses)'s
    /// current single-part narrowing for
    /// [`crate::edit::set_run_hyperlink_and_reserialize`]/
    /// [`crate::edit::add_slide_and_reserialize`] — stated honestly as a
    /// scope boundary rather than silently assumed complete.
    ShapeDuplicated {
        /// The shape that was cloned —
        /// [`crate::edit::duplicate_shape_and_reserialize`]'s own
        /// `shape_id` parameter, [`find_shape_node`](super::target::find_shape_node)/[`find_shape_container`](super::target::find_shape_container)'s
        /// own BEFORE-tree lookup key.
        original_id: ObjectId,
        /// The freshly-minted clone's own identity — the `ObjectId` that
        /// function's own return value carries
        /// (`ObjectId::derive_shape(part_name, minted_id)`, that function's
        /// own doc comment), [`find_shape_node`](super::target::find_shape_node)/[`find_shape_container`](super::target::find_shape_container)'s
        /// own AFTER-tree lookup key.
        new_id: ObjectId,
    },
}
