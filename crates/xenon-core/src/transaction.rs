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
//! **The op set is twenty-three: DM-REQ-17's frozen three plus twenty
//! added under its own growth rule.** The frozen three are `set_run_text`,
//! `set_shape_transform`, `reset_all` (DM-REQ-17 verbatim; App. A's
//! glossary row "Whitelist (mutation)" lists the same three; App. E's
//! `transaction.schema.json` has exactly those three `oneOf` arms). This
//! build adds `add_shape`, `delete_shape`, `set_run_style`,
//! `set_paragraph_align`, `set_shape_fill`, `reorder_shape_z`,
//! `duplicate_shape`, `set_shape_line`, `insert_paragraph`,
//! `delete_paragraph`, `insert_run`, `delete_run`, `set_run_hyperlink`,
//! `set_paragraph_bullet`, `set_shape_shadow`, `group_shapes`,
//! `ungroup_shapes`, `set_slide_background`, `add_title` and `add_slide`.
//!
//! That addition is the spec's own sanctioned path, not a break of the
//! freeze: DM-REQ-17 continues "The op set grows additively with the API
//! minor version and must extend the ChangeSet mapping and the SPEC-09
//! supervision view together." [`OP_SET_VERSION`] carries the version and
//! records how each of those three obligations was discharged — read it
//! before adding a sixth.
//!
//! What is still narrow is everything underneath: twenty-three of the 36
//! write primitives `xenon_model::edit` ships are reachable from `Engine`
//! through this grammar. `add_slide` is the one op that changes the
//! package's part set, and wiring it needed two things the earlier
//! additions did not: `dirty_parts` had to learn to count ADDED parts (it
//! used to read touches only, and would have omitted the new slide
//! itself), and the result had to report a slide index as well as an id,
//! because every op that addresses a slide does so by index. What remains
//! unreachable has no write primitive at all: there is no slide delete,
//! reorder or duplicate, and no gradient or picture fill.
//!
//! **On the "recognized but not implemented" vs. "unrecognized" split**
//! that [`crate::model_view::not_yet_implemented_error`] makes for query
//! kinds: at the *op* level that split has no second arm here, because
//! every op in the set dispatches — writing a `not_yet_implemented_op` arm
//! today would be an unreachable branch, the same dead code
//! [`crate::model_view::extract_top_level_integer`]'s own doc comment
//! records having deleted once it was proven unreachable. The split *does*
//! have a real member one level down, in the `target` grammar (which has
//! three forms now: a bare shape ObjectId, `"<hex>:p<N>"` for a
//! paragraph, and `"<hex>:p<N>:r<M>"` for a run), and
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
//!   the supported set, a field of the wrong JSON type, a target that is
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

mod attr_ops;
mod fields;
mod parse;
mod parse_shape;
mod parse_shape_props;
mod parse_slide;
mod parse_table;
mod parse_text;
mod supported;
mod txn_eq;
mod txn_op;

#[cfg(test)]
use self::attr_ops::{IdentityOp, TransitionOp};
#[cfg(test)]
use self::fields::parse_paragraph_target;
#[cfg(test)]
use self::parse::MAX_UNDO_GROUP_CHARS;
#[cfg(test)]
use self::supported::{
    MAX_EXTENT_EMU, MAX_RUN_TEXT_CHARS, OP_SET_VERSION, SUPPORTED_ALIGNMENTS, SUPPORTED_OPS,
    SUPPORTED_SHAPE_KINDS, SUPPORTED_Z_DIRECTIONS,
};
#[cfg(test)]
use crate::error::XnCode;
#[cfg(test)]
use xenon_model::edit::AlphaTarget;
#[cfg(test)]
use xenon_model::edit::IdentityWrite;
#[cfg(test)]
use xenon_model::edit::NewShapeKind;
#[cfg(test)]
use xenon_model::edit::NewShapeSpec;
#[cfg(test)]
use xenon_model::edit::ParagraphBulletEdit;
#[cfg(test)]
use xenon_model::edit::RunStyleEdit;
#[cfg(test)]
use xenon_model::edit::ShapeFillEdit;
#[cfg(test)]
use xenon_model::edit::ShapeLineEdit;
#[cfg(test)]
use xenon_model::edit::ShapeShadowEdit;
#[cfg(test)]
use xenon_model::edit::ShapeTransformEdit;
#[cfg(test)]
use xenon_model::edit::SlideBackgroundEdit;
#[cfg(test)]
use xenon_model::edit::TransitionEffect;
#[cfg(test)]
use xenon_model::edit::TransitionSide;
#[cfg(test)]
use xenon_model::edit::TransitionSpeed;
#[cfg(test)]
use xenon_model::edit::TransitionWrite;
#[cfg(test)]
use xenon_model::edit::ZOrderMove;
#[cfg(test)]
use xenon_model::tree::AlignKind;

pub(crate) use self::attr_ops::{alpha_op_name, AlignEdge, ArrangeOp};
pub(crate) use self::parse::{parse_transaction, parse_undo_group, rejected};
pub(crate) use self::supported::ORIGINAL_LOOK;
#[cfg(test)]
pub(crate) use self::supported::SUPPORTED_GEOMETRIES;
#[cfg(test)]
pub(crate) use self::supported::SUPPORTED_SLIDE_LAYOUTS;
#[cfg(test)]
pub(crate) use self::supported::SUPPORTED_UNDERLINES;
#[cfg(test)]
pub(crate) use self::txn_op::NewSlide;
pub(crate) use self::txn_op::TxnOp;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
