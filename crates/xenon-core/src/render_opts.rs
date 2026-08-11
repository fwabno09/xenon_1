//! SPEC-07 §"Interfaces (summary; full contracts App. L)": the
//! `opts_json` grammar for [`crate::engine::Engine::render_png`].
//!
//! **What this slice actually reads**: exactly one option, `"scale"` —
//! App K B.52's render-scale knob `k`, the same one `xenon render
//! --scale` already threads through
//! [`crate::render::render_slide_by_index`] into
//! [`crate::render::render_slide_png_with_theme`]. Every other field a
//! caller sends is *ignored*, not rejected, per API-REQ-28's own
//! forward-compatibility rule ("Unknown JSON option fields are ignored").
//! `"format"` deliberately is not among the fields read: `render_png` is
//! the PNG entry point by name and by the frozen C ABI's own
//! `xn_render_png` symbol, so the format convention it honors is fixed —
//! the same [`crate::render::RenderFormat::Png`] branch `xenon render
//! --format png` selects, i.e. `render_slide_png_with_theme` and App K
//! B.10's pinned encoder settings. `thumbnail_png`'s own options (the
//! parity note's "C reaches thumbnail through `render_png` options") are
//! a different, still-unimplemented method's contract and are not
//! smuggled in here.
//!
//! **Two accepted spellings of `"scale"`, both from the spec's own
//! text.** SPEC-07's Rust sketch writes it as a JSON *number*
//! (`eng.render_png(3, r#"{"scale":1.0}"#)`); the same spec's WASM
//! worker-protocol schema writes it as a JSON *string*
//! (`"options":"{\"scale\":\"1.0\"}"`). Rather than pick one and make
//! the other spelling a silent `E_INVALID_ARG` — with two normative
//! examples in one chapter, either choice would break a spec example —
//! this parser accepts both and feeds the token's **literal source text**
//! to [`xenon_layout::math::parse_scale_fx`], the one grammar
//! (`[0-9]+` or `[0-9]+.[0-9]+`, value in `(0, 16.0]`) the CLI already
//! validates against. No `f64` ever materializes (ARCH-REQ-18's no-float
//! rule): a JSON number's own source text *is* a decimal string, so
//! `1.0` and `"1.0"` reach `parse_scale_fx` as the identical four bytes
//! and therefore produce the identical Q16.16 value — the equivalence is
//! structural, not two parallel code paths that could drift. A JSON
//! number spelled with an exponent (`1e0`) or a sign (`-1`) scans as a
//! number but fails `parse_scale_fx`'s grammar and is reported as an
//! invalid scale, which is the honest answer: this engine's render scale
//! has never accepted those spellings from the CLI either.
//!
//! **Why the envelope walk below is not
//! [`crate::model_view::extract_top_level_kind`] called with a different
//! key.** That function hardcodes "the value must be a JSON string" at
//! the point it recognizes its key, which is precisely the rule this
//! module must *not* apply (a number is legal here). Generalizing it to
//! hand back a value *span* instead would change its behavior in one
//! untested corner — `{"kind":5,"kind":"meta"}` errors today and would
//! start succeeding — so this module reuses that module's four scanning
//! primitives ([`skip_ws`], [`parse_string`], [`skip_number`],
//! [`skip_value`]) and spends ~30 lines walking the top-level object
//! itself. The primitives, which are where JSON parsing bugs actually
//! live, are shared; only the per-key value rule differs, which is the
//! part that genuinely differs.

use crate::error::{XnCode, XnError};
use crate::model_view::{parse_string, skip_number, skip_value, skip_ws};

/// Every caller-supplied render knob this slice understands, already
/// validated and converted into the exact types the render entry point
/// takes. Constructed only by [`parse_render_opts`], so an
/// out-of-grammar scale can never reach
/// [`crate::render::render_slide_png_with_theme`] as a silently clamped
/// or defaulted value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RenderOpts {
    /// App K B.52's render scale `k` in Q16.16 fixed point, defaulting to
    /// [`xenon_layout::math::SCALE_FX_ONE`] ("no scaling") when the
    /// caller's options object names no `"scale"` at all — the same
    /// `None` => `SCALE_FX_ONE` default
    /// [`crate::render::render_slide_by_index`]'s own `scale:
    /// Option<&str>` parameter already documents.
    pub(crate) scale_fx: i64,
}

