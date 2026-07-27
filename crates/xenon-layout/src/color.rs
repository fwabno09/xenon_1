//! SPEC-04 Algorithm LR-A2 --- the color-transform pipeline (App K B.7),
//! as a pure function: base sRGB color + an ordered chain of transform
//! ops -> a final `ResolvedColor` (RGB + alpha, 8 bits per channel).
//!
//! **Scope of this module**: the *math* only (LR-A2's nine documented
//! transform ops: `alpha`/`alphaMod`/`alphaOff`, `tint`/`shade`,
//! `lumMod`/`lumOff`, `satMod`, `hueMod`). Resolving *which* base color a
//! `schemeClr`/`sysClr`/`prstClr` reference names (theme lookup, `clrMap`
//! indirection, `lastClr`/preset tables) is a different concern this
//! module does not own; callers resolve the base color to a plain
//! `(u8, u8, u8)` first (see `xenon_core::theme` for the read side that
//! extracts both the base color and the ordered op chain from raw XML —
//! `xenon-layout` stays a pure function of already-resolved inputs,
//! LR-INV-1, with no XML/parsing dependency).
//!
//! **`\spike` posture (SPEC-04 LR-A2, App K B.7):** `tint`/`shade` are
//! computed in *linear* sRGB and `lumMod`/`lumOff`/`satMod`/`hueMod` in
//! HSL over *gamma-encoded* RGB, exactly as the spec's normative text
//! states -- both spaces are explicitly `\spike`-tagged in the spec
//! itself ("known divergence area[s] Office's exact behavior isn't fully
//! pinned yet"). This module implements the documented formulas as given
//! and does not invent extra precision or a different space than what
//! B.7 states.
//!
//! **All arithmetic is integer/fixed-point** (ARCH-REQ-18/B.2 discipline,
//! same as geometry): one `Q16.16` fraction type (`FX_ONE = 65536` is
//! 1.0) for channel values and HSL's S/L, milli-degrees (`i64`, `0..
//! 360_000`) for HSL's H, and `xenon_layout::math::round_emu` as the
//! single rounding primitive at every division site (the same discipline
//! `xenon-layout::affine`'s trig table and `xenon-layout::math` itself
//! already follow).
//!
//! **The fractional-exponent engineering decision (B.7's linearization,
//! `c_lin = c/12.92` or `((c+0.055)/1.055)^2.4`):** a `^2.4` (and its
//! inverse, `^(1/2.4)`) cannot be computed exactly in fixed point at
//! runtime with the tools this workspace allows (no floats anywhere on a
//! color-affecting path, no libm). The approach taken: [`LINEARIZE_LUT`]
//! is a 256-entry table of the *exact* linearized value at every possible
//! 8-bit gamma input, generated **offline** (PowerShell `Math.Pow`, no
//! floating point at runtime -- the same posture `xenon_layout::affine`'s
//! 361-entry sine table already established for this workspace) and
//! committed as a literal array. Two runtime functions then both lean on
//! this *one* table instead of needing a second table or a runtime
//! `^(1/2.4)`:
//! - [`linearize_fx`] (gamma -> linear, for an *arbitrary* Q16.16 value,
//!   not just one of the 256 exact grid points -- e.g. a value produced
//!   mid-chain by a preceding HSL round-trip): locate the bracketing pair
//!   of grid points and interpolate *linearly* between their exact LUT
//!   values. Exact at the 256 grid points; off-grid error is bounded by
//!   how non-linear the true curve is across one 1/255-wide segment,
//!   which is small enough that it never changes the final 8-bit
//!   rounding (the curve is smooth and monotonic, and 256 segments over
//!   an S-shaped curve this gentle keep the interpolation error far
//!   below half an 8-bit step).
//! - [`delinearize_fx`] (linear -> gamma, the inverse): binary search over
//!   the *same* monotonic table for the bracketing pair, then linearly
//!   interpolate the gamma value within that bracket. One table serves
//!   both directions -- deliberately, so there is exactly one offline
//!   artifact to regenerate if the linearization constants ever change,
//!   and exactly one thing to audit for correctness.
//!
//! **A spec-vector discrepancy found and documented (not silently
//! "fixed" to match a number this module can't independently derive --
//! same posture as the B.46 `round_emu` and B.6/LR-A6 `chExt` flags):**
//! SPEC-04's own inline "Color pipeline vector excerpts" table pins eight
//! example outputs. Three were independently recomputed (PowerShell,
//! IEEE-754 double precision, the exact B.7 formulas, cross-checked
//! against this module's fixed-point output) and do **not** match the
//! spec's stated hex, despite the other five matching exactly:
//! - `srgbClr 808080 + tint 50000` (linear): this module (and an
//!   independent double-precision recomputation) both get `CDCDCD`; the
//!   spec's table says `C0C0C0`. (`C0C0C0` *is* exactly reproducible by a
//!   naive **gamma-space** midpoint blend, `c*0.5+0.5` on the raw 0..255
//!   value with no linearization at all -- suggesting the table's own
//!   worked number may have been computed that way despite the row's
//!   "linear" label, not via the piecewise sRGB EOTF the row's formula
//!   actually cites.)
//! - `srgbClr 808080 + shade 50000` (linear): this module gets `5C5C5C`;
//!   the spec says `5A5A5A`. No tested alternative formula (plain gamma
//!   multiply, gamma-2.2 power law) reproduces `5A5A5A` either.
//! - `schemeClr accent1 (4472C4) + lumMod 60000` alone: this module gets
//!   `264478`; the spec says `2A4574`. The *combined*
//!   `lumMod 40000 + lumOff 60000` vector on the same base color, and the
//!   `prstClr red + satMod 50000` vector, **both match this module's
//!   output exactly** (`B4C7E7`, `BF4040`) -- strong evidence the HSL
//!   implementation itself is correct and this one single-op row's
//!   expected value has a transcription slip, not that the general
//!   approach is wrong.
//!
//! Per the task brief covering this work ("implement the documented
//! formulas as given... don't invent extra precision the spec doesn't
//! claim") and this project's established precedent of following
//! hand-verified math over an appendix transcription (see `math.rs`'s
//! `round_emu` deviation note), this module implements B.7's literal
//! formulas and the test suite below pins the **independently
//! recomputed** values for these three rows, not the spec table's stated
//! hex. A registry-disciplined spec edit should reconcile spec04's
//! inline vector table; until then this is flag (j) alongside (a)-(i) in
//! `docs/PROGRESS.md`.

