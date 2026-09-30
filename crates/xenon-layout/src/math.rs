//! The single rounding site (ARCH-REQ-18 / App K B.2(3)/B.46; LR-REQ-15):
//! `round_emu` is defined exactly once, here, and every integer-EMU
//! rounding decision in the engine (text advances, group-flatten
//! composition, the EMU-to-pixel device mapping — RN-INV-2) calls through
//! it. No other function anywhere performs its own division-based
//! rounding on a geometry- or output-affecting value (ARCH-REQ-18).
//!
//! Callers pass the *unreduced* numerator/denominator (B.46: e.g. a delta
//! EMU value times an extent, over a child extent) — reduction is
//! pointless (i128 headroom is ample under the engine's ceilings) and
//! skipping it keeps every call site shaped identically for review.

/// Round `num / den` to the nearest integer, half-away-from-zero, in
/// exact rational arithmetic (App K B.46). `den` must be positive;
/// callers are internal and never construct a non-positive denominator
/// (SPEC-14's ceilings keep hostile input from reaching this function
/// with one).
///
/// **Deviation from App K B.46's literal pseudocode, recorded (flag for
/// a registry-disciplined spec fix, same posture as the other flags in
/// `docs/PROGRESS.md`):** the appendix text's negative-`num` bump is
/// `-(((den - r) * 2 > den) as i128)`. Transcribed verbatim it gives the
/// wrong answer — e.g. `round_emu(-1, 4)` (true value -0.25, nearest
/// integer 0) comes out -1. Hand-verified against every case in this
/// module's test table, the correct negative-branch bump is
/// `(r * 2 > den) as i128` (added, not subtracted, and strict `>` rather
/// than the positive branch's `>=` — the asymmetry is exactly what makes
/// an exact-half case round away from zero in *both* directions, since
/// `q` from `div_euclid` is already the more-negative floor). That is
/// what this function implements; `docs/PROGRESS.md` carries this as an
/// open spec flag.
///
/// # Panics
///
/// Panics if `q + bump` does not fit in `i64` — this is the documented
/// boundary between hostile-input safety (upstream ceilings) and an
/// internal invariant: not reachable from document bytes, and the fuzz
/// program's job is keeping that true.
#[inline]
#[must_use]
pub fn round_emu(num: i128, den: i128) -> i64 {
    debug_assert!(den > 0);
    let (q, r) = (num.div_euclid(den), num.rem_euclid(den));
    // half-away-from-zero on the true value num/den (see the deviation
    // note above for why the two branches are not simple mirror images):
    let bump: i128 = if num >= 0 {
        i128::from(r * 2 >= den)
    } else {
        i128::from(r * 2 > den)
    };
    i64::try_from(q + bump).unwrap_or_else(|_| {
        panic!("EMU overflow in round_emu({num}, {den}): ceilings should prevent this")
    })
}

/// RN-INV-2's normative pixel mapping at render scale 1.0 (reference DPI
/// 96): `px = emu / 9525` exactly, rounded half-away-from-zero via
/// [`round_emu`]. Fractional render scales (App K B.52's decimal-string
/// grammar, thumbnail derivation) are not implemented by this function —
/// raster v0 renders at scale 1.0 only; that is a separate, later ticket.
pub const EMU_PER_PX_AT_SCALE_1: i64 = 9525;

/// Convert one EMU coordinate to a device pixel at render scale 1.0
/// (RN-INV-2). Negative EMU values round through zero correctly (the
/// half-away-from-zero rule is sign-symmetric — pinned by
/// [`round_emu`]'s own tests).
#[must_use]
pub fn emu_to_px(emu: i64) -> i64 {
    round_emu(i128::from(emu), i128::from(EMU_PER_PX_AT_SCALE_1))
}

