//! SPEC-07 §"Interfaces (summary; full contracts App. L)" / "Rust surface
//! listing": the first real slice of the `Engine` facade.
//!
//! [`Engine::open`], [`Engine::slide_count`], and (round 2, extended this
//! round) [`Engine::model_view`] exist so far — `model_view` answers the
//! `"meta"` and, new this round, `"slide"` query kinds (API-REQ-4/5's
//! remaining four named kinds parse but return a documented "recognized,
//! not yet implemented" `E_QUERY`; see `crate::model_view`'s own module doc
//! comment). Every other method the spec's "Rust surface listing" section
//! names (`verify`,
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

    /// API-REQ-4/5's `model_view`: this round answers two of the six named
    /// query kinds — the read-only `"meta"` kind ("versions, slide size",
    /// round 2) and, new this round, `"slide" {index}`. `query_json`'s
    /// grammar and the remaining four kinds' handling (parsed but reported
    /// as recognized-not-yet-implemented, vs. a truly unknown kind string)
    /// both live in [`crate::model_view`] — see that module's own doc
    /// comment for the full reasoning. `&mut self` matches the Rust surface
    /// listing's signature exactly even though neither `"meta"` nor
    /// `"slide"` itself needs mutable access yet (no lazy layout is
    /// triggered by a slide-count/slide-size/slide-identity read) — a
    /// future kind that does trigger layout (`shape`/`text`) can land
    /// without a signature break.
    ///
    /// # Errors
    /// `E_QUERY` when `query_json` fails to parse, names no `"kind"`
    /// field, names a kind outside API-REQ-4/5's six-kind grammar, names a
    /// real kind this slice does not yet answer, or (`"slide"` specifically)
    /// has no `"index"` field / an `"index"` that fails to parse as a
    /// non-negative integer. `E_RANGE` when `"slide"`'s `"index"` parses
    /// fine but names a slide past the end of the document (the spec's own
    /// "Edge cases" section: "slide index out of range (`E_RANGE`)").
    pub fn model_view(&mut self, query_json: &str) -> Result<String, XnError> {
        let kind = crate::model_view::parse_query_kind(query_json)?;
        match kind.as_str() {
            "meta" => Ok(self.model_view_meta()),
            "slide" => self.model_view_slide(query_json),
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

    /// [`Engine::slide_count`]'s own two-step fallback
    /// (`crate::presentation::typed_slide_order`, falling back to
    /// [`slide_part_names`]'s lexicographic stopgap), but returning the
    /// full typed [`crate::presentation::Slide`] list [`Engine::
    /// model_view_slide`] needs rather than just a count — reusing
    /// `slide_count`'s own two function calls rather than duplicating
    /// `typed_slide_order`'s own resolution logic a second way. The
    /// fallback branch synthesizes a bare [`crate::presentation::Slide`]
    /// per part name via [`xenon_model::object_id::ObjectId::derive_part`]
    /// — the *same* derivation `typed_slide_order` itself uses for its own
    /// `id` field (SPEC-01 §5.1's part-level id formula), so a document
    /// whose `p:sldIdLst` fails to resolve still gets a stable, correctly-
    /// derived id per slide instead of a fabricated or absent one; it never
    /// gets a `layout_ref` (the fallback path has no rel-graph walk to
    /// resolve one from — same `None`-not-fabricated posture [`crate::
    /// presentation::Slide::layout_ref`]'s own doc comment already takes
    /// for a slide whose layout edge doesn't resolve).
    fn resolved_slides(&self) -> Vec<crate::presentation::Slide> {
        let xml_limits = XmlLimits::default();
        crate::presentation::typed_slide_order(&self.package, &xml_limits).unwrap_or_else(|| {
            slide_part_names(&self.package)
                .into_iter()
                .map(|part_name| crate::presentation::Slide {
                    id: xenon_model::object_id::ObjectId::derive_part(&part_name),
                    layout_ref: None,
                    part_name,
                })
                .collect()
        })
    }

    /// The `"slide" {index}` query kind's response body (API-REQ-4/5, new
    /// this round): `modelview_version`/`kind` (the same envelope fields
    /// every `model_view` response carries, [`Engine::model_view_meta`]'s
    /// own precedent), the requested `index` echoed back, the resolved
    /// slide's own `id` (32-lowercase-hex, [`xenon_model::object_id::
    /// ObjectId::to_hex`]) and `part_name`, and its resolved `layout_ref`
    /// (`null` when it doesn't resolve, or `{"id":...,"part_name":...}`
    /// when it does) — [`crate::presentation::typed_slide_order`]'s already-
    /// landed typed presentation graph composed directly, not re-derived
    /// (this method's only new logic is the index bounds check and the
    /// JSON assembly). `E_RANGE` (with the offending `index` and the
    /// resolved `slide_count` in the error's `details`) when `index` is at
    /// or past [`Self::resolved_slides`]'s own length — the exact "slide
    /// index out of range" edge case the spec's own "Edge cases" section
    /// names for this operation family. Field order and shape are pinned
    /// exactly by this module's own tests, the same "no JSON library to
    /// guarantee key order, so the guarantee is a test" posture
    /// [`Engine::model_view_meta`]'s own doc comment already states.
    fn model_view_slide(&mut self, query_json: &str) -> Result<String, XnError> {
        let index = crate::model_view::parse_slide_index(query_json)?;
        let slides = self.resolved_slides();
        let in_range = usize::try_from(index).ok().filter(|&i| i < slides.len());
        let Some(i) = in_range else {
            return Err(crate::model_view::slide_index_out_of_range_error(
                index,
                slides.len(),
            ));
        };
        let slide = &slides[i];
        let layout_ref_json = match &slide.layout_ref {
            Some(layout) => format!(
                "{{\"id\":{},\"part_name\":{}}}",
                crate::error::json_string(&layout.id.to_hex()),
                crate::error::json_string(&layout.part_name)
            ),
            None => "null".to_string(),
        };
        Ok(format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"slide\",\"index\":{index},\
             \"id\":{},\"part_name\":{},\"layout_ref\":{layout_ref_json}}}",
            crate::error::json_string(&slide.id.to_hex()),
            crate::error::json_string(&slide.part_name),
        ))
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
    ///
    /// `"shape"`, not `"slide"`: `"slide"` became a real, implemented query
    /// kind this round (see `model_view_slide_*` below), so it is no
    /// longer a faithful example of "recognized but not yet implemented" —
    /// `"shape"` is the least-implemented-since kind that still is.
    #[test]
    fn model_view_reports_a_recognized_but_unimplemented_kind_distinctly() {
        let mut engine = open_real_fixture("minimal.pptx");
        let err = engine
            .model_view(r#"{"kind":"shape"}"#)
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

    // -----------------------------------------------------------------
    // `"slide" {index}` (new this round: API-REQ-4/5's second real
    // `model_view` query kind, composed over
    // `crate::presentation::typed_slide_order`'s already-landed typed
    // presentation graph). Every id/part_name value below was independently
    // confirmed against `three-slides.pptx`/`one-title.pptx`'s own real
    // rels (`ppt/slides/_rels/slideN.xml.rels` -> `../slideLayouts/
    // slideLayout1.xml`, `ppt/_rels/presentation.xml.rels`'s own
    // `p:sldIdLst` order) and against a from-scratch,
    // independently-run `xenon_model::object_id::ObjectId::derive_part`
    // computation over each part's *real* stored name (which the OPC
    // reader normalizes to a **leading-slash** form, `"/ppt/slides/
    // slide1.xml"`, confirmed by a throwaway probe against this same
    // `Package::open` path before writing these literals) — not read off
    // this module's own would-be output, so a bug in `model_view_slide`
    // itself has a real, independent value to disagree with.
    // -----------------------------------------------------------------

    /// Exact JSON shape/field order/values against `three-slides.pptx`
    /// index 0 — an exact string match, not `.contains`, so field order is
    /// pinned too (same posture `model_view_meta_reports_exact_json_for_
    /// three_slide_fixture` already established for `"meta"`).
    #[test]
    fn model_view_slide_reports_exact_json_for_index_0_of_three_slide_fixture() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let json = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("slide query must succeed");
        assert_eq!(
            json,
            r#"{"modelview_version":"0.1","kind":"slide","index":0,"id":"c95465136006e7aecbc3ac1081ded0bd","part_name":"/ppt/slides/slide1.xml","layout_ref":{"id":"79448e123476e973a2c3913a372ca1d4","part_name":"/ppt/slideLayouts/slideLayout1.xml"}}"#
        );
    }

    /// STRUCTURE/ORDER, not just "index 0 works": indices 1 and 2 of the
    /// *same* three-slide fixture resolve to their own genuinely distinct
    /// `id`/`part_name` (not index 0's value repeated, the exact bug class
    /// a `.map()`/lookup accidentally pinned to the first slide would
    /// produce — `crate::presentation`'s own doc comments name this same
    /// bug class for `layout_ref` resolution and guard it the same way).
    #[test]
    fn model_view_slide_reports_distinct_json_for_index_1_and_2_of_three_slide_fixture() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let json1 = engine
            .model_view(r#"{"kind":"slide","index":1}"#)
            .expect("slide query index 1 must succeed");
        assert_eq!(
            json1,
            r#"{"modelview_version":"0.1","kind":"slide","index":1,"id":"ed46e68458c3694013da3b7769374da7","part_name":"/ppt/slides/slide2.xml","layout_ref":{"id":"79448e123476e973a2c3913a372ca1d4","part_name":"/ppt/slideLayouts/slideLayout1.xml"}}"#
        );
        let json2 = engine
            .model_view(r#"{"kind":"slide","index":2}"#)
            .expect("slide query index 2 must succeed");
        assert_eq!(
            json2,
            r#"{"modelview_version":"0.1","kind":"slide","index":2,"id":"1b717a9fe24ce4b28ece58a4f4f6a81e","part_name":"/ppt/slides/slide3.xml","layout_ref":{"id":"79448e123476e973a2c3913a372ca1d4","part_name":"/ppt/slideLayouts/slideLayout1.xml"}}"#
        );
        // The same handle answering two different indices in a row must
        // not get "stuck" on the first query's own resolved slide -- a
        // real, plausible bug for any implementation that accidentally
        // caches/memoizes the *first* resolved slide rather than
        // re-resolving `index` against the full list on every call.
        assert_ne!(json1, json2);
    }

    /// Same real-file proof on the one-slide fixture: index 0 resolves to
    /// its own distinct id (guards against a hardcoded id shared with the
    /// three-slide fixture's own index-0 test above would-be-hide) --
    /// **not** distinct here (both fixtures' `slide1.xml` derive the exact
    /// same `ObjectId`, confirmed independently), which is itself the
    /// correct, spec-faithful answer: `ObjectId::derive_part` is a pure
    /// function of the part *name*, not of which document it came from, so
    /// two different decks whose first slide is genuinely named
    /// `slide1.xml` are *supposed* to produce the same id for it.
    #[test]
    fn model_view_slide_reports_exact_json_for_index_0_of_one_slide_fixture() {
        let mut engine = open_real_fixture("one-title.pptx");
        let json = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("slide query must succeed");
        assert_eq!(
            json,
            r#"{"modelview_version":"0.1","kind":"slide","index":0,"id":"c95465136006e7aecbc3ac1081ded0bd","part_name":"/ppt/slides/slide1.xml","layout_ref":{"id":"79448e123476e973a2c3913a372ca1d4","part_name":"/ppt/slideLayouts/slideLayout1.xml"}}"#
        );
    }

    /// The spec's own "Edge cases" section: "slide index out of range
    /// (`E_RANGE`)". `index:3` on a 3-slide fixture (valid indices 0..=2).
    #[test]
    fn model_view_slide_index_at_slide_count_is_e_range() {
        let mut engine = open_real_fixture("three-slides.pptx");
        let err = engine
            .model_view(r#"{"kind":"slide","index":3}"#)
            .expect_err("index == slide_count must be out of range");
        assert_eq!(err.code(), 6);
        assert_eq!(err.name(), "E_RANGE");
        assert!(err
            .record()
            .contains("\"details\":{\"index\":3,\"slide_count\":3}"));
    }

    /// A second, differently-shaped out-of-range case on a different
    /// fixture (1 slide, index 1) -- guards against the bounds check only
    /// happening to be right for the "index == count" boundary on one
    /// specific slide count.
    #[test]
    fn model_view_slide_out_of_range_on_one_slide_fixture() {
        let mut engine = open_real_fixture("one-title.pptx");
        let err = engine
            .model_view(r#"{"kind":"slide","index":1}"#)
            .expect_err("index 1 on a 1-slide deck must be out of range");
        assert_eq!(err.code(), 6);
        assert_eq!(err.name(), "E_RANGE");
        assert!(err
            .record()
            .contains("\"details\":{\"index\":1,\"slide_count\":1}"));
    }

    /// A wildly-out-of-range index (far past `slide_count`, not just one
    /// past it) is still a clean `E_RANGE`, not a panic/overflow -- the
    /// index still fits `usize` on a 64-bit host, so this exercises the
    /// ordinary bounds-check path, not `parse_uint_literal`'s own
    /// saturation path (see `model_view_slide_absurdly_large_index_is_
    /// still_a_clean_e_range` below for that one).
    #[test]
    fn model_view_slide_far_out_of_range_index_is_e_range_not_a_panic() {
        let mut engine = open_real_fixture("minimal.pptx");
        let err = engine
            .model_view(r#"{"kind":"slide","index":1000000}"#)
            .expect_err("a huge index must be rejected cleanly");
        assert_eq!(err.code(), 6);
        assert_eq!(err.name(), "E_RANGE");
    }

    /// An index literal too large to fit `u64` at all (`parse_uint_
    /// literal`'s own saturating path) must still resolve to a clean
    /// `E_RANGE`, not a parse failure or a panic, through the real
    /// `Engine::model_view` call.
    #[test]
    fn model_view_slide_absurdly_large_index_is_still_a_clean_e_range() {
        let mut engine = open_real_fixture("minimal.pptx");
        let err = engine
            .model_view(r#"{"kind":"slide","index":999999999999999999999999999999}"#)
            .expect_err("an unrepresentable index must be rejected cleanly");
        assert_eq!(err.code(), 6);
        assert_eq!(err.name(), "E_RANGE");
    }

    /// `"slide"` with no `"index"` field at all is `E_QUERY`, distinct
    /// from the `E_RANGE` an out-of-bounds-but-present index gets.
    #[test]
    fn model_view_slide_missing_index_field_is_e_query() {
        let mut engine = open_real_fixture("minimal.pptx");
        let err = engine
            .model_view(r#"{"kind":"slide"}"#)
            .expect_err("a slide query with no index must be rejected");
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
        assert!(err.message().contains("\"index\""));
    }

    /// A negative `"index"` is `E_QUERY` (malformed: not even a valid
    /// non-negative integer literal), not `E_RANGE` -- `E_RANGE` is only
    /// for a value that parses fine but names a slide past the end.
    #[test]
    fn model_view_slide_negative_index_is_e_query_not_e_range() {
        let mut engine = open_real_fixture("minimal.pptx");
        let err = engine
            .model_view(r#"{"kind":"slide","index":-1}"#)
            .expect_err("a negative index must be rejected as malformed");
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
    }

    /// Forward-compatible envelope: extra caller fields alongside
    /// `"kind"`/`"index"` (API-REQ-28's "Unknown JSON option fields are
    /// ignored") must not change the `"slide"` response at all.
    #[test]
    fn model_view_slide_ignores_unrelated_envelope_fields() {
        let mut engine = open_real_fixture("one-title.pptx");
        let json = engine
            .model_view(r#"{"kind":"slide","index":0,"future_option":{"nested":[1,2,3]}}"#)
            .expect("slide query with extra fields must still succeed");
        assert!(json.starts_with(r#"{"modelview_version":"0.1","kind":"slide","index":0"#));
        assert!(json.contains("\"part_name\":\"/ppt/slides/slide1.xml\""));
    }
}
