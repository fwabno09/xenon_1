//! PowerPoint's 3-D shape shading: a shape under `a:scene3d` (and `a:sp3d`), seen through the front orthographic camera.
//!
//! Everything here was measured on PowerPoint's own exports of generated decks (`tools/ppt-calibration/gen_3d_decks.py`, fitted by `fit_3d_model.py`
//! into [`crate::light3d_tables`]). What the measurements say, and what this module does with a shape's own painted layer (its fill and its outline,
//! nothing else -- the text on a 3-D shape is not lit):
//!
//! * **The picture depends on the surface NORMAL only.** With a front orthographic camera and directional lights, a point's colour is a function of which
//!   way its surface faces. A disc whose circle bevel is as wide and as high as its radius is a hemisphere, so PowerPoint's picture of one is the whole
//!   colour-by-normal map of its rig, material and base colour; that is how every table here was read.
//! * **A rig is an ambient term and two or three directional lights** ([`RigModel`]); each light also throws a highlight around the half vector of
//!   itself and the view ([`Lobe`]).
//! * **The arithmetic is in gamma space, on the 8-bit values**: `out = Q(base * D(n)) + S(n)`, `D` the diffuse light at the normal and `S` the highlight.
//!   PowerPoint keeps the diffuse product of a SOLID fill at 129 levels ([`quantise`]) and adds the highlight before the final rounding; a gradient or a
//!   picture is lit without that step (a lit gradient's values fall on odd and even levels alike, a lit solid grey's never do).
//! * **A material** ([`MaterialModel`]) scales the highlight and sets its sharpness; a few also darken or lighten towards grazing normals, glow at the
//!   rim, or are see-through (`clear`, `translucentPowder`).
//! * **A bevel preset is a fixed profile** scaled by the bevel's width and height ([`crate::light3d_tables::PROFILES`]); the bevel runs inwards from the
//!   painted layer's OUTER outline (the line's outer edge when the shape has one), with mitred corners.
//! * **The lights turn with the shape** (a shape turned 180 degrees has its dark edge on top) and with the rig's own `dir` / `rev`; a flip moves nothing.

use crate::light3d_tables::{MATERIALS, PROFILES, RIGS, S_NODES};

/// One directional light of a rig: where it comes FROM (`y` down the slide, `z` towards the viewer) and its diffuse colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Light {
    pub(crate) dir: [f32; 3],
    pub(crate) colour: [f32; 3],
}

/// One highlight of a rig: the half vector it sits at and its colour (8-bit units) for the default material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Lobe {
    pub(crate) half: [f32; 3],
    pub(crate) colour: [f32; 3],
}

/// A light rig as PowerPoint lights a surface with it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RigModel {
    pub(crate) ambient: [f32; 3],
    pub(crate) lights: &'static [Light],
    pub(crate) highlights: &'static [Lobe],
}

/// A preset material: `lit = Q(base * (kd * E(s) * D + kt * L / 255)) + ks * L + R(s) + kw * 255 * D`, `out = alpha * lit + (1 - alpha) * backdrop`,
/// `s` the sine of the normal's tilt, `E` and `R` the edge and rim tables over [`S_NODES`], `alpha = a + b * n_z`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MaterialModel {
    pub(crate) kd: f32,
    pub(crate) kt: f32,
    pub(crate) ks: f32,
    pub(crate) shininess: f32,
    pub(crate) kw: f32,
    /// `flat`: the diffuse light is 1 whatever the rig.
    pub(crate) unlit: bool,
    pub(crate) edge: [f32; 9],
    pub(crate) rim: [f32; 9],
    pub(crate) alpha: (f32, f32),
}

/// A light rig preset (`a:lightRig@rig`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightRig(u8);

/// A surface material preset (`a:sp3d@prstMaterial`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceMaterial(u8);

/// A bevel preset (`a:bevelT@prst`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BevelPreset(u8);

fn index_of<T>(table: &[(&str, T)], name: &str) -> Option<u8> {
    table
        .iter()
        .position(|(n, _)| *n == name)
        .and_then(|i| u8::try_from(i).ok())
}

