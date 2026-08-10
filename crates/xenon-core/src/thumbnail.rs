//! SPEC-07 App. L C.2's `thumbnail_png(slide, opts_json)` operation, minus
//! the `Engine` plumbing itself: the `opts_json` option grammar and the
//! render-scale derivation behind [`crate::engine::Engine::thumbnail_png`].
//!
//! **The normative rule this module implements** is SPEC-05's RN-REQ-8 as
//! amended in v1.7, quoted in full because every design choice below falls
//! out of it: "thumbnails render *at target size directly* — scale chosen
//! so the longest edge equals `max_edge_px` (default 256), no upscaling,
//! *never* post-downsampled (closes the downscale-filter open item; App. L
//! `thumbnail_png`); `max_edge` <= 0 is `E_INVALID_ARG`". SPEC-05's own
//! edge-case table restates the no-upscaling half as its own row:
//! "Thumbnail `max_edge` larger than native size -> no upscaling: render at
//! native scale".
//!
//! **"Render at target size directly" is why there is no image-resampling
//! code anywhere in this module or its caller.** A thumbnail here is one
//! ordinary render through [`crate::render::render_slide_png_with_theme`]
//! — the exact function `xenon render` and `examples/render_slide.rs` call
//! — with a smaller `scale_fx`. [`thumbnail_scale_fx`] does nothing but
//! *choose that number*; every pixel decision after that is the existing,
//! already-proven scale path (`xenon_layout::math::emu_to_px_scaled`,
//! reached through `xenon_raster::render`'s own `px_dimension` for the
//! canvas size and through every coordinate/`ppem` conversion inside the
//! scene). Deriving a scale is deliberately *not* a second scaling path:
//! the one arithmetic step this module owns is computing `k`, and it does
//! that through `xenon_layout::math::round_emu` — ARCH-REQ-18's single
//! rounding site — rather than any division of its own.
//!
//! **Not implemented here** (honest scope, not an oversight): the `scale`
//! option `render_png`'s own `opts_json` carries (SPEC-07 §"Worked
//! examples": `eng.render_png(3, r#"{"scale":1.0}"#)`) has no meaning for
//! `thumbnail_png`, whose scale is *derived* from `max_edge`, so this
//! module's grammar knows exactly one option key. Every other key a caller
//! sends is ignored, per API-REQ-28's "Unknown JSON option fields are
//! ignored" forward-compatibility rule — the same rule
//! [`crate::model_view`]'s query envelope already follows.

use xenon_layout::math::{emu_to_px_scaled, round_emu, EMU_PER_PX_AT_SCALE_1, SCALE_FX_ONE};

use crate::error::{XnCode, XnError};
use crate::model_view::{parse_string, skip_value, skip_ws};

/// RN-REQ-8's own default: "scale chosen so the longest edge equals
/// `max_edge_px` (default 256)". SPEC-11's `xenon thumbnails <file>
/// --px <n>` row independently records the same default (256), so this
/// constant is the one place both surfaces would read it from once a CLI
/// subcommand exists (none does yet — `crates/xenon-cli/src/main.rs` has
/// no `thumbnails` subcommand this run).
pub(crate) const DEFAULT_MAX_EDGE_PX: i64 = 256;

/// The option-key name RN-REQ-8/SPEC-12 both spell `max_edge`
/// (spec12.tex's HTTP surface calls its query parameter
/// `thumbnail_max_edge`, prefixed only because it shares a query string
/// with `render_png`'s own `scale`; the engine-level option name is the
/// unprefixed one RN-REQ-8 uses).
const MAX_EDGE_KEY: &str = "max_edge";

