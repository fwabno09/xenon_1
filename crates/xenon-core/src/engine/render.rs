//! Pictures: a slide as a PNG, a thumbnail, a picture's own image, and
//! where each word of a slide's text was placed.

use super::{slide_index_range_error, Engine};
use crate::error::{map_render_slide_error, XnCode, XnError};
use crate::model_view::ShapeSearchResult;
use crate::render::render_slide_png_with_theme;
use xenon_layout::math::{emu_to_px, round_emu, EMU_PER_PX_AT_SCALE_1, SCALE_FX_ONE};
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::ShapeNode;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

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

impl Engine {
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
        let (part_name, scale_fx) = self.render_target(slide, opts_json)?;
        render_slide_png_with_theme(&self.current, &part_name, scale_fx)
            .map_err(|e| map_render_slide_error("render_png", &e))
    }

    /// What [`Engine::render_png`] renders for these arguments: the
    /// slide's part and the scale, each resolved and refused exactly as
    /// that call resolves and refuses them. One function, so that a
    /// render made away from the engine ([`Engine::render_job`]) cannot
    /// come to disagree with one made by it.
    pub(super) fn render_target(
        &self,
        slide: u32,
        opts_json: &str,
    ) -> Result<(String, i64), XnError> {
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
        Ok((part_name.clone(), opts.scale_fx))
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
}
