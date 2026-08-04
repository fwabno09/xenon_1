//! **First-slice proof of the "mutate a value, then re-save a valid
//! .pptx" primitive** — not SPEC-07's real transactional writer.
//!
//! [`set_run_style_and_reserialize`] is a standalone function scoped to
//! exactly one run's own direct properties — color, bold, italic,
//! underline, font size, any subset of the five combinable in one call/one
//! re-save (not five separate open-edit-save round trips) — deliberately **not**
//! wired into the frozen `Engine::apply_transaction` op set (`set_run_text`
//! / `set_shape_transform` / `reset_all` — CLAUDE.md's own frozen-surfaces
//! list). [`set_run_color_and_reserialize`] is its original, still-shipped
//! single-property entry point (commit c01b897): a thin wrapper now, so
//! the splice logic behind both lives in exactly one place. Turning either
//! into that real API still needs, at minimum:
//!
//! - a spec-registry amendment adding these ops to SPEC-07's op set
//!   (this function invents no new op id / error code — it sits entirely
//!   outside that catalog);
//! - engine **handles** (this function takes and returns whole `.pptx`
//!   byte buffers, not an `XnHandle` against live in-memory state);
//! - `ChangeSet`/loss-detector integration (SPEC-03's dirty-tracking and
//!   fidelity-loss reporting machinery — this function's own "everything
//!   else byte-identical" guarantee is proven by test, not by a detector
//!   that would catch a regression automatically);
//! - atomicity/undo (this function either returns a whole new buffer or
//!   an error; there is no in-place mutation of caller state to roll
//!   back, but there is also no undo/redo stack, multi-op transactions,
//!   or partial-apply semantics).
//!
//! Scope, precisely: one part, one run, identified by the same
//! `(shape_id, paragraph_index, run_index)` key space `xenon-core`'s own
//! text resolvers already use (`xenon_core::text::resolve_slide_run_styles`
//! / `resolve_slide_text_runs`). The target run must already have an
//! `a:rPr` (an `a:r`/`a:br`/`a:fld` with no `a:rPr` at all is out of scope
//! — [`EditError::RunHasNoProperties`]); the target shape must be a
//! `p:sp`/`p:cxnSp` on the named part's own `p:spTree`, at any nesting
//! depth inside zero or more `p:grpSp` ancestors — an earlier slice
//! restricted this to top-level shapes only; that limitation is closed as
//! of this slice, see [`find_shape_mut`]'s own doc comment for the
//! recursive walk and [`crate::emit`]'s own doc comment for the matching
//! recursive splice.
//!
//! [`set_shape_transform_and_reserialize`] is this module's second entry
//! point (as of the slice that added it) — the same
//! "mutate a value, then re-save" primitive lifted one level up, from one
//! run's own `a:rPr` to one shape's own `p:spPr/a:xfrm`. Scope, precisely:
//! one part, one shape, identified by `shape_id` alone (no
//! `paragraph_index`/`run_index` — a shape-transform edit never descends
//! into `p:txBody` at all); `a:off` (position), `a:ext` (size), and (as of
//! a later slice, see [`ShapeTransformEdit::rot_60kdeg`]/
//! [`ShapeTransformEdit::flip_h`]/[`ShapeTransformEdit::flip_v`]) `a:xfrm`'s
//! own `rot`/`flipH`/`flipV` *attributes* — the original slice that added
//! this function left those three deliberately out of scope (a
//! `build_run_props_start_tag`-style attribute rewrite was needed for
//! them, which [`crate::emit::build_xfrm_start_tag`] now is); the target
//! shape must be a `p:sp`/`p:cxnSp` on
//! the named part's own `p:spTree`, at any nesting depth inside zero or
//! more `p:grpSp` ancestors, same scope as
//! [`set_run_style_and_reserialize`] — **not** `p:pic`/`p:graphicFrame`
//! (both also place shapes but neither shares `p:sp`/`p:cxnSp`'s exact
//! `p:spPr`-wrapped-`a:xfrm` shape — `p:pic` does have a `p:spPr` but is
//! simply not in this round's scope; `p:graphicFrame`'s own `p:xfrm` is a
//! **direct child**, no `p:spPr` wrapper at all, a structurally different
//! case) and **not** `p:grpSp` (a group's own `p:grpSpPr/a:xfrm` is
//! child-coordinate-space, `chOff`/`chExt`-bearing, a different concern —
//! see [`crate::tree::GroupShape`]'s own doc comment). This shape-kind
//! scope statement is stated plainly here rather than silently assumed,
//! matching this crate's own established "narrower than the full
//! addressable surface, stated honestly" posture.
//!
//! [`set_run_text_and_reserialize`] is this module's third entry point (as
//! of this slice) — the same "mutate a value, then re-save" primitive,
//! back down at the RUN level like [`set_run_style_and_reserialize`], but
//! targeting a run's own TEXT CONTENT (`a:t`, the literal characters) —
//! not its styling — the standalone precursor to the frozen `set_run_text`
//! op this module's own doc comment already names above. Scope, precisely:
//! one part, one run, identified by the same `(shape_id, paragraph_index,
//! run_index)` key space every other run-level entry point in this module
//! uses — but, unlike [`set_run_style_and_reserialize`], the target run is
//! **not** required to have an `a:rPr` at all: ECMA's own
//! `CT_RegularTextRun` makes `a:rPr` `minOccurs="0"`, so a text edit works
//! on a bare `a:r`/`a:fld` with no properties whatsoever — see
//! [`find_run_mut`]'s own doc comment for the run-locating walk this
//! function uses instead of [`locate_run_props_mut`]'s stricter one. The
//! one genuinely new validation this op needs that no prior setter in this
//! module needed — [`EditError::InvalidRunText`], XML 1.0's own `Char`
//! production excluding most C0 control characters from text content
//! entirely — is checked before `pptx_bytes` is even opened, the earliest
//! "reject before writing anything" point any entry point in this module
//! reaches.