/// `E_INVALID_ARG` for every way `opts_json` can fail this module's
/// grammar. API-REQ-28's Security line ("every argument validated
/// pre-dispatch (`E_INVALID_ARG`)") and SPEC-05's own "`max_edge` <= 0 is
/// `E_INVALID_ARG`" both name this exact code, so — unlike
/// [`crate::model_view`]'s query envelope, whose failures are `E_QUERY`
/// because a *query kind* is what is malformed — an options envelope
/// failure is an argument failure.
fn invalid_opts_error(reason: &str) -> XnError {
    XnError::new(
        XnCode::InvalidArg,
        "thumbnail_png",
        format!("invalid thumbnail_png opts_json: {reason}"),
    )
}

/// Parse a JSON *integer* literal starting at `chars[i]` and return its
/// value plus the index just past it. Deliberately narrower than RFC
/// 8259's number grammar: a pixel count with a fractional part or an
/// exponent is a caller mistake worth reporting, not something to round
/// silently (and rounding it would need a second rounding site, which
/// ARCH-REQ-18 forbids). Values outside `i64` are rejected here rather
/// than saturated, so `{"max_edge":99999999999999999999}` fails as the
/// malformed argument it is instead of quietly becoming `i64::MAX` and
/// then, via [`thumbnail_scale_fx`]'s no-upscaling rule, a full-size
/// render.
fn parse_i64_literal(chars: &[char], i: usize) -> Result<(i64, usize), String> {
    let mut j = i;
    let negative = chars.get(j) == Some(&'-');
    if negative {
        j += 1;
    }
    let digits_start = j;
    let mut digits = String::new();
    while let Some(c) = chars.get(j).filter(|c| c.is_ascii_digit()) {
        digits.push(*c);
        j += 1;
    }
    if j == digits_start {
        return Err(format!("{MAX_EDGE_KEY} must be a JSON integer"));
    }
    if matches!(chars.get(j), Some('.' | 'e' | 'E')) {
        return Err(format!(
            "{MAX_EDGE_KEY} must be a JSON integer (no fraction or exponent)"
        ));
    }
    let magnitude: i64 = digits
        .parse()
        .map_err(|_| format!("{MAX_EDGE_KEY} is outside the representable integer range"))?;
    let value = if negative {
        magnitude
            .checked_neg()
            .ok_or_else(|| format!("{MAX_EDGE_KEY} is outside the representable integer range"))?
    } else {
        magnitude
    };
    Ok((value, j))
}

