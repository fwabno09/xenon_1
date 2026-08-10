//! SPEC-07 §"Interfaces (summary; full contracts App. L)" / "Rust surface
//! listing": the first real slice of the `Engine` facade.
//!
//! [`Engine::open`], [`Engine::slide_count`], and (this run, round 2)
//! [`Engine::model_view`] exist so far — `model_view` only answers the
//! `"meta"` query kind for now (API-REQ-4/5's other five named kinds
//! parse but return a documented "recognized, not yet implemented"
//! `E_QUERY`; see `crate::model_view`'s own module doc comment). Handle
//! lifecycle (API-REQ-24: the FFI slot registry, generations, busy/
//! poisoned/closed states) is out of scope here — this `Engine` is a bare
//! Rust value with no interior mutability; the spec's own text scopes the
//! registry to "handle validation" at the FFI boundary, not to this crate.
//!
//! **Mutation + changeset slice (this run).** The `Engine` now owns a
//! `xenon_model::session::EditSession` alongside its `Package`, so it can
//! apply real edits to the open document and answer
//! [`Engine::last_changeset`] with what those edits actually recorded
//! (IO-REQ-22). Three typed mutation methods exist —
//! [`Engine::set_run_text`], [`Engine::set_shape_transform`],
//! [`Engine::add_slide`] — plus [`Engine::reset_mutations`] (the spec's
//! own method name and signature) and [`Engine::document_bytes`].
//!
//! Still unimplemented from the spec's "Rust surface listing": `verify`,
//! `render_png`, `thumbnail_png`, `compile_timeline`, `apply_transaction`,
//! `serialize`, `cancel_handle`.
//!
//! **`last_changeset`'s signature deviates from the spec, deliberately and
//! visibly.** The Rust surface listing gives `pub fn last_changeset(&self)
//! -> String`, and App. E pins that string's schema as `{"transactions":
//! [{txn_id, seq, op, target, old, new}…], "serialized": bool,
//! "loss_summary": null|LossReport}`. Not one of those three fields can be
//! filled honestly today: `txn_id`/`seq` are minted by
//! `apply_transaction`, which does not exist; `serialized` reports whether
//! `serialize` has run, which does not exist either; `loss_summary` needs
//! the loss detector wired into a serialize path that likewise does not
//! exist. Emitting that JSON now would mean emitting three constants —
//! precisely the "returns a canned value" failure this slice exists to
//! avoid. So this method returns the real, typed, IO-REQ-22 `ChangeSet`
//! instead, and the `-> String` projection is named here as the honest
//! remaining gap rather than faked. The typed accessor is what a future
//! `apply_transaction` will project *from*, so nothing here has to be
//! unwound to get there.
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

use xenon_model::edit::ShapeTransformEdit;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::session::EditSession;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

use crate::error::{map_edit_error, map_package_error, XnCode, XnError};
use crate::render::slide_part_names;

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

