"""Fidelity metric (the project's `blur_abs`), rebuilt after a temp cleanup deleted the original tooling.

This reproduces `fleet/fidelity.py`'s numbers rather than inventing new ones,
so results stay comparable with everything already reported in this project:

  blur_abs = mean |blur(A, sigma=2.0) - blur(B, sigma=2.0)|   <- the headline
  mean_abs = mean |A - B|
  ssim     = gaussian-weighted SSIM at sigma 1.5 on luma

The original hand-rolled a separable gaussian with `radius = max(1, int(3*sigma))`
and edge padding. scipy's `gaussian_filter1d(mode="nearest", truncate=radius/sigma)`
picks the same radius (`int(truncate*sigma + 0.5)`) and the same kernel -- that
equivalence was measured at 1e-13 when `fastblur` was introduced -- so this is
the same metric, not a lookalike. Validate with `python fid2.py selftest`.

Ground truth now comes from the authoritative export tree, since the scratchpad
copies did not survive:  C:\\Code\\Xenon\\PPTX_PNG's\\<fixture>\\slideN.png
"""
import os
import re
import sys

import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter1d

ROOT = os.environ.get("XENON_ROOT", r"C:\Code\Xenon")
GT_ROOT = os.environ.get("XENON_GT_ROOT", os.path.join(ROOT, "PPTX_PNG's"))
PPTX_DIR = os.environ.get("XENON_PPTX_DIR", os.path.join(ROOT, "Test_Examples", "pptx"))
KNOWN_EXTS = (".pptx", ".pptm", ".ppt", ".potx", ".ppsx", ".key", ".png")


def to_stem(line):
    """Fixture stem from a path, tolerating dots inside the NAME.

    Four corpus fixtures carry dots in their names, so `splitext` silently
    truncates them; only strip an extension we actually recognise.
    """
    base = os.path.basename(line.strip())
    low = base.lower()
    for ext in KNOWN_EXTS:
        if low.endswith(ext):
            return base[: -len(ext)]
    return base


def split_slide(name):
    """('poi_x_s3') -> ('poi_x', 3);  ('poi_x') -> ('poi_x', 1)."""
    m = re.match(r"^(.*)_s(\d+)$", name)
    return (m.group(1), int(m.group(2))) if m else (name, 1)


def find_gt(name):
    stem, n = split_slide(name)
    p = os.path.join(GT_ROOT, stem, f"slide{n}.png")
    if os.path.exists(p):
        return p
    # A bare stem may itself end in _sN as part of the real fixture name.
    p = os.path.join(GT_ROOT, name, "slide1.png")
    return p if os.path.exists(p) else None


def gaussian_blur(arr, sigma=1.5):
    radius = max(1, int(sigma * 3))
    out = np.asarray(arr, dtype=np.float64)
    trunc = radius / sigma
    out = gaussian_filter1d(out, sigma, axis=0, mode="nearest", truncate=trunc)
    return gaussian_filter1d(out, sigma, axis=1, mode="nearest", truncate=trunc)


def ssim(a, b):
    C1, C2 = (0.01 * 255) ** 2, (0.03 * 255) ** 2
    mu1, mu2 = gaussian_blur(a), gaussian_blur(b)
    mu1s, mu2s, mu12 = mu1 * mu1, mu2 * mu2, mu1 * mu2
    s1 = gaussian_blur(a * a) - mu1s
    s2 = gaussian_blur(b * b) - mu2s
    s12 = gaussian_blur(a * b) - mu12
    num = (2 * mu12 + C1) * (2 * s12 + C2)
    den = (mu1s + mu2s + C1) * (s1 + s2 + C2)
    return float((num / den).mean())


def analyze(name, xdir):
    gt_path = find_gt(name)
    xp = os.path.join(xdir, name + ".png")
    if gt_path is None or not os.path.exists(xp):
        return None
    gt = Image.open(gt_path).convert("RGB")
    im = Image.open(xp).convert("RGB")
    if im.size != gt.size:
        im = im.resize(gt.size)
    A = np.asarray(gt, dtype=np.float64)
    B = np.asarray(im, dtype=np.float64)
    return dict(
        name=name,
        x_path=xp,
        gt_path=gt_path,
        mean_abs=float(np.abs(A - B).mean()),
        blur_abs=float(np.abs(gaussian_blur(A, 2.0) - gaussian_blur(B, 2.0)).mean()),
        ssim=ssim(np.asarray(gt.convert("L"), dtype=np.float64),
                  np.asarray(im.convert("L"), dtype=np.float64)),
    )


def _selftest():
    """The kernel identity the original relied on, re-proved locally."""
    rng = np.random.default_rng(7)
    a = rng.integers(0, 256, size=(97, 131)).astype(np.float64)
    for sigma in (1.5, 2.0):
        radius = max(1, int(sigma * 3))
        x = np.arange(-radius, radius + 1, dtype=np.float64)
        k = np.exp(-(x ** 2) / (2 * sigma ** 2))
        k /= k.sum()
        pad = np.pad(a, ((radius, radius), (0, 0)), mode="edge")
        ref = np.apply_along_axis(lambda m: np.convolve(m, k, "valid"), 0, pad)
        pad = np.pad(ref, ((0, 0), (radius, radius)), mode="edge")
        ref = np.apply_along_axis(lambda m: np.convolve(m, k, "valid"), 1, pad)
        d = float(np.abs(ref - gaussian_blur(a, sigma)).max())
        print(f"  sigma {sigma}: max |hand-rolled - scipy| = {d:.3e}")
        assert d < 1e-9, "NOT the same kernel -- do not score with this"
    print("  kernel identity OK")


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "selftest":
        _selftest()
    else:
        for n in sys.argv[1:]:
            r = analyze(n, ".")
            print(r)
