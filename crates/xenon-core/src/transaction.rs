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
//! **The op set is three, and that is the whole frozen v0.1 set** —
//! `set_run_text`, `set_shape_transform`, `reset_all` (DM-REQ-17 verbatim;
//! App. A's glossary row "Whitelist (mutation)" lists the same three; App.
//! E's `transaction.schema.json` has exactly those three `oneOf` arms).
//! So this grammar is not a subset of the spec's grammar that a later
//! slice has to widen: every op the frozen schema names dispatches to a
//! real mutation. What *is* narrow is everything underneath — three of the
//! 36 write primitives `xenon_model::edit` ships are reachable from
//! `Engine` at all, and `add_slide` (the third recording `Engine` method)
//! is deliberately **not** wired here because it is not in the frozen op
//! set; inventing an op name for it would be exactly the additive
//! whitelist growth App. L C.2 reserves for a later API minor version.
//!
//! **On the "recognized but not implemented" vs. "unrecognized" split**
//! that [`crate::model_view::not_yet_implemented_error`] makes for query
//! kinds: at the *op* level that split has no second arm here, because all
//! three frozen ops dispatch — writing a `not_yet_implemented_op` arm
//! today would be an unreachable branch, the same dead code
//! [`crate::model_view::extract_top_level_integer`]'s own doc comment
//! records having deleted once it was proven unreachable. The split *does*
//! have a real member one level down, in the `target` grammar, and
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
//!   the frozen three, a field of the wrong JSON type, a target that is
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

use xenon_model::edit::ShapeTransformEdit;

use crate::error::{json_string, XnCode, XnError};
use crate::json::{array_elements, object_fields, parse_string};

/// DM-REQ-17's frozen v0.1 op set, in the spec's own listing order. Used
/// both to build the `supported_ops` error detail and to reject an op name
/// outside it.
pub(crate) const SUPPORTED_OPS: &[&str] = &["set_run_text", "set_shape_transform", "reset_all"];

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
            (TxnOp::ResetAll, TxnOp::ResetAll) => true,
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
        }
    }

    /// The op's `target` field verbatim, or `None` for `reset_all` (which
    /// has no target: it addresses the whole session, not an object).
    pub(crate) fn target(&self) -> Option<&str> {
        match self {
            TxnOp::SetRunText { target, .. } | TxnOp::SetShapeTransform { target, .. } => {
                Some(target)
            }
            TxnOp::ResetAll => None,
        }
    }

    /// The 32-hex shape identity this op addresses, if any — the one thing
    /// [`crate::engine::Engine::apply_transaction`] must resolve against
    /// the document *before* applying anything (DM-REQ-17's "targets
    /// resolve" pre-validation).
    pub(crate) fn shape_hex(&self) -> Option<&str> {
        match self {
            TxnOp::SetRunText { shape_hex, .. } | TxnOp::SetShapeTransform { shape_hex, .. } => {
                Some(shape_hex)
            }
            TxnOp::ResetAll => None,
        }
    }
}

/// `{"supported_ops":["set_run_text",...]}` — the same "tell the caller
/// what *is* accepted" detail shape
/// [`crate::model_view::unknown_kind_error`] already established for query
/// kinds.
fn supported_ops_detail() -> String {
    let items: Vec<String> = SUPPORTED_OPS.iter().map(|op| json_string(op)).collect();
    format!("{{\"supported_ops\":[{}]}}", items.join(","))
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
    Ok(ops)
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
        off: pair_field(index, &fields, "off_emu", "x", "y")?,
        ext: pair_field(index, &fields, "ext_emu", "cx", "cy")?,
        rot_60kdeg: integer_field(index, &fields, "rot_60kdeg")?
            .map(|v| {
                i32::try_from(v).map_err(|_| {
                    invalid_arg(&format!(
                        "ops[{index}].set_shape_transform.rot_60kdeg {v} is outside i32"
                    ))
                })
            })
            .transpose()?,
        flip_h: bool_field(index, &fields, "flip_h")?,
        flip_v: bool_field(index, &fields, "flip_v")?,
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
fn integer_field(
    index: usize,
    fields: &[(String, String)],
    key: &str,
) -> Result<Option<i64>, XnError> {
    let Some(raw) = last_field(fields, key) else {
        return Ok(None);
    };
    raw.parse::<i64>().map(Some).map_err(|_| {
        invalid_arg(&format!(
            "ops[{index}].set_shape_transform.{key} must be a JSON integer within i64, got {raw}"
        ))
    })
}

fn bool_field(
    index: usize,
    fields: &[(String, String)],
    key: &str,
) -> Result<Option<bool>, XnError> {
    match last_field(fields, key) {
        None => Ok(None),
        Some("true") => Ok(Some(true)),
        Some("false") => Ok(Some(false)),
        Some(other) => Err(invalid_arg(&format!(
            "ops[{index}].set_shape_transform.{key} must be a JSON boolean, got {other}"
        ))),
    }
}

/// `off_emu:{x,y}` / `ext_emu:{cx,cy}` — one nested object with two
/// required integer members, recursing into
/// [`crate::json::object_fields`] rather than pattern-matching the raw
/// text (the nested value arrived as its own source string precisely so it
/// could be re-scanned by the same scanner).
fn pair_field(
    index: usize,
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
            "ops[{index}].set_shape_transform.{key} must be a JSON object: {e}"
        ))
    })?;
    let mut values = [0i64; 2];
    for (slot, member) in values.iter_mut().zip([first, second]) {
        let value = integer_field(index, &inner, member)?.ok_or_else(|| {
            invalid_arg(&format!(
                "ops[{index}].set_shape_transform.{key} has no {member:?} member"
            ))
        })?;
        *slot = value;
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

        let err = parse_transaction(r#"{"ops":[{"set_run_style":{"target":"x"}}]}"#).unwrap_err();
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

    #[test]
    fn supported_ops_matches_dm_req_17_exactly_in_order() {
        assert_eq!(
            SUPPORTED_OPS,
            &["set_run_text", "set_shape_transform", "reset_all"]
        );
    }
}
