//! App K B.9's shape-guide formula evaluator — the one evaluator every
//! preset and every `a:custGeom` shares.
//!
//! B.9 is explicit that presets must not be hardcoded: ECMA-376 ships
//! `presetShapeDefinitions.xml` giving every shape as guide formulas plus
//! path ops, so the formula language is implemented **once** and all of
//! them fall out. This module is that language. It does not read XML and
//! it does not know what a shape is: it evaluates
//! `<a:gd name="…" fmla="…"/>` lists against a `w`/`h` box and answers
//! coordinate lookups. Callers ([`crate::geometry`]'s consumers in
//! `xenon_core::shape_kind`) do the XML and the path building.
//!
//! **All arithmetic is i64**, per B.9 and the workspace's own "integer
//! EMU everywhere, no `f32`/`f64` on any geometry-affecting path" rule
//! (CLAUDE.md). Intermediate products widen to `i128` so `*/ a b c`
//! cannot overflow before its divide — the same posture
//! [`crate::math::round_emu`] already takes.
//!
//! **Angles are 60000ths of a degree** and trigonometry goes through
//! [`crate::affine::sincos_60kdeg`], B.6's compiled-in fixed-point table
//! — never `libm`. That is a determinism requirement, not a preference:
//! the engine's output must be bit-identical across platforms, and
//! `f64::sin` is not.
//!
//! **Scope, disclosed.** A census of every `fmla` in a real
//! `presetShapeDefinitions.xml` and in
//! `Test_Examples/pptx/lo_sd_cshapes.pptx` (3922 and 3910 formulas
//! respectively, both counts verified against the raw number of `fmla="`
//! attributes so nothing was silently dropped) finds **seventeen**
//! distinct ops. **All seventeen are implemented here**, in three
//! families that differ in how much trigonometry they actually need:
//!
//! * `sat2`/`cat2` are `a·sin(atan2(c,b))` and `a·cos(atan2(c,b))` — the
//!   sine and cosine *of* an arctangent, which never need the angle
//!   itself. They reduce exactly to `a·c/√(b²+c²)` and `a·b/√(b²+c²)`,
//!   i.e. to [`isqrt_i128`], so they are implemented in closed form with
//!   no trigonometry and no platform-dependent rounding at all.
//! * `sin`/`cos`/`tan` read [`crate::affine::sincos_60kdeg`] directly.
//! * **`at2` is a true `atan2`** producing an angle, and it is the one
//!   op with no closed form that avoids the angle. It is answered by
//!   *inverting* the same pinned table — a binary search plus one
//!   integer interpolation, see [`atan2_60k`] — so it introduces no
//!   second trig source and no `libm` call.
//!
//! **Why `at2` was worth implementing when it was**, measured rather
//! than asserted: it is used 113 times in `presetShapeDefinitions.xml`,
//! and in `lo_sd_cshapes` 16 of 186 shapes use it — but **15 of those 16
//! also contain `arcTo`/`cubicBezTo`/`quadBezTo`**, so while those curve
//! ops were unimplemented `at2` was the *sole* blocker for exactly one
//! shape and correctly deferred. Landing `a:arcTo` inverted that: `at2`
//! became the binding constraint on the other fifteen, and on the
//! `custGeom` half of `Test_Examples/pptx/lo_oox_tdf144742_funnel.pptx`,
//! whose `da = at2 t1 t2` gates its whole guide list. (An earlier
//! revision of this comment claimed `at2`, `sat2` and `cat2` had *zero*
//! uses. That was wrong — it came from a census regex whose character
//! class omitted digits, so every op with a digit in its name failed to
//! match and was dropped rather than counted.)

use crate::affine::{sincos_60kdeg, FX_ONE};

/// A resolved guide table: `(name, value)` in **insertion order**, which
/// is document order for an `a:gdLst`.
///
/// Deliberately a `Vec`, not a `HashMap`: this crate forbids hash-map
/// iteration order from reaching any output (CLAUDE.md), and guide lists
/// are short (the largest preset in the reference file has well under a
/// hundred entries), so a linear reverse scan is both simpler and
/// faster than hashing. Reverse, because ECMA lets a later `a:gd`
/// redefine an earlier name and the later definition wins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Guides {
    entries: Vec<(String, i64)>,
}