/// API-REQ-28's "every argument validated pre-dispatch (`E_INVALID_ARG`)"
/// rule, applied to `opts_json`. `stage` is the calling method's name
/// (API-REQ-27's `stage` field, e.g. `"render_png"`) rather than a
/// constant, so a future `thumbnail_png` reusing this parser reports its
/// own stage instead of lying about which operation failed.
fn invalid_opts(stage: &str, reason: &str) -> XnError {
    XnError::new(
        XnCode::InvalidArg,
        stage,
        format!("malformed render opts_json: {reason}"),
    )
}

/// The literal source text of the top-level `"scale"` field's value
/// (quotes stripped and escapes resolved when it is a JSON string; the
/// number token verbatim when it is a JSON number), or `Ok(None)` when
/// the object parses but names no `"scale"` key.
///
/// **Duplicate `"scale"` keys: last one wins**, and the loop below keeps
/// assigning on every match rather than short-circuiting on the first —
/// the identical rule, for the identical reason, that
/// [`crate::model_view::extract_top_level_kind`]'s own doc comment
/// records (this project's standing test-coverage rule names
/// "overwriting an already-populated value" as a real, previously-missed
/// bug class, so the behavior is chosen deliberately and pinned by a
/// test rather than left to whichever branch happened to be written).
///
/// Strict about the envelope itself, exactly like the `model_view` query
/// parser: the top level must be a JSON object, and trailing content
/// after its closing `}` is an error rather than silently ignored
/// input — "unknown *fields* are ignored" (API-REQ-28) is not "unknown
/// *syntax* is ignored".
fn extract_top_level_scale_token(opts_json: &str) -> Result<Option<String>, String> {
    let chars: Vec<char> = opts_json.chars().collect();
    let mut i = skip_ws(&chars, 0);
    if chars.get(i) != Some(&'{') {
        return Err("opts_json must be a JSON object".to_string());
    }
    i = skip_ws(&chars, i + 1);
    let mut scale: Option<String> = None;
    if chars.get(i) != Some(&'}') {
        loop {
            i = skip_ws(&chars, i);
            let (key, next) = parse_string(&chars, i)?;
            i = skip_ws(&chars, next);
            if chars.get(i) != Some(&':') {
                return Err("expected ':' after an object key".to_string());
            }
            i = skip_ws(&chars, i + 1);
            if key == "scale" {
                let (token, next) = read_scale_token(&chars, i)?;
                scale = Some(token); // last-wins: see doc comment above.
                i = next;
            } else {
                i = skip_value(&chars, i)?;
            }
            i = skip_ws(&chars, i);
            match chars.get(i) {
                Some(',') => {
                    i += 1;
                }
                Some('}') => {
                    i += 1;
                    break;
                }
                _ => return Err("expected ',' or '}' in the opts object".to_string()),
            }
        }
    } else {
        i += 1;
    }
    let end = skip_ws(&chars, i);
    if end != chars.len() {
        return Err("trailing content after the top-level opts object".to_string());
    }
    Ok(scale)
}

/// One `"scale"` value: a JSON string (unescaped to its text) or a JSON
/// number (its source characters verbatim). Returns the token text and
/// the index just past it. Any other JSON type (`true`, `null`, an
/// object, an array) is rejected here rather than skipped — a caller who
/// wrote `{"scale":null}` meant something, and silently rendering at 1.0
/// would hide the mistake.
fn read_scale_token(chars: &[char], i: usize) -> Result<(String, usize), String> {
    match chars.get(i) {
        Some('"') => parse_string(chars, i),
        // '-' is scanned as part of the number so that `{"scale":-1}`
        // reports "not a valid scale" (which it is not: `parse_scale_fx`'s
        // grammar has no sign) rather than the misleading "scale must be a
        // JSON string or number".
        Some(c) if *c == '-' || c.is_ascii_digit() => {
            let end = skip_number(chars, i)?;
            let token: String = chars
                .get(i..end)
                .ok_or_else(|| "truncated number token".to_string())?
                .iter()
                .collect();
            Ok((token, end))
        }
        Some(other) => Err(format!(
            "\"scale\" must be a JSON string or number, found {other:?}"
        )),
        None => Err("unexpected end of input after \"scale\"".to_string()),
    }
}

