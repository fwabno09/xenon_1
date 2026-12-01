//! SPEC-07 App. L C.2 `apply_transaction(txn_json) -> result_json` /
//! SPEC-01 DM-REQ-17: the JSON **transaction grammar** for
//! [`crate::engine::Engine::apply_transaction`].
//!
//! This module is the parser and the validator. It performs no mutation at
//! all: it turns `{"ops":[...]}` into a `Vec<`[`TxnOp`]`>` that
//! `Engine::apply_transaction` then dispatches to the three recording
//! mutation methods that already existed before this run
//! ([`crate::engine::Engine::set_run_text`],
//! [`crate::engine::Engine::set_shape_transform`],
//! [`crate::engine::Engine::reset_mutations`]). Nothing here widens what
//! this engine can *do* to a document; it makes the existing capability
//! addressable as one string across every binding, which is the whole
//! point of DM-REQ-17's "mutation crosses every boundary as one
//! `apply_transaction(txn_json)` call".
//!
//! **The op set is twenty-three: DM-REQ-17's frozen three plus twenty
//! added under its own growth rule.** The frozen three are `set_run_text`,
//! `set_shape_transform`, `reset_all` (DM-REQ-17 verbatim; App. A's
//! glossary row "Whitelist (mutation)" lists the same three; App. E's
//! `transaction.schema.json` has exactly those three `oneOf` arms). This
//! build adds `add_shape`, `delete_shape`, `set_run_style`,
//! `set_paragraph_align`, `set_shape_fill`, `reorder_shape_z`,
//! `duplicate_shape`, `set_shape_line`, `insert_paragraph`,
//! `delete_paragraph`, `insert_run`, `delete_run`, `set_run_hyperlink`,
//! `set_paragraph_bullet`, `set_shape_shadow`, `group_shapes`,
//! `ungroup_shapes`, `set_slide_background`, `add_title` and `add_slide`.
//!
//! That addition is the spec's own sanctioned path, not a break of the
//! freeze: DM-REQ-17 continues "The op set grows additively with the API
//! minor version and must extend the ChangeSet mapping and the SPEC-09
//! supervision view together." [`OP_SET_VERSION`] carries the version and
//! records how each of those three obligations was discharged — read it
//! before adding a sixth.
//!
//! What is still narrow is everything underneath: twenty-three of the 36
//! write primitives `xenon_model::edit` ships are reachable from `Engine`
//! through this grammar. `add_slide` is the one op that changes the
//! package's part set, and wiring it needed two things the earlier
//! additions did not: `dirty_parts` had to learn to count ADDED parts (it
//! used to read touches only, and would have omitted the new slide
//! itself), and the result had to report a slide index as well as an id,
//! because every op that addresses a slide does so by index. What remains
//! unreachable has no write primitive at all: there is no slide delete,
//! reorder or duplicate, and no gradient or picture fill.
//!
//! **On the "recognized but not implemented" vs. "unrecognized" split**
//! that [`crate::model_view::not_yet_implemented_error`] makes for query
//! kinds: at the *op* level that split has no second arm here, because
//! every op in the set dispatches — writing a `not_yet_implemented_op` arm
//! today would be an unreachable branch, the same dead code
//! [`crate::model_view::extract_top_level_integer`]'s own doc comment
//! records having deleted once it was proven unreachable. The split *does*
//! have a real member one level down, in the `target` grammar (which has
//! three forms now: a bare shape ObjectId, `"<hex>:p<N>"` for a
//! paragraph, and `"<hex>:p<N>:r<M>"` for a run), and
//! [`bare_object_id_target_error`] is it: App. L C.2's op table calls
//! `set_run_text`'s target a "run ObjectId", while SPEC-07 §"Interfaces"'s
//! own worked example writes it as `"<hex-id>:p0:r0"`. This slice
//! implements the composite form and reports the bare-`ObjectId` form as a
//! recognized-but-unresolvable target with its own distinct message, for
//! the reason spelled out on that function.
//!
//! **Error split** (SPEC-07 §Security "every argument validated
//! pre-dispatch (`E_INVALID_ARG`)" vs. DM-REQ-17 "any failure returns
//! `E_MUTATION_REJECTED` with per-op errors and *nothing applied*"):
//!
//! * JSON shape problems — not an object, no `"ops"`, `"ops"` not an
//!   array, an op entry that is not a one-key object, an op name outside
//!   the supported set, a field of the wrong JSON type, a target that is
//!   not spelled like a target — are `E_INVALID_ARG` ([`invalid_arg`]).
//! * Violations of DM-REQ-17's own *value* rules — text over 100k chars,
//!   an extent outside `0 < c <= 2^40`, `reset_all` sharing a transaction,
//!   a target that parses but resolves to no shape in the document — are
//!   `E_MUTATION_REJECTED` ([`rejected`]), catalog code 8.
//!
//! Unknown *fields* inside a recognized op are ignored, per API-REQ-28's
//! forward-compatibility rule, exactly as every other options envelope in
//! this crate treats them; unknown *op names* are not, because the op name
//! is what selects the mutation and silently skipping one would leave a
//! caller believing an edit happened.
//!
//! No `serde_json`: none exists in this workspace and admitting one is a
//! scored dependency-intake change request, not something a feature slice
//! does on the side ([`crate::json`]'s own doc comment carries the full
//! reasoning). The scanner is that shared module's, extended this run with
//! [`crate::json::array_elements`]/[`crate::json::object_fields`] rather
//! than copied.

use xenon_model::edit::{
    NewShapeKind, NewShapeSpec, ParagraphBulletEdit, RunStyleEdit, ShapeFillEdit, ShapeLineEdit,
    ShapeShadowEdit, ShapeTransformEdit, SlideBackgroundEdit, ZOrderMove,
};
use xenon_model::tree::AlignKind;
// The two closed vocabularies `RunAttrOp`'s own parse step maps its
// caller-facing spellings onto.
use xenon_model::tree::{CapsKind, StrikeKind};
// The `a:pPr` attribute edit `ParaAttrOp`'s own parse step fills in.
use xenon_model::edit::{BodyPropsEdit, ImageFormat, ParaPropsEdit, ShapeGradientEdit};
// `a:ln`'s own style vocabularies -- write-only, so they come from the
// edit surface rather than from `tree` (see `crate::tree::LnProps`).
use xenon_model::edit::SLIDE_SIZE_PRESETS;
use xenon_model::edit::{AdjustWrite, IdentityWrite};
use xenon_model::edit::{
    AlphaTarget, TransitionEffect, TransitionSide, TransitionSpeed, TransitionWrite,
};
use xenon_model::edit::{
    DashKind, LineCapKind, LineEndKind, LineEndSize, LineEndWrite, LineJoinKind,
};
// The two `a:bodyPr` vocabularies `BodyAttrOp`'s own parse step maps onto.
use xenon_model::tree::{AnchorKind, AutofitKind, PctOrPts, UnderlineKind, VertKind, WrapKind};

use crate::error::{json_string, XnCode, XnError};
use crate::json::{array_elements, decode_base64, object_fields, parse_string};

/// The op set this build accepts: DM-REQ-17's original three in the spec's
/// own listing order, then the two this workspace added. Used both to build
/// the `supported_ops` error detail and to reject an op name outside it.
///
/// See [`OP_SET_VERSION`] for what adding to this list obligated.
/// Which `a:rPr` attribute a [`TxnOp::SetRunAttr`] writes.
///
/// Each arm is one op name in `supported_ops`. The value shapes differ --
/// two closed vocabularies and two signed magnitudes -- which is why the
/// parse step branches on this rather than sharing one field parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunAttrOp {
    /// `set_run_strike{target, strike:"none"|"single"|"double"}`.
    Strike,
    /// `set_run_caps{target, caps:"none"|"small"|"all"}`.
    Caps,
    /// `set_run_spacing{target, spacing_centipt}` — letter spacing;
    /// negative tightens.
    Spacing,
    /// `set_run_baseline{target, baseline_pct1000}` — positive raises
    /// (superscript), negative lowers (subscript), `0` sits on the
    /// baseline.
    Baseline,
    /// `set_run_font{target, typeface}` — the run's latin typeface,
    /// written verbatim. These last two write `a:rPr` CHILDREN rather
    /// than attributes, but they ride the same orchestrator and the same
    /// run target, so they belong to the same family here.
    Font,
    /// `set_run_highlight{target, color_rgb}` — the highlight behind the
    /// text, as `"RRGGBB"`, or `null` to take the run's highlight off.
    Highlight,
    /// `set_run_underline{target, underline}` — the underline STYLE, the
    /// whole [`UnderlineKind`] vocabulary.
    ///
    /// **Why this exists next to `set_run_style`'s own boolean.** That op
    /// takes `underline: true|false` and writes `sng`/`none`, which is
    /// what most callers want and all they can say. The other fifteen
    /// values — a double underline above all — were unreachable through
    /// any op, although the model has carried all eighteen since the
    /// `a:rPr` lift and the renderer draws them. This op is the rest of
    /// that vocabulary, not a replacement for the boolean.
    Underline,
    /// `set_run_language{target, lang}` — the language the run's text is
    /// written in, as an IETF tag.
    ///
    /// **Nothing in this engine renders differently because of it**, and
    /// it is still worth having: `@lang` is what a consumer's
    /// spell-checker, hyphenator and screen reader read. PowerPoint
    /// writes it on every run it makes; a deck assembled by a tool that
    /// omits it gets spell-checked against whatever language the
    /// reader's copy happens to default to.
    Language,
}

impl RunAttrOp {
    /// This op's name in the transaction grammar and in `supported_ops`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            RunAttrOp::Strike => "set_run_strike",
            RunAttrOp::Caps => "set_run_caps",
            RunAttrOp::Spacing => "set_run_spacing",
            RunAttrOp::Baseline => "set_run_baseline",
            RunAttrOp::Font => "set_run_font",
            RunAttrOp::Highlight => "set_run_highlight",
            RunAttrOp::Underline => "set_run_underline",
            RunAttrOp::Language => "set_run_language",
        }
    }
}

/// Which of `a:ln`'s own style properties a [`TxnOp::SetLineAttr`]
/// writes.
///
/// **One family, four ops, one engine method** — the same shape
/// [`RunAttrOp`]/[`ParaAttrOp`]/[`BodyAttrOp`] already take. All four
/// fill in one field of a `ShapeLineEdit` and go through
/// `set_shape_line`, which is also what `set_shape_line` itself (colour
/// and width) uses; the op name travels along so a refusal names the op
/// the caller actually wrote.
///
/// **All four are drawn.** `xenon-raster` has carried `DashPattern`,
/// `LineCap`, `LineJoin` and `LineEndArrows` since before any of these
/// ops existed, and `xenon_core::theme` resolves each off `a:ln` — so
/// unlike several recent additions, these are not written-but-invisible.
/// The one caveat is arrowheads: this engine paints them on CONNECTORS
/// (`p:cxnSp`) only, and only for `triangle`/`arrow`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineAttrOp {
    /// `set_shape_line_dash{target, dash}` — `a:prstDash@val`.
    Dash,
    /// `set_shape_line_cap{target, cap}` — `a:ln@cap`.
    Cap,
    /// `set_shape_line_join{target, join}` — the join choice child.
    Join,
    /// `set_shape_line_arrows{target, head?, tail?, …}` — `a:headEnd`
    /// and `a:tailEnd`. Both optional individually, at least one
    /// required: a line's two ends are one concept, and a caller adding
    /// an arrow to one end should not have to restate the other.
    Arrows,
}

impl LineAttrOp {
    /// This op's name in the transaction grammar and in `supported_ops`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            LineAttrOp::Dash => "set_shape_line_dash",
            LineAttrOp::Cap => "set_shape_line_cap",
            LineAttrOp::Join => "set_shape_line_join",
            LineAttrOp::Arrows => "set_shape_line_arrows",
        }
    }
}

/// Which `a:pPr` attribute a [`TxnOp::SetParaAttr`] writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParaAttrOp {
    /// `set_paragraph_level{target, level}` — outline depth, 0-8.
    Level,
    /// `set_paragraph_indent{target, margin_l_emu?, indent_emu?}` — the
    /// left margin and the first line's offset from it. Both optional
    /// individually, but at least one required: they are one concept
    /// (a hanging indent is the pair), which is why they share an op.
    Indent,
    /// `set_paragraph_direction{target, rtl}` — right-to-left.
    Direction,
    /// `set_paragraph_line_spacing{target, percent?|points?}` — how much
    /// room one line takes.
    LineSpacing,
    /// `set_paragraph_space_before{target, percent?|points?}`.
    SpaceBefore,
    /// `set_paragraph_space_after{target, percent?|points?}`.
    SpaceAfter,
    /// `set_paragraph_bullet_size{target, percent?|points?}` — how big
    /// the bullet glyph is drawn, relative to the text or absolutely.
    BulletSize,
    /// `set_paragraph_bullet_color{target, color_rgb}` — the bullet's
    /// own colour, independent of the text's.
    BulletColor,
    /// `set_paragraph_bullet_font{target, typeface}` — the face the
    /// bullet glyph is taken from, independent of the text's.
    ///
    /// These three are one dialog in every competitor (PowerPoint's
    /// "Bullets and Numbering", Slides' bullet submenu) and three ops
    /// here, for the same reason the spacing children are three: each is
    /// a separate `a:pPr` child with its own slot, and a caller changing
    /// the colour should not have to restate the size.
    BulletFont,
}

impl ParaAttrOp {
    /// This op's name in the transaction grammar and in `supported_ops`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            ParaAttrOp::Level => "set_paragraph_level",
            ParaAttrOp::Indent => "set_paragraph_indent",
            ParaAttrOp::Direction => "set_paragraph_direction",
            ParaAttrOp::LineSpacing => "set_paragraph_line_spacing",
            ParaAttrOp::SpaceBefore => "set_paragraph_space_before",
            ParaAttrOp::SpaceAfter => "set_paragraph_space_after",
            ParaAttrOp::BulletSize => "set_paragraph_bullet_size",
            ParaAttrOp::BulletColor => "set_paragraph_bullet_color",
            ParaAttrOp::BulletFont => "set_paragraph_bullet_font",
        }
    }
}

/// Which `a:bodyPr` attributes a [`TxnOp::SetBodyAttr`] writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BodyAttrOp {
    /// `set_shape_text_anchor{target, anchor:"top"|"middle"|"bottom"}` —
    /// where the text block sits vertically in the box.
    Anchor,
    /// `set_shape_text_wrap{target, wrap}` — a boolean, because the
    /// underlying `ST_TextWrappingType` has exactly two values and
    /// "wrap: true/false" is what the choice actually is.
    Wrap,
    /// `set_shape_text_inset{target, left_emu?, top_emu?, right_emu?,
    /// bottom_emu?}` — the padding between the box and its text. All four
    /// optional individually, at least one required: they are one concept
    /// and a caller usually sets some but not all.
    Inset,
    /// `set_shape_text_vertical{target, vert}` — which way the text runs.
    Vertical,
    /// `set_shape_autofit{target, autofit}` — what happens when the text
    /// does not fit.
    Autofit,
    /// `set_shape_text_columns{target, count?, gap_emu?}` — how many
    /// columns the text flows down, and the gap between them. Both
    /// optional individually, at least one required: they are one
    /// concept, and a caller widening the gutter of a box that is
    /// already two-column should not have to say "two" again.
    Columns,
    /// `set_shape_text_anchor_center{target, center}` — whether the text
    /// block is centred HORIZONTALLY as a block inside the box.
    ///
    /// **Three different things are called "centring" here, and this is
    /// the third.** `set_paragraph_align center` centres each line
    /// within the text block; `set_shape_text_anchor middle` centres the
    /// block vertically; this centres the block itself horizontally,
    /// which matters when the longest line is narrower than the box.
    AnchorCenter,
}

impl BodyAttrOp {
    /// This op's name in the transaction grammar and in `supported_ops`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            BodyAttrOp::Anchor => "set_shape_text_anchor",
            BodyAttrOp::Wrap => "set_shape_text_wrap",
            BodyAttrOp::Inset => "set_shape_text_inset",
            BodyAttrOp::Vertical => "set_shape_text_vertical",
            BodyAttrOp::Autofit => "set_shape_autofit",
            BodyAttrOp::Columns => "set_shape_text_columns",
            BodyAttrOp::AnchorCenter => "set_shape_text_anchor_center",
        }
    }
}

pub(crate) const SUPPORTED_OPS: &[&str] = &[
    "set_run_text",
    "set_shape_transform",
    "reset_all",
    "add_shape",
    "delete_shape",
    "set_run_style",
    "set_paragraph_align",
    "set_shape_fill",
    "reorder_shape_z",
    "duplicate_shape",
    "set_shape_line",
    "insert_paragraph",
    "delete_paragraph",
    "insert_run",
    "delete_run",
    "set_run_hyperlink",
    "set_paragraph_bullet",
    "set_shape_shadow",
    "group_shapes",
    "ungroup_shapes",
    "set_slide_background",
    "add_title",
    "add_slide",
    // The four `a:rPr` attribute ops -- see `RunAttrOp`.
    "set_run_strike",
    "set_run_caps",
    "set_run_spacing",
    "set_run_baseline",
    // The three `a:pPr` attribute ops -- see `ParaAttrOp`.
    "set_paragraph_level",
    "set_paragraph_indent",
    "set_paragraph_direction",
    // The three `a:bodyPr` ops -- see `BodyAttrOp`.
    "set_shape_text_anchor",
    "set_shape_text_wrap",
    "set_shape_text_inset",
    // The two `a:rPr` CHILD ops -- see `RunAttrOp`.
    "set_run_font",
    "set_run_highlight",
    // Slide lifecycle. `add_slide` has been here since the op set grew to
    // twenty-three; these three complete it.
    "delete_slide",
    "reorder_slide",
    "duplicate_slide",
    // The fill choices beyond solid/none.
    "set_shape_gradient",
    "set_shape_picture_fill",
    // Paragraph spacing -- the three `a:pPr` spacing children.
    "set_paragraph_line_spacing",
    "set_paragraph_space_before",
    "set_paragraph_space_after",
    // The rest of `a:bodyPr`.
    "set_shape_text_vertical",
    "set_shape_autofit",
    // Competitor parity: text styling every other editor offers and this
    // engine's model already carried, with no op reaching it.
    "set_run_underline",
    "set_paragraph_bullet_size",
    "set_paragraph_bullet_color",
    "set_paragraph_bullet_font",
    "set_shape_text_columns",
    "set_shape_text_anchor_center",
    // `a:ln`'s own style properties -- all four already drawn by this
    // engine's renderer, none of them reachable until now.
    "set_shape_line_dash",
    "set_shape_line_cap",
    "set_shape_line_join",
    "set_shape_line_arrows",
    "set_run_language",
    // "Change Shape".
    "set_shape_geometry",
    // The yellow handle, and the two things every editor's Selection
    // Pane and Alt Text pane write.
    "set_shape_adjust",
    "set_shape_name",
    "set_shape_alt_text",
    // An effect this engine has always PAINTED and nothing could write.
    "set_shape_soft_edge",
    // The deck and its slides, rather than what is on them.
    "set_slide_size",
    "set_theme",
    "set_slide_hidden",
    "set_slide_name",
    // The Selection Pane's eye, and the Transparency slider every
    // editor's Format Shape pane has for a fill and an outline.
    "set_shape_hidden",
    "set_shape_fill_alpha",
    "set_shape_line_alpha",
    // The Transitions tab: how a slide enters, and when it moves on.
    "set_slide_transition",
    "set_slide_advance",
    // The notes pane, and the Arrange menu's Align and Distribute.
    "set_slide_notes",
    "align_shapes",
    "distribute_shapes",
    // What formatting PART of a run is made of: split it, then style a half.
    "split_run",
    // 0.24: the crop tool -- which part of a picture's image its frame shows.
    "set_picture_crop",
    // 0.25: step back to the document before the last transaction, and
    // forward again. Each is the sole op in its transaction.
    "undo",
    "redo",
    // 0.26: a picture from a file, onto a slide.
    "add_picture",
];

/// Which `p:cNvPr` attributes a [`TxnOp::SetShapeIdentity`] writes.
///
/// Two ops over one `IdentityWrite`, the same one-variant-many-names
/// shape the attribute families use -- and two rather than one because
/// they are two different panes in every editor that has them. A
/// shape's NAME is a label for the person arranging the slide; its ALT
/// TEXT is what a screen reader says to someone who cannot see it.
/// Folding them into one op would invite setting one and clobbering the
/// other, which is exactly what `build_cnvpr_identity_start_tag`'s own
/// guard exists to prevent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IdentityOp {
    /// `set_shape_name{target, name}` — `p:cNvPr@name`.
    Name,
    /// `set_shape_alt_text{target, description?, title?}` —
    /// `p:cNvPr@descr` and `@title`. Both optional individually, at
    /// least one required.
    AltText,
    /// `set_shape_hidden{target, hidden}` — `p:cNvPr@hidden`, the
    /// Selection Pane's eye. A third pane-shaped op on the same element,
    /// and a third op rather than a field on either of the others for
    /// the reason this enum gives.
    Hidden,
}

impl IdentityOp {
    /// This op's name in the transaction grammar and in `supported_ops`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            IdentityOp::Name => "set_shape_name",
            IdentityOp::AltText => "set_shape_alt_text",
            IdentityOp::Hidden => "set_shape_hidden",
        }
    }
}

/// The two transparency ops' names, one per [`AlphaTarget`]. A free
/// function rather than a method because `AlphaTarget` is
/// `xenon-model`'s.
pub(crate) fn alpha_op_name(which: AlphaTarget) -> &'static str {
    match which {
        AlphaTarget::Fill => "set_shape_fill_alpha",
        AlphaTarget::Line => "set_shape_line_alpha",
    }
}

/// Which half of a slide's `p:transition` a [`TxnOp::SetSlideTransition`]
/// writes.
///
/// Two ops over one `TransitionWrite` because every editor's Transitions
/// tab has two groups -- the effect, and "Advance slide" -- and a caller
/// changing one should not have to restate the other. Each op leaves the
/// other's fields `None`, which the write primitive carries across.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransitionOp {
    /// `set_slide_transition{slide, effect, direction?, through_black?,
    /// speed?}`.
    Effect,
    /// `set_slide_advance{slide, on_click?, after_ms?}` — at least one.
    Advance,
}

impl TransitionOp {
    /// This op's name in the transaction grammar and in `supported_ops`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            TransitionOp::Effect => "set_slide_transition",
            TransitionOp::Advance => "set_slide_advance",
        }
    }
}

/// `set_slide_transition`'s effects: the five base effects
/// `xenon_anim` reads back, plus `none`. See
/// `xenon_model::edit::TransitionEffect` for why the list stops there.
pub(crate) const SUPPORTED_TRANSITIONS: &[&str] = &["none", "cut", "fade", "push", "wipe", "split"];

/// The way a push or a wipe travels. `left` brings the new slide in
/// from the right edge, moving left -- ECMA names the direction of
/// travel, not the edge it starts from.
pub(crate) const SUPPORTED_TRANSITION_SIDES: &[(&str, TransitionSide)] = &[
    ("left", TransitionSide::Left),
    ("up", TransitionSide::Up),
    ("right", TransitionSide::Right),
    ("down", TransitionSide::Down),
];

/// A split's four variants, as `(vertical, inward)`.
pub(crate) const SUPPORTED_SPLITS: &[(&str, (bool, bool))] = &[
    ("horizontal_out", (false, false)),
    ("horizontal_in", (false, true)),
    ("vertical_out", (true, false)),
    ("vertical_in", (true, true)),
];

/// The six edges and centre lines `align_shapes` lines shapes up on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AlignEdge {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

/// `align_shapes`'s accepted values.
pub(crate) const SUPPORTED_ALIGN_EDGES: &[(&str, AlignEdge)] = &[
    ("left", AlignEdge::Left),
    ("center", AlignEdge::Center),
    ("right", AlignEdge::Right),
    ("top", AlignEdge::Top),
    ("middle", AlignEdge::Middle),
    ("bottom", AlignEdge::Bottom),
];

/// What one [`TxnOp::ArrangeShapes`] does to its targets.
///
/// The two measure a rotated shape differently, because PowerPoint does
/// (checked by running its own commands on the same deck): ALIGN by the
/// box around what is drawn, so a 45-degree square lines up by the corner
/// you see; DISTRIBUTE by each shape's own unrotated box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArrangeOp {
    /// `align_shapes`: move every target so the named edge or centre line
    /// meets the same edge of the targets' combined box (or the slide's).
    Align(AlignEdge),
    /// `distribute_shapes`: space the targets so the gaps between them are
    /// equal. Relative to the shapes, the two outermost stay where they
    /// are; relative to the slide, the gaps to both slide edges count too
    /// (PowerPoint's own two behaviours, measured).
    Distribute {
        /// Top to bottom rather than left to right.
        vertical: bool,
    },
}

impl ArrangeOp {
    /// This op's name in the transaction grammar and in `supported_ops`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            ArrangeOp::Align(_) => "align_shapes",
            ArrangeOp::Distribute { .. } => "distribute_shapes",
        }
    }
}

/// `p:transition@spd`'s three steps.
pub(crate) const SUPPORTED_TRANSITION_SPEEDS: &[(&str, TransitionSpeed)] = &[
    ("slow", TransitionSpeed::Slow),
    ("medium", TransitionSpeed::Medium),
    ("fast", TransitionSpeed::Fast),
];

/// `set_shape_geometry`'s accepted presets.
///
/// **Narrower than ECMA's own `ST_ShapeType`, deliberately, and this is
/// the reason.** That enumeration has well over a hundred members; this
/// list is the subset `xenon_core::shape_kind` can actually DRAW. Every
/// value here therefore both writes correctly and shows correctly,
/// which is a property none of the other vocabularies in this module
/// can claim -- an unrecognized preset falls through that module's own
/// `_ => PathKind::Rect` arm, so accepting the full enumeration would
/// mean cheerfully turning a rectangle into a "cloud" that still draws
/// as a rectangle, and reporting success.
///
/// Widening this is a data change, not a design change: add the preset
/// to `shape_kind`'s own match, then add its name here. The two lists
/// are kept in step by `the_geometry_vocabulary_is_what_the_renderer_
/// draws` in this module's own tests.
pub(crate) const SUPPORTED_GEOMETRIES: &[&str] = &[
    "rect",
    "roundRect",
    "snip1Rect",
    "snip2SameRect",
    "ellipse",
    "triangle",
    "rtTriangle",
    "diamond",
    "dodecagon",
    "smileyFace",
    "leftArrow",
    "rightArrow",
    "flowChartProcess",
    "flowChartDecision",
    "flowChartInputOutput",
    "flowChartConnector",
    "flowChartOr",
    "flowChartSummingJunction",
    "flowChartExtract",
    "flowChartSort",
    "flowChartCollate",
    "flowChartMerge",
    "flowChartOfflineStorage",
    "flowChartOffpageConnector",
    "flowChartManualInput",
    "flowChartManualOperation",
    "flowChartPreparation",
    "flowChartPunchedCard",
    "flowChartMagneticDisk",
    "curvedConnector2",
    "curvedConnector3",
    "curvedConnector4",
    "curvedConnector5",
];

/// `set_shape_line_dash`'s accepted values, paired with the [`DashKind`]
/// each names -- ECMA's own eleven `ST_PresetLineDashVal` presets under
/// their own spellings, plus a friendlier alias for the two whose ECMA
/// name reads as an abbreviation. Paired, rather than two lists, so what
/// a refusal prints and what the parser accepts cannot drift apart.
pub(crate) const SUPPORTED_DASHES: &[(&str, DashKind)] = &[
    ("solid", DashKind::Solid),
    ("dot", DashKind::Dot),
    ("dash", DashKind::Dash),
    ("long_dash", DashKind::LgDash),
    ("lgDash", DashKind::LgDash),
    ("dash_dot", DashKind::DashDot),
    ("dashDot", DashKind::DashDot),
    ("long_dash_dot", DashKind::LgDashDot),
    ("lgDashDot", DashKind::LgDashDot),
    ("long_dash_dot_dot", DashKind::LgDashDotDot),
    ("lgDashDotDot", DashKind::LgDashDotDot),
    ("sysDash", DashKind::SysDash),
    ("sysDot", DashKind::SysDot),
    ("sysDashDot", DashKind::SysDashDot),
    ("sysDashDotDot", DashKind::SysDashDotDot),
];

/// `set_shape_line_arrows`' accepted marker types
/// (ECMA `ST_LineEndType`).
pub(crate) const SUPPORTED_ARROWS: &[(&str, LineEndKind)] = &[
    ("none", LineEndKind::None),
    ("triangle", LineEndKind::Triangle),
    ("arrow", LineEndKind::Arrow),
    ("stealth", LineEndKind::Stealth),
    ("diamond", LineEndKind::Diamond),
    ("oval", LineEndKind::Oval),
];

/// `set_run_underline`'s accepted values, paired with the
/// [`UnderlineKind`] each names, so the list a refusal prints and the
/// list the parser accepts cannot drift apart.
///
/// Every one of ECMA's eighteen `ST_TextUnderlineType` values is here
/// under its own spelling; the common few also answer to a friendlier
/// one (`"single"` for `sng`, `"double"` for `dbl`). The underscored
/// aliases follow `set_paragraph_align`'s own `justify_low`
/// convention rather than ECMA's camelCase.
pub(crate) const SUPPORTED_UNDERLINES: &[(&str, UnderlineKind)] = &[
    ("none", UnderlineKind::None),
    ("single", UnderlineKind::Single),
    ("sng", UnderlineKind::Single),
    ("double", UnderlineKind::Double),
    ("dbl", UnderlineKind::Double),
    ("heavy", UnderlineKind::Heavy),
    ("words", UnderlineKind::Words),
    ("dotted", UnderlineKind::Dotted),
    ("dotted_heavy", UnderlineKind::DottedHeavy),
    ("dash", UnderlineKind::Dash),
    ("dash_heavy", UnderlineKind::DashHeavy),
    ("dash_long", UnderlineKind::DashLong),
    ("dash_long_heavy", UnderlineKind::DashLongHeavy),
    ("dot_dash", UnderlineKind::DotDash),
    ("dot_dash_heavy", UnderlineKind::DotDashHeavy),
    ("dot_dot_dash", UnderlineKind::DotDotDash),
    ("dot_dot_dash_heavy", UnderlineKind::DotDotDashHeavy),
    ("wavy", UnderlineKind::Wavy),
    ("wavy_heavy", UnderlineKind::WavyHeavy),
    ("wavy_double", UnderlineKind::WavyDouble),
];

