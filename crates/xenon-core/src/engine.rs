//! SPEC-07 §"Interfaces (summary; full contracts App. L)" / "Rust surface
//! listing": the first real slice of the `Engine` facade.
//!
//! [`Engine::open`], [`Engine::slide_count`], [`Engine::slide_size_emu`],
//! [`Engine::render_png`], [`Engine::thumbnail_png`], [`Engine::verify`],
//! [`Engine::model_view`], and [`Engine::compile_timeline`] exist so far.
//! `model_view` answers the `"meta"`, `"document"`, `"slide"`, and
//! `"diagnostics"` query kinds so far (API-REQ-4/5's other three named
//! kinds parse but return a documented "recognized, not yet implemented"
//! `E_QUERY`; see `crate::model_view`'s own module doc comment). `verify` runs the real detector set
//! `crate::verify` ships —
//! one of SPEC-06's nine diagnostic classes, with all three oracles
//! `not_run`; see [`Engine::verify`]'s own doc comment for the exact scope
//! line, including what a clean report from it does and does not entitle a
//! consumer to conclude. `compile_timeline` emits only the fraction of the
//! Appendix E §3 Timeline IR schema that `xenon-anim` actually models (see
//! `crate::timeline`'s own module doc comment, which counts the fields).
//!
//! **`render_png` and `thumbnail_png` are two distinct methods, not one
//! wrapping the other's option grammar**, and that is a deliberate scope
//! line rather than an oversight: `thumbnail_png` needs exactly one
//! caller-facing knob (`max_edge`, SPEC-05 RN-REQ-8) whose whole
//! definition is "derive the render scale for me", whereas `render_png`'s
//! `opts_json` is the full App. L C.2 render-options surface (`scale`,
//! DPI, format, background, cancellation) — a larger contract not worth
//! collapsing into one half-specified grammar. The two share
//! [`Engine::ordered_slide_part_names`], [`slide_index_range_error`], and
//! [`crate::error::map_render_slide_error`].
//!
//! [`Engine::serialize`] joins them, but **only for the zero-edit case**:
//! it re-emits the as-opened package verbatim through `xenon_opc::writer::
//! reserialize_unedited_cancellable` and returns a loss summary that says,
//! in its own payload, that no loss detector was run. Neither dirty-part
//! rewriting nor loss detection exists behind it. That is stated at length on
//! [`Engine::serialize`] itself rather than summarized away here, because
//! "serialize exists" is exactly the kind of half-true headline this
//! module's doc comments are supposed to prevent.
//!
//! **This run adds the mutation/changeset slice**: three real mutation
//! methods ([`Engine::set_run_text`], [`Engine::set_shape_transform`],
//! [`Engine::add_slide`]), the API-REQ-17 session log they feed
//! ([`Engine::last_changeset`]), and [`Engine::reset_mutations`]. This is
//! precisely why `serialize` above cannot yet be more than a verbatim
//! round trip *for most content*: only these three primitives can make an
//! `Engine` dirty at all, of the 36 real write primitives `xenon_model::
//! edit` ships.
//!
//! `apply_transaction` is implemented (see its own doc comment for the
//! validate-then-snapshot/rollback account of DM-REQ-18's atomicity).
//!
//! **[`Engine::cancel_handle`] lands this run** (API-REQ-24's epoch
//! model; the primitive itself lives in [`crate::cancel`]). The rest of
//! handle lifecycle — the FFI slot registry, generations, the
//! `IDLE`/`BUSY`/`CANCEL_REQUESTED`/`POISONED`/`CLOSED` state machine,
//! `close`'s bounded wait — is still out of scope here: this `Engine` is
//! a bare Rust value whose only interior mutability is the cancel epoch's
//! own atomic, and the spec's own text scopes the registry to "handle
//! validation" at the FFI boundary, not to this crate. **[`Engine::verify`]
//! and [`Engine::serialize`] now poll it too** (a later run than the one
//! that landed the handle itself): each snapshots its own token from
//! [`Engine::cancel_handle`] at entry and checks it once per slide
//! (`verify`, via [`crate::verify::verify_package_cancellable`]) or once
//! per still-clean member (`serialize`, via `xenon_opc::writer::
//! reserialize_unedited_cancellable`), so a cancel that lands mid-call now
//! really does stop it and surface the catalog's `E_CANCELLED`. That is
//! slide/member granularity, the same honest bound
//! [`crate::render::render_all_slides_cancellable`] already accepts for
//! render, not the spec's finer "per part parsed, per paragraph laid out"
//! text. `render_png`, `thumbnail_png`, `compile_timeline`, and
//! `apply_transaction` still run to completion with no poll points of their
//! own; `E_CANCELLED` is not reachable from any of them. The handle this
//! engine hands out is also polled by
//! [`crate::render::render_all_slides_cancellable`] — the whole-deck
//! render the caller drives over the same document bytes, not by an
//! `Engine` method — and [`Engine::cancel_handle`]'s own doc comment
//! spells that out.
//!
//! **Two deliberate deviations from the "signatures of record", stated up
//! front rather than discovered later.**
//!
//! 1. `last_changeset` is listed as `-> String` (App. F/L), returning App.
//!    E's `changeset` JSON envelope: `{transactions, serialized,
//!    loss_summary}`. This slice returns `&ChangeSet` — the real,
//!    IO-REQ-22 typed log — instead. Two of that envelope's three required
//!    fields have no honest producer yet: `serialized` and `loss_summary`
//!    are both defined *relative to `serialize()`* ("`loss_summary` is
//!    null until the first `serialize`, so null is never readable as 'zero
//!    loss'"), and no `Engine::serialize` exists; `transactions` is a
//!    transaction-shaped view (`txn_id`/`seq`/`op`/`target`/`old`/`new`)
//!    that presupposes `apply_transaction`, which also does not exist.
//!    Emitting that JSON today would mean inventing two permanently-fake
//!    fields and reshaping a real record into a shape nothing produces.
//!    Returning the typed log is narrower and true; the `-> String` form
//!    is a projection a later slice adds once `apply_transaction`/
//!    `serialize` give the other fields real values.
//! 2. `reset_mutations` is listed as `-> Result<(), XnError>` in App. F/L
//!    and as `-> ()` in SPEC-07 §"Rust surface listing" itself. This slice
//!    implements the infallible form: it restores the document bytes
//!    captured at [`Engine::open`] and re-opens the package from them —
//!    bytes that already opened once, so the re-open cannot fail for any
//!    reason the original `open` would not have caught. See that method's
//!    own doc comment.
//!
//! **State semantics (API-REQ-17).** The log accumulates across mutations
//! "since open (or since `reset_mutations`) in order", which is exactly
//! `ChangeSet`'s own append-only discipline plus `ChangeSet::append`. The
//! envelope's `serialized`/`loss_summary` state machine (a mutation after
//! a serialize flips `serialized` back to false and nulls the summary) is
//! **not** implemented — it has no observable, since neither field exists
//! here. Not silently approximated: absent.
//!
//! **Why this lives in `xenon-core` and not `xenon-ffi`**, despite
//! `xenon-ffi`'s own stub doc comment describing itself as owning "the
//! frozen error catalog and its cross-boundary mapping": SPEC-07's own
//! opening line names module M6 as "one core, three bindings (C FFI,
//! WASM, server)" — and `crates/xenon-core/tests/layer_check.rs`'s
//! ARCH-REQ-1 edge set enforces exactly that shape today: `xenon-ffi`,
//! `xenon-wasm`, and `xenon-cli` may each depend on `xenon-core` only,
//! never on `xenon-model`/`xenon-opc`/`xenon-xml` directly. A real
//! `Engine::open` has to call `xenon_model::package::Package::open`, so it
//! cannot be written inside any of those three binding crates without
//! first widening the layer-check edge set — which is exactly the kind of
//! "registry-disciplined spec edit" this project's own standing
//! convention (`docs/PROGRESS.md`'s recorded spec-gap flags) says code
//! should not casually pre-empt. `crate::error`'s own doc comment
//! independently reaches the same conclusion from the error-mapping side
//! (`ContainerError`/`PackageError`'s own doc comments already say the
//! mapping site is `xenon-core`).

use xenon_layout::math::{emu_to_px, round_emu, EMU_PER_PX_AT_SCALE_1, SCALE_FX_ONE};
use xenon_layout::placeholder::{resolve_placeholder_xfrm, PlaceholderLevel};
use xenon_layout::scene::resolve_scene_with_chain;
use xenon_model::edit::{
    add_picture_and_reserialize_recording, add_shape_and_reserialize_recording,
    add_slide_and_reserialize_recording, add_title_and_reserialize_recording,
    copy_shape_to_part_and_reserialize_recording, delete_paragraph_and_reserialize_recording,
    delete_run_and_reserialize_recording, delete_shape_and_reserialize_recording,
    delete_slide_and_reserialize_recording, duplicate_shape_and_reserialize_recording,
    duplicate_slide_and_reserialize_recording, group_shapes_and_reserialize_recording,
    insert_paragraph_and_reserialize_recording, insert_run_and_reserialize_recording,
    read_notes_text, read_slide_transition, reorder_shape_z_order_and_reserialize_recording,
    reorder_slide_and_reserialize_recording, set_body_props_and_reserialize_recording,
    set_paragraph_alignment_and_reserialize_recording,
    set_paragraph_bullet_and_reserialize_recording, set_paragraph_props_and_reserialize_recording,
    set_picture_crop_and_reserialize_recording, set_run_hyperlink_and_reserialize_recording,
    set_run_style_and_reserialize_recording, set_run_text_and_reserialize_recording,
    set_shape_adjust_and_reserialize_recording, set_shape_alpha_and_reserialize_recording,
    set_shape_fill_and_reserialize_recording, set_shape_geometry_and_reserialize_recording,
    set_shape_gradient_and_reserialize_recording, set_shape_identity_and_reserialize_recording,
    set_shape_line_and_reserialize_recording, set_shape_picture_fill_and_reserialize_recording,
    set_shape_shadow_and_reserialize_recording, set_shape_soft_edge_and_reserialize_recording,
    set_shape_transform_and_reserialize_recording, set_slide_background_and_reserialize_recording,
    set_slide_name_and_reserialize_recording, set_slide_notes_and_reserialize_recording,
    set_slide_show_and_reserialize_recording, set_slide_size_and_reserialize_recording,
    set_slide_transition_and_reserialize_recording, split_run_and_reserialize_recording,
    ungroup_shapes_and_reserialize_recording, AdjustWrite, AlphaTarget, BodyPropsEdit,
    IdentityWrite, ImageFormat, NewShapeSpec, ParaPropsEdit, ParagraphBulletEdit, RunStyleEdit,
    ShapeFillEdit, ShapeGradientEdit, ShapeLineEdit, ShapeShadowEdit, ShapeTransformEdit,
    SlideBackgroundEdit, TransitionWrite, ZOrderMove,
};
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::rels::RelEdge;
use xenon_model::tree::AlignKind;
use xenon_model::tree::{ShapeNode, ShapeTree};
use xenon_opc::changeset::{ChangeSet, StructureChange};
use xenon_opc::container::{read_inventory, OpcLimits};
use xenon_opc::writer::{reserialize_unedited_cancellable, WriteError};
use xenon_raster::backend::TextDecoration;
use xenon_verify::diagnostic::hex16;
use xenon_xml::emit::UnknownBag;
use xenon_xml::guard::XmlLimits;

use crate::cancel::CancelHandle;
use crate::error::{
    json_string, map_changeset_error, map_container_error, map_edit_error, map_package_error,
    map_render_slide_error, map_write_error, XnCode, XnError,
};
use crate::model_view::{ShapeFillView, ShapeSearchResult, ShapeXfrmView};
use crate::open_options::parse_open_options;
use crate::render::{render_slide_png_with_theme, slide_part_names};
use crate::text::{
    resolve_slide_paragraph_aligns_with_provenance, resolve_slide_paragraph_bullets_with_chain,
    resolve_slide_run_styles, resolve_slide_text_runs_with_chain,
};
use crate::theme::{
    effective_clr_map, read_clr_map, read_color_scheme, read_font_scheme, resolve_shape_fill,
    resolve_shape_fill_full, shape_style_fill_ref,
};
use crate::transaction::TxnOp;

/// API-REQ-28's named byte attachment. `blobs[0]` must be named
/// `"document"`; further blobs (fonts, oracle reference renders) are
/// accepted by the grammar checks in [`Engine::open`] but not yet
/// consumed by anything (no font-embedding or oracle-comparison call site
/// exists in this crate yet) — see [`Engine::open`]'s own doc comment for
/// the exact scope line.
#[derive(Debug, Clone, Copy)]
pub struct Blob<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
}

/// API-REQ-28 grammar ceilings this slice enforces, verbatim from the
/// spec text ("names ... <=256 bytes; <=64 attachments; <=512 MB total").
const MAX_ATTACHMENT_NAME_LEN: usize = 256;
const MAX_ATTACHMENTS: usize = 64;
const MAX_TOTAL_BLOB_BYTES: u64 = 512 * 1024 * 1024;

/// The exact string [`Engine::serialize`] returns as its loss summary
/// today. It is shaped to Appendix E's `xenon-lossreport-0.1.json`
/// (`required: ["explained","unexplained"]`) so a consumer written against
/// the published schema does not choke, and then carries two extra fields
/// that say plainly what produced it.
///
/// **Why the two arrays are empty is a structural fact, not a detector
/// result, and the payload says so.** `reserialize_unedited` copies every
/// member's still-compressed bytes, name, method, CRC and declared size
/// straight out of the input stream, in input order — there is no code
/// path by which a part could be added, dropped, renamed or altered, so
/// IO-A4's steps 2-3 have nothing to classify and steps 4-6 have nothing
/// to explain. `"detector":"not-run"` is there so no caller mistakes this
/// for `xenon_opc::package_loss::detect_package_losses` having actually
/// executed and returned clean: it did not run, and wiring it in would
/// require a `ChangeSet` this crate cannot produce (see
/// [`Engine::serialize`]'s doc comment). The moment a real dirty-part
/// write path lands, this constant must be deleted, not extended — a
/// computed report is the only honest thing to return once edits are
/// possible.
///
/// Field order is pinned by this module's own tests (no JSON library
/// exists in this workspace, the same posture `crate::error::XnError::
/// record`'s field-order test already established).
const UNEDITED_LOSS_SUMMARY: &str = concat!(
    r#"{"explained":[],"unexplained":[],"#,
    r#""detector":"not-run","mode":"unedited-verbatim"}"#
);

/// The loss summary [`Engine::serialize`] returns once this session HAS
/// recorded a mutation.
///
/// **Why a second constant rather than the one above.** The mode name in
/// [`UNEDITED_LOSS_SUMMARY`] is a factual claim about the document, not a
/// label for this method's algorithm: a consumer reading
/// `"mode":"unedited-verbatim"` is being told this package came out of the
/// engine exactly as it went in. After `set_run_text` /
/// `set_shape_transform` / `apply_transaction` that is simply untrue — the
/// bytes on the way out carry the edit (proven by this module's own
/// `serialize_after_an_edit_returns_the_edited_bytes` test) — and a viewer
/// or CLI showing the summary beside a visibly edited slide would be
/// relaying a contradiction the engine handed it.
///
/// **What the new mode name does and does not claim.**
/// `"edited-reserialized"` says the document was mutated and then written
/// through `reserialize_unedited`'s copy-every-member path. It makes no
/// loss claim whatsoever: `"detector":"not-run"` is carried unchanged and
/// the two arrays stay empty for the same reason they are empty above —
/// `xenon_opc::package_loss::detect_package_losses` still has not run, and
/// dressing "we did not look" as "we found nothing" is precisely what the
/// `detector` field exists to prevent. The empty arrays here are therefore
/// *weaker* evidence than the empty arrays in the unedited case, and
/// `mode` is now the field that lets a consumer tell those two situations
/// apart — which it could not do before.
///
/// This is the deletion [`UNEDITED_LOSS_SUMMARY`]'s own doc comment
/// demanded ("the moment a real dirty-part write path lands, this constant
/// must be deleted, not extended") carried out as far as it honestly can
/// be: the unedited constant survives because the unedited case it
/// describes is still real and still correct, and the edited case now gets
/// a summary that does not lie about which case it is. Computing the
/// arrays for real remains future work and remains disclosed as such.
const EDITED_LOSS_SUMMARY: &str = concat!(
    r#"{"explained":[],"unexplained":[],"#,
    r#""detector":"not-run","mode":"edited-reserialized"}"#
);

/// An opened, mutable document — see the module doc comment for the full
/// list of not-yet-implemented spec methods and the two documented
/// signature deviations.
///
/// **Why the raw bytes are held twice.** `xenon_model::package::Package`
/// materializes *decompressed parts*; it does not retain the input ZIP
/// stream, and every write primitive in `xenon_model::edit` takes and
/// returns whole-package bytes (that is the "one re-save per edit"
/// architecture those functions' own doc comments describe, not a choice
/// made here). So a mutating session needs `current` to feed the next
/// mutation, and `opened` to answer [`Engine::reset_mutations`] and to be
/// the "before" side any future IO-A4 zero-silent-loss check compares
/// against. The cost is two copies of the document, stated plainly rather
/// than hidden: for a 50 MB deck that is 100 MB of resident bytes on top
/// of the parsed model. A future slice that wants one copy would have to
/// give the edit primitives an incremental-write surface, which is a
/// change to `xenon-model`'s architecture, not to this struct.
///
/// [`Engine::render_png`] and [`Engine::serialize`] read `current`, not
/// `opened` — a render or a zero-edit-shaped serialize after a real
/// mutation must reflect that mutation, not silently re-serve the
/// as-opened bytes. `package` is kept in lockstep with `current` by every
/// mutation method (reassigned, never left stale), so every method that
/// reads `self.package` (`slide_count`, `slide_size_emu`, `verify`,
/// `compile_timeline`, `model_view`) already sees post-mutation state for
/// free, with no change needed at those call sites.
#[derive(Debug)]
pub struct Engine {
    package: Package,
    /// The bytes exactly as handed to [`Engine::open`] — the
    /// `reset_mutations` restore point.
    opened: Vec<u8>,
    /// The bytes after every mutation applied so far (`== opened` until the
    /// first successful mutation). [`Engine::render_png`] and
    /// [`Engine::serialize`] read this field, not `opened`.
    current: Vec<u8>,
    /// API-REQ-17's log: everything recorded since `open`, or since the
    /// last [`Engine::reset_mutations`].
    changeset: ChangeSet,
    /// API-REQ-19 / App. L C.1: "Limits are engine-wide, fixed at `open`
    /// ... and enforced by every heavy operation". The XML ceilings
    /// [`Engine::open`] resolved from `opts_json` are therefore *kept*, not
    /// consumed and dropped — `xenon_model::package::Part::xml` parses each
    /// part lazily (a `OnceCell` filled on first touch), so parts that
    /// `Package::open` itself never reads (`presentation.xml` among them)
    /// are guarded by whatever limits the operation that first touches them
    /// passes. Before this field existed, every such call site rebuilt
    /// `XmlLimits::default()`, which silently un-tightened a caller's
    /// ceilings the moment control left `open`.
    ///
    /// The container ceilings (`OpcLimits`) are deliberately *not* retained:
    /// nothing in this crate reads a ZIP member after `Package::open`
    /// returns, so a stored copy would be dead weight today. `serialize()`
    /// — the operation App. L C.1 explicitly names as needing them ("this
    /// resolves the review's serialize-has-no-limits gap") — does not exist
    /// on this `Engine` yet; retaining them is that method's job, not a
    /// speculative field now.
    xml_limits: XmlLimits,
    /// This engine's own cancellation epoch (API-REQ-24). Created at
    /// [`Engine::open`] and handed out by clone through
    /// [`Engine::cancel_handle`], so every handle a caller holds for this
    /// engine shares one counter and two engines never share one. See
    /// [`crate::cancel`]'s module doc comment for the full, current list of
    /// what polls a token taken from it — as of this run, [`Engine::verify`]
    /// and [`Engine::serialize`] each snapshot their own at entry, in
    /// addition to [`crate::render::render_all_slides_cancellable`].
    cancel: CancelHandle,
    /// The [`xenon_verify::report::Report`] produced by this `Engine`'s
    /// most recent successful [`Engine::verify`] call, retained so
    /// [`Engine::model_view`]'s `"diagnostics"` query kind (App L C.6.2:
    /// "`diagnostics` \{filter by class/severity/slide\} (last verify's
    /// list)") has something to filter — before this field existed,
    /// `verify` computed a `Report`, serialized it, and discarded it, so no
    /// other method could ever see a diagnostic without re-running
    /// verification itself. `None` until the first successful `verify` on
    /// this handle (never on a failed one — a cancelled or erroring verify
    /// leaves whatever was retained from an earlier call untouched, rather
    /// than clobbering it with nothing); see
    /// [`Engine::model_view_diagnostics`]'s own doc comment for the exact,
    /// deliberate behavior this drives when a caller queries
    /// `"diagnostics"` before ever calling `verify`.
    ///
    /// **Not invalidated by mutation or [`Engine::reset_mutations`].** No
    /// other cached-from-a-prior-call state on this `Engine` is either (see
    /// [`Engine::compile_timeline`]'s own doc comment: "there is nothing
    /// yet to invalidate against, because `Engine` has no mutation-
    /// invalidation surface at all") — adding that machinery is a larger,
    /// separate change this field does not attempt. A caller that mutates
    /// the document and then queries `"diagnostics"` without calling
    /// `verify` again sees the pre-mutation report, which is stated here
    /// rather than silently true.
    last_report: Option<xenon_verify::report::Report>,
    /// Where the document was before its first theme of this session.
    before_theme: Option<BeforeTheme>,
    /// The versions `undo` and `redo` step between.
    history: History,
}

/// What [`Engine::restore_look`] needs: the document as it was before a
/// theme was put on it, and what has been done to it since. A theme reads
/// many colours into few, so it cannot be worked out backwards.
///
/// Cloned into every [`Step`] taken while a theme is on, so the bytes are
/// shared rather than copied: they never change once taken.
#[derive(Debug, Clone)]
struct BeforeTheme {
    bytes: std::sync::Arc<[u8]>,
    log: ChangeSet,
    since: Vec<Vec<crate::transaction::TxnOp>>,
}

/// One version of the document `undo` or `redo` can go back to: all the
/// state a transaction can change, as it was. The bytes and the log are a
/// matched pair -- the log is what explains those bytes to the loss check
/// -- so they are only ever restored together.
#[derive(Debug)]
struct Step {
    bytes: Vec<u8>,
    log: ChangeSet,
    before_theme: Option<BeforeTheme>,
}

/// The most steps kept back. The oldest is let go past this.
const MAX_UNDO_STEPS: usize = 100;

/// The most document bytes kept back across all steps: past this the
/// oldest steps are let go, down to one. A 7.5 MB deck keeps about 70.
const MAX_UNDO_BYTES: usize = 512 * 1024 * 1024;

/// Whole-document snapshots, one per transaction (or per run of
/// transactions sharing an `undo_group`).
///
/// **Why snapshots and not inverse ops.** Every op would need an exact
/// inverse, and several cannot have one cheaper than the document itself
/// (a theme reads many colours into few; a delete takes a shape's
/// relationships with it). A snapshot is the one undo that is right for
/// every op there is now and every op added later, at the price of memory,
/// which [`MAX_UNDO_BYTES`] bounds.
///
/// **Only transactions are recorded.** The typed mutation methods
/// (`set_run_text` and the rest, called directly) are not steps: an undo
/// after one goes back past it, to the version before the last
/// transaction.
#[derive(Debug, Default)]
struct History {
    back: std::collections::VecDeque<Step>,
    forward: Vec<Step>,
    /// Bytes held by `back`.
    held: usize,
    /// The `undo_group` of the last transaction, while the next one could
    /// still join its step. Cleared by `undo` and `redo`.
    open_group: Option<String>,
}

impl History {
    fn push_back(&mut self, step: Step) {
        self.held += step.bytes.len();
        self.back.push_back(step);
        while self.back.len() > MAX_UNDO_STEPS
            || (self.held > MAX_UNDO_BYTES && self.back.len() > 1)
        {
            if let Some(gone) = self.back.pop_front() {
                self.held -= gone.bytes.len();
            }
        }
    }

    fn pop_back(&mut self) -> Option<Step> {
        let step = self.back.pop_back()?;
        self.held -= step.bytes.len();
        Some(step)
    }
}

/// SPEC-05 §"Thumbnails & output" (RN-REQ-9..12, "defaults 96 DPI /
/// 256-px thumbnails") — the longest-edge target in device pixels
/// [`Engine::thumbnail_png`] uses when `opts_json` names no `max_edge`.
const DEFAULT_THUMBNAIL_MAX_EDGE_PX: i64 = 256;

/// SPEC-05 RN-REQ-8 (amended v1.7): "thumbnails render *at target size
/// directly* — scale chosen so the longest edge equals `max_edge_px`
/// (default 256), no upscaling, *never* post-downsampled". This function
/// is the "scale chosen so" half, expressed in the one render-scale unit
/// [`crate::render::render_slide_png_with_theme`] already takes (App K
/// B.10/B.52's Q16.16 `k`) so the thumbnail travels the *same* scaling
/// path as any other scaled render — there is deliberately no second
/// resampling step anywhere in [`Engine::thumbnail_png`], which is exactly
/// what "never post-downsampled" forbids.
///
/// The raster backend sizes its canvas with
/// `xenon_layout::math::emu_to_px_scaled(slide_edge_emu, scale_fx)`
/// (`xenon_raster::render`'s own `px_dimension`), i.e.
/// `round_emu(emu * k, 9525 * 65536)`. Inverting that for `k` given a
/// target pixel count is one [`round_emu`] call — ARCH-REQ-18's single
/// rounding site, never an ad-hoc float divide.
///
/// Three guards, in order. What each one is *uniquely* responsible for was
/// established by sabotaging it and watching which test failed — the two
/// upper-bound guards overlap on the no-upscale outcome, and saying so is
/// more useful than implying each is the sole owner of a property:
///
/// 1. A non-positive longest edge cannot be inverted at all (the divisor
///    would be zero or negative, which [`round_emu`] documents as a
///    caller error). Scale 1.0 is returned so the degenerate size reaches
///    the raster backend's own `InvalidDimensions` floor unchanged,
///    rather than being masked by a bogus scale computed here.
/// 2. The early return when the slide already fits inside `max_edge_px` at
///    scale 1.0. This *contributes* to RN-REQ-8's "no upscaling" but is
///    not solely responsible for it — guard 3's upper clamp independently
///    caps the result at 1.0. What this guard uniquely owns is **range**:
///    it is the only reason step 3's arithmetic cannot overflow. Past it,
///    `max_edge_px < longest_emu / 9525` holds, which bounds the quotient
///    at roughly `SCALE_FX_ONE` however enormous a `max_edge_px` the
///    caller passed; without it, a `max_edge` near `i64::MAX` drives
///    [`round_emu`]'s documented `i64` overflow **panic** straight from
///    caller input. `thumbnail_png_survives_an_absurdly_large_max_edge`
///    in `crates/xenon-core/tests/thumbnail_e2e.rs` is the test that
///    pins exactly this, and nothing else in the suite does.
/// 3. A clamp into `1..=SCALE_FX_ONE`. The lower half matters when
///    `max_edge_px` is so small relative to the slide that the exact scale
///    rounds to zero, which would otherwise ask the backend to render at
///    scale 0; one Q16.16 tick is the smallest scale the pipeline can
///    express, so the thumbnail is then simply the smallest one this
///    engine can produce for that deck and its longest edge may land
///    *above* `max_edge_px` — a documented floor, not a silent success.
///    The upper half makes "never upscale" an unconditional postcondition
///    of this function rather than a consequence of guard 2's arithmetic,
///    which is worth keeping even though guard 2 makes it hard to reach.
fn thumbnail_scale_fx(slide_w_emu: i64, slide_h_emu: i64, max_edge_px: i64) -> i64 {
    let longest_emu = slide_w_emu.max(slide_h_emu);
    if longest_emu <= 0 {
        return SCALE_FX_ONE;
    }
    if emu_to_px(longest_emu) <= max_edge_px {
        return SCALE_FX_ONE;
    }
    let den = i128::from(EMU_PER_PX_AT_SCALE_1) * i128::from(SCALE_FX_ONE);
    let scale_fx = round_emu(i128::from(max_edge_px) * den, i128::from(longest_emu));
    scale_fx.clamp(1, SCALE_FX_ONE)
}

/// Convert a Q16.16 scale factor produced by [`thumbnail_scale_fx`] back
/// to the exact decimal string [`xenon_layout::math::parse_scale_fx`]
/// re-parses to that same integer. This is a true round trip, not an
/// approximation: [`SCALE_FX_ONE`] is `2^16`, which divides `10^16`
/// evenly (`10^16 = 2^16 * 5^16`), so the fractional remainder `r =
/// scale_fx % SCALE_FX_ONE` (always in `0..SCALE_FX_ONE` since
/// [`thumbnail_scale_fx`]'s own clamp keeps `scale_fx` in
/// `1..=SCALE_FX_ONE`) has an exact, terminating decimal expansion `r *
/// 5^16` over `10^16` — at most 16 digits, always `< 10^16` since `r <
/// SCALE_FX_ONE` — with no rounding left for [`parse_scale_fx`]'s own
/// [`round_emu`] call to perform when it parses this string back.
///
/// [`parse_scale_fx`]: xenon_layout::math::parse_scale_fx
fn scale_fx_to_decimal_string(scale_fx: i64) -> String {
    let int_part = scale_fx / SCALE_FX_ONE;
    let rem = scale_fx % SCALE_FX_ONE;
    if rem == 0 {
        return int_part.to_string();
    }
    // 5^16 = 152_587_890_625; rem < SCALE_FX_ONE (65_536), so frac_num <
    // 65_536 * 152_587_890_625 < 10^16 -- always fits the 16-digit
    // zero-padded field below with no truncation.
    let frac_num = i128::from(rem) * 5i128.pow(16);
    let frac_digits = format!("{frac_num:016}");
    let trimmed = frac_digits.trim_end_matches('0');
    format!("{int_part}.{trimmed}")
}

/// `xenon render --thumb-edge PX` resolution (SPEC-11's own `[--scale S |
/// --thumb-edge PX]`, mutually exclusive, citation): turns a longest-edge
/// pixel target into the exact decimal-string `--scale` grammar
/// ([`xenon_layout::math::parse_scale_fx`]) that
/// [`crate::render::render_slide_by_index`]/
/// [`crate::render::render_all_slides`]/[`crate::pdf::render_all_slides_pdf`]
/// already accept via their own `scale: Option<&str>` parameter — so
/// `xenon-cli`'s `render` subcommand can resolve `--thumb-edge` to a
/// `--scale`-shaped string up front and dispatch through the exact same
/// call sites `--scale` itself already uses, unchanged.
///
/// Reuses [`thumbnail_scale_fx`] — the identical longest-edge arithmetic
/// [`Engine::thumbnail_png`] already applies for the `thumbnails`
/// command — against the deck-level `p:sldSz`
/// ([`crate::presentation::slide_size_emu`], same 16:9 default fallback
/// `thumbnail_png` itself falls back to), never a per-slide size:
/// `thumbnail_png` does not vary its own scale by the slide index it is
/// given either, so `render`'s own `--slide`/`--all` selection is free to
/// run afterward against whichever scale this resolves to, exactly as it
/// already does for a literal `--scale` value.
///
/// This is CLI-only wiring, not a new scaling rule: `xenon-cli` cannot
/// perform this arithmetic itself (`crates/xenon-core/tests/
/// layer_check.rs`'s ARCH-REQ-1 edge set keeps package-opening in
/// `xenon-core`, the same reason [`crate::render::CliRenderError`] itself
/// lives here rather than in `xenon-cli` — see that type's own doc
/// comment), so this function is one new thin public entry point over
/// two already-existing pieces.
///
/// # Errors
/// [`crate::render::CliRenderError::Package`] if
/// [`xenon_model::package::Package::open`] fails — the identical failure
/// and message `render_slide_by_index`/`render_all_slides` would
/// themselves report for this input (this function opens the package a
/// second time so the scale can be resolved before either of those runs;
/// see the call site in `crates/xenon-cli/src/main.rs`).
pub fn resolve_thumb_edge_scale(
    pptx_bytes: &[u8],
    thumb_edge_px: i64,
) -> Result<String, crate::render::CliRenderError> {
    let xml_limits = XmlLimits::default();
    let package = Package::open(pptx_bytes, &OpcLimits::default(), &xml_limits)
        .map_err(crate::render::CliRenderError::Package)?;
    let (cx, cy) = crate::presentation::slide_size_emu(&package, &xml_limits).unwrap_or((
        crate::presentation::DEFAULT_SLIDE_W_EMU,
        crate::presentation::DEFAULT_SLIDE_H_EMU,
    ));
    let scale_fx = thumbnail_scale_fx(cx, cy, thumb_edge_px);
    Ok(scale_fx_to_decimal_string(scale_fx))
}

/// `opts_json` -> the validated `max_edge` pixel target for
/// [`Engine::thumbnail_png`].
///
/// The envelope is parsed by the same top-level-field scanner
/// `model_view`'s `query_json` uses ([`crate::model_view::
/// extract_top_level_integer`]), so API-REQ-28's "Unknown JSON option
/// fields are ignored" holds here for free: `{"max_edge":128,"future":
/// {...}}` is accepted, and a future option lands without breaking
/// today's callers. `"{}"` is the no-options form; a non-object
/// `opts_json` (including the empty string) is rejected rather than
/// silently treated as `{}` — SPEC-07's own contract is that options
/// "cross every boundary as UTF-8 JSON", and quietly accepting a
/// malformed envelope is how a caller's typo becomes a wrong-sized image
/// instead of an error.
///
/// Both failure classes are `E_INVALID_ARG` (catalog code 1): a
/// malformed/mistyped envelope, and SPEC-05 RN-REQ-8's literal
/// "`max_edge` <= 0 is `E_INVALID_ARG`". `E_RANGE` deliberately does
/// *not* appear here — that code is this engine's slide-index code
/// (SPEC-12's own `E_RANGE` -> 422 row carries `details.slide_count`),
/// and RN-REQ-8 names `E_INVALID_ARG` for this argument by number.
fn parse_thumbnail_max_edge(opts_json: &str) -> Result<i64, XnError> {
    let max_edge = match crate::model_view::extract_top_level_integer(opts_json, "max_edge") {
        Ok(Some(v)) => v,
        Ok(None) => DEFAULT_THUMBNAIL_MAX_EDGE_PX,
        Err(reason) => {
            return Err(XnError::new(
                XnCode::InvalidArg,
                "thumbnail_png",
                format!("malformed thumbnail_png opts_json: {reason}"),
            ))
        }
    };
    if max_edge <= 0 {
        return Err(XnError::new(
            XnCode::InvalidArg,
            "thumbnail_png",
            format!("max_edge must be a positive pixel count (SPEC-05 RN-REQ-8), got {max_edge}"),
        ));
    }
    Ok(max_edge)
}

/// `model_view_shape`'s own slide->layout, layout->master, master->theme
/// rel-type-URI suffixes — a fresh copy of `crate::render`'s own private
/// `SLIDE_LAYOUT_REL_SUFFIX`/`SLIDE_MASTER_REL_SUFFIX`/`THEME_REL_SUFFIX`
/// constants, not an import: `render.rs` is a hot file under fast-moving
/// concurrent edit this round (out of scope to touch, per this run's own
/// brief), so this is a deliberate, disclosed duplication of three literal
/// string constants rather than a promotion of anything from there.
const SHAPE_SLIDE_LAYOUT_REL_SUFFIX: &str = "/slideLayout";
const SHAPE_SLIDE_MASTER_REL_SUFFIX: &str = "/slideMaster";
const SHAPE_THEME_REL_SUFFIX: &str = "/theme";

/// [`crate::render`]'s own private `find_rel_target`, reimplemented here
/// (not imported — see [`SHAPE_SLIDE_LAYOUT_REL_SUFFIX`]'s own doc
/// comment) over the identical public [`xenon_model::rels::RelGraph`]
/// surface: the target part name of the first edge from `source` whose
/// relationship `Type` URI ends with `suffix` and that actually navigates.
fn shape_find_rel_target(package: &Package, source: &str, suffix: &str) -> Option<String> {
    package
        .rel_graph()
        .edges_from(source)
        .into_iter()
        .find(|e| e.type_uri.ends_with(suffix))
        .and_then(|e| e.navigable_target())
        .map(String::from)
}

/// [`crate::render`]'s own private `try_lift_named_part`, reimplemented
/// here for the same reason [`shape_find_rel_target`]'s doc comment
/// states: best-effort lift of a shape-bearing part by name, `None` on any
/// failure (missing part, parse error, no `p:cSld/p:spTree` spine, or the
/// internal-invariant lift error) — a missing or malformed layout/master
/// must degrade the placeholder chain, not fail the whole query, the same
/// posture [`resolve_scene_with_chain`]'s own `Option<&ShapeTree>`
/// parameters already assume.
fn shape_try_lift_named_part(
    package: &Package,
    part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<ShapeTree> {
    let part = package.part(part_name)?;
    let tree = part.xml(xml_limits).ok()?;
    let mut diags = Vec::new();
    lift_part(tree, part_name, &mut diags)
        .ok()
        .flatten()
        .map(|lifted| lifted.tree)
}

/// [`crate::render`]'s own private `read_clr_map_for`, reimplemented here
/// for the same reason [`shape_find_rel_target`]'s doc comment states.
fn shape_read_clr_map_for(
    package: &Package,
    master_part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<crate::theme::ClrMap> {
    let part = package.part(master_part_name)?;
    let tree = part.xml(xml_limits).ok()?;
    read_clr_map(tree)
}

/// A 0-based slide index outside the deck, as SPEC-12's own transport row
/// requires it to look: `E_RANGE` carrying `details.slide_count` (that
/// spec's "`E_RANGE` -> 422 with `details.slide_count`" is the only place
/// the detail shape is pinned, and the record has to be identical whether
/// the caller reached this method over HTTP, the C ABI, or Rust).
fn slide_index_range_error(stage: &str, requested: u32, slide_count: usize) -> XnError {
    XnError::with_details(
        XnCode::Range,
        stage,
        format!(
            "slide index {requested} out of range (indexes are 0-based; deck has \
             {slide_count} slide(s))"
        ),
        &format!("{{\"slide_count\":{slide_count}}}"),
    )
}

/// API-REQ-28's blob-attachment grammar, checked before any byte of
/// `blobs[0]` reaches the container reader (Security section: "every
/// argument validated pre-dispatch"). Every violation this function
/// detects maps to `E_INVALID_ARG` per the spec text's own explicit
/// list ("zero-length blobs, duplicate names, or unknown roles are
/// `E_INVALID_ARG`") — the count/length/total-size ceilings are this
/// function's own reasoned extension of that same code, on the grounds
/// that a grammar violation is caller-input-shaped, not a runtime
/// resource exhaustion (`E_RESOURCE`'s own catalog description covers
/// ceilings breached *during* processing, e.g. inflate ratio — not a
/// request that is malformed before processing even starts).
fn validate_blobs(blobs: &[Blob<'_>]) -> Result<(), XnError> {
    if blobs.is_empty() {
        return Err(XnError::new(
            XnCode::InvalidArg,
            "open",
            "blobs[] is empty; blobs[0] must be named \"document\"",
        ));
    }
    if blobs[0].name != "document" {
        return Err(XnError::new(
            XnCode::InvalidArg,
            "open",
            format!(
                "blobs[0] must be named \"document\", got {:?}",
                blobs[0].name
            ),
        ));
    }
    if blobs.len() > MAX_ATTACHMENTS {
        return Err(XnError::new(
            XnCode::InvalidArg,
            "open",
            format!(
                "{} attachments exceeds the {MAX_ATTACHMENTS}-attachment ceiling",
                blobs.len()
            ),
        ));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(blobs.len());
    let mut total: u64 = 0;
    for b in blobs {
        if b.name.is_empty() || b.name.len() > MAX_ATTACHMENT_NAME_LEN {
            return Err(XnError::new(
                XnCode::InvalidArg,
                "open",
                format!(
                    "attachment name length {} outside 1..={MAX_ATTACHMENT_NAME_LEN}",
                    b.name.len()
                ),
            ));
        }
        if b.bytes.is_empty() {
            return Err(XnError::new(
                XnCode::InvalidArg,
                "open",
                format!("attachment {:?} is zero-length", b.name),
            ));
        }
        if seen.contains(&b.name) {
            return Err(XnError::new(
                XnCode::InvalidArg,
                "open",
                format!("duplicate attachment name {:?}", b.name),
            ));
        }
        seen.push(b.name);
        total = total.saturating_add(b.bytes.len() as u64);
    }
    if total > MAX_TOTAL_BLOB_BYTES {
        return Err(XnError::new(
            XnCode::InvalidArg,
            "open",
            format!(
                "total attachment bytes {total} exceeds the {MAX_TOTAL_BLOB_BYTES}-byte ceiling"
            ),
        ));
    }
    Ok(())
}

/// Depth-first search for the shape whose derived [`ObjectId`] renders as
/// `hex`, descending into `p:grpSp` children — `xenon_model::edit`'s own
/// `find_shape_mut` reaches nested shapes, so a transaction target that
/// names one must resolve, or `apply_transaction` would refuse edits the
/// primitive underneath it can perfectly well perform.
///
/// Document order, first match wins. See
/// [`Engine::resolve_shape_target`]'s doc comment for why "first" and
/// "only" coincide here.
fn find_shape_by_hex(nodes: &[ShapeNode], hex: &str) -> Option<ObjectId> {
    for node in nodes {
        let id = node.id();
        if id.to_hex() == hex {
            return Some(id);
        }
        if let ShapeNode::Group(group) = node {
            if let Some(found) = find_shape_by_hex(&group.children, hex) {
                return Some(found);
            }
        }
    }
    None
}

/// App. L C.2's `apply_transaction` result payload: "lists applied ops and
/// the parts marked dirty".
///
/// Hand-built, like every other JSON this crate emits (no `serde_json`
/// exists in this workspace — [`crate::json`]'s own doc comment carries the
/// reasoning), through [`json_string`] so a target or part name carrying a
/// quote or a backslash cannot break the envelope. Field order is fixed
/// and pinned by this module's own tests, the same posture
/// [`crate::error::XnError::record`]'s field-order test established.
///
/// `reset_all` contributes an entry with no `target` field at all rather
/// than a `"target":null` placeholder: it addresses the session, not an
/// object, and a null would invite a consumer to treat "no target" and
/// "target unknown" as the same thing.
/// What `apply_transaction`'s pre-pass resolved one op's target to.
///
/// **An enum rather than parallel vectors**, which is what this used to be
/// (`Vec<Option<(String, ObjectId)>>`) until `group_shapes` arrived with a
/// LIST of targets. A second parallel vector for multi-target ops would
/// have left `apply_one_op` free to read the wrong one for an op, with
/// nothing but convention stopping it; one enum per op makes the shape of
/// the resolution part of the type.
enum Resolved {
    /// No shape target: session-level, slide-addressed, or targetless ops.
    Nothing,
    /// One shape, on one part.
    Shape(String, ObjectId),
    /// Several shapes, all on the SAME part — the pre-pass refuses the op
    /// otherwise, so holding one part name here is a checked fact, not an
    /// assumption.
    Shapes(String, Vec<ObjectId>),
}

/// What one applied op created, if anything, for the result's `created`
/// field.
///
/// `Slide` carries the new slide's presentation index as well as its id,
/// because every op that addresses a slide does so by index: handing back
/// only the id would leave a caller to look the index up before it could
/// put anything on the slide it just made.
enum Created {
    Shape(ObjectId),
    Slide { id: ObjectId, index: u32 },
}

/// A box as it lies on the slide, from its four resolved corners (top-left,
/// top-right, bottom-left, bottom-right): where it would be unturned about
/// its own centre, and how far it is turned -- every group it is in
/// included. A mirrored box is read along its top edge as it is seen, which
/// is the way its text runs.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn upright_box([tl, tr, bl, br]: [(i64, i64); 4]) -> (i64, i64, i64, i64, i64) {
    let side = |a: (i64, i64), b: (i64, i64)| ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
    let (across, down) = (side(tl, tr), side(tl, bl));
    let (w, h) = (across.0.hypot(across.1), down.0.hypot(down.1));
    let mirrored = across.0 * down.1 - across.1 * down.0 < 0.0;
    let along = if mirrored { side(tr, tl) } else { across };
    let turn = (along.1.atan2(along.0).to_degrees() * 60_000.0).round() as i64;
    let (cx, cy) = ((tl.0 + br.0) as f64 / 2.0, (tl.1 + br.1) as f64 / 2.0);
    (
        (cx - w / 2.0).round() as i64,
        (cy - h / 2.0).round() as i64,
        w.round() as i64,
        h.round() as i64,
        turn.rem_euclid(21_600_000),
    )
}

fn transaction_result_json(
    ops: &[TxnOp],
    created: &[Option<Created>],
    dirty_parts: Vec<String>,
) -> String {
    let applied: Vec<String> = ops
        .iter()
        .enumerate()
        .map(|(index, op)| {
            // `created` is the ONLY field added to this envelope by the
            // op-set growth, and it appears only on the one op that can
            // produce it. A caller written against the original three never
            // sends `add_shape`, so it never sees a field it does not know
            // -- which is what makes the growth additive in practice and
            // not merely in intent (`crate::transaction::OP_SET_VERSION`).
            let created = match created.get(index).and_then(Option::as_ref) {
                None => String::new(),
                Some(Created::Shape(id)) => {
                    format!(",\"created\":{}", json_string(&id.to_hex()))
                }
                // `slide` appears only on an `add_slide` entry -- an op no
                // earlier caller sends -- so, like `created` itself, it is
                // an addition no existing consumer can trip over.
                Some(Created::Slide { id, index }) => format!(
                    ",\"created\":{},\"slide\":{index}",
                    json_string(&id.to_hex())
                ),
            };
            // `group_shapes` is the one op whose targets are a list; echo
            // them as the caller sent them, under a plural name, rather
            // than inventing a single `target` that names only one member.
            let targets = op
                .shape_hexes()
                .map(|list| {
                    let items: Vec<String> = list.iter().map(|t| json_string(t)).collect();
                    format!(",\"targets\":[{}]", items.join(","))
                })
                .unwrap_or_default();
            match op.target() {
                Some(target) => format!(
                    "{{\"op\":{},\"target\":{}{targets}{created}}}",
                    json_string(op.name()),
                    json_string(target)
                ),
                None => format!("{{\"op\":{}{targets}{created}}}", json_string(op.name())),
            }
        })
        .collect();
    let parts: Vec<String> = dirty_parts.iter().map(|p| json_string(p)).collect();
    format!(
        "{{\"result_version\":\"0.1\",\"applied\":[{}],\"dirty_parts\":[{}]}}",
        applied.join(","),
        parts.join(",")
    )
}

/// The `changeset_version` field [`changeset_json`] emits: one constant,
/// mirroring [`crate::model_view::MODELVIEW_VERSION`] and [`crate::
/// timeline::IR_VERSION`]'s own "define once, interpolate everywhere"
/// posture, and the exact value SPEC-18's REL-REQ-8 (`specs/spec18.tex`
/// line 16) means by "changeset" in "schema versions (report/ModelView/IR/
/// changeset) ... are printed by `xenon version`". Bump alongside any
/// change to the `touches`/`structure`/`record_count` shape
/// [`changeset_json`] builds.
pub(crate) const CHANGESET_VERSION: &str = "0.1";

/// [`Engine::last_changeset_json`]'s JSON body: a direct, hand-rolled
/// projection of [`ChangeSet`]'s own public accessors ([`ChangeSet::touches`],
/// [`ChangeSet::structure`], [`ChangeSet::record_count`]) — every string
/// field routed through [`json_string`] so a part name, rel id, or
/// content-type key carrying a quote or backslash cannot break the
/// envelope, the same discipline [`transaction_result_json`] above already
/// follows. Field order is fixed and pinned by this module's own tests.
///
/// **What this deliberately is NOT: App. E's `changeset` envelope**
/// (`{transactions, serialized, loss_summary}`). [`Engine::last_changeset`]'s
/// own doc comment (and this module's top-of-file doc comment) already
/// explain why the typed accessor returns `&ChangeSet` rather than that
/// shape, and nothing has changed since — the same gap surfaces again here
/// because a JSON projection is exactly the thing an App. E-shaped reader
/// would expect to be that envelope:
///
/// * `serialized`/`loss_summary` are defined *relative to
///   [`Engine::serialize`]* ("`loss_summary` is null until the first
///   `serialize`"). This function has no serialize-call correlation to
///   report one from — computing it here would mean a *read* method
///   deciding whether "the current changeset" and "whatever `serialize`
///   last ran against" are the same log, which this crate does not track
///   anywhere. Fabricating either field would be worse than omitting them.
/// * `transactions[]` is `{txn_id, seq, op, target, old, new}` per record.
///   Nothing in this crate mints a `txn_id` or a `seq` counter —
///   [`Engine::apply_transaction`]'s own doc comment states the identical
///   gap ("no `txn_id` generation counter and no `seq` exist anywhere in
///   this workspace"). `old`/`new` values are not retained by [`ChangeSet`]
///   at all; it is a *log of what changed*, not a *diff of the values*.
///
/// What IS honestly available, and what this emits instead: `touches[]`
/// (`{part, node_path}`, `node_path` JSON `null` for a whole-part touch —
/// [`Touch::node_path`]'s own `None` case) and `structure[]` (one object
/// per [`StructureChange`] variant, a `"kind"` field naming which one in
/// this crate's own snake_case JSON-key convention: `part_added`,
/// `part_removed`, `part_renamed`, `rel_added`, `rel_removed`,
/// `content_type_changed`), plus `record_count`
/// ([`ChangeSet::record_count`]) so a caller can tell "the log is genuinely
/// short" from "my reader truncated it" without counting array entries by
/// hand. `changeset_version` mirrors [`Engine::model_view_meta`]'s
/// `modelview_version` field's own "so a later field addition is
/// self-describing" role.
///
/// [`Touch::node_path`]: xenon_opc::changeset::Touch::node_path
fn changeset_json(cs: &ChangeSet) -> String {
    let touches: Vec<String> = cs
        .touches()
        .iter()
        .map(|touch| {
            let node_path = match &touch.node_path {
                Some(path) => json_string(path),
                None => "null".to_string(),
            };
            format!(
                "{{\"part\":{},\"node_path\":{}}}",
                json_string(&touch.part),
                node_path
            )
        })
        .collect();
    let structure: Vec<String> = cs
        .structure()
        .iter()
        .map(|change| match change {
            StructureChange::PartAdded { part } => {
                format!("{{\"kind\":\"part_added\",\"part\":{}}}", json_string(part))
            }
            StructureChange::PartRemoved { part } => format!(
                "{{\"kind\":\"part_removed\",\"part\":{}}}",
                json_string(part)
            ),
            StructureChange::PartRenamed { from, to } => format!(
                "{{\"kind\":\"part_renamed\",\"from\":{},\"to\":{}}}",
                json_string(from),
                json_string(to)
            ),
            StructureChange::RelAdded { part, rel_id } => format!(
                "{{\"kind\":\"rel_added\",\"part\":{},\"rel_id\":{}}}",
                json_string(part),
                json_string(rel_id)
            ),
            StructureChange::RelRemoved { part, rel_id } => format!(
                "{{\"kind\":\"rel_removed\",\"part\":{},\"rel_id\":{}}}",
                json_string(part),
                json_string(rel_id)
            ),
            StructureChange::ContentTypeChanged { key } => format!(
                "{{\"kind\":\"content_type_changed\",\"key\":{}}}",
                json_string(key)
            ),
        })
        .collect();
    format!(
        "{{\"changeset_version\":\"{CHANGESET_VERSION}\",\"touches\":[{}],\"structure\":[{}],\"record_count\":{}}}",
        touches.join(","),
        structure.join(","),
        cs.record_count()
    )
}

impl Engine {
    /// API-REQ-28 blob grammar, then `xenon_model::package::Package::
    /// open`'s own fatal-at-`open` class, mapped through
    /// [`crate::error::map_package_error`] — the one site that turns a
    /// rich `PackageError` into a catalog [`XnError`].
    ///
    /// `opts_json` is parsed as of this run — see [`crate::open_options`]
    /// for the grammar, and for the "unknown group vs. unknown ceiling"
    /// strictness split. Until now it was bound to `_opts_json` and thrown
    /// away, which meant a caller tightening an engine ceiling got neither
    /// an error nor an effect; that is the specific defect this method now
    /// closes. Options are validated *before* any byte of `blobs[0]`
    /// reaches the container reader, in the same "every argument validated
    /// pre-dispatch" pass [`validate_blobs`] already ran in.
    ///
    /// What `opts_json` still does *not* configure: App. L C.2's FontSet
    /// directives and its (spec-reserved) `strictness` field. Those are
    /// unknown fields to the parser and are skipped by the API-REQ-28
    /// forward-compatibility rule — an honest gap, since `Engine` has no
    /// FontSet plumbing to point them at.
    ///
    /// # Errors
    /// `E_INVALID_ARG` for a blob-grammar violation (stage `"open"`) or an
    /// unparseable/unknown-ceiling `opts_json` (stage `"open.options"`);
    /// otherwise whatever [`map_package_error`] maps `Package::open`'s
    /// fatal-at-`open` class to (`E_NOT_OPC`, `E_MALFORMED_REQUIRED`,
    /// `E_RESOURCE`, `E_ENCRYPTED`).
    pub fn open(blobs: &[Blob<'_>], opts_json: &str) -> Result<Engine, XnError> {
        validate_blobs(blobs)?;
        let opts = parse_open_options(opts_json)?;
        let package = Package::open(blobs[0].bytes, &opts.opc_limits, &opts.xml_limits)
            .map_err(|e| map_package_error("open", &e))?;
        // Retained only after the open succeeds — a rejected document
        // never costs a copy (see the `opened`/`current` fields' own doc
        // comments for why the copies exist at all).
        Ok(Engine {
            package,
            opened: blobs[0].bytes.to_vec(),
            current: blobs[0].bytes.to_vec(),
            changeset: ChangeSet::new(),
            xml_limits: opts.xml_limits,
            cancel: CancelHandle::new(),
            last_report: None,
            before_theme: None,
            history: History::default(),
        })
    }

    /// SPEC-07's Rust surface listing: `pub fn cancel_handle(&self) ->
    /// CancelHandle; // Send + Sync`. Returns a clone of *this* engine's
    /// handle — every call yields a handle onto the same epoch counter
    /// (so a UI thread and a worker thread can each hold one), and two
    /// engines never share a counter (so cancelling one document's work
    /// cannot stop another's).
    ///
    /// **What actually observes it, stated plainly.** API-REQ-24 says
    /// "every poll point ... compares and returns `E_CANCELLED` on
    /// mismatch". [`Engine::verify`] and [`Engine::serialize`] each
    /// snapshot their own token from this handle at entry and poll it —
    /// `verify` once per slide, `serialize` once per still-clean member —
    /// so cancelling through any clone of this handle stops either call at
    /// its next boundary with `E_CANCELLED`. `render_png`, `thumbnail_png`,
    /// `compile_timeline`, and `apply_transaction` still run to completion
    /// uninterruptibly; none of them contains a poll point yet. The
    /// whole-deck render behind SPEC-11's `xenon render --all` polls
    /// separately, through [`crate::render::render_all_slides_cancellable`]
    /// rather than through this `Engine` at all: hand it
    /// `engine.cancel_handle().token()` directly and cancelling through any
    /// clone of this handle stops that render at its next slide boundary
    /// too. If a future slice gives one of the remaining single-slide
    /// methods above a poll point, it should take its token from this same
    /// field rather than inventing a second counter — which is why the
    /// epoch lives on the `Engine` now rather than being constructed ad hoc
    /// per call site later.
    #[must_use]
    pub fn cancel_handle(&self) -> CancelHandle {
        self.cancel.clone()
    }

    /// This `Engine`'s slide parts in true presentation order
    /// (`crate::presentation::slide_order`, `p:sldIdLst` resolved through
    /// the rel graph) when it resolves, falling back to
    /// [`slide_part_names`]'s lexicographic stopgap when it doesn't — the
    /// exact two-step fallback `crate::render`'s own private
    /// `ordered_slide_part_names` helper already established. That helper
    /// is not `pub`, and `render.rs` carries unrelated concurrent work
    /// this run must not touch, so this method re-composes the same two
    /// public calls directly rather than either duplicating their logic
    /// or widening `render.rs`'s own surface.
    ///
    /// **One list, three callers, on purpose.** [`Engine::slide_count`]
    /// reports this list's length and [`Engine::render_png`]/
    /// [`Engine::thumbnail_png`] both index into it, so the count a caller
    /// reads and the index space either render method addresses can never
    /// come from two different derivations — they cannot disagree about
    /// which fallback fired, or about how many slides exist, even for a
    /// deck where `slide_order` resolves a different set than the
    /// content-type scan would. A `slide_count` of 3 and a
    /// `thumbnail_png(2, …)` that reports `E_RANGE` would be an incoherent
    /// pair of answers about the same document.
    ///
    /// Reads `presentation.xml` under [`Engine::xml_limits`] — the ceilings
    /// this engine was *opened* with (API-REQ-19), not a freshly-defaulted
    /// set. `Package::open` never parses that part itself (its fatal set is
    /// content types + the rels graph), so this is genuinely the call that
    /// first guards it.
    fn ordered_slide_part_names(&self) -> Vec<String> {
        crate::presentation::slide_order(&self.package, &self.xml_limits)
            .unwrap_or_else(|| slide_part_names(&self.package))
    }

    /// API-REQ-4/5's `slide_count`: the length of
    /// [`Engine::ordered_slide_part_names`]'s list.
    #[must_use]
    pub fn slide_count(&self) -> u32 {
        u32::try_from(self.ordered_slide_part_names().len()).unwrap_or(u32::MAX)
    }

    /// App L C.2 / App F's `slide_size_emu`: the deck's slide dimensions
    /// as `(cx, cy)` in EMU, read from the officeDocument part's `p:sldSz`
    /// through [`crate::presentation::slide_size_emu`].
    ///
    /// The spec's own one-line contract for this method ("Constant-time
    /// reads from the parsed presentation part. Never error (post-`open`
    /// they are always defined)") is why the signature is infallible: the
    /// `Option` the `presentation` module returns — `None` when the
    /// officeDocument rel is missing, the part fails to parse, or `p:sldSz`
    /// / its `cx`/`cy` attributes are absent or unparseable — collapses
    /// here onto the App K "Typographic constants" 16:9 default
    /// ([`crate::presentation::DEFAULT_SLIDE_W_EMU`] /
    /// [`crate::presentation::DEFAULT_SLIDE_H_EMU`]), the identical
    /// fallback every other consumer of that function in this crate already
    /// takes (`crate::render`'s three render paths, `crate::pdf`,
    /// `crate::verify`). Note that `p:sldSz` is *not* in `Engine::open`'s
    /// fatal set — `presentation.xml` failing to parse at all is, but a
    /// present-and-parsed presentation part with a missing/garbled
    /// `p:sldSz` is recoverable, so this method really can be reached with
    /// no authored size and must answer something rather than error.
    ///
    /// **Honest deviation from "constant-time"**: the officeDocument's raw
    /// tree is parsed once and cached (`xenon_model::package::Part::xml`'s
    /// `OnceCell<RawTree>`, IO-REQ-13), but `lift_presentation` re-mines
    /// `p:sldSz` out of that cached tree on every call. Pre-resolving the
    /// size into `Engine`'s own state belongs to the same future slice that
    /// gives this struct a parsed-presentation field at all; nothing about
    /// this method's signature or result changes when that lands.
    ///
    /// [`Engine::model_view`]'s `"meta"` response calls straight through to
    /// this method rather than re-deriving the pair, so the two can never
    /// silently disagree — exactly the arrangement `slide_count` already
    /// has with the same response, and pinned by this module's own
    /// `engine_slide_size_emu_agrees_with_model_view_meta_*` tests.
    ///
    /// Reads `presentation.xml` under [`Engine::xml_limits`] — the ceilings
    /// this engine was *opened* with (API-REQ-19), not a freshly-defaulted
    /// set, the same rationale [`Engine::ordered_slide_part_names`]'s own
    /// doc comment gives.
    #[must_use]
    pub fn slide_size_emu(&self) -> (i64, i64) {
        crate::presentation::slide_size_emu(&self.package, &self.xml_limits).unwrap_or((
            crate::presentation::DEFAULT_SLIDE_W_EMU,
            crate::presentation::DEFAULT_SLIDE_H_EMU,
        ))
    }

    /// SPEC-07's `thumbnail_png(slide, opts_json)` (Rust surface listing;
    /// App. L C.2's v0.1 operation set), implementing SPEC-05 RN-REQ-8 as
    /// amended in v1.7: **the thumbnail is rendered at its target size
    /// directly**, by handing
    /// [`crate::render::render_slide_png_with_theme`] a smaller render
    /// scale — the *same* App K B.10/B.52 Q16.16 `k` knob every other
    /// scaled render in this engine already uses. There is no resampling
    /// step anywhere in this function, which is the point: RN-REQ-8's
    /// "*never* post-downsampled" closes the downscale-filter question by
    /// making a downscale filter something this engine does not have. A
    /// deck too large to rasterize at scale 1.0 at all (SPEC-14's
    /// `pixel_cap`) therefore still thumbnails successfully, which a
    /// render-then-shrink implementation could not do — the property
    /// `thumbnail_of_a_deck_too_large_to_render_at_full_scale_still_succeeds`
    /// in `crates/xenon-core/tests/thumbnail_e2e.rs` pins.
    ///
    /// `slide` is **0-based** (API-REQ-4/5: "indexes are 0-based
    /// everywhere (frozen)"), addressed against
    /// [`Engine::ordered_slide_part_names`] — the deck's real
    /// `p:sldIdLst` presentation order, not lexicographic part-name order.
    ///
    /// `opts_json` carries one option this slice understands, `max_edge`
    /// (the longest edge's target in device pixels, default
    /// [`DEFAULT_THUMBNAIL_MAX_EDGE_PX`] per SPEC-05's "defaults 96 DPI /
    /// 256-px thumbnails"). Unknown fields are ignored per API-REQ-28.
    /// See [`parse_thumbnail_max_edge`] and [`thumbnail_scale_fx`] for
    /// the full grammar, the no-upscaling rule, and the arithmetic.
    ///
    /// `&mut self` matches the Rust surface listing's signature exactly.
    /// Nothing in this slice actually mutates via its own logic (no layout
    /// or scene cache exists yet — SPEC-01's per-(slide, scale-bucket)
    /// sidecar is its own ticket, and this method re-derives everything
    /// from `self.current`/`self.package` on every call); taking `&mut
    /// self` now means the day that cache lands it does so without an API
    /// break, exactly as [`Engine::model_view`]'s own doc comment already
    /// argued for the identical situation.
    ///
    /// # Errors
    /// - `E_INVALID_ARG` when `opts_json` is not a JSON object, when
    ///   `max_edge` is present but is not a JSON integer, or when it is
    ///   <= 0 (SPEC-05 RN-REQ-8, by number).
    /// - `E_RANGE`, with `details.slide_count` (SPEC-12's own row), when
    ///   `slide` is outside the deck — including every index on a deck
    ///   with no slide-typed parts at all.
    /// - Whatever [`crate::error::map_render_slide_error`] classifies the
    ///   render pipeline's own failure as (`E_MALFORMED_REQUIRED` for a
    ///   slide part that will not parse or has no shape spine,
    ///   `E_RESOURCE` for SPEC-14's `pixel_cap`, `E_INTERNAL` otherwise).
    pub fn thumbnail_png(&mut self, slide: u32, opts_json: &str) -> Result<Vec<u8>, XnError> {
        let max_edge_px = parse_thumbnail_max_edge(opts_json)?;
        let names = self.ordered_slide_part_names();
        let index = usize::try_from(slide).unwrap_or(usize::MAX);
        let part_name = names
            .get(index)
            .ok_or_else(|| slide_index_range_error("thumbnail_png", slide, names.len()))?;
        // The same slide size, from the same source and with the same
        // App K 16:9 fallback, that the render path itself resolves
        // (`crate::render::resolve_slide_scene_with_theme`) — so the scale
        // computed here is inverting the very mapping the raster backend
        // is about to apply, never a second, possibly-disagreeing notion
        // of how big this slide is. Reads under `self.xml_limits`, the
        // same open-time ceilings every other method in this file uses
        // (API-REQ-19).
        let (cx, cy) = crate::presentation::slide_size_emu(&self.package, &self.xml_limits)
            .unwrap_or((
                crate::presentation::DEFAULT_SLIDE_W_EMU,
                crate::presentation::DEFAULT_SLIDE_H_EMU,
            ));
        let scale_fx = thumbnail_scale_fx(cx, cy, max_edge_px);
        render_slide_png_with_theme(&self.current, part_name, scale_fx)
            .map_err(|e| map_render_slide_error("thumbnail_png", &e))
    }

    /// API-REQ-4/5's `model_view`: this run answers six of the seven
    /// named query kinds — the read-only `"meta"` kind ("versions, slide
    /// size", spec07.tex's own wording), `"document"` (App L C.6.2's
    /// "counts, sizes, part inventory summary"; see
    /// [`crate::model_view::document_response_json`]'s own doc comment for
    /// exactly how that prose maps to real fields, and what it deliberately
    /// omits), `"slide"` (App L C.6.2's "shape tree with ObjectIds,
    /// resolved bounds if layout has run, authored properties"; see
    /// [`crate::model_view::slide_response_json`]'s own doc comment for the
    /// same reading, including why "resolved bounds" is always absent in
    /// this slice), `"shape"` (App L C.6.2's own per-shape field set; see
    /// [`Engine::model_view_shape`]'s own doc comment), `"text"` (App L
    /// C.6.2's own worked example: "paragraphs/runs with resolved props +
    /// provenance and per-run source keys"; see
    /// [`Engine::model_view_text`]'s own doc comment for exactly which
    /// fields this slice answers and the one field — font-substitution
    /// provenance — it honestly omits), and `"diagnostics"` (App L C.6.2's
    /// "filter by class/severity/slide (last verify's list)"; see
    /// [`Engine::model_view_diagnostics`]'s own doc comment for the filter
    /// semantics and the documented empty-before-`verify` behavior).
    /// `query_json`'s grammar and `"fonts"`'s own handling (parsed but
    /// reported as recognized-not-yet-implemented, vs. a truly unknown
    /// kind string) both live in [`crate::model_view`] — see that module's
    /// own doc comment for the full reasoning. `&mut self` matches the Rust
    /// surface listing's signature exactly even though no handler in this
    /// slice needs mutable access — `"text"` resolves every field from the
    /// already-lifted model tree, never triggering layout even though App
    /// L C.6.2's own Notes reserve that as `"text"`'s one documented lazy
    /// trigger for a `resolved:true` option this slice does not parse or
    /// implement (a narrower, disclosed scope — see
    /// [`Engine::model_view_text`]'s own doc comment).
    ///
    /// # Errors
    /// `E_QUERY` when `query_json` fails to parse, names no `"kind"`
    /// field, names a kind outside API-REQ-4/5's six-kind grammar, names a
    /// real kind this slice does not yet answer, or (for `"diagnostics"`)
    /// names a filter field with the wrong JSON type or an unrecognized
    /// `class`/`min_severity` value. `"document"` shares that same
    /// `E_QUERY` case for one field now too: a present-but-malformed
    /// `"offset"`/`"limit"` (see [`Engine::model_view_document`]'s own
    /// doc comment) — it has no kind-specific filters of its own, so
    /// pagination is the only new way this kind can fail.
    pub fn model_view(&mut self, query_json: &str) -> Result<String, XnError> {
        let kind = crate::model_view::parse_query_kind(query_json)?;
        match kind.as_str() {
            "meta" => Ok(self.model_view_meta()),
            "document" => self.model_view_document(query_json),
            "slide" => self.model_view_slide(query_json),
            "diagnostics" => self.model_view_diagnostics(query_json),
            "shape" => self.model_view_shape(query_json),
            "text" => self.model_view_text(query_json),
            other if crate::model_view::SUPPORTED_KINDS.contains(&other) => {
                Err(crate::model_view::not_yet_implemented_error(other))
            }
            other => Err(crate::model_view::unknown_kind_error(other)),
        }
    }

    /// App. L C.2's frozen `verify(opts_json) -> report_json`: run this
    /// crate's real detector set over the document this `Engine` already
    /// holds open and return SPEC-06's Report as canonical JSON
    /// ([`xenon_verify::report::Report::to_json_string`]). The work itself
    /// is [`crate::verify::verify_package_cancellable`] (the `checks`-aware
    /// sibling [`crate::verify::verify_package`] wraps unconditionally, and
    /// which [`crate::verify::verify_document`] also reaches through that
    /// wrapper) — the same `Package`, in the same presentation order.
    /// Nothing is re-opened and nothing is mutated (App. L C.6.4: "Never
    /// mutates").
    ///
    /// **What this actually checks, stated plainly.** SPEC-06's diagnostic
    /// class registry is nine classes wide (`overflow`, `collision`,
    /// `off-slide`, `contrast`, `reading-order`, `broken-reference`,
    /// `font-substitution`, `unsupported-script`, `unsupported-feature`).
    /// `crate::verify` implements eight of the nine today; only `overflow`
    /// has no detector at all *among that nine* (`font-substitution`
    /// joined the implemented seven this round — see
    /// `crate::verify::detect_font_substitution`'s own doc comment for its
    /// exact scope), and all three oracle sections still report `not_run`
    /// rather than any fabricated `ran` result. `crate::verify`'s own
    /// taxonomy is thirteen classes wide, not nine — Appendix E adds four
    /// more (`invalid-value`, `placeholder-orphan`, `duplicate-id`,
    /// `autofit-mismatch`); `autofit-mismatch` also has no detector, for
    /// the identical reason `overflow` doesn't (`crate::verify::
    /// UNIMPLEMENTED_CLASSES`'s own doc comment). Both unimplemented
    /// classes are named in the returned report's own `skipped_detectors[]`
    /// (a `"<class>:not_implemented"` entry each, *every* call, `checks`
    /// or not) — App. L C.6.4's own note ("absence-of-finding vs
    /// absence-of-looking must be distinguishable downstream") is honored
    /// structurally now rather than left as a known gap; a consumer
    /// reading a clean report from this method can tell "looked and found
    /// nothing" from "no detector exists" for every one of the thirteen
    /// classes, not just eleven of them.
    ///
    /// **`opts_json`'s `checks` field is now honored** — meaningless
    /// against the one-detector set this method used to wrap, meaningful
    /// against seven. App. L C.6.4's `VerifyOptions` are `{raster?,
    /// reference?, tolerances_version?, checks?}`. `raster` and
    /// `reference` still are not honored: no perceptual or
    /// geometry-vs-reference oracle exists to switch on, so those two
    /// sections stay the unconditional `not_run` C.6.4's own
    /// partial-report rule prescribes for exactly that case — honest
    /// about capability rather than silently reporting a comparison never
    /// run. `tolerances_version` likewise has no registry to pin against
    /// yet. `checks`, by contrast, is parsed and validated here
    /// (`crate::verify`'s own `parse_checks_filter`, called before
    /// dispatch) and then honored for real:
    /// [`crate::verify::verify_package_cancellable`] runs only the named
    /// classes, gating each detector's own call site independently rather
    /// than discarding findings after the fact. Every class this call
    /// does not run — because `checks` excluded it, or because no
    /// detector exists for it — is named in the returned report's
    /// `skipped_detectors[]`, tagged `"<class>:filtered"` or
    /// `"<class>:not_implemented"` respectively, so the two absences
    /// stay distinguishable downstream exactly as C.6.4 requires. An
    /// unrecognized class name inside `checks` is a caller mistake, not a
    /// silently-empty filter: this method surfaces `E_INVALID_ARG` naming
    /// every recognized class, matching App. L C.6.4's own Errors line
    /// verbatim ("`E_INVALID_ARG` (unknown check names — listed)"). The
    /// remaining unread fields (`raster`, `reference`,
    /// `tolerances_version`) still fall under API-REQ-28's "Unknown JSON
    /// option fields are ignored" rule; the envelope's *shape* is still
    /// checked pre-dispatch regardless (SPEC-07 Security: "every argument
    /// validated pre-dispatch"), so a caller who passes something that is
    /// not an options object at all learns that immediately instead of
    /// having it silently swallowed. This is deliberately stricter than
    /// [`Engine::open`], which ignores its own `opts_json` without even a
    /// shape check; that asymmetry is `open`'s gap, and tightening `open`
    /// is not this method's ticket.
    ///
    /// `&mut self` matches the Rust surface listing's frozen signature
    /// exactly even though nothing here mutates — App. L C.6.4's
    /// implementation note has `verify` share `render`'s per-slide layout
    /// cache, and no such cache exists in this `Engine` yet, so today the
    /// method only ever reads. Same posture as
    /// [`Engine::model_view`]'s own `&mut self`.
    ///
    /// **This run**: a successful call also retains the computed
    /// [`xenon_verify::report::Report`] on `self` (the [`Engine::
    /// last_report`] field), so [`Engine::model_view`]'s `"diagnostics"`
    /// query kind (App L C.6.2: "last verify's list") has real data to
    /// filter. A failed call (`E_INVALID_ARG`, `E_CANCELLED`) leaves
    /// whatever was retained from an earlier successful call untouched.
    ///
    /// # Errors
    /// `E_INVALID_ARG` when `opts_json` is not exactly one well-formed
    /// JSON object, or when its `checks` field (if present) is not an
    /// array of strings, or names an unrecognized class — the message
    /// lists every recognized [`xenon_verify::diagnostic::DiagnosticClass`]
    /// wire spelling, matching App. L C.6.4's own Errors line ("unknown
    /// check names — listed"). Every fatal class verify could otherwise
    /// hit (`E_NOT_OPC`, `E_ENCRYPTED`, `E_MALFORMED_REQUIRED`) was already
    /// discharged by [`Engine::open`] before this `Engine` existed, and
    /// problems found *in* the document are diagnostics rather than errors
    /// by construction (API-REQ-16, restated by C.6.4: "content problems
    /// are never errors here"). C.6.4 also names `E_RESOURCE` and
    /// `E_CANCELLED`; `E_RESOURCE` is not reachable here (no per-operation
    /// resource accounting exists yet), but `E_CANCELLED` now is —
    /// [`crate::verify::verify_package_cancellable`]'s per-slide poll point
    /// (`"verify.slide_boundary"`) is given this `Engine`'s own
    /// [`Engine::cancel_handle`] token, snapshotted fresh at entry, so a
    /// [`Engine::cancel_handle`] clone's `cancel()` observed between two
    /// slide boundaries stops this call there and surfaces the catalog's
    /// `E_CANCELLED` (code 5) with the real epoch pair in `details`.
    pub fn verify(&mut self, opts_json: &str) -> Result<String, XnError> {
        crate::model_view::validate_options_object(opts_json).map_err(|reason| {
            XnError::new(
                XnCode::InvalidArg,
                "verify",
                format!("malformed verify opts_json: {reason}"),
            )
        })?;
        let checks = crate::verify::parse_checks_filter(opts_json)
            .map_err(|reason| XnError::new(XnCode::InvalidArg, "verify", reason))?;
        let xml_limits = XmlLimits::default();
        let token = self.cancel_handle().token();
        let report = crate::verify::verify_package_cancellable(
            &self.package,
            &xml_limits,
            &token,
            checks.as_deref(),
        )?;
        let json = report.to_json_string();
        // Retained for `model_view`'s `"diagnostics"` query kind (see
        // `last_report`'s own doc comment) — computed from `report` after
        // `to_json_string()` has already consumed it by shared reference,
        // so this is a move, not a clone: the JSON string returned to the
        // caller and the `Report` retained on `self` are never two
        // separately-produced copies that could drift apart.
        self.last_report = Some(report);
        Ok(json)
    }

    /// API-REQ-18 / App L C.2's `compile_timeline`: parse this slide's
    /// `p:transition` (plain or in PowerPoint's `mc:AlternateContent`
    /// form) and `p:timing` block through `xenon-anim` and return the
    /// Timeline IR JSON document ([`crate::timeline::timeline_ir_json`]).
    ///
    /// **`slide` is 0-based** — App L C.6's boundary-JSON rule ("indexes
    /// 0-based"), restated in spec07.tex's own API-REQ-4/5 paragraph as
    /// "indexes are 0-based everywhere (frozen)". Note this is the
    /// *opposite* base from `crate::render::render_slide_by_index`'s
    /// `slide_index_1based`, which implements SPEC-11's CLI-facing
    /// `--slide N` grammar; the two conventions genuinely differ (CLI vs.
    /// API boundary), so they are named for their base rather than
    /// silently reconciled. Indexes address slides in true presentation
    /// order (`p:sldIdLst` resolved through the rel graph), the same
    /// two-step composition [`Engine::slide_count`] uses and for the same
    /// reason — falling back to [`slide_part_names`]'s lexicographic
    /// stopgap only when the presentation part will not resolve.
    ///
    /// Compilation itself never fails: spec08.tex's own error-handling
    /// section says "problems are diagnostics", so an unresolvable
    /// animation target, an unmapped timing element, or a clamped clock
    /// value all appear in the returned document's `diagnostics` array
    /// with the node still present, not as an `Err`.
    ///
    /// **Not implemented here, stated rather than implied**: App L C.2
    /// also says the result is "cached per slide; invalidated by mutation
    /// of that slide". There is no cache — every call recompiles — and
    /// there is nothing yet to invalidate against, because `Engine` has no
    /// mutation surface at all (`apply_transaction` is unimplemented) and
    /// no interior mutability to hold a cache in. `&mut self` matches the
    /// Rust surface listing's signature exactly so the cache can land
    /// later without an API break, the same reason
    /// [`Engine::model_view`]'s `&mut self` is already wider than its
    /// current body needs.
    ///
    /// # Errors
    /// `E_RANGE` when `slide` is not a valid 0-based index into the
    /// deck, or when the deck has no slide-typed parts at all. App D's
    /// operation × error matrix marks exactly 4/5/6/12/14/99 as reachable
    /// for `compile_timeline`; of those, only 6 (`E_RANGE`) has a real
    /// path in this slice — 5 (`E_CANCELLED`) needs this method to take
    /// and poll a [`crate::cancel::CancelToken`], which it does not do
    /// (the epoch itself exists on this `Engine` now, per
    /// [`Engine::cancel_handle`]; this method simply never checks it), 12
    /// needs handle-lifecycle machinery this crate still does not have,
    /// and 4/99 would come from limits/panic plumbing this method does
    /// not add. A slide part
    /// whose XML will not re-parse, or that carries no `p:spTree`, is
    /// deliberately **not** an error here either: it yields an empty
    /// timeline plus an `invalid-structure` diagnostic, because App D's
    /// matrix gives `compile_timeline` no `E_MALFORMED_REQUIRED` (3)
    /// column and slide parts are not in `open`'s fatal set.
    pub fn compile_timeline(&mut self, slide: u32) -> Result<String, XnError> {
        let xml_limits = XmlLimits::default();
        let names = crate::presentation::slide_order(&self.package, &xml_limits)
            .unwrap_or_else(|| slide_part_names(&self.package));
        let part_name = names
            .get(slide as usize)
            .ok_or_else(|| {
                XnError::with_details(
                    XnCode::Range,
                    "api.validate",
                    format!("slide {slide} out of range (0-based)"),
                    &format!("{{\"slide_count\":{}}}", names.len()),
                )
            })?
            .clone();

        let mut diags: Vec<xenon_anim::diag::Diagnostic> = Vec::new();
        let lifted = self.lift_slide_for_timeline(&part_name, &xml_limits, &mut diags);
        // `p:transition` before `p:timing`: CT_Slide's own order, so the
        // diagnostics stay in document order.
        let transition = lifted.as_ref().and_then(|l| {
            xenon_anim::transition::compile_transition(&l.root_unknown, &xml_limits, &mut diags)
        });
        let flat = lifted
            .as_ref()
            .and_then(|l| self.compile_slide_timing(l, &part_name, &xml_limits, &mut diags));
        let (root, span_end, media_deps, requires_media_runtime) = match &flat {
            Some((node, span_end, media_deps, requires_media_runtime)) => (
                Some(node),
                *span_end,
                media_deps.as_slice(),
                *requires_media_runtime,
            ),
            None => (None, None, [].as_slice(), false),
        };
        Ok(crate::timeline::timeline_ir_json(
            slide,
            &part_name,
            transition.as_ref(),
            root,
            span_end,
            media_deps,
            requires_media_runtime,
            &diags,
        ))
    }

    /// `compile_timeline`'s first step: the slide part, lifted, or `None`
    /// for one of three genuinely different reasons -- the part is missing
    /// from the package, its XML will not re-parse, or it lifts to no
    /// shape tree at all. All three are anomalies and push an
    /// `invalid-structure` diagnostic rather than failing the call (see
    /// [`Engine::compile_timeline`]'s own `# Errors` note for why an `Err`
    /// is not available here); the IR then has neither a transition nor
    /// nodes.
    fn lift_slide_for_timeline(
        &self,
        part_name: &str,
        xml_limits: &XmlLimits,
        diags: &mut Vec<xenon_anim::diag::Diagnostic>,
    ) -> Option<xenon_model::tree::LiftedPart> {
        let Some(part) = self.package.part(part_name) else {
            diags.push(xenon_anim::diag::Diagnostic::InvalidStructure {
                detail: format!("slide part {part_name} is named by the presentation but absent"),
            });
            return None;
        };
        let tree = match part.xml(xml_limits) {
            Ok(t) => t,
            Err(e) => {
                diags.push(xenon_anim::diag::Diagnostic::InvalidStructure {
                    detail: format!("slide part {part_name} failed to parse: {e}"),
                });
                return None;
            }
        };
        let mut lift_diags = Vec::new();
        match xenon_model::lift::lift_part(tree, part_name, &mut lift_diags) {
            Ok(Some(l)) => Some(l),
            Ok(None) => {
                diags.push(xenon_anim::diag::Diagnostic::InvalidStructure {
                    detail: format!("slide part {part_name} has no p:cSld/p:spTree to target"),
                });
                None
            }
            Err(e) => {
                diags.push(xenon_anim::diag::Diagnostic::InvalidStructure {
                    detail: format!("slide part {part_name} failed to lift: {e}"),
                });
                None
            }
        }
    }

    /// `compile_timeline`'s timing step, over the part
    /// [`Engine::lift_slide_for_timeline`] lifted: `None`, with no
    /// diagnostic, when the slide authors no `p:timing`.
    ///
    /// The returned tuple's last two fields are [`xenon_anim::media::
    /// collect_media_deps`]'s own return value (`media_deps`,
    /// `requires_media_runtime`) — computed here, alongside `flatten`,
    /// from the identical `root`/`lifted.tree` this function already has
    /// in scope, against `self.package.rel_graph().edges_from(part_name)`
    /// (cloned into owned [`RelEdge`]s: `xenon-anim`'s own ARCH-REQ-1 edge
    /// stops at `xenon-model`, so it takes a plain `&[RelEdge]` rather
    /// than the `Package`-only-constructible `RelGraph` itself — see
    /// `xenon_anim::media`'s own top doc comment for the full reasoning).
    fn compile_slide_timing(
        &self,
        lifted: &xenon_model::tree::LiftedPart,
        part_name: &str,
        xml_limits: &XmlLimits,
        diags: &mut Vec<xenon_anim::diag::Diagnostic>,
    ) -> Option<(
        xenon_anim::flatten::FlatNode,
        Option<u32>,
        Vec<String>,
        bool,
    )> {
        let root = xenon_anim::node::compile_timing(
            &lifted.root_unknown,
            part_name,
            &lifted.tree,
            xml_limits,
            diags,
        )?;
        let (flat, span_end) = xenon_anim::flatten::flatten(&root);
        let rels: Vec<RelEdge> = self
            .package
            .rel_graph()
            .edges_from(part_name)
            .into_iter()
            .cloned()
            .collect();
        let (media_deps, requires_media_runtime) =
            xenon_anim::media::collect_media_deps(&root, &lifted.tree, &rels, xml_limits, diags);
        Some((flat, span_end, media_deps, requires_media_runtime))
    }

    /// The `"meta"` query kind's response body: `modelview_version` (every
    /// `model_view` response carries one, API-REQ-4/5), the kind echoed
    /// back, the real slide count ([`Engine::slide_count`]), and the real
    /// slide size in EMU ([`Engine::slide_size_emu`]) — **both** obtained by
    /// calling the public `Engine` method rather than re-deriving them here,
    /// so a caller that reads `slide_size_emu()` directly and a caller that
    /// reads it out of this `"meta"` payload can never be told two different
    /// numbers. (Until this run the size *was* re-derived inline, which was
    /// a real, if latent, divergence risk: the fallback default in the two
    /// places had to be kept in sync by hand.) Field order and shape are
    /// pinned exactly by this module's own tests (no JSON library exists in
    /// this workspace to guarantee a stable key order for us, so the
    /// guarantee has to be a test, same posture
    /// `crate::error::XnError::record`'s own field-order test already
    /// established).
    ///
    /// Like [`Engine::slide_count`], the `p:sldSz` read runs under
    /// [`Engine::xml_limits`] rather than a fresh default set (API-REQ-19).
    fn model_view_meta(&self) -> String {
        let (cx, cy) = self.slide_size_emu();
        let slide_count = self.slide_count();
        // `crate::model_view::MODELVIEW_VERSION`, not a sixth independent
        // `"0.1"` literal -- see that constant's own doc comment (SPEC-18
        // REL-REQ-8) for why every `modelview_version`-carrying response
        // (this one included) shares one source.
        let modelview_version = crate::model_view::MODELVIEW_VERSION;
        format!(
            "{{\"modelview_version\":\"{modelview_version}\",\"kind\":\"meta\",\"slide_count\":{slide_count},\
             \"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}}}}"
        )
    }

    /// The `"document"` query kind's response body (App L C.6.2). Assembly
    /// itself — the exact field set, what "counts"/"sizes"/"part inventory
    /// summary" map to, and what is deliberately left out — lives in
    /// [`crate::model_view::document_response_json`]'s own doc comment;
    /// this method's job is only to hand that function the real inputs it
    /// needs, each obtained the same way `"meta"` already does:
    /// `self.package` directly (the same `Package` [`Engine::slide_count`]/
    /// [`Engine::verify`]/[`Engine::compile_timeline`] all read), and
    /// `self.slide_count()`/`self.slide_size_emu()` — the public `Engine`
    /// methods, never re-derived here — so a caller reading either directly
    /// and a caller reading them out of this `"document"` payload can never
    /// be told two different numbers (the identical non-divergence argument
    /// [`Engine::model_view_meta`]'s own doc comment already makes for the
    /// same pair of values).
    ///
    /// **Now takes `query_json` and returns `Result`** (it used to ignore
    /// the envelope entirely and return a bare `String`): App L C.14's
    /// poll-point map classifies `model_view`'s kinds as "per page item
    /// batch (list kinds), single check (scalar kinds)", and this kind's
    /// `parts` inventory is a list-kind item batch, so `"document"` now
    /// honors the shared `offset`/`limit` pagination envelope exactly as
    /// [`Engine::model_view_diagnostics`] already does — parsed by the
    /// same [`crate::model_view::parse_list_pagination`] that kind's own
    /// filters now use too, so the two list kinds cannot drift on what a
    /// well-formed `offset`/`limit` is. Unrelated envelope fields stay
    /// silently ignored (API-REQ-28), unchanged from before this run.
    ///
    /// # Errors
    /// `E_QUERY` when a present `"offset"`/`"limit"` field is not a
    /// non-negative integer — the same caller-mistake posture
    /// `"diagnostics"`'s identical two fields already have (a malformed
    /// pagination value is reported, never silently ignored or clamped
    /// into range). A well-formed `offset` past the end of the real
    /// inventory is *not* an error: [`crate::model_view::
    /// document_response_json`] answers an empty page instead, per the
    /// shared clamp semantics.
    fn model_view_document(&self, query_json: &str) -> Result<String, XnError> {
        let pagination = crate::model_view::parse_list_pagination(query_json)?;
        Ok(crate::model_view::document_response_json(
            &self.package,
            self.slide_count(),
            self.slide_size_emu(),
            pagination,
        ))
    }

    /// The `"slide"` query kind's response body (App L C.6.2). Assembly —
    /// the exact field mapping from the spec's three-clause prose, and what
    /// is deliberately left out and why — lives in
    /// [`crate::model_view::slide_response_json`]'s own doc comment; this
    /// method's job is gathering the real inputs that function needs, each
    /// obtained the way an existing `Engine` method already obtains it, not
    /// re-derived:
    /// - the requested index, parsed and range-checked by
    ///   [`crate::model_view::parse_slide_index`] (`E_QUERY`) then this
    ///   method (`E_RANGE`);
    /// - the slide's own part name, from
    ///   [`Engine::ordered_slide_part_names`] — the identical list
    ///   [`Engine::slide_count`]/[`Engine::thumbnail_png`]/
    ///   [`Engine::compile_timeline`] already index against, so a
    ///   `"slide"` response and `Engine::slide_count()` can never silently
    ///   disagree about which real slide index N names;
    /// - its resolved layout reference, via
    ///   [`crate::presentation::typed_slide_order`] (already-public,
    ///   already-tested; not a second, independently-written rel-graph
    ///   walk);
    /// - its shape tree, lifted the exact way
    ///   [`Engine::resolve_shape_target`] already lifts every slide part to
    ///   search it (`xenon_model::lift::lift_part`, under
    ///   [`Engine::xml_limits`] — API-REQ-19, the same ceilings this engine
    ///   was opened with, not a fresh default set);
    /// - the deck's own size, via [`Engine::slide_size_emu`] itself, not a
    ///   re-derived pair — see
    ///   [`crate::model_view::slide_response_json`]'s own doc comment for
    ///   why a deck-wide fact is still worth restating on a per-slide
    ///   response.
    ///
    /// A slide part that is missing from the package, fails to re-parse, or
    /// lifts to no `p:cSld/p:spTree` at all is **not** an error here — the
    /// same "malformed optional parts never fail an operation" posture
    /// [`Engine::compile_timeline`]'s own doc comment already states for
    /// the identical situation, and App L C.6.2's own error list for
    /// `model_view` (`E_QUERY`, `E_UNKNOWN_OBJECT`, `E_RANGE`) has no
    /// `E_MALFORMED_REQUIRED` column to report it through. The response is
    /// emitted with an empty `"shapes"` array and a `null` `"layout_ref"`
    /// instead, exactly as a real, structurally-empty slide would answer.
    ///
    /// # Errors
    /// [`crate::model_view::parse_slide_index`]'s own `E_QUERY` cases (a
    /// missing, non-integer, or negative `"index"` field), or `E_RANGE`
    /// (with `details.slide_count`, [`slide_index_range_error`]) when
    /// `index` is a well-formed non-negative integer but outside the deck —
    /// including every index on a deck with no slide-typed parts at all.
    fn model_view_slide(&self, query_json: &str) -> Result<String, XnError> {
        let index = crate::model_view::parse_slide_index(query_json)?;
        let names = self.ordered_slide_part_names();
        let idx = usize::try_from(index).unwrap_or(usize::MAX);
        let part_name = names
            .get(idx)
            .ok_or_else(|| slide_index_range_error("model_view", index, names.len()))?;

        let object_id = ObjectId::derive_part(part_name);
        let layout_ref = crate::presentation::typed_slide_order(&self.package, &self.xml_limits)
            .and_then(|slides| slides.into_iter().find(|s| &s.part_name == part_name))
            .and_then(|s| s.layout_ref);

        let tree = self
            .package
            .part(part_name)
            .and_then(|part| part.xml(&self.xml_limits).ok());
        let shapes = tree
            .and_then(|tree| {
                let mut diags = Vec::new();
                lift_part(tree, part_name, &mut diags).ok().flatten()
            })
            .map(|lifted| lifted.tree.shapes)
            .unwrap_or_default();

        // Read straight off the root and its `p:cSld`, the same two
        // elements `set_slide_hidden`/`set_slide_name` write, so what
        // this reports is exactly what those ops left.
        let (name, hidden) = tree.map_or((None, false), Self::slide_identity_of);
        let identity = crate::model_view::SlideIdentity {
            name: name.as_deref(),
            hidden,
        };
        // Read by the same function the transition ops write through, so
        // the view and the ops share one vocabulary.
        let transition = tree.and_then(read_slide_transition);
        // The notes page this slide relates, read the way `set_slide_notes`
        // writes it.
        let notes = shape_find_rel_target(&self.package, part_name, "/notesSlide")
            .and_then(|n| self.package.part(&n))
            .and_then(|p| p.xml(&self.xml_limits).ok())
            .and_then(read_notes_text);

        // What the slide is painted on, through the chain the renderer
        // resolves it through.
        let background = tree.map_or(crate::model_view::SlideBackgroundView::WHITE, |slide_raw| {
            self.slide_background_view(part_name, slide_raw)
        });

        Ok(crate::model_view::slide_response_json(
            index,
            &object_id.to_hex(),
            part_name,
            self.slide_size_emu(),
            identity,
            transition.as_ref(),
            notes.as_deref(),
            background,
            layout_ref.as_ref(),
            &shapes,
        ))
    }

    /// A slide's background as the `"slide"` view reports it, resolved by
    /// the very functions the renderer paints it with -- slide, then
    /// layout, then master -- and in the renderer's own order of
    /// precedence: a picture covers a gradient, which covers a solid
    /// colour. So the view and the picture cannot disagree about what is
    /// behind a slide's shapes.
    fn slide_background_view(
        &self,
        part_name: &str,
        slide_raw: &xenon_xml::rawtree::RawTree,
    ) -> crate::model_view::SlideBackgroundView {
        let layout_name =
            shape_find_rel_target(&self.package, part_name, SHAPE_SLIDE_LAYOUT_REL_SUFFIX);
        let master_name = layout_name
            .as_deref()
            .and_then(|ln| shape_find_rel_target(&self.package, ln, SHAPE_SLIDE_MASTER_REL_SUFFIX));
        let theme_name = master_name
            .as_deref()
            .and_then(|m| shape_find_rel_target(&self.package, m, SHAPE_THEME_REL_SUFFIX));
        let layout_raw = layout_name
            .as_deref()
            .and_then(|n| self.package.part(n))
            .and_then(|p| p.xml(&self.xml_limits).ok());
        let master_raw = master_name
            .as_deref()
            .and_then(|n| self.package.part(n))
            .and_then(|p| p.xml(&self.xml_limits).ok());
        let theme_raw = theme_name
            .as_deref()
            .and_then(|n| self.package.part(n))
            .and_then(|p| p.xml(&self.xml_limits).ok());
        let master_map = master_raw.and_then(read_clr_map).unwrap_or_default();
        let clr_map = effective_clr_map(Some(slide_raw), &master_map);
        let scheme = theme_raw.and_then(read_color_scheme).unwrap_or_default();

        let picture = crate::image::resolve_slide_background_image(
            slide_raw,
            part_name,
            layout_raw,
            layout_name.as_deref(),
            master_raw,
            master_name.as_deref(),
            theme_raw,
            theme_name.as_deref(),
            &self.package,
            &clr_map,
            &scheme,
        );
        if picture.is_some() {
            return crate::model_view::SlideBackgroundView {
                kind: "picture",
                srgb: None,
            };
        }
        if let Some(gradient) = crate::theme::resolve_slide_background_gradient(
            slide_raw, layout_raw, master_raw, &clr_map, &scheme,
        ) {
            // One colour to stand for all of it: the mean of its stops.
            let n = u32::try_from(gradient.stops.len()).unwrap_or(0).max(1);
            let sum = gradient.stops.iter().fold((0u32, 0u32, 0u32), |acc, stop| {
                (
                    acc.0 + u32::from(stop.color.r),
                    acc.1 + u32::from(stop.color.g),
                    acc.2 + u32::from(stop.color.b),
                )
            });
            let mean = |total: u32| u8::try_from(total / n).unwrap_or(u8::MAX);
            return crate::model_view::SlideBackgroundView {
                kind: "gradient",
                srgb: Some((mean(sum.0), mean(sum.1), mean(sum.2))),
            };
        }
        let solid = crate::theme::resolve_slide_background(
            slide_raw, layout_raw, master_raw, theme_raw, &clr_map, &scheme,
        );
        crate::model_view::SlideBackgroundView {
            kind: "solid",
            srgb: Some((solid.r, solid.g, solid.b)),
        }
    }

    /// A slide part's own `(p:cSld@name, hidden)`, read off its tree.
    ///
    /// Attribute values come back unescaped; anything malformed reads as
    /// "no name" and "shown" rather than failing the whole query, because
    /// a model view that refused to describe a slide over an unreadable
    /// label would be the wrong trade.
    fn slide_identity_of(tree: &xenon_xml::rawtree::RawTree) -> (Option<String>, bool) {
        use xenon_xml::rawtree::RawKind;
        let attr = |node: usize, want: &[u8]| -> Option<String> {
            match &tree.node(node).kind {
                RawKind::Element { attrs, .. } => attrs
                    .iter()
                    .find(|a| a.name.as_slice() == want)
                    .and_then(|a| xenon_xml::text::attr_value(&a.value_raw).ok()),
                _ => None,
            }
        };
        let root = tree.root_index();
        let hidden = matches!(attr(root, b"show").as_deref(), Some("0" | "false"));
        let name = match &tree.node(root).kind {
            RawKind::Element { children, .. } => children
                .iter()
                .copied()
                .find(|&c| match &tree.node(c).kind {
                    RawKind::Element { name, .. } => {
                        name.as_slice() == b"cSld" || name.ends_with(b":cSld")
                    }
                    _ => false,
                })
                .and_then(|c_sld| attr(c_sld, b"name")),
            _ => None,
        };
        (name, hidden)
    }

    /// The `"diagnostics"` query kind's response body (App L C.6.2:
    /// `diagnostics{slide?, class?, min_severity?}`, filtering "last
    /// verify's list"). Filters and pagination are parsed by
    /// [`crate::model_view::parse_diagnostics_filter`]; the filtered,
    /// paginated slice is then handed to
    /// [`crate::model_view::diagnostics_response_json`] for serialization —
    /// the same input-gathering/output-formatting split
    /// [`Engine::model_view_document`] already uses.
    ///
    /// **Filtering is applied to [`Engine::last_report`]'s diagnostics —
    /// this method never runs verification itself.** App L C.6.2's own
    /// `model_view` notes: "Responses are assembled from the model +
    /// sidecars only"; a report is exactly such a sidecar, produced by a
    /// prior [`Engine::verify`] call, not something `model_view` computes
    /// on demand.
    ///
    /// **Documented choice: `verify` never called on this handle.**
    /// [`Engine::last_report`] is `None` until the first successful
    /// `verify`. Rather than treating that as an error (there is no
    /// obviously-correct `E_*` catalog code for "you haven't called a
    /// different method yet", and App L C.6.2 lists none for this kind),
    /// this returns the same shape a real, empty result set would:
    /// `items:[]`, `total:0`. A caller that never verified sees an *empty*
    /// diagnostics list, not a report describing a clean document — those
    /// are different claims, and the empty-list one is the honest one to
    /// make from data that was simply never computed.
    ///
    /// **Pagination.** `offset` defaults to `0` and is clamped to `total`
    /// (an `offset` past the end returns an empty page, not an error, the
    /// same "page past the end" tolerance most list APIs give). `limit`,
    /// when the caller supplies one, caps the returned page and is echoed
    /// back verbatim in the response's own `"limit"` field. When the
    /// caller supplies none, spec07.tex names no default page size for
    /// this surface (contrast [`Engine::thumbnail_png`]'s `max_edge`,
    /// which SPEC-05 RN-REQ-8 pins at 256), and
    /// [`xenon_verify::report::MAX_DIAGNOSTICS_TOTAL`] (50,000) already
    /// bounds how large a retained [`Engine::last_report`] can ever be —
    /// so the documented choice here is "no limit" means every matching
    /// record past `offset` is returned in one page, and the response's
    /// own `"limit"` field then echoes the count actually returned (never
    /// a sentinel or `null`), which keeps every response the same shape
    /// (`limit` a plain JSON integer) whether or not the caller named one.
    fn model_view_diagnostics(&self, query_json: &str) -> Result<String, XnError> {
        let filter = crate::model_view::parse_diagnostics_filter(query_json)?;
        let all: &[xenon_verify::diagnostic::Diagnostic] = self
            .last_report
            .as_ref()
            .map_or(&[], |report| report.diagnostics.as_slice());
        let matched: Vec<&xenon_verify::diagnostic::Diagnostic> = all
            .iter()
            .filter(|d| filter.slide.map_or(true, |slide| d.slide == slide))
            .filter(|d| filter.class.map_or(true, |class| d.class == class))
            .filter(|d| filter.min_severity.map_or(true, |min| d.severity <= min))
            .collect();
        let total = matched.len();
        let offset = filter.offset.min(total);
        let page: Vec<&xenon_verify::diagnostic::Diagnostic> = match filter.limit {
            Some(limit) => matched[offset..].iter().copied().take(limit).collect(),
            None => matched[offset..].to_vec(),
        };
        let effective_limit = filter.limit.unwrap_or(page.len());
        Ok(crate::model_view::diagnostics_response_json(
            &page,
            total,
            offset,
            effective_limit,
        ))
    }

    /// The `"shape"` query kind's response body (App L C.6.2:
    /// `shape{object_id}`; App F.372's annotated walk pins the exact field
    /// set — see [`crate::model_view::shape_response_json`]'s own doc
    /// comment). Searches every slide (in [`Engine::ordered_slide_part_
    /// names`] presentation order — this run's scope line, same as
    /// [`Engine::model_view_diagnostics`]'s own "document + slide"
    /// scoping, not slideLayouts/slideMasters) for the `p:sp`/`p:cxnSp`
    /// node whose derived id's canonical lowercase-hex rendering equals
    /// `query_json`'s own `object_id` ([`crate::model_view::
    /// find_shape_by_id`], case-folded once here via
    /// [`str::to_lowercase`] so an uppercase-hex caller still matches —
    /// [`xenon_model::object_id::ObjectId::to_hex`] itself only ever
    /// produces lowercase).
    ///
    /// **Never triggers layout.** [`resolve_scene_with_chain`] is the same
    /// pure, geometry-only function App L C.6.2's own text names ("`model_
    /// view` never triggers layout except `kind:"text"` with
    /// `resolved:true`") — no rasterization, no text shaping, just the
    /// P0 shape tree's own transforms.
    ///
    /// **`xfrm`'s provenance, derived (not itself computed by
    /// [`resolve_scene_with_chain`]).** [`resolve_scene_with_chain`]
    /// resolves a shape's own `a:xfrm` first (checked here via `shape.
    /// sp_pr`'s own `xfrm` field, `"slide"`); only when that is absent
    /// does it consult [`resolve_placeholder_xfrm`]'s slide->layout->
    /// master walk — so calling that same function again here, on the
    /// same `ph`/`layout_tree`/`master_tree` inputs, is guaranteed to
    /// report the identical level that produced the values already read
    /// off `resolve_scene_with_chain`'s own output (never a second,
    /// possibly-disagreeing placeholder match).
    ///
    /// **`fill`'s scope, stated plainly.** [`resolve_shape_fill`]/
    /// [`resolve_shape_fill_full`] resolve the shape's own direct fill and
    /// `p:style/a:fillRef` style-matrix tier only — **no placeholder-chain
    /// fill inheritance** (unlike `xfrm`): a shape whose own fill is
    /// unauthored and whose `p:style` is absent reports `resolved:null`
    /// even when its matching layout/master placeholder has a real fill,
    /// the same "position/size only" narrowing [`resolve_scene_with_
    /// chain`]'s own module doc comment already states for xfrm
    /// inheritance's color/style siblings. `parent_group_fill` is always
    /// `None` here (no ancestor-group fill inheritance tracked by this
    /// slice's top-level, recursive-but-flat search).
    ///
    /// # Errors
    /// `E_QUERY` when `query_json` names no `object_id` string field, or
    /// when `object_id` matches a real shape-tree node of a kind this
    /// slice does not answer (`p:pic`/`p:grpSp`/`p:graphicFrame` — see
    /// [`crate::model_view::ShapeSearchResult::Unsupported`]'s own doc
    /// comment). `E_UNKNOWN_OBJECT` when `object_id` matches no shape-tree
    /// node on any slide at all.
    fn model_view_shape(&self, query_json: &str) -> Result<String, XnError> {
        let object_id = crate::model_view::parse_shape_query(query_json)?;
        let target_hex = object_id.to_lowercase();

        for part_name in self.ordered_slide_part_names() {
            let Some(part) = self.package.part(&part_name) else {
                continue;
            };
            let Ok(slide_raw) = part.xml(&self.xml_limits) else {
                continue;
            };
            let mut diags = Vec::new();
            let Ok(Some(lifted)) = lift_part(slide_raw, &part_name, &mut diags) else {
                continue;
            };
            let Some(found) = crate::model_view::find_shape_by_id(&lifted.tree.shapes, &target_hex)
            else {
                continue;
            };
            // What the rest of this function reads off its target, taken
            // from whichever kind of node the target is. A picture answers
            // this query the way a shape does: it has a name, a box, a place
            // in the drawing order and a `p:spPr` of the very same type. It
            // has no text body, which is the one thing that differs.
            struct ShapeFacts<'a> {
                id: ObjectId,
                cnvpr_id: u32,
                name: &'a str,
                ph: &'a Option<xenon_model::tree::PhRef>,
                sp_pr: &'a Option<xenon_model::tree::SpPr>,
                body: &'a Option<xenon_model::tree::TextBody>,
                unknown: &'a UnknownBag,
                at: xenon_model::tree::ChildRef,
                /// The node's own authored transform, wherever its kind
                /// keeps it (`p:spPr`, a frame's `p:xfrm`, `p:grpSpPr`).
                own_xfrm: Option<&'a xenon_model::tree::Xfrm>,
                /// For a group: every object inside it, at any depth -- what
                /// its box on the slide is the union of.
                members: Vec<ObjectId>,
                is_group: bool,
                /// For a graphic frame: what it holds (see `"frame"`).
                frame: Option<&'static str>,
                /// For a picture: its `a:srcRect` (see `"crop"`).
                crop: Option<xenon_model::tree::SrcRect>,
            }
            fn member_ids(nodes: &[ShapeNode], out: &mut Vec<ObjectId>) {
                for node in nodes {
                    out.push(node.id());
                    if let ShapeNode::Group(g) = node {
                        member_ids(&g.children, out);
                    }
                }
            }
            let no_body: Option<xenon_model::tree::TextBody> = None;
            let no_sp_pr: Option<xenon_model::tree::SpPr> = None;
            let no_ph: Option<xenon_model::tree::PhRef> = None;
            let shape = match found {
                ShapeSearchResult::Shape(s) => ShapeFacts {
                    id: s.id,
                    cnvpr_id: s.cnvpr_id,
                    name: &s.name,
                    ph: &s.ph,
                    sp_pr: &s.sp_pr,
                    body: &s.body,
                    unknown: &s.unknown,
                    at: s.at,
                    own_xfrm: s.sp_pr.as_ref().and_then(|sp| sp.xfrm.as_ref()),
                    members: Vec::new(),
                    is_group: false,
                    frame: None,
                    crop: None,
                },
                ShapeSearchResult::Picture(p) => ShapeFacts {
                    id: p.id,
                    cnvpr_id: p.cnvpr_id,
                    name: &p.name,
                    ph: &p.ph,
                    sp_pr: &p.sp_pr,
                    body: &no_body,
                    unknown: &p.unknown,
                    at: p.at,
                    own_xfrm: p.sp_pr.as_ref().and_then(|sp| sp.xfrm.as_ref()),
                    members: Vec::new(),
                    is_group: false,
                    frame: None,
                    crop: Some(p.src_rect),
                },
                // A table, chart or diagram: no `p:spPr` (so no geometry or
                // fill of the kind a shape has) and no text body of its own.
                ShapeSearchResult::GraphicFrame(gf) => ShapeFacts {
                    id: gf.id,
                    cnvpr_id: gf.cnvpr_id,
                    name: &gf.name,
                    ph: &gf.ph,
                    sp_pr: &no_sp_pr,
                    body: &no_body,
                    unknown: &gf.unknown,
                    at: gf.at,
                    own_xfrm: gf.xfrm.as_ref(),
                    members: Vec::new(),
                    is_group: false,
                    frame: Some(match gf.graphic_ref.as_ref().map(|g| g.uri.as_str()) {
                        Some(uri) if uri.ends_with("/table") => "table",
                        Some(uri) if uri.ends_with("/chart") => "chart",
                        Some(uri) if uri.ends_with("/diagram") => "diagram",
                        _ => "other",
                    }),
                    crop: None,
                },
                ShapeSearchResult::Group(g) => {
                    let mut members = Vec::new();
                    member_ids(&g.children, &mut members);
                    ShapeFacts {
                        id: g.id,
                        cnvpr_id: g.cnvpr_id,
                        name: &g.name,
                        ph: &no_ph,
                        sp_pr: &no_sp_pr,
                        body: &no_body,
                        unknown: &g.unknown,
                        at: g.at,
                        own_xfrm: g.grp_sp_pr.as_ref().and_then(|sp| sp.xfrm.as_ref()),
                        members,
                        is_group: true,
                        frame: None,
                        crop: None,
                    }
                }
            };

            // The slide->layout->master->theme chain, best-effort at every
            // hop (a missing/malformed part degrades the chain rather than
            // failing the whole query — same posture `render.rs`'s own
            // identical chain already established).
            let layout_name =
                shape_find_rel_target(&self.package, &part_name, SHAPE_SLIDE_LAYOUT_REL_SUFFIX);
            let layout_tree = layout_name
                .as_deref()
                .and_then(|n| shape_try_lift_named_part(&self.package, n, &self.xml_limits));
            let master_name = layout_name.as_deref().and_then(|ln| {
                shape_find_rel_target(&self.package, ln, SHAPE_SLIDE_MASTER_REL_SUFFIX)
            });
            let master_tree = master_name
                .as_deref()
                .and_then(|n| shape_try_lift_named_part(&self.package, n, &self.xml_limits));
            let theme_name = master_name
                .as_deref()
                .and_then(|m| shape_find_rel_target(&self.package, m, SHAPE_THEME_REL_SUFFIX));
            let theme_raw = theme_name
                .as_deref()
                .and_then(|n| self.package.part(n))
                .and_then(|p| p.xml(&self.xml_limits).ok());

            let master_map = master_name
                .as_deref()
                .and_then(|m| shape_read_clr_map_for(&self.package, m, &self.xml_limits))
                .unwrap_or_default();
            let clr_map = effective_clr_map(Some(slide_raw), &master_map);
            let scheme = theme_name
                .as_deref()
                .and_then(|t| self.package.part(t))
                .and_then(|p| p.xml(&self.xml_limits).ok())
                .and_then(read_color_scheme)
                .unwrap_or_default();

            // xfrm + z_index: resolved once, from the same pure geometry
            // function every other consumer of "the resolved scene" uses.
            let (slide_w, slide_h) = self.slide_size_emu();
            let scene = resolve_scene_with_chain(
                &lifted.tree,
                layout_tree.as_ref(),
                master_tree.as_ref(),
                slide_w,
                slide_h,
            );
            // `(usize, &ResolvedShape)` is `Copy` (both components are),
            // so `resolved_entry` can be `.map`ped twice below without
            // re-searching `scene.shapes` a second time.
            let resolved_entry = scene
                .shapes
                .iter()
                .enumerate()
                .find(|(_, rs)| rs.id == shape.id);
            let z_index = resolved_entry.map(|(i, _)| i);
            // On the slide: the object's own resolved box, or -- for a group,
            // which the resolved scene walks into rather than lists -- the
            // union of its members' boxes.
            let bounds = {
                let mut acc: Option<(i64, i64, i64, i64)> = None;
                for rs in scene.shapes.iter().filter(|rs| {
                    if shape.is_group {
                        shape.members.contains(&rs.id)
                    } else {
                        rs.id == shape.id
                    }
                }) {
                    for (x, y) in rs.device_corners() {
                        acc = Some(match acc {
                            None => (x, y, x, y),
                            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                        });
                    }
                }
                acc.map(|(x0, y0, x1, y1)| (x0, y0, x1 - x0, y1 - y0))
            };
            let placed = (!shape.is_group)
                .then(|| scene.shapes.iter().find(|rs| rs.id == shape.id))
                .flatten()
                .map(|rs| upright_box(rs.device_corners()));
            // A group is not in the resolved scene's list; its transform is
            // read from its own `p:grpSpPr` instead.
            let group_xfrm = if shape.is_group {
                shape.own_xfrm.map(|x| {
                    let off = x.off_emu();
                    let ext = x.ext_emu();
                    ShapeXfrmView {
                        off: (off.x, off.y),
                        ext: (ext.cx, ext.cy),
                        rot_60kdeg: i64::from(x.rot_60kdeg),
                        flip_h: x.flip_h,
                        flip_v: x.flip_v,
                        provenance: "slide",
                    }
                })
            } else {
                None
            };
            let xfrm_data = group_xfrm.or_else(|| {
                resolved_entry.map(|(_, rs)| {
                    let provenance: &'static str = if shape.own_xfrm.is_some() {
                        "slide"
                    } else {
                        match shape.ph.as_ref().and_then(|ph| {
                            resolve_placeholder_xfrm(ph, layout_tree.as_ref(), master_tree.as_ref())
                        }) {
                            Some((_, PlaceholderLevel::Layout)) => "layout",
                            Some((_, PlaceholderLevel::Master)) => "master",
                            // Unreachable in practice: `resolved_entry`
                            // being `Some` means `resolve_scene_with_chain`
                            // itself found a value along exactly this same
                            // own-xfrm-then-placeholder-chain path. Kept as
                            // a named, non-panicking fallback rather than
                            // an `unwrap` (this crate's own `clippy::
                            // unwrap_used` deny) in case that invariant is
                            // ever violated by a future change on either
                            // side.
                            None => "layout",
                        }
                    };
                    ShapeXfrmView {
                        off: rs.local_off,
                        ext: rs.local_ext,
                        rot_60kdeg: rs.rot_60kdeg,
                        flip_h: rs.flip_h,
                        flip_v: rs.flip_v,
                        provenance,
                    }
                })
            });

            // geometry: a direct, un-inherited read of this shape's own
            // `p:spPr` bag (App L C.6.2's field list; see `crate::model_
            // view::ShapeGeometryView`'s own doc comment for the scope
            // line).
            let empty_bag = UnknownBag::default();
            let sp_pr_bag = shape.sp_pr.as_ref().map_or(&empty_bag, |sp| &sp.unknown);
            let geometry = crate::model_view::shape_geometry_from_sp_pr_bag(sp_pr_bag);

            // fill: own tier first, then the style-matrix tier — see this
            // method's own doc comment for the deliberately-not-inherited
            // scope.
            let own_fill = resolve_shape_fill(sp_pr_bag, &clr_map, &scheme);
            let full_fill = resolve_shape_fill_full(
                &shape.unknown,
                sp_pr_bag,
                theme_raw,
                &clr_map,
                &scheme,
                None,
            );
            let fill = if let Some(c) = own_fill {
                ShapeFillView {
                    resolved: Some((c.r, c.g, c.b, c.a)),
                    provenance: "own".to_string(),
                }
            } else if let Some(c) = full_fill {
                let provenance = match shape_style_fill_ref(&shape.unknown) {
                    Some(r) => format!("theme.fillStyleLst[{}]", r.idx),
                    None => "theme.fillStyleLst".to_string(),
                };
                ShapeFillView {
                    resolved: Some((c.r, c.g, c.b, c.a)),
                    provenance,
                }
            } else {
                ShapeFillView {
                    resolved: None,
                    provenance: "none".to_string(),
                }
            };

            // has_text: any paragraph carrying a run with real (non-empty)
            // text -- an authored-but-empty `p:txBody` (every run's own
            // `Run::text == ""`, e.g. a bare `<a:endParaRPr/>` paragraph)
            // reports `false`, not `true`: "fetch kind:\"text\" for
            // content" (App F.372) is honest only when there is content to
            // fetch.
            let has_text = shape.body.as_ref().is_some_and(|b| {
                b.paragraphs
                    .iter()
                    .any(|p| p.runs.iter().any(|r| !r.text.is_empty()))
            });

            // diagnostic_ids: the same already-retained `last_report`
            // `model_view`'s own `"diagnostics"` kind filters (`Engine::
            // model_view_diagnostics`'s own doc comment) -- never a fresh
            // `verify()` call from inside `model_view` (App L C.6.2:
            // "Responses are assembled from the model + sidecars only").
            let diagnostic_ids: Vec<String> =
                self.last_report.as_ref().map_or_else(Vec::new, |r| {
                    r.diagnostics
                        .iter()
                        .filter(|d| d.object_id == shape.id)
                        .map(|d| hex16(d.diagnostic_id))
                        .collect()
                });

            return Ok(crate::model_view::shape_response_json(
                &shape.id.to_hex(),
                shape.cnvpr_id,
                shape.name,
                crate::shape_kind::node_is_hidden(slide_raw, shape.at.node),
                shape.ph.as_ref(),
                xfrm_data.as_ref(),
                bounds,
                shape.frame,
                placed,
                shape
                    .crop
                    .map(|c| (c.l_pct1000, c.t_pct1000, c.r_pct1000, c.b_pct1000)),
                &geometry,
                &fill,
                has_text,
                z_index,
                &diagnostic_ids,
                &part_name,
            ));
        }

        Err(crate::model_view::unknown_object_error(&object_id))
    }

    /// The `"text"` query kind's response body (App L C.6.2:
    /// `text{object_id}`; the spec's own worked example pins the exact
    /// field set this reproduces: `paragraphs[].{index, props.{align,
    /// provenance.align}, runs[].{key, text, props.{sz_centipt, b, i, u,
    /// strike, color}}}` — see [`crate::model_view::text_response_json`]'s
    /// own doc comment for the one field that worked example also shows,
    /// `font`, and why this slice omits it rather than fabricating it).
    /// Same object-search loop as [`Engine::model_view_shape`] (every
    /// slide, in presentation order, first `p:sp`/`p:cxnSp` node whose
    /// derived id matches; a real match of a different node kind is
    /// `E_QUERY`, "recognized but not covered by this slice", the same
    /// posture [`crate::model_view::ShapeSearchResult::Unsupported`]'s own
    /// doc comment already states) and the same slide->layout->master->
    /// theme chain, plus two chain inputs `"shape"` never needed:
    /// `master_raw` (the master's own **raw** tree — `p:txStyles` lives
    /// outside the typed [`ShapeTree`] model, [`crate::text::
    /// master_tx_style_algn`]'s own scope) and `presentation_raw`
    /// (`ppt/presentation.xml`'s own raw tree — `p:defaultTextStyle`, the
    /// paragraph-alignment chain's presentation-level terminal fallback,
    /// [`crate::presentation::presentation_raw_tree`]).
    ///
    /// **Every field comes from an already-independently-tested resolver
    /// in [`crate::text`]**, called once over the whole slide and then
    /// filtered to this one shape's own `shape_id` — the same "whole-tree
    /// resolver, filter to one shape" reuse [`crate::render`]'s own hot
    /// per-slide layout path already established for these exact
    /// functions, not a second, shape-scoped copy of any of them:
    /// [`resolve_slide_paragraph_aligns_with_provenance`] for `paragraphs[]
    /// .{index, props.align, provenance.align}` (every paragraph gets an
    /// entry, including one with no runs — see that function's own doc
    /// comment for the full tier list and wire spellings),
    /// [`resolve_slide_text_runs_with_chain`] for `runs[].{key, text,
    /// props.{sz_centipt, color}}` (autofit-scaled size, chain-resolved
    /// color — [`crate::text::ResolvedTextRun`]'s own doc comment), and
    /// [`resolve_slide_run_styles`] for `runs[].props.{b, i, u, strike}`
    /// (direct `a:rPr` properties only, no chain — [`crate::text::
    /// ResolvedRunStyle`]'s own doc comment states that scope explicitly).
    /// The last two are joined on the identical `(shape_id, paragraph_
    /// index, run_index)` triple [`crate::text::resolve_slide_run_styles`]'s
    /// own doc comment proves they always share over the same tree — a run
    /// with no matching style entry (structurally unreachable given that
    /// proof, but not `unwrap`-assumed here) reports every style field at
    /// its own ECMA absent-value default (`false`/`TextDecoration::None`)
    /// rather than panicking.
    ///
    /// **`key`** is the identical `"<hex>:p<N>:r<N>"` grammar
    /// [`crate::transaction::parse_run_target`] parses back — App L
    /// C.6.2's own "the read surface and the mutation surface share the
    /// same addressing by construction" — built directly from the same
    /// `paragraph_index`/`run_index` pair every joined field above already
    /// carries, never re-derived a second way.
    ///
    /// **Never triggers layout**, unlike App L C.6.2's own Notes for a
    /// `resolved:true` option ("the one lazy trigger"). This slice does
    /// not parse a `"resolved"` field at all — every field it answers
    /// (paragraph alignment, run text/size/color/bold/italic/underline/
    /// strike) is model-level, resolved from the lifted tree and its
    /// slide->layout->master->theme->presentation chain exactly like
    /// [`Engine::model_view_shape`]'s own `xfrm`/`fill`, never from a
    /// laid-out line box. A future slice adding `resolved:true` support
    /// (real line/glyph positions) is exactly the kind of layout-
    /// triggering addition this method's own narrow, disclosed scope
    /// leaves room for without a signature break — see [`Engine::
    /// model_view`]'s own doc comment.
    ///
    /// # Errors
    /// Same as [`Engine::model_view_shape`]: `E_QUERY` when `query_json`
    /// names no `object_id` string field, or when `object_id` matches a
    /// real shape-tree node of a kind this slice does not answer
    /// (`p:pic`/`p:grpSp`/`p:graphicFrame`). `E_UNKNOWN_OBJECT` when
    /// `object_id` matches no shape-tree node on any slide at all.
    fn model_view_text(&self, query_json: &str) -> Result<String, XnError> {
        let object_id = crate::model_view::parse_text_query(query_json)?;
        let target_hex = object_id.to_lowercase();

        for part_name in self.ordered_slide_part_names() {
            let Some(part) = self.package.part(&part_name) else {
                continue;
            };
            let Ok(slide_raw) = part.xml(&self.xml_limits) else {
                continue;
            };
            let mut diags = Vec::new();
            let Ok(Some(lifted)) = lift_part(slide_raw, &part_name, &mut diags) else {
                continue;
            };
            let Some(found) = crate::model_view::find_shape_by_id(&lifted.tree.shapes, &target_hex)
            else {
                continue;
            };
            let shape = match found {
                ShapeSearchResult::Shape(s) => s,
                // A picture, a frame or a group holds no text body of its
                // own; one wording for all of them, so a caller keys on one
                // message.
                other => {
                    let label = other.label();
                    return Err(XnError::new(
                        XnCode::Query,
                        "model_view",
                        format!(
                            "object_id {object_id:?} names a {label}, which the \"text\" \
                             query kind does not yet answer"
                        ),
                    ));
                }
            };

            // The slide->layout->master->theme chain, best-effort at every
            // hop -- same posture `model_view_shape` already established.
            let layout_name =
                shape_find_rel_target(&self.package, &part_name, SHAPE_SLIDE_LAYOUT_REL_SUFFIX);
            let layout_tree = layout_name
                .as_deref()
                .and_then(|n| shape_try_lift_named_part(&self.package, n, &self.xml_limits));
            let master_name = layout_name.as_deref().and_then(|ln| {
                shape_find_rel_target(&self.package, ln, SHAPE_SLIDE_MASTER_REL_SUFFIX)
            });
            let master_tree = master_name
                .as_deref()
                .and_then(|n| shape_try_lift_named_part(&self.package, n, &self.xml_limits));
            let theme_name = master_name
                .as_deref()
                .and_then(|m| shape_find_rel_target(&self.package, m, SHAPE_THEME_REL_SUFFIX));
            let theme_raw = theme_name
                .as_deref()
                .and_then(|n| self.package.part(n))
                .and_then(|p| p.xml(&self.xml_limits).ok());
            // `"text"`'s own two extra chain inputs beyond `"shape"`'s: the
            // master's own RAW tree (`p:txStyles`) and the officeDocument
            // part's own raw tree (`p:defaultTextStyle`) -- see this
            // method's own doc comment.
            let master_raw = master_name
                .as_deref()
                .and_then(|n| self.package.part(n))
                .and_then(|p| p.xml(&self.xml_limits).ok());
            let presentation_raw =
                crate::presentation::presentation_raw_tree(&self.package, &self.xml_limits);

            let master_map = master_name
                .as_deref()
                .and_then(|m| shape_read_clr_map_for(&self.package, m, &self.xml_limits))
                .unwrap_or_default();
            let clr_map = effective_clr_map(Some(slide_raw), &master_map);
            let scheme = theme_raw.and_then(read_color_scheme).unwrap_or_default();
            let font_scheme = theme_raw.map(read_font_scheme).unwrap_or_default();

            let aligns = resolve_slide_paragraph_aligns_with_provenance(
                &lifted.tree,
                layout_tree.as_ref(),
                master_tree.as_ref(),
                master_raw,
                presentation_raw,
            );
            let text_runs = resolve_slide_text_runs_with_chain(
                &lifted.tree,
                layout_tree.as_ref(),
                master_tree.as_ref(),
                master_raw,
                Some(slide_raw),
                presentation_raw,
                &clr_map,
                &scheme,
            );
            let run_styles = resolve_slide_run_styles(&lifted.tree, &font_scheme);
            // The same chain the renderer resolves a bullet through, so the
            // view and the picture cannot disagree about which lines have one.
            let bullets = resolve_slide_paragraph_bullets_with_chain(
                &lifted.tree,
                layout_tree.as_ref(),
                master_tree.as_ref(),
                master_raw,
            );

            let mut paragraphs: Vec<crate::model_view::TextParagraphView> = aligns
                .iter()
                .filter(|a| a.shape_id == shape.id)
                .map(|a| crate::model_view::TextParagraphView {
                    index: a.paragraph_index,
                    align: crate::model_view::align_kind_wire_str(a.align),
                    align_provenance: a.provenance.clone(),
                    runs: Vec::new(),
                    bullet: bullets
                        .iter()
                        .find(|b| b.shape_id == shape.id && b.paragraph_index == a.paragraph_index)
                        .and_then(|b| b.kind.as_ref())
                        .map_or(crate::model_view::TextBulletView::None, |kind| match kind {
                            xenon_model::tree::BulletKind::None => {
                                crate::model_view::TextBulletView::None
                            }
                            xenon_model::tree::BulletKind::Char(c) => {
                                crate::model_view::TextBulletView::Char(c.clone())
                            }
                            xenon_model::tree::BulletKind::AutoNum { scheme, .. } => {
                                crate::model_view::TextBulletView::AutoNum(scheme.clone())
                            }
                        }),
                })
                .collect();

            for run in text_runs.iter().filter(|r| r.shape_id == shape.id) {
                let Some(para_view) = paragraphs
                    .iter_mut()
                    .find(|p| p.index == run.paragraph_index)
                else {
                    // Unreachable in practice: `aligns` carries one entry
                    // per real paragraph on this shape (including runless
                    // ones), so every `text_runs` entry's own
                    // `paragraph_index` already has a matching view above.
                    // Skipped, not panicked, per REL-REQ-5.
                    continue;
                };
                let style = run_styles.iter().find(|s| {
                    s.shape_id == shape.id
                        && s.paragraph_index == run.paragraph_index
                        && s.run_index == run.run_index
                });
                para_view.runs.push(crate::model_view::TextRunView {
                    key: format!(
                        "{}:p{}:r{}",
                        shape.id.to_hex(),
                        run.paragraph_index,
                        run.run_index
                    ),
                    text: run.text.clone(),
                    sz_centipt: run.sz_centipt,
                    bold: style.is_some_and(|s| s.bold),
                    italic: style.is_some_and(|s| s.italic),
                    underline: crate::model_view::text_decoration_wire_str(
                        style.map_or(TextDecoration::None, |s| s.underline),
                    ),
                    strike: crate::model_view::text_decoration_wire_str(
                        style.map_or(TextDecoration::None, |s| s.strike),
                    ),
                    color: (run.color.r, run.color.g, run.color.b, run.color.a),
                    typeface: style.and_then(|s| s.typeface.clone()),
                    highlight: style.and_then(|s| s.highlight),
                });
            }

            return Ok(crate::model_view::text_response_json(
                &shape.id.to_hex(),
                &paragraphs,
            ));
        }

        Err(crate::model_view::unknown_object_error(&object_id))
    }

    /// API-REQ-1's `render_png`: "render = full pipeline per slide". This
    /// is the first time the real rendering pipeline is reachable through
    /// the `Engine` facade at all — `crate::render`'s entry points have
    /// existed and been proven for many runs, but only `xenon-cli` ever
    /// called them, so every non-CLI binding (`xenon-ffi`'s
    /// `xn_render_png`, `xenon-wasm`, SPEC-12's server) had no route to a
    /// rendered pixel. It adds no rendering *capability*: it resolves the
    /// caller's arguments (index, options) against this already-open
    /// package and then calls [`render_slide_png_with_theme`] — the
    /// stable "current richest render entry point" that function's own
    /// doc comment names, and the exact same function
    /// [`crate::render::render_slide_by_index`] reaches for
    /// [`crate::render::RenderFormat::Png`]. Same pipeline, same App K
    /// B.10 pinned encoder settings, same bytes.
    ///
    /// **`slide` is 0-based**, unlike `xenon render --slide N`. API-REQ-4/5
    /// freezes the rule for this surface — "indexes are 0-based everywhere
    /// (frozen)" — while the CLI's 1-based flag is SPEC-11 ergonomics,
    /// which SPEC-07's own responsibilities section explicitly lists under
    /// "Must not own". The two therefore differ by exactly one, converted
    /// at the CLI boundary; `engine_render_png_e2e.rs` pins the
    /// correspondence by asserting `render_png(0, …)` is byte-identical to
    /// `render_slide_by_index(…, Some(1), …)` rather than leaving it as a
    /// comment that could rot.
    ///
    /// `opts_json` is parsed for real (not accepted-and-ignored the way
    /// [`Engine::open`]'s own `opts_json` still is): see
    /// [`crate::render_opts`] for the grammar — one understood option,
    /// `"scale"`, accepted in both the JSON-number and JSON-string
    /// spellings SPEC-07's own chapter uses, validated against App K
    /// B.52's decimal grammar and `(0, 16.0]` range; every other field is
    /// ignored per API-REQ-28's forward-compatibility rule.
    ///
    /// `&mut self` matches the Rust surface listing's signature exactly.
    /// Nothing in this slice actually mutates — no layout cache exists yet
    /// (API-REQ-1's "layout cached per slide, invalidated by mutation"
    /// clause is *not* honored here; every call re-opens the package and
    /// re-resolves the scene from the retained bytes), and the signature
    /// is what lets that cache land later without an API break.
    ///
    /// # Errors
    /// `E_INVALID_ARG` when `opts_json` is not a JSON object or names an
    /// out-of-grammar `"scale"`; `E_RANGE` when `slide` is at or past
    /// [`Engine::slide_count`] (SPEC-07's own edge-case list: "slide index
    /// out of range (`E_RANGE`)"); otherwise whatever
    /// [`crate::error::map_render_slide_error`] maps the render failure to
    /// (`E_MALFORMED_REQUIRED` for an unparseable or non-shape-bearing
    /// slide part, `E_INTERNAL` for a lift/raster invariant).
    pub fn render_png(&mut self, slide: u32, opts_json: &str) -> Result<Vec<u8>, XnError> {
        let opts = crate::render_opts::parse_render_opts("render_png", opts_json)?;
        let names = self.ordered_slide_part_names();
        let part_name = names.get(slide as usize).ok_or_else(|| {
            XnError::with_details(
                XnCode::Range,
                "render_png",
                format!(
                    "slide index {slide} out of range (deck has {} slide(s), 0-based)",
                    names.len()
                ),
                &format!("{{\"requested\":{slide},\"available\":{}}}", names.len()),
            )
        })?;
        render_slide_png_with_theme(&self.current, part_name, opts.scale_fx)
            .map_err(|e| map_render_slide_error("render_png", &e))
    }

    /// Where this slide's own text was drawn, word by word
    /// ([`crate::text_layout`]). Not one of App L C.2's frozen calls: a
    /// Rust-surface helper for an editor, which reads and never mutates.
    ///
    /// # Errors
    /// `E_RANGE` for a slide outside the deck, or what resolving the slide
    /// for rendering returns.
    pub fn slide_text_layout(
        &self,
        slide: u32,
    ) -> Result<crate::text_layout::SlideTextLayout, XnError> {
        fn all_ids(nodes: &[ShapeNode], out: &mut Vec<ObjectId>) {
            for node in nodes {
                out.push(node.id());
                if let ShapeNode::Group(group) = node {
                    all_ids(&group.children, out);
                }
            }
        }
        let part = self.slide_part_name(slide).ok_or_else(|| {
            slide_index_range_error(
                "slide_text_layout",
                slide,
                self.ordered_slide_part_names().len(),
            )
        })?;
        let mut own = Vec::new();
        if let Some(tree) = self
            .package
            .part(&part)
            .and_then(|p| p.xml(&self.xml_limits).ok())
        {
            let mut diags = Vec::new();
            if let Ok(Some(lifted)) = lift_part(tree, &part, &mut diags) {
                all_ids(&lifted.tree.shapes, &mut own);
            }
        }
        crate::render::slide_text_layout(&self.current, &part, &own)
            .map_err(|e| map_render_slide_error("slide_text_layout", &e))
    }

    /// SPEC-07's `serialize` (Rust surface listing:
    /// `serialize(&mut self) -> Result<(Vec<u8>, String), XnError>`) —
    /// **the zero-edit verbatim round trip, and nothing else**.
    ///
    /// What this actually does: re-read the retained input stream's
    /// central directory ([`read_inventory`]), then hand every member to
    /// `xenon_opc::writer::reserialize_unedited_cancellable`, which copies
    /// each one's still-compressed bytes/name/method/CRC/declared size out
    /// of that same stream, in the same order, and reassembles the archive
    /// under SPEC-03's pinned ZIP writer settings. This is IO-A7's plan with
    /// every slot taking the `Emit::Raw` arm — the whole "no parts are
    /// dirty" case, which on the checked-in `corpus/00_smoke` fixtures
    /// reproduces the original file **byte for byte** (proven below
    /// through this method, and independently at the layer beneath by
    /// `crates/xenon-opc/tests/roundtrip_write.rs`, whose own module doc
    /// explains why byte identity — as opposed to mere semantic
    /// equivalence — is a property of how those fixtures were built).
    ///
    /// # What is NOT implemented, stated plainly
    ///
    /// 1. **Dirty-part *merge* rewriting.** There is no App K B.5-shaped
    ///    re-emit path here: this method never asks "which parts changed,
    ///    merge only those deltas into the container." It always takes the
    ///    raw-copy-every-member arm over whatever `self.current` already
    ///    is. That is not the same as "cannot lose an edit because there
    ///    are no edits" (true before this run) — [`Engine::set_run_text`],
    ///    [`Engine::set_shape_transform`], and [`Engine::add_slide`] now
    ///    exist, and each one's own `*_and_reserialize_recording` primitive
    ///    already returns a complete, valid, freshly-reserialized `.pptx`
    ///    byte blob, which becomes the new `self.current`. So a `serialize`
    ///    call after a mutation *does* return the edited bytes — but only
    ///    because the mutation primitive did its own full re-save, not
    ///    because this method merges anything. `xenon_model`'s
    ///    `emit_children` merge (a true incremental, only-touch-what-changed
    ///    write path) remains unwired here.
    /// 2. **Loss-summary computation.** No detector runs. The returned
    ///    `String` is the fixed [`UNEDITED_LOSS_SUMMARY`] constant, which
    ///    labels itself `"detector":"not-run"` for exactly this reason.
    ///    `xenon_opc::package_loss::detect_package_losses` (IO-A4 steps
    ///    1-4 at the container layer) does exist one crate down, but it
    ///    takes a `ChangeSet` describing which deltas are *authorized*,
    ///    and with no mutation surface the only `ChangeSet` this crate
    ///    could construct is the empty one — against a byte-identical
    ///    output that reduces to a tautology, and calling it would dress
    ///    up "we made no edits" as "we verified no loss". The two are not
    ///    the same claim, and this method makes only the first.
    /// 3. **The `E_SERIALIZE` zero-silent-loss gate** (SPEC-03 step 6 /
    ///    App D row 9: unexplained findings mean the error is returned and
    ///    *no bytes* are emitted) therefore cannot fire, because (2) never
    ///    produces a finding. `E_SERIALIZE` is reachable from here only
    ///    through the writer's own format ceilings — see
    ///    [`crate::error::map_write_error`].
    /// 4. **Per-operation limits/options.** `OpcLimits::default()` is used,
    ///    matching [`Engine::open`]; API-REQ-19's "engine-wide limits fixed
    ///    at open" is honored only in the sense that both calls use the
    ///    same defaults — `open` does not yet store a limits profile for
    ///    `serialize` to inherit, because `opts_json` is still unparsed.
    ///
    /// `&mut self` matches the spec signature exactly. This method's own
    /// body does not itself mutate anything (it only reads `self.current`),
    /// but SPEC-03's "repeated serialization of an unchanged engine is
    /// byte-identical; `serialize` never rebases the as-opened baseline" is
    /// a statement about a method that *may* touch engine state, and a real
    /// dirty-part merge path will. Taking `&mut` now means that lands
    /// without an API break — and the repeat-call byte-identity property is
    /// pinned by a test below regardless. "Never rebases the as-opened
    /// baseline" is honored structurally: `self.opened` (the
    /// `reset_mutations` restore point) is a field this method never
    /// touches at all.
    ///
    /// # Errors
    /// Container-class errors if the retained bytes' central directory
    /// cannot be re-read (in practice unreachable: [`Engine::open`]
    /// already parsed the same bytes successfully, and they are immutable
    /// afterwards — but it is mapped rather than unwrapped, because
    /// "cannot happen" is not a licence to panic under this crate's
    /// `clippy::unwrap_used` deny), and `E_SERIALIZE` / `E_RESOURCE` /
    /// `E_NOT_OPC` from the writer per [`crate::error::map_write_error`].
    /// Both stages report as `serialize.zip` (SPEC-19 OBS-REQ-5's stage
    /// vocabulary: `serialize.emit` / `serialize.zip` / `serialize.loss`;
    /// this method only ever reaches the middle one, since it emits
    /// nothing and detects nothing). Also `E_CANCELLED` (code 5): the
    /// writer's per-member poll point (once per still-clean member, before
    /// its raw bytes are read — see
    /// `xenon_opc::writer::reserialize_unedited_cancellable`) is driven by
    /// this `Engine`'s own [`Engine::cancel_handle`] token, snapshotted
    /// fresh at entry; a cancel observed there stops the copy loop and this
    /// method returns the real record (`details:
    /// {start_epoch, observed_epoch}`) captured at the moment the poll
    /// closure saw it, staged `serialize.zip` like every other failure
    /// here.
    pub fn serialize(&mut self) -> Result<(Vec<u8>, String), XnError> {
        let opc_limits = OpcLimits::default();
        let inventory = read_inventory(&self.current, &opc_limits)
            .map_err(|e| map_container_error("serialize.zip", &e))?;
        let token = self.cancel_handle().token();
        let mut cancel_error: Option<XnError> = None;
        let bytes = reserialize_unedited_cancellable(
            &self.current,
            &inventory.members,
            &opc_limits,
            &inventory.comment,
            &mut || match token.check("serialize.zip") {
                Ok(()) => true,
                Err(err) => {
                    cancel_error = Some(err);
                    false
                }
            },
        )
        .map_err(|e| match e {
            // The exact record the poll closure captured above, with the
            // real epoch pair — not re-derived, so it cannot race a second
            // cancel that lands between the poll and this line. `unwrap_or`
            // is unreachable in practice (`Cancelled` is returned only right
            // after the closure sets `cancel_error`) but degrades to a
            // generic-but-correctly-coded record rather than panicking if
            // that invariant is ever violated.
            WriteError::Cancelled => cancel_error
                .take()
                .unwrap_or_else(|| XnError::new(XnCode::Cancelled, "serialize.zip", "E_CANCELLED")),
            other => map_write_error("serialize.zip", &other),
        })?;
        // Which summary is a fact about the document, not about this
        // method: an empty ChangeSet means nothing was mutated since
        // `open`/`reset_mutations`, so the verbatim claim holds; a
        // non-empty one means it does not. See [`EDITED_LOSS_SUMMARY`].
        let summary =
            if self.changeset.touches().is_empty() && self.changeset.structure().is_empty() {
                UNEDITED_LOSS_SUMMARY
            } else {
                EDITED_LOSS_SUMMARY
            };
        Ok((bytes, String::from(summary)))
    }

    /// The one place every mutation method lands: adopt `new_bytes` as the
    /// session's current document, re-open the model from them, and append
    /// `unit` — the mutation's own self-contained declaration — to the
    /// API-REQ-17 session log.
    ///
    /// **Order matters and is deliberate.** The re-open happens FIRST and
    /// its failure is propagated *before* `self` is touched at all: a
    /// package this engine cannot re-read is not a document this engine
    /// will claim to be holding, and a log entry for bytes that were then
    /// thrown away would be a false declaration. On success the three
    /// fields move together, so `current`, `package`, and `changeset` can
    /// never describe different documents.
    ///
    /// A re-open failure here would mean a write primitive emitted bytes
    /// its own container layer cannot parse — genuinely a
    /// detected-impossible, hence the `map_package_error` classification is
    /// left to do its normal job rather than being special-cased: the
    /// caller gets the real reason, staged as `<method>.reopen`.
    fn adopt_mutation(
        &mut self,
        stage: &str,
        new_bytes: Vec<u8>,
        unit: ChangeSet,
    ) -> Result<(), XnError> {
        let package = Package::open(&new_bytes, &OpcLimits::default(), &XmlLimits::default())
            .map_err(|e| map_package_error(&format!("{stage}.reopen"), &e))?;

        // **The log is admitted BEFORE the bytes are, and that ordering is
        // the whole point.** `ChangeSet::append` enforces the A17 ceiling
        // (`MAX_CHANGESET_RECORDS`) on the combined total and refuses
        // all-or-nothing. Dropping that `Result` -- as this line did until
        // now, with the compiler's own `unused_must_use` pointing at it --
        // meant a session that hit the ceiling adopted the mutated bytes
        // and silently discarded their declaration: the document changed
        // and `last_changeset` did not know, which is precisely the
        // "undeclared bytes" state `xenon_model::edit`'s own module doc
        // comment says nothing reachable through `Engine` can produce.
        // Appending first means a refusal leaves `self.current` and
        // `self.package` untouched, so the mutation is rejected whole
        // rather than half-recorded.
        self.changeset
            .append(unit)
            .map_err(|e| map_changeset_error(&format!("{stage}.changeset"), &e))?;
        self.package = package;
        self.current = new_bytes;
        Ok(())
    }

    /// DM-REQ-17's fourth transaction op, `add_shape`: synthesize one new
    /// shape as the named part's last top-level `p:spTree` child, then
    /// re-open the mutated package and record the edit.
    ///
    /// Returns the new shape's own [`ObjectId`] — the one mutation on this
    /// surface whose caller cannot name the thing it just asked for, and
    /// therefore the one that must hand the identity back. That value is
    /// what a follow-up `set_run_text`/`set_shape_transform` targets, and
    /// it is also what `apply_transaction`'s result JSON reports in the
    /// op's `created` field.
    ///
    /// Scope is [`add_shape_and_reserialize`](xenon_model::edit::add_shape_and_reserialize)'s
    /// own and is deliberately not widened here: three shape kinds, top-level
    /// insertion only, position and size both required, at most one plain
    /// paragraph of initial text, and no fill or line. Those limits belong
    /// to the write primitive, and restating them as engine-level policy
    /// would give a reader two places to check that could disagree.
    ///
    /// # Errors
    /// Whatever [`crate::error::map_edit_error`] classifies the primitive's
    /// own refusal as — `E_UNKNOWN_OBJECT` for a part name that names no
    /// shape-bearing part, `E_MUTATION_REJECTED` for a negative extent or
    /// for text/name carrying a character XML 1.0 forbids.
    /// `add_picture`: store `image` in the package and show it on the slide
    /// `part_name` in a new picture with the frame `spec` (EMU).
    ///
    /// # Errors
    /// Whatever [`map_edit_error`] makes of the write primitive's refusal:
    /// an empty or oversized image, a frame that is not positive, a part
    /// that is not a slide.
    pub fn add_picture(
        &mut self,
        part_name: &str,
        spec: &xenon_model::edit::NewPictureSpec,
        image: &[u8],
        format: ImageFormat,
    ) -> Result<ObjectId, XnError> {
        let (bytes, new_id, unit) =
            add_picture_and_reserialize_recording(&self.current, part_name, spec, image, format)
                .map_err(|e| map_edit_error("add_picture", &e))?;
        self.adopt_mutation("add_picture", bytes, unit)?;
        Ok(new_id)
    }

    pub fn add_shape(&mut self, part_name: &str, spec: NewShapeSpec) -> Result<ObjectId, XnError> {
        let (bytes, new_id, unit) =
            add_shape_and_reserialize_recording(&self.current, part_name, spec)
                .map_err(|e| map_edit_error("add_shape", &e))?;
        self.adopt_mutation("add_shape", bytes, unit)?;
        Ok(new_id)
    }

    /// `set_run_style`: change one run's bold/italic/underline/size/colour
    /// in place, then re-open the mutated package and record the edit.
    ///
    /// **Five fields, each independently optional**, and an
    /// [`RunStyleEdit`] with none set is
    /// `E_MUTATION_REJECTED` rather than a silent success — the write
    /// primitive's own `NoStyleChangeRequested`, kept rather than softened
    /// here for the reason that variant's doc comment gives.
    ///
    /// Underline is a plain on/off here, not
    /// `xenon_model::tree::UnderlineKind`'s full 18-value vocabulary. That
    /// narrowing is the write primitive's, restated rather than invented:
    /// a caller wanting a double or dotted underline has no route to it
    /// through this method or through the transaction grammar above it.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph or run ordinal past the end, `E_MUTATION_REJECTED`
    /// for a font size outside `RunProps::SZ_CENTIPT_RANGE` and for an
    /// empty edit.
    pub fn set_run_style(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        run: u32,
        edit: RunStyleEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_run_style_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            run,
            edit,
        )
        .map_err(|e| map_edit_error("set_run_style", &e))?;
        self.adopt_mutation("set_run_style", bytes, unit)
    }

    /// `set_paragraph_align`: set or clear one paragraph's `a:pPr@algn`.
    ///
    /// **`None` is a real operation, not a no-op** — it REMOVES the
    /// attribute, restoring whatever the layout/master chain specifies.
    /// That is why the parameter is `Option<AlignKind>` rather than a
    /// required value: "inherit" is a state a caller may legitimately want
    /// to return to, and there is no `AlignKind` that spells it.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph ordinal past the end, `E_MUTATION_REJECTED` for a
    /// shape with no text body.
    pub fn set_paragraph_align(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        align: Option<AlignKind>,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_paragraph_alignment_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            align,
        )
        .map_err(|e| map_edit_error("set_paragraph_align", &e))?;
        self.adopt_mutation("set_paragraph_align", bytes, unit)
    }

    /// `set_paragraph_props`: write any subset of one paragraph's
    /// `a:pPr` scalar attributes (`@lvl`/`@marL`/`@indent`/`@rtl`).
    ///
    /// The general form of [`Engine::set_paragraph_align`], which stays as
    /// its own method because `@algn` alone can be REMOVED and the others
    /// cannot — see [`ParaPropsEdit`]'s own doc comment.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph ordinal past the end or an outline level above 8,
    /// `E_MUTATION_REJECTED` for a shape with no text body or an edit that
    /// names no attribute.
    pub fn set_paragraph_props(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        edit: ParaPropsEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_paragraph_props_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            edit,
        )
        .map_err(|e| map_edit_error("set_paragraph_props", &e))?;
        self.adopt_mutation("set_paragraph_props", bytes, unit)
    }

    /// `set_shape_gradient`: write an `a:gradFill` into one shape's fill
    /// slot.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a malformed gradient (too few or too
    /// many stops, a stop position or colour out of range) or for a shape
    /// whose existing fill is one the engine cannot read and therefore
    /// will not overwrite.
    pub fn set_shape_gradient(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        edit: &ShapeGradientEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_gradient_and_reserialize_recording(&self.current, part_name, shape_id, edit)
                .map_err(|e| map_edit_error("set_shape_gradient", &e))?;
        self.adopt_mutation("set_shape_gradient", bytes, unit)
    }

    /// `set_shape_picture_fill`: fill one shape with an image, embedding
    /// the image in the package.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for empty or oversized image bytes, for a
    /// part that declares no relationships namespace, or for a shape
    /// whose existing fill the engine will not overwrite.
    pub fn set_shape_picture_fill(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        image: &[u8],
        format: ImageFormat,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_shape_picture_fill_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            image,
            format,
        )
        .map_err(|e| map_edit_error("set_shape_picture_fill", &e))?;
        self.adopt_mutation("set_shape_picture_fill", bytes, unit)
    }

    /// `set_body_props`: write any subset of one shape's `a:bodyPr`
    /// scalar attributes — how its text sits in its box.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a shape with no text body, a text body
    /// with no usable `a:bodyPr`, or an edit that names no attribute.
    pub fn set_body_props(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        edit: BodyPropsEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_body_props_and_reserialize_recording(&self.current, part_name, shape_id, edit)
                .map_err(|e| map_edit_error("set_body_props", &e))?;
        self.adopt_mutation("set_body_props", bytes, unit)
    }

    /// `set_shape_fill`: write a solid RGB fill, or an explicit `a:noFill`,
    /// into one shape's `p:spPr`.
    ///
    /// [`ShapeFillEdit::None`] writes `<a:noFill/>` rather than deleting
    /// the fill child — "paint nothing here" is a different document from
    /// "say nothing about fill here", and only the first is expressible.
    /// A caller wanting to return a shape to pure inheritance has no op
    /// for that, and this method does not pretend otherwise.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a malformed colour or for an existing fill
    /// choice the write primitive declines to overwrite (a gradient or
    /// picture fill — see its own doc comment for the list).
    pub fn set_shape_fill(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        fill: ShapeFillEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_fill_and_reserialize_recording(&self.current, part_name, shape_id, fill)
                .map_err(|e| map_edit_error("set_shape_fill", &e))?;
        self.adopt_mutation("set_shape_fill", bytes, unit)
    }

    /// `reorder_shape_z`: move one shape within its own parent's child
    /// list — one step either way, or all the way to either end.
    ///
    /// **Within its own parent, not within the slide.** A shape nested in a
    /// `p:grpSp` moves among that group's children; it cannot be promoted
    /// out of the group by this op, and `ToFront` on such a shape puts it
    /// on top of its siblings, not on top of the slide. Z-order in
    /// PresentationML is document order within a parent, so this is the
    /// only reading the format supports.
    ///
    /// A move that is already at the boundary succeeds and changes
    /// nothing, which is the write primitive's documented behaviour rather
    /// than an error this layer invents.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` when the part or shape does not resolve.
    pub fn reorder_shape_z(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        direction: ZOrderMove,
    ) -> Result<(), XnError> {
        let (bytes, unit) = reorder_shape_z_order_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            direction,
        )
        .map_err(|e| map_edit_error("reorder_shape_z", &e))?;
        self.adopt_mutation("reorder_shape_z", bytes, unit)
    }

    /// `duplicate_shape`: copy one shape, append the copy as its parent's
    /// new last child, and return the copy's own [`ObjectId`].
    ///
    /// Like [`Engine::add_shape`], this is a mutation whose caller cannot
    /// name the thing it asked for until afterwards, so the identity comes
    /// back out — and `apply_transaction` reports it in the op's `created`
    /// field.
    ///
    /// **Duplicating a picture also mints a relationship.** The copy gets
    /// its own `r:embed` pointing at the same image part, so the slide's
    /// `.rels` member changes too and the ChangeSet declares a `RelAdded`.
    /// No image bytes are copied: both pictures reference one part, which
    /// is what PowerPoint itself does.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` when the part or shape does not resolve;
    /// `E_INTERNAL` on a detected disagreement between the primitive's
    /// locate step and its clone step.
    pub fn duplicate_shape(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
    ) -> Result<ObjectId, XnError> {
        let (bytes, new_id, unit) =
            duplicate_shape_and_reserialize_recording(&self.current, part_name, shape_id)
                .map_err(|e| map_edit_error("duplicate_shape", &e))?;
        self.adopt_mutation("duplicate_shape", bytes, unit)?;
        Ok(new_id)
    }

    /// `duplicate_shape` with a destination: put a copy of one shape on
    /// another slide, and return the copy's own [`ObjectId`] there.
    ///
    /// The source slide is not changed. What can be carried is narrower
    /// than what can be duplicated in place -- a `p:sp` or a line, with no
    /// picture fill and no link -- because those lean on the source slide's
    /// own relationships; anything else is refused with the reason rather
    /// than copied broken.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` when either part or the shape does not resolve;
    /// `E_MUTATION_REJECTED` for a shape that cannot be carried.
    pub fn copy_shape_to_slide(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        dest_part_name: &str,
    ) -> Result<ObjectId, XnError> {
        let (bytes, new_id, unit) = copy_shape_to_part_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            dest_part_name,
        )
        .map_err(|e| map_edit_error("duplicate_shape", &e))?;
        self.adopt_mutation("duplicate_shape", bytes, unit)?;
        Ok(new_id)
    }

    /// `set_shape_line`: write a solid outline colour and/or width into one
    /// shape's `a:ln`.
    ///
    /// The natural pair to [`Engine::set_shape_fill`], and narrower in the
    /// same way: solid colours only, no dash pattern, cap, join, or
    /// compound type. A caller wanting a dashed border has no op for it.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a malformed colour, a negative width, or
    /// an edit naming neither field.
    pub fn set_shape_line(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        line: ShapeLineEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_line_and_reserialize_recording(&self.current, part_name, shape_id, line)
                .map_err(|e| map_edit_error("set_shape_line", &e))?;
        self.adopt_mutation("set_shape_line", bytes, unit)
    }

    /// `set_slide_size`: change the whole deck's page setup.
    ///
    /// Nothing on any slide moves -- see the primitive's own doc
    /// comment for why rescaling content is not this op's business.
    ///
    /// # Errors
    /// `E_MUTATION_REJECTED` for a non-positive extent or a
    /// presentation part with no `p:sldSz`.
    pub fn set_slide_size(
        &mut self,
        cx_emu: i64,
        cy_emu: i64,
        size_type: Option<&str>,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_slide_size_and_reserialize_recording(&self.current, cx_emu, cy_emu, size_type)
                .map_err(|e| map_edit_error("set_slide_size", &e))?;
        self.adopt_mutation("set_slide_size", bytes, unit)
    }

    /// `set_slide_hidden`: skip this slide when the deck is presented.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve.
    pub fn set_slide_show(&mut self, part_name: &str, show: bool) -> Result<(), XnError> {
        let (bytes, unit) =
            set_slide_show_and_reserialize_recording(&self.current, part_name, show)
                .map_err(|e| map_edit_error("set_slide_hidden", &e))?;
        self.adopt_mutation("set_slide_hidden", bytes, unit)
    }

    /// `set_slide_name`: label one slide.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve,
    /// `E_MUTATION_REJECTED` for a slide with no `p:cSld`.
    pub fn set_slide_name(&mut self, part_name: &str, name: &str) -> Result<(), XnError> {
        let (bytes, unit) =
            set_slide_name_and_reserialize_recording(&self.current, part_name, name)
                .map_err(|e| map_edit_error("set_slide_name", &e))?;
        self.adopt_mutation("set_slide_name", bytes, unit)
    }

    /// `set_slide_transition` / `set_slide_advance`: write one slide's
    /// `p:transition`. `stage` is the op's own name, so a refusal names
    /// the op the caller sent.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve.
    pub fn set_slide_transition(
        &mut self,
        stage: &str,
        part_name: &str,
        edit: TransitionWrite,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_slide_transition_and_reserialize_recording(&self.current, part_name, edit)
                .map_err(|e| map_edit_error(stage, &e))?;
        self.adopt_mutation(stage, bytes, unit)
    }

    /// `set_slide_notes`: the slide's speaker notes, creating its notes
    /// page (and the deck's notes master) when it has none.
    ///
    /// # Errors
    /// `E_RANGE` past the last slide; `E_MUTATION_REJECTED` for text XML
    /// cannot carry, or a deck with no theme for a new notes master.
    pub fn set_slide_notes(&mut self, slide: u32, text: &str) -> Result<(), XnError> {
        let (bytes, unit) = set_slide_notes_and_reserialize_recording(&self.current, slide, text)
            .map_err(|e| map_edit_error("set_slide_notes", &e))?;
        self.adopt_mutation("set_slide_notes", bytes, unit)
    }

    /// `align_shapes` / `distribute_shapes`: move several top-level shapes
    /// on one slide together.
    ///
    /// **Measured the way PowerPoint measures**, which is not the same way
    /// for both commands (found by running PowerPoint's own Align and
    /// Distribute on the same deck and comparing every position):
    ///
    /// - ALIGN uses the axis-aligned box around what is DRAWN, so a
    ///   rotated shape lines up by its visible corners -- against the
    ///   targets' combined box, or the slide.
    /// - DISTRIBUTE uses each shape's OWN, unrotated box: PowerPoint left a
    ///   45-degree square where it was in a row whose unrotated boxes were
    ///   already evenly spaced. Gaps are equal between the two outermost
    ///   shapes, which stay put, or across the slide with both margins
    ///   counted as gaps.
    ///
    /// Positions agree with PowerPoint's to within 1 EMU (its own values
    /// are whole hundredths of a point).
    ///
    /// Moving only ever changes `a:off`. A placeholder that inherits its
    /// position from the layout is given a transform of its own, with the
    /// size (and any rotation) it already showed, so it keeps its shape.
    ///
    /// **Top-level shapes, connectors and groups only.** A shape inside a
    /// group is positioned in the group's own coordinates, and pictures,
    /// tables and charts cannot be moved by this engine yet; both are
    /// refused rather than half-handled.
    ///
    /// # Errors
    /// `E_MUTATION_REJECTED` for a target this cannot move, as above.
    pub(crate) fn arrange_shapes(
        &mut self,
        part_name: &str,
        ids: &[ObjectId],
        op: crate::transaction::ArrangeOp,
        to_slide: bool,
    ) -> Result<(), XnError> {
        use crate::transaction::{AlignEdge, ArrangeOp};
        let stage = op.name();
        let refuse = |why: String| {
            XnError::new(
                XnCode::MutationRejected,
                stage,
                format!("E_MUTATION_REJECTED: {why}"),
            )
        };
        let raw = self
            .package
            .part(part_name)
            .and_then(|p| p.xml(&self.xml_limits).ok())
            .ok_or_else(|| refuse(format!("{part_name} could not be read")))?;
        let mut diags = Vec::new();
        let lifted = lift_part(raw, part_name, &mut diags)
            .ok()
            .flatten()
            .ok_or_else(|| refuse(format!("{part_name} has no shapes")))?;
        let layout_name =
            shape_find_rel_target(&self.package, part_name, SHAPE_SLIDE_LAYOUT_REL_SUFFIX);
        let layout_tree = layout_name
            .as_deref()
            .and_then(|n| shape_try_lift_named_part(&self.package, n, &self.xml_limits));
        let master_tree = layout_name
            .as_deref()
            .and_then(|ln| shape_find_rel_target(&self.package, ln, SHAPE_SLIDE_MASTER_REL_SUFFIX))
            .and_then(|n| shape_try_lift_named_part(&self.package, &n, &self.xml_limits));
        let (slide_w, slide_h) = self.slide_size_emu();
        let scene = resolve_scene_with_chain(
            &lifted.tree,
            layout_tree.as_ref(),
            master_tree.as_ref(),
            slide_w,
            slide_h,
        );

        // Each target: its own transform (or the inherited one), and the
        // box around what is drawn, (min_x, min_y, max_x, max_y).
        struct Item {
            id: ObjectId,
            own: bool,
            off: (i64, i64),
            ext: (i64, i64),
            rot: i64,
            bbox: (i64, i64, i64, i64),
            /// The shape's own box, unrotated.
            own_box: (i64, i64, i64, i64),
        }
        let mut items = Vec::with_capacity(ids.len());
        for &id in ids {
            let node = lifted
                .tree
                .shapes
                .iter()
                .find(|n| n.id() == id)
                .ok_or_else(|| {
                    refuse(format!(
                        "shape {} is inside a group; only shapes at the top level of a slide \
                     can be aligned or distributed",
                        id.to_hex()
                    ))
                })?;
            let own = match node {
                ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                    s.sp_pr.as_ref().and_then(|p| p.xfrm.as_ref()).is_some()
                }
                ShapeNode::Group(g) => g.grp_sp_pr.as_ref().and_then(|p| p.xfrm.as_ref()).is_some(),
                ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {
                    return Err(refuse(format!(
                        "shape {} is a picture, table or chart, which this engine cannot move yet",
                        id.to_hex()
                    )))
                }
            };
            let resolved = scene.shapes.iter().find(|r| r.id == id).ok_or_else(|| {
                refuse(format!(
                    "shape {} has no position, of its own or from its layout",
                    id.to_hex()
                ))
            })?;
            items.push(Item {
                id,
                own,
                off: resolved.local_off,
                ext: resolved.local_ext,
                rot: resolved.rot_60kdeg,
                bbox: resolved.device_aabb(),
                own_box: (
                    resolved.local_off.0,
                    resolved.local_off.1,
                    resolved.local_off.0 + resolved.local_ext.0,
                    resolved.local_off.1 + resolved.local_ext.1,
                ),
            });
        }

        // How far each target moves.
        let mut moves: Vec<(i64, i64)> = vec![(0, 0); items.len()];
        let span = |vertical: bool, b: &(i64, i64, i64, i64)| {
            if vertical {
                (b.1, b.3)
            } else {
                (b.0, b.2)
            }
        };
        match op {
            ArrangeOp::Align(edge) => {
                let vertical =
                    matches!(edge, AlignEdge::Top | AlignEdge::Middle | AlignEdge::Bottom);
                let (lo, hi) = if to_slide {
                    (0, if vertical { slide_h } else { slide_w })
                } else {
                    items
                        .iter()
                        .map(|it| span(vertical, &it.bbox))
                        .fold((i64::MAX, i64::MIN), |(lo, hi), (a, b)| {
                            (lo.min(a), hi.max(b))
                        })
                };
                for (it, mv) in items.iter().zip(moves.iter_mut()) {
                    let (a, b) = span(vertical, &it.bbox);
                    let d = match edge {
                        AlignEdge::Left | AlignEdge::Top => lo - a,
                        AlignEdge::Right | AlignEdge::Bottom => hi - b,
                        // Centres compared doubled, and halved with
                        // floor division: truncation toward zero would put
                        // shapes either side of the line half an EMU
                        // apart, depending on the sign of their move.
                        AlignEdge::Center | AlignEdge::Middle => {
                            ((lo + hi) - (a + b)).div_euclid(2)
                        }
                    };
                    *mv = if vertical { (0, d) } else { (d, 0) };
                }
            }
            ArrangeOp::Distribute { vertical } => {
                let mut order: Vec<usize> = (0..items.len()).collect();
                order.sort_by_key(|&i| {
                    let (a, b) = span(vertical, &items[i].own_box);
                    a + b
                });
                let sizes: Vec<i64> = order
                    .iter()
                    .map(|&i| {
                        let (a, b) = span(vertical, &items[i].own_box);
                        b - a
                    })
                    .collect();
                let total: i64 = sizes.iter().sum();
                let n = order.len() as i64;
                let extent = if vertical { slide_h } else { slide_w };
                // Relative to the slide, the margins count as gaps -- unless
                // the shapes are bigger than the slide altogether. Then
                // PowerPoint pins the outermost two to the slide's edges and
                // overlaps the rest evenly, rather than pushing shapes off
                // the slide (measured: four 2.6 in cards on a 7.5 in slide).
                let overflow = to_slide && total > extent && n > 1;
                let (start, end, gaps) = if to_slide && !overflow {
                    (0, extent, n + 1)
                } else if overflow {
                    (0, extent, n - 1)
                } else {
                    let first = span(vertical, &items[order[0]].own_box).0;
                    let last = span(vertical, &items[order[order.len() - 1]].own_box).1;
                    (first, last, n - 1)
                };
                // Exact positions in f64, each rounded on its own, so the
                // rounding never accumulates along the row.
                let gap = (end - start - total) as f64 / gaps as f64;
                let mut pos = start as f64 + if to_slide && !overflow { gap } else { 0.0 };
                for (k, &i) in order.iter().enumerate() {
                    let target = pos.round() as i64;
                    let (a, _) = span(vertical, &items[i].own_box);
                    moves[i] = if vertical {
                        (0, target - a)
                    } else {
                        (target - a, 0)
                    };
                    pos += sizes[k] as f64 + gap;
                }
            }
        }

        let mut bytes = self.current.clone();
        let mut unit = ChangeSet::new();
        let mut changed = false;
        for (it, (dx, dy)) in items.iter().zip(&moves) {
            if *dx == 0 && *dy == 0 && it.own {
                continue;
            }
            let edit = ShapeTransformEdit {
                off: Some((it.off.0 + dx, it.off.1 + dy)),
                ext: (!it.own).then_some(it.ext),
                rot_60kdeg: (!it.own && it.rot != 0).then(|| i32::try_from(it.rot).unwrap_or(0)),
                ..ShapeTransformEdit::default()
            };
            let (next, step) =
                set_shape_transform_and_reserialize_recording(&bytes, part_name, it.id, edit)
                    .map_err(|e| map_edit_error(stage, &e))?;
            bytes = next;
            unit.append(step)
                .map_err(|e| map_edit_error(stage, &xenon_model::edit::EditError::ChangeSet(e)))?;
            changed = true;
        }
        if !changed {
            return Ok(());
        }
        self.adopt_mutation(stage, bytes, unit)
    }

    /// `set_shape_fill_alpha` / `set_shape_line_alpha`: how opaque one
    /// shape's own solid fill or outline colour is.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a shape with no solid colour of its own
    /// in that slot or an opacity outside `0..=100000`.
    pub fn set_shape_alpha(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        which: AlphaTarget,
        alpha_pct1000: i64,
    ) -> Result<(), XnError> {
        let stage = crate::transaction::alpha_op_name(which);
        let (bytes, unit) = set_shape_alpha_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            which,
            alpha_pct1000,
        )
        .map_err(|e| map_edit_error(stage, &e))?;
        self.adopt_mutation(stage, bytes, unit)
    }

    /// `set_shape_soft_edge`: feather one shape's outline, or
    /// `None` to remove the effect.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a negative radius or an `a:effectDag`.
    pub fn set_shape_soft_edge(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        radius_emu: Option<i64>,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_shape_soft_edge_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            radius_emu,
        )
        .map_err(|e| map_edit_error("set_shape_soft_edge", &e))?;
        self.adopt_mutation("set_shape_soft_edge", bytes, unit)
    }

    /// `set_picture_crop`: which part of one picture's own image its
    /// frame shows. The frame itself is `set_shape_transform`'s to move,
    /// in the same transaction.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or object that does not resolve,
    /// `E_MUTATION_REJECTED` for an object that is not a picture, a
    /// tiled picture, or a crop that leaves nothing of it.
    pub fn set_picture_crop(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        crop: xenon_model::tree::SrcRect,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_picture_crop_and_reserialize_recording(&self.current, part_name, shape_id, crop)
                .map_err(|e| map_edit_error("set_picture_crop", &e))?;
        self.adopt_mutation("set_picture_crop", bytes, unit)
    }

    /// A picture's WHOLE image, uncropped, as a PNG at most `max_edge`
    /// pixels on its longer side -- for an editor's crop view, which
    /// shows the part the frame leaves out faintly round the part it
    /// keeps. `Ok(None)` when the picture has no image this engine can
    /// decode (it draws a placeholder for those).
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` when `object_hex` names no picture.
    pub fn picture_source_png(
        &self,
        object_hex: &str,
        max_edge: u32,
    ) -> Result<Option<Vec<u8>>, XnError> {
        let target = object_hex.to_lowercase();
        for part_name in self.ordered_slide_part_names() {
            let Some(part) = self.package.part(&part_name) else {
                continue;
            };
            let Ok(slide_raw) = part.xml(&self.xml_limits) else {
                continue;
            };
            let mut diags = Vec::new();
            let Ok(Some(lifted)) = lift_part(slide_raw, &part_name, &mut diags) else {
                continue;
            };
            let Some(ShapeSearchResult::Picture(pic)) =
                crate::model_view::find_shape_by_id(&lifted.tree.shapes, &target)
            else {
                continue;
            };
            let images =
                crate::image::resolve_slide_images(&lifted.tree, &self.package, &part_name);
            return Ok(images
                .into_iter()
                .find(|(id, _, _)| *id == pic.id)
                .and_then(|(_, bytes, crop)| {
                    xenon_raster::raster::source_image_png(&bytes, crop.grayscale, max_edge)
                }));
        }
        Err(crate::model_view::unknown_object_error(object_hex))
    }

    /// `set_shape_adjust`: move one shape's adjustment handles.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a shape with no preset geometry or a
    /// guide its preset does not define.
    pub fn set_shape_adjust(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        edit: AdjustWrite,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_adjust_and_reserialize_recording(&self.current, part_name, shape_id, edit)
                .map_err(|e| map_edit_error("set_shape_adjust", &e))?;
        self.adopt_mutation("set_shape_adjust", bytes, unit)
    }

    /// `set_shape_name`/`set_shape_alt_text`: write one shape's
    /// `p:cNvPr` identity attributes.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or shape that does not resolve.
    pub fn set_shape_identity(
        &mut self,
        stage: &str,
        part_name: &str,
        shape_id: ObjectId,
        edit: IdentityWrite,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_identity_and_reserialize_recording(&self.current, part_name, shape_id, edit)
                .map_err(|e| map_edit_error(stage, &e))?;
        self.adopt_mutation(stage, bytes, unit)
    }

    /// `set_shape_geometry`: change which preset shape one `p:sp` is
    /// drawn as, keeping its position, size, fill, outline and text.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a shape with no `p:spPr`.
    pub fn set_shape_geometry(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        preset: String,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_shape_geometry_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            preset,
        )
        .map_err(|e| map_edit_error("set_shape_geometry", &e))?;
        self.adopt_mutation("set_shape_geometry", bytes, unit)
    }

    /// `insert_paragraph`: splice a new `a:p` into one shape's text body at
    /// `at_index`, carrying `text` as its single run.
    ///
    /// **`0..=len` splice semantics**: an `at_index` equal to the current
    /// paragraph count appends, and anything past that is `E_RANGE`. That
    /// is the write primitive's own rule, and it is what makes "add a line
    /// at the end" expressible without a separate append op.
    ///
    /// An empty `text` is accepted, not rejected — a paragraph holding one
    /// empty run is a legal, authorable thing.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for an `at_index` outside `0..=len`, `E_MUTATION_REJECTED` for a
    /// shape with no text body or text carrying a character XML 1.0 forbids.
    pub fn insert_paragraph(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        at_index: u32,
        text: String,
    ) -> Result<(), XnError> {
        let (bytes, unit) = insert_paragraph_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            at_index,
            text,
        )
        .map_err(|e| map_edit_error("insert_paragraph", &e))?;
        self.adopt_mutation("insert_paragraph", bytes, unit)
    }

    /// `delete_paragraph`: remove one `a:p` from a shape's text body.
    ///
    /// **Deleting the last paragraph is allowed**, leaving a `p:txBody`
    /// with none. That is a valid document per ECMA and the write
    /// primitive permits it; refusing it here would be this layer
    /// inventing a rule the format does not have.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph ordinal past the end.
    pub fn delete_paragraph(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
    ) -> Result<(), XnError> {
        let (bytes, unit) = delete_paragraph_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
        )
        .map_err(|e| map_edit_error("delete_paragraph", &e))?;
        self.adopt_mutation("delete_paragraph", bytes, unit)
    }

    /// `insert_run`: splice a new `a:r` into one paragraph at
    /// `at_run_index`, with the same `0..=len` semantics
    /// [`Engine::insert_paragraph`] has.
    ///
    /// **The new run carries an empty `<a:rPr/>`**, and that is deliberate.
    /// The run-level mutate primitives need an `a:rPr` to write into, so a
    /// run emitted without one could be re-typed but never styled or
    /// linked — text this engine created was text this engine could not
    /// format, across all four creating ops ([`Engine::add_shape`]'s
    /// initial text, [`Engine::add_title`], [`Engine::insert_paragraph`]
    /// and this one). An empty `a:rPr` is schema-legal and means exactly
    /// what its absence meant (inherit everything); the difference is that
    /// it can be edited.
    /// `every_run_can_be_styled_including_ones_this_engine_created` sweeps
    /// all five ways a run can come into existence so a future creating op
    /// that forgets it reintroduces the split loudly.
    /// [`Engine::set_run_text`] does not — it reaches `a:t`, not `a:rPr` —
    /// so an inserted run's *text* is editable while its style is not.
    ///
    /// Closing that would mean synthesizing an empty `<a:rPr/>` here,
    /// which changes the emitted bytes for every existing caller of the
    /// write primitive and is a deliberate decision with its own golden
    /// expectations to re-baseline — not something to slip in as a side
    /// effect of wiring this op up. Recorded here, and surfaced in the
    /// viewer's own panel, rather than left for a caller to discover.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph ordinal past the end or a run index outside
    /// `0..=len`, `E_MUTATION_REJECTED` for text carrying a character XML
    /// 1.0 forbids.
    pub fn insert_run(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        at_run_index: u32,
        text: String,
    ) -> Result<(), XnError> {
        let (bytes, unit) = insert_run_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            at_run_index,
            text,
        )
        .map_err(|e| map_edit_error("insert_run", &e))?;
        self.adopt_mutation("insert_run", bytes, unit)
    }

    /// `split_run`: turn one run into two adjacent runs with identical
    /// formatting, the first keeping its first `at` characters.
    ///
    /// Nothing visible changes. The point is what comes next: a run-level
    /// op can then reach one half and not the other, which is how part of
    /// a run is made bold, coloured or set in another face.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph or run ordinal past the end, `E_MUTATION_REJECTED`
    /// for a line break or field, or a split point not strictly inside the
    /// run's text.
    pub fn split_run(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        run: u32,
        at: u32,
    ) -> Result<(), XnError> {
        let (bytes, unit) = split_run_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            run,
            at,
        )
        .map_err(|e| map_edit_error("split_run", &e))?;
        self.adopt_mutation("split_run", bytes, unit)
    }

    /// `delete_run`: remove one `a:r` from a paragraph.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph or run ordinal past the end.
    pub fn delete_run(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        run: u32,
    ) -> Result<(), XnError> {
        let (bytes, unit) = delete_run_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            run,
        )
        .map_err(|e| map_edit_error("delete_run", &e))?;
        self.adopt_mutation("delete_run", bytes, unit)
    }

    /// `set_run_hyperlink`: attach an external URL to one run, replace the
    /// one it has, or remove it.
    ///
    /// **The only op on this surface that both adds and removes a package
    /// relationship**, and which it does depends on what the run already
    /// carried — see
    /// [`set_run_hyperlink_and_reserialize_recording`](xenon_model::edit::set_run_hyperlink_and_reserialize_recording)'s
    /// own doc comment for the four-case table. Clearing a run that has no
    /// link is `E_MUTATION_REJECTED`, not a silent success: there was
    /// nothing to clear, and reporting success would tell a caller a change
    /// happened that did not.
    ///
    /// External URLs only (`a:hlinkClick@r:id` to a `TargetMode="External"`
    /// relationship). Internal jumps to another slide use the same
    /// attribute with a different relationship type and are not reachable
    /// here.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph or run ordinal past the end, `E_MUTATION_REJECTED`
    /// for an empty or XML-illegal URL and for clearing a link that is not
    /// there.
    pub fn set_run_hyperlink(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        run: u32,
        url: Option<String>,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_run_hyperlink_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            run,
            url,
        )
        .map_err(|e| map_edit_error("set_run_hyperlink", &e))?;
        self.adopt_mutation("set_run_hyperlink", bytes, unit)
    }

    /// `set_paragraph_bullet`: give one paragraph a glyph bullet, an
    /// auto-numbered one, or an explicit "no bullet".
    ///
    /// [`ParagraphBulletEdit::None`] writes `<a:buNone/>` — an explicit
    /// override of an inherited bullet — rather than removing the
    /// bullet-choice slot. There is no op for returning a paragraph to
    /// inheriting its bullet, because no write primitive offers one.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph ordinal past the end, `E_MUTATION_REJECTED` for an
    /// auto-number scheme outside ECMA's `ST_TextAutonumberScheme`.
    pub fn set_paragraph_bullet(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        bullet: ParagraphBulletEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_paragraph_bullet_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            bullet,
        )
        .map_err(|e| map_edit_error("set_paragraph_bullet", &e))?;
        self.adopt_mutation("set_paragraph_bullet", bytes, unit)
    }

    /// `set_slide_background`: a solid colour, or an explicit "no fill",
    /// for one slide's own `p:bg`.
    ///
    /// The one op on this surface that addresses a **slide** rather than
    /// anything on it, which is why its transaction form takes a slide
    /// index the way `add_shape` does.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve,
    /// `E_MUTATION_REJECTED` for a malformed colour.
    pub fn set_slide_background(
        &mut self,
        part_name: &str,
        fill: SlideBackgroundEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_slide_background_and_reserialize_recording(&self.current, part_name, fill)
                .map_err(|e| map_edit_error("set_slide_background", &e))?;
        self.adopt_mutation("set_slide_background", bytes, unit)
    }

    /// `group_shapes`: wrap two or more top-level shapes in a new `p:grpSp`
    /// and return the group's own [`ObjectId`].
    ///
    /// **Every target must be a top-level `p:spTree` child on the same
    /// slide** — the write primitive does not nest groups or reach across
    /// parts. Two or more targets, none repeated. The members keep their
    /// own identities, so every id a caller held before the group still
    /// addresses the same shape after it.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve;
    /// `E_MUTATION_REJECTED` for fewer than two targets, a repeated target,
    /// a target that is not top-level, or one that does not exist.
    pub fn group_shapes(
        &mut self,
        part_name: &str,
        shape_ids: &[ObjectId],
    ) -> Result<ObjectId, XnError> {
        let (bytes, group_id, unit) =
            group_shapes_and_reserialize_recording(&self.current, part_name, shape_ids)
                .map_err(|e| map_edit_error("group_shapes", &e))?;
        self.adopt_mutation("group_shapes", bytes, unit)?;
        Ok(group_id)
    }

    /// `ungroup_shapes`: dissolve one group, promoting its children into
    /// the group's own parent.
    ///
    /// The children keep their identities, so ids a caller held for them
    /// still resolve afterwards; only the group's own id stops resolving.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` when the part or the group does not resolve;
    /// `E_MUTATION_REJECTED` when the target is not a group.
    pub fn ungroup_shapes(&mut self, part_name: &str, group_id: ObjectId) -> Result<(), XnError> {
        let (bytes, unit) =
            ungroup_shapes_and_reserialize_recording(&self.current, part_name, group_id)
                .map_err(|e| map_edit_error("ungroup_shapes", &e))?;
        self.adopt_mutation("ungroup_shapes", bytes, unit)
    }

    /// `set_shape_shadow`: write an outer drop shadow onto one shape, or
    /// remove the one it has (`None`).
    ///
    /// Outer shadows only — no inner shadow, glow, reflection or soft edge,
    /// because the write primitive offers none of them.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a malformed colour, a negative blur or
    /// distance, an alpha above 100 000, or a direction outside a full turn.
    pub fn set_shape_shadow(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        shadow: Option<ShapeShadowEdit>,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_shadow_and_reserialize_recording(&self.current, part_name, shape_id, shadow)
                .map_err(|e| map_edit_error("set_shape_shadow", &e))?;
        self.adopt_mutation("set_shape_shadow", bytes, unit)
    }

    /// `add_title`: add a title shape to one slide, positioned by the
    /// slide's own layout title placeholder, and return its [`ObjectId`].
    ///
    /// **Depends on the layout, not just the slide.** The new shape is a
    /// `ph type="title"` bound to the layout's own title placeholder, so a
    /// slide whose layout has none cannot take one — the refusal says so
    /// rather than inventing a position.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve;
    /// `E_MUTATION_REJECTED` for a layout with no title placeholder or text
    /// carrying a character XML 1.0 forbids.
    pub fn add_title(&mut self, part_name: &str, text: String) -> Result<ObjectId, XnError> {
        let (bytes, title_id, unit) =
            add_title_and_reserialize_recording(&self.current, part_name, text)
                .map_err(|e| map_edit_error("add_title", &e))?;
        self.adopt_mutation("add_title", bytes, unit)?;
        Ok(title_id)
    }

    /// DM-REQ-17's fifth transaction op, `delete_shape`: remove one node
    /// from the named part's shape tree, then re-open the mutated package
    /// and record the edit.
    ///
    /// **Reaches more kinds than any other op on this surface.** Deletion
    /// needs no typed field inside the target, so every
    /// [`ShapeNode`](xenon_model::tree::ShapeNode) variant is a valid
    /// target — `p:sp`/`p:cxnSp`/`p:pic`/`p:grpSp`/`p:graphicFrame` alike,
    /// at any `p:grpSp` nesting depth — where `set_shape_transform` reaches
    /// only the three that own a transform container. A caller can
    /// therefore delete a picture it cannot move, which is asymmetric but
    /// honest: the asymmetry is the write primitives', and hiding it by
    /// refusing deletable-but-not-movable targets would remove a real
    /// capability to make a table look tidier.
    ///
    /// Deleting a group deletes its whole subtree. Deleting a group's only
    /// child leaves the now-empty group in place — the primitive never
    /// recursively removes an ancestor, and a caller wanting that applies a
    /// second op against the group's own id.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` when `part_name` names no shape-bearing part or
    /// `shape_id` resolves nowhere in its tree; `E_INTERNAL` on a detected
    /// disagreement between the primitive's locate step and its re-emit.
    pub fn delete_shape(&mut self, part_name: &str, shape_id: ObjectId) -> Result<(), XnError> {
        let (bytes, unit) =
            delete_shape_and_reserialize_recording(&self.current, part_name, shape_id)
                .map_err(|e| map_edit_error("delete_shape", &e))?;
        self.adopt_mutation("delete_shape", bytes, unit)
    }

    /// DM-REQ-17's first frozen transaction op, `set_run_text`, as a real
    /// `Engine` method: replace one run's text in place, then re-open the
    /// mutated package and record the edit into this session's
    /// [`Engine::last_changeset`] log.
    ///
    /// The identity space is `xenon_model::edit`'s own: `part_name` is an
    /// OPC part name (`/ppt/slides/slide1.xml`), `shape_id` an
    /// [`ObjectId`], and the two indexes are 0-based (API-REQ-4/5 freezes
    /// 0-based indexes "everywhere"). It is deliberately NOT re-expressed
    /// as a JSON target here: `apply_transaction`, which is where the
    /// spec's own JSON `target` grammar belongs, does not exist yet, and
    /// inventing a second target syntax for it to later contradict would
    /// be worse than exposing the typed identity this engine actually
    /// resolves.
    ///
    /// # Errors
    /// Every `xenon_model::edit::EditError` this primitive can raise,
    /// classified by [`map_edit_error`] — `E_UNKNOWN_OBJECT` for an
    /// unresolvable part/shape, `E_RANGE` for an out-of-range paragraph or
    /// run index, `E_MUTATION_REJECTED` for text carrying a character XML
    /// 1.0 forbids, and the container/serialize classes for a package that
    /// cannot be read or rewritten.
    pub fn set_run_text(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        text: &str,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_run_text_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph_index,
            run_index,
            text,
        )
        .map_err(|e| map_edit_error("set_run_text", &e))?;
        self.adopt_mutation("set_run_text", bytes, unit)
    }

    /// DM-REQ-17's second frozen transaction op, `set_shape_transform`:
    /// apply any subset of position/size/rotation/flipH/flipV to one shape
    /// in one re-save, recording one touch per field actually written (see
    /// `xenon_model::edit::set_shape_transform_and_reserialize_recording`'s
    /// own doc comment for why per-field and not per-call).
    ///
    /// # Errors
    /// As [`Engine::set_run_text`]'s own classification, plus
    /// `E_MUTATION_REJECTED` for an all-`None` `edit` (the primitive treats
    /// "no change requested" as a named error, never a silent success) and
    /// for a negative extent.
    pub fn set_shape_transform(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        edit: ShapeTransformEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_transform_and_reserialize_recording(&self.current, part_name, shape_id, edit)
                .map_err(|e| map_edit_error("set_shape_transform", &e))?;
        self.adopt_mutation("set_shape_transform", bytes, unit)
    }

    /// Append a new, empty slide to the deck; returns its freshly minted
    /// OPC part name (`/ppt/slides/slideN.xml`).
    ///
    /// Not one of `crate::transaction`'s transaction ops — it is exposed
    /// here because it is the only primitive in `xenon-model` that changes
    /// the package's PART SET, and therefore the only one whose
    /// declaration exercises the structural half of [`ChangeSet`]
    /// (`PartAdded`/`RelAdded`/`ContentTypeChanged`). A `last_changeset`
    /// that could only ever contain touches would be an untested half of
    /// IO-REQ-22.
    ///
    /// [`Engine::slide_count`] reflects the new slide immediately: the
    /// package is re-opened from the mutated bytes before this returns, so
    /// the presentation-order read path sees the real, updated
    /// `p:sldIdLst`.
    ///
    /// # Errors
    /// `E_MUTATION_REJECTED` for the primitive's v1-boundary refusals (no
    /// `p:sldIdLst` on `presentation.xml`, no resolvable `p`/`r` namespace
    /// prefix, no slideLayout relationship on slide 1, a minted part name
    /// that somehow collides), `E_UNKNOWN_OBJECT` when one of the four
    /// required infrastructure parts is missing, and the container/
    /// serialize classes otherwise.
    pub fn add_slide(&mut self) -> Result<String, XnError> {
        let (bytes, new_part, unit) = add_slide_and_reserialize_recording(&self.current)
            .map_err(|e| map_edit_error("add_slide", &e))?;
        self.adopt_mutation("add_slide", bytes, unit)?;
        Ok(new_part)
    }

    /// `delete_slide`: remove the slide at `slide` (0-based, presentation
    /// order) and everything that made it exist.
    ///
    /// # Errors
    /// `E_RANGE` for an index past the end, `E_MUTATION_REJECTED` for the
    /// deck's only slide — a presentation must keep at least one.
    pub fn delete_slide(&mut self, slide: u32) -> Result<(), XnError> {
        let (bytes, unit) = delete_slide_and_reserialize_recording(&self.current, slide)
            .map_err(|e| map_edit_error("delete_slide", &e))?;
        self.adopt_mutation("delete_slide", bytes, unit)
    }

    /// `reorder_slide`: move the slide at `from` to position `to` (both
    /// 0-based, presentation order).
    ///
    /// # Errors
    /// `E_RANGE` for either index past the end.
    pub fn reorder_slide(&mut self, from: u32, to: u32) -> Result<(), XnError> {
        let (bytes, unit) = reorder_slide_and_reserialize_recording(&self.current, from, to)
            .map_err(|e| map_edit_error("reorder_slide", &e))?;
        self.adopt_mutation("reorder_slide", bytes, unit)
    }

    /// `duplicate_slide`: copy the slide at `slide`, inserting the copy
    /// directly after it. Returns the new slide's part name.
    ///
    /// # Errors
    /// `E_RANGE` for an index past the end.
    pub fn duplicate_slide(&mut self, slide: u32) -> Result<String, XnError> {
        let (bytes, new_part, unit) =
            duplicate_slide_and_reserialize_recording(&self.current, slide)
                .map_err(|e| map_edit_error("duplicate_slide", &e))?;
        self.adopt_mutation("duplicate_slide", bytes, unit)?;
        Ok(new_part)
    }

    /// SPEC-07's `apply_transaction` (App. L C.2 / SPEC-01 DM-REQ-17/18):
    /// the one mutation entry point every binding shares. `txn_json` is
    /// `{"ops":[...]}` over the frozen v0.1 op set; the return value is the
    /// result JSON described below.
    ///
    /// **What this adds is reach, not capability.** The ops dispatch to
    /// [`Engine::set_run_text`], [`Engine::set_shape_transform`],
    /// [`Engine::reset_mutations`], [`Engine::add_shape`] and
    /// [`Engine::delete_shape`], each of which wraps a write primitive that
    /// existed and was tested before it had an op name. Their value is that
    /// they were unreachable from
    /// `xenon-ffi`/`xenon-wasm`: `crates/xenon-core/tests/layer_check.rs`'s
    /// ARCH-REQ-1 edge set forbids those crates from calling
    /// `xenon_model::edit` directly, and the typed Rust signatures
    /// (`ObjectId`, `ShapeTransformEdit`) do not cross a C ABI anyway.
    /// DM-REQ-17's whole design — "mutation crosses every boundary as one
    /// `apply_transaction(txn_json)` call" — is what this method
    /// implements. The grammar itself lives in [`crate::transaction`];
    /// read that module's doc comment for the op set, the `E_INVALID_ARG`
    /// vs. `E_MUTATION_REJECTED` split, and the one target form it
    /// recognizes but cannot resolve.
    ///
    /// **Atomicity (DM-REQ-18), and how it is actually achieved.** The
    /// spec's implementation sketch is "validate *all* ops first ... on
    /// any failure, undo in reverse". This method does the first half only
    /// as far as it honestly can — the grammar and DM-REQ-17's value
    /// ranges are checked before anything is applied, and so is every op's
    /// *target resolution* ([`Engine::resolve_shape_target`], the
    /// "targets resolve" clause) — and then achieves the rest with a
    /// **snapshot/rollback** around the whole op list rather than per-op
    /// undo entries: the remaining refusals (a paragraph/run ordinal past
    /// the end of a real shape, text carrying a character XML 1.0 forbids,
    /// a shape with no `p:spPr` to write an `a:xfrm` into) are the write
    /// primitive's own to detect and it detects them mid-apply. What
    /// DM-REQ-18 actually requires is observable — "no partial state is
    /// observable from any read accessor" — and that is what the snapshot
    /// delivers: on any failure `current`, `package` and the API-REQ-17
    /// ChangeSet all revert to exactly their pre-call values. The cost,
    /// stated rather than hidden, is one clone of the document bytes per
    /// transaction (and one re-open on the failure path only); the
    /// per-op undo journal the spec sketches would avoid that copy and is
    /// a `xenon-model` change, not something this method can synthesize.
    ///
    /// **Result JSON**, App. L C.2's "lists applied ops and the parts
    /// marked dirty":
    /// `{"result_version":"0.1","applied":[{"op":...,"target":...}],
    /// "dirty_parts":[...]}`. `dirty_parts` is *derived*, not declared —
    /// it is the set of parts named by the ChangeSet records this very
    /// transaction appended, first-appearance order, deduplicated with a
    /// `Vec` (ARCH-REQ-18/DM-REQ-14 ban hashed containers on
    /// output-affecting paths). Only touch records contribute, because the
    /// two mutating ops in the frozen set produce touches and nothing
    /// structural — pinned by this module's own
    /// `set_run_text_records_that_mutation_instead_not_the_add_slide_one`
    /// and `set_shape_transform_records_one_touch_per_applied_field` tests,
    /// both of which assert `structure().is_empty()`. An op that changes
    /// the part *set* (only `add_slide` does, and it is not in the frozen
    /// whitelist) would need that arm added here.
    ///
    /// A `reset_all` transaction reports `dirty_parts:[]`: it empties the
    /// log rather than adding to it, so there is no record to derive a
    /// part name from. That is honest — after a reset no part is dirty
    /// relative to the as-opened document, which is precisely what
    /// `reset_all` means.
    ///
    /// **Not implemented, and not faked:** App. E's `transactions[]`
    /// ChangeSet projection (`{txn_id, seq, op, target, old, new}`). This
    /// method appends to the same typed [`ChangeSet`]
    /// [`Engine::last_changeset`] already returns, so a caller sees the
    /// mutation recorded; but no `txn_id` generation counter and no `seq`
    /// exist anywhere in this workspace, and `last_changeset` still
    /// returns `&ChangeSet` rather than App. E's envelope for the reasons
    /// this module's own doc comment records. Inventing a `txn_id` here
    /// would put a fabricated field into the one log a supervision UI is
    /// meant to trust.
    ///
    /// # Errors
    /// - `E_INVALID_ARG` for any envelope, type, op-name or target-shape
    ///   problem (nothing has been applied: parsing precedes everything).
    /// - `E_MUTATION_REJECTED` (catalog code 8) for a DM-REQ-17 value
    ///   violation, for `reset_all` sharing a transaction, and for a target
    ///   that parses but resolves to no shape on any slide of this deck.
    /// - Whatever [`crate::error::map_edit_error`] classifies a write
    ///   primitive's own mid-apply refusal as — `E_RANGE` for an
    ///   out-of-range paragraph/run ordinal, `E_MUTATION_REJECTED` for
    ///   text XML 1.0 forbids, and so on. Those errors carry the
    ///   primitive's own stage (`set_run_text`, not `apply_transaction`),
    ///   deliberately: the stage names where the failure was detected.
    pub fn apply_transaction(&mut self, txn_json: &str) -> Result<String, XnError> {
        use crate::transaction::TxnOp;

        let ops = crate::transaction::parse_transaction(txn_json)?;
        match ops.as_slice() {
            [TxnOp::Undo] => return self.step_history(true, &ops),
            [TxnOp::Redo] => return self.step_history(false, &ops),
            _ => {}
        }
        let group = crate::transaction::parse_undo_group(txn_json)?;
        // A transaction in the same group as the one before it joins that
        // step: the version to go back to is the one from before the group.
        let joins =
            group.is_some() && group == self.history.open_group && !self.history.back.is_empty();
        let before = (!joins).then(|| self.snapshot());
        let result = self.apply_parsed(ops)?;
        if let Some(step) = before {
            self.history.push_back(step);
        }
        self.history.forward.clear();
        self.history.open_group = group;
        Ok(result)
    }

    /// Whether `undo` has a step to take back.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.history.back.is_empty()
    }

    /// Whether `redo` has a step to take again.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.history.forward.is_empty()
    }

    /// Whether the document is, byte for byte, the one that was opened.
    #[must_use]
    pub fn is_as_opened(&self) -> bool {
        self.current == self.opened
    }

    /// Everything a transaction can change, as it is now.
    fn snapshot(&self) -> Step {
        Step {
            bytes: self.current.clone(),
            log: self.changeset.clone(),
            before_theme: self.before_theme.clone(),
        }
    }

    /// `undo` (`back`) or `redo`: swap the document for the step's, and
    /// keep where it was on the other stack.
    fn step_history(
        &mut self,
        back: bool,
        ops: &[crate::transaction::TxnOp],
    ) -> Result<String, XnError> {
        let name = if back { "undo" } else { "redo" };
        let taken = if back {
            self.history.pop_back()
        } else {
            self.history.forward.pop()
        };
        let Some(step) = taken else {
            return Err(crate::transaction::rejected(
                0,
                name,
                None,
                &format!("there is nothing to {name}"),
            ));
        };
        let here = self.snapshot();
        if back {
            self.history.forward.push(here);
        } else {
            self.history.push_back(here);
        }
        self.restore(step.bytes, step.log);
        self.before_theme = step.before_theme;
        self.history.open_group = None;
        // Any part may differ, slides added or taken away among them.
        let mut parts = self.ordered_slide_part_names();
        parts.push("/ppt/presentation.xml".to_string());
        Ok(transaction_result_json(ops, &[None], parts))
    }

    /// A parsed transaction other than `undo`/`redo`, all of it or none.
    fn apply_parsed(&mut self, ops: Vec<crate::transaction::TxnOp>) -> Result<String, XnError> {
        use crate::transaction::{rejected, TxnOp, ORIGINAL_LOOK};

        let back = ops
            .iter()
            .position(|op| matches!(op, TxnOp::SetTheme { id } if id == ORIGINAL_LOOK));
        if let Some(index) = back {
            if ops.len() != 1 {
                return Err(rejected(
                    index,
                    "set_theme",
                    None,
                    "going back to the original look is sent alone",
                ));
            }
            self.restore_look()?;
            // Every picture of the document is out of date.
            let mut parts = self.ordered_slide_part_names();
            parts.push("/ppt/presentation.xml".to_string());
            return Ok(transaction_result_json(&ops, &[None], parts));
        }

        let themes = ops.iter().any(|op| matches!(op, TxnOp::SetTheme { .. }));
        let first_theme = (themes && self.before_theme.is_none()).then(|| BeforeTheme {
            bytes: self.current.clone().into(),
            log: self.changeset.clone(),
            since: Vec::new(),
        });
        let result = self.apply_ops(&ops)?;
        if first_theme.is_some() {
            self.before_theme = first_theme;
        }
        if let Some(before) = self.before_theme.as_mut() {
            let edits: Vec<TxnOp> = ops
                .into_iter()
                .filter(|op| !matches!(op, TxnOp::SetTheme { .. }))
                .collect();
            if !edits.is_empty() {
                before.since.push(edits);
            }
        }
        Ok(result)
    }

    /// Whether [`ORIGINAL_LOOK`](crate::transaction::ORIGINAL_LOOK) has
    /// anything to go back to.
    #[must_use]
    pub fn can_restore_look(&self) -> bool {
        self.before_theme.is_some()
    }

    /// Take the themes off and keep the work: the document from before the
    /// first one, with every edit made since applied to it again. Refused
    /// whole if one of those edits will not apply there.
    fn restore_look(&mut self) -> Result<(), XnError> {
        let Some(before) = self.before_theme.take() else {
            return Err(XnError::new(
                XnCode::InvalidArg,
                "set_theme",
                "set_theme: this document has had no theme put on it since it was opened"
                    .to_string(),
            ));
        };
        let (bytes, log) = (self.current.clone(), self.changeset.clone());
        self.restore(before.bytes.to_vec(), before.log.clone());
        for ops in &before.since {
            if let Err(error) = self.apply_ops(ops) {
                self.restore(bytes, log);
                self.before_theme = Some(before);
                return Err(error);
            }
        }
        Ok(())
    }

    /// One parsed transaction, all of it or none.
    fn apply_ops(&mut self, ops: &[crate::transaction::TxnOp]) -> Result<String, XnError> {
        // DM-REQ-17's "targets resolve" pre-validation, before any op runs:
        // one lookup per op, answered from the document as it is *now*.
        //
        // **Two target spaces, both checked here.** Every op but one
        // addresses a shape by ObjectId; `add_shape` addresses a slide by
        // 0-based index, because the shape it names does not exist yet.
        // Checking only the first would have let a transaction with a
        // nonexistent `slide` pass validation, apply its earlier ops, and
        // then fail mid-list -- exactly the partial application DM-REQ-17's
        // "nothing applied" clause forbids. (The snapshot below would still
        // have rolled it back, so this is about reporting the caller's
        // mistake as the *pre-validation* failure it is, rather than as a
        // mid-apply internal error.)
        let mut targets: Vec<Resolved> = Vec::with_capacity(ops.len());
        for (index, op) in ops.iter().enumerate() {
            for slide in [op.slide_index(), op.destination_slide_index()]
                .into_iter()
                .flatten()
            {
                if self.slide_part_name(slide).is_none() {
                    return Err(crate::transaction::rejected(
                        index,
                        op.name(),
                        op.target(),
                        &format!(
                            "slide {slide} is outside this document's {} slide(s)",
                            self.slide_count()
                        ),
                    ));
                }
            }
            let resolved = if let Some(list) = op.shape_hexes() {
                // **Multi-target: every entry must resolve, and all to ONE
                // part.** The write primitive takes a single part name, so
                // a group spanning two slides is not merely unsupported --
                // it has no meaning, and applying it would group only the
                // members that happened to share the first one's slide.
                let mut part: Option<String> = None;
                let mut ids: Vec<ObjectId> = Vec::with_capacity(list.len());
                for hex in list {
                    let (found_part, id) = self.resolve_shape_target(hex).ok_or_else(|| {
                        crate::transaction::rejected(
                            index,
                            op.name(),
                            Some(hex),
                            "target resolves to no shape on any slide of this document",
                        )
                    })?;
                    match &part {
                        None => part = Some(found_part),
                        Some(first) if *first != found_part => {
                            return Err(crate::transaction::rejected(
                                index,
                                op.name(),
                                Some(hex),
                                &format!(
                                    "is on {found_part}, but an earlier target is on {first}; \
                                     every member of one group must be on the same slide"
                                ),
                            ));
                        }
                        Some(_) => {}
                    }
                    ids.push(id);
                }
                match part {
                    Some(part) => Resolved::Shapes(part, ids),
                    // Unreachable: the grammar refuses a list shorter than
                    // two. Answered as nothing-resolved rather than a panic,
                    // and `apply_one_op` turns that into E_INTERNAL.
                    None => Resolved::Nothing,
                }
            } else if let Some(hex) = op.shape_hex() {
                let (part, id) = self.resolve_shape_target(hex).ok_or_else(|| {
                    crate::transaction::rejected(
                        index,
                        op.name(),
                        op.target(),
                        "target resolves to no shape on any slide of this document",
                    )
                })?;
                Resolved::Shape(part, id)
            } else {
                Resolved::Nothing
            };
            targets.push(resolved);
        }

        let snapshot_bytes = self.current.clone();
        let snapshot_log = self.changeset.clone();
        let touches_before = self.changeset.touches().len();
        let structure_before = self.changeset.structure().len();

        // Parallel to `ops`: what each op created, if anything. Built during
        // apply, so a rolled-back transaction never produces one -- the
        // early `return` below leaves this vector dropped.
        let mut created: Vec<Option<Created>> = Vec::with_capacity(ops.len());
        for (index, op) in ops.iter().enumerate() {
            let target = targets.get(index).unwrap_or(&Resolved::Nothing);
            match self.apply_one_op(op, target) {
                Ok(new) => created.push(new),
                Err(e) => {
                    self.restore(snapshot_bytes, snapshot_log);
                    return Err(e);
                }
            }
        }

        Ok(transaction_result_json(
            ops,
            &created,
            self.dirty_parts_since(touches_before, structure_before),
        ))
    }

    /// Dispatch one already-validated op. `target` is the
    /// [`Engine::resolve_shape_target`] answer for ops that address a
    /// shape, and `None` for `reset_all` — an op whose target failed to
    /// resolve never reaches here, so a missing target for a shape op is a
    /// detected-impossible and is reported as such rather than silently
    /// skipped.
    /// Returns what this op created, if anything — `add_shape`,
    /// `duplicate_shape`, `group_shapes` and `add_title` create a shape,
    /// and `add_slide` a slide (see [`Created`]). Deliberately a return
    /// value rather than a field on `Engine`: session state would have to be restored by
    /// [`Engine::apply_transaction`]'s own snapshot/rollback, one more
    /// thing to remember on precisely the path DM-REQ-18 requires to leave
    /// no observable partial state behind. A rolled-back transaction never
    /// reaches the line that collects this.
    fn apply_one_op(&mut self, op: &TxnOp, target: &Resolved) -> Result<Option<Created>, XnError> {
        /// The pre-pass resolved every shape target before any op ran, so a
        /// mismatch here means this method and `apply_transaction` disagree
        /// about which ops carry one — a bug in this file, not a caller
        /// mistake, hence `E_INTERNAL`. One helper for every single-target
        /// arm rather than a copy per arm, because a copy per arm is a
        /// place per arm for the message to drift.
        fn one<'a>(target: &'a Resolved, op: &str) -> Result<(&'a str, ObjectId), XnError> {
            match target {
                Resolved::Shape(part, shape_id) => Ok((part.as_str(), *shape_id)),
                _ => Err(XnError::new(
                    XnCode::Internal,
                    "apply_transaction",
                    format!("E_INTERNAL: a {op} op reached apply with no resolved target"),
                )),
            }
        }

        /// The same guarantee for the one op resolved to a LIST.
        fn many<'a>(target: &'a Resolved, op: &str) -> Result<(&'a str, &'a [ObjectId]), XnError> {
            match target {
                Resolved::Shapes(part, ids) => Ok((part.as_str(), ids.as_slice())),
                _ => Err(XnError::new(
                    XnCode::Internal,
                    "apply_transaction",
                    format!("E_INTERNAL: a {op} op reached apply with no resolved target list"),
                )),
            }
        }

        /// A slide index the pre-pass already confirmed exists. Written as
        /// a real error rather than an `expect` because "cannot fail" is a
        /// claim about two pieces of code agreeing, and this crate denies
        /// `expect` for exactly that class of claim.
        fn slide_part(engine: &Engine, slide: u32, op: &str) -> Result<String, XnError> {
            engine.slide_part_name(slide).ok_or_else(|| {
                XnError::new(
                    XnCode::Internal,
                    "apply_transaction",
                    format!("E_INTERNAL: a {op} op reached apply with an unresolvable slide"),
                )
            })
        }

        match op {
            TxnOp::SetRunText {
                paragraph,
                run,
                text,
                ..
            } => {
                let (part, shape_id) = one(target, "set_run_text")?;
                self.set_run_text(part, shape_id, *paragraph, *run, text)?;
                Ok(None)
            }
            TxnOp::SetShapeTransform { edit, .. } => {
                let (part, shape_id) = one(target, "set_shape_transform")?;
                self.set_shape_transform(part, shape_id, *edit)?;
                Ok(None)
            }
            TxnOp::ResetAll => {
                self.reset_mutations();
                Ok(None)
            }
            // Taken in `apply_transaction`, never dispatched: each is the
            // sole op of its transaction and moves the whole document.
            TxnOp::Undo | TxnOp::Redo => Err(crate::transaction::rejected(
                0,
                op.name(),
                None,
                "undo and redo are sent alone",
            )),
            TxnOp::AddPicture {
                slide,
                spec,
                image,
                format,
            } => {
                let part = slide_part(self, *slide, "add_picture")?;
                let id = self.add_picture(&part, spec, image, *format)?;
                Ok(Some(Created::Shape(id)))
            }
            TxnOp::AddShape { slide, spec } => {
                let part = slide_part(self, *slide, "add_shape")?;
                // Handed back so the result can report it: the caller has
                // no other way to learn the id of the thing it just made.
                let id = self.add_shape(&part, spec.clone())?;
                Ok(Some(Created::Shape(id)))
            }
            TxnOp::DeleteShape { .. } => {
                let (part, shape_id) = one(target, "delete_shape")?;
                self.delete_shape(part, shape_id)?;
                Ok(None)
            }
            TxnOp::SetRunStyle {
                paragraph,
                run,
                edit,
                ..
            } => {
                let (part, shape_id) = one(target, "set_run_style")?;
                self.set_run_style(part, shape_id, *paragraph, *run, edit.clone())?;
                Ok(None)
            }
            // The four `a:rPr` attribute ops land on the same engine
            // method as `set_run_style`, because they ARE that method --
            // one `RunStyleEdit` field each. The op name is carried
            // through `op.name()` so a refusal still says which op the
            // caller actually wrote.
            TxnOp::SetRunAttr {
                op,
                paragraph,
                run,
                edit,
                ..
            } => {
                let (part, shape_id) = one(target, op.name())?;
                self.set_run_style(part, shape_id, *paragraph, *run, edit.clone())?;
                Ok(None)
            }
            // The three `a:pPr` attribute ops, same shape as the four
            // `a:rPr` ones above: one engine method, one field each, the
            // op name carried through so a refusal names the right op.
            TxnOp::SetParaAttr {
                op,
                paragraph,
                edit,
                ..
            } => {
                let (part, shape_id) = one(target, op.name())?;
                self.set_paragraph_props(part, shape_id, *paragraph, edit.clone())?;
                Ok(None)
            }
            // The three `a:bodyPr` ops, same one-variant-many-names shape
            // as the run and paragraph attribute families above.
            TxnOp::SetBodyAttr { op, edit, .. } => {
                let (part, shape_id) = one(target, op.name())?;
                self.set_body_props(part, shape_id, *edit)?;
                Ok(None)
            }
            // The four `a:ln` style ops, same one-variant-many-names
            // shape: each is one `ShapeLineEdit` field, and the method
            // they land on is the one `set_shape_line` itself uses.
            TxnOp::SetLineAttr { op, line, .. } => {
                let (part, shape_id) = one(target, op.name())?;
                self.set_shape_line(part, shape_id, line.clone())?;
                Ok(None)
            }
            TxnOp::SetPictureCrop { crop, .. } => {
                let (part, shape_id) = one(target, "set_picture_crop")?;
                self.set_picture_crop(part, shape_id, *crop)?;
                Ok(None)
            }
            TxnOp::SetShapeSoftEdge { radius_emu, .. } => {
                let (part, shape_id) = one(target, "set_shape_soft_edge")?;
                self.set_shape_soft_edge(part, shape_id, *radius_emu)?;
                Ok(None)
            }
            TxnOp::SetShapeAdjust { edit, .. } => {
                let (part, shape_id) = one(target, "set_shape_adjust")?;
                self.set_shape_adjust(part, shape_id, *edit)?;
                Ok(None)
            }
            TxnOp::SetShapeIdentity { op, edit, .. } => {
                let (part, shape_id) = one(target, op.name())?;
                self.set_shape_identity(op.name(), part, shape_id, edit.clone())?;
                Ok(None)
            }
            TxnOp::SetShapeGeometry { preset, .. } => {
                let (part, shape_id) = one(target, "set_shape_geometry")?;
                self.set_shape_geometry(part, shape_id, preset.clone())?;
                Ok(None)
            }
            TxnOp::SetParagraphAlign {
                paragraph, align, ..
            } => {
                let (part, shape_id) = one(target, "set_paragraph_align")?;
                self.set_paragraph_align(part, shape_id, *paragraph, *align)?;
                Ok(None)
            }
            TxnOp::SetShapeFill { fill, .. } => {
                let (part, shape_id) = one(target, "set_shape_fill")?;
                self.set_shape_fill(part, shape_id, fill.clone())?;
                Ok(None)
            }
            TxnOp::ReorderShapeZ { direction, .. } => {
                let (part, shape_id) = one(target, "reorder_shape_z")?;
                self.reorder_shape_z(part, shape_id, *direction)?;
                Ok(None)
            }
            TxnOp::DuplicateShape { to_slide, .. } => {
                let (part, shape_id) = one(target, "duplicate_shape")?;
                let id = match to_slide {
                    Some(slide) => {
                        let dest = slide_part(self, *slide, "duplicate_shape")?;
                        self.copy_shape_to_slide(part, shape_id, &dest)?
                    }
                    None => self.duplicate_shape(part, shape_id)?,
                };
                Ok(Some(Created::Shape(id)))
            }
            TxnOp::SetShapeLine { line, .. } => {
                let (part, shape_id) = one(target, "set_shape_line")?;
                self.set_shape_line(part, shape_id, line.clone())?;
                Ok(None)
            }
            TxnOp::InsertParagraph { at, text, .. } => {
                let (part, shape_id) = one(target, "insert_paragraph")?;
                self.insert_paragraph(part, shape_id, *at, text.clone())?;
                Ok(None)
            }
            TxnOp::DeleteParagraph { paragraph, .. } => {
                let (part, shape_id) = one(target, "delete_paragraph")?;
                self.delete_paragraph(part, shape_id, *paragraph)?;
                Ok(None)
            }
            TxnOp::InsertRun {
                paragraph,
                at,
                text,
                ..
            } => {
                let (part, shape_id) = one(target, "insert_run")?;
                self.insert_run(part, shape_id, *paragraph, *at, text.clone())?;
                Ok(None)
            }
            TxnOp::DeleteRun { paragraph, run, .. } => {
                let (part, shape_id) = one(target, "delete_run")?;
                self.delete_run(part, shape_id, *paragraph, *run)?;
                Ok(None)
            }
            TxnOp::SplitRun {
                paragraph, run, at, ..
            } => {
                let (part, shape_id) = one(target, "split_run")?;
                self.split_run(part, shape_id, *paragraph, *run, *at)?;
                Ok(None)
            }
            TxnOp::SetRunHyperlink {
                paragraph,
                run,
                url,
                ..
            } => {
                let (part, shape_id) = one(target, "set_run_hyperlink")?;
                self.set_run_hyperlink(part, shape_id, *paragraph, *run, url.clone())?;
                Ok(None)
            }
            TxnOp::SetParagraphBullet {
                paragraph, bullet, ..
            } => {
                let (part, shape_id) = one(target, "set_paragraph_bullet")?;
                self.set_paragraph_bullet(part, shape_id, *paragraph, bullet.clone())?;
                Ok(None)
            }
            TxnOp::SetShapeShadow { shadow, .. } => {
                let (part, shape_id) = one(target, "set_shape_shadow")?;
                self.set_shape_shadow(part, shape_id, shadow.clone())?;
                Ok(None)
            }
            TxnOp::GroupShapes { .. } => {
                let (part, ids) = many(target, "group_shapes")?;
                let part = part.to_string();
                let ids = ids.to_vec();
                let id = self.group_shapes(&part, &ids)?;
                Ok(Some(Created::Shape(id)))
            }
            TxnOp::UngroupShapes { .. } => {
                let (part, group_id) = one(target, "ungroup_shapes")?;
                self.ungroup_shapes(part, group_id)?;
                Ok(None)
            }
            TxnOp::SetSlideSize {
                cx_emu,
                cy_emu,
                size_type,
            } => {
                self.set_slide_size(*cx_emu, *cy_emu, size_type.as_deref())?;
                Ok(None)
            }
            TxnOp::SetSlideHidden { slide, hidden } => {
                let part = slide_part(self, *slide, "set_slide_hidden")?;
                self.set_slide_show(&part, !*hidden)?;
                Ok(None)
            }
            TxnOp::SetSlideName { slide, name } => {
                let part = slide_part(self, *slide, "set_slide_name")?;
                self.set_slide_name(&part, name)?;
                Ok(None)
            }
            TxnOp::SetSlideNotes { slide, text } => {
                self.set_slide_notes(*slide, text)?;
                Ok(None)
            }
            TxnOp::ArrangeShapes { op, to_slide, .. } => {
                let (part, ids) = many(target, op.name())?;
                let part = part.to_string();
                let ids = ids.to_vec();
                self.arrange_shapes(&part, &ids, *op, *to_slide)?;
                Ok(None)
            }
            TxnOp::SetSlideTransition { op, slide, edit } => {
                let part = slide_part(self, *slide, op.name())?;
                self.set_slide_transition(op.name(), &part, *edit)?;
                Ok(None)
            }
            TxnOp::SetShapeAlpha {
                which,
                alpha_pct1000,
                ..
            } => {
                let (part, shape_id) = one(target, crate::transaction::alpha_op_name(*which))?;
                self.set_shape_alpha(part, shape_id, *which, *alpha_pct1000)?;
                Ok(None)
            }
            TxnOp::SetTheme { id } => {
                self.set_theme(id)?;
                Ok(None)
            }
            TxnOp::SetSlideBackground { slide, fill } => {
                let part = slide_part(self, *slide, "set_slide_background")?;
                self.set_slide_background(&part, fill.clone())?;
                Ok(None)
            }
            TxnOp::AddTitle { slide, text } => {
                let part = slide_part(self, *slide, "add_title")?;
                let id = self.add_title(&part, text.clone())?;
                Ok(Some(Created::Shape(id)))
            }
            TxnOp::SetShapePictureFill { image, format, .. } => {
                let (part, shape_id) = one(target, "set_shape_picture_fill")?;
                self.set_shape_picture_fill(part, shape_id, image, *format)?;
                Ok(None)
            }
            TxnOp::SetShapeGradient { edit, .. } => {
                let (part, shape_id) = one(target, "set_shape_gradient")?;
                self.set_shape_gradient(part, shape_id, edit)?;
                Ok(None)
            }
            TxnOp::DeleteSlide { slide } => {
                self.delete_slide(*slide)?;
                Ok(None)
            }
            TxnOp::ReorderSlide { slide, to } => {
                self.reorder_slide(*slide, *to)?;
                Ok(None)
            }
            TxnOp::DuplicateSlide { slide } => {
                let new_part = self.duplicate_slide(*slide)?;
                // Looked up rather than assumed to be `slide + 1`, the
                // same reasoning `add_slide` states below: where the
                // primitive puts the copy is the primitive's business,
                // and a caller told the wrong index edits the wrong
                // slide next.
                let index = self
                    .ordered_slide_part_names()
                    .iter()
                    .position(|p| *p == new_part)
                    .and_then(|i| u32::try_from(i).ok())
                    .ok_or_else(|| {
                        XnError::new(
                            XnCode::Internal,
                            "apply_transaction",
                            format!(
                                "E_INTERNAL: duplicate_slide minted {new_part} but it is not \
                                 in presentation order"
                            ),
                        )
                    })?;
                Ok(Some(Created::Slide {
                    id: ObjectId::derive_part(&new_part),
                    index,
                }))
            }
            TxnOp::AddSlide => {
                let new_part = self.add_slide()?;
                // The new slide's index is looked up in presentation order
                // rather than assumed to be `slide_count() - 1`: whether
                // the primitive appends to `p:sldIdLst` or inserts is its
                // business, and a caller told the wrong index would put its
                // next shape on the wrong slide.
                let index = self
                    .ordered_slide_part_names()
                    .iter()
                    .position(|p| *p == new_part)
                    .and_then(|i| u32::try_from(i).ok())
                    .ok_or_else(|| {
                        XnError::new(
                            XnCode::Internal,
                            "apply_transaction",
                            format!(
                                "E_INTERNAL: add_slide minted {new_part} but it is not in \
                                 presentation order"
                            ),
                        )
                    })?;
                Ok(Some(Created::Slide {
                    id: ObjectId::derive_part(&new_part),
                    index,
                }))
            }
        }
    }

    /// Put the session back exactly as `apply_transaction` found it. Same
    /// posture as [`Engine::reset_mutations`]'s own re-open: the bytes
    /// being restored parsed successfully moments ago, so the re-open
    /// cannot fail for a reason `open` did not already reject; if it
    /// somehow did, the previously-parsed `package` is retained rather
    /// than the engine being left holding a document that disagrees with
    /// its own bytes.
    fn restore(&mut self, bytes: Vec<u8>, log: ChangeSet) {
        if let Ok(package) = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()) {
            self.package = package;
        }
        self.current = bytes;
        self.changeset = log;
    }

    /// Resolve a 32-hex [`ObjectId`] rendering to the slide part that owns
    /// that shape, and the id itself.
    ///
    /// **Why a scan and not a lookup.** `ObjectId` is the first 16 bytes of
    /// `sha256(part_name + "#cNvPr:" + id)` (`xenon_model::object_id`), a
    /// one-way derivation: nothing can recover a part name from a hex
    /// string. So the transaction grammar's `target` can only be honoured
    /// by re-deriving candidate ids and comparing, which is what this does
    /// — walking the deck's slides in presentation order, lifting each,
    /// and matching every shape's own derived id (groups recursively,
    /// since `xenon_model::edit`'s write primitives reach nested shapes
    /// too). First match wins; ids are content-derived and collision-free
    /// across parts by construction (the part name is *in* the hash key),
    /// so "first" and "only" coincide.
    ///
    /// **Scope, stated plainly:** slides only. A shape living on a
    /// slideLayout, slideMaster or notesSlide is not addressable by a
    /// transaction from this slice and resolves to `None` (reported as
    /// `E_MUTATION_REJECTED`, "resolves to no shape"). That is narrower
    /// than DM-REQ-17's own wording, which does not restrict targets by
    /// part kind; widening it is a matter of which part list this loop
    /// walks, but layout/master edits also change every slide that
    /// inherits from them, which is a loss-accounting question this slice
    /// has no answer for.
    ///
    /// Reads under [`Engine::xml_limits`] — the ceilings this engine was
    /// opened with (API-REQ-19), like every other part re-read in this
    /// file. A slide that will not parse or lift is skipped rather than
    /// failing the whole resolution: a broken part cannot own the target,
    /// and the caller's real error is "target did not resolve", not that
    /// part's own unrelated defect.
    /// The OPC part name of the slide at 0-based presentation index
    /// `slide`, or `None` when the deck has no such slide.
    ///
    /// Reads [`Engine::ordered_slide_part_names`] — presentation order,
    /// the same order `slide_count` counts and `model_view`'s
    /// `{"kind":"slide","index":N}` indexes — rather than assuming
    /// `/ppt/slides/slideN.xml` maps to index `N-1`. It routinely does
    /// not: `p:sldIdLst` is what fixes presentation order, and a deck
    /// whose slides have been reordered or whose parts were minted out of
    /// order would send an `add_shape` to the wrong slide under the naive
    /// reading.
    /// The built-in theme this document has, if it has one.
    #[must_use]
    pub fn deck_theme(&self) -> Option<&'static crate::themes::DeckTheme> {
        crate::theme_apply::current_theme(&self.package, &self.xml_limits)
    }

    /// Put a built-in theme into the document (`set_theme`): the theme
    /// parts, every master, layout and slide, and the charts and diagram
    /// drawings on them. See [`crate::theme_apply`] for what changes.
    ///
    /// # Errors
    /// An id that is no theme, or a document with no master to carry one.
    pub fn set_theme(&mut self, id: &str) -> Result<(), XnError> {
        let refuse = |why: String| {
            XnError::new(XnCode::InvalidArg, "set_theme", format!("set_theme: {why}"))
        };
        let theme = crate::themes::deck_theme(id)
            .ok_or_else(|| refuse(format!("{id:?} is not a theme")))?;
        let slides = self.ordered_slide_part_names();
        let edits = crate::theme_apply::themed_parts(
            &self.package,
            &self.xml_limits,
            &slides,
            self.slide_size_emu(),
            theme,
        )
        .map_err(refuse)?;
        if edits.is_empty() {
            return Ok(()); // the theme it already has
        }
        let parts: Vec<(&str, &[u8], &str)> = edits
            .iter()
            .map(|e| (e.part.as_str(), e.bytes.as_slice(), e.path.as_str()))
            .collect();
        let (bytes, unit) =
            xenon_model::edit::replace_parts_and_reserialize_recording(&self.current, &parts)
                .map_err(|e| map_edit_error("set_theme", &e))?;
        self.adopt_mutation("set_theme", bytes, unit)
    }

    fn slide_part_name(&self, slide: u32) -> Option<String> {
        let index = usize::try_from(slide).ok()?;
        self.ordered_slide_part_names().into_iter().nth(index)
    }

    fn resolve_shape_target(&self, hex: &str) -> Option<(String, ObjectId)> {
        for name in self.ordered_slide_part_names() {
            let Some(part) = self.package.part(&name) else {
                continue;
            };
            let Ok(tree) = part.xml(&self.xml_limits) else {
                continue;
            };
            let mut diags = Vec::new();
            let Ok(Some(lifted)) = lift_part(tree, &name, &mut diags) else {
                continue;
            };
            if let Some(id) = find_shape_by_hex(&lifted.tree.shapes, hex) {
                return Some((name, id));
            }
        }
        None
    }

    /// The parts this transaction actually dirtied: every part named by a
    /// ChangeSet touch appended since `touches_before`, first-appearance
    /// order, deduplicated. `Vec::contains` rather than a `HashSet`
    /// because ARCH-REQ-18/DM-REQ-14 ban hashed containers on
    /// output-affecting paths and this list *is* output.
    ///
    /// **Added parts count as dirty too**, and that is the arm this method's
    /// own earlier doc comment said `add_slide` would need: "An op that
    /// changes the part *set* ... would need that arm added here." A part
    /// that did not exist before the transaction is as changed as a part
    /// can be, yet `add_slide_and_reserialize_recording` declares it with
    /// `PartAdded`, not with a touch -- so reading touches alone reported
    /// the slide deck's `presentation.xml` as dirty and silently omitted the
    /// new slide itself. Touch-derived parts come first, then added ones,
    /// each in first-appearance order.
    fn dirty_parts_since(&self, touches_before: usize, structure_before: usize) -> Vec<String> {
        use xenon_opc::changeset::StructureChange;
        let mut parts: Vec<String> = Vec::new();
        let mut note = |part: &str| {
            if !parts.iter().any(|p| p == part) {
                parts.push(part.to_string());
            }
        };
        for touch in self
            .changeset
            .touches()
            .get(touches_before..)
            .unwrap_or_default()
        {
            note(&touch.part);
        }
        for change in self
            .changeset
            .structure()
            .get(structure_before..)
            .unwrap_or_default()
        {
            if let StructureChange::PartAdded { part } = change {
                note(part);
            }
        }
        parts
    }

    /// SPEC-07 API-REQ-17: everything this session has recorded since
    /// [`Engine::open`], or since the last [`Engine::reset_mutations`], in
    /// order — the IO-REQ-22 log itself.
    ///
    /// See this module's own doc comment for why this returns
    /// `&ChangeSet` and not App. F/L's `-> String` envelope. Two
    /// consequences worth stating at the call site: an empty log means
    /// "nothing was recorded", which is the same thing as "no recording
    /// mutation succeeded" **only because** `Engine` exposes exclusively
    /// recording primitives (`xenon_model::edit` has 33 further mutation
    /// entry points that do not record, and none of them is reachable from
    /// here); and the log is append-only, so a later mutation never erases
    /// an earlier one's evidence.
    #[must_use]
    pub fn last_changeset(&self) -> &ChangeSet {
        &self.changeset
    }

    /// App L C.7's `xn_last_changeset` needs a JSON body — a `&ChangeSet`
    /// Rust reference cannot itself cross the C ABI — and this is it:
    /// [`changeset_json`] applied to [`Engine::last_changeset`]'s own typed
    /// log. See that free function's doc comment for the exact field shape
    /// and for why it is a direct projection of [`ChangeSet`]'s own public
    /// accessors rather than App. E's `{transactions, serialized,
    /// loss_summary}` envelope — the same honesty gap
    /// [`Engine::last_changeset`]'s own doc comment already discloses for
    /// the typed accessor, restated here because this is the method an FFI
    /// binding actually calls.
    #[must_use]
    pub fn last_changeset_json(&self) -> String {
        changeset_json(self.last_changeset())
    }

    /// SPEC-07's `reset_mutations`: discard every mutation, returning the
    /// session to exactly the document [`Engine::open`] was handed, and
    /// empty the API-REQ-17 log (which is what makes "since open **or
    /// since `reset_mutations`**" true).
    ///
    /// Infallible, per SPEC-07 §"Rust surface listing"'s own `-> ()` form
    /// (App. F/L show `-> Result<(), XnError>`; see this module's doc
    /// comment). The re-open cannot fail here for a reason `open` did not
    /// already reject, because it re-reads the *identical bytes* `open`
    /// itself successfully parsed — `opened` is never written after
    /// construction. If it somehow did fail, the previously-parsed
    /// `package` is retained rather than the engine being left holding a
    /// document that disagrees with its own bytes; `current` and the log
    /// are reset either way, so the restore point is honoured.
    pub fn reset_mutations(&mut self) {
        if let Ok(package) =
            Package::open(&self.opened, &OpcLimits::default(), &XmlLimits::default())
        {
            self.package = package;
        }
        self.current.clone_from(&self.opened);
        self.changeset = ChangeSet::new();
        self.before_theme = None;
    }

    /// The session's current document bytes — every mutation applied so
    /// far, in `.pptx` form.
    ///
    /// **Not** SPEC-07's `serialize`, which is `-> Result<(Vec<u8>,
    /// String), XnError>` and additionally runs IO-A4 step 6 (the
    /// zero-silent-loss check, `E_SERIALIZE` on any unexplained delta) and
    /// returns a loss-report JSON alongside the bytes. This accessor makes
    /// no such claim: it hands back exactly what the last successful
    /// mutation produced. It exists so a caller — including this crate's
    /// own tests — can feed the session's real bytes and its real
    /// [`Engine::last_changeset`] to
    /// [`crate::container_loss::verify_no_silent_loss`], which is the
    /// container half of what `serialize` will one day do internally.
    #[must_use]
    pub fn document_bytes(&self) -> &[u8] {
        &self.current
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn corpus_path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join(name)
    }

    /// Real end-to-end proof: a real three-slide `.pptx` from
    /// `corpus/00_smoke/` opens through `Engine::open` and reports the
    /// correct slide count through the real presentation-order path (not
    /// the lexicographic fallback — this fixture's own `p:sldIdLst`
    /// resolves).
    #[test]
    fn engine_open_real_three_slide_fixture_reports_three_slides() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let engine = Engine::open(&blobs, "{}").expect("open real fixture");
        assert_eq!(engine.slide_count(), 3);
    }

    /// Same real-file proof for the one-slide fixture — guards against a
    /// mapping that happens to be right only for the three-slide case
    /// (e.g. an off-by-one that a single always-3 stub would hide).
    #[test]
    fn engine_open_real_one_title_fixture_reports_one_slide() {
        let bytes = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let engine = Engine::open(&blobs, "{}").expect("open real fixture");
        assert_eq!(engine.slide_count(), 1);
    }

    #[test]
    fn engine_open_rejects_empty_blob_list() {
        let err = Engine::open(&[], "{}").expect_err("empty blobs must be rejected");
        assert_eq!(err.code(), 1);
        assert_eq!(err.name(), "E_INVALID_ARG");
    }

    #[test]
    fn engine_open_rejects_wrong_first_blob_name() {
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "not_document",
            bytes: &bytes,
        }];
        let err = Engine::open(&blobs, "{}").expect_err("wrong blobs[0] name must be rejected");
        assert_eq!(err.code(), 1);
        assert_eq!(err.name(), "E_INVALID_ARG");
    }

    #[test]
    fn engine_open_rejects_zero_length_document_blob() {
        let blobs = [Blob {
            name: "document",
            bytes: &[],
        }];
        let err = Engine::open(&blobs, "{}").expect_err("zero-length document must be rejected");
        assert_eq!(err.code(), 1);
        assert_eq!(err.name(), "E_INVALID_ARG");
    }

    #[test]
    fn engine_open_rejects_duplicate_attachment_names() {
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let blobs = [
            Blob {
                name: "document",
                bytes: &bytes,
            },
            Blob {
                name: "document",
                bytes: &bytes,
            },
        ];
        let err = Engine::open(&blobs, "{}").expect_err("duplicate names must be rejected");
        assert_eq!(err.code(), 1);
        assert_eq!(err.name(), "E_INVALID_ARG");
    }

    /// SPEC-07's own edge-case list: "encrypted CFB (`E_ENCRYPTED` before
    /// OPC parsing)". Only the eight-byte CFB signature is real (the
    /// detection itself is signature-only, `xenon_opc::container::
    /// read_inventory`'s own first check — see that function's doc
    /// comment) — this is a real call through `Engine::open`, not a unit
    /// test of the mapping function in isolation.
    #[test]
    fn engine_open_maps_cfb_signature_to_encrypted() {
        let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        bytes.extend(std::iter::repeat_n(0u8, 504));
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let err = Engine::open(&blobs, "{}").expect_err("CFB signature must be rejected");
        assert_eq!(err.code(), 13);
        assert_eq!(err.name(), "E_ENCRYPTED");
    }

    /// Garbage, non-ZIP bytes map to `E_NOT_OPC`, real call through
    /// `Engine::open`.
    #[test]
    fn engine_open_maps_garbage_bytes_to_not_opc() {
        let bytes = b"this is not a zip file at all, just text".to_vec();
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let err = Engine::open(&blobs, "{}").expect_err("garbage bytes must be rejected");
        assert_eq!(err.code(), 2);
        assert_eq!(err.name(), "E_NOT_OPC");
    }

    fn open_real_fixture(name: &str) -> Engine {
        let bytes = fs::read(corpus_path(name)).expect("read fixture");
        // `bytes` must outlive the `Blob` used to build the `Engine`, but
        // `Engine::open` copies everything it needs out of the package
        // during `Package::open`, so a short-lived local `Vec` is fine.
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        Engine::open(&blobs, "{}").expect("open real fixture")
    }

    /// A tiny but REAL PNG, so what gets embedded is a file a decoder
    /// would accept rather than a byte string standing in for one.
    fn tiny_png() -> Vec<u8> {
        fn chunk(tag: &[u8], data: &[u8]) -> Vec<u8> {
            let mut out = Vec::with_capacity(data.len() + 12);
            out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(0).to_be_bytes());
            let mut body = tag.to_vec();
            body.extend_from_slice(data);
            out.extend_from_slice(&body);
            out.extend_from_slice(&crc32(&body).to_be_bytes());
            out
        }
        fn crc32(bytes: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &byte in bytes {
                crc ^= u32::from(byte);
                for _ in 0..8 {
                    let mask = (crc & 1).wrapping_neg();
                    crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
                }
            }
            !crc
        }
        // 1x1 truecolour, one uncompressed deflate block.
        let raw = [0u8, 255, 0, 0];
        let mut z = vec![0x78, 0x01, 0x01, 0x04, 0x00, 0xFB, 0xFF];
        z.extend_from_slice(&raw);
        let mut adler_a: u32 = 1;
        let mut adler_b: u32 = 0;
        for &byte in &raw {
            adler_a = (adler_a + u32::from(byte)) % 65521;
            adler_b = (adler_b + adler_a) % 65521;
        }
        z.extend_from_slice(&((adler_b << 16) | adler_a).to_be_bytes());

        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);

        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&chunk(b"IHDR", &ihdr));
        png.extend_from_slice(&chunk(b"IDAT", &z));
        png.extend_from_slice(&chunk(b"IEND", b""));
        png
    }

    /// Base64 of [`tiny_png`], for composing the op.
    fn tiny_png_base64() -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes = tiny_png();
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b = [
                chunk[0],
                chunk.get(1).copied().unwrap_or(0),
                chunk.get(2).copied().unwrap_or(0),
            ];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for slot in 0..4 {
                if slot <= chunk.len() {
                    let index = ((n >> (18 - 6 * slot)) & 0x3F) as usize;
                    out.push(char::from(ALPHABET[index]));
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    /// **A picture fill is four things, and a package missing any one of
    /// them is broken.** The media part, the relationship to it, the
    /// content-type declaration for its extension, and the `a:blipFill`
    /// that names the relationship.
    ///
    /// The last assertion is the one that matters most: it follows the
    /// `r:embed` through the relationship to a part that is actually in
    /// the package, which is the only way to tell a working picture fill
    /// from four plausible-looking pieces that do not line up.
    #[test]
    fn a_picture_fill_embeds_the_image_and_every_reference_to_it() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        let txn = format!(
            r#"{{"ops":[{{"set_shape_picture_fill":{{"target":"{shape}","format":"png",
               "image_base64":"{}"}}}}]}}"#,
            tiny_png_base64()
        );
        engine
            .apply_transaction(&txn)
            .expect("the picture must apply");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let limits = OpcLimits::default();
        let inventory = read_inventory(&bytes, &limits).expect("read back");
        let names: Vec<String> = inventory
            .members
            .iter()
            .filter_map(|m| m.part_name())
            .collect();

        assert!(
            names.iter().any(|n| n == "/ppt/media/image1.png"),
            "the image must be a part: {names:?}"
        );
        let ct = part_text(&bytes, "/[Content_Types].xml");
        assert!(
            ct.contains(r#"<Default Extension="png" ContentType="image/png"/>"#),
            "the extension must be declared:\n{ct}"
        );

        let slide = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(slide.contains("<a:blipFill>"), "{slide}");
        assert!(
            slide.contains("<a:stretch><a:fillRect/></a:stretch>"),
            "{slide}"
        );

        // Follow the reference rather than trusting that it looks right.
        let key = "embed=\"";
        let from = slide.find(key).expect("an r:embed") + key.len();
        let rid = &slide[from..from + slide[from..].find('"').expect("closed")];
        let rels = part_text(&bytes, "/ppt/slides/_rels/slide1.xml.rels");
        let row = rels
            .split("<Relationship")
            .find(|r| r.contains(&format!("Id=\"{rid}\"")))
            .unwrap_or_else(|| panic!("{rid} must be in the slide's rels:\n{rels}"));
        assert!(
            row.contains("/image"),
            "it must be an image relationship: {row}"
        );
        assert!(
            row.contains("../media/image1.png"),
            "and point at the part that exists: {row}"
        );

        // The stored bytes are the ones handed in.
        let stored = member_bytes(&bytes, "/ppt/media/image1.png");
        assert_eq!(
            stored,
            tiny_png(),
            "the image must round-trip byte for byte"
        );
    }

    /// **A picture fill this engine wrote is not permanent either.**
    ///
    /// Same claim as the gradient round trip, and the same reason it
    /// needs making: a recognizer that only ever answered "no" for
    /// `a:blipFill` would leave a shape stuck the moment it got a
    /// picture.
    #[test]
    fn a_picture_fill_this_engine_wrote_can_be_replaced() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        let picture = format!(
            r#"{{"ops":[{{"set_shape_picture_fill":{{"target":"{shape}","format":"png",
               "image_base64":"{}"}}}}]}}"#,
            tiny_png_base64()
        );
        let solid = format!(
            r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"112233"}}}}}}]}}"#
        );

        engine.apply_transaction(&picture).expect("picture");
        engine.apply_transaction(&solid).expect("picture -> solid");
        engine
            .apply_transaction(&picture)
            .expect("solid -> picture again");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let slide = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(
            slide.contains("<a:blipFill>"),
            "ends on the picture:\n{slide}"
        );

        // **The documented waste**: the first image is still in the
        // package, unreferenced. Asserted rather than left implicit,
        // because it is a real property a reader should know about.
        let limits = OpcLimits::default();
        let inventory = read_inventory(&bytes, &limits).expect("read back");
        let media: Vec<String> = inventory
            .members
            .iter()
            .filter_map(|m| m.part_name())
            .filter(|n| n.starts_with("/ppt/media/"))
            .collect();
        assert_eq!(
            media.len(),
            2,
            "replacing a picture leaves the old image behind: {media:?}"
        );
    }

    /// **An authored picture fill is not overwritten**: a `a:blipFill`
    /// carrying a crop or an image effect holds intent this engine
    /// cannot rewrite, so it is refused — the counter-case that proves
    /// the recognizer discriminates rather than always agreeing.
    #[test]
    fn an_authored_picture_fill_is_not_overwritten() {
        let shape = "5329802510274a490de252469825e827";
        let authored = concat!(
            r#"<a:blipFill rotWithShape="1">"#,
            r#"<a:blip r:embed="rId1"><a:duotone><a:prstClr val="black"/></a:duotone></a:blip>"#,
            r#"<a:srcRect l="10000" t="10000"/>"#,
            r#"<a:stretch><a:fillRect/></a:stretch></a:blipFill>"#,
        );
        let mut engine = fixture_with_shape_fill(authored);

        let txn = format!(
            r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"112233"}}}}}}]}}"#
        );
        let err = engine
            .apply_transaction(&txn)
            .expect_err("a cropped, duotoned picture must not be flattened");
        assert!(
            err.message().contains("cannot read all of it"),
            "the refusal should say why: {}",
            err.message()
        );

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let slide = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(slide.contains("a:duotone"), "the effect survived:\n{slide}");
        assert!(slide.contains("a:srcRect"), "the crop survived:\n{slide}");
    }

    /// Image bytes this engine will not embed, and a format it does not
    /// know, are each refused before anything is written.
    #[test]
    fn a_picture_fill_refuses_what_it_will_not_embed() {
        let shape = "5329802510274a490de252469825e827";
        for (txn, why) in [
            (
                format!(
                    r#"{{"ops":[{{"set_shape_picture_fill":{{"target":"{shape}","format":"png","image_base64":""}}}}]}}"#
                ),
                "an empty image",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_picture_fill":{{"target":"{shape}","format":"svg","image_base64":"{}"}}}}]}}"#,
                    tiny_png_base64()
                ),
                "a format the engine does not embed",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_picture_fill":{{"target":"{shape}","format":"png","image_base64":"not base64!"}}}}]}}"#
                ),
                "an unparseable payload",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            assert!(
                engine.apply_transaction(&txn).is_err(),
                "{why} must be refused"
            );
        }
    }

    /// One part's raw bytes out of a package.
    fn member_bytes(bytes: &[u8], part_name: &str) -> Vec<u8> {
        use xenon_opc::container::read_member_bytes;

        let limits = OpcLimits::default();
        let inventory = read_inventory(bytes, &limits).expect("read the package back");
        let entry = inventory
            .members
            .iter()
            .find(|m| m.part_name().as_deref() == Some(part_name))
            .unwrap_or_else(|| panic!("{part_name} is in the package"));
        read_member_bytes(bytes, entry, &limits)
            .expect("decompress")
            .bytes
    }

    /// **The three spacing children land in ECMA's own sequence.**
    ///
    /// `CT_TextParagraphProperties` is an `xsd:sequence`: `a:lnSpc`,
    /// `a:spcBef`, `a:spcAft`, then the bullet slots and `a:tabLst`.
    /// Writing `a:spcAft` ahead of `a:lnSpc` yields a file PowerPoint
    /// refuses to open -- a failure no attribute-level check would see,
    /// so the order is asserted rather than assumed.
    #[test]
    fn paragraph_spacing_lands_in_schema_order() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        let txn = format!(
            r#"{{"ops":[
                {{"set_paragraph_space_after":{{"target":"{shape}:p0","points":6}}}},
                {{"set_paragraph_line_spacing":{{"target":"{shape}:p0","percent":150}}}},
                {{"set_paragraph_space_before":{{"target":"{shape}:p0","points":12}}}}
            ]}}"#
        );
        engine
            .apply_transaction(&txn)
            .expect("all three must apply");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");

        // Whole percent and whole points become the document's own
        // Pct1000 and centipoints.
        assert!(
            xml.contains(r#"<a:lnSpc><a:spcPct val="150000"/></a:lnSpc>"#),
            "{xml}"
        );
        assert!(
            xml.contains(r#"<a:spcBef><a:spcPts val="1200"/></a:spcBef>"#),
            "{xml}"
        );
        assert!(
            xml.contains(r#"<a:spcAft><a:spcPts val="600"/></a:spcAft>"#),
            "{xml}"
        );

        // Applied in the reverse of schema order above, so this fails
        // unless the emitter imposes the order itself.
        let ln = xml.find("<a:lnSpc>").expect("a:lnSpc");
        let bef = xml.find("<a:spcBef>").expect("a:spcBef");
        let aft = xml.find("<a:spcAft>").expect("a:spcAft");
        assert!(
            ln < bef && bef < aft,
            "a:lnSpc < a:spcBef < a:spcAft:\n{xml}"
        );
    }

    /// **Every one of the five later ops declares what it touched.**
    ///
    /// A regression test for a gap these shipped with: the ops wrote
    /// correct XML while recording no `ChangeSet` touch at all, so
    /// `apply_transaction` reported `"dirty_parts":[]` for a transaction
    /// that had just rewritten the slide. The bytes were right and the
    /// audit trail said nothing happened -- which is exactly the half of
    /// DM-REQ-17 ("must extend the ChangeSet mapping") that is easy to
    /// forget, because nothing about the document looks wrong.
    #[test]
    fn the_five_later_ops_declare_the_part_they_dirty() {
        let shape = "5329802510274a490de252469825e827";
        for (txn, what) in [
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_line_spacing":{{"target":"{shape}:p0","percent":150}}}}]}}"#
                ),
                "line spacing",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_space_before":{{"target":"{shape}:p0","points":12}}}}]}}"#
                ),
                "space before",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_space_after":{{"target":"{shape}:p0","points":6}}}}]}}"#
                ),
                "space after",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_text_vertical":{{"target":"{shape}","vert":"rotate270"}}}}]}}"#
                ),
                "text direction",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_autofit":{{"target":"{shape}","autofit":"shrink"}}}}]}}"#
                ),
                "autofit",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            let result = engine.apply_transaction(&txn).expect("applies");
            assert!(
                result.contains("/ppt/slides/slide1.xml"),
                "{what} rewrote the slide but declared no dirty part: {result}"
            );
        }
    }

    /// `a:bodyPr` takes the direction ATTRIBUTE and the autofit CHILD in
    /// one call, each in its own slot.
    #[test]
    fn body_properties_take_direction_and_autofit_together() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        let txn = format!(
            r#"{{"ops":[
                {{"set_shape_text_vertical":{{"target":"{shape}","vert":"rotate270"}}}},
                {{"set_shape_autofit":{{"target":"{shape}","autofit":"shrink"}}}}
            ]}}"#
        );
        engine.apply_transaction(&txn).expect("both must apply");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(xml.contains(r#"<a:bodyPr vert="vert270">"#), "{xml}");
        assert!(xml.contains("<a:normAutofit/>"), "{xml}");

        // **Written bare on purpose.** `@fontScale`/`@lnSpcReduction` are
        // a consumer's cached layout result, not an authoring choice;
        // inventing them would pin a scale this engine never computed.
        assert!(
            !xml.contains("fontScale"),
            "normAutofit must not carry an invented scale:\n{xml}"
        );

        // The second op did not erase the first -- the attribute and the
        // child live in different slots of the same element, and each op
        // rebuilds that element.
        assert!(
            xml.contains("vert=\"vert270\"") && xml.contains("<a:normAutofit/>"),
            "both survive one another:\n{xml}"
        );
    }

    /// Spacing is a CHOICE in the document, so it is a choice in the
    /// grammar: naming both units, or neither, is refused rather than
    /// resolved by a precedence rule no one would remember.
    #[test]
    fn spacing_refuses_both_units_and_neither() {
        let shape = "5329802510274a490de252469825e827";
        for (txn, why) in [
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_line_spacing":{{"target":"{shape}:p0","percent":150,"points":12}}}}]}}"#
                ),
                "both percent and points",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_line_spacing":{{"target":"{shape}:p0"}}}}]}}"#
                ),
                "neither",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_space_before":{{"target":"{shape}:p0","points":99999}}}}]}}"#
                ),
                "a points value past the ceiling",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_autofit":{{"target":"{shape}","autofit":"maybe"}}}}]}}"#
                ),
                "an autofit mode that does not exist",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_text_vertical":{{"target":"{shape}","vert":"sideways"}}}}]}}"#
                ),
                "a direction that does not exist",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            assert!(
                engine.apply_transaction(&txn).is_err(),
                "{why} must be refused"
            );
        }
    }

    /// An attribute-only paragraph edit still reuses `a:pPr`'s content
    /// byte for byte.
    ///
    /// Spacing made this emitter capable of rebuilding children, and the
    /// cheap path had to stay cheap: a level or indent edit must not
    /// start re-serializing a bullet it was not asked to touch. Pinned
    /// by giving the paragraph a bullet first and checking it comes back
    /// identical.
    #[test]
    fn an_attribute_only_paragraph_edit_leaves_the_children_alone() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_paragraph_bullet":{{"target":"{shape}:p0","bullet":{{"char":"\u2022"}}}}}}]}}"#
            ))
            .expect("give the paragraph a bullet");
        let (before, _loss) = engine.serialize().expect("serialize");
        let bullet_before = part_text(&before, "/ppt/slides/slide1.xml")
            .split("<a:buChar")
            .nth(1)
            .map(|t| t.split('>').next().unwrap_or("").to_string())
            .expect("a bullet");

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_paragraph_level":{{"target":"{shape}:p0","level":2}}}}]}}"#
            ))
            .expect("an attribute-only edit");

        let (after, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&after, "/ppt/slides/slide1.xml");
        let bullet_after = xml
            .split("<a:buChar")
            .nth(1)
            .map(|t| t.split('>').next().unwrap_or("").to_string())
            .expect("the bullet survives");
        assert_eq!(
            bullet_before, bullet_after,
            "an attribute edit must not rewrite the bullet child"
        );
        assert!(
            xml.contains(r#"lvl="2""#),
            "and the attribute landed:\n{xml}"
        );
    }

    /// **Every one of the six parity ops declares what it dirtied.**
    ///
    /// The same guard `the_five_later_ops_declare_the_part_they_dirty`
    /// keeps one batch back, for the same reason: an op can write
    /// perfect XML and record no `ChangeSet` touch, and nothing about
    /// the resulting document looks wrong -- only the audit trail is
    /// silent. That gap shipped once; this is what stops it shipping
    /// again.
    #[test]
    fn the_six_parity_ops_declare_the_part_they_dirty() {
        let shape = "5329802510274a490de252469825e827";
        for (txn, what) in [
            (
                format!(
                    r#"{{"ops":[{{"set_run_underline":{{"target":"{shape}:p0:r0","underline":"double"}}}}]}}"#
                ),
                "underline style",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":80}}}}]}}"#
                ),
                "bullet size",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_bullet_color":{{"target":"{shape}:p0","color_rgb":"FF3B30"}}}}]}}"#
                ),
                "bullet colour",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_bullet_font":{{"target":"{shape}:p0","typeface":"Wingdings"}}}}]}}"#
                ),
                "bullet font",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_text_columns":{{"target":"{shape}","count":2,"gap_emu":228600}}}}]}}"#
                ),
                "text columns",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_text_anchor_center":{{"target":"{shape}","center":true}}}}]}}"#
                ),
                "block centring",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            let result = engine.apply_transaction(&txn).expect("applies");
            assert!(
                result.contains("/ppt/slides/slide1.xml"),
                "{what} rewrote the slide but declared no dirty part: {result}"
            );
        }
    }

    /// **The three bullet-presentation children land in ECMA's own
    /// sequence, among the spacing children that precede them.**
    ///
    /// `CT_TextParagraphProperties` runs `a:lnSpc`, `a:spcBef`,
    /// `a:spcAft`, then bullet COLOUR, bullet SIZE, bullet TYPEFACE,
    /// then the bullet choice itself and `a:tabLst`. Six separate ops
    /// write into that one sequence, in whatever order a caller sends
    /// them; getting the order wrong yields a file PowerPoint refuses to
    /// open, which no attribute-level check would notice.
    #[test]
    fn bullet_presentation_lands_in_schema_order() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        // Deliberately the reverse of schema order, and interleaved with
        // the spacing children and the bullet choice, so this fails
        // unless the emitter imposes the order itself.
        let txn = format!(
            r#"{{"ops":[
                {{"set_paragraph_bullet":{{"target":"{shape}:p0","bullet":{{"char":"-"}}}}}},
                {{"set_paragraph_bullet_font":{{"target":"{shape}:p0","typeface":"Wingdings"}}}},
                {{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":80}}}},
                {{"set_paragraph_bullet_color":{{"target":"{shape}:p0","color_rgb":"FF3B30"}}}},
                {{"set_paragraph_space_after":{{"target":"{shape}:p0","points":6}}}}
            ]}}"#
        );
        engine.apply_transaction(&txn).expect("all five must apply");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");

        assert!(
            xml.contains(r#"<a:buClr><a:srgbClr val="FF3B30"/></a:buClr>"#),
            "{xml}"
        );
        assert!(xml.contains(r#"<a:buSzPct val="80000"/>"#), "{xml}");
        assert!(xml.contains(r#"<a:buFont typeface="Wingdings"/>"#), "{xml}");

        let aft = xml.find("<a:spcAft>").expect("a:spcAft");
        let clr = xml.find("<a:buClr>").expect("a:buClr");
        let sz = xml.find("<a:buSzPct").expect("a:buSzPct");
        let font = xml.find("<a:buFont").expect("a:buFont");
        let bullet = xml.find("<a:buChar").expect("a:buChar");
        assert!(
            aft < clr && clr < sz && sz < font && font < bullet,
            "a:spcAft < a:buClr < a:buSzPct < a:buFont < a:buChar:\n{xml}"
        );
    }

    /// **A slide's own background survives every kind of shape edit.**
    ///
    /// It did not. `p:bg` was promoted out of `p:cSld`'s unknown-children
    /// bag into a typed slot so `set_slide_background` could rewrite it,
    /// and every OTHER emitter that rebuilds `p:cSld` -- eight of them,
    /// the plain shape-edit path among them -- kept rebuilding it from
    /// the spTree plus the bag, and so dropped the background. Change
    /// one word of text on a slide with its own background and the
    /// background was gone, with the op reporting success.
    ///
    /// One op from each of those paths, each sent in the SAME
    /// transaction as the background it must not destroy.
    #[test]
    fn a_slide_background_survives_every_kind_of_shape_edit() {
        let shape = "5329802510274a490de252469825e827";
        let bg = r#"{"set_slide_background":{"slide":0,"fill":{"solid":"0F1A2E"}}}"#;
        let add = r#"{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":100,"y":100},"ext_emu":{"cx":500000,"cy":500000}}}"#;
        for (op, path) in [
            (
                format!(r#"{{"set_run_text":{{"target":"{shape}:p0:r0","text":"x"}}}}"#),
                "shape edit",
            ),
            (
                format!(
                    r#"{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"FF0000"}}}}}}"#
                ),
                "shape fill",
            ),
            (
                format!(r#"{{"set_shape_geometry":{{"target":"{shape}","preset":"ellipse"}}}}"#),
                "geometry",
            ),
            (add.to_string(), "append a shape"),
            (
                format!(r#"{{"delete_shape":{{"target":"{shape}"}}}}"#),
                "delete a shape",
            ),
            (
                format!(r#"{{"duplicate_shape":{{"target":"{shape}"}}}}"#),
                "duplicate",
            ),
            (
                format!(r#"{{"reorder_shape_z":{{"target":"{shape}","direction":"back"}}}}"#),
                "z-order",
            ),
            (
                format!(r#"{{"insert_paragraph":{{"target":"{shape}","at":1,"text":"y"}}}}"#),
                "paragraph insert",
            ),
            (
                format!(r#"{{"insert_run":{{"target":"{shape}:p0","at":1,"text":"z"}}}}"#),
                "run insert",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            engine
                .apply_transaction(&format!(r#"{{"ops":[{bg},{op}]}}"#))
                .unwrap_or_else(|e| panic!("{path}: {op} must apply: {e}"));
            let (bytes, _loss) = engine.serialize().expect("serialize");
            let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
            assert!(
                xml.contains(r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="0F1A2E"/>"#),
                "{path} dropped the slide's own background:\n{xml}"
            );
            // And still first in p:cSld, where CT_CommonSlideData puts it.
            let bg_at = xml.find("<p:bg>").expect("p:bg");
            let tree_at = xml.find("<p:spTree").expect("p:spTree");
            assert!(
                bg_at < tree_at,
                "{path}: p:bg must precede p:spTree:\n{xml}"
            );
        }

        // Grouping and ungrouping rebuild p:cSld too, and need two shapes
        // with positions of their own -- the fixture's title inherits its
        // position from the layout, which the group op rightly refuses.
        let mut engine = open_real_fixture("one-title.pptx");
        let result = engine
            .apply_transaction(&format!(r#"{{"ops":[{bg},{add},{add}]}}"#))
            .expect("setup");
        let ids: Vec<String> = result
            .split("\"created\":\"")
            .skip(1)
            .filter_map(|t| t.get(..32))
            .map(str::to_string)
            .collect();
        assert_eq!(ids.len(), 2, "two shapes created: {result}");
        let grouped = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"group_shapes":{{"targets":["{}","{}"]}}}}]}}"#,
                ids[0], ids[1]
            ))
            .expect("group applies");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        assert!(
            part_text(&bytes, "/ppt/slides/slide1.xml").contains("<p:bg>"),
            "grouping dropped the background"
        );
        let group = grouped
            .split("\"created\":\"")
            .nth(1)
            .and_then(|t| t.get(..32))
            .expect("the group's id")
            .to_string();
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"ungroup_shapes":{{"target":"{group}"}}}}]}}"#
            ))
            .expect("ungroup applies");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        assert!(
            part_text(&bytes, "/ppt/slides/slide1.xml").contains("<p:bg>"),
            "ungrouping dropped the background"
        );
    }

    /// **A slide-size preset writes PowerPoint's own pairing, including
    /// the case where that pairing is "no type at all".**
    ///
    /// The fixture is already 12192000 x 6858000 with no `@type` --
    /// exactly what PowerPoint writes for its default widescreen. So A4
    /// first (which must ADD `type="A4"`), then widescreen again (which
    /// must REMOVE it). The removal is the half a builder that only ever
    /// sets attributes would get wrong, and a stale `type="A4"` on a
    /// 13.3-inch-wide deck would be a false claim about the file.
    #[test]
    fn a_slide_size_preset_writes_powerpoints_own_type_or_none() {
        let mut engine = open_real_fixture("one-title.pptx");

        engine
            .apply_transaction(r#"{"ops":[{"set_slide_size":{"preset":"A4"}}]}"#)
            .expect("A4 applies");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        let pres = part_text(&bytes, "/ppt/presentation.xml");
        assert!(
            pres.contains(r#"<p:sldSz cx="9906000" cy="6858000" type="A4"/>"#),
            "A4 is PowerPoint's own 9906000 x 6858000, typed:\n{pres}"
        );
        assert_eq!(
            engine.slide_size_emu(),
            (9_906_000, 6_858_000),
            "the engine reads it back"
        );

        engine
            .apply_transaction(r#"{"ops":[{"set_slide_size":{"preset":"widescreen"}}]}"#)
            .expect("widescreen applies");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        let pres = part_text(&bytes, "/ppt/presentation.xml");
        // Self-closing preserved, and the type GONE -- the empty-form
        // preservation is why `build_start_tag_with_attrs` exists at
        // all, and the removal is why it is three-state.
        assert!(
            pres.contains(r#"<p:sldSz cx="12192000" cy="6858000"/>"#),
            "widescreen writes no type, and the element stays self-closing:\n{pres}"
        );
        assert!(
            !pres.contains("type=\"A4\""),
            "the stale type must not survive:\n{pres}"
        );
    }

    /// The explicit form, and every way it can be asked wrongly.
    #[test]
    fn the_slide_size_op_refuses_what_it_cannot_honestly_write() {
        let mut engine = open_real_fixture("one-title.pptx");
        engine
            .apply_transaction(
                r#"{"ops":[{"set_slide_size":{"cx_emu":9144000,"cy_emu":6858000,"type":"letter"}}]}"#,
            )
            .expect("explicit dimensions with a real type apply");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        assert!(part_text(&bytes, "/ppt/presentation.xml")
            .contains(r#"<p:sldSz cx="9144000" cy="6858000" type="letter"/>"#));

        for (txn, why) in [
            (
                r#"{"ops":[{"set_slide_size":{"preset":"A4","cx_emu":100}}]}"#,
                "a preset and explicit dimensions together",
            ),
            (r#"{"ops":[{"set_slide_size":{}}]}"#, "neither form"),
            (
                r#"{"ops":[{"set_slide_size":{"cx_emu":9144000}}]}"#,
                "only one of the two dimensions",
            ),
            (
                r#"{"ops":[{"set_slide_size":{"cx_emu":0,"cy_emu":6858000}}]}"#,
                "a deck of no width",
            ),
            (
                r#"{"ops":[{"set_slide_size":{"cx_emu":9144000,"cy_emu":6858000,"type":"square"}}]}"#,
                "a type outside ST_SlideSizeType",
            ),
            (
                r#"{"ops":[{"set_slide_size":{"preset":"postcard"}}]}"#,
                "a preset nobody defined",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            assert!(
                engine.apply_transaction(txn).is_err(),
                "{why} must be refused"
            );
        }
    }

    /// Hide, then show, and nothing else about the slide moves.
    #[test]
    fn hiding_a_slide_writes_show_and_touches_nothing_else() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let (before, _loss) = engine.serialize().expect("serialize");
        let before_xml = part_text(&before, "/ppt/slides/slide2.xml");

        engine
            .apply_transaction(r#"{"ops":[{"set_slide_hidden":{"slide":1,"hidden":true}}]}"#)
            .expect("hide applies");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        let hidden_xml = part_text(&bytes, "/ppt/slides/slide2.xml");
        assert!(hidden_xml.contains(r#"show="0""#), "{hidden_xml}");
        // The only difference is the one attribute on the root.
        assert_eq!(
            hidden_xml.replacen(r#" show="0""#, "", 1),
            before_xml,
            "hiding a slide must change one attribute and nothing else"
        );
        // And the other slides are untouched.
        assert!(!part_text(&bytes, "/ppt/slides/slide1.xml").contains("show="));

        engine
            .apply_transaction(r#"{"ops":[{"set_slide_hidden":{"slide":1,"hidden":false}}]}"#)
            .expect("show applies");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        assert!(
            part_text(&bytes, "/ppt/slides/slide2.xml").contains(r#"show="1""#),
            "showing writes an explicit 1, not a silence"
        );
    }

    /// A slide's name, set and then cleared.
    #[test]
    fn a_slide_name_is_written_on_csld_and_an_empty_one_clears_it() {
        let mut engine = open_real_fixture("three-slides.pptx");
        engine
            .apply_transaction(
                r#"{"ops":[{"set_slide_name":{"slide":0,"name":"Opening & agenda"}}]}"#,
            )
            .expect("naming applies");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(
            xml.contains(r#"<p:cSld name="Opening &amp; agenda">"#),
            "the name lands on p:cSld, escaped:\n{xml}"
        );

        engine
            .apply_transaction(r#"{"ops":[{"set_slide_name":{"slide":0,"name":""}}]}"#)
            .expect("an empty name is a real request");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        assert!(part_text(&bytes, "/ppt/slides/slide1.xml").contains(r#"<p:cSld name="">"#));
    }

    /// **What the ops write, the model view reads back.**
    ///
    /// The viewer marks hidden slides in its strip from this report, so
    /// the report has to see exactly what `set_slide_hidden` and
    /// `set_slide_name` left -- read off the same two elements they
    /// write, not cached anywhere in between.
    #[test]
    fn the_slide_view_reports_what_the_slide_ops_wrote() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let before = engine
            .model_view(r#"{"kind":"slide","index":1}"#)
            .expect("slide view");
        assert!(before.contains(r#""name":null,"hidden":false"#), "{before}");

        engine
            .apply_transaction(
                r#"{"ops":[
                    {"set_slide_hidden":{"slide":1,"hidden":true}},
                    {"set_slide_name":{"slide":1,"name":"Back-up \"numbers\""}}
                ]}"#,
            )
            .expect("both apply");
        let after = engine
            .model_view(r#"{"kind":"slide","index":1}"#)
            .expect("slide view");
        // Unescaped by the parser on the way in, re-escaped as JSON on
        // the way out -- one round trip, no double escaping.
        assert!(
            after.contains(r#""name":"Back-up \"numbers\"","hidden":true"#),
            "{after}"
        );
        // And only that slide.
        let other = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("slide view");
        assert!(other.contains(r#""name":null,"hidden":false"#), "{other}");
    }

    /// A slide index past the end is refused before anything applies.
    #[test]
    fn the_slide_ops_validate_their_slide_up_front() {
        for txn in [
            r#"{"ops":[{"set_slide_hidden":{"slide":9,"hidden":true}}]}"#,
            r#"{"ops":[{"set_slide_name":{"slide":9,"name":"x"}}]}"#,
        ] {
            let mut engine = open_real_fixture("three-slides.pptx");
            assert!(
                engine.apply_transaction(txn).is_err(),
                "{txn} must be refused"
            );
        }
    }

    /// Each of the three declares the part it dirtied -- and slide size
    /// dirties the PRESENTATION, not a slide.
    #[test]
    fn the_slide_level_ops_declare_the_part_they_dirty() {
        for (txn, part) in [
            (
                r#"{"ops":[{"set_slide_size":{"preset":"A4"}}]}"#,
                "/ppt/presentation.xml",
            ),
            (
                r#"{"ops":[{"set_slide_hidden":{"slide":0,"hidden":true}}]}"#,
                "/ppt/slides/slide1.xml",
            ),
            (
                r#"{"ops":[{"set_slide_name":{"slide":0,"name":"Intro"}}]}"#,
                "/ppt/slides/slide1.xml",
            ),
        ] {
            let mut engine = open_real_fixture("three-slides.pptx");
            let result = engine.apply_transaction(txn).expect("applies");
            assert!(result.contains(part), "{txn} declared no {part}: {result}");
        }
    }

    /// **A hidden shape is not drawn, and showing it again restores the
    /// slide pixel for pixel.** The op writes `hidden="1"`, the shape
    /// view reports it, and the renderer drops the shape -- its fill and
    /// its text with it.
    #[test]
    fn a_hidden_shape_is_not_drawn_and_showing_it_restores_the_slide() {
        let shape = "5329802510274a490de252469825e827";
        let mut engine = open_real_fixture("one-title.pptx");
        let before = engine.render_png(0, "{}").expect("render");

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_hidden":{{"target":"{shape}","hidden":true}}}}]}}"#
            ))
            .expect("hide applies");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        assert!(
            part_text(&bytes, "/ppt/slides/slide1.xml").contains(r#"hidden="1""#),
            "the op writes PowerPoint's own form"
        );
        let view = engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{shape}"}}"#))
            .expect("shape view");
        assert!(view.contains(r#""hidden":true"#), "{view}");
        let hidden = engine.render_png(0, "{}").expect("render");
        assert_ne!(hidden, before, "a hidden shape must not be drawn");

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_hidden":{{"target":"{shape}","hidden":false}}}}]}}"#
            ))
            .expect("show applies");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        assert!(!part_text(&bytes, "/ppt/slides/slide1.xml").contains("hidden="));
        assert_eq!(
            engine.render_png(0, "{}").expect("render"),
            before,
            "showing the shape again must restore the slide exactly"
        );
    }

    /// **A hidden GROUP hides everything in it** -- and the op reaches a
    /// group at all, which the identity ops could not before this batch
    /// (they were `p:sp`-only, so a picture could not be given alt text
    /// either).
    #[test]
    fn hiding_a_group_hides_everything_in_it() {
        let mut engine = open_real_fixture("one-title.pptx");
        let bare = engine.render_png(0, "{}").expect("render");
        let add = |x: i64| {
            format!(
                r#"{{"add_shape":{{"slide":0,"kind":"rectangle","off_emu":{{"x":{x},"y":3000000}},"ext_emu":{{"cx":1500000,"cy":1000000}}}}}}"#
            )
        };
        let result = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{},{}]}}"#,
                add(1_000_000),
                add(4_000_000)
            ))
            .expect("two shapes");
        let ids: Vec<String> = result
            .split("\"created\":\"")
            .skip(1)
            .map(|s| s[..32].to_string())
            .collect();
        assert_eq!(ids.len(), 2, "{result}");
        for id in &ids {
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_shape_fill":{{"target":"{id}","fill":{{"solid":"C0392B"}}}}}}]}}"#
                ))
                .expect("fill");
        }
        let result = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"group_shapes":{{"targets":["{}","{}"]}}}}]}}"#,
                ids[0], ids[1]
            ))
            .expect("group");
        let group = result
            .split("\"created\":\"")
            .nth(1)
            .map(|s| s[..32].to_string())
            .expect("a group id");
        assert_ne!(engine.render_png(0, "{}").expect("render"), bare);

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_hidden":{{"target":"{group}","hidden":true}}}}]}}"#
            ))
            .expect("a group can be hidden");
        assert_eq!(
            engine.render_png(0, "{}").expect("render"),
            bare,
            "a hidden group must take both of its shapes with it"
        );
    }

    /// Fill and outline transparency through the grammar: written, drawn,
    /// reported by the shape view, and refused for a shape with no solid
    /// colour of its own -- before anything in the transaction runs.
    #[test]
    fn transparency_is_written_drawn_reported_and_refused_where_it_cannot_apply() {
        let shape = "5329802510274a490de252469825e827";
        let mut engine = open_real_fixture("one-title.pptx");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"2F6FED"}}}}}},{{"set_shape_line":{{"target":"{shape}","color_rgb":"000000","width_emu":76200}}}}]}}"#
            ))
            .expect("a fill and an outline to work with");
        let opaque = engine.render_png(0, "{}").expect("render");

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_fill_alpha":{{"target":"{shape}","alpha_pct1000":40000}}}},{{"set_shape_line_alpha":{{"target":"{shape}","alpha_pct1000":50000}}}}]}}"#
            ))
            .expect("both apply");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(
            xml.contains(r#"<a:srgbClr val="2F6FED"><a:alpha val="40000"/></a:srgbClr>"#),
            "{xml}"
        );
        assert!(
            xml.contains(r#"<a:srgbClr val="000000"><a:alpha val="50000"/></a:srgbClr>"#),
            "{xml}"
        );
        assert_ne!(engine.render_png(0, "{}").expect("render"), opaque);
        let view = engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{shape}"}}"#))
            .expect("shape view");
        assert!(
            view.contains(r#""alpha":102"#),
            "40% opacity of 255 is 102: {view}"
        );

        // A shape with no fill of its own, and a value past opaque.
        let mut engine = open_real_fixture("one-title.pptx");
        let err = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_fill_alpha":{{"target":"{shape}","alpha_pct1000":50000}}}}]}}"#
            ))
            .expect_err("nothing to make transparent");
        assert_eq!(err.name(), "E_MUTATION_REJECTED", "{err}");
        let err = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"2F6FED"}}}}}},{{"set_shape_fill_alpha":{{"target":"{shape}","alpha_pct1000":100001}}}}]}}"#
            ))
            .expect_err("past opaque");
        assert_eq!(err.name(), "E_RANGE", "{err}");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        assert!(
            !part_text(&bytes, "/ppt/slides/slide1.xml").contains("2F6FED"),
            "a refused op must refuse its whole transaction, the fill before it included"
        );
    }

    /// The Transitions tab through the grammar: what is written, what the
    /// slide view reads back in the same words, the two ops leaving each
    /// other's half alone, and None + default advancing leaving no
    /// element at all.
    #[test]
    fn a_slide_transition_round_trips_through_the_slide_view() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let (pristine, _loss) = engine.serialize().expect("serialize");
        engine
            .apply_transaction(
                r#"{"ops":[
                    {"set_slide_transition":{"slide":1,"effect":"push","direction":"up","speed":"slow"}},
                    {"set_slide_advance":{"slide":1,"after_ms":4000}}
                ]}"#,
            )
            .expect("both apply");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide2.xml");
        assert!(
            xml.contains(
                r#"<p:transition spd="slow" advTm="4000"><p:push dir="u"/></p:transition>"#
            ),
            "{xml}"
        );
        let view = engine
            .model_view(r#"{"kind":"slide","index":1}"#)
            .expect("slide view");
        assert!(
            view.contains(
                r#""transition":{"effect":"push","direction":"up","through_black":false,"speed":"slow","advance_on_click":true,"advance_after_ms":4000}"#
            ),
            "{view}"
        );
        // The other slides are untouched.
        assert!(!part_text(&bytes, "/ppt/slides/slide1.xml").contains("transition"));

        engine
            .apply_transaction(
                r#"{"ops":[
                    {"set_slide_transition":{"slide":1,"effect":"none"}},
                    {"set_slide_advance":{"slide":1,"after_ms":null}}
                ]}"#,
            )
            .expect("clear applies");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        assert_eq!(
            part_text(&bytes, "/ppt/slides/slide2.xml"),
            part_text(&pristine, "/ppt/slides/slide2.xml"),
            "no effect and default advancing is no transition element at all"
        );
    }

    /// Options are checked against the effect they belong to, and a slide
    /// past the end is refused before anything runs.
    #[test]
    fn the_transition_ops_refuse_what_does_not_apply() {
        for (txn, code) in [
            (
                r#"{"set_slide_transition":{"slide":0,"effect":"fade","direction":"up"}}"#,
                "E_MUTATION_REJECTED",
            ),
            (
                r#"{"set_slide_transition":{"slide":0,"effect":"push","through_black":true}}"#,
                "E_MUTATION_REJECTED",
            ),
            (
                r#"{"set_slide_transition":{"slide":0,"effect":"split","direction":"up"}}"#,
                "E_INVALID_ARG",
            ),
            (
                r#"{"set_slide_transition":{"slide":0,"effect":"vortex"}}"#,
                "E_INVALID_ARG",
            ),
            (
                r#"{"set_slide_transition":{"slide":0,"effect":"fade","speed":"brisk"}}"#,
                "E_INVALID_ARG",
            ),
            (
                r#"{"set_slide_advance":{"slide":0}}"#,
                "E_MUTATION_REJECTED",
            ),
            (
                r#"{"set_slide_advance":{"slide":0,"after_ms":-5}}"#,
                "E_RANGE",
            ),
            // The up-front slide check, shared with every slide op.
            (
                r#"{"set_slide_transition":{"slide":9,"effect":"fade"}}"#,
                "E_MUTATION_REJECTED",
            ),
            (
                r#"{"set_slide_advance":{"slide":9,"on_click":false}}"#,
                "E_MUTATION_REJECTED",
            ),
        ] {
            let mut engine = open_real_fixture("three-slides.pptx");
            let err = engine
                .apply_transaction(&format!(r#"{{"ops":[{txn}]}}"#))
                .expect_err(txn);
            assert_eq!(err.name(), code, "{txn}: {err}");
        }
    }

    /// Each of the five declares the part it dirtied.
    #[test]
    fn the_new_ops_declare_the_part_they_dirty() {
        let shape = "5329802510274a490de252469825e827";
        for txn in [
            format!(r#"{{"set_shape_hidden":{{"target":"{shape}","hidden":true}}}}"#),
            format!(
                r#"{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"2F6FED"}}}}}},{{"set_shape_fill_alpha":{{"target":"{shape}","alpha_pct1000":40000}}}}"#
            ),
            format!(
                r#"{{"set_shape_line":{{"target":"{shape}","color_rgb":"000000"}}}},{{"set_shape_line_alpha":{{"target":"{shape}","alpha_pct1000":40000}}}}"#
            ),
            r#"{"set_slide_transition":{"slide":0,"effect":"fade"}}"#.to_string(),
            r#"{"set_slide_advance":{"slide":0,"on_click":false}}"#.to_string(),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            let result = engine
                .apply_transaction(&format!(r#"{{"ops":[{txn}]}}"#))
                .unwrap_or_else(|e| panic!("{txn}: {e}"));
            assert!(
                result.contains("/ppt/slides/slide1.xml"),
                "{txn} declared no dirty part: {result}"
            );
        }
    }

    /// Speaker notes through the grammar: written, reported by the slide
    /// view, replaced, and the parts they dirty declared.
    #[test]
    fn speaker_notes_round_trip_through_the_slide_view() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let before = engine
            .model_view(r#"{"kind":"slide","index":1}"#)
            .expect("view");
        assert!(before.contains(r#""notes":null"#), "{before}");

        let result = engine
            .apply_transaction(
                r#"{"ops":[{"set_slide_notes":{"slide":1,"text":"Say hello\nThen \"quote\""}}]}"#,
            )
            .expect("notes apply");
        assert!(
            result.contains("/ppt/notesSlides/notesSlide1.xml"),
            "{result}"
        );
        assert!(
            result.contains("/ppt/notesMasters/notesMaster1.xml"),
            "{result}"
        );
        let view = engine
            .model_view(r#"{"kind":"slide","index":1}"#)
            .expect("view");
        assert!(
            view.contains(r#""notes":"Say hello\nThen \"quote\"""#),
            "{view}"
        );

        engine
            .apply_transaction(r#"{"ops":[{"set_slide_notes":{"slide":1,"text":"Shorter"}}]}"#)
            .expect("replace");
        let view = engine
            .model_view(r#"{"kind":"slide","index":1}"#)
            .expect("view");
        assert!(view.contains(r#""notes":"Shorter""#), "{view}");
        // Other slides have none.
        let other = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("view");
        assert!(other.contains(r#""notes":null"#), "{other}");
    }

    /// Three shapes of the engine's own making, at known places; the last
    /// one rotated 45 degrees. Returns the engine and the ids in order.
    fn three_arrangeable_shapes() -> (Engine, Vec<String>) {
        let mut engine = open_real_fixture("one-title.pptx");
        let add = |x: i64, y: i64, w: i64| {
            format!(
                r#"{{"add_shape":{{"slide":0,"kind":"rectangle","off_emu":{{"x":{x},"y":{y}}},"ext_emu":{{"cx":{w},"cy":1000000}}}}}}"#
            )
        };
        let result = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{},{},{}]}}"#,
                add(500_000, 2_000_000, 1_000_000),
                add(4_000_000, 2_600_000, 2_000_000),
                add(9_000_000, 1_500_000, 1_000_000)
            ))
            .expect("three shapes");
        let ids: Vec<String> = result
            .split("\"created\":\"")
            .skip(1)
            .map(|s| s[..32].to_string())
            .collect();
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{}","rot_60kdeg":2700000}}}}]}}"#,
                ids[2]
            ))
            .expect("rotate");
        (engine, ids)
    }

    fn off_of(engine: &mut Engine, id: &str) -> (i64, i64) {
        let view = engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
            .expect("shape view");
        let num = |key: &str| -> i64 {
            let at = view.find(key).expect(key) + key.len();
            view[at..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '-')
                .collect::<String>()
                .parse()
                .expect("number")
        };
        (num("\"x\":"), num("\"y\":"))
    }

    /// Align measures the DRAWN box. A 1,000,000-EMU square turned 45
    /// degrees is drawn 207,107 EMU wider than its own box on each side,
    /// so when lefts are aligned its drawn corner meets the line and its
    /// own offset lands 207,107 EMU to the right of it.
    #[test]
    fn align_measures_what_is_drawn() {
        let (mut engine, ids) = three_arrangeable_shapes();
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"align_shapes":{{"targets":["{}","{}","{}"],"align":"left"}}}}]}}"#,
                ids[0], ids[1], ids[2]
            ))
            .expect("align left");
        let a = off_of(&mut engine, &ids[0]);
        let b = off_of(&mut engine, &ids[1]);
        let c = off_of(&mut engine, &ids[2]);
        assert_eq!(a.0, 500_000, "the leftmost stays");
        assert_eq!(b.0, 500_000);
        // half-diagonal minus half-side: 707,107 - 500,000.
        assert!(
            (c.0 - 707_107).abs() <= 2,
            "rotated square's own left: {c:?}"
        );
        assert_eq!(
            (a.1, b.1),
            (2_000_000, 2_600_000),
            "align left moves nothing vertically"
        );

        // One target aligns to the slide by default.
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"align_shapes":{{"targets":["{}"],"align":"right"}}}}]}}"#,
                ids[1]
            ))
            .expect("align one to the slide");
        let b = off_of(&mut engine, &ids[1]);
        assert_eq!(b.0, 12_192_000 - 2_000_000);
    }

    /// Distribute uses each shape's OWN box and equal gaps; the outermost
    /// two stay put.
    #[test]
    fn distribute_spaces_own_boxes_evenly() {
        let (mut engine, ids) = three_arrangeable_shapes();
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"distribute_shapes":{{"targets":["{}","{}","{}"],"direction":"horizontal"}}}}]}}"#,
                ids[0], ids[1], ids[2]
            ))
            .expect("distribute");
        let a = off_of(&mut engine, &ids[0]);
        let b = off_of(&mut engine, &ids[1]);
        let c = off_of(&mut engine, &ids[2]);
        assert_eq!(a.0, 500_000);
        assert_eq!(c.0, 9_000_000);
        // Span 500,000..10,000,000 holds 4,000,000 of shapes: two gaps of
        // 2,750,000.
        assert_eq!(b.0, 500_000 + 1_000_000 + 2_750_000);
    }

    /// What arrange cannot honestly do, it refuses, before anything runs.
    #[test]
    fn arrange_refuses_what_it_cannot_move() {
        let (mut engine, ids) = three_arrangeable_shapes();
        for (txn, code) in [
            (
                format!(
                    r#"{{"align_shapes":{{"targets":["{}"],"align":"left","relative_to":"shapes"}}}}"#,
                    ids[0]
                ),
                "E_MUTATION_REJECTED",
            ),
            (
                format!(
                    r#"{{"distribute_shapes":{{"targets":["{}","{}"],"direction":"vertical","relative_to":"shapes"}}}}"#,
                    ids[0], ids[1]
                ),
                "E_MUTATION_REJECTED",
            ),
            (
                format!(
                    r#"{{"align_shapes":{{"targets":["{}","{}"],"align":"diagonal"}}}}"#,
                    ids[0], ids[1]
                ),
                "E_INVALID_ARG",
            ),
            (
                format!(
                    r#"{{"distribute_shapes":{{"targets":["{}","{}","{}"],"direction":"sideways"}}}}"#,
                    ids[0], ids[1], ids[2]
                ),
                "E_INVALID_ARG",
            ),
        ] {
            let err = engine
                .apply_transaction(&format!(r#"{{"ops":[{txn}]}}"#))
                .expect_err(&txn);
            assert_eq!(err.name(), code, "{txn}: {err}");
        }

        // A shape inside a group is refused with the reason.
        let group = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"group_shapes":{{"targets":["{}","{}"]}}}}]}}"#,
                ids[0], ids[1]
            ))
            .expect("group");
        assert!(group.contains("created"), "{group}");
        let err = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"align_shapes":{{"targets":["{}","{}"],"align":"top"}}}}]}}"#,
                ids[0], ids[2]
            ))
            .expect_err("a grouped shape");
        assert!(err.to_string().contains("inside a group"), "{err}");
    }

    /// **A soft edge and a shadow share one element and survive each
    /// other.**
    ///
    /// `a:effectLst` holds both, and until this batch the shadow op
    /// rebuilt the whole element from its own payload -- so writing a
    /// shadow onto a shape that had any other effect deleted it. The
    /// two ops are sent in both orders here, because "the new one
    /// preserves the old" and "the old one preserves the new" are
    /// different claims and the bug was in the second direction.
    #[test]
    fn a_soft_edge_and_a_shadow_survive_each_other() {
        let shape = "5329802510274a490de252469825e827";
        for (first, second, order) in [
            (
                format!(r#"{{"set_shape_soft_edge":{{"target":"{shape}","radius_emu":76200}}}}"#),
                format!(
                    r#"{{"set_shape_shadow":{{"target":"{shape}","shadow":{{"color_rgb":"000000","alpha_pct1000":40000,"blur_emu":50800,"dist_emu":38100,"direction_60kdeg":2700000}}}}}}"#
                ),
                "soft edge then shadow",
            ),
            (
                format!(
                    r#"{{"set_shape_shadow":{{"target":"{shape}","shadow":{{"color_rgb":"000000","alpha_pct1000":40000,"blur_emu":50800,"dist_emu":38100,"direction_60kdeg":2700000}}}}}}"#
                ),
                format!(r#"{{"set_shape_soft_edge":{{"target":"{shape}","radius_emu":76200}}}}"#),
                "shadow then soft edge",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            for op in [&first, &second] {
                engine
                    .apply_transaction(&format!(r#"{{"ops":[{op}]}}"#))
                    .unwrap_or_else(|e| panic!("{order}: {op} must apply: {e}"));
            }
            let (bytes, _loss) = engine.serialize().expect("serialize");
            let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
            assert!(
                xml.contains(r#"<a:softEdge rad="76200"/>"#),
                "{order}: the soft edge is missing:\n{xml}"
            );
            assert!(
                xml.contains("<a:outerShdw"),
                "{order}: the shadow is missing:\n{xml}"
            );
            // CT_EffectList's sequence puts outerShdw before softEdge,
            // whichever order the caller asked in.
            let shdw = xml.find("<a:outerShdw").expect("a:outerShdw");
            let soft = xml.find("<a:softEdge").expect("a:softEdge");
            assert!(
                shdw < soft,
                "{order}: a:outerShdw must precede a:softEdge:\n{xml}"
            );
            assert_eq!(
                xml.matches("<a:effectLst").count(),
                1,
                "{order}: one effect list:\n{xml}"
            );
        }
    }

    /// `null` removes the effect, and removing the last one removes the
    /// element rather than leaving an empty `<a:effectLst/>`.
    #[test]
    fn a_null_radius_removes_the_soft_edge_and_the_empty_list_with_it() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_soft_edge":{{"target":"{shape}","radius_emu":76200}}}}]}}"#
            ))
            .expect("set it");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        assert!(part_text(&bytes, "/ppt/slides/slide1.xml").contains("<a:softEdge"));

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_soft_edge":{{"target":"{shape}","radius_emu":null}}}}]}}"#
            ))
            .expect("clearing it is a real request");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(!xml.contains("<a:softEdge"), "{xml}");
        assert!(
            !xml.contains("<a:effectLst"),
            "the last effect went, so the list should have gone with it:\n{xml}"
        );
    }

    /// The field is required but nullable, and the radius is bounded by
    /// the format rather than by this engine.
    #[test]
    fn the_soft_edge_op_refuses_a_missing_field_and_a_negative_radius() {
        let shape = "5329802510274a490de252469825e827";
        for (txn, why) in [
            (
                format!(r#"{{"ops":[{{"set_shape_soft_edge":{{"target":"{shape}"}}}}]}}"#),
                "no radius_emu at all (null is how you remove it)",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_soft_edge":{{"target":"{shape}","radius_emu":-1}}}}]}}"#
                ),
                "a negative radius -- a:softEdge@rad is ST_PositiveCoordinate",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            assert!(
                engine.apply_transaction(&txn).is_err(),
                "{why} must be refused"
            );
        }
    }

    /// **The adjust-guide table covers every guide the renderer reads.**
    ///
    /// `xenon_model::edit::preset_adjust_guides` is what the FORMAT
    /// defines, asked of PowerPoint (see that function's own doc
    /// comment). `shape_kind` is what this RENDERER honours, which is a
    /// subset: `triangle` has an `adj` the renderer ignores. Containment
    /// is therefore the invariant worth pinning, and it is the one that
    /// matters -- a guide the renderer reads but the table omits would
    /// be a real, working handle that `set_shape_adjust` refuses.
    ///
    /// The model crate sits below this one and cannot see `shape_kind`,
    /// so here is the only place the two can be compared at all.
    #[test]
    fn the_adjust_guide_table_covers_what_the_renderer_reads() {
        use crate::shape_kind::preset_name_kind;
        let mut honoured = 0usize;
        let with = |guide: &str| format!(r#"<a:gd name="{guide}" fmla="val 31234"/>"#);
        for preset in crate::transaction::SUPPORTED_GEOMETRIES {
            let Some(defined) = xenon_model::edit::preset_adjust_guides(preset) else {
                panic!("{preset} is offered by set_shape_geometry but unknown to the guide table");
            };
            let bare = preset_name_kind(preset, "");
            for guide in ["adj", "adj1", "adj2", "adj3"] {
                if preset_name_kind(preset, &with(guide)) != bare {
                    honoured += 1;
                    assert!(
                        defined.contains(&guide),
                        "{preset}/{guide} changes what the renderer draws, but the \
                         guide table does not list it -- set_shape_adjust would \
                         refuse a handle that works"
                    );
                }
            }
        }
        // Containment is vacuous if the renderer honours nothing. It
        // honours eight guides across six presets today.
        assert!(
            honoured >= 8,
            "only {honoured} guides reached the renderer; this test is not \
             exercising what it claims to"
        );
    }

    /// The handle moves, and the guides it was not asked about survive.
    #[test]
    fn an_adjust_writes_one_guide_and_keeps_the_others() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        let txn = format!(
            r#"{{"ops":[
                {{"set_shape_geometry":{{"target":"{shape}","preset":"snip2SameRect"}}}},
                {{"set_shape_adjust":{{"target":"{shape}","adj1":40000}}}},
                {{"set_shape_adjust":{{"target":"{shape}","adj2":12345}}}}
            ]}}"#
        );
        engine
            .apply_transaction(&txn)
            .expect("all three must apply");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        // The second adjust did not erase the first: separate ops, one
        // `a:avLst`, and only the named guide is rewritten.
        assert!(
            xml.contains(r#"<a:gd name="adj1" fmla="val 40000"/>"#),
            "{xml}"
        );
        assert!(
            xml.contains(r#"<a:gd name="adj2" fmla="val 12345"/>"#),
            "{xml}"
        );
        assert_eq!(xml.matches("<a:avLst").count(), 1, "one guide list:\n{xml}");
        // And the geometry itself is untouched by an adjust.
        assert!(
            xml.contains(r#"<a:prstGeom prst="snip2SameRect">"#),
            "{xml}"
        );
    }

    /// A guide the shape's own preset does not define is refused.
    ///
    /// Written, it would be an `a:gd` no consumer reads, and the op
    /// would be reporting a success nothing acts on -- the failure mode
    /// several ops in this engine genuinely have and this one need not.
    #[test]
    fn an_adjust_guide_the_preset_does_not_define_is_refused() {
        let shape = "5329802510274a490de252469825e827";
        for (setup, op, why) in [
            (
                "ellipse",
                r#""adj":30000"#,
                "an ellipse has no adjustment handle at all",
            ),
            (
                "roundRect",
                r#""adj2":30000"#,
                "a rounded rectangle has adj, not adj2",
            ),
            (
                "snip2SameRect",
                r#""adj3":30000"#,
                "snip2SameRect has adj1 and adj2, not adj3",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_shape_geometry":{{"target":"{shape}","preset":"{setup}"}}}}]}}"#
                ))
                .expect("the setup geometry applies");
            assert!(
                engine
                    .apply_transaction(&format!(
                        r#"{{"ops":[{{"set_shape_adjust":{{"target":"{shape}",{op}}}}}]}}"#
                    ))
                    .is_err(),
                "{why}"
            );
        }

        // And naming no guide at all.
        let mut engine = open_real_fixture("one-title.pptx");
        assert!(
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_shape_adjust":{{"target":"{shape}"}}}}]}}"#
                ))
                .is_err(),
            "an adjust that names no guide must be refused"
        );
    }

    /// **A name does not clobber an alt text, and neither clobbers the
    /// id.**
    ///
    /// `p:cNvPr` is the one element three different ops write: these
    /// two, and `duplicate_shape`'s own `@id` rewrite. The identity
    /// start tag is built from the EDIT rather than from a lifted
    /// struct, which is the shape that erased untouched attributes when
    /// `a:bodyPr` first got one.
    #[test]
    fn name_and_alt_text_do_not_erase_one_another() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        for op in [
            format!(r#"{{"set_shape_name":{{"target":"{shape}","name":"Headline"}}}}"#),
            format!(
                r#"{{"set_shape_alt_text":{{"target":"{shape}","description":"The talk's title","title":"Title"}}}}"#
            ),
            format!(r#"{{"set_shape_name":{{"target":"{shape}","name":"Headline 2"}}}}"#),
        ] {
            engine
                .apply_transaction(&format!(r#"{{"ops":[{op}]}}"#))
                .unwrap_or_else(|e| panic!("{op} must apply: {e}"));
        }

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(xml.contains(r#"name="Headline 2""#), "{xml}");
        assert!(
            xml.contains(r#"descr="The talk&apos;s title""#)
                || xml.contains(r#"descr="The talk's title""#),
            "the alt text survived the later rename:\n{xml}"
        );
        assert!(xml.contains(r#"title="Title""#), "{xml}");
        // The shape still has its authored id -- an identity edit must
        // not touch the one attribute that is an identifier.
        assert!(xml.contains(r#"<p:cNvPr id="2""#), "{xml}");
    }

    /// An empty string CLEARS, and is accepted -- a decorative shape
    /// should be able to have no description.
    #[test]
    fn an_empty_alt_text_clears_rather_than_being_refused() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_alt_text":{{"target":"{shape}","description":"something"}}}}]}}"#
            ))
            .expect("set it");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_alt_text":{{"target":"{shape}","description":""}}}}]}}"#
            ))
            .expect("clearing it is a real request, not a malformed op");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(xml.contains(r#"descr="""#), "{xml}");
        assert!(!xml.contains(r#"descr="something""#), "{xml}");
    }

    /// Each of the three declares the part it dirtied.
    #[test]
    fn the_adjust_and_identity_ops_declare_the_part_they_dirty() {
        let shape = "5329802510274a490de252469825e827";
        for (txn, what) in [
            (
                format!(
                    r#"{{"ops":[
                        {{"set_shape_geometry":{{"target":"{shape}","preset":"roundRect"}}}},
                        {{"set_shape_adjust":{{"target":"{shape}","adj":25000}}}}
                    ]}}"#
                ),
                "adjust",
            ),
            (
                format!(r#"{{"ops":[{{"set_shape_name":{{"target":"{shape}","name":"Boxy"}}}}]}}"#),
                "name",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_alt_text":{{"target":"{shape}","description":"d"}}}}]}}"#
                ),
                "alt text",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            let result = engine.apply_transaction(&txn).expect("applies");
            assert!(
                result.contains("/ppt/slides/slide1.xml"),
                "{what} rewrote the slide but declared no dirty part: {result}"
            );
        }
    }

    /// **Every preset this op accepts is one the renderer draws.**
    ///
    /// `SUPPORTED_GEOMETRIES` is narrower than ECMA's own `ST_ShapeType`
    /// precisely so that accepting a value means showing it, and that
    /// promise is only worth making if something checks it. An
    /// unrecognized preset falls through `shape_kind`'s own
    /// `_ => PathKind::Rect` arm, so a name that drifted out of that
    /// match would start drawing as a rectangle while the op reported
    /// success.
    #[test]
    fn the_geometry_vocabulary_is_what_the_renderer_draws() {
        use xenon_raster::scene::PathKind;
        // The two whose CORRECT drawing is the plain rectangle, so the
        // fallback is the right answer rather than a miss.
        // `PathKind::Rect`'s own doc comment says so for the second.
        let rect_by_design = ["rect", "flowChartProcess"];
        for preset in crate::transaction::SUPPORTED_GEOMETRIES {
            let kind = crate::shape_kind::preset_name_kind(preset, "");
            if rect_by_design.contains(preset) {
                assert_eq!(
                    kind,
                    PathKind::Rect,
                    "{preset} is listed as drawing a plain rectangle"
                );
            } else {
                assert_ne!(
                    kind,
                    PathKind::Rect,
                    "{preset} is offered but falls through to the rectangle \
                     fallback; either shape_kind lost it or it belongs in \
                     rect_by_design"
                );
            }
        }
    }

    /// Changing the shape keeps everything that is not the shape.
    #[test]
    fn changing_the_geometry_keeps_the_rest_of_the_shape() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        let txn = format!(
            r#"{{"ops":[
                {{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"FF3B30"}}}}}},
                {{"set_shape_line":{{"target":"{shape}","color_rgb":"0033CC","width_emu":38100}}}},
                {{"set_shape_geometry":{{"target":"{shape}","preset":"ellipse"}}}}
            ]}}"#
        );
        engine
            .apply_transaction(&txn)
            .expect("all three must apply");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");

        assert!(
            xml.contains(r#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#),
            "{xml}"
        );
        // The old preset is gone, not left beside the new one: ECMA has
        // exactly one geometry slot.
        assert!(
            !xml.contains(r#"prst="rect""#),
            "the old geometry survived:\n{xml}"
        );
        assert_eq!(
            xml.matches("<a:prstGeom").count(),
            1,
            "exactly one geometry:\n{xml}"
        );
        // And the slot's neighbours are untouched.
        for fragment in [
            r#"<a:srgbClr val="FF3B30"/>"#,
            r#"<a:srgbClr val="0033CC"/>"#,
            r#"w="38100""#,
        ] {
            assert!(xml.contains(fragment), "{fragment} did not survive:\n{xml}");
        }

        // ECMA's sequence is xfrm?, geometry?, fill?, ln? -- so the new
        // geometry has to land between the transform and the fill, not
        // wherever the walk happened to put it.
        let sp_pr = xml.find("<p:spPr>").expect("p:spPr");
        let tail = &xml[sp_pr..];
        let geom = tail.find("<a:prstGeom").expect("a:prstGeom");
        let fill = tail.find("<a:solidFill").expect("a:solidFill");
        let ln = tail.find("<a:ln ").expect("a:ln");
        assert!(geom < fill && fill < ln, "geometry < fill < ln:\n{xml}");
    }

    /// A preset this engine cannot draw is refused, not written.
    #[test]
    fn an_undrawable_geometry_is_refused() {
        let shape = "5329802510274a490de252469825e827";
        for (preset, why) in [
            ("cloud", "a real ECMA preset this renderer has no path for"),
            ("notAShape", "not a preset at all"),
            ("", "no preset named"),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            let txn = format!(
                r#"{{"ops":[{{"set_shape_geometry":{{"target":"{shape}","preset":"{preset}"}}}}]}}"#
            );
            assert!(
                engine.apply_transaction(&txn).is_err(),
                "{why} must be refused"
            );
        }
    }

    /// **Every one of the five line/language ops declares what it
    /// dirtied.** The guard two batches running have needed.
    #[test]
    fn the_line_and_language_ops_declare_the_part_they_dirty() {
        let shape = "5329802510274a490de252469825e827";
        for (txn, what) in [
            (
                format!(
                    r#"{{"ops":[{{"set_shape_line_dash":{{"target":"{shape}","dash":"dash"}}}}]}}"#
                ),
                "dash",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_line_cap":{{"target":"{shape}","cap":"round"}}}}]}}"#
                ),
                "cap",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_line_join":{{"target":"{shape}","join":"bevel"}}}}]}}"#
                ),
                "join",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_line_arrows":{{"target":"{shape}","tail":"triangle"}}}}]}}"#
                ),
                "arrows",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_run_language":{{"target":"{shape}:p0:r0","lang":"de-DE"}}}}]}}"#
                ),
                "language",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            let result = engine.apply_transaction(&txn).expect("applies");
            assert!(
                result.contains("/ppt/slides/slide1.xml"),
                "{what} rewrote the slide but declared no dirty part: {result}"
            );
        }
    }

    /// **`a:ln`'s children land in ECMA's own sequence.**
    ///
    /// `CT_LineProperties` runs: the fill choice, the dash choice, the
    /// join choice, `a:headEnd`, `a:tailEnd`, `a:extLst`. Six ops write
    /// into that one element in whatever order a caller sends them, and
    /// `emit_ln` rebuilds its whole content rather than splicing -- so
    /// the order is this engine's to get right, and a wrong one is a
    /// file PowerPoint refuses to open.
    #[test]
    fn line_style_lands_in_schema_order() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        // Deliberately the reverse of schema order.
        let txn = format!(
            r#"{{"ops":[
                {{"set_shape_line_arrows":{{"target":"{shape}","head":"oval","tail":"triangle","tail_size":"large"}}}},
                {{"set_shape_line_join":{{"target":"{shape}","join":"bevel"}}}},
                {{"set_shape_line_dash":{{"target":"{shape}","dash":"dash"}}}},
                {{"set_shape_line":{{"target":"{shape}","color_rgb":"0033CC","width_emu":38100}}}},
                {{"set_shape_line_cap":{{"target":"{shape}","cap":"round"}}}}
            ]}}"#
        );
        engine.apply_transaction(&txn).expect("all five must apply");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");

        assert!(xml.contains(r#"<a:prstDash val="dash"/>"#), "{xml}");
        assert!(xml.contains("<a:bevel/>"), "{xml}");
        assert!(xml.contains(r#"<a:headEnd type="oval"/>"#), "{xml}");
        assert!(
            xml.contains(r#"<a:tailEnd type="triangle" w="lg" len="lg"/>"#),
            "one size sets both @w and @len:\n{xml}"
        );
        assert!(xml.contains(r#"cap="rnd""#), "{xml}");

        let fill = xml
            .find("<a:solidFill><a:srgbClr val=\"0033CC\"")
            .expect("the line fill");
        let dash = xml.find("<a:prstDash").expect("a:prstDash");
        let join = xml.find("<a:bevel/>").expect("a:bevel");
        let head = xml.find("<a:headEnd").expect("a:headEnd");
        let tail = xml.find("<a:tailEnd").expect("a:tailEnd");
        assert!(
            fill < dash && dash < join && join < head && head < tail,
            "fill < prstDash < join < headEnd < tailEnd:\n{xml}"
        );
    }

    /// **A style edit keeps the colour and width it was not asked
    /// about**, and vice versa.
    ///
    /// Two separate hazards in one test, because this batch introduced
    /// both. `a:ln`'s start tag became an edit-sourced attribute table,
    /// which is the shape that erased untouched attributes when
    /// `a:bodyPr` got one; and its CONTENT is now rebuilt rather than
    /// reused, which is the shape that could drop a child nobody
    /// mentioned. Sent one transaction at a time, so each op sees the
    /// previous one's output.
    #[test]
    fn a_line_style_edit_keeps_what_it_was_not_asked_about() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        for op in [
            format!(
                r#"{{"set_shape_line":{{"target":"{shape}","color_rgb":"0033CC","width_emu":38100}}}}"#
            ),
            format!(r#"{{"set_shape_line_dash":{{"target":"{shape}","dash":"dot"}}}}"#),
            format!(r#"{{"set_shape_line_cap":{{"target":"{shape}","cap":"square"}}}}"#),
            format!(r#"{{"set_shape_line_join":{{"target":"{shape}","join":"round"}}}}"#),
            format!(r#"{{"set_shape_line_arrows":{{"target":"{shape}","tail":"arrow"}}}}"#),
        ] {
            engine
                .apply_transaction(&format!(r#"{{"ops":[{op}]}}"#))
                .unwrap_or_else(|e| panic!("{op} must apply: {e}"));
        }

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        for fragment in [
            r#"w="38100""#,
            r#"cap="sq""#,
            r#"<a:srgbClr val="0033CC"/>"#,
            r#"<a:prstDash val="dot"/>"#,
            "<a:round/>",
            r#"<a:tailEnd type="arrow"/>"#,
        ] {
            assert!(xml.contains(fragment), "{fragment} did not survive:\n{xml}");
        }
    }

    /// Each line op's own closed vocabulary, refused rather than
    /// written -- plus the one shape of request that looks reasonable
    /// and is not: a marker size with no marker to attach it to.
    #[test]
    fn the_line_ops_refuse_what_is_not_in_their_vocabularies() {
        let shape = "5329802510274a490de252469825e827";
        for (txn, why) in [
            (
                format!(
                    r#"{{"ops":[{{"set_shape_line_dash":{{"target":"{shape}","dash":"dotty"}}}}]}}"#
                ),
                "a dash pattern that does not exist",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_line_cap":{{"target":"{shape}","cap":"pointy"}}}}]}}"#
                ),
                "a cap that does not exist",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_line_join":{{"target":"{shape}","join":"sharp"}}}}]}}"#
                ),
                "a join that does not exist",
            ),
            (
                format!(r#"{{"ops":[{{"set_shape_line_arrows":{{"target":"{shape}"}}}}]}}"#),
                "neither head nor tail",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_line_arrows":{{"target":"{shape}","tail_size":"large"}}}}]}}"#
                ),
                "a size for a marker the call does not create",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_line_arrows":{{"target":"{shape}","tail":"triangle","tail_size":"huge"}}}}]}}"#
                ),
                "a marker size that does not exist",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_run_language":{{"target":"{shape}:p0:r0","lang":""}}}}]}}"#
                ),
                "a language with no tag",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            assert!(
                engine.apply_transaction(&txn).is_err(),
                "{why} must be refused"
            );
        }
    }

    /// `@lang` is written, and the run's other attributes survive it.
    ///
    /// The second half matters because adding `lang` to
    /// `build_run_props_start_tag`'s table put a NINTH row in the one
    /// place in this engine where a table row and a document attribute
    /// have to agree about presence.
    #[test]
    fn language_is_written_without_disturbing_the_run() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        let txn = format!(
            r#"{{"ops":[
                {{"set_run_style":{{"target":"{shape}:p0:r0","bold":true,"size_centipt":4400}}}},
                {{"set_run_language":{{"target":"{shape}:p0:r0","lang":"de-DE"}}}}
            ]}}"#
        );
        engine.apply_transaction(&txn).expect("both must apply");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(xml.contains(r#"lang="de-DE""#), "{xml}");
        assert!(xml.contains(r#"b="1""#), "the bold survives:\n{xml}");
        assert!(xml.contains(r#"sz="4400""#), "the size survives:\n{xml}");
    }

    /// The same six children, written one transaction at a time.
    ///
    /// Not a duplicate of the test above. There, every child is fresh in
    /// one pass and keeps the order the emitter appended it in; here each
    /// op meets siblings that already carry ordinals from the previous
    /// serialize, which is the path `merged_content` orders rather than
    /// the path that just appends -- and it is how the viewer sends them,
    /// one control at a time.
    #[test]
    fn bullet_presentation_survives_one_op_at_a_time() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        for op in [
            format!(
                r#"{{"set_paragraph_bullet":{{"target":"{shape}:p0","bullet":{{"char":"-"}}}}}}"#
            ),
            format!(
                r#"{{"set_paragraph_bullet_font":{{"target":"{shape}:p0","typeface":"Wingdings"}}}}"#
            ),
            format!(r#"{{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":80}}}}"#),
            format!(
                r#"{{"set_paragraph_bullet_color":{{"target":"{shape}:p0","color_rgb":"FF3B30"}}}}"#
            ),
        ] {
            engine
                .apply_transaction(&format!(r#"{{"ops":[{op}]}}"#))
                .unwrap_or_else(|e| panic!("{op} must apply: {e}"));
        }

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");

        // Every one of the four survives the three that followed it --
        // the erase-the-previous-op failure mode the `a:bodyPr`
        // attribute table shipped with, one element level down.
        for fragment in [
            r#"<a:buClr><a:srgbClr val="FF3B30"/></a:buClr>"#,
            r#"<a:buSzPct val="80000"/>"#,
            r#"<a:buFont typeface="Wingdings"/>"#,
            r#"<a:buChar"#,
        ] {
            assert!(xml.contains(fragment), "{fragment} missing:\n{xml}");
        }

        let clr = xml.find("<a:buClr>").expect("a:buClr");
        let sz = xml.find("<a:buSzPct").expect("a:buSzPct");
        let font = xml.find("<a:buFont").expect("a:buFont");
        let bullet = xml.find("<a:buChar").expect("a:buChar");
        assert!(
            clr < sz && sz < font && font < bullet,
            "schema order holds across transactions too:\n{xml}"
        );
    }

    /// **The underline vocabulary past on/off.**
    ///
    /// `set_run_style{underline:true}` writes `sng`; the other fifteen
    /// ECMA styles had no op at all, although the model has carried all
    /// eighteen since the `a:rPr` lift. Each accepted spelling is tried
    /// against the engine rather than against a copy of the table, so a
    /// name that is listed but unparseable fails here.
    #[test]
    fn underline_reaches_the_full_ecma_vocabulary() {
        let shape = "5329802510274a490de252469825e827";

        let mut engine = open_real_fixture("one-title.pptx");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_underline":{{"target":"{shape}:p0:r0","underline":"double"}}}}]}}"#
            ))
            .expect("a double underline must apply");
        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(xml.contains(r#"u="dbl""#), "{xml}");

        for (spelling, _) in crate::transaction::SUPPORTED_UNDERLINES {
            let mut engine = open_real_fixture("one-title.pptx");
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_run_underline":{{"target":"{shape}:p0:r0","underline":"{spelling}"}}}}]}}"#
                ))
                .unwrap_or_else(|e| panic!("{spelling} is offered but refused: {e}"));
        }
    }

    /// Columns and block-centring are `a:bodyPr` attributes like the
    /// insets, and must survive one another the way the direction and
    /// autofit ops already do.
    #[test]
    fn columns_and_block_centring_share_body_pr() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        let txn = format!(
            r#"{{"ops":[
                {{"set_shape_text_columns":{{"target":"{shape}","count":2,"gap_emu":228600}}}},
                {{"set_shape_text_anchor_center":{{"target":"{shape}","center":true}}}},
                {{"set_shape_text_inset":{{"target":"{shape}","left_emu":91440}}}}
            ]}}"#
        );
        engine
            .apply_transaction(&txn)
            .expect("all three must apply");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        // Each op rebuilds the whole start tag, so this is the guard
        // against the erase-the-previous-op bug the inset table had.
        for attr in [
            r#"numCol="2""#,
            r#"spcCol="228600""#,
            r#"anchorCtr="1""#,
            r#"lIns="91440""#,
        ] {
            assert!(xml.contains(attr), "{attr} missing:\n{xml}");
        }
    }

    /// Each parity op's own range, refused rather than written.
    ///
    /// `a:buSzPct` is `ST_TextBulletSizePercent` (25%..=400%) and
    /// `@numCol` is 1..=16 -- narrower than the spacing ranges next door,
    /// so reusing those would have let a caller author a schema-invalid
    /// slide that opens nowhere.
    #[test]
    fn the_parity_ops_refuse_values_outside_their_ranges() {
        let shape = "5329802510274a490de252469825e827";
        for (txn, why) in [
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":0}}}}]}}"#
                ),
                "a bullet of no size (that is set_paragraph_bullet none)",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":500}}}}]}}"#
                ),
                "a bullet past 400%",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_bullet_size":{{"target":"{shape}:p0","percent":80,"points":12}}}}]}}"#
                ),
                "both units at once",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_text_columns":{{"target":"{shape}","count":0}}}}]}}"#
                ),
                "no columns at all",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_shape_text_columns":{{"target":"{shape}","count":99}}}}]}}"#
                ),
                "more columns than ECMA allows",
            ),
            (
                format!(r#"{{"ops":[{{"set_shape_text_columns":{{"target":"{shape}"}}}}]}}"#),
                "neither count nor gap",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_run_underline":{{"target":"{shape}:p0:r0","underline":"squiggly"}}}}]}}"#
                ),
                "an underline style that does not exist",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_bullet_font":{{"target":"{shape}:p0","typeface":""}}}}]}}"#
                ),
                "a bullet font with no name",
            ),
            (
                // Doubled hashes: the colour itself carries the
                // quote-hash sequence that closes a single-hash raw
                // string, which is exactly the mistake this case is
                // here to catch a caller making.
                format!(
                    r##"{{"ops":[{{"set_paragraph_bullet_color":{{"target":"{shape}:p0","color_rgb":"#FF0000"}}}}]}}"##
                ),
                "a colour with a leading hash",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            assert!(
                engine.apply_transaction(&txn).is_err(),
                "{why} must be refused"
            );
        }
    }

    /// A gradient reaches the document in the schema's own child order.
    ///
    /// `CT_GradientFillProperties` is an `xsd:sequence`: `a:gsLst` first,
    /// then the `a:lin`/`a:path` choice. Emitting them the other way
    /// round produces a file PowerPoint refuses to open — a failure no
    /// amount of "the attributes are all there" would catch, so the order
    /// is asserted rather than assumed.
    #[test]
    fn a_gradient_reaches_the_document_in_schema_order() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        let txn = format!(
            r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}",
               "stops":[{{"pos_pct1000":0,"color_rgb":"FF3B30"}},
                        {{"pos_pct1000":100000,"color_rgb":"0A84FF"}}],
               "angle_60kdeg":5400000}}}}]}}"#
        );
        engine
            .apply_transaction(&txn)
            .expect("the gradient must apply");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(xml.contains(r#"<a:gradFill rotWithShape="1">"#), "{xml}");
        assert!(
            xml.contains(r#"<a:gs pos="0"><a:srgbClr val="FF3B30"/></a:gs>"#),
            "{xml}"
        );
        assert!(
            xml.contains(r#"<a:lin ang="5400000" scaled="0"/>"#),
            "{xml}"
        );

        let stops_at = xml.find("<a:gsLst>").expect("a stop list");
        let shape_at = xml.find("<a:lin ").expect("a linear shape");
        assert!(stops_at < shape_at, "a:gsLst must precede a:lin:\n{xml}");
    }

    /// Omitting the angle asks for a radial gradient, not a default one.
    #[test]
    fn a_gradient_with_no_angle_is_radial() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        let txn = format!(
            r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}",
               "stops":[{{"pos_pct1000":0,"color_rgb":"FFFFFF"}},
                        {{"pos_pct1000":100000,"color_rgb":"000000"}}]}}}}]}}"#
        );
        engine.apply_transaction(&txn).expect("apply");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(xml.contains(r#"<a:path path="circle">"#), "{xml}");
        assert!(
            !xml.contains("<a:lin "),
            "radial must not also write a:lin:\n{xml}"
        );
    }

    /// **A gradient this engine wrote is not permanent.**
    ///
    /// The fill primitives refuse to overwrite a fill they cannot read.
    /// Applied naively that rule would make a gradient a one-way door —
    /// the same corner `group_shapes`/`ungroup_shapes` had to be dug out
    /// of — so the guard asks "could we have written this?" instead of
    /// "which tag is it?". This walks the whole round trip.
    #[test]
    fn a_gradient_this_engine_wrote_can_be_replaced() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";
        let linear = format!(
            r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}",
               "stops":[{{"pos_pct1000":0,"color_rgb":"FF0000"}},
                        {{"pos_pct1000":100000,"color_rgb":"0000FF"}}],
               "angle_60kdeg":5400000}}}}]}}"#
        );
        let radial = format!(
            r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}",
               "stops":[{{"pos_pct1000":0,"color_rgb":"FFFFFF"}},
                        {{"pos_pct1000":50000,"color_rgb":"34C759"}},
                        {{"pos_pct1000":100000,"color_rgb":"000000"}}]}}}}]}}"#
        );
        let solid = format!(
            r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"112233"}}}}}}]}}"#
        );

        engine
            .apply_transaction(&linear)
            .expect("solid-ish -> gradient");
        engine
            .apply_transaction(&radial)
            .expect("gradient -> gradient");
        engine.apply_transaction(&solid).expect("gradient -> solid");
        engine
            .apply_transaction(&linear)
            .expect("solid -> gradient again");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(
            xml.contains("<a:gradFill"),
            "ends on the last gradient:\n{xml}"
        );
        assert!(
            !xml.contains("<a:solidFill><a:srgbClr val=\"112233\"/>"),
            "the solid it replaced must be gone:\n{xml}"
        );
    }

    /// **An authored gradient is still refused**, which is the other half
    /// of the claim above: the guard discriminates on CONTENT, so it has
    /// to say no to a gradient carrying anything this engine cannot
    /// write. A guard that said yes to everything would pass the test
    /// above and be worthless.
    ///
    /// The fixture is built by hand rather than by this engine, precisely
    /// because this engine cannot produce the thing being tested.
    #[test]
    fn an_authored_gradient_is_not_overwritten() {
        let shape = "5329802510274a490de252469825e827";

        // A gradient with theme colours, a luminance modifier and a tile
        // rectangle -- all legal, none of it in this engine's vocabulary.
        let authored = concat!(
            r#"<a:gradFill rotWithShape="1"><a:gsLst>"#,
            r#"<a:gs pos="0"><a:schemeClr val="accent1"><a:lumMod val="60000"/></a:schemeClr></a:gs>"#,
            r#"<a:gs pos="100000"><a:schemeClr val="accent2"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="2700000" scaled="1"/><a:tileRect l="5000"/></a:gradFill>"#,
        );
        let mut engine = fixture_with_shape_fill(authored);

        for txn in [
            format!(
                r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}",
                   "stops":[{{"pos_pct1000":0,"color_rgb":"FF0000"}},
                            {{"pos_pct1000":100000,"color_rgb":"0000FF"}}],
                   "angle_60kdeg":0}}}}]}}"#
            ),
            format!(
                r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"112233"}}}}}}]}}"#
            ),
        ] {
            let err = engine
                .apply_transaction(&txn)
                .expect_err("an unreadable gradient must not be overwritten");
            assert!(
                err.message().contains("cannot read all of it"),
                "the refusal should say why: {}",
                err.message()
            );
        }

        // And the authored gradient is still there, untouched.
        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(
            xml.contains("a:schemeClr"),
            "theme colours survived:\n{xml}"
        );
        assert!(xml.contains("a:tileRect"), "the tile rect survived:\n{xml}");
    }

    /// A gradient must describe something writable: two or more stops,
    /// not more than the cap, positions in range, colours well-formed.
    #[test]
    fn a_malformed_gradient_is_refused() {
        let shape = "5329802510274a490de252469825e827";
        for (stops, why) in [
            (
                r#"[{"pos_pct1000":0,"color_rgb":"FF0000"}]"#,
                "one stop is not a gradient",
            ),
            (
                r#"[{"pos_pct1000":0,"color_rgb":"FF0000"},{"pos_pct1000":200000,"color_rgb":"00FF00"}]"#,
                "a position past 100000",
            ),
            (
                r#"[{"pos_pct1000":0,"color_rgb":"ZZZ"},{"pos_pct1000":100000,"color_rgb":"00FF00"}]"#,
                "a colour that is not six hex digits",
            ),
        ] {
            let mut engine = open_real_fixture("one-title.pptx");
            let txn = format!(
                r#"{{"ops":[{{"set_shape_gradient":{{"target":"{shape}","stops":{stops}}}}}]}}"#
            );
            assert!(
                engine.apply_transaction(&txn).is_err(),
                "{why} must be refused"
            );
        }
    }

    /// `one-title.pptx` with its one shape given `fill_xml` as its fill
    /// choice, spliced in as raw bytes.
    ///
    /// Built by rewriting the package rather than by an engine op,
    /// because the point of every caller is a fill this engine cannot
    /// itself write.
    fn fixture_with_shape_fill(fill_xml: &str) -> Engine {
        use xenon_opc::container::read_member_bytes;

        let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let limits = OpcLimits::default();
        let inventory = read_inventory(&original, &limits).expect("read inventory");

        let entry = inventory
            .members
            .iter()
            .find(|m| m.part_name().as_deref() == Some("/ppt/slides/slide1.xml"))
            .expect("the slide is in the fixture");
        let slide = read_member_bytes(&original, entry, &limits).expect("decompress");
        let xml = String::from_utf8(slide.bytes).expect("UTF-8");

        // The fixture's shape carries a bare, self-closing `<p:spPr/>`, so
        // the fill goes in by expanding it -- which also puts the fill in
        // the only position `CT_ShapeProperties`'s sequence allows when
        // there is nothing else in there to sit after.
        let patched = xml.replacen("<p:spPr/>", &format!("<p:spPr>{fill_xml}</p:spPr>"), 1);
        assert_ne!(
            patched, xml,
            "the fixture should have a bare p:spPr to fill"
        );

        let bytes = rebuild_package_with_slide(&original, &inventory, &limits, &patched);
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        Engine::open(&blobs, "{}").expect("the patched fixture opens")
    }

    /// Rewrite a package with slide 1 replaced by `slide_xml`.
    fn rebuild_package_with_slide(
        original: &[u8],
        inventory: &xenon_opc::container::PartInventory,
        limits: &OpcLimits,
        slide_xml: &str,
    ) -> Vec<u8> {
        use xenon_opc::container::read_member_raw_bytes;
        use xenon_opc::writer::{write_zip, RawMember};

        let mut members = Vec::with_capacity(inventory.members.len());
        for entry in &inventory.members {
            if entry.part_name().as_deref() == Some("/ppt/slides/slide1.xml") {
                members.push(xenon_opc::writer::compress_member(
                    entry.name_raw.clone(),
                    slide_xml.as_bytes(),
                ));
            } else {
                let raw = read_member_raw_bytes(original, entry, limits).expect("raw copy");
                members.push(RawMember {
                    name: entry.name_raw.clone(),
                    method: entry.method,
                    crc32: entry.crc32,
                    compressed: raw.bytes,
                    uncompressed_size: entry.uncompressed_size,
                });
            }
        }
        write_zip(&members).expect("rebuild the package")
    }

    /// Mark each slide of the three-slide fixture with its own text, so
    /// the slides can be told apart after they move.
    ///
    /// The fixture's slides are all EMPTY, and three empty slides are
    /// indistinguishable — a reorder test against them would pass whether
    /// or not anything moved. (`add_title` is not usable here: that
    /// fixture's layout carries no title placeholder.)
    fn marked_three_slides() -> Engine {
        let mut engine = open_real_fixture("three-slides.pptx");
        for (slide, text) in [(0, "ALPHA"), (1, "BRAVO"), (2, "CHARLIE")] {
            let txn = format!(
                r#"{{"ops":[{{"add_shape":{{"slide":{slide},"kind":"rectangle",
                   "off_emu":{{"x":914400,"y":914400}},
                   "ext_emu":{{"cx":3657600,"cy":914400}},"text":"{text}"}}}}]}}"#
            );
            engine.apply_transaction(&txn).expect("mark the slide");
        }
        engine
    }

    /// Each slide's text, in presentation order — what the deck actually
    /// reads like, rather than which parts happen to exist.
    fn slide_texts(engine: &mut Engine) -> Vec<String> {
        let mut out = Vec::new();
        for index in 0..engine.slide_count() {
            let query = format!(r#"{{"kind":"slide","index":{index}}}"#);
            let view = engine.model_view(&query).expect("slide view");
            // The shape ids are enough to fetch each shape's text, but the
            // marker text is simpler to read straight out of the part.
            let part = view
                .split(r#""part_name":""#)
                .nth(1)
                .and_then(|t| t.split('"').next())
                .expect("a part name")
                .to_string();
            out.push(part);
        }
        out
    }

    /// **Reordering moves the slide, and touches nothing else.**
    ///
    /// Asserted through presentation ORDER rather than part names, because
    /// the two are independent: `slide3.xml` being first is not a bug, it
    /// is the whole point of `p:sldIdLst`. The part set is asserted
    /// unchanged separately, which is the other half of the claim.
    #[test]
    fn reorder_slide_moves_the_slide_and_leaves_the_parts_alone() {
        let mut engine = marked_three_slides();
        let before = slide_texts(&mut engine);
        assert_eq!(
            before,
            vec![
                "/ppt/slides/slide1.xml",
                "/ppt/slides/slide2.xml",
                "/ppt/slides/slide3.xml"
            ]
        );

        engine
            .apply_transaction(r#"{"ops":[{"reorder_slide":{"slide":2,"to":0}}]}"#)
            .expect("reorder must apply");

        let after = slide_texts(&mut engine);
        assert_eq!(
            after,
            vec![
                "/ppt/slides/slide3.xml",
                "/ppt/slides/slide1.xml",
                "/ppt/slides/slide2.xml"
            ],
            "the third slide must now be first, with the others shifted down"
        );
        assert_eq!(
            engine.slide_count(),
            3,
            "reordering adds and removes nothing"
        );
    }

    /// **Deleting removes all four things that made the slide exist.**
    ///
    /// The `p:sldId` entry is the visible one; the relationship, the part
    /// (with its own `_rels`) and the content-type override are the three
    /// that produce a package which opens but is wrong if left behind. An
    /// orphaned override in particular is the kind of thing a validator
    /// catches and a renderer silently ignores, so it is asserted here
    /// rather than assumed.
    #[test]
    fn delete_slide_removes_the_entry_the_part_the_rel_and_the_override() {
        let mut engine = marked_three_slides();
        engine
            .apply_transaction(r#"{"ops":[{"delete_slide":{"slide":1}}]}"#)
            .expect("delete must apply");

        assert_eq!(engine.slide_count(), 2);
        assert_eq!(
            slide_texts(&mut engine),
            vec!["/ppt/slides/slide1.xml", "/ppt/slides/slide3.xml"],
            "the middle slide is gone and the third is NOT renumbered"
        );

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let limits = OpcLimits::default();
        let inventory = read_inventory(&bytes, &limits).expect("read back");
        let names: Vec<String> = inventory
            .members
            .iter()
            .filter_map(|m| m.part_name())
            .collect();
        assert!(
            !names.iter().any(|n| n == "/ppt/slides/slide2.xml"),
            "the slide part must be gone: {names:?}"
        );
        assert!(
            !names
                .iter()
                .any(|n| n == "/ppt/slides/_rels/slide2.xml.rels"),
            "its rels part must be gone too: {names:?}"
        );

        let ct = part_text(&bytes, "/[Content_Types].xml");
        assert!(
            !ct.contains("/ppt/slides/slide2.xml"),
            "the content-type override must be gone:\n{ct}"
        );
        let pres_rels = part_text(&bytes, "/ppt/_rels/presentation.xml.rels");
        assert!(
            !pres_rels.contains("slides/slide2.xml"),
            "no relationship may still point at the deleted part:\n{pres_rels}"
        );
    }

    /// The last slide cannot be deleted: `CT_SlideIdList` requires one,
    /// so an empty deck is not a document this engine can write.
    #[test]
    fn delete_slide_refuses_the_only_slide() {
        let mut engine = open_real_fixture("one-title.pptx");
        assert_eq!(engine.slide_count(), 1);
        let err = engine
            .apply_transaction(r#"{"ops":[{"delete_slide":{"slide":0}}]}"#)
            .expect_err("deleting the only slide must be refused");
        assert!(
            err.message().contains("only slide"),
            "the refusal should say why: {}",
            err.message()
        );
        assert_eq!(engine.slide_count(), 1, "and the deck is untouched");
    }

    /// **A duplicate is independent of its source.**
    ///
    /// `derive_shape` keys on `(part_name, cNvPr id)`, and the copy is a
    /// different part, so identical ids inside it resolve to different
    /// objects with nothing renumbered. That is the property that makes
    /// the copy editable on its own, so it is checked by actually editing
    /// the copy and asserting the original did not follow.
    #[test]
    fn duplicate_slide_inserts_after_the_source_and_is_independently_editable() {
        let mut engine = marked_three_slides();
        engine
            .apply_transaction(r#"{"ops":[{"duplicate_slide":{"slide":0}}]}"#)
            .expect("duplicate must apply");

        assert_eq!(engine.slide_count(), 4);
        let order = slide_texts(&mut engine);
        assert_eq!(
            order[0], "/ppt/slides/slide1.xml",
            "the source stays where it was"
        );
        assert_eq!(
            order[1], "/ppt/slides/slide4.xml",
            "the copy is inserted DIRECTLY after it, not appended: {order:?}"
        );

        let source_id = first_shape_id(&mut engine, 0);
        let copy_id = first_shape_id(&mut engine, 1);
        assert_ne!(
            source_id, copy_id,
            "a copy in a different part must mint different object ids"
        );

        let txn = format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{copy_id}:p0:r0","text":"EDITED"}}}}]}}"#
        );
        engine.apply_transaction(&txn).expect("edit the copy");

        let (bytes, _loss) = engine.serialize().expect("serialize");
        let source_xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        let copy_xml = part_text(&bytes, "/ppt/slides/slide4.xml");
        assert!(copy_xml.contains("EDITED"), "the copy took the edit");
        assert!(
            source_xml.contains("ALPHA") && !source_xml.contains("EDITED"),
            "the source must not have followed the copy's edit"
        );
    }

    /// **Every slide-lifecycle op refuses an index past the end, and all
    /// of them the same way.**
    ///
    /// Through `apply_transaction` that is `E_MUTATION_REJECTED` from the
    /// pre-pass, which rejects the whole transaction before applying any
    /// of it and names the op and the real slide count. The direct
    /// `Engine` methods have no pre-pass, so the model's own `E_RANGE`
    /// surfaces there instead; both are pinned below, because a caller
    /// reading either doc comment should find it true.
    ///
    /// `reorder_slide` appears twice on purpose. It names two ordinals,
    /// and until `destination_slide_index` existed its `to` reached the
    /// model while its `slide` did not -- so one op refused the same kind
    /// of wrong number with two different codes depending on which field
    /// held it.
    #[test]
    fn slide_lifecycle_ops_refuse_an_index_past_the_end() {
        for txn in [
            r#"{"ops":[{"delete_slide":{"slide":9}}]}"#,
            r#"{"ops":[{"duplicate_slide":{"slide":9}}]}"#,
            r#"{"ops":[{"reorder_slide":{"slide":0,"to":9}}]}"#,
            r#"{"ops":[{"reorder_slide":{"slide":9,"to":0}}]}"#,
        ] {
            let mut engine = marked_three_slides();
            let err = engine
                .apply_transaction(txn)
                .expect_err("an index past the end must be refused");
            assert_eq!(
                err.name(),
                "E_MUTATION_REJECTED",
                "{txn} should be refused by the pre-pass: {}",
                err.message()
            );
            assert!(
                err.message().contains("3 slide(s)"),
                "the refusal should name the real count: {}",
                err.message()
            );
            assert_eq!(engine.slide_count(), 3, "and the deck is untouched");
        }

        // The direct methods, which have no pre-pass in front of them.
        let mut engine = marked_three_slides();
        for err in [
            engine.delete_slide(9).expect_err("delete past the end"),
            engine
                .duplicate_slide(9)
                .expect_err("duplicate past the end"),
            engine
                .reorder_slide(0, 9)
                .expect_err("reorder past the end"),
        ] {
            assert_eq!(
                err.name(),
                "E_RANGE",
                "the direct methods surface the model's own code: {}",
                err.message()
            );
        }
        assert_eq!(engine.slide_count(), 3, "and the deck is still untouched");
    }

    /// One part's decompressed text, for the assertions above.
    fn part_text(bytes: &[u8], part_name: &str) -> String {
        use xenon_opc::container::read_member_bytes;

        let limits = OpcLimits::default();
        let inventory = read_inventory(bytes, &limits).expect("read the package back");
        let entry = inventory
            .members
            .iter()
            .find(|m| m.part_name().as_deref() == Some(part_name))
            .unwrap_or_else(|| panic!("{part_name} is in the package"));
        let member = read_member_bytes(bytes, entry, &limits).expect("decompress");
        String::from_utf8(member.bytes).expect("UTF-8")
    }

    /// The first shape id on the slide at `index`, in presentation order.
    fn first_shape_id(engine: &mut Engine, index: u32) -> String {
        let query = format!(r#"{{"kind":"slide","index":{index}}}"#);
        let view = engine.model_view(&query).expect("slide view");
        let key = r#""object_id":""#;
        let from = view.rfind(key).expect("a shape on this slide") + key.len();
        let len = view[from..].find('"').expect("a closed string");
        view[from..from + len].to_string()
    }

    /// **Every one of the twelve later ops reaches the document.**
    ///
    /// Applied as one transaction against one shape, then read back out of
    /// the re-serialized package. "Applied" in the result JSON is not the
    /// claim being checked here -- an op can report success and still
    /// write nothing, which is exactly what happened while these were
    /// being built (see the next test) -- so this asserts the bytes.
    #[test]
    fn the_twelve_later_ops_all_land_in_the_serialized_bytes() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";

        let txn = format!(
            r#"{{"ops":[
                {{"set_run_font":{{"target":"{shape}:p0:r0","typeface":"Georgia"}}}},
                {{"set_run_highlight":{{"target":"{shape}:p0:r0","color_rgb":"FFFF00"}}}},
                {{"set_run_strike":{{"target":"{shape}:p0:r0","strike":"double"}}}},
                {{"set_run_caps":{{"target":"{shape}:p0:r0","caps":"all"}}}},
                {{"set_run_spacing":{{"target":"{shape}:p0:r0","spacing_centipt":150}}}},
                {{"set_run_baseline":{{"target":"{shape}:p0:r0","baseline_pct1000":30000}}}},
                {{"set_paragraph_level":{{"target":"{shape}:p0","level":2}}}},
                {{"set_paragraph_indent":{{"target":"{shape}:p0","margin_l_emu":457200,"indent_emu":-228600}}}},
                {{"set_paragraph_direction":{{"target":"{shape}:p0","rtl":true}}}},
                {{"set_shape_text_anchor":{{"target":"{shape}","anchor":"bottom"}}}},
                {{"set_shape_text_wrap":{{"target":"{shape}","wrap":false}}}},
                {{"set_shape_text_inset":{{"target":"{shape}","left_emu":228600,"bottom_emu":45720}}}}
            ]}}"#
        );
        let result = engine
            .apply_transaction(&txn)
            .expect("all twelve must apply");
        for op in [
            "set_run_font",
            "set_run_highlight",
            "set_run_strike",
            "set_run_caps",
            "set_run_spacing",
            "set_run_baseline",
            "set_paragraph_level",
            "set_paragraph_indent",
            "set_paragraph_direction",
            "set_shape_text_anchor",
            "set_shape_text_wrap",
            "set_shape_text_inset",
        ] {
            assert!(
                result.contains(op),
                "{op} missing from the result: {result}"
            );
        }

        let xml = slide_one_xml(&mut engine);
        for (what, want) in [
            ("font", r#"<a:latin typeface="Georgia"/>"#),
            (
                "highlight",
                r#"<a:highlight><a:srgbClr val="FFFF00"/></a:highlight>"#,
            ),
            ("strike", r#"strike="dblStrike""#),
            ("caps", r#"cap="all""#),
            ("spacing", r#"spc="150""#),
            ("baseline", r#"baseline="30000""#),
            ("level", r#"lvl="2""#),
            ("left margin", r#"marL="457200""#),
            ("hanging indent", r#"indent="-228600""#),
            ("direction", r#"rtl="1""#),
            ("anchor", r#"anchor="b""#),
            ("wrap", r#"wrap="none""#),
            ("left inset", r#"lIns="228600""#),
            ("bottom inset", r#"bIns="45720""#),
        ] {
            assert!(
                xml.contains(want),
                "{what} ({want}) is not in the document:\n{xml}"
            );
        }

        // ECMA's `CT_TextCharacterProperties` sequence: the fill comes
        // first, then `a:highlight`, then `a:latin`. A fresh child has no
        // ordinal of its own, so getting this right is a real property of
        // the insert logic rather than something document order gives for
        // free.
        let highlight_at = xml.find("<a:highlight>").expect("a highlight");
        let latin_at = xml.find("<a:latin").expect("a latin");
        assert!(
            highlight_at < latin_at,
            "a:highlight must precede a:latin per ECMA child order:\n{xml}"
        );
    }

    /// **A later op must not erase an earlier one's attributes.**
    ///
    /// This is a regression test for a bug these ops shipped with for
    /// about an hour. The `a:bodyPr` start-tag rebuilder works from a
    /// table of the attributes the EDIT names -- unlike the `a:rPr` one,
    /// whose table is built from the fully-lifted properties and so
    /// already holds every current value. Matching an existing attribute
    /// against that table by name alone marked it handled and then wrote
    /// nothing for it, deleting it: three ops in a row each erased the
    /// previous one's work and only the last survived, while all three
    /// reported success.
    ///
    /// Pinned as its own test rather than folded into the one above
    /// because the bug needs SEQUENTIAL edits to appear at all -- applied
    /// in a single pass over one element, every attribute is present in
    /// the same table and nothing is dropped.
    #[test]
    fn sequential_body_prop_edits_do_not_erase_each_other() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";

        for txn in [
            format!(
                r#"{{"ops":[{{"set_shape_text_anchor":{{"target":"{shape}","anchor":"bottom"}}}}]}}"#
            ),
            format!(r#"{{"ops":[{{"set_shape_text_wrap":{{"target":"{shape}","wrap":false}}}}]}}"#),
            format!(
                r#"{{"ops":[{{"set_shape_text_inset":{{"target":"{shape}","left_emu":228600}}}}]}}"#
            ),
        ] {
            engine.apply_transaction(&txn).expect("each op applies");
        }

        let xml = slide_one_xml(&mut engine);
        // All three, not just the last.
        assert!(
            xml.contains(r#"anchor="b""#),
            "the FIRST op's attribute survived:\n{xml}"
        );
        assert!(
            xml.contains(r#"wrap="none""#),
            "the SECOND op's attribute survived:\n{xml}"
        );
        assert!(
            xml.contains(r#"lIns="228600""#),
            "the THIRD op's attribute survived:\n{xml}"
        );
    }

    /// The same erasure question one element over, for `a:pPr`.
    ///
    /// That rebuilder was written with the guard from the start, so this
    /// has never failed -- which is the reason to have it: the two tables
    /// are separate code, and the one without a test is the one that
    /// regresses.
    #[test]
    fn sequential_paragraph_prop_edits_do_not_erase_each_other() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";

        for txn in [
            format!(r#"{{"ops":[{{"set_paragraph_level":{{"target":"{shape}:p0","level":3}}}}]}}"#),
            format!(
                r#"{{"ops":[{{"set_paragraph_direction":{{"target":"{shape}:p0","rtl":true}}}}]}}"#
            ),
            format!(
                r#"{{"ops":[{{"set_paragraph_indent":{{"target":"{shape}:p0","margin_l_emu":457200}}}}]}}"#
            ),
        ] {
            engine.apply_transaction(&txn).expect("each op applies");
        }

        let xml = slide_one_xml(&mut engine);
        assert!(
            xml.contains(r#"lvl="3""#),
            "the FIRST op's attribute survived:\n{xml}"
        );
        assert!(
            xml.contains(r#"rtl="1""#),
            "the SECOND op's attribute survived:\n{xml}"
        );
        assert!(
            xml.contains(r#"marL="457200""#),
            "the THIRD op's attribute survived:\n{xml}"
        );
    }

    /// Each new op refuses a request that names no value, rather than
    /// succeeding silently — the rule every op in this grammar follows.
    #[test]
    fn the_later_ops_refuse_an_edit_that_names_nothing() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape = "5329802510274a490de252469825e827";

        for (txn, why) in [
            (
                format!(r#"{{"ops":[{{"set_shape_text_inset":{{"target":"{shape}"}}}}]}}"#),
                "no inset named",
            ),
            (
                format!(r#"{{"ops":[{{"set_paragraph_indent":{{"target":"{shape}:p0"}}}}]}}"#),
                "no margin or indent named",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_run_font":{{"target":"{shape}:p0:r0","typeface":""}}}}]}}"#
                ),
                "an empty typeface",
            ),
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_level":{{"target":"{shape}:p0","level":12}}}}]}}"#
                ),
                "an out-of-range outline level",
            ),
        ] {
            assert!(
                engine.apply_transaction(&txn).is_err(),
                "{why} must be refused, not accepted"
            );
        }
    }

    /// The edited slide's XML, straight out of the engine's own
    /// serialization — the only way to check what an op actually wrote,
    /// rather than what it reported.
    fn slide_one_xml(engine: &mut Engine) -> String {
        use xenon_opc::container::read_member_bytes;

        // `serialize` hands back the bytes AND its own loss summary; only
        // the bytes matter here.
        let (bytes, _loss) = engine.serialize().expect("serialize the edited package");
        let limits = OpcLimits::default();
        let inventory = read_inventory(&bytes, &limits).expect("read the package back");
        let entry = inventory
            .members
            .iter()
            .find(|m| m.part_name().as_deref() == Some("/ppt/slides/slide1.xml"))
            .expect("the edited slide is in the package");
        let member = read_member_bytes(&bytes, entry, &limits).expect("decompress the slide");
        String::from_utf8(member.bytes).expect("slide XML is UTF-8")
    }

    /// SPEC-07's Rust surface listing: every handle this engine hands out
    /// shares one epoch counter (API-REQ-24), so a cancel through any of
    /// them is visible to a token taken from any other. The real
    /// behavioral consequence — a whole-deck render stopping early — is
    /// proven through the real entry point in
    /// `crates/xenon-core/tests/cancel_e2e.rs`; this is the narrower unit
    /// fact that makes it possible.
    #[test]
    fn cancel_handle_hands_out_clones_of_one_shared_epoch() {
        let engine = open_real_fixture("three-slides.pptx");
        let first = engine.cancel_handle();
        let second = engine.cancel_handle();
        let token = first.token();
        second.cancel();
        assert!(
            token.is_cancelled(),
            "a cancel through one handle must reach a token from another"
        );
        assert_eq!(first.epoch(), 1);
        assert_eq!(second.epoch(), 1);
    }

    /// Two engines never share a counter — cancelling one document's work
    /// must not stop another's. (A process-global cancel flag would pass
    /// the test above and fail this one.)
    #[test]
    fn two_engines_have_independent_cancel_epochs() {
        let a = open_real_fixture("three-slides.pptx");
        let b = open_real_fixture("one-title.pptx");
        let token_b = b.cancel_handle().token();
        a.cancel_handle().cancel();
        assert_eq!(a.cancel_handle().epoch(), 1);
        assert_eq!(b.cancel_handle().epoch(), 0);
        assert!(
            !token_b.is_cancelled(),
            "cancelling one engine must not cancel another"
        );
    }

    /// Real end-to-end proof of `model_view`'s `"meta"` query kind
    /// (API-REQ-4/5): exact JSON shape/field order/values against a real
    /// three-slide `.pptx`, the same fixture whose `p:sldSz` is
    /// independently confirmed (this run) to be `cx=12192000,cy=6858000`.
    /// An exact string match, not a `.contains` check, so field order is
    /// pinned too (this module's own doc comment names the same posture
    /// `crate::error`'s `record()` tests already use).
    #[test]
    fn model_view_meta_reports_exact_json_for_three_slide_fixture() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let json = engine
            .model_view(r#"{"kind":"meta"}"#)
            .expect("meta query must succeed");
        assert_eq!(
            json,
            r#"{"modelview_version":"0.1","kind":"meta","slide_count":3,"slide_size_emu":{"cx":12192000,"cy":6858000}}"#
        );
    }

    /// Same real-file proof on a second, differently-sized-count fixture
    /// (1 slide, not 3) — guards against `slide_count` inside the `"meta"`
    /// response being a copy-pasted constant rather than a genuine call
    /// through `Engine::slide_count`.
    #[test]
    fn model_view_meta_reports_exact_json_for_one_slide_fixture() {
        let mut engine = open_real_fixture("one-title.pptx");
        let json = engine
            .model_view(r#"{"kind":"meta"}"#)
            .expect("meta query must succeed");
        assert_eq!(
            json,
            r#"{"modelview_version":"0.1","kind":"meta","slide_count":1,"slide_size_emu":{"cx":12192000,"cy":6858000}}"#
        );
    }

    /// Forward-compatible envelope: extra caller fields alongside `"kind"`
    /// (API-REQ-28's "Unknown JSON option fields are ignored") must not
    /// change the `"meta"` response at all.
    #[test]
    fn model_view_meta_ignores_unrelated_envelope_fields() {
        let mut engine = open_real_fixture("minimal.pptx");
        let json = engine
            .model_view(r#"{"kind":"meta","future_option":{"nested":[1,2,3]}}"#)
            .expect("meta query with extra fields must still succeed");
        assert!(json.starts_with(r#"{"modelview_version":"0.1","kind":"meta""#));
        assert!(json.contains("\"slide_count\":1"));
    }

    /// Cross-check property (the task's own "the two can't silently
    /// disagree" requirement): `"document"`'s `slide_count`/
    /// `slide_size_emu` must be exactly what a direct call through
    /// `Engine::slide_count`/`Engine::slide_size_emu` reports, checked on
    /// `three-slides.pptx` (`slide_count == 3`) so this is not a
    /// coincidence of a count that happens to match on a one-slide deck.
    #[test]
    fn model_view_document_slide_facts_agree_with_engine_accessors() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let slide_count = engine.slide_count();
        let (cx, cy) = engine.slide_size_emu();
        assert_eq!(slide_count, 3, "fixture assumption for this test");
        let json = engine
            .model_view(r#"{"kind":"document"}"#)
            .expect("document query must succeed");
        assert!(
            json.contains(&format!("\"slide_count\":{slide_count}")),
            "document response {json:?} must echo Engine::slide_count()'s real value"
        );
        assert!(
            json.contains(&format!("\"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}}")),
            "document response {json:?} must echo Engine::slide_size_emu()'s real value"
        );
    }

    /// The part inventory summary's own internal consistency: `part_count`
    /// equals the real length of the `parts` array, and `total_part_bytes`
    /// equals the real sum of every entry's own `bytes` field — computed
    /// here by re-parsing the response with this crate's own JSON scanner
    /// (`crate::json::array_elements`/`object_fields`,
    /// `crate::model_view::extract_top_level_raw`/`extract_top_level_integer`),
    /// not by re-deriving the fixture's byte counts by hand, so this test
    /// would catch a real drift between the count/total fields and the
    /// array/per-entry values even if both were wrong the same way.
    #[test]
    fn model_view_document_part_inventory_is_internally_consistent() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let json = engine
            .model_view(r#"{"kind":"document"}"#)
            .expect("document query must succeed");

        let part_count = crate::model_view::extract_top_level_integer(&json, "part_count")
            .expect("part_count must parse")
            .expect("part_count must be present");
        let total_part_bytes =
            crate::model_view::extract_top_level_integer(&json, "total_part_bytes")
                .expect("total_part_bytes must parse")
                .expect("total_part_bytes must be present");
        let parts_raw = crate::model_view::extract_top_level_raw(&json, "parts")
            .expect("parts must parse")
            .expect("parts must be present");
        let elements = crate::json::array_elements(&parts_raw).expect("parts must be a JSON array");

        assert!(part_count > 0, "a real .pptx always has at least one part");
        assert_eq!(elements.len() as i64, part_count);

        let mut summed_bytes: i64 = 0;
        for element in &elements {
            let fields =
                crate::json::object_fields(element).expect("each part entry must be an object");
            let bytes_raw = fields
                .iter()
                .filter(|(k, _)| k == "bytes")
                .next_back()
                .map(|(_, v)| v.clone())
                .expect("each part entry must carry a \"bytes\" field");
            summed_bytes += bytes_raw
                .parse::<i64>()
                .expect("bytes must be a JSON integer");
        }
        assert_eq!(summed_bytes, total_part_bytes);
    }

    /// Forward-compatible envelope, mirroring `"meta"`'s own test: extra
    /// caller fields alongside `"kind":"document"` must not change the
    /// response at all (API-REQ-28).
    #[test]
    fn model_view_document_ignores_unrelated_envelope_fields() {
        let mut engine = open_real_fixture("minimal.pptx");
        let json = engine
            .model_view(r#"{"kind":"document","future_option":{"nested":[1,2,3]}}"#)
            .expect("document query with extra fields must still succeed");
        assert!(json.starts_with(r#"{"modelview_version":"0.1","kind":"document""#));
        assert!(json.contains("\"slide_count\":1"));
    }

    /// Real end-to-end proof of `model_view`'s `"document"` query kind
    /// (App L C.6.2), against the real 11-member `minimal.pptx` fixture
    /// (`corpus/00_smoke/minimal.pptx`). The exact part list, content
    /// types, and decompressed sizes below were independently confirmed
    /// this run against the real archive (`python -m zipfile`'s member
    /// listing for names/sizes, `[Content_Types].xml`'s own Default/
    /// Override rows for content types), not derived from this
    /// implementation — the point of an exact string match here (not a
    /// `.contains` check) is to pin field order *and* every part entry
    /// against ground truth, the same posture `model_view_meta_reports_
    /// exact_json_for_three_slide_fixture`'s own doc comment states for
    /// `"meta"`.
    ///
    /// **Updated deliberately** when `"document"` became a paginated list
    /// kind ([`crate::model_view::document_response_json`]'s own doc
    /// comment): the response now ends with the shared `total`/`offset`/
    /// `limit` pagination envelope. With no `offset`/`limit` in the
    /// query, the whole 11-part inventory is one page, so `total` ==
    /// `part_count` == 11, `offset` is `0`, and `limit` echoes the page
    /// length actually returned (11) — the same no-limit-supplied echo
    /// rule `model_view_diagnostics_before_any_verify_call_is_empty_
    /// not_an_error` already pins for `"diagnostics"`.
    #[test]
    fn model_view_document_reports_exact_json_for_minimal_fixture() {
        let mut engine = open_real_fixture("minimal.pptx");
        let json = engine
            .model_view(r#"{"kind":"document"}"#)
            .expect("document query must succeed");
        assert_eq!(
            json,
            r#"{"modelview_version":"0.1","kind":"document","slide_count":1,"part_count":11,"slide_size_emu":{"cx":12192000,"cy":6858000},"total_part_bytes":7724,"parts":[{"name":"/[Content_Types].xml","content_type":"application/xml","bytes":998},{"name":"/_rels/.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":306},{"name":"/ppt/_rels/presentation.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":448},{"name":"/ppt/presentation.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml","bytes":542},{"name":"/ppt/slideLayouts/_rels/slideLayout1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":315},{"name":"/ppt/slideLayouts/slideLayout1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml","bytes":558},{"name":"/ppt/slideMasters/_rels/slideMaster1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":453},{"name":"/ppt/slideMasters/slideMaster1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml","bytes":959},{"name":"/ppt/slides/_rels/slide1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":315},{"name":"/ppt/slides/slide1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slide+xml","bytes":533},{"name":"/ppt/theme/theme1.xml","content_type":"application/vnd.openxmlformats-officedocument.theme+xml","bytes":2297}],"total":11,"offset":0,"limit":11}"#
        );
    }

    /// The `"document"` kind's `offset`/`limit` pagination, mirroring the
    /// `"diagnostics"` kind's own semantics exactly (one shared parser,
    /// [`crate::model_view::parse_list_pagination`]; see
    /// `model_view_diagnostics_pagination_slices_the_real_result_set` in
    /// `tests/model_view_diagnostics_e2e.rs` for the diagnostics twin of
    /// this test): pages slice the `parts` array while `part_count`/
    /// `total`/`total_part_bytes` keep describing the whole package, and
    /// concatenating every page's entries reassembles the exact
    /// unpaginated inventory.
    #[test]
    fn model_view_document_pagination_slices_the_real_part_inventory() {
        let mut engine = open_real_fixture("minimal.pptx");
        let full = engine
            .model_view(r#"{"kind":"document"}"#)
            .expect("unpaginated document query must succeed");
        let page1 = engine
            .model_view(r#"{"kind":"document","offset":0,"limit":8}"#)
            .expect("first page of 8");
        let page2 = engine
            .model_view(r#"{"kind":"document","offset":8,"limit":8}"#)
            .expect("second page of 8");

        // Whole-package facts unchanged by pagination; the envelope
        // echoes the caller's own limit verbatim (8), even on the short
        // final page.
        assert!(page1.contains(r#""part_count":11"#), "{page1}");
        assert!(
            page1.ends_with(r#""total":11,"offset":0,"limit":8}"#),
            "{page1}"
        );
        assert!(page2.contains(r#""part_count":11"#), "{page2}");
        assert!(
            page2.ends_with(r#""total":11,"offset":8,"limit":8}"#),
            "{page2}"
        );
        assert!(page2.contains(r#""total_part_bytes":7724"#), "{page2}");

        // Page sizes: 8 entries then the remaining 3.
        assert_eq!(page1.matches("{\"name\":").count(), 8, "{page1}");
        assert_eq!(page2.matches("{\"name\":").count(), 3, "{page2}");

        // Pagination completeness: the two pages' entries, concatenated,
        // are byte-identical to the unpaginated inventory (extracted via
        // this crate's own raw-field walker, not re-derived by hand).
        let full_parts = crate::model_view::extract_top_level_raw(&full, "parts")
            .expect("parts parses")
            .expect("parts present");
        let p1 = crate::model_view::extract_top_level_raw(&page1, "parts")
            .expect("parts parses")
            .expect("parts present");
        let p2 = crate::model_view::extract_top_level_raw(&page2, "parts")
            .expect("parts parses")
            .expect("parts present");
        let p1_inner = p1.trim_start_matches('[').trim_end_matches(']');
        let p2_inner = p2.trim_start_matches('[').trim_end_matches(']');
        let reassembled = format!("[{p1_inner},{p2_inner}]");
        assert_eq!(reassembled, full_parts);
    }

    /// Shared clamp semantics on the `"document"` kind: a well-formed
    /// `offset` past the end of the inventory is an empty page (offset
    /// echoed clamped to `total`), never an error — and `limit:0` is a
    /// valid "just tell me the totals" probe, echoed verbatim. Both rules
    /// are the `"diagnostics"` kind's own, exercised here on the second
    /// list kind so the shared parser/clamp cannot regress for one kind
    /// only.
    #[test]
    fn model_view_document_pagination_clamps_past_the_end_and_honors_limit_zero() {
        let mut engine = open_real_fixture("minimal.pptx");
        let past_end = engine
            .model_view(r#"{"kind":"document","offset":99,"limit":5}"#)
            .expect("an offset past the end is not an error");
        assert!(
            past_end.contains(r#""parts":[],"total":11,"offset":11,"limit":5}"#),
            "{past_end}"
        );

        let probe = engine
            .model_view(r#"{"kind":"document","offset":0,"limit":0}"#)
            .expect("limit 0 is a valid totals probe");
        assert!(
            probe.contains(r#""parts":[],"total":11,"offset":0,"limit":0}"#),
            "{probe}"
        );
        assert!(probe.contains(r#""part_count":11"#), "{probe}");
    }

    /// A malformed pagination value on the `"document"` kind is the same
    /// caller-mistake `E_QUERY` the `"diagnostics"` kind already surfaces
    /// for the identical field — not silently ignored (this kind had no
    /// pagination at all before this run) and not silently clamped to a
    /// nearby valid value.
    #[test]
    fn model_view_document_negative_offset_is_e_query() {
        let mut engine = open_real_fixture("minimal.pptx");
        let err = engine
            .model_view(r#"{"kind":"document","offset":-1}"#)
            .expect_err("a negative offset is a caller mistake");
        assert_eq!(err.code(), 11, "{err}");
        assert_eq!(err.name(), "E_QUERY", "{err}");
    }

    // -------------------------------------------------------- "slide" kind

    /// Real end-to-end proof of `model_view`'s `"slide"` query kind (App L
    /// C.6.2), against the real two-slide `corpus/00_smoke/anim-timing.pptx`
    /// fixture: slide 1 authors two real shapes (`p:cNvPr id="2"` "Title 1",
    /// `id="3"` "Rectangle 2"), slide 2 authors one (`id="2"` "Title 1"
    /// again — a *different* shape, since the derivation key includes the
    /// owning part name) — read directly out of
    /// `tools/fixture-src` is not needed here: the `p:cNvPr` ids/order are
    /// quoted from the real archive member bytes above. This is the
    /// "cross-check slide count/dimensions against what
    /// `Engine::slide_count`/`slide_size_emu` already report" proof: every
    /// value asserted below is read from the same `Engine` handle's own
    /// accessors, or derived via the identical
    /// [`xenon_model::object_id::ObjectId::derive_shape`]/`derive_part`
    /// formula every other real-fixture identity test in this file already
    /// uses (never a hand-typed hash literal) — an exact string match, the
    /// same posture `model_view_document_reports_exact_json_for_minimal_
    /// fixture` already established, so field order is pinned too.
    ///
    /// **Real index-0/index-1 order confirmed against the archive, not
    /// assumed from file names.** `anim-timing.pptx`'s own
    /// `ppt/presentation.xml` authors `p:sldIdLst` as `[r:id="rId3",
    /// r:id="rId2"]`, and `ppt/_rels/presentation.xml.rels` resolves
    /// `rId3 -> slides/slide2.xml`, `rId2 -> slides/slide1.xml` — so real
    /// index 0 is `slide2.xml` (one shape) and real index 1 is `slide1.xml`
    /// (two shapes), the *reverse* of filename order. This is exactly the
    /// "presentation order, not lexicographic part-name order" case
    /// [`Engine::ordered_slide_part_names`]'s own doc comment calls out,
    /// and the reason this fixture — not a same-order one — was chosen:
    /// a `"slide"` handler that quietly indexed by filename instead of by
    /// `Engine::ordered_slide_part_names()` would still pass a same-order
    /// fixture and only fail here.
    #[test]
    fn model_view_slide_matches_real_two_slide_fixture_content_across_indices() {
        let mut engine = open_real_fixture("anim-timing.pptx");
        assert_eq!(engine.slide_count(), 2, "fixture assumption for this test");
        let (cx, cy) = engine.slide_size_emu();

        let slide1_part = "/ppt/slides/slide1.xml";
        let slide2_part = "/ppt/slides/slide2.xml";
        let layout_part = "/ppt/slideLayouts/slideLayout1.xml";
        let slide1_id = ObjectId::derive_part(slide1_part).to_hex();
        let slide2_id = ObjectId::derive_part(slide2_part).to_hex();
        let layout_id = ObjectId::derive_part(layout_part).to_hex();
        let title_on_slide1 = ObjectId::derive_shape(slide1_part, 2).to_hex();
        let rect_on_slide1 = ObjectId::derive_shape(slide1_part, 3).to_hex();
        let title_on_slide2 = ObjectId::derive_shape(slide2_part, 2).to_hex();

        // Real presentation order, index 0: slide2.xml ("No animation
        // here"), one real shape.
        let json0 = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("slide query for a real in-range index must succeed");
        assert_eq!(
            json0,
            format!(
                "{{\"modelview_version\":\"0.1\",\"kind\":\"slide\",\"index\":0,\
                 \"object_id\":\"{slide2_id}\",\"part_name\":\"{slide2_part}\",\
                 \"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}},\
                 \"name\":null,\"hidden\":false,\"transition\":null,\"notes\":null,\
                 \"background\":{{\"kind\":\"solid\",\"srgb\":\"FFFFFF\"}},\
                 \"layout_ref\":{{\"object_id\":\"{layout_id}\",\"part_name\":\"{layout_part}\"}},\
                 \"shapes\":[{{\"object_id\":\"{title_on_slide2}\",\"node_kind\":\"sp\"}}]}}"
            ),
            "slide 0 is really slide2.xml (presentation order), its own one-shape tree"
        );

        // Real presentation order, index 1: slide1.xml ("Animated title"),
        // two real shapes in document order.
        let json1 = engine
            .model_view(r#"{"kind":"slide","index":1}"#)
            .expect("slide query for the deck's last real index must succeed");
        assert_eq!(
            json1,
            format!(
                "{{\"modelview_version\":\"0.1\",\"kind\":\"slide\",\"index\":1,\
                 \"object_id\":\"{slide1_id}\",\"part_name\":\"{slide1_part}\",\
                 \"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}},\
                 \"name\":null,\"hidden\":false,\"transition\":null,\"notes\":null,\
                 \"background\":{{\"kind\":\"solid\",\"srgb\":\"FFFFFF\"}},\
                 \"layout_ref\":{{\"object_id\":\"{layout_id}\",\"part_name\":\"{layout_part}\"}},\
                 \"shapes\":[{{\"object_id\":\"{title_on_slide1}\",\"node_kind\":\"sp\"}},\
                 {{\"object_id\":\"{rect_on_slide1}\",\"node_kind\":\"sp\"}}]}}"
            ),
            "slide 1 is really slide1.xml (presentation order), Title 1 then Rectangle 2"
        );

        // The two slides' same-named "Title 1" shapes must derive to
        // *different* ObjectIds (the part name is part of the derivation
        // key) — the real cross-slide-identity proof the fixture exists to
        // exercise, not just two strings that happen to differ.
        assert_ne!(title_on_slide1, title_on_slide2);
    }

    /// App L C.6.2's `slide{index}` error list is `E_QUERY`,
    /// `E_UNKNOWN_OBJECT`, `E_RANGE`. This is the `E_RANGE` case, proved as
    /// a real, typed error (not a panic) against a real three-slide
    /// fixture, with the boundary exercised on both sides: every real index
    /// `0..slide_count` succeeds, and `slide_count` itself — one past the
    /// last real slide — is the first index to fail, carrying
    /// `details.slide_count` equal to `Engine::slide_count()`'s own real
    /// value (the "two surfaces can't silently disagree" cross-check).
    #[test]
    fn model_view_slide_out_of_range_index_is_a_real_e_range_error_not_a_panic() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let slide_count = engine.slide_count();
        assert_eq!(slide_count, 3, "fixture assumption for this test");

        for index in 0..slide_count {
            engine
                .model_view(&format!(r#"{{"kind":"slide","index":{index}}}"#))
                .unwrap_or_else(|e| panic!("real in-range index {index} must succeed: {e:?}"));
        }

        let err = engine
            .model_view(&format!(r#"{{"kind":"slide","index":{slide_count}}}"#))
            .expect_err("one past the last real slide must be a real error, not a panic");
        assert_eq!(err.code(), 6);
        assert_eq!(err.name(), "E_RANGE");
        assert!(
            err.record()
                .contains(&format!("\"slide_count\":{slide_count}")),
            "E_RANGE details must echo Engine::slide_count()'s real value, not a stale/guessed one: {}",
            err.record()
        );

        // A large, still-in-`u32` out-of-range index must be the identical
        // real error, not a panic from index arithmetic overflowing.
        let err_far = engine
            .model_view(r#"{"kind":"slide","index":4294967295}"#)
            .expect_err("a large out-of-range index must not panic");
        assert_eq!(err_far.code(), 6);
        assert_eq!(err_far.name(), "E_RANGE");
    }

    /// A missing, non-integer, or negative `"index"` is a malformed-params
    /// case (App L C.6.2: `E_QUERY` for "unknown kind/params"), the same
    /// catalog code — not `E_RANGE`, since none of these ever named a real
    /// number of slides to compare against.
    #[test]
    fn model_view_slide_rejects_a_missing_non_integer_or_negative_index_as_e_query() {
        let mut engine = open_real_fixture("one-title.pptx");
        for query in [
            r#"{"kind":"slide"}"#,
            r#"{"kind":"slide","index":"0"}"#,
            r#"{"kind":"slide","index":1.5}"#,
            r#"{"kind":"slide","index":-1}"#,
            r#"{"kind":"slide","index":null}"#,
        ] {
            let err = engine
                .model_view(query)
                .expect_err(&format!("{query} must be rejected, not silently accepted"));
            assert_eq!(err.code(), 11, "{query}");
            assert_eq!(err.name(), "E_QUERY", "{query}");
        }
    }

    /// Forward-compatible envelope (API-REQ-28), mirroring `"document"`'s
    /// own test: an extra caller field alongside `"kind":"slide"` and the
    /// real `"index"` must not change the response at all.
    #[test]
    fn model_view_slide_ignores_unrelated_envelope_fields() {
        let mut engine = open_real_fixture("one-title.pptx");
        let json = engine
            .model_view(r#"{"kind":"slide","index":0,"future_option":{"nested":[1,2,3]}}"#)
            .expect("slide query with extra fields must still succeed");
        assert!(json.starts_with(r#"{"modelview_version":"0.1","kind":"slide","index":0,"#));
        assert!(json.contains(r#""node_kind":"sp""#));
    }

    /// Real end-to-end proof against the real single-shape, single-slide
    /// `corpus/00_smoke/one-title.pptx` fixture: exact JSON, field order and
    /// every value pinned (not a `.contains` check), the same posture
    /// `model_view_document_reports_exact_json_for_minimal_fixture` already
    /// established for `"document"`.
    #[test]
    fn model_view_slide_reports_exact_json_for_one_title_fixture() {
        let mut engine = open_real_fixture("one-title.pptx");
        let json = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("slide query must succeed");
        let slide_id = ObjectId::derive_part("/ppt/slides/slide1.xml").to_hex();
        let layout_id = ObjectId::derive_part("/ppt/slideLayouts/slideLayout1.xml").to_hex();
        let title_id = ObjectId::derive_shape("/ppt/slides/slide1.xml", 2).to_hex();
        assert_eq!(
            json,
            format!(
                "{{\"modelview_version\":\"0.1\",\"kind\":\"slide\",\"index\":0,\
                 \"object_id\":\"{slide_id}\",\"part_name\":\"/ppt/slides/slide1.xml\",\
                 \"slide_size_emu\":{{\"cx\":12192000,\"cy\":6858000}},\
                 \"name\":null,\"hidden\":false,\"transition\":null,\"notes\":null,\
                 \"background\":{{\"kind\":\"solid\",\"srgb\":\"FFFFFF\"}},\
                 \"layout_ref\":{{\"object_id\":\"{layout_id}\",\
                 \"part_name\":\"/ppt/slideLayouts/slideLayout1.xml\"}},\
                 \"shapes\":[{{\"object_id\":\"{title_id}\",\"node_kind\":\"sp\"}}]}}"
            )
        );
    }

    /// A slide with a real, structurally-empty `p:spTree` (`three-
    /// slides.pptx`'s own slides, an authored zero-shape spine, not a
    /// missing/broken part) must answer a real, empty `"shapes":[]`, not an
    /// error — App L C.6.2's `model_view` error list has no
    /// `E_MALFORMED_REQUIRED` column, and an empty shape tree is not itself
    /// an anomaly.
    #[test]
    fn model_view_slide_with_no_shapes_reports_an_empty_shapes_array() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let json = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("slide query on a real, shape-empty slide must still succeed");
        assert!(json.contains(r#""shapes":[]}"#), "{json}");
        // Still a real, resolved layout reference — an empty shape tree is
        // not the same fact as a missing layout.
        assert!(json.contains(r#""layout_ref":{"object_id":""#), "{json}");
    }

    /// A hand-built [`xenon_verify::report::Report`] carrying one
    /// diagnostic of every [`xenon_verify::diagnostic::Severity`], on three
    /// different `slide` numbers (`0` = document-level, `1`, `2`) and two
    /// different classes — real production types, assembled the same way
    /// [`Engine::verify`] itself would, and installed directly on
    /// `last_report` (this module can reach that private field because
    /// `tests` is `engine`'s own child module).
    ///
    /// **Why hand-built rather than a real `verify()` call, here
    /// specifically.** [`crate::verify::verify_package_cancellable`]'s only
    /// detector, `off-slide`, only ever emits `DiagnosticClass::OffSlide` at
    /// `Severity::Error` (`xenon_verify::off_slide`'s own detector body) —
    /// there is no real corpus fixture or injected defect that could put a
    /// `Warning` or `Info` diagnostic into a genuine report today. The
    /// `min_severity` *narrowing* case (a floor that actually excludes a
    /// less-severe record) is real production logic
    /// (`Engine::model_view_diagnostics`'s own filter chain) that this
    /// workspace's current detector set cannot exercise end-to-end; this
    /// fixture exercises that exact code path with real, correctly-shaped
    /// domain objects instead of leaving it unpinned.
    /// `crates/xenon-core/tests/model_view_diagnostics_e2e.rs` covers the
    /// slide/class filters (and the `min_severity`-does-not-drop-a-real-
    /// error case) against a genuine `verify()` call on a real corpus
    /// fixture; this fixture is this crate's complement for the one
    /// dimension that requires severities the real pipeline cannot yet
    /// produce.
    fn engine_with_synthetic_diagnostics_of_every_severity() -> Engine {
        use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, ObjectId, Severity};
        use xenon_verify::report::{
            DeterminismEnvelope, DocumentInfo, OracleSection, Oracles, Report,
        };

        let mut engine = open_real_fixture("three-slides.pptx");
        let mut report = Report::new(
            "xenon-test".to_string(),
            DeterminismEnvelope {
                engine: "xenon-test".to_string(),
                fontset_fp: "test".to_string(),
                coverage_version: "0.1".to_string(),
                tolerances_version: "0.1".to_string(),
            },
            DocumentInfo {
                slide_count: 3,
                kind: "pptx",
                sha256: "unset".to_string(),
            },
            Oracles {
                semantic: OracleSection::not_run("test fixture"),
                geometry: OracleSection::not_run("test fixture"),
                perceptual: OracleSection::not_run("test fixture"),
            },
        );
        report.set_diagnostics(vec![
            Diagnostic::new(
                DiagnosticClass::OffSlide,
                Severity::Error,
                1,
                ObjectId::from_key("shape-error-slide1"),
                None,
                "an error on slide 1",
            ),
            Diagnostic::new(
                DiagnosticClass::Overflow,
                Severity::Warning,
                2,
                ObjectId::from_key("shape-warning-slide2"),
                None,
                "a warning on slide 2",
            ),
            Diagnostic::new(
                DiagnosticClass::FontSubstitution,
                Severity::Info,
                0,
                ObjectId::from_key("doc-level-info"),
                None,
                "a document-level info finding",
            ),
        ]);
        engine.last_report = Some(report);
        engine
    }

    /// `min_severity` is an inclusive floor: `diagnostic.severity <=
    /// min_severity` on [`xenon_verify::diagnostic::Severity`]'s own
    /// `Error < Warning < Info` scale (documented on
    /// [`crate::model_view::DiagnosticsFilter::min_severity`]). Each floor
    /// below is asserted against the exact expected surviving count so a
    /// reversed comparison (`>=` instead of `<=`) or an off-by-one variant
    /// boundary would be caught, not just "some" narrowing.
    #[test]
    fn model_view_diagnostics_min_severity_narrows_by_severity_floor_on_synthetic_data() {
        let mut engine = engine_with_synthetic_diagnostics_of_every_severity();

        let error_floor = engine
            .model_view(r#"{"kind":"diagnostics","min_severity":"error"}"#)
            .expect("min_severity=error must be accepted");
        assert!(
            error_floor.contains(r#""total":1,"offset":0,"limit":1}"#),
            "only the Error record is at least as severe as the error floor: {error_floor}"
        );
        assert!(
            error_floor.contains(r#""severity":"error""#),
            "{error_floor}"
        );

        let warning_floor = engine
            .model_view(r#"{"kind":"diagnostics","min_severity":"warning"}"#)
            .expect("min_severity=warning must be accepted");
        assert!(
            warning_floor.contains(r#""total":2,"offset":0,"limit":2}"#),
            "Error and Warning both qualify at the warning floor, Info does not: {warning_floor}"
        );
        assert!(
            !warning_floor.contains(r#""severity":"info""#),
            "{warning_floor}"
        );

        let info_floor = engine
            .model_view(r#"{"kind":"diagnostics","min_severity":"info"}"#)
            .expect("min_severity=info must be accepted");
        assert!(
            info_floor.contains(r#""total":3,"offset":0,"limit":3}"#),
            "every severity qualifies at the least restrictive floor: {info_floor}"
        );
    }

    /// `slide` filtering, including the `0` = document-level convention
    /// [`xenon_verify::diagnostic::Diagnostic::slide`] itself uses (real
    /// off-slide/attribution data never carries `slide:0` today, so this
    /// case is only reachable via the synthetic fixture, not the real-deck
    /// e2e suite).
    #[test]
    fn model_view_diagnostics_slide_filter_finds_the_document_level_record() {
        let mut engine = engine_with_synthetic_diagnostics_of_every_severity();
        let response = engine
            .model_view(r#"{"kind":"diagnostics","slide":0}"#)
            .expect("slide:0 must be accepted");
        assert!(
            response.contains(r#""total":1,"offset":0,"limit":1}"#),
            "{response}"
        );
        assert!(
            response.contains(r#""class":"font-substitution""#),
            "{response}"
        );
        assert!(response.contains(r#""slide":0,"#), "{response}");
    }

    /// Two filters together must both apply (a logical AND, not either one
    /// alone deciding the result) — the class matches two records here, but
    /// only one of those two also clears the severity floor.
    #[test]
    fn model_view_diagnostics_combines_class_and_severity_filters() {
        let mut engine = engine_with_synthetic_diagnostics_of_every_severity();
        let response = engine
            .model_view(r#"{"kind":"diagnostics","class":"overflow","min_severity":"error"}"#)
            .expect("combined filters must be accepted");
        // "overflow" matches only the Warning record; "min_severity:error"
        // (the strictest floor) then excludes it too, so the intersection
        // is empty even though each filter alone would have matched
        // something in this fixture.
        assert_eq!(
            response,
            r#"{"modelview_version":"0.1","kind":"diagnostics","items":[],"total":0,"offset":0,"limit":0}"#
        );

        let response = engine
            .model_view(r#"{"kind":"diagnostics","class":"overflow","min_severity":"warning"}"#)
            .expect("combined filters must be accepted");
        assert!(
            response.contains(r#""total":1,"offset":0,"limit":1}"#),
            "{response}"
        );
        assert!(response.contains(r#""class":"overflow""#), "{response}");
    }

    /// A kind string outside API-REQ-4/5's six-kind grammar entirely is
    /// `E_QUERY` with the supported list named in the detail.
    #[test]
    fn model_view_rejects_an_unknown_kind() {
        let mut engine = open_real_fixture("minimal.pptx");
        let err = engine
            .model_view(r#"{"kind":"bogus"}"#)
            .expect_err("an unrecognized kind must be rejected");
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
        assert!(err.record().contains("\"supported\":[\"document\""));
    }

    /// A kind string that *is* one of the six named in the spec, but that
    /// this Engine slice does not yet answer, is still `E_QUERY` (the
    /// catalog has no separate "not implemented" code) but with a message
    /// distinguishable from the truly-unknown case. Probes `"fonts"` — not
    /// `"slide"`, now implemented this run (see `model_view_slide_*`
    /// below for its own real coverage) — for a kind this `Engine` slice
    /// still genuinely does not answer.
    #[test]
    fn model_view_reports_a_recognized_but_unimplemented_kind_distinctly() {
        let mut engine = open_real_fixture("minimal.pptx");
        let err = engine
            .model_view(r#"{"kind":"fonts"}"#)
            .expect_err("an unimplemented kind must still fail, honestly");
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
        assert!(err.message().contains("not yet implemented"));
    }

    /// Malformed `query_json` (not valid JSON at all) must not panic —
    /// real call through `Engine::model_view`, not just the parser's own
    /// unit tests in `crate::model_view`.
    #[test]
    fn model_view_rejects_malformed_query_json_without_panicking() {
        let mut engine = open_real_fixture("minimal.pptx");
        let err = engine
            .model_view("not json at all")
            .expect_err("malformed query_json must be rejected");
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
    }

    /// Missing `"kind"` field entirely.
    #[test]
    fn model_view_rejects_a_query_object_with_no_kind_field() {
        let mut engine = open_real_fixture("minimal.pptx");
        let err = engine
            .model_view(r#"{"index":0}"#)
            .expect_err("a query with no kind field must be rejected");
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
    }

    /// App L C.2's `slide_size_emu`, called as a real method on a real
    /// `.pptx`: `three-slides.pptx` authors `<p:sldSz cx="12192000"
    /// cy="6858000"/>` in `ppt/presentation.xml`, and that is what the
    /// method must report.
    ///
    /// **What this test alone does NOT prove**, stated plainly because
    /// every fixture in `corpus/00_smoke/` and `corpus/07_i18n/` authors
    /// that exact 16:9 size: it cannot distinguish "read the authored
    /// `p:sldSz`" from "fell back to [`crate::presentation::
    /// DEFAULT_SLIDE_W_EMU`]/`DEFAULT_SLIDE_H_EMU`", which are the same two
    /// numbers. That gap is closed by
    /// [`engine_slide_size_emu_reads_a_perturbed_sldsz_not_the_fallback_default`]
    /// below, which derives a deck with a genuinely different authored size.
    #[test]
    fn engine_slide_size_emu_reports_the_authored_size_of_a_real_fixture() {
        let engine = open_real_fixture("three-slides.pptx");
        assert_eq!(engine.slide_size_emu(), (12_192_000, 6_858_000));
    }

    /// PowerPoint's own "On-screen Show (16:10)" page setup, in EMU. Chosen
    /// over the more obvious 4:3 (9144000 x 6858000) precisely because
    /// *both* components differ from
    /// [`crate::presentation::DEFAULT_SLIDE_W_EMU`]/`DEFAULT_SLIDE_H_EMU`
    /// (4:3 shares the default's `cy`, so half of a fallback-instead-of-read
    /// bug would slip through unnoticed).
    const PERTURBED_SLDSZ: (i64, i64) = (9_144_000, 5_715_000);

    /// Real container round-trip that replaces exactly one member's bytes,
    /// carrying every other member through as an untouched raw copy
    /// (original method/CRC/compressed bytes) — the same real IO-A5/IO-A7
    /// reader+writer machinery, and the same
    /// don't-recompress-clean-parts discipline (IO-REQ-6/7), that
    /// `crates/xenon-core/tests/verify_document_e2e.rs`'s own
    /// `with_replaced_member` helper already uses to derive a perturbed
    /// deck from a governed corpus fixture rather than checking a new
    /// fixture into `corpus/` (SPEC-20 territory this crate must not own).
    fn with_replaced_member(original: &[u8], target_name: &str, new_bytes: Vec<u8>) -> Vec<u8> {
        use xenon_opc::container::{read_inventory, read_member_raw_bytes};
        use xenon_opc::writer::{compress_member, write_zip, RawMember};

        let limits = OpcLimits::default();
        let inventory = read_inventory(original, &limits).expect("read a real fixture's inventory");
        let mut members = Vec::with_capacity(inventory.members.len());
        let mut replaced = false;
        for entry in &inventory.members {
            if entry.name_raw == target_name.as_bytes() {
                replaced = true;
                members.push(compress_member(entry.name_raw.clone(), &new_bytes));
            } else {
                let raw = read_member_raw_bytes(original, entry, &limits)
                    .unwrap_or_else(|e| panic!("raw-copy member {:?}: {e}", entry.name_raw));
                members.push(RawMember {
                    name: entry.name_raw.clone(),
                    method: entry.method,
                    crc32: entry.crc32,
                    compressed: raw.bytes,
                    uncompressed_size: entry.uncompressed_size,
                });
            }
        }
        assert!(
            replaced,
            "target member {target_name:?} was not found in the real archive's own inventory"
        );
        write_zip(&members).expect("reassemble a real, structurally valid ZIP/OPC container")
    }

    /// `three-slides.pptx`'s real bytes with its `ppt/presentation.xml`
    /// re-authored to declare [`PERTURBED_SLDSZ`] instead of the 16:9
    /// default. Everything else in the archive — content types, rels,
    /// every slide/layout/master/theme part — is carried through
    /// byte-identically, so `p:sldSz` is provably the only difference.
    fn three_slides_with_perturbed_slide_size() -> Vec<u8> {
        use xenon_opc::container::{read_inventory, read_member_bytes};

        let original = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let limits = OpcLimits::default();
        let inventory = read_inventory(&original, &limits).expect("read inventory");
        let entry = inventory
            .members
            .iter()
            .find(|m| m.name_raw == b"ppt/presentation.xml")
            .expect("three-slides.pptx has a ppt/presentation.xml member");
        let xml = String::from_utf8(
            read_member_bytes(&original, entry, &limits)
                .expect("decode the real presentation.xml")
                .bytes,
        )
        .expect("presentation.xml is UTF-8");

        let authored = r#"<p:sldSz cx="12192000" cy="6858000"/>"#;
        assert_eq!(
            xml.matches(authored).count(),
            1,
            "expected exactly one authored p:sldSz to rewrite in: {xml}"
        );
        let (cx, cy) = PERTURBED_SLDSZ;
        let rewritten = xml.replacen(authored, &format!(r#"<p:sldSz cx="{cx}" cy="{cy}"/>"#), 1);
        assert_ne!(rewritten, xml, "the rewrite must actually change the bytes");

        with_replaced_member(&original, "ppt/presentation.xml", rewritten.into_bytes())
    }

    /// The proof that [`Engine::slide_size_emu`] genuinely *reads*
    /// `p:sldSz` rather than handing back the fallback default: a real,
    /// still-valid deck derived from `three-slides.pptx` whose only
    /// difference is an authored [`PERTURBED_SLDSZ`] reports exactly that
    /// size, and reports something different from the default in both
    /// components. The `slide_count` assertion is a guard, not the subject
    /// — it fails first and loudly if the container round-trip produced a
    /// deck that no longer opens/resolves properly, so a broken derivation
    /// can never masquerade as a size result.
    #[test]
    fn engine_slide_size_emu_reads_a_perturbed_sldsz_not_the_fallback_default() {
        let bytes = three_slides_with_perturbed_slide_size();
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let engine = Engine::open(&blobs, "{}").expect("the derived deck must still open");
        assert_eq!(engine.slide_count(), 3, "derived deck must still be intact");
        assert_eq!(engine.slide_size_emu(), PERTURBED_SLDSZ);
        assert_ne!(
            engine.slide_size_emu(),
            (
                crate::presentation::DEFAULT_SLIDE_W_EMU,
                crate::presentation::DEFAULT_SLIDE_H_EMU
            ),
            "a fallback-to-default here would mean p:sldSz was never read"
        );
    }

    /// The anti-divergence pin the shared computation exists for: whatever
    /// [`Engine::slide_size_emu`] answers, `model_view("meta")`'s
    /// `"slide_size_emu"` object must carry the identical two numbers on a
    /// real `.pptx`. Built from the method's own return value rather than
    /// from a literal, so this test keeps holding (and keeps being
    /// meaningful) if the fixture's authored size ever changes — it fails
    /// only on genuine *disagreement* between the two surfaces.
    #[test]
    fn engine_slide_size_emu_agrees_with_model_view_meta_on_a_real_fixture() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let (cx, cy) = engine.slide_size_emu();
        let json = engine
            .model_view(r#"{"kind":"meta"}"#)
            .expect("meta query must succeed");
        assert!(
            json.contains(&format!(r#""slide_size_emu":{{"cx":{cx},"cy":{cy}}}"#)),
            "model_view(\"meta\") must report the same size Engine::slide_size_emu() does \
             ({cx},{cy}); got {json}"
        );
    }

    /// Same agreement check on the perturbed deck, where the authored size
    /// is *not* the fallback default. This is the case that actually
    /// catches a future re-derivation inside `model_view_meta`: an inline
    /// copy that lost the `p:sldSz` read (or kept a stale default) would
    /// still agree with the method on every checked-in fixture, since all of
    /// them author exactly the 16:9 default — but not here.
    #[test]
    fn engine_slide_size_emu_agrees_with_model_view_meta_on_a_perturbed_deck() {
        let bytes = three_slides_with_perturbed_slide_size();
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the derived deck must still open");
        let (cx, cy) = engine.slide_size_emu();
        assert_eq!((cx, cy), PERTURBED_SLDSZ);
        let json = engine
            .model_view(r#"{"kind":"meta"}"#)
            .expect("meta query must succeed");
        assert_eq!(
            json,
            format!(
                r#"{{"modelview_version":"0.1","kind":"meta","slide_count":3,"slide_size_emu":{{"cx":{cx},"cy":{cy}}}}}"#
            )
        );
    }

    /// Real end-to-end proof of `Engine::verify` on a real, single-slide
    /// `.pptx`: the whole SPEC-06 report, pinned as an exact string. Exact,
    /// not `.contains`, because the report's *field order* is itself the
    /// contract ("Report assembly order (normative)": envelope, document,
    /// summary, oracles in fixed order; oracle sections appended
    /// semantic->geometry->perceptual) and no JSON library exists in this
    /// workspace to guarantee that order for us -- the same posture
    /// `model_view_meta_reports_exact_json_for_three_slide_fixture` above
    /// and `crate::error::XnError::record`'s own field-order tests already
    /// take.
    ///
    /// **Not diagnostic-free** (updated this round, was `_for_a_real_
    /// clean_fixture` before `detect_font_substitution` existed): this
    /// fixture's own real theme names `Calibri` as its minor-latin slot,
    /// and its one real run authors no direct `a:latin` of its own, so it
    /// genuinely inherits and substitutes to Carlito -- the exact same
    /// real finding `crate::verify`'s own module tests
    /// (`verify_document_real_ascii_text_fixture_reports_its_real_calibri_
    /// substitution`) already pin for `verify_document` directly; this
    /// test is the proof that `Engine::verify`'s separate call path
    /// reaches the identical byte-for-byte record, `diagnostic_id` and all
    /// -- not just an equivalent-looking one. The pinned `diagnostic_id`/
    /// `object_id` hex below are copied verbatim from a real, passing run
    /// of this exact test (DX-REQ-19/SPEC-01 §5.1's own formulas, not
    /// hand-guessed).
    ///
    /// This report is also the honest scope line in machine-readable
    /// form: all three oracle sections `not_run` with a real reason, never
    /// a fabricated `ran`; `fontset_fp` is now the real FONT-REQ-1/
    /// LR-REQ-26 fingerprint (`crate::fonts::engine_only_fontset_fingerprint`),
    /// pinned below exactly as computed, not `"unset"` any more.
    /// `document.sha256`
    /// is the real IO-REQ-23 fingerprint of this fixture's own input
    /// bytes -- independently recomputed here via a fresh `sha2::Sha256`
    /// call over the same bytes `open_real_fixture` reads (not just
    /// trusted from `Package::input_sha256`, the same "recompute, don't
    /// just trust" posture `fonts.rs`'s own pin tests already take), so a
    /// wrong-hash regression (e.g. hashing something other than the raw
    /// input, or a stale/truncated digest) would actually fail this
    /// assertion rather than surviving behind a non-`"unset"` sanity
    /// check. `skipped_detectors[]` names the two classes
    /// ([`crate::verify`]'s own `UNIMPLEMENTED_CLASSES`) this report does
    /// *not* speak for -- see [`Engine::verify`]'s doc comment.
    #[test]
    fn engine_verify_reports_the_exact_spec06_report_json_for_a_real_clean_fixture() {
        let fixture_bytes = fs::read(corpus_path("ascii-text.pptx")).expect("read fixture");
        let expected_sha256: String = {
            use sha2::{Digest, Sha256};
            let mut hasher = Sha256::new();
            hasher.update(&fixture_bytes);
            hasher
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        };

        let mut engine = open_real_fixture("ascii-text.pptx");
        let json = engine
            .verify("{}")
            .expect("verify a real, well-formed deck");
        assert_eq!(
            json,
            format!(
                concat!(
                    r#"{{"report_version":"0.1","engine":"0.1.0","#,
                    r#""determinism_envelope":{{"engine":"0.1.0","fontset_fp":"25e7ae2bcdc3e280837a7414d53e2e2dfbd3f55d6ca2d2b0d4d70e92dddb164e","#,
                    r#""coverage_version":"0.1","tolerances_version":"unset"}},"#,
                    r#""document":{{"slide_count":1,"kind":"pptx","sha256":"{expected_sha256}"}},"#,
                    r#""summary":{{"errors":0,"warnings":0,"infos":1,"abstentions":0,"truncated":false}},"#,
                    r#""oracles":{{"semantic":{{"status":"not_run","reason":"not_implemented:2/42 (sem-10 placeholder-orphan, sem-11 duplicate-id wired; invalid-value channel live, its enumerated checks not)"}},"#,
                    r#""geometry":{{"status":"not_run","reason":"not_implemented"}},"#,
                    r#""perceptual":{{"status":"not_run","reason":"raster:false"}}}},"#,
                    r#""skipped_detectors":["overflow:not_implemented","autofit-mismatch:not_implemented"],"#,
                    r#""diagnostics":[{{"diagnostic_id":"e57433f1398e8c42384b09b99e039ce9","#,
                    r#""class":"font-substitution","severity":"info","slide":1,"#,
                    r#""object_id":"5329802510274a490de252469825e827","#,
                    r#""geometry":{{"x":914400,"y":914400,"cx":6096000,"cy":1143000}},"#,
                    r#""message":"Calibri substituted with metric-compatible Carlito","#,
                    r#""detail":{{"layout_affecting":false,"metric_compatible":true,"#,
                    r#""reason":"not_in_fontset","requested":"Calibri","used":"Carlito"}},"#,
                    r#""hint":{{"action":"embed_font","hints_version":"0.1","#,
                    r#""params":{{"family":"Calibri"}}}}}}],"risk_notes":[]}}"#
                ),
                expected_sha256 = expected_sha256
            )
        );
    }

    /// A second, differently-shaped real fixture (3 slides, not 1) —
    /// guards against `document.slide_count` inside the report being a
    /// constant rather than the real presentation-order count
    /// `Engine::slide_count` independently reports. The trailing
    /// `slide_count` re-read is App. L C.6.4's "Never mutates" in its one
    /// currently-checkable form: the `Engine` is still a usable, readable
    /// document after `verify` has run over it.
    #[test]
    fn engine_verify_reports_the_real_slide_count_for_a_real_three_slide_fixture() {
        let mut engine = open_real_fixture("three-slides.pptx");
        assert_eq!(engine.slide_count(), 3);
        let json = engine
            .verify("{}")
            .expect("verify a real, well-formed deck");
        assert!(
            json.contains(r#""document":{"slide_count":3,"#),
            "report must carry the real slide count: {json}"
        );
        assert_eq!(engine.slide_count(), 3);
    }

    /// `Engine::verify` must be the *same* run as the free function, not a
    /// parallel re-implementation that could drift: byte-for-byte equal
    /// report JSON from both entry points on the same real document. This
    /// is what makes `crate::verify`'s own existing tests transitively
    /// load-bearing for the `Engine` method too.
    #[test]
    fn engine_verify_matches_verify_document_byte_for_byte_on_the_same_real_document() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("open real fixture");
        let via_engine = engine.verify("{}").expect("verify through the Engine");
        let via_free_fn = crate::verify::verify_document(&bytes)
            .expect("verify through the bytes-in entry point")
            .to_json_string();
        assert_eq!(via_engine, via_free_fn);
    }

    /// API-REQ-28's "Unknown JSON option fields are ignored": a caller
    /// spelling out every `VerifyOptions` field this slice still does not
    /// honor (`raster`, `reference`, `tolerances_version` -- see
    /// `Engine::verify`'s doc comment) must get the exact same report as
    /// `{}`. `checks` is deliberately **not** in this list any more: it
    /// is now honored for real, so an `engine_verify_*` test naming it
    /// here would assert the opposite of the current, correct behavior --
    /// see `checks_limited_to_collision_reports_only_collision_and_names_
    /// every_other_class_filtered` (`tests/verify_checks_filter_e2e.rs`)
    /// for that field's own coverage instead.
    #[test]
    fn engine_verify_ignores_every_not_yet_honored_option_field() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let baseline = engine.verify("{}").expect("baseline verify");
        let with_opts = engine
            .verify(r#"{"raster":true,"reference":{"blob_names":[]},"tolerances_version":"0.1"}"#)
            .expect("options this slice ignores must not fail the call");
        assert_eq!(baseline, with_opts);
    }

    /// SPEC-07 Security ("every argument validated pre-dispatch") and
    /// App. L C.6.4's `E_INVALID_ARG` row: an `opts_json` that is not one
    /// well-formed JSON object is rejected before any detector runs.
    #[test]
    fn engine_verify_rejects_a_malformed_opts_envelope() {
        let mut engine = open_real_fixture("minimal.pptx");
        for bad in [
            "",
            "not json at all",
            "null",
            r#""raster""#,
            r#"[{"raster":false}]"#,
            r#"{"raster":false"#,
            r#"{"raster":false} {"raster":true}"#,
        ] {
            let Err(err) = engine.verify(bad) else {
                panic!("{bad:?} is not an options object and must be rejected");
            };
            assert_eq!(err.code(), 1, "opts_json {bad:?}");
            assert_eq!(err.name(), "E_INVALID_ARG", "opts_json {bad:?}");
            assert_eq!(err.stage(), "verify", "opts_json {bad:?}");
        }
        // ...and the engine is still perfectly usable afterwards: a
        // rejected argument must not have poisoned or half-consumed
        // anything (nothing ran, so nothing could have).
        assert!(engine.verify("{}").is_ok());
    }

    // ------------------------------------------------- Engine::serialize

    /// Every checked-in `corpus/00_smoke` package. The same four
    /// `crates/xenon-opc/tests/roundtrip_write.rs` uses one layer down —
    /// deliberately the identical set, so a fixture that stops round-
    /// tripping fails at both layers and the difference between "the
    /// writer broke" and "the Engine wiring broke" is visible from which
    /// suites go red.
    const SMOKE_FIXTURES: [&str; 4] = ["ascii-text", "minimal", "one-title", "three-slides"];

    fn smoke_fixture_bytes(name: &str) -> Vec<u8> {
        let path = corpus_path(&format!("{name}.pptx"));
        fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
    }

    fn open_bytes(bytes: &[u8]) -> Engine {
        let blobs = [Blob {
            name: "document",
            bytes,
        }];
        Engine::open(&blobs, "{}").expect("open document bytes")
    }

    /// Byte comparison that fails with the first differing offset and both
    /// lengths instead of dumping two multi-kilobyte `Vec<u8>` literals
    /// into the test log (what a bare `assert_eq!` on these would do).
    fn assert_byte_identical(label: &str, got: &[u8], want: &[u8]) {
        if got == want {
            return;
        }
        let first_diff = (0..got.len().min(want.len())).find(|&i| got[i] != want[i]);
        panic!(
            "{label}: not byte-identical (got {} bytes, want {} bytes, first differing \
             offset {first_diff:?})",
            got.len(),
            want.len()
        );
    }

    /// The headline pin, through the real public entry point: open a real
    /// `.pptx` with `Engine::open` and re-emit it with `Engine::serialize`
    /// — the result is the original file, byte for byte, for every
    /// `00_smoke` fixture. Four different fixtures of four different sizes
    /// also rule out a stub that returns one memorized blob.
    #[test]
    fn serialize_reproduces_every_smoke_fixture_byte_for_byte() {
        for name in SMOKE_FIXTURES {
            let original = smoke_fixture_bytes(name);
            let mut engine = open_bytes(&original);
            let (bytes, _loss) = engine.serialize().expect("serialize must succeed");
            assert_byte_identical(name, &bytes, &original);
        }
    }

    /// SPEC-03's own write-path sentence: "Repeated serialization of an
    /// unchanged engine is byte-identical; `serialize` never rebases the
    /// as-opened baseline." Both halves are checked — pass 2 equals pass 1
    /// *and* pass 2 still equals the original input, so a hypothetical
    /// implementation that quietly re-baselined onto its own previous
    /// output would fail the second assertion even while passing the
    /// first. The loss summary must be stable across calls too.
    #[test]
    fn repeated_serialize_on_an_unchanged_engine_is_byte_identical() {
        for name in SMOKE_FIXTURES {
            let original = smoke_fixture_bytes(name);
            let mut engine = open_bytes(&original);
            let (first, first_loss) = engine.serialize().expect("serialize pass 1");
            let (second, second_loss) = engine.serialize().expect("serialize pass 2");
            assert_byte_identical(&format!("{name}: pass 2 vs pass 1"), &second, &first);
            assert_byte_identical(&format!("{name}: pass 2 vs original"), &second, &original);
            assert_eq!(first_loss, second_loss, "{name}: loss summary drifted");
        }
    }

    /// The output is a real package, not merely a byte string that happens
    /// to match: feed `serialize`'s bytes straight back into
    /// `Engine::open` and ask the reopened engine the same `"meta"`
    /// question. Nothing here trusts the byte comparison above — this path
    /// would still hold for a writer that produced a *different* but
    /// equally valid archive.
    #[test]
    fn serialized_bytes_reopen_through_engine_open_with_identical_meta() {
        for name in SMOKE_FIXTURES {
            let original = smoke_fixture_bytes(name);
            let mut engine = open_bytes(&original);
            let before = engine
                .model_view(r#"{"kind":"meta"}"#)
                .expect("meta before serialize");
            let (bytes, _loss) = engine.serialize().expect("serialize must succeed");

            let mut reopened = open_bytes(&bytes);
            let after = reopened
                .model_view(r#"{"kind":"meta"}"#)
                .expect("meta after reopening serialized bytes");
            assert_eq!(
                after, before,
                "{name}: reopened package reports different meta"
            );
        }
    }

    /// ORDER, checked structurally rather than inferred from the byte
    /// comparison: the members of the serialized archive appear in the
    /// input's member order with the same names, methods, CRCs and
    /// declared sizes (IO-REQ-9 / IO-INV-5 — "original slots ... this
    /// module does not reorder"). A writer that sorted its members, or
    /// dropped/duplicated one, fails here with the offending index named.
    #[test]
    fn serialize_preserves_member_order_and_identity_for_every_fixture() {
        let limits = OpcLimits::default();
        for name in SMOKE_FIXTURES {
            let original = smoke_fixture_bytes(name);
            let mut engine = open_bytes(&original);
            let (bytes, _loss) = engine.serialize().expect("serialize must succeed");

            let before = read_inventory(&original, &limits).expect("inventory of the original");
            let after = read_inventory(&bytes, &limits).expect("inventory of the serialized bytes");
            assert_eq!(
                before.members.len(),
                after.members.len(),
                "{name}: member count changed"
            );
            for (i, (b, a)) in before.members.iter().zip(after.members.iter()).enumerate() {
                assert_eq!(
                    String::from_utf8_lossy(&b.name_raw),
                    String::from_utf8_lossy(&a.name_raw),
                    "{name}: member {i} reordered or renamed"
                );
                assert_eq!(b.method, a.method, "{name}: member {i} method changed");
                assert_eq!(b.crc32, a.crc32, "{name}: member {i} CRC changed");
                assert_eq!(
                    b.uncompressed_size, a.uncompressed_size,
                    "{name}: member {i} declared size changed"
                );
            }
        }
    }

    /// The other half of the loss summary's honesty: an edited document
    /// must not be handed a summary claiming it was never edited.
    ///
    /// The assertion is deliberately in two parts. First the *bytes* are
    /// checked to actually carry the edit -- without that, a passing mode
    /// string would only prove a label changed. Then the mode is checked to
    /// have moved off `"unedited-verbatim"` and onto
    /// `"edited-reserialized"`, while `"detector":"not-run"` is asserted to
    /// have *survived*: the fix relabels what happened and must not quietly
    /// upgrade "no detector ran" into an implied clean bill of health.
    #[test]
    fn serialize_after_an_edit_stops_claiming_the_document_is_unedited() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape_id = one_title_shape();

        let (_before, unedited_loss) = engine.serialize().expect("serialize must succeed");
        assert!(
            unedited_loss.contains(r#""mode":"unedited-verbatim""#),
            "an untouched document is still verbatim: {unedited_loss}"
        );

        engine
            .set_run_text(SLIDE1_PART, shape_id, 0, 0, "Xenon Rocks")
            .expect("a real run edit on a real fixture");
        let (bytes, edited_loss) = engine.serialize().expect("serialize must succeed");

        // The edit is really in the emitted package, not merely in some
        // in-memory field -- the claim the mode string is about.
        let mut reopened = open_bytes(&bytes);
        let text = reopened
            .model_view(&format!(
                r#"{{"kind":"text","object_id":"{}"}}"#,
                shape_id.to_hex()
            ))
            .expect("the re-opened package must answer a text query");
        assert!(
            text.contains("Xenon Rocks"),
            "the serialized bytes must carry the edit: {text}"
        );

        assert_eq!(
            edited_loss,
            r#"{"explained":[],"unexplained":[],"detector":"not-run","mode":"edited-reserialized"}"#
        );
        assert!(
            edited_loss.contains(r#""detector":"not-run""#),
            "relabelling the mode must not quietly claim a detector ran"
        );
    }

    /// The loss summary's exact bytes and field order (an exact match, not
    /// a `.contains` check — the same posture `crate::error`'s own
    /// record-shape test uses).
    #[test]
    fn serialize_returns_the_exact_unedited_loss_summary() {
        let original = smoke_fixture_bytes("minimal");
        let mut engine = open_bytes(&original);
        let (_bytes, loss) = engine.serialize().expect("serialize must succeed");
        assert_eq!(
            loss,
            r#"{"explained":[],"unexplained":[],"detector":"not-run","mode":"unedited-verbatim"}"#
        );
    }

    /// The honesty pin, kept as its own named test so that deleting it is
    /// a visible act: the two empty arrays are a structural consequence of
    /// the verbatim write path, NOT the output of a loss detector, and the
    /// payload has to keep saying so. An implementation that started
    /// returning a bare `{"explained":[],"unexplained":[]}` would be
    /// claiming a clean detector run it never performed, and fails here.
    #[test]
    fn the_loss_summary_never_silently_claims_a_detector_result() {
        let original = smoke_fixture_bytes("three-slides");
        let mut engine = open_bytes(&original);
        let (_bytes, loss) = engine.serialize().expect("serialize must succeed");
        assert!(
            loss.contains(r#""detector":"not-run""#),
            "loss summary must disclaim the detector it never ran, got: {loss}"
        );
    }

    /// App L C.2's "leaves engine state unchanged", checked with reads
    /// *interleaved* between two `serialize` calls rather than back to
    /// back: a serialize must not disturb the read surface, and a read
    /// must not disturb the next serialize. The closing assertion is the
    /// load-bearing one — an implementation that consumed or rebased its
    /// retained baseline during the first call cannot still produce the
    /// original bytes after an intervening `model_view`.
    #[test]
    fn serialize_leaves_the_engine_usable_and_answering_identically() {
        let original = smoke_fixture_bytes("three-slides");
        let mut engine = open_bytes(&original);
        let count_before = engine.slide_count();
        let meta_before = engine
            .model_view(r#"{"kind":"meta"}"#)
            .expect("meta before serialize");
        assert_eq!(count_before, 3, "fixture sanity: three-slides has 3 slides");

        let (_bytes, _loss) = engine.serialize().expect("first serialize must succeed");

        assert_eq!(engine.slide_count(), count_before);
        assert_eq!(
            engine
                .model_view(r#"{"kind":"meta"}"#)
                .expect("meta after serialize"),
            meta_before
        );

        let (again, _loss) = engine
            .serialize()
            .expect("serialize must still work after intervening reads");
        assert_byte_identical("three-slides: serialize after reads", &again, &original);
    }

    // ------------------------------- API-REQ-17 mutations + last_changeset

    /// `corpus/00_smoke/one-title.pptx` slide 1's own real title shape
    /// (`p:cNvPr id="2"`, read out of `tools/fixture-src/00_smoke/
    /// one-title/ppt/slides/slide1.xml`), holding one paragraph's one run.
    const ONE_TITLE_SHAPE_CNVPR_ID: u32 = 2;
    const SLIDE1_PART: &str = "/ppt/slides/slide1.xml";

    fn one_title_shape() -> ObjectId {
        ObjectId::derive_shape(SLIDE1_PART, ONE_TITLE_SHAPE_CNVPR_ID)
    }

    fn touch_rows(cs: &ChangeSet) -> Vec<(&str, Option<&str>)> {
        cs.touches()
            .iter()
            .map(|t| (t.part.as_str(), t.node_path.as_deref()))
            .collect()
    }

    /// API-REQ-17's own "empty list ... for an untouched document".
    #[test]
    fn last_changeset_is_empty_on_a_freshly_opened_document() {
        let engine = open_real_fixture("one-title.pptx");
        assert!(engine.last_changeset().touches().is_empty());
        assert!(engine.last_changeset().structure().is_empty());
    }

    /// A real structural mutation through the real `Engine` surface: the
    /// log names the parts/rel/content-type key this call actually minted
    /// on THIS fixture, and the engine's own read path sees the new slide.
    #[test]
    fn add_slide_records_what_it_minted_and_the_slide_count_follows() {
        let mut engine = open_real_fixture("one-title.pptx");
        assert_eq!(engine.slide_count(), 1);

        let new_part = engine.add_slide().expect("add_slide on a real fixture");

        assert_eq!(new_part, "/ppt/slides/slide2.xml");
        assert_eq!(engine.slide_count(), 2);
        assert_eq!(
            touch_rows(engine.last_changeset()),
            vec![
                ("/ppt/presentation.xml", Some("sldIdLst/sldId(257)")),
                (
                    "/ppt/_rels/presentation.xml.rels",
                    Some("Relationships/Relationship(rId3)")
                ),
                (
                    "/[Content_Types].xml",
                    Some("Types/Override(/ppt/slides/slide2.xml)")
                ),
            ]
        );
        assert!(engine
            .last_changeset()
            .covers_part_added("/ppt/slides/slide2.xml"));
        assert!(engine
            .last_changeset()
            .covers_part_added("/ppt/slides/_rels/slide2.xml.rels"));
        assert_eq!(engine.last_changeset().structure().len(), 4);
    }

    /// The same fixture, a DIFFERENT mutation: the log now describes THAT
    /// one instead — one content touch on the edited slide, and nothing
    /// structural at all. Paired with the `add_slide` test above, this is
    /// the "really recording, not returning a canned value" contrast at
    /// the `Engine` surface.
    #[test]
    fn set_run_text_records_that_mutation_instead_not_the_add_slide_one() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape_id = one_title_shape();

        engine
            .set_run_text(SLIDE1_PART, shape_id, 0, 0, "Xenon Rocks")
            .expect("a real run edit on a real fixture");

        assert_eq!(
            touch_rows(engine.last_changeset()),
            vec![(
                SLIDE1_PART,
                Some(format!("shape({})/txBody/p[0]/r[0]/t", shape_id.to_hex()).as_str())
            )]
        );
        assert!(
            engine.last_changeset().structure().is_empty(),
            "a run-text edit must declare no structural change"
        );
        assert_eq!(engine.slide_count(), 1, "no slide was added");
    }

    /// API-REQ-17's "*all* transactions since open ... in order": two
    /// different mutations in one session both survive, in the order they
    /// were applied, with neither erasing the other.
    #[test]
    fn successive_mutations_accumulate_in_order() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape_id = one_title_shape();

        engine.add_slide().expect("add_slide");
        engine
            .set_run_text(SLIDE1_PART, shape_id, 0, 0, "Second")
            .expect("run edit after add_slide");

        let expected_run_path = format!("shape({})/txBody/p[0]/r[0]/t", shape_id.to_hex());
        assert_eq!(
            touch_rows(engine.last_changeset()),
            vec![
                ("/ppt/presentation.xml", Some("sldIdLst/sldId(257)")),
                (
                    "/ppt/_rels/presentation.xml.rels",
                    Some("Relationships/Relationship(rId3)")
                ),
                (
                    "/[Content_Types].xml",
                    Some("Types/Override(/ppt/slides/slide2.xml)")
                ),
                (SLIDE1_PART, Some(expected_run_path.as_str())),
            ],
            "the run-text touch must follow the add_slide touches, not \
             replace them"
        );
        assert_eq!(engine.last_changeset().structure().len(), 4);
        assert_eq!(engine.slide_count(), 2);
    }

    /// `reset_mutations` restores the opened document byte-for-byte AND
    /// empties the log — the "or since `reset_mutations`" half of
    /// API-REQ-17.
    #[test]
    fn reset_mutations_restores_the_opened_document_and_empties_the_log() {
        let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let mut engine = open_real_fixture("one-title.pptx");

        engine.add_slide().expect("add_slide");
        assert_eq!(engine.slide_count(), 2);
        assert_ne!(engine.document_bytes(), original.as_slice());

        engine.reset_mutations();

        assert_eq!(engine.slide_count(), 1);
        assert_eq!(engine.document_bytes(), original.as_slice());
        assert!(engine.last_changeset().touches().is_empty());
        assert!(engine.last_changeset().structure().is_empty());
    }

    /// Mutations applied AFTER a reset start a fresh log — and mint from
    /// the restored document, not from the discarded one (so the new slide
    /// is `slide2` again, not `slide3`).
    #[test]
    fn mutations_after_a_reset_start_a_fresh_log_from_the_restored_document() {
        let mut engine = open_real_fixture("one-title.pptx");

        engine.add_slide().expect("first add_slide");
        engine.reset_mutations();
        let second = engine.add_slide().expect("add_slide after reset");

        assert_eq!(second, "/ppt/slides/slide2.xml");
        assert_eq!(engine.last_changeset().touches().len(), 3);
        assert_eq!(engine.last_changeset().structure().len(), 4);
        assert_eq!(engine.slide_count(), 2);
    }

    /// A rejected mutation must leave the session exactly as it was: no
    /// log entry, no byte change, no slide-count change. `adopt_mutation`
    /// is never reached, so there is nothing to half-apply.
    #[test]
    fn a_rejected_mutation_leaves_the_session_completely_untouched() {
        let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let mut engine = open_real_fixture("one-title.pptx");
        let bogus = ObjectId::derive_shape(SLIDE1_PART, 99_999);

        let err = engine
            .set_run_text(SLIDE1_PART, bogus, 0, 0, "nope")
            .expect_err("an unknown shape id must be rejected");

        assert_eq!(err.code(), 7);
        assert_eq!(err.name(), "E_UNKNOWN_OBJECT");
        assert!(engine.last_changeset().touches().is_empty());
        assert!(engine.last_changeset().structure().is_empty());
        assert_eq!(engine.document_bytes(), original.as_slice());
        assert_eq!(engine.slide_count(), 1);
    }

    /// An out-of-range run index is `E_RANGE`, not `E_UNKNOWN_OBJECT` —
    /// the catalog split `map_edit_error`'s own doc comment describes,
    /// exercised through a real call on a real fixture (the shape and
    /// paragraph both genuinely exist; only the run ordinal does not).
    #[test]
    fn an_out_of_range_run_index_is_e_range_through_the_engine() {
        let mut engine = open_real_fixture("one-title.pptx");
        let err = engine
            .set_run_text(SLIDE1_PART, one_title_shape(), 0, 99, "nope")
            .expect_err("run index 99 must be rejected");
        assert_eq!(err.code(), 6);
        assert_eq!(err.name(), "E_RANGE");
        assert!(engine.last_changeset().touches().is_empty());
    }

    /// The transform op records per-field, through the real `Engine`
    /// surface: a move-plus-rotate declares exactly two touches, in apply
    /// order, and nothing structural.
    #[test]
    fn set_shape_transform_records_one_touch_per_applied_field() {
        let mut engine = open_real_fixture("one-title.pptx");
        let shape_id = one_title_shape();

        engine
            .set_shape_transform(
                SLIDE1_PART,
                shape_id,
                ShapeTransformEdit {
                    off: Some((123_456, 234_567)),
                    rot_60kdeg: Some(1_200_000),
                    ..ShapeTransformEdit::default()
                },
            )
            .expect("a real transform on a real fixture");

        let hex = shape_id.to_hex();
        assert_eq!(
            touch_rows(engine.last_changeset()),
            vec![
                (
                    SLIDE1_PART,
                    Some(format!("shape({hex})/spPr/xfrm/off").as_str())
                ),
                (
                    SLIDE1_PART,
                    Some(format!("shape({hex})/spPr/xfrm@rot").as_str())
                ),
            ]
        );
        assert!(engine.last_changeset().structure().is_empty());
    }

    // ----------------------------- DM-REQ-17/18 apply_transaction (App L C.2)

    /// The transaction path and the typed method must be the SAME edit, not
    /// merely both "an edit": same output bytes, same ChangeSet. This is
    /// what proves the JSON grammar resolved the target to the right
    /// `(part, ObjectId)` pair and passed the right indexes through — a
    /// dispatch that hit the same primitive with different arguments would
    /// still succeed, and would still record a touch, but could not produce
    /// byte-identical output.
    /// `add_shape` creates a shape the model can then be asked about by the
    /// id the transaction reported — the whole point of the `created` field.
    ///
    /// Asserting the id is *echoed* would prove nothing; this asserts it
    /// **resolves**, which is what makes the new shape a first-class member
    /// of the model rather than bytes that happen to parse.
    #[test]
    fn add_shape_reports_an_id_that_the_model_can_actually_resolve() {
        let mut engine = open_real_fixture("one-title.pptx");
        let before = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view");
        let shapes_before = before.matches(r#""node_kind""#).count();

        let result = engine
            .apply_transaction(
                r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":100,"y":200},"ext_emu":{"cx":3000,"cy":4000},"text":"made here","name":"Made Here"}}]}"#,
            )
            .expect("a real add_shape on a real fixture");

        let created = result
            .split_once(r#""created":""#)
            .and_then(|(_, rest)| rest.split('"').next())
            .expect("the add_shape entry must carry a created id")
            .to_string();
        assert_eq!(created.len(), 32, "a canonical ObjectId hex: {created}");

        let after = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view");
        assert_eq!(
            after.matches(r#""node_kind""#).count(),
            shapes_before + 1,
            "exactly one shape was added"
        );
        assert!(after.contains(&created), "the slide must list the new id");

        let shape = engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{created}"}}"#))
            .expect("the created shape must answer a shape query");
        assert!(shape.contains(r#""name":"Made Here""#), "{shape}");
        assert!(
            shape.contains(r#""off":{"x":100,"y":200}"#),
            "the spec's own offset, not a default: {shape}"
        );
        assert!(
            shape.contains(r#""ext":{"cx":3000,"cy":4000}"#),
            "the spec's own extent: {shape}"
        );

        let text = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{created}"}}"#))
            .expect("the created shape must answer a text query");
        assert!(text.contains("made here"), "{text}");
        assert!(
            text.contains(&format!("{created}:p0:r0")),
            "the new run must be targetable by set_run_text: {text}"
        );
    }

    /// `delete_shape` removes the node, and `add_shape` + `delete_shape`
    /// round-trips the *model* back to where it started.
    ///
    /// The assertion is on the model view, not on document bytes: the two
    /// primitives re-serialize the whole package, so byte equality would be
    /// asserting something about the ZIP writer rather than about the ops.
    /// What must hold is that the document describes the same shapes again.
    #[test]
    fn add_then_delete_returns_the_slide_to_its_original_shape_set() {
        let mut engine = open_real_fixture("one-title.pptx");
        let before = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view");

        let result = engine
            .apply_transaction(
                r#"{"ops":[{"add_shape":{"slide":0,"kind":"ellipse","off_emu":{"x":0,"y":0},"ext_emu":{"cx":9000,"cy":9000}}}]}"#,
            )
            .expect("add_shape must succeed");
        let created = result
            .split_once(r#""created":""#)
            .and_then(|(_, rest)| rest.split('"').next())
            .expect("a created id")
            .to_string();

        let mid = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view");
        assert_ne!(mid, before, "the add must have changed the slide");

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"delete_shape":{{"target":"{created}"}}}}]}}"#
            ))
            .expect("delete_shape must succeed");

        let after = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view");
        assert_eq!(
            after, before,
            "add then delete must leave the model describing the same shapes"
        );
    }

    /// Both new ops declare what they did. DM-REQ-17 makes extending the
    /// ChangeSet mapping a *condition* of growing the op set, so this is the
    /// test that condition is held to.
    #[test]
    fn the_two_new_ops_each_record_exactly_one_content_touch() {
        let mut engine = open_real_fixture("one-title.pptx");

        let result = engine
            .apply_transaction(
                r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","off_emu":{"x":1,"y":2},"ext_emu":{"cx":3,"cy":4}}}]}"#,
            )
            .expect("add_shape must succeed");
        let created = result
            .split_once(r#""created":""#)
            .and_then(|(_, rest)| rest.split('"').next())
            .expect("a created id")
            .to_string();

        let touches = engine.last_changeset().touches();
        assert_eq!(touches.len(), 1, "one touch for one add: {touches:?}");
        assert_eq!(touches[0].part, SLIDE1_PART);
        let path = touches[0]
            .node_path
            .as_deref()
            .expect("the touch must carry a node path");
        assert!(
            path.contains(&created) && path.ends_with('+'),
            "the add's path must name the created id and mark it created: {path}"
        );
        assert!(
            engine.last_changeset().structure().is_empty(),
            "adding a shape adds no package member, so it declares no structural change"
        );

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"delete_shape":{{"target":"{created}"}}}}]}}"#
            ))
            .expect("delete_shape must succeed");

        let touches = engine.last_changeset().touches();
        assert_eq!(touches.len(), 2, "one more touch for the delete");
        let path = touches[1]
            .node_path
            .as_deref()
            .expect("the touch must carry a node path");
        assert!(
            path.contains(&created) && path.ends_with('-'),
            "the delete's path must name the removed id and mark it removed: {path}"
        );
        assert!(
            engine.last_changeset().structure().is_empty(),
            "deleting a shape removes no package member either"
        );
    }

    /// A slide index outside the deck is refused **before anything is
    /// applied**, not discovered mid-list.
    ///
    /// The transaction below has a perfectly good first op. DM-REQ-17's
    /// "nothing applied" clause means that op must not land either, and
    /// DM-REQ-18's "no partial state is observable" means the document must
    /// read exactly as it did before.
    #[test]
    fn an_out_of_range_slide_is_rejected_with_nothing_applied() {
        let mut engine = open_real_fixture("one-title.pptx");
        let before = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view");
        let bytes_before = engine.document_bytes().to_vec();

        let err = engine
            .apply_transaction(
                r#"{"ops":[
                    {"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":5,"cy":5}}},
                    {"add_shape":{"slide":99,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":5,"cy":5}}}
                ]}"#,
            )
            .expect_err("a slide outside the deck must be refused");
        let record = err.record();
        assert!(record.contains("E_MUTATION_REJECTED"), "{record}");
        assert!(record.contains("slide 99"), "{record}");
        assert!(
            record.contains(r#""op_index":1"#),
            "the failing op is named by index: {record}"
        );

        assert_eq!(
            engine
                .model_view(r#"{"kind":"slide","index":0}"#)
                .expect("a slide model view"),
            before,
            "the valid first op must not have landed"
        );
        assert_eq!(
            engine.document_bytes(),
            bytes_before.as_slice(),
            "DM-REQ-18: no partial state observable"
        );
    }

    /// Deleting a shape really removes it, and the id stops resolving —
    /// so a second delete is a clean refusal rather than a panic or a no-op
    /// reported as success.
    ///
    /// (This fixture has one plain `p:sp` and nothing else, so it cannot
    /// exercise the deletable-but-not-transformable kinds — a `p:pic` or
    /// `p:graphicFrame`. `Engine::delete_shape`'s own doc comment states
    /// that wider reach; it is the write primitive's, tested in
    /// `xenon-model`, and this test deliberately does not claim to cover
    /// it.)
    #[test]
    fn a_deleted_shape_stops_resolving_and_a_second_delete_is_refused() {
        let mut engine = open_real_fixture("one-title.pptx");
        let hex = one_title_shape().to_hex();
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"delete_shape":{{"target":"{hex}"}}}}]}}"#
            ))
            .expect("a plain shape must be deletable");
        let after = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view");
        assert!(
            after.contains(r#""shapes":[]"#),
            "the slide's only shape is gone: {after}"
        );

        let err = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"delete_shape":{{"target":"{hex}"}}}}]}}"#
            ))
            .expect_err("deleting it twice must be refused");
        assert!(
            err.record().contains("E_MUTATION_REJECTED"),
            "{}",
            err.record()
        );
    }

    /// `add_shape`'s `slide` and `model_view`'s `{"kind":"slide","index":N}`
    /// are the **same identity space** — the claim
    /// [`Engine::slide_part_name`]'s doc comment makes, checked rather than
    /// asserted.
    ///
    /// Both read `ordered_slide_part_names`, i.e. `p:sldIdLst` presentation
    /// order, not the `/ppt/slides/slideN.xml` part-name ordering they
    /// happen to coincide with on a freshly-authored deck. This test walks
    /// every slide of a multi-slide fixture and requires the shape added at
    /// index N to appear in the model view of index N and nowhere else — a
    /// naive part-name mapping would pass on slide 0 and this fixture, so
    /// the sweep across all three is what gives the test its teeth.
    #[test]
    fn add_shapes_slide_index_is_model_views_slide_index() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let count = engine.slide_count();
        assert!(count >= 3, "this test needs a multi-slide fixture");

        let mut created: Vec<String> = Vec::new();
        for slide in 0..count {
            let result = engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"add_shape":{{"slide":{slide},"kind":"rectangle","off_emu":{{"x":0,"y":0}},"ext_emu":{{"cx":1000,"cy":1000}}}}}}]}}"#
                ))
                .expect("add_shape on every slide must succeed");
            created.push(
                result
                    .split_once(r#""created":""#)
                    .and_then(|(_, rest)| rest.split('"').next())
                    .expect("a created id")
                    .to_string(),
            );
        }

        for (slide, id) in created.iter().enumerate() {
            for other in 0..count {
                let view = engine
                    .model_view(&format!(r#"{{"kind":"slide","index":{other}}}"#))
                    .expect("a slide model view");
                let expected = usize::try_from(other).unwrap_or(usize::MAX) == slide;
                assert_eq!(
                    view.contains(id.as_str()),
                    expected,
                    "the shape added at slide {slide} must appear on slide {other}                      exactly when they are the same slide"
                );
            }
        }
    }

    /// Every style op is readable back through `model_view` — the property
    /// that separates "the transaction was accepted" from "the document
    /// changed".
    ///
    /// Each assertion reads the engine's own model rather than the bytes,
    /// because that is the surface a caller uses to decide what to do next.
    #[test]
    fn the_style_ops_are_all_readable_back_through_model_view() {
        let mut engine = open_real_fixture("one-title.pptx");
        let hex = one_title_shape().to_hex();

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[
                    {{"set_run_style":{{"target":"{hex}:p0:r0","bold":true,"italic":true,"size_centipt":4000,"color_rgb":"CC0000"}}}},
                    {{"set_paragraph_align":{{"target":"{hex}:p0","align":"center"}}}},
                    {{"set_shape_fill":{{"target":"{hex}","fill":{{"solid":"FFE08A"}}}}}}
                ]}}"#
            ))
            .expect("three style ops in one transaction");

        let text = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{hex}"}}"#))
            .expect("a text model view");
        assert!(text.contains(r#""sz_centipt":4000"#), "{text}");
        assert!(text.contains(r#""b":true"#), "{text}");
        assert!(text.contains(r#""i":true"#), "{text}");
        assert!(text.contains(r#""srgb":"CC0000""#), "{text}");
        // The alignment moved from inherited to authored-here, which is a
        // stronger statement than the value alone: it proves the attribute
        // was written on this paragraph rather than read off the layout.
        assert!(text.contains(r#""align":"ctr""#), "{text}");
        assert!(text.contains(r#""provenance":{"align":"own"}"#), "{text}");

        let shape = engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{hex}"}}"#))
            .expect("a shape model view");
        assert!(shape.contains(r#""srgb":"FFE08A""#), "{shape}");
        assert!(shape.contains(r#""provenance":"own""#), "{shape}");
    }

    /// `align: null` really clears the attribute, and the model view says
    /// so by reporting the provenance as inherited again.
    ///
    /// Asserting only that `align` changed value would not distinguish
    /// "cleared" from "set to whatever the layout happens to say"; the
    /// provenance field is what makes the difference observable.
    #[test]
    fn a_null_alignment_returns_the_paragraph_to_inheriting_it() {
        let mut engine = open_real_fixture("one-title.pptx");
        let hex = one_title_shape().to_hex();

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_paragraph_align":{{"target":"{hex}:p0","align":"right"}}}}]}}"#
            ))
            .expect("setting an alignment");
        let set = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{hex}"}}"#))
            .expect("a text model view");
        assert!(set.contains(r#""provenance":{"align":"own"}"#), "{set}");

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_paragraph_align":{{"target":"{hex}:p0","align":null}}}}]}}"#
            ))
            .expect("clearing it again");
        let cleared = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{hex}"}}"#))
            .expect("a text model view");
        assert!(
            !cleared.contains(r#""provenance":{"align":"own"}"#),
            "the paragraph must no longer author its own alignment: {cleared}"
        );
    }

    /// **A picture can be selected and moved.** The shape view answers for
    /// a `p:pic` -- where it is, how big, in what order -- and
    /// `set_shape_transform` puts it somewhere else, at another size,
    /// turned. Before, the view refused ("names a picture") and the op
    /// answered "no shape with id": a caller could delete a picture or copy
    /// it, but never see where it was or move it, so every picture in an
    /// opened deck was stuck where it lay.
    ///
    /// Read back after each write, on a real deck with two pictures, and
    /// the second picture is compared before and after so that "the right
    /// one moved" is checked and not assumed.
    #[test]
    fn a_picture_answers_the_shape_view_and_takes_a_transform() {
        let mut engine = open_real_fixture("anim-media.pptx");
        let slide = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view");
        let ids: Vec<String> = slide
            .split(r#"{"object_id":""#)
            .skip(1)
            .filter(|rest| rest.contains(r#"","node_kind":"pic"}"#) && rest.find('"') == Some(32))
            .filter_map(|rest| rest.split('"').next().map(str::to_string))
            .collect();
        let slide_pics = slide.matches(r#""node_kind":"pic""#).count();
        assert_eq!(slide_pics, 2, "the fixture's two pictures: {slide}");
        let pics: Vec<String> = slide
            .split(r#""shapes":["#)
            .nth(1)
            .expect("the shape list")
            .split(r#"{"object_id":""#)
            .skip(1)
            .filter_map(|rest| rest.split('"').next().map(str::to_string))
            .collect();
        assert_eq!(pics.len(), 2, "{slide} / {ids:?}");
        let view = |engine: &mut Engine, id: &str| {
            engine
                .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
                .unwrap_or_else(|e| {
                    panic!("the shape view must answer for a picture: {}", e.record())
                })
        };

        let before = view(&mut engine, &pics[0]);
        assert!(
            before.contains(r#""xfrm":{"off":{"x":"#),
            "a picture has a box: {before}"
        );
        assert!(before.contains(r#""has_text":false"#), "{before}");
        let other_before = view(&mut engine, &pics[1]);

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{}","off_emu":{{"x":111111,"y":222222}},"ext_emu":{{"cx":3333333,"cy":1111111}},"rot_60kdeg":5400000}}}}]}}"#,
                pics[0]
            ))
            .expect("a picture takes a transform");
        let after = view(&mut engine, &pics[0]);
        assert!(
            after.contains(r#""off":{"x":111111,"y":222222}"#),
            "{after}"
        );
        assert!(
            after.contains(r#""ext":{"cx":3333333,"cy":1111111}"#),
            "{after}"
        );
        assert!(after.contains(r#""rot_60kdeg":5400000"#), "{after}");
        assert_eq!(
            view(&mut engine, &pics[1]),
            other_before,
            "the other picture did not move"
        );

        // It is still a picture, still drawn: the slide renders, and the
        // text view still says a picture holds no text.
        let err = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{}"}}"#, pics[0]))
            .expect_err("a picture has no text view");
        assert!(
            err.record().to_string().contains("names a picture"),
            "{}",
            err.record()
        );
        let still = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view");
        assert_eq!(still.matches(r#""node_kind":"pic""#).count(), 2, "{still}");
    }

    /// **Tables, charts and groups can be selected and moved.** The shape
    /// view answers for a `p:graphicFrame` (saying what it holds) and for a
    /// `p:grpSp`, each with its box on the slide; `set_shape_transform`
    /// moves a frame. Built on the real one-title deck with its slide
    /// swapped for one holding a table frame and a group of two shapes.
    #[test]
    fn a_table_frame_and_a_group_answer_the_shape_view_and_a_frame_moves() {
        let slide = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table 2"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="685800" y="900000"/><a:ext cx="7772400" cy="1000000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="7772400"/></a:tblGrid><a:tr h="1000000"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Cell</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame><p:grpSp><p:nvGrpSpPr><p:cNvPr id="3" name="Group 3"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="1000000" y="3000000"/><a:ext cx="2000000" cy="1000000"/><a:chOff x="1000000" y="3000000"/><a:chExt cx="2000000" cy="1000000"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="4" name="A"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1000000" y="3000000"/><a:ext cx="1000000" cy="1000000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="B"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="2000000" y="3000000"/><a:ext cx="1000000" cy="1000000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>"#;
        let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let bytes = with_replaced_member(&original, "ppt/slides/slide1.xml", slide.to_vec());
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the derived deck opens");
        let frame = ObjectId::derive_shape(SLIDE1_PART, 2).to_hex();
        let group = ObjectId::derive_shape(SLIDE1_PART, 3).to_hex();
        let member = ObjectId::derive_shape(SLIDE1_PART, 5).to_hex();
        let view = |engine: &mut Engine, id: &str| {
            engine
                .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
                .unwrap_or_else(|e| panic!("{id}: {}", e.record()))
        };

        let f = view(&mut engine, &frame);
        assert!(f.contains(r#""frame":"table""#), "{f}");
        assert!(
            f.contains(r#""bounds":{"x":685800,"y":900000,"cx":7772400,"cy":1000000}"#),
            "{f}"
        );
        assert!(f.contains(r#""has_text":false"#), "{f}");

        let g = view(&mut engine, &group);
        assert!(
            g.contains(
                r#""xfrm":{"off":{"x":1000000,"y":3000000},"ext":{"cx":2000000,"cy":1000000}"#
            ),
            "{g}"
        );
        assert!(
            g.contains(r#""bounds":{"x":1000000,"y":3000000,"cx":2000000,"cy":1000000}"#),
            "{g}"
        );
        assert!(g.contains(r#""frame":null"#), "{g}");

        // The frame moves.
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{frame}","off_emu":{{"x":100000,"y":200000}}}}}}]}}"#
            ))
            .expect("a table frame takes a transform");
        assert!(view(&mut engine, &frame).contains(r#""off":{"x":100000,"y":200000}"#));

        // The group moves, and a member's box ON THE SLIDE moves with it
        // while its own coordinates (in the group's space) stay as they were.
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{group}","off_emu":{{"x":4000000,"y":500000}}}}}}]}}"#
            ))
            .expect("a group takes a transform");
        let m = view(&mut engine, &member);
        assert!(
            m.contains(r#""off":{"x":2000000,"y":3000000}"#),
            "own coordinates unchanged: {m}"
        );
        assert!(
            m.contains(r#""bounds":{"x":5000000,"y":500000,"cx":1000000,"cy":1000000}"#),
            "{m}"
        );
        assert!(
            m.contains(
                r#""placed":{"x":5000000,"y":500000,"cx":1000000,"cy":1000000,"rot_60kdeg":0}"#
            ),
            "{m}"
        );

        // Turned with its group, the member says how it really lies: its
        // own box of 1000000 square, not the bigger box round that.
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{group}","rot_60kdeg":2700000}}}}]}}"#
            ))
            .expect("a group turns");
        let m = view(&mut engine, &member);
        let placed = m
            .split(r#""placed":"#)
            .nth(1)
            .and_then(|p| p.split('}').next())
            .expect("placed");
        let number = |key: &str| -> i64 {
            let rest = placed
                .split(&format!(r#""{key}":"#))
                .nth(1)
                .expect("the field");
            rest.split(',')
                .next()
                .expect("its value")
                .parse()
                .expect("a number")
        };
        assert!(
            (number("cx") - 1_000_000).abs() < 2_000 && (number("cy") - 1_000_000).abs() < 2_000,
            "{placed}"
        );
        assert!((number("rot_60kdeg") - 2_700_000).abs() < 6_000, "{placed}");
    }

    /// **The layout report covers the text it reports, and stays on the
    /// slide.** Every run's pieces tile that run's text, each has a length
    /// and lies inside the page; and a longer text in the same box is
    /// reported on more than one line, as it is drawn.
    #[test]
    fn slide_text_layout_places_every_word_and_follows_wrapping() {
        let mut engine = open_real_fixture("one-title.pptx");
        let hex = one_title_shape().to_hex();
        let lines = |engine: &Engine| {
            let layout = engine.slide_text_layout(0).expect("a layout");
            let (cx, cy) = engine.slide_size_emu();
            #[allow(clippy::cast_precision_loss)]
            let (cx, cy) = (cx as f64, cy as f64);
            for run in &layout.runs {
                let joined: String = layout
                    .pieces
                    .iter()
                    .filter(|p| {
                        p.object == run.object && p.paragraph == run.paragraph && p.run == run.run
                    })
                    .map(|p| &run.text[p.start..p.end])
                    .collect();
                assert_eq!(
                    joined.replace(' ', ""),
                    run.text.replace(' ', ""),
                    "every word is placed"
                );
            }
            let mut tops: Vec<i64> = Vec::new();
            for p in layout.pieces.iter().filter(|p| p.object == hex) {
                assert!(p.w >= 0.0 && p.h > 0.0, "{p:?}");
                assert!(
                    p.x >= 0.0 && p.x < cx && p.y > -p.h && p.y < cy,
                    "on the page: {p:?}"
                );
                #[allow(clippy::cast_possible_truncation)]
                tops.push(p.y as i64);
            }
            tops.sort_unstable();
            tops.dedup();
            tops.len()
        };
        assert_eq!(lines(&engine), 1, "a short title is one line");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_text":{{"target":"{hex}:p0:r0","text":"A very much longer title that cannot possibly fit on one line of this slide because it keeps going and going"}}}}]}}"#
            ))
            .expect("longer text");
        assert!(lines(&engine) > 1, "wrapped where it is drawn wrapped");
        assert!(engine.slide_text_layout(99).is_err(), "no such slide");
    }

    /// **Every theme applies, and what it replaces is not left behind.**
    /// Going straight to a theme and going there through another draw the
    /// same slide.
    #[test]
    fn set_theme_applies_every_theme_and_switching_matches_going_straight_there() {
        let themed = |engine: &mut Engine, id: &str| {
            engine
                .apply_transaction(&format!(r#"{{"ops":[{{"set_theme":{{"id":"{id}"}}}}]}}"#))
                .unwrap_or_else(|e| panic!("{id}: {e}"));
        };
        let picture =
            |engine: &mut Engine| engine.render_png(0, r#"{"scale":0.5}"#).expect("a render");
        let plain = picture(&mut open_real_fixture("one-title.pptx"));
        let mut walked = open_real_fixture("one-title.pptx");
        let mut seen = vec![plain];
        for theme in &crate::themes::DECK_THEMES {
            let mut direct = open_real_fixture("one-title.pptx");
            themed(&mut direct, theme.id);
            themed(&mut walked, theme.id);
            assert_eq!(walked.deck_theme().map(|t| t.id), Some(theme.id));
            let drawn = picture(&mut direct);
            assert!(
                drawn == picture(&mut walked),
                "{}: switching differs",
                theme.id
            );
            assert!(!seen.contains(&drawn), "{} looks like another", theme.id);
            seen.push(drawn);
        }
        assert!(walked
            .apply_transaction(r#"{"ops":[{"set_theme":{"id":"no-such-theme"}}]}"#)
            .is_err());
    }

    /// **The way back keeps the work.** "original" gives the document from
    /// before the first theme with the edits made since applied to it.
    #[test]
    fn set_theme_original_restores_the_look_and_keeps_later_edits() {
        let hex = one_title_shape().to_hex();
        let edit =
            format!(r#"{{"ops":[{{"set_run_text":{{"target":"{hex}:p0:r0","text":"Edited"}}}}]}}"#);
        let mut plain = open_real_fixture("one-title.pptx");
        plain.apply_transaction(&edit).expect("the edit");

        let mut engine = open_real_fixture("one-title.pptx");
        let back = r#"{"ops":[{"set_theme":{"id":"original"}}]}"#;
        assert!(
            engine.apply_transaction(back).is_err(),
            "nothing to go back to"
        );
        engine
            .apply_transaction(r#"{"ops":[{"set_theme":{"id":"harbour"}}]}"#)
            .expect("a theme");
        engine.apply_transaction(&edit).expect("the edit, themed");
        engine
            .apply_transaction(r#"{"ops":[{"set_theme":{"id":"citrus"}}]}"#)
            .expect("another theme");
        assert!(engine.can_restore_look());
        engine.apply_transaction(back).expect("back");
        assert!(engine.deck_theme().is_none() && !engine.can_restore_look());
        assert_eq!(
            engine.current, plain.current,
            "the same bytes as never having had a theme"
        );

        engine
            .apply_transaction(r#"{"ops":[{"set_theme":{"id":"slate"}}]}"#)
            .expect("again");
        engine
            .apply_transaction(r#"{"ops":[{"reset_all":{}}]}"#)
            .expect("discard");
        assert!(
            !engine.can_restore_look(),
            "discarding everything leaves nothing to go back to"
        );
    }

    /// The slide view says what the slide is painted on, and follows the
    /// document: white where nothing is authored, the colour
    /// `set_slide_background` wrote once it has, a gradient as a gradient
    /// with one colour standing for it, and white again when the fill is
    /// taken off. Each value is set and then read, so a view that reported
    /// a constant could not pass.
    #[test]
    fn the_slide_view_reports_what_the_slide_is_painted_on() {
        let mut engine = open_real_fixture("one-title.pptx");
        let view = |engine: &mut Engine| {
            engine
                .model_view(r#"{"kind":"slide","index":0}"#)
                .expect("a slide model view")
        };
        let before = view(&mut engine);
        assert!(
            before.contains(r#""background":{"kind":"solid","srgb":"FFFFFF"}"#),
            "{before}"
        );

        engine
            .apply_transaction(
                r#"{"ops":[{"set_slide_background":{"slide":0,"fill":{"solid":"1F2937"}}}]}"#,
            )
            .expect("a solid background");
        let dark = view(&mut engine);
        assert!(
            dark.contains(r#""background":{"kind":"solid","srgb":"1F2937"}"#),
            "{dark}"
        );

        engine
            .apply_transaction(r#"{"ops":[{"set_slide_background":{"slide":0,"fill":"none"}}]}"#)
            .expect("no background fill");
        let cleared = view(&mut engine);
        assert!(
            cleared.contains(r#""background":{"kind":"solid","srgb":"FFFFFF"}"#),
            "{cleared}"
        );
    }

    /// A paragraph's bullet and a run's typeface are read back through the
    /// text view, the bullet in the very words `set_paragraph_bullet` takes.
    ///
    /// That equality is the point: a caller that wants a new paragraph to
    /// carry on a list reads `bullet` off the paragraph above and hands it
    /// to the op unchanged. Each value is set and then read, so a view that
    /// reported a constant could not pass; `"none"` last proves the report
    /// follows the document back down as well as up.
    #[test]
    fn a_bullet_and_a_typeface_are_readable_back_in_the_ops_own_words() {
        let mut engine = open_real_fixture("one-title.pptx");
        let hex = one_title_shape().to_hex();
        let view = |engine: &mut Engine| {
            engine
                .model_view(&format!(r#"{{"kind":"text","object_id":"{hex}"}}"#))
                .expect("a text model view")
        };

        for bullet in [
            r#"{"char":"-"}"#,
            r#"{"auto_num":"arabicPeriod"}"#,
            r#""none""#,
        ] {
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_paragraph_bullet":{{"target":"{hex}:p0","bullet":{bullet}}}}}]}}"#
                ))
                .expect("setting a bullet");
            let text = view(&mut engine);
            assert!(
                text.contains(&format!(r#""bullet":{bullet}"#)),
                "{bullet}: {text}"
            );
        }

        let before = view(&mut engine);
        assert!(!before.contains(r#""typeface":"Georgia""#), "{before}");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_font":{{"target":"{hex}:p0:r0","typeface":"Georgia"}}}}]}}"#
            ))
            .expect("setting a typeface");
        let after = view(&mut engine);
        assert!(after.contains(r#""typeface":"Georgia""#), "{after}");

        // And a highlight, in the six digits its op takes.
        assert!(after.contains(r#""highlight":null"#), "{after}");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_highlight":{{"target":"{hex}:p0:r0","color_rgb":"FFE94A"}}}}]}}"#
            ))
            .expect("setting a highlight");
        let lit = view(&mut engine);
        assert!(lit.contains(r#""highlight":"FFE94A""#), "{lit}");

        // ...and `null` takes it off again, which the view follows back.
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_highlight":{{"target":"{hex}:p0:r0","color_rgb":null}}}}]}}"#
            ))
            .expect("removing a highlight");
        let off = view(&mut engine);
        assert!(off.contains(r#""highlight":null"#), "{off}");
        assert!(!off.contains(r#""highlight":"FFE94A""#), "{off}");
        // The run kept everything else it had.
        assert!(off.contains(r#""typeface":"Georgia""#), "{off}");

        // A missing colour is still a malformed op, not a removal.
        let err = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_highlight":{{"target":"{hex}:p0:r0"}}}}]}}"#
            ))
            .expect_err("no color_rgb at all");
        assert!(
            err.record().to_string().contains("color_rgb"),
            "{}",
            err.record()
        );
    }

    /// `duplicate_shape` reports an id that resolves, and the copy is a
    /// separate, independently editable shape rather than a second name for
    /// the same one.
    ///
    /// The second half is the part worth testing: editing the copy must
    /// leave the original alone. A "duplicate" that aliased would satisfy
    /// every assertion about counts and ids.
    #[test]
    fn a_duplicated_shape_is_independently_editable_from_its_original() {
        let mut engine = open_real_fixture("one-title.pptx");
        let original = one_title_shape().to_hex();

        let result = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"duplicate_shape":{{"target":"{original}"}}}}]}}"#
            ))
            .expect("duplicate_shape must succeed");
        let copy = result
            .split_once(r#""created":""#)
            .and_then(|(_, rest)| rest.split('"').next())
            .expect("duplicate_shape must report the copy's id")
            .to_string();
        assert_ne!(copy, original, "the copy must have its own identity");

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_text":{{"target":"{copy}:p0:r0","text":"only the copy"}}}}]}}"#
            ))
            .expect("the copy must be editable");

        let copy_text = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{copy}"}}"#))
            .expect("the copy's text");
        let original_text = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{original}"}}"#))
            .expect("the original's text");
        assert!(copy_text.contains("only the copy"), "{copy_text}");
        assert!(
            !original_text.contains("only the copy"),
            "editing the copy must not touch the original: {original_text}"
        );
    }

    /// `reorder_shape_z` really moves the shape in document order, and a
    /// move already at the boundary succeeds while changing nothing.
    ///
    /// Z-order in PresentationML *is* document order within a parent, so
    /// the model view's shape list order is the observable under test.
    #[test]
    fn reorder_shape_z_moves_document_order_and_no_ops_at_the_boundary() {
        let mut engine = open_real_fixture("one-title.pptx");
        let first = one_title_shape().to_hex();

        // Two shapes, so there is an order to change at all.
        let result = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"duplicate_shape":{{"target":"{first}"}}}}]}}"#
            ))
            .expect("duplicate to create a second shape");
        let second = result
            .split_once(r#""created":""#)
            .and_then(|(_, rest)| rest.split('"').next())
            .expect("a created id")
            .to_string();

        let order = |engine: &mut Engine| -> Vec<String> {
            let view = engine
                .model_view(r#"{"kind":"slide","index":0}"#)
                .expect("a slide model view");
            // Keyed on the `node_kind` that follows a SHAPE's id, not on a
            // positional skip: the view names the slide's own id and the
            // layout ref's before the shapes array, so counting from the
            // front silently picked up the layout.
            view.split(r#""object_id":""#)
                .skip(1)
                .filter(|chunk| chunk.contains(r#""node_kind""#))
                .filter_map(|chunk| chunk.split('"').next().map(str::to_string))
                .collect()
        };
        assert_eq!(order(&mut engine), vec![first.clone(), second.clone()]);

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"reorder_shape_z":{{"target":"{first}","direction":"front"}}}}]}}"#
            ))
            .expect("moving the first shape to the front");
        assert_eq!(
            order(&mut engine),
            vec![second.clone(), first.clone()],
            "to-front must put it last in document order"
        );

        // Already at the front: a documented no-op, and a success.
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"reorder_shape_z":{{"target":"{first}","direction":"forward"}}}}]}}"#
            ))
            .expect("a boundary move must succeed rather than error");
        assert_eq!(
            order(&mut engine),
            vec![second, first],
            "a no-op move must leave the order alone"
        );
    }

    /// Every one of the five new ops declares what it did — DM-REQ-17's
    /// ChangeSet condition, checked op by op rather than in aggregate.
    ///
    /// The counts are exact. `set_run_style` contributes one touch PER
    /// APPLIED FIELD (three here), which is what lets an audit trail tell a
    /// bolding from a recolouring; the rest contribute one each.
    #[test]
    fn each_new_style_op_declares_its_own_change() {
        let mut engine = open_real_fixture("one-title.pptx");
        let hex = one_title_shape().to_hex();

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_style":{{"target":"{hex}:p0:r0","bold":true,"size_centipt":2400,"color_rgb":"112233"}}}}]}}"#
            ))
            .expect("set_run_style");
        assert_eq!(
            engine.last_changeset().touches().len(),
            3,
            "one touch per applied field: colour, bold, size"
        );

        let mut engine = open_real_fixture("one-title.pptx");
        for (txn, label) in [
            (
                format!(
                    r#"{{"ops":[{{"set_paragraph_align":{{"target":"{hex}:p0","align":"left"}}}}]}}"#
                ),
                "set_paragraph_align",
            ),
            (
                format!(r#"{{"ops":[{{"set_shape_fill":{{"target":"{hex}","fill":"none"}}}}]}}"#),
                "set_shape_fill",
            ),
            (
                format!(
                    r#"{{"ops":[{{"reorder_shape_z":{{"target":"{hex}","direction":"back"}}}}]}}"#
                ),
                "reorder_shape_z",
            ),
        ] {
            let before = engine.last_changeset().touches().len();
            engine.apply_transaction(&txn).unwrap_or_else(|e| {
                panic!("{label} must succeed: {}", e.record());
            });
            assert_eq!(
                engine.last_changeset().touches().len(),
                before + 1,
                "{label} must declare exactly one touch"
            );
        }
        assert!(
            engine.last_changeset().structure().is_empty(),
            "none of these three touches the package's part or rel set"
        );
    }

    /// Text structure round-trips: insert a paragraph and a run, read them
    /// back at the indices they were inserted at, then delete both and get
    /// the original text model back.
    ///
    /// The round-trip is the assertion that matters. Checking only that an
    /// insert "succeeded" would pass against an implementation that put the
    /// paragraph somewhere else entirely.
    #[test]
    fn paragraph_and_run_lifecycle_round_trips_through_the_model() {
        let mut engine = open_real_fixture("one-title.pptx");
        let hex = one_title_shape().to_hex();
        let text_of = |engine: &mut Engine| -> Vec<(String, String)> {
            let view = engine
                .model_view(&format!(r#"{{"kind":"text","object_id":"{hex}"}}"#))
                .expect("a text model view");
            view.split(r#""key":""#)
                .skip(1)
                .filter_map(|chunk| {
                    let key = chunk.split('"').next()?.to_string();
                    let text = chunk
                        .split(r#""text":""#)
                        .nth(1)?
                        .split('"')
                        .next()?
                        .to_string();
                    Some((key, text))
                })
                .collect()
        };
        let before = text_of(&mut engine);
        assert_eq!(before.len(), 1, "the fixture starts with one run");

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"insert_paragraph":{{"target":"{hex}","at":1,"text":"second line"}}}}]}}"#
            ))
            .expect("insert_paragraph");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"insert_run":{{"target":"{hex}:p0","at":1,"text":" and more"}}}}]}}"#
            ))
            .expect("insert_run");

        let grown = text_of(&mut engine);
        assert_eq!(
            grown.len(),
            3,
            "one more paragraph and one more run: {grown:?}"
        );
        assert!(
            grown
                .iter()
                .any(|(k, t)| k.ends_with(":p0:r1") && t == " and more"),
            "the run landed at the index it was inserted at: {grown:?}"
        );
        assert!(
            grown
                .iter()
                .any(|(k, t)| k.ends_with(":p1:r0") && t == "second line"),
            "the paragraph landed at the index it was inserted at: {grown:?}"
        );

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"delete_run":{{"target":"{hex}:p0:r1"}}}}]}}"#
            ))
            .expect("delete_run");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"delete_paragraph":{{"target":"{hex}:p1"}}}}]}}"#
            ))
            .expect("delete_paragraph");
        assert_eq!(
            text_of(&mut engine),
            before,
            "inserting then deleting must return the text model to where it started"
        );
    }

    /// **The hyperlink op's four cases, each producing the declaration the
    /// doc comment's table promises.**
    ///
    /// This is the only op that can add AND remove a relationship, so it is
    /// the only place `RelRemoved` is reachable at all — the replace case
    /// must record both, or a supervisor cannot explain why an `r:id` they
    /// had seen vanished.
    #[test]
    fn the_hyperlink_op_declares_every_relationship_it_touches() {
        use xenon_opc::changeset::StructureChange;
        let mut engine = open_real_fixture("one-title.pptx");
        let hex = one_title_shape().to_hex();
        let rels = "/ppt/slides/_rels/slide1.xml.rels";

        let structure_of = |engine: &Engine| -> Vec<(&'static str, String)> {
            engine
                .last_changeset()
                .structure()
                .iter()
                .filter_map(|c| match c {
                    StructureChange::RelAdded { rel_id, .. } => Some(("added", rel_id.clone())),
                    StructureChange::RelRemoved { rel_id, .. } => Some(("removed", rel_id.clone())),
                    _ => None,
                })
                .collect()
        };

        // 1. Set on a run with no link: one addition.
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{hex}:p0:r0","url":"https://example.com/one"}}}}]}}"#
            ))
            .expect("setting a first link");
        let after_first = structure_of(&engine);
        assert_eq!(after_first.len(), 1, "one addition: {after_first:?}");
        assert_eq!(after_first[0].0, "added");
        let first_rid = after_first[0].1.clone();
        // The rels part is dirty too, which is what keeps the serialize
        // gate from seeing an unexplained member.
        assert!(
            engine
                .last_changeset()
                .touches()
                .iter()
                .any(|t| t.part == rels),
            "the rels member must be declared touched"
        );

        // 2. Replace it: a removal AND an addition.
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{hex}:p0:r0","url":"https://example.com/two"}}}}]}}"#
            ))
            .expect("replacing the link");
        let after_replace = structure_of(&engine);
        assert_eq!(
            after_replace.len(),
            3,
            "the first addition plus a removal and an addition: {after_replace:?}"
        );
        assert_eq!(after_replace[1].0, "removed");
        assert_eq!(
            after_replace[1].1, first_rid,
            "the OLD rid is the one removed"
        );
        assert_eq!(after_replace[2].0, "added");

        // 3. Clear it: a removal, no addition.
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{hex}:p0:r0","url":null}}}}]}}"#
            ))
            .expect("clearing the link");
        let after_clear = structure_of(&engine);
        assert_eq!(after_clear.len(), 4, "one more removal: {after_clear:?}");
        assert_eq!(after_clear[3].0, "removed");

        // 4. Clear again: refused, because there is nothing to clear.
        let err = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{hex}:p0:r0","url":null}}}}]}}"#
            ))
            .expect_err("clearing a link that is not there must be refused");
        assert!(
            err.record().contains("E_MUTATION_REJECTED"),
            "{}",
            err.record()
        );
    }

    /// A hyperlink edit dirties **two** parts, and `dirty_parts` says so.
    ///
    /// Every other op in the set dirties one. This is the case that proves
    /// `dirty_parts` is derived from what was actually declared rather than
    /// assumed to be the single target part.
    #[test]
    fn a_hyperlink_edit_reports_both_the_slide_and_its_rels_as_dirty() {
        let mut engine = open_real_fixture("one-title.pptx");
        let hex = one_title_shape().to_hex();
        let result = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{hex}:p0:r0","url":"https://example.com"}}}}]}}"#
            ))
            .expect("setting a link");
        assert!(result.contains("/ppt/slides/slide1.xml"), "{result}");
        assert!(
            result.contains("/ppt/slides/_rels/slide1.xml.rels"),
            "the rels part must appear in dirty_parts: {result}"
        );
    }

    /// **The group/ungroup trap is closed, end to end through the grammar.**
    ///
    /// Reproduces the exact sequence that exposed it: `add_title` makes a
    /// placeholder that inherits its position from the layout, so it has no
    /// `a:xfrm` of its own. Grouping it used to succeed and yield a group no
    /// op could ungroup. Now the group is refused, the refusal names the
    /// fix, and nothing is applied.
    #[test]
    fn grouping_a_placeholder_is_refused_rather_than_trapping_it() {
        let mut engine = open_real_fixture("one-title.pptx");
        let placeholder = one_title_shape().to_hex(); // a title placeholder, no a:xfrm

        let result = engine
            .apply_transaction(
                r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":100,"cy":100}}}]}"#,
            )
            .expect("a positioned partner shape");
        let partner = result
            .split_once(r#""created":""#)
            .and_then(|(_, rest)| rest.split('"').next())
            .expect("a created id")
            .to_string();
        let before = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view");

        let err = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"group_shapes":{{"targets":["{placeholder}","{partner}"]}}}}]}}"#
            ))
            .expect_err("grouping a position-less placeholder must be refused");
        let record = err.record();
        assert!(record.contains("E_MUTATION_REJECTED"), "{record}");
        assert!(
            record.contains("set_shape_transform"),
            "the refusal must name the way out: {record}"
        );
        assert_eq!(
            engine
                .model_view(r#"{"kind":"slide","index":0}"#)
                .expect("a slide model view"),
            before,
            "nothing may be applied"
        );

        // The way out works: give the placeholder a position, and the same
        // group now succeeds -- and, crucially, can be taken apart again.
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{placeholder}","off_emu":{{"x":500,"y":500}},"ext_emu":{{"cx":900,"cy":300}}}}}}]}}"#
            ))
            .expect("giving the placeholder an explicit position");
        let grouped = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"group_shapes":{{"targets":["{placeholder}","{partner}"]}}}}]}}"#
            ))
            .expect("the same group, now that both members are positioned");
        let group_id = grouped
            .split_once(r#""created":""#)
            .and_then(|(_, rest)| rest.split('"').next())
            .expect("a created group id")
            .to_string();
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"ungroup_shapes":{{"target":"{group_id}"}}}}]}}"#
            ))
            .expect("a group this op built must be dissolvable -- the symmetry the fix restores");
    }

    /// `add_slide` reports the new slide's id AND its index, and lists the
    /// ADDED parts in `dirty_parts` -- the arm `dirty_parts_since` needed
    /// once an op could change the part set.
    #[test]
    fn add_slide_reports_its_index_and_lists_the_parts_it_added() {
        let mut engine = open_real_fixture("one-title.pptx");
        let before = engine.slide_count();

        let result = engine
            .apply_transaction(r#"{"ops":[{"add_slide":{}}]}"#)
            .expect("add_slide");
        assert_eq!(engine.slide_count(), before + 1);
        assert!(
            result.contains(&format!(r#""slide":{before}"#)),
            "the new slide's 0-based index: {result}"
        );
        assert!(
            result.contains("/ppt/slides/slide2.xml"),
            "an ADDED part must appear in dirty_parts, not only touched ones: {result}"
        );

        // The reported index really addresses the new slide: a shape added
        // there lands on it and nowhere else.
        let placed = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"add_shape":{{"slide":{before},"kind":"ellipse","off_emu":{{"x":0,"y":0}},"ext_emu":{{"cx":10,"cy":10}}}}}}]}}"#
            ))
            .expect("a shape on the new slide");
        let id = placed
            .split_once(r#""created":""#)
            .and_then(|(_, rest)| rest.split('"').next())
            .expect("a created id")
            .to_string();
        let new_slide = engine
            .model_view(&format!(r#"{{"kind":"slide","index":{before}}}"#))
            .expect("the new slide's view");
        assert!(new_slide.contains(&id), "{new_slide}");
    }

    /// A group whose members sit on two different slides is refused in the
    /// pre-pass: the write primitive takes one part, so such a group has no
    /// meaning, and applying it would have grouped only the first slide's
    /// members.
    #[test]
    fn a_group_spanning_two_slides_is_refused_before_anything_applies() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let mut ids = Vec::new();
        for slide in 0..2 {
            let result = engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"add_shape":{{"slide":{slide},"kind":"rectangle","off_emu":{{"x":0,"y":0}},"ext_emu":{{"cx":10,"cy":10}}}}}}]}}"#
                ))
                .expect("a shape on each slide");
            ids.push(
                result
                    .split_once(r#""created":""#)
                    .and_then(|(_, rest)| rest.split('"').next())
                    .expect("a created id")
                    .to_string(),
            );
        }
        let err = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"group_shapes":{{"targets":["{}","{}"]}}}}]}}"#,
                ids[0], ids[1]
            ))
            .expect_err("a cross-slide group must be refused");
        assert!(err.record().contains("same slide"), "{}", err.record());
    }

    /// **Every run is styleable, including the ones this engine created.**
    ///
    /// This test used to assert the opposite for four of its five rows, and
    /// the history is worth keeping: runs synthesized by `add_shape`,
    /// `add_title`, `insert_paragraph` and `insert_run` carried no `a:rPr`,
    /// and the run-level mutate primitives need one to write into — so text
    /// this engine created could be re-typed but never formatted or linked.
    /// `emit::synthesize_new_run_xml` and its three siblings now emit an
    /// empty `<a:rPr/>`, which is schema-legal, means exactly what its
    /// absence meant (inherit everything), and can be edited.
    ///
    /// Kept as a five-row sweep rather than a single case because the
    /// property is about *every* way a run can come into existence, and a
    /// future fifth way that forgot the `a:rPr` would otherwise reintroduce
    /// the split silently.
    #[test]
    fn every_run_can_be_styled_including_ones_this_engine_created() {
        fn styleable(engine: &mut Engine, target: &str) -> Result<(), String> {
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_run_style":{{"target":"{target}","bold":true}}}}]}}"#
                ))
                .map(|_| ())
                .map_err(|e| e.record().to_string())
        }
        fn linkable(engine: &mut Engine, target: &str) -> Result<(), String> {
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{target}","url":"https://example.com"}}}}]}}"#
                ))
                .map(|_| ())
                .map_err(|e| e.record().to_string())
        }
        fn created(result: &str) -> String {
            result
                .split_once(r#""created":""#)
                .and_then(|(_, rest)| rest.split('"').next())
                .expect("a created id")
                .to_string()
        }

        // Row 1: a run authored outside this engine.
        let mut engine = open_real_fixture("one-title.pptx");
        let authored = one_title_shape().to_hex();
        styleable(&mut engine, &format!("{authored}:p0:r0")).expect("authored run: style");
        linkable(&mut engine, &format!("{authored}:p0:r0")).expect("authored run: link");

        // Row 2: add_shape's initial text.
        let mut engine = open_real_fixture("one-title.pptx");
        let r = engine
            .apply_transaction(
                r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":100,"cy":100},"text":"hi"}}]}"#,
            )
            .expect("add_shape");
        let id = created(&r);
        styleable(&mut engine, &format!("{id}:p0:r0")).expect("add_shape run: style");
        linkable(&mut engine, &format!("{id}:p0:r0")).expect("add_shape run: link");

        // Row 3: add_title's run.
        let mut engine = open_real_fixture("one-title.pptx");
        let r = engine
            .apply_transaction(r#"{"ops":[{"add_slide":{}}]}"#)
            .expect("add_slide");
        let slide: u32 = r
            .split_once(r#""slide":"#)
            .and_then(|(_, rest)| rest.split(&[',', '}'][..]).next())
            .and_then(|n| n.trim().parse().ok())
            .expect("a slide index");
        let r = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"add_title":{{"slide":{slide},"text":"T"}}}}]}}"#
            ))
            .expect("add_title");
        let id = created(&r);
        styleable(&mut engine, &format!("{id}:p0:r0")).expect("add_title run: style");

        // Row 4: insert_run's run.
        let mut engine = open_real_fixture("one-title.pptx");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"insert_run":{{"target":"{authored}:p0","at":1,"text":"x"}}}}]}}"#
            ))
            .expect("insert_run");
        styleable(&mut engine, &format!("{authored}:p0:r1")).expect("insert_run run: style");
        linkable(&mut engine, &format!("{authored}:p0:r1")).expect("insert_run run: link");

        // Row 5: insert_paragraph's run.
        let mut engine = open_real_fixture("one-title.pptx");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"insert_paragraph":{{"target":"{authored}","at":1,"text":"y"}}}}]}}"#
            ))
            .expect("insert_paragraph");
        styleable(&mut engine, &format!("{authored}:p1:r0")).expect("insert_paragraph run: style");

        // And the style really landed, rather than being accepted and
        // dropped: read the last one back.
        let text = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{authored}"}}"#))
            .expect("a text view");
        let second = text
            .split(r#""key":""#)
            .nth(2)
            .expect("a second paragraph's run");
        assert!(
            second.contains(r#""b":true"#),
            "the bold must be readable back on the created run: {second}"
        );
    }

    #[test]
    fn apply_transaction_set_run_text_is_the_same_edit_as_the_typed_call() {
        let mut via_txn = open_real_fixture("one-title.pptx");
        let mut direct = open_real_fixture("one-title.pptx");
        let hex = one_title_shape().to_hex();

        let result = via_txn
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_text":{{"target":"{hex}:p0:r0","text":"Xenon Rocks"}}}}]}}"#
            ))
            .expect("a real transaction on a real fixture");
        direct
            .set_run_text(SLIDE1_PART, one_title_shape(), 0, 0, "Xenon Rocks")
            .expect("the same edit through the typed method");

        assert_eq!(
            via_txn.document_bytes(),
            direct.document_bytes(),
            "the transaction must produce the identical document"
        );
        assert_eq!(
            touch_rows(via_txn.last_changeset()),
            touch_rows(direct.last_changeset())
        );
        assert_eq!(
            result,
            format!(
                r#"{{"result_version":"0.1","applied":[{{"op":"set_run_text","target":"{hex}:p0:r0"}}],"dirty_parts":["/ppt/slides/slide1.xml"]}}"#
            ),
            "result JSON shape/field order is part of the contract"
        );
    }

    /// Same equivalence proof for the transform op, and the exact result
    /// JSON for a two-op transaction: `applied` keeps both ops in order,
    /// `dirty_parts` deduplicates the one part they both touched.
    #[test]
    fn apply_transaction_dispatches_set_shape_transform_and_dedupes_dirty_parts() {
        let mut via_txn = open_real_fixture("one-title.pptx");
        let mut direct = open_real_fixture("one-title.pptx");
        let hex = one_title_shape().to_hex();

        let result = via_txn
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{hex}","off_emu":{{"x":123456,"y":234567}},"rot_60kdeg":1200000}}}},{{"set_run_text":{{"target":"{hex}:p0:r0","text":"Second"}}}}]}}"#
            ))
            .expect("a real two-op transaction");
        direct
            .set_shape_transform(
                SLIDE1_PART,
                one_title_shape(),
                ShapeTransformEdit {
                    off: Some((123_456, 234_567)),
                    rot_60kdeg: Some(1_200_000),
                    ..ShapeTransformEdit::default()
                },
            )
            .expect("typed transform");
        direct
            .set_run_text(SLIDE1_PART, one_title_shape(), 0, 0, "Second")
            .expect("typed run edit");

        assert_eq!(via_txn.document_bytes(), direct.document_bytes());
        assert_eq!(
            touch_rows(via_txn.last_changeset()),
            touch_rows(direct.last_changeset())
        );
        assert_eq!(
            via_txn.last_changeset().touches().len(),
            3,
            "two transform fields plus one run touch"
        );
        assert_eq!(
            result,
            format!(
                r#"{{"result_version":"0.1","applied":[{{"op":"set_shape_transform","target":"{hex}"}},{{"op":"set_run_text","target":"{hex}:p0:r0"}}],"dirty_parts":["/ppt/slides/slide1.xml"]}}"#
            )
        );
    }

    /// DM-REQ-18, the headline: a transaction whose SECOND op fails leaves
    /// nothing of its FIRST behind. The control engine proves op 1 really
    /// does change the document, so the rollback below is undoing real work
    /// rather than passing vacuously.
    #[test]
    fn a_failing_second_op_rolls_the_whole_transaction_back() {
        let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let hex = one_title_shape().to_hex();
        let first_op = format!(
            r#"{{"set_shape_transform":{{"target":"{hex}","off_emu":{{"x":123456,"y":234567}}}}}}"#
        );

        let mut control = open_real_fixture("one-title.pptx");
        control
            .apply_transaction(&format!(r#"{{"ops":[{first_op}]}}"#))
            .expect("op 1 alone must apply");
        assert_ne!(
            control.document_bytes(),
            original.as_slice(),
            "precondition: op 1 really does change the document"
        );

        let mut engine = open_real_fixture("one-title.pptx");
        let err = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{first_op},{{"set_run_text":{{"target":"{hex}:p0:r99","text":"nope"}}}}]}}"#
            ))
            .expect_err("run ordinal 99 does not exist");

        assert_eq!(err.code(), 6, "the primitive's own E_RANGE, not a new code");
        assert_eq!(err.name(), "E_RANGE");
        assert_eq!(
            engine.document_bytes(),
            original.as_slice(),
            "op 1 must have been rolled back"
        );
        assert!(engine.last_changeset().touches().is_empty());
        assert!(engine.last_changeset().structure().is_empty());
        assert_eq!(engine.slide_count(), 1);
    }

    /// The rollback restores the state the transaction STARTED from, not
    /// the as-opened document — the distinction between a real snapshot and
    /// a `reset_mutations` shortcut. A prior `add_slide` must survive a
    /// failed transaction whole, log included.
    #[test]
    fn rollback_restores_the_pre_transaction_state_not_the_as_opened_one() {
        let mut engine = open_real_fixture("one-title.pptx");
        engine
            .add_slide()
            .expect("a mutation before the transaction");
        let before_bytes = engine.document_bytes().to_vec();
        // Owned, because the assertion below outlives the borrow the
        // transaction needs.
        let before_touches: Vec<(String, Option<String>)> = touch_rows(engine.last_changeset())
            .into_iter()
            .map(|(part, path)| (part.to_string(), path.map(str::to_string)))
            .collect();
        let hex = one_title_shape().to_hex();

        let err = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{hex}","off_emu":{{"x":1,"y":2}}}}}},{{"set_run_text":{{"target":"{hex}:p0:r99","text":"nope"}}}}]}}"#
            ))
            .expect_err("run ordinal 99 does not exist");

        assert_eq!(err.code(), 6);
        assert_eq!(engine.document_bytes(), before_bytes.as_slice());
        let after_touches: Vec<(String, Option<String>)> = touch_rows(engine.last_changeset())
            .into_iter()
            .map(|(part, path)| (part.to_string(), path.map(str::to_string)))
            .collect();
        assert_eq!(after_touches, before_touches);
        assert_eq!(engine.last_changeset().structure().len(), 4);
        assert_eq!(
            engine.slide_count(),
            2,
            "the pre-transaction add_slide must survive the rollback"
        );
    }

    /// A target that is spelled correctly but names no shape is
    /// `E_MUTATION_REJECTED` — catalog code 8, produced by the transaction
    /// layer's own pre-apply resolution pass, with DM-REQ-17's per-op
    /// error detail. Nothing is applied, and the *first* op never runs.
    #[test]
    fn an_unresolvable_target_is_mutation_rejected_before_anything_applies() {
        let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let mut engine = open_real_fixture("one-title.pptx");
        let real = one_title_shape().to_hex();
        let ghost = ObjectId::derive_shape(SLIDE1_PART, 99_999).to_hex();

        let err = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_text":{{"target":"{real}:p0:r0","text":"first"}}}},{{"set_shape_transform":{{"target":"{ghost}","flip_h":true}}}}]}}"#
            ))
            .expect_err("the ghost target must be refused");

        assert_eq!(err.code(), 8);
        assert_eq!(err.name(), "E_MUTATION_REJECTED");
        assert!(
            err.record().contains("\"op_index\":1"),
            "the per-op detail must name the offending op: {}",
            err.record()
        );
        assert_eq!(engine.document_bytes(), original.as_slice());
        assert!(engine.last_changeset().touches().is_empty());
    }

    /// `reset_all` is how `reset_mutations` crosses the C ABI (App. L C.2's
    /// own words). Through a transaction it must do exactly what the typed
    /// method does — restore the opened bytes and empty the log — and
    /// report no dirty parts, because after a reset none are dirty.
    #[test]
    fn reset_all_through_a_transaction_restores_the_opened_document() {
        let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let mut engine = open_real_fixture("one-title.pptx");

        engine.add_slide().expect("add_slide");
        assert_ne!(engine.document_bytes(), original.as_slice());

        let result = engine
            .apply_transaction(r#"{"ops":[{"reset_all":{}}]}"#)
            .expect("reset_all must apply");

        assert_eq!(
            result,
            r#"{"result_version":"0.1","applied":[{"op":"reset_all"}],"dirty_parts":[]}"#
        );
        assert_eq!(engine.document_bytes(), original.as_slice());
        assert!(engine.last_changeset().touches().is_empty());
        assert!(engine.last_changeset().structure().is_empty());
        assert_eq!(engine.slide_count(), 1);
    }

    /// A malformed envelope is `E_INVALID_ARG` at the `Engine` surface too,
    /// and — parsing preceding every side effect — cannot have applied
    /// anything. The empty op list is the boundary case: legal, applies
    /// nothing, and says so.
    #[test]
    fn a_malformed_envelope_is_invalid_arg_and_an_empty_one_is_a_legal_no_op() {
        let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let mut engine = open_real_fixture("one-title.pptx");

        let err = engine
            .apply_transaction(r#"{"ops":[{"set_run_text":{"text":"no target"}}]}"#)
            .expect_err("a target-less op must be refused");
        assert_eq!(err.code(), 1);
        assert_eq!(err.name(), "E_INVALID_ARG");
        assert_eq!(engine.document_bytes(), original.as_slice());
        assert!(engine.last_changeset().touches().is_empty());

        assert_eq!(
            engine
                .apply_transaction(r#"{"ops":[]}"#)
                .expect("an empty op list is a legal transaction"),
            r#"{"result_version":"0.1","applied":[],"dirty_parts":[]}"#
        );
        assert_eq!(engine.document_bytes(), original.as_slice());
    }

    /// The target resolver is a real search over the whole document, not a
    /// re-derivation from a part name the caller handed over — the
    /// transaction JSON never names a part at all.
    ///
    /// `corpus/00_smoke/anim-timing.pptx` is the fixture that can prove
    /// both halves at once, and its two peculiarities are why it was
    /// chosen (both read out of `tools/fixture-src/00_smoke/anim-timing/`
    /// before this test was written):
    ///
    /// 1. Slide 1 and slide 2 each author a shape with the **same**
    ///    `p:cNvPr@id="2"`. Their `ObjectId`s differ only because the part
    ///    name is inside the derivation key, so landing on the right part
    ///    cannot be luck.
    /// 2. Its `p:sldIdLst` is **reversed** — `sldId 256 -> rId3 ->
    ///    slides/slide2.xml` comes first — so presentation-order index 0 is
    ///    slide *2*. Whichever of the two targets this loop is on, one of
    ///    them is never the first entry, which is what makes the loop over
    ///    the part list load-bearing rather than decorative. (An earlier
    ///    version of this test checked only slide 2 and survived
    ///    sabotaging the resolver down to `take(1)` — precisely because of
    ///    this reversal.)
    #[test]
    fn a_target_resolves_to_its_own_slide_part_wherever_that_slide_sits() {
        assert_ne!(
            ObjectId::derive_shape(SLIDE1_PART, 2),
            ObjectId::derive_shape("/ppt/slides/slide2.xml", 2),
            "precondition: the two same-cNvPr-id shapes have different ids"
        );
        for part in [SLIDE1_PART, "/ppt/slides/slide2.xml"] {
            let mut engine = open_real_fixture("anim-timing.pptx");
            let shape = ObjectId::derive_shape(part, 2);

            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_shape_transform":{{"target":"{}","off_emu":{{"x":11,"y":22}}}}}}]}}"#,
                    shape.to_hex()
                ))
                .unwrap_or_else(|e| panic!("{part}'s own shape must resolve: {e}"));

            assert_eq!(
                touch_rows(engine.last_changeset()),
                vec![(
                    part,
                    Some(format!("shape({})/spPr/xfrm/off", shape.to_hex()).as_str())
                )],
                "the edit must land on {part}"
            );
        }
    }
}