/// Read `opts_json`'s `"max_edge"` field, defaulting to
/// [`DEFAULT_MAX_EDGE_PX`] when the envelope is a well-formed object that
/// simply does not carry one.
///
/// Grammar, and why each half is strict:
///
/// * `opts_json` must be a JSON **object**. A bare `256`, a string, or
///   trailing content after the closing brace is rejected rather than
///   guessed at — the same posture [`crate::model_view::
///   extract_top_level_kind`] already takes for `query_json`, and the same
///   reason: silently accepting a shape the published options schema does
///   not name would make a future strict parser a breaking change.
/// * **Duplicate `"max_edge"` keys: last one wins.** The loop below keeps
///   assigning on every match instead of short-circuiting on the first —
///   deliberately, for exactly the reason
///   [`crate::model_view::extract_top_level_kind`]'s own doc comment
///   records for `"kind"`: an `is_none()` guard would silently prefer the
///   *first* key, and "last write wins" is what every mainstream JSON
///   decoder a caller has already used converges on. Pinned by this
///   module's own tests *and* end-to-end through the real `Engine` entry
///   point in `crates/xenon-core/tests/thumbnail_e2e.rs`, in both key
///   orders, so the rule cannot be a positional coincidence.
/// * Unknown keys are skipped whole (API-REQ-28's forward-compatibility
///   rule) via [`crate::model_view::skip_value`] — a real structural skip
///   that walks nested objects/arrays and is not fooled by a `}` inside a
///   string value.
///
/// # Errors
/// `E_INVALID_ARG` when `opts_json` is not a JSON object, when
/// `"max_edge"` is present but is not an integer literal, or when its
/// value is `<= 0` (SPEC-05 RN-REQ-8's own explicit clause).
pub(crate) fn parse_max_edge_px(opts_json: &str) -> Result<i64, XnError> {
    let chars: Vec<char> = opts_json.chars().collect();
    let mut i = skip_ws(&chars, 0);
    if chars.get(i) != Some(&'{') {
        return Err(invalid_opts_error("opts_json must be a JSON object"));
    }
    i = skip_ws(&chars, i + 1);
    let mut max_edge: Option<i64> = None;
    if chars.get(i) == Some(&'}') {
        i += 1;
    } else {
        loop {
            i = skip_ws(&chars, i);
            let (key, next) = parse_string(&chars, i).map_err(|e| invalid_opts_error(&e))?;
            i = skip_ws(&chars, next);
            if chars.get(i) != Some(&':') {
                return Err(invalid_opts_error("expected ':' after an object key"));
            }
            i = skip_ws(&chars, i + 1);
            if key == MAX_EDGE_KEY {
                let (value, next) =
                    parse_i64_literal(&chars, i).map_err(|e| invalid_opts_error(&e))?;
                max_edge = Some(value); // last-wins: see doc comment above.
                i = next;
            } else {
                i = skip_value(&chars, i).map_err(|e| invalid_opts_error(&e))?;
            }
            i = skip_ws(&chars, i);
            match chars.get(i) {
                Some(',') => i += 1,
                Some('}') => {
                    i += 1;
                    break;
                }
                _ => {
                    return Err(invalid_opts_error(
                        "expected ',' or '}' in the options object",
                    ))
                }
            }
        }
    }
    if skip_ws(&chars, i) != chars.len() {
        return Err(invalid_opts_error(
            "trailing content after the top-level options object",
        ));
    }
    let max_edge = max_edge.unwrap_or(DEFAULT_MAX_EDGE_PX);
    if max_edge <= 0 {
        return Err(invalid_opts_error(&format!(
            "{MAX_EDGE_KEY} must be > 0 (got {max_edge})"
        )));
    }
    Ok(max_edge)
}

