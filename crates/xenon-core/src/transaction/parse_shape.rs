//! The shape ops' parsers: transform, adding and deleting, fills, lines,
//! order, shadows and groups.

use super::attr_ops::LineAttrOp;
use super::fields::{
    bool_field, integer_field, last_field, lookup_or_reject, named_list_detail, op_body_fields,
    optional_string, pair_field, parse_rgb_triplet, parse_shape_target, required_pair,
    required_string,
};
use super::parse::{invalid_arg, rejected};
use super::supported::{
    MAX_EXTENT_EMU, MAX_RUN_TEXT_CHARS, STAGE, SUPPORTED_ARROWS, SUPPORTED_DASHES,
    SUPPORTED_SHAPE_KINDS, SUPPORTED_Z_DIRECTIONS,
};
use super::txn_op::TxnOp;
use crate::error::{json_string, XnCode, XnError};
use crate::json::{array_elements, decode_base64, object_fields, parse_string};
use xenon_model::edit::{
    ImageFormat, LineCapKind, LineEndSize, LineEndWrite, LineJoinKind, NewShapeKind, NewShapeSpec,
    ShapeFillEdit, ShapeGradientEdit, ShapeLineEdit, ShapeShadowEdit, ShapeTransformEdit,
    ZOrderMove,
};

pub(super) fn parse_set_shape_transform(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_add_shape(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_add_picture(index: usize, body: &str) -> Result<TxnOp, XnError> {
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

pub(super) fn parse_delete_shape(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "delete_shape", body)?;
    let target = required_string(index, "delete_shape", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    Ok(TxnOp::DeleteShape { target, shape_hex })
}

/// `{"supported_shape_kinds":[...]}` — the same "tell the caller what *is*
/// accepted" detail shape `supported_ops_detail` uses for op names.
fn supported_shape_kinds_detail() -> String {
    let items: Vec<String> = SUPPORTED_SHAPE_KINDS
        .iter()
        .map(|k| json_string(k))
        .collect();
    format!("{{\"supported_shape_kinds\":[{}]}}", items.join(","))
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
pub(super) fn parse_set_shape_picture_fill(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_shape_gradient(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_line_attr(
    index: usize,
    body: &str,
    op: LineAttrOp,
) -> Result<TxnOp, XnError> {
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

/// `set_shape_fill{target:"<hex>", fill}` where `fill` is either
/// `{"solid":"RRGGBB"}` or the string `"none"`.
///
/// **`"none"` writes an explicit `<a:noFill/>`; it does not remove the
/// fill.** That is `xenon_model::edit::ShapeFillEdit::None`'s own
/// documented meaning and the grammar keeps the same word rather than
/// inventing a clearer one, so a reader moving between the two layers does
/// not have to translate. There is no spelling for "return this shape to
/// inheriting its fill" because no write primitive offers it.
pub(super) fn parse_set_shape_fill(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_reorder_shape_z(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_duplicate_shape(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_shape_line(index: usize, body: &str) -> Result<TxnOp, XnError> {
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

/// `set_shape_shadow{target:"<hex>", shadow}` where `shadow` is `null` (to
/// remove) or `{color_rgb, alpha_pct1000, blur_emu, dist_emu,
/// direction_60kdeg}` — all five required, because a shadow has no
/// sensible partial form and no prior value to leave unchanged.
pub(super) fn parse_set_shape_shadow(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_group_shapes(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_ungroup_shapes(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "ungroup_shapes", body)?;
    let target = required_string(index, "ungroup_shapes", &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    Ok(TxnOp::UngroupShapes { target, shape_hex })
}
