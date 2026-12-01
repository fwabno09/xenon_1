//! What an edit asks of text: the vocabulary for runs, paragraphs and
//! text bodies.

use super::edit_kind::ChildEdit;
use crate::tree::{AlignKind, AnchorKind, AutofitKind, PctOrPts, VertKind, WrapKind};

/// What (if anything) one edit did to a run's `RunProps::color` --
/// threaded down through every level between [`emit_edited_part`](super::part::emit_edited_part) and
/// `emit_run_props` so a bold/italic/underline-only edit can reuse
/// `a:rPr`'s original CONTENT bytes verbatim (see `emit_run_props`'s own
/// doc comment) instead of always paying the [`emit_children`](xenon_xml::emit::emit_children) anchor-
/// merge path, which is only actually needed when a color change is
/// really happening. Independent of whatever this same edit did to
/// `b`/`i`/`u` — see `build_run_props_start_tag`'s own doc comment for
/// why the start-tag side needs no equivalent "touched" tracking.
#[derive(Debug, Clone, Copy)]
pub enum ColorEdit {
    /// This edit did not touch `RunProps::color` at all -- it is exactly
    /// whatever it was before the edit (`None`, or a pre-existing
    /// [`crate::tree::ColorSpec`] untouched by this call).
    Untouched,
    /// This edit set a fresh color; `RunProps::color` was `None` before.
    Inserted,
    /// This edit replaced an already-authored color; carries that prior
    /// color's own captured ordinal (same meaning
    /// [`crate::edit::set_run_color_and_reserialize`]'s own doc comment
    /// already gives `existing_color_ordinal`).
    Replaced {
        /// The prior `a:solidFill`'s own captured ordinal among `a:rPr`'s
        /// typed children.
        ordinal: u32,
    },
}

/// What (if anything) one edit did to a run's `RunProps::hlink_click` --
/// threaded down through [`RunEdit::Style`]/[`EditKind::RunStyle`](super::edit_kind::EditKind::RunStyle)
/// alongside [`ColorEdit`] for the identical reason that enum's own doc
/// comment states (lets a call that touches only bold/italic/underline/
/// size/color reuse `a:rPr`'s original CONTENT bytes verbatim when hlink
/// is ALSO untouched -- see `emit_run_props`'s own combined condition).
/// Unlike [`ColorEdit`], this enum has a FOURTH variant,
/// [`HlinkEdit::Removed`]: [`crate::edit::set_run_hyperlink_and_reserialize`]'s
/// `url: None` case actually DELETES the `a:hlinkClick` element outright --
/// a capability no color-editing primitive has needed yet (no earlier
/// `a:rPr`-level edit primitive ever removed a child it did not also
/// replace).
#[derive(Debug, Clone, Copy)]
pub enum HlinkEdit {
    /// This edit did not touch `RunProps::hlink_click` at all -- it is
    /// exactly whatever it was before the edit (`None`, or a pre-existing
    /// [`crate::tree::HlinkClick`] untouched by this call).
    Untouched,
    /// This edit set a fresh hyperlink; `RunProps::hlink_click` was `None`
    /// before.
    Inserted,
    /// This edit replaced an already-authored hyperlink's own `@r:id`;
    /// carries that prior `a:hlinkClick`'s own captured ordinal (same
    /// meaning [`ColorEdit::Replaced`]'s own `ordinal`).
    Replaced {
        /// The prior `a:hlinkClick`'s own captured ordinal among `a:rPr`'s
        /// typed children.
        ordinal: u32,
    },
    /// This edit removed an already-authored hyperlink outright --
    /// `RunProps::hlink_click` is `None` AFTER this edit but (unlike
    /// every [`ColorEdit`] variant, which has no removal case at all) WAS
    /// `Some` before it. No ordinal payload: the removed child contributes
    /// no [`xenon_xml::emit::RawTypedChild`] to the re-emitted content at
    /// all -- it is simply omitted, the same "deletion is omission, let
    /// `emit_children`'s anchor-projection rule re-anchor whatever bag
    /// entry had been anchored to it" posture
    /// [`crate::edit::delete_run_and_reserialize`]/
    /// [`crate::edit::delete_paragraph_and_reserialize`] already establish
    /// one level up.
    Removed,
}

