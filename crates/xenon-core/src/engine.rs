//! SPEC-07 §"Interfaces (summary; full contracts App. L)" / "Rust surface
//! listing": the first real slice of the `Engine` facade.
//!
//! [`Engine::open`], [`Engine::slide_count`], (round 2)
//! [`Engine::model_view`], and (this run) [`Engine::verify`] exist so far.
//! `model_view` only answers the `"meta"` query kind for now (API-REQ-4/5's
//! other five named kinds parse but return a documented "recognized, not
//! yet implemented" `E_QUERY`; see `crate::model_view`'s own module doc
//! comment). `verify` runs the real detector set `crate::verify` ships —
//! which is one of SPEC-06's nine diagnostic classes, with all three
//! oracles `not_run`; see [`Engine::verify`]'s own doc comment for the
//! exact scope line, including what a clean report from it does and does
//! not entitle a consumer to conclude. Every other method the spec's
//! "Rust surface listing" section names (`render_png`, `thumbnail_png`,
//! `compile_timeline`, `apply_transaction`, `last_changeset`,
//! `reset_mutations`, `serialize`, `cancel_handle`) is
//! still unimplemented. Handle lifecycle (API-REQ-24: the FFI slot
//! registry, generations, busy/poisoned/closed states) is out of scope
//! here too — this `Engine` is a bare Rust value with no interior
//! mutability; the spec's own text scopes the registry to "handle
//! validation" at the FFI boundary, not to this crate.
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

use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

use crate::error::{map_package_error, XnCode, XnError};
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

/// An opened document. Read-only so far — see the module doc comment for
/// the full list of not-yet-implemented spec methods.
#[derive(Debug)]
pub struct Engine {
    package: Package,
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
        Ok(Engine { package })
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