/// **The version of the op set above, and the reason this constant exists
/// at all.**
///
/// DM-REQ-17 froze three ops and then said exactly how the freeze is meant
/// to thaw: *"The op set grows additively with the API minor version and
/// must extend the ChangeSet mapping and the SPEC-09 supervision view
/// together."* Adding `add_shape`/`delete_shape` is that sanctioned growth,
/// not a violation of the freeze — but the sentence attaches three
/// obligations to it, and all three are discharged rather than assumed:
///
/// 1. **Additive.** Nothing was removed or re-spelled. A caller written
///    against the three-op set sends byte-identical transactions and gets
///    byte-identical results; `result_version` stays `"0.1"` because the
///    result's *shape* (`{result_version, applied, dirty_parts}`) did not
///    change. The one addition to that shape is a `created` field, and it
///    appears **only** on an `add_shape` entry — an op the old caller never
///    sends, so the old caller never sees it. Pinned by this module's own
///    `the_original_three_ops_parse_exactly_as_before`.
/// 2. **The ChangeSet mapping was extended with it.** `xenon_model::edit`
///    gained `add_shape_and_reserialize_recording` and
///    `delete_shape_and_reserialize_recording`, and
///    `xenon_core::engine::Engine` reaches the two new ops only through
///    those, so the "nothing reachable through `Engine` can produce
///    undeclared bytes" property that module's own doc comment states still
///    holds. Wiring the byte-only primitives (which exist, and were
///    tempting, and record nothing) would have broken it silently.
/// 3. **The SPEC-09 supervision view was extended with it.**
///    `crates/xenon-viewer`'s edit panel offers both ops in the same commit,
///    so the surface a person supervises mutations through did not fall
///    behind the surface that performs them.
///
/// **Why this is a *minor* bump and not a major one:** API-REQ-14's
/// additive-only rule, and the fact that every pre-existing transaction
/// keeps its exact meaning. **Why "0.2" and not a bump of some central API
/// version constant:** no such constant exists in this workspace yet —
/// SPEC-07 C.13's `version()` method (whose JSON carries the `api`
/// major.minor field DM-REQ-17's sentence refers to) is not implemented
/// here. Inventing one now would mean publishing an API version number
/// whose only other half does not exist. This constant versions the one
/// thing that actually changed, names the rule it followed, and is where a
/// real `version()` should read its op-set line from when it lands.
///
/// **What this growth did NOT unlock, stated so nobody infers it.**
/// DM-REQ-17's own sentence about diagnostic hints lists six that stay
/// advisory "until the op set grows": `adjust_font_size`, `enable_autofit`,
/// `reorder_z`, `adjust_color`, `embed_font`, `fix_reference`. **None of
/// them became mechanically applicable here.** Not one is expressible as
/// "insert a shape" or "delete a shape", so the set of hints a repair loop
/// can apply is exactly what it was: `move_shape`/`resize_shape` through
/// `set_shape_transform` and `reduce_text` through `set_run_text`. The op
/// set grew; the hint story did not, and a reader who saw "the op set
/// grew" and assumed otherwise would be wrong.
///
/// **0.20** is the first growth that adds no op: `add_shape` learned a
/// fourth kind (`line`, a `p:cxnSp`) and `duplicate_shape` an optional
/// `slide` (put the copy on another slide). Both are new VALUES an
/// existing op accepts, additive in exactly the sense above, and the
/// version moves because a caller reading it must be able to tell an
/// engine that understands them from one that would refuse them.
///
/// **0.21** adds `split_run`: one run becomes two with identical
/// formatting. It writes nothing a reader can see; it exists so that the
/// run-level ops can reach PART of a run -- "make this word bold" is a
/// split or two, then `set_run_style` on the piece.
///
/// **0.22** adds no op: `set_run_highlight` learned `color_rgb: null`,
/// which takes the run's highlight off. Until now a highlight, once set,
/// could only be recoloured. A new VALUE an existing op accepts, and the
/// version moves for the reason 0.20's did: an older engine refuses it.
///
/// **0.23** adds `set_theme`, and **0.24** `set_picture_crop`: which part
/// of a picture's own image its frame shows (`p:blipFill/a:srcRect`).
///
/// **0.25** adds `undo` and `redo`, and the envelope's optional
/// `undo_group`: consecutive transactions carrying the same group are
/// one step back. Both ops are sole in their transaction, like
/// `reset_all`, and like it they address the whole document.
///
/// **0.26** adds `add_picture`: an image (base64, one of the formats
/// `set_shape_picture_fill` takes) stored in the package and shown on a
/// slide in a new `p:pic`, reported back as `created` like `add_shape`.
pub(crate) const OP_SET_VERSION: &str = "0.26";

/// `set_paragraph_align`'s accepted values, matching
/// [`xenon_model::tree::AlignKind`]'s seven ECMA `ST_TextAlignType`
/// variants one-for-one. `null` is accepted alongside these and means
/// "remove the attribute, restore inheritance" — a state no member of this
/// list can spell, which is why the field is nullable rather than
/// defaulting to `left`.
pub(crate) const SUPPORTED_ALIGNMENTS: &[&str] = &[
    "left",
    "center",
    "right",
    "justify",
    "justify_low",
    "distribute",
    "thai_distribute",
];

/// `reorder_shape_z`'s accepted directions, matching
/// [`xenon_model::edit::ZOrderMove`]'s four variants.
pub(crate) const SUPPORTED_Z_DIRECTIONS: &[&str] = &["forward", "backward", "front", "back"];

/// DM-REQ-17's `add_shape` kinds, matching
/// [`xenon_model::edit::NewShapeKind`]'s variants one-for-one. `line`
/// arrived with op set 0.20: ECMA models it as `p:cxnSp`, a different
/// element from the other three, and it has its own synthesizer — see
/// `NewShapeKind`'s own doc comment.
pub(crate) const SUPPORTED_SHAPE_KINDS: &[&str] = &["textbox", "rectangle", "ellipse", "line"];

/// DM-REQ-17: `set_run_text{target, text <= 100k chars UTF-8}`. Counted in
/// `char`s (Unicode scalar values), not bytes — "chars" is the spec's own
/// word and a byte ceiling would silently make the limit 4x tighter for
/// non-ASCII text.
const MAX_RUN_TEXT_CHARS: usize = 100_000;

/// DM-REQ-17: `ext_emu?` is constrained to `0 < c <= 2^40`. (2^40 EMU is
/// about 30 000 inches — far past any real slide, which is the point: it
/// is a sanity ceiling, not a layout rule.)
const MAX_EXTENT_EMU: i64 = 1 << 40;

/// SPEC-01 §4.2's canonical `ObjectId` rendering: 32 lowercase hex chars.
const OBJECT_ID_HEX_LEN: usize = 32;

/// The stage every error from this module and from
/// [`crate::engine::Engine::apply_transaction`]'s own validation carries
/// (API-REQ-27's `stage` field; SPEC-19 OBS-REQ-5's vocabulary is
/// `<operation>.<phase>`).
const STAGE: &str = "apply_transaction";

/// One parsed, grammar-valid op. Every variant keeps the caller's own
/// `target` string verbatim alongside the resolved parts of it, because
/// the result JSON and every error message quote the target as the caller
/// spelled it — echoing back a re-rendered form would make a caller
/// hunting a typo compare two strings that are not the one they sent.
#[derive(Debug, Clone)]
pub(crate) enum TxnOp {
    /// `set_run_text{target:"<shape-hex>:p<N>:r<M>", text}`.
    SetRunText {
        target: String,
        shape_hex: String,
        paragraph: u32,
        run: u32,
        text: String,
    },
    /// `set_shape_transform{target:"<shape-hex>", off_emu?, ext_emu?,
    /// rot_60kdeg?, flip_h?, flip_v?}`.
    SetShapeTransform {
        target: String,
        shape_hex: String,
        edit: ShapeTransformEdit,
    },
    /// `reset_all` — no fields, sole op in its transaction, equals
    /// [`crate::engine::Engine::reset_mutations`].
    ResetAll,
    /// `undo` -- no fields, sole op in its transaction: the document as it
    /// was before the last step ([`crate::engine::Engine::can_undo`]).
    Undo,
    /// `redo` -- no fields, sole op: the step `undo` last took back.
    Redo,
    /// `add_picture{slide, off_emu, ext_emu, format, image_base64, name?}`:
    /// a new picture, in front of everything on the slide.
    AddPicture {
        slide: u32,
        spec: xenon_model::edit::NewPictureSpec,
        image: Vec<u8>,
        format: ImageFormat,
    },
    /// `add_shape{slide, kind, off_emu, ext_emu, text?, name?}`.
    ///
    /// **Targets a slide, not a shape** — the one op in this set that
    /// cannot carry a shape `target`, because the thing it addresses does
    /// not exist until after it runs. `slide` is a 0-based index into
    /// presentation order, the same identity `model_view`'s
    /// `{"kind":"slide","index":N}` already uses and the same 0-based
    /// convention API-REQ-4/5 freezes everywhere. A slide `ObjectId` would
    /// have been the other candidate and was rejected: nothing else in this
    /// grammar takes one, and a caller that has just read a slide's
    /// model view has its index in hand already.
    AddShape { slide: u32, spec: NewShapeSpec },
    /// `delete_shape{target}` — a plain shape `ObjectId`, resolved exactly
    /// the way `set_shape_transform`'s is.
    DeleteShape { target: String, shape_hex: String },
    /// `set_run_style{target:"<hex>:p<N>:r<M>", bold?, italic?, underline?,
    /// size_centipt?, color_rgb?}` — the same composite run target
    /// `set_run_text` takes.
    SetRunStyle {
        target: String,
        shape_hex: String,
        paragraph: u32,
        run: u32,
        edit: RunStyleEdit,
    },
    /// One of the four `a:rPr` attribute ops that share `set_run_style`'s
    /// orchestrator and its composite run-target grammar, differing only
    /// in which attribute they write and what shape of value they take.
    ///
    /// **Why one variant for four ops** when every other op in this
    /// grammar gets its own. These four are not four operations that
    /// happen to resemble each other; they are one operation
    /// (`xenon_model::edit::set_run_style_and_reserialize`, writing one
    /// `a:rPr` attribute) under four names. Giving each its own variant
    /// would mean four identical `target`/`shape_hex`/`paragraph`/`run`
    /// field lists and four identical arms in every `match` over `TxnOp`,
    /// with the only real difference -- the attribute -- buried in the
    /// variant name where no code can read it. Here it is a value, so
    /// `name()` and the dispatch each read it directly.
    ///
    /// They remain four distinct op NAMES in `supported_ops`, because
    /// that is what a caller composes against.
    SetRunAttr {
        op: RunAttrOp,
        target: String,
        shape_hex: String,
        paragraph: u32,
        run: u32,
        edit: RunStyleEdit,
    },
    /// One of the three `a:pPr` attribute ops. Same "one variant, four
    /// names" reasoning as [`TxnOp::SetRunAttr`] one level up, applied to
    /// the paragraph target form instead of the run one.
    SetParaAttr {
        op: ParaAttrOp,
        target: String,
        shape_hex: String,
        paragraph: u32,
        edit: ParaPropsEdit,
    },
    /// `set_shape_picture_fill{target, image_base64, format}` — an
    /// `a:blipFill` plus the image part it references.
    ///
    /// The decoded bytes are carried here rather than the base64 text:
    /// the decode is a parse step, and failing it is an
    /// `E_INVALID_ARG` about the request's shape, not a mutation that
    /// was attempted and rejected.
    SetShapePictureFill {
        target: String,
        shape_hex: String,
        image: Vec<u8>,
        format: ImageFormat,
    },
    /// `set_shape_gradient{target, stops, angle_60kdeg?}` — an
    /// `a:gradFill` in the shape's own fill slot.
    SetShapeGradient {
        target: String,
        shape_hex: String,
        edit: ShapeGradientEdit,
    },
    /// `delete_slide{slide}` — a **slide-addressed** op, like `add_shape`
    /// and `set_slide_background`: it takes a 0-based index in
    /// presentation order rather than an ObjectId target.
    DeleteSlide { slide: u32 },
    /// `reorder_slide{slide, to}` — move one slide to another position,
    /// both 0-based in presentation order.
    ReorderSlide { slide: u32, to: u32 },
    /// `duplicate_slide{slide}` — copy a slide, inserting the copy
    /// directly after it.
    DuplicateSlide { slide: u32 },
    /// One of the three `a:bodyPr` ops. Takes the BARE shape target, not
    /// a paragraph or run one: these attributes belong to the text box,
    /// not to anything inside it.
    SetBodyAttr {
        op: BodyAttrOp,
        target: String,
        shape_hex: String,
        edit: BodyPropsEdit,
    },
    /// One of the four `a:ln` style ops. Carries a whole
    /// [`ShapeLineEdit`] with exactly one field set, because that is the
    /// struct `set_shape_line` already takes -- the same
    /// one-variant-many-names shape the three attribute families above
    /// use.
    SetLineAttr {
        op: LineAttrOp,
        target: String,
        shape_hex: String,
        line: ShapeLineEdit,
    },
    /// `set_slide_size{preset}` or `{cx_emu, cy_emu, type?}` — the
    /// whole deck's page setup. Not a slide target: `p:sldSz` lives on
    /// `/ppt/presentation.xml` and governs every slide at once.
    SetSlideSize {
        cx_emu: i64,
        cy_emu: i64,
        size_type: Option<String>,
    },
    /// `set_theme`: one built-in theme for the whole deck. Not a slide
    /// target: it reaches every master, layout and slide at once.
    SetTheme { id: String },
    /// `set_slide_hidden{slide, hidden}` — skip this slide when the
    /// deck is presented.
    SetSlideHidden { slide: u32, hidden: bool },
    /// `set_slide_name{slide, name}` — `p:cSld@name`.
    SetSlideName { slide: u32, name: String },
    /// `set_shape_fill_alpha` / `set_shape_line_alpha{target,
    /// alpha_pct1000}` — how opaque the shape's own solid fill or
    /// outline colour is; `100000` is fully opaque.
    SetShapeAlpha {
        target: String,
        shape_hex: String,
        which: AlphaTarget,
        alpha_pct1000: i64,
    },
    /// One of the two `p:transition` ops.
    SetSlideTransition {
        op: TransitionOp,
        slide: u32,
        edit: TransitionWrite,
    },
    /// `set_slide_notes{slide, text}` — the speaker notes.
    SetSlideNotes { slide: u32, text: String },
    /// `align_shapes` / `distribute_shapes` — several shapes moved
    /// together, measured against each other or against the slide.
    ArrangeShapes {
        op: ArrangeOp,
        targets: Vec<String>,
        to_slide: bool,
    },
    /// `set_picture_crop{target, l, t, r, b}` — which part of a
    /// picture's own image its frame shows: each side inward from that
    /// edge of the image, in thousandths of a percent; all four `0`
    /// removes the crop.
    SetPictureCrop {
        target: String,
        shape_hex: String,
        crop: xenon_model::tree::SrcRect,
    },
    /// `set_shape_soft_edge{target, radius_emu}` — feather the
    /// shape's outline; `null` removes the effect.
    SetShapeSoftEdge {
        target: String,
        shape_hex: String,
        radius_emu: Option<i64>,
    },
    /// `set_shape_adjust{target, adj?, adj1?, adj2?, adj3?}` — the
    /// yellow handle. Each guide optional, at least one required.
    SetShapeAdjust {
        target: String,
        shape_hex: String,
        edit: AdjustWrite,
    },
    /// One of the two `p:cNvPr` identity ops.
    SetShapeIdentity {
        op: IdentityOp,
        target: String,
        shape_hex: String,
        edit: IdentityWrite,
    },
    /// `set_shape_geometry{target, preset}` — "Change Shape": the box
    /// keeps its place, size, fill, outline and text and is drawn as a
    /// different preset.
    SetShapeGeometry {
        target: String,
        shape_hex: String,
        preset: String,
    },
    /// `set_paragraph_align{target:"<hex>:p<N>", align}` — a **paragraph**
    /// target, this grammar's third target form after the bare shape id and
    /// the composite run id. `align` is a string or `null`.
    SetParagraphAlign {
        target: String,
        shape_hex: String,
        paragraph: u32,
        align: Option<AlignKind>,
    },
    /// `set_shape_fill{target:"<hex>", fill}`.
    SetShapeFill {
        target: String,
        shape_hex: String,
        fill: ShapeFillEdit,
    },
    /// `reorder_shape_z{target:"<hex>", direction}`.
    ReorderShapeZ {
        target: String,
        shape_hex: String,
        direction: ZOrderMove,
    },
    /// `duplicate_shape{target:"<hex>", slide?}` — reports the copy's own
    /// id in the result's `created` field, the same way `add_shape` does.
    ///
    /// `slide` (op set 0.20) is the 0-based slide to put the copy ON.
    /// Absent, the copy lands beside the original, as it always has;
    /// naming the original's own slide means the same thing. Naming another
    /// slide is what a paste onto a different slide is made of.
    DuplicateShape {
        target: String,
        shape_hex: String,
        to_slide: Option<u32>,
    },
    /// `set_shape_line{target:"<hex>", color_rgb?, width_emu?}`.
    SetShapeLine {
        target: String,
        shape_hex: String,
        line: ShapeLineEdit,
    },
    /// `insert_paragraph{target:"<hex>", at, text}` — a SHAPE target plus
    /// an index, because the paragraph being created does not exist yet
    /// and so cannot be named by a `:p<N>` target. Same reasoning
    /// `add_shape` takes a slide index rather than a shape target.
    InsertParagraph {
        target: String,
        shape_hex: String,
        at: u32,
        text: String,
    },
    /// `delete_paragraph{target:"<hex>:p<N>"}` — the paragraph exists, so
    /// it is named directly.
    DeleteParagraph {
        target: String,
        shape_hex: String,
        paragraph: u32,
    },
    /// `insert_run{target:"<hex>:p<N>", at, text}` — a PARAGRAPH target
    /// plus an index, for the same reason `insert_paragraph` takes a shape
    /// target plus one.
    InsertRun {
        target: String,
        shape_hex: String,
        paragraph: u32,
        at: u32,
        text: String,
    },
    /// `split_run{target:"<hex>:p<N>:r<M>", at}` — the run becomes two
    /// adjacent runs with identical formatting, the first holding its
    /// first `at` characters (Unicode scalar values). `at` must fall
    /// strictly inside the run's text.
    SplitRun {
        target: String,
        shape_hex: String,
        paragraph: u32,
        run: u32,
        at: u32,
    },
    /// `delete_run{target:"<hex>:p<N>:r<M>"}`.
    DeleteRun {
        target: String,
        shape_hex: String,
        paragraph: u32,
        run: u32,
    },
    /// `set_run_hyperlink{target:"<hex>:p<N>:r<M>", url}` — `url` is a
    /// string to set or replace, or `null` to remove.
    SetRunHyperlink {
        target: String,
        shape_hex: String,
        paragraph: u32,
        run: u32,
        url: Option<String>,
    },
    /// `set_paragraph_bullet{target:"<hex>:p<N>", bullet}`.
    SetParagraphBullet {
        target: String,
        shape_hex: String,
        paragraph: u32,
        bullet: ParagraphBulletEdit,
    },
    /// `set_shape_shadow{target:"<hex>", shadow}` — `shadow` is an object,
    /// or `null` to remove the outer shadow the shape has.
    SetShapeShadow {
        target: String,
        shape_hex: String,
        shadow: Option<ShapeShadowEdit>,
    },
    /// `group_shapes{targets:["<hex>", ...]}` — **the only op with more
    /// than one target**, which is why it has a list field rather than the
    /// `target` string every other op carries. Every entry is resolved in
    /// `apply_transaction`'s pre-pass, and all must land on one slide.
    GroupShapes { targets: Vec<String> },
    /// `ungroup_shapes{target:"<hex>"}` — the group's own id.
    UngroupShapes { target: String, shape_hex: String },
    /// `set_slide_background{slide, fill}` — a slide index, like
    /// `add_shape`, because the background belongs to the slide itself.
    SetSlideBackground {
        slide: u32,
        fill: SlideBackgroundEdit,
    },
    /// `add_title{slide, text}` — a slide index, and a created id.
    AddTitle { slide: u32, text: String },
    /// `add_slide{}` — **no target at all**, and the one op in the set
    /// that changes the package's part set. Reports the new slide's id in
    /// `created` and its 0-based presentation index in `slide`.
    AddSlide,
}

/// `ShapeTransformEdit`'s five public fields as one comparable tuple.
type TransformFields = (
    Option<(i64, i64)>,
    Option<(i64, i64)>,
    Option<i32>,
    Option<bool>,
    Option<bool>,
);

fn transform_fields(edit: &ShapeTransformEdit) -> TransformFields {
    (
        edit.off,
        edit.ext,
        edit.rot_60kdeg,
        edit.flip_h,
        edit.flip_v,
    )
}

/// Hand-written rather than derived: `xenon_model::edit::ShapeTransformEdit`
/// implements neither `PartialEq` nor `Eq`, and adding a derive to another
/// crate's public type — one with concurrent work in flight — to serve this
/// module's own test assertions would be a worse trade than comparing its
/// five public fields here. The comparison is total over those fields, so
/// it is the equality a derive would have generated, not a weaker one.
impl PartialEq for TxnOp {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                TxnOp::SetRunText {
                    target: a_target,
                    shape_hex: a_hex,
                    paragraph: a_para,
                    run: a_run,
                    text: a_text,
                },
                TxnOp::SetRunText {
                    target: b_target,
                    shape_hex: b_hex,
                    paragraph: b_para,
                    run: b_run,
                    text: b_text,
                },
            ) => {
                (a_target, a_hex, a_para, a_run, a_text) == (b_target, b_hex, b_para, b_run, b_text)
            }
            (
                TxnOp::SetShapeTransform {
                    target: a_target,
                    shape_hex: a_hex,
                    edit: a_edit,
                },
                TxnOp::SetShapeTransform {
                    target: b_target,
                    shape_hex: b_hex,
                    edit: b_edit,
                },
            ) => {
                a_target == b_target
                    && a_hex == b_hex
                    && transform_fields(a_edit) == transform_fields(b_edit)
            }
            (TxnOp::ResetAll, TxnOp::ResetAll)
            | (TxnOp::Undo, TxnOp::Undo)
            | (TxnOp::Redo, TxnOp::Redo) => true,
            (
                TxnOp::AddShape {
                    slide: a_slide,
                    spec: a_spec,
                },
                TxnOp::AddShape {
                    slide: b_slide,
                    spec: b_spec,
                },
            ) => a_slide == b_slide && new_shape_fields(a_spec) == new_shape_fields(b_spec),
            (
                TxnOp::DeleteShape {
                    target: a_target,
                    shape_hex: a_hex,
                },
                TxnOp::DeleteShape {
                    target: b_target,
                    shape_hex: b_hex,
                },
            ) => (a_target, a_hex) == (b_target, b_hex),
            (
                TxnOp::DuplicateShape {
                    target: a_target,
                    shape_hex: a_hex,
                    to_slide: a_to,
                },
                TxnOp::DuplicateShape {
                    target: b_target,
                    shape_hex: b_hex,
                    to_slide: b_to,
                },
            ) => (a_target, a_hex, a_to) == (b_target, b_hex, b_to),
            (
                TxnOp::SetRunStyle {
                    target: a_target,
                    shape_hex: a_hex,
                    paragraph: a_p,
                    run: a_r,
                    edit: a_edit,
                },
                TxnOp::SetRunStyle {
                    target: b_target,
                    shape_hex: b_hex,
                    paragraph: b_p,
                    run: b_r,
                    edit: b_edit,
                },
            ) => {
                (a_target, a_hex, a_p, a_r) == (b_target, b_hex, b_p, b_r)
                    && run_style_fields(a_edit) == run_style_fields(b_edit)
            }
            (
                TxnOp::SetParagraphAlign {
                    target: a_target,
                    shape_hex: a_hex,
                    paragraph: a_p,
                    align: a_align,
                },
                TxnOp::SetParagraphAlign {
                    target: b_target,
                    shape_hex: b_hex,
                    paragraph: b_p,
                    align: b_align,
                },
            ) => (a_target, a_hex, a_p, a_align) == (b_target, b_hex, b_p, b_align),
            (
                TxnOp::SetShapeFill {
                    target: a_target,
                    shape_hex: a_hex,
                    fill: a_fill,
                },
                TxnOp::SetShapeFill {
                    target: b_target,
                    shape_hex: b_hex,
                    fill: b_fill,
                },
            ) => {
                (a_target, a_hex) == (b_target, b_hex) && fill_fields(a_fill) == fill_fields(b_fill)
            }
            (
                TxnOp::ReorderShapeZ {
                    target: a_target,
                    shape_hex: a_hex,
                    direction: a_dir,
                },
                TxnOp::ReorderShapeZ {
                    target: b_target,
                    shape_hex: b_hex,
                    direction: b_dir,
                },
            ) => (a_target, a_hex) == (b_target, b_hex) && z_name(*a_dir) == z_name(*b_dir),
            (
                TxnOp::SetShapeLine {
                    target: a_target,
                    shape_hex: a_hex,
                    line: a_line,
                },
                TxnOp::SetShapeLine {
                    target: b_target,
                    shape_hex: b_hex,
                    line: b_line,
                },
            ) => {
                (a_target, a_hex) == (b_target, b_hex)
                    && (a_line.rgb_hex.as_deref(), a_line.width_emu)
                        == (b_line.rgb_hex.as_deref(), b_line.width_emu)
            }
            (
                TxnOp::InsertParagraph {
                    target: a_target,
                    shape_hex: a_hex,
                    at: a_at,
                    text: a_text,
                },
                TxnOp::InsertParagraph {
                    target: b_target,
                    shape_hex: b_hex,
                    at: b_at,
                    text: b_text,
                },
            ) => (a_target, a_hex, a_at, a_text) == (b_target, b_hex, b_at, b_text),
            (
                TxnOp::DeleteParagraph {
                    target: a_target,
                    shape_hex: a_hex,
                    paragraph: a_p,
                },
                TxnOp::DeleteParagraph {
                    target: b_target,
                    shape_hex: b_hex,
                    paragraph: b_p,
                },
            ) => (a_target, a_hex, a_p) == (b_target, b_hex, b_p),
            (
                TxnOp::InsertRun {
                    target: a_target,
                    shape_hex: a_hex,
                    paragraph: a_p,
                    at: a_at,
                    text: a_text,
                },
                TxnOp::InsertRun {
                    target: b_target,
                    shape_hex: b_hex,
                    paragraph: b_p,
                    at: b_at,
                    text: b_text,
                },
            ) => (a_target, a_hex, a_p, a_at, a_text) == (b_target, b_hex, b_p, b_at, b_text),
            (
                TxnOp::DeleteRun {
                    target: a_target,
                    shape_hex: a_hex,
                    paragraph: a_p,
                    run: a_r,
                },
                TxnOp::DeleteRun {
                    target: b_target,
                    shape_hex: b_hex,
                    paragraph: b_p,
                    run: b_r,
                },
            ) => (a_target, a_hex, a_p, a_r) == (b_target, b_hex, b_p, b_r),
            (
                TxnOp::SetRunHyperlink {
                    target: a_target,
                    shape_hex: a_hex,
                    paragraph: a_p,
                    run: a_r,
                    url: a_url,
                },
                TxnOp::SetRunHyperlink {
                    target: b_target,
                    shape_hex: b_hex,
                    paragraph: b_p,
                    run: b_r,
                    url: b_url,
                },
            ) => (a_target, a_hex, a_p, a_r, a_url) == (b_target, b_hex, b_p, b_r, b_url),
            // The four below hold types that derive `PartialEq` themselves,
            // so they compare directly rather than through a field tuple.
            (
                TxnOp::SetParagraphBullet {
                    target: a_target,
                    shape_hex: a_hex,
                    paragraph: a_p,
                    bullet: a_b,
                },
                TxnOp::SetParagraphBullet {
                    target: b_target,
                    shape_hex: b_hex,
                    paragraph: b_p,
                    bullet: b_b,
                },
            ) => (a_target, a_hex, a_p, a_b) == (b_target, b_hex, b_p, b_b),
            (
                TxnOp::SetShapeShadow {
                    target: a_target,
                    shape_hex: a_hex,
                    shadow: a_s,
                },
                TxnOp::SetShapeShadow {
                    target: b_target,
                    shape_hex: b_hex,
                    shadow: b_s,
                },
            ) => (a_target, a_hex, a_s) == (b_target, b_hex, b_s),
            (TxnOp::GroupShapes { targets: a }, TxnOp::GroupShapes { targets: b }) => a == b,
            (
                TxnOp::UngroupShapes {
                    target: a_target,
                    shape_hex: a_hex,
                },
                TxnOp::UngroupShapes {
                    target: b_target,
                    shape_hex: b_hex,
                },
            ) => (a_target, a_hex) == (b_target, b_hex),
            (
                TxnOp::SetSlideBackground {
                    slide: a_slide,
                    fill: a_fill,
                },
                TxnOp::SetSlideBackground {
                    slide: b_slide,
                    fill: b_fill,
                },
            ) => (a_slide, a_fill) == (b_slide, b_fill),
            (
                TxnOp::AddTitle {
                    slide: a_slide,
                    text: a_text,
                },
                TxnOp::AddTitle {
                    slide: b_slide,
                    text: b_text,
                },
            ) => (a_slide, a_text) == (b_slide, b_text),
            (TxnOp::AddSlide, TxnOp::AddSlide) => true,
            (
                TxnOp::SetShapeIdentity {
                    op: a_op,
                    target: a_target,
                    shape_hex: a_hex,
                    edit: a_edit,
                },
                TxnOp::SetShapeIdentity {
                    op: b_op,
                    target: b_target,
                    shape_hex: b_hex,
                    edit: b_edit,
                },
            ) => (a_op, a_target, a_hex, a_edit) == (b_op, b_target, b_hex, b_edit),
            (
                TxnOp::SetShapeAlpha {
                    target: a_target,
                    shape_hex: a_hex,
                    which: a_which,
                    alpha_pct1000: a_alpha,
                },
                TxnOp::SetShapeAlpha {
                    target: b_target,
                    shape_hex: b_hex,
                    which: b_which,
                    alpha_pct1000: b_alpha,
                },
            ) => (a_target, a_hex, a_which, a_alpha) == (b_target, b_hex, b_which, b_alpha),
            (
                TxnOp::SetSlideTransition {
                    op: a_op,
                    slide: a_slide,
                    edit: a_edit,
                },
                TxnOp::SetSlideTransition {
                    op: b_op,
                    slide: b_slide,
                    edit: b_edit,
                },
            ) => (a_op, a_slide, a_edit) == (b_op, b_slide, b_edit),
            (
                TxnOp::SetSlideNotes {
                    slide: a_slide,
                    text: a_text,
                },
                TxnOp::SetSlideNotes {
                    slide: b_slide,
                    text: b_text,
                },
            ) => (a_slide, a_text) == (b_slide, b_text),
            (
                TxnOp::ArrangeShapes {
                    op: a_op,
                    targets: a_targets,
                    to_slide: a_slide,
                },
                TxnOp::ArrangeShapes {
                    op: b_op,
                    targets: b_targets,
                    to_slide: b_slide,
                },
            ) => (a_op, a_targets, a_slide) == (b_op, b_targets, b_slide),
            _ => false,
        }
    }
}