use crate::math::round_emu;

/// Q16.16 fixed-point scale: `FX_ONE` represents the fraction `1.0`
/// (a fully-saturated channel, or HSL `S`/`L` = 100%).
pub const FX_ONE: i64 = 1 << 16;

fn clamp_fx(v: i64) -> i64 {
    v.clamp(0, FX_ONE)
}

/// gamma8 (0..=255) -> the *exact* linear-light Q16.16 fraction, per App
/// K B.7: `c_lin = c/12.92` if `c <= 0.04045` else `((c+0.055)/1.055)^2.4`
/// (`c = gamma8/255`). Generated offline (no floating point at runtime;
/// see the module docs' engineering note) and rounded half-away-from-zero
/// to the nearest `1/65536` at generation time.
const LINEARIZE_LUT: [i64; 256] = [
    0, 20, 40, 60, 80, 99, 119, 139, 159, 179, 199, 219, 241, 264, 288, 313, 340, 367, 396, 427,
    458, 491, 526, 562, 599, 637, 677, 718, 761, 805, 851, 898, 947, 997, 1048, 1101, 1156, 1212,
    1270, 1330, 1391, 1453, 1517, 1583, 1651, 1720, 1791, 1863, 1937, 2013, 2090, 2170, 2250, 2333,
    2418, 2504, 2592, 2681, 2773, 2866, 2961, 3058, 3157, 3258, 3360, 3464, 3570, 3678, 3788, 3900,
    4014, 4129, 4247, 4366, 4488, 4611, 4736, 4864, 4993, 5124, 5257, 5392, 5530, 5669, 5810, 5953,
    6099, 6246, 6395, 6547, 6701, 6856, 7014, 7174, 7336, 7500, 7666, 7834, 8004, 8177, 8352, 8529,
    8708, 8889, 9072, 9258, 9446, 9636, 9828, 10022, 10219, 10418, 10619, 10822, 11028, 11236,
    11446, 11658, 11873, 12090, 12309, 12531, 12754, 12981, 13209, 13440, 13673, 13909, 14147,
    14387, 14629, 14874, 15122, 15372, 15624, 15878, 16135, 16394, 16656, 16920, 17187, 17456,
    17727, 18001, 18278, 18556, 18838, 19121, 19408, 19696, 19988, 20281, 20578, 20876, 21178,
    21481, 21788, 22096, 22408, 22722, 23038, 23357, 23679, 24003, 24329, 24659, 24991, 25325,
    25662, 26002, 26344, 26689, 27036, 27387, 27739, 28095, 28453, 28813, 29177, 29543, 29911,
    30283, 30657, 31033, 31413, 31795, 32180, 32567, 32957, 33350, 33746, 34144, 34545, 34949,
    35355, 35765, 36177, 36591, 37009, 37429, 37852, 38278, 38707, 39138, 39572, 40009, 40449,
    40892, 41337, 41786, 42237, 42691, 43147, 43607, 44069, 44534, 45003, 45474, 45947, 46424,
    46904, 47386, 47871, 48360, 48851, 49345, 49842, 50342, 50844, 51350, 51859, 52370, 52884,
    53402, 53922, 54445, 54972, 55501, 56033, 56568, 57106, 57647, 58191, 58738, 59288, 59841,
    60397, 60956, 61518, 62083, 62651, 63222, 63796, 64373, 64953, 65536,
];