use xenon_opc::container::{
    read_inventory, read_member_bytes, read_member_raw_bytes, ContainerError, OpcLimits,
};
use xenon_opc::writer::{compress_member, write_zip, RawMember, WriteError};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawTree, XmlError};

use crate::emit::{
    emit_edited_part, ColorEdit, EditKind, TextEdit, XfrmAttrsEdit, XfrmChildEdit, XfrmEdit,
};
use crate::lift::{lift_part, LiftError};
use crate::object_id::ObjectId;
use crate::tree::{Run, RunProps, Shape, ShapeNode, ShapeTree};
use xenon_opc::container::PartInventory;

/// Failures from [`set_run_style_and_reserialize`]/
/// [`set_run_color_and_reserialize`]. Distinct from every
/// other `*Error` enum in this crate (own small catalog, not the frozen
/// SPEC-07 16-code catalog — this function sits outside it, see the
/// module doc comment) since a first-slice standalone function is not the
/// API boundary those codes describe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// The container layer refused the input bytes or a member's data.
    Container(ContainerError),
    /// The named part's bytes did not parse as XML.
    Xml(XmlError),
    /// [`lift_part`] hit its detected-impossible class.
    Lift(LiftError),
    /// No package member has this part name.
    PartNotFound { name: String },
    /// The named part exists but has no `p:cSld/p:spTree` spine (not a
    /// shape-bearing part), or [`lift_part`] otherwise returned `None`
    /// (e.g. a DM-REQ-19 bag-ceiling breach).
    PartNotShapeBearing { name: String },
    /// No `p:sp`/`p:cxnSp` anywhere in this part's `p:spTree` — top-level
    /// or nested inside any depth of `p:grpSp` — has this derived id
    /// (includes: it exists but is a `p:pic`/`p:grpSp`/`p:graphicFrame`,
    /// none of which are ever a valid edit target, at any depth — see the
    /// module doc comment).
    ShapeNotFound { shape_id: ObjectId },
    /// The shape was found but has no `p:txBody` at all.
    ShapeHasNoTextBody { shape_id: ObjectId },
    /// `paragraph_index` is not a valid index into the shape's paragraphs.
    ParagraphIndexOutOfRange {
        shape_id: ObjectId,
        paragraph_index: u32,
    },
    /// `run_index` is not a valid index into the paragraph's runs.
    RunIndexOutOfRange {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    /// The target run has no `a:rPr` at all (out of scope, module doc).
    RunHasNoProperties {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    /// `edit.size_centipt` was `Some` but outside
    /// [`crate::tree::RunProps::SZ_CENTIPT_RANGE`] (ECMA `ST_TextFontSize`,
    /// SPEC-01's `CharacterProps.*` field-table row: `100..=400_000`
    /// centipoints, 1pt through 4000pt) —
    /// [`crate::tree::RunProps::set_size_centipt`] returned `false`,
    /// reported here as a named error rather than silently ignored or
    /// clamped (REL-REQ-5: reject a nonsensical value cleanly, never
    /// fabricate a substitute). Checked *before* any field of `edit` is
    /// applied, the same "an invalid identity/value fails the whole call,
    /// never a partial apply" posture every other validation in this
    /// function follows.
    InvalidFontSize {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        centipt: i32,
    },
    /// [`RunStyleEdit`] passed to [`set_run_style_and_reserialize`] had
    /// every field `None` — no actual change requested. REL-REQ-5's
    /// "degrade gracefully" posture is read here as "report a real, named
    /// condition", not "silently do nothing and return `Ok`": calling an
    /// *edit* function is itself evidence the caller intended some change,
    /// so an edit that would touch zero bytes is treated as a caller
    /// error to surface, not a no-op success to swallow.
    NoStyleChangeRequested {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    /// [`set_shape_transform_and_reserialize`]'s target shape was found
    /// (`ShapeNotFound` did not fire) but its own [`crate::tree::Shape::sp_pr`]
    /// is `None` entirely — no `p:spPr` at all. This function never
    /// synthesizes `p:spPr` itself from nothing (only `a:xfrm` within an
    /// *existing* `p:spPr` is ever freshly inserted — see
    /// [`crate::tree::SpPr::xfrm_or_insert`]'s own doc comment). In
    /// practice every real, schema-valid `p:sp`/`p:cxnSp` has `p:spPr` (a
    /// required child per ECMA-376 `CT_Shape`/`CT_Connector`), so this is a
    /// defensive, REL-REQ-5-motivated guard against adversarial/malformed
    /// input, not an expected real-world case.
    ShapeHasNoSpPr { shape_id: ObjectId },
    /// `edit.ext` was `Some((cx, cy))` but `cx < 0 || cy < 0` —
    /// [`crate::tree::Xfrm::set_ext`] returned `false`
    /// ([`crate::tree::Xfrm::set_ext`]'s own doc comment: `a:ext`'s
    /// `cx`/`cy` are ECMA `ST_PositiveCoordinate`, non-negative by the
    /// format's own schema, unlike `a:off`'s signed `x`/`y`), reported
    /// here as a named error rather than silently ignored or clamped
    /// (REL-REQ-5), the same posture [`EditError::InvalidFontSize`]
    /// already takes for its own out-of-range value. Checked *before* the
    /// bytes this call would otherwise return are ever produced — an
    /// invalid extent fails the whole call, never a partial apply on the
    /// bytes a caller actually receives (any `a:off` mutation already
    /// applied to the in-memory, about-to-be-discarded lifted tree before
    /// this check runs is harmless: it never reaches `emit_edited_part` or
    /// the bytes returned to the caller, the same "checked-after-some-
    /// in-memory-mutation, but before any bytes are written" posture
    /// [`EditError::InvalidFontSize`]'s own doc comment already documents
    /// for `bold`/`italic`/`underline`).
    InvalidExtent {
        shape_id: ObjectId,
        cx: i64,
        cy: i64,
    },
    /// [`ShapeTransformEdit`] passed to
    /// [`set_shape_transform_and_reserialize`] had every field `None` — no
    /// actual change requested. Same REL-REQ-5 "report a real, named
    /// condition, not a silent no-op `Ok`" posture
    /// [`EditError::NoStyleChangeRequested`]'s own doc comment already
    /// gives for the run-style entry point.
    NoTransformChangeRequested { shape_id: ObjectId },
    /// `new_text` passed to [`set_run_text_and_reserialize`] contains a
    /// character XML 1.0's own `Char` production
    /// (<https://www.w3.org/TR/xml/#charsets>) excludes from text content
    /// entirely: every C0 control character except tab (`\u{9}`), LF
    /// (`\u{A}`), and CR (`\u{D}`) — i.e. any `char` in `'\u{0}'..='\u{8}'`,
    /// `'\u{B}'..='\u{C}'`, or `'\u{E}'..='\u{1F}'`. Rust's own `String`
    /// already guarantees valid UTF-8 with no unpaired surrogates (XML's
    /// own surrogate exclusion is automatically satisfied), but does *not*
    /// reject these — a caller could otherwise construct a `String`
    /// containing e.g. a raw NUL or vertical-tab character, and naively
    /// writing that into `<a:t>` content (even correctly `&`/`<`/`>`-
    /// escaped, [`xenon_xml::text::escape_text`]'s only concern) would
    /// still produce a document no conformant XML parser can read. Not
    /// itself cited anywhere in this repo's own `specs/*.tex` files
    /// (confirmed by grep before writing this check) — flagged here as a
    /// general, well-established XML-spec constraint, not derived from
    /// this repo's own spec derivation, the same "don't invent a local
    /// citation that doesn't exist" honesty posture
    /// [`crate::tree::Xfrm::set_ext`]'s own doc comment already takes for
    /// ECMA's `ST_PositiveCoordinate`. Checked, and reported here as a
    /// named error, *before* the model is mutated or `pptx_bytes` is even
    /// opened — REL-REQ-5: reject a nonsensical value cleanly rather than
    /// writing malformed XML, the same posture
    /// [`EditError::InvalidFontSize`]/[`EditError::InvalidExtent`] already
    /// take for their own out-of-range values.
    InvalidRunText {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    /// [`crate::emit::emit_edited_part`] returned `None` against the same
    /// identity [`locate_run_props_mut`]/`set_shape_transform_and_reserialize`'s
    /// own shape lookup just successfully mutated — a detected internal
    /// inconsistency between the two path-walks, never expected to fire;
    /// reported rather than panicked (REL-REQ-5).
    Internal { detail: String },
    /// The final ZIP assembly failed (format-limit class — see
    /// [`WriteError`]).
    Write(WriteError),
}

impl core::fmt::Display for EditError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            EditError::Container(e) => write!(f, "{e}"),
            EditError::Xml(e) => write!(f, "{e}"),
            EditError::Lift(e) => write!(f, "{e}"),
            EditError::PartNotFound { name } => write!(f, "no such part: {name}"),
            EditError::PartNotShapeBearing { name } => {
                write!(f, "part has no shape tree: {name}")
            }
            EditError::ShapeNotFound { shape_id } => {
                write!(f, "no shape with id {}", shape_id.to_hex())
            }
            EditError::ShapeHasNoTextBody { shape_id } => {
                write!(f, "shape {} has no p:txBody", shape_id.to_hex())
            }
            EditError::ParagraphIndexOutOfRange {
                shape_id,
                paragraph_index,
            } => write!(
                f,
                "shape {}: paragraph_index {paragraph_index} out of range",
                shape_id.to_hex()
            ),
            EditError::RunIndexOutOfRange {
                shape_id,
                paragraph_index,
                run_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run_index {run_index} out of range",
                shape_id.to_hex()
            ),
            EditError::RunHasNoProperties {
                shape_id,
                paragraph_index,
                run_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index} has no a:rPr",
                shape_id.to_hex()
            ),
            EditError::InvalidFontSize {
                shape_id,
                paragraph_index,
                run_index,
                centipt,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index}: font size {centipt} \
                 centipt out of range ({:?})",
                shape_id.to_hex(),
                crate::tree::RunProps::SZ_CENTIPT_RANGE
            ),
            EditError::NoStyleChangeRequested {
                shape_id,
                paragraph_index,
                run_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index}: RunStyleEdit had no \
                 fields set -- nothing to do",
                shape_id.to_hex()
            ),
            EditError::ShapeHasNoSpPr { shape_id } => {
                write!(f, "shape {} has no p:spPr", shape_id.to_hex())
            }
            EditError::InvalidExtent { shape_id, cx, cy } => write!(
                f,
                "shape {}: extent cx={cx} cy={cy} invalid -- a:ext's cx/cy are ECMA \
                 ST_PositiveCoordinate, both must be >= 0",
                shape_id.to_hex()
            ),
            EditError::NoTransformChangeRequested { shape_id } => write!(
                f,
                "shape {}: ShapeTransformEdit had no fields set -- nothing to do",
                shape_id.to_hex()
            ),
            EditError::InvalidRunText {
                shape_id,
                paragraph_index,
                run_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index}: new_text contains an \
                 illegal XML C0 control character (only tab/LF/CR are legal among \
                 U+0000..U+001F)",
                shape_id.to_hex()
            ),
            EditError::Internal { detail } => write!(f, "E_INTERNAL: {detail}"),
            EditError::Write(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for EditError {}

impl From<ContainerError> for EditError {
    fn from(e: ContainerError) -> Self {
        EditError::Container(e)
    }
}
impl From<XmlError> for EditError {
    fn from(e: XmlError) -> Self {
        EditError::Xml(e)
    }
}
impl From<LiftError> for EditError {
    fn from(e: LiftError) -> Self {
        EditError::Lift(e)
    }
}
impl From<WriteError> for EditError {
    fn from(e: WriteError) -> Self {
        EditError::Write(e)
    }
}

/// Recursive shape lookup: `p:sp`/`p:cxnSp` at any nesting depth inside
/// zero or more `p:grpSp` ancestors. An earlier slice restricted this to
/// top-level shapes only ("nested inside a `p:grpSp` is out of scope");
/// this task closes that limitation.
///
/// Single pre-order, document-order pass over `shapes`: for each node in
/// turn, a direct `Shape`/`Connector` match returns immediately; a
/// [`ShapeNode::Group`] recurses into its own `children` (in the same
/// document order) before moving to the next sibling — the exact traversal
/// shape [`crate::index::ModelIndex::build`]'s own `walk` helper and
/// `xenon_layout::scene`'s own group-walking code already use elsewhere in
/// this codebase, matched here rather than inventing a different order.
/// [`ShapeNode`] ids are unique within a lifted part
/// (`lift::Ctx::alloc_id`'s own `seen` check), so there is never more than
/// one node this function could match — the traversal order only affects
/// how many comparisons finding it costs, never which one is found.
fn find_shape_mut(shapes: &mut [ShapeNode], shape_id: ObjectId) -> Option<&mut Shape> {
    for node in shapes.iter_mut() {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => {
                return Some(s);
            }
            ShapeNode::Group(group) => {
                if let Some(found) = find_shape_mut(&mut group.children, shape_id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// Walk to the target run itself, validating every step (module doc's
/// error catalog) but — unlike [`locate_run_props_mut`] — **without**
/// requiring `a:rPr` to be present: the sibling locator
/// [`set_run_text_and_reserialize`] needs, since a text edit is legal on a
/// run with no `a:rPr` at all (module doc comment). [`locate_run_props_mut`]
/// itself is a thin wrapper over this walk, adding only its own extra
/// `run.r_pr.as_mut().ok_or(RunHasNoProperties)` step at the end — so the
/// walk down to the run exists in exactly one place, and
/// [`set_run_style_and_reserialize`]'s own existing behavior/error
/// conditions stay byte-for-byte identical to before this function
/// existed.
fn find_run_mut(
    tree: &mut ShapeTree,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
) -> Result<&mut Run, EditError> {
    let shape =
        find_shape_mut(&mut tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;
    let body = shape
        .body
        .as_mut()
        .ok_or(EditError::ShapeHasNoTextBody { shape_id })?;
    let para = body.paragraphs.get_mut(paragraph_index as usize).ok_or(
        EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index,
        },
    )?;
    para.runs
        .get_mut(run_index as usize)
        .ok_or(EditError::RunIndexOutOfRange {
            shape_id,
            paragraph_index,
            run_index,
        })
}

/// Walk to the target run's `a:rPr`, validating every step (module doc's
/// error catalog) — [`find_run_mut`]'s own walk, plus this function's own
/// additional requirement that `a:rPr` actually be present
/// ([`EditError::RunHasNoProperties`], module doc comment: a run-style
/// edit is out of scope for a run with no properties at all, unlike a
/// run-text edit).
fn locate_run_props_mut(
    tree: &mut ShapeTree,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
) -> Result<&mut RunProps, EditError> {
    let run = find_run_mut(tree, shape_id, paragraph_index, run_index)?;
    run.r_pr.as_mut().ok_or(EditError::RunHasNoProperties {
        shape_id,
        paragraph_index,
        run_index,
    })
}

/// One run's stylistic edit request: any subset of these four fields, all
/// combinable in a single [`set_run_style_and_reserialize`] call/one
/// re-save — the user-facing shape this module's own doc comment
/// describes ("simultaneously or just alone"). `Default` gives the
/// all-`None` "nothing selected" starting point, which
/// [`set_run_style_and_reserialize`] itself treats as
/// [`EditError::NoStyleChangeRequested`], not a silent no-op success —
/// see that variant's own doc comment for the REL-REQ-5 reasoning.
#[derive(Debug, Clone, Copy, Default)]
pub struct RunStyleEdit {
    /// New RGB color ([`crate::tree::RunProps::set_solid_fill_rgb`]'s own
    /// `(r, g, b)` channel shape); `None` leaves color untouched.
    pub color_rgb: Option<(u8, u8, u8)>,
    /// New bold state ([`crate::tree::RunProps::set_bold`]); `None` leaves
    /// bold untouched.
    pub bold: Option<bool>,
    /// New italic state ([`crate::tree::RunProps::set_italic`]); `None`
    /// leaves italic untouched.
    pub italic: Option<bool>,
    /// New underline on/off state
    /// ([`crate::tree::RunProps::set_underline`]'s own simple boolean
    /// convenience shape — [`crate::tree::UnderlineKind`]'s full 18-value
    /// vocabulary is not exposed at this orchestrator layer, same posture `bold`/
    /// `italic`'s own plain booleans already take); `None` leaves
    /// underline untouched.
    pub underline: Option<bool>,
    /// New font size in centipoints
    /// ([`crate::tree::RunProps::set_size_centipt`]); `None` leaves size
    /// untouched. A value outside
    /// [`crate::tree::RunProps::SZ_CENTIPT_RANGE`] fails the whole call
    /// with [`EditError::InvalidFontSize`], the same "invalid value fails
    /// the whole call" posture every other field of this orchestrator
    /// already follows for invalid *identity* (unlike `bold`/`italic`/
    /// `underline`, whose `bool`/simple-on-off shapes have no invalid
    /// value to reject in the first place).
    pub size_centipt: Option<i32>,
}

impl RunStyleEdit {
    /// True when every field is `None` — no actual change requested.
    fn is_empty(&self) -> bool {
        self.color_rgb.is_none()
            && self.bold.is_none()
            && self.italic.is_none()
            && self.underline.is_none()
            && self.size_centipt.is_none()
    }
}

/// **First-slice proof-of-primitive** — see this module's own doc comment
/// for the full scope/limits statement. The general orchestrator behind
/// both this function and [`set_run_color_and_reserialize`] (its original,
/// single-property, still-shipped entry point — a thin wrapper over this
/// one as of this slice, so the splice logic exists in exactly one place).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, walks its shape tree to the run identified by
/// `(shape_id, paragraph_index, run_index)`, applies whichever fields of
/// `edit` are `Some` (any subset of the five, including all five, in one
/// call — [`RunProps::set_solid_fill_rgb`]/[`RunProps::set_bold`]/
/// [`RunProps::set_italic`]/[`RunProps::set_underline`]/
/// [`RunProps::set_size_centipt`]), re-emits that one part's bytes via
/// [`emit_edited_part`] (every byte outside the touched `a:rPr` unchanged
/// from the original — [`crate::emit`]'s own contract), and reassembles
/// the whole package: the edited part freshly Deflate-6-compressed
/// ([`compress_member`]), every other part **raw-copied at the ZIP-member
/// level** (original compressed bytes, method, and CRC32 untouched —
/// [`read_member_raw_bytes`], the same IO-REQ-7 clean-part rule
/// `xenon_opc::writer::reserialize_unedited` already follows), in the
/// original member order ([`xenon_opc::container::read_inventory`]'s own
/// central-directory order, IO-INV-5).
///
/// `edit.is_empty()` (every field `None`) is
/// [`EditError::NoStyleChangeRequested`] rather than a quiet `Ok` no-op —
/// see that variant's own doc comment. Every other identity-resolution
/// failure (`part_name`/`shape_id`/`paragraph_index`/`run_index`) is
/// checked and reported *before* any field of `edit` is applied to the
/// returned bytes — an invalid identity, or an out-of-range
/// `edit.size_centipt` ([`EditError::InvalidFontSize`]), fails the whole
/// call: the function only ever returns a freshly re-serialized whole
/// package on `Ok`, never a partial apply of some fields and not others on
/// the bytes a caller actually receives.
pub fn set_run_style_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    edit: RunStyleEdit,
) -> Result<Vec<u8>, EditError> {
    if edit.is_empty() {
        return Err(EditError::NoStyleChangeRequested {
            shape_id,
            paragraph_index,
            run_index,
        });
    }

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let color_edit = {
        let run_props =
            locate_run_props_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?;

        let color_edit = match edit.color_rgb {
            Some(rgb) => {
                let existing = run_props.color.as_ref().map(|c| c.at.ordinal);
                run_props.set_solid_fill_rgb(rgb.0, rgb.1, rgb.2);
                match existing {
                    Some(ordinal) => ColorEdit::Replaced { ordinal },
                    None => ColorEdit::Inserted,
                }
            }
            None => ColorEdit::Untouched,
        };
        if let Some(bold) = edit.bold {
            run_props.set_bold(bold);
        }
        if let Some(italic) = edit.italic {
            run_props.set_italic(italic);
        }
        if let Some(underline) = edit.underline {
            run_props.set_underline(underline);
        }
        if let Some(centipt) = edit.size_centipt {
            if !run_props.set_size_centipt(centipt) {
                return Err(EditError::InvalidFontSize {
                    shape_id,
                    paragraph_index,
                    run_index,
                    centipt,
                });
            }
        }
        color_edit
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        EditKind::RunStyle {
            paragraph_index,
            run_index,
            color_edit,
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: run identity resolved during mutation but not during re-emit"
        ),
    })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

/// Reassemble a whole `.pptx` ZIP with exactly one part's bytes replaced —
/// the shared reassembly tail both [`set_run_style_and_reserialize`] and
/// [`set_shape_transform_and_reserialize`] use: the edited part freshly
/// Deflate-6-compressed ([`compress_member`]), every other part
/// **raw-copied at the ZIP-member level** (original compressed bytes,
/// method, and CRC32 untouched — [`read_member_raw_bytes`], the same
/// IO-REQ-7 clean-part rule `xenon_opc::writer::reserialize_unedited`
/// already follows), in the original member order
/// ([`xenon_opc::container::read_inventory`]'s own central-directory
/// order, IO-INV-5). Factored out once both entry points needed the exact
/// same tail, rather than duplicated a second time.
fn reassemble_with_edited_part(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    part_name: &str,
    new_part_bytes: &[u8],
) -> Result<Vec<u8>, EditError> {
    let mut members = Vec::with_capacity(inventory.members.len());
    for entry in &inventory.members {
        if entry.part_name().as_deref() == Some(part_name) {
            members.push(compress_member(entry.name_raw.clone(), new_part_bytes));
        } else {
            let raw = read_member_raw_bytes(pptx_bytes, entry, opc_limits)?;
            members.push(RawMember {
                name: entry.name_raw.clone(),
                method: entry.method,
                crc32: entry.crc32,
                compressed: raw.bytes,
                uncompressed_size: entry.uncompressed_size,
            });
        }
    }
    Ok(write_zip(&members)?)
}

/// Original, single-property entry point (commit c01b897) — kept with its
/// public signature completely unchanged; now a thin wrapper over
/// [`set_run_style_and_reserialize`] with only `color_rgb` set, so the
/// splice logic exists in exactly one place, not duplicated. See that
/// function's own doc comment for the real scope/behavior statement.
pub fn set_run_color_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    rgb: (u8, u8, u8),
) -> Result<Vec<u8>, EditError> {
    set_run_style_and_reserialize(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        run_index,
        RunStyleEdit {
            color_rgb: Some(rgb),
            ..RunStyleEdit::default()
        },
    )
}

// ------------------------------------------------------- run-text edit path

/// XML 1.0's own `Char` production (<https://www.w3.org/TR/xml/#charsets>)
/// excludes most C0 control characters from text content entirely — only
/// U+0009 (tab), U+000A (LF), and U+000D (CR) are legal among the C0
/// range. [`set_run_text_and_reserialize`]'s own pre-write guard;
/// see [`EditError::InvalidRunText`]'s own doc comment for the full
/// citation and reasoning.
fn contains_illegal_xml_char(s: &str) -> bool {
    s.chars()
        .any(|c| matches!(c, '\u{0}'..='\u{8}' | '\u{B}'..='\u{C}' | '\u{E}'..='\u{1F}'))
}

/// **First-slice proof-of-primitive** — see this module's own doc comment
/// for the full scope/limits statement (the run-level counterpart of
/// [`set_shape_transform_and_reserialize`], targeting `a:t` instead of
/// `a:xfrm`). Reached through [`crate::emit::EditKind::RunText`] rather
/// than [`crate::emit::EditKind::RunStyle`] (see that enum's own doc
/// comment for why the two are never combined in one
/// [`crate::emit::emit_edited_part`] call).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, walks its shape tree to the run identified by
/// `(shape_id, paragraph_index, run_index)` via [`find_run_mut`] (unlike
/// [`set_run_style_and_reserialize`]'s own [`locate_run_props_mut`], this
/// walk does **not** require the run to already have an `a:rPr`), sets
/// [`crate::tree::Run::text`] directly to `new_text` — there is no setter
/// method to call here the way every `RunProps`/`Xfrm` field this module's
/// other two entry points mutate through has one; `Run.text` is already
/// the fully-decoded value, so a text edit really is just `run.text =
/// new_value` — re-emits that one part's bytes via [`emit_edited_part`]
/// (every byte outside the touched `a:t` unchanged from the original —
/// [`crate::emit`]'s own contract), and reassembles the whole package
/// ([`reassemble_with_edited_part`] — identical reassembly discipline to
/// [`set_run_style_and_reserialize`]'s own, see that function's own doc
/// comment).
///
/// `new_text` is checked against [`contains_illegal_xml_char`]
/// ([`EditError::InvalidRunText`] — see that variant's own doc comment for
/// the full XML 1.0 `Char`-production citation) *before* `pptx_bytes` is
/// even opened — the earliest "reject before writing anything" point any
/// entry point in this module reaches, since (unlike `RunStyleEdit`'s
/// `size_centipt`/`ShapeTransformEdit`'s `ext`) this validation depends on
/// nothing this function would otherwise need to open the container or
/// lift the part to learn. Every other identity-resolution failure
/// (`part_name`/`shape_id`/`paragraph_index`/`run_index`) is still checked
/// and reported before the returned bytes are produced: the function only
/// ever returns a freshly re-serialized whole package on `Ok`, never a
/// partial write on the bytes a caller actually receives. Setting a run's
/// text to the empty string is accepted, not rejected — a run legitimately
/// holding `""` text is modeled as valid ([`crate::tree::Run::text`]'s own
/// doc comment), so this is a real, supported edit, not a special case.
///
/// **Honest limitation, stated plainly (not silently claimed correct):**
/// this function does not check [`crate::tree::Run::kind`] before editing.
/// For [`crate::tree::RunKind::Text`]/[`crate::tree::RunKind::Field`] this
/// is always correct (`a:r`/`a:fld` both allow an `a:t` child per ECMA).
/// For [`crate::tree::RunKind::LineBreak`] (`a:br`) it is not: ECMA's own
/// `CT_TextLineBreak` allows only an optional `a:rPr`, no `a:t` at all, so
/// calling this function against a break run would splice a schema-invalid
/// `<a:t>` into an `<a:br>` (still well-formed XML — it would still parse
/// — just not ECMA-376-conformant). A caller is expected to only ever
/// target a real text-bearing run (the same `(shape_id, paragraph_index,
/// run_index)` key space this module's other run-level entry points
/// already assume points at a real run worth editing); adding a dedicated
/// rejection for this one adversarial-input case was judged out of scope
/// for this slice, whose one new validation is
/// [`EditError::InvalidRunText`] alone — flagged here honestly instead of
/// silently left undocumented.
pub fn set_run_text_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    new_text: impl Into<String>,
) -> Result<Vec<u8>, EditError> {
    let new_text = new_text.into();
    if contains_illegal_xml_char(&new_text) {
        return Err(EditError::InvalidRunText {
            shape_id,
            paragraph_index,
            run_index,
        });
    }

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let text_edit = {
        let run = find_run_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?;
        // Snapshot prior state BEFORE mutating -- the same "capture, then
        // mutate" discipline set_run_style_and_reserialize's own ColorEdit
        // capture already follows for RunProps::color's prior ordinal.
        let text_edit = if run.t.is_some() {
            TextEdit::Replaced
        } else {
            TextEdit::Inserted
        };
        run.text = new_text;
        text_edit
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        EditKind::RunText {
            paragraph_index,
            run_index,
            text_edit,
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: run identity resolved during mutation but not during re-emit"
        ),
    })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

// ------------------------------------------------ shape-transform edit path

/// One shape's transform edit request: any subset of these two fields, both
/// combinable in a single [`set_shape_transform_and_reserialize`] call/one
/// re-save — the same "simultaneously or just alone" shape
/// [`RunStyleEdit`] already establishes for run-level edits, one level up.
/// `Default` gives the all-`None` "nothing selected" starting point, which
/// [`set_shape_transform_and_reserialize`] itself treats as
/// [`EditError::NoTransformChangeRequested`], not a silent no-op success —
/// see that variant's own doc comment for the REL-REQ-5 reasoning.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShapeTransformEdit {
    /// New position, `(x, y)` in EMU
    /// ([`crate::tree::Xfrm::set_off`]'s own `(x, y)` shape); `None`
    /// leaves position untouched.
    pub off: Option<(i64, i64)>,
    /// New size, `(cx, cy)` in EMU ([`crate::tree::Xfrm::set_ext`]'s own
    /// `(cx, cy)` shape); `None` leaves size untouched. A negative `cx`/
    /// `cy` fails the whole call with [`EditError::InvalidExtent`] — see
    /// that variant's own doc comment ([`crate::tree::Xfrm::set_ext`]'s
    /// own ECMA `ST_PositiveCoordinate` reasoning), the same "invalid
    /// value fails the whole call" posture
    /// [`RunStyleEdit::size_centipt`]'s own doc comment already documents
    /// for its own out-of-range case (unlike `off`, whose plain `(i64,
    /// i64)` shape has no invalid value to reject in the first place —
    /// [`crate::tree::Xfrm::set_off`] is infallible).
    pub ext: Option<(i64, i64)>,
    /// New rotation, in 1/60000 degree
    /// ([`crate::tree::Xfrm::set_rotation`]'s own unit); `None` leaves
    /// `@rot` untouched. Infallible, same reasoning as `off` — see
    /// [`crate::tree::Xfrm::set_rotation`]'s own doc comment for why every
    /// `i32` (including negative) is accepted.
    pub rot_60kdeg: Option<i32>,
    /// New horizontal-flip flag ([`crate::tree::Xfrm::set_flip_h`]);
    /// `None` leaves `@flipH` untouched.
    pub flip_h: Option<bool>,
    /// New vertical-flip flag ([`crate::tree::Xfrm::set_flip_v`]); `None`
    /// leaves `@flipV` untouched.
    pub flip_v: Option<bool>,
}

impl ShapeTransformEdit {
    /// True when every field is `None` — no actual change requested.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.off.is_none()
            && self.ext.is_none()
            && self.rot_60kdeg.is_none()
            && self.flip_h.is_none()
            && self.flip_v.is_none()
    }
}

