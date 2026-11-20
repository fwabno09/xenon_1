//! SPEC-04 Algorithm LR-A2 --- the color-transform pipeline (App K B.7),
//! as a pure function: base sRGB color + an ordered chain of transform
//! ops -> a final `ResolvedColor` (RGB + alpha, 8 bits per channel).
//!
//! **Scope of this module**: the *math* only (LR-A2's nine documented
//! transform ops: `alpha`/`alphaMod`/`alphaOff`, `tint`/`shade`,
//! `lumMod`/`lumOff`, `satMod`, `hueMod`, plus `a:gamma`/`a:invGamma` --
//! see the `shade` note below for why those two are implemented even
//! though B.7 does not enumerate them). Resolving *which* base color a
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
//! **`satMod` following a `tint`, now isolated -- and the modulated
//! saturation must NOT be ceilinged at 1.0 (real-corpus finding):** an
//! earlier revision of this module flagged as an open gap whether
//! PowerPoint's `satMod` takes its input in gamma or linear space when it
//! follows a `shade`/`tint` on the same base color, noting that the
//! "Box 1"/"Box 2" measurement above exercises that chain but does not
//! isolate `satMod`. `Test_Examples/pptx/poi_customGeo.pptx` isolates it.
//! Its SmartArt diagrams (slides 9, 10 and 11) fill shapes with
//! three-stop `a:gradFill`s of one accent carrying both an `a:tint` and
//! an `a:satMod` of 300%/350%, every gradient a pure bottom-to-top
//! `a:lin ang="16200000"` over a shape of known EMU extent -- so each row
//! of a PowerPoint COM export is one gradient sample at a computable
//! `pos`, and a least-squares line through each of the two `pos` segments
//! recovers the stop colors themselves (max residual 0.9 of a code value;
//! the two segments agree at the shared `pos=35000` knee to within 0.1).
//! Three base colors, nine stops:
//!
//! | deck stop | real PowerPoint | ceilinged `S` | overflowing `S` |
//! |---|---|---|---|
//! | `accent6` `F79646` tint 50000 satMod 300000 | 255, 189.8, 133.7 | 255, 209.7, 188.6 | 255, 189.9, 134.1 |
//! | `accent6` `F79646` tint 37000 satMod 300000 | 255, 208.1, 170.0 | 255, 222.5, 208.3 | 255, 207.7, 170.3 |
//! | `accent6` `F79646` tint 15000 satMod 350000 | 255, 234.8, 218.8 | 255, 242.4, 237.3 | 255, 234.9, 219.4 |
//! | `accent2` `C0504D` tint 50000 satMod 300000 | 255, 162.0, 161.0 | 255, 166.3, 165.0 | 255, 162.3, 160.8 |
//! | `accent4` `8064A2` tint 50000 satMod 300000 | 201.6, 181.1, 232.2 | 200.9, 180.5, 232.5 | *same -- no overshoot* |
//!
//! Two things fall out. **The input space is settled as gamma-HSL**, as
//! the normative text says and as this module already had it: `accent4`
//! is low-saturation enough that 300% never reaches the gamut ceiling, so
//! it isolates the arithmetic from the clamp, and it matches PowerPoint to
//! within 0.8 with `tint` left linear-light. **And the product of
//! `S * satMod` is not ceilinged at 1.0**: PowerPoint lets the chroma
//! widen past the gamut and clips the component that overshoots, which is
//! what the per-component clamp on [`hsl_to_rgb`]'s return already does.
//! Ceilinged, the four overshooting stops are off by up to 55 -- the
//! ceiling discards exactly the chroma that darkens the min component, so
//! every one of them rendered too light and too desaturated. Unceilinged,
//! all nine land within 1.4, i.e. inside the export's own 8-bit
//! quantisation. `a:satOff` keeps its own clamp: the same question for an
//! additive offset is not measured here.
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
    // `s` is floored at 0 but deliberately NOT ceilinged at `FX_ONE`:
    // `SatMod` legitimately hands this function a saturation past 1.0,
    // and real PowerPoint resolves that by letting the chroma widen past
    // the gamut and clipping the overshooting component at the end --
    // which the per-component `clamp_fx` on this function's own return
    // already does. Ceilinging `s` here instead threw that chroma away
    // and left the min component too light; see
    // `satmod_over_100_percent_overflows_the_channel_instead_of_clamping_saturation`
    // for the PowerPoint measurement. Every other caller
    // (`LumMod`/`LumOff`/`HueMod`/`HueOff`/`SatOff`) passes an `s` that
    // is already inside `[0, FX_ONE]`, so for those this is the same
    // clamp it always was.
    let s = s.max(0);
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
    /// `a:hueMod@val` -- multiply HSL hue over gamma RGB (mod 360deg).
    HueMod(i64),
    /// `a:hueOff@val` -- **add** to HSL hue over gamma RGB, wrapping at
    /// 360deg.
    ///
    /// The one op in this enum whose `val` is **not** a `ST_Percentage`:
    /// ECMA-376 20.1.2.3.18 types it `ST_Angle`, i.e. 60000ths of a
    /// degree, so it is converted to this module's milli-degree hue unit
    /// (`val / 60`) rather than fed through [`pct_to_fx`] like its
    /// `satOff`/`lumOff` siblings. Getting that wrong is not subtle: the
    /// values a real SmartArt drawing part carries run to -10.7 million.
    HueOff(i64),
    /// `a:satOff@val` -- add to HSL saturation over gamma RGB (clamped),
    /// the exact `satMod`:`lumMod` :: `satOff`:`lumOff` analogue of
    /// [`ColorTransformOp::LumOff`], and `ST_Percentage` like it.
    SatOff(i64),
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
                // `v` past `100_000` is the common case in real files
                // (SmartArt quick styles author 300%/350% routinely) and
                // the product is NOT ceilinged at `FX_ONE`: PowerPoint
                // widens the chroma past the gamut and clips the
                // component that overshoots, which `hsl_to_rgb`'s own
                // per-component `clamp_fx` does. Pinned against real
                // PowerPoint COM exports by
                // `satmod_over_100_percent_overflows_the_channel_instead_of_clamping_saturation`;
                // the no-overshoot regime is unchanged and pinned by
                // `satmod_under_the_gamut_ceiling_is_unchanged`.
                let (h, s, l) = rgb_to_hsl(r, g, b);
                let s2 = round_emu(i128::from(s) * i128::from(v), 100_000).max(0);
                (r, g, b) = hsl_to_rgb(h, s2, l);
            }
            ColorTransformOp::HueMod(v) => {
                let (h, s, l) = rgb_to_hsl(r, g, b);
                let h2 = round_emu(i128::from(h) * i128::from(v), 100_000).rem_euclid(DEG360_MILLI);
                (r, g, b) = hsl_to_rgb(h2, s, l);
            }
            ColorTransformOp::HueOff(v) => {
                // `ST_Angle` (60000ths of a degree) -> milli-degrees, the
                // unit `rgb_to_hsl` reports hue in. `hsl_to_rgb` already
                // wraps its own argument, but the wrap is done here too so
                // the running value never leaves the documented
                // `[0, 360_000)` domain.
                let (h, s, l) = rgb_to_hsl(r, g, b);
                let h2 = (h + round_emu(i128::from(v) * 1_000, 60_000)).rem_euclid(DEG360_MILLI);
                (r, g, b) = hsl_to_rgb(h2, s, l);
            }
            ColorTransformOp::SatOff(v) => {
                let (h, s, l) = rgb_to_hsl(r, g, b);
                let s2 = clamp_fx(s + pct_to_fx(v));
                (r, g, b) = hsl_to_rgb(h, s2, l);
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

/// How a gradient's stops blend into one another.
///
/// [`Srgb`](Self::Srgb) is what every gradient in the corpus does but one
/// family, and what [`lerp_srgb8_gamma`] implements: straight gamma-encoded
/// channel values, linear in position.
///
/// [`GammaSigma`](Self::GammaSigma) is the shading PowerPoint applies to the
/// legacy two-color gradients its own `.ppt` -> `.pptx` converter writes, which
/// are recognisable by an `a:gamma`/`a:invGamma` wrapper inside a stop's color
/// (`<a:gamma/><a:shade val="46275"/><a:invGamma/>` -- see
/// [`ColorTransformOp::Gamma`]). It is [`lerp_gamma_sigma8`]: blend in a
/// 2.2-power space, with the blend weight following an erf S-curve of the
/// position instead of the position itself. Each pair of adjacent stops is
/// eased on its own.
///
/// **The evidence** is the `poi_45541_Footer`/`_Header` and
/// `poi_45545_Comment` family (33 ground-truth slides), whose shared master
/// carries three such gradients of three different shapes. Against
/// PowerPoint's own export, this model and plain [`Srgb`](Self::Srgb) give,
/// as mean / max absolute error in code values:
///
/// | gradient | `GammaSigma` | `Srgb` |
/// |---|---|---|
/// | background, vertical, two stops (`0066CC` -> `002F5E`) | 0.27 / 0.8 | 8.5 / 17.8 |
/// | title banner, horizontal, two stops (`0066CC` -> `00101F`) | 0.30 / 1.1 | 20.0 / 35.7 |
/// | footer bar, horizontal, three stops | 0.30 / 0.8 | 9.7 / 19.3 |
///
/// (Each row is the gradient's widest-range channel -- blue, blue, red -- and
/// the other channels agree.) No other fixture in the corpus
/// carries `a:gamma` anywhere, and every ordinary gradient measured -- e.g.
/// `poi_backgrounds` slide 3's three-stop `tint`/`satMod` ramp -- matches
/// [`Srgb`](Self::Srgb) to within one code value, so this is a distinct mode,
/// not a correction to the common one. Which gradients select it is decided
/// by the caller (`xenon_core::theme`'s `gradient_interpolation_of`): the
/// marker above, **or a two-colour gradient** -- exactly two stops, at
/// `pos=0` and `pos=100000` -- which blends this way with no marker at all
/// (`poi_themes` slide 3's centred circle, `poi_backgrounds` slide 4's plain
/// linear fills; two more decks improve with it, none regress).
///
/// **Not applied to a translucent gradient**: the master's `Rectangle 2`
/// (`bg1` at 50% alpha to the shaded `bg1`) carries the same marker but
/// measures as plain sRGB with linearly interpolated alpha -- its upper rows
/// are *darker* than the background beneath them, which an S-curve's slow
/// start cannot produce. [`densify_gradient_stops_with`] therefore falls back
/// to [`Srgb`](Self::Srgb) when any stop is not fully opaque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientInterpolation {
    /// Plain gamma-encoded sRGB, linear in position.
    Srgb,
    /// Gamma-2.2-space blend with an erf S-curve weight.
    GammaSigma,
    /// Gamma-2.2-space blend, linear in position: [`GammaSigma`](Self::GammaSigma) without the S-curve ([`lerp_gamma22_8`]). It is what PowerPoint paints a
    /// MIRRORED two-colour gradient with when the gradient is an `a:path` one -- read off `tools/ppt-calibration/gen_gradient_law_decks.py`'s black-white-black
    /// circle, whose ring a tenth of the way from either dark end is 89 to 91 (the power law's 89.5; the S-curve's 55) and at the half-way point 186 to 187.
    Gamma22,
}

