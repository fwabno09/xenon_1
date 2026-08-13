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

/// spec05.tex's own gradient worked example, as a pure function: two
/// sRGB8 endpoint colors, decoded to linear light
/// ([`linearize_fx`]), linearly interpolated at parameter `t_fx` (Q16.16,
/// clamped to `[0, FX_ONE]`), and re-encoded ([`delinearize_fx`]) --
/// reusing the exact same LUT-based pair [`apply_color_transforms`]'s own
/// `tint`/`shade` ops already lean on ("`\spike`, same registry as the
/// tint/shade space -- one space decision governs both", per the spec's
/// own gradient section). `t_fx = 0` returns `a` exactly, `t_fx = FX_ONE`
/// returns `b` exactly (both endpoints round-trip losslessly through
/// linearize/delinearize, pinned by
/// [`tests::lerp_endpoints_are_exact`]).
#[must_use]
pub fn lerp_srgb8_linear_light(a: (u8, u8, u8), b: (u8, u8, u8), t_fx: i64) -> (u8, u8, u8) {
    let t_fx = clamp_fx(t_fx);
    let mix = |ca: u8, cb: u8| -> u8 {
        let lin_a = linearize_fx(gamma8_to_fx(i64::from(ca)));
        let lin_b = linearize_fx(gamma8_to_fx(i64::from(cb)));
        let mixed = round_emu(
            i128::from(lin_a) * i128::from(FX_ONE - t_fx) + i128::from(lin_b) * i128::from(t_fx),
            i128::from(FX_ONE),
        );
        fx_to_gamma8(delinearize_fx(clamp_fx(mixed)))
    };
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// `a:scrgbClr`'s three `ST_Percentage` components (1000ths of a percent,
/// `100000 == 100%`) -> sRGB8.
///
/// ECMA-376 calls `scrgbClr` a color "in the scRGB color space", whose
/// components are **linear-light**, not gamma-encoded -- so the
/// conversion is [`delinearize_fx`], the same encode `tint`/`shade`
/// already end on, not a bare `pct * 255`. That reading was **confirmed
/// against PowerPoint**: `<a:scrgbClr r="25000" g="50000" b="75000"/>`
/// renders as `(137, 188, 225)`, which is exactly the sRGB encoding of
/// linear `(0.25, 0.50, 0.75)` and nowhere near the naive
/// `(64, 128, 191)` a percent-of-255 reading would give.
///
/// Out-of-range components clamp (`ST_Percentage` itself is unbounded in
/// the schema; scRGB's own extended range beyond `[0, 1]` cannot survive
/// an 8-bit sRGB output either way).
#[must_use]
pub fn scrgb_pct_to_srgb8(r: i64, g: i64, b: i64) -> (u8, u8, u8) {
    let one = |pct: i64| -> u8 { fx_to_gamma8(delinearize_fx(clamp_fx(pct_to_fx(pct)))) };
    (one(r), one(g), one(b))
}

/// `a:hslClr`'s components -> sRGB8: `hue` in 60000ths of a degree
/// (`ST_PositiveFixedAngle`, the same unit `a:lin@ang` uses), `sat` and
/// `lum` as `ST_Percentage`. Reuses [`hsl_to_rgb`] -- the identical HSL
/// conversion `lumMod`/`lumOff`/`satMod`/`hueMod` already run over
/// gamma-encoded RGB (App K B.7), so `a:hslClr` and the HSL *transforms*
/// cannot drift apart.
///
/// **Measured against PowerPoint**: `<a:hslClr hue="7200000" sat="100000"
/// lum="25000"/>` (green, fully saturated, quarter lightness) renders as
/// `(0, 127, 0)`. This function returns `(0, 128, 0)`: the exact value is
/// `127.5`, and PowerPoint truncates that tie where this workspace's one
/// rounding primitive ([`round_emu`], half-away-from-zero) rounds up. The
/// difference is a single level and only on an exact tie; it is recorded
/// rather than special-cased, because changing the tie rule here would
/// change it for every color the pipeline produces, and no measurement
/// was taken that would justify that.
#[must_use]
pub fn hsl_to_srgb8(hue_60000ths: i64, sat: i64, lum: i64) -> (u8, u8, u8) {
    let hue_milli = round_emu(i128::from(hue_60000ths), 60).rem_euclid(DEG360_MILLI);
    let (r, g, b) = hsl_to_rgb(hue_milli, clamp_fx(pct_to_fx(sat)), clamp_fx(pct_to_fx(lum)));
    (fx_to_gamma8(r), fx_to_gamma8(g), fx_to_gamma8(b))
}

/// Interpolate two sRGB8 colors **in gamma-encoded (byte) space** --
/// plain `a + (b - a) * t` on the raw 0..=255 channel values, with the
/// single division going through [`round_emu`] and the 8-bit rounding
/// happening exactly once (App K B.2/B.46).
///
/// **This is what real PowerPoint does for gradient stops**, established
/// by direct measurement rather than inherited from the spec's prose --
/// see [`densify_gradient_stops`]'s own doc comment for the experiment
/// and the one measured exception. `t_fx = 0` returns `a`, `t_fx =
/// FX_ONE` returns `b`, both exactly.
#[must_use]
pub fn lerp_srgb8_gamma(a: (u8, u8, u8), b: (u8, u8, u8), t_fx: i64) -> (u8, u8, u8) {
    let t_fx = clamp_fx(t_fx);
    let mix = |ca: u8, cb: u8| -> u8 {
        round_emu(
            i128::from(ca) * i128::from(FX_ONE - t_fx) + i128::from(cb) * i128::from(t_fx),
            i128::from(FX_ONE),
        )
        .clamp(0, 255) as u8
    };
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// PowerPoint's **measured** ramp for the one gradient shape that does
/// not blend in gamma space: exactly two stops, at exactly `pos=0` and
/// `pos=100000` (see [`densify_gradient_stops`] for the experiment that
/// isolated this case and for why every other stop layout is plain
/// gamma-space interpolation).
///
/// In that regime PowerPoint's output is reproduced, to within one 8-bit
/// level at every one of 1280 sampled positions, by the *linear-light*
/// blend ([`lerp_srgb8_linear_light`]) evaluated not at `t` but at a
/// warped parameter `s(t)` -- this table, 257 entries at `t = i/256`, in
/// Q16.16. Whether PowerPoint implements this as a position warp over a
/// linear-light blend or as a single blend in some other space is *not*
/// determined by the measurement; the two are indistinguishable from
/// rendered output alone, and this module implements the form that
/// reuses machinery already present rather than inventing a second
/// color space.
///
/// **Generated offline from a rendered PowerPoint reference**, the same
/// posture [`LINEARIZE_LUT`] already established for this workspace (no
/// floating point at runtime): a `000000 -> FFFFFF` two-stop `a:gradFill`
/// at `ang="0"` in a full-slide-width shape, exported by PowerPoint to
/// PNG at 1280x720, so the gradient parameter at column `x` is exactly
/// `(x + 0.5)/1280`. Each of the 8-bit output levels PowerPoint emitted
/// contributes one knot at the midpoint of its own run of columns (the
/// maximum-likelihood position of the true crossing, which de-quantizes
/// the measured staircase); the knots are resampled onto this uniform
/// grid and forced monotone. Re-deriving it needs only that one
/// rendered PNG.
///
/// The regime is narrow and brittle *in PowerPoint itself*, which is why
/// the detection in [`densify_gradient_stops`] is exact rather than
/// approximate: moving either stop by as little as 1% (`pos=1000` or
/// `pos=99000`), or adding any third stop, makes PowerPoint fall back to
/// plain gamma-space interpolation -- all four perturbations were
/// measured and all four are byte-linear to within a single level.
const PP_TWO_STOP_WARP: [i64; 257] = [
    0, 209, 313, 396, 491, 562, 626, 684, 761, 851,
    947, 1034, 1096, 1167, 1306, 1401, 1499, 1594, 1685, 1755,
    1842, 1950, 2068, 2161, 2264, 2393, 2494, 2607, 2747, 2856,
    2977, 3129, 3246, 3377, 3540, 3666, 3807, 3981, 4117, 4235,
    4387, 4576, 4722, 4885, 5087, 5242, 5415, 5629, 5794, 5978,
    6204, 6379, 6573, 6812, 6996, 7158, 7363, 7618, 7815, 8033,
    8302, 8558, 8837, 9052, 9289, 9581, 9806, 10003, 10252, 10561,
    10856, 11176, 11422, 11637, 11909, 12246, 12568, 12916, 13184, 13479,
    13841, 14120, 14363, 14670, 15051, 15344, 15666, 16062, 16366, 16700,
    17111, 17426, 17773, 18199, 18525, 18810, 19169, 19614, 19955, 20252,
    20627, 21091, 21448, 21839, 22319, 22687, 23006, 23411, 23910, 24293,
    24626, 25046, 25566, 25964, 26310, 26654, 27002, 27445, 27993, 28413,
    28777, 29140, 29506, 29973, 30550, 30992, 31375, 31757, 32141, 32528,
    32918, 33311, 33812, 34430, 34904, 35315, 35724, 36135, 36550, 36967,
    37387, 37810, 38236, 38664, 39095, 39529, 39966, 40273, 40567, 40862,
    41293, 41741, 42192, 42645, 43102, 43561, 43884, 44193, 44503, 44956,
    45426, 45758, 46075, 46392, 46856, 47338, 47677, 48002, 48327, 48802,
    49147, 49477, 49809, 50142, 50476, 50811, 51148, 51452, 51706, 51995,
    52336, 52679, 53022, 53367, 53714, 54027, 54288, 54551, 54814, 55077,
    55342, 55607, 55873, 56140, 56407, 56675, 56945, 57214, 57485, 57734,
    57952, 58169, 58388, 58607, 58826, 59046, 59266, 59454, 59638, 59822,
    60008, 60193, 60378, 60564, 60751, 60937, 61124, 61312, 61499, 61663,
    61824, 61986, 62139, 62281, 62423, 62565, 62701, 62828, 62955, 63082,
    63209, 63316, 63420, 63524, 63629, 63733, 63838, 63943, 64048, 64152,
    64257, 64362, 64453, 64542, 64632, 64721, 64810, 64899, 64990, 65085,
    65179, 65273, 65367, 65461, 65536, 65536, 65536,
];

/// Evaluate [`PP_TWO_STOP_WARP`] at an arbitrary Q16.16 `t`, linearly
/// interpolating within the bracketing pair of grid points -- the same
/// "one offline table plus integer interpolation" approach
/// [`linearize_fx`] already uses. `FX_ONE / 256 == 256` exactly, so the
/// grid index and the within-cell remainder are an exact split of `t_fx`
/// with no division.
fn two_stop_warp_fx(t_fx: i64) -> i64 {
    let t_fx = clamp_fx(t_fx);
    let idx = (t_fx >> 8) as usize;
    if idx >= 256 {
        return FX_ONE;
    }
    let rem = t_fx & 0xFF;
    if rem == 0 {
        return PP_TWO_STOP_WARP[idx];
    }
    let lo = PP_TWO_STOP_WARP[idx];
    let hi = PP_TWO_STOP_WARP[idx + 1];
    round_emu(i128::from(lo) * 256 + i128::from(hi - lo) * i128::from(rem), 256)
}

/// One gradient color stop after resolution: `a:gs@pos` (`ST_Percentage`,
/// Pct1000, `0..=100000` in a conformant document) plus its own resolved
/// color. Resolving *which* base color a stop's `schemeClr`/`srgbClr`/
/// etc. names is `xenon_core::theme`'s job (the same module split as
/// every other type here); this type is the pure-data result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedGradientStop {
    /// `a:gs@pos`.
    pub pos: u32,
    /// This stop's own resolved color.
    pub color: ResolvedColor,
}

/// Densify a **sorted-by-`pos`** (ties broken by original document order
/// -- the caller's job; spec05.tex's own gradient-rendering step 1:
/// "stops sorted by pos (ties: document order)"), two-or-more-stop
/// authored gradient into `steps + 1` evenly spaced samples covering the
/// full `[0, 100000]` `pos` range, each sample's color computed via
/// [`lerp_srgb8_linear_light`] between its bracketing pair of authored
/// stops (a position at or beyond an end stop clamps to that stop's own
/// color -- `ST_Percentage` gradient stops are not required to span the
/// full range). Alpha interpolates as plain linear percent, the same
/// posture [`apply_color_transforms`]'s own `alpha`/`alphaMod`/
/// `alphaOff` ops already use (no linearization -- only the RGB channels
/// go through the linear-light B.7 space).
///
/// **Why densify at all, rather than handing the raster backend just the
/// authored stops directly:** this keeps the backend a dumb consumer of
/// many already-correct discrete samples (fed to its own native gradient
/// shader, e.g. `tiny_skia::LinearGradient`) instead of needing its own
/// linear-light-aware interpolation logic duplicated at that layer -- the
/// backend's own stop-to-stop interpolation (whatever color space it
/// happens to use internally) only ever runs between two *adjacent,
/// closely-spaced* synthesized samples, keeping any discrepancy from
/// that internal interpolation far below one 8-bit rounding step for any
/// reasonable gradient extent -- the same "control error via sample
/// density" precedent [`LINEARIZE_LUT`]'s own 256-entry table already
/// established for this workspace, applied one level up.
///
/// **Which interpolation, and how that was settled (SPEC-04 LR-A2's
/// `\spike`):** the spec leaves the linear-vs-gamma space for gradients
/// explicitly open, and this function originally blended in linear light
/// ([`lerp_srgb8_linear_light`]) on the strength of B.7's prose. That
/// choice was **measured against real PowerPoint and found wrong for the
/// general case**. The experiment: `a:gradFill` bands filling the full
/// slide width at `ang="0"`, so the gradient parameter at output column
/// `x` of a 1280 px export is exactly `(x + 0.5)/1280`, exported by
/// PowerPoint itself and read back per column. Across two-stop ramps with
/// stops at `20000`/`80000`, at `0`/`99000`, at `1000`/`100000`, at
/// `1000`/`99000`, three-stop ramps (even and uneven spacing) and a
/// five-stop ramp, over eight color pairs, PowerPoint's output is **plain
/// linear interpolation of the 8-bit sRGB channel values**, matching
/// [`lerp_srgb8_gamma`] to within a single 8-bit level at every sampled
/// column. Linear light is off by as much as 60 levels on the same data
/// (e.g. a `000000 -> FFFFFF` ramp at the midpoint: PowerPoint 128,
/// linear light 188). Interpolating in gamma space is therefore the rule
/// here, not the exception.
///
/// Two independent corroborations sit inside this workspace already:
/// spec05.tex's own gradient worked example states `4472C4 -> FFFFFF` at
/// the midpoint is `A6B9E2`, whose green and blue are *exactly* the plain
/// byte averages `(0x72+0xFF)/2 = 0xB9` and `(0xC4+0xFF)/2 = 0xE2`; and
/// this module's own flag-(j) note already observed that the spec's
/// `808080 + tint 50000 = C0C0C0` row is reproducible only by a
/// gamma-space blend. Both were previously written off as the spec being
/// naive. The measurement says they were right about the space.
///
/// **The one measured exception**: a gradient of exactly two stops at
/// exactly `pos=0` and `pos=100000` -- and nothing else, not even the
/// same pair moved 1% inward -- renders through a different ramp in
/// PowerPoint, reproduced here by [`PP_TWO_STOP_WARP`] over the retained
/// linear-light blend. That layout is 22% of the `a:gradFill` elements in
/// this repo's own corpus (46 of 211), so it is worth carrying rather
/// than rounding away; see [`PP_TWO_STOP_WARP`] for the measurement and
/// for what the measurement does and does not determine.
///
/// Alpha interpolates linearly in `pos` in **both** regimes, unchanged:
/// no alpha-bearing gradient was measured, so nothing here claims to know
/// how PowerPoint ramps coverage.
///
/// # Panics
/// If `stops` has fewer than two entries, or `steps` is zero -- both are
/// caller invariants (every real call site builds this from an
/// already-validated `>= 2`-stop, `>= 1`-step gradient).
#[must_use]
pub fn densify_gradient_stops(
    stops: &[ResolvedGradientStop],
    steps: u32,
) -> Vec<ResolvedGradientStop> {
    assert!(stops.len() >= 2, "a gradient needs at least two stops");
    assert!(steps >= 1, "at least one step is required");
    let two_stop_full_range = is_pp_two_stop_full_range(stops);
    (0..=steps)
        .map(|i| {
            let pos = round_emu(100_000i128 * i128::from(i), i128::from(steps)) as u32;
            sample_gradient_at(stops, pos, two_stop_full_range)
        })
        .collect()
}

/// Exactly two stops, at exactly `pos=0` and `pos=100000` -- the one
/// authored layout PowerPoint does not blend in gamma space (see
/// [`PP_TWO_STOP_WARP`]). Deliberately an exact equality test on both
/// endpoints and on the stop count: every perturbation of it that was
/// measured falls back to plain gamma-space interpolation, so widening
/// this predicate would mis-paint gradients that are currently exact.
fn is_pp_two_stop_full_range(stops: &[ResolvedGradientStop]) -> bool {
    matches!(stops, [a, b] if a.pos == 0 && b.pos == 100_000)
}

fn sample_gradient_at(
    stops: &[ResolvedGradientStop],
    pos: u32,
    two_stop_full_range: bool,
) -> ResolvedGradientStop {
    // `densify_gradient_stops` asserts `stops.len() >= 2` before ever
    // calling this, so `first`/`last` always exist in practice; degrading
    // to a defined, harmless value on an (unreachable) empty slice avoids
    // `expect`/`unwrap` in this non-test path (denied workspace-wide)
    // without a caller-facing panic that duplicates the public function's
    // own already-documented assert.
    let (Some(&first), Some(&last)) = (stops.first(), stops.last()) else {
        return ResolvedGradientStop {
            pos,
            color: ResolvedColor {
                r: 0,
                g: 0,
                b: 0,
                a: 0,
            },
        };
    };
    if pos <= first.pos {
        return ResolvedGradientStop {
            pos,
            color: first.color,
        };
    }
    if pos >= last.pos {
        return ResolvedGradientStop {
            pos,
            color: last.color,
        };
    }
    let mut bracket = None;
    for w in stops.windows(2) {
        if pos >= w[0].pos && pos <= w[1].pos {
            bracket = Some((w[0], w[1]));
            break;
        }
    }
    // `pos` is strictly within `(first.pos, last.pos)` by the two checks
    // above, so a bracketing pair always exists for a real, sorted,
    // >=2-stop input; falling back to `last`'s color keeps this branch
    // non-panicking rather than asserting an invariant already enforced
    // by the caller.
    let Some((a, b)) = bracket else {
        return ResolvedGradientStop {
            pos,
            color: last.color,
        };
    };
    if a.pos == b.pos {
        return ResolvedGradientStop {
            pos,
            color: b.color,
        };
    }
    let span = i128::from(b.pos - a.pos);
    let t_fx = round_emu(i128::from(pos - a.pos) * i128::from(FX_ONE), span);
    let ends = (
        (a.color.r, a.color.g, a.color.b),
        (b.color.r, b.color.g, b.color.b),
    );
    let (r, g, bl) = if two_stop_full_range {
        lerp_srgb8_linear_light(ends.0, ends.1, two_stop_warp_fx(t_fx))
    } else {
        lerp_srgb8_gamma(ends.0, ends.1, t_fx)
    };
    let alpha = round_emu(
        i128::from(a.color.a) * i128::from(b.pos - pos)
            + i128::from(b.color.a) * i128::from(pos - a.pos),
        span,
    )
    .clamp(0, 255) as u8;
    ResolvedGradientStop {
        pos,
        color: ResolvedColor {
            r,
            g,
            b: bl,
            a: alpha,
        },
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

    // ------------------------------------------- lerp_srgb8_linear_light

    #[test]
    fn lerp_endpoints_are_exact() {
        let a = (0x44, 0x72, 0xC4);
        let b = (0xFF, 0xFF, 0xFF);
        assert_eq!(lerp_srgb8_linear_light(a, b, 0), a);
        assert_eq!(lerp_srgb8_linear_light(a, b, FX_ONE), b);
    }

    /// spec05.tex's own gradient worked example: `a:gradFill` stops
    /// `srgbClr 4472C4` (pos 0) and `srgbClr FFFFFF` (pos 100000), sampled
    /// at `t=50000` (the midpoint) -- the spec states the result is
    /// "`A6B9E2`-class values (exact integer output pinned in the
    /// gradient vector table; the hex here is illustrative of magnitude,
    /// the vector table is normative)", but no such vector table actually
    /// exists anywhere in this repo's spec sources (confirmed by grep
    /// across `specs/*.tex` before writing this test). This module's own
    /// `linearize_fx`/`delinearize_fx` pair (the same LUT `tint`/`shade`
    /// already use, per B.7's literal linearize/lerp/delinearize
    /// formulas) deterministically computes `C0C9E4`, not `A6B9E2` --
    /// **and the discrepancy is explained, not just noted**: `A6B9E2`'s
    /// own green/blue channels (`B9`, `E2`) are *exactly* what a naive
    /// **gamma-space** average produces (`(0x72+0xFF)/2 = 0xB9`,
    /// `(0xC4+0xFF)/2 = 0xE2`, both exact; red is `0xA2` by the same
    /// naive average, one nibble off the spec's stated `0xA6`, plausibly
    /// a rounding-tiebreak variant of the same naive computation) -- the
    /// identical pattern this module's own top doc comment's flag (j)
    /// already documents for three `tint`/`shade`/`lumMod` vector-table
    /// rows: a spec-stated "linear-space" result that is actually
    /// reproducible by a naive gamma-space blend instead. Per that same
    /// established precedent (follow the verified math over an
    /// unreconciled spec illustration), this test pins the independently
    /// cross-checked value (a from-scratch PowerShell/IEEE-754-double
    /// reimplementation of the identical literal B.7 formulas agrees):
    /// `C0C9E4`.
    #[test]
    fn lerp_matches_spec05_gradient_worked_example_at_the_midpoint() {
        let a = (0x44, 0x72, 0xC4);
        let b = (0xFF, 0xFF, 0xFF);
        let mid = lerp_srgb8_linear_light(a, b, FX_ONE / 2);
        assert_eq!(format!("{:02X}{:02X}{:02X}", mid.0, mid.1, mid.2), "C0C9E4");
    }

    #[test]
    fn lerp_is_symmetric_under_endpoint_swap() {
        let a = (0x10, 0x80, 0xF0);
        let b = (0xE0, 0x20, 0x05);
        let t = FX_ONE / 3;
        assert_eq!(
            lerp_srgb8_linear_light(a, b, t),
            lerp_srgb8_linear_light(b, a, FX_ONE - t)
        );
    }

    #[test]
    fn lerp_black_to_white_is_monotonically_increasing() {
        let mut prev = (0u8, 0u8, 0u8);
        for step in 0..=16 {
            let t = FX_ONE * step / 16;
            let c = lerp_srgb8_linear_light((0, 0, 0), (255, 255, 255), t);
            assert!(c.0 >= prev.0, "step {step}: {c:?} regressed from {prev:?}");
            prev = c;
        }
        assert_eq!(prev, (255, 255, 255));
    }

    // ------------------------------------------------ densify_gradient_stops

    fn stop(pos: u32, r: u8, g: u8, b: u8) -> ResolvedGradientStop {
        ResolvedGradientStop {
            pos,
            color: ResolvedColor { r, g, b, a: 255 },
        }
    }

    #[test]
    fn densify_endpoints_match_the_authored_stops_exactly() {
        let stops = [stop(0, 0x44, 0x72, 0xC4), stop(100_000, 0xFF, 0xFF, 0xFF)];
        let dense = densify_gradient_stops(&stops, 8);
        assert_eq!(dense.len(), 9);
        assert_eq!(dense.first().unwrap().color, stops[0].color);
        assert_eq!(dense.last().unwrap().color, stops[1].color);
        assert_eq!(dense.first().unwrap().pos, 0);
        assert_eq!(dense.last().unwrap().pos, 100_000);
    }

    /// spec05.tex's gradient worked example (`4472C4 -> FFFFFF` at the
    /// midpoint, stated as `A6B9E2`) read against the *gamma-space*
    /// interpolation the PowerPoint measurement established: the spec's
    /// green and blue come out **exactly** (`0xB9`, `0xE2` are precisely
    /// the byte averages `(0x72+0xFF)/2` and `(0xC4+0xFF)/2`), and only
    /// red differs, by four levels, in the same single-channel way this
    /// module's own flag (j) already documents for three other spec-table
    /// rows. Before the measurement this module blended in linear light
    /// and produced `C0C9E4` -- all three channels away from the spec's
    /// own stated value. Pinning the gamma-space result here records that
    /// the spec's number was substantially right and the implementation
    /// was the divergence.
    #[test]
    fn spec05_gradient_worked_example_is_a_plain_gamma_space_blend() {
        let mid = lerp_srgb8_gamma((0x44, 0x72, 0xC4), (0xFF, 0xFF, 0xFF), FX_ONE / 2);
        assert_eq!(format!("{:02X}{:02X}{:02X}", mid.0, mid.1, mid.2), "A2B9E2");
    }

    #[test]
    fn gamma_lerp_endpoints_are_exact() {
        let a = (0x44, 0x72, 0xC4);
        let b = (0x01, 0xFF, 0x80);
        assert_eq!(lerp_srgb8_gamma(a, b, 0), a);
        assert_eq!(lerp_srgb8_gamma(a, b, FX_ONE), b);
        assert_eq!(lerp_srgb8_gamma(a, b, -5), a, "t below 0 clamps");
        assert_eq!(lerp_srgb8_gamma(a, b, FX_ONE * 3), b, "t above 1 clamps");
    }

    #[test]
    fn gamma_lerp_is_symmetric_under_endpoint_swap() {
        let (a, b) = ((0x10, 0x80, 0xF0), (0xE0, 0x20, 0x05));
        for step in 0..=8 {
            let t = FX_ONE * step / 8;
            assert_eq!(
                lerp_srgb8_gamma(a, b, t),
                lerp_srgb8_gamma(b, a, FX_ONE - t),
                "step {step}"
            );
        }
    }

    // --- the PowerPoint measurements these two regimes were derived from.
    //
    // Every expected value below was read out of a PNG PowerPoint itself
    // exported at 1280x720 from a probe deck of full-slide-width
    // `a:gradFill` bands at `ang="0"`, where the gradient parameter at
    // output column x is exactly (x + 0.5)/1280. They are ground truth,
    // not this implementation's own output rounded into a test.

    /// General regime (anything but two stops at exactly 0/100000):
    /// PowerPoint is plain byte interpolation, and matches **exactly**.
    /// Sampled from a `000000 -> FFFFFF` band whose stops sit at
    /// `pos=20000` and `pos=80000`, i.e. the ramp occupies columns
    /// 256..1024, so column 448 is a quarter of the way along it.
    #[test]
    fn densify_general_regime_matches_powerpoint_byte_for_byte() {
        let stops = [stop(20_000, 0, 0, 0), stop(80_000, 255, 255, 255)];
        let dense = densify_gradient_stops(&stops, 100);
        // pos 35000/50000/65000 are the ramp's own quarter/half/three-
        // quarter points; PowerPoint rendered 64 / 128 / 191 there.
        for (pos, expected) in [(35_000u32, 64u8), (50_000, 128), (65_000, 191)] {
            let idx = (pos / 1000) as usize;
            assert_eq!(dense[idx].pos, pos);
            assert_eq!(
                dense[idx].color.r, expected,
                "pos {pos}: PowerPoint renders {expected}"
            );
        }
    }

    /// Same regime, reached a different way: five evenly spaced stops
    /// whose colors are themselves the byte-linear ramp. PowerPoint
    /// rendered 32/64/96/128/160/192/224 at the eighths, so the densified
    /// ramp must too.
    #[test]
    fn densify_five_stop_ramp_matches_powerpoint_byte_for_byte() {
        let stops = [
            stop(0, 0x00, 0x00, 0x00),
            stop(25_000, 0x40, 0x40, 0x40),
            stop(50_000, 0x80, 0x80, 0x80),
            stop(75_000, 0xC0, 0xC0, 0xC0),
            stop(100_000, 0xFF, 0xFF, 0xFF),
        ];
        let dense = densify_gradient_stops(&stops, 8);
        let observed: Vec<u8> = dense.iter().map(|s| s.color.r).collect();
        assert_eq!(observed, vec![0, 32, 64, 96, 128, 160, 192, 224, 255]);
    }

    /// A three-stop ramp `0000FF / 808080 @ 50000 / FFFF00`: PowerPoint
    /// rendered red 64 / 128 / 192 at the quarters -- again exactly byte
    /// interpolation, and 41 levels away from what linear light gives.
    #[test]
    fn densify_three_stop_ramp_matches_powerpoint_byte_for_byte() {
        let stops = [
            stop(0, 0x00, 0x00, 0xFF),
            stop(50_000, 0x80, 0x80, 0x80),
            stop(100_000, 0xFF, 0xFF, 0x00),
        ];
        let dense = densify_gradient_stops(&stops, 4);
        assert_eq!(
            dense.iter().map(|s| s.color.r).collect::<Vec<_>>(),
            vec![0, 64, 128, 192, 255]
        );
    }

    /// The measured exception: exactly two stops at exactly 0 and 100000.
    /// PowerPoint rendered `0000FF -> FFFF00` as red 105 / 186 / 238 at
    /// the quarters and `808080 -> FFFFFF` as 154 / 204 / 242. Byte
    /// interpolation would give 64/128/191 and 160/191/223 -- both far
    /// outside the +/-1 level the reconstruction actually holds to.
    #[test]
    fn densify_two_stop_full_range_matches_powerpoints_own_ramp() {
        for (a, b, expected) in [
            ((0x00u8, 0x00u8, 0xFFu8), (0xFFu8, 0xFFu8, 0x00u8), [105u8, 186, 238]),
            ((0x80, 0x80, 0x80), (0xFF, 0xFF, 0xFF), [154, 204, 242]),
        ] {
            let stops = [
                ResolvedGradientStop {
                    pos: 0,
                    color: ResolvedColor { r: a.0, g: a.1, b: a.2, a: 255 },
                },
                ResolvedGradientStop {
                    pos: 100_000,
                    color: ResolvedColor { r: b.0, g: b.1, b: b.2, a: 255 },
                },
            ];
            let dense = densify_gradient_stops(&stops, 4);
            for (k, want) in expected.iter().enumerate() {
                let got = dense[k + 1].color.r;
                let delta = i32::from(got) - i32::from(*want);
                assert!(
                    delta.abs() <= 1,
                    "{a:?}->{b:?} quarter {k}: got {got}, PowerPoint renders {want}"
                );
            }
        }
    }

    /// The exception is exactly as narrow as it was measured to be:
    /// nudging either stop 1% inward, or adding a third stop, puts
    /// PowerPoint back on plain byte interpolation, so the predicate must
    /// not generalise. PowerPoint rendered the `0..99000` variant as 129
    /// at column 640 -- the byte-linear value for that ramp, not 186.
    #[test]
    fn one_percent_off_full_range_leaves_the_powerpoint_exception() {
        assert!(is_pp_two_stop_full_range(&[
            stop(0, 0, 0, 0),
            stop(100_000, 255, 255, 255)
        ]));
        for stops in [
            vec![stop(0, 0, 0, 0), stop(99_000, 255, 255, 255)],
            vec![stop(1_000, 0, 0, 0), stop(100_000, 255, 255, 255)],
            vec![stop(1_000, 0, 0, 0), stop(99_000, 255, 255, 255)],
            vec![stop(20_000, 0, 0, 0), stop(80_000, 255, 255, 255)],
            vec![
                stop(0, 0, 0, 0),
                stop(50_000, 128, 128, 128),
                stop(100_000, 255, 255, 255),
            ],
        ] {
            assert!(
                !is_pp_two_stop_full_range(&stops),
                "must not claim the exception for {:?}",
                stops.iter().map(|s| s.pos).collect::<Vec<_>>()
            );
        }
        // ...and the 0..99000 ramp really does densify byte-linearly.
        let dense = densify_gradient_stops(&[stop(0, 0, 0, 0), stop(99_000, 255, 255, 255)], 100);
        assert_eq!(dense[50].pos, 50_000);
        assert_eq!(dense[50].color.r, 129);
    }

    #[test]
    fn two_stop_warp_table_is_monotone_and_exact_at_both_ends() {
        assert_eq!(PP_TWO_STOP_WARP[0], 0);
        assert_eq!(PP_TWO_STOP_WARP[256], FX_ONE);
        for w in PP_TWO_STOP_WARP.windows(2) {
            assert!(w[1] >= w[0], "warp table must not decrease: {w:?}");
        }
        assert_eq!(two_stop_warp_fx(0), 0);
        assert_eq!(two_stop_warp_fx(FX_ONE), FX_ONE);
        assert_eq!(two_stop_warp_fx(-1), 0, "clamps below");
        assert_eq!(two_stop_warp_fx(FX_ONE * 2), FX_ONE, "clamps above");
        let mut prev = -1;
        for i in 0..=1024 {
            let s = two_stop_warp_fx(FX_ONE * i / 1024);
            assert!(s >= prev, "interpolated warp must not decrease at i={i}");
            prev = s;
        }
    }

    #[test]
    fn densify_positions_outside_the_authored_range_clamp_to_the_nearest_end_stop() {
        // Authored stops don't span the full [0, 100000] range.
        let stops = [stop(20_000, 255, 0, 0), stop(80_000, 0, 0, 255)];
        let dense = densify_gradient_stops(&stops, 10);
        assert_eq!(
            dense[0].color, stops[0].color,
            "pos=0, before the first stop, clamps to it"
        );
        assert_eq!(
            dense.last().unwrap().color,
            stops[1].color,
            "pos=100000, after the last stop, clamps to it"
        );
    }

    #[test]
    fn densify_three_stops_interpolates_within_each_segment_independently() {
        // Red -> green -> blue: a sample between stops 1/2 must only
        // ever blend red/green, never touch blue, and vice versa for the
        // second segment.
        let stops = [
            stop(0, 255, 0, 0),
            stop(50_000, 0, 255, 0),
            stop(100_000, 0, 0, 255),
        ];
        let dense = densify_gradient_stops(&stops, 4);
        assert_eq!(dense[0].color, stops[0].color);
        assert_eq!(
            dense[2].color, stops[1].color,
            "pos=50000 hits stop 2 exactly"
        );
        assert_eq!(dense[4].color, stops[2].color);
        assert_eq!(dense[1].color.b, 0, "first segment never touches blue");
        assert_eq!(dense[3].color.r, 0, "second segment never touches red");
    }

    #[test]
    fn densify_interpolates_alpha_linearly() {
        let stops = [
            ResolvedGradientStop {
                pos: 0,
                color: ResolvedColor {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 0,
                },
            },
            ResolvedGradientStop {
                pos: 100_000,
                color: ResolvedColor {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 255,
                },
            },
        ];
        let dense = densify_gradient_stops(&stops, 4);
        assert_eq!(dense[2].color.a, 128, "midpoint alpha is half of 255");
    }

    #[test]
    #[should_panic(expected = "at least two stops")]
    fn densify_panics_on_fewer_than_two_stops() {
        let stops = [stop(0, 0, 0, 0)];
        let _ = densify_gradient_stops(&stops, 4);
    }
}