impl Eq for TxnOp {}

impl TxnOp {
    /// The op's own name, as the caller spelled it and as the result JSON
    /// and ChangeSet-facing messages repeat it.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            TxnOp::SetRunText { .. } => "set_run_text",
            TxnOp::SetShapeTransform { .. } => "set_shape_transform",
            TxnOp::ResetAll => "reset_all",
            TxnOp::Undo => "undo",
            TxnOp::Redo => "redo",
            TxnOp::AddShape { .. } => "add_shape",
            TxnOp::AddPicture { .. } => "add_picture",
            TxnOp::DeleteShape { .. } => "delete_shape",
            TxnOp::SetRunStyle { .. } => "set_run_style",
            // The one arm in this match that reads its name from a value
            // rather than from the variant -- see `TxnOp::SetRunAttr`'s
            // own doc comment for why those four ops share a variant.
            TxnOp::SetRunAttr { op, .. } => op.name(),
            TxnOp::SetParaAttr { op, .. } => op.name(),
            TxnOp::SetBodyAttr { op, .. } => op.name(),
            TxnOp::SetLineAttr { op, .. } => op.name(),
            TxnOp::SetSlideSize { .. } => "set_slide_size",
            TxnOp::SetTheme { .. } => "set_theme",
            TxnOp::SetSlideHidden { .. } => "set_slide_hidden",
            TxnOp::SetSlideName { .. } => "set_slide_name",
            TxnOp::SetShapeAlpha { which, .. } => alpha_op_name(*which),
            TxnOp::SetSlideTransition { op, .. } => op.name(),
            TxnOp::SetSlideNotes { .. } => "set_slide_notes",
            TxnOp::ArrangeShapes { op, .. } => op.name(),
            TxnOp::SetShapeSoftEdge { .. } => "set_shape_soft_edge",
            TxnOp::SetPictureCrop { .. } => "set_picture_crop",
            TxnOp::SetShapeAdjust { .. } => "set_shape_adjust",
            TxnOp::SetShapeIdentity { op, .. } => op.name(),
            TxnOp::SetShapeGeometry { .. } => "set_shape_geometry",
            TxnOp::SetShapeGradient { .. } => "set_shape_gradient",
            TxnOp::SetShapePictureFill { .. } => "set_shape_picture_fill",
            TxnOp::DeleteSlide { .. } => "delete_slide",
            TxnOp::ReorderSlide { .. } => "reorder_slide",
            TxnOp::DuplicateSlide { .. } => "duplicate_slide",
            TxnOp::SetParagraphAlign { .. } => "set_paragraph_align",
            TxnOp::SetShapeFill { .. } => "set_shape_fill",
            TxnOp::ReorderShapeZ { .. } => "reorder_shape_z",
            TxnOp::DuplicateShape { .. } => "duplicate_shape",
            TxnOp::SetShapeLine { .. } => "set_shape_line",
            TxnOp::InsertParagraph { .. } => "insert_paragraph",
            TxnOp::DeleteParagraph { .. } => "delete_paragraph",
            TxnOp::InsertRun { .. } => "insert_run",
            TxnOp::DeleteRun { .. } => "delete_run",
            TxnOp::SplitRun { .. } => "split_run",
            TxnOp::SetRunHyperlink { .. } => "set_run_hyperlink",
            TxnOp::SetParagraphBullet { .. } => "set_paragraph_bullet",
            TxnOp::SetShapeShadow { .. } => "set_shape_shadow",
            TxnOp::GroupShapes { .. } => "group_shapes",
            TxnOp::UngroupShapes { .. } => "ungroup_shapes",
            TxnOp::SetSlideBackground { .. } => "set_slide_background",
            TxnOp::AddTitle { .. } => "add_title",
            TxnOp::AddSlide => "add_slide",
        }
    }

    /// The op's `target` field verbatim, or `None` for `reset_all` (which
    /// has no target: it addresses the whole session, not an object).
    pub(crate) fn target(&self) -> Option<&str> {
        match self {
            TxnOp::SetRunText { target, .. }
            | TxnOp::SetShapeTransform { target, .. }
            | TxnOp::DeleteShape { target, .. }
            | TxnOp::SetRunStyle { target, .. }
            | TxnOp::SetRunAttr { target, .. }
            | TxnOp::SetParaAttr { target, .. }
            | TxnOp::SetBodyAttr { target, .. }
            | TxnOp::SetLineAttr { target, .. }
            | TxnOp::SetShapeSoftEdge { target, .. }
            | TxnOp::SetPictureCrop { target, .. }
            | TxnOp::SetShapeAlpha { target, .. }
            | TxnOp::SetShapeAdjust { target, .. }
            | TxnOp::SetShapeIdentity { target, .. }
            | TxnOp::SetShapeGeometry { target, .. }
            | TxnOp::SetShapeGradient { target, .. }
            | TxnOp::SetShapePictureFill { target, .. }
            | TxnOp::SetParagraphAlign { target, .. }
            | TxnOp::SetShapeFill { target, .. }
            | TxnOp::ReorderShapeZ { target, .. }
            | TxnOp::DuplicateShape { target, .. }
            | TxnOp::SetShapeLine { target, .. }
            | TxnOp::InsertParagraph { target, .. }
            | TxnOp::DeleteParagraph { target, .. }
            | TxnOp::InsertRun { target, .. }
            | TxnOp::DeleteRun { target, .. }
            | TxnOp::SplitRun { target, .. }
            | TxnOp::SetRunHyperlink { target, .. }
            | TxnOp::SetParagraphBullet { target, .. }
            | TxnOp::SetShapeShadow { target, .. }
            | TxnOp::UngroupShapes { target, .. } => Some(target),
            // `reset_all` addresses the whole session; `add_slide` nothing
            // at all; the slide-level ops a slide, which this field's
            // grammar (a shape ObjectId) cannot spell -- see
            // [`TxnOp::slide_index`]. `group_shapes` has a LIST of targets,
            // reached through [`TxnOp::shape_hexes`].
            TxnOp::ResetAll
            | TxnOp::Undo
            | TxnOp::Redo
            | TxnOp::AddShape { .. }
            | TxnOp::AddPicture { .. }
            | TxnOp::GroupShapes { .. }
            | TxnOp::SetSlideBackground { .. }
            | TxnOp::AddTitle { .. }
            | TxnOp::AddSlide
            | TxnOp::DeleteSlide { .. }
            | TxnOp::ReorderSlide { .. }
            | TxnOp::DuplicateSlide { .. }
            | TxnOp::SetSlideSize { .. }
            | TxnOp::SetTheme { .. }
            | TxnOp::SetSlideHidden { .. }
            | TxnOp::SetSlideName { .. }
            | TxnOp::SetSlideTransition { .. }
            | TxnOp::SetSlideNotes { .. }
            | TxnOp::ArrangeShapes { .. } => None,
        }
    }

    /// The 0-based slide index an op addresses, if it addresses a slide
    /// rather than a shape. Only `add_shape` does.
    ///
    /// This is the second half of `apply_transaction`'s pre-validation
    /// pass: an op with a `shape_hex` must resolve to a real shape before
    /// anything is applied, and an op with a `slide_index` must resolve to
    /// a real slide. Both checks are the caller's mistake to learn about
    /// up front, not mid-transaction.
    pub(crate) fn slide_index(&self) -> Option<u32> {
        match self {
            TxnOp::AddShape { slide, .. }
            | TxnOp::AddPicture { slide, .. }
            | TxnOp::SetSlideBackground { slide, .. }
            | TxnOp::AddTitle { slide, .. }
            // The slide-lifecycle ops address a slide the same way.
            // `reorder_slide` names TWO ordinals; this is its first, and
            // [`TxnOp::destination_slide_index`] is its second.
            | TxnOp::DeleteSlide { slide }
            | TxnOp::ReorderSlide { slide, .. }
            | TxnOp::DuplicateSlide { slide }
            | TxnOp::SetSlideHidden { slide, .. }
            | TxnOp::SetSlideName { slide, .. }
            | TxnOp::SetSlideTransition { slide, .. }
            | TxnOp::SetSlideNotes { slide, .. } => Some(*slide),
            _ => None,
        }
    }

    /// The SECOND slide ordinal of an op that names two -- only
    /// `reorder_slide`, whose `to` is a destination position.
    ///
    /// Separate from [`TxnOp::slide_index`] rather than widening it to a
    /// list, for the same reason [`TxnOp::shape_hexes`] is separate from
    /// [`TxnOp::shape_hex`]: one op in the grammar has a second ordinal,
    /// and making every other op answer a two-element question to
    /// accommodate it would cost more than it explains.
    ///
    /// **Why it is pre-validated at all**, given the primitive
    /// range-checks it too: without this, one op's two fields refuse the
    /// same mistake with two different error codes -- `slide` through
    /// this pre-pass as `E_MUTATION_REJECTED`, `to` through the model as
    /// `E_RANGE`. Same op, same kind of wrong number, same fix, two
    /// answers.
    pub(crate) fn destination_slide_index(&self) -> Option<u32> {
        match self {
            TxnOp::ReorderSlide { to, .. } => Some(*to),
            // `duplicate_shape`'s own optional destination: a slide the
            // copy is to land on, checked up front like any other ordinal.
            TxnOp::DuplicateShape { to_slide, .. } => *to_slide,
            _ => None,
        }
    }

    /// Every shape target of a MULTI-target op, or `None` for a single- or
    /// no-target one. Only `group_shapes` has more than one.
    ///
    /// Separate from [`TxnOp::shape_hex`] rather than widening it to a
    /// slice for every op, because the pre-pass must do something a
    /// single target never needs: check that every entry landed on the
    /// SAME slide. Keeping the two paths apart is what keeps that check
    /// from silently not running.
    pub(crate) fn shape_hexes(&self) -> Option<&[String]> {
        match self {
            TxnOp::GroupShapes { targets } | TxnOp::ArrangeShapes { targets, .. } => Some(targets),
            _ => None,
        }
    }

    /// The 32-hex shape identity this op addresses, if any — the one thing
    /// [`crate::engine::Engine::apply_transaction`] must resolve against
    /// the document *before* applying anything (DM-REQ-17's "targets
    /// resolve" pre-validation).
    pub(crate) fn shape_hex(&self) -> Option<&str> {
        match self {
            TxnOp::SetRunText { shape_hex, .. }
            | TxnOp::SetShapeTransform { shape_hex, .. }
            | TxnOp::DeleteShape { shape_hex, .. }
            | TxnOp::SetRunStyle { shape_hex, .. }
            | TxnOp::SetRunAttr { shape_hex, .. }
            | TxnOp::SetParaAttr { shape_hex, .. }
            | TxnOp::SetBodyAttr { shape_hex, .. }
            | TxnOp::SetLineAttr { shape_hex, .. }
            | TxnOp::SetShapeSoftEdge { shape_hex, .. }
            | TxnOp::SetPictureCrop { shape_hex, .. }
            | TxnOp::SetShapeAlpha { shape_hex, .. }
            | TxnOp::SetShapeAdjust { shape_hex, .. }
            | TxnOp::SetShapeIdentity { shape_hex, .. }
            | TxnOp::SetShapeGeometry { shape_hex, .. }
            | TxnOp::SetShapeGradient { shape_hex, .. }
            | TxnOp::SetShapePictureFill { shape_hex, .. }
            | TxnOp::SetParagraphAlign { shape_hex, .. }
            | TxnOp::SetShapeFill { shape_hex, .. }
            | TxnOp::ReorderShapeZ { shape_hex, .. }
            | TxnOp::DuplicateShape { shape_hex, .. }
            | TxnOp::SetShapeLine { shape_hex, .. }
            | TxnOp::InsertParagraph { shape_hex, .. }
            | TxnOp::DeleteParagraph { shape_hex, .. }
            | TxnOp::InsertRun { shape_hex, .. }
            | TxnOp::DeleteRun { shape_hex, .. }
            | TxnOp::SplitRun { shape_hex, .. }
            | TxnOp::SetRunHyperlink { shape_hex, .. }
            | TxnOp::SetParagraphBullet { shape_hex, .. }
            | TxnOp::SetShapeShadow { shape_hex, .. }
            | TxnOp::UngroupShapes { shape_hex, .. } => Some(shape_hex),
            TxnOp::ResetAll
            | TxnOp::Undo
            | TxnOp::Redo
            | TxnOp::AddShape { .. }
            | TxnOp::AddPicture { .. }
            | TxnOp::GroupShapes { .. }
            | TxnOp::SetSlideBackground { .. }
            | TxnOp::AddTitle { .. }
            | TxnOp::AddSlide
            | TxnOp::DeleteSlide { .. }
            | TxnOp::ReorderSlide { .. }
            | TxnOp::DuplicateSlide { .. }
            | TxnOp::SetSlideSize { .. }
            | TxnOp::SetTheme { .. }
            | TxnOp::SetSlideHidden { .. }
            | TxnOp::SetSlideName { .. }
            | TxnOp::SetSlideTransition { .. }
            | TxnOp::SetSlideNotes { .. }
            | TxnOp::ArrangeShapes { .. } => None,
        }
    }
}

/// [`NewShapeSpec`]'s fields as one comparable tuple — the same shape
/// [`transform_fields`] takes for [`ShapeTransformEdit`], and for the same
/// reason: the type comes from `xenon-model` without `PartialEq`, and
/// adding one there to serve this module's test assertions would be the
/// worse trade. Total over every field, so this is the equality a derive
/// would have produced.
type NewShapeFields = (
    &'static str,
    (i64, i64),
    (i64, i64),
    Option<String>,
    Option<String>,
);

fn new_shape_fields(spec: &NewShapeSpec) -> NewShapeFields {
    (
        shape_kind_name(spec.kind),
        spec.off,
        spec.ext,
        spec.text.clone(),
        spec.name.clone(),
    )
}

/// [`RunStyleEdit`]'s five public fields as one comparable tuple — the
/// same device [`transform_fields`] and [`new_shape_fields`] already use,
/// and for the same reason: the type comes from `xenon-model` without
/// `PartialEq`.
type RunStyleFields = (
    Option<(u8, u8, u8)>,
    Option<bool>,
    Option<bool>,
    Option<bool>,
    Option<i32>,
);

fn run_style_fields(edit: &RunStyleEdit) -> RunStyleFields {
    (
        edit.color_rgb,
        edit.bold,
        edit.italic,
        edit.underline,
        edit.size_centipt,
    )
}

/// [`ShapeFillEdit`] as one comparable value. `Solid` compares by its
/// normalized hex; `None` compares equal only to itself.
fn fill_fields(fill: &ShapeFillEdit) -> Option<String> {
    match fill {
        ShapeFillEdit::Solid { rgb_hex } => Some(rgb_hex.clone()),
        ShapeFillEdit::None => None,
    }
}

/// [`ZOrderMove`] back to the spelling this grammar accepts. Exhaustive by
/// construction, so a new variant in `xenon-model` fails to compile here
/// until this grammar decides what to call it.
fn z_name(direction: ZOrderMove) -> &'static str {
    match direction {
        ZOrderMove::Forward => "forward",
        ZOrderMove::Backward => "backward",
        ZOrderMove::ToFront => "front",
        ZOrderMove::ToBack => "back",
    }
}

/// [`NewShapeKind`] back to the lowercase spelling this grammar accepts.
/// Exhaustive by construction: a new variant in `xenon-model` fails to
/// compile here until this grammar decides what to call it, which is the
/// point.
fn shape_kind_name(kind: NewShapeKind) -> &'static str {
    match kind {
        NewShapeKind::TextBox => "textbox",
        NewShapeKind::Rectangle => "rectangle",
        NewShapeKind::Ellipse => "ellipse",
        NewShapeKind::Line => "line",
    }
}

/// `{"op_set_version":"0.2","supported_ops":["set_run_text",...]}` — the
/// same "tell the caller what *is* accepted" detail shape
/// [`crate::model_view::unknown_kind_error`] already established for query
/// kinds, carrying [`OP_SET_VERSION`] alongside the list.
///
/// **The version travels with the list because this is the negotiation
/// surface.** An integrator that sends an op this build does not have
/// learns two things from one refusal: which ops exist, and which revision
/// of the set answered. Without the version, a caller comparing two
/// deployments could see two different lists and have no way to say which
/// is newer. It is also, concretely, what keeps `OP_SET_VERSION` from
/// being a constant that only the documentation and a test ever read —
/// a version nobody can observe is not a version.
fn supported_ops_detail() -> String {
    let items: Vec<String> = SUPPORTED_OPS.iter().map(|op| json_string(op)).collect();
    format!(
        "{{\"op_set_version\":{},\"supported_ops\":[{}]}}",
        json_string(OP_SET_VERSION),
        items.join(",")
    )
}

/// A malformed transaction envelope: `E_INVALID_ARG` (App. L C.6.4 /
/// SPEC-07 §Security's "every argument validated pre-dispatch").
pub(crate) fn invalid_arg(reason: &str) -> XnError {
    XnError::with_details(
        XnCode::InvalidArg,
        STAGE,
        format!("malformed apply_transaction txn_json: {reason}"),
        &supported_ops_detail(),
    )
}

/// A well-formed op the engine **refuses**: `E_MUTATION_REJECTED`
/// (catalog code 8), carrying DM-REQ-17's "per-op errors" as
/// `details.errors[]`.
///
/// The array is plural because the spec's wording is, and singular in
/// practice because this implementation short-circuits on the first
/// refusal rather than collecting every op's verdict. Stated here rather
/// than hidden: a caller must not read a one-entry array as "exactly one
/// op was wrong", only as "this op was refused, and nothing was applied".
/// A later slice that collects all verdicts fills the same array shape
/// without a schema change.
pub(crate) fn rejected(op_index: usize, op: &str, target: Option<&str>, reason: &str) -> XnError {
    let target_field = target.map_or_else(|| String::from("null"), json_string);
    let details = format!(
        "{{\"errors\":[{{\"op_index\":{op_index},\"op\":{},\"target\":{target_field},\"reason\":{}}}]}}",
        json_string(op),
        json_string(reason),
    );
    XnError::with_details(
        XnCode::MutationRejected,
        STAGE,
        format!("transaction rejected at ops[{op_index}] ({op}): {reason}"),
        &details,
    )
}

/// The one genuine "recognized by the spec's own wording, not implemented
/// by this slice" case in this grammar, and the reason it is its own
/// function with its own message rather than folded into the generic
/// malformed-target error.
///
/// App. L C.2's op table describes `set_run_text`'s `target` as a "run
/// ObjectId" — i.e. the single 32-hex value
/// `xenon_model::object_id::ObjectId::run_id` derives — while SPEC-07
/// §"Interfaces"'s own worked example for the same op writes
/// `"target":"<hex-id>:p0:r0"`, the shape-plus-indexes composite. This
/// slice implements the composite form, because it is the only one it can
/// resolve: `ObjectId` is a one-way SHA-256 derivation (`ObjectId::
/// from_key`), so recovering `(part, shape, paragraph, run)` from a bare
/// run id means deriving `run_id(p, r)` for every run of every shape of
/// every slide and comparing — a whole-document run index this `Engine`
/// does not build for anything else. Rather than answer such a target with
/// a misleading "malformed" or "no such object", it gets this distinct
/// message; the catalog code is the same `E_INVALID_ARG` (API-REQ-25
/// freezes the fifteen codes, and no `E_NOT_IMPLEMENTED` exists), exactly
/// as `model_view`'s recognized-but-unimplemented query kinds share
/// `E_QUERY` with unknown ones and differ only in the message.
fn bare_object_id_target_error(target: &str) -> XnError {
    XnError::with_details(
        XnCode::InvalidArg,
        STAGE,
        format!(
            "target {target:?} is a bare 32-hex ObjectId; that is App. L C.2's \
             \"run ObjectId\" reading of this field and is recognized but not \
             resolvable by this Engine slice (ObjectId derivation is one-way and \
             no run-level reverse index exists) — use SPEC-07's own composite \
             form \"<shape-object-id-hex>:p<paragraph>:r<run>\" instead"
        ),
        "{\"expected_target_form\":\"<shape-object-id-hex>:p<paragraph>:r<run>\"}",
    )
}

/// Parse and validate `txn_json` into the ops to apply, in order.
///
/// Grammar (DM-REQ-17 / App. E `transaction.schema.json`):
/// `{"ops":[{"<op_name>":{...}}, ...]}`. Each element of `ops` is an
/// object with **exactly one** key, the op name; its value is that op's
/// field object. `reset_all` must be the transaction's sole op.
///
/// # Errors
/// `E_INVALID_ARG` for any envelope/type/name problem, `E_MUTATION_REJECTED`
/// for a value that violates one of DM-REQ-17's own stated constraints —
/// see this module's doc comment for the full split. Target *resolution*
/// is not checked here (this module never sees the document); that is
/// [`crate::engine::Engine::apply_transaction`]'s own pre-apply pass.
pub(crate) fn parse_transaction(txn_json: &str) -> Result<Vec<TxnOp>, XnError> {
    let fields = object_fields(txn_json).map_err(|e| invalid_arg(&e))?;
    let raw_ops =
        last_field(&fields, "ops").ok_or_else(|| invalid_arg("txn_json has no \"ops\" field"))?;
    let elements = array_elements(raw_ops)
        .map_err(|e| invalid_arg(&format!("\"ops\" must be a JSON array: {e}")))?;
    let mut ops = Vec::with_capacity(elements.len());
    for (index, element) in elements.iter().enumerate() {
        ops.push(parse_op(index, element)?);
    }
    // DM-REQ-17: `reset_all` is the "sole op in its transaction". A
    // transaction that mixes it with edits has no defined meaning (does
    // the reset undo the edits beside it, or precede them?), so it is
    // refused rather than resolved by implementation accident.
    if let Some(index) = ops.iter().position(|op| matches!(op, TxnOp::ResetAll)) {
        if ops.len() > 1 {
            return Err(rejected(
                index,
                "reset_all",
                None,
                "reset_all must be the sole op in its transaction (DM-REQ-17)",
            ));
        }
    }
    // `undo` and `redo` move the whole document to another version of
    // itself, for the same reason as `reset_all`: beside other edits, it
    // would be undefined which came first.
    if let Some(index) = ops
        .iter()
        .position(|op| matches!(op, TxnOp::Undo | TxnOp::Redo))
    {
        if ops.len() > 1 {
            let name = ops[index].name();
            return Err(rejected(
                index,
                name,
                None,
                &format!("{name} must be the sole op in its transaction"),
            ));
        }
    }
    Ok(ops)
}

/// The longest `undo_group` accepted: a key, not a document.
pub(crate) const MAX_UNDO_GROUP_CHARS: usize = 200;

/// The envelope's optional `undo_group`: consecutive transactions carrying
/// the same one are a single step for `undo` (a burst of typing, or one
/// action the caller has to send in two halves). Absent or `null` is no
/// group: the transaction is a step of its own.
///
/// # Errors
/// `E_INVALID_ARG` when it is present and not a string of 1 to
/// [`MAX_UNDO_GROUP_CHARS`] characters.
pub(crate) fn parse_undo_group(txn_json: &str) -> Result<Option<String>, XnError> {
    let fields = object_fields(txn_json).map_err(|e| invalid_arg(&e))?;
    let Some(raw) = last_field(&fields, "undo_group") else {
        return Ok(None);
    };
    if raw.trim() == "null" {
        return Ok(None);
    }
    let chars: Vec<char> = raw.chars().collect();
    let group = parse_string(&chars, 0)
        .map(|(value, _)| value)
        .map_err(|_| invalid_arg("\"undo_group\" must be a JSON string"))?;
    let count = group.chars().count();
    if count == 0 || count > MAX_UNDO_GROUP_CHARS {
        return Err(invalid_arg(&format!(
            "\"undo_group\" must be 1 to {MAX_UNDO_GROUP_CHARS} characters, not {count}"
        )));
    }
    Ok(Some(group))
}

/// One `ops[]` element: an object naming exactly one op.
fn parse_op(index: usize, element: &str) -> Result<TxnOp, XnError> {
    let fields = object_fields(element)
        .map_err(|e| invalid_arg(&format!("ops[{index}] must be a JSON object: {e}")))?;
    let [(name, body)] = &fields[..] else {
        return Err(invalid_arg(&format!(
            "ops[{index}] must name exactly one op, but names {}",
            fields.len()
        )));
    };
    match name.as_str() {
        "set_run_text" => parse_set_run_text(index, body),
        "set_shape_transform" => parse_set_shape_transform(index, body),
        "add_shape" => parse_add_shape(index, body),
        "add_picture" => parse_add_picture(index, body),
        "delete_shape" => parse_delete_shape(index, body),
        "set_run_style" => parse_set_run_style(index, body),
        "set_run_strike" => parse_set_run_attr(index, body, RunAttrOp::Strike),
        "set_run_caps" => parse_set_run_attr(index, body, RunAttrOp::Caps),
        "set_run_spacing" => parse_set_run_attr(index, body, RunAttrOp::Spacing),
        "set_run_baseline" => parse_set_run_attr(index, body, RunAttrOp::Baseline),
        "set_paragraph_level" => parse_set_para_attr(index, body, ParaAttrOp::Level),
        "set_paragraph_indent" => parse_set_para_attr(index, body, ParaAttrOp::Indent),
        "set_paragraph_direction" => parse_set_para_attr(index, body, ParaAttrOp::Direction),
        "set_shape_text_anchor" => parse_set_body_attr(index, body, BodyAttrOp::Anchor),
        "set_shape_text_wrap" => parse_set_body_attr(index, body, BodyAttrOp::Wrap),
        "set_shape_text_inset" => parse_set_body_attr(index, body, BodyAttrOp::Inset),
        "set_run_font" => parse_set_run_attr(index, body, RunAttrOp::Font),
        "set_run_highlight" => parse_set_run_attr(index, body, RunAttrOp::Highlight),
        "set_shape_gradient" => parse_set_shape_gradient(index, body),
        "set_shape_picture_fill" => parse_set_shape_picture_fill(index, body),
        "set_paragraph_line_spacing" => parse_set_para_attr(index, body, ParaAttrOp::LineSpacing),
        "set_paragraph_space_before" => parse_set_para_attr(index, body, ParaAttrOp::SpaceBefore),
        "set_paragraph_space_after" => parse_set_para_attr(index, body, ParaAttrOp::SpaceAfter),
        "set_shape_text_vertical" => parse_set_body_attr(index, body, BodyAttrOp::Vertical),
        "set_shape_autofit" => parse_set_body_attr(index, body, BodyAttrOp::Autofit),
        "set_run_underline" => parse_set_run_attr(index, body, RunAttrOp::Underline),
        "set_run_language" => parse_set_run_attr(index, body, RunAttrOp::Language),
        "set_shape_line_dash" => parse_set_line_attr(index, body, LineAttrOp::Dash),
        "set_shape_line_cap" => parse_set_line_attr(index, body, LineAttrOp::Cap),
        "set_shape_line_join" => parse_set_line_attr(index, body, LineAttrOp::Join),
        "set_shape_line_arrows" => parse_set_line_attr(index, body, LineAttrOp::Arrows),
        "set_shape_geometry" => parse_set_shape_geometry(index, body),
        "set_shape_adjust" => parse_set_shape_adjust(index, body),
        "set_shape_soft_edge" => parse_set_shape_soft_edge(index, body),
        "set_picture_crop" => parse_set_picture_crop(index, body),
        "set_slide_size" => parse_set_slide_size(index, body),
        "set_theme" => parse_set_theme(index, body),
        "set_slide_hidden" => parse_set_slide_hidden(index, body),
        "set_slide_name" => parse_set_slide_name(index, body),
        "set_shape_name" => parse_set_shape_identity(index, body, IdentityOp::Name),
        "set_shape_alt_text" => parse_set_shape_identity(index, body, IdentityOp::AltText),
        "set_shape_hidden" => parse_set_shape_identity(index, body, IdentityOp::Hidden),
        "set_shape_fill_alpha" => parse_set_shape_alpha(index, body, AlphaTarget::Fill),
        "set_shape_line_alpha" => parse_set_shape_alpha(index, body, AlphaTarget::Line),
        "set_slide_transition" => parse_set_slide_transition(index, body),
        "set_slide_advance" => parse_set_slide_advance(index, body),
        "set_slide_notes" => parse_set_slide_notes(index, body),
        "align_shapes" => parse_align_shapes(index, body),
        "distribute_shapes" => parse_distribute_shapes(index, body),
        "set_paragraph_bullet_size" => parse_set_para_attr(index, body, ParaAttrOp::BulletSize),
        "set_paragraph_bullet_color" => parse_set_para_attr(index, body, ParaAttrOp::BulletColor),
        "set_paragraph_bullet_font" => parse_set_para_attr(index, body, ParaAttrOp::BulletFont),
        "set_shape_text_columns" => parse_set_body_attr(index, body, BodyAttrOp::Columns),
        "set_shape_text_anchor_center" => {
            parse_set_body_attr(index, body, BodyAttrOp::AnchorCenter)
        }
        "delete_slide" => parse_delete_slide(index, body),
        "reorder_slide" => parse_reorder_slide(index, body),
        "duplicate_slide" => parse_duplicate_slide(index, body),
        "set_paragraph_align" => parse_set_paragraph_align(index, body),
        "set_shape_fill" => parse_set_shape_fill(index, body),
        "reorder_shape_z" => parse_reorder_shape_z(index, body),
        "duplicate_shape" => parse_duplicate_shape(index, body),
        "set_shape_line" => parse_set_shape_line(index, body),
        "insert_paragraph" => parse_insert_paragraph(index, body),
        "delete_paragraph" => parse_delete_paragraph(index, body),
        "insert_run" => parse_insert_run(index, body),
        "delete_run" => parse_delete_run(index, body),
        "split_run" => parse_split_run(index, body),
        "set_run_hyperlink" => parse_set_run_hyperlink(index, body),
        "set_paragraph_bullet" => parse_set_paragraph_bullet(index, body),
        "set_shape_shadow" => parse_set_shape_shadow(index, body),
        "group_shapes" => parse_group_shapes(index, body),
        "ungroup_shapes" => parse_ungroup_shapes(index, body),
        "set_slide_background" => parse_set_slide_background(index, body),
        "add_title" => parse_add_title(index, body),
        "add_slide" => {
            // No fields, but still an object -- the same rule `reset_all`
            // follows, and for the same reason: `{"add_slide":true}` is a
            // typo, not a request.
            object_fields(body).map_err(|e| {
                invalid_arg(&format!(
                    "ops[{index}].add_slide must be a JSON object: {e}"
                ))
            })?;
            Ok(TxnOp::AddSlide)
        }
        "reset_all" => {
            // The value carries no fields (DM-REQ-17), but it must still
            // *be* an object: `{"reset_all":{}}`. Any field inside is
            // ignored under API-REQ-28, the same as every other op's
            // unknown fields.
            object_fields(body).map_err(|e| {
                invalid_arg(&format!(
                    "ops[{index}].reset_all must be a JSON object: {e}"
                ))
            })?;
            Ok(TxnOp::ResetAll)
        }
        "undo" | "redo" => {
            // No fields; an object all the same, as `reset_all`.
            object_fields(body).map_err(|e| {
                invalid_arg(&format!("ops[{index}].{name} must be a JSON object: {e}"))
            })?;
            Ok(if name == "undo" {
                TxnOp::Undo
            } else {
                TxnOp::Redo
            })
        }
        other => Err(invalid_arg(&format!(
            "ops[{index}] names unknown op {other:?}"
        ))),
    }
}

