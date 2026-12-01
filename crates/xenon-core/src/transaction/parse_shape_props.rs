//! More shape ops' parsers: soft edge, crop, adjustments, identity,
//! transparency, arranging and geometry.

use super::attr_ops::{alpha_op_name, ArrangeOp, IdentityOp};
use super::fields::{
    bool_field, integer_field, last_field, lookup_or_reject, named_list_detail, op_body_fields,
    optional_string, parse_shape_target, required_string,
};
use super::parse::{invalid_arg, rejected};
use super::supported::{STAGE, SUPPORTED_ALIGN_EDGES, SUPPORTED_GEOMETRIES};
use super::txn_op::TxnOp;
use crate::error::{XnCode, XnError};
use crate::json::{array_elements, parse_string};
use xenon_model::edit::{AdjustWrite, AlphaTarget, IdentityWrite};

/// `set_shape_soft_edge{target, radius_emu}`.
///
/// **`radius_emu` is required but nullable**, the same distinction
/// `set_paragraph_align`'s own `align` makes: omitting the field is a
/// caller mistake, since this op exists only to set a radius, while
/// `null` is a real request to remove the effect. Collapsing the two
/// would make a typo indistinguishable from a deliberate clear.
pub(super) fn parse_set_shape_soft_edge(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_picture_crop(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_shape_adjust(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_shape_identity(
    index: usize,
    body: &str,
    op: IdentityOp,
) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_shape_alpha(
    index: usize,
    body: &str,
    which: AlphaTarget,
) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_align_shapes(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_distribute_shapes(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_shape_geometry(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
