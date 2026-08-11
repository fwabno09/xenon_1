//! SPEC-07 §"Interfaces (summary; full contracts App. L)" / "Rust surface
//! listing": the first real slice of the `Engine` facade.
//!
//! [`Engine::open`], [`Engine::slide_count`], and (round 2)
//! [`Engine::model_view`] exist so far — `model_view` only answers the
//! `"meta"` query kind for now (API-REQ-4/5's other five named kinds
//! parse but return a documented "recognized, not yet implemented"
//! `E_QUERY`; see `crate::model_view`'s own module doc comment).
//!
//! **This run adds the mutation/changeset slice**: three real mutation
//! methods ([`Engine::set_run_text`], [`Engine::set_shape_transform`],
//! [`Engine::add_slide`]), the API-REQ-17 session log they feed
//! ([`Engine::last_changeset`]), and [`Engine::reset_mutations`]. Every
//! other method the spec's "Rust surface listing" section names
//! (`version_json`, `verify`, `render_png`, `thumbnail_png`,
//! `compile_timeline`, `apply_transaction`, `serialize`, `cancel_handle`)
//! is still unimplemented. Handle lifecycle (API-REQ-24: the FFI slot
//! registry, generations, busy/poisoned/closed states) is out of scope
//! here too — this `Engine` is a bare Rust value with no interior
//! mutability; the spec's own text scopes the registry to "handle
//! validation" at the FFI boundary, not to this crate.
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

use xenon_model::edit::{
    add_slide_and_reserialize_recording, set_run_text_and_reserialize_recording,
    set_shape_transform_and_reserialize_recording, ShapeTransformEdit,
};
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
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
#[derive(Debug)]
pub struct Engine {
    package: Package,
    /// The bytes exactly as handed to [`Engine::open`] — the
    /// `reset_mutations` restore point.
    opened: Vec<u8>,
    /// The bytes after every mutation applied so far (`== opened` until the
    /// first successful mutation).
    current: Vec<u8>,
    /// API-REQ-17's log: everything recorded since `open`, or since the
    /// last [`Engine::reset_mutations`].
    changeset: ChangeSet,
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
            opened: blobs[0].bytes.to_vec(),
            current: blobs[0].bytes.to_vec(),
            changeset: ChangeSet::new(),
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
        self.package = package;
        self.current = new_bytes;
        self.changeset.append(unit);
        Ok(())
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
    /// Not one of DM-REQ-17's three frozen transaction ops — it is exposed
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
}