/// Parse `opts_json` into the knobs [`crate::engine::Engine::render_png`]
/// actually passes downstream, or the `E_INVALID_ARG` the frozen catalog
/// (API-REQ-25) reserves for a caller-input-shaped failure — the exact
/// code [`xenon_layout::math::parse_scale_fx`]'s own doc comment already
/// names as the API-layer boundary for an out-of-grammar or out-of-range
/// scale ("the `E_INVALID_ARG` boundary at the API layer; this function
/// only classifies, callers decide the error"). This module is that
/// caller.
pub(crate) fn parse_render_opts(stage: &str, opts_json: &str) -> Result<RenderOpts, XnError> {
    let token =
        extract_top_level_scale_token(opts_json).map_err(|reason| invalid_opts(stage, &reason))?;
    let scale_fx = match token {
        Some(token) => xenon_layout::math::parse_scale_fx(&token).ok_or_else(|| {
            invalid_opts(
                stage,
                &format!(
                    "invalid \"scale\" {token:?}: must be a decimal string in (0, 16.0] \
                     (no sign, no exponent)"
                ),
            )
        })?,
        None => xenon_layout::math::SCALE_FX_ONE,
    };
    Ok(RenderOpts { scale_fx })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_layout::math::SCALE_FX_ONE;

    #[test]
    fn empty_options_object_defaults_to_scale_one() {
        let opts = parse_render_opts("render_png", "{}").unwrap();
        assert_eq!(opts.scale_fx, SCALE_FX_ONE);
    }

    /// Both spellings SPEC-07's own chapter uses — the Rust sketch's JSON
    /// number and the WASM worker protocol's JSON string — must produce
    /// the *same* Q16.16 value, and specifically App K B.52's own worked
    /// example (`"1.5"` -> `98304`), not merely "some non-default value".
    #[test]
    fn string_and_number_spellings_of_scale_agree_on_the_b52_worked_example() {
        let from_string = parse_render_opts("render_png", r#"{"scale":"1.5"}"#).unwrap();
        let from_number = parse_render_opts("render_png", r#"{"scale":1.5}"#).unwrap();
        assert_eq!(from_string.scale_fx, 98_304);
        assert_eq!(from_number.scale_fx, from_string.scale_fx);
    }

    /// An integer-spelled number and its string twin, again equal — and
    /// distinct from the 1.5 case above, so this is not a constant.
    #[test]
    fn integer_scale_spellings_agree_and_differ_from_other_scales() {
        let two_num = parse_render_opts("render_png", r#"{"scale":2}"#).unwrap();
        let two_str = parse_render_opts("render_png", r#"{"scale":"2"}"#).unwrap();
        assert_eq!(two_num.scale_fx, 2 * SCALE_FX_ONE);
        assert_eq!(two_str.scale_fx, two_num.scale_fx);
        assert_ne!(
            two_num.scale_fx,
            parse_render_opts("render_png", r#"{"scale":1.5}"#)
                .unwrap()
                .scale_fx
        );
    }

    /// API-REQ-28's forward-compatibility rule: unknown fields of every
    /// JSON type, before and after `"scale"`, are ignored without
    /// disturbing the value actually read.
    #[test]
    fn unknown_option_fields_are_ignored_around_scale() {
        let json = r#"{"future":{"a":[1,2,{"b":null}]},"scale":"1.5","flag":true,"note":"has } and \" inside"}"#;
        assert_eq!(
            parse_render_opts("render_png", json).unwrap().scale_fx,
            98_304
        );
    }

    /// The OVERWRITE bug class, in both key orders so the result is a
    /// genuine last-wins rule rather than a first-vs-second-position
    /// coincidence.
    #[test]
    fn duplicate_scale_keys_resolve_to_the_last_one() {
        assert_eq!(
            parse_render_opts("render_png", r#"{"scale":"1.0","scale":"2.0"}"#)
                .unwrap()
                .scale_fx,
            2 * SCALE_FX_ONE
        );
        assert_eq!(
            parse_render_opts("render_png", r#"{"scale":"2.0","scale":"1.0"}"#)
                .unwrap()
                .scale_fx,
            SCALE_FX_ONE
        );
    }

    /// Last-wins must hold across the two *spellings* too, not just
    /// within one: a later number must override an earlier string.
    #[test]
    fn a_later_number_scale_overrides_an_earlier_string_scale() {
        assert_eq!(
            parse_render_opts("render_png", r#"{"scale":"4.0","scale":2}"#)
                .unwrap()
                .scale_fx,
            2 * SCALE_FX_ONE
        );
    }

    #[test]
    fn out_of_grammar_scales_are_e_invalid_arg() {
        for json in [
            r#"{"scale":"0"}"#,
            r#"{"scale":0}"#,
            r#"{"scale":"16.5"}"#,
            r#"{"scale":-1}"#,
            r#"{"scale":"1e0"}"#,
            r#"{"scale":" 1.0"}"#,
            r#"{"scale":"abc"}"#,
        ] {
            let err = parse_render_opts("render_png", json)
                .unwrap_err_or_panic(&format!("{json} must be rejected"));
            assert_eq!(err.code(), 1, "{json}");
            assert_eq!(err.name(), "E_INVALID_ARG", "{json}");
            assert_eq!(err.stage(), "render_png", "{json}");
        }
    }

    #[test]
    fn non_string_non_number_scale_values_are_e_invalid_arg() {
        for json in [
            r#"{"scale":null}"#,
            r#"{"scale":true}"#,
            r#"{"scale":[1]}"#,
            r#"{"scale":{"k":1}}"#,
        ] {
            let err = parse_render_opts("render_png", json)
                .unwrap_err_or_panic(&format!("{json} must be rejected"));
            assert_eq!(err.code(), 1, "{json}");
        }
    }

    /// The envelope itself is strict: a non-object top level, an
    /// unterminated object, and trailing content after the object are all
    /// `E_INVALID_ARG`, never a silent fall back to defaults. The empty
    /// string is included deliberately — `Engine::open` ignores its own
    /// `opts_json` entirely today, so "" happens to be accepted there;
    /// this method parses its options for real, and a caller who sent no
    /// JSON at all gets told so rather than silently rendering at 1.0.
    #[test]
    fn malformed_envelopes_are_e_invalid_arg_not_a_silent_default() {
        for json in [
            "",
            "null",
            "1.0",
            r#""{}""#,
            "{",
            r#"{"scale":"1.0""#,
            r#"{} garbage"#,
            r#"{}{}"#,
            r#"{"scale":"1.0",}"#,
        ] {
            let err = parse_render_opts("render_png", json)
                .unwrap_err_or_panic(&format!("{json:?} must be rejected"));
            assert_eq!(err.code(), 1, "{json:?}");
            assert_eq!(err.name(), "E_INVALID_ARG", "{json:?}");
        }
    }

    /// `stage` is the caller's, not a hardcoded literal — API-REQ-27's
    /// `stage` field must name the operation that actually failed.
    #[test]
    fn the_reported_stage_is_the_callers_not_a_constant() {
        let err =
            parse_render_opts("thumbnail_png", r#"{"scale":"99"}"#).unwrap_err_or_panic("bad");
        assert_eq!(err.stage(), "thumbnail_png");
        assert!(err.record().contains(r#""stage":"thumbnail_png""#));
    }

    /// Tiny local helper so the loops above can report *which* input
    /// failed to fail; `Result::expect` would need `RenderOpts: Debug`
    /// and would not carry the offending JSON into the panic message.
    trait UnwrapErrOrPanic {
        fn unwrap_err_or_panic(self, msg: &str) -> XnError;
    }
    impl UnwrapErrOrPanic for Result<RenderOpts, XnError> {
        fn unwrap_err_or_panic(self, msg: &str) -> XnError {
            match self {
                Ok(v) => panic!("expected an error ({msg}), got {v:?}"),
                Err(e) => e,
            }
        }
    }
}