impl LightRig {
    /// The rig of that `ST_LightRigType` name, or `None` for a name PowerPoint does not have.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        index_of(&RIGS, name).map(Self)
    }
    fn model(self) -> &'static RigModel {
        &RIGS[usize::from(self.0)].1
    }
}

impl SurfaceMaterial {
    /// The material of that `ST_PresetMaterialType` name (`legacyWireframe` is not a lit surface and has none here).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        index_of(&MATERIALS, name).map(Self)
    }
    /// `warmMatte`: what a shape has when its `a:sp3d` names no material, or when it has an `a:scene3d` and no `a:sp3d` at all.
    #[must_use]
    pub fn default_material() -> Self {
        Self(index_of(&MATERIALS, "warmMatte").unwrap_or(0))
    }
    fn model(self) -> &'static MaterialModel {
        &MATERIALS[usize::from(self.0)].1
    }
}

impl BevelPreset {
    /// The bevel of that `ST_BevelPresetType` name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        index_of(&PROFILES, name).map(Self)
    }
    /// `circle`: what `a:bevelT` is when it names no preset.
    #[must_use]
    pub fn default_preset() -> Self {
        Self(index_of(&PROFILES, "circle").unwrap_or(0))
    }
    /// The profile's slope `dz/dt` at `t` (the distance from the edge in units of the bevel's width), `z` in units of its height; 0 from `t = 1` on.
    fn slope(self, t: f32) -> f32 {
        if !(0.0..1.0).contains(&t) {
            return 0.0;
        }
        let table = &PROFILES[usize::from(self.0)].1;
        // samples sit at (k + 0.5) / 128
        let f = (t * 128.0 - 0.5).clamp(0.0, 127.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let k = (f.floor() as usize).min(126);
        #[allow(clippy::cast_precision_loss)]
        let frac = f - k as f32;
        table[k] + (table[k + 1] - table[k]) * frac
    }
}

/// A shape's top bevel: `a:bevelT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bevel3d {
    /// The profile.
    pub preset: BevelPreset,
    /// `@w`, EMU: how far the bevel runs in from the outline.
    pub width_emu: i64,
    /// `@h`, EMU: how high it rises.
    pub height_emu: i64,
}

/// How one shape is lit: what `xenon-core` resolves from the shape's `a:scene3d` / `a:sp3d` (its own, or its theme effect style's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape3dPaint {
    /// The light rig.
    pub rig: LightRig,
    /// How far the rig is turned about the view axis, clockwise on the slide, in 60000ths of a degree: `a:lightRig@dir` (`t` 0, `r` 90 degrees, `b` 180,
    /// `l` 270, the diagonals between) plus `a:rot@rev`.
    pub rig_turn_60kdeg: i32,
    /// The surface material.
    pub material: SurfaceMaterial,
    /// The top bevel, if the shape has one.
    pub bevel: Option<Bevel3d>,
}

/// One of PowerPoint's 129 levels, in 8-bit units.
const LEVEL: f32 = 255.0 / 128.0;

/// PowerPoint's rounding of a lit diffuse product: `x` in 8-bit units is cut DOWN to one of 129 levels. Every grey level under the `harsh` rig (factor
/// 0.84) and under `contrasting` (factor 1) comes out exactly so: below the middle the export only ever holds even values, above it odd ones.
fn quantise(x: f32) -> f32 {
    (x / LEVEL + 1.0e-4).floor() * LEVEL
}

/// A piecewise-linear table over [`S_NODES`] read at `s`.
fn table_at(table: &[f32; 9], s: f32) -> f32 {
    let s = s.clamp(0.0, 1.0);
    for k in 0..S_NODES.len() - 1 {
        if s <= S_NODES[k + 1] {
            let span = S_NODES[k + 1] - S_NODES[k];
            let f = if span > 0.0 {
                (s - S_NODES[k]) / span
            } else {
                0.0
            };
            return table[k] + (table[k + 1] - table[k]) * f;
        }
    }
    table[S_NODES.len() - 1]
}

/// What a surface point looks like, before its base colour is known: `colour = quantise(base * mul) + add`, at opacity `alpha`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shade {
    pub(crate) mul: [f32; 3],
    pub(crate) add: [f32; 3],
    pub(crate) alpha: f32,
}