impl Guides {
    /// The built-in guides B.9 lists, derived from the shape's own box.
    ///
    /// `w`/`h` are the shape extent in EMU; every other built-in is a
    /// pure function of them. `cd2`..`cd8` are circle fractions in
    /// 60000ths of a degree (`cd2` = 180°, `cd4` = 90°, `cd8` = 45°),
    /// which is why they are angle-valued while the rest are lengths.
    #[must_use]
    pub fn with_builtins(w: i64, h: i64) -> Guides {
        let mut g = Guides::default();
        let ss = w.min(h);
        let ls = w.max(h);
        g.push("w", w);
        g.push("h", h);
        g.push("ss", ss);
        g.push("ls", ls);
        // Edges. `l`/`t` are the box origin, `r`/`b` its far corner.
        g.push("l", 0);
        g.push("t", 0);
        g.push("r", w);
        g.push("b", h);
        // Centers.
        g.push("hc", w / 2);
        g.push("vc", h / 2);
        // wd2..wd10, hd2..hd10, ssd2..ssd32, lsd2..lsd4 — plain integer
        // fractions of the corresponding built-in. ECMA writes these as
        // `wdN` = w/N; truncating division matches the reference
        // implementation's own integer arithmetic.
        for n in 2..=10i64 {
            g.push(&format!("wd{n}"), w / n);
            g.push(&format!("hd{n}"), h / n);
        }
        for n in [2i64, 4, 6, 8, 16, 32] {
            g.push(&format!("ssd{n}"), ss / n);
        }
        for n in [2i64, 4] {
            g.push(&format!("lsd{n}"), ls / n);
        }
        // `wd32` is in ECMA's built-in list but not in the `wd2..wd10`
        // run above, and it is the ONE name in that list this table was
        // missing -- checked by differencing the two rather than by
        // eyeballing them. Not a rounding of `wd10`: an undefined guide
        // name fails the *whole shape*, so the three shapes in
        // `Test_Examples/pptx/lo_sd_cshapes.pptx` that name it --
        // `ribbon`, `ribbon2` and `leftRightRibbon`, whose fold depth is
        // `w/32` -- fell back to their bounding boxes entirely.
        //
        // With this the catalogue has **no** unresolvable operand names
        // left: differencing every `a:pt`/`a:arcTo` operand in
        // `lo_sd_cshapes.pptx` against the union of this table and each
        // shape's own `a:gdLst` now comes back empty.
        g.push("wd32", w / 32);
        // Circle fractions, 60000ths of a degree over a 360° = 21600000
        // circle.
        for n in [2i64, 4, 8] {
            g.push(&format!("cd{n}"), 21_600_000 / n);
        }
        // ECMA's built-in angle list is not just `cdN` -- it also names
        // the **multiples** `3cd4`, `3cd8`, `5cd8` and `7cd8`. Leaving
        // them out is not a missing convenience: an undefined guide name
        // fails the *whole shape*, and `3cd4` (270 degrees) alone is
        // referenced 292 times by 166 shapes in
        // `Test_Examples/pptx/lo_sd_cshapes.pptx`.
        //
        // The gap stayed invisible until `a:arcTo` landed, because these
        // four are angle constants and nothing but an arc consumes an
        // angle. Implementing arcTo turned "the evaluator is missing four
        // built-ins" from latent into the binding constraint on 166
        // shapes.
        for (num, den) in [(3i64, 4i64), (3, 8), (5, 8), (7, 8)] {
            g.push(&format!("{num}cd{den}"), 21_600_000 * num / den);
        }
        g
    }

    fn push(&mut self, name: &str, value: i64) {
        self.entries.push((name.to_string(), value));
    }

    /// Define (or redefine) a guide. A later definition shadows an
    /// earlier one of the same name, matching ECMA's own last-wins rule
    /// for `a:avLst` overriding `a:gdLst` defaults.
    pub fn set(&mut self, name: &str, value: i64) {
        self.push(name, value);
    }

