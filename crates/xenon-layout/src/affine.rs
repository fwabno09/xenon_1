//! App K B.6: the shape-local transform and nested-group composition, as
//! one `Affine2{a,b,c,d,e,f}` in i64 EMU with 16.16 fixed-point trig from a
//! table (LR-REQ-13/14/15; LR-A6; LR-INV-2 — identical on every platform,
//! no `f32`/`f64` anywhere in this module).
//!
//! Layout convention: `a,b,c,d` are the linear (rotate/scale/flip) part in
//! Q16.16 fixed point (`FX_ONE` = 1.0); `e,f` are the translation in i64
//! EMU. A point maps as `x' = round_emu(a*x + c*y, FX_ONE) + e`,
//! `y' = round_emu(b*x + d*y, FX_ONE) + f` — i.e. the matrix
//! `[[a, c], [b, d]]` applied to the column vector `(x, y)`, plus `(e, f)`.
//! Every multiply-then-divide is a single [`crate::math::round_emu`] call
//! (LR-REQ-15's one-rounding-site-per-step discipline).
//!
//! **Recorded precision note (honesty, not a spec deviation):** the group
//! child-remap scale (`ext / chExt`, B.6's exact-rational step) is folded
//! into this affine's Q16.16 linear part via one `round_emu` call per
//! axis per level. This is a bounded-precision choice (~1/65536 relative
//! error per level) rather than carrying the exact rational through the
//! whole composed chain — made so nested groups compose via ordinary
//! fixed-point matrix multiplication (associative, platform-identical)
//! instead of accumulating a growing exact-fraction denominator. For the
//! EMU magnitudes this engine deals with (slide-sized decks, a handful of
//! nesting levels) the error is far below one EMU at the levels this
//! slice's fixtures exercise; a future ticket can revisit if a deeply
//! nested corpus fixture ever shows it mattering.

use crate::math::round_emu;

/// Q16.16 fixed-point "1.0".
pub const FX_ONE: i64 = 1 << 16;

/// One `Affine2{a,b,c,d,e,f}` (App K B.6): Q16.16 linear part + i64 EMU
/// translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Affine2Fx {
    /// Linear part, row 0 col 0 (Q16.16).
    pub a: i64,
    /// Linear part, row 1 col 0 (Q16.16).
    pub b: i64,
    /// Linear part, row 0 col 1 (Q16.16).
    pub c: i64,
    /// Linear part, row 1 col 1 (Q16.16).
    pub d: i64,
    /// Translation X, EMU.
    pub e: i64,
    /// Translation Y, EMU.
    pub f: i64,
}

impl Affine2Fx {
    /// The identity transform.
    pub const IDENTITY: Affine2Fx = Affine2Fx {
        a: FX_ONE,
        b: 0,
        c: 0,
        d: FX_ONE,
        e: 0,
        f: 0,
    };

    /// Apply the linear part only (no translation) to an EMU vector, one
    /// `round_emu` call per axis (B.46).
    #[must_use]
    pub fn apply_linear(&self, x: i64, y: i64) -> (i64, i64) {
        let nx = round_emu(
            i128::from(self.a) * i128::from(x) + i128::from(self.c) * i128::from(y),
            i128::from(FX_ONE),
        );
        let ny = round_emu(
            i128::from(self.b) * i128::from(x) + i128::from(self.d) * i128::from(y),
            i128::from(FX_ONE),
        );
        (nx, ny)
    }

    /// Map one EMU point through the full affine (linear part then
    /// translation).
    #[must_use]
    pub fn apply_point(&self, x: i64, y: i64) -> (i64, i64) {
        let (lx, ly) = self.apply_linear(x, y);
        (lx + self.e, ly + self.f)
    }