fn parse_set_run_text(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_run_text", body)?;
    let target = required_string(index, "set_run_text", &fields, "target")?;
    let text = required_string(index, "set_run_text", &fields, "text")?;
    if text.chars().count() > MAX_RUN_TEXT_CHARS {
        return Err(rejected(
            index,
            "set_run_text",
            Some(&target),
            &format!(
                "text is {} chars, over DM-REQ-17's {MAX_RUN_TEXT_CHARS}-char ceiling",
                text.chars().count()
            ),
        ));
    }
    let (shape_hex, paragraph, run) = parse_run_target(&target)?;
    Ok(TxnOp::SetRunText {
        target,
        shape_hex,
        paragraph,
        run,
        text,
    })
}

fn parse_set_shape_transform(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_shape_transform", body)?;
    let target = required_string(index, "set_shape_transform", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    let edit = ShapeTransformEdit {
        off: pair_field(index, "set_shape_transform", &fields, "off_emu", "x", "y")?,
        ext: pair_field(index, "set_shape_transform", &fields, "ext_emu", "cx", "cy")?,
        rot_60kdeg: integer_field(index, "set_shape_transform", &fields, "rot_60kdeg")?
            .map(|v| {
                i32::try_from(v).map_err(|_| {
                    invalid_arg(&format!(
                        "ops[{index}].set_shape_transform.rot_60kdeg {v} is outside i32"
                    ))
                })
            })
            .transpose()?,
        flip_h: bool_field(index, "set_shape_transform", &fields, "flip_h")?,
        flip_v: bool_field(index, "set_shape_transform", &fields, "flip_v")?,
    };
    if let Some((cx, cy)) = edit.ext {
        for (label, value) in [("cx", cx), ("cy", cy)] {
            if value <= 0 || value > MAX_EXTENT_EMU {
                return Err(rejected(
                    index,
                    "set_shape_transform",
                    Some(&target),
                    &format!(
                        "ext_emu.{label} = {value} is outside DM-REQ-17's 0 < c <= {MAX_EXTENT_EMU}"
                    ),
                ));
            }
        }
    }
    if edit.is_empty() {
        return Err(rejected(
            index,
            "set_shape_transform",
            Some(&target),
            "names no field to change (off_emu/ext_emu/rot_60kdeg/flip_h/flip_v \
             are each optional, but at least one is required)",
        ));
    }
    Ok(TxnOp::SetShapeTransform {
        target,
        shape_hex,
        edit,
    })
}

/// `add_shape{slide, kind, off_emu:{x,y}, ext_emu:{cx,cy}, text?, name?}`.
///
/// **Both `off_emu` and `ext_emu` are required here**, where
/// `set_shape_transform` has them optional — and that asymmetry is the
/// grammar tracking a real difference rather than an inconsistency. An
/// edit may legitimately change position without touching size; a
/// *creation* has no prior value for an omitted field to fall back to, so
/// there is nothing sensible to default to and
/// [`xenon_model::edit::NewShapeSpec`] accordingly takes both as plain
/// tuples rather than `Option`s. Inventing a default extent here (a
/// "reasonable" box?) would put a made-up number into the document.
///
/// `ext_emu` is held to DM-REQ-17's own `0 < c <= 2^40` rule — the same
/// ceiling and the same *strictly positive* floor `set_shape_transform`
/// enforces. Note that the write primitive itself only rejects *negative*
/// extents, so a zero-extent shape would pass it; this grammar is the
/// stricter of the two deliberately, because DM-REQ-17's rule is the one a
/// transaction is written against.
///
/// `text` is held to the same 100k-char ceiling `set_run_text` is, for the
/// obvious reason that it becomes exactly such a run.
fn parse_add_shape(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "add_shape", body)?;

    let slide = integer_field(index, "add_shape", &fields, "slide")?
        .ok_or_else(|| invalid_arg(&format!("ops[{index}].add_shape has no \"slide\" field")))?;
    let slide = u32::try_from(slide).map_err(|_| {
        invalid_arg(&format!(
            "ops[{index}].add_shape.slide {slide} is not a 0-based slide index"
        ))
    })?;

    let kind_name = required_string(index, "add_shape", &fields, "kind")?;
    let kind = match kind_name.as_str() {
        "textbox" => NewShapeKind::TextBox,
        "rectangle" => NewShapeKind::Rectangle,
        "ellipse" => NewShapeKind::Ellipse,
        "line" => NewShapeKind::Line,
        other => {
            return Err(XnError::with_details(
                XnCode::InvalidArg,
                STAGE,
                format!("ops[{index}].add_shape.kind {other:?} is not a supported shape kind"),
                &supported_shape_kinds_detail(),
            ))
        }
    };
    let is_line = matches!(kind, NewShapeKind::Line);

    let off = required_pair(index, "add_shape", &fields, "off_emu", "x", "y")?;
    let ext = required_pair(index, "add_shape", &fields, "ext_emu", "cx", "cy")?;
    for (label, value) in [("cx", ext.0), ("cy", ext.1)] {
        // A line's box may be flat: a perfectly horizontal line has no
        // height and a vertical one no width. For every other kind a zero
        // extent is a shape nobody can see or select.
        let too_small = if is_line { value < 0 } else { value <= 0 };
        if too_small || value > MAX_EXTENT_EMU {
            return Err(rejected(
                index,
                "add_shape",
                None,
                &format!(
                    "ext_emu.{label} = {value} is outside DM-REQ-17's 0 < c <= {MAX_EXTENT_EMU}"
                ),
            ));
        }
    }
    if is_line && ext == (0, 0) {
        return Err(rejected(
            index,
            "add_shape",
            None,
            "a line needs some length: ext_emu.cx and ext_emu.cy are both 0",
        ));
    }

    let text = optional_string(index, "add_shape", &fields, "text")?;
    if is_line && text.is_some() {
        // Refused rather than dropped: a connector has no text body, and a
        // request that names text and gets none back was silently changed.
        return Err(rejected(
            index,
            "add_shape",
            None,
            "a line cannot hold text; leave \"text\" out, or add a text box beside it",
        ));
    }
    if let Some(text) = text.as_deref() {
        if text.chars().count() > MAX_RUN_TEXT_CHARS {
            return Err(rejected(
                index,
                "add_shape",
                None,
                &format!(
                    "text is {} chars, over DM-REQ-17's {MAX_RUN_TEXT_CHARS}-char ceiling",
                    text.chars().count()
                ),
            ));
        }
    }
    let name = optional_string(index, "add_shape", &fields, "name")?;

    Ok(TxnOp::AddShape {
        slide,
        spec: NewShapeSpec {
            kind,
            off,
            ext,
            text,
            name,
        },
    })
}

/// `delete_shape{target}` — the same bare shape-`ObjectId` target grammar
/// `set_shape_transform` uses, and deliberately nothing more. Deletion
/// takes no options: there is no partial deletion to express, and a
/// `cascade`/`recursive` flag would be promising reference cleanup the
/// write primitive explicitly does not do (see
/// [`xenon_model::edit::delete_shape_and_reserialize`]'s own "No cascading
/// reference cleanup" scope note).
/// `add_picture{slide, off_emu, ext_emu, format, image_base64, name?,
/// rot_60kdeg?, flip_h?, flip_v?}`: the frame as `a:xfrm` spells it, the
/// turn in `0..21600000`.
/// The frame is required and positive both ways, as `add_shape`'s is for
/// anything but a line; the image is checked for size by the write
/// primitive.
fn parse_add_picture(index: usize, body: &str) -> Result<TxnOp, XnError> {
    const OP: &str = "add_picture";
    let fields = op_body_fields(index, OP, body)?;
    let slide = integer_field(index, OP, &fields, "slide")?
        .ok_or_else(|| invalid_arg(&format!("ops[{index}].{OP} has no \"slide\" field")))?;
    let slide = u32::try_from(slide).map_err(|_| {
        invalid_arg(&format!(
            "ops[{index}].{OP}.slide {slide} is not a 0-based slide index"
        ))
    })?;
    let off = required_pair(index, OP, &fields, "off_emu", "x", "y")?;
    let ext = required_pair(index, OP, &fields, "ext_emu", "cx", "cy")?;
    for (label, value) in [("cx", ext.0), ("cy", ext.1)] {
        if value <= 0 || value > MAX_EXTENT_EMU {
            return Err(rejected(
                index,
                OP,
                None,
                &format!(
                    "ext_emu.{label} = {value} is outside DM-REQ-17's 0 < c <= {MAX_EXTENT_EMU}"
                ),
            ));
        }
    }
    let format_word = required_string(index, OP, &fields, "format")?;
    let format = match format_word.to_ascii_lowercase().as_str() {
        "png" => ImageFormat::Png,
        "jpeg" | "jpg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "bmp" => ImageFormat::Bmp,
        "tiff" | "tif" => ImageFormat::Tiff,
        other => {
            return Err(rejected(
                index,
                OP,
                None,
                &format!(
                    "format {other:?} is not one of \"png\", \"jpeg\", \"gif\", \"bmp\", \"tiff\""
                ),
            ))
        }
    };
    let encoded = required_string(index, OP, &fields, "image_base64")?;
    let image = decode_base64(&encoded).map_err(|e| {
        invalid_arg(&format!(
            "ops[{index}].{OP}.image_base64 is not valid base64: {e}"
        ))
    })?;
    let name = optional_string(index, OP, &fields, "name")?;
    let rot = integer_field(index, OP, &fields, "rot_60kdeg")?.unwrap_or(0);
    if !(0..21_600_000).contains(&rot) {
        return Err(rejected(
            index,
            OP,
            None,
            &format!("rot_60kdeg = {rot} is outside 0..21600000 (a whole turn)"),
        ));
    }
    Ok(TxnOp::AddPicture {
        slide,
        spec: xenon_model::edit::NewPictureSpec {
            off,
            ext,
            rot_60kdeg: i32::try_from(rot).unwrap_or(0),
            flip_h: bool_field(index, OP, &fields, "flip_h")?.unwrap_or(false),
            flip_v: bool_field(index, OP, &fields, "flip_v")?.unwrap_or(false),
            name,
        },
        image,
        format,
    })
}

fn parse_delete_shape(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "delete_shape", body)?;
    let target = required_string(index, "delete_shape", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    Ok(TxnOp::DeleteShape { target, shape_hex })
}

/// `{"supported_shape_kinds":[...]}` — the same "tell the caller what *is*
/// accepted" detail shape [`supported_ops_detail`] uses for op names.
fn supported_shape_kinds_detail() -> String {
    let items: Vec<String> = SUPPORTED_SHAPE_KINDS
        .iter()
        .map(|k| json_string(k))
        .collect();
    format!("{{\"supported_shape_kinds\":[{}]}}", items.join(","))
}

/// `set_run_style{target:"<hex>:p<N>:r<M>", bold?, italic?, underline?,
/// size_centipt?, color_rgb?}`.
///
/// **At least one field is required**, and an all-absent edit is an
/// `E_MUTATION_REJECTED` rather than a silent success — the same rule and
/// the same reasoning `set_shape_transform` already applies to its own
/// five optional fields.
///
/// `color_rgb` is six hex digits (`"RRGGBB"`), the spelling every other
/// colour in this grammar and in `xenon_model::edit` uses; a `#` prefix is
/// rejected rather than stripped, because accepting two spellings for one
/// value is how a caller ends up unsure which is canonical.
///
/// `size_centipt` is centipoints (1800 = 18pt), matching
/// `model_view`'s own `sz_centipt` field so a caller can read a size and
/// write it back without converting.
fn parse_set_run_style(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_run_style", body)?;
    let target = required_string(index, "set_run_style", &fields, "target")?;
    let (shape_hex, paragraph, run) = parse_run_target(&target)?;

    let size_centipt = match integer_field(index, "set_run_style", &fields, "size_centipt")? {
        None => None,
        Some(v) => Some(i32::try_from(v).map_err(|_| {
            rejected(
                index,
                "set_run_style",
                Some(&target),
                &format!("size_centipt {v} is outside i32"),
            )
        })?),
    };

    let color_rgb = match optional_string(index, "set_run_style", &fields, "color_rgb")? {
        None => None,
        Some(hex) => Some(parse_rgb_triplet(index, "set_run_style", &target, &hex)?),
    };

    let edit = RunStyleEdit {
        color_rgb,
        bold: bool_field(index, "set_run_style", &fields, "bold")?,
        italic: bool_field(index, "set_run_style", &fields, "italic")?,
        underline: bool_field(index, "set_run_style", &fields, "underline")?,
        size_centipt,
        // Not this op's business. The four `a:rPr` attributes below are
        // each their own op (`RunAttrOp`), sharing this orchestrator but
        // not this op's field list -- so `set_run_style` keeps meaning
        // exactly the five properties it has always meant, and a caller
        // reading its refusal message is not told about fields it does
        // not accept.
        ..RunStyleEdit::default()
    };
    if edit.is_empty() {
        return Err(rejected(
            index,
            "set_run_style",
            Some(&target),
            "names no field to change (bold/italic/underline/size_centipt/color_rgb \
             are each optional, but at least one is required)",
        ));
    }
    Ok(TxnOp::SetRunStyle {
        target,
        shape_hex,
        paragraph,
        run,
        edit,
    })
}

/// The four `a:rPr` attribute ops, parsed through one function because
/// they differ only in which field they read:
///
/// * `set_run_strike{target, strike:"none"|"single"|"double"}`
/// * `set_run_caps{target, caps:"none"|"small"|"all"}`
/// * `set_run_spacing{target, spacing_centipt}`
/// * `set_run_baseline{target, baseline_pct1000}`
///
/// Each takes the same composite run target as `set_run_text`, and each
/// REQUIRES its own value field: unlike `set_run_style`, where five
/// optional fields make "at least one" the only sensible rule, an op named
/// after a single property that was handed no value has named nothing to
/// do, so it is refused rather than silently succeeding.
///
/// **The two vocabularies are spelled for callers, not for ECMA.**
/// `strike` takes `none`/`single`/`double`, not ECMA's own
/// `noStrike`/`sngStrike`/`dblStrike`, matching how `set_run_style`
/// already exposes `underline` as a plain boolean rather than
/// `ST_TextUnderlineType`'s eighteen spellings. The document still
/// receives the ECMA spelling; the grammar is the part that is readable.
///
/// `spacing_centipt` and `baseline_pct1000` carry their units in their
/// names, and both accept negative values -- that is what makes them
/// useful (tightened tracking, subscript) rather than an error to catch.
fn parse_set_run_attr(index: usize, body: &str, op: RunAttrOp) -> Result<TxnOp, XnError> {
    let name = op.name();
    let fields = op_body_fields(index, name, body)?;
    let target = required_string(index, name, &fields, "target")?;
    let (shape_hex, paragraph, run) = parse_run_target(&target)?;

    // One i32 field reader, shared by the two magnitude ops. Neither has a
    // range to enforce beyond the type: ECMA bounds neither `@spc` nor
    // `@baseline`, and clamping a value a caller deliberately asked for
    // would be inventing a limit the format does not have.
    let magnitude = |field: &str| -> Result<i32, XnError> {
        let raw = integer_field(index, name, &fields, field)?.ok_or_else(|| {
            rejected(
                index,
                name,
                Some(&target),
                &format!("names no {field} to set ({field} is required)"),
            )
        })?;
        i32::try_from(raw).map_err(|_| {
            rejected(
                index,
                name,
                Some(&target),
                &format!("{field} {raw} is outside i32"),
            )
        })
    };

    let mut edit = RunStyleEdit::default();
    match op {
        RunAttrOp::Strike => {
            let word = required_string(index, name, &fields, "strike")?;
            edit.strike = Some(match word.as_str() {
                "none" => StrikeKind::NoStrike,
                "single" => StrikeKind::SingleStrike,
                "double" => StrikeKind::DoubleStrike,
                other => {
                    return Err(rejected(
                        index,
                        name,
                        Some(&target),
                        &format!("strike {other:?} is not one of \"none\", \"single\", \"double\""),
                    ))
                }
            });
        }
        RunAttrOp::Caps => {
            let word = required_string(index, name, &fields, "caps")?;
            edit.caps = Some(match word.as_str() {
                "none" => CapsKind::None,
                "small" => CapsKind::Small,
                "all" => CapsKind::All,
                other => {
                    return Err(rejected(
                        index,
                        name,
                        Some(&target),
                        &format!("caps {other:?} is not one of \"none\", \"small\", \"all\""),
                    ))
                }
            });
        }
        RunAttrOp::Spacing => edit.tracking_centipt = Some(magnitude("spacing_centipt")?),
        RunAttrOp::Baseline => edit.baseline_pct1000 = Some(magnitude("baseline_pct1000")?),
        RunAttrOp::Font => {
            let typeface = required_string(index, name, &fields, "typeface")?;
            // An empty typeface would author `<a:latin typeface=""/>`,
            // which is well-formed and meaningless -- a caller asking to
            // set a font has not named one, so say so rather than write it.
            if typeface.is_empty() {
                return Err(rejected(
                    index,
                    name,
                    Some(&target),
                    "typeface is empty; name a font, or leave the run's own alone",
                ));
            }
            edit.latin_typeface = Some(typeface);
        }
        RunAttrOp::Highlight => {
            // Required but nullable, the distinction `set_run_hyperlink`
            // draws for `url`: `null` removes the highlight, a missing
            // field is a malformed op (`required_string` says so).
            if last_field(&fields, "color_rgb").is_some_and(|raw| raw == "null") {
                edit.highlight_clear = true;
            } else {
                let hex = required_string(index, name, &fields, "color_rgb")?;
                edit.highlight_rgb = Some(parse_rgb_triplet(index, name, &target, &hex)?);
            }
        }
        RunAttrOp::Underline => {
            let word = required_string(index, name, &fields, "underline")?;
            let kind = SUPPORTED_UNDERLINES
                .iter()
                .find(|(spelling, _)| *spelling == word)
                .map(|(_, kind)| *kind)
                .ok_or_else(|| {
                    let names: Vec<&str> = SUPPORTED_UNDERLINES.iter().map(|(n, _)| *n).collect();
                    XnError::with_details(
                        XnCode::InvalidArg,
                        STAGE,
                        format!(
                            "ops[{index}].set_run_underline.underline {word:?} \
                             is not a supported underline style"
                        ),
                        &named_list_detail("supported_underlines", &names),
                    )
                })?;
            edit.underline_kind = Some(kind);
        }
        RunAttrOp::Language => {
            let lang = required_string(index, name, &fields, "lang")?;
            // `ST_Lang` is `xsd:string` -- the format imposes no
            // grammar, so neither does this, beyond refusing the empty
            // string for the reason `set_run_font` refuses an empty
            // typeface: a caller setting a language has not named one.
            if lang.is_empty() {
                return Err(rejected(
                    index,
                    name,
                    Some(&target),
                    "lang is empty; name a language tag such as \"en-GB\", \
                     or leave the run's own alone",
                ));
            }
            edit.lang = Some(lang);
        }
    }

    Ok(TxnOp::SetRunAttr {
        op,
        target,
        shape_hex,
        paragraph,
        run,
        edit,
    })
}

/// The three `a:pPr` attribute ops:
///
/// * `set_paragraph_level{target, level}` — 0-8.
/// * `set_paragraph_indent{target, margin_l_emu?, indent_emu?}` — at
///   least one of the two.
/// * `set_paragraph_direction{target, rtl}` — a boolean.
///
/// Each takes the paragraph target form (`"<hex>:p<N>"`), and each
/// requires its own value, for the same reason the run attribute ops do:
/// an op named after one property that was handed no value has named
/// nothing to do.
///
/// **`level` is range-checked here as well as in the model.** The model's
/// own guard is the one that matters for correctness; this one exists so
/// a caller gets `E_RANGE` at parse time with the op and target named,
/// rather than the same refusal from two layers down.
fn parse_set_para_attr(index: usize, body: &str, op: ParaAttrOp) -> Result<TxnOp, XnError> {
    let name = op.name();
    let fields = op_body_fields(index, name, body)?;
    let target = required_string(index, name, &fields, "target")?;
    let (shape_hex, paragraph) = parse_paragraph_target(&target)?;

    let emu = |field: &str| -> Result<Option<i64>, XnError> {
        integer_field(index, name, &fields, field)
    };

    let mut edit = ParaPropsEdit::default();
    match op {
        ParaAttrOp::Level => {
            let raw = integer_field(index, name, &fields, "level")?.ok_or_else(|| {
                rejected(
                    index,
                    name,
                    Some(&target),
                    "names no level to set (level is required)",
                )
            })?;
            if !(0..=8).contains(&raw) {
                return Err(XnError::new(
                    XnCode::Range,
                    name,
                    format!(
                        "E_RANGE: {name} target {target}: outline level {raw} is outside 0..=8"
                    ),
                ));
            }
            // In 0..=8 by the check above, so the cast cannot truncate.
            edit.level = Some(raw as u8);
        }
        ParaAttrOp::Indent => {
            edit.margin_l = emu("margin_l_emu")?;
            edit.indent = emu("indent_emu")?;
            if edit.margin_l.is_none() && edit.indent.is_none() {
                return Err(rejected(
                    index,
                    name,
                    Some(&target),
                    "names neither margin_l_emu nor indent_emu (both are optional, \
                     but at least one is required)",
                ));
            }
        }
        ParaAttrOp::Direction => {
            edit.rtl = Some(bool_field(index, name, &fields, "rtl")?.ok_or_else(|| {
                rejected(
                    index,
                    name,
                    Some(&target),
                    "names no rtl to set (rtl is required)",
                )
            })?);
        }
        ParaAttrOp::LineSpacing => {
            edit.line_spacing = Some(parse_spacing_value(index, name, &target, &fields)?);
        }
        ParaAttrOp::SpaceBefore => {
            edit.space_before = Some(parse_spacing_value(index, name, &target, &fields)?);
        }
        ParaAttrOp::SpaceAfter => {
            edit.space_after = Some(parse_spacing_value(index, name, &target, &fields)?);
        }
        ParaAttrOp::BulletSize => {
            edit.bullet_size = Some(parse_bullet_size_value(index, name, &target, &fields)?);
        }
        ParaAttrOp::BulletColor => {
            let hex = required_string(index, name, &fields, "color_rgb")?;
            edit.bullet_color = Some(parse_rgb_triplet(index, name, &target, &hex)?);
        }
        ParaAttrOp::BulletFont => {
            let typeface = required_string(index, name, &fields, "typeface")?;
            // Same refusal `set_run_font` gives, and for the same
            // reason: `<a:buFont typeface=""/>` is well-formed and says
            // nothing.
            if typeface.is_empty() {
                return Err(rejected(
                    index,
                    name,
                    Some(&target),
                    "typeface is empty; name a font, or leave the bullet's own alone",
                ));
            }
            edit.bullet_font = Some(typeface);
        }
    }

    Ok(TxnOp::SetParaAttr {
        op,
        target,
        shape_hex,
        paragraph,
        edit,
    })
}