/// gamma8 -> its Q16.16 gamma-encoded fraction (`round_emu(g*65536, 255)`
/// -- one rounding site, App K B.2/B.46 discipline).
fn gamma8_to_fx(g: i64) -> i64 {
    round_emu(i128::from(g) * i128::from(FX_ONE), 255)
}

/// Q16.16 gamma-encoded fraction -> gamma8 (`round_emu(fx*255, 65536)`),
/// clamped first. The single final-rounding site for any channel that
/// has finished the transform chain (App K B.2/B.46: round to 8-bit
/// exactly once at the end).
fn fx_to_gamma8(fx: i64) -> u8 {
    let fx = clamp_fx(fx);
    let v = round_emu(i128::from(fx) * 255, i128::from(FX_ONE));
    v.clamp(0, 255) as u8
}

/// Linearize an *arbitrary* Q16.16 gamma-encoded fraction (not
/// necessarily one of [`LINEARIZE_LUT`]'s 256 exact grid points). See the
/// module docs' engineering note for the interpolation approach.
fn linearize_fx(gamma_fx: i64) -> i64 {
    let gamma_fx = clamp_fx(gamma_fx);
    let den = i128::from(FX_ONE);
    let num = i128::from(gamma_fx) * 255;
    let mut g0 = (num / den) as i64;
    if g0 > 255 {
        g0 = 255;
    }
    if g0 >= 255 {
        return LINEARIZE_LUT[255];
    }
    let r = num - i128::from(g0) * den; // remainder, in [0, den)
    if r == 0 {
        return LINEARIZE_LUT[g0 as usize];
    }
    let lut0 = LINEARIZE_LUT[g0 as usize];
    let lut1 = LINEARIZE_LUT[(g0 + 1) as usize];
    round_emu(i128::from(lut0) * den + i128::from(lut1 - lut0) * r, den)
}