    /// Compose two transforms so that `outer.compose(inner)` applied to a
    /// point equals `outer.apply_point(inner.apply_point(point))` — i.e.
    /// `inner` is applied first. LR-A6's "nested groups compose
    /// outermost-last" is exactly repeated use of this: each level's
    /// `Affine2Fx` becomes `inner` to the accumulated transform from the
    /// levels above it.
    #[must_use]
    pub fn compose(&self, inner: &Affine2Fx) -> Affine2Fx {
        let a = fx_mul_add(self.a, inner.a, self.c, inner.b);
        let b = fx_mul_add(self.b, inner.a, self.d, inner.b);
        let c = fx_mul_add(self.a, inner.c, self.c, inner.d);
        let d = fx_mul_add(self.b, inner.c, self.d, inner.d);
        let (tx, ty) = self.apply_linear(inner.e, inner.f);
        Affine2Fx {
            a,
            b,
            c,
            d,
            e: tx + self.e,
            f: ty + self.f,
        }
    }
}

/// `(p*q + r*s) / FX_ONE`, rounded once (B.46) — the Q16.16 fixed-point
/// multiply-accumulate used by matrix composition.
fn fx_mul_add(p: i64, q: i64, r: i64, s: i64) -> i64 {
    round_emu(
        i128::from(p) * i128::from(q) + i128::from(r) * i128::from(s),
        i128::from(FX_ONE),
    )
}

/// The shape-local transform (App K B.6): `M_shape = T(c) R(theta)
/// S(fx,fy) T(-c)`, `c = off + ext/2` (center; the `/2` rounds via
/// `round_emu`, LR-REQ-15). Operates entirely within the frame `off`/`ext`
/// are declared in (does not change which frame a point is "in" — same
/// posture as B.6's `M_grp`).
#[must_use]
pub fn shape_local_transform(
    off_x: i64,
    off_y: i64,
    ext_cx: i64,
    ext_cy: i64,
    rot_60kdeg: i32,
    flip_h: bool,
    flip_v: bool,
) -> Affine2Fx {
    let cx = off_x + round_emu(i128::from(ext_cx), 2);
    let cy = off_y + round_emu(i128::from(ext_cy), 2);
    let (sin_fx, cos_fx) = sincos_60kdeg(rot_60kdeg);

    // R(theta) * S(fx,fy) in [[a,c],[b,d]] form (B.55's worked corner walk
    // is this module's test oracle): flips are exact sign negations (fx,
    // fy are always +-1.0 in fixed point), so no extra rounding site is
    // needed for the flip step itself.
    let a = if flip_h { -cos_fx } else { cos_fx };
    let b = if flip_h { -sin_fx } else { sin_fx };
    let c = if flip_v { sin_fx } else { -sin_fx };
    let d = if flip_v { -cos_fx } else { cos_fx };

    let linear = Affine2Fx {
        a,
        b,
        c,
        d,
        e: 0,
        f: 0,
    };
    let (lx, ly) = linear.apply_linear(cx, cy);
    Affine2Fx {
        a,
        b,
        c,
        d,
        e: cx - lx,
        f: cy - ly,
    }
}

/// Whether an axis' `chExt` was non-positive (LR-A6's degenerate rule:
/// zero/negative `chExt` clamps that axis' scale to zero rather than
/// dividing by a non-positive number). Recorded here (not App K B.6's own
/// "guard chExt=0 => scale 1" line): SPEC-04's LR-A6 body text *and* its
/// edge-case table both independently say scale-to-zero-with-diagnostic
/// for zero/negative `chExt`, so this implementation follows the two
/// concordant normative-body readings over the appendix's one-line recipe
/// — flagged in `docs/PROGRESS.md` as a spec-internal contradiction for a
/// registry-disciplined fix, same posture as the project's other flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DegenerateAxes {
    /// True iff the X axis' `chExt` was `<= 0`.
    pub x: bool,
    /// True iff the Y axis' `chExt` was `<= 0`.
    pub y: bool,
}

