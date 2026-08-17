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

/// The device-pixel **cell index** an EMU coordinate falls *inside* — the
/// pixel column/row whose half-open span `[n, n + 1)` contains the exact
/// rational `emu * scale_fx / (9525 * 65536)`.
///
/// This is a different question from [`emu_to_px_scaled`]'s, and the two
/// must never be substituted for one another:
///
/// - [`emu_to_px_scaled`] answers *"which grid line is this edge nearest?"*
///   — the right question for a **filled** extent, whose edge should land
///   on the closest pixel boundary.
/// - This function answers *"which pixel does this coordinate sit inside?"*
///   — the right question for a 1-px **hairline stroke** centered on the
///   coordinate, which covers exactly one pixel column/row and must cover
///   the one the true coordinate actually falls in.
///
/// The two differ by exactly 1 whenever the exact value's fractional part
/// is `>= 0.5`. *Composing* them — taking `floor` of an already-rounded
/// grid-line value, which is what `xenon_raster::backend`'s hairline snap
/// used to do — collapses to plain `emu_to_px_scaled` and so places such a
/// hairline one pixel past the pixel it belongs in. That was the measured
/// root cause of the one-pixel table/shape border offset against real
/// PowerPoint (`Test_Examples/pptx/lo_oox_table-shadow.pptx`: the table's
/// right edge at `10160000` EMU = px 1066.667 and its top edge at `719666`
/// EMU = px 75.556 both landed one pixel late, while the edges whose
/// fractional part was below 0.5 were already correct).
///
/// **Still exactly one rounding site** (ARCH-REQ-18 / App K B.46, this
/// module's own opening rule): this is not a second rounding *rule*, it is
/// `floor` of the same exact rational, expressed through [`round_emu`]
/// itself via the identity
///
/// ```text
/// floor(num / den) == round_half_away_from_zero((2*num - den + 1) / (2*den))
/// ```
///
/// which holds for every sign of `num` and every positive `den` (the `+1`
/// is a last-place nudge that makes the tie at each half-integer resolve
/// downward, turning "round" into "floor" — it is *not* a pixel fudge, and
/// this module's own tests pin the identity against a hand-computed table
/// including `0`, exact integers, exact halves and negatives). All integer
/// arithmetic in `i128`; no floor division, no floats, no per-call-site
/// rounding decision.
#[must_use]
pub fn emu_to_px_cell_scaled(emu: i64, scale_fx: i64) -> i64 {
    let num = i128::from(emu) * i128::from(scale_fx);
    let den = i128::from(EMU_PER_PX_AT_SCALE_1) * i128::from(SCALE_FX_ONE);
    round_emu(2 * num - den + 1, 2 * den)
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

    /// `emu_to_px_cell_scaled` really is exact `floor` of the same rational
    /// `emu_to_px_scaled` rounds — the identity its doc comment claims,
    /// pinned against a hand-computed table rather than trusted. The
    /// boundary cases that make the `+1` last-place nudge necessary are the
    /// point: exact `0`, exact integers, exact half-pixels, and negatives
    /// (a naive "round the leading edge `c - 1/2`" formulation without the
    /// nudge gets `0` and every exact negative integer wrong).
    #[test]
    fn emu_to_px_cell_scaled_is_exact_floor_including_zero_and_negatives() {
        let px = EMU_PER_PX_AT_SCALE_1; // 9525
        let cases: &[(i64, i64)] = &[
            (0, 0),             // exactly 0.0 -> cell 0, NOT -1
            (1, 0),             // 0.0001 -> 0
            (px - 1, 0),        // 0.9998 -> 0
            (px, 1),            // exactly 1.0 -> cell 1
            (px + px / 2, 1),   // exactly 1.5 -> cell 1
            (px * 2 - 1, 1),    // 1.9998 -> 1
            (px * 2, 2),        // exactly 2.0 -> cell 2
            (-1, -1),           // -0.0001 -> -1
            (-px, -1),          // exactly -1.0 -> cell -1
            (-px - 1, -2),      // -1.0001 -> -2
            (-px - px / 2, -2), // exactly -1.5 -> cell -2
            (-px * 2, -2),      // exactly -2.0 -> cell -2
        ];
        for &(emu, expected) in cases {
            assert_eq!(
                emu_to_px_cell_scaled(emu, SCALE_FX_ONE),
                expected,
                "emu={emu} must land in pixel cell {expected}"
            );
        }
    }

    /// The one-pixel border-offset bug this mapping closes, stated as the
    /// two mappings' own disagreement on `Test_Examples/pptx/
    /// lo_oox_table-shadow.pptx`'s real authored table geometry (frame
    /// `a:off x=2032000 y=719666`, `a:gridCol w=4064000` x2, `a:tr h=370840`
    /// — read from that fixture's own `ppt/slides/slide1.xml`). Real
    /// PowerPoint puts each border's ink in the `floor` cell; the two edges
    /// whose fractional part is `>= 0.5` are exactly the two that used to
    /// paint one pixel late.
    #[test]
    fn emu_to_px_cell_scaled_disagrees_with_rounding_exactly_on_the_offset_edges() {
        // (emu, exact px, nearest grid line, containing cell)
        let cases: &[(i64, i64, i64)] = &[
            (2_032_000, 213, 213),    // 213.333 - frac < 0.5, already agreed
            (6_096_000, 640, 640),    // 640.000 - exact, always agreed
            (10_160_000, 1067, 1066), // 1066.667 - frac >= 0.5: THE BUG
            (719_666, 76, 75),        // 75.556  - frac >= 0.5: THE BUG
            (1_090_506, 114, 114),    // 114.489 - frac < 0.5, already agreed
        ];
        for &(emu, nearest, cell) in cases {
            assert_eq!(emu_to_px_scaled(emu, SCALE_FX_ONE), nearest, "emu={emu}");
            assert_eq!(emu_to_px_cell_scaled(emu, SCALE_FX_ONE), cell, "emu={emu}");
        }
    }

    /// Scale-correctness: the cell mapping is a real function of the exact
    /// scaled coordinate, never a fixed per-edge nudge. At scale 2.0 the
    /// fixture's own top edge lands in cell 151 — which is `2 * 75 + 1`,
    /// not `2 * 75` — so any implementation that "fixed" scale 1.0 by
    /// subtracting a constant pixel would fail here.
    #[test]
    fn emu_to_px_cell_scaled_is_scale_correct_not_a_fixed_nudge() {
        let two = 2 * SCALE_FX_ONE;
        assert_eq!(emu_to_px_cell_scaled(719_666, SCALE_FX_ONE), 75);
        assert_eq!(emu_to_px_cell_scaled(719_666, two), 151); // 151.111, not 150
        assert_eq!(emu_to_px_cell_scaled(10_160_000, SCALE_FX_ONE), 1066);
        assert_eq!(emu_to_px_cell_scaled(10_160_000, two), 2133); // 2133.333
        assert_eq!(emu_to_px_cell_scaled(6_096_000, two), 1280); // exact 1280.0
        assert_eq!(emu_to_px_cell_scaled(1_090_506, two), 228); // 228.978
    }
}
