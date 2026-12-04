//! Equality of two [`TxnOp`]s, field by field.

use super::txn_op::{shape_kind_name, z_name, TxnOp};
use xenon_model::edit::{NewShapeSpec, RunStyleEdit, ShapeFillEdit, ShapeTransformEdit};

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
            (TxnOp::AddSlide(a), TxnOp::AddSlide(b)) => a == b,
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
            _ => table_ops_eq(self, other),
        }
    }
}

impl Eq for TxnOp {}

/// The table ops (op set 0.28), compared: the last arm of
/// [`TxnOp`]'s `eq`, and `false` for any other pair.
fn table_ops_eq(a: &TxnOp, b: &TxnOp) -> bool {
    match (a, b) {
        (
            TxnOp::AddTable {
                slide: a_slide,
                spec: a_spec,
            },
            TxnOp::AddTable {
                slide: b_slide,
                spec: b_spec,
            },
        ) => (a_slide, a_spec) == (b_slide, b_spec),
        (
            TxnOp::TableOp {
                target: a_target,
                shape_hex: a_hex,
                edit: a_edit,
            },
            TxnOp::TableOp {
                target: b_target,
                shape_hex: b_hex,
                edit: b_edit,
            },
        ) => (a_target, a_hex, a_edit) == (b_target, b_hex, b_edit),
        _ => false,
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