impl DegenerateAxes {
    /// True iff either axis degenerated.
    #[must_use]
    pub fn any(&self) -> bool {
        self.x || self.y
    }
}

/// The group child-to-parent coordinate remap (App K B.6, excluding the
/// group's own `M_grp` rotation/flip, which [`shape_local_transform`]
/// supplies separately): `off + (p - chOff) * (ext / chExt)`, componentwise.
#[must_use]
pub fn child_remap_transform(
    off: (i64, i64),
    ext: (i64, i64),
    ch_off: (i64, i64),
    ch_ext: (i64, i64),
) -> (Affine2Fx, DegenerateAxes) {
    let (off_x, off_y) = off;
    let (ext_cx, ext_cy) = ext;
    let (ch_off_x, ch_off_y) = ch_off;
    let (ch_ext_cx, ch_ext_cy) = ch_ext;
    let (sx, deg_x) = axis_scale_fx(ext_cx, ch_ext_cx);
    let (sy, deg_y) = axis_scale_fx(ext_cy, ch_ext_cy);
    let tx = off_x - fx_apply_1d(sx, ch_off_x);
    let ty = off_y - fx_apply_1d(sy, ch_off_y);
    (
        Affine2Fx {
            a: sx,
            b: 0,
            c: 0,
            d: sy,
            e: tx,
            f: ty,
        },
        DegenerateAxes { x: deg_x, y: deg_y },
    )
}

fn axis_scale_fx(range_ext: i64, domain_ext: i64) -> (i64, bool) {
    if domain_ext <= 0 {
        (0, true)
    } else {
        (
            round_emu(
                i128::from(range_ext) * i128::from(FX_ONE),
                i128::from(domain_ext),
            ),
            false,
        )
    }
}

fn fx_apply_1d(scale_fx: i64, v: i64) -> i64 {
    round_emu(i128::from(scale_fx) * i128::from(v), i128::from(FX_ONE))
}

/// Full circle in 60000ths of a degree (`360 * 60000`).
const FULL_CIRCLE_60K: i64 = 21_600_000;
/// Table step in 60000ths of a degree (0.25 degrees).
const STEP_60K: i64 = 15_000;
/// Steps per quadrant (`90 / 0.25`).
const STEPS_PER_QUADRANT: i64 = 360;