/// Q16.16 "1.0" for the render-scale `k` knob (App K B.10/B.52) — the
/// value [`emu_to_px_scaled`] callers pass for "no scaling" (this
/// module's own test suite proves the two are then byte-identical to
/// [`emu_to_px`]). Deliberately not shared with
/// [`crate::affine::FX_ONE`] (same value, different concept — this one
/// is the base of a *scale factor*, not an affine matrix's identity
/// diagonal) — `math` is this crate's dependency-free foundation
/// (`affine`/`geometry`/`color` all import from it; it imports from
/// nothing), and keeping it that way is more valuable than deduplicating
/// one constant. `pub` so downstream crates (`xenon-raster`) have a
/// canonical "identity scale" to pass without redeclaring the value.
pub const SCALE_FX_ONE: i64 = 1 << 16;

/// Parse App K B.52's render-scale grammar — a plain decimal string
/// (`[0-9]+` or `[0-9]+.[0-9]+`, no sign, no exponent, no leading/
/// trailing whitespace) — to Q16.16 fixed point, or `None` if the string
/// doesn't match that grammar *or* the parsed value falls outside
/// Appendix L's documented range `0 < scale <= 16.0` (the `E_INVALID_ARG`
/// boundary at the API layer; this function only classifies, callers
/// decide the error). No floats anywhere in the parse (ARCH-REQ-18): the
/// fractional digits are rounded to Q16.16 via [`round_emu`] itself —
/// the one rounding site — rather than any ad-hoc `f64` parse-and-round.
///
/// Worked example (App K B.52): `"1.5"` -> `98304` (1.5 * 65536 exactly).
#[must_use]
pub fn parse_scale_fx(s: &str) -> Option<i64> {
    let (int_part, frac_part) = match s.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (s, None),
    };
    if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let int_val: i128 = int_part.parse().ok()?;
    let frac_fx: i128 = match frac_part {
        None => 0,
        Some(f) if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) => return None,
        Some(f) => {
            let frac_num: i128 = f.parse().ok()?;
            let den: i128 = 10i128.checked_pow(u32::try_from(f.len()).ok()?)?;
            i128::from(round_emu(frac_num * i128::from(SCALE_FX_ONE), den))
        }
    };
    let scale_fx = int_val
        .checked_mul(i128::from(SCALE_FX_ONE))?
        .checked_add(frac_fx)?;
    let scale_fx = i64::try_from(scale_fx).ok()?;
    if scale_fx > 0 && scale_fx <= 16 * SCALE_FX_ONE {
        Some(scale_fx)
    } else {
        None
    }
}

/// Convert one EMU coordinate to a device pixel at an arbitrary render
/// scale (App K B.10/B.52's full `RN-INV-2` mapping, `k` applied
/// *before* the division, single [`round_emu`] call): `px =
/// round_emu(emu * scale_fx, 9525 * 65536)`. [`emu_to_px`] is the
/// scale-1.0 special case (kept separate, not rewritten in terms of this
/// function, to leave its already-pinned call sites and tests
/// untouched) — the two are provably equivalent at `scale_fx =
/// `[`SCALE_FX_ONE`]` since scaling both the numerator and denominator of
/// an exact rational by the same positive factor never changes
/// `round_emu`'s half-away-from-zero decision.
#[must_use]
pub fn emu_to_px_scaled(emu: i64, scale_fx: i64) -> i64 {
    round_emu(
        i128::from(emu) * i128::from(scale_fx),
        i128::from(EMU_PER_PX_AT_SCALE_1) * i128::from(SCALE_FX_ONE),
    )
}

/// Sub-pixel units per device pixel for [`emu_to_subpx_scaled`]: 256,
/// i.e. a 1/256-px quantum. A power of two on purpose — the consumer
/// divides by this constant to reach `f32`, and dividing an integer
/// below 2^24 by a power of two is *exact* in IEEE-754 binary32 (no
/// rounding, no platform-dependent result), which is what keeps
/// LR-INV-2's byte-identical determinism intact once these values reach
/// a float rasterizer. 1/256 px is also finer than any visible
/// antialiasing step (coverage is quantized to 1/255 in an 8-bit
/// channel), so the quantum itself can never be the limiting factor in
/// output fidelity.
pub const SUBPX_UNITS_PER_PX: i64 = 256;

