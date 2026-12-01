//! The small op families that share one parser each: run, line, paragraph
//! and body attributes, identity, transitions and arranging.

use xenon_model::edit::AlphaTarget;

/// The op set this build accepts: DM-REQ-17's original three in the spec's
/// own listing order, then the two this workspace added. Used both to build
/// the `supported_ops` error detail and to reject an op name outside it.
///
/// See [`OP_SET_VERSION`](super::supported::OP_SET_VERSION) for what adding to this list obligated.
/// Which `a:rPr` attribute a [`TxnOp::SetRunAttr`](super::txn_op::TxnOp::SetRunAttr) writes.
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
    /// whole [`UnderlineKind`](xenon_model::tree::UnderlineKind) vocabulary.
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

/// Which of `a:ln`'s own style properties a [`TxnOp::SetLineAttr`](super::txn_op::TxnOp::SetLineAttr)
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

/// Which `a:pPr` attribute a [`TxnOp::SetParaAttr`](super::txn_op::TxnOp::SetParaAttr) writes.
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

/// Which `a:bodyPr` attributes a [`TxnOp::SetBodyAttr`](super::txn_op::TxnOp::SetBodyAttr) writes.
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

/// Which `p:cNvPr` attributes a [`TxnOp::SetShapeIdentity`](super::txn_op::TxnOp::SetShapeIdentity) writes.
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

/// Which half of a slide's `p:transition` a [`TxnOp::SetSlideTransition`](super::txn_op::TxnOp::SetSlideTransition)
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

/// What one [`TxnOp::ArrangeShapes`](super::txn_op::TxnOp::ArrangeShapes) does to its targets.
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