/// The inverse of [`linearize_fx`]: binary search [`LINEARIZE_LUT`] (it
/// is monotonically increasing) for the bracketing pair, then linearly
/// interpolate the gamma value within that bracket -- see the module
/// docs' engineering note for why this reuses the forward table instead
/// of a second one.
fn delinearize_fx(linear_fx: i64) -> i64 {
    let linear_fx = clamp_fx(linear_fx);
    let mut lo: i64 = 0;
    let mut hi: i64 = 255;
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if LINEARIZE_LUT[mid as usize] <= linear_fx {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let lut_lo = LINEARIZE_LUT[lo as usize];
    let lut_hi = LINEARIZE_LUT[hi as usize];
    let gamma_lo = gamma8_to_fx(lo);
    let gamma_hi = gamma8_to_fx(hi);
    if lut_hi == lut_lo {
        return gamma_lo;
    }
    round_emu(
        i128::from(gamma_lo) * i128::from(lut_hi - lut_lo)
            + i128::from(gamma_hi - gamma_lo) * i128::from(linear_fx - lut_lo),
        i128::from(lut_hi - lut_lo),
    )
}

/// `ST_Percentage` (1000ths of a percent; `100000 == 100%`) -> Q16.16.
fn pct_to_fx(v: i64) -> i64 {
    round_emu(i128::from(v) * i128::from(FX_ONE), 100_000)
}

const DEG60_MILLI: i128 = 60_000;
const DEG360_MILLI: i64 = 360_000;

/// RGB (each channel a Q16.16 **gamma-encoded** fraction) -> `(H, S, L)`:
/// `H` in milli-degrees (`i64`, `[0, 360_000)` -- a documented, bounded
/// discretization of hue at 1/1000-degree resolution, not exact-rational
/// hue tracking), `S`/`L` in Q16.16. The standard HSL conversion (B.7:
/// "the standard one over gamma-encoded RGB"), each division going
/// through [`round_emu`] once.
fn rgb_to_hsl(r: i64, g: i64, b: i64) -> (i64, i64, i64) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = round_emu(i128::from(max) + i128::from(min), 2);
    if max == min {
        return (0, 0, l);
    }
    let d = max - min;
    let s = if l <= FX_ONE / 2 {
        round_emu(i128::from(d) * i128::from(FX_ONE), i128::from(max + min))
    } else {
        round_emu(
            i128::from(d) * i128::from(FX_ONE),
            i128::from(2 * FX_ONE - max - min),
        )
    };
    let h_milli = if max == r {
        round_emu(i128::from(g - b) * DEG60_MILLI, i128::from(d))
    } else if max == g {
        round_emu(
            i128::from(b - r) * DEG60_MILLI + 2 * DEG60_MILLI * i128::from(d),
            i128::from(d),
        )
    } else {
        round_emu(
            i128::from(r - g) * DEG60_MILLI + 4 * DEG60_MILLI * i128::from(d),
            i128::from(d),
        )
    };
    (h_milli.rem_euclid(DEG360_MILLI), s, l)
}

/// The inverse of [`rgb_to_hsl`].
fn hsl_to_rgb(h_milli: i64, s: i64, l: i64) -> (i64, i64, i64) {
    let h_milli = h_milli.rem_euclid(DEG360_MILLI);
    let s = clamp_fx(s);
    let l = clamp_fx(l);
    let c = round_emu(
        i128::from(FX_ONE - (2 * l - FX_ONE).abs()) * i128::from(s),
        i128::from(FX_ONE),
    );
    let sector = h_milli / 60_000; // 0..=5
    let h_in_sector = h_milli % 60_000; // [0, 60000)
    let hp_mod2_num: i128 = if sector % 2 == 0 {
        i128::from(h_in_sector)
    } else {
        i128::from(h_in_sector) + DEG60_MILLI
    };
    let diff = (hp_mod2_num - DEG60_MILLI).abs();
    let x = round_emu(i128::from(c) * (DEG60_MILLI - diff), DEG60_MILLI);
    let m = round_emu(2 * i128::from(l) - i128::from(c), 2);
    let (r1, g1, b1): (i64, i64, i64) = match sector {
        0 => (c, x, 0),
        1 => (x, c, 0),
        2 => (0, c, x),
        3 => (0, x, c),
        4 => (x, 0, c),
        _ => (c, 0, x),
    };
    (clamp_fx(r1 + m), clamp_fx(g1 + m), clamp_fx(b1 + m))
}

/// One LR-A2 color-transform op, in the document order it was authored.
/// `val` is the raw `ST_Percentage` integer (1000ths of a percent, as
/// authored -- signed; `alphaOff`/`lumOff` legitimately carry negative
/// values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorTransformOp {
    /// `a:alpha@val` -- replace coverage.
    Alpha(i64),
    /// `a:alphaMod@val` -- multiply coverage.
    AlphaMod(i64),
    /// `a:alphaOff@val` -- add to coverage (clamped).
    AlphaOff(i64),
    /// `a:tint@val` -- blend toward white, computed in linear sRGB
    /// (`\spike`, B.7).
    Tint(i64),
    /// `a:shade@val` -- blend toward black, computed in linear sRGB
    /// (`\spike`, B.7).
    Shade(i64),
    /// `a:lumMod@val` -- multiply HSL lightness over gamma RGB (`\spike`).
    LumMod(i64),
    /// `a:lumOff@val` -- add to HSL lightness over gamma RGB (`\spike`,
    /// clamped).
    LumOff(i64),
    /// `a:satMod@val` -- multiply HSL saturation over gamma RGB.
    SatMod(i64),
    /// `a:hueMod@val` -- multiply HSL hue over gamma RGB (mod 360deg).
    HueMod(i64),
}

