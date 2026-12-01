//! Opening a document: the blobs an engine is given, and the first facts
//! read from them.

use super::history::History;
use super::{Blob, Engine};
use crate::cancel::CancelHandle;
use crate::error::{map_package_error, XnCode, XnError};
use crate::open_options::parse_open_options;
use crate::render::slide_part_names;
use xenon_model::package::Package;
use xenon_opc::changeset::ChangeSet;

/// API-REQ-28 grammar ceilings this slice enforces, verbatim from the
/// spec text ("names ... <=256 bytes; <=64 attachments; <=512 MB total").
const MAX_ATTACHMENT_NAME_LEN: usize = 256;

const MAX_ATTACHMENTS: usize = 64;

const MAX_TOTAL_BLOB_BYTES: u64 = 512 * 1024 * 1024;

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
    pub(super) fn ordered_slide_part_names(&self) -> Vec<String> {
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
}
