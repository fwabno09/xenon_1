//! SPEC-07 §"Interfaces (summary; full contracts App. L)" / "Rust surface
//! listing": the first real slice of the `Engine` facade.
//!
//! [`Engine::open`], [`Engine::slide_count`], [`Engine::slide_size_emu`],
//! [`Engine::render_png`], and [`Engine::model_view`] exist so far —
//! `model_view` only answers the `"meta"` query kind for now (API-REQ-4/5's
//! other five named kinds parse but return a documented "recognized, not
//! yet implemented"
//! `E_QUERY`; see `crate::model_view`'s own module doc comment). Every
//! other method the spec's "Rust surface listing" section names (`verify`,
//! `version_json`, `thumbnail_png`, `compile_timeline`,
//! `apply_transaction`, `last_changeset`, `reset_mutations`, `serialize`,
//! `cancel_handle`) is still unimplemented. Handle lifecycle (API-REQ-24:
//! the FFI slot registry, generations, busy/poisoned/closed states) is out
//! of scope here too — this `Engine` is a bare Rust value with no interior
//! mutability; the spec's own text scopes the registry to "handle
//! validation" at the FFI boundary, not to this crate. Cancellation
//! (API-REQ-24's epoch model) is likewise absent: `render_png` runs to
//! completion with no poll points, so the 50 ms poll bound the spec
//! states is not met by this slice and no `E_CANCELLED` can be returned
//! from anywhere in this module.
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

use crate::error::{map_package_error, map_render_slide_error, XnCode, XnError};
use crate::render::{render_slide_png_with_theme, slide_part_names};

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
    /// The `blobs[0]` bytes, retained verbatim.
    ///
    /// **Why a copy rather than a borrow or a re-derivation.**
    /// [`Engine::render_png`] hands raw `.pptx` bytes to
    /// [`render_slide_png_with_theme`], whose whole pipeline
    /// (`Package::open` -> lift -> layout -> raster) starts from bytes;
    /// [`Package`] itself keeps inflated *parts*, not the original
    /// container, so the bytes cannot be recovered from `package`, and
    /// [`Blob`]'s borrow cannot outlive the [`Engine::open`] call that
    /// received it. SPEC-07's own WASM section already names this exact
    /// cost and accepts it — "the retained-blob copy that makes replay
    /// possible is the one deliberate duplicate of the document in worker
    /// memory, counted in the budget notes" — so retaining it here is the
    /// spec's own architecture, not an accident. The copy is made only
    /// after `Package::open` succeeds, so a doomed open (garbage bytes, a
    /// CFB envelope, a blown container ceiling) never pays for it.
    ///
    /// This is also what makes API-REQ-26's "per-slide results are
    /// byte-identical regardless of call order or interleaving" cheap to
    /// honor: every `render_png` call re-derives everything from the same
    /// immutable bytes, so there is no cross-call cached state that could
    /// make call *n* differ from call *1*. It is equally the reason this
    /// slice does *not* satisfy API-REQ-1's "layout cached per slide"
    /// performance clause — nothing is cached at all yet, and each call
    /// re-opens the package from scratch.
    document: Vec<u8>,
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
        // Retained only after the open succeeds — see the `document`
        // field's own doc comment for why the copy exists at all.
        let document = blobs[0].bytes.to_vec();
        Ok(Engine { package, document })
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
    /// **One list, two callers, on purpose.** [`Engine::slide_count`]
    /// reports this list's length and [`Engine::render_png`] indexes into
    /// it, so the count a caller reads and the index space it may then
    /// address are the same list by construction — they cannot disagree
    /// about which fallback fired, or about how many slides exist, even
    /// for a deck where `slide_order` resolves a different set than the
    /// content-type scan would.
    fn ordered_slide_part_names(&self) -> Vec<String> {
        let xml_limits = XmlLimits::default();
        crate::presentation::slide_order(&self.package, &xml_limits)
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
    #[must_use]
    pub fn slide_size_emu(&self) -> (i64, i64) {
        let xml_limits = XmlLimits::default();
        crate::presentation::slide_size_emu(&self.package, &xml_limits).unwrap_or((
            crate::presentation::DEFAULT_SLIDE_W_EMU,
            crate::presentation::DEFAULT_SLIDE_H_EMU,
        ))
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
    fn model_view_meta(&self) -> String {
        let (cx, cy) = self.slide_size_emu();
        let slide_count = self.slide_count();
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"meta\",\"slide_count\":{slide_count},\
             \"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}}}}"
        )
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
        render_slide_png_with_theme(&self.document, part_name, opts.scale_fx)
            .map_err(|e| map_render_slide_error("render_png", &e))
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
}
