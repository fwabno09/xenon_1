//! The text ops' parsers: runs, paragraphs, bullets, links and body
//! attributes.

use super::attr_ops::{BodyAttrOp, ParaAttrOp, RunAttrOp};
use super::fields::{
    bool_field, check_text_ceiling, integer_field, last_field, named_list_detail, op_body_fields,
    optional_string, parse_paragraph_target, parse_rgb_triplet, parse_run_target,
    parse_shape_target, required_ordinal, required_string,
};
use super::parse::{invalid_arg, rejected};
use super::supported::{MAX_RUN_TEXT_CHARS, STAGE, SUPPORTED_ALIGNMENTS, SUPPORTED_UNDERLINES};
use super::txn_op::TxnOp;
use crate::error::{XnCode, XnError};
use crate::json::object_fields;
use xenon_model::edit::{BodyPropsEdit, ParaPropsEdit, ParagraphBulletEdit, RunStyleEdit};
use xenon_model::tree::{
    AlignKind, AnchorKind, AutofitKind, CapsKind, PctOrPts, StrikeKind, VertKind, WrapKind,
};

pub(super) fn parse_set_run_text(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_run_style(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_run_attr(
    index: usize,
    body: &str,
    op: RunAttrOp,
) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_para_attr(
    index: usize,
    body: &str,
    op: ParaAttrOp,
) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_body_attr(
    index: usize,
    body: &str,
    op: BodyAttrOp,
) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_paragraph_align(index: usize, body: &str) -> Result<TxnOp, XnError> {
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

/// `insert_paragraph{target:"<hex>", at, text}`.
///
/// **A shape target plus an index, not a `:p<N>` target.** The paragraph
/// being created does not exist, so it cannot be named; `at` says where it
/// should land, with `0..=len` splice semantics (an `at` equal to the
/// current count appends). This is the same shape `add_shape` takes for
/// the same reason.
pub(super) fn parse_insert_paragraph(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_delete_paragraph(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_insert_run(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_split_run(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_delete_run(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_run_hyperlink(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
pub(super) fn parse_set_paragraph_bullet(index: usize, body: &str) -> Result<TxnOp, XnError> {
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
