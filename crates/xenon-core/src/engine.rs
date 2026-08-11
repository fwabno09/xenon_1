//! SPEC-07 §"Interfaces (summary; full contracts App. L)" / "Rust surface
//! listing": the first real slice of the `Engine` facade.
//!
//! [`Engine::open`], [`Engine::slide_count`], [`Engine::model_view`], and
//! (this run) [`Engine::thumbnail_png`] exist so far — `model_view` only
//! answers the `"meta"` query kind for now (API-REQ-4/5's other five named
//! kinds parse but return a documented "recognized, not yet implemented"
//! `E_QUERY`; see `crate::model_view`'s own module doc comment). Every
//! other method the spec's "Rust surface listing" section names
//! (`version_json`, `verify`, `render_png`, `compile_timeline`,
//! `apply_transaction`, `last_changeset`, `reset_mutations`, `serialize`,
//! `cancel_handle`) is still unimplemented.
//!
//! **`render_png` specifically is still absent**, and that is a deliberate
//! scope line rather than an oversight: `thumbnail_png` needs exactly one
//! caller-facing knob (`max_edge`, SPEC-05 RN-REQ-8) whose whole
//! definition is "derive the render scale for me", whereas `render_png`'s
//! `opts_json` is the full App. L C.2 render-options surface (`scale`,
//! DPI, format, background, cancellation) — a larger contract that should
//! land as its own slice with its own option grammar, not as a
//! half-specified byproduct of this one. The two will share
//! [`Engine::ordered_slide_part_names`], [`slide_index_range_error`], and
//! [`crate::error::map_render_slide_error`] when it does.
//!
//! Handle lifecycle (API-REQ-24: the FFI slot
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

use xenon_layout::math::{emu_to_px, round_emu, EMU_PER_PX_AT_SCALE_1, SCALE_FX_ONE};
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

/// SPEC-05 §"Thumbnails & output" (RN-REQ-9..12, "defaults 96 DPI /
/// 256-px thumbnails") — the longest-edge target in device pixels
/// [`Engine::thumbnail_png`] uses when `opts_json` names no `max_edge`.
const DEFAULT_THUMBNAIL_MAX_EDGE_PX: i64 = 256;

/// An opened document. Read-only so far — see the module doc comment for
/// the full list of not-yet-implemented spec methods.
#[derive(Debug)]
pub struct Engine {
    package: Package,
    /// The verbatim `blobs[0]` bytes, retained past [`Engine::open`].
    ///
    /// **Why a second copy of the document lives here.** Every render
    /// entry point `crate::render` exposes
    /// ([`render_slide_png_with_theme`] and its siblings) takes
    /// `pptx_bytes: &[u8]` and re-opens the container for itself; none of
    /// them can be handed an already-open [`Package`]. So an `Engine`
    /// method that renders has to keep the bytes it was opened from.
    /// Reshaping `crate::render`'s public signatures to borrow a
    /// `&Package` instead would be the memory-cheaper design, but
    /// `render.rs` is named by this module's own history as a file
    /// carrying unrelated concurrent work, and that refactor would touch
    /// every one of its callers (`xenon-cli`, the examples, several
    /// integration suites) — a strictly larger, riskier change than the
    /// one method this slice lands. The duplication is bounded by
    /// [`MAX_TOTAL_BLOB_BYTES`] and is precisely the tradeoff SPEC-07's
    /// own §"WASM memory rules" already names as acceptable and
    /// deliberate ("the retained-blob copy ... the one deliberate
    /// duplicate of the document in worker memory, counted in the budget
    /// notes"). Recorded as a real cost, not hidden: each
    /// `thumbnail_png` call also *re-opens* that copy, so a per-slide
    /// loop currently pays one container open per slide. Caching the
    /// resolved scene per (slide, scale bucket) is SPEC-01's own sidecar
    /// design and a separate ticket.
    document: Vec<u8>,
}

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
            document: blobs[0].bytes.to_vec(),
        })
    }

    /// This deck's slide part names in true presentation order
    /// (`crate::presentation::slide_order`, `p:sldIdLst` resolved through
    /// the rel graph) when it resolves, falling back to
    /// [`slide_part_names`]'s lexicographic stopgap when it doesn't —
    /// the exact two-step fallback `crate::render`'s own private
    /// `ordered_slide_part_names` helper already established. That
    /// helper is not `pub`, and `render.rs` carries unrelated concurrent
    /// work this run must not touch, so this method re-composes the
    /// same two public calls directly rather than either duplicating
    /// their logic or widening `render.rs`'s own surface.
    ///
    /// [`Engine::slide_count`] and [`Engine::thumbnail_png`] both go
    /// through here, so the count a caller reads and the ordering an index
    /// addresses can never come from two different derivations — a
    /// `slide_count` of 3 and a `thumbnail_png(2, …)` that reports
    /// `E_RANGE` would be an incoherent pair of answers about the same
    /// document.
    fn ordered_slide_part_names(&self) -> Vec<String> {
        let xml_limits = XmlLimits::default();
        crate::presentation::slide_order(&self.package, &xml_limits)
            .unwrap_or_else(|| slide_part_names(&self.package))
    }

    /// API-REQ-4/5's `slide_count` — the length of
    /// [`Engine::ordered_slide_part_names`].
    #[must_use]
    pub fn slide_count(&self) -> u32 {
        u32::try_from(self.ordered_slide_part_names().len()).unwrap_or(u32::MAX)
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
    /// Nothing in this slice actually mutates (no layout or scene cache
    /// exists yet — SPEC-01's per-(slide, scale-bucket) sidecar is its own
    /// ticket, and this method re-opens the retained document bytes on
    /// every call, an explicitly recorded cost on [`Engine::document`]);
    /// taking `&mut self` now means the day that cache lands it does so
    /// without an API break, exactly as [`Engine::model_view`]'s own doc
    /// comment already argued for the identical situation.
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
        let xml_limits = XmlLimits::default();
        // The same slide size, from the same source and with the same
        // App K 16:9 fallback, that the render path itself resolves
        // (`crate::render::resolve_slide_scene_with_theme`) — so the scale
        // computed here is inverting the very mapping the raster backend
        // is about to apply, never a second, possibly-disagreeing notion
        // of how big this slide is.
        let (cx, cy) = crate::presentation::slide_size_emu(&self.package, &xml_limits).unwrap_or((
            crate::presentation::DEFAULT_SLIDE_W_EMU,
            crate::presentation::DEFAULT_SLIDE_H_EMU,
        ));
        let scale_fx = thumbnail_scale_fx(cx, cy, max_edge_px);
        render_slide_png_with_theme(&self.document, part_name, scale_fx)
            .map_err(|e| map_render_slide_error("thumbnail_png", &e))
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