/// `set_shape_picture_fill{target, image_base64, format}`.
///
/// **The image travels base64-encoded inside the transaction**, rather
/// than as a path the engine would read. `xenon-core` does no file IO by
/// design — `Engine::open` takes blobs, not filenames — and giving one
/// op a filesystem reach the rest of the engine does not have would be a
/// larger change than this feature deserves. The caller reads the file;
/// the engine embeds the bytes.
///
/// `format` names one of `png`/`jpeg`/`gif`/`bmp`/`tiff`. It picks both
/// the part extension and the content type, as a pair, so the two
/// cannot disagree. `jpg` is accepted as a spelling of `jpeg` because
/// it is the one every user types; the part is written `.jpeg` either
/// way.
///
/// **The bytes are not validated as an image of that format.** This
/// engine does not decode images, and a corrupt PNG is a problem for
/// whatever renders the deck rather than for the package it sits in --
/// so the claim here is only that the bytes were embedded and declared
/// as asked.
fn parse_set_shape_picture_fill(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_shape_picture_fill", body)?;
    let target = required_string(index, "set_shape_picture_fill", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;

    let format_word = required_string(index, "set_shape_picture_fill", &fields, "format")?;
    let format = match format_word.to_ascii_lowercase().as_str() {
        "png" => ImageFormat::Png,
        "jpeg" | "jpg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "bmp" => ImageFormat::Bmp,
        "tiff" | "tif" => ImageFormat::Tiff,
        other => {
            return Err(rejected(
                index,
                "set_shape_picture_fill",
                Some(&target),
                &format!(
                    "format {other:?} is not one of \"png\", \"jpeg\", \"gif\", \
                     \"bmp\", \"tiff\""
                ),
            ))
        }
    };

    let encoded = required_string(index, "set_shape_picture_fill", &fields, "image_base64")?;
    let image = decode_base64(&encoded).map_err(|e| {
        invalid_arg(&format!(
            "ops[{index}].set_shape_picture_fill.image_base64 is not valid base64: {e}"
        ))
    })?;

    Ok(TxnOp::SetShapePictureFill {
        target,
        shape_hex,
        image,
        format,
    })
}

/// `set_shape_gradient{target, stops:[{pos_pct1000, color_rgb}, …],
/// angle_60kdeg?}`.
///
/// **`angle_60kdeg` absent means RADIAL, not "use a default angle".**
/// The two gradient shapes ECMA offers here are a linear sweep and a
/// radial burst, and a linear one is meaningless without an angle — so
/// naming an angle picks linear and omitting one picks radial. A
/// separate `kind` field would let a caller write `{"kind":"radial",
/// "angle_60kdeg":5400000}` and be quietly ignored; this cannot be
/// asked inconsistently.
///
/// `pos_pct1000` is ECMA's `ST_PositiveFixedPercentage`: 0..=100000,
/// where 100000 is 100%. Stops are written in the order given; ECMA does
/// not require them to ascend, and re-sorting a caller's list would
/// change what it renders.
fn parse_set_shape_gradient(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_shape_gradient", body)?;
    let target = required_string(index, "set_shape_gradient", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;

    let raw = last_field(&fields, "stops").ok_or_else(|| {
        invalid_arg(&format!(
            "ops[{index}].set_shape_gradient has no \"stops\" field"
        ))
    })?;
    let elements = array_elements(raw).map_err(|e| {
        invalid_arg(&format!(
            "ops[{index}].set_shape_gradient.stops must be an array: {e}"
        ))
    })?;

    let mut stops: Vec<(i32, String)> = Vec::with_capacity(elements.len());
    for (slot, element) in elements.iter().enumerate() {
        let stop = object_fields(element).map_err(|e| {
            invalid_arg(&format!(
                "ops[{index}].set_shape_gradient.stops[{slot}] must be a JSON object: {e}"
            ))
        })?;
        let pos =
            integer_field(index, "set_shape_gradient", &stop, "pos_pct1000")?.ok_or_else(|| {
                rejected(
                    index,
                    "set_shape_gradient",
                    Some(&target),
                    &format!("stops[{slot}] names no pos_pct1000"),
                )
            })?;
        let pos = i32::try_from(pos).map_err(|_| {
            rejected(
                index,
                "set_shape_gradient",
                Some(&target),
                &format!("stops[{slot}].pos_pct1000 {pos} is outside i32"),
            )
        })?;
        let color =
            optional_string(index, "set_shape_gradient", &stop, "color_rgb")?.ok_or_else(|| {
                rejected(
                    index,
                    "set_shape_gradient",
                    Some(&target),
                    &format!("stops[{slot}] names no color_rgb"),
                )
            })?;
        stops.push((pos, color));
    }

    let angle_60kdeg = match integer_field(index, "set_shape_gradient", &fields, "angle_60kdeg")? {
        None => None,
        Some(v) => Some(i32::try_from(v).map_err(|_| {
            rejected(
                index,
                "set_shape_gradient",
                Some(&target),
                &format!("angle_60kdeg {v} is outside i32"),
            )
        })?),
    };

    Ok(TxnOp::SetShapeGradient {
        target,
        shape_hex,
        edit: ShapeGradientEdit {
            stops,
            angle_60kdeg,
        },
    })
}

/// `delete_slide{slide}` / `duplicate_slide{slide}` — one required
/// 0-based slide index each.
///
/// The index is validated for SHAPE here (present, non-negative, fits a
/// `u32`) but not for RANGE: whether the deck actually has that many
/// slides is the engine's question, answered against the live document
/// rather than guessed at parse time.
fn parse_slide_index(index: usize, op: &str, body: &str) -> Result<u32, XnError> {
    let fields = op_body_fields(index, op, body)?;
    slide_index_field(index, op, &fields, "slide")
}

/// One named slide-index field, required, 0-based, `u32`.
fn slide_index_field(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    field: &str,
) -> Result<u32, XnError> {
    let raw = integer_field(index, op, fields, field)?.ok_or_else(|| {
        rejected(
            index,
            op,
            None,
            &format!("names no {field} ({field} is required, 0-based)"),
        )
    })?;
    u32::try_from(raw).map_err(|_| {
        rejected(
            index,
            op,
            None,
            &format!("{field} {raw} is not a valid 0-based slide index"),
        )
    })
}

/// `delete_slide{slide}`.
fn parse_delete_slide(index: usize, body: &str) -> Result<TxnOp, XnError> {
    Ok(TxnOp::DeleteSlide {
        slide: parse_slide_index(index, "delete_slide", body)?,
    })
}

/// `duplicate_slide{slide}`.
fn parse_duplicate_slide(index: usize, body: &str) -> Result<TxnOp, XnError> {
    Ok(TxnOp::DuplicateSlide {
        slide: parse_slide_index(index, "duplicate_slide", body)?,
    })
}

/// `reorder_slide{slide, to}` — both required.
///
/// **`to` is the destination INDEX, not an offset.** `{slide:3,to:0}`
/// makes the fourth slide first. Phrased as an index rather than as
/// "move up"/"move down" because the caller composing this already knows
/// where it wants the slide, and a direction word would make the result
/// depend on how many steps it asked for.
fn parse_reorder_slide(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "reorder_slide", body)?;
    Ok(TxnOp::ReorderSlide {
        slide: slide_index_field(index, "reorder_slide", &fields, "slide")?,
        to: slide_index_field(index, "reorder_slide", &fields, "to")?,
    })
}

/// The three `a:bodyPr` ops:
///
/// * `set_shape_text_anchor{target, anchor}` —
///   `"top"`/`"middle"`/`"bottom"`/`"justify"`/`"distribute"`.
/// * `set_shape_text_wrap{target, wrap}` — a boolean.
/// * `set_shape_text_inset{target, left_emu?, top_emu?, right_emu?,
///   bottom_emu?}` — at least one.
///
/// All three take the BARE shape target: these attributes belong to the
/// text box rather than to a paragraph or a run inside it.
///
/// **`anchor` is spelled for callers**, the same choice the strike and
/// caps ops make: `"top"`/`"middle"`/`"bottom"` rather than ECMA's
/// `t`/`ctr`/`b`. The two ECMA spellings with no plain-English synonym
/// (`just`, `dist`) keep their own names, because inventing words for
/// them would be worse than borrowing the format's.
fn parse_set_body_attr(index: usize, body: &str, op: BodyAttrOp) -> Result<TxnOp, XnError> {
    let name = op.name();
    let fields = op_body_fields(index, name, body)?;
    let target = required_string(index, name, &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;

    let mut edit = BodyPropsEdit::default();
    match op {
        BodyAttrOp::Anchor => {
            let word = required_string(index, name, &fields, "anchor")?;
            edit.anchor = Some(match word.as_str() {
                "top" => AnchorKind::Top,
                "middle" => AnchorKind::Center,
                "bottom" => AnchorKind::Bottom,
                "justify" | "just" => AnchorKind::Justify,
                "distribute" | "dist" => AnchorKind::Distribute,
                other => {
                    return Err(rejected(
                        index,
                        name,
                        Some(&target),
                        &format!(
                            "anchor {other:?} is not one of \"top\", \"middle\", \
                             \"bottom\", \"justify\", \"distribute\""
                        ),
                    ))
                }
            });
        }
        BodyAttrOp::Wrap => {
            let on = bool_field(index, name, &fields, "wrap")?.ok_or_else(|| {
                rejected(
                    index,
                    name,
                    Some(&target),
                    "names no wrap to set (wrap is required)",
                )
            })?;
            edit.wrap = Some(if on { WrapKind::Square } else { WrapKind::None });
        }
        BodyAttrOp::Vertical => {
            let word = required_string(index, name, &fields, "vert")?;
            edit.vert = Some(match word.as_str() {
                "horizontal" | "horz" => VertKind::Horz,
                "rotate90" | "vert" => VertKind::Vert,
                "rotate270" | "vert270" => VertKind::Vert270,
                "stacked" | "wordArtVert" => VertKind::WordArtVert,
                "eaVert" => VertKind::EaVert,
                "mongolianVert" => VertKind::MongolianVert,
                "wordArtVertRtl" => VertKind::WordArtVertRtl,
                other => {
                    return Err(rejected(
                        index,
                        name,
                        Some(&target),
                        &format!(
                            "vert {other:?} is not one of \"horizontal\", \"rotate90\", \
                             \"rotate270\", \"stacked\" (or an ECMA spelling: horz, vert, \
                             vert270, wordArtVert, eaVert, mongolianVert, wordArtVertRtl)"
                        ),
                    ))
                }
            });
        }
        BodyAttrOp::Autofit => {
            let word = required_string(index, name, &fields, "autofit")?;
            edit.autofit = Some(match word.as_str() {
                "none" => AutofitKind::None,
                "shrink" => AutofitKind::Normal {
                    // Written bare -- see `render_autofit_xml` for why
                    // this engine does not invent a scale.
                    font_scale_pct1000: 100_000,
                    ln_spc_reduction_pct1000: 0,
                },
                "resize" => AutofitKind::Shape,
                other => {
                    return Err(rejected(
                        index,
                        name,
                        Some(&target),
                        &format!(
                            "autofit {other:?} is not one of \"none\" (let it overflow), \
                             \"shrink\" (shrink the text), \"resize\" (grow the shape)"
                        ),
                    ))
                }
            });
        }
        BodyAttrOp::Columns => {
            let count = integer_field(index, name, &fields, "count")?;
            if let Some(count) = count {
                // ECMA bounds `@numCol` at 1..=16. Unlike the magnitudes
                // this module deliberately leaves unclamped, this IS a
                // stated range, and a deck carrying `numCol="0"` is one
                // PowerPoint will not open.
                if !(1..=16).contains(&count) {
                    return Err(XnError::new(
                        XnCode::Range,
                        name,
                        format!("E_RANGE: {name} target {target}: count {count} is outside 1..=16"),
                    ));
                }
                // In 1..=16 by the check above, so the cast cannot truncate.
                edit.num_col = Some(count as u8);
            }
            edit.spc_col = integer_field(index, name, &fields, "gap_emu")?;
            if edit.is_empty() {
                return Err(rejected(
                    index,
                    name,
                    Some(&target),
                    "names neither count nor gap_emu (both are optional, \
                     but at least one is required)",
                ));
            }
        }
        BodyAttrOp::AnchorCenter => {
            edit.anchor_ctr =
                Some(bool_field(index, name, &fields, "center")?.ok_or_else(|| {
                    rejected(
                        index,
                        name,
                        Some(&target),
                        "names no center to set (center is required)",
                    )
                })?);
        }
        BodyAttrOp::Inset => {
            edit.inset_l = integer_field(index, name, &fields, "left_emu")?;
            edit.inset_t = integer_field(index, name, &fields, "top_emu")?;
            edit.inset_r = integer_field(index, name, &fields, "right_emu")?;
            edit.inset_b = integer_field(index, name, &fields, "bottom_emu")?;
            if edit.is_empty() {
                return Err(rejected(
                    index,
                    name,
                    Some(&target),
                    "names no inset to set (left_emu/top_emu/right_emu/bottom_emu \
                     are each optional, but at least one is required)",
                ));
            }
        }
    }

    Ok(TxnOp::SetBodyAttr {
        op,
        target,
        shape_hex,
        edit,
    })
}

/// One bullet size: `percent` OR `points`, exactly one — the same
/// choice [`parse_spacing_value`] enforces, over DIFFERENT ranges.
///
/// **Why it is not just that function with other numbers.** ECMA gives
/// the two bullet-size slots their own types, and neither matches the
/// spacing ones: `a:buSzPct` is `ST_TextBulletSizePercent`, bounded
/// 25%..=400%, and `a:buSzPts` is `ST_TextFontSize`, bounded 1..=4000
/// points. Reusing the spacing ranges (0..=1000 percent, 0..=4000
/// points) would let a caller write `buSzPct val="0"` — well-formed,
/// schema-invalid, and a file PowerPoint refuses. A zero-size bullet is
/// `set_paragraph_bullet none`, not a size of nought.
fn parse_bullet_size_value(
    index: usize,
    op: &str,
    target: &str,
    fields: &[(String, String)],
) -> Result<PctOrPts, XnError> {
    let percent = integer_field(index, op, fields, "percent")?;
    let points = integer_field(index, op, fields, "points")?;

    match (percent, points) {
        (Some(_), Some(_)) => Err(rejected(
            index,
            op,
            Some(target),
            "names both percent and points; a bullet size is one or the other",
        )),
        (None, None) => Err(rejected(
            index,
            op,
            Some(target),
            "names neither percent nor points; exactly one is required",
        )),
        (Some(percent), None) => {
            if !(25..=400).contains(&percent) {
                return Err(XnError::new(
                    XnCode::Range,
                    op,
                    format!("E_RANGE: {op} target {target}: percent {percent} is outside 25..=400"),
                ));
            }
            Ok(PctOrPts::Pct(percent as i32 * 1000))
        }
        (None, Some(points)) => {
            if !(1..=4000).contains(&points) {
                return Err(XnError::new(
                    XnCode::Range,
                    op,
                    format!("E_RANGE: {op} target {target}: points {points} is outside 1..=4000"),
                ));
            }
            Ok(PctOrPts::Pts(points as i32 * 100))
        }
    }
}

/// The four `a:ln` style ops:
///
/// * `set_shape_line_dash{target, dash}` — one of [`SUPPORTED_DASHES`].
/// * `set_shape_line_cap{target, cap}` — `"flat"`/`"round"`/`"square"`.
/// * `set_shape_line_join{target, join}` — `"round"`/`"bevel"`/`"miter"`.
/// * `set_shape_line_arrows{target, head?, tail?, head_size?,
///   tail_size?}` — at least one of `head`/`tail`.
///
/// Each takes the bare shape target: a line belongs to the shape, not to
/// anything inside it.
///
/// **A size without its own end is refused rather than ignored.**
/// `{"tail_size":"lg"}` with no `tail` names a proportion for a marker
/// the call is not creating; there is no element for it to land on, and
/// silently dropping it would report success for a request that did
/// nothing. `head_size`/`tail_size` set BOTH `@w` and `@len`, because
/// "a large arrowhead" is one idea in every editor that offers it and
/// two attributes only in the file format.
fn parse_set_line_attr(index: usize, body: &str, op: LineAttrOp) -> Result<TxnOp, XnError> {
    let name = op.name();
    let fields = op_body_fields(index, name, body)?;
    let target = required_string(index, name, &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;

    let mut line = ShapeLineEdit::default();
    match op {
        LineAttrOp::Dash => {
            let word = required_string(index, name, &fields, "dash")?;
            line.dash = Some(lookup_or_reject(
                index,
                name,
                &word,
                SUPPORTED_DASHES,
                "dash",
                "supported_dashes",
            )?);
        }
        LineAttrOp::Cap => {
            let word = required_string(index, name, &fields, "cap")?;
            line.cap = Some(match word.as_str() {
                "flat" => LineCapKind::Flat,
                "round" | "rnd" => LineCapKind::Round,
                "square" | "sq" => LineCapKind::Square,
                other => {
                    return Err(rejected(
                        index,
                        name,
                        Some(&target),
                        &format!("cap {other:?} is not one of \"flat\", \"round\", \"square\""),
                    ))
                }
            });
        }
        LineAttrOp::Join => {
            let word = required_string(index, name, &fields, "join")?;
            line.join = Some(match word.as_str() {
                "round" => LineJoinKind::Round,
                "bevel" => LineJoinKind::Bevel,
                "miter" | "mitre" => LineJoinKind::Miter,
                other => {
                    return Err(rejected(
                        index,
                        name,
                        Some(&target),
                        &format!("join {other:?} is not one of \"round\", \"bevel\", \"miter\""),
                    ))
                }
            });
        }
        LineAttrOp::Arrows => {
            let size = |field: &str| -> Result<Option<LineEndSize>, XnError> {
                match optional_string(index, name, &fields, field)? {
                    None => Ok(None),
                    Some(word) => Ok(Some(match word.as_str() {
                        "small" | "sm" => LineEndSize::Small,
                        "medium" | "med" => LineEndSize::Medium,
                        "large" | "lg" => LineEndSize::Large,
                        other => {
                            return Err(rejected(
                                index,
                                name,
                                Some(&target),
                                &format!(
                                    "{field} {other:?} is not one of \"small\", \
                                     \"medium\", \"large\""
                                ),
                            ))
                        }
                    })),
                }
            };
            let head_size = size("head_size")?;
            let tail_size = size("tail_size")?;

            let end =
                |field: &str, size: Option<LineEndSize>| -> Result<Option<LineEndWrite>, XnError> {
                    match optional_string(index, name, &fields, field)? {
                        None => {
                            if size.is_some() {
                                return Err(rejected(
                                    index,
                                    name,
                                    Some(&target),
                                    &format!(
                                        "{field}_size names a size for a marker this call \
                                     does not create; name {field} too, or drop the size"
                                    ),
                                ));
                            }
                            Ok(None)
                        }
                        Some(word) => Ok(Some(LineEndWrite {
                            kind: lookup_or_reject(
                                index,
                                name,
                                &word,
                                SUPPORTED_ARROWS,
                                field,
                                "supported_arrows",
                            )?,
                            width: size,
                            length: size,
                        })),
                    }
                };
            line.head_end = end("head", head_size)?;
            line.tail_end = end("tail", tail_size)?;
            if line.head_end.is_none() && line.tail_end.is_none() {
                return Err(rejected(
                    index,
                    name,
                    Some(&target),
                    "names neither head nor tail (both are optional, but at \
                     least one is required)",
                ));
            }
        }
    }

    Ok(TxnOp::SetLineAttr {
        op,
        target,
        shape_hex,
        line,
    })
}

/// `set_slide_size{preset}` or `set_slide_size{cx_emu, cy_emu, type?}`.
///
/// **Two forms, and exactly one of them per call.** A named preset is
/// what a person wants ("make this widescreen") and carries the
/// `p:sldSz@type` that goes with it; explicit EMU is what a tool wants.
/// Mixing them would mean deciding which wins, so a call naming both is
/// refused rather than resolved by a precedence rule nobody would
/// remember.
///
/// **`type` cannot be derived from the dimensions**, which is why the
/// explicit form takes it separately and leaves it off when not given.
/// `screen4x3`, `letter` and `overhead` are all 9144000 x 6858000 in
/// PowerPoint's own output, and PowerPoint writes NO type at all for
/// its default widescreen size — see
/// [`xenon_model::edit::SLIDE_SIZE_PRESETS`] for how that table was
/// obtained.
fn parse_set_slide_size(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_slide_size", body)?;
    let preset = optional_string(index, "set_slide_size", &fields, "preset")?;
    let cx = integer_field(index, "set_slide_size", &fields, "cx_emu")?;
    let cy = integer_field(index, "set_slide_size", &fields, "cy_emu")?;
    let size_type = optional_string(index, "set_slide_size", &fields, "type")?;

    if preset.is_some() && (cx.is_some() || cy.is_some() || size_type.is_some()) {
        return Err(rejected(
            index,
            "set_slide_size",
            None,
            "names both a preset and explicit dimensions; it is one or the other",
        ));
    }

    if let Some(preset) = preset {
        let found = SLIDE_SIZE_PRESETS
            .iter()
            .find(|(name, _, _, _)| *name == preset);
        return match found {
            Some((_, size_type, cx_emu, cy_emu)) => Ok(TxnOp::SetSlideSize {
                cx_emu: *cx_emu,
                cy_emu: *cy_emu,
                size_type: size_type.map(str::to_string),
            }),
            None => {
                let names: Vec<&str> = SLIDE_SIZE_PRESETS.iter().map(|(n, _, _, _)| *n).collect();
                Err(XnError::with_details(
                    XnCode::InvalidArg,
                    STAGE,
                    format!("ops[{index}].set_slide_size.preset {preset:?} is not a known size"),
                    &named_list_detail("supported_slide_sizes", &names),
                ))
            }
        };
    }

    let (Some(cx_emu), Some(cy_emu)) = (cx, cy) else {
        return Err(rejected(
            index,
            "set_slide_size",
            None,
            "names neither a preset nor both of cx_emu and cy_emu",
        ));
    };
    if cx_emu <= 0 || cy_emu <= 0 {
        return Err(XnError::new(
            XnCode::Range,
            "set_slide_size",
            format!("E_RANGE: set_slide_size: cx_emu {cx_emu} and cy_emu {cy_emu} must both be positive"),
        ));
    }
    if let Some(t) = &size_type {
        // The closed `ST_SlideSizeType` vocabulary, taken from the same
        // table: a value outside it is schema-invalid.
        if !SLIDE_SIZE_PRESETS
            .iter()
            .any(|(_, ty, _, _)| *ty == Some(t.as_str()))
        {
            let names: Vec<&str> = SLIDE_SIZE_PRESETS
                .iter()
                .filter_map(|(_, ty, _, _)| *ty)
                .collect();
            return Err(XnError::with_details(
                XnCode::InvalidArg,
                STAGE,
                format!("ops[{index}].set_slide_size.type {t:?} is not an ECMA slide-size type"),
                &named_list_detail("supported_slide_size_types", &names),
            ));
        }
    }
    Ok(TxnOp::SetSlideSize {
        cx_emu,
        cy_emu,
        size_type,
    })
}

/// `set_slide_hidden{slide, hidden}`.
fn parse_set_slide_hidden(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_slide_hidden", body)?;
    let slide = required_slide(index, "set_slide_hidden", &fields)?;
    let hidden = bool_field(index, "set_slide_hidden", &fields, "hidden")?.ok_or_else(|| {
        rejected(
            index,
            "set_slide_hidden",
            None,
            "names no hidden to set (hidden is required)",
        )
    })?;
    Ok(TxnOp::SetSlideHidden { slide, hidden })
}

/// `set_slide_name{slide, name}`.
///
/// An empty name is accepted and clears the label, the same posture
/// `set_shape_name` takes for `p:cNvPr@name`.
fn parse_set_slide_name(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_slide_name", body)?;
    let slide = required_slide(index, "set_slide_name", &fields)?;
    let name = required_string(index, "set_slide_name", &fields, "name")?;
    Ok(TxnOp::SetSlideName { slide, name })
}

/// `set_shape_soft_edge{target, radius_emu}`.
///
/// **`radius_emu` is required but nullable**, the same distinction
/// `set_paragraph_align`'s own `align` makes: omitting the field is a
/// caller mistake, since this op exists only to set a radius, while
/// `null` is a real request to remove the effect. Collapsing the two
/// would make a typo indistinguishable from a deliberate clear.
fn parse_set_shape_soft_edge(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_shape_soft_edge", body)?;
    let target = required_string(index, "set_shape_soft_edge", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;

    let raw = last_field(&fields, "radius_emu").ok_or_else(|| {
        invalid_arg(&format!(
            "ops[{index}].set_shape_soft_edge has no \"radius_emu\" field (use null to remove the effect)"
        ))
    })?;
    let radius_emu = if raw == "null" {
        None
    } else {
        let v = integer_field(index, "set_shape_soft_edge", &fields, "radius_emu")?.ok_or_else(
            || {
                invalid_arg(&format!(
                    "ops[{index}].set_shape_soft_edge.radius_emu must be an integer or null"
                ))
            },
        )?;
        if v < 0 {
            return Err(XnError::new(
                XnCode::Range,
                "set_shape_soft_edge",
                format!(
                    "E_RANGE: set_shape_soft_edge target {target}: radius_emu {v} is negative -- a:softEdge@rad is ECMA ST_PositiveCoordinate"
                ),
            ));
        }
        Some(v)
    };

    Ok(TxnOp::SetShapeSoftEdge {
        target,
        shape_hex,
        radius_emu,
    })
}

/// `set_picture_crop{target, l, t, r, b}`.
///
/// **All four sides are required.** The op states the whole crop, not a
/// change to one side of it, so a missing side would be a guess; `0`
/// leaves a side uncropped. Each must fit an `ST_Percentage` (`i32`);
/// whether the crop leaves anything of the picture is the write
/// primitive's check, made where the picture is known.
fn parse_set_picture_crop(index: usize, body: &str) -> Result<TxnOp, XnError> {
    const OP: &str = "set_picture_crop";
    let fields = op_body_fields(index, OP, body)?;
    let target = required_string(index, OP, &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    let side = |key: &str| -> Result<i32, XnError> {
        let v = integer_field(index, OP, &fields, key)?.ok_or_else(|| {
            invalid_arg(&format!(
                "ops[{index}].{OP} has no \"{key}\" field (0 leaves that side uncropped)"
            ))
        })?;
        i32::try_from(v).map_err(|_| {
            XnError::new(
                XnCode::Range,
                OP,
                format!("E_RANGE: {OP} target {target}: {key} {v} does not fit ST_Percentage"),
            )
        })
    };
    let crop = xenon_model::tree::SrcRect {
        l_pct1000: side("l")?,
        t_pct1000: side("t")?,
        r_pct1000: side("r")?,
        b_pct1000: side("b")?,
    };
    Ok(TxnOp::SetPictureCrop {
        target,
        shape_hex,
        crop,
    })
}

/// `set_shape_adjust{target, adj?, adj1?, adj2?, adj3?}` — the yellow
/// handle.
///
/// **The values are not range-checked here**, and that is not an
/// oversight. An adjustment guide's meaning is per preset: a rounded
/// rectangle's `adj` is a corner radius in thousandths of a percent of
/// the shorter side, clamped by the preset's own `pin 0 adj 50000`; a
/// smiley's is a mouth curvature whose own pin runs -4653..=4653 and is
/// legitimately NEGATIVE. There is no range this grammar could enforce
/// that would be right for both, and the presets apply their own pins
/// at evaluation. What IS checked, in the model, is that the guide
/// belongs to the shape's preset at all.
fn parse_set_shape_adjust(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_shape_adjust", body)?;
    let target = required_string(index, "set_shape_adjust", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;

    let guide = |field: &str| -> Result<Option<i32>, XnError> {
        match integer_field(index, "set_shape_adjust", &fields, field)? {
            None => Ok(None),
            Some(v) => Ok(Some(i32::try_from(v).map_err(|_| {
                rejected(
                    index,
                    "set_shape_adjust",
                    Some(&target),
                    &format!("{field} {v} is outside i32"),
                )
            })?)),
        }
    };

    let edit = AdjustWrite {
        adj: guide("adj")?,
        adj1: guide("adj1")?,
        adj2: guide("adj2")?,
        adj3: guide("adj3")?,
    };
    if edit.is_empty() {
        return Err(rejected(
            index,
            "set_shape_adjust",
            Some(&target),
            "names no guide to set (adj/adj1/adj2/adj3 are each optional, \
             but at least one is required)",
        ));
    }
    Ok(TxnOp::SetShapeAdjust {
        target,
        shape_hex,
        edit,
    })
}

/// The two `p:cNvPr` identity ops.
///
/// **An empty string is accepted here**, unlike `set_run_font`'s
/// typeface or `set_run_language`'s tag. `p:cNvPr@name` is explicitly
/// allowed to be empty by ECMA, and clearing an alt text is a real
/// thing to want -- a decorative shape SHOULD have no description, and
/// a reader with no way to remove one would be stuck with whatever a
/// generator put there. Omitting the field entirely is still a
/// malformed op; `""` is a request.
fn parse_set_shape_identity(index: usize, body: &str, op: IdentityOp) -> Result<TxnOp, XnError> {
    let name = op.name();
    let fields = op_body_fields(index, name, body)?;
    let target = required_string(index, name, &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;

    let mut edit = IdentityWrite::default();
    match op {
        IdentityOp::Name => {
            edit.name = Some(required_string(index, name, &fields, "name")?);
        }
        IdentityOp::AltText => {
            edit.descr = optional_string(index, name, &fields, "description")?;
            edit.title = optional_string(index, name, &fields, "title")?;
            if edit.is_empty() {
                return Err(rejected(
                    index,
                    name,
                    Some(&target),
                    "names neither description nor title (both are optional, \
                     but at least one is required)",
                ));
            }
        }
        IdentityOp::Hidden => {
            edit.hidden = Some(bool_field(index, name, &fields, "hidden")?.ok_or_else(|| {
                rejected(
                    index,
                    name,
                    Some(&target),
                    "names no hidden to set (hidden is required)",
                )
            })?);
        }
    }

    Ok(TxnOp::SetShapeIdentity {
        op,
        target,
        shape_hex,
        edit,
    })
}

/// `set_shape_fill_alpha` / `set_shape_line_alpha{target,
/// alpha_pct1000}`.
///
/// **Opacity, in the format's own unit**, the same `alpha_pct1000` the
/// shadow op already takes: `100000` is opaque, `0` invisible. An
/// editor's "Transparency 30%" is `70000` here. Required -- this op
/// exists only to set it -- and range-checked before anything runs.
fn parse_set_shape_alpha(index: usize, body: &str, which: AlphaTarget) -> Result<TxnOp, XnError> {
    let name = alpha_op_name(which);
    let fields = op_body_fields(index, name, body)?;
    let target = required_string(index, name, &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    let alpha_pct1000 = integer_field(index, name, &fields, "alpha_pct1000")?.ok_or_else(|| {
        rejected(
            index,
            name,
            Some(&target),
            "names no alpha_pct1000 to set (required; 100000 is fully opaque)",
        )
    })?;
    if !(0..=100_000).contains(&alpha_pct1000) {
        return Err(XnError::new(
            XnCode::Range,
            name,
            format!(
                "E_RANGE: {name} target {target}: alpha_pct1000 {alpha_pct1000} is outside \
                 0..=100000 (100000 is fully opaque)"
            ),
        ));
    }
    Ok(TxnOp::SetShapeAlpha {
        target,
        shape_hex,
        which,
        alpha_pct1000,
    })
}

/// `set_slide_transition{slide, effect, direction?, through_black?,
/// speed?}`.
///
/// **Each option is checked against the effect it belongs to**, rather
/// than silently ignored on the others: a `direction` means something
/// for a push, a wipe or a split and nothing at all for a fade, and
/// `through_black` only for a cut or a fade. A caller who sent one where
/// it does not apply has misunderstood something, and is told so. The
/// effect REPLACES the old one wholesale, so an option not given takes
/// ECMA's default (a push with no `direction` travels left). `speed`
/// left out keeps the slide's own.
fn parse_set_slide_transition(index: usize, body: &str) -> Result<TxnOp, XnError> {
    const OP: &str = "set_slide_transition";
    let fields = op_body_fields(index, OP, body)?;
    let slide = required_slide(index, OP, &fields)?;
    let effect_word = required_string(index, OP, &fields, "effect")?;
    if !SUPPORTED_TRANSITIONS.contains(&effect_word.as_str()) {
        return Err(XnError::with_details(
            XnCode::InvalidArg,
            STAGE,
            format!("ops[{index}].{OP}.effect {effect_word:?} is not a supported value"),
            &named_list_detail("supported_transitions", SUPPORTED_TRANSITIONS),
        ));
    }
    let direction = optional_string(index, OP, &fields, "direction")?;
    let through_black = bool_field(index, OP, &fields, "through_black")?;
    let refuse = |what: &str| {
        Err(rejected(
            index,
            OP,
            None,
            &format!("{what} does not apply to a {effect_word:?} transition"),
        ))
    };

    let effect = match effect_word.as_str() {
        "push" | "wipe" => {
            if through_black.is_some() {
                return refuse("through_black");
            }
            let toward = match direction.as_deref() {
                None => TransitionSide::Left,
                Some(word) => lookup_or_reject(
                    index,
                    OP,
                    word,
                    SUPPORTED_TRANSITION_SIDES,
                    "direction",
                    "supported_directions",
                )?,
            };
            if effect_word == "push" {
                TransitionEffect::Push { toward }
            } else {
                TransitionEffect::Wipe { toward }
            }
        }
        "split" => {
            if through_black.is_some() {
                return refuse("through_black");
            }
            let (vertical, inward) = match direction.as_deref() {
                None => (false, false),
                Some(word) => lookup_or_reject(
                    index,
                    OP,
                    word,
                    SUPPORTED_SPLITS,
                    "direction",
                    "supported_directions",
                )?,
            };
            TransitionEffect::Split { vertical, inward }
        }
        other => {
            if direction.is_some() {
                return refuse("direction");
            }
            let through_black = through_black.unwrap_or(false);
            match other {
                "cut" => TransitionEffect::Cut { through_black },
                "fade" => TransitionEffect::Fade { through_black },
                _ => {
                    if through_black {
                        return refuse("through_black");
                    }
                    TransitionEffect::None
                }
            }
        }
    };

    let speed = match optional_string(index, OP, &fields, "speed")? {
        None => None,
        Some(word) => Some(lookup_or_reject(
            index,
            OP,
            &word,
            SUPPORTED_TRANSITION_SPEEDS,
            "speed",
            "supported_speeds",
        )?),
    };

    Ok(TxnOp::SetSlideTransition {
        op: TransitionOp::Effect,
        slide,
        edit: TransitionWrite {
            effect: Some(effect),
            speed,
            ..TransitionWrite::default()
        },
    })
}

/// `set_slide_advance{slide, on_click?, after_ms?}` — "Advance slide".
///
/// Both optional, at least one required. **`after_ms` is nullable**, and
/// `null` is a request in its own right: stop advancing on a timer.
/// Leaving it out keeps whatever timing the slide has. The ceiling is
/// `advTm`'s own type (`xsd:unsignedInt`), not a policy invented here.
fn parse_set_slide_advance(index: usize, body: &str) -> Result<TxnOp, XnError> {
    const OP: &str = "set_slide_advance";
    let fields = op_body_fields(index, OP, body)?;
    let slide = required_slide(index, OP, &fields)?;
    let on_click = bool_field(index, OP, &fields, "on_click")?;
    let after = match last_field(&fields, "after_ms") {
        None => None,
        Some("null") => Some(None),
        Some(_) => {
            let ms = integer_field(index, OP, &fields, "after_ms")?.ok_or_else(|| {
                invalid_arg(&format!(
                    "ops[{index}].{OP}.after_ms must be an integer or null"
                ))
            })?;
            let ms = u32::try_from(ms).map_err(|_| {
                XnError::new(
                    XnCode::Range,
                    OP,
                    format!(
                        "E_RANGE: {OP}: after_ms {ms} is outside 0..={} \
                         (p:transition@advTm is xsd:unsignedInt)",
                        u32::MAX
                    ),
                )
            })?;
            Some(Some(ms))
        }
    };
    if on_click.is_none() && after.is_none() {
        return Err(rejected(
            index,
            OP,
            None,
            "names neither on_click nor after_ms (both are optional, but at least one \
             is required)",
        ));
    }
    Ok(TxnOp::SetSlideTransition {
        op: TransitionOp::Advance,
        slide,
        edit: TransitionWrite {
            advance_on_click: on_click,
            advance_after_ms: after,
            ..TransitionWrite::default()
        },
    })
}

/// `set_slide_notes{slide, text}` — the slide's speaker notes, one
/// paragraph per line. `""` is a request (clear the notes), so the field
/// is required but may be empty.
fn parse_set_slide_notes(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_slide_notes", body)?;
    let slide = required_slide(index, "set_slide_notes", &fields)?;
    let text = required_string(index, "set_slide_notes", &fields, "text")?;
    Ok(TxnOp::SetSlideNotes { slide, text })
}

/// The `targets` array every multi-shape op takes: distinct shape ids,
/// at least `min` of them.
fn parse_target_list(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    min: usize,
    why: &str,
) -> Result<Vec<String>, XnError> {
    let raw = last_field(fields, "targets")
        .ok_or_else(|| invalid_arg(&format!("ops[{index}].{op} has no \"targets\" field")))?;
    let elements = array_elements(raw)
        .map_err(|e| invalid_arg(&format!("ops[{index}].{op}.targets must be an array: {e}")))?;
    let mut targets: Vec<String> = Vec::with_capacity(elements.len());
    for (slot, element) in elements.iter().enumerate() {
        let chars: Vec<char> = element.chars().collect();
        let (hex, _) = parse_string(&chars, 0).map_err(|_| {
            invalid_arg(&format!(
                "ops[{index}].{op}.targets[{slot}] must be a JSON string"
            ))
        })?;
        let hex = parse_shape_target(&hex)?;
        if targets.contains(&hex) {
            return Err(rejected(
                index,
                op,
                Some(&hex),
                "names the same shape twice",
            ));
        }
        targets.push(hex);
    }
    if targets.len() < min {
        return Err(rejected(
            index,
            op,
            None,
            &format!("names {} shape(s); {why}", targets.len()),
        ));
    }
    Ok(targets)
}

/// `relative_to`: `"shapes"` or `"slide"`, or absent for the op's own
/// default.
fn parse_relative_to(
    index: usize,
    op: &str,
    fields: &[(String, String)],
) -> Result<Option<bool>, XnError> {
    match optional_string(index, op, fields, "relative_to")?.as_deref() {
        None => Ok(None),
        Some("slide") => Ok(Some(true)),
        Some("shapes") => Ok(Some(false)),
        Some(other) => Err(XnError::with_details(
            XnCode::InvalidArg,
            STAGE,
            format!("ops[{index}].{op}.relative_to {other:?} is not a supported value"),
            &named_list_detail("supported_relative_to", &["shapes", "slide"]),
        )),
    }
}

/// `align_shapes{targets, align, relative_to?}`.
///
/// One shape can only be aligned to the slide, so that is the default for
/// one target and asking for `"shapes"` with one is refused; several
/// default to aligning with each other, as in every editor.
fn parse_align_shapes(index: usize, body: &str) -> Result<TxnOp, XnError> {
    const OP: &str = "align_shapes";
    let fields = op_body_fields(index, OP, body)?;
    let targets = parse_target_list(index, OP, &fields, 1, "aligning needs at least one")?;
    let word = required_string(index, OP, &fields, "align")?;
    let edge = lookup_or_reject(
        index,
        OP,
        &word,
        SUPPORTED_ALIGN_EDGES,
        "align",
        "supported_align",
    )?;
    let to_slide = parse_relative_to(index, OP, &fields)?.unwrap_or(targets.len() == 1);
    if !to_slide && targets.len() < 2 {
        return Err(rejected(
            index,
            OP,
            None,
            "one shape can only be aligned to the slide (relative_to \"slide\")",
        ));
    }
    Ok(TxnOp::ArrangeShapes {
        op: ArrangeOp::Align(edge),
        targets,
        to_slide,
    })
}

/// `distribute_shapes{targets, direction, relative_to?}`.
///
/// Spacing shapes between the outermost two needs a third to move, so
/// `"shapes"` takes at least three and is the default from three; fewer
/// default to the slide.
fn parse_distribute_shapes(index: usize, body: &str) -> Result<TxnOp, XnError> {
    const OP: &str = "distribute_shapes";
    let fields = op_body_fields(index, OP, body)?;
    let targets = parse_target_list(index, OP, &fields, 1, "distributing needs at least one")?;
    let vertical = match required_string(index, OP, &fields, "direction")?.as_str() {
        "horizontal" => false,
        "vertical" => true,
        other => {
            return Err(XnError::with_details(
                XnCode::InvalidArg,
                STAGE,
                format!("ops[{index}].{OP}.direction {other:?} is not a supported value"),
                &named_list_detail("supported_directions", &["horizontal", "vertical"]),
            ))
        }
    };
    let to_slide = parse_relative_to(index, OP, &fields)?.unwrap_or(targets.len() < 3);
    if !to_slide && targets.len() < 3 {
        return Err(rejected(
            index,
            OP,
            None,
            "distributing between the outermost shapes needs at least three; \
             use relative_to \"slide\" for fewer",
        ));
    }
    Ok(TxnOp::ArrangeShapes {
        op: ArrangeOp::Distribute { vertical },
        targets,
        to_slide,
    })
}

/// `set_shape_geometry{target, preset}` — "Change Shape".
fn parse_set_shape_geometry(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_shape_geometry", body)?;
    let target = required_string(index, "set_shape_geometry", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    let preset = required_string(index, "set_shape_geometry", &fields, "preset")?;
    if !SUPPORTED_GEOMETRIES.contains(&preset.as_str()) {
        return Err(XnError::with_details(
            XnCode::InvalidArg,
            STAGE,
            format!(
                "ops[{index}].set_shape_geometry.preset {preset:?} is not a shape \
                 this engine draws"
            ),
            &named_list_detail("supported_geometries", SUPPORTED_GEOMETRIES),
        ));
    }
    Ok(TxnOp::SetShapeGeometry {
        target,
        shape_hex,
        preset,
    })
}

/// One word looked up in a `(spelling, value)` table, or an
/// `E_INVALID_ARG` naming every spelling the table holds.
///
/// Shared by the two closed vocabularies whose lists are long enough that
/// spelling them out in the message would be unreadable, and whose
/// accepted set a caller therefore has to be handed as data.
fn lookup_or_reject<T: Copy>(
    index: usize,
    op: &str,
    word: &str,
    table: &[(&str, T)],
    field: &str,
    detail_key: &str,
) -> Result<T, XnError> {
    match table.iter().find(|(spelling, _)| *spelling == word) {
        Some((_, value)) => Ok(*value),
        None => {
            let names: Vec<&str> = table.iter().map(|(n, _)| *n).collect();
            Err(XnError::with_details(
                XnCode::InvalidArg,
                STAGE,
                format!("ops[{index}].{op}.{field} {word:?} is not a supported value"),
                &named_list_detail(detail_key, &names),
            ))
        }
    }
}

/// One spacing value: `percent` OR `points`, exactly one.
///
/// **ECMA makes this a choice, so the grammar does too.**
/// `CT_TextSpacing` holds either an `a:spcPct` or an `a:spcPts`, never
/// both, and a caller that named both would have to be told which one
/// won. Naming neither is just as ambiguous. Both cases are refused
/// rather than resolved by a precedence rule nobody would remember.
///
/// `percent` is whole percent: `100` is single spacing, `150` is one and
/// a half. `points` is whole points. Both are the units a person
/// actually thinks in, converted here to the Pct1000 and centipoints the
/// document stores -- unlike the run ops, whose own fields are named for
/// their stored units because they have no familiar equivalent.
fn parse_spacing_value(
    index: usize,
    op: &str,
    target: &str,
    fields: &[(String, String)],
) -> Result<PctOrPts, XnError> {
    let percent = integer_field(index, op, fields, "percent")?;
    let points = integer_field(index, op, fields, "points")?;

    match (percent, points) {
        (Some(_), Some(_)) => Err(rejected(
            index,
            op,
            Some(target),
            "names both percent and points; spacing is one or the other",
        )),
        (None, None) => Err(rejected(
            index,
            op,
            Some(target),
            "names neither percent nor points; exactly one is required",
        )),
        (Some(percent), None) => {
            if !(0..=1000).contains(&percent) {
                return Err(XnError::new(
                    XnCode::Range,
                    op,
                    format!("E_RANGE: {op} target {target}: percent {percent} is outside 0..=1000"),
                ));
            }
            // Whole percent -> ECMA's Pct1000.
            Ok(PctOrPts::Pct(percent as i32 * 1000))
        }
        (None, Some(points)) => {
            if !(0..=4000).contains(&points) {
                return Err(XnError::new(
                    XnCode::Range,
                    op,
                    format!("E_RANGE: {op} target {target}: points {points} is outside 0..=4000"),
                ));
            }
            // Whole points -> centipoints.
            Ok(PctOrPts::Pts(points as i32 * 100))
        }
    }
}

/// `set_paragraph_align{target:"<hex>:p<N>", align}`.
///
/// **`align` is required but nullable**, and the two are different things.
/// Omitting the field entirely is a caller mistake (`E_INVALID_ARG`) —
/// this op exists only to set alignment, so a transaction that does not
/// say what to set it to is malformed. Setting it to JSON `null` is a real
/// request: remove `a:pPr@algn` and restore inheritance from the
/// layout/master chain. Collapsing "absent" and "null" would make the
/// typo and the deliberate deinherit indistinguishable.
fn parse_set_paragraph_align(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_paragraph_align", body)?;
    let target = required_string(index, "set_paragraph_align", &fields, "target")?;
    let (shape_hex, paragraph) = parse_paragraph_target(&target)?;

    let raw = last_field(&fields, "align").ok_or_else(|| {
        invalid_arg(&format!(
            "ops[{index}].set_paragraph_align has no \"align\" field (use null to clear it)"
        ))
    })?;
    let align = if raw == "null" {
        None
    } else {
        let name =
            optional_string(index, "set_paragraph_align", &fields, "align")?.ok_or_else(|| {
                invalid_arg(&format!(
                    "ops[{index}].set_paragraph_align.align must be a JSON string or null"
                ))
            })?;
        Some(match name.as_str() {
            "left" => AlignKind::Left,
            "center" => AlignKind::Center,
            "right" => AlignKind::Right,
            "justify" => AlignKind::Justify,
            "justify_low" => AlignKind::JustifyLow,
            "distribute" => AlignKind::Distribute,
            "thai_distribute" => AlignKind::ThaiDistribute,
            other => {
                return Err(XnError::with_details(
                    XnCode::InvalidArg,
                    STAGE,
                    format!(
                    "ops[{index}].set_paragraph_align.align {other:?} is not a supported alignment"
                ),
                    &named_list_detail("supported_alignments", SUPPORTED_ALIGNMENTS),
                ))
            }
        })
    };

    Ok(TxnOp::SetParagraphAlign {
        target,
        shape_hex,
        paragraph,
        align,
    })
}

/// `set_shape_fill{target:"<hex>", fill}` where `fill` is either
/// `{"solid":"RRGGBB"}` or the string `"none"`.
///
/// **`"none"` writes an explicit `<a:noFill/>`; it does not remove the
/// fill.** That is `xenon_model::edit::ShapeFillEdit::None`'s own
/// documented meaning and the grammar keeps the same word rather than
/// inventing a clearer one, so a reader moving between the two layers does
/// not have to translate. There is no spelling for "return this shape to
/// inheriting its fill" because no write primitive offers it.
fn parse_set_shape_fill(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_shape_fill", body)?;
    let target = required_string(index, "set_shape_fill", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;

    let raw = last_field(&fields, "fill").ok_or_else(|| {
        invalid_arg(&format!(
            "ops[{index}].set_shape_fill has no \"fill\" field"
        ))
    })?;

    // Two shapes: the string "none", or an object naming one colour.
    let fill = if raw.trim_start().starts_with('"') {
        let word = optional_string(index, "set_shape_fill", &fields, "fill")?.unwrap_or_default();
        if word == "none" {
            ShapeFillEdit::None
        } else {
            return Err(invalid_arg(&format!(
                "ops[{index}].set_shape_fill.fill {word:?} is not recognized \
                 (expected \"none\" or {{\"solid\":\"RRGGBB\"}})"
            )));
        }
    } else {
        let inner = object_fields(raw).map_err(|e| {
            invalid_arg(&format!(
                "ops[{index}].set_shape_fill.fill must be \"none\" or a JSON object: {e}"
            ))
        })?;
        let hex = required_string(index, "set_shape_fill", &inner, "solid")?;
        // Validated here as well as in the write primitive: this is the
        // pre-dispatch check SPEC-07's Security section requires, and it
        // means a malformed colour is refused before any op in the
        // transaction has run rather than mid-apply.
        parse_rgb_triplet(index, "set_shape_fill", &target, &hex)?;
        ShapeFillEdit::Solid { rgb_hex: hex }
    };

    Ok(TxnOp::SetShapeFill {
        target,
        shape_hex,
        fill,
    })
}

/// `reorder_shape_z{target:"<hex>", direction}`.
fn parse_reorder_shape_z(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "reorder_shape_z", body)?;
    let target = required_string(index, "reorder_shape_z", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    let name = required_string(index, "reorder_shape_z", &fields, "direction")?;
    let direction = match name.as_str() {
        "forward" => ZOrderMove::Forward,
        "backward" => ZOrderMove::Backward,
        "front" => ZOrderMove::ToFront,
        "back" => ZOrderMove::ToBack,
        other => {
            return Err(XnError::with_details(
                XnCode::InvalidArg,
                STAGE,
                format!(
                    "ops[{index}].reorder_shape_z.direction {other:?} is not a supported direction"
                ),
                &named_list_detail("supported_directions", SUPPORTED_Z_DIRECTIONS),
            ))
        }
    };
    Ok(TxnOp::ReorderShapeZ {
        target,
        shape_hex,
        direction,
    })
}

/// `duplicate_shape{target:"<hex>", slide?}` — the same bare shape target
/// `delete_shape` takes, and optionally the 0-based slide the copy goes on.
fn parse_duplicate_shape(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "duplicate_shape", body)?;
    let target = required_string(index, "duplicate_shape", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    let to_slide = match integer_field(index, "duplicate_shape", &fields, "slide")? {
        None => None,
        Some(slide) => Some(u32::try_from(slide).map_err(|_| {
            invalid_arg(&format!(
                "ops[{index}].duplicate_shape.slide {slide} is not a 0-based slide index"
            ))
        })?),
    };
    Ok(TxnOp::DuplicateShape {
        target,
        shape_hex,
        to_slide,
    })
}

/// `set_shape_line{target:"<hex>", color_rgb?, width_emu?}` — the natural
/// pair to `set_shape_fill`, and optional-fielded like
/// `set_shape_transform` because an outline has two independent
/// properties a caller may want to change separately.
fn parse_set_shape_line(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_shape_line", body)?;
    let target = required_string(index, "set_shape_line", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;

    let rgb_hex = match optional_string(index, "set_shape_line", &fields, "color_rgb")? {
        None => None,
        Some(hex) => {
            // Validated here, then handed on as the string the primitive
            // wants: the check is what belongs pre-dispatch, the
            // normalization is the primitive's.
            parse_rgb_triplet(index, "set_shape_line", &target, &hex)?;
            Some(hex)
        }
    };
    let width_emu = integer_field(index, "set_shape_line", &fields, "width_emu")?;
    if let Some(w) = width_emu {
        if w < 0 {
            return Err(rejected(
                index,
                "set_shape_line",
                Some(&target),
                &format!("width_emu {w} is negative"),
            ));
        }
    }

    let line = ShapeLineEdit {
        rgb_hex,
        width_emu,
        // This op is colour and width only; the four style properties
        // have their own ops (see `LineAttrOp`), so it leaves them
        // untouched rather than quietly resetting them.
        ..ShapeLineEdit::default()
    };
    if line.rgb_hex.is_none() && line.width_emu.is_none() {
        return Err(rejected(
            index,
            "set_shape_line",
            Some(&target),
            "names no field to change (color_rgb/width_emu are each optional, \
             but at least one is required)",
        ));
    }
    Ok(TxnOp::SetShapeLine {
        target,
        shape_hex,
        line,
    })
}

/// `insert_paragraph{target:"<hex>", at, text}`.
///
/// **A shape target plus an index, not a `:p<N>` target.** The paragraph
/// being created does not exist, so it cannot be named; `at` says where it
/// should land, with `0..=len` splice semantics (an `at` equal to the
/// current count appends). This is the same shape `add_shape` takes for
/// the same reason.
fn parse_insert_paragraph(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "insert_paragraph", body)?;
    let target = required_string(index, "insert_paragraph", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    let at = required_ordinal(index, "insert_paragraph", &fields, "at")?;
    let text = required_string(index, "insert_paragraph", &fields, "text")?;
    check_text_ceiling(index, "insert_paragraph", &target, &text)?;
    Ok(TxnOp::InsertParagraph {
        target,
        shape_hex,
        at,
        text,
    })
}

/// `delete_paragraph{target:"<hex>:p<N>"}` — the paragraph exists, so it is
/// named rather than indexed.
fn parse_delete_paragraph(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "delete_paragraph", body)?;
    let target = required_string(index, "delete_paragraph", &fields, "target")?;
    let (shape_hex, paragraph) = parse_paragraph_target(&target)?;
    Ok(TxnOp::DeleteParagraph {
        target,
        shape_hex,
        paragraph,
    })
}

/// `insert_run{target:"<hex>:p<N>", at, text}` — a paragraph target plus an
/// index, mirroring `insert_paragraph` one level down.
fn parse_insert_run(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "insert_run", body)?;
    let target = required_string(index, "insert_run", &fields, "target")?;
    let (shape_hex, paragraph) = parse_paragraph_target(&target)?;
    let at = required_ordinal(index, "insert_run", &fields, "at")?;
    let text = required_string(index, "insert_run", &fields, "text")?;
    check_text_ceiling(index, "insert_run", &target, &text)?;
    Ok(TxnOp::InsertRun {
        target,
        shape_hex,
        paragraph,
        at,
        text,
    })
}

/// `split_run{target:"<hex>:p<N>:r<M>", at}` — `at` is how many characters
/// the first half keeps. Zero is refused here: it could never fall inside
/// a run's text, and saying so before any shape is looked up is the
/// earlier and clearer refusal. (Past-the-end depends on the document and
/// is the primitive's to refuse.)
fn parse_split_run(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "split_run", body)?;
    let target = required_string(index, "split_run", &fields, "target")?;
    let (shape_hex, paragraph, run) = parse_run_target(&target)?;
    let at = required_ordinal(index, "split_run", &fields, "at")?;
    if at == 0 {
        return Err(rejected(
            index,
            "split_run",
            Some(&target),
            "at = 0 leaves nothing in the first half; a split point falls inside the run's text",
        ));
    }
    Ok(TxnOp::SplitRun {
        target,
        shape_hex,
        paragraph,
        run,
        at,
    })
}

/// `delete_run{target:"<hex>:p<N>:r<M>"}`.
fn parse_delete_run(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "delete_run", body)?;
    let target = required_string(index, "delete_run", &fields, "target")?;
    let (shape_hex, paragraph, run) = parse_run_target(&target)?;
    Ok(TxnOp::DeleteRun {
        target,
        shape_hex,
        paragraph,
        run,
    })
}

/// `set_run_hyperlink{target:"<hex>:p<N>:r<M>", url}`.
///
/// **`url` is required but nullable**, the same distinction
/// `set_paragraph_align` draws for `align`: `null` means "remove the link
/// this run has", omitting the field is a malformed op. An empty string is
/// neither — it is a rejected value, because an `a:hlinkClick` pointing at
/// nothing is not a link.
fn parse_set_run_hyperlink(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_run_hyperlink", body)?;
    let target = required_string(index, "set_run_hyperlink", &fields, "target")?;
    let (shape_hex, paragraph, run) = parse_run_target(&target)?;

    let raw = last_field(&fields, "url").ok_or_else(|| {
        invalid_arg(&format!(
            "ops[{index}].set_run_hyperlink has no \"url\" field (use null to remove one)"
        ))
    })?;
    let url = if raw == "null" {
        None
    } else {
        let value =
            optional_string(index, "set_run_hyperlink", &fields, "url")?.ok_or_else(|| {
                invalid_arg(&format!(
                    "ops[{index}].set_run_hyperlink.url must be a JSON string or null"
                ))
            })?;
        if value.is_empty() {
            return Err(rejected(
                index,
                "set_run_hyperlink",
                Some(&target),
                "url is empty; use null to remove a link rather than setting an empty one",
            ));
        }
        check_text_ceiling(index, "set_run_hyperlink", &target, &value)?;
        Some(value)
    };

    Ok(TxnOp::SetRunHyperlink {
        target,
        shape_hex,
        paragraph,
        run,
        url,
    })
}

/// `set_paragraph_bullet{target:"<hex>:p<N>", bullet}` where `bullet` is
/// `"none"`, `{"char":"•"}` or `{"auto_num":"arabicPeriod"}`.
///
/// `"none"` writes an explicit `<a:buNone/>` — the same "an explicit
/// override, not an absence" meaning `set_shape_fill`'s `"none"` has, and
/// spelled the same way so a caller learns one convention. There is no
/// spelling for "return to inheriting the bullet", because no write
/// primitive offers it.
///
/// A glyph is exactly one Unicode scalar value. That is
/// `ParagraphBulletEdit::Char`'s own `char` payload, narrower than the
/// model's `String`, and a multi-scalar glyph (a combining sequence) is
/// refused here rather than truncated to its first scalar.
fn parse_set_paragraph_bullet(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_paragraph_bullet", body)?;
    let target = required_string(index, "set_paragraph_bullet", &fields, "target")?;
    let (shape_hex, paragraph) = parse_paragraph_target(&target)?;
    let raw = last_field(&fields, "bullet").ok_or_else(|| {
        invalid_arg(&format!(
            "ops[{index}].set_paragraph_bullet has no \"bullet\" field"
        ))
    })?;

    let bullet = if raw.trim_start().starts_with('"') {
        let word =
            optional_string(index, "set_paragraph_bullet", &fields, "bullet")?.unwrap_or_default();
        if word != "none" {
            return Err(invalid_arg(&format!(
                "ops[{index}].set_paragraph_bullet.bullet {word:?} is not recognized \
                 (expected \"none\", {{\"char\":\"...\"}} or {{\"auto_num\":\"...\"}})"
            )));
        }
        ParagraphBulletEdit::None
    } else {
        let inner = object_fields(raw).map_err(|e| {
            invalid_arg(&format!(
                "ops[{index}].set_paragraph_bullet.bullet must be \"none\" or an object: {e}"
            ))
        })?;
        if let Some(glyph) = optional_string(index, "set_paragraph_bullet", &inner, "char")? {
            let mut scalars = glyph.chars();
            match (scalars.next(), scalars.next()) {
                (Some(ch), None) => ParagraphBulletEdit::Char { ch },
                _ => {
                    return Err(rejected(
                        index,
                        "set_paragraph_bullet",
                        Some(&target),
                        &format!("bullet char {glyph:?} is not exactly one Unicode scalar value"),
                    ))
                }
            }
        } else if let Some(scheme) =
            optional_string(index, "set_paragraph_bullet", &inner, "auto_num")?
        {
            // The scheme's legality is the write primitive's to judge
            // (`InvalidAutoNumScheme`, against ECMA's own enumeration);
            // restating that 41-value list here would be a second copy to
            // drift.
            ParagraphBulletEdit::AutoNum { scheme }
        } else {
            return Err(invalid_arg(&format!(
                "ops[{index}].set_paragraph_bullet.bullet names neither \"char\" nor \"auto_num\""
            )));
        }
    };

    Ok(TxnOp::SetParagraphBullet {
        target,
        shape_hex,
        paragraph,
        bullet,
    })
}

/// `set_shape_shadow{target:"<hex>", shadow}` where `shadow` is `null` (to
/// remove) or `{color_rgb, alpha_pct1000, blur_emu, dist_emu,
/// direction_60kdeg}` — all five required, because a shadow has no
/// sensible partial form and no prior value to leave unchanged.
fn parse_set_shape_shadow(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_shape_shadow", body)?;
    let target = required_string(index, "set_shape_shadow", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    let raw = last_field(&fields, "shadow").ok_or_else(|| {
        invalid_arg(&format!(
            "ops[{index}].set_shape_shadow has no \"shadow\" field (use null to remove one)"
        ))
    })?;

    let shadow = if raw == "null" {
        None
    } else {
        let inner = object_fields(raw).map_err(|e| {
            invalid_arg(&format!(
                "ops[{index}].set_shape_shadow.shadow must be an object or null: {e}"
            ))
        })?;
        let rgb_hex = required_string(index, "set_shape_shadow", &inner, "color_rgb")?;
        parse_rgb_triplet(index, "set_shape_shadow", &target, &rgb_hex)?;
        let need = |key: &str| -> Result<i64, XnError> {
            integer_field(index, "set_shape_shadow", &inner, key)?.ok_or_else(|| {
                invalid_arg(&format!(
                    "ops[{index}].set_shape_shadow.shadow has no {key:?}"
                ))
            })
        };
        let to_u32 = |key: &str, v: i64| -> Result<u32, XnError> {
            u32::try_from(v).map_err(|_| {
                rejected(
                    index,
                    "set_shape_shadow",
                    Some(&target),
                    &format!("{key} {v} is outside 0..=u32::MAX"),
                )
            })
        };
        Some(ShapeShadowEdit {
            rgb_hex,
            alpha_pct1000: to_u32("alpha_pct1000", need("alpha_pct1000")?)?,
            blur_emu: need("blur_emu")?,
            dist_emu: need("dist_emu")?,
            direction_60kdeg: to_u32("direction_60kdeg", need("direction_60kdeg")?)?,
        })
    };

    Ok(TxnOp::SetShapeShadow {
        target,
        shape_hex,
        shadow,
    })
}

/// `group_shapes{targets:["<hex>", ...]}` — two or more distinct shape ids.
///
/// **The count and distinctness rules are checked here, before the
/// document is consulted**, because they are properties of the request
/// rather than of the document: a two-element list naming the same shape
/// twice is malformed whatever the deck contains. Whether each id
/// resolves, and whether they all land on one slide, needs the document
/// and is `apply_transaction`'s pre-pass.
fn parse_group_shapes(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "group_shapes", body)?;
    let raw = last_field(&fields, "targets").ok_or_else(|| {
        invalid_arg(&format!(
            "ops[{index}].group_shapes has no \"targets\" field"
        ))
    })?;
    let elements = array_elements(raw).map_err(|e| {
        invalid_arg(&format!(
            "ops[{index}].group_shapes.targets must be an array: {e}"
        ))
    })?;

    let mut targets: Vec<String> = Vec::with_capacity(elements.len());
    for (slot, element) in elements.iter().enumerate() {
        let chars: Vec<char> = element.chars().collect();
        let (hex, _) = parse_string(&chars, 0).map_err(|_| {
            invalid_arg(&format!(
                "ops[{index}].group_shapes.targets[{slot}] must be a JSON string"
            ))
        })?;
        let hex = parse_shape_target(&hex)?;
        if targets.contains(&hex) {
            return Err(rejected(
                index,
                "group_shapes",
                Some(&hex),
                "names the same shape twice; a group's members must be distinct",
            ));
        }
        targets.push(hex);
    }
    if targets.len() < 2 {
        return Err(rejected(
            index,
            "group_shapes",
            None,
            &format!(
                "names {} shape(s); a group needs at least two",
                targets.len()
            ),
        ));
    }
    Ok(TxnOp::GroupShapes { targets })
}

/// `ungroup_shapes{target:"<hex>"}` — the group's own id.
fn parse_ungroup_shapes(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "ungroup_shapes", body)?;
    let target = required_string(index, "ungroup_shapes", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    Ok(TxnOp::UngroupShapes { target, shape_hex })
}

/// `set_slide_background{slide, fill}` — the same two `fill` spellings
/// `set_shape_fill` takes, `"none"` or `{"solid":"RRGGBB"}`, so one
/// convention covers both.
fn parse_set_slide_background(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_slide_background", body)?;
    let slide = required_slide(index, "set_slide_background", &fields)?;
    let raw = last_field(&fields, "fill").ok_or_else(|| {
        invalid_arg(&format!(
            "ops[{index}].set_slide_background has no \"fill\" field"
        ))
    })?;
    let fill = if raw.trim_start().starts_with('"') {
        let word =
            optional_string(index, "set_slide_background", &fields, "fill")?.unwrap_or_default();
        if word != "none" {
            return Err(invalid_arg(&format!(
                "ops[{index}].set_slide_background.fill {word:?} is not recognized \
                 (expected \"none\" or {{\"solid\":\"RRGGBB\"}})"
            )));
        }
        SlideBackgroundEdit::None
    } else {
        let inner = object_fields(raw).map_err(|e| {
            invalid_arg(&format!(
                "ops[{index}].set_slide_background.fill must be \"none\" or an object: {e}"
            ))
        })?;
        let hex = required_string(index, "set_slide_background", &inner, "solid")?;
        parse_rgb_triplet(index, "set_slide_background", "slide", &hex)?;
        SlideBackgroundEdit::Solid { rgb_hex: hex }
    };
    Ok(TxnOp::SetSlideBackground { slide, fill })
}

/// `add_title{slide, text}`.
fn parse_add_title(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "add_title", body)?;
    let slide = required_slide(index, "add_title", &fields)?;
    let text = required_string(index, "add_title", &fields, "text")?;
    check_text_ceiling(index, "add_title", "slide", &text)?;
    Ok(TxnOp::AddTitle { slide, text })
}

/// A required 0-based slide index — shared by the three slide-addressed
/// ops so they refuse a negative or missing index identically.
fn required_slide(index: usize, op: &str, fields: &[(String, String)]) -> Result<u32, XnError> {
    let value = integer_field(index, op, fields, "slide")?
        .ok_or_else(|| invalid_arg(&format!("ops[{index}].{op} has no \"slide\" field")))?;
    u32::try_from(value).map_err(|_| {
        invalid_arg(&format!(
            "ops[{index}].{op}.slide {value} is not a 0-based slide index"
        ))
    })
}

/// A required non-negative `u32` field — the `at` index the two insert ops
/// take. Separate from [`integer_field`] because these are ordinals, and a
/// negative ordinal is a caller mistake worth its own message rather than
/// an `i64` that fails a conversion later.
fn required_ordinal(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    key: &str,
) -> Result<u32, XnError> {
    let value = integer_field(index, op, fields, key)?
        .ok_or_else(|| invalid_arg(&format!("ops[{index}].{op} has no {key:?} field")))?;
    u32::try_from(value).map_err(|_| {
        invalid_arg(&format!(
            "ops[{index}].{op}.{key} {value} is not a 0-based index"
        ))
    })
}

/// DM-REQ-17's 100k-char text ceiling, applied to every op that writes
/// text. Shared rather than repeated so the four cannot drift apart.
fn check_text_ceiling(index: usize, op: &str, target: &str, text: &str) -> Result<(), XnError> {
    if text.chars().count() > MAX_RUN_TEXT_CHARS {
        return Err(rejected(
            index,
            op,
            Some(target),
            &format!(
                "text is {} chars, over DM-REQ-17's {MAX_RUN_TEXT_CHARS}-char ceiling",
                text.chars().count()
            ),
        ));
    }
    Ok(())
}

/// Six hex digits to an `(r, g, b)` triple. `#RRGGBB` is refused rather
/// than stripped: accepting two spellings for one value leaves a caller
/// unsure which is canonical, and the write primitives accept only this
/// one.
/// The `set_theme` id that takes the themes off again, for as long as the
/// document stays open: see `Engine::restore_look`.
pub(crate) const ORIGINAL_LOOK: &str = "original";

/// `{"set_theme":{"id":"harbour"}}`: one of [`crate::themes::DECK_THEMES`]
/// for the whole deck, or [`ORIGINAL_LOOK`], which is sent alone.
fn parse_set_theme(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_theme", body)?;
    let ids: Vec<&str> = crate::themes::DECK_THEMES
        .iter()
        .map(|t| t.id)
        .chain([ORIGINAL_LOOK])
        .collect();
    match optional_string(index, "set_theme", &fields, "id")? {
        Some(id) if ids.contains(&id.as_str()) => Ok(TxnOp::SetTheme { id }),
        other => Err(XnError::with_details(
            XnCode::InvalidArg,
            STAGE,
            format!("ops[{index}].set_theme.id {other:?} is not a theme"),
            &named_list_detail("supported_themes", &ids),
        )),
    }
}

fn parse_rgb_triplet(
    index: usize,
    op: &str,
    target: &str,
    hex: &str,
) -> Result<(u8, u8, u8), XnError> {
    let bad = || {
        rejected(
            index,
            op,
            Some(target),
            &format!("colour {hex:?} is not six hex digits (\"RRGGBB\", no leading #)"),
        )
    };
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let channel = |at: usize| -> Result<u8, XnError> {
        let slice = hex.get(at..at + 2).ok_or_else(bad)?;
        u8::from_str_radix(slice, 16).map_err(|_| bad())
    };
    Ok((channel(0)?, channel(2)?, channel(4)?))
}

/// `{"<name>":[...]}` — the shared shape of every "here is what *is*
/// accepted" error detail in this module.
fn named_list_detail(name: &str, items: &[&str]) -> String {
    let rendered: Vec<String> = items.iter().map(|i| json_string(i)).collect();
    format!("{{{}:[{}]}}", json_string(name), rendered.join(","))
}

/// `"<hex>:p<N>"` — this grammar's third target form, after the bare shape
/// ObjectId and the composite run id.
///
/// Deliberately reuses [`parse_index`], so `p+0` and `pX` fail here for
/// the identical reasons they fail in a run target; a caller does not have
/// to learn two index spellings.
fn parse_paragraph_target(target: &str) -> Result<(String, u32), XnError> {
    let parts: Vec<&str> = target.split(':').collect();
    let [hex, para] = parts[..] else {
        return Err(invalid_arg(&format!(
            "target {target:?} is not of the form \"<shape-object-id-hex>:p<paragraph>\""
        )));
    };
    if !is_object_id_hex(hex) {
        return Err(invalid_arg(&format!(
            "target {target:?} does not start with a 32-lowercase-hex ObjectId"
        )));
    }
    Ok((hex.to_string(), parse_index(target, para, 'p')?))
}

/// `{"target":"<hex>"}` — the whole of `set_shape_transform`'s target
/// grammar: a shape [`xenon_model::object_id::ObjectId`] in its canonical
/// 32-lowercase-hex rendering (SPEC-01 §4.2).
fn parse_shape_target(target: &str) -> Result<String, XnError> {
    if is_object_id_hex(target) {
        return Ok(target.to_string());
    }
    Err(invalid_arg(&format!(
        "target {target:?} is not a 32-lowercase-hex ObjectId"
    )))
}

/// SPEC-07 §"Interfaces"'s own worked example spells `set_run_text`'s
/// target `"<hex-id>:p0:r0"` — shape ObjectId, then the 0-based paragraph
/// and run ordinals (API-REQ-4/5 freezes 0-based indexes everywhere).
/// See [`bare_object_id_target_error`] for the bare-`ObjectId` form this
/// deliberately does not accept.
fn parse_run_target(target: &str) -> Result<(String, u32, u32), XnError> {
    let parts: Vec<&str> = target.split(':').collect();
    if parts.len() == 1 && is_object_id_hex(target) {
        return Err(bare_object_id_target_error(target));
    }
    let [hex, para, run] = parts[..] else {
        return Err(invalid_arg(&format!(
            "target {target:?} is not of the form \"<shape-object-id-hex>:p<paragraph>:r<run>\""
        )));
    };
    if !is_object_id_hex(hex) {
        return Err(invalid_arg(&format!(
            "target {target:?} does not start with a 32-lowercase-hex ObjectId"
        )));
    }
    Ok((
        hex.to_string(),
        parse_index(target, para, 'p')?,
        parse_index(target, run, 'r')?,
    ))
}

/// `p<N>` / `r<N>`: the marker char then a plain decimal `u32`. Written
/// out rather than leaning on [`str::parse`] alone because `parse::<u32>`
/// accepts a leading `+` and this grammar does not — `p+0` is a typo, not
/// an index.
fn parse_index(target: &str, field: &str, marker: char) -> Result<u32, XnError> {
    let digits = field.strip_prefix(marker).ok_or_else(|| {
        invalid_arg(&format!(
            "target {target:?} is missing its {marker:?} marker (expected \
             \"<shape-object-id-hex>:p<paragraph>:r<run>\")"
        ))
    })?;
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(invalid_arg(&format!(
            "target {target:?} has a non-decimal {marker:?} index {digits:?}"
        )));
    }
    digits.parse::<u32>().map_err(|_| {
        invalid_arg(&format!(
            "target {target:?} has a {marker:?} index outside u32"
        ))
    })
}

fn is_object_id_hex(s: &str) -> bool {
    s.len() == OBJECT_ID_HEX_LEN && s.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

/// An op's field object, with the one error message that names both the op
/// and its index.
fn op_body_fields(index: usize, op: &str, body: &str) -> Result<Vec<(String, String)>, XnError> {
    object_fields(body)
        .map_err(|e| invalid_arg(&format!("ops[{index}].{op} must be a JSON object: {e}")))
}

/// Last-wins field lookup — the identical rule
/// [`crate::model_view::extract_top_level_raw`]'s own doc comment fixed
/// for duplicate JSON object keys, applied here through
/// [`crate::json::object_fields`]'s deliberately duplicate-preserving list.
fn last_field<'a>(fields: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fields
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, value)| value.as_str())
}

fn required_string(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    key: &str,
) -> Result<String, XnError> {
    let raw = last_field(fields, key)
        .ok_or_else(|| invalid_arg(&format!("ops[{index}].{op} has no {key:?} field")))?;
    let chars: Vec<char> = raw.chars().collect();
    parse_string(&chars, 0)
        .map(|(value, _)| value)
        .map_err(|_| invalid_arg(&format!("ops[{index}].{op}.{key} must be a JSON string")))
}

/// An optional JSON **integer** field, typed the same one-check way
/// [`crate::model_view::extract_top_level_integer`] documents: `str::parse`
/// alone already rejects every non-integer form the scanner can hand over.
///
/// `op` is threaded through rather than hardcoded because two ops use this
/// now: an `add_shape` error that blamed `set_shape_transform` would send a
/// reader hunting through the wrong op's grammar.
fn integer_field(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    key: &str,
) -> Result<Option<i64>, XnError> {
    let Some(raw) = last_field(fields, key) else {
        return Ok(None);
    };
    raw.parse::<i64>().map(Some).map_err(|_| {
        invalid_arg(&format!(
            "ops[{index}].{op}.{key} must be a JSON integer within i64, got {raw}"
        ))
    })
}

fn bool_field(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    key: &str,
) -> Result<Option<bool>, XnError> {
    match last_field(fields, key) {
        None => Ok(None),
        Some("true") => Ok(Some(true)),
        Some("false") => Ok(Some(false)),
        Some(other) => Err(invalid_arg(&format!(
            "ops[{index}].{op}.{key} must be a JSON boolean, got {other}"
        ))),
    }
}

/// An optional JSON **string** field. `add_shape`'s `text`/`name` are the
/// only two, and both are genuinely optional in
/// [`xenon_model::edit::NewShapeSpec`]: `text: None` omits `p:txBody`
/// entirely, which is not the same document as `text: Some("")` (a legal,
/// deliberately-empty run). Collapsing the two here would quietly turn one
/// into the other.
fn optional_string(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    key: &str,
) -> Result<Option<String>, XnError> {
    let Some(raw) = last_field(fields, key) else {
        return Ok(None);
    };
    let chars: Vec<char> = raw.chars().collect();
    parse_string(&chars, 0)
        .map(|(value, _)| Some(value))
        .map_err(|_| invalid_arg(&format!("ops[{index}].{op}.{key} must be a JSON string")))
}

/// `off_emu:{x,y}` / `ext_emu:{cx,cy}` — one nested object with two
/// required integer members, recursing into
/// [`crate::json::object_fields`] rather than pattern-matching the raw
/// text (the nested value arrived as its own source string precisely so it
/// could be re-scanned by the same scanner).
/// [`pair_field`] for a pair that is **not** optional. `add_shape`'s
/// `off_emu`/`ext_emu` have no prior value to leave unchanged, so their
/// absence is a caller error rather than a no-op -- see
/// [`parse_add_shape`]'s own doc comment for why creation and edit differ
/// here.
fn required_pair(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    key: &str,
    first: &str,
    second: &str,
) -> Result<(i64, i64), XnError> {
    pair_field(index, op, fields, key, first, second)?
        .ok_or_else(|| invalid_arg(&format!("ops[{index}].{op} has no {key:?} field")))
}

fn pair_field(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    key: &str,
    first: &str,
    second: &str,
) -> Result<Option<(i64, i64)>, XnError> {
    let Some(raw) = last_field(fields, key) else {
        return Ok(None);
    };
    let inner = object_fields(raw).map_err(|e| {
        invalid_arg(&format!(
            "ops[{index}].{op}.{key} must be a JSON object: {e}"
        ))
    })?;
    let mut values = [0i64; 2];
    for (slot, member) in values.iter_mut().zip([first, second]) {
        // Looked up and reported here rather than through `integer_field`,
        // because the two names differ: the LOOKUP key is the bare member
        // (`x`), while the name a caller needs to read back is the
        // qualified one (`off_emu.x`). `integer_field` uses one string for
        // both, so an error from it read "ops[0].add_shape.x must be a JSON
        // integer" -- leaving a caller to guess which of `off_emu`/`ext_emu`
        // it came from, when both have members that sound alike.
        let raw = last_field(&inner, member).ok_or_else(|| {
            invalid_arg(&format!("ops[{index}].{op}.{key} has no {member:?} member"))
        })?;
        *slot = raw.parse::<i64>().map_err(|_| {
            invalid_arg(&format!(
                "ops[{index}].{op}.{key}.{member} must be a JSON integer within i64, got {raw}"
            ))
        })?;
    }
    Ok(Some((values[0], values[1])))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// A real 32-hex ObjectId rendering to build targets out of. Its value
    /// is irrelevant to this module (nothing here resolves it); its
    /// *shape* is the whole point.
    const HEX: &str = "0123456789abcdef0123456789abcdef";

    fn one_op(json: &str) -> TxnOp {
        let mut ops = parse_transaction(json).expect("must parse");
        assert_eq!(ops.len(), 1, "expected exactly one op");
        ops.remove(0)
    }

    #[test]
    fn parses_spec07s_own_worked_example_shape() {
        // SPEC-07 §"Interfaces (summary)"'s own listing, verbatim modulo
        // the placeholder id.
        let json = format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"Q3 Revenue"}}}}]}}"#
        );
        assert_eq!(
            one_op(&json),
            TxnOp::SetRunText {
                target: format!("{HEX}:p0:r0"),
                shape_hex: HEX.to_string(),
                paragraph: 0,
                run: 0,
                text: "Q3 Revenue".to_string(),
            }
        );
    }

    /// Indexes past the single digit the worked example uses, so this is a
    /// real parse and not a "the example happens to end in 0" coincidence.
    #[test]
    fn parses_multi_digit_paragraph_and_run_indexes() {
        let json =
            format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p12:r345","text":""}}}}]}}"#);
        match one_op(&json) {
            TxnOp::SetRunText { paragraph, run, .. } => {
                assert_eq!((paragraph, run), (12, 345));
            }
            other => panic!("wrong op: {other:?}"),
        }
    }

    #[test]
    fn parses_every_set_shape_transform_field_together() {
        let json = format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","off_emu":{{"x":1,"y":-2}},"ext_emu":{{"cx":3,"cy":4}},"rot_60kdeg":-5400000,"flip_h":true,"flip_v":false}}}}]}}"#
        );
        assert_eq!(
            one_op(&json),
            TxnOp::SetShapeTransform {
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
                edit: ShapeTransformEdit {
                    off: Some((1, -2)),
                    ext: Some((3, 4)),
                    rot_60kdeg: Some(-5_400_000),
                    flip_h: Some(true),
                    flip_v: Some(false),
                },
            }
        );
    }

    /// Every field is optional individually (App. L C.2's own `?` marks) —
    /// one alone is a legal op.
    #[test]
    fn a_single_transform_field_is_enough() {
        let json =
            format!(r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","flip_v":true}}}}]}}"#);
        match one_op(&json) {
            TxnOp::SetShapeTransform { edit, .. } => {
                assert_eq!(edit.flip_v, Some(true));
                assert!(edit.off.is_none() && edit.ext.is_none() && edit.rot_60kdeg.is_none());
            }
            other => panic!("wrong op: {other:?}"),
        }
    }

    #[test]
    fn parses_reset_all_and_a_multi_op_transaction_in_order() {
        assert_eq!(one_op(r#"{"ops":[{"reset_all":{}}]}"#), TxnOp::ResetAll);
        let json = format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"a"}}}},{{"set_shape_transform":{{"target":"{HEX}","flip_h":true}}}}]}}"#
        );
        let ops = parse_transaction(&json).unwrap();
        assert_eq!(ops.len(), 2);
        assert_eq!(ops[0].name(), "set_run_text");
        assert_eq!(ops[1].name(), "set_shape_transform");
        assert_eq!(ops[1].target(), Some(HEX));
        assert_eq!(ops[1].shape_hex(), Some(HEX));
        assert_eq!(TxnOp::ResetAll.target(), None);
        assert_eq!(TxnOp::ResetAll.shape_hex(), None);
    }

    /// API-REQ-28 forward compatibility: a field this slice does not know
    /// must not fail the op — but only *inside* an op, never as the op name.
    #[test]
    fn unknown_fields_inside_an_op_are_ignored_but_unknown_op_names_are_not() {
        let json = format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"a","future":{{"nested":[1,2]}}}}}}],"future":true}}"#
        );
        assert_eq!(one_op(&json).name(), "set_run_text");

        // **The example op name is derived, not written down.** This test
        // has now been broken twice by its own example becoming real:
        // `set_run_style` first, then `set_run_font`. Each time the guard
        // fired correctly and each time the fix was to pick another name
        // that would eventually go the same way. Deriving one that is
        // absent by construction ends that cycle without weakening
        // anything -- the assertions below still prove an unknown op name
        // is refused, which is the only thing this test is about.
        let absent = {
            let mut candidate = String::from("set_nothing_this_grammar_knows");
            while SUPPORTED_OPS.contains(&candidate.as_str()) {
                candidate.push('_');
            }
            candidate
        };
        let err = parse_transaction(&format!(r#"{{"ops":[{{"{absent}":{{"target":"x"}}}}]}}"#))
            .unwrap_err();
        assert_eq!(err.code(), 1);
        assert_eq!(err.name(), "E_INVALID_ARG");
        assert!(err.message().contains("unknown op"));
        assert!(err.record().contains("\"supported_ops\":[\"set_run_text\""));
    }

    /// Envelope-shaped mistakes are all `E_INVALID_ARG` (code 1).
    #[test]
    fn malformed_envelopes_are_invalid_arg() {
        for bad in [
            "",
            "not json",
            "[]",
            r#"{"ops":5}"#,
            r#"{"ops":{}}"#,
            r#"{"nope":[]}"#,
            r#"{"ops":[5]}"#,
            r#"{"ops":[{}]}"#,
            r#"{"ops":[{"reset_all":{},"set_run_text":{}}]}"#,
            r#"{"ops":[{"reset_all":5}]}"#,
            r#"{"ops":[]} trailing"#,
        ] {
            let err = parse_transaction(bad).unwrap_err();
            assert_eq!(err.code(), 1, "{bad:?} must be E_INVALID_ARG");
        }
        // An empty op list is legal JSON and a legal (no-op) transaction.
        assert!(parse_transaction(r#"{"ops":[]}"#).unwrap().is_empty());
    }

    /// Field-level type and target-shape mistakes, also `E_INVALID_ARG`.
    #[test]
    fn bad_fields_and_targets_are_invalid_arg() {
        for bad in [
            format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0"}}}}]}}"#),
            format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":5}}}}]}}"#),
            r#"{"ops":[{"set_run_text":{"target":"nothex:p0:r0","text":"a"}}]}"#.to_string(),
            format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0","text":"a"}}}}]}}"#),
            format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:q0:r0","text":"a"}}}}]}}"#),
            format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p+0:r0","text":"a"}}}}]}}"#),
            format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p:r0","text":"a"}}}}]}}"#),
            format!(
                r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p99999999999:r0","text":"a"}}}}]}}"#
            ),
            format!(r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","flip_h":"yes"}}}}]}}"#),
            format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","rot_60kdeg":1.5}}}}]}}"#
            ),
            format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","rot_60kdeg":3000000000}}}}]}}"#
            ),
            format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","off_emu":{{"x":1}}}}}}]}}"#
            ),
            format!(r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","off_emu":5}}}}]}}"#),
            format!(r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}0"}}}}]}}"#),
        ] {
            let err = parse_transaction(&bad).unwrap_err();
            assert_eq!(err.code(), 1, "{bad:?} must be E_INVALID_ARG");
        }
    }

    /// The distinct recognized-but-not-implemented target form — same
    /// catalog code as a malformed target, different message, exactly the
    /// `model_view` precedent.
    #[test]
    fn a_bare_object_id_run_target_gets_its_own_distinct_message() {
        let json = format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}","text":"a"}}}}]}}"#);
        let err = parse_transaction(&json).unwrap_err();
        assert_eq!(err.code(), 1);
        assert!(
            err.message().contains("recognized but not resolvable"),
            "unexpected message: {}",
            err.message()
        );
        assert!(err.record().contains("expected_target_form"));

        let malformed =
            parse_transaction(r#"{"ops":[{"set_run_text":{"target":"not-an-id","text":"a"}}]}"#)
                .unwrap_err();
        assert_eq!(malformed.code(), err.code());
        assert_ne!(
            malformed.message(),
            err.message(),
            "the two target failures must be distinguishable by message"
        );
    }

    /// DM-REQ-17's own value rules are refusals (code 8), not grammar
    /// errors — the split this module's doc comment states.
    #[test]
    fn dm_req_17_value_violations_are_mutation_rejected() {
        let long: String = "x".repeat(MAX_RUN_TEXT_CHARS + 1);
        let cases = [
            format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"{long}"}}}}]}}"#),
            format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","ext_emu":{{"cx":0,"cy":5}}}}}}]}}"#
            ),
            format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","ext_emu":{{"cx":5,"cy":-1}}}}}}]}}"#
            ),
            format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","ext_emu":{{"cx":5,"cy":{}}}}}}}]}}"#,
                MAX_EXTENT_EMU + 1
            ),
            format!(r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}"}}}}]}}"#),
            format!(
                r#"{{"ops":[{{"reset_all":{{}}}},{{"set_shape_transform":{{"target":"{HEX}","flip_h":true}}}}]}}"#
            ),
        ];
        // Identified by index, not by echoing the payload: case 0 is a
        // 100k-char string and printing it on failure buries the actual
        // assertion under 100 kB of `x`.
        for (index, bad) in cases.iter().enumerate() {
            let err = parse_transaction(bad).unwrap_err();
            assert_eq!(err.code(), 8, "case {index} must be E_MUTATION_REJECTED");
            assert_eq!(err.name(), "E_MUTATION_REJECTED");
            assert!(err.record().contains("\"errors\":[{\"op_index\":"));
        }
        // The exact boundary, both sides: 100k chars is fine, 100k+1 is not.
        let exact: String = "x".repeat(MAX_RUN_TEXT_CHARS);
        let json = format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"{exact}"}}}}]}}"#
        );
        assert!(parse_transaction(&json).is_ok());
        // ...and the ceiling counts chars, not bytes: 100k 4-byte chars is
        // 400 kB of UTF-8 and still legal.
        let wide: String = "\u{1f600}".repeat(MAX_RUN_TEXT_CHARS);
        let json =
            format!(r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"{wide}"}}}}]}}"#);
        assert!(parse_transaction(&json).is_ok());
    }

    /// `undo` and `redo` parse alone, are refused beside anything else,
    /// and the envelope's `undo_group` is a short string or nothing.
    #[test]
    fn undo_and_redo_are_sole_ops_and_the_group_is_a_short_string() {
        assert_eq!(
            parse_transaction(r#"{"ops":[{"undo":{}}]}"#).unwrap(),
            vec![TxnOp::Undo]
        );
        assert_eq!(
            parse_transaction(r#"{"ops":[{"redo":{}}]}"#).unwrap(),
            vec![TxnOp::Redo]
        );
        assert_eq!(TxnOp::Undo.target(), None);
        assert_eq!(TxnOp::Redo.shape_hex(), None);
        let mixed = format!(
            r#"{{"ops":[{{"undo":{{}}}},{{"set_shape_transform":{{"target":"{HEX}","flip_h":true}}}}]}}"#
        );
        assert_eq!(parse_transaction(&mixed).unwrap_err().code(), 8);
        assert_eq!(
            parse_transaction(r#"{"ops":[{"redo":{}},{"undo":{}}]}"#)
                .unwrap_err()
                .code(),
            8
        );
        assert_eq!(
            parse_transaction(r#"{"ops":[{"undo":true}]}"#)
                .unwrap_err()
                .code(),
            1
        );

        assert_eq!(parse_undo_group(r#"{"ops":[]}"#).unwrap(), None);
        assert_eq!(
            parse_undo_group(r#"{"ops":[],"undo_group":null}"#).unwrap(),
            None
        );
        assert_eq!(
            parse_undo_group(r#"{"ops":[],"undo_group":"typing-7"}"#).unwrap(),
            Some("typing-7".to_string())
        );
        let long = "g".repeat(MAX_UNDO_GROUP_CHARS + 1);
        for bad in [
            r#"{"ops":[],"undo_group":5}"#.to_string(),
            r#"{"ops":[],"undo_group":""}"#.to_string(),
            format!(r#"{{"ops":[],"undo_group":"{long}"}}"#),
        ] {
            assert_eq!(parse_undo_group(&bad).unwrap_err().code(), 1, "{bad}");
        }
    }

    /// `reset_all` alone is fine; the refusal above is specifically about
    /// sharing a transaction — asserted so that test cannot pass for the
    /// wrong reason.
    #[test]
    fn reset_all_alone_is_accepted() {
        assert_eq!(
            parse_transaction(r#"{"ops":[{"reset_all":{}}]}"#)
                .unwrap()
                .len(),
            1
        );
    }

    /// Duplicate keys resolve last-wins, the same rule every other JSON
    /// argument parser in this crate documents.
    #[test]
    fn duplicate_fields_resolve_to_the_last_occurrence() {
        let json = format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p0:r0","text":"first","text":"last"}}}}]}}"#
        );
        match one_op(&json) {
            TxnOp::SetRunText { text, .. } => assert_eq!(text, "last"),
            other => panic!("wrong op: {other:?}"),
        }
    }

    /// DM-REQ-17's own three ops, unchanged and still in the spec's listing
    /// order, at the head of the set — plus whatever the sanctioned
    /// additive growth has appended since.
    ///
    /// **This test fired when `add_shape`/`delete_shape` landed, and that
    /// was the point.** It was written as a flat equality against three
    /// names to make any change to the op set a deliberate, visible act
    /// rather than a silent one. What it must keep protecting is not the
    /// number three — DM-REQ-17 explicitly provides for growth — but the
    /// two things growth must not disturb: the original three are still
    /// there, still spelled the same, still in the spec's own order, and
    /// every addition is accounted for by name here.
    #[test]
    fn supported_ops_keeps_dm_req_17s_own_three_at_its_head_in_order() {
        assert_eq!(
            &SUPPORTED_OPS[..3],
            &["set_run_text", "set_shape_transform", "reset_all"],
            "DM-REQ-17's frozen three must stay exactly as the spec lists them"
        );
        assert_eq!(
            &SUPPORTED_OPS[3..],
            &[
                "add_shape",
                "delete_shape",
                "set_run_style",
                "set_paragraph_align",
                "set_shape_fill",
                "reorder_shape_z",
                "duplicate_shape",
                "set_shape_line",
                "insert_paragraph",
                "delete_paragraph",
                "insert_run",
                "delete_run",
                "set_run_hyperlink",
                "set_paragraph_bullet",
                "set_shape_shadow",
                "group_shapes",
                "ungroup_shapes",
                "set_slide_background",
                "add_title",
                "add_slide",
                "set_run_strike",
                "set_run_caps",
                "set_run_spacing",
                "set_run_baseline",
                "set_paragraph_level",
                "set_paragraph_indent",
                "set_paragraph_direction",
                "set_shape_text_anchor",
                "set_shape_text_wrap",
                "set_shape_text_inset",
                "set_run_font",
                "set_run_highlight",
                "delete_slide",
                "reorder_slide",
                "duplicate_slide",
                "set_shape_gradient",
                "set_shape_picture_fill",
                "set_paragraph_line_spacing",
                "set_paragraph_space_before",
                "set_paragraph_space_after",
                "set_shape_text_vertical",
                "set_shape_autofit",
                "set_run_underline",
                "set_paragraph_bullet_size",
                "set_paragraph_bullet_color",
                "set_paragraph_bullet_font",
                "set_shape_text_columns",
                "set_shape_text_anchor_center",
                "set_shape_line_dash",
                "set_shape_line_cap",
                "set_shape_line_join",
                "set_shape_line_arrows",
                "set_run_language",
                "set_shape_geometry",
                "set_shape_adjust",
                "set_shape_name",
                "set_shape_alt_text",
                "set_shape_soft_edge",
                "set_slide_size",
                "set_theme",
                "set_slide_hidden",
                "set_slide_name",
                "set_shape_hidden",
                "set_shape_fill_alpha",
                "set_shape_line_alpha",
                "set_slide_transition",
                "set_slide_advance",
                "set_slide_notes",
                "align_shapes",
                "distribute_shapes",
                // 0.21: what formatting part of a run is made of.
                "split_run",
                // 0.24: the crop tool.
                "set_picture_crop",
                // 0.25: steps back and forward.
                "undo",
                "redo",
                // 0.26: a picture from a file.
                "add_picture",
            ],
            "every addition beyond the frozen three is named here deliberately; \
             see OP_SET_VERSION for the obligations adding one carries"
        );
    }

    /// **The additivity pin.** DM-REQ-17 permits the op set to grow
    /// "additively"; this is what stops that word being a claim rather than
    /// a property.
    ///
    /// Every transaction a three-op caller could write must still parse to
    /// exactly the same `TxnOp` it did before `add_shape`/`delete_shape`
    /// existed. The expected values here are written out literally rather
    /// than round-tripped, so a change to the *parser* cannot make this
    /// test agree with itself.
    #[test]
    fn the_original_three_ops_parse_exactly_as_before() {
        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{HEX}:p2:r7","text":"unchanged"}}}}]}}"#
        ))
        .expect("set_run_text must still parse");
        assert_eq!(
            ops,
            vec![TxnOp::SetRunText {
                target: format!("{HEX}:p2:r7"),
                shape_hex: HEX.to_string(),
                paragraph: 2,
                run: 7,
                text: "unchanged".to_string(),
            }]
        );

        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{HEX}","off_emu":{{"x":1,"y":-2}}}}}}]}}"#
        ))
        .expect("set_shape_transform must still parse");
        assert_eq!(
            ops,
            vec![TxnOp::SetShapeTransform {
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
                edit: ShapeTransformEdit {
                    off: Some((1, -2)),
                    ..ShapeTransformEdit::default()
                },
            }]
        );

        let ops =
            parse_transaction(r#"{"ops":[{"reset_all":{}}]}"#).expect("reset_all must still parse");
        assert_eq!(ops, vec![TxnOp::ResetAll]);

        // And the op-set version says growth happened, so a reader of the
        // constant and a reader of this test cannot disagree.
        assert_eq!(OP_SET_VERSION, "0.26");
        assert_eq!(
            &SUPPORTED_OPS[..3],
            &["set_run_text", "set_shape_transform", "reset_all"]
        );
    }

    /// The five ops of the 0.18 growth parse to exactly the values the
    /// engine needs -- an effect's defaults filled in, each op leaving
    /// the other half of `TransitionWrite` empty so the primitive keeps
    /// what the slide has.
    #[test]
    fn the_visibility_transparency_and_transition_ops_parse() {
        let one = |json: &str| {
            let mut ops = parse_transaction(&format!(r#"{{"ops":[{json}]}}"#))
                .unwrap_or_else(|e| panic!("{json}: {e}"));
            assert_eq!(ops.len(), 1);
            ops.remove(0)
        };

        assert_eq!(
            one(&format!(
                r#"{{"set_shape_hidden":{{"target":"{HEX}","hidden":true}}}}"#
            )),
            TxnOp::SetShapeIdentity {
                op: IdentityOp::Hidden,
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
                edit: IdentityWrite {
                    hidden: Some(true),
                    ..IdentityWrite::default()
                },
            }
        );
        assert_eq!(
            one(&format!(
                r#"{{"set_shape_line_alpha":{{"target":"{HEX}","alpha_pct1000":0}}}}"#
            )),
            TxnOp::SetShapeAlpha {
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
                which: AlphaTarget::Line,
                alpha_pct1000: 0,
            }
        );
        assert_eq!(
            one(r#"{"set_slide_transition":{"slide":2,"effect":"push"}}"#),
            TxnOp::SetSlideTransition {
                op: TransitionOp::Effect,
                slide: 2,
                edit: TransitionWrite {
                    effect: Some(TransitionEffect::Push {
                        toward: TransitionSide::Left,
                    }),
                    ..TransitionWrite::default()
                },
            },
            "a push with no direction travels left, ECMA's default"
        );
        assert_eq!(
            one(
                r#"{"set_slide_transition":{"slide":0,"effect":"split","direction":"vertical_in","speed":"medium"}}"#
            ),
            TxnOp::SetSlideTransition {
                op: TransitionOp::Effect,
                slide: 0,
                edit: TransitionWrite {
                    effect: Some(TransitionEffect::Split {
                        vertical: true,
                        inward: true,
                    }),
                    speed: Some(TransitionSpeed::Medium),
                    ..TransitionWrite::default()
                },
            }
        );
        assert_eq!(
            one(r#"{"set_slide_advance":{"slide":1,"after_ms":null}}"#),
            TxnOp::SetSlideTransition {
                op: TransitionOp::Advance,
                slide: 1,
                edit: TransitionWrite {
                    advance_after_ms: Some(None),
                    ..TransitionWrite::default()
                },
            },
            "null is a request to stop the timer, not an absent field"
        );
    }

    /// The 0.19 ops: notes, and the two arrange ops with their defaults
    /// for `relative_to` (one target aligns to the slide; fewer than three
    /// distribute across it).
    #[test]
    fn the_notes_and_arrange_ops_parse() {
        let one = |json: &str| {
            let mut ops = parse_transaction(&format!(r#"{{"ops":[{json}]}}"#))
                .unwrap_or_else(|e| panic!("{json}: {e}"));
            ops.remove(0)
        };
        assert_eq!(
            one(r#"{"set_slide_notes":{"slide":2,"text":""}}"#),
            TxnOp::SetSlideNotes {
                slide: 2,
                text: String::new()
            }
        );
        let other = "f".repeat(32);
        assert_eq!(
            one(&format!(
                r#"{{"align_shapes":{{"targets":["{HEX}"],"align":"middle"}}}}"#
            )),
            TxnOp::ArrangeShapes {
                op: ArrangeOp::Align(AlignEdge::Middle),
                targets: vec![HEX.to_string()],
                to_slide: true,
            }
        );
        assert_eq!(
            one(&format!(
                r#"{{"align_shapes":{{"targets":["{HEX}","{other}"],"align":"left"}}}}"#
            )),
            TxnOp::ArrangeShapes {
                op: ArrangeOp::Align(AlignEdge::Left),
                targets: vec![HEX.to_string(), other.clone()],
                to_slide: false,
            }
        );
        assert_eq!(
            one(&format!(
                r#"{{"distribute_shapes":{{"targets":["{HEX}","{other}"],"direction":"vertical"}}}}"#
            )),
            TxnOp::ArrangeShapes {
                op: ArrangeOp::Distribute { vertical: true },
                targets: vec![HEX.to_string(), other],
                to_slide: true,
            }
        );
        assert!(
            parse_transaction(&format!(
                r#"{{"ops":[{{"align_shapes":{{"targets":["{HEX}","{HEX}"],"align":"left"}}}}]}}"#
            ))
            .is_err(),
            "a shape named twice"
        );
    }

    /// `add_shape` parses every field, including the two optional ones, and
    /// `None` text stays `None` — it is a different document from `Some("")`
    /// (no `p:txBody` at all versus a deliberately empty run).
    #[test]
    fn add_shape_parses_its_whole_field_set() {
        let ops = parse_transaction(
            r#"{"ops":[{"add_shape":{"slide":3,"kind":"ellipse","off_emu":{"x":10,"y":-20},"ext_emu":{"cx":30,"cy":40},"text":"hi","name":"Blob"}}]}"#,
        )
        .expect("a full add_shape must parse");
        assert_eq!(
            ops,
            vec![TxnOp::AddShape {
                slide: 3,
                spec: NewShapeSpec {
                    kind: NewShapeKind::Ellipse,
                    off: (10, -20),
                    ext: (30, 40),
                    text: Some("hi".to_string()),
                    name: Some("Blob".to_string()),
                },
            }]
        );

        let ops = parse_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
        )
        .expect("the optional fields must really be optional");
        let TxnOp::AddShape { spec, .. } = &ops[0] else {
            panic!("expected an AddShape, got {:?}", ops[0]);
        };
        assert_eq!(spec.text, None, "absent text is None, never Some(\"\")");
        assert_eq!(spec.name, None);

        let ops = parse_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1},"text":""}}]}"#,
        )
        .expect("an explicitly empty text is legal");
        let TxnOp::AddShape { spec, .. } = &ops[0] else {
            panic!("expected an AddShape");
        };
        assert_eq!(
            spec.text,
            Some(String::new()),
            "an explicit empty string must not collapse to None"
        );
    }

    /// `add_shape`'s own refusals, each with the split DM-REQ-17 draws:
    /// shape/type problems are `E_INVALID_ARG`, value-range violations are
    /// `E_MUTATION_REJECTED`.
    #[test]
    fn add_shape_refuses_bad_kinds_extents_and_missing_geometry() {
        let invalid_arg = [
            // unknown kind
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"triangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
            // no slide
            r#"{"ops":[{"add_shape":{"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
            // negative slide index
            r#"{"ops":[{"add_shape":{"slide":-1,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
            // geometry is required on a creation, unlike on an edit
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","ext_emu":{"cx":1,"cy":1}}}]}"#,
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0}}}]}"#,
            // a pair missing a member
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
        ];
        for txn in invalid_arg {
            let err = parse_transaction(txn).expect_err("must be refused: {txn}");
            assert_eq!(
                err.code(),
                XnCode::InvalidArg.as_i32(),
                "{txn} should be E_INVALID_ARG, got {}",
                err.record()
            );
        }

        let rejected = [
            // DM-REQ-17's extent rule is 0 < c, so zero is out
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":0,"cy":1}}}]}"#,
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":-5}}}]}"#,
            // and 2^40 is the ceiling
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":1099511627777,"cy":1}}}]}"#,
        ];
        for txn in rejected {
            let err = parse_transaction(txn).expect_err("must be refused");
            assert_eq!(
                err.code(),
                XnCode::MutationRejected.as_i32(),
                "{txn} should be E_MUTATION_REJECTED, got {}",
                err.record()
            );
        }
    }

    /// An error inside `add_shape` must name `add_shape`, not the op whose
    /// parser happens to share the helper.
    #[test]
    fn a_field_error_names_the_op_it_actually_came_from() {
        let err = parse_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":"nope","y":0},"ext_emu":{"cx":1,"cy":1}}}]}"#,
        )
        .expect_err("a non-integer coordinate must be refused");
        // The MESSAGE, not the whole record: every refusal's `details` names
        // the full supported-op list, so a record-wide search for another
        // op's name always hits and would prove nothing.
        let message = err.message().to_string();
        assert!(
            message.contains("add_shape.off_emu.x"),
            "the message must name the op AND the field: {message}"
        );
        assert!(
            !message.contains("set_shape_transform"),
            "the message must not blame a different op: {message}"
        );
    }

    /// `delete_shape` takes the same bare-hex target `set_shape_transform`
    /// does, and rejects the composite run form for the same reason.
    #[test]
    fn delete_shape_takes_a_bare_shape_target_only() {
        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"delete_shape":{{"target":"{HEX}"}}}}]}}"#
        ))
        .expect("a bare shape target must parse");
        assert_eq!(
            ops,
            vec![TxnOp::DeleteShape {
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
            }]
        );

        for bad in [
            format!(r#"{{"ops":[{{"delete_shape":{{"target":"{HEX}:p0:r0"}}}}]}}"#),
            r#"{"ops":[{"delete_shape":{"target":"not-a-hex"}}]}"#.to_string(),
            r#"{"ops":[{"delete_shape":{}}]}"#.to_string(),
        ] {
            let err = parse_transaction(&bad).expect_err("must be refused");
            assert_eq!(
                err.code(),
                XnCode::InvalidArg.as_i32(),
                "{bad}: {}",
                err.record()
            );
        }
    }

    /// An unknown op name still lists what *is* accepted — now five names,
    /// so the discovery surface grew with the op set rather than going
    /// stale.
    #[test]
    fn an_unknown_op_lists_the_whole_current_op_set() {
        let err = parse_transaction(r#"{"ops":[{"teleport_shape":{}}]}"#)
            .expect_err("an unknown op must be refused");
        let record = err.record();
        for op in SUPPORTED_OPS {
            assert!(
                record.contains(op),
                "the refusal must name {op} as available: {record}"
            );
        }
        // And the version of the set that answered, so a caller comparing
        // two deployments can tell which list is newer.
        assert!(
            record.contains(&format!(r#""op_set_version":"{OP_SET_VERSION}""#)),
            "the refusal must say which op-set revision answered: {record}"
        );
    }

    /// The five style/order ops parse their whole field sets.
    #[test]
    fn the_style_and_order_ops_parse_their_field_sets() {
        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"set_run_style":{{"target":"{HEX}:p1:r2","bold":true,"italic":false,"underline":true,"size_centipt":2400,"color_rgb":"ff8800"}}}}]}}"#
        ))
        .expect("a full set_run_style must parse");
        assert_eq!(
            ops,
            vec![TxnOp::SetRunStyle {
                target: format!("{HEX}:p1:r2"),
                shape_hex: HEX.to_string(),
                paragraph: 1,
                run: 2,
                edit: RunStyleEdit {
                    color_rgb: Some((0xFF, 0x88, 0x00)),
                    bold: Some(true),
                    italic: Some(false),
                    underline: Some(true),
                    size_centipt: Some(2400),
                    ..RunStyleEdit::default()
                },
            }]
        );

        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"set_paragraph_align":{{"target":"{HEX}:p0","align":"center"}}}}]}}"#
        ))
        .expect("set_paragraph_align must parse");
        assert_eq!(
            ops,
            vec![TxnOp::SetParagraphAlign {
                target: format!("{HEX}:p0"),
                shape_hex: HEX.to_string(),
                paragraph: 0,
                align: Some(AlignKind::Center),
            }]
        );

        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"set_shape_fill":{{"target":"{HEX}","fill":{{"solid":"00FF00"}}}}}}]}}"#
        ))
        .expect("a solid fill must parse");
        assert_eq!(
            ops,
            vec![TxnOp::SetShapeFill {
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
                fill: ShapeFillEdit::Solid {
                    rgb_hex: "00FF00".to_string()
                },
            }]
        );

        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"reorder_shape_z":{{"target":"{HEX}","direction":"front"}}}}]}}"#
        ))
        .expect("reorder_shape_z must parse");
        assert_eq!(
            ops,
            vec![TxnOp::ReorderShapeZ {
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
                direction: ZOrderMove::ToFront,
            }]
        );

        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"duplicate_shape":{{"target":"{HEX}"}}}}]}}"#
        ))
        .expect("duplicate_shape must parse");
        assert_eq!(
            ops,
            vec![TxnOp::DuplicateShape {
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
                to_slide: None,
            }]
        );
    }

    /// 0.21: `split_run` names a run and a point strictly inside it.
    #[test]
    fn op_set_0_21_adds_split_run() {
        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"split_run":{{"target":"{HEX}:p1:r2","at":5}}}}]}}"#
        ))
        .expect("split_run parses");
        match &ops[0] {
            TxnOp::SplitRun {
                paragraph, run, at, ..
            } => assert_eq!((*paragraph, *run, *at), (1, 2, 5)),
            other => panic!("expected split_run, got {}", other.name()),
        }
        let err = parse_transaction(&format!(
            r#"{{"ops":[{{"split_run":{{"target":"{HEX}:p0:r0","at":0}}}}]}}"#
        ))
        .expect_err("a split at 0 is refused");
        assert_eq!(err.name(), "E_MUTATION_REJECTED", "{}", err.record());
        assert!(SUPPORTED_OPS.contains(&"split_run"));
    }

    /// The 0.20 additions: a line is a shape kind, and a duplicate can be
    /// told which slide to land on. Both are additive -- every transaction
    /// that parsed before parses to the value it did.
    #[test]
    fn op_set_0_20_adds_a_line_kind_and_a_duplicate_destination() {
        let ops = parse_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"line","off_emu":{"x":5,"y":6},"ext_emu":{"cx":100,"cy":0}}}]}"#,
        )
        .expect("a flat line parses");
        let TxnOp::AddShape { spec, .. } = &ops[0] else {
            panic!("expected add_shape");
        };
        assert_eq!(spec.kind, NewShapeKind::Line);
        assert_eq!(spec.ext, (100, 0), "a horizontal line has no height");
        assert_eq!(spec.text, None);

        // No length at all, and text on a line, are both refused.
        for bad in [
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"line","off_emu":{"x":0,"y":0},"ext_emu":{"cx":0,"cy":0}}}]}"#,
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"line","off_emu":{"x":0,"y":0},"ext_emu":{"cx":9,"cy":9},"text":"x"}}]}"#,
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"line","off_emu":{"x":0,"y":0},"ext_emu":{"cx":-1,"cy":9}}}]}"#,
        ] {
            let err = parse_transaction(bad).expect_err("must be refused");
            assert_eq!(err.name(), "E_MUTATION_REJECTED", "{}", err.record());
        }
        // A zero extent is still refused for the kinds it always was.
        parse_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":100,"cy":0}}}]}"#,
        )
        .expect_err("a flat rectangle is still nothing");

        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"duplicate_shape":{{"target":"{HEX}","slide":2}}}}]}}"#
        ))
        .expect("a destination parses");
        assert_eq!(
            ops,
            vec![TxnOp::DuplicateShape {
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
                to_slide: Some(2),
            }]
        );
        assert_eq!(ops[0].destination_slide_index(), Some(2));
        assert!(SUPPORTED_SHAPE_KINDS.contains(&"line"));
    }

    /// **`align: null` and an absent `align` are different things**, and
    /// the grammar must keep them apart: `null` means "remove the
    /// attribute, restore inheritance", while omitting the field is a
    /// malformed op. Collapsing the two would make a typo silently perform
    /// a deinherit.
    #[test]
    fn a_null_alignment_clears_it_while_an_absent_one_is_malformed() {
        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"set_paragraph_align":{{"target":"{HEX}:p0","align":null}}}}]}}"#
        ))
        .expect("an explicit null must parse");
        let TxnOp::SetParagraphAlign { align, .. } = &ops[0] else {
            panic!("expected SetParagraphAlign");
        };
        assert_eq!(
            *align, None,
            "null means clear, and reaches the engine as None"
        );

        let err = parse_transaction(&format!(
            r#"{{"ops":[{{"set_paragraph_align":{{"target":"{HEX}:p0"}}}}]}}"#
        ))
        .expect_err("an absent align must be refused, not treated as null");
        assert_eq!(err.code(), XnCode::InvalidArg.as_i32(), "{}", err.record());
    }

    /// `set_shape_fill` takes two differently-shaped values, and the string
    /// one is not a colour.
    #[test]
    fn set_shape_fill_accepts_a_solid_object_or_the_none_string() {
        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"set_shape_fill":{{"target":"{HEX}","fill":"none"}}}}]}}"#
        ))
        .expect(r#""none" must parse"#);
        let TxnOp::SetShapeFill { fill, .. } = &ops[0] else {
            panic!("expected SetShapeFill");
        };
        assert!(matches!(fill, ShapeFillEdit::None));

        for bad in [
            format!(
                r#"{{"ops":[{{"set_shape_fill":{{"target":"{HEX}","fill":"transparent"}}}}]}}"#
            ),
            format!(r#"{{"ops":[{{"set_shape_fill":{{"target":"{HEX}"}}}}]}}"#),
            format!(r#"{{"ops":[{{"set_shape_fill":{{"target":"{HEX}","fill":{{}}}}}}]}}"#),
        ] {
            assert!(parse_transaction(&bad).is_err(), "must be refused: {bad}");
        }
    }

    /// Colours are six bare hex digits. A `#` prefix is REFUSED rather than
    /// stripped: two accepted spellings for one value leaves a caller
    /// unsure which is canonical, and the write primitives accept only one.
    #[test]
    fn colours_are_six_bare_hex_digits_and_a_hash_prefix_is_refused() {
        for good in ["000000", "ffffff", "AbCdEf"] {
            let txn = format!(
                r#"{{"ops":[{{"set_run_style":{{"target":"{HEX}:p0:r0","color_rgb":"{good}"}}}}]}}"#
            );
            assert!(parse_transaction(&txn).is_ok(), "{good} must be accepted");
        }
        for bad in ["#ffffff", "fff", "ffffffff", "gggggg", ""] {
            let txn = format!(
                r#"{{"ops":[{{"set_run_style":{{"target":"{HEX}:p0:r0","color_rgb":"{bad}"}}}}]}}"#
            );
            let err = parse_transaction(&txn).expect_err("must be refused: {bad}");
            assert_eq!(
                err.code(),
                XnCode::MutationRejected.as_i32(),
                "{bad}: {}",
                err.record()
            );
        }
    }

    /// An all-absent `set_run_style` is a refusal, not a silent success —
    /// the same rule `set_shape_transform` already applies.
    #[test]
    fn a_run_style_naming_no_field_is_refused() {
        let err = parse_transaction(&format!(
            r#"{{"ops":[{{"set_run_style":{{"target":"{HEX}:p0:r0"}}}}]}}"#
        ))
        .expect_err("an empty style edit must be refused");
        assert_eq!(err.code(), XnCode::MutationRejected.as_i32());
        assert!(err.message().contains("at least one"), "{}", err.message());
    }

    /// The paragraph target is this grammar's third form, and it is
    /// distinct from both neighbours: a run target has one segment too
    /// many, a bare shape id one too few.
    #[test]
    fn the_paragraph_target_form_is_distinct_from_shape_and_run_targets() {
        assert_eq!(
            parse_paragraph_target(&format!("{HEX}:p3")).expect("valid"),
            (HEX.to_string(), 3)
        );
        for bad in [
            format!("{HEX}:p0:r0"),
            HEX.to_string(),
            format!("{HEX}:r0"),
            format!("{HEX}:p+0"),
            format!("{HEX}:pX"),
        ] {
            assert!(
                parse_paragraph_target(&bad).is_err(),
                "{bad} must not parse as a paragraph target"
            );
        }
    }

    /// Unknown enum values list what *is* accepted, the same discovery
    /// shape unknown op names and shape kinds already use.
    #[test]
    fn unknown_alignments_and_directions_list_the_accepted_values() {
        let err = parse_transaction(&format!(
            r#"{{"ops":[{{"set_paragraph_align":{{"target":"{HEX}:p0","align":"middle"}}}}]}}"#
        ))
        .expect_err("an unknown alignment must be refused");
        for name in SUPPORTED_ALIGNMENTS {
            assert!(err.record().contains(name), "{}", err.record());
        }

        let err = parse_transaction(&format!(
            r#"{{"ops":[{{"reorder_shape_z":{{"target":"{HEX}","direction":"up"}}}}]}}"#
        ))
        .expect_err("an unknown direction must be refused");
        for name in SUPPORTED_Z_DIRECTIONS {
            assert!(err.record().contains(name), "{}", err.record());
        }
    }

    /// The six text-structure / line / hyperlink ops parse their field
    /// sets, across all three target forms.
    #[test]
    fn the_structure_ops_parse_across_all_three_target_forms() {
        // Shape target + index, because the paragraph does not exist yet.
        assert_eq!(
            parse_transaction(&format!(
                r#"{{"ops":[{{"insert_paragraph":{{"target":"{HEX}","at":2,"text":"hi"}}}}]}}"#
            ))
            .expect("insert_paragraph"),
            vec![TxnOp::InsertParagraph {
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
                at: 2,
                text: "hi".to_string(),
            }]
        );
        // Paragraph target, because it does.
        assert_eq!(
            parse_transaction(&format!(
                r#"{{"ops":[{{"delete_paragraph":{{"target":"{HEX}:p3"}}}}]}}"#
            ))
            .expect("delete_paragraph"),
            vec![TxnOp::DeleteParagraph {
                target: format!("{HEX}:p3"),
                shape_hex: HEX.to_string(),
                paragraph: 3,
            }]
        );
        // Paragraph target + index, one level down from insert_paragraph.
        assert_eq!(
            parse_transaction(&format!(
                r#"{{"ops":[{{"insert_run":{{"target":"{HEX}:p1","at":0,"text":"x"}}}}]}}"#
            ))
            .expect("insert_run"),
            vec![TxnOp::InsertRun {
                target: format!("{HEX}:p1"),
                shape_hex: HEX.to_string(),
                paragraph: 1,
                at: 0,
                text: "x".to_string(),
            }]
        );
        // Run target.
        assert_eq!(
            parse_transaction(&format!(
                r#"{{"ops":[{{"delete_run":{{"target":"{HEX}:p1:r4"}}}}]}}"#
            ))
            .expect("delete_run"),
            vec![TxnOp::DeleteRun {
                target: format!("{HEX}:p1:r4"),
                shape_hex: HEX.to_string(),
                paragraph: 1,
                run: 4,
            }]
        );
        assert_eq!(
            parse_transaction(&format!(
                r#"{{"ops":[{{"set_shape_line":{{"target":"{HEX}","color_rgb":"0033CC","width_emu":38100}}}}]}}"#
            ))
            .expect("set_shape_line"),
            vec![TxnOp::SetShapeLine {
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
                line: ShapeLineEdit {
                    rgb_hex: Some("0033CC".to_string()),
                    width_emu: Some(38100),
                    // Spelled out rather than `..default()`: this is the
                    // additivity pin, and it asserts that the four style
                    // fields a later batch added stay untouched by the
                    // original op.
                    cap: None,
                    dash: None,
                    join: None,
                    head_end: None,
                    tail_end: None,
                },
            }]
        );
        assert_eq!(
            parse_transaction(&format!(
                r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{HEX}:p0:r0","url":"https://example.com"}}}}]}}"#
            ))
            .expect("set_run_hyperlink"),
            vec![TxnOp::SetRunHyperlink {
                target: format!("{HEX}:p0:r0"),
                shape_hex: HEX.to_string(),
                paragraph: 0,
                run: 0,
                url: Some("https://example.com".to_string()),
            }]
        );
    }

    /// **The op-to-target-form mapping is not interchangeable**, and this
    /// is what stops a caller silently addressing the wrong thing: an op
    /// that names an existing node takes that node's target, and an op that
    /// creates one takes its parent's plus an index.
    #[test]
    fn each_structure_op_accepts_only_its_own_target_form() {
        let shape = HEX.to_string();
        let para = format!("{HEX}:p0");
        let run = format!("{HEX}:p0:r0");

        // Each row: op, the ONE target form it accepts, and the two it must not.
        let cases: [(&str, &str, [&str; 2]); 4] = [
            ("delete_paragraph", &para, [&shape, &run]),
            ("delete_run", &run, [&shape, &para]),
            ("insert_paragraph", &shape, [&para, &run]),
            ("insert_run", &para, [&shape, &run]),
        ];
        for (op, good, bad_forms) in cases {
            let extra = if op.starts_with("insert") {
                r#","at":0,"text":"t""#
            } else {
                ""
            };
            let ok = format!(r#"{{"ops":[{{"{op}":{{"target":"{good}"{extra}}}}}]}}"#);
            if let Err(e) = parse_transaction(&ok) {
                panic!("{op} must accept {good}: {}", e.record());
            }
            for bad in bad_forms {
                let txn = format!(r#"{{"ops":[{{"{op}":{{"target":"{bad}"{extra}}}}}]}}"#);
                assert!(
                    parse_transaction(&txn).is_err(),
                    "{op} must not accept the target form {bad}"
                );
            }
        }
    }

    /// `url: null` removes, an absent `url` is malformed, and an empty
    /// string is rejected as a value — three distinct outcomes that a
    /// laxer grammar would collapse into one.
    #[test]
    fn a_hyperlink_url_distinguishes_null_absent_and_empty() {
        let ops = parse_transaction(&format!(
            r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{HEX}:p0:r0","url":null}}}}]}}"#
        ))
        .expect("null must parse as a removal");
        let TxnOp::SetRunHyperlink { url, .. } = &ops[0] else {
            panic!("expected SetRunHyperlink");
        };
        assert_eq!(*url, None);

        let absent = parse_transaction(&format!(
            r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{HEX}:p0:r0"}}}}]}}"#
        ))
        .expect_err("an absent url must be malformed");
        assert_eq!(absent.code(), XnCode::InvalidArg.as_i32());

        let empty = parse_transaction(&format!(
            r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{HEX}:p0:r0","url":""}}}}]}}"#
        ))
        .expect_err("an empty url must be rejected as a value");
        assert_eq!(empty.code(), XnCode::MutationRejected.as_i32());
        assert!(empty.message().contains("use null"), "{}", empty.message());
    }

    /// `set_shape_line` refuses an empty edit and a negative width, the
    /// same value discipline every other optional-fielded op follows.
    #[test]
    fn set_shape_line_refuses_an_empty_edit_and_a_negative_width() {
        let empty = parse_transaction(&format!(
            r#"{{"ops":[{{"set_shape_line":{{"target":"{HEX}"}}}}]}}"#
        ))
        .expect_err("an edit naming nothing must be refused");
        assert_eq!(empty.code(), XnCode::MutationRejected.as_i32());

        let negative = parse_transaction(&format!(
            r#"{{"ops":[{{"set_shape_line":{{"target":"{HEX}","width_emu":-1}}}}]}}"#
        ))
        .expect_err("a negative width must be refused");
        assert_eq!(negative.code(), XnCode::MutationRejected.as_i32());
    }

    /// An insert index is an ordinal: negative is a caller mistake with its
    /// own message, not a conversion failure reported later.
    #[test]
    fn a_negative_insert_index_is_refused_as_an_index() {
        for txn in [
            format!(
                r#"{{"ops":[{{"insert_paragraph":{{"target":"{HEX}","at":-1,"text":"x"}}}}]}}"#
            ),
            format!(r#"{{"ops":[{{"insert_run":{{"target":"{HEX}:p0","at":-1,"text":"x"}}}}]}}"#),
        ] {
            let err = parse_transaction(&txn).expect_err("must be refused");
            assert_eq!(err.code(), XnCode::InvalidArg.as_i32(), "{}", err.record());
            assert!(
                err.message().contains("0-based index"),
                "the message must say what was wrong: {}",
                err.message()
            );
        }
    }

    /// The seven slide/group/bullet/shadow ops parse their field sets.
    #[test]
    fn the_slide_group_and_decoration_ops_parse() {
        assert_eq!(
            parse_transaction(r#"{"ops":[{"add_slide":{}}]}"#).expect("add_slide"),
            vec![TxnOp::AddSlide]
        );
        assert_eq!(
            parse_transaction(r#"{"ops":[{"add_title":{"slide":2,"text":"Agenda"}}]}"#)
                .expect("add_title"),
            vec![TxnOp::AddTitle {
                slide: 2,
                text: "Agenda".to_string()
            }]
        );
        assert_eq!(
            parse_transaction(
                r#"{"ops":[{"set_slide_background":{"slide":0,"fill":{"solid":"102030"}}}]}"#
            )
            .expect("set_slide_background"),
            vec![TxnOp::SetSlideBackground {
                slide: 0,
                fill: SlideBackgroundEdit::Solid {
                    rgb_hex: "102030".to_string()
                },
            }]
        );
        let other = "fedcba9876543210fedcba9876543210";
        assert_eq!(
            parse_transaction(&format!(
                r#"{{"ops":[{{"group_shapes":{{"targets":["{HEX}","{other}"]}}}}]}}"#
            ))
            .expect("group_shapes"),
            vec![TxnOp::GroupShapes {
                targets: vec![HEX.to_string(), other.to_string()]
            }]
        );
        assert_eq!(
            parse_transaction(&format!(
                r#"{{"ops":[{{"set_paragraph_bullet":{{"target":"{HEX}:p0","bullet":{{"char":"\u2022"}}}}}}]}}"#
            ))
            .expect("a glyph bullet"),
            vec![TxnOp::SetParagraphBullet {
                target: format!("{HEX}:p0"),
                shape_hex: HEX.to_string(),
                paragraph: 0,
                bullet: ParagraphBulletEdit::Char { ch: '\u{2022}' },
            }]
        );
        assert_eq!(
            parse_transaction(&format!(
                r#"{{"ops":[{{"set_shape_shadow":{{"target":"{HEX}","shadow":{{"color_rgb":"000000","alpha_pct1000":40000,"blur_emu":38100,"dist_emu":25400,"direction_60kdeg":2700000}}}}}}]}}"#
            ))
            .expect("a shadow"),
            vec![TxnOp::SetShapeShadow {
                target: HEX.to_string(),
                shape_hex: HEX.to_string(),
                shadow: Some(ShapeShadowEdit {
                    rgb_hex: "000000".to_string(),
                    alpha_pct1000: 40_000,
                    blur_emu: 38_100,
                    dist_emu: 25_400,
                    direction_60kdeg: 2_700_000,
                }),
            }]
        );
    }

    /// `group_shapes`'s count and distinctness rules are properties of the
    /// REQUEST, so they are refused before the document is consulted.
    #[test]
    fn group_shapes_refuses_fewer_than_two_and_repeated_targets() {
        let one = format!(r#"{{"ops":[{{"group_shapes":{{"targets":["{HEX}"]}}}}]}}"#);
        let err = parse_transaction(&one).expect_err("one member is not a group");
        assert_eq!(
            err.code(),
            XnCode::MutationRejected.as_i32(),
            "{}",
            err.record()
        );

        let twice = format!(r#"{{"ops":[{{"group_shapes":{{"targets":["{HEX}","{HEX}"]}}}}]}}"#);
        let err = parse_transaction(&twice).expect_err("the same shape twice");
        assert_eq!(
            err.code(),
            XnCode::MutationRejected.as_i32(),
            "{}",
            err.record()
        );
        assert!(err.message().contains("twice"), "{}", err.message());

        let empty = r#"{"ops":[{"group_shapes":{"targets":[]}}]}"#;
        assert!(
            parse_transaction(empty).is_err(),
            "an empty list is not a group"
        );
    }

    /// A bullet glyph is exactly one Unicode scalar value. A combining
    /// sequence is refused rather than silently truncated to its first
    /// scalar, which would write a different glyph than the one asked for.
    #[test]
    fn a_multi_scalar_bullet_glyph_is_refused_not_truncated() {
        let txn = format!(
            r#"{{"ops":[{{"set_paragraph_bullet":{{"target":"{HEX}:p0","bullet":{{"char":"e\u0301"}}}}}}]}}"#
        );
        let err = parse_transaction(&txn).expect_err("two scalars must be refused");
        assert_eq!(
            err.code(),
            XnCode::MutationRejected.as_i32(),
            "{}",
            err.record()
        );
    }

    /// `add_slide` takes no fields but must still be an object — the same
    /// rule `reset_all` follows, because `{"add_slide":true}` is a typo.
    #[test]
    fn add_slide_must_still_be_an_object() {
        assert!(parse_transaction(r#"{"ops":[{"add_slide":true}]}"#).is_err());
        assert!(parse_transaction(r#"{"ops":[{"add_slide":{}}]}"#).is_ok());
    }
}