/// `sigma(i / 256)` for `i = 0..=256`, Q16.16: the S-curve weight of
/// [`GradientInterpolation::GammaSigma`],
/// `(erf(2R*u - R) - erf(-R)) / (-2 * erf(-R))` with `R = 2/sqrt(2)` -- an erf
/// over two standard deviations, normalised to run from 0 to 1 (GDI+'s
/// "sigma bell" blend at focus 1, scale 1, which is what the measured ramps
/// reproduce). Generated offline (no `erf`, no floating point at runtime --
/// the same posture as [`LINEARIZE_LUT`]) and rounded half-away-from-zero to
/// the nearest `1/65536`. Linear interpolation between adjacent entries is
/// off by at most `(1/256)^2 / 8 * max|sigma''|` ~ 1e-5 of the range.
const SIGMA_EASE_LUT: [i64; 257] = [
    0, 59, 120, 182, 247, 313, 382, 452, 525, 600, 677, 756, 838, 922, 1008, 1097, 1188, 1282,
    1379, 1478, 1579, 1684, 1791, 1901, 2014, 2130, 2248, 2370, 2495, 2623, 2754, 2888, 3025, 3166,
    3309, 3457, 3607, 3761, 3919, 4080, 4244, 4412, 4584, 4759, 4938, 5121, 5308, 5498, 5692, 5890,
    6091, 6297, 6507, 6720, 6937, 7159, 7384, 7613, 7847, 8084, 8325, 8571, 8820, 9074, 9331, 9593,
    9859, 10128, 10402, 10680, 10962, 11248, 11537, 11831, 12129, 12431, 12737, 13046, 13360,
    13677, 13998, 14323, 14652, 14984, 15320, 15660, 16003, 16350, 16701, 17054, 17411, 17772,
    18136, 18503, 18873, 19246, 19622, 20001, 20383, 20768, 21156, 21546, 21939, 22334, 22732,
    23132, 23534, 23939, 24345, 24754, 25165, 25577, 25991, 26406, 26824, 27242, 27662, 28083,
    28505, 28929, 29353, 29778, 30204, 30630, 31057, 31484, 31912, 32340, 32768, 33196, 33624,
    34052, 34479, 34906, 35332, 35758, 36183, 36607, 37031, 37453, 37874, 38294, 38712, 39130,
    39545, 39959, 40371, 40782, 41191, 41597, 42002, 42404, 42804, 43202, 43597, 43990, 44380,
    44768, 45153, 45535, 45914, 46290, 46663, 47033, 47400, 47764, 48125, 48482, 48835, 49186,
    49533, 49876, 50216, 50552, 50884, 51213, 51538, 51859, 52176, 52490, 52799, 53105, 53407,
    53705, 53999, 54288, 54574, 54856, 55134, 55408, 55677, 55943, 56205, 56462, 56716, 56965,
    57211, 57452, 57689, 57923, 58152, 58377, 58599, 58816, 59029, 59239, 59445, 59646, 59844,
    60038, 60228, 60415, 60598, 60777, 60952, 61124, 61292, 61456, 61617, 61775, 61929, 62079,
    62227, 62370, 62511, 62648, 62782, 62913, 63041, 63166, 63288, 63406, 63522, 63635, 63745,
    63852, 63957, 64058, 64157, 64254, 64348, 64439, 64528, 64614, 64698, 64780, 64859, 64936,
    65011, 65084, 65154, 65223, 65289, 65354, 65416, 65477, 65536,
];

