//! SPEC-04 Algorithm LR-A2 --- the color-transform pipeline (App K B.7),
//! as a pure function: base sRGB color + an ordered chain of transform
//! ops -> a final `ResolvedColor` (RGB + alpha, 8 bits per channel).
//!
//! **Scope of this module**: the *math* only (LR-A2's documented
//! transform ops: `alpha`/`alphaMod`/`alphaOff`, `tint`/`shade`,
//! `lumMod`/`lumOff`, `satMod`/`satOff`, `hueMod`/`hueOff`, plus
//! `a:gamma`/`a:invGamma` -- see the `shade` note below for why those two
//! are implemented even though B.7 does not enumerate them. `satOff` and
//! `hueOff` were added last, for SmartArt: a diagram varies its nodes'
//! colours by offsetting one theme slot, so those two ops are the whole
//! difference between an orange circle and a green one).
//!
//! **Watch the units**: `a:hueOff@val` is `ST_Angle` (60000ths of a
//! degree) while every other `*Off`/`*Mod` op is `ST_Percentage` (1000ths
//! of a percent). They sit side by side as sibling elements on the same
//! parent and look interchangeable; they are not.
//!
//! Resolving *which* base color a
//! `schemeClr`/`sysClr`/`prstClr` reference names (theme lookup, `clrMap`
//! indirection, `lastClr`/preset tables) is a different concern this
//! module does not own; callers resolve the base color to a plain
//! `(u8, u8, u8)` first (see `xenon_core::theme` for the read side that
//! extracts both the base color and the ordered op chain from raw XML —
//! `xenon-layout` stays a pure function of already-resolved inputs,
//! LR-INV-1, with no XML/parsing dependency).
//!
//! **`\spike` posture (SPEC-04 LR-A2, App K B.7):** `lumMod`/`lumOff`/
//! `satMod`/`hueMod` are computed in HSL over *gamma-encoded* RGB, exactly
//! as the spec's normative text states -- explicitly `\spike`-tagged in
//! the spec itself ("known divergence area[s] Office's exact behavior
//! isn't fully pinned yet").
//!
//! **`shade` and `tint` are BOTH linear-light, exactly as B.7's normative
//! text states -- and the `a:gamma`/`a:invGamma` wrapper is what made
//! `shade` *look* gamma-space (real-corpus finding, superseding an earlier
//! revision of this module that made `shade` itself gamma-space):** B.7
//! states both ops are computed in *linear* sRGB (decode via
//! [`linearize_fx`], blend, re-encode via [`delinearize_fx`]). A previous
//! investigation against `Test_Examples/pptx/poi_45541_Footer.pptx` (and
//! its siblings `poi_45541_Header.pptx`/`poi_45545_Comment.pptx`) measured
//! real PowerPoint's shaded stops fitting a direct gamma-space multiply
//! `c_out = c_in * v` and concluded `shade` itself was gamma-space. **That
//! measurement was correct; the attribution was not.** Every shaded color
//! in that fixture family's shared slideMaster1 is authored as the legacy
//! triple `<a:schemeClr val="bg1"><a:gamma/><a:shade val="46275"/>
//! <a:invGamma/></a:schemeClr>` -- the idiom PowerPoint's own
//! binary-`.ppt` -> `.pptx` converter emits to reproduce PowerPoint
//! 97-2003's gamma-space shading -- and this module previously *skipped*
//! `a:gamma`/`a:invGamma` entirely. With `Shade` linear-light and the two
//! wrapper ops implemented, that triple collapses algebraically to exactly
//! the measured multiply: `L(D(L(D(c))*v)) = L(D(c*v)) = c*v`. So that
//! fixture never discriminated between the two hypotheses -- "bare `shade`
//! is gamma-space" and "`shade` is linear-light, wrapped in
//! `gamma`/`invGamma`" predict *identical* pixels there (verified:
//! `xenon render` of `poi_45541_Footer.pptx` slide 1 is **byte-identical**
//! under both readings).
//!
//! What *does* discriminate is a **bare** `a:shade`, no wrapper, over a
//! large flat area. `Test_Examples/pptx/python-pptx_test_slides.pptx`
//! slide 1's "Box 1"/"Box 2" take `<a:fillRef idx="3">`, i.e. the stock
//! Office theme `a:fillStyleLst`'s third `a:gradFill`, whose stops are
//! plain `<a:shade val="51000"/><a:satMod val="130000"/>` on `accent1`
//! (`4F81BD`). Sampled against a real PowerPoint 16.0 COM export:
//!
//! | stop | linear-light pred | gamma-space pred | real PowerPoint |
//! |---|---|---|---|
//! | `pos=0` (shade 51%, satMod 130%) | `(43.8, 92.9, 151.8)` | `(31.9, 65.0, 104.8)` | `(44.4, 94.0, 154.0)` |
//! | `pos=100000` (shade 94%, satMod 135%) | `(57.9, 123.7, 202.6)` | `(56.2, 119.6, 195.8)` | `(58.6, 124.0, 202.4)` |
//!
//! Linear-light matches; the gamma-space reading is off by ~50/255 on blue
//! at the dark stop. Whole-slide mismatch (max-channel-diff > 20) moves
//! 2.832% -> 1.869% on that fixture, and across the 29 corpus fixtures
//! with real-PowerPoint references on hand: **3 improved, 0 regressed, 26
//! unchanged** (mean 10.351% -> 10.303%), with `poi_45541_Footer.pptx`
//! held byte-identical at 14.229%.
//!
//! `tint` was never changed by any of this:
//! `poi_table-with-different-font-colors.pptx`'s `ppt/tableStyles.xml`
//! band fills (plain `schemeClr accent1` + `tint` 20000/40000, no wrapper)
//! match real PowerPoint bit-exactly under linear-light -- consistent
//! with, rather than an exception to, the single rule above.
//!
//! Net: this module follows B.7's literal text for both ops, and the
//! real-corpus evidence is what *confirms* it rather than what overrides
//! it. [`linearize_fx`]/[`delinearize_fx`] are in `tint`'s, `shade`'s,
//! and `Gamma`/`InvGamma`'s paths.
//!
//! **Gradient-stop interpolation is NOT in that set, and that is a
//! measured result, not an oversight.** B.7's "one space decision governs
//! both" framing does not survive contact with real PowerPoint: `tint`/
//! `shade` are linear-light (above), gradient stops are plain
//! gamma-space sRGB. [`lerp_srgb8_gamma`]'s own doc comment carries the
//! PowerPoint-COM measurement that settles it (mean abs error 0.54 vs
//! 8.85 over a 605-sample real background ramp) and what it implies for
//! spec05.tex's own gradient worked example.
//!
//! **Known further gap, deliberately not chased here:** whether real
//! PowerPoint's `satMod` expects its *input* in gamma or linear space when
//! it follows a `shade`/`tint` op on the same base color (the stock
//! `<a:shade val="20000"/><a:satMod val="176000"/>` theme boilerplate) is
//! still not independently isolated. The "Box 1"/"Box 2" measurement above
//! exercises exactly that chain and fits well under the current gamma-HSL
//! `satMod`, but that is one fixture, not an isolation of `satMod` itself;
//! flagged for its own corpus investigation rather than guessed at here.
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
//! example outputs. Five match the spec's stated hex exactly; three do
//! not:
//! - `srgbClr 808080 + tint 50000` (linear): this module (and an
//!   independent double-precision recomputation) both get `CDCDCD`; the
//!   spec's table says `C0C0C0`. (`C0C0C0` *is* exactly reproducible by a
//!   naive **gamma-space** midpoint blend, `c*0.5+0.5` on the raw 0..255
//!   value with no linearization at all -- suggesting the table's own
//!   worked number may have been computed that way despite the row's
//!   "linear" label. Tempting as that reading is, though, a real corpus
//!   fixture directly falsifies applying it to this module's `tint` op --
//!   see the module docs' `tint`/`shade` note above -- so this remains an
//!   unreconciled spec-table anomaly, not a signal to change the code.)
//! - `srgbClr 808080 + shade 50000` (now gamma-space, per the module docs'
//!   note above): this module gets `404040` (`0x80 * 0.5`, the direct
//!   gamma-space multiply); the spec's table says `5A5A5A`. Neither this
//!   module's current gamma-space reading nor its prior linear-space one
//!   (`5C5C5C`) nor any other tested formula (plain gamma multiply at
//!   other roundings, gamma-2.2 power law) has ever reproduced `5A5A5A`
//!   for this row -- this module trusts the corpus-verified real-
//!   PowerPoint pixel evidence over this one already-unreproducible
//!   spec-table row.
//! - `schemeClr accent1 (4472C4) + lumMod 60000` alone: this module gets
//!   `264478`; the spec says `2A4574`. The *combined*
//!   `lumMod 40000 + lumOff 60000` vector on the same base color, and the
//!   `prstClr red + satMod 50000` vector, **both match this module's
//!   output exactly** (`B4C7E7`, `BF4040`) -- strong evidence the HSL
//!   implementation itself is correct and this one single-op row's
//!   expected value has a transcription slip, not that the general
//!   approach is wrong.
//!
//! Per this project's established precedent of following verified math
//! (hand-verified formulas, and now corpus-verified real-PowerPoint
//! pixels) over an appendix transcription (see `math.rs`'s `round_emu`
//! deviation note), this module implements the gamma-space `shade` /
//! linear-space `tint` reading and the literal HSL formulas for `lumMod`
//! et al. as given, and the test suite below pins the **independently
//! verified** values for the three rows that still don't match, not the
//! spec table's stated hex. A registry-disciplined spec edit should
//! reconcile spec04's inline vector table -- the `lumMod` row's likely
//! transcription slip, and (per the corpus evidence above) the `shade`
//! row's documented space, currently stated as "linear", should say
//! gamma-encoded; until then this is flag (j) alongside (a)-(i) in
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
    /// (`\spike`, B.7 -- corpus-verified as the correct space for this
    /// specific op; see the module docs' `tint`/`shade` note).
    Tint(i64),
    /// `a:shade@val` -- blend toward black, computed in linear sRGB
    /// (`\spike`, B.7's literal text -- corpus-verified per-pixel against
    /// real PowerPoint on a *bare* `a:shade`; see the module docs'
    /// `tint`/`shade` note, and [`ColorTransformOp::Gamma`] for why a
    /// `a:gamma`-wrapped `a:shade` looks like a gamma-space multiply).
    Shade(i64),
    /// `a:gamma` (ECMA-376 20.1.2.3.14) -- "the sRGB gamma shift of the
    /// input color": re-encodes the running value as if it were linear,
    /// i.e. [`delinearize_fx`]. Carries no `val`.
    ///
    /// Almost always seen as the legacy `<a:gamma/><a:shade val="N"/>
    /// <a:invGamma/>` triple that PowerPoint's own binary-`.ppt`->`.pptx`
    /// converter emits to reproduce PowerPoint 97-2003's gamma-space
    /// shading. Because `Shade` is linear-light, that triple algebraically
    /// collapses to a plain gamma-space multiply:
    /// `L(D(L(D(c))*v)) = L(D(c*v)) = c*v`. Implementing these two ops is
    /// what lets `Shade` stay linear-light (correct for bare `a:shade`)
    /// *without* regressing the legacy converted fixtures.
    Gamma,
    /// `a:invGamma` (ECMA-376 20.1.2.3.20) -- the inverse sRGB gamma
    /// shift, i.e. [`linearize_fx`]. Carries no `val`. See
    /// [`ColorTransformOp::Gamma`].
    InvGamma,
    /// `a:lumMod@val` -- multiply HSL lightness over gamma RGB (`\spike`).
    LumMod(i64),
    /// `a:lumOff@val` -- add to HSL lightness over gamma RGB (`\spike`,
    /// clamped).
    LumOff(i64),
    /// `a:satMod@val` -- multiply HSL saturation over gamma RGB.
    SatMod(i64),
    /// `a:satOff@val` -- add to HSL saturation over gamma RGB (`ST_Percentage`,
    /// 1000ths of a percent, signed, clamped) -- [`ColorTransformOp::LumOff`]'s
    /// exact sibling one channel over.
    SatOff(i64),
    /// `a:hueMod@val` -- multiply HSL hue over gamma RGB (mod 360deg).
    HueMod(i64),
    /// `a:hueOff@val` -- ROTATE HSL hue over gamma RGB (mod 360deg).
    ///
    /// Note the unit, which is not the one its `Off` siblings use:
    /// ECMA-376 20.1.2.3.19 types `@val` as `ST_Angle`, 60000ths of a
    /// degree, where `a:lumOff`/`a:satOff` are `ST_Percentage`. Reading it
    /// as a percentage would turn SmartArt's routine `hueOff="6533927"`
    /// into a 65-fold nonsense instead of the 108.9 degree rotation it is.
    HueOff(i64),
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
/// no linearization involved); `shade` directly on gamma-encoded RGB (no
/// linearization -- a real-corpus finding that overrides B.7's literal
/// linear-sRGB text, see the module docs' `tint`/`shade` note); `tint` in
/// linear sRGB per B.7's literal text (via [`linearize_fx`]/
/// [`delinearize_fx`] -- a *separate* real-corpus finding confirms this
/// one stays as originally implemented, see the same module-docs note);
/// `lumMod`/`lumOff`/`satMod`/`hueMod` in HSL over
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
                // Linear-light blend toward white, per B.7's literal
                // reading -- deliberately NOT the same gamma-space
                // treatment `Shade` gets just below. A second real-corpus
                // fixture (`poi_table-with-different-font-colors.pptx`'s
                // table-style band fills, plain `accent1` + `tint`
                // 20000/40000, no other ops in the chain) pixel-EXACTLY
                // matches real PowerPoint under this linear-light reading
                // (both sampled band colors bit-exact against the real
                // PowerPoint COM-exported reference) and is measurably
                // wrong under the gamma-space reading (off by 10-43 per
                // channel) -- see the module docs' "gamma-space, not
                // linear-light" note for why `Shade` still changed and
                // this arm did not: the two ops are not required to share
                // one space just because B.7 documents them adjacently,
                // and real PowerPoint's own behavior, checked directly,
                // is the tiebreaker over an a-priori symmetry assumption.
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
                // Gamma-space blend toward black -- *not* linear-light --
                // per the real-corpus fidelity evidence in the module
                // docs' "gamma-space, not linear-light" note above: real
                // PowerPoint's rendered output matches a direct blend of
                // the already gamma-encoded channel byte, the same space
                // `alpha`/`alphaMod`/`alphaOff` above already operate in.
                // (`Tint`, just above, stays linear-light -- see its own
                // comment for the separate corpus evidence on that op.)
                let apply = |c: i64| -> i64 {
                    let lin = linearize_fx(c);
                    let blended = round_emu(i128::from(lin) * i128::from(v), 100_000);
                    clamp_fx(delinearize_fx(clamp_fx(blended)))
                };
                r = apply(r);
                g = apply(g);
                b = apply(b);
            }
            ColorTransformOp::Gamma => {
                // ECMA-376 20.1.2.3.14 "sRGB gamma shift": re-encode the
                // running value as if it were linear-light.
                r = clamp_fx(delinearize_fx(clamp_fx(r)));
                g = clamp_fx(delinearize_fx(clamp_fx(g)));
                b = clamp_fx(delinearize_fx(clamp_fx(b)));
            }
            ColorTransformOp::InvGamma => {
                // ECMA-376 20.1.2.3.20, the exact inverse of `Gamma`.
                r = clamp_fx(linearize_fx(clamp_fx(r)));
                g = clamp_fx(linearize_fx(clamp_fx(g)));
                b = clamp_fx(linearize_fx(clamp_fx(b)));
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
            ColorTransformOp::SatOff(v) => {
                let (h, s, l) = rgb_to_hsl(r, g, b);
                let s2 = clamp_fx(s + pct_to_fx(v));
                (r, g, b) = hsl_to_rgb(h, s2, l);
            }
            ColorTransformOp::HueMod(v) => {
                let (h, s, l) = rgb_to_hsl(r, g, b);
                let h2 = round_emu(i128::from(h) * i128::from(v), 100_000).rem_euclid(DEG360_MILLI);
                (r, g, b) = hsl_to_rgb(h2, s, l);
            }
            ColorTransformOp::HueOff(v) => {
                let (h, s, l) = rgb_to_hsl(r, g, b);
                // `@val` is 60000ths of a degree; `h` is milli-degrees.
                let h2 = (h + round_emu(i128::from(v), 60)).rem_euclid(DEG360_MILLI);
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

/// Interpolate between two sRGB8 gradient-stop colors at parameter
/// `t_fx` (Q16.16, clamped to `[0, FX_ONE]`) **in gamma-encoded sRGB**,
/// i.e. straight on the 8-bit channel values, no linearize/delinearize
/// round trip. `t_fx = 0` returns `a` exactly, `t_fx = FX_ONE` returns
/// `b` exactly (pinned by [`tests::lerp_endpoints_are_exact`]).
///
/// **This resolves the `\spike` this module's own top doc comment left
/// open ("gradient-stop interpolation, a separate, still
/// not-independently-verified question"), and it resolves it AGAINST the
/// space `tint`/`shade` use.** B.7's "one space decision governs both"
/// framing turns out not to hold: `tint`/`shade` are linear-light (that
/// stands, measured), gradient stops are not.
///
/// **The measurement** (real PowerPoint 16.0 COM export, not this
/// engine's own output and not LibreOffice's): `Test_Examples/pptx/
/// lo_oox_Scene3d_cropped_image.pptx`'s slideMaster1 background is a
/// four-stop `a:gradFill` (`pos` 0 / 51000 / 62000 / 100000,
/// `a:lin ang="5400000"` — a pure top-to-bottom ramp, so every one of
/// the 605 rows of the exported PNG is one gradient sample at a known
/// `pos`). Taking the four stop colors from the export itself at those
/// four rows and predicting all 605 rows both ways:
///
/// | interpolation space | mean abs err vs PowerPoint | max |
/// |---|---|---|
/// | gamma sRGB (this function) | **0.54** | **1.89** |
/// | linear light (what this was) | 8.85 | 29.50 |
///
/// 0.54 is at the level of the export's own 8-bit quantisation; 29.50 is
/// a visible band. LibreOffice Impress renders that same background to
/// within 0.51 mean of PowerPoint, independently agreeing.
///
/// **This also vindicates spec05.tex's worked example, which an earlier
/// revision of this module overrode.** The spec states the midpoint of
/// stops `4472C4`/`FFFFFF` is "`A6B9E2`-class"; the linear-light
/// computation gives `C0C9E4`, and the override reasoned that the
/// recomputed formula beat an unreconciled illustration. But `A6B9E2`'s
/// green and blue are *exactly* the gamma-space average
/// (`(0x72+0xFF)/2 = 0xB9`, `(0xC4+0xFF)/2 = 0xE2`) and red is `0xA2` by
/// that same average — two channels exact, one a nibble off in the
/// spec's own prose. The arithmetic in that override was right; the
/// space it was performed in was not. See
/// [`tests::lerp_gradient_midpoint_is_the_gamma_space_average`].
///
/// Rounding is [`round_emu`]'s half-away-from-zero, per channel, one
/// rounding site — so the result stays exactly symmetric under swapping
/// the endpoints and complementing `t_fx`
/// ([`tests::lerp_is_symmetric_under_endpoint_swap`]).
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

/// Interpolate two sRGB8 colors at `t_fx` **in linear light** -- decode
/// both endpoints with [`linearize_fx`], lerp, re-encode with
/// [`delinearize_fx`]. `t_fx = 0` returns `a` exactly and `t_fx = FX_ONE`
/// returns `b` exactly (both endpoints round-trip losslessly).
///
/// This is [`lerp_srgb8_gamma`]'s sibling, reached **only** on
/// PowerPoint's two-colour gradient path -- see [`two_stop_ease_fx`] for
/// the measurement that says which gradients take which path. Every
/// gradient with three or more stops still interpolates in gamma space.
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

/// PowerPoint's own two-colour-gradient ease, as a 65-entry Q16.16 table
/// sampled from the Gaussian-integral ("sigma bell") S-curve
/// `erf((t - 0.5) / (s * sqrt(2)))` renormalised to hit exactly 0 and 1 at
/// the ends, `s = 0.25253`. Generated offline by
/// `scratchpad/dg/fit_sigma.py`, so nothing here needs floating point at
/// runtime -- the same posture [`LINEARIZE_LUT`] already takes.
const TWO_STOP_EASE_LUT: [i64; 65] = [
    0, 254, 541, 862, 1221, 1620, 2063, 2553, 3091, 3682, 4326, 5028, 5788, 6608, 7490, 8436, 9444,
    10517, 11653, 12851, 14111, 15429, 16805, 18234, 19713, 21238, 22805, 24408, 26042, 27701,
    29379, 31070, 32768, 34466, 36157, 37835, 39494, 41128, 42731, 44298, 45823, 47302, 48731,
    50107, 51425, 52685, 53883, 55019, 56092, 57100, 58046, 58928, 59748, 60508, 61210, 61854,
    62445, 62983, 63473, 63916, 64315, 64674, 64995, 65282, 65536,
];

/// Ease a gradient parameter the way real PowerPoint eases a **two-colour
/// gradient** -- one authored with exactly two stops spanning the full
/// `[0, 100000]` range. `t_fx` and the result are Q16.16 in
/// `[0, FX_ONE]`; `0` and `FX_ONE` map to themselves exactly.
///
/// **This is not a general property of gradients, and the distinction is
/// measured rather than assumed.** Real PowerPoint 16.0, COM-exported
/// probe decks (`scratchpad/dg/gradprobe.py`, `gradprobe2.py` -- twelve
/// full-bleed gradient rectangles, so every pixel row of the export is one
/// gradient sample at a known `pos`):
///
/// | authored gradient | PowerPoint's ramp | err of a plain gamma lerp |
/// |---|---|---|
/// | 2 stops, pos 0 and 100000 | eased, in **linear light** | up to 60.03 |
/// | the same ramp + a stop at 50000 | straight gamma lerp | 0.90 |
/// | 2 stops, pos 25000 / 75000 | straight gamma lerp | 0.85 |
/// | 4 stops (`lo_oox_Scene3d_pureImage`) | straight gamma lerp | 0.76 / 1.18 / 1.26 |
///
/// So [`lerp_srgb8_gamma`] remains exactly right for every gradient with
/// three or more stops, and for two stops that do not span the full range
/// -- the result `fb91016` landed, re-verified here and left undisturbed.
/// The two-colour case is a separate PowerPoint code path, and it is why
/// `poi_45545_Comment`'s whole-slide background bowed away from PowerPoint
/// by up to 18/255 while both of its stop colours resolved exactly.
///
/// **Linear light is what makes it a single curve.** Recovering the
/// implied interpolation fraction from two probes sharing no colours
/// (`0066CC`->`002F5E` and `000000`->`FFFFFF`) gives curves agreeing to
/// **max 0.021** when the fraction is read in linear light, and
/// disagreeing by **0.36** read in gamma space.
///
/// **Accuracy**, 8-bit vs PowerPoint's own export over six full-span
/// two-stop probes -- three of which (`FF0000`->`00FF00`,
/// `202020`->`E0E0E0`, `4472C4`->`FFFFFF`) took no part in fitting `s`:
///
/// | probe | this ease | plain gamma lerp |
/// |---|---|---|
/// | `0066CC`->`002F5E` | max 1.62 | max 17.83 |
/// | `202020`->`E0E0E0` | max 2.35 | max 39.87 |
/// | `4472C4`->`FFFFFF` | max 3.03 | max 35.10 |
/// | `000000`->`FFFFFF` | max 8.80 | max 60.03 |
///
/// The black/white extremes keep the largest residual because recovering a
/// linear-light fraction from an 8-bit export is most sensitive there, not
/// because the curve bends differently.
#[must_use]
pub fn two_stop_ease_fx(t_fx: i64) -> i64 {
    let t_fx = clamp_fx(t_fx);
    // 64 equal intervals over [0, FX_ONE]: pick the bracketing pair and
    // interpolate linearly with the remainder. Exact at both ends, and
    // monotone throughout because the table itself is monotone.
    let scaled = t_fx * 64;
    let idx = (scaled / FX_ONE) as usize;
    if idx >= 64 {
        return TWO_STOP_EASE_LUT[64];
    }
    let frac = scaled % FX_ONE;
    let lo = TWO_STOP_EASE_LUT[idx];
    let hi = TWO_STOP_EASE_LUT[idx + 1];
    lo + round_emu(i128::from(hi - lo) * i128::from(frac), i128::from(FX_ONE))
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
/// full `[0, 100000]` `pos` range (plus one spliced-in coincident pair
/// per authored hard step -- see the dedicated paragraph below), each
/// sample's color computed via
/// [`lerp_srgb8_gamma`] between its bracketing pair of authored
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
/// **Hard steps (coincident `pos`) survive the resampling.** Uniform
/// point sampling on its own cannot represent a discontinuity: two stops
/// sharing one `pos` (see [`hard_steps`]) would land between two adjacent
/// LUT samples and get smeared by the backend's own stop-to-stop
/// interpolation into a `100000 / steps`-wide ramp -- a visible band
/// where the author asked for a clean edge. So every such run is spliced
/// into the output verbatim as its own coincident pair
/// ([`push_hard_step`]), and the uniform sample that would have landed on
/// it is dropped as redundant. A gradient with no coincident positions
/// takes the plain uniform ladder unchanged, exactly as this function has
/// always emitted it.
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
    let runs = hard_steps(stops);
    let mut out = Vec::with_capacity(
        usize::try_from(steps)
            .unwrap_or(0)
            .saturating_add(1)
            .saturating_add(runs.len().saturating_mul(2)),
    );
    let mut next_run = 0usize;
    for i in 0..=steps {
        let pos = round_emu(100_000i128 * i128::from(i), i128::from(steps)) as u32;
        // Every hard step at or before this sample's own position is
        // emitted first, keeping `out` non-decreasing in `pos`.
        let mut sample_is_redundant = false;
        while let Some(&run) = runs.get(next_run) {
            if run.0 > pos {
                break;
            }
            sample_is_redundant |= run.0 == pos;
            push_hard_step(&mut out, run);
            next_run += 1;
        }
        if !sample_is_redundant {
            out.push(sample_gradient_at(stops, pos));
        }
    }
    // Hard steps authored beyond `100000` (non-conformant, but real files
    // do it) never match a sample position; flush them rather than drop
    // them silently.
    while let Some(&run) = runs.get(next_run) {
        push_hard_step(&mut out, run);
        next_run += 1;
    }
    out
}

/// Every **hard step** in an authored stop list: a run of two or more
/// stops sharing one `pos`. ECMA-376's `a:gsLst` places no distinctness
/// requirement on `a:gs@pos`, and real decks use coincident stops
/// deliberately to author a *discontinuity* rather than a blend --
/// everything strictly before `pos` takes the run's **first** stop's
/// color, everything at and after it the run's **last** stop's (any stop
/// between those two occupies zero width and is therefore invisible,
/// which is why a 3+-stop run collapses to just its outer pair).
///
/// Returned as `(pos, before_color, at_and_after_color)` per run, in the
/// order the runs occur. Document order is what decides which color wins
/// on each side, so the caller's sort must be **stable** (every call site
/// uses `sort_by_key`, which is): an unstable sort could swap the two
/// sides of a step and make output non-deterministic, breaking LR-INV-2's
/// byte-identical-PNG guarantee.
///
/// Only *adjacent* equal positions group, so an unsorted list (illegal
/// per this module's own caller contract, but never a reason to abort)
/// yields a merely-incomplete answer rather than a panic -- REL-REQ-5.
fn hard_steps(stops: &[ResolvedGradientStop]) -> Vec<(u32, ResolvedColor, ResolvedColor)> {
    let mut runs = Vec::new();
    let mut i = 0usize;
    while let Some(&start) = stops.get(i) {
        let mut last = i;
        while stops.get(last + 1).is_some_and(|s| s.pos == start.pos) {
            last += 1;
        }
        if let Some(&end) = stops.get(last).filter(|_| last > i) {
            runs.push((start.pos, start.color, end.color));
        }
        i = last + 1;
    }
    runs
}

/// Emit one [`hard_steps`] run as the coincident LUT pair that reproduces
/// its discontinuity, **clipped to the `[0, 100000]` gradient domain**: a
/// step at `0` has no "before" side of positive width, and a step at
/// `100000` no "at and after" side, so each boundary case collapses to
/// the single one-sided limit that the shape can actually show.
///
/// Emitting the collapsed side anyway would be a real rendering error,
/// not merely a redundant stop, because the backend pads with the
/// *outermost* stop's own color for every sample outside the domain --
/// and for an `a:path` radial fill that outside-the-domain region is a
/// large visible area (every pixel farther from the focus than the last
/// ring), not a hairline. Both boundary cases are pinned against real
/// PowerPoint's own rendering of
/// `Test_Examples/pptx/poi_minimal-gradient-fill-issue.pptx`, whose
/// `pos="0"`-twice shapes render as a flat sheet of the *second* stop's
/// color and whose `pos="100000"`-twice shapes as a flat sheet of the
/// *first* stop's, with no trace of the other anywhere in either.
fn push_hard_step(
    out: &mut Vec<ResolvedGradientStop>,
    (pos, before, at_and_after): (u32, ResolvedColor, ResolvedColor),
) {
    if pos > 0 {
        out.push(ResolvedGradientStop {
            pos: pos.min(100_000),
            color: before,
        });
    }
    if pos < 100_000 {
        out.push(ResolvedGradientStop {
            pos,
            color: at_and_after,
        });
    }
}

fn sample_gradient_at(stops: &[ResolvedGradientStop], pos: u32) -> ResolvedGradientStop {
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
    let t_raw = round_emu(i128::from(pos - a.pos) * i128::from(FX_ONE), span);
    // A gradient authored as exactly two FULLY OPAQUE stops spanning the
    // full range takes PowerPoint's own two-colour path: the parameter is
    // eased and the colours interpolate in linear light. Everything else
    // -- three or more stops, two stops that do not span the range, or a
    // stop carrying any transparency -- is the straight gamma-space lerp,
    // which is what PowerPoint measurably does. See `two_stop_ease_fx`.
    //
    // The opacity condition is measured, not defensive: `gradprobe4.pptx`
    // draws one gradient three ways over white. Opaque `01C3CC`->`7D2AE7`
    // is eased (eased max 8.47 vs a gamma lerp's 30.06); the same colours
    // with `a:alpha val="75000"` on the far stop are NOT (gamma max 1.92
    // vs an eased 28.05), and neither are they with `rotWithShape="1"`,
    // an `<a:tileRect/>` and `ang="2700000"` added. A translucent stop is
    // enough to put PowerPoint back on its general path. Two stops that
    // are equally translucent are untested, and fall here to the general
    // path -- the conservative side, since that is what shipped before.
    let two_colour = stops.len() == 2
        && first.pos == 0
        && last.pos == 100_000
        && first.color.a == 255
        && last.color.a == 255;
    let t_fx = if two_colour {
        two_stop_ease_fx(t_raw)
    } else {
        t_raw
    };
    let (r, g, bl) = if two_colour {
        lerp_srgb8_linear_light(
            (a.color.r, a.color.g, a.color.b),
            (b.color.r, b.color.g, b.color.b),
            t_fx,
        )
    } else {
        lerp_srgb8_gamma(
            (a.color.r, a.color.g, a.color.b),
            (b.color.r, b.color.g, b.color.b),
            t_fx,
        )
    };
    // Alpha does NOT take the ease, on any path -- measured, not assumed.
    // `scratchpad/dg/gradprobe3.pptx` fades a solid colour from opaque to
    // transparent over an opaque white backdrop, so its export reads the
    // alpha ramp back directly; PowerPoint's own alpha comes out linear in
    // `pos` to within 0.005 across the whole ramp (0.8745 vs 0.8743 at
    // t=0.126, 0.4980 vs 0.4993 at the midpoint) while its colour over the
    // same span is eased. So alpha keeps the plain position-space form
    // this function has always used, and stays linear percent -- only the
    // RGB channels go through the linear-light space.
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
        // space formula gets CDCDCD, matching this module exactly. A
        // gamma-space reading would reproduce the spec table's C0C0C0
        // exactly (tempting -- see the module docs' `tint`/`shade` note's
        // speculation on why) but a *different* real corpus fixture
        // (`poi_table-with-different-font-colors.pptx`'s table-style band
        // fills, plain accent1 + tint 20000/40000) pixel-exactly matches
        // real PowerPoint under this module's linear-space reading and is
        // measurably wrong under gamma-space -- so this module keeps the
        // linear-space reading and this row stays an unreconciled
        // spec-table anomaly, not a signal to change the code; see the
        // module docs' discrepancy note (flag (j)).
        let c = apply_color_transforms((0x80, 0x80, 0x80), &[ColorTransformOp::Tint(50_000)]);
        assert_eq!(hex(c), "CDCDCD");
    }

    #[test]
    fn vector_srgb_808080_shade_50000_diverges_from_spec_table() {
        // spec04's table says 5A5A5A for this row. Under B.7's literal
        // linear-light reading -- which this module implements, and which
        // real PowerPoint's own pixels confirm for a *bare* `a:shade`
        // (see the module docs' `tint`/`shade` note) -- this row computes
        // 5C5C5C, two levels off the table. Under the gamma-space reading
        // this module briefly carried it computed 404040 (the direct
        // multiply 0x80 * 50%), which is further from the table's value,
        // not closer. No tested formula (linear-light, plain gamma
        // multiply at various roundings, gamma-2.2 power law) has ever
        // reproduced 5A5A5A exactly for this one row, so it stays flagged
        // as an unreconciled spec-table discrepancy; see the module docs'
        // discrepancy note (flag (j)).
        let c = apply_color_transforms((0x80, 0x80, 0x80), &[ColorTransformOp::Shade(50_000)]);
        assert_eq!(hex(c), "5C5C5C");
    }

    // --------------------------------------- a:gamma / a:invGamma
    //
    // Real-corpus vectors from `Test_Examples/pptx/poi_45541_Footer.pptx`,
    // whose slideMaster1 authors every shaded stop as the legacy triple
    // `<a:gamma/><a:shade val="N"/><a:invGamma/>` that PowerPoint's own
    // binary-.ppt -> .pptx converter emits.

    #[test]
    fn gamma_and_inv_gamma_round_trip_to_the_input_color() {
        // They are exact inverses, so the pair with nothing between them
        // must be a no-op (up to the LUT's own 8-bit re-quantization).
        for base in [(0x00, 0x66, 0xCC), (0x4F, 0x81, 0xBD), (0xFF, 0xFF, 0xFF)] {
            let c = apply_color_transforms(
                base,
                &[ColorTransformOp::Gamma, ColorTransformOp::InvGamma],
            );
            assert!(
                i32::from(c.r).abs_diff(i32::from(base.0)) <= 1
                    && i32::from(c.g).abs_diff(i32::from(base.1)) <= 1
                    && i32::from(c.b).abs_diff(i32::from(base.2)) <= 1,
                "gamma+invGamma must round-trip {base:?}, got {:?}",
                (c.r, c.g, c.b)
            );
        }
    }

    #[test]
    fn gamma_wrapped_shade_collapses_to_a_gamma_space_multiply() {
        // `L(D(L(D(c))*v)) = L(D(c*v)) = c*v`: the wrapper turns the
        // linear-light `Shade` into a direct multiply on the gamma-encoded
        // byte. This is master "Rectangle 5"'s own chain (bg1 -> clrMap
        // bg1=dk2 -> 0066CC, shade 15294); real PowerPoint's own COM
        // export measures (0, 16.2, 31.4) at that shape's shaded end,
        // against this predicted (0, 16, 31).
        let c = apply_color_transforms(
            (0x00, 0x66, 0xCC),
            &[
                ColorTransformOp::Gamma,
                ColorTransformOp::Shade(15_294),
                ColorTransformOp::InvGamma,
            ],
        );
        assert_eq!((c.r, c.g, c.b), (0x00, 16, 31));

        // ...and the same master's background-gradient stop, val=46275.
        let c = apply_color_transforms(
            (0x00, 0x66, 0xCC),
            &[
                ColorTransformOp::Gamma,
                ColorTransformOp::Shade(46_275),
                ColorTransformOp::InvGamma,
            ],
        );
        assert_eq!((c.r, c.g, c.b), (0x00, 0x2F, 0x5E));
    }

    #[test]
    fn bare_shade_is_linear_light_not_the_wrapped_multiply() {
        // The discriminating case: the *same* percentage without the
        // wrapper must NOT collapse to c*v. Real PowerPoint confirms the
        // linear-light branch per-pixel on python-pptx_test_slides.pptx's
        // theme fillStyleLst[3] stops (measured (44.4, 94.0, 154.0) vs a
        // linear-light prediction of (43.8, 92.9, 151.8), against
        // (31.9, 65.0, 104.8) for a gamma-space multiply).
        let bare = apply_color_transforms((0x00, 0x66, 0xCC), &[ColorTransformOp::Shade(15_294)]);
        let wrapped = apply_color_transforms(
            (0x00, 0x66, 0xCC),
            &[
                ColorTransformOp::Gamma,
                ColorTransformOp::Shade(15_294),
                ColorTransformOp::InvGamma,
            ],
        );
        assert_ne!((bare.r, bare.g, bare.b), (wrapped.r, wrapped.g, wrapped.b));
        assert_eq!((bare.r, bare.g, bare.b), (0x00, 39, 86));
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

    /// `poi_smartart-simple.pptx`'s third circle, resolved end to end:
    /// theme `accent4` = `FFC000` carrying the exact `a:hueOff`/`a:satOff`/
    /// `a:lumOff`/`a:alpha` chain its `ppt/diagrams/drawing1.xml` authors.
    ///
    /// This is pinned against PowerPoint's own pixel, not against this
    /// implementation: composited over the white slide, `(63,225,155)` at
    /// alpha 128 gives `(159,240,205)`, and that is byte-for-byte what
    /// PowerPoint's PNG export has at that pixel. The value was also
    /// derived independently (float HSL, outside this crate) before the
    /// code was run, and agreed on all three channels.
    ///
    /// The unit is the trap. `a:hueOff` is `ST_Angle` -- 60000ths of a
    /// degree -- while `a:lumOff`/`a:satOff` beside it are `ST_Percentage`.
    /// `6533927` is a 108.9-degree rotation, which is what turns this
    /// orange into PowerPoint's mint green. Read as a percentage it would
    /// be 65x, and the assertion below would land nowhere near green.
    #[test]
    fn hue_off_rotates_hue_by_an_angle_not_a_percentage() {
        let c = apply_color_transforms(
            (0xFF, 0xC0, 0x00),
            &[
                ColorTransformOp::HueOff(6_533_927),
                ColorTransformOp::SatOff(-27_185),
                ColorTransformOp::LumOff(6_405),
                ColorTransformOp::Alpha(50_004),
            ],
        );
        assert_eq!((c.r, c.g, c.b, c.a), (63, 225, 155, 128));
        assert!(
            c.g > c.r && c.g > c.b,
            "green must dominate: an orange rotated 108.9 degrees is green"
        );
    }

    #[test]
    fn sat_off_is_lum_offs_sibling_one_channel_over() {
        // Fully saturated red, saturation pulled down 50 percentage
        // points: hue and lightness unchanged, so it desaturates toward
        // mid grey rather than darkening or shifting hue.
        let c = apply_color_transforms((255, 0, 0), &[ColorTransformOp::SatOff(-50_000)]);
        assert!(c.r > c.g && c.g == c.b, "still red-hued, still neutral G=B");
        assert!(
            c.g > 0 && c.r < 255,
            "desaturated: the channels have moved toward each other"
        );
        // A positive offset on an already-saturated colour is a no-op
        // (clamped), not an overflow.
        assert_eq!(
            apply_color_transforms((255, 0, 0), &[ColorTransformOp::SatOff(50_000)]),
            apply_color_transforms((255, 0, 0), &[]),
        );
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

    // -------------------------------------------------- lerp_srgb8_gamma

    #[test]
    fn lerp_endpoints_are_exact() {
        let a = (0x44, 0x72, 0xC4);
        let b = (0xFF, 0xFF, 0xFF);
        assert_eq!(lerp_srgb8_gamma(a, b, 0), a);
        assert_eq!(lerp_srgb8_gamma(a, b, FX_ONE), b);
    }

    /// The gradient ramp real PowerPoint drew, sampled straight off its
    /// own COM export of `Test_Examples/pptx/
    /// lo_oox_Scene3d_cropped_image.pptx` — the fixture whose slideMaster
    /// background is a four-stop top-to-bottom `a:gradFill`, so each row
    /// of the 605-row export is one gradient sample at a known `pos`.
    ///
    /// The four stop colours here are PowerPoint's own exported pixels at
    /// the four authored `pos` values (0 / 51000 / 62000 / 100000), and
    /// the expected mid-segment colours are PowerPoint's own exported
    /// pixels at those rows — **not** this engine's output and not
    /// LibreOffice's. Tolerance 2/255 covers the half-row sampling error
    /// in reading a stop colour off a rasterised ramp.
    ///
    /// Under the linear-light interpolation this module used before, the
    /// third sample came out 178 instead of 159 — a 19/255 miss, and the
    /// reason this fixture's whole background was off.
    #[test]
    fn lerp_matches_real_powerpoints_own_background_ramp() {
        // (pos_lo, colour_lo, pos_hi, colour_hi, pos_sample, expected)
        let cases: &[(u32, (u8, u8, u8), u32, (u8, u8, u8), u32, (u8, u8, u8))] = &[
            (0, (171, 192, 228), 51_000, (246, 248, 252), 13_200, (191, 207, 234)),
            (0, (171, 192, 228), 51_000, (246, 248, 252), 33_100, (220, 228, 244)),
            (62_000, (222, 237, 212), 100_000, (84, 130, 54), 79_500, (159, 188, 140)),
            (62_000, (222, 237, 212), 100_000, (84, 130, 54), 92_700, (111, 151, 84)),
        ];
        for &(p0, c0, p1, c1, p, want) in cases {
            let t_fx = round_emu(i128::from(p - p0) * i128::from(FX_ONE), i128::from(p1 - p0));
            let got = lerp_srgb8_gamma(c0, c1, t_fx);
            let d = [
                i32::from(got.0) - i32::from(want.0),
                i32::from(got.1) - i32::from(want.1),
                i32::from(got.2) - i32::from(want.2),
            ];
            assert!(
                d.iter().all(|v| v.abs() <= 2),
                "pos {p}: got {got:?}, PowerPoint has {want:?} (delta {d:?})"
            );
        }
    }

    /// spec05.tex's own gradient worked example: `a:gradFill` stops
    /// `srgbClr 4472C4` (pos 0) and `srgbClr FFFFFF` (pos 100000),
    /// sampled at `t=50000`. The spec states the result is "`A6B9E2`-
    /// class values (exact integer output pinned in the gradient vector
    /// table; the hex here is illustrative of magnitude, the vector
    /// table is normative)", and no such vector table exists anywhere in
    /// this repo's spec sources (confirmed by grep across `specs/*.tex`).
    ///
    /// An earlier revision of this module pinned `C0C9E4` here instead --
    /// the value B.7's literal linearize/lerp/delinearize formulas give
    /// -- reasoning that recomputed math beats an unreconciled
    /// illustration. That reasoning had the arithmetic right and the
    /// *space* wrong. `A6B9E2`'s green and blue are exactly the
    /// gamma-space average (`(0x72+0xFF)/2 = 0xB9`, `(0xC4+0xFF)/2 =
    /// 0xE2`), red is `0xA2` by that same average (the spec's `0xA6` is
    /// one nibble off its own two exact channels), and real PowerPoint's
    /// own gradient ramps are gamma-space to within 0.54/255 -- see
    /// [`lerp_gradient_midpoint_is_the_gamma_space_average`]'s sibling
    /// [`lerp_matches_real_powerpoints_own_background_ramp`] for the
    /// measurement. So the illustration was substantially right and this
    /// test now pins what both it and PowerPoint agree on.
    #[test]
    fn lerp_gradient_midpoint_is_the_gamma_space_average() {
        let a = (0x44, 0x72, 0xC4);
        let b = (0xFF, 0xFF, 0xFF);
        let mid = lerp_srgb8_gamma(a, b, FX_ONE / 2);
        assert_eq!(format!("{:02X}{:02X}{:02X}", mid.0, mid.1, mid.2), "A2B9E2");
    }

    #[test]
    fn lerp_is_symmetric_under_endpoint_swap() {
        let a = (0x10, 0x80, 0xF0);
        let b = (0xE0, 0x20, 0x05);
        let t = FX_ONE / 3;
        assert_eq!(
            lerp_srgb8_gamma(a, b, t),
            lerp_srgb8_gamma(b, a, FX_ONE - t)
        );
    }

    #[test]
    fn lerp_black_to_white_is_monotonically_increasing() {
        let mut prev = (0u8, 0u8, 0u8);
        for step in 0..=16 {
            let t = FX_ONE * step / 16;
            let c = lerp_srgb8_gamma((0, 0, 0), (255, 255, 255), t);
            assert!(c.0 >= prev.0, "step {step}: {c:?} regressed from {prev:?}");
            prev = c;
        }
        assert_eq!(prev, (255, 255, 255));
    }

    // ------------------------------------------------- two-colour ramps

    #[test]
    fn two_stop_ease_pins_its_endpoints_and_stays_monotone() {
        assert_eq!(two_stop_ease_fx(0), 0);
        assert_eq!(two_stop_ease_fx(FX_ONE), FX_ONE);
        assert_eq!(two_stop_ease_fx(-5), 0);
        assert_eq!(two_stop_ease_fx(FX_ONE + 5), FX_ONE);
        let mut prev = 0;
        for i in 0..=512 {
            let e = two_stop_ease_fx(round_emu(i128::from(i) * i128::from(FX_ONE), 512));
            assert!(e >= prev, "step {i}: {e} regressed from {prev}");
            assert!((0..=FX_ONE).contains(&e), "step {i}: {e} out of range");
            prev = e;
        }
    }

    /// PowerPoint's own two-colour ramps, sampled straight off COM exports
    /// of `scratchpad/dg/gradprobe.pptx` -- full-bleed rectangles filled
    /// with a two-stop `a:gradFill` at `pos` 0 and 100000, so every pixel
    /// row of the 720-row export is one gradient sample at a known `pos`.
    /// The expected colours are **PowerPoint's own exported pixels**, not
    /// this engine's output and not LibreOffice's.
    ///
    /// A straight gamma-space lerp -- which is exactly right for every
    /// gradient with three or more stops -- misses these by up to 17.8
    /// (`0066CC`->`002F5E`) and 60.0 (`000000`->`FFFFFF`). Closing that
    /// gap is the whole point of [`two_stop_ease_fx`]. Tolerance 3/255
    /// covers the ease's own fit residual plus the half-row sampling error
    /// in reading a ramp off a raster.
    #[test]
    fn two_colour_gradient_matches_real_powerpoints_own_ramp() {
        let cases: [((u8, u8, u8), (u8, u8, u8), [(u32, (u8, u8, u8)); 7]); 2] = [
            (
                (0x00, 0x66, 0xCC),
                (0x00, 0x2F, 0x5E),
                [
                    (12_569, (0, 100, 200)),
                    (25_069, (0, 96, 193)),
                    (37_569, (0, 90, 180)),
                    (50_069, (0, 81, 161)),
                    (62_569, (0, 69, 138)),
                    (75_069, (0, 59, 118)),
                    (87_569, (0, 51, 103)),
                ],
            ),
            (
                (0x00, 0x00, 0x00),
                (0xFF, 0xFF, 0xFF),
                [
                    (12_569, (63, 63, 63)),
                    (25_069, (105, 105, 105)),
                    (37_569, (147, 147, 147)),
                    (50_069, (186, 186, 186)),
                    (62_569, (217, 217, 217)),
                    (75_069, (238, 238, 238)),
                    (87_569, (250, 250, 250)),
                ],
            ),
        ];
        for (a, b, samples) in cases {
            for (pos, want) in samples {
                let t_fx = round_emu(i128::from(pos) * i128::from(FX_ONE), 100_000);
                let got = lerp_srgb8_linear_light(a, b, two_stop_ease_fx(t_fx));
                let off = |x: u8, y: u8| (i32::from(x) - i32::from(y)).abs();
                assert!(
                    off(got.0, want.0) <= 3 && off(got.1, want.1) <= 3 && off(got.2, want.2) <= 3,
                    "pos {pos}: got {got:?}, PowerPoint drew {want:?}"
                );
            }
        }
    }

    /// The ease is confined to the two-colour path. Adding a third stop --
    /// even one sitting exactly on the straight gamma line -- is a
    /// gradient real PowerPoint renders as a plain gamma lerp (measured at
    /// max 0.90/255 on `gradprobe.pptx`'s own fourth slide), so the
    /// midpoint must land back on the gamma average.
    #[test]
    fn a_third_stop_turns_the_ease_off() {
        let a = stop(0, 0x00, 0x66, 0xCC);
        let b = stop(100_000, 0x00, 0x2F, 0x5E);
        let mid = stop(50_000, 0x00, 0x4B, 0x95);

        let two = densify_gradient_stops(&[a, b], 4);
        let three = densify_gradient_stops(&[a, mid, b], 4);
        let at = |v: &[ResolvedGradientStop], pos: u32| {
            v.iter().find(|s| s.pos == pos).expect("sample").color
        };

        // Three stops: the plain gamma average, which is `mid` itself.
        assert_eq!((at(&three, 50_000).g, at(&three, 50_000).b), (0x4B, 0x95));
        // Two stops: PowerPoint's own export reads 161 here, well above
        // the 149 a gamma lerp would give.
        assert_eq!(at(&two, 50_000).b, 161);
        // Both endpoints stay exact either way.
        assert_eq!((at(&two, 0).g, at(&two, 0).b), (0x66, 0xCC));
        assert_eq!((at(&two, 100_000).g, at(&two, 100_000).b), (0x2F, 0x5E));
    }

    /// Two stops that do not span the full range are *not* the two-colour
    /// case: `gradprobe2.pptx`'s fourth slide authors the same colours at
    /// `pos` 25000/75000 and PowerPoint draws a straight gamma lerp there,
    /// matched to max 0.85/255.
    #[test]
    fn two_inset_stops_are_not_the_two_colour_case() {
        let dense = densify_gradient_stops(
            &[stop(25_000, 0x00, 0x66, 0xCC), stop(75_000, 0x00, 0x2F, 0x5E)],
            4,
        );
        let mid = dense.iter().find(|s| s.pos == 50_000).expect("midpoint");
        // The gamma average of CC and 5E is 0x95; the eased linear-light
        // value would be 0xA1.
        assert_eq!((mid.color.g, mid.color.b), (0x4B, 0x95));
    }

    /// A translucent stop puts PowerPoint back on its general path.
    /// `scratchpad/dg/gradprobe4.pptx` draws `01C3CC`->`7D2AE7` over white
    /// three ways: opaque it is eased (eased max 8.47 vs a gamma lerp's
    /// 30.06); with `a:alpha val="75000"` on the far stop the gamma lerp
    /// wins instead (max 1.92 vs an eased 28.05), and still does with
    /// `rotWithShape="1"`, `<a:tileRect/>` and `ang="2700000"` added.
    ///
    /// This is the rule that keeps `poi_smartart-simple` -- whose diagram
    /// shapes author exactly that translucent gradient -- from moving.
    #[test]
    fn a_translucent_stop_turns_the_ease_off() {
        let opaque = [
            stop(0, 0x01, 0xC3, 0xCC),
            stop(100_000, 0x7D, 0x2A, 0xE7),
        ];
        let mut translucent = opaque;
        translucent[1].color.a = 191; // a:alpha val="75000"

        let mid_of = |s: &[ResolvedGradientStop]| {
            densify_gradient_stops(s, 4)
                .into_iter()
                .find(|x| x.pos == 50_000)
                .expect("midpoint")
                .color
        };
        let o = mid_of(&opaque);
        let t = mid_of(&translucent);

        // Opaque: eased, and PowerPoint's own export of exactly this
        // gradient reads (91, 144, 218) at the midpoint row. The gamma
        // average would be (63, 119, 218) -- 28 off on red.
        for (got, want) in [(o.r, 91u8), (o.g, 144), (o.b, 218)] {
            assert!(
                (i32::from(got) - i32::from(want)).abs() <= 3,
                "opaque midpoint {o:?} should match PowerPoint's (91,144,218)"
            );
        }
        // Translucent: the plain gamma average of 01 and 7D is 0x3F,
        // of C3 and 2A is 0x77, of CC and E7 is 0xDA.
        assert_eq!((t.r, t.g, t.b), (0x3F, 0x77, 0xDA));
        // ...and alpha itself is linear either way (measured, gradprobe3).
        assert_eq!(t.a, 223);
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

    /// spec05.tex's own gradient worked example -- stops `4472C4` and
    /// `FFFFFF` -- measured against **real PowerPoint** instead of against
    /// the spec's prose.
    ///
    /// `scratchpad/dg/gradprobe2.pptx`'s third slide is exactly this
    /// gradient: two stops, `pos` 0 and 100000, `a:lin ang="5400000"`,
    /// full-bleed. PowerPoint's own COM export reads **`BFC8E4`** at the
    /// midpoint row, and walks `4472C4` / `597DC7` / `7891CE` / `9CACD8` /
    /// `BFC8E4` / `DBE0EF` / `EFF1F8` / `FAFBFD` / `FFFFFF` across the
    /// eighths.
    ///
    /// That is the linear-light average (`C0C9E4`), **not** the gamma-space
    /// average (`A2B9E2`) this test previously pinned. The earlier pin was
    /// reasoned from the spec's "`A6B9E2`-class" illustration rather than
    /// from an export, and a two-colour gradient is precisely the case
    /// where PowerPoint does not use the gamma-space lerp -- see
    /// [`two_stop_ease_fx`]. A gamma lerp misses this ramp by up to 35/255.
    /// The spec's own worked example is not wrong about the *arithmetic*;
    /// it is describing the general stop-interpolation rule, which still
    /// governs every three-or-more-stop gradient.
    #[test]
    fn densify_midpoint_matches_real_powerpoints_worked_example_ramp() {
        let stops = [stop(0, 0x44, 0x72, 0xC4), stop(100_000, 0xFF, 0xFF, 0xFF)];
        // steps=2 puts one sample exactly at pos=50000.
        let dense = densify_gradient_stops(&stops, 2);
        assert_eq!(dense[1].pos, 50_000);
        assert_eq!(hex(dense[1].color), "C0C9E4");
        // ...and that is within 1/255 per channel of PowerPoint's own
        // exported pixel at that row.
        let pairs: [(u8, u8); 3] = [(0xC0, 0xBF), (0xC9, 0xC8), (0xE4, 0xE4)];
        for (got, want) in pairs {
            assert!((i32::from(got) - i32::from(want)).abs() <= 1);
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

    // ------------------------------------------ hard steps (coincident pos)
    //
    // Ground truth for every boundary case below is real PowerPoint 16.0's
    // own rendering of Test_Examples/pptx/poi_minimal-gradient-fill-issue
    // .pptx, a deliberate torture-test grid of six degenerate gradients
    // (linear and radial, each with both stops at pos 0, at 50000, and at
    // 100000). See `push_hard_step`'s own doc comment.

    /// A gradient with no coincident positions must come out of the
    /// densifier as exactly the plain uniform ladder it always has --
    /// the hard-step splice is strictly additive, never a change to the
    /// ordinary smooth-gradient path (which real goldens depend on).
    #[test]
    fn densify_without_coincident_stops_emits_only_the_uniform_ladder() {
        let stops = [
            stop(0, 255, 0, 0),
            stop(60_000, 0, 255, 0),
            stop(100_000, 0, 0, 255),
        ];
        let dense = densify_gradient_stops(&stops, 8);
        assert_eq!(dense.len(), 9, "steps + 1 samples, nothing spliced in");
        let positions: Vec<u32> = dense.iter().map(|s| s.pos).collect();
        assert_eq!(
            positions,
            vec![0, 12_500, 25_000, 37_500, 50_000, 62_500, 75_000, 87_500, 100_000]
        );
    }

    /// The confirmed bug: two stops sharing `pos=50000` author a hard
    /// step, and uniform point sampling alone smears it into a
    /// `100000/steps`-wide ramp. The densified list must instead carry a
    /// genuine coincident pair at 50000 -- A on the low side, B at and
    /// above -- with no intermediate blend anywhere.
    #[test]
    fn densify_coincident_stops_at_the_midpoint_emit_a_real_hard_step() {
        let a = stop(50_000, 0x41, 0x44, 0x48);
        let b = stop(50_000, 0x51, 0x7C, 0xFC);
        let dense = densify_gradient_stops(&[a, b], 4);
        let got: Vec<(u32, String)> = dense.iter().map(|s| (s.pos, hex(s.color))).collect();
        assert_eq!(
            got,
            vec![
                (0, "414448".to_string()),
                (25_000, "414448".to_string()),
                (50_000, "414448".to_string()),
                (50_000, "517CFC".to_string()),
                (75_000, "517CFC".to_string()),
                (100_000, "517CFC".to_string()),
            ],
            "one coincident pair at 50000, and not a single blended sample"
        );
    }

    /// A hard step at `pos=0` has no "before" side of positive width:
    /// real PowerPoint renders such a shape as a flat sheet of the
    /// *second* stop's color, with no trace of the first. Emitting the
    /// collapsed side anyway would tint the padded region.
    #[test]
    fn densify_coincident_stops_at_zero_collapse_to_the_after_color() {
        let a = stop(0, 0x41, 0x44, 0x48);
        let b = stop(0, 0x51, 0x7C, 0xFC);
        let dense = densify_gradient_stops(&[a, b], 4);
        assert_eq!(dense.len(), 5, "the dropped side leaves the ladder length");
        for s in &dense {
            assert_eq!(hex(s.color), "517CFC", "every sample is the after-color");
        }
    }

    /// The mirror image: a hard step at `pos=100000` has no "at and
    /// after" side of positive width, and real PowerPoint renders it as a
    /// flat sheet of the *first* stop's color. This case matters most --
    /// the backend pads beyond the last stop, and for a radial fill that
    /// padded region is a large visible area, so emitting the collapsed
    /// side here would repaint most of the shape.
    #[test]
    fn densify_coincident_stops_at_one_collapse_to_the_before_color() {
        let a = stop(100_000, 0x41, 0x44, 0x48);
        let b = stop(100_000, 0x51, 0x7C, 0xFC);
        let dense = densify_gradient_stops(&[a, b], 4);
        assert_eq!(dense.len(), 5);
        for s in &dense {
            assert_eq!(hex(s.color), "414448", "every sample is the before-color");
        }
    }

    /// Three-plus coincident stops are legal; the middle one occupies
    /// zero width and must simply never appear, without panicking.
    #[test]
    fn densify_three_coincident_stops_keep_only_the_outer_pair() {
        let stops = [
            stop(0, 255, 255, 255),
            stop(50_000, 255, 0, 0),
            stop(50_000, 0, 255, 0),
            stop(50_000, 0, 0, 255),
            stop(100_000, 0, 0, 0),
        ];
        let dense = densify_gradient_stops(&stops, 4);
        let at_step: Vec<String> = dense
            .iter()
            .filter(|s| s.pos == 50_000)
            .map(|s| hex(s.color))
            .collect();
        assert_eq!(
            at_step,
            vec!["FF0000".to_string(), "0000FF".to_string()],
            "the run's outer pair only -- the zero-width middle stop is invisible"
        );
        assert!(
            dense.iter().all(|s| hex(s.color) != "00FF00"),
            "the middle coincident stop must not reach any sample"
        );
    }

    /// A hard step whose `pos` falls between two uniform sample
    /// positions still has to be spliced in at the right place, leaving
    /// the emitted `pos` sequence non-decreasing (the backend's own
    /// shader requires monotonic stops).
    #[test]
    fn densify_hard_step_between_samples_splices_in_monotonically() {
        let stops = [
            stop(0, 255, 255, 255),
            stop(30_000, 255, 0, 0),
            stop(30_000, 0, 0, 255),
            stop(100_000, 0, 0, 0),
        ];
        let dense = densify_gradient_stops(&stops, 4);
        let positions: Vec<u32> = dense.iter().map(|s| s.pos).collect();
        assert_eq!(
            positions,
            vec![0, 25_000, 30_000, 30_000, 50_000, 75_000, 100_000],
            "the pair lands between the 25000 and 50000 samples"
        );
        assert!(
            positions.windows(2).all(|w| w[0] <= w[1]),
            "emitted stop positions stay non-decreasing"
        );
    }

    /// One side of the confirmed-bug fixture's own step carries
    /// `<a:alpha val="80000"/>`. A hard step must carry each side's own
    /// resolved alpha through verbatim -- never blend them, never force
    /// either side opaque.
    #[test]
    fn densify_hard_step_preserves_each_side_own_alpha() {
        let translucent = ResolvedGradientStop {
            pos: 50_000,
            color: ResolvedColor {
                r: 0x41,
                g: 0x44,
                b: 0x48,
                a: 204,
            },
        };
        let opaque = stop(50_000, 0x51, 0x7C, 0xFC);
        let dense = densify_gradient_stops(&[translucent, opaque], 4);
        let alphas: Vec<u8> = dense
            .iter()
            .filter(|s| s.pos == 50_000)
            .map(|s| s.color.a)
            .collect();
        assert_eq!(alphas, vec![204, 255], "each side keeps its own alpha");
        assert!(
            dense.iter().all(|s| s.color.a == 204 || s.color.a == 255),
            "no sample anywhere blends the two alphas"
        );
    }

    /// Stops handed over out of ascending order violate this module's
    /// caller contract, but must still never panic (REL-REQ-5). The
    /// answer degrades (only adjacent ties group into a run); it does not
    /// abort, and it stays deterministic.
    #[test]
    fn densify_unsorted_stops_do_not_panic_and_stay_deterministic() {
        let stops = [
            stop(100_000, 0, 0, 0),
            stop(50_000, 255, 0, 0),
            stop(0, 255, 255, 255),
            stop(50_000, 0, 0, 255),
        ];
        let first = densify_gradient_stops(&stops, 4);
        let second = densify_gradient_stops(&stops, 4);
        assert!(!first.is_empty());
        assert_eq!(first, second, "same input, same output, every time");
    }

    /// A hard step authored past the legal `100000` ceiling (real files
    /// do it) must be clamped into the domain rather than dropped or
    /// allowed to break the non-decreasing `pos` sequence.
    #[test]
    fn densify_out_of_range_hard_step_clamps_into_the_domain() {
        let stops = [
            stop(0, 255, 255, 255),
            stop(140_000, 255, 0, 0),
            stop(140_000, 0, 0, 255),
        ];
        let dense = densify_gradient_stops(&stops, 4);
        let positions: Vec<u32> = dense.iter().map(|s| s.pos).collect();
        assert!(
            positions.windows(2).all(|w| w[0] <= w[1]),
            "positions stay non-decreasing: {positions:?}"
        );
        assert!(
            positions.iter().all(|&p| p <= 100_000),
            "no emitted position escapes the domain: {positions:?}"
        );
    }
}