impl Shade {
    /// The lit colour of a base colour (8-bit values in, 8-bit values out). `solid`: the base is a solid fill's colour, whose lit product PowerPoint
    /// keeps at 129 levels. A gradient's or a picture's colour is lit as it is: on `ctrl3d.pptx`'s lit gradients that is within 0.3 to 0.9 levels of
    /// PowerPoint's export, where the 129 levels are 0.5 to 1.3 off (the one case they suit better is `threePt` / `warmMatte`, whose export sits 0.8
    /// under the plain product plus highlight: a remainder this model does not explain).
    pub(crate) fn apply(&self, base: [f32; 3], solid: bool) -> [f32; 3] {
        let mut out = [0.0; 3];
        for c in 0..3 {
            let lit = base[c] * self.mul[c];
            out[c] = (if solid { quantise(lit) } else { lit } + self.add[c]).clamp(0.0, 255.0);
        }
        out
    }
}

/// A rig and a material ready to shade normals: the rig already turned by the shape's own rotation and its `dir` / `rev`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shader {
    rig: &'static RigModel,
    material: &'static MaterialModel,
    cos_turn: f32,
    sin_turn: f32,
}

impl Shader {
    /// `turn_deg`: how far the lights are turned clockwise on the slide (the shape's rotation plus the rig's own turn).
    pub(crate) fn new(paint: &Shape3dPaint, shape_turn_deg: f32) -> Self {
        #[allow(clippy::cast_precision_loss)]
        let turn = (shape_turn_deg + paint.rig_turn_60kdeg as f32 / 60_000.0).to_radians();
        Self {
            rig: paint.rig.model(),
            material: paint.material.model(),
            cos_turn: turn.cos(),
            sin_turn: turn.sin(),
        }
    }

    /// The shade of a surface whose normal, on the slide, is `(nx, ny, nz)` (`y` down, `z` towards the viewer; any length).
    pub(crate) fn at(&self, nx: f32, ny: f32, nz: f32) -> Shade {
        let len = (nx * nx + ny * ny + nz * nz).sqrt();
        let (nx, ny, nz) = if len > 0.0 {
            (nx / len, ny / len, nz / len)
        } else {
            (0.0, 0.0, 1.0)
        };
        // into the rig's own frame: undo the clockwise turn
        let (rx, ry) = (
            nx * self.cos_turn + ny * self.sin_turn,
            -nx * self.sin_turn + ny * self.cos_turn,
        );
        let m = self.material;
        let mut diffuse = self.rig.ambient;
        for light in self.rig.lights {
            let d = (rx * light.dir[0] + ry * light.dir[1] + nz * light.dir[2]).max(0.0);
            for (sum, colour) in diffuse.iter_mut().zip(light.colour) {
                *sum += d * colour;
            }
        }
        let mut highlight = [0.0f32; 3];
        if m.ks > 0.0 || m.kt > 0.0 {
            for lobe in self.rig.highlights {
                let d = (rx * lobe.half[0] + ry * lobe.half[1] + nz * lobe.half[2]).max(0.0);
                if d > 0.0 {
                    let p = d.powf(m.shininess);
                    for (sum, colour) in highlight.iter_mut().zip(lobe.colour) {
                        *sum += p * colour;
                    }
                }
            }
        }
        let s = (1.0 - nz * nz).max(0.0).sqrt();
        let (edge, rim) = (table_at(&m.edge, s), table_at(&m.rim, s));
        let mut shade = Shade {
            mul: [0.0; 3],
            add: [0.0; 3],
            alpha: (m.alpha.0 + m.alpha.1 * nz).clamp(0.0, 1.0),
        };
        for c in 0..3 {
            let lit = if m.unlit { 1.0 } else { diffuse[c] };
            shade.mul[c] = m.kd * edge * lit + m.kt * highlight[c] / 255.0;
            shade.add[c] = m.ks * highlight[c] + rim + m.kw * 255.0 * diffuse[c];
        }
        shade
    }
}