/// Which of a run's own two edit kinds a single `emit_run`/
/// `emit_paragraph`/[`emit_txbody`](super::text::emit_txbody) descent is threading down to its one
/// target run — the generalization of what those three functions used to
/// hardcode as a bare `color_edit: ColorEdit` parameter before this slice,
/// now covering BOTH a run-STYLE edit ([`RunEdit::Style`], `a:rPr`,
/// unchanged in behavior from every version of this module before this
/// slice) and a run-TEXT edit ([`RunEdit::Text`], `a:t`, this slice's own
/// new kind). The two share the identical shape/txBody/paragraph descent
/// path (this module's own doc comment: `RunText` shares `RunStyle`'s
/// exact subtree choice) — only the leaf-level handling inside
/// `emit_run` itself differs by variant, see that function's own doc
/// comment.
#[derive(Debug, Clone, Copy)]
pub enum RunEdit {
    /// Edit the target run's own `a:rPr` — see [`ColorEdit`]'s own doc
    /// comment for what `color_edit` itself carries (bold/italic/
    /// underline/size are read straight back out of the already-mutated
    /// `RunProps` by `build_run_props_start_tag`; only the color signal
    /// needs threading down separately, unchanged from before this slice).
    /// `hlink_edit` is [`HlinkEdit`]'s own identical-purpose signal for
    /// `RunProps::hlink_click`, threaded down alongside it (that enum's
    /// own doc comment).
    Style {
        /// Whether/how this edit touched `RunProps::color`.
        color_edit: ColorEdit,
        /// Whether/how this edit touched `RunProps::hlink_click`.
        hlink_edit: HlinkEdit,
        /// Whether/how this edit touched `RunProps::highlight`.
        highlight_edit: ChildEdit,
        /// Whether/how this edit touched `RunProps::latin`.
        latin_edit: ChildEdit,
    },
    /// Edit the target run's own `a:t` text content — see [`TextEdit`]'s
    /// own doc comment.
    Text {
        /// Whether `a:t` already existed on this run before this edit.
        text_edit: TextEdit,
    },
}

/// What (if anything) one edit did to a run's own `a:t` — the same
/// "untouched implicit / freshly inserted / replaced in place" shape
/// [`ColorEdit`]/[`XfrmChildEdit`](super::edits_shape::XfrmChildEdit) already establish, narrowed to exactly
/// two variants here rather than three: a run-TEXT edit ALWAYS touches
/// `a:t` (there is no "untouched" case the way a run-STYLE edit's own
/// `color_edit` can be [`ColorEdit::Untouched`] when only bold/italic/
/// underline/size changed — [`crate::edit::set_run_text_and_reserialize`]'s
/// entire reason for existing is to change `a:t`, so every call touches
/// it), so this enum only needs to say WHICH of the two splice shapes
/// applies. Carries no `String` — the actual new text is read from the
/// run's own (already-mutated) [`crate::tree::Run::text`] by `emit_run`
/// itself, the same "read current model state, don't carry a redundant
/// copy" pattern [`XfrmChildEdit`](super::edits_shape::XfrmChildEdit)/[`ColorEdit`] already establish for
/// their own fields — which is what keeps this type `Copy`.
#[derive(Debug, Clone, Copy)]
pub enum TextEdit {
    /// `a:t` already existed on this run ([`crate::tree::Run::t`] was
    /// `Some`); reuse its own original start/end tag bytes ([`wrap_element`](super::raw::wrap_element)
    /// at its own captured [`ChildRef`](crate::tree::ChildRef)), replacing only its CONTENT with
    /// the run's own current (already-mutated) text.
    Replaced,
    /// No `a:t` existed on this run before this edit
    /// ([`crate::tree::Run::t`] was `None`); synthesize a fresh
    /// `<a:t>...</a:t>` from scratch, the same "ordinal: None, no prior
    /// position to preserve" posture [`ColorEdit::Inserted`]/
    /// [`XfrmChildEdit::Inserted`](super::edits_shape::XfrmChildEdit::Inserted) already establish for their own fresh
    /// inserts.
    Inserted,
}