    /// App. L C.2's frozen `verify(opts_json) -> report_json`: run this
    /// crate's real detector set over the document this `Engine` already
    /// holds open and return SPEC-06's Report as canonical JSON
    /// ([`xenon_verify::report::Report::to_json_string`]). The work itself
    /// is [`crate::verify::verify_package`] — the same code
    /// [`crate::verify::verify_document`] has run since its own round, on
    /// the same `Package`, in the same presentation order. Nothing is
    /// re-opened and nothing is mutated (App. L C.6.4: "Never mutates").
    ///
    /// **What this actually checks, stated plainly.** SPEC-06's diagnostic
    /// class registry is nine classes wide (`overflow`, `collision`,
    /// `off-slide`, `contrast`, `reading-order`, `broken-reference`,
    /// `font-substitution`, `unsupported-script`, `unsupported-feature`).
    /// `verify_package` implements exactly one of them, `off-slide`, and
    /// all three oracle sections report `not_run` rather than any
    /// fabricated `ran` result. Exposing `verify` here does not change
    /// that and does not claim otherwise: this method makes the existing
    /// subset *reachable*, it does not widen it. Worse — and worth saying
    /// out loud, because App. L C.6.4's own note demands the distinction
    /// ("absence-of-finding vs absence-of-looking must be distinguishable
    /// downstream") — the report's `skipped_detectors[]` today lists only
    /// per-slide degradations (a part that would not parse or lift), not
    /// the eight unimplemented classes, so a consumer reading a clean
    /// report from this method cannot yet tell "eight detectors looked and
    /// found nothing" from "eight detectors do not exist". That gap is
    /// SPEC-06's to close in `crate::verify`/`xenon-verify`, not something
    /// this wiring can honestly paper over from the `Engine` side.
    ///
    /// **`opts_json` is validated but not honored.** App. L C.6.4's
    /// `VerifyOptions` are `{raster?, reference?, tolerances_version?,
    /// checks?}`; none of the four is read here. `raster` cannot be: no
    /// perceptual oracle exists to switch on, and the report's perceptual
    /// section is already the unconditional `not_run`/`"raster:false"`
    /// pair that C.6.4's own partial-report rule prescribes for exactly
    /// that case — so this engine behaves as `{"raster":false}` whatever a
    /// caller asks for, which is honest about capability rather than
    /// silently reporting a comparison it never ran. `checks` cannot be
    /// either: filtering a one-detector set is meaningless, and C.6.4
    /// requires a filtered-out detector to be *named* in
    /// `skipped_detectors[]`, which is the same accounting the paragraph
    /// above says does not exist yet. Every field is therefore skipped
    /// under API-REQ-28's "Unknown JSON option fields are ignored" rule —
    /// but the envelope's *shape* is still checked pre-dispatch (SPEC-07
    /// Security: "every argument validated pre-dispatch"), so a caller who
    /// passes something that is not an options object at all learns that
    /// immediately instead of having it silently swallowed. This is
    /// deliberately stricter than [`Engine::open`], which ignores its own
    /// `opts_json` without even a shape check; that asymmetry is `open`'s
    /// gap, and tightening `open` is not this method's ticket.
    ///
    /// `&mut self` matches the Rust surface listing's frozen signature
    /// exactly even though nothing here mutates — App. L C.6.4's
    /// implementation note has `verify` share `render`'s per-slide layout
    /// cache, and no such cache exists in this `Engine` yet, so today the
    /// method only ever reads. Same posture as
    /// [`Engine::model_view`]'s own `&mut self`.
    ///
    /// # Errors
    /// `E_INVALID_ARG` when `opts_json` is not exactly one well-formed
    /// JSON object. That is the only reachable error: every fatal class
    /// verify could otherwise hit (`E_NOT_OPC`, `E_ENCRYPTED`,
    /// `E_MALFORMED_REQUIRED`) was already discharged by [`Engine::open`]
    /// before this `Engine` existed, and problems found *in* the document
    /// are diagnostics rather than errors by construction (API-REQ-16,
    /// restated by C.6.4: "content problems are never errors here").
    /// C.6.4 also names `E_RESOURCE` and `E_CANCELLED`; neither is
    /// reachable here because this `Engine` has no cancellation epoch and
    /// no per-operation resource accounting yet (API-REQ-24's handle
    /// lifecycle is out of scope for this crate, per the module doc
    /// comment above).
    pub fn verify(&mut self, opts_json: &str) -> Result<String, XnError> {
        crate::model_view::validate_options_object(opts_json).map_err(|reason| {
            XnError::new(
                XnCode::InvalidArg,
                "verify",
                format!("malformed verify opts_json: {reason}"),
            )
        })?;
        let xml_limits = XmlLimits::default();
        Ok(crate::verify::verify_package(&self.package, &xml_limits).to_json_string())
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

    /// Real end-to-end proof of `Engine::verify` on a real, clean
    /// single-slide `.pptx`: the whole SPEC-06 report, pinned as an exact
    /// string. Exact, not `.contains`, because the report's *field order*
    /// is itself the contract ("Report assembly order (normative)":
    /// envelope, document, summary, oracles in fixed order; oracle
    /// sections appended semantic->geometry->perceptual) and no JSON
    /// library exists in this workspace to guarantee that order for us —
    /// the same posture `model_view_meta_reports_exact_json_for_three_
    /// slide_fixture` above and `crate::error::XnError::record`'s own
    /// field-order tests already take.
    ///
    /// This report is also the honest scope line in machine-readable
    /// form: all three oracle sections `not_run` with a real reason, never
    /// a fabricated `ran`; `fontset_fp`/`sha256` still `"unset"`. See
    /// [`Engine::verify`]'s doc comment for the eight unimplemented
    /// diagnostic classes this clean report does *not* speak for.
    #[test]
    fn engine_verify_reports_the_exact_spec06_report_json_for_a_real_clean_fixture() {
        let mut engine = open_real_fixture("ascii-text.pptx");
        let json = engine
            .verify("{}")
            .expect("verify a real, well-formed deck");
        assert_eq!(
            json,
            concat!(
                r#"{"report_version":"0.1","engine":"0.1.0","#,
                r#""determinism_envelope":{"engine":"0.1.0","fontset_fp":"unset","#,
                r#""coverage_version":"0.1","tolerances_version":"unset"},"#,
                r#""document":{"slide_count":1,"kind":"pptx","sha256":"unset"},"#,
                r#""summary":{"errors":0,"warnings":0,"infos":0,"abstentions":0,"truncated":false},"#,
                r#""oracles":{"semantic":{"status":"not_run","reason":"not_implemented"},"#,
                r#""geometry":{"status":"not_run","reason":"not_implemented"},"#,
                r#""perceptual":{"status":"not_run","reason":"raster:false"}},"#,
                r#""skipped_detectors":[],"diagnostics":[],"risk_notes":[]}"#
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
    /// spelling out every App. L C.6.4 `VerifyOptions` field must get the
    /// exact same report as `{}` — this slice honors none of them, and
    /// says so rather than pretending (see `Engine::verify`'s doc
    /// comment).
    #[test]
    fn engine_verify_ignores_every_not_yet_honored_option_field() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let baseline = engine.verify("{}").expect("baseline verify");
        let with_opts = engine
            .verify(r#"{"raster":true,"checks":["off-slide"],"tolerances_version":"0.1"}"#)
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
}
