//! [`TxnOp`]: one parsed op, and what it is called.

use super::attr_ops::{
    alpha_op_name, ArrangeOp, BodyAttrOp, IdentityOp, LineAttrOp, ParaAttrOp, RunAttrOp,
    TransitionOp,
};
use xenon_model::edit::{
    AdjustWrite, AlphaTarget, BodyPropsEdit, IdentityWrite, ImageFormat, NewShapeKind,
    NewShapeSpec, NewTableSpec, ParaPropsEdit, ParagraphBulletEdit, RunStyleEdit, ShapeFillEdit,
    ShapeGradientEdit, ShapeLineEdit, ShapeShadowEdit, ShapeTransformEdit, SlideBackgroundEdit,
    SlideLayoutKind, TableEdit, TransitionWrite, ZOrderMove,
};
use xenon_model::tree::AlignKind;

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
    /// `add_slide{layout?, near?}` — **no target at all**. Reports the new
    /// slide's id in `created` and its 0-based presentation index in
    /// `slide`.
    ///
    /// With no `layout` the slide is empty and on slide 1's layout, as it
    /// has always been. With one -- a kind of slide, by name -- it arrives
    /// with that kind's placeholders, on the deck's own layout of the kind
    /// (built, when the deck has none), chosen to match the slide at
    /// `near` (the last slide when none is named).
    AddSlide(NewSlide),
    /// `add_table{slide, rows, cols, off_emu, ext_emu}` -- a new table, in
    /// front of everything on the slide. Reports its id in `created`.
    AddTable { slide: u32, spec: NewTableSpec },
    /// The seven ops on a table that exists (`set_table_cell_text`,
    /// `insert_table_row`, `delete_table_row`, `insert_table_column`,
    /// `delete_table_column`, `set_table_column_width`,
    /// `set_table_row_height`): the table's shape `target`, and what to do
    /// to the table at it. One variant, named by its `edit`, for the
    /// reason [`TxnOp::SetRunAttr`] is one.
    TableOp {
        target: String,
        shape_hex: String,
        edit: TableEdit,
    },
}

/// What an `add_slide` op asks for beyond "one more slide".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NewSlide {
    /// The kind of slide; none for an empty slide on slide 1's layout.
    pub(crate) layout: Option<SlideLayoutKind>,
    /// The slide (0-based) the new one's layout should match.
    pub(crate) near: Option<u32>,
}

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
            TxnOp::AddSlide { .. } => "add_slide",
            TxnOp::AddTable { .. } => "add_table",
            TxnOp::TableOp { edit, .. } => edit.op_name(),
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
            | TxnOp::TableOp { target, .. }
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
            | TxnOp::AddTable { .. }
            | TxnOp::GroupShapes { .. }
            | TxnOp::SetSlideBackground { .. }
            | TxnOp::AddTitle { .. }
            | TxnOp::AddSlide { .. }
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
            | TxnOp::AddTable { slide, .. }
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
            // `add_slide`'s own optional ordinal: the slide the new one is
            // to match.
            TxnOp::AddSlide(new) => new.near,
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
            | TxnOp::TableOp { shape_hex, .. }
            | TxnOp::UngroupShapes { shape_hex, .. } => Some(shape_hex),
            TxnOp::ResetAll
            | TxnOp::Undo
            | TxnOp::Redo
            | TxnOp::AddShape { .. }
            | TxnOp::AddPicture { .. }
            | TxnOp::AddTable { .. }
            | TxnOp::GroupShapes { .. }
            | TxnOp::SetSlideBackground { .. }
            | TxnOp::AddTitle { .. }
            | TxnOp::AddSlide { .. }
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

/// [`ZOrderMove`] back to the spelling this grammar accepts. Exhaustive by
/// construction, so a new variant in `xenon-model` fails to compile here
/// until this grammar decides what to call it.
pub(super) fn z_name(direction: ZOrderMove) -> &'static str {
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
pub(super) fn shape_kind_name(kind: NewShapeKind) -> &'static str {
    match kind {
        NewShapeKind::TextBox => "textbox",
        NewShapeKind::Rectangle => "rectangle",
        NewShapeKind::Ellipse => "ellipse",
        NewShapeKind::Line => "line",
    }
}
