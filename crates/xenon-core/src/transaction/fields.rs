//! Reading one field of an op: targets, indexes, strings, numbers, pairs
//! and colours, each refused in the op's own name.

use super::parse::{bare_object_id_target_error, invalid_arg, rejected};
use super::supported::{MAX_RUN_TEXT_CHARS, OBJECT_ID_HEX_LEN, STAGE};
use crate::error::{json_string, XnCode, XnError};
use crate::json::{object_fields, parse_string};

/// `delete_slide{slide}` / `duplicate_slide{slide}` — one required
/// 0-based slide index each.
///
/// The index is validated for SHAPE here (present, non-negative, fits a
/// `u32`) but not for RANGE: whether the deck actually has that many
/// slides is the engine's question, answered against the live document
/// rather than guessed at parse time.
pub(super) fn parse_slide_index(index: usize, op: &str, body: &str) -> Result<u32, XnError> {
    let fields = op_body_fields(index, op, body)?;
    slide_index_field(index, op, &fields, "slide")
}

/// One named slide-index field, required, 0-based, `u32`.
pub(super) fn slide_index_field(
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

/// One word looked up in a `(spelling, value)` table, or an
/// `E_INVALID_ARG` naming every spelling the table holds.
///
/// Shared by the two closed vocabularies whose lists are long enough that
/// spelling them out in the message would be unreadable, and whose
/// accepted set a caller therefore has to be handed as data.
pub(super) fn lookup_or_reject<T: Copy>(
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

/// A required 0-based slide index — shared by the three slide-addressed
/// ops so they refuse a negative or missing index identically.
pub(super) fn required_slide(
    index: usize,
    op: &str,
    fields: &[(String, String)],
) -> Result<u32, XnError> {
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
pub(super) fn required_ordinal(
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
pub(super) fn check_text_ceiling(
    index: usize,
    op: &str,
    target: &str,
    text: &str,
) -> Result<(), XnError> {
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

pub(super) fn parse_rgb_triplet(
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
pub(super) fn named_list_detail(name: &str, items: &[&str]) -> String {
    let rendered: Vec<String> = items.iter().map(|i| json_string(i)).collect();
    format!("{{{}:[{}]}}", json_string(name), rendered.join(","))
}

/// `"<hex>:p<N>"` — this grammar's third target form, after the bare shape
/// ObjectId and the composite run id.
///
/// Deliberately reuses [`parse_index`], so `p+0` and `pX` fail here for
/// the identical reasons they fail in a run target; a caller does not have
/// to learn two index spellings.
pub(super) fn parse_paragraph_target(target: &str) -> Result<(String, u32), XnError> {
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
pub(super) fn parse_shape_target(target: &str) -> Result<String, XnError> {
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
pub(super) fn parse_run_target(target: &str) -> Result<(String, u32, u32), XnError> {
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
pub(super) fn op_body_fields(
    index: usize,
    op: &str,
    body: &str,
) -> Result<Vec<(String, String)>, XnError> {
    object_fields(body)
        .map_err(|e| invalid_arg(&format!("ops[{index}].{op} must be a JSON object: {e}")))
}

/// Last-wins field lookup — the identical rule
/// [`crate::model_view::extract_top_level_raw`]'s own doc comment fixed
/// for duplicate JSON object keys, applied here through
/// [`crate::json::object_fields`]'s deliberately duplicate-preserving list.
pub(super) fn last_field<'a>(fields: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fields
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, value)| value.as_str())
}

pub(super) fn required_string(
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
pub(super) fn integer_field(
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

pub(super) fn bool_field(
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
pub(super) fn optional_string(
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
/// [`parse_add_shape`](super::parse_shape::parse_add_shape)'s own doc comment for why creation and edit differ
/// here.
pub(super) fn required_pair(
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

pub(super) fn pair_field(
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