    /// Look a guide up by name, newest definition first. `None` for an
    /// unknown name — callers treat that as "this shape's geometry does
    /// not resolve", never as zero.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<i64> {
        self.entries
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, v)| *v)
    }

    /// Resolve one operand: either a literal integer or a guide name.
    ///
    /// ECMA allows both forms anywhere an operand appears
    /// (`*/ w 1 2` mixes them in a single formula). A literal that does
    /// not parse and is not a known guide yields `None`.
    #[must_use]
    pub fn operand(&self, token: &str) -> Option<i64> {
        if let Ok(v) = token.parse::<i64>() {
            return Some(v);
        }
        self.get(token)
    }

    /// Evaluate one `a:gd@fmla` against this table, **without** defining
    /// it. See the module docs for the implemented op set.
    ///
    /// `None` for an unknown op, a wrong operand count, an unresolvable
    /// operand name, or a division by zero — every one of which means
    /// the shape's geometry cannot be trusted, so the caller falls back
    /// to the bounding box rather than drawing a guess.
    #[must_use]
    pub fn eval(&self, fmla: &str) -> Option<i64> {
        let mut it = fmla.split_ascii_whitespace();
        let op = it.next()?;
        let args: Vec<&str> = it.collect();
        let a = |i: usize| -> Option<i64> { self.operand(*args.get(i)?) };
        match op {
            // "val a" = a
            "val" if args.len() == 1 => a(0),
            // "*/ a b c" = a*b/c, product widened so it cannot overflow
            // before the divide.
            "*/" if args.len() == 3 => {
                let (x, y, z) = (a(0)?, a(1)?, a(2)?);
                if z == 0 {
                    return None;
                }
                i64::try_from(i128::from(x) * i128::from(y) / i128::from(z)).ok()
            }
            // "+- a b c" = a + b - c
            "+-" if args.len() == 3 => i64::try_from(
                i128::from(a(0)?) + i128::from(a(1)?) - i128::from(a(2)?),
            )
            .ok(),
            // "+/ a b c" = (a + b)/c
            "+/" if args.len() == 3 => {
                let z = a(2)?;
                if z == 0 {
                    return None;
                }
                i64::try_from((i128::from(a(0)?) + i128::from(a(1)?)) / i128::from(z)).ok()
            }
            // "?: a b c" = a > 0 ? b : c
            "?:" if args.len() == 3 => {
                if a(0)? > 0 {
                    a(1)
                } else {
                    a(2)
                }
            }
            "abs" if args.len() == 1 => a(0)?.checked_abs(),
            "min" if args.len() == 2 => Some(a(0)?.min(a(1)?)),
            "max" if args.len() == 2 => Some(a(0)?.max(a(1)?)),
            // "sqrt a" — integer square root of a non-negative operand.
            "sqrt" if args.len() == 1 => isqrt_i64(a(0)?),
            // "pin a b c" = clamp(b, a, c). B.9 states the argument order
            // explicitly: the *middle* operand is the value, the outer
            // two are the bounds. An inverted range (a > c) is degenerate
            // authoring; clamp the low bound first so the result stays
            // inside [min, max] rather than panicking.
            "pin" if args.len() == 3 => {
                let (lo, v, hi) = (a(0)?, a(1)?, a(2)?);
                Some(if hi < lo { lo } else { v.clamp(lo, hi) })
            }
            // "mod a b c" = sqrt(a^2 + b^2 + c^2) -- ECMA's vector
            // magnitude, not a remainder.
            "mod" if args.len() == 3 => {
                let (x, y, z) = (i128::from(a(0)?), i128::from(a(1)?), i128::from(a(2)?));
                isqrt_i128(x * x + y * y + z * z)
            }
            // "sin a b" = a * sin(b), "cos a b" = a * cos(b), with b in
            // 60000ths of a degree. Through B.6's fixed-point table, per
            // B.9's own determinism requirement.
            "sin" if args.len() == 2 => {
                let (m, ang) = (a(0)?, a(1)?);
                let (s, _) = sincos_60kdeg(i32::try_from(normalize_angle(ang)).ok()?);
                i64::try_from(i128::from(m) * i128::from(s) / i128::from(FX_ONE)).ok()
            }
            "cos" if args.len() == 2 => {
                let (m, ang) = (a(0)?, a(1)?);
                let (_, c) = sincos_60kdeg(i32::try_from(normalize_angle(ang)).ok()?);
                i64::try_from(i128::from(m) * i128::from(c) / i128::from(FX_ONE)).ok()
            }
            // "tan a b" = a * tan(b), evaluated as a*sin/cos from the same
            // table so it shares the table's exact quantization instead of
            // introducing a second, differently-rounded trig source.
            // A cosine of zero (90°, 270°) has no finite tangent.
            "tan" if args.len() == 2 => {
                let (m, ang) = (a(0)?, a(1)?);
                let (s, c) = sincos_60kdeg(i32::try_from(normalize_angle(ang)).ok()?);
                if c == 0 {
                    return None;
                }
                i64::try_from(i128::from(m) * i128::from(s) / i128::from(c)).ok()
            }
            // "cat2 a b c" = a*cos(atan2(c,b)), "sat2 a b c" =
            // a*sin(atan2(c,b)). The angle is never needed: cos and sin
            // of atan2(c,b) are just b and c normalized by the hypotenuse,
            // so these are exactly
            //     cat2 = a*b / sqrt(b^2 + c^2)
            //     sat2 = a*c / sqrt(b^2 + c^2)
            // evaluated over i128 with this module's own integer sqrt --
            // no trigonometry, no table quantization, and no
            // platform-dependent rounding whatsoever. A zero hypotenuse
            // (b = c = 0) leaves atan2 undefined, so it resolves `None`
            // rather than fabricating a direction.
            "cat2" | "sat2" if args.len() == 3 => {
                let (m, b, c) = (i128::from(a(0)?), i128::from(a(1)?), i128::from(a(2)?));
                let hyp = i128::from(isqrt_i128(b * b + c * c)?);
                if hyp == 0 {
                    return None;
                }
                let numer = if op == "cat2" { m * b } else { m * c };
                i64::try_from(numer / hyp).ok()
            }
            // "at2 x y" = atan2(y, x) as an angle in 60000ths of a
            // degree. Unlike `sat2`/`cat2` it needs the angle itself, so
            // it is the one op with no closed form that avoids
            // trigonometry -- see [`atan2_60k`] for how it is inverted
            // out of B.6's own sine table rather than out of `libm`.
            "at2" if args.len() == 2 => atan2_60k(a(0)?, a(1)?),
            // Unknown op => the shape degrades to its box.
            _ => None,
        }
    }

    /// Evaluate a whole `a:gdLst` in document order, defining each guide
    /// as it goes so later formulas can name earlier ones (which is the
    /// only order ECMA guarantees resolves).
    ///
    /// `None` if **any** formula fails: a partially-resolved guide table
    /// would silently mis-place later points, so the whole shape falls
    /// back instead.
    #[must_use]
    pub fn eval_gd_list(&mut self, gds: &[(String, String)]) -> Option<()> {
        for (name, fmla) in gds {
            let v = self.eval(fmla)?;
            self.push(name, v);
        }
        Some(())
    }
}

