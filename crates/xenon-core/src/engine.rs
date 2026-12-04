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

mod apply;
mod arrange;
mod changes;
mod history;
mod jobs;
mod lift;
mod look;
mod mutate_shape;
mod mutate_slide;
mod mutate_table;
mod mutate_text;
mod open;
mod render;
mod serialize;
mod verifying;
mod view;
mod view_chain;
mod view_editor;
mod view_shape;
mod view_table;
mod view_text;
mod view_text_box;

use self::history::{BeforeTheme, History};
use crate::cancel::CancelHandle;
use crate::error::{XnCode, XnError};
#[cfg(test)]
use xenon_model::edit::ShapeTransformEdit;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::ShapeNode;
use xenon_opc::changeset::ChangeSet;
#[cfg(test)]
use xenon_opc::container::read_inventory;
#[cfg(test)]
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

pub(crate) use self::changes::CHANGESET_VERSION;
pub use self::jobs::RenderJob;
pub use self::lift::{CutOut, LiftJob, LiftedLayers, PreviewJob};
pub use self::render::resolve_thumb_edge_scale;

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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