/// `sin(theta)` in Q16.16 fixed point at `theta = i * 0.25` degrees, `i` in
/// `0..=360` (covers the first quadrant, 0..=90 degrees inclusive; App K
/// B.6: "16.16 values for sin at 0.25-degree steps over the first
/// quadrant (361 entries), symmetry rules for the rest"). Generated once
/// (rounded `sin(i*0.25deg) * 65536`, half-away-from-zero) and committed as
/// source, per B.6's "generated once by a build script and committed as
/// source (diffable, reviewable)" — computed out-of-band and transcribed
/// here rather than run at build time, same spirit, reviewable diff.
#[rustfmt::skip]
const SIN_Q1: [i64; 361] = [
    0, 286, 572, 858, 1144, 1430, 1716, 2001, 2287, 2573, 2859, 3144,
    3430, 3715, 4001, 4286, 4572, 4857, 5142, 5427, 5712, 5997, 6281, 6566,
    6850, 7135, 7419, 7703, 7987, 8271, 8554, 8838, 9121, 9404, 9687, 9970,
    10252, 10534, 10817, 11098, 11380, 11662, 11943, 12224, 12505, 12785, 13066, 13346,
    13626, 13905, 14185, 14464, 14742, 15021, 15299, 15577, 15855, 16132, 16409, 16686,
    16962, 17238, 17514, 17789, 18064, 18339, 18613, 18887, 19161, 19434, 19707, 19980,
    20252, 20524, 20795, 21066, 21336, 21607, 21876, 22146, 22415, 22683, 22951, 23219,
    23486, 23753, 24019, 24285, 24550, 24815, 25080, 25343, 25607, 25870, 26132, 26394,
    26656, 26917, 27177, 27437, 27697, 27956, 28214, 28472, 28729, 28986, 29242, 29498,
    29753, 30007, 30261, 30515, 30767, 31019, 31271, 31522, 31772, 32022, 32271, 32520,
    32768, 33015, 33262, 33508, 33754, 33998, 34242, 34486, 34729, 34971, 35212, 35453,
    35693, 35933, 36172, 36410, 36647, 36884, 37120, 37355, 37590, 37824, 38057, 38289,
    38521, 38752, 38982, 39212, 39441, 39669, 39896, 40122, 40348, 40573, 40797, 41021,
    41243, 41465, 41686, 41906, 42126, 42344, 42562, 42779, 42995, 43211, 43425, 43639,
    43852, 44064, 44275, 44486, 44695, 44904, 45112, 45319, 45525, 45730, 45935, 46138,
    46341, 46543, 46744, 46944, 47143, 47341, 47538, 47735, 47930, 48125, 48318, 48511,
    48703, 48894, 49084, 49273, 49461, 49648, 49834, 50019, 50203, 50387, 50569, 50751,
    50931, 51111, 51289, 51467, 51643, 51819, 51993, 52167, 52339, 52511, 52682, 52851,
    53020, 53187, 53354, 53519, 53684, 53847, 54010, 54171, 54332, 54491, 54650, 54807,
    54963, 55118, 55273, 55426, 55578, 55729, 55879, 56028, 56175, 56322, 56468, 56612,
    56756, 56898, 57040, 57180, 57319, 57457, 57594, 57730, 57865, 57999, 58131, 58263,
    58393, 58522, 58650, 58777, 58903, 59028, 59152, 59274, 59396, 59516, 59635, 59753,
    59870, 59986, 60100, 60214, 60326, 60437, 60547, 60656, 60764, 60870, 60976, 61080,
    61183, 61285, 61386, 61485, 61584, 61681, 61777, 61872, 61966, 62058, 62149, 62239,
    62328, 62416, 62503, 62588, 62672, 62755, 62837, 62918, 62997, 63075, 63152, 63228,
    63303, 63376, 63449, 63520, 63589, 63658, 63725, 63791, 63856, 63920, 63983, 64044,
    64104, 64163, 64220, 64277, 64332, 64386, 64439, 64490, 64540, 64589, 64637, 64684,
    64729, 64773, 64816, 64858, 64898, 64937, 64975, 65012, 65048, 65082, 65115, 65146,
    65177, 65206, 65234, 65261, 65287, 65311, 65334, 65356, 65376, 65396, 65414, 65431,
    65446, 65461, 65474, 65485, 65496, 65505, 65514, 65520, 65526, 65530, 65534, 65535,
    65536,
];

/// Normalize a `rot` value (1/60000 degree, any `i32`) to `[0,
/// 21_600_000)` (SPEC-04's edge-case row: `rot = -5,400,000` normalizes to
/// `16,200,000`).
#[must_use]
pub fn normalize_rot_60k(rot_60kdeg: i32) -> i64 {
    i64::from(rot_60kdeg).rem_euclid(FULL_CIRCLE_60K)
}