/// Normalize an angle in 60000ths of a degree into `[0, 21_600_000)`,
/// so a negative or multi-turn authored angle indexes the table the same
/// way [`crate::affine::normalize_rot_60k`] already does for shape
/// rotation.
fn normalize_angle(ang_60k: i64) -> i64 {
    ang_60k.rem_euclid(21_600_000)
}

/// `atan2(y, x)` in 60000ths of a degree — ECMA's `at2 x y`, note the
/// **reversed** operand order relative to the usual `atan2(y, x)`
/// spelling (`cat2`/`sat2` above take the same `(b, c)` order and are
/// the cross-check: `at2 b c` is the angle whose cosine and sine those
/// two already return in closed form).
///
/// **Inverted out of B.6's own sine table, never out of `libm`.** This
/// module's determinism rule is that every trigonometric value the
/// engine ever paints comes from the one pinned 1440-step table, so the
/// arctangent is a *search* over that table rather than a second,
/// differently-rounded trig source:
///
/// `g(r) = |y|·cos(r) − |x|·sin(r)` is strictly decreasing in the table
/// index `r` over the first quadrant and changes sign exactly at the
/// angle wanted, so a binary search brackets it to one 0.25° step and a
/// single linear interpolation inside that bracket resolves the rest.
/// Both the search and the interpolation are integer-only over `i128`.
/// The interpolation is what keeps the answer useful: quantizing an
/// arc's start angle to a whole 0.25° step displaces its endpoint by up
/// to 0.0044·R, which is a visible ~0.8px on a 180px radius, while the
/// interpolated result is second-order accurate (≈0.0002°) and its
/// error is invisible at any plausible render scale.
///
/// The quadrant is restored by sign afterwards, giving `atan2`'s own
/// `(-180°, 180°]` range: DrawingML accepts a negative angle everywhere
/// (`swAng="-21600000"` appears in the catalogue), so there is nothing
/// to gain by folding it to `[0, 360°)` and a branch to lose.
///
/// `None` for `x == y == 0`, where the angle is genuinely undefined —
/// the same posture `cat2`/`sat2` take on a zero hypotenuse.
fn atan2_60k(x: i64, y: i64) -> Option<i64> {
    if x == 0 && y == 0 {
        return None;
    }
    let q = first_quadrant_atan_60k(i128::from(x).abs(), i128::from(y).abs())?;
    Some(match (x >= 0, y >= 0) {
        (true, true) => q,
        (false, true) => 10_800_000 - q,
        (false, false) => q - 10_800_000,
        (true, false) => -q,
    })
}