/// Which of `a:bodyPr`'s scalar attributes an edit writes, and to what.
///
/// Every field is `Option<T>`, where `None` means "this edit does not
/// speak to that attribute". None of these has a remove state, for the
/// same reason [`ParaPropsEdit`]'s non-`algn` fields do not: no op here
/// removes one, so the type does not offer a value it would ignore.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BodyPropsEdit {
    /// `@anchor` — where the text block sits vertically in the box.
    pub anchor: Option<AnchorKind>,
    /// `@wrap` — whether lines wrap at the box edge.
    pub wrap: Option<WrapKind>,
    /// `@lIns` in EMU.
    pub inset_l: Option<i64>,
    /// `@tIns` in EMU.
    pub inset_t: Option<i64>,
    /// `@rIns` in EMU.
    pub inset_r: Option<i64>,
    /// `@bIns` in EMU.
    pub inset_b: Option<i64>,
    /// `@vert` — which way the text runs in the box.
    pub vert: Option<VertKind>,
    /// `@numCol` — how many columns the text flows down before wrapping
    /// to the next. ECMA bounds this at 1..=16.
    pub num_col: Option<u8>,
    /// `@spcCol` in EMU — the gap between those columns. Meaningless
    /// without `num_col`, but writable alone: a caller adjusting the gap
    /// of a box that already has columns should not have to restate the
    /// count.
    pub spc_col: Option<i64>,
    /// `@anchorCtr` — whether the text block is centred HORIZONTALLY as
    /// a block within the box. Distinct from `@algn`, which centres each
    /// line within the block, and from `@anchor`, which is the vertical
    /// axis.
    pub anchor_ctr: Option<bool>,
    /// The autofit CHILD (`a:noAutofit`/`a:spAutoFit`/`a:normAutofit`) —
    /// what happens when the text does not fit its box.
    pub autofit: Option<AutofitKind>,
}

impl BodyPropsEdit {
    /// True when this edit writes nothing at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.anchor.is_none()
            && self.wrap.is_none()
            && self.inset_l.is_none()
            && self.inset_t.is_none()
            && self.inset_r.is_none()
            && self.inset_b.is_none()
            && self.vert.is_none()
            && self.num_col.is_none()
            && self.spc_col.is_none()
            && self.anchor_ctr.is_none()
            && self.autofit.is_none()
    }
}