/// How far inside the painted silhouette each pixel's centre lies, in pixels: the distance to the nearest pixel that is not fully covered, taken to that
/// pixel's own edge by its coverage (a pixel covered `a` has the outline `a - 0.5` px beyond its centre). `f32::INFINITY` where the window holds no such
/// pixel at all (a shape cut on every side by the canvas). `alpha` is the window's coverage, row by row.
///
/// The exact two-pass Euclidean transform (columns, then the lower envelope of parabolas along each row), keeping WHICH pixel was nearest so its
/// coverage can be read.
pub(crate) fn inner_distance(alpha: &[u8], w: usize, h: usize) -> Vec<f32> {
    const FAR: i64 = i64::MAX / 4;
    let mut column = vec![FAR; w * h]; // squared vertical distance to the nearest source in the pixel's own column
    let mut source_row = vec![0u32; w * h];
    for x in 0..w {
        let mut last: Option<usize> = None;
        for y in 0..h {
            if alpha[y * w + x] < 255 {
                last = Some(y);
            }
            if let Some(sy) = last {
                #[allow(clippy::cast_possible_wrap)]
                let d = (y - sy) as i64;
                column[y * w + x] = d * d;
                #[allow(clippy::cast_possible_truncation)]
                {
                    source_row[y * w + x] = sy as u32;
                }
            }
        }
        let mut next: Option<usize> = None;
        for y in (0..h).rev() {
            if alpha[y * w + x] < 255 {
                next = Some(y);
            }
            if let Some(sy) = next {
                #[allow(clippy::cast_possible_wrap)]
                let d = (sy - y) as i64;
                if d * d < column[y * w + x] {
                    column[y * w + x] = d * d;
                    #[allow(clippy::cast_possible_truncation)]
                    {
                        source_row[y * w + x] = sy as u32;
                    }
                }
            }
        }
    }
    let mut out = vec![f32::INFINITY; w * h];
    let mut hull: Vec<usize> = Vec::with_capacity(w); // columns of the parabolas on the lower envelope
    let mut bound: Vec<f64> = Vec::with_capacity(w + 1); // where each takes over
    for y in 0..h {
        hull.clear();
        bound.clear();
        let f = |q: usize| column[y * w + q];
        for q in 0..w {
            if f(q) >= FAR {
                continue;
            }
            loop {
                let Some(&p) = hull.last() else {
                    hull.push(q);
                    bound.push(f64::NEG_INFINITY);
                    break;
                };
                // where parabola q drops below parabola p
                #[allow(clippy::cast_precision_loss)]
                let s = ((f(q) + (q * q) as i64) - (f(p) + (p * p) as i64)) as f64
                    / (2.0 * (q as f64 - p as f64));
                if s <= bound[hull.len() - 1] {
                    hull.pop();
                    bound.pop();
                } else {
                    hull.push(q);
                    bound.push(s);
                    break;
                }
            }
        }
        if hull.is_empty() {
            continue;
        }
        let mut k = 0;
        for x in 0..w {
            #[allow(clippy::cast_precision_loss)]
            while k + 1 < hull.len() && bound[k + 1] < x as f64 {
                k += 1;
            }
            let q = hull[k];
            #[allow(clippy::cast_possible_wrap)]
            let dx = x as i64 - q as i64;
            #[allow(clippy::cast_precision_loss)]
            let d = ((dx * dx + f(q)) as f64).sqrt() as f32;
            let coverage = f32::from(alpha[source_row[y * w + q] as usize * w + q]) / 255.0;
            out[y * w + x] = if alpha[y * w + x] < 255 {
                // an edge pixel itself: the outline runs through it
                f32::from(alpha[y * w + x]) / 255.0 - 0.5
            } else {
                d - 0.5 + coverage
            };
        }
    }
    out
}

/// The geometry a layer is lit with.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LitGeometry {
    /// The bevel, in device pixels: `(preset, width, height)`.
    pub(crate) bevel: Option<(BevelPreset, f32, f32)>,
    /// The shape's own rotation, clockwise on the slide, in degrees.
    pub(crate) shape_turn_deg: f32,
    /// The layer holds a solid fill (not a gradient or a picture): its lit colours stay on PowerPoint's 129 levels.
    pub(crate) solid_base: bool,
}

/// How many points across a bevel pixel are shaded and averaged: a narrow bevel's profile turns through tens of degrees inside one pixel.
const BEVEL_SUBSAMPLES: usize = 4;

