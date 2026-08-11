//! SPEC-07 §"Interfaces (summary; full contracts App. L)" / "Rust surface
//! listing": the first real slice of the `Engine` facade.
//!
//! [`Engine::open`], [`Engine::slide_count`], and [`Engine::model_view`]
//! exist so far. `model_view` answers five of API-REQ-4/5's seven named
//! query kinds — `meta` (an earlier round), plus `document`, `slide`,
//! `shape`, and `text` (this round) — and returns a documented
//! "recognized, not yet implemented" `E_QUERY` for the two that remain,
//! `diagnostics` and `fonts`; `crate::model_view`'s own module doc comment
//! states exactly why each of those two is deliberately unanswered rather
//! than merely unbuilt. Every
//! other method the spec's "Rust surface listing" section names (`verify`,
//! `render_png`, `thumbnail_png`, `compile_timeline`, `apply_transaction`,
//! `last_changeset`, `reset_mutations`, `serialize`, `cancel_handle`) is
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
    /// (`p:sldIdLst` resolved through the rel graph) when it resolves,
    /// falling back to a lexicographic stopgap when it doesn't — the exact
    /// two-step fallback `crate::render`'s own private
    /// `ordered_slide_part_names` helper already established. That helper
    /// is not `pub`, and `render.rs` carries unrelated concurrent work this
    /// run must not touch, so the two steps are composed in
    /// [`crate::model_view::ordered_slides`] instead — **the same one
    /// helper every `model_view` query kind addresses slides through**, so
    /// `slide_count`, `meta`'s `slide_count` field, `document`'s item list,
    /// and `slide {index}`'s index resolution can never silently disagree
    /// about which slides exist or in what order.
    #[must_use]
    pub fn slide_count(&self) -> u32 {
        let xml_limits = XmlLimits::default();
        let count = crate::model_view::ordered_slides(&self.package, &xml_limits).len();
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    /// API-REQ-4/5's `model_view`. This run answers five of the seven
    /// names in that requirement's own list — `meta` (versions + slide
    /// size, a prior round), `document`, `slide` {index}, `shape`
    /// {object_id}, and `text` {object_id} — and returns a typed,
    /// documented `E_QUERY` for the remaining two, `diagnostics` and
    /// `fonts`. The reason each of those two is *deliberately* unanswered
    /// (not merely unbuilt) is stated in full in [`crate::model_view`]'s
    /// own module doc comment; the short version is that this engine can
    /// currently produce a `diagnostics` list that is systematically
    /// incomplete in a way a caller cannot detect, and a `fonts` list that
    /// is a build-time constant rather than a fact about the caller's
    /// document. Neither is a shape worth freezing into a read API.
    ///
    /// `query_json`'s grammar, every response body, and the
    /// recognized-but-unimplemented vs. truly-unknown distinction all live
    /// in [`crate::model_view`]. `&mut self` matches the Rust surface
    /// listing's signature exactly even though none of the five answered
    /// kinds needs mutable access today (lift results are not yet cached
    /// on the handle — each query re-lifts the parts it reads; a slice
    /// that adds that cache, or the lazy layout the signature was written
    /// for, can land without an API break).
    ///
    /// # Errors
    /// `E_QUERY` when `query_json` fails to parse, names no `"kind"`
    /// field, names a kind outside API-REQ-4/5's grammar, omits a
    /// parameter the named kind requires, carries a malformed parameter,
    /// or names one of the two kinds this engine deliberately does not
    /// answer; `E_RANGE` for a well-formed slide index past the last
    /// slide; `E_UNKNOWN_OBJECT` for a canonical `object_id` that matches
    /// no object in any slide.
    pub fn model_view(&mut self, query_json: &str) -> Result<String, XnError> {
        let query = crate::model_view::parse_query(query_json)?;
        let limits = XmlLimits::default();
        match query.kind.as_str() {
            "meta" => Ok(self.model_view_meta()),
            "document" => {
                let page = crate::model_view::resolve_page(&query)?;
                Ok(crate::model_view::document_response(
                    &self.package,
                    &limits,
                    &page,
                ))
            }
            "slide" => {
                let index = query
                    .index
                    .ok_or_else(|| crate::model_view::missing_parameter_error("slide", "index"))?;
                let page = crate::model_view::resolve_page(&query)?;
                crate::model_view::slide_response(&self.package, &limits, index, &page)
            }
            "shape" => {
                let hex = crate::model_view::require_object_id("shape", &query)?;
                crate::model_view::shape_response(&self.package, &limits, hex)
            }
            "text" => {
                let hex = crate::model_view::require_object_id("text", &query)?;
                crate::model_view::text_response(&self.package, &limits, hex)
            }
            kind @ ("diagnostics" | "fonts") => {
                Err(crate::model_view::not_yet_implemented_error(kind))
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
        let version = crate::model_view::MODELVIEW_VERSION;
        format!(
            "{{\"modelview_version\":\"{version}\",\"kind\":\"meta\",\"slide_count\":{slide_count},\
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

    /// A kind string that *is* one of the names in the spec, but that this
    /// Engine slice deliberately does not answer, is still `E_QUERY` (the
    /// catalog has no separate "not implemented" code) but with a message
    /// distinguishable from the truly-unknown case. Both remaining kinds
    /// are checked, not just one — `crate::model_view`'s own module doc
    /// comment gives each its own separate reason, so a change that
    /// accidentally started answering one of them must not hide behind the
    /// other.
    #[test]
    fn model_view_reports_a_recognized_but_unimplemented_kind_distinctly() {
        let mut engine = open_real_fixture("minimal.pptx");
        for kind in ["diagnostics", "fonts"] {
            let err = engine
                .model_view(&format!("{{\"kind\":\"{kind}\"}}"))
                .expect_err("an unimplemented kind must still fail, honestly");
            assert_eq!(err.code(), 11, "kind {kind}");
            assert_eq!(err.name(), "E_QUERY", "kind {kind}");
            assert!(err.message().contains("not yet implemented"), "kind {kind}");
        }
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