/// RN-REQ-8's scale choice, as the Q16.16 `scale_fx`
/// [`crate::render::render_slide_png_with_theme`] already takes: the `k`
/// for which this slide's **longest** edge rasterizes to `max_edge_px`
/// device pixels, clamped so a thumbnail never upscales.
///
/// Derivation, in one exact-rational step through ARCH-REQ-18's single
/// rounding site. The engine's pixel mapping is
/// `px = round_emu(emu * k, 9525 * 65536)`
/// (`xenon_layout::math::emu_to_px_scaled`, the function
/// `xenon_raster::render`'s own `px_dimension` calls to size the canvas).
/// Solving `px == max_edge_px` for `k` on the longest edge gives
/// `k = round_emu(max_edge_px * 9525 * 65536, longest_edge_emu)` — the
/// nearest representable Q16.16 scale, since `k` is an integer and the
/// exact solution generally is not. The residual that rounding leaves is
/// bounded by `longest_edge_emu / (2 * 9525 * 65536)` pixels, i.e. under
/// half a pixel for any slide whose longest edge is under 65536 px —
/// three sequential ceilings below SPEC-14's own 16384 px/edge "render
/// pixels" cap, so within everything this engine will actually rasterize
/// the longest edge comes out *exactly* `max_edge_px` (pinned on real
/// decks, at four different `max_edge` values, by
/// `crates/xenon-core/tests/thumbnail_e2e.rs`).
///
/// Two clamps, both required rather than defensive decoration:
///
/// * **No upscaling** (RN-REQ-8, and SPEC-05's edge-case table row
///   "Thumbnail `max_edge` larger than native size -> no upscaling: render
///   at native scale"): when `max_edge_px` already reaches or exceeds the
///   native scale-1.0 pixel length of the longest edge, the answer is
///   exactly [`SCALE_FX_ONE`] — not "approximately 1.0". Returning the
///   constant rather than a computed near-1.0 value is what makes a
///   `max_edge`-above-native thumbnail *byte-identical* to the ordinary
///   full render, which `thumbnail_e2e.rs` asserts directly.
/// * **Positive scale floor**: `k` is floored at 1 (Q16.16's smallest
///   positive value). A rounded-to-zero `k` is only reachable for a slide
///   whose longest edge exceeds roughly 1.25e9 EMU (about 131072 px at
///   scale 1.0) — already far past SPEC-14's pixel cap, which the render
///   call itself then rejects with `E_RESOURCE`. The floor exists so that
///   path fails at the *named* ceiling rather than at
///   `RasterError::InvalidDimensions`, whose own doc comment scopes it to
///   "the degenerate-input floor", not to ceiling probing.
///
/// A non-positive `slide_*_emu` (a `p:sldSz` of `cx="0"`, or the absence
/// of one on a package whose caller supplied no fallback) yields
/// [`SCALE_FX_ONE`]: there is no "longest edge" to fit, and the render
/// call behind this one already has a documented answer for a zero-pixel
/// canvas (`RasterError::InvalidDimensions`). Inventing a scale here would
/// only turn that honest failure into a different one.
pub(crate) fn thumbnail_scale_fx(slide_w_emu: i64, slide_h_emu: i64, max_edge_px: i64) -> i64 {
    let longest_emu = slide_w_emu.max(slide_h_emu);
    if longest_emu <= 0 {
        return SCALE_FX_ONE;
    }
    let native_longest_px = emu_to_px_scaled(longest_emu, SCALE_FX_ONE);
    if max_edge_px >= native_longest_px {
        return SCALE_FX_ONE;
    }
    let k = round_emu(
        i128::from(max_edge_px) * i128::from(EMU_PER_PX_AT_SCALE_1) * i128::from(SCALE_FX_ONE),
        i128::from(longest_emu),
    );
    k.max(1)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// App K's own 16:9 default deck size, the one every fixture in
    /// `corpus/00_smoke/` declares.
    const W: i64 = 12_192_000;
    const H: i64 = 6_858_000;

    #[test]
    fn absent_max_edge_falls_back_to_the_rn_req_8_default() {
        assert_eq!(parse_max_edge_px("{}").unwrap(), 256);
        assert_eq!(parse_max_edge_px(r#"{"other":1}"#).unwrap(), 256);
        assert_eq!(DEFAULT_MAX_EDGE_PX, 256);
    }

    #[test]
    fn reads_an_explicit_max_edge() {
        assert_eq!(parse_max_edge_px(r#"{"max_edge":64}"#).unwrap(), 64);
        assert_eq!(parse_max_edge_px("{ \"max_edge\" : 1024 }").unwrap(), 1024);
    }

    /// The OVERWRITE bug class this project's standing rule names: two
    /// `"max_edge"` keys in one object resolve to the *last*, in both
    /// orders (so the rule is genuinely last-wins, not a
    /// first-vs-second-position coincidence).
    #[test]
    fn duplicate_max_edge_keys_resolve_to_the_last_one() {
        assert_eq!(
            parse_max_edge_px(r#"{"max_edge":512,"max_edge":64}"#).unwrap(),
            64
        );
        assert_eq!(
            parse_max_edge_px(r#"{"max_edge":64,"max_edge":512}"#).unwrap(),
            512
        );
    }

    /// API-REQ-28's forward-compatibility rule, with the structural traps
    /// a naive brace-counting skip would fall into: a `}` and an escaped
    /// quote inside a string value, and a nested container.
    #[test]
    fn unknown_option_keys_of_every_json_type_are_ignored() {
        let json = r#"{"note":"a } brace and a \" quote","nested":{"a":[1,2,{"b":null}]},"max_edge":32,"flag":true}"#;
        assert_eq!(parse_max_edge_px(json).unwrap(), 32);
    }

    #[test]
    fn non_positive_max_edge_is_invalid_arg() {
        for json in [r#"{"max_edge":0}"#, r#"{"max_edge":-1}"#] {
            let err = parse_max_edge_px(json).unwrap_err();
            assert_eq!(err.code(), 1, "{json}");
            assert_eq!(err.name(), "E_INVALID_ARG", "{json}");
        }
    }

    #[test]
    fn non_integer_max_edge_values_are_invalid_arg() {
        for json in [
            r#"{"max_edge":256.5}"#,
            r#"{"max_edge":2e8}"#,
            r#"{"max_edge":"256"}"#,
            r#"{"max_edge":null}"#,
            r#"{"max_edge":true}"#,
            r#"{"max_edge":99999999999999999999}"#,
        ] {
            let err = parse_max_edge_px(json).unwrap_err();
            assert_eq!(err.code(), 1, "{json}");
            assert_eq!(err.name(), "E_INVALID_ARG", "{json}");
        }
    }

    #[test]
    fn a_non_object_envelope_is_invalid_arg() {
        for json in ["", "256", r#""max_edge""#, "null", "{} trailing"] {
            let err = parse_max_edge_px(json).unwrap_err();
            assert_eq!(err.code(), 1, "{json:?}");
            assert_eq!(err.name(), "E_INVALID_ARG", "{json:?}");
        }
    }

    /// The core derivation, checked the only way that means anything:
    /// feed the derived `k` back through the *same* function the raster
    /// backend sizes its canvas with, and require the longest edge to
    /// land exactly on the requested `max_edge`.
    #[test]
    fn derived_scale_puts_the_longest_edge_exactly_on_max_edge() {
        for max_edge in [1i64, 16, 64, 100, 256, 333, 512, 1279] {
            let k = thumbnail_scale_fx(W, H, max_edge);
            assert_eq!(
                emu_to_px_scaled(W, k),
                max_edge,
                "max_edge={max_edge} produced scale_fx={k}"
            );
        }
    }

    /// Same property with the *tall* orientation, so "longest edge" is
    /// genuinely the max of the two and not a hardcoded width.
    #[test]
    fn longest_edge_is_the_taller_one_for_a_portrait_deck() {
        for max_edge in [8i64, 64, 256, 700] {
            let k = thumbnail_scale_fx(H, W, max_edge);
            assert_eq!(
                emu_to_px_scaled(W, k),
                max_edge,
                "portrait max_edge={max_edge} produced scale_fx={k}"
            );
            assert!(emu_to_px_scaled(H, k) <= max_edge);
        }
    }

    /// RN-REQ-8's no-upscaling clause, at and above the native size: the
    /// answer is the identity scale constant itself, not merely something
    /// close to it.
    #[test]
    fn never_upscales_at_or_above_native_size() {
        let native_px = emu_to_px_scaled(W, SCALE_FX_ONE);
        assert_eq!(native_px, 1280);
        for max_edge in [1280i64, 1281, 5000, 1 << 40, i64::MAX] {
            assert_eq!(
                thumbnail_scale_fx(W, H, max_edge),
                SCALE_FX_ONE,
                "max_edge={max_edge} must not upscale"
            );
        }
        // One pixel below native still downscales (so the boundary above
        // is a real boundary, not a blanket identity return).
        assert!(thumbnail_scale_fx(W, H, 1279) < SCALE_FX_ONE);
    }

    #[test]
    fn a_degenerate_slide_size_yields_the_identity_scale() {
        assert_eq!(thumbnail_scale_fx(0, 0, 256), SCALE_FX_ONE);
        assert_eq!(thumbnail_scale_fx(-1, -1, 256), SCALE_FX_ONE);
    }

    /// The positive floor: an absurd longest edge (past SPEC-14's pixel
    /// cap, so the render behind this would fail at the named ceiling)
    /// still yields a strictly positive scale rather than 0.
    #[test]
    fn scale_is_floored_at_the_smallest_positive_q16_16_value() {
        let absurd_emu = 9525i64 * 1_000_000; // 1,000,000 px at scale 1.0
        assert_eq!(thumbnail_scale_fx(absurd_emu, absurd_emu, 1), 1);
    }
}