/// Convert one EMU coordinate to a device position in 1/256-px units
/// (RN-INV-2's mapping at a finer quantum): `subpx = round_emu(emu *
/// scale_fx * 256, 9525 * 65536)`.
///
/// **Why this exists, and why it does not violate the single-rounding-
/// site rule (ARCH-REQ-18 / App K B.46).** Real PowerPoint paints a 1px
/// (hairline) stroke *antialiased across two pixel columns at the
/// stroke's true fractional position* — measured directly against a
/// PowerPoint 16.0 COM export of `Test_Examples/pptx/
/// lo_oox_table-shadow.pptx` slide 1: that table's centre divider lands
/// at exactly 640.000 device px and PowerPoint splits it 50/50 across
/// x=639 and x=640 (`(127,127,127)` in both), i.e. a 1px-wide stroke
/// centred on 640.0 covering `[639.5, 640.5]` with box-filter coverage.
/// Its left vertical edge lands at 213.333 px and PowerPoint paints
/// x=212 `(223,223,223)` / x=213 `(32,32,32)` — again a fractional
/// centreline, not a snapped one. [`emu_to_px_scaled`] rounds that
/// 213.333 to the integer 213 before any float exists, so the true
/// centreline is destroyed upstream of the rasterizer and no amount of
/// downstream work can recover it.
///
/// The alternative — making [`emu_to_px_scaled`] itself fractional —
/// was rejected: whole-pixel device extents are exactly what fills,
/// image blits, canvas sizing, glyph origins and every pinned test
/// expectation want, and changing that mapping globally would move
/// every one of them for the sake of one primitive. This function is a
/// deliberately *parallel* mapping, used by stroke geometry
/// ([`crate::scene::ResolvedShape`] corners -> `xenon_raster`'s stroke
/// quad) and by per-line text baseline *stepping*
/// (`xenon_raster::render::paint_glyph_run`'s own `ppem_step`, whose
/// doc comment records the measured accumulating-drift bug that
/// needed it -- glyph *rasterization* stays on the whole-pixel
/// mapping), leaving [`emu_to_px_scaled`] and all of its callers
/// untouched.
///
/// The rule it must not break is that no *other* function performs its
/// own division-based rounding on an output-affecting value — and it
/// does not: the single rounding decision here is made by [`round_emu`],
/// the one rounding site, in exact i128 rational arithmetic, exactly as
/// [`emu_to_px_scaled`] makes it. Only the denominator differs (a finer
/// quantum), not the arithmetic, the tie rule, or the site.
#[must_use]
pub fn emu_to_subpx_scaled(emu: i64, scale_fx: i64) -> i64 {
    round_emu(
        i128::from(emu) * i128::from(scale_fx) * i128::from(SUBPX_UNITS_PER_PX),
        i128::from(EMU_PER_PX_AT_SCALE_1) * i128::from(SCALE_FX_ONE),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// The exhaustive small-domain sign/parity table B.46 says IS the
    /// spec: every combination of sign and remainder-vs-half relation for
    /// a small denominator, checked against hand-computed expectations.
    #[test]
    fn round_emu_half_away_from_zero_small_domain() {
        let den = 4i128;
        let cases: &[(i128, i64)] = &[
            // num, expected round(num/4)
            (0, 0),
            (1, 0),   // 0.25 -> 0
            (2, 1),   // 0.5 -> 1 (half away from zero, positive)
            (3, 1),   // 0.75 -> 1
            (4, 1),   // 1.0 -> 1
            (5, 1),   // 1.25 -> 1
            (6, 2),   // 1.5 -> 2
            (-1, 0),  // -0.25 -> 0
            (-2, -1), // -0.5 -> -1 (half away from zero, negative)
            (-3, -1), // -0.75 -> -1
            (-4, -1), // -1.0 -> -1
            (-5, -1), // -1.25 -> -1
            (-6, -2), // -1.5 -> -2
        ];
        for &(num, expected) in cases {
            assert_eq!(round_emu(num, den), expected, "round_emu({num}, {den})");
        }
    }

    #[test]
    fn round_emu_exact_division_has_no_remainder_effect() {
        assert_eq!(round_emu(9525, 9525), 1);
        assert_eq!(round_emu(-9525, 9525), -1);
        assert_eq!(round_emu(0, 9525), 0);
    }

    #[test]
    fn round_emu_is_symmetric_under_negation() {
        for num in [1i128, 2, 3, 9524, 9525, 9526, 19050, 123_456_789] {
            assert_eq!(round_emu(num, 9525), -round_emu(-num, 9525));
        }
    }

    /// B.52's worked example: scale 1.5 at fx 98304, width 12192000 EMU
    /// -> 1920 px exactly (12192000*1.5/9525 = 1920, no remainder). At
    /// scale 1.0 (this function's only supported scale) the same slide
    /// width converts to 12192000/9525 = 1280 px exactly.
    #[test]
    fn emu_to_px_matches_b52_worked_constant() {
        assert_eq!(emu_to_px(12_192_000), 1280);
        assert_eq!(emu_to_px(6_858_000), 720);
    }

    #[test]
    fn parse_scale_fx_worked_examples() {
        assert_eq!(parse_scale_fx("1.5"), Some(98_304));
        assert_eq!(parse_scale_fx("1.0"), Some(65_536));
        assert_eq!(
            parse_scale_fx("1"),
            Some(65_536),
            "no fractional part is legal"
        );
        assert_eq!(parse_scale_fx("0.5"), Some(32_768));
        assert_eq!(
            parse_scale_fx("16.0"),
            Some(1_048_576),
            "upper bound is inclusive"
        );
    }

    #[test]
    fn parse_scale_fx_rejects_out_of_range() {
        assert_eq!(parse_scale_fx("16.1"), None, "above 16.0");
        assert_eq!(parse_scale_fx("0"), None, "must be strictly positive");
        assert_eq!(parse_scale_fx("0.0"), None);
        assert_eq!(parse_scale_fx("-1.0"), None, "no sign in the grammar");
    }

    #[test]
    fn parse_scale_fx_rejects_malformed_strings() {
        assert_eq!(parse_scale_fx(""), None);
        assert_eq!(parse_scale_fx("abc"), None);
        assert_eq!(parse_scale_fx("1.2.3"), None, "at most one decimal point");
        assert_eq!(
            parse_scale_fx("1."),
            None,
            "digits required after the point"
        );
        assert_eq!(
            parse_scale_fx(".5"),
            None,
            "digits required before the point"
        );
        assert_eq!(parse_scale_fx(" 1.0"), None, "no surrounding whitespace");
        assert_eq!(parse_scale_fx("1.0 "), None);
        assert_eq!(parse_scale_fx("1e1"), None, "no exponent notation");
    }

    /// App K B.52's own worked example, verbatim: scale "1.5" (fx 98304)
    /// on a 12192000x6858000 EMU slide (the 16:9 default) maps to
    /// 1920x1080 px exactly, no remainder.
    #[test]
    fn emu_to_px_scaled_matches_b52_worked_example() {
        let scale_fx = parse_scale_fx("1.5").expect("valid scale");
        assert_eq!(emu_to_px_scaled(12_192_000, scale_fx), 1920);
        assert_eq!(emu_to_px_scaled(6_858_000, scale_fx), 1080);
    }

    #[test]
    fn emu_to_px_scaled_at_scale_one_matches_emu_to_px() {
        for emu in [0, 1, -1, 4762, 4763, 12_192_000, 6_858_000, -9_999_999] {
            assert_eq!(
                emu_to_px_scaled(emu, SCALE_FX_ONE),
                emu_to_px(emu),
                "scale 1.0 must be byte-identical to the unscaled mapping, emu={emu}"
            );
        }
    }

    #[test]
    fn emu_to_px_rounds_half_away_from_zero() {
        // 9525/2 = 4762.5 EMU is exactly half a pixel; half-away-from-zero
        // rounds the *ratio* num/den, so pick an EMU value whose exact
        // pixel value has fractional part 0.5: emu = 9525 + 9525/2 =
        // 14287 or 14288 EMU/px is not exact; use round_emu directly with
        // an exact half case instead (den=2 form), which this wrapper
        // reduces to via the same function - covered by the small-domain
        // suite above. This test instead pins a real EMU/px boundary:
        // 4763 EMU is just over half a pixel (9525/2 = 4762.5).
        assert_eq!(emu_to_px(4762), 0); // 0.49998... -> 0
        assert_eq!(emu_to_px(4763), 1); // 0.50008... -> 1
        assert_eq!(emu_to_px(-4762), 0);
        assert_eq!(emu_to_px(-4763), -1);
    }

    /// The real fixture that drove [`emu_to_subpx_scaled`] into existence
    /// (`Test_Examples/pptx/lo_oox_table-shadow.pptx` slide 1, whose
    /// PowerPoint 16.0 export is this mapping's ground truth): its table
    /// origin `a:off x="2032000"`, two `a:gridCol w="4064000"` and one
    /// `a:tr h="370840"` under `a:off y="719666"`. The whole point is
    /// that the fractional part survives, so these are pinned against
    /// hand arithmetic on the exact ratio, not against `emu_to_px_scaled`.
    #[test]
    fn emu_to_subpx_scaled_keeps_the_table_fixtures_fractional_edges() {
        // 2032000/9525 = 213.3333... px; * 256 = 54613.33... -> 54613.
        assert_eq!(emu_to_subpx_scaled(2_032_000, SCALE_FX_ONE), 54_613);
        // The divider: 2032000 + 4064000 = 6096000 EMU = exactly 640 px.
        assert_eq!(
            emu_to_subpx_scaled(6_096_000, SCALE_FX_ONE),
            640 * SUBPX_UNITS_PER_PX
        );
        // 719666/9525 = 75.5555... px; * 256 = 19342.2... -> 19342.
        assert_eq!(emu_to_subpx_scaled(719_666, SCALE_FX_ONE), 19_342);
    }

    /// A whole-pixel EMU value must land on an exact multiple of the
    /// quantum (no drift), and the mapping must stay sign-symmetric —
    /// the same half-away-from-zero rule [`round_emu`] gives every other
    /// caller, since this function only changes the denominator.
    #[test]
    fn emu_to_subpx_scaled_is_exact_on_whole_pixels_and_sign_symmetric() {
        for px in [0i64, 1, 2, 640, 1280, -1, -640] {
            assert_eq!(
                emu_to_subpx_scaled(px * EMU_PER_PX_AT_SCALE_1, SCALE_FX_ONE),
                px * SUBPX_UNITS_PER_PX
            );
        }
        for emu in [1i64, 2032000, 719_666, 4763, 12_192_000] {
            assert_eq!(
                emu_to_subpx_scaled(emu, SCALE_FX_ONE),
                -emu_to_subpx_scaled(-emu, SCALE_FX_ONE)
            );
        }
    }

    /// The render-scale knob applies exactly as it does for
    /// [`emu_to_px_scaled`] (`k` before the division, one [`round_emu`]
    /// call): at scale 1.5 the 213.333 px edge above becomes 320.0 px.
    #[test]
    fn emu_to_subpx_scaled_applies_the_render_scale() {
        let scale_fx = parse_scale_fx("1.5").expect("valid scale");
        assert_eq!(
            emu_to_subpx_scaled(2_032_000, scale_fx),
            320 * SUBPX_UNITS_PER_PX
        );
    }

    /// Determinism/precision contract [`SUBPX_UNITS_PER_PX`]'s own doc
    /// comment claims: dividing these integers by the quantum is exact in
    /// `f32` for every coordinate a real slide can produce (|subpx| <
    /// 2^24 covers +-65536 px, far beyond any renderable canvas), so the
    /// float value is bit-identical on every platform.
    #[test]
    fn subpx_to_f32_division_is_exact_for_renderable_coordinates() {
        #[allow(clippy::cast_precision_loss)]
        for subpx in [0i64, 1, 255, 54_613, 163_840, -54_613, 16_777_215] {
            let f = subpx as f32 / SUBPX_UNITS_PER_PX as f32;
            assert_eq!((f * SUBPX_UNITS_PER_PX as f32) as i64, subpx);
        }
    }
}