/// `(c / 255)^2.2` for `c = 0..=255`, **Q1.30**: the decode half of
/// [`GradientInterpolation::GammaSigma`]'s blend space. A pure power law
/// rather than the sRGB curve because that fit the measured ramps better
/// (0.27 against 0.45 mean error on blue). Q1.30 rather than the Q16.16 the
/// rest of this module uses because `(1/255)^2.2` is only `5e-6`: in Q16.16
/// the two darkest codes would both round to 0 and the table would not be
/// invertible. Generated offline, rounded to the nearest `2^-30`.
const GAMMA22_LUT: [i64; 256] = [
    0, 5451, 25048, 61119, 115092, 188038, 280830, 394210, 528822, 685244, 863995, 1065554,
    1290358, 1538817, 1811312, 2108202, 2429827, 2776509, 3148553, 3546250, 3969881, 4419712,
    4896000, 5398992, 5928928, 6486038, 7070544, 7682662, 8322602, 8990567, 9686753, 10411354,
    11164555, 11946540, 12757486, 13597566, 14466950, 15365803, 16294288, 17252562, 18240782,
    19259099, 20307661, 21386616, 22496107, 23636273, 24807255, 26009186, 27242201, 28506431,
    29802005, 31129050, 32487690, 33878049, 35300247, 36754404, 38240638, 39759064, 41309797,
    42892948, 44508630, 46156951, 47838019, 49551942, 51298825, 53078771, 54891883, 56738263,
    58618011, 60531226, 62478006, 64458447, 66472646, 68520696, 70602691, 72718724, 74868887,
    77053269, 79271960, 81525050, 83812625, 86134773, 88491580, 90883130, 93309509, 95770799,
    98267083, 100798444, 103364963, 105966719, 108603793, 111276264, 113984210, 116727708,
    119506837, 122321671, 125172287, 128058759, 130981162, 133939570, 136934056, 139964693,
    143031552, 146134705, 149274223, 152450176, 155662635, 158911667, 162197343, 165519730,
    168878896, 172274908, 175707833, 179177738, 182684687, 186228747, 189809983, 193428458,
    197084236, 200777382, 204507959, 208276028, 212081653, 215924896, 219805816, 223724477,
    227680938, 231675260, 235707502, 239777725, 243885987, 248032347, 252216864, 256439595,
    260700599, 264999933, 269337653, 273713817, 278128480, 282581700, 287073531, 291604029,
    296173250, 300781247, 305428075, 310113789, 314838443, 319602089, 324404782, 329246573,
    334127517, 339047664, 344007069, 349005781, 354043853, 359121337, 364238282, 369394741,
    374590763, 379826399, 385101699, 390416713, 395771489, 401166078, 406600528, 412074889,
    417589208, 423143535, 428737916, 434372401, 440047036, 445761869, 451516948, 457312318,
    463148028, 469024123, 474940650, 480897655, 486895183, 492933281, 499011994, 505131367,
    511291445, 517492274, 523733898, 530016360, 536339707, 542703981, 549109227, 555555488,
    562042808, 568571231, 575140799, 581751555, 588403543, 595096804, 601831382, 608607319,
    615424656, 622283436, 629183701, 636125491, 643108850, 650133817, 657200434, 664308742,
    671458781, 678650593, 685884218, 693159696, 700477067, 707836371, 715237649, 722680940,
    730166283, 737693717, 745263283, 752875020, 760528965, 768225158, 775963638, 783744444,
    791567613, 799433184, 807341195, 815291685, 823284690, 831320249, 839398399, 847519177,
    855682622, 863888770, 872137659, 880429325, 888763804, 897141135, 905561353, 914024494,
    922530596, 931079694, 939671824, 948307022, 956985325, 965706768, 974471385, 983279214,
    992130289, 1001024646, 1009962319, 1018943344, 1027967755, 1037035588, 1046146876, 1055301656,
    1064499960, 1073741824,
];

// sigma(0.25) = 0.14238361399454708  sigma(0.1) = 0.033576918399376925  sigma(0.75) = 0.8576163860054529
// sum(sig) = 8421376  sum(gam) = 86101444509

/// The S-curve weight for position `t_fx` (Q16.16, clamped to `[0, FX_ONE]`),
/// by linear interpolation in [`SIGMA_EASE_LUT`].
fn sigma_ease_fx(t_fx: i64) -> i64 {
    let t_fx = clamp_fx(t_fx);
    let scaled = t_fx * 256;
    let i = (scaled / FX_ONE) as usize;
    if i >= 256 {
        return SIGMA_EASE_LUT[256];
    }
    let r = scaled - (i as i64) * FX_ONE;
    round_emu(
        i128::from(SIGMA_EASE_LUT[i]) * i128::from(FX_ONE)
            + i128::from(SIGMA_EASE_LUT[i + 1] - SIGMA_EASE_LUT[i]) * i128::from(r),
        i128::from(FX_ONE),
    )
}