/// Light a shape's own painted layer in place. `pixels` is premultiplied RGBA, `stride` pixels a row; the window `(x0, y0, w, h)` holds everything the
/// shape painted. Every covered pixel's colour becomes the lit colour of what was painted there, and its coverage is cut by the material's opacity.
pub(crate) fn light_layer(
    pixels: &mut [u8],
    stride: usize,
    window: (usize, usize, usize, usize),
    paint: &Shape3dPaint,
    geometry: &LitGeometry,
) {
    let (x0, y0, w, h) = window;
    if w == 0 || h == 0 {
        return;
    }
    let shader = Shader::new(paint, geometry.shape_turn_deg);
    let face = shader.at(0.0, 0.0, 1.0);
    let bevel = geometry.bevel.filter(|&(_, bw, bh)| bw > 0.0 && bh > 0.0);
    let distance = bevel.map(|_| {
        let alpha: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| pixels[((y0 + y) * stride + x0 + x) * 4 + 3])
            .collect();
        inner_distance(&alpha, w, h)
    });
    let at = |d: &[f32], x: usize, y: usize| d[y * w + x];
    for y in 0..h {
        for x in 0..w {
            let i = ((y0 + y) * stride + x0 + x) * 4;
            let a = pixels[i + 3];
            if a == 0 {
                continue;
            }
            let cover = f32::from(a) / 255.0;
            let base = [
                f32::from(pixels[i]) / cover,
                f32::from(pixels[i + 1]) / cover,
                f32::from(pixels[i + 2]) / cover,
            ];
            let (colour, opacity) = match (bevel, distance.as_deref()) {
                (Some((preset, bw, bh)), Some(d)) if at(d, x, y) < bw + 0.5 => {
                    let here = at(d, x, y);
                    // which way the surface rises: up the distance field
                    let left = if x > 0 { at(d, x - 1, y) } else { here };
                    let right = if x + 1 < w { at(d, x + 1, y) } else { here };
                    let up = if y > 0 { at(d, x, y - 1) } else { here };
                    let down = if y + 1 < h { at(d, x, y + 1) } else { here };
                    let finite = |v: f32| if v.is_finite() { v } else { here };
                    let (gx, gy) = (finite(right) - finite(left), finite(down) - finite(up));
                    let len = (gx * gx + gy * gy).sqrt();
                    if len < 1.0e-3 || !here.is_finite() {
                        (face.apply(base, geometry.solid_base), face.alpha)
                    } else {
                        let (gx, gy) = (gx / len, gy / len);
                        let mut sum = [0.0f32; 3];
                        let mut alpha_sum = 0.0;
                        for k in 0..BEVEL_SUBSAMPLES {
                            #[allow(clippy::cast_precision_loss)]
                            let offset = (k as f32 + 0.5) / BEVEL_SUBSAMPLES as f32 - 0.5;
                            let t = (here + offset).max(0.0) / bw;
                            let slope = preset.slope(t) * bh / bw;
                            // the surface rises along (gx, gy): its normal leans the other way
                            let shade = shader.at(-gx * slope, -gy * slope, 1.0);
                            let c = shade.apply(base, geometry.solid_base);
                            for ch in 0..3 {
                                sum[ch] += c[ch];
                            }
                            alpha_sum += shade.alpha;
                        }
                        #[allow(clippy::cast_precision_loss)]
                        let n = BEVEL_SUBSAMPLES as f32;
                        ([sum[0] / n, sum[1] / n, sum[2] / n], alpha_sum / n)
                    }
                }
                _ => (face.apply(base, geometry.solid_base), face.alpha),
            };
            let new_cover = cover * opacity;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                // PowerPoint rounds the lit colour to a whole level before anything is blended over it
                pixels[i] = ((colour[0] + 0.5).floor() * new_cover + 0.5) as u8;
                pixels[i + 1] = ((colour[1] + 0.5).floor() * new_cover + 0.5) as u8;
                pixels[i + 2] = ((colour[2] + 0.5).floor() * new_cover + 0.5) as u8;
                pixels[i + 3] = (new_cover * 255.0 + 0.5) as u8;
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn paint(rig: &str, material: &str) -> Shape3dPaint {
        Shape3dPaint {
            rig: LightRig::from_name(rig).expect("rig"),
            rig_turn_60kdeg: 0,
            material: SurfaceMaterial::from_name(material).expect("material"),
            bevel: None,
        }
    }

    fn face(rig: &str, material: &str, base: [u8; 3]) -> [u8; 3] {
        let shade = Shader::new(&paint(rig, material), 0.0).at(0.0, 0.0, 1.0);
        let c = shade.apply(
            [f32::from(base[0]), f32::from(base[1]), f32::from(base[2])],
            true,
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        [(c[0] + 0.5) as u8, (c[1] + 0.5) as u8, (c[2] + 0.5) as u8]
    }

    /// PowerPoint's own faces (`face3d.pptx`, the middle of a flat rectangle under each rig and material): a matte surface is the base colour times the
    /// rig's face factor, cut to 129 levels -- 128 under `harsh` is 106, 64 is 52 (not the 53.5 a plain product rounds to), and under `contrasting`,
    /// whose diffuse light is exactly 1, 79 / 129 / 189 come back as 78 / 128 / 187.
    #[test]
    fn a_matte_face_is_the_base_times_the_rigs_factor_at_129_levels() {
        assert_eq!(face("harsh", "matte", [128, 64, 255]), [106, 52, 213]);
        assert_eq!(face("contrasting", "matte", [79, 129, 189]), [78, 128, 187]);
        assert_eq!(face("flat", "matte", [0, 64, 128]), [0, 64, 128]);
        // threePt lifts a mid grey to 133 and clips white; legacyNormal2 more than halves it
        assert_eq!(face("threePt", "matte", [128, 64, 255]), [133, 66, 255]);
        assert_eq!(face("legacyNormal2", "matte", [128, 255, 0])[2], 0);
        let dim = face("legacyNormal2", "matte", [128, 255, 0]);
        assert!(
            (i32::from(dim[0]) - 58).abs() <= 2 && (i32::from(dim[1]) - 118).abs() <= 2,
            "{dim:?}"
        );
        // a coloured rig tints: `chilly` leaves red and green and lifts blue (128 -> 128 / 128 / 133)
        let chilly = face("chilly", "matte", [128, 128, 128]);
        assert!(
            chilly[2] > chilly[0]
                && (i32::from(chilly[2]) - 133).abs() <= 2
                && (i32::from(chilly[0]) - 128).abs() <= 2,
            "{chilly:?}"
        );
    }

    /// The default material adds its highlight's tail on top of the matte face (`threePt`: 5 levels on black, 138 on a mid grey), `flat` has no shading
    /// at all, and the see-through ones let the white slide through: `clear` on black reads 230 (a tenth of the surface, nine tenths of the paper).
    #[test]
    fn a_materials_face_is_its_own() {
        let warm = face("threePt", "warmMatte", [0, 128, 64]);
        assert!(
            (i32::from(warm[0]) - 5).abs() <= 3,
            "black under threePt / warmMatte: {warm:?}"
        );
        assert!(
            (i32::from(warm[1]) - 138).abs() <= 3 && (i32::from(warm[2]) - 71).abs() <= 3,
            "{warm:?}"
        );
        assert_eq!(
            face("harsh", "flat", [128, 64, 200]),
            face("contrasting", "matte", [128, 64, 200]),
            "flat ignores the rig's diffuse light"
        );
        let shade = Shader::new(&paint("chilly", "clear"), 0.0).at(0.0, 0.0, 1.0);
        assert!(
            (shade.alpha - 0.1).abs() < 0.01,
            "clear is a tenth opaque face on: {}",
            shade.alpha
        );
        let powder = Shader::new(&paint("chilly", "translucentPowder"), 0.0).at(0.0, 0.0, 1.0);
        assert!(
            (powder.alpha - 0.7).abs() < 0.01,
            "translucentPowder is seven tenths opaque face on: {}",
            powder.alpha
        );
        let edge_on = Shader::new(&paint("chilly", "translucentPowder"), 0.0).at(0.8, 0.0, 0.6);
        assert!(
            (edge_on.alpha - 0.42).abs() < 0.01,
            "and 0.7 n_z elsewhere: {}",
            edge_on.alpha
        );
    }

    /// Under `threePt` the main light is up and to the left: a surface leaning towards the top is brighter than the face, one leaning to the right far
    /// darker (PowerPoint's matte hemisphere on a base of 64 reads 64 at 60 degrees up, 20 at 60 degrees right, 37 down, 42 left; 66 at the pole).
    #[test]
    fn the_light_falls_as_powerpoints_hemisphere_shows_it() {
        let shader = Shader::new(&paint("threePt", "matte"), 0.0);
        let read = |nx: f32, ny: f32| {
            let nz = (1.0 - nx * nx - ny * ny).sqrt();
            shader.at(nx, ny, nz).apply([64.0; 3], true)[0]
        };
        let s = 60.0f32.to_radians().sin();
        for (name, got, want) in [
            ("pole", read(0.0, 0.0), 66.0),
            ("up", read(0.0, -s), 64.0),
            ("right", read(s, 0.0), 20.0),
            ("down", read(0.0, s), 37.0),
            ("left", read(-s, 0.0), 42.0),
        ] {
            assert!(
                (got - want).abs() <= 4.0,
                "{name}: {got}, PowerPoint's hemisphere has {want}"
            );
        }
        // a gradient's or a picture's colours are lit without the 129 levels: 79 under a rig of factor 1 stays 79, where a solid 79 comes back as 78
        let level = Shader::new(&paint("contrasting", "matte"), 0.0).at(0.0, 0.0, 1.0);
        assert!(
            (level.apply([79.0; 3], false)[0] - 79.0).abs() < 1.0e-3
                && (level.apply([79.0; 3], true)[0] - 77.7).abs() < 0.1
        );
        // a rig turned a quarter clockwise (`dir="r"`) lights what faces right as it lit what faced up
        let turned = Shader::new(
            &Shape3dPaint {
                rig_turn_60kdeg: 5_400_000,
                ..paint("threePt", "matte")
            },
            0.0,
        );
        let nz = (1.0 - s * s).sqrt();
        assert!((turned.at(s, 0.0, nz).apply([64.0; 3], true)[0] - read(0.0, -s)).abs() < 0.01);
        // and so does the shape's own rotation
        let shape_turned = Shader::new(&paint("threePt", "matte"), 90.0);
        assert!(
            (shape_turned.at(s, 0.0, nz).apply([64.0; 3], true)[0] - read(0.0, -s)).abs() < 0.01
        );
    }

    /// The profiles PowerPoint's edge-on views show: `angle` is a straight chamfer (slope 1 all the way), `circle` a quarter circle (steep at the edge,
    /// level at the bevel's inner end, 0.577 = tan 30 degrees half way), and nothing rises past the bevel's width.
    #[test]
    fn bevel_profiles_are_the_ones_measured_edge_on() {
        let angle = BevelPreset::from_name("angle").unwrap();
        let circle = BevelPreset::from_name("circle").unwrap();
        for t in [0.01, 0.3, 0.77, 0.99] {
            assert!((angle.slope(t) - 1.0).abs() < 1.0e-4);
        }
        assert!(
            (circle.slope(0.5) - 0.577).abs() < 0.01,
            "{}",
            circle.slope(0.5)
        );
        assert!(circle.slope(0.02) > 4.0 && circle.slope(0.98) < 0.05);
        assert_eq!(circle.slope(1.0), 0.0);
        assert_eq!(circle.slope(-0.1), 0.0);
        assert_eq!(BevelPreset::default_preset(), circle);
        // softRound climbs steeply over its first sixth and then comes back down to the face
        let soft = BevelPreset::from_name("softRound").unwrap();
        assert!(
            soft.slope(0.05) > 2.0 && soft.slope(0.4) < -0.5,
            "{} {}",
            soft.slope(0.05),
            soft.slope(0.4)
        );
    }

    /// The inner distance of a 6 x 5 block of full pixels in an empty window: half a pixel at the rim, a pixel more per ring; a half-covered rim pixel
    /// has the outline through its own centre.
    #[test]
    fn inner_distance_counts_from_the_silhouettes_edge() {
        let (w, h) = (10usize, 9usize);
        let mut alpha = vec![0u8; w * h];
        for y in 2..7 {
            for x in 2..8 {
                alpha[y * w + x] = 255;
            }
        }
        let d = inner_distance(&alpha, w, h);
        assert!(
            (d[2 * w + 2] - 0.5).abs() < 1.0e-5,
            "corner pixel: {}",
            d[2 * w + 2]
        );
        assert!(
            (d[4 * w + 2] - 0.5).abs() < 1.0e-5
                && (d[4 * w + 3] - 1.5).abs() < 1.0e-5
                && (d[4 * w + 4] - 2.5).abs() < 1.0e-5
        );
        assert!(
            (d[4 * w + 5] - 2.5).abs() < 1.0e-5,
            "the middle of five rows is 2.5 px from top and bottom: {}",
            d[4 * w + 5]
        );
        assert!(d[0] < 0.0, "outside: {}", d[0]);
        // a rim of half-covered pixels on the left: the outline runs through their centres, so the full pixels beside them are 1, 2, ... px in
        for y in 2..7 {
            alpha[y * w + 1] = 128;
        }
        let d = inner_distance(&alpha, w, h);
        assert!(d[4 * w + 1].abs() < 0.01, "{}", d[4 * w + 1]);
        assert!(
            (d[4 * w + 2] - 1.0).abs() < 0.01 && (d[4 * w + 3] - 2.0).abs() < 0.01,
            "{} {}",
            d[4 * w + 2],
            d[4 * w + 3]
        );
        // nothing uncovered anywhere: no edge to measure from
        assert!(inner_distance(&[255u8; 12], 4, 3)
            .iter()
            .all(|v| v.is_infinite()));
    }

    /// A bevelled square under `threePt`: PowerPoint's own bevel (`bevel3d.pptx`, a circle bevel 40 px wide and 16 px high on a mid grey) is brightest
    /// along the top (199 to 201 against a face of 138), darkest along the right (33 to 110), and the face inside the bevel is flat.
    #[test]
    fn a_bevelled_square_is_bright_on_top_and_dark_on_the_right() {
        let (w, h) = (120usize, 120usize);
        let mut pixels = vec![0u8; w * h * 4];
        for y in 10..110 {
            for x in 10..110 {
                let i = (y * w + x) * 4;
                pixels[i..i + 4].copy_from_slice(&[128, 128, 128, 255]);
            }
        }
        let lit = Shape3dPaint {
            bevel: Some(Bevel3d {
                preset: BevelPreset::default_preset(),
                width_emu: 0,
                height_emu: 0,
            }),
            ..paint("threePt", "warmMatte")
        };
        let geometry = LitGeometry {
            bevel: Some((BevelPreset::default_preset(), 30.0, 12.0)),
            shape_turn_deg: 0.0,
            solid_base: true,
        };
        light_layer(&mut pixels, w, (0, 0, w, h), &lit, &geometry);
        let px = |x: usize, y: usize| i32::from(pixels[(y * w + x) * 4]);
        let face = px(60, 60);
        assert!((face - 138).abs() <= 3, "face {face}");
        assert_eq!(px(55, 55), face, "the face is flat");
        assert!(
            px(60, 18) > face + 30,
            "top bevel {} against face {face}",
            px(60, 18)
        );
        assert!(
            px(101, 60) < face - 20,
            "right bevel {} against face {face}",
            px(101, 60)
        );
        assert!(
            px(18, 60) < face && px(18, 60) > px(101, 60),
            "left bevel {} between",
            px(18, 60)
        );
        assert_eq!(pixels[(60 * w + 5) * 4 + 3], 0, "nothing outside the shape");
        assert_eq!(pixels[(60 * w + 60) * 4 + 3], 255);
        // turned half way round, the shape carries its light with it: what was the top is now the bottom
        let mut turned = vec![0u8; w * h * 4];
        for y in 10..110 {
            for x in 10..110 {
                let i = (y * w + x) * 4;
                turned[i..i + 4].copy_from_slice(&[128, 128, 128, 255]);
            }
        }
        light_layer(
            &mut turned,
            w,
            (0, 0, w, h),
            &lit,
            &LitGeometry {
                shape_turn_deg: 180.0,
                ..geometry
            },
        );
        assert_eq!(i32::from(turned[(101 * w + 60) * 4]), px(60, 18));
    }
}