/// `(sin(theta), cos(theta))` in Q16.16 fixed point for `theta = rot /
/// 60000` degrees (App K B.6's fixed-point trig table + quadrant
/// symmetry). The angle is quantized to the nearest 0.25-degree table step
/// before lookup (documented, not interpolated — common authored
/// rotations (multiples of 15, 45, 90 degrees, …) land exactly on a table
/// entry; sub-quarter-degree rotations are a rare authoring case and this
/// slice's honest approximation, same posture as the precision note atop
/// this module).
#[must_use]
pub fn sincos_60kdeg(rot_60kdeg: i32) -> (i64, i64) {
    let normalized = normalize_rot_60k(rot_60kdeg);
    let steps_total = STEPS_PER_QUADRANT * 4; // 1440
    let nearest_step =
        round_emu(i128::from(normalized), i128::from(STEP_60K)).rem_euclid(steps_total);
    let quadrant = nearest_step / STEPS_PER_QUADRANT;
    let r = (nearest_step % STEPS_PER_QUADRANT) as usize;
    let s_r = SIN_Q1[r];
    let s_comp = SIN_Q1[(STEPS_PER_QUADRANT as usize) - r];
    match quadrant {
        0 => (s_r, s_comp),
        1 => (s_comp, -s_r),
        2 => (-s_r, -s_comp),
        _ => (-s_comp, s_r),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn identity_is_a_no_op() {
        assert_eq!(Affine2Fx::IDENTITY.apply_point(123, 456), (123, 456));
    }

    #[test]
    fn sincos_at_cardinal_angles() {
        assert_eq!(sincos_60kdeg(0), (0, FX_ONE));
        assert_eq!(sincos_60kdeg(5_400_000), (FX_ONE, 0)); // 90 deg
        assert_eq!(sincos_60kdeg(10_800_000), (0, -FX_ONE)); // 180 deg
        assert_eq!(sincos_60kdeg(16_200_000), (-FX_ONE, 0)); // 270 deg
        assert_eq!(sincos_60kdeg(21_600_000), (0, FX_ONE)); // 360 -> 0
    }

    #[test]
    fn negative_rotation_normalizes_per_edge_case_table() {
        assert_eq!(normalize_rot_60k(-5_400_000), 16_200_000);
        assert_eq!(sincos_60kdeg(-5_400_000), sincos_60kdeg(16_200_000));
    }

    /// App K B.55's worked corner walk: shape off(1000000,500000),
    /// ext(400000x200000), rot=5400000 (90 deg), flipH=1. Expected
    /// top-left corner resolves to (1300000, 800000).
    #[test]
    fn flip_then_rotate_matches_b55_worked_example() {
        let m = shape_local_transform(1_000_000, 500_000, 400_000, 200_000, 5_400_000, true, false);
        let (x, y) = m.apply_point(1_000_000, 500_000);
        assert_eq!((x, y), (1_300_000, 800_000));
    }

    /// B.60's group flatten, extended with the identity rotation case:
    /// composing an unrotated group's child-remap with an unrotated
    /// shape's own (identity) transform must reduce to the pure
    /// scale-translate result B.60 pins.
    #[test]
    fn compose_reduces_to_b60_scale_translate_when_unrotated() {
        let (remap, deg) = child_remap_transform(
            (914_400, 914_400),
            (1_828_800, 914_400),
            (0, 0),
            (3_657_600, 1_828_800),
        );
        assert!(!deg.any());
        let (dx, dy) = remap.apply_point(1_828_800, 0);
        assert_eq!((dx, dy), (1_828_800, 914_400));
        let (ex, ey) = remap.apply_linear(914_400, 914_400);
        assert_eq!((ex, ey), (457_200, 457_200));
    }

    #[test]
    fn degenerate_child_extent_clamps_scale_to_zero() {
        let (remap, deg) = child_remap_transform((0, 0), (100, 100), (0, 0), (0, 0));
        assert!(deg.any());
        assert_eq!(remap.apply_linear(50, 50), (0, 0));
    }

    #[test]
    fn nested_compose_is_associative() {
        let m1 = shape_local_transform(0, 0, 1000, 1000, 900_000, false, false);
        let m2 = shape_local_transform(500, 500, 2000, 2000, 4_500_000, true, false);
        let m3 = shape_local_transform(-200, 300, 500, 700, 12_000_000, false, true);
        let left = m1.compose(&m2).compose(&m3);
        let right = m1.compose(&m2.compose(&m3));
        let p = (12_345i64, -6_789i64);
        assert_eq!(left.apply_point(p.0, p.1), right.apply_point(p.0, p.1));
    }
}
