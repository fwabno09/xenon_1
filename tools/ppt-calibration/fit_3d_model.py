"""Fit PowerPoint's 3-D shape shading (light rigs, materials, bevel profiles) from the exports of `gen_3d_decks.py`, and write it as one JSON model
(and, with `--rust`, as the table module the engine compiles in).

usage: python -X utf8 -I fit_3d_model.py MATCAP.npz FACE.csv SIDE_PROFILES.json SLOPES.json OUT.json [--rust OUT.rs] [--quick]

  MATCAP.npz           `report_3d_matcap.py EXPORT/matcap3d matcap3d_cases.json --npz`: every hemisphere on a 65 x 65 grid of normals
  FACE.csv             `report_3d_face.py EXPORT/face3d face3d_cases.json --csv`: the face colour of every rig x material x base
  SIDE_PROFILES.json   the edge-on views of `side3d.pptx` (each preset's profile where it rises)
  SLOPES.json          the lit cross-sections of `profile3d.pptx` inverted to slopes (each preset's profile where it comes back down)

The model (everything in GAMMA space, on 8-bit values, as PowerPoint computes it):

    lit   = Q(base * (kd * E(s) * D(n) + kt * L(n) / 255)) + ks * L(n) + R(s) + kw * 255 * D(n)
    out   = alpha(s) * lit + (1 - alpha(s)) * backdrop

  D(n)  the rig's diffuse light at the normal n: ambient + sum_i C_i max(0, n . L_i)        (1 for the material `flat`)
  L(n)  the rig's highlight: sum_j S_j max(0, n . H_j)^m, H_j the half vector of light j and the view
  s     the sine of the normal's tilt from the view axis;  E, R: per material tables over s;  Q: PowerPoint's 129-level rounding of the diffuse product.
"""
import csv
import json
import math
import sys

import numpy as np
from scipy.ndimage import gaussian_filter, maximum_filter
from scipy.optimize import least_squares, nnls

argv = sys.argv[1:]
RUST = None
QUICK = "--quick" in argv
if QUICK:
    argv.remove("--quick")
if "--rust" in argv:
    i = argv.index("--rust")
    RUST = argv[i + 1]
    del argv[i:i + 2]
NPZ, FACE_CSV, SIDE_JSON, SLOPE_JSON, OUT = argv[:5]
npz = np.load(NPZ)
FACE = [r for r in csv.DictReader(open(FACE_CSV, encoding="utf-8")) if r["name"].startswith("face_")]

RIGS = [
    "threePt", "balanced", "soft", "harsh", "flood", "contrasting", "morning", "sunrise", "sunset", "chilly", "freezing", "flat", "twoPt", "glow", "brightRoom",
    "legacyFlat1", "legacyFlat2", "legacyFlat3", "legacyFlat4", "legacyNormal1", "legacyNormal2", "legacyNormal3", "legacyNormal4",
    "legacyHarsh1", "legacyHarsh2", "legacyHarsh3", "legacyHarsh4",
]
MATERIALS = ["warmMatte", "matte", "plastic", "metal", "dkEdge", "softEdge", "flat", "softmetal", "clear", "powder", "translucentPowder", "legacyMatte", "legacyPlastic", "legacyMetal"]
PROBE_RIGS = ["threePt", "harsh", "soft", "chilly", "flat", "twoPt", "contrasting", "glow"]
BEVELS = ["circle", "relaxedInset", "cross", "coolSlant", "angle", "softRound", "convex", "slope", "divot", "riblet", "hardEdge", "artDeco"]
S_NODES = [0.0, 0.2, 0.4, 0.55, 0.7, 0.8, 0.88, 0.94, 1.0]      # the sine of the tilt at which E and R are tabulated
GRID = 65
HALF = GRID // 2
BASE = 64.0
STEP = 255.0 / 128.0           # one of PowerPoint's 129 levels, in 8-bit units

ii, jj = np.meshgrid(np.arange(GRID), np.arange(GRID))
NX = (ii - HALF) / HALF
NY = (jj - HALF) / HALF
R2 = NX * NX + NY * NY
INSIDE = R2 <= 0.93 ** 2
NZ = np.sqrt(np.clip(1 - R2, 0, 1))
N = np.stack([NX[INSIDE], NY[INSIDE], NZ[INSIDE]], axis=1)
SIN = np.sqrt(R2[INSIDE])


def hemi(rig, material, base):
    for key in (f"mc_{rig}_{material}_{base}", f"mc_{rig}_default_{base}" if material == "warmMatte" else None):
        if key and key in npz.files:
            return npz[key].astype(float)[INSIDE]
    return None