/// A Q1.30 power-space value back to the nearest 8-bit code: binary search of
/// [`GAMMA22_LUT`] (strictly increasing) for the bracketing pair, then linear
/// interpolation of the code between them -- the inverse approach
/// [`delinearize_fx`] takes for the sRGB table. The chord under-reads the
/// concave true curve by at most ~0.09 of a code (worst in the darkest
/// bracket), well inside the final rounding.
fn gamma22_encode8(lin: i64) -> u8 {
    let lin = lin.clamp(0, 1 << 30);
    let (mut lo, mut hi) = (0usize, 255usize);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if GAMMA22_LUT[mid] <= lin {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (l0, l1) = (GAMMA22_LUT[lo], GAMMA22_LUT[hi]);
    let code = lo as i64 + round_emu(i128::from(lin - l0), i128::from(l1 - l0));
    code.clamp(0, 255) as u8
}

/// [`lerp_srgb8_gamma`]'s counterpart for [`GradientInterpolation::GammaSigma`]:
/// interpolate between two sRGB8 colors at position `t_fx` (Q16.16, clamped
/// to `[0, FX_ONE]`) by decoding each channel through a 2.2 power law
/// ([`GAMMA22_LUT`]), blending with the erf S-curve weight
/// ([`SIGMA_EASE_LUT`]) of `t_fx` rather than `t_fx` itself, and encoding
/// back. `t_fx = 0` returns `a` and `t_fx = FX_ONE` returns `b` exactly; a
/// channel the two colors share is returned untouched (so a constant channel
/// never drifts through the table round trip).
///
/// All integer: the tables are generated offline, so nothing here calls
/// `erf` or `pow` and the result is bit-identical on every platform.
#[must_use]
pub fn lerp_gamma_sigma8(a: (u8, u8, u8), b: (u8, u8, u8), t_fx: i64) -> (u8, u8, u8) {
    let t_fx = clamp_fx(t_fx);
    if t_fx == 0 {
        return a;
    }
    if t_fx == FX_ONE {
        return b;
    }
    let w = sigma_ease_fx(t_fx);
    let mix = |ca: u8, cb: u8| -> u8 {
        if ca == cb {
            return ca;
        }
        let la = i128::from(GAMMA22_LUT[usize::from(ca)]);
        let lb = i128::from(GAMMA22_LUT[usize::from(cb)]);
        let lin = round_emu(
            la * i128::from(FX_ONE - w) + lb * i128::from(w),
            i128::from(FX_ONE),
        );
        gamma22_encode8(lin as i64)
    };
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// [`lerp_gamma_sigma8`] without the S-curve, for [`GradientInterpolation::Gamma22`]: each channel decoded through the 2.2 power law ([`GAMMA22_LUT`]), blended
/// with `t_fx` itself (Q16.16, clamped to `[0, FX_ONE]`) and encoded back. The ends are returned exactly and a channel the two colours share is untouched.
#[must_use]
pub fn lerp_gamma22_8(a: (u8, u8, u8), b: (u8, u8, u8), t_fx: i64) -> (u8, u8, u8) {
    let t_fx = clamp_fx(t_fx);
    if t_fx == 0 {
        return a;
    }
    if t_fx == FX_ONE {
        return b;
    }
    let mix = |ca: u8, cb: u8| -> u8 {
        if ca == cb {
            return ca;
        }
        let la = i128::from(GAMMA22_LUT[usize::from(ca)]);
        let lb = i128::from(GAMMA22_LUT[usize::from(cb)]);
        let lin = round_emu(
            la * i128::from(FX_ONE - t_fx) + lb * i128::from(t_fx),
            i128::from(FX_ONE),
        );
        gamma22_encode8(lin)
    };
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// A TRANSLUCENT gradient segment the way PowerPoint paints it: three straight pieces. The colour and the alpha a third and two thirds of the way from `a` to
/// `b` are the straight blends of the two stops (each channel and the alpha on its own), and between those four nodes the PREMULTIPLIED colour and the alpha
/// run straight -- so the segment laid over any flat backdrop is three straight ramps with a kink at each third, not the smooth curve a blend of colour and
/// alpha side by side gives.
///
/// Read from `tools/ppt-calibration/gen_gradient_law_decks.py` (`report_gradient_law.py --profile`, bars 900 px long on a white slide): black at 50% to
/// opaque white has its kinks at 0.336 and 0.673 of the bar and the values 127 / 141 / 185 / 255 there (the straight blend's own 127.5 / 141.7 / 184.2 / 255),
/// opaque black to clear white has them at 0.336 and 0.669 with 0 / 142 / 227 / 255, and each half of a mirrored black-50% / white / black-50% bar at 0.333
/// and 0.671 of the half; a three-piece fit is within 0.3 to 0.4 grey levels where one smooth curve is 2.5 to 4.9 off. A segment of a three-colour
/// translucent gradient has the same two kinks. Two stops of ONE colour (a fade) are the same thing either way, and are left to the caller's plain blend.
///
/// `t_fx` is Q16.16, clamped to `[0, FX_ONE]`. All integer, like every blend here.
#[must_use]
pub fn lerp_premul_thirds8(a: ResolvedColor, b: ResolvedColor, t_fx: i64) -> ResolvedColor {
    let t_fx = clamp_fx(t_fx);
    if t_fx == 0 {
        return a;
    }
    if t_fx == FX_ONE {
        return b;
    }
    let fx = i128::from(FX_ONE);
    // which third, and how far through it
    let piece = (i128::from(t_fx) * 3 / fx).min(2);
    let within = i128::from(t_fx) * 3 - piece * fx;
    // a node's channel and alpha, three times over (so the thirds stay whole numbers)
    let node = |ca: u8, cb: u8, j: i128| i128::from(ca) * (3 - j) + i128::from(cb) * j;
    let alpha3 = |j: i128| node(a.a, b.a, j);
    let (a0, a1) = (alpha3(piece), alpha3(piece + 1));
    // the alpha along the piece, scaled by 3 * FX_ONE
    let alpha_num = a0 * (fx - within) + a1 * within;
    let channel = |ca: u8, cb: u8| -> u8 {
        if alpha_num == 0 {
            // nothing shows: the straight blend's colour, for the record
            return round_emu(
                node(ca, cb, piece) * (fx - within) + node(ca, cb, piece + 1) * within,
                3 * fx,
            )
            .clamp(0, 255) as u8;
        }
        // the premultiplied colour along the piece, scaled by 9 * FX_ONE; over the alpha (3 * FX_ONE) it is the colour times 3
        let premul =
            node(ca, cb, piece) * a0 * (fx - within) + node(ca, cb, piece + 1) * a1 * within;
        round_emu(premul, 3 * alpha_num).clamp(0, 255) as u8
    };
    ResolvedColor {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: round_emu(alpha_num, 3 * fx).clamp(0, 255) as u8,
    }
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
    densify_gradient_stops_with(stops, steps, GradientInterpolation::Srgb)
}

/// [`densify_gradient_stops`] with the blend mode named
/// ([`GradientInterpolation`]); the one-argument form is this with
/// [`GradientInterpolation::Srgb`] and is byte-identical to what it has
/// always produced.
///
/// [`GradientInterpolation::GammaSigma`] is honoured only for a fully opaque
/// stop list: any stop with `a != 255` selects [`Srgb`] instead (see that
/// variant's note -- PowerPoint's own export of a translucent legacy gradient
/// is plain sRGB). Hard steps, the clamp outside the authored range and the
/// alpha ramp are the same in both modes.
///
/// # Panics
/// As [`densify_gradient_stops`].
///
/// [`Srgb`]: GradientInterpolation::Srgb
#[must_use]
pub fn densify_gradient_stops_with(
    stops: &[ResolvedGradientStop],
    steps: u32,
    interpolation: GradientInterpolation,
) -> Vec<ResolvedGradientStop> {
    assert!(stops.len() >= 2, "a gradient needs at least two stops");
    assert!(steps >= 1, "at least one step is required");
    // either power-space blend is an opaque gradient's only
    let interpolation =
        if interpolation != GradientInterpolation::Srgb && stops.iter().any(|s| s.color.a != 255) {
            GradientInterpolation::Srgb
        } else {
            interpolation
        };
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
            out.push(sample_gradient_at(stops, pos, interpolation));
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

fn sample_gradient_at(
    stops: &[ResolvedGradientStop],
    pos: u32,
    interpolation: GradientInterpolation,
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
    let (from, to) = (
        (a.color.r, a.color.g, a.color.b),
        (b.color.r, b.color.g, b.color.b),
    );
    // a translucent segment between two different colours: PowerPoint's three straight pieces
    if (a.color.a != 255 || b.color.a != 255) && from != to {
        return ResolvedGradientStop {
            pos,
            color: lerp_premul_thirds8(a.color, b.color, t_fx),
        };
    }
    let (r, g, bl) = match interpolation {
        GradientInterpolation::Srgb => lerp_srgb8_gamma(from, to, t_fx),
        GradientInterpolation::GammaSigma => lerp_gamma_sigma8(from, to, t_fx),
        GradientInterpolation::Gamma22 => lerp_gamma22_8(from, to, t_fx),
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

    /// `hueOff`/`satOff`/`lumOff` reproduce PowerPoint's own accent
    /// cycle **exactly**, which is what pins all three units at once.
    ///
    /// `Test_Examples/pptx/poi_customGeo.pptx`'s `ppt/diagrams/
    /// drawing10.xml` is PowerPoint's own re-materialisation of a
    /// four-node SmartArt whose colour rule walks the theme's accent
    /// ramp. Every node's colour is authored as the SAME base --
    /// `<a:schemeClr val="accent5">` -- offset by a per-node
    /// `hueOff`/`satOff`/`lumOff` triple. That deck's theme is stock
    /// Office: `accent5 = 4BACC6`, `accent6 = F79646`.
    ///
    /// The fourth node's triple is `hueOff="-9933876" satOff="39811"
    /// lumOff="8628"`, and under the ECMA units (`hueOff` is `ST_Angle`,
    /// 60000ths of a degree; `satOff`/`lumOff` are `ST_Percentage`,
    /// 1000ths of a percent) it lands on `accent6` to the byte:
    /// `4BACC6` is H=192.678deg S=45.9% L=53.5%, and
    /// `-9933876 / 60000 = -165.5646deg`, `+39.811%`, `+8.628%` give
    /// H=27.11deg S=85.7% L=62.2% = `F79646`. Nothing but the right unit
    /// on all three ops reaches a theme colour on the nose, so this is a
    /// three-way unit pin, not a regression snapshot.
    #[test]
    fn hue_off_and_sat_off_walk_powerpoints_own_accent_cycle() {
        let accent5 = (0x4B, 0xAC, 0xC6);
        let c = apply_color_transforms(
            accent5,
            &[
                ColorTransformOp::HueOff(-9_933_876),
                ColorTransformOp::SatOff(39_811),
                ColorTransformOp::LumOff(8_628),
                ColorTransformOp::AlphaOff(0),
            ],
        );
        assert_eq!(hex(c), "F79646", "accent5 offset onto accent6");
        assert_eq!(c.a, 255, "a zero alphaOff leaves coverage alone");
    }

    /// A zero offset is the identity, on both new ops -- which is what
    /// makes adding them safe for the 175 `val="0"` pairs PowerPoint
    /// writes into drawing parts it has not actually recoloured.
    #[test]
    fn zero_hue_off_and_sat_off_are_the_identity() {
        for &base in &[(0x4Bu8, 0xACu8, 0xC6u8), (0, 0, 0), (255, 255, 255)] {
            let c = apply_color_transforms(
                base,
                &[ColorTransformOp::HueOff(0), ColorTransformOp::SatOff(0)],
            );
            assert_eq!((c.r, c.g, c.b), base, "zero offsets move no channel");
        }
    }

    /// `satOff` clamps rather than wrapping (a fully saturated colour
    /// cannot get more saturated), while `hueOff` wraps -- hue is
    /// circular, saturation is not.
    #[test]
    fn sat_off_clamps_and_hue_off_wraps() {
        let full = apply_color_transforms((255, 0, 0), &[ColorTransformOp::SatOff(50_000)]);
        assert_eq!(hex(full), "FF0000", "already at S=100%, clamped there");
        let wrapped =
            apply_color_transforms((255, 0, 0), &[ColorTransformOp::HueOff(360 * 60_000)]);
        assert_eq!(hex(wrapped), "FF0000", "a full turn is the identity");
        let third = apply_color_transforms((255, 0, 0), &[ColorTransformOp::HueOff(120 * 60_000)]);
        assert_eq!(hex(third), "00FF00", "+120deg from red is green");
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

    #[test]
    fn densify_midpoint_matches_the_gradient_worked_example() {
        let stops = [stop(0, 0x44, 0x72, 0xC4), stop(100_000, 0xFF, 0xFF, 0xFF)];
        // steps=2 puts one sample exactly at pos=50000, the spec's own
        // worked-example midpoint -- must match lerp_srgb8_gamma called
        // directly at t=FX_ONE/2 (the two-stop, single-segment case makes
        // this an exact cross-check, not just a sanity bound).
        let dense = densify_gradient_stops(&stops, 2);
        assert_eq!(dense[1].pos, 50_000);
        assert_eq!(hex(dense[1].color), "A2B9E2");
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

    /// **`a:satMod` past 100% must overflow the channel, not clamp the
    /// saturation.** Measured against real PowerPoint 16.0 COM exports
    /// (not this engine's own output, and not LibreOffice -- LibreOffice
    /// renders these same stops within a unit of what this engine did
    /// *before* this test existed, i.e. it is wrong here too).
    ///
    /// The fixture is `Test_Examples/pptx/poi_customGeo.pptx`'s SmartArt
    /// diagrams, whose shape fills are three-stop `a:gradFill`s of one
    /// accent carrying both an `a:tint` and an `a:satMod` of 300%/350%.
    /// Each gradient is `a:lin ang="16200000"` -- a pure bottom-to-top
    /// ramp over a shape of known EMU extent -- so every row of the
    /// export is one gradient sample at a computable `pos`, and a
    /// least-squares line through each of the two `pos` segments
    /// extrapolates the three stop colors themselves (max residual 0.9
    /// of a code value, the two segments agreeing at the shared
    /// `pos=35000` knee to within 0.1):
    ///
    /// | deck stop | PowerPoint | tint space + clamped S (what this was) |
    /// |---|---|---|
    /// | accent6 `F79646` tint 50000 satMod 300000 | 255, 189.8, 133.7 | 255, 209.7, 188.6 |
    /// | accent6 `F79646` tint 37000 satMod 300000 | 255, 208.1, 170.0 | 255, 222.5, 208.3 |
    /// | accent6 `F79646` tint 15000 satMod 350000 | 255, 234.8, 218.8 | 255, 242.4, 237.3 |
    /// | accent2 `C0504D` tint 50000 satMod 300000 | 255, 162.0, 161.0 | 255, 166.3, 165.0 |
    ///
    /// Scaling HSL saturation *without* an upper clamp -- letting the
    /// chroma widen past the gamut, overshooting the max channel, and
    /// clipping per component at the end (which [`hsl_to_rgb`] already
    /// does) -- predicts all four to within 1.4, i.e. inside the
    /// export's own 8-bit quantisation. Clamping `S` at 1.0 first, as
    /// this module did, is off by up to 55: the clamp throws away
    /// exactly the chroma that makes the min channel darker.
    ///
    /// Note what this does *not* change: `a:tint` stays linear-light.
    /// The same measurement run over `accent4` `8064A2`, whose tinted
    /// saturation never reaches 1/3 and so never overshoots at 300%,
    /// matches PowerPoint under the existing arithmetic to within 0.8 --
    /// pinned separately by
    /// [`satmod_under_the_gamut_ceiling_is_unchanged`].
    #[test]
    fn satmod_over_100_percent_overflows_the_channel_instead_of_clamping_saturation() {
        for (base, tint, sat, want) in [
            ((0xF7, 0x96, 0x46), 50_000, 300_000, "FFBE86"),
            ((0xF7, 0x96, 0x46), 37_000, 300_000, "FFD0AA"),
            ((0xF7, 0x96, 0x46), 15_000, 350_000, "FFEBDB"),
            ((0xC0, 0x50, 0x4D), 50_000, 300_000, "FFA2A1"),
        ] {
            let c = apply_color_transforms(
                base,
                &[
                    ColorTransformOp::Tint(tint),
                    ColorTransformOp::SatMod(sat),
                ],
            );
            assert_eq!(
                hex(c),
                want,
                "{base:02X?} + tint {tint} + satMod {sat}: PowerPoint's own export"
            );
        }
    }

    /// The control for
    /// [`satmod_over_100_percent_overflows_the_channel_instead_of_clamping_saturation`]:
    /// a `satMod` whose product stays inside the gamut must be
    /// untouched by the removal of the saturation clamp. `accent4`
    /// `8064A2` tinted to 50% has HSL saturation well under 1/3, so
    /// 300% of it never reaches 1.0; the same PowerPoint export
    /// measurement puts this stop at 201.6, 181.1, 232.2 and both the
    /// clamped and unclamped readings predict it to within 0.8.
    #[test]
    fn satmod_under_the_gamut_ceiling_is_unchanged() {
        let c = apply_color_transforms(
            (0x80, 0x64, 0xA2),
            &[
                ColorTransformOp::Tint(50_000),
                ColorTransformOp::SatMod(300_000),
            ],
        );
        assert_eq!(hex(c), "C9B5E8");
    }

    // ---------------------------------------- gamma + sigma interpolation

    /// Reference `erf` for the tests only (the Maclaurin series, which
    /// converges fast for `|x| <= 2`). The engine never computes one at
    /// runtime: it reads [`SIGMA_EASE_LUT`], generated offline.
    fn erf_ref(x: f64) -> f64 {
        let mut sum = 0.0;
        let mut term = x;
        for n in 0..60 {
            sum += term / f64::from(2 * n + 1);
            term *= -x * x / f64::from(n + 1);
        }
        sum * 2.0 / std::f64::consts::PI.sqrt()
    }

    /// GDI+'s sigma-bell blend at `focus = 1, scale = 1`: an erf over two
    /// standard deviations, normalised to run from 0 to 1.
    fn sigma_ref(u: f64) -> f64 {
        let r = std::f64::consts::SQRT_2;
        (erf_ref(2.0 * r * u - r) - erf_ref(-r)) / (-2.0 * erf_ref(-r))
    }

    /// The model the engine implements, in `f64`: blend in a pure 2.2
    /// power space with the sigma weight.
    fn gamma_sigma_ref(a: (u8, u8, u8), b: (u8, u8, u8), u: f64) -> [f64; 3] {
        let w = sigma_ref(u);
        let mix = |ca: u8, cb: u8| {
            let la = (f64::from(ca) / 255.0).powf(2.2);
            let lb = (f64::from(cb) / 255.0).powf(2.2);
            255.0 * (la * (1.0 - w) + lb * w).powf(1.0 / 2.2)
        };
        [mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2)]
    }

    fn near(a: (u8, u8, u8), b: (u8, u8, u8), tol: i32) -> bool {
        (i32::from(a.0) - i32::from(b.0)).abs() <= tol
            && (i32::from(a.1) - i32::from(b.1)).abs() <= tol
            && (i32::from(a.2) - i32::from(b.2)).abs() <= tol
    }

    fn rgb(c: ResolvedColor) -> (u8, u8, u8) {
        (c.r, c.g, c.b)
    }

    /// **The measured ramp.** `poi_45541_Footer`'s master background is a
    /// two-stop vertical `a:gradFill`, `bg1` (`0066CC`) to the legacy
    /// `<a:gamma/><a:shade val="46275"/><a:invGamma/>` of the same color
    /// (`002F5E`). Plain gamma-sRGB interpolation -- right for every other
    /// gradient in the corpus -- is off from PowerPoint's own export of it by
    /// up to 9 (green) and 18 (blue) code values, because PowerPoint draws
    /// these legacy two-color gradients through GDI+'s gamma-corrected,
    /// sigma-bell blend: interpolate in a 2.2-power space, with the blend
    /// weight following an erf S-curve instead of the position. The five
    /// samples below are that model's values, which agree with the export's
    /// own rows at the same positions to within one code value (blue
    /// 204/193/161/118/94 against the export's 204/192.5/161/118/94).
    #[test]
    fn gamma_sigma_reproduces_the_measured_poi_45541_background_ramp() {
        let stops = [stop(0, 0, 102, 204), stop(100_000, 0, 47, 94)];
        let dense = densify_gradient_stops_with(&stops, 4, GradientInterpolation::GammaSigma);
        let want = [
            (0, 102, 204),
            (0, 96, 193),
            (0, 80, 161),
            (0, 59, 118),
            (0, 47, 94),
        ];
        assert_eq!(dense.len(), want.len());
        for (i, (got, want)) in dense.iter().zip(want).enumerate() {
            assert!(
                near(rgb(got.color), want, 1),
                "sample {i} at pos {}: got {:?}, want {want:?}",
                got.pos,
                rgb(got.color)
            );
        }
        // And the plain interpolation is demonstrably NOT this: its midpoint
        // blue is 149, twelve code values under the export's 161.
        let plain = densify_gradient_stops_with(&stops, 4, GradientInterpolation::Srgb);
        assert_eq!(rgb(plain[2].color), (0, 75, 149));
    }

    #[test]
    fn gamma_sigma_endpoints_are_exact() {
        let a = (0x12, 0xAB, 0xF0);
        let b = (0xE0, 0x05, 0x44);
        assert_eq!(lerp_gamma_sigma8(a, b, 0), a);
        assert_eq!(lerp_gamma_sigma8(a, b, FX_ONE), b);
        assert_eq!(
            lerp_gamma_sigma8(a, a, FX_ONE / 3),
            a,
            "a == b is a constant"
        );
        // Out-of-range parameters clamp, as `lerp_srgb8_gamma` does.
        assert_eq!(lerp_gamma_sigma8(a, b, -5), a);
        assert_eq!(lerp_gamma_sigma8(a, b, FX_ONE + 5), b);
    }

    /// The fixed-point implementation must agree with the `f64` model over
    /// a grid wide enough to catch a bad table entry: five endpoint pairs
    /// (including the real banner and bar stops and a black/white pair) at
    /// 65 positions each. One code value of slack is the rounding of the
    /// integer path against the real-valued one, nothing more.
    #[test]
    fn gamma_sigma_agrees_with_the_real_valued_model_everywhere() {
        let pairs = [
            ((0, 102, 204), (0, 47, 94)),
            ((0, 102, 204), (0, 15, 31)),
            ((255, 255, 255), (0, 0, 0)),
            ((10, 200, 30), (240, 20, 200)),
            ((118, 24, 0), (255, 51, 0)),
        ];
        for (a, b) in pairs {
            for i in 0..=64 {
                let u = f64::from(i) / 64.0;
                let t_fx = i64::from(i) * (FX_ONE / 64);
                let got = lerp_gamma_sigma8(a, b, t_fx);
                let want = gamma_sigma_ref(a, b, u);
                for (g, w) in [got.0, got.1, got.2].into_iter().zip(want) {
                    assert!(
                        (f64::from(g) - w).abs() <= 1.0,
                        "{a:?}->{b:?} at u={u}: got {got:?}, model {want:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn gamma_sigma_is_symmetric_under_endpoint_swap() {
        let a = (0, 102, 204);
        let b = (0, 15, 31);
        for i in 0..=32 {
            let t_fx = i64::from(i) * (FX_ONE / 32);
            let fwd = lerp_gamma_sigma8(a, b, t_fx);
            let rev = lerp_gamma_sigma8(b, a, FX_ONE - t_fx);
            assert!(near(fwd, rev, 1), "t={i}/32: {fwd:?} vs {rev:?}");
        }
    }

    /// With three stops the easing runs **per segment** -- the symmetric
    /// bar on `poi_45541`'s master (`hlink` shaded / `hlink` / `hlink`
    /// shaded) matches PowerPoint's export to 0.3 mean that way and is off
    /// by 9.7 with a plain ramp. Positions 25000 and 75000 are the
    /// midpoints of the two segments, so both must equal the two-stop
    /// midpoint exactly.
    #[test]
    fn gamma_sigma_eases_each_segment_between_adjacent_stops() {
        let ends = (118, 24, 0);
        let mid = (255, 51, 0);
        let stops = [
            stop(0, ends.0, ends.1, ends.2),
            stop(50_000, mid.0, mid.1, mid.2),
            stop(100_000, ends.0, ends.1, ends.2),
        ];
        let dense = densify_gradient_stops_with(&stops, 4, GradientInterpolation::GammaSigma);
        assert_eq!(dense.len(), 5);
        assert_eq!(rgb(dense[2].color), mid, "the middle stop is hit exactly");
        let seg_mid = lerp_gamma_sigma8(ends, mid, FX_ONE / 2);
        assert_eq!(rgb(dense[1].color), seg_mid);
        assert_eq!(rgb(dense[3].color), seg_mid);
    }

    /// The sigma weight is only ever applied between two stops that both
    /// blend: a coincident pair is a hard step and stays one.
    #[test]
    fn gamma_sigma_keeps_hard_steps_hard() {
        let stops = [
            stop(0, 0, 0, 0),
            stop(50_000, 10, 20, 30),
            stop(50_000, 200, 210, 220),
            stop(100_000, 255, 255, 255),
        ];
        let plain = densify_gradient_stops_with(&stops, 4, GradientInterpolation::Srgb);
        let gs = densify_gradient_stops_with(&stops, 4, GradientInterpolation::GammaSigma);
        assert_eq!(
            plain.iter().map(|s| s.pos).collect::<Vec<_>>(),
            gs.iter().map(|s| s.pos).collect::<Vec<_>>(),
            "the same positions, including the spliced coincident pair"
        );
        let step: Vec<_> = gs.iter().filter(|s| s.pos == 50_000).collect();
        assert_eq!(step.len(), 2);
        assert_eq!(rgb(step[0].color), (10, 20, 30));
        assert_eq!(rgb(step[1].color), (200, 210, 220));
    }

    /// Measured, not assumed: the master band on `poi_45541`
    /// (`bg1` at 50% alpha to the shaded `bg1`) carries the same `a:gamma`
    /// marker but is plain sRGB in PowerPoint's export -- its upper rows are
    /// DARKER than the background under it, which an S-curve (slow start)
    /// cannot produce. A gradient with any translucent stop therefore
    /// falls back to the plain interpolation.
    #[test]
    fn gamma_sigma_is_not_applied_to_a_translucent_gradient() {
        let translucent = ResolvedGradientStop {
            pos: 0,
            color: ResolvedColor {
                r: 0,
                g: 102,
                b: 204,
                a: 128,
            },
        };
        let stops = [translucent, stop(100_000, 0, 63, 126)];
        let plain = densify_gradient_stops_with(&stops, 8, GradientInterpolation::Srgb);
        let gs = densify_gradient_stops_with(&stops, 8, GradientInterpolation::GammaSigma);
        assert_eq!(gs, plain);
    }

    /// [`GradientInterpolation::Gamma22`]: the 2.2-power blend with the position itself as the weight. Black to white is `255 u^(1/2.2)` -- 89.5 a tenth of the
    /// way, 186.1 at the half, 243.1 at nine tenths, which is PowerPoint's own mirrored black-white-black circle (89 to 91, 186 to 187, 243; the S-curve
    /// would be 55 a tenth of the way).
    #[test]
    fn gamma22_blends_in_the_power_space_without_the_s_curve() {
        let (k, w) = ((0, 0, 0), (255, 255, 255));
        for (tenths, want) in [
            (1, 89.5),
            (2, 122.7),
            (3, 147.5),
            (5, 186.1),
            (8, 230.4),
            (9, 243.1),
        ] {
            let got = lerp_gamma22_8(k, w, FX_ONE * tenths / 10);
            assert!(
                (f64::from(got.0) - want).abs() <= 1.0,
                "{tenths} tenths: {got:?}, the power law's {want}"
            );
            assert_eq!((got.0, got.1), (got.1, got.2), "a grey stays a grey");
            let back = lerp_gamma22_8(w, k, FX_ONE - FX_ONE * tenths / 10);
            assert!(near(got, back, 1), "the same blend from the other end");
        }
        assert_eq!(lerp_gamma22_8(k, w, 0), k);
        assert_eq!(lerp_gamma22_8(k, w, FX_ONE), w);
        assert_eq!(lerp_gamma22_8(k, w, -7), k);
        assert_eq!(lerp_gamma22_8(k, w, FX_ONE + 7), w);
        // a channel the two colours share comes back untouched
        assert_eq!(
            lerp_gamma22_8((10, 200, 30), (240, 200, 30), FX_ONE / 3).1,
            200
        );
        // the densifier takes the mode, per segment, and drops it for a translucent gradient like the eased one
        let stops = [
            stop(0, 0, 0, 0),
            stop(50_000, 255, 255, 255),
            stop(100_000, 0, 0, 0),
        ];
        let dense = densify_gradient_stops_with(&stops, 20, GradientInterpolation::Gamma22);
        assert!(
            (i32::from(dense[1].color.r) - 89).abs() <= 1,
            "{:?}",
            dense[1]
        );
        assert!(
            (i32::from(dense[19].color.r) - 89).abs() <= 1,
            "{:?}",
            dense[19]
        );
        assert_eq!(dense[10].color.r, 255);
        let mut clear = stops;
        clear[0].color.a = 128;
        assert_eq!(
            densify_gradient_stops_with(&clear, 20, GradientInterpolation::Gamma22),
            densify_gradient_stops_with(&clear, 20, GradientInterpolation::Srgb)
        );
    }

    /// PowerPoint's translucent segment is THREE STRAIGHT PIECES ([`lerp_premul_thirds8`]): laid over white, black at 50% to opaque white reads 127 / 141 /
    /// 185 / 255 at the segment's start, thirds and end in its export and runs straight between them (135, 163 and 220 at the middles of the three pieces),
    /// and opaque black to clear white reads 0 / 142 / 227 / 255 with 71, 184 and 241 between. A blend of colour and alpha side by side is a smooth curve
    /// 3 to 7 levels under those middles.
    #[test]
    fn a_translucent_segment_is_three_straight_pieces_of_premultiplied_colour() {
        let over_white = |c: ResolvedColor| {
            (f64::from(c.r) * f64::from(c.a) + 255.0 * (255.0 - f64::from(c.a))) / 255.0
        };
        let rgba = |r: u8, g: u8, b: u8, a: u8| ResolvedColor { r, g, b, a };
        for (from, to, sixths) in [
            // black at 50% to opaque white: PowerPoint's 127, 135, 141, 163, 185, 220, 255
            (
                rgba(0, 0, 0, 128),
                rgba(255, 255, 255, 255),
                [127.5, 134.6, 141.7, 163.0, 184.2, 219.6, 255.0],
            ),
            // opaque black to clear white: PowerPoint's 0, 71, 142, 184, 227, 241, 255
            (
                rgba(0, 0, 0, 255),
                rgba(255, 255, 255, 0),
                [0.0, 70.8, 141.7, 184.2, 226.7, 240.8, 255.0],
            ),
        ] {
            for (k, want) in sixths.into_iter().enumerate() {
                #[allow(clippy::cast_possible_wrap)]
                let got = lerp_premul_thirds8(from, to, FX_ONE * k as i64 / 6);
                assert!(
                    (over_white(got) - want).abs() <= 1.2,
                    "{k} sixths of {from:?} -> {to:?}: {got:?} is {} over white, PowerPoint's {want}",
                    over_white(got)
                );
            }
        }
        // the ends are the stops themselves, and the parameter is clamped
        let (a, b) = (rgba(10, 20, 30, 40), rgba(200, 150, 100, 255));
        assert_eq!(lerp_premul_thirds8(a, b, 0), a);
        assert_eq!(lerp_premul_thirds8(a, b, FX_ONE), b);
        assert_eq!(lerp_premul_thirds8(a, b, -3), a);
        assert_eq!(lerp_premul_thirds8(a, b, FX_ONE + 3), b);
        // the alpha itself runs straight from end to end
        assert_eq!(lerp_premul_thirds8(a, b, FX_ONE / 2).a, 148);
        // the densifier uses it for a translucent segment between two colours ...
        let stops = [
            ResolvedGradientStop {
                pos: 0,
                color: rgba(0, 0, 0, 128),
            },
            stop(100_000, 255, 255, 255),
        ];
        let dense = densify_gradient_stops_with(&stops, 6, GradientInterpolation::GammaSigma);
        assert!(
            (over_white(dense[3].color) - 163.0).abs() <= 1.2,
            "{:?}",
            dense[3]
        );
        // ... and leaves a FADE (one colour, two alphas) exactly as it was: the colour untouched at every sample, the alpha straight
        let fade = [
            ResolvedGradientStop {
                pos: 0,
                color: rgba(200, 30, 60, 255),
            },
            ResolvedGradientStop {
                pos: 100_000,
                color: rgba(200, 30, 60, 0),
            },
        ];
        let dense = densify_gradient_stops_with(&fade, 4, GradientInterpolation::Srgb);
        assert!(
            dense.iter().all(|s| rgb(s.color) == (200, 30, 60)),
            "{dense:?}"
        );
        assert_eq!(
            dense.iter().map(|s| s.color.a).collect::<Vec<_>>(),
            [255, 191, 128, 64, 0]
        );
        // an opaque segment of a gradient that is translucent elsewhere is the plain blend
        let mixed = [
            ResolvedGradientStop {
                pos: 0,
                color: rgba(0, 0, 0, 128),
            },
            stop(50_000, 64, 64, 64),
            stop(100_000, 255, 255, 255),
        ];
        let dense = densify_gradient_stops_with(&mixed, 4, GradientInterpolation::Srgb);
        assert_eq!(rgb(dense[3].color), (160, 160, 160));
    }

    #[test]
    fn srgb_mode_is_byte_identical_to_the_original_entry_point() {
        let stops = [
            stop(0, 0x44, 0x72, 0xC4),
            stop(40_000, 1, 2, 3),
            stop(100_000, 255, 255, 255),
        ];
        assert_eq!(
            densify_gradient_stops_with(&stops, 16, GradientInterpolation::Srgb),
            densify_gradient_stops(&stops, 16)
        );
    }

    #[test]
    fn the_sigma_and_gamma_tables_are_what_their_formulas_say() {
        assert_eq!(SIGMA_EASE_LUT[0], 0);
        assert_eq!(SIGMA_EASE_LUT[128], FX_ONE / 2);
        assert_eq!(SIGMA_EASE_LUT[256], FX_ONE);
        assert!(SIGMA_EASE_LUT.windows(2).all(|w| w[0] <= w[1]));
        for i in 0..=256 {
            assert!(
                (SIGMA_EASE_LUT[i] + SIGMA_EASE_LUT[256 - i] - FX_ONE).abs() <= 1,
                "the S-curve is point-symmetric about (1/2, 1/2): entry {i}"
            );
            let want = (sigma_ref(i as f64 / 256.0) * 65536.0).round() as i64;
            assert!((SIGMA_EASE_LUT[i] - want).abs() <= 1, "entry {i}");
        }
        assert_eq!(GAMMA22_LUT[0], 0);
        assert_eq!(GAMMA22_LUT[255], 1 << 30);
        assert!(
            GAMMA22_LUT.windows(2).all(|w| w[0] < w[1]),
            "strictly increasing"
        );
        for c in [1usize, 7, 64, 128, 200, 254] {
            let want = ((c as f64 / 255.0).powf(2.2) * f64::from(1u32 << 30)).round() as i64;
            assert!((GAMMA22_LUT[c] - want).abs() <= 1, "entry {c}");
        }
    }
}