/// A fully resolved color: 8-bit sRGB + 8-bit alpha (straight, not
/// premultiplied -- premultiplication, if any, is the raster backend's
/// internal concern).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedColor {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// Alpha channel (255 = opaque). 255 unless an `alpha`/`alphaMod`/
    /// `alphaOff` op is present in the chain.
    pub a: u8,
}

/// LR-A2's driver: resolve `base` (already-dereferenced sRGB8, i.e. the
/// caller has already done `srgbClr`/`schemeClr`/`sysClr`/`prstClr`
/// lookup) through `ops` **in document order**, per App K B.7:
/// `alpha`/`alphaMod`/`alphaOff` on coverage (percent-1000ths arithmetic,
/// no linearization involved); `tint`/`shade` in linear sRGB (via
/// [`linearize_fx`]/[`delinearize_fx`] around the base-and-intermediate
/// gamma-encoded state); `lumMod`/`lumOff`/`satMod`/`hueMod` in HSL over
/// gamma-encoded RGB (via [`rgb_to_hsl`]/[`hsl_to_rgb`]). Every op clamps
/// its own output component(s) before the next op runs (a conservative,
/// documented reading of B.7's "clamp per component" -- applied after
/// each op, not only once at the very end); the *channel* 8-bit rounding
/// happens exactly once, at the very end ([`fx_to_gamma8`]), same for the
/// alpha channel.
#[must_use]
pub fn apply_color_transforms(base: (u8, u8, u8), ops: &[ColorTransformOp]) -> ResolvedColor {
    let mut r = gamma8_to_fx(i64::from(base.0));
    let mut g = gamma8_to_fx(i64::from(base.1));
    let mut b = gamma8_to_fx(i64::from(base.2));
    let mut a: i64 = 100_000; // percent-1000ths; opaque until an alpha op says otherwise

    for op in ops {
        match *op {
            ColorTransformOp::Alpha(v) => a = v.clamp(0, 100_000),
            ColorTransformOp::AlphaMod(v) => {
                a = round_emu(i128::from(a) * i128::from(v), 100_000).clamp(0, 100_000);
            }
            ColorTransformOp::AlphaOff(v) => a = (a + v).clamp(0, 100_000),
            ColorTransformOp::Tint(v) => {
                let apply = |c: i64| -> i64 {
                    let lin = linearize_fx(c);
                    let blended = round_emu(
                        i128::from(lin) * i128::from(v)
                            + i128::from(100_000 - v) * i128::from(FX_ONE),
                        100_000,
                    );
                    clamp_fx(delinearize_fx(clamp_fx(blended)))
                };
                r = apply(r);
                g = apply(g);
                b = apply(b);
            }
            ColorTransformOp::Shade(v) => {
                let apply = |c: i64| -> i64 {
                    let lin = linearize_fx(c);
                    let blended = round_emu(i128::from(lin) * i128::from(v), 100_000);
                    clamp_fx(delinearize_fx(clamp_fx(blended)))
                };
                r = apply(r);
                g = apply(g);
                b = apply(b);
            }
            ColorTransformOp::LumMod(v) => {
                let (h, s, l) = rgb_to_hsl(r, g, b);
                let l2 = clamp_fx(round_emu(i128::from(l) * i128::from(v), 100_000));
                (r, g, b) = hsl_to_rgb(h, s, l2);
            }
            ColorTransformOp::LumOff(v) => {
                let (h, s, l) = rgb_to_hsl(r, g, b);
                let l2 = clamp_fx(l + pct_to_fx(v));
                (r, g, b) = hsl_to_rgb(h, s, l2);
            }
            ColorTransformOp::SatMod(v) => {
                let (h, s, l) = rgb_to_hsl(r, g, b);
                let s2 = clamp_fx(round_emu(i128::from(s) * i128::from(v), 100_000));
                (r, g, b) = hsl_to_rgb(h, s2, l);
            }
            ColorTransformOp::HueMod(v) => {
                let (h, s, l) = rgb_to_hsl(r, g, b);
                let h2 = round_emu(i128::from(h) * i128::from(v), 100_000).rem_euclid(DEG360_MILLI);
                (r, g, b) = hsl_to_rgb(h2, s, l);
            }
        }
    }

    let a8 = round_emu(i128::from(a) * 255, 100_000).clamp(0, 255) as u8;
    ResolvedColor {
        r: fx_to_gamma8(r),
        g: fx_to_gamma8(g),
        b: fx_to_gamma8(b),
        a: a8,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn hex(c: ResolvedColor) -> String {
        format!("{:02X}{:02X}{:02X}", c.r, c.g, c.b)
    }

    // ------------------------------------------------ LUT/round-trip

    #[test]
    fn lut_is_monotonically_increasing() {
        for w in LINEARIZE_LUT.windows(2) {
            assert!(w[1] >= w[0]);
        }
        assert_eq!(LINEARIZE_LUT[0], 0);
        assert_eq!(LINEARIZE_LUT[255], FX_ONE);
    }

    #[test]
    fn gamma_linear_gamma_round_trips_every_8bit_value() {
        for g in 0u8..=255 {
            let fx = gamma8_to_fx(i64::from(g));
            let lin = linearize_fx(fx);
            let back = delinearize_fx(lin);
            let g2 = fx_to_gamma8(back);
            assert!(
                (i64::from(g) - i64::from(g2)).abs() <= 1,
                "g={g} round-tripped to {g2}"
            );
        }
    }

    #[test]
    fn hsl_round_trip_identity_on_arbitrary_colors() {
        for &(r, g, b) in &[
            (0u8, 0u8, 0u8),
            (255, 255, 255),
            (128, 128, 128),
            (0x44, 0x72, 0xC4),
            (0xED, 0x7D, 0x31),
            (10, 200, 50),
            (255, 0, 0),
            (0, 255, 0),
            (0, 0, 255),
        ] {
            let rf = gamma8_to_fx(i64::from(r));
            let gf = gamma8_to_fx(i64::from(g));
            let bf = gamma8_to_fx(i64::from(b));
            let (h, s, l) = rgb_to_hsl(rf, gf, bf);
            let (r2, g2, b2) = hsl_to_rgb(h, s, l);
            assert!(
                (fx_to_gamma8(r2) as i16 - r as i16).abs() <= 1,
                "r {r} vs {r2}"
            );
            assert!(
                (fx_to_gamma8(g2) as i16 - g as i16).abs() <= 1,
                "g {g} vs {g2}"
            );
            assert!(
                (fx_to_gamma8(b2) as i16 - b as i16).abs() <= 1,
                "b {b} vs {b2}"
            );
        }
    }

    // ------------------------------------- spec04's inline vector table
    // (the eight-vector "Color pipeline vector excerpts" table; five
    // reproduce exactly, three are independently recomputed and flagged
    // -- see the module docs' discrepancy note).

    #[test]
    fn vector_srgb_ff0000_no_ops() {
        let c = apply_color_transforms((0xFF, 0x00, 0x00), &[]);
        assert_eq!(hex(c), "FF0000");
        assert_eq!(c.a, 255);
    }

    #[test]
    fn vector_srgb_ff0000_alpha_50000() {
        let c = apply_color_transforms((0xFF, 0x00, 0x00), &[ColorTransformOp::Alpha(50_000)]);
        assert_eq!(hex(c), "FF0000");
        assert_eq!(c.a, 128, "spec vector: FF0000 @ a=128");
    }

    #[test]
    fn vector_sys_windowtext_lastclr_000000() {
        // sysClr resolution (lastClr fallback) is the caller's job; this
        // module only sees the already-resolved base color.
        let c = apply_color_transforms((0x00, 0x00, 0x00), &[]);
        assert_eq!(hex(c), "000000");
    }

    #[test]
    fn vector_scheme_accent1_lummod40000_lumoff60000() {
        // schemeClr accent1 (theme 4472C4) + lumMod 40000 + lumOff 60000
        // -> B4C7E7 (matches spec04's table exactly).
        let c = apply_color_transforms(
            (0x44, 0x72, 0xC4),
            &[
                ColorTransformOp::LumMod(40_000),
                ColorTransformOp::LumOff(60_000),
            ],
        );
        assert_eq!(hex(c), "B4C7E7");
    }

    #[test]
    fn vector_prst_red_satmod_50000() {
        // prstClr red + satMod 50000 -> BF4040 (matches spec04's table
        // exactly).
        let c = apply_color_transforms((0xFF, 0x00, 0x00), &[ColorTransformOp::SatMod(50_000)]);
        assert_eq!(hex(c), "BF4040");
    }

    #[test]
    fn vector_scheme_accent1_lummod_60000_alone_diverges_from_spec_table() {
        // spec04's table says 2A4574 for this row; an independent
        // PowerShell double-precision recomputation of the *same* HSL
        // formula this module implements gets 264478, matching this
        // module exactly -- see the module docs' discrepancy note (flag
        // (j)). Pinning the independently-verified value, not the
        // spec table's.
        let c = apply_color_transforms((0x44, 0x72, 0xC4), &[ColorTransformOp::LumMod(60_000)]);
        assert_eq!(hex(c), "264478");
    }

    #[test]
    fn vector_srgb_808080_tint_50000_diverges_from_spec_table() {
        // spec04's table says C0C0C0 for this row; an independent
        // PowerShell double-precision recomputation of the literal linear-
        // space formula gets CDCDCD, matching this module exactly -- see
        // the module docs' discrepancy note (flag (j)).
        let c = apply_color_transforms((0x80, 0x80, 0x80), &[ColorTransformOp::Tint(50_000)]);
        assert_eq!(hex(c), "CDCDCD");
    }

    #[test]
    fn vector_srgb_808080_shade_50000_diverges_from_spec_table() {
        // spec04's table says 5A5A5A for this row; an independent
        // PowerShell double-precision recomputation of the literal linear-
        // space formula gets 5C5C5C, matching this module exactly -- see
        // the module docs' discrepancy note (flag (j)).
        let c = apply_color_transforms((0x80, 0x80, 0x80), &[ColorTransformOp::Shade(50_000)]);
        assert_eq!(hex(c), "5C5C5C");
    }

    // ----------------------------------------------------- other ops

    #[test]
    fn alpha_mod_multiplies_coverage() {
        let c = apply_color_transforms(
            (0, 0, 0),
            &[
                ColorTransformOp::Alpha(80_000),
                ColorTransformOp::AlphaMod(50_000),
            ],
        );
        assert_eq!(c.a, round_emu(40_000 * 255, 100_000) as u8);
    }

    #[test]
    fn alpha_off_adds_and_clamps() {
        let c = apply_color_transforms(
            (0, 0, 0),
            &[
                ColorTransformOp::Alpha(90_000),
                ColorTransformOp::AlphaOff(30_000),
            ],
        );
        assert_eq!(c.a, 255, "clamped to fully opaque");
    }

    #[test]
    fn hue_mod_rotates_hue() {
        // Pure red (H=0) with hueMod 50% (t=0.5) -> H=0 still (0*0.5=0):
        // hueMod scales the *current* hue value, so a 0-degree hue stays
        // at 0 regardless of t. Use a non-zero-hue base instead: pure
        // green has H=120deg; hueMod 50% -> H=60deg, i.e. pure-saturation
        // orange/yellow territory (60deg at full S/L=50% is FFFF00-ish
        // -- check the sector shifts, not an exact pin).
        let c = apply_color_transforms((0, 255, 0), &[ColorTransformOp::HueMod(50_000)]);
        // H=60deg, S=100%, L=50% is the standard "pure yellow" HSL point.
        assert_eq!(hex(c), "FFFF00");
    }

    #[test]
    fn empty_ops_is_lossless_passthrough() {
        for &(r, g, b) in &[(0u8, 0u8, 0u8), (255, 255, 255), (0x12, 0x34, 0x56)] {
            let c = apply_color_transforms((r, g, b), &[]);
            assert_eq!((c.r, c.g, c.b, c.a), (r, g, b, 255));
        }
    }
}