def quant(x):
    """PowerPoint's rounding of a lit diffuse product (8-bit units in, 8-bit units out)."""
    return np.minimum(255.0, np.floor(np.floor(np.asarray(x, dtype=float) / STEP + 1e-9) * STEP + 0.5))


# ---------------------------------------------------------------- 1. the rigs' diffuse light
def face_factor(rig):
    """The matte face's factor per channel: the middle of the range of f for which quant(f * base) reproduces the measured faces."""
    out = []
    for c, key in enumerate("rgb"):
        pts = [(int(r["base"][2 * c:2 * c + 2], 16), float(r[key])) for r in FACE if r["rig"] == rig and r["material"] == "matte"]
        b = np.array([p[0] for p in pts if p[0] > 0], dtype=float)
        o = np.array([p[1] for p in pts if p[0] > 0])
        best = None
        for f in np.arange(0.02, 2.5, 0.0005):
            pred = quant(f * b)
            use = (pred < 255) | (o < 255)
            miss = np.abs(pred[use] - o[use])
            score = (int((miss > 1.01).sum()), float(miss.sum()))
            if best is None or score < best[0]:
                best = (score, f, f)
            elif score == best[0]:
                best = (score, best[1], f)
        out.append((best[1] + best[2]) / 2)
    out = np.array(out)
    if np.ptp(out) < 0.012:          # a white rig: one factor for the three channels
        out[:] = out.mean()
    if np.abs(out - 1.0).max() < 0.012:
        out[:] = 1.0
    return out


