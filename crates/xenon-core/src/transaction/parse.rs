//! Parsing a transaction: the envelope, the op list, and which parser an
//! op name goes to.

use super::attr_ops::{BodyAttrOp, IdentityOp, LineAttrOp, ParaAttrOp, RunAttrOp};
use super::fields::last_field;
use super::parse_shape::{
    parse_add_picture, parse_add_shape, parse_delete_shape, parse_duplicate_shape,
    parse_group_shapes, parse_reorder_shape_z, parse_set_line_attr, parse_set_shape_fill,
    parse_set_shape_gradient, parse_set_shape_line, parse_set_shape_picture_fill,
    parse_set_shape_shadow, parse_set_shape_transform, parse_ungroup_shapes,
};
use super::parse_shape_props::{
    parse_align_shapes, parse_distribute_shapes, parse_set_picture_crop, parse_set_shape_adjust,
    parse_set_shape_alpha, parse_set_shape_geometry, parse_set_shape_identity,
    parse_set_shape_soft_edge,
};
use super::parse_slide::{
    parse_add_title, parse_delete_slide, parse_duplicate_slide, parse_reorder_slide,
    parse_set_slide_advance, parse_set_slide_background, parse_set_slide_hidden,
    parse_set_slide_name, parse_set_slide_notes, parse_set_slide_size, parse_set_slide_transition,
    parse_set_theme,
};
use super::parse_text::{
    parse_delete_paragraph, parse_delete_run, parse_insert_paragraph, parse_insert_run,
    parse_set_body_attr, parse_set_para_attr, parse_set_paragraph_align,
    parse_set_paragraph_bullet, parse_set_run_attr, parse_set_run_hyperlink, parse_set_run_style,
    parse_set_run_text, parse_split_run,
};
use super::supported::{OP_SET_VERSION, STAGE, SUPPORTED_OPS};
use super::txn_op::TxnOp;
use crate::error::{json_string, XnCode, XnError};
use crate::json::{array_elements, object_fields, parse_string};
use xenon_model::edit::AlphaTarget;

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
pub(super) fn bare_object_id_target_error(target: &str) -> XnError {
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
