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

/// The shape-local transform an `a:scene3d` **orthographic-family camera**
/// carrying an explicit `a:rot` adds on top of [`shape_local_transform`]:
/// the camera's three rotations applied to the shape's own plane and then
/// projected, about the box centre, in the same frame `off`/`ext` are
/// declared in. `None` when the rotation is the identity — an authored
/// `lat="0" lon="0" rev="0"`, which is by far the commonest thing a deck
/// says, must leave the shape's placement bit-for-bit unchanged rather
/// than round-tripping it through a matrix that is only *nearly* the
/// identity.
///
/// **Measured against PowerPoint, not read off the standard.** ECMA-376
/// 20.1.5.5 (`a:camera`) names `lat`/`lon`/`rev` and gives no projection
/// for them, so the matrix below cannot be derived from the spec. It comes
/// from probe decks — one picture bearing a 4x4 grid of uniquely-coloured
/// marks at known positions in its own image space, one camera per slide,
/// exported through PowerPoint's own COM `Slide.Export`, each mark's
/// centroid recovered and the whole 16-correspondence set least-squares
/// fitted:
///
/// * **The map is affine.** Fitting a projective homography (8 degrees of
///   freedom) instead of an affine (6) buys nothing: 0.278 px rms against
///   0.275 px on the very camera the corpus authors, and the flat control
///   slide with no `a:scene3d` at all measures 0.553 px on the identical
///   metric. Perspective cameras are a different story and are excluded
///   here — see [`crate::scene`]'s callers — because they measure 10.4 px
///   affine against 0.13 px projective, i.e. genuinely not affine.
/// * **Each angle acts on its own axis.** `lat` alone foreshortens the
///   vertical by `cos(lat)` (measured 0.7641 at lat=40°, cos 40° =
///   0.76604); `lon` alone foreshortens the horizontal by `cos(lon)`
///   (measured 0.7078 at lon=315°, cos 315° = 0.70711); `rev` alone is a
///   plain in-plane rotation (measured `[[0, 1.0025], [-1.0025, 0]]` at
///   rev=270°, exactly `Rz(270°)`).
/// * **They compose as `Rz(rev) · Rx(lat) · Ry(-lon)`, projected by
///   dropping the depth row.** On the corpus's own
///   `lat=40°, lon=315°, rev=270°` that predicts
///   `[[0.4545, 0.7660], [-0.7071, 0]]` against a measured
///   `[[0.4541, 0.7651], [-0.7078, 0]]` — under 0.15 px of corner
///   displacement on that fixture's box.
/// * **It generalizes past the corpus's own angles.** Two further probe
///   slides author rotations picked to share nothing with the fixture's —
///   `(20°, 50°, 10°)` and `(70°, 200°, 300°)`. The first's measured
///   matrix inverts back to `(19.97°, 49.92°, 9.98°)`; the second's
///   measures `[[-0.1924, 0.2965], [0.9739, 0.1699]]` against a predicted
///   `[[-0.1915, 0.2962], [0.9745, 0.1710]]`. So this is the projection,
///   not a curve fitted through one deck.
/// * **The map is centre-relative and size-independent.** The same camera
///   on a box translated by (1in, 0.5in) fits the identical matrix to five
///   decimals, and on a half-size and a 3:1 box to three.
/// * **`a:rot` replaces the preset's own rotation; it does not add to
///   it.** `prst="isometricRightUp"` with `lat="0" lon="0" rev="0"`
///   exports *byte-identically* to a bare `prst="orthographicFront"`, and
///   the same preset with the corpus's rotation exports byte-identically
///   to `orthographicFront` carrying that rotation. So for this family the
///   preset name selects only the projection type, and every pixel of the
///   result is in the three angles.
///
/// A preset camera's *own* default rotation is deliberately **not**
/// modelled: it is measurable the same way, but no corpus deck authors an
/// orthographic-family preset without an explicit `a:rot`, so there is no
/// fixture that would catch it being wrong. Such a shape keeps the flat
/// rendering it has today.
#[must_use]
pub fn scene3d_camera_transform(
    off_x: i64,
    off_y: i64,
    ext_cx: i64,
    ext_cy: i64,
    lat_60kdeg: i32,
    lon_60kdeg: i32,
    rev_60kdeg: i32,
) -> Option<Affine2Fx> {
    if normalize_rot_60k(lat_60kdeg) == 0
        && normalize_rot_60k(lon_60kdeg) == 0
        && normalize_rot_60k(rev_60kdeg) == 0
    {
        return None;
    }
    let (sin_lat, cos_lat) = sincos_60kdeg(lat_60kdeg);
    let (sin_lon, cos_lon) = sincos_60kdeg(lon_60kdeg);
    let (sin_rev, cos_rev) = sincos_60kdeg(rev_60kdeg);

    // `Rz(rev) . Rx(lat) . Ry(-lon)` with its depth row dropped, then
    // conjugated by `diag(1, -1)` because this module's y axis points down
    // where a rotation matrix's points up. Written out in this module's
    // own `[[a, c], [b, d]]` layout, with `sin(lat) * sin(lon)` shared by
    // the two entries that need it so it rounds once, not twice.
    let sin_lat_lon = fx_mul_add(sin_lat, sin_lon, 0, 0);
    let a = fx_mul_add(cos_rev, cos_lon, sin_rev, sin_lat_lon);
    let b = fx_mul_add(cos_rev, sin_lat_lon, -sin_rev, cos_lon);
    let c = fx_mul_add(sin_rev, cos_lat, 0, 0);
    let d = fx_mul_add(cos_rev, cos_lat, 0, 0);

    // Same centre and same one-rounding-site centring step
    // [`shape_local_transform`] uses, so a camera and a shape rotation
    // land on the identical pivot.
    let cx = off_x + round_emu(i128::from(ext_cx), 2);
    let cy = off_y + round_emu(i128::from(ext_cy), 2);
    let linear = Affine2Fx {
        a,
        b,
        c,
        d,
        e: 0,
        f: 0,
    };
    let (lx, ly) = linear.apply_linear(cx, cy);
    Some(Affine2Fx {
        a,
        b,
        c,
        d,
        e: cx - lx,
        f: cy - ly,
    })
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

    /// The commonest `a:camera` in the corpus by two orders of magnitude
    /// is `orthographicFront` with `lat="0" lon="0" rev="0"` (or no
    /// `a:rot` at all, which reaches this the same way): 100 of the 185
    /// corpus decks carry one. It must be *exactly* nothing, not a
    /// near-identity matrix, or every one of them moves.
    #[test]
    fn a_zero_camera_rotation_is_no_transform_at_all() {
        assert_eq!(
            scene3d_camera_transform(100, 200, 3000, 4000, 0, 0, 0),
            None
        );
        // 360 degrees is the same rotation written differently.
        assert_eq!(
            scene3d_camera_transform(100, 200, 3000, 4000, 21_600_000, 0, 0),
            None
        );
    }

    /// `rev` alone is a plain in-plane rotation — measured as
    /// `[[0, 1.0025], [-1.0025, 0]]` at `rev=270°`, which is `Rz(270°)` to
    /// the export's own noise floor — but in the **opposite sense** from
    /// `a:xfrm@rot`, which this module takes clockwise-positive. So a
    /// revolution-only camera must build the identical matrix to a shape
    /// rotation of `-rev`, and *not* to one of `+rev`.
    ///
    /// That sign is the same one `xenon_model::lift`'s own
    /// `scene3d_camera_rot_60kdeg` measured independently, off a different
    /// fixture and by a different method (corner-pixel extraction from a
    /// PowerPoint export of
    /// `Test_Examples/pptx/lo_oox_camera-rotation-revolution-nonwps.pptx`).
    /// Two independent measurements landing on the same rule is most of
    /// why this test is worth having.
    #[test]
    fn a_revolution_only_camera_is_the_opposite_sense_from_a_shape_rotation() {
        let cam = scene3d_camera_transform(0, 0, 4_000_000, 2_000_000, 0, 0, 5_400_000)
            .expect("90 degrees is not the identity");
        let negated = shape_local_transform(0, 0, 4_000_000, 2_000_000, -5_400_000, false, false);
        assert_eq!(
            (cam.a, cam.b, cam.c, cam.d, cam.e, cam.f),
            (
                negated.a, negated.b, negated.c, negated.d, negated.e, negated.f
            ),
            "camera rev=+90 deg is the same picture as a:xfrm@rot=-90 deg"
        );
        let same_sign = shape_local_transform(0, 0, 4_000_000, 2_000_000, 5_400_000, false, false);
        assert_ne!(
            (cam.b, cam.c),
            (same_sign.b, same_sign.c),
            "and is NOT the same picture as a:xfrm@rot=+90 deg"
        );
    }

    /// `lat` alone foreshortens the vertical by `cos(lat)` and leaves the
    /// horizontal alone; `lon` alone does the mirror of that. Both
    /// measured one probe slide each (lat=40°, lon=315°).
    #[test]
    fn each_camera_angle_foreshortens_its_own_axis() {
        let lat = scene3d_camera_transform(0, 0, 1_000_000, 1_000_000, 2_400_000, 0, 0)
            .expect("40 degrees is not the identity");
        assert_eq!((lat.a, lat.b, lat.c), (FX_ONE, 0, 0));
        assert_eq!(lat.d, sincos_60kdeg(2_400_000).1); // cos 40 deg

        let lon = scene3d_camera_transform(0, 0, 1_000_000, 1_000_000, 0, 18_900_000, 0)
            .expect("315 degrees is not the identity");
        assert_eq!((lon.b, lon.c, lon.d), (0, 0, FX_ONE));
        assert_eq!(lon.a, sincos_60kdeg(18_900_000).1); // cos 315 deg
    }

    /// The corpus's own camera
    /// (`Test_Examples/pptx/lo_oox_Scene3d_pureImage.pptx`, `lat=40°
    /// lon=315° rev=270°` on a 3158943x1019478 EMU box), against the
    /// matrix PowerPoint's own export of that camera measures:
    /// `[[0.4541, -0.7651], [0.7078, 0.0000]]` in this module's y-down
    /// frame.
    ///
    /// The tolerance is 1/1000 of full scale, which is the *measurement's*
    /// own spread — re-measuring the same slide at 1x, 2x and 4x export
    /// dimensions moves these entries by up to 0.0008 — and which on that
    /// box is a quarter pixel of corner displacement (its half-extents are
    /// 165.8 x 53.5 px, so an 0.001 error in every entry moves a corner by
    /// 0.22 px). Tightening it further would be pinning noise.
    #[test]
    fn the_corpus_camera_matches_the_powerpoint_export_it_was_measured_from() {
        let m = scene3d_camera_transform(
            2_589_344, 2_369_986, 3_158_943, 1_019_478, 2_400_003, 18_899_998, 16_200_000,
        )
        .expect("a rotating camera");
        // Q16.16 of the four measured numbers, and 1/1000 of full scale
        // as the tolerance -- all integers, so this test states the same
        // thing the geometry path itself computes in.
        const TOL: i64 = FX_ONE / 1000;
        for (got, want) in [
            (m.a, 29_786),  // 0.4541
            (m.b, 46_389),  // 0.7078
            (m.c, -50_141), // -0.7651
            (m.d, 0),       // 0.0000
        ] {
            assert!(
                (got - want).abs() < TOL,
                "measured {want}, built {got} (Q16.16)"
            );
        }
        // Centre-relative: the box centre is the one fixed point.
        let cx = 2_589_344 + 3_158_943 / 2;
        let cy = 2_369_986 + 1_019_478 / 2;
        let (px, py) = m.apply_point(cx, cy);
        assert!((px - cx).abs() <= 1 && (py - cy).abs() <= 1);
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