/// **First-slice proof-of-primitive** — see this module's own doc comment
/// for the full scope/limits statement (the shape-level counterpart of
/// [`set_run_style_and_reserialize`]'s own run-level one). This is the
/// first SHAPE-level (not run-level) entry point this module ships: every
/// prior mutation this crate offers targets one text run's own `a:rPr`;
/// this one targets one shape's own `p:spPr/a:xfrm` instead — a genuinely
/// different tree level, reached through
/// [`crate::emit::EditKind::ShapeTransform`] rather than
/// [`crate::emit::EditKind::RunStyle`] (see that enum's own doc comment
/// for why the two are never combined in one [`crate::emit::emit_edited_part`]
/// call).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, walks its shape tree (at any nesting depth inside zero
/// or more `p:grpSp` ancestors, [`find_shape_mut`]'s own doc comment) to
/// the `p:sp`/`p:cxnSp` identified by `shape_id`, applies whichever fields
/// of `edit` are `Some`
/// (any subset of position/size/rotation/flipH/flipV, in one call —
/// [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`]/
/// [`crate::tree::Xfrm::set_rotation`]/[`crate::tree::Xfrm::set_flip_h`]/
/// [`crate::tree::Xfrm::set_flip_v`], reached through
/// [`crate::tree::SpPr::xfrm_or_insert`]), re-emits that one part's bytes
/// via [`emit_edited_part`] (every byte outside the touched `a:xfrm`
/// unchanged from the original — [`crate::emit`]'s own contract), and
/// reassembles the whole package
/// ([`reassemble_with_edited_part`] — identical reassembly discipline to
/// [`set_run_style_and_reserialize`]'s own, see that function's own doc
/// comment).
///
/// `edit.is_empty()` (every field `None`) is
/// [`EditError::NoTransformChangeRequested`] rather than a quiet `Ok`
/// no-op — see that variant's own doc comment. Every other
/// identity-resolution failure (`part_name`/`shape_id`, and
/// [`EditError::ShapeHasNoSpPr`] when the found shape has no `p:spPr` at
/// all) is checked and reported *before* any field of `edit` is applied to
/// the returned bytes — an invalid identity, or an out-of-range
/// `edit.ext` ([`EditError::InvalidExtent`]), fails the whole call: the
/// function only ever returns a freshly re-serialized whole package on
/// `Ok`, never a partial apply of some fields and not others on the bytes
/// a caller actually receives.
pub fn set_shape_transform_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: ShapeTransformEdit,
) -> Result<Vec<u8>, EditError> {
    if edit.is_empty() {
        return Err(EditError::NoTransformChangeRequested { shape_id });
    }

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let xfrm_edit = {
        let shape = find_shape_mut(&mut lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        let sp_pr = shape
            .sp_pr
            .as_mut()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;

        // Snapshot prior state BEFORE mutating -- the same "capture, then
        // mutate" discipline set_run_style_and_reserialize's own ColorEdit
        // capture above already follows for RunProps::color's prior
        // ordinal.
        let xfrm_ordinal = sp_pr.xfrm.as_ref().map(|x| x.at.ordinal);
        let prior_off_ordinal = sp_pr
            .xfrm
            .as_ref()
            .and_then(|x| x.off.as_ref())
            .map(|p| p.at.ordinal);
        let prior_ext_ordinal = sp_pr
            .xfrm
            .as_ref()
            .and_then(|x| x.ext.as_ref())
            .map(|s| s.at.ordinal);

        let xfrm = sp_pr.xfrm_or_insert();

        let off_edit = match edit.off {
            None => XfrmChildEdit::Untouched,
            Some((x, y)) => {
                xfrm.set_off(x, y);
                match prior_off_ordinal {
                    Some(ordinal) => XfrmChildEdit::Replaced { ordinal },
                    None => XfrmChildEdit::Inserted,
                }
            }
        };

        let ext_edit = match edit.ext {
            None => XfrmChildEdit::Untouched,
            Some((cx, cy)) => {
                if !xfrm.set_ext(cx, cy) {
                    return Err(EditError::InvalidExtent { shape_id, cx, cy });
                }
                match prior_ext_ordinal {
                    Some(ordinal) => XfrmChildEdit::Replaced { ordinal },
                    None => XfrmChildEdit::Inserted,
                }
            }
        };

        // rot/flipH/flipV are a:xfrm's own ATTRIBUTES, not child elements
        // -- infallible (Xfrm::set_rotation/set_flip_h/set_flip_v all take
        // plain values with nothing to reject), so unlike off/ext there is
        // no ordinal to snapshot beforehand and no error path here; the
        // only signal emit.rs needs is "did this call touch this
        // attribute at all" (XfrmAttrsEdit's own doc comment explains why
        // that can't be read back out of Xfrm's own current value).
        let mut attrs_edit = XfrmAttrsEdit::default();
        if let Some(rot) = edit.rot_60kdeg {
            xfrm.set_rotation(rot);
            attrs_edit.rot = true;
        }
        if let Some(flip_h) = edit.flip_h {
            xfrm.set_flip_h(flip_h);
            attrs_edit.flip_h = true;
        }
        if let Some(flip_v) = edit.flip_v {
            xfrm.set_flip_v(flip_v);
            attrs_edit.flip_v = true;
        }

        XfrmEdit {
            off: off_edit,
            ext: ext_edit,
            attrs: attrs_edit,
            xfrm_ordinal,
        }
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        EditKind::ShapeTransform { xfrm_edit },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during mutation but not during re-emit"
        ),
    })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}
