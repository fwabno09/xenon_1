//! [`EditKind`]: every edit the emitter can splice, and [`ChildEdit`].

use super::edits_shape::{AdjustWrite, FillWrite, LnWrite, ShadowEdit, SoftEdgeEdit, XfrmEdit};
use super::edits_text::{BodyPropsEdit, ColorEdit, HlinkEdit, ParaPropsEdit, TextEdit};

/// Which of this module's six edit kinds a single [`emit_edited_part`](super::part::emit_edited_part)
/// call is performing — run-style (`RunStyleEdit`'s own splice), run-text
/// (`a:t`), shape-transform (`a:xfrm`), shape-fill (`p:spPr`'s own direct
/// fill choice), shape-line (`a:ln`), or shape-shadow (`p:spPr`'s own
/// `EG_EffectProperties` slot — this slice's own addition). Exactly one
/// variant is active per call, mirroring `edit.rs`'s own separate
/// top-level orchestrators ([`crate::edit::set_run_style_and_reserialize`]
/// / [`crate::edit::set_run_text_and_reserialize`] /
/// [`crate::edit::set_shape_transform_and_reserialize`] /
/// [`crate::edit::set_shape_fill_and_reserialize`] /
/// [`crate::edit::set_shape_line_and_reserialize`] /
/// [`crate::edit::set_shape_shadow_and_reserialize`]), each of which
/// only ever knows how to build the one variant it needs — never a single
/// struct carrying every edit kind's fields side by side as unused
/// `Option`s, which would let a caller accidentally populate (or a future
/// maintainer accidentally read) the wrong kind's fields for a given call.
/// `RunStyle` and `RunText` are still two distinct variants here, despite
/// sharing the exact same subtree descent (this module's own doc comment)
/// — collapsing them into one `Run { paragraph_index, run_index, run_edit:
/// RunEdit }` variant was considered and rejected: `EditKind`'s job is to
/// mirror `edit.rs`'s own orchestrator functions one-to-one, and
/// [`RunEdit`](super::edits_text::RunEdit) already exists one level down as the leaf-level distinction
/// `emit_run` itself needs — folding it up here too would just rename
/// the same distinction twice.
// NOT `Copy`, for the same reason [`FillWrite`] is not: one of its
// variants now carries a gradient's stops. Every construction site moves
// it straight into `emit_edited_part`.
#[derive(Debug, Clone)]
pub enum EditKind {
    /// Edit one run's own `a:rPr` — `paragraph_index`/`run_index` identify
    /// it within the target shape (unchanged meaning from every version of
    /// this module before this slice); `color_edit` says whether/how this
    /// touched `RunProps::color` (see [`ColorEdit`]'s own doc comment);
    /// `hlink_edit` is [`HlinkEdit`]'s own identical-purpose signal for
    /// `RunProps::hlink_click`.
    RunStyle {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// The target run's index within that paragraph.
        run_index: u32,
        /// Whether/how this edit touched `RunProps::color`.
        color_edit: ColorEdit,
        /// Whether/how this edit touched `RunProps::hlink_click`.
        hlink_edit: HlinkEdit,
        /// Whether/how this edit touched `RunProps::highlight`.
        highlight_edit: ChildEdit,
        /// Whether/how this edit touched `RunProps::latin`.
        latin_edit: ChildEdit,
    },
    /// Edit one run's own `a:t` text content — same `paragraph_index`/
    /// `run_index` identity shape as `RunStyle`; `text_edit` says whether
    /// `a:t` already existed on this run before the edit (see
    /// [`TextEdit`]'s own doc comment).
    RunText {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// The target run's index within that paragraph.
        run_index: u32,
        /// Whether `a:t` already existed on this run before this edit.
        text_edit: TextEdit,
    },
    /// Edit one shape's own `p:spPr/a:xfrm` — `xfrm_edit` says whether/how
    /// this touched `a:off`/`a:ext`, and whether `a:xfrm` itself was
    /// pre-existing or freshly inserted (see [`XfrmEdit`]'s own doc
    /// comment).
    ShapeTransform {
        /// The `a:xfrm`-level edit signal.
        xfrm_edit: XfrmEdit,
    },
    /// Edit one shape's own `p:spPr`'s direct fill-choice slot — `write`
    /// is the new value (see [`FillWrite`]'s own doc comment). Unlike
    /// [`EditKind::ShapeTransform`]'s own `xfrm_edit`, there is no
    /// "pre-existing vs. freshly inserted" signal carried here at all:
    /// [`crate::emit::emit_sp_pr_fill`](super::fill::emit_sp_pr_fill) (this variant's own handler)
    /// re-derives that fact itself, on the spot, via
    /// [`crate::lift::scan_sp_pr_fill_and_ln`] — see that function's own
    /// doc comment for why `p:spPr`'s own fill/line state is a JIT scan
    /// here, never a field threaded down through this enum the way
    /// `a:xfrm`'s own state is.
    ShapeFill {
        /// The new fill value.
        write: FillWrite,
    },
    /// Write one shape's `a:prstGeom/a:avLst` adjustment guides — the
    /// yellow handle. Guides this edit does not name keep whatever the
    /// document had.
    ShapeAdjust {
        /// The guides to write, by ECMA name.
        edit: AdjustWrite,
    },
    /// Replace one shape's own `p:spPr` geometry child — "Change Shape".
    /// `preset` is an `a:prstGeom@prst` name, already validated by the
    /// caller against the set this engine can draw.
    ShapeGeometry {
        /// The new preset's ECMA name.
        preset: String,
    },
    /// Edit one shape's own `p:spPr/a:ln` — `write` carries whichever of
    /// `@w`/the nested color this edit sets; `w_touched` says whether
    /// `@w` itself was touched by this call. Same "no threaded pre-
    /// existing-state signal" posture as [`EditKind::ShapeFill`]'s own
    /// doc comment states — [`crate::emit::emit_sp_pr_ln`](super::line::emit_sp_pr_ln) re-derives
    /// `a:ln`'s own current state itself via
    /// [`crate::lift::scan_sp_pr_fill_and_ln`].
    ShapeLine {
        /// The new `a:ln` value.
        write: LnWrite,
        /// Whether this edit touched `a:ln`'s own `@w` attribute.
        w_touched: bool,
    },
    /// Edit one shape's own `p:spPr`'s `EG_EffectProperties` slot —
    /// `Some(write)` replaces it wholesale with a fresh `a:effectLst`
    /// wrapping exactly one `a:outerShdw`; `None` removes any existing
    /// `a:effectLst` entirely (this primitive never WRITES an empty marker
    /// the way [`EditKind::ShapeFill`]'s own `FillWrite::NoFill` does —
    /// there is no ECMA `EG_EffectProperties` choice meaning "explicitly no
    /// effects", so "no shadow" is the slot's own ABSENCE, not a value —
    /// see [`crate::edit::ShapeShadowEdit`]'s own doc comment). Same
    /// "no threaded pre-existing-state signal" posture as
    /// [`EditKind::ShapeFill`]/[`EditKind::ShapeLine`]'s own doc comments
    /// state — [`crate::emit::emit_sp_pr_effect`](super::effect::emit_sp_pr_effect) re-derives `a:effectLst`'s
    /// own current state itself via [`crate::lift::scan_sp_pr_effect`].
    ShapeEffects {
        /// What to do with `a:outerShdw`.
        shadow: ShadowEdit,
        /// What to do with `a:softEdge`.
        soft_edge: SoftEdgeEdit,
    },
    /// Edit one paragraph's own `a:pPr@algn` — `paragraph_index` identifies
    /// it within the target shape's `p:txBody`; `align` is the new target
    /// value (`None` removes `@algn` entirely, reverting to inherited/
    /// default alignment). Unlike every other variant above, this one
    /// carries no extra "was there a prior value" signal at all:
    /// `emit_paragraph_align` re-derives "existing `a:pPr` to rebuild"
    /// vs. "none at all, fresh-insert-or-no-op" directly from
    /// [`crate::tree::Paragraph::props`] itself (`Some`/`None`) — unlike
    /// `a:rPr`'s `sz`/`b`/`i`/`u` (several independent attributes, only
    /// some of which any one call might touch —
    /// `build_run_props_start_tag`'s own doc comment) there is exactly
    /// ONE attribute in play here, so there is no "which of several
    /// fields did THIS call touch" ambiguity a model mutation would
    /// otherwise be needed to resolve — see
    /// [`crate::edit::set_paragraph_alignment_and_reserialize`]'s own doc
    /// comment for the full reasoning.
    ParagraphProps {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// Which `a:pPr` attributes to write, and to what.
        edit: ParaPropsEdit,
    },
    /// One shape's `a:bodyPr` scalar attributes — how its text sits in its
    /// box, rather than what the text says.
    BodyProps {
        /// Which `a:bodyPr` attributes to write, and to what.
        edit: BodyPropsEdit,
    },
}

/// What happened to one optional `a:rPr` CHILD element.
///
/// The same three states [`ColorEdit`] carries for `a:solidFill`,
/// generalized so `a:highlight` and `a:latin` do not each need their own
/// copy of it. `Replaced` carries the original's own ordinal so the
/// rewritten element keeps its position among its siblings; `Inserted`
/// has none, and `emit_run_props` places it by ECMA child order.
/// `Removed` is the fourth: there was one, and the edit took it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildEdit {
    /// Not touched by this edit — pass whatever is there through verbatim.
    Untouched,
    /// There was one, and this edit removed it: nothing is emitted in its
    /// place. Distinct from `Untouched` because the typed slot is empty in
    /// both, and only this one may make `emit_run_props` leave its
    /// verbatim path -- which would otherwise copy the removed child
    /// straight back out of the original bytes.
    Removed,
    /// Freshly added; there was no such child before.
    Inserted,
    /// Rewritten in place, at this ordinal among typed siblings.
    Replaced {
        /// The original child's own ordinal.
        ordinal: u32,
    },
}