/// An opened document: the lifted model (`package`) and the edit session
/// that owns the document's bytes plus its IO-REQ-22 `ChangeSet`.
///
/// The two are kept in lockstep by [`Engine::commit_edit`]: a successful
/// mutation re-opens the package from the freshly produced bytes before
/// either field is replaced, so `package` never describes a document
/// different from the one `session.bytes()` holds — a stale `package`
/// would make [`Engine::slide_count`] and [`Engine::model_view`] answer
/// about the pre-edit document while `last_changeset` described the
/// post-edit one.
///
/// See the module doc comment for the full list of still-unimplemented
/// spec methods.
#[derive(Debug)]
pub struct Engine {
    package: Package,
    session: EditSession,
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

impl Engine {
    /// API-REQ-28 blob grammar, then `xenon_model::package::Package::
    /// open`'s own fatal-at-`open` class, mapped through
    /// [`crate::error::map_package_error`] — the one site that turns a
    /// rich `PackageError` into a catalog [`XnError`].
    ///
    /// `opts_json` is accepted (the spec's own contract names it) but not
    /// yet parsed: no JSON-parsing crate exists in this workspace yet
    /// (`docs/PROGRESS.md`'s "Network use to date" note: `serde`/
    /// `serde_json` are both still `pending`, awaiting their own
    /// dependency-intake round). Every option the real spec surface would
    /// otherwise read from it (custom container/XML limits, attachment
    /// role bindings for extra blobs) uses the built-in default instead.
    /// This is a scope limit of this slice, not a claim that the spec's
    /// contract has changed — the parameter's type and position match the
    /// Rust surface listing exactly so a future slice can start parsing it
    /// without an API break.
    pub fn open(blobs: &[Blob<'_>], _opts_json: &str) -> Result<Engine, XnError> {
        validate_blobs(blobs)?;
        let opc_limits = OpcLimits::default();
        let xml_limits = XmlLimits::default();
        let package = Package::open(blobs[0].bytes, &opc_limits, &xml_limits)
            .map_err(|e| map_package_error("open", &e))?;
        Ok(Engine {
            package,
            session: EditSession::new(blobs[0].bytes),
        })
    }

    /// API-REQ-4/5's `slide_count`: true presentation order
    /// (`crate::presentation::slide_order`, `p:sldIdLst` resolved through
    /// the rel graph) when it resolves, falling back to
    /// [`slide_part_names`]'s lexicographic stopgap when it doesn't —
    /// the exact two-step fallback `crate::render`'s own private
    /// `ordered_slide_part_names` helper already established. That
    /// helper is not `pub`, and `render.rs` carries unrelated concurrent
    /// work this run must not touch, so this function re-composes the
    /// same two public calls directly rather than either duplicating
    /// their logic or widening `render.rs`'s own surface.
    #[must_use]
    pub fn slide_count(&self) -> u32 {
        let xml_limits = XmlLimits::default();
        let count = crate::presentation::slide_order(&self.package, &xml_limits)
            .map_or_else(|| slide_part_names(&self.package).len(), |v| v.len());
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    /// API-REQ-4/5's `model_view`: this run answers exactly one of the six
    /// named query kinds, the read-only `"meta"` kind ("versions, slide
    /// size"). `query_json`'s grammar and the other five kinds' handling
    /// (parsed but reported as recognized-not-yet-implemented, vs. a truly
    /// unknown kind string) both live in [`crate::model_view`] — see that
    /// module's own doc comment for the full reasoning. `&mut self` matches
    /// the Rust surface listing's signature exactly even though this
    /// slice's `"meta"` handler does not itself need mutable access (no
    /// lazy layout is triggered by a slide-count/slide-size read) — a
    /// future kind that does trigger layout (`shape`/`text`) can land
    /// without a signature break.
    ///
    /// # Errors
    /// `E_QUERY` when `query_json` fails to parse, names no `"kind"`
    /// field, names a kind outside API-REQ-4/5's six-kind grammar, or names
    /// a real kind this slice does not yet answer.
    pub fn model_view(&mut self, query_json: &str) -> Result<String, XnError> {
        let kind = crate::model_view::parse_query_kind(query_json)?;
        match kind.as_str() {
            "meta" => Ok(self.model_view_meta()),
            other if crate::model_view::SUPPORTED_KINDS.contains(&other) => {
                Err(crate::model_view::not_yet_implemented_error(other))
            }
            other => Err(crate::model_view::unknown_kind_error(other)),
        }
    }

    /// The `"meta"` query kind's response body: `modelview_version` (every
    /// `model_view` response carries one, API-REQ-4/5), the kind echoed
    /// back, the real slide count ([`Engine::slide_count`] — not
    /// re-derived, so the two can never silently disagree), and the real
    /// slide size in EMU (`crate::presentation::slide_size_emu`, falling
    /// back to the same App K 16:9 default `crate::render`'s own render
    /// paths already fall back to when `p:sldSz` is absent/unparseable —
    /// see [`crate::presentation::DEFAULT_SLIDE_W_EMU`]'s doc comment).
    /// Field order and shape are pinned exactly by this module's own tests
    /// (no JSON library exists in this workspace to guarantee a stable key
    /// order for us, so the guarantee has to be a test, same posture
    /// `crate::error::XnError::record`'s own field-order test already
    /// established).
    fn model_view_meta(&self) -> String {
        let xml_limits = XmlLimits::default();
        let (cx, cy) = crate::presentation::slide_size_emu(&self.package, &xml_limits).unwrap_or((
            crate::presentation::DEFAULT_SLIDE_W_EMU,
            crate::presentation::DEFAULT_SLIDE_H_EMU,
        ));
        let slide_count = self.slide_count();
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"meta\",\"slide_count\":{slide_count},\
             \"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}}}}"
        )
    }

    // ------------------------------------------------ mutation + changeset

    /// IO-REQ-22: everything the mutations applied to this engine actually
    /// recorded — `(part, node-path)` touches and structural records — in
    /// the order the ops ran. Empty on a freshly opened document (the
    /// spec's own stated default) and empty again after
    /// [`Engine::reset_mutations`].
    ///
    /// **Returns the typed `ChangeSet`, not the spec's `String`** — see the
    /// module doc comment for the full argument. Short version: App. E's
    /// changeset JSON has exactly three top-level fields and all three
    /// (`transactions`, `serialized`, `loss_summary`) depend on engine
    /// methods that do not exist yet, so building that string today would
    /// mean emitting constants.
    ///
    /// Only the three ops this engine exposes methods for record anything.
    /// A caller that reaches around the engine and calls one of
    /// `xenon_model::edit`'s other thirty-three write primitives directly
    /// gets no record here — `xenon_model::session::EditSession`'s own
    /// module doc comment carries the exact wired/not-wired table.
    #[must_use]
    pub fn last_changeset(&self) -> &ChangeSet {
        self.session.changeset()
    }

    /// The document's current bytes: as opened, or as of the last
    /// successful mutation.
    ///
    /// This is **not** SPEC-07's `serialize` (which returns
    /// `(Vec<u8>, String)` and, per SPEC-03 IO-A4 step 6, must run the
    /// zero-silent-loss detector and refuse to emit bytes on an
    /// unexplained delta). It is the plain byte accessor a caller needs to
    /// hand `(original, current, changeset)` to
    /// [`crate::container_loss::verify_no_silent_loss`] themselves — which
    /// is exactly what this crate's own `engine_changeset_e2e.rs` does to
    /// prove the recorded changeset is not merely *present* but *correct*.
    /// Naming it `document_bytes` rather than `serialize` keeps the spec's
    /// method name free for the day its full contract can be honoured.
    #[must_use]
    pub fn document_bytes(&self) -> &[u8] {
        self.session.bytes()
    }

    /// The bytes this engine was opened on — the "input" side of IO-A4's
    /// two-package comparison, retained across mutations so a caller can
    /// run that comparison without having kept its own copy.
    #[must_use]
    pub fn original_document_bytes(&self) -> &[u8] {
        self.session.original_bytes()
    }

    /// SPEC-07's `reset_mutations` (exact name and signature from the Rust
    /// surface listing): discard every mutation applied since `open`.
    ///
    /// Bytes revert to the as-opened document, the changeset returns to
    /// empty, and the lifted `package` is restored to the one `open` built
    /// — all three together. Infallible by construction: the bytes being
    /// restored are the ones `Engine::open` already opened successfully, so
    /// re-opening them cannot fail for a reason `open` did not already
    /// reject. That re-open is nonetheless performed rather than assumed;
    /// if it were ever to fail, the engine keeps its current package rather
    /// than silently pairing reset bytes with a stale model, and the
    /// [`Engine::last_changeset`] reset still stands (the changeset must
    /// never outlive the deltas it claims to explain).
    pub fn reset_mutations(&mut self) {
        self.session.reset();
        let opc_limits = OpcLimits::default();
        let xml_limits = XmlLimits::default();
        if let Ok(package) = Package::open(self.session.bytes(), &opc_limits, &xml_limits) {
            self.package = package;
        }
    }

    /// SPEC-07's frozen `set_run_text` op, as a typed method: replace one
    /// run's literal characters on `part_name`'s shape `shape_id`, and
    /// record the touch that explains it.
    ///
    /// This is the typed call a future `apply_transaction` will dispatch
    /// its `{"set_run_text": {...}}` op to once a JSON parser exists in
    /// this workspace; it is not itself the JSON front door.
    ///
    /// # Errors
    /// Every `xenon_model::edit::EditError` class the underlying primitive
    /// raises, classified through [`map_edit_error`] —
    /// `E_UNKNOWN_OBJECT` for an unresolvable part/shape, `E_RANGE` for an
    /// out-of-range paragraph/run index, `E_MUTATION_REJECTED` for a
    /// rejected value (e.g. text carrying a control character XML 1.0's
    /// own `Char` production excludes). Plus `map_package_error`'s classes
    /// if the produced package somehow fails to re-open (see
    /// [`Engine::commit_edit`]). On any error the engine is left exactly as
    /// it was: same bytes, same package, same changeset.
    pub fn set_run_text(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        text: &str,
    ) -> Result<(), XnError> {
        let mut staged = self.session.clone();
        staged
            .set_run_text(part_name, shape_id, paragraph_index, run_index, text)
            .map_err(|e| map_edit_error("set_run_text", &e))?;
        self.commit_edit("set_run_text", staged)
    }

    /// SPEC-07's frozen `set_shape_transform` op, as a typed method: move,
    /// resize, rotate, and/or flip one shape, and record the touch that
    /// explains it.
    ///
    /// # Errors
    /// As [`Engine::set_run_text`], plus `E_MUTATION_REJECTED` for an
    /// all-`None` [`ShapeTransformEdit`] (nothing was asked for, so nothing
    /// is changed and — importantly — nothing is recorded) and for a
    /// negative extent.
    pub fn set_shape_transform(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        edit: ShapeTransformEdit,
    ) -> Result<(), XnError> {
        let mut staged = self.session.clone();
        staged
            .set_shape_transform(part_name, shape_id, edit)
            .map_err(|e| map_edit_error("set_shape_transform", &e))?;
        self.commit_edit("set_shape_transform", staged)
    }

    /// Append a blank slide, and record the full structural story: the two
    /// parts added, the relationship minted on
    /// `/ppt/_rels/presentation.xml.rels`, the `[Content_Types].xml`
    /// override, and the touches on the three pre-existing parts rewritten
    /// in the process. Returns the new slide's part name.
    ///
    /// Not one of SPEC-07's frozen transaction ops (DM-REQ-17's set is
    /// `set_run_text`/`set_shape_transform`/`reset_all`) — it is exposed
    /// here because it is the only primitive in the engine that produces
    /// `StructureChange` records at all, and a `last_changeset` that could
    /// only ever return touches would leave half of IO-REQ-22's own data
    /// shape unreachable from the API.
    ///
    /// # Errors
    /// Every `EditError` class `xenon_model::edit::add_slide_and_
    /// reserialize` raises, classified through [`map_edit_error`] (most of
    /// its preconditions — no `p:sldIdLst`, no namespace declaration, no
    /// slide-1 layout relationship — land on `E_MUTATION_REJECTED`), plus
    /// [`Engine::commit_edit`]'s re-open classes.
    pub fn add_slide(&mut self) -> Result<String, XnError> {
        let mut staged = self.session.clone();
        let new_part = staged
            .add_slide()
            .map_err(|e| map_edit_error("add_slide", &e))?;
        self.commit_edit("add_slide", staged)?;
        Ok(new_part)
    }

    /// Re-open the package from a staged session's bytes and, only if that
    /// succeeds, adopt both. The staging discipline (mutate a clone, commit
    /// on success) is what makes every mutation method on this type
    /// all-or-nothing across all three pieces of engine state.
    ///
    /// The clone costs one copy of the document bytes per op. That is
    /// stated plainly rather than optimized away: SPEC-07's real
    /// transactional writer is expected to hold a live model and apply ops
    /// in place, and the honest description of this slice is "correct
    /// first, and openly not the eventual design" — a half-committed
    /// engine (new bytes, stale model) is a much worse property to ship
    /// than an extra memcpy.
    ///
    /// # Errors
    /// `map_package_error`'s classes if the bytes the mutation produced do
    /// not re-open as a package. That is a genuine engine bug rather than
    /// caller error, but it is surfaced as the real container/package class
    /// rather than flattened to `E_INTERNAL`, because the detail those
    /// classes carry is what would actually diagnose it.
    fn commit_edit(&mut self, stage: &str, staged: EditSession) -> Result<(), XnError> {
        let opc_limits = OpcLimits::default();
        let xml_limits = XmlLimits::default();
        let package = Package::open(staged.bytes(), &opc_limits, &xml_limits)
            .map_err(|e| map_package_error(stage, &e))?;
        self.package = package;
        self.session = staged;
        Ok(())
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
    /// distinguishable from the truly-unknown case.
    #[test]
    fn model_view_reports_a_recognized_but_unimplemented_kind_distinctly() {
        let mut engine = open_real_fixture("minimal.pptx");
        let err = engine
            .model_view(r#"{"kind":"slide"}"#)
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
}
