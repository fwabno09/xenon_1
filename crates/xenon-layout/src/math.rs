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
}
