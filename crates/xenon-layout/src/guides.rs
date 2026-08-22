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
//! distinct ops. Sixteen are implemented here. The exception is
//! **`at2`**, and the reason is specific:
//!
//! * `sat2`/`cat2` are `a·sin(atan2(c,b))` and `a·cos(atan2(c,b))` — the
//!   sine and cosine *of* an arctangent, which never need the angle
//!   itself. They reduce exactly to `a·c/√(b²+c²)` and `a·b/√(b²+c²)`,
//!   i.e. to [`isqrt_i128`], so they are implemented in closed form with
//!   no trigonometry and no platform-dependent rounding at all.
//! * **`at2` is a true `atan2`** producing an angle (59 uses across the
//!   catalogue), and evaluating it deterministically needs a fixed-point
//!   arctangent this module does not have. It is therefore **not**
//!   implemented, and an unknown op fails the whole guide list so the
//!   shape degrades to its bounding box rather than being mis-drawn.
//!
//! **The honest cost of that deferral**, measured rather than asserted:
//! in `lo_sd_cshapes` 16 of 186 shapes use `at2` — but **15 of those 16
//! also contain `arcTo`/`cubicBezTo`/`quadBezTo`**, which this slice does
//! not draw either, so `at2` is the *sole* blocker for exactly **one**
//! shape today. (An earlier revision of this comment claimed `at2`,
//! `sat2` and `cat2` had *zero* uses. That was wrong — it came from a
//! census regex whose character class omitted digits, so every op with a
//! digit in its name failed to match and was dropped rather than counted.
//! The corrected figures are the ones above.)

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
        // Circle fractions, 60000ths of a degree over a 360° = 21600000
        // circle.
        for n in [2i64, 4, 8] {
            g.push(&format!("cd{n}"), 21_600_000 / n);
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
            // `at2` lands here deliberately -- see the module docs. It is
            // a true atan2 producing an angle, needing a deterministic
            // fixed-point arctangent this module does not have; unlike
            // `sat2`/`cat2` it has no closed form that avoids the angle.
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
        assert_eq!(
            g.eval("at2 3 4"),
            None,
            "at2 is a true atan2 producing an angle -- deliberately not \
             implemented; see the module docs for its measured cost"
        );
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
            ("bad".to_string(), "at2 1 2".to_string()),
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
}