/// [`atan2_60k`]'s first-quadrant kernel: the angle in `[0, 5_400_000]`
/// (0..=90°) of the vector `(ax, ay)`, both non-negative and not both
/// zero.
fn first_quadrant_atan_60k(ax: i128, ay: i128) -> Option<i64> {
    /// The pinned table's own step, in 60000ths of a degree, and the
    /// number of steps in a quadrant. Read through
    /// [`sincos_60kdeg`] at exact multiples of the step, so every value
    /// used here is a *table entry*, not an interpolated sine.
    const STEP_60K: i64 = 15_000;
    const STEPS_PER_QUADRANT: i64 = 360;

    // `g(r)` = |y|·cos(r) − |x|·sin(r): `> 0` while the table angle is
    // still short of the answer, `< 0` once it has passed it.
    let g = |r: i64| -> Option<i128> {
        let (s, c) = sincos_60kdeg(i32::try_from(r * STEP_60K).ok()?);
        Some(ay * i128::from(c) - ax * i128::from(s))
    };

    // Largest `r` whose `g` is still non-negative. `g(0) = |y|·FX_ONE`
    // is non-negative by construction, so the invariant holds from the
    // start and the loop always terminates with a real bracket.
    let (mut lo, mut hi) = (0i64, STEPS_PER_QUADRANT);
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        if g(mid)? >= 0 {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo >= STEPS_PER_QUADRANT {
        return Some(STEPS_PER_QUADRANT * STEP_60K); // exactly 90°
    }
    // Linear interpolation inside the one straddling step. The
    // denominator is strictly positive: `g` is strictly decreasing
    // unless `ax == ay == 0`, which the caller already rejected.
    let (g_lo, g_hi) = (g(lo)?, g(lo + 1)?);
    let span = g_lo - g_hi;
    let frac = if span > 0 {
        (g_lo * i128::from(STEP_60K) + span / 2) / span
    } else {
        0
    };
    i64::try_from(i128::from(lo * STEP_60K) + frac).ok()
}

/// Integer square root of a non-negative `i64`; `None` for a negative
/// operand (ECMA's `sqrt` has no defined value there, and returning 0
/// would fabricate geometry).
fn isqrt_i64(v: i64) -> Option<i64> {
    isqrt_i128(i128::from(v))
}

/// Integer square root over `i128`, so `mod`'s sum of three squares
/// cannot overflow before the root. Newton's method on integers —
/// exact, deterministic, and free of any floating-point step.
fn isqrt_i128(v: i128) -> Option<i64> {
    if v < 0 {
        return None;
    }
    if v == 0 {
        return Some(0);
    }
    // Start above the true root, then descend; guaranteed to converge.
    let mut x = v;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + v / x) / 2;
    }
    i64::try_from(x).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g() -> Guides {
        Guides::with_builtins(1000, 600)
    }

    #[test]
    fn builtins_follow_b9s_own_definitions() {
        let g = g();
        assert_eq!(g.get("w"), Some(1000));
        assert_eq!(g.get("h"), Some(600));
        assert_eq!(g.get("ss"), Some(600), "ss = min(w,h)");
        assert_eq!(g.get("ls"), Some(1000), "ls = max(w,h)");
        assert_eq!(g.get("l"), Some(0));
        assert_eq!(g.get("t"), Some(0));
        assert_eq!(g.get("r"), Some(1000));
        assert_eq!(g.get("b"), Some(600));
        assert_eq!(g.get("hc"), Some(500));
        assert_eq!(g.get("vc"), Some(300));
        assert_eq!(g.get("wd2"), Some(500));
        assert_eq!(g.get("wd10"), Some(100));
        assert_eq!(g.get("hd4"), Some(150));
        assert_eq!(g.get("cd2"), Some(10_800_000), "180 degrees");
        assert_eq!(g.get("cd4"), Some(5_400_000), "90 degrees");
        assert_eq!(g.get("cd8"), Some(2_700_000), "45 degrees");
        assert_eq!(g.get("nope"), None, "unknown guides never default to 0");
    }

    #[test]
    fn arithmetic_ops_match_the_spec_table() {
        let g = g();
        assert_eq!(g.eval("val 42"), Some(42));
        assert_eq!(g.eval("*/ w 1 2"), Some(500), "a*b/c");
        assert_eq!(g.eval("+- w 0 h"), Some(400), "a+b-c");
        assert_eq!(g.eval("+/ w h 2"), Some(800), "(a+b)/c");
        assert_eq!(g.eval("?: 1 10 20"), Some(10), "a>0 -> b");
        assert_eq!(g.eval("?: 0 10 20"), Some(20), "a<=0 -> c");
        assert_eq!(g.eval("?: -5 10 20"), Some(20));
        assert_eq!(g.eval("abs -7"), Some(7));
        assert_eq!(g.eval("min 3 9"), Some(3));
        assert_eq!(g.eval("max 3 9"), Some(9));
        assert_eq!(g.eval("sqrt 144"), Some(12));
        assert_eq!(g.eval("sqrt 145"), Some(12), "integer root truncates");
        assert_eq!(g.eval("mod 3 4 0"), Some(5), "sqrt(9+16+0)");
        assert_eq!(g.eval("mod 1 2 2"), Some(3), "sqrt(1+4+4)");
    }

    /// B.9 states `pin a b c` = clamp(b, a, c) -- the *middle* operand is
    /// the value. Getting the order wrong silently mis-shapes every
    /// adjustable preset, so it is pinned by its own test.
    #[test]
    fn pin_clamps_the_middle_operand_between_the_outer_two() {
        let g = g();
        assert_eq!(g.eval("pin 0 50000 100000"), Some(50_000), "in range");
        assert_eq!(g.eval("pin 0 -5 100000"), Some(0), "below the low bound");
        assert_eq!(g.eval("pin 0 999999 100000"), Some(100_000), "above high");
        assert_eq!(g.eval("pin 10 5 3"), Some(10), "degenerate hi<lo stays sane");
    }

    #[test]
    fn trig_uses_the_fixed_point_table_not_libm() {
        let g = g();
        // 90 degrees: sin = 1, cos = 0 exactly in B.6's table.
        assert_eq!(g.eval("sin 1000 5400000"), Some(1000));
        assert_eq!(g.eval("cos 1000 5400000"), Some(0));
        // 0 degrees.
        assert_eq!(g.eval("sin 1000 0"), Some(0));
        assert_eq!(g.eval("cos 1000 0"), Some(1000));
        // 180 degrees.
        assert_eq!(g.eval("sin 1000 10800000"), Some(0));
        assert_eq!(g.eval("cos 1000 10800000"), Some(-1000));
        // 45 degrees: sin == cos, and both near 0.7071*1000.
        let s = g.eval("sin 1000 2700000").expect("sin resolves");
        let c = g.eval("cos 1000 2700000").expect("cos resolves");
        assert_eq!(s, c, "sin(45) == cos(45)");
        assert!((704..=710).contains(&s), "~707, got {s}");
        // tan(45) = 1 -> a*1.
        assert_eq!(g.eval("tan 1000 2700000"), Some(1000));
        // A negative angle normalizes rather than failing.
        assert_eq!(g.eval("cos 1000 -5400000"), Some(0), "-90 deg");
        // tan(90) has no finite value.
        assert_eq!(g.eval("tan 1000 5400000"), None);
    }

    /// `sat2`/`cat2` are the sine/cosine *of* an arctangent, so the angle
    /// never has to exist: they are `a*c/hyp` and `a*b/hyp`. Checked
    /// against a 3-4-5 triangle, where the hypotenuse is exact and the
    /// expected values can be written down by hand.
    #[test]
    fn sat2_and_cat2_use_the_exact_closed_form_not_trigonometry() {
        let g = g();
        // atan2(c=4, b=3): cos = 3/5, sin = 4/5, hyp = 5.
        assert_eq!(g.eval("cat2 100 3 4"), Some(60), "100*3/5");
        assert_eq!(g.eval("sat2 100 3 4"), Some(80), "100*4/5");
        // A 5-12-13 triangle, likewise exact.
        assert_eq!(g.eval("cat2 130 5 12"), Some(50), "130*5/13");
        assert_eq!(g.eval("sat2 130 5 12"), Some(120), "130*12/13");
        // atan2(0,0) is undefined -- no fabricated direction.
        assert_eq!(g.eval("cat2 100 0 0"), None);
        assert_eq!(g.eval("sat2 100 0 0"), None);
        // A negative component keeps its sign through the normalization.
        assert_eq!(g.eval("cat2 100 -3 4"), Some(-60));
        assert_eq!(g.eval("sat2 100 3 -4"), Some(-80));
    }

    #[test]
    fn unknown_ops_and_bad_operands_fail_rather_than_guess() {
        let g = g();
        assert_eq!(g.eval("at2 3 4 5"), None, "at2 takes two operands, not three");
        assert_eq!(g.eval("bogus 1 2 3"), None);
        assert_eq!(g.eval("*/ w 1"), None, "wrong arity");
        assert_eq!(g.eval("*/ w 1 0"), None, "divide by zero");
        assert_eq!(g.eval("+/ w h 0"), None);
        assert_eq!(g.eval("val nosuchguide"), None);
        assert_eq!(g.eval(""), None);
        assert_eq!(g.eval("sqrt -1"), None);
    }

    /// Later guides may name earlier ones; that ordering is the only one
    /// ECMA guarantees resolves, and `a:avLst` overrides must shadow the
    /// `a:gdLst` default of the same name.
    #[test]
    fn gd_list_evaluates_in_document_order_and_later_definitions_win() {
        let mut g = g();
        let gds = vec![
            ("a".to_string(), "val 100".to_string()),
            ("bb".to_string(), "*/ a 2 1".to_string()),
            ("a".to_string(), "val 7".to_string()),
        ];
        assert_eq!(g.eval_gd_list(&gds), Some(()));
        assert_eq!(g.get("bb"), Some(200), "bb saw a=100, the value then");
        assert_eq!(g.get("a"), Some(7), "the later definition wins");
    }

    #[test]
    fn a_single_bad_formula_fails_the_whole_guide_list() {
        let mut g = g();
        let gds = vec![
            ("ok".to_string(), "val 1".to_string()),
            ("bad".to_string(), "wobble 1 2".to_string()),
        ];
        assert_eq!(
            g.eval_gd_list(&gds),
            None,
            "a partially resolved table would mis-place later points"
        );
    }

    /// The real `chevron` guide list, transcribed verbatim from
    /// `presetShapeDefinitions.xml`, evaluated against a 1000x600 box.
    /// This is the same shape `xenon_raster::scene::PathKind::Chevron`
    /// implements by hand, so the two must agree: `ss` = 600, `adj`
    /// defaults to 50000, so `x1` = 600*50000/100000 = 300 and
    /// `x2` = r - x1 = 700.
    #[test]
    fn real_chevron_guides_agree_with_the_hand_written_preset() {
        let mut g = g();
        g.set("adj", 50_000);
        let gds = vec![
            ("maxAdj".to_string(), "*/ 100000 w ss".to_string()),
            ("a".to_string(), "pin 0 adj maxAdj".to_string()),
            ("x1".to_string(), "*/ ss a 100000".to_string()),
            ("x2".to_string(), "+- r 0 x1".to_string()),
            ("x3".to_string(), "*/ x2 1 2".to_string()),
            ("dx".to_string(), "+- x2 0 x1".to_string()),
            ("il".to_string(), "?: dx x1 l".to_string()),
            ("ir".to_string(), "?: dx x2 r".to_string()),
        ];
        assert_eq!(g.eval_gd_list(&gds), Some(()));
        assert_eq!(g.get("maxAdj"), Some(166_666), "100000*1000/600");
        assert_eq!(g.get("a"), Some(50_000), "adj is inside [0, maxAdj]");
        assert_eq!(g.get("x1"), Some(300), "ss/2");
        assert_eq!(g.get("x2"), Some(700), "r - x1");
        assert_eq!(g.get("dx"), Some(400));
        assert_eq!(g.get("il"), Some(300), "dx > 0 so il = x1");
        assert_eq!(g.get("ir"), Some(700), "dx > 0 so ir = x2");
    }
    /// `at2` at the four cardinal directions, which are exact: ECMA's
    /// operand order is `at2 x y`, so these read "the angle of the
    /// vector (x, y)" with y measured **down** the slide, which is why
    /// `(0, 1)` is `+90` degrees rather than `-90`.
    #[test]
    fn at2_is_exact_at_the_cardinal_directions() {
        let g = g();
        assert_eq!(g.eval("at2 1 0"), Some(0), "+x axis");
        assert_eq!(g.eval("at2 0 1"), Some(5_400_000), "+y axis is +90 deg");
        assert_eq!(g.eval("at2 -1 0"), Some(10_800_000), "-x axis is 180 deg");
        assert_eq!(g.eval("at2 0 -1"), Some(-5_400_000), "-y axis is -90 deg");
        assert_eq!(g.eval("at2 1 1"), Some(2_700_000), "the 45 deg diagonal");
        assert_eq!(g.eval("at2 -1 -1"), Some(-8_100_000), "-135 deg");
        assert_eq!(g.eval("at2 0 0"), None, "the angle of the zero vector");
    }

    /// **`at2` inverts `cos`/`sin` exactly on the table's own grid.**
    /// Feeding it the very sine and cosine this module would produce for
    /// a table angle must return that angle back, for every one of the
    /// 1440 steps in the circle -- a round trip, not a spot check, and
    /// the thing that catches a quadrant sign flipped or an operand
    /// order swapped (either of which is invisible in the first
    /// quadrant).
    #[test]
    fn at2_round_trips_every_table_angle_through_cos_and_sin() {
        let g = g();
        const K: i64 = 1_000_000;
        // The residual is `cos`/`sin`'s OWN integer truncation, not
        // `at2`'s: `cos K a` divides by `FX_ONE` and floors, so the
        // vector handed back is off the exact table direction by up to
        // one part in `K`, i.e. one part in 65536 of a table entry --
        // about 3.4 units of 60000ths of a degree. A wrong quadrant, a
        // swapped operand order, or a snapped (rather than interpolated)
        // answer would each be off by thousands.
        const MAX_ERR_60K: i64 = 4;
        for step in 0..1440i64 {
            let ang = step * 15_000;
            let x = g.eval(&format!("cos {K} {ang}")).expect("cos");
            let y = g.eval(&format!("sin {K} {ang}")).expect("sin");
            let got = g.eval(&format!("at2 {x} {y}")).expect("at2");
            // `at2` answers in atan2's own signed range; fold back.
            let err = (got.rem_euclid(21_600_000) - ang).abs();
            assert!(
                err <= MAX_ERR_60K,
                "at2(cos {ang}, sin {ang}) came back {got}, off by {err}"
            );
        }
    }

    /// A non-grid angle must land *between* table steps, not snap to
    /// one. This is the whole reason [`super::atan2_60k`] interpolates:
    /// `atan2(1, 2)` is `26.565` degrees = `1_593_900` in 60000ths,
    /// which is nowhere near a `15_000` multiple (`1_590_000` and
    /// `1_605_000` bracket it).
    #[test]
    fn at2_interpolates_inside_a_table_step_rather_than_snapping() {
        let g = g();
        let got = g.eval("at2 2 1").expect("at2");
        assert!(
            (got - 1_593_900).abs() < 300,
            "atan2(1,2) should be ~1_593_900 in 60000ths of a degree, got {got}"
        );
        assert_ne!(got % 15_000, 0, "a snapped answer would be a table multiple");
    }

    /// The `custGeom` half of
    /// `Test_Examples/pptx/lo_oox_tdf144742_funnel.pptx` gates its entire
    /// guide list on one `at2`, and PowerPoint draws that half
    /// pixel-identically to the `funnel` **preset** next to it on the
    /// same slide -- so this guide list has a ground truth. On the
    /// fixture's 3600000 EMU square box: `d = ss/20`, `t1 = wd2*cos(8
    /// deg)`, `t2 = hd4*sin(8 deg)`, and `da = at2 t1 t2` is the small
    /// tilt angle the funnel's rim is drawn from.
    #[test]
    fn at2_resolves_the_funnel_fixtures_own_guide_list() {
        let mut g = Guides::with_builtins(3_600_000, 3_600_000);
        let gds = vec![
            ("d".to_string(), "*/ ss 1 20".to_string()),
            ("rw2".to_string(), "+- wd2 0 d".to_string()),
            ("rh2".to_string(), "+- hd4 0 d".to_string()),
            ("t1".to_string(), "cos wd2 480000".to_string()),
            ("t2".to_string(), "sin hd4 480000".to_string()),
            ("da".to_string(), "at2 t1 t2".to_string()),
            ("2da".to_string(), "*/ da 2 1".to_string()),
            ("stAng1".to_string(), "+- cd2 0 da".to_string()),
            ("swAng1".to_string(), "+- cd2 2da 0".to_string()),
        ];
        assert_eq!(
            g.eval_gd_list(&gds),
            Some(()),
            "the whole list must resolve -- one unknown op fails all of it"
        );
        assert_eq!(g.get("d"), Some(180_000), "ss/20");
        assert_eq!(g.get("rw2"), Some(1_620_000), "wd2 - d");
        assert_eq!(g.get("rh2"), Some(720_000), "hd4 - d");
        // atan2(hd4*sin 8deg, wd2*cos 8deg) with hd4 = wd2/2 is
        // atan(tan(8 deg)/2) = 4.019 deg = 241_150 in 60000ths.
        let da = g.get("da").expect("da");
        assert!(
            (da - 241_150).abs() < 600,
            "da should be ~4.019 deg (241_150), got {da}"
        );
        assert_eq!(g.get("stAng1"), Some(10_800_000 - da));
        assert_eq!(g.get("swAng1"), Some(10_800_000 + 2 * da));
    }
}