/// Which of `a:pPr`'s scalar attributes an edit writes, and to what.
///
/// **Why `align` is shaped differently from the rest.** Every other field
/// here is `Option<T>`, where `None` means "this edit does not speak to
/// that attribute". `@algn` needs a third state: a caller may want the
/// attribute REMOVED, restoring whatever the layout/master chain
/// specifies, and that is a real edit rather than an absence of one.
/// `Option<Option<AlignKind>>` would say so but reads as a puzzle at every
/// use site, so it gets a named three-state enum instead.
///
/// The other four have no such state and do not pretend to: there is no
/// op here that removes `@lvl`, so none of them can express it, and the
/// type says that rather than accepting a value it would quietly ignore.
// NOT `Copy`: `bullet_font` is an owned typeface name. Same trade as
// `RunStyleEdit` and `FillWrite` made before it -- the struct is moved
// once per edit, so the marker bought nothing worth contorting it to keep.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParaPropsEdit {
    /// `@algn` — set, cleared, or left alone.
    pub align: AlignEdit,
    /// `@lvl`, the outline/indent depth. ECMA caps this at 0–8; a value
    /// above 8 is refused by the orchestrator rather than written,
    /// because unlike the magnitudes below there IS a stated range here
    /// and a deck carrying `lvl="12"` is one PowerPoint will not open.
    pub level: Option<u8>,
    /// `@marL` in EMU, the paragraph's left margin.
    pub margin_l: Option<i64>,
    /// `@indent` in EMU, the first line's extra indent relative to
    /// `@marL`. Negative is a hanging indent — the normal shape for a
    /// bulleted list, so it is not an error to reject.
    pub indent: Option<i64>,
    /// `@rtl`, right-to-left paragraph direction.
    pub rtl: Option<bool>,
    /// `a:lnSpc` — the space one line of this paragraph occupies.
    pub line_spacing: Option<PctOrPts>,
    /// `a:spcBef` — space above the paragraph.
    pub space_before: Option<PctOrPts>,
    /// `a:spcAft` — space below the paragraph.
    pub space_after: Option<PctOrPts>,
    /// `a:buSzPct`/`a:buSzPts` — how big the bullet is drawn, relative
    /// to the text or in absolute points.
    pub bullet_size: Option<PctOrPts>,
    /// `a:buClr` — the bullet's own colour.
    ///
    /// The `(r, g, b)` triplet [`RunStyleEdit::highlight_rgb`](crate::edit::RunStyleEdit::highlight_rgb) already
    /// takes, not the pre-encoded `[u8; 6]` the shape-fill path carries:
    /// that encoding exists so [`FillWrite`](super::edits_shape::FillWrite) could stay `Copy`, a trade
    /// this struct already gave up, and a caller one crate over should
    /// not have to know how this file spells a colour.
    pub bullet_color: Option<(u8, u8, u8)>,
    /// `a:buFont@typeface` — the face the bullet glyph is taken from.
    pub bullet_font: Option<String>,
}

/// `@algn`'s three states — see [`ParaPropsEdit::align`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AlignEdit {
    /// Leave `@algn` exactly as authored.
    #[default]
    Untouched,
    /// Write this alignment.
    Set(AlignKind),
    /// Remove `@algn`, restoring inheritance.
    Clear,
}

impl ParaPropsEdit {
    /// True when this edit writes nothing at all.
    ///
    /// The orchestrator's own "unparseable existing `a:pPr`" guard keys on
    /// this: an edit that touches nothing never needs to reason about what
    /// was already there.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.align == AlignEdit::Untouched
            && self.level.is_none()
            && self.margin_l.is_none()
            && self.indent.is_none()
            && self.rtl.is_none()
            && !self.touches_spacing()
    }

    /// True when this edit writes any of the three `a:pPr` spacing
    /// CHILDREN, as opposed to its attributes.
    ///
    /// The two need separating because they cost different things: an
    /// attribute edit rebuilds the start tag and reuses the element's
    /// content byte for byte, while a child edit has to rebuild the
    /// content in ECMA's own sequence. Asking this keeps the cheap path
    /// cheap, and keeps an attribute-only edit's output identical to
    /// what it was before spacing existed.
    #[must_use]
    pub fn touches_spacing(&self) -> bool {
        self.line_spacing.is_some()
            || self.space_before.is_some()
            || self.space_after.is_some()
            || self.bullet_size.is_some()
            || self.bullet_color.is_some()
            || self.bullet_font.is_some()
    }

    /// True when this edit would need an `a:pPr` that does not exist yet.
    ///
    /// [`AlignEdit::Clear`] is deliberately excluded: removing an
    /// attribute from an element that is not there is already satisfied,
    /// and synthesizing an empty `<a:pPr/>` to express it would add
    /// authoring noise that changes nothing.
    #[must_use]
    pub fn needs_an_element(&self) -> bool {
        matches!(self.align, AlignEdit::Set(_))
            || self.level.is_some()
            || self.margin_l.is_some()
            || self.indent.is_some()
            || self.rtl.is_some()
            || self.touches_spacing()
    }
}
