//! The slide ops' parsers: lifecycle, size, visibility, name, transitions,
//! notes, background, title and theme.

use super::attr_ops::TransitionOp;
use super::fields::{
    bool_field, check_text_ceiling, integer_field, last_field, lookup_or_reject, named_list_detail,
    op_body_fields, optional_string, parse_rgb_triplet, parse_slide_index, required_slide,
    required_string, slide_index_field,
};
use super::parse::{invalid_arg, rejected};
use super::supported::{
    ORIGINAL_LOOK, STAGE, SUPPORTED_SLIDE_LAYOUTS, SUPPORTED_SPLITS, SUPPORTED_TRANSITIONS,
    SUPPORTED_TRANSITION_SIDES, SUPPORTED_TRANSITION_SPEEDS,
};
use super::txn_op::{NewSlide, TxnOp};
use crate::error::{XnCode, XnError};
use crate::json::object_fields;
use xenon_model::edit::{
    SlideBackgroundEdit, SlideLayoutKind, TransitionEffect, TransitionSide, TransitionWrite,
    SLIDE_SIZE_PRESETS,
};

/// `add_slide{layout?, near?}`.
///
/// Both fields are optional, and `{}` is the op it has always been: an
/// empty slide on slide 1's layout. The value must still be an object --
/// `{"add_slide":true}` is a typo, not a request -- the same rule
/// `reset_all` follows.
///
/// `layout` is one of [`SUPPORTED_SLIDE_LAYOUTS`], a kind of slide rather
/// than the name of a layout: layouts are named by whatever made the deck,
/// and a caller cannot know those names. `near` is a 0-based slide index,
/// and means something only with `layout`: without one there is no layout
/// to choose, so a `near` on its own is refused rather than ignored.
pub(super) fn parse_add_slide(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "add_slide", body)?;
    let layout = match optional_string(index, "add_slide", &fields, "layout")? {
        Some(word) => Some(SlideLayoutKind::from_name(&word).ok_or_else(|| {
            XnError::with_details(
                XnCode::InvalidArg,
                STAGE,
                format!("ops[{index}].add_slide.layout {word:?} is not a supported value"),
                &named_list_detail("supported_layouts", &SUPPORTED_SLIDE_LAYOUTS),
            )
        })?),
        None => None,
    };
    let near = match integer_field(index, "add_slide", &fields, "near")? {
        Some(raw) => Some(u32::try_from(raw).map_err(|_| {
            invalid_arg(&format!(
                "ops[{index}].add_slide.near {raw} is not a 0-based slide index"
            ))
        })?),
        None => None,
    };
    if near.is_some() && layout.is_none() {
        return Err(invalid_arg(&format!(
            "ops[{index}].add_slide.near says which slide the new one's layout should match, \
             and means nothing without \"layout\""
        )));
    }
    Ok(TxnOp::AddSlide(NewSlide { layout, near }))
}

/// `delete_slide{slide}`.
pub(super) fn parse_delete_slide(index: usize, body: &str) -> Result<TxnOp, XnError> {
    Ok(TxnOp::DeleteSlide {
        slide: parse_slide_index(index, "delete_slide", body)?,
    })
}

/// `duplicate_slide{slide}`.
pub(super) fn parse_duplicate_slide(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_reorder_slide(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "reorder_slide", body)?;
    Ok(TxnOp::ReorderSlide {
        slide: slide_index_field(index, "reorder_slide", &fields, "slide")?,
        to: slide_index_field(index, "reorder_slide", &fields, "to")?,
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
pub(super) fn parse_set_slide_size(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_slide_hidden(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_slide_name(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_slide_name", body)?;
    let slide = required_slide(index, "set_slide_name", &fields)?;
    let name = required_string(index, "set_slide_name", &fields, "name")?;
    Ok(TxnOp::SetSlideName { slide, name })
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
pub(super) fn parse_set_slide_transition(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_slide_advance(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_slide_notes(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "set_slide_notes", body)?;
    let slide = required_slide(index, "set_slide_notes", &fields)?;
    let text = required_string(index, "set_slide_notes", &fields, "text")?;
    Ok(TxnOp::SetSlideNotes { slide, text })
}

/// `set_slide_background{slide, fill}` — the same two `fill` spellings
/// `set_shape_fill` takes, `"none"` or `{"solid":"RRGGBB"}`, so one
/// convention covers both.
pub(super) fn parse_set_slide_background(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_add_title(index: usize, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, "add_title", body)?;
    let slide = required_slide(index, "add_title", &fields)?;
    let text = required_string(index, "add_title", &fields, "text")?;
    check_text_ceiling(index, "add_title", "slide", &text)?;
    Ok(TxnOp::AddTitle { slide, text })
}

/// `{"set_theme":{"id":"harbour"}}`: one of [`crate::themes::DECK_THEMES`]
/// for the whole deck, or [`ORIGINAL_LOOK`], which is sent alone.
pub(super) fn parse_set_theme(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