def unit_dirs(p):
    out = []
    for k in range(len(p) // 2):
        az, pol = p[2 * k], p[2 * k + 1]
        out.append([math.sin(pol) * math.cos(az), math.sin(pol) * math.sin(az), math.cos(pol)])
    return np.array(out)


def diffuse_design(L, normals):
    return np.stack([np.ones(len(normals))] + [np.clip(normals @ l, 0, None) for l in L], axis=1)


POLE = np.array([[0.0, 0.0, 1.0]])
POLE_WEIGHT = 60.0


def fit_diffuse(rig):
    mc = hemi(rig, "matte", "404040")
    Y = (mc + 0.5 * STEP) / BASE              # the floor of the 129-level rounding loses half a level on average
    F = face_factor(rig)
    if mc.std(axis=0).max() < 0.7:
        return {"ambient": F.tolist(), "lights": [], "face": F.tolist(), "rms": 0.0}

    def solve(p):
        L = unit_dirs(p)
        A = np.concatenate([diffuse_design(L, N), POLE_WEIGHT * diffuse_design(L, POLE)], axis=0)
        coef = np.zeros((A.shape[1], 3))
        res = []
        for c in range(3):
            y = np.concatenate([Y[:, c], [POLE_WEIGHT * F[c]]])
            x, _ = nnls(A, y)
            coef[:, c] = x
            res.append(A @ x - y)
        return coef, np.concatenate(res)

    chosen = None
    rng = np.random.default_rng(7)
    for K in (1, 2, 3):
        best = None
        for _ in range(8 if QUICK else 30):
            p0 = np.concatenate([[rng.uniform(-math.pi, math.pi), rng.uniform(0.2, 2.4)] for _ in range(K)])
            try:
                r = least_squares(lambda p: solve(p)[1], p0, method="trf", max_nfev=300)
            except Exception:
                continue
            cost = float((r.fun ** 2).mean()) ** 0.5
            if best is None or cost < best[0]:
                best = (cost, r.x)
        coef, _ = solve(best[1])
        L = unit_dirs(best[1])
        rms = float(((diffuse_design(L, N) @ coef - Y) ** 2).mean()) ** 0.5 * BASE
        if chosen is None or rms < chosen[0] * 0.8:
            chosen = (rms, L, coef)
    rms, L, coef = chosen
    grey = np.abs(coef - coef.mean(axis=1, keepdims=True)).max() < 0.01
    if grey:
        coef = np.repeat(coef.mean(axis=1, keepdims=True), 3, axis=1)
    lights = [{"dir": l.tolist(), "colour": c.tolist()} for l, c in zip(L, coef[1:]) if c.max() > 2e-3]
    return {"ambient": coef[0].tolist(), "lights": lights, "face": F.tolist(), "rms": rms}


def diffuse_at(rig_model, normals):
    """D(n), shape (len(normals), 3)."""
    out = np.tile(np.array(rig_model["ambient"]), (len(normals), 1))
    for light in rig_model["lights"]:
        out += np.clip(normals @ np.array(light["dir"]), 0, None)[:, None] * np.array(light["colour"])[None, :]
    return out


# ---------------------------------------------------------------- 2. the rigs' highlights
def half_of(p):
    out = []
    for k in range(len(p) // 2):
        x, y = p[2 * k], p[2 * k + 1]
        r = x * x + y * y
        if r >= 1:
            s = math.sqrt(r)
            out.append([x / s, y / s, 0.0])
        else:
            out.append([x, y, math.sqrt(1 - r)])
    return np.array(out)


def lobe_design(Hs, normals, m):
    return np.stack([np.clip(normals @ h, 0, None) ** m for h in Hs], axis=1) if len(Hs) else np.zeros((len(normals), 0))


def face_value(rig, material, base):
    """The measured face colour (three channels) of a rig / material / base, or None."""
    for r in FACE:
        if r["rig"] == rig and r["material"] == material and r["base"] == base:
            return np.array([float(r["r"]), float(r["g"]), float(r["b"])])
    return None


def find_half_vectors(rig):
    """Where the default material's highlights sit on the black hemisphere (fitted at exponent 30)."""
    full = npz[f"mc_{rig}_default_000000"].astype(float)
    Y = full[INSIDE]
    lum = np.nan_to_num(full.mean(axis=2), nan=0.0)
    if lum.max() < 3:
        return np.zeros((0, 3))
    sm = gaussian_filter(lum, 1.0)
    peaks = np.argwhere((sm == maximum_filter(sm, size=9)) & (sm > 0.08 * sm.max()) & (R2 <= 0.95 ** 2))
    peaks = sorted(peaks, key=lambda jk: -sm[jk[0], jk[1]])[:4]
    p0 = []
    for j, i in peaks:
        p0 += [(i - HALF) / HALF, (j - HALF) / HALF]

    def res(p):
        A = lobe_design(half_of(p), N, 30.0)
        out = []
        for c in range(3):
            x, _ = nnls(A, Y[:, c])
            out.append(A @ x - Y[:, c])
        return np.concatenate(out)

    r = least_squares(res, np.array(p0), method="trf", max_nfev=300)
    return half_of(r.x)


POLE_SPEC_WEIGHT = 400.0


def highlight_colours(rig, Hs, m):
    """The lobes' colours at exponent m: the black hemisphere and, heavily, the black FACE (the pole, which no mesh smears). Returns (colours, cost)."""
    if len(Hs) == 0:
        return np.zeros((0, 3)), 0.0
    Y = npz[f"mc_{rig}_default_000000"].astype(float)[INSIDE]
    face = face_value(rig, "warmMatte", "000000")
    A = np.concatenate([lobe_design(Hs, N, m), POLE_SPEC_WEIGHT * lobe_design(Hs, POLE, m)], axis=0)
    coef = np.zeros((len(Hs), 3))
    cost = 0.0
    for c in range(3):
        y = np.concatenate([Y[:, c], [POLE_SPEC_WEIGHT * face[c]]])
        x, rn = nnls(A, y)
        coef[:, c] = x
        cost += rn * rn
    return coef, cost


def fit_highlights():
    """Every rig's half vectors, then ONE exponent for the default material (the one that explains hemispheres and faces best), then the colours at it."""
    halves = {rig: find_half_vectors(rig) for rig in RIGS}
    best = None
    for m in np.arange(18.0, 60.1, 2.0):
        cost = sum(highlight_colours(rig, halves[rig], m)[1] for rig in RIGS)
        if best is None or cost < best[0]:
            best = (cost, float(m))
    m_w = best[1]
    out = {}
    for rig in RIGS:
        coef, _ = highlight_colours(rig, halves[rig], m_w)
        Y = npz[f"mc_{rig}_default_000000"].astype(float)[INSIDE]
        grey = np.abs(Y - Y.mean(axis=1, keepdims=True)).max() < 1.5
        lobes = []
        for h, c in zip(halves[rig], coef):
            if c.max() < 1.0:
                continue
            if grey:
                c = np.repeat(c.mean(), 3)
            lobes.append({"half": h.tolist(), "colour": c.tolist()})
        out[rig] = lobes
    return m_w, out


def highlight_at(rig_model, normals, m):
    """L(n) at exponent m, shape (len(normals), 3), in 8-bit units."""
    out = np.zeros((len(normals), 3))
    for lobe in rig_model["highlights"]:
        out += (np.clip(normals @ np.array(lobe["half"]), 0, None) ** m)[:, None] * np.array(lobe["colour"])[None, :]
    return out


# ---------------------------------------------------------------- 3. the materials
ALPHA_LAW = {"clear": (1.0, -0.9), "translucentPowder": (0.0, 0.7)}       # alpha = a + b * n_z
# which parts of the model a material may use (everything else stays at kd = 1, E = 1, R = 0, kt = kw = 0)
FREE = {
    "matte": set(), "legacyMatte": set(),
    "warmMatte": {"fixed_warm"},
    "plastic": {"ks", "m"}, "legacyPlastic": {"ks", "m"}, "flat": {"ks", "m"}, "clear": {"ks", "m", "rim"}, "translucentPowder": {"ks", "m", "rim"},
    "softmetal": {"ks", "m", "kt"}, "legacyMetal": {"kd", "kt", "m"},
    "dkEdge": {"ks", "m", "edge"}, "softEdge": {"ks", "m", "edge", "rim"}, "metal": {"ks", "m", "kt", "edge", "rim"},
    "powder": {"kd", "kw", "ks", "m", "edge", "rim"},
}
FACE_WEIGHT = 60.0
THIN = slice(None, None, 3)          # every third hemisphere sample: plenty, and three times faster


def alpha_of(material, nz):
    a, b = ALPHA_LAW.get(material, (1.0, 0.0))
    return a + b * nz


def table_at(nodes, s):
    return np.interp(s, S_NODES, nodes)


def fit_material(material, rigs, m_warm):
    free = FREE[material]
    unlit = material == "flat"
    n_nodes = len(S_NODES)
    Nt, SINt = N[THIN], SIN[THIN]
    alpha = alpha_of(material, Nt[:, 2])
    alpha0 = alpha_of(material, 1.0)
    data = []
    for rig in PROBE_RIGS:
        g, k = hemi(rig, material, "404040"), hemi(rig, material, "000000")
        if g is None or k is None:
            continue
        data.append((rig, g[THIN, 1], k[THIN, 1], diffuse_at(rigs[rig], Nt)[:, 1]))
    faces = []
    for rig in RIGS:
        fk, fg = face_value(rig, material, "000000"), face_value(rig, material, "808080")
        if fk is not None and fg is not None:
            faces.append((rig, fk[1], fg[1], diffuse_at(rigs[rig], POLE)[0, 1]))

    def unpack(q):
        ks = q[0] if "ks" in free else (1.0 if "fixed_warm" in free else 0.0)
        m = math.exp(q[1]) if "m" in free else m_warm
        kt = q[2] if "kt" in free else 0.0
        kd = q[3] if "kd" in free else 1.0
        kw = q[4] if "kw" in free else 0.0
        E = q[5:5 + n_nodes] if "edge" in free else np.ones(n_nodes)
        Rr = q[5 + n_nodes:5 + 2 * n_nodes] if "rim" in free else np.zeros(n_nodes)
        return ks, m, kt, kd, kw, E, Rr

    def shade(q, rig, normals, sines, D, base, al):
        ks, m, kt, kd, kw, E, Rr = unpack(q)
        L = highlight_at(rigs[rig], normals, m)[:, 1]
        Dm = np.ones_like(D) if unlit else D
        add = ks * L + table_at(Rr, sines) + kw * 255.0 * D
        prop = base * (kd * table_at(E, sines) * Dm + kt * L / 255.0)
        lit = (prop - (0.5 * STEP if base > 0 else 0.0)) + add
        return al * np.clip(lit, 0, 255) + (1 - al) * 255.0

    def residual(q):
        res = []
        for rig, g, k, D in data:
            res.append(shade(q, rig, Nt, SINt, D, BASE, alpha) - g)
            res.append(shade(q, rig, Nt, SINt, D, 0.0, alpha) - k)
        for rig, fk, fg, D0 in faces:
            d0 = np.array([D0])
            res.append(FACE_WEIGHT * (shade(q, rig, POLE, np.zeros(1), d0, 0.0, alpha0) - fk))
            res.append(FACE_WEIGHT * (shade(q, rig, POLE, np.zeros(1), d0, 128.0, alpha0) - min(fg, 255.0)) * (0.0 if fg >= 254.5 else 1.0))
        _, _, _, _, _, E, Rr = unpack(q)
        res.append(3.0 * np.diff(E, 2))
        res.append(0.3 * np.diff(Rr, 2))
        res.append(np.array([40.0 * (E[0] - 1.0), 2.0 * Rr[0] if material != "powder" else 0.0]))
        return np.concatenate(res)

    lo = np.array([0.0, math.log(2.0), 0.0, 0.0, 0.0] + [0.0] * n_nodes + [0.0] * n_nodes)
    hi = np.array([12.0, math.log(400.0), 4.0, 1.5, 1.0] + [2.5] * n_nodes + [255.0] * n_nodes)
    best = None
    for m0 in ((m_warm,) if "m" not in free else (8.0, 30.0, 100.0)):
        q0 = np.array([1.0, math.log(m0), 0.2, 1.0, 0.3] + [1.0] * n_nodes + [1.0] * n_nodes)
        r = least_squares(residual, np.clip(q0, lo + 1e-9, hi - 1e-9), bounds=(lo, hi), method="trf", max_nfev=80 if QUICK else 400)
        cost = float((r.fun ** 2).mean()) ** 0.5
        if best is None or cost < best[0]:
            best = (cost, r.x)
    q = best[1]
    ks, m, kt, kd, kw, E, Rr = unpack(q)
    rms = []
    for rig, g, k, D in data:
        rms.append((rig, float(np.sqrt(((shade(q, rig, Nt, SINt, D, BASE, alpha) - g) ** 2).mean())), float(np.sqrt(((shade(q, rig, Nt, SINt, D, 0.0, alpha) - k) ** 2).mean()))))
    return {
        "kd": float(kd), "kt": float(kt), "ks": float(ks), "shininess": float(m), "kw": float(kw), "unlit": unlit,
        "edge": [float(v) for v in E], "rim": [float(v) for v in Rr], "alpha": list(ALPHA_LAW.get(material, (1.0, 0.0))),
        "rms": rms,
    }


# ---------------------------------------------------------------- 4. the bevel profiles
def fit_profiles():
    side = json.load(open(SIDE_JSON))
    slopes = json.load(open(SLOPE_JSON))
    out = {}
    T = (np.arange(128) + 0.5) / 128.0
    for preset in BEVELS:
        s = side["side_" + preset]
        t = np.array(s["t"])
        env = np.maximum.accumulate(np.clip(np.array(s["envelope"]), 0, None))
        env = env / env[t <= 1.0].max()
        if preset == "angle":
            slope = np.ones(128)
        elif preset == "circle":
            slope = (1 - T) / np.sqrt(1 - (1 - T) ** 2)
        else:
            rise = np.gradient(np.interp(T, t, env), T)
            fall = np.interp(T, (np.arange(100) + 0.5) / 100.0, np.array(slopes[preset]["slope_h10"]))
            # where the outline has stopped rising and the lit section says the surface comes back down, take the lit section
            top = float(T[np.argmax(np.interp(T, t, env) >= 0.985)]) if (np.interp(T, t, env) >= 0.985).any() else 1.0
            slope = np.where((T > top) & (fall < -0.02), fall, np.clip(rise, 0, None))
        out[preset] = [float(v) for v in slope]
    return out


# ---------------------------------------------------------------- run
model = {"shininess_warm": 0.0, "s_nodes": S_NODES, "rigs": {}, "materials": {}, "profiles": {}}
M_WARM, HIGHLIGHTS = fit_highlights()
model["shininess_warm"] = M_WARM
print("the default material's highlight exponent: %.1f" % M_WARM)
for rig in RIGS:
    m = fit_diffuse(rig)
    m["highlights"] = HIGHLIGHTS[rig]
    model["rigs"][rig] = m
    print("rig %-14s face %s  ambient %.3f  lights %d  highlights %d  rms %.2f" % (rig, np.round(m["face"], 3), m["ambient"][1], len(m["lights"]), len(m["highlights"]), m["rms"]))
for material in MATERIALS:
    m = fit_material(material, model["rigs"], M_WARM)
    model["materials"][material] = m
    print("material %-18s kd %.3f kt %.3f ks %.3f m %6.1f kw %.3f | edge %s | rim %s" % (
        material, m["kd"], m["kt"], m["ks"], m["shininess"], m["kw"], " ".join("%.2f" % v for v in m["edge"]), " ".join("%.0f" % v for v in m["rim"])))
    print("      rms grey/black by rig: " + "  ".join("%s %.1f/%.1f" % r for r in m["rms"]))
model["profiles"] = fit_profiles()
json.dump(model, open(OUT, "w"), indent=1)
print("wrote", OUT)

# ---- the face table against the model: every rig x material x base
worst = {}
for r in FACE:
    rig, material = r["rig"], r["material"]
    rm, mm = model["rigs"][rig], model["materials"][material]
    base = np.array([int(r["base"][i:i + 2], 16) for i in (0, 2, 4)], dtype=float)
    D = diffuse_at(rm, POLE)[0]
    L = highlight_at(rm, POLE, mm["shininess"])[0]
    Dm = np.ones(3) if mm["unlit"] else D
    lit = quant(base * (mm["kd"] * mm["edge"][0] * Dm + mm["kt"] * L / 255.0)) + mm["ks"] * L + mm["rim"][0] + mm["kw"] * 255.0 * D
    a = mm["alpha"][0] + mm["alpha"][1]
    pred = np.clip(a * np.clip(lit, 0, 255) + (1 - a) * 255.0, 0, 255)
    got = np.array([float(r["r"]), float(r["g"]), float(r["b"])])
    err = float(np.abs(pred - got).max())
    key = (material, "legacy" if rig.startswith("legacy") else "modern")
    worst.setdefault(key, []).append(err)
print("face table: |model - PowerPoint| (worst channel), mean / 90th percentile / max, by material and rig family")
for (material, fam), errs in sorted(worst.items()):
    e = np.array(errs)
    print("   %-18s %-6s %5.2f %5.2f %5.1f  (%d faces)" % (material, fam, e.mean(), np.percentile(e, 90), e.max(), len(e)))

if RUST:
    def arr(v, fmt="%.5f"):
        return "[" + ", ".join(fmt % x for x in v) + "]"

    lines = [
        "//! PowerPoint's light rigs, materials and bevel profiles as measured ([`crate::light3d`]).",
        "//!",
        "//! GENERATED by `tools/ppt-calibration/fit_3d_model.py` from PowerPoint's own exports of the `gen_3d_decks.py` lab. Do not edit by hand.",
        "#![allow(clippy::unreadable_literal, clippy::excessive_precision, clippy::approx_constant)]",
        "",
        "use crate::light3d::{Light, Lobe, MaterialModel, RigModel};",
        "",
        "/// The sine of the tilt at which a material's edge and rim tables are stated.",
        "pub(crate) const S_NODES: [f32; %d] = %s;" % (len(S_NODES), arr(S_NODES, "%.2f")),
        "",
        "pub(crate) const RIGS: [(&str, RigModel); %d] = [" % len(RIGS),
    ]
    for rig in RIGS:
        m = model["rigs"][rig]
        lines.append('    ("%s", RigModel {' % rig)
        lines.append("        ambient: %s," % arr(m["ambient"]))
        lines.append("        lights: &[" + ", ".join("Light { dir: %s, colour: %s }" % (arr(l["dir"]), arr(l["colour"])) for l in m["lights"]) + "],")
        lines.append("        highlights: &[" + ", ".join("Lobe { half: %s, colour: %s }" % (arr(l["half"]), arr(l["colour"], "%.2f")) for l in m["highlights"]) + "],")
        lines.append("    }),")
    lines.append("];")
    lines.append("")
    lines.append("pub(crate) const MATERIALS: [(&str, MaterialModel); %d] = [" % len(MATERIALS))
    for material in MATERIALS:
        m = model["materials"][material]
        lines.append('    ("%s", MaterialModel {' % material)
        lines.append("        kd: %.4f, kt: %.4f, ks: %.4f, shininess: %.2f, kw: %.4f, unlit: %s," % (m["kd"], m["kt"], m["ks"], m["shininess"], m["kw"], "true" if m["unlit"] else "false"))
        lines.append("        edge: %s," % arr(m["edge"], "%.4f"))
        lines.append("        rim: %s," % arr(m["rim"], "%.2f"))
        lines.append("        alpha: (%.2f, %.2f)," % tuple(m["alpha"]))
        lines.append("    }),")
    lines.append("];")
    lines.append("")
    lines.append("/// Each bevel preset's slope (`dz/dt`, `z` in units of the bevel's height and `t` the distance from the edge in units of its width) at 128 steps.")
    lines.append("pub(crate) const PROFILES: [(&str, [f32; 128]); %d] = [" % len(BEVELS))
    for preset in BEVELS:
        lines.append('    ("%s", %s),' % (preset, arr(model["profiles"][preset], "%.4f")))
    lines.append("];")
    open(RUST, "w", encoding="utf-8", newline="\n").write("\n".join(lines) + "\n")
    print("wrote", RUST)
