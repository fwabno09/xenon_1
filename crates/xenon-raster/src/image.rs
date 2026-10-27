//! Raster-image decode (SPEC-17's own MEDIA-REQ-1 asset-class policy
//! table row for "Raster images", promoted from "not decoded" to
//! "decoded" for **PNG**, then **JPEG**, then **GIF**, across three
//! rounds — `docs/decisions/media-intake-001-png-raster-decode.md` (PNG),
//! `docs/decisions/media-intake-002-jpeg-raster-decode.md` (JPEG, plus its
//! own companion crate audit,
//! `docs/decisions/dep-intake-008-zune-jpeg.md`), and
//! `docs/decisions/media-intake-004-gif-raster-decode.md` (GIF — the one
//! round of the three with **no** companion crate-audit doc, since
//! [`decode_gif`] is a from-scratch decoder, not a new dependency) record
//! the full MEDIA-REQ-4 sandboxing-checklist accounting for each,
//! including what is and is not covered.
//!
//! **Scope, stated plainly**: PNG ([`decode_png`]), JPEG
//! ([`decode_jpeg`]), and GIF ([`decode_gif`]), each its own independent,
//! format-specific function — this module does not attempt to sniff or
//! dispatch on format itself at all (that dispatch, "try PNG, then JPEG,
//! then GIF," lives at `xenon_raster::render`'s own paint-time call site,
//! not here). BMP/TIFF/WebP stay MEDIA-REQ-1's placeholder posture,
//! unchanged. All three decoders share this module's REL-REQ-5 posture:
//! fail closed (`None`) on any bytes that are not a well-formed,
//! decodable image of their own respective format — never panic, never
//! fabricate.
//!
//! **Resource ceiling (MEDIA-REQ-4(e))**: all three decoders reject,
//! before allocating any decode buffer, any image whose declared
//! `width * height` exceeds the same shared [`MAX_DECODED_PIXELS`] (100
//! megapixels, the exact number MEDIA-REQ-4 itself states as the
//! default) — [`decode_png`] checks it from the header (`read_info`)
//! before the expensive `next_frame` call, [`decode_jpeg`] checks it
//! from the header (`decode_headers`) before the expensive `decode`
//! call, [`decode_gif`] checks it from the Logical Screen Descriptor
//! before allocating any color table or pixel buffer (see its own doc
//! comment for its second, GIF-specific LZW-bomb mitigation on top of
//! this shared one). [`png::Decoder::set_limits`] additionally bounds
//! `decode_png`'s own decoder's internal intermediate allocations as
//! defense-in-depth, not just the final output size; `decode_jpeg` leaves
//! `zune_jpeg`'s own `DecoderOptions::max_scans` at its sane library
//! default (100) as its own analogous defense-in-depth layer against a
//! progressive-JPEG scan-count DoS vector, rather than disabling it (see
//! [`decode_jpeg`]'s own doc comment for the full account).

use crate::backend::{Duotone, ImageCrop, ImagePaint};

/// MEDIA-REQ-4(e)'s own stated default pixel-count budget.
pub const MAX_DECODED_PIXELS: u64 = 100_000_000;

/// The same budget, in bytes, used for [`png::Decoder::set_limits`] —
/// `MAX_DECODED_PIXELS` RGBA8 pixels' worth (4 bytes each), a defense-
/// in-depth ceiling on the decoder's *own* internal allocations (row
/// buffers, the deflate window), independent of the header-declared-
/// dimensions check this module also performs up front.
const MAX_DECODE_BYTES: usize = 400_000_000;

/// Decode `png_bytes` into straight-alpha RGBA8, then convert to the
/// **premultiplied** RGBA8 [`tiny_skia::PixmapRef::from_bytes`] requires
/// (its own doc comment: "the data is assumed to have premultiplied RGBA
/// pixels") — `r' = r * a / 255` per channel (integer, rounded down;
/// this is the one sanctioned "raster backend call boundary" float/pixel
/// exception this workspace's own B.2 guardrails already carve out for
/// paint-time color math, same posture `xenon_layout::color`'s own gamma
/// math takes, though this particular conversion needs no float at all).
///
/// `None` on: unparseable/truncated bytes, a bit depth other than 8 (16-
/// bit PNGs are downsampled to 8 via [`png::Transformations::
/// normalize_to_color8`], so this should not occur for a source PNG that
/// itself declares 8-bit — a stricter-than-necessary but honestly-scoped
/// choice, not attempted), or `width * height` exceeding
/// [`MAX_DECODED_PIXELS`] — REL-REQ-5 discipline throughout: never
/// panic, never fabricate a plausible-looking image from bytes that
/// aren't really a decodable PNG.

/// Attenuate a decoded image's alpha toward the edges of its VISIBLE
/// region -- `a:softEdge` for a picture, the image counterpart of
/// `crate::render::paint_soft_edge_fill`'s ring stack.
///
/// **The two use the same eight bands, deliberately.** That function
/// paints concentric rings at inflations `e_k = 2*sigma*(1 - 2k/7)`
/// offset inward by `rad`, with `sigma = rad/2.5`, so a pixel sitting
/// `d` inside the silhouette ends up at the cumulative weight of the
/// innermost ring that still covers it. Solving `rad - e_k <= d` gives
/// the band edges `d_k = rad * (0.2 + 1.6k/7)`, which is exactly the
/// ladder this function walks. A shape and a picture carrying the same
/// `rad` therefore fall off over the same distance and in the same
/// steps, rather than through two independently-tuned curves.
///
/// `near_px`/`far_px` are the feather distances at each edge measured in
/// IMAGE pixels: the caller converts `rad` from device px through the
/// image→device scale of each axis, so a stretched picture feathers over
/// the right number of device pixels rather than the right number of
/// source texels.
///
/// **Texels outside the visible region are zeroed, not left alone.**
/// The pattern map does not sample them, but a 2-tap filter at the
/// region boundary reaches one texel past it, and an un-feathered texel
/// there paints a hard line exactly where the effect is supposed to have
/// faded out. On `lo_sd_croppedTo0` that showed as a 3px red strip below
/// the ramp, and zeroing them is worth a further -0.019 blur there.
///
/// **Premultiplied, so the colour channels scale with the alpha.** The
/// buffer is `crate::backend::ImagePaint::premultiplied_rgba`; halving a
/// pixel's alpha without halving its RGB would leave a bright fringe
/// exactly where the effect is supposed to fade out.
pub fn feather_premultiplied_edges(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    visible: (u32, u32, u32, u32),
    feather_x_px: f32,
    feather_y_px: f32,
) {
    // `rad * (0.2 + 1.6k/7)` for k = 0..=7, the band edges derived in
    // this function's own doc comment.
    const BAND_EDGE: [f32; 8] = [
        0.2, 0.428_571_4, 0.657_142_9, 0.885_714_3, 1.114_285_8, 1.342_857_2, 1.571_428_6, 1.8,
    ];
    const BAND_ALPHA: [f32; 8] = [
        0.0431, 0.1265, 0.2837, 0.5000, 0.7163, 0.8735, 0.9569, 1.0,
    ];
    let (x0, y0, x1, y1) = visible;
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgba.len() != w * h * 4 {
        return;
    }
    if !(feather_x_px > 0.0) || !(feather_y_px > 0.0) {
        return;
    }
    let x1 = (x1 as usize).min(w);
    let y1 = (y1 as usize).min(h);
    let x0 = (x0 as usize).min(x1);
    let y0 = (y0 as usize).min(y1);
    // A feather wider than the region itself would drive every pixel to
    // zero; clamp it to half the region so the centre still paints
    // (REL-REQ-5: degrade, never blank the picture out).
    let fx = feather_x_px.min(((x1 - x0) as f32) / 2.0).max(0.0);
    let fy = feather_y_px.min(((y1 - y0) as f32) / 2.0).max(0.0);
    if !(fx > 0.0) || !(fy > 0.0) {
        return;
    }
    // `alpha_for(t)` with `t` the distance inside the edge as a FRACTION
    // of the feather width: the ladder above is in those units already.
    let alpha_for = |t: f32| -> f32 {
        if t >= BAND_EDGE[7] {
            return 1.0;
        }
        let mut a = 0.0;
        for k in 0..8 {
            if t >= BAND_EDGE[k] {
                a = BAND_ALPHA[k];
            } else {
                break;
            }
        }
        a
    };
    // **Everything outside the visible region goes to zero.** Those
    // texels are not sampled by the pattern map itself, but a 2-tap
    // filter at the region boundary reaches one texel past it, and an
    // un-feathered texel there paints a hard line exactly where the
    // effect is supposed to have faded out -- measured on
    // `lo_sd_croppedTo0`, whose bottom edge showed a 3px red strip below
    // the ramp before this.
    for y in 0..h {
        let row = y * w * 4;
        for x in 0..w {
            if y >= y0 && y < y1 && x >= x0 && x < x1 {
                continue;
            }
            let i = row + x * 4;
            for c in 0..4 {
                rgba[i + c] = 0;
            }
        }
    }
    for y in y0..y1 {
        let dy_near = (y - y0) as f32;
        let dy_far = (y1 - 1 - y) as f32;
        let ty = dy_near.min(dy_far) / fy;
        let row = y * w * 4;
        for x in x0..x1 {
            let dx_near = (x - x0) as f32;
            let dx_far = (x1 - 1 - x) as f32;
            let tx = dx_near.min(dx_far) / fx;
            let a = alpha_for(tx.min(ty));
            if a >= 1.0 {
                continue;
            }
            let i = row + x * 4;
            for c in 0..4 {
                // Round half up in integer arithmetic once the one
                // multiply is done, so the result is bit-identical on
                // every target (RN-INV-1).
                let v = (f32::from(rgba[i + c]) * a) + 0.5;
                rgba[i + c] = v as u8;
            }
        }
    }
}

/// One output sample's taps along one axis of [`resample_tent`]: the first source index it reads and its weights, which sum to 1.
fn tent_taps(src_n: usize, dst_n: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = src_n as f32 / dst_n as f32;
    // Shrinking widens the tent to the destination pixel's whole footprint (an antialiased bilinear: every source pixel under it counts, the
    // nearer to its centre the more); enlarging keeps the unit tent, which is plain bilinear.
    let support = scale.max(1.0);
    (0..dst_n)
        .map(|i| {
            let centre = (i as f32 + 0.5) * scale;
            let first = (centre - support).floor().max(0.0) as usize;
            let last = ((centre + support).ceil() as usize).min(src_n);
            let mut weights: Vec<f32> = (first..last)
                .map(|j| (1.0 - ((j as f32 + 0.5) - centre).abs() / support).max(0.0))
                .collect();
            let sum: f32 = weights.iter().sum();
            if sum > 0.0 {
                for w in &mut weights {
                    *w /= sum;
                }
            }
            (first, weights)
        })
        .collect()
}

/// A premultiplied RGBA8 picture resampled to `dst_w` x `dst_h` pixels by a separable tent filter (see [`tent_taps`]), or `None` for a degenerate
/// size or a buffer that is not `src_w * src_h * 4` bytes.
///
/// What the tile of a picture-filled run of text is made of: PowerPoint repeats such a fill at a whole-pixel period, so the picture is brought to
/// that size once, filtered, rather than minified by whatever the shader's two-tap bilinear does at the repeat (which aliases a fine pattern). The
/// channels are filtered as they are, premultiplied (a weighted mean of premultiplied pixels is the premultiplied weighted mean), then rounded
/// half up and kept within the alpha so the result is still a valid premultiplied picture. Every operation is a fixed-order `f32` sum, so the
/// bytes are the same on every target.
pub(crate) fn resample_tent(
    rgba: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Option<Vec<u8>> {
    let (sw, sh, dw, dh) = (
        src_w as usize,
        src_h as usize,
        dst_w as usize,
        dst_h as usize,
    );
    if sw == 0
        || sh == 0
        || dw == 0
        || dh == 0
        || rgba.len() != sw.checked_mul(sh)?.checked_mul(4)?
    {
        return None;
    }
    let xs = tent_taps(sw, dw);
    let ys = tent_taps(sh, dh);
    // every source row brought to `dw` columns
    let mut across = vec![0.0f32; dw * sh * 4];
    for y in 0..sh {
        let row = &rgba[y * sw * 4..(y + 1) * sw * 4];
        for (x, (first, weights)) in xs.iter().enumerate() {
            let mut acc = [0.0f32; 4];
            for (k, w) in weights.iter().enumerate() {
                let p = (first + k) * 4;
                for c in 0..4 {
                    acc[c] += w * f32::from(row[p + c]);
                }
            }
            across[(y * dw + x) * 4..(y * dw + x) * 4 + 4].copy_from_slice(&acc);
        }
    }
    // and then every column to `dh` rows
    let mut out = vec![0u8; dw * dh * 4];
    for (y, (first, weights)) in ys.iter().enumerate() {
        for x in 0..dw {
            let mut acc = [0.0f32; 4];
            for (k, w) in weights.iter().enumerate() {
                let p = ((first + k) * dw + x) * 4;
                for c in 0..4 {
                    acc[c] += w * across[p + c];
                }
            }
            let o = (y * dw + x) * 4;
            let alpha = (acc[3] + 0.5).clamp(0.0, 255.0) as u8;
            out[o + 3] = alpha;
            for c in 0..3 {
                out[o + c] = ((acc[c] + 0.5).clamp(0.0, 255.0) as u8).min(alpha);
            }
        }
    }
    Some(out)
}

/// A premultiplied RGBA8 tile of `w` x `h` pixels, repeated, moved by a fraction of a pixel to the right and down: `frac_x_sub`/`frac_y_sub` are
/// 1/256ths of a pixel in `0..256`. Each output pixel is the bilinear blend of the pixel at its own place and the one before it, the first column
/// (row) taking its predecessor from the last (the tile wraps), so the repeat of the result is the repeat of the tile laid down a fraction of a
/// pixel later, which is what bilinear sampling of the tile at a fractional origin gives.
///
/// What a pattern shader cannot do for a 1:1 tile: `tiny_skia` samples an identity-or-translate-only pattern with the nearest texel, whatever
/// the filter asked for, so a fractional origin would be rounded away. Whole-pixel tiles can carry the fraction in their own pixels instead.
/// Integer arithmetic throughout (weights in 1/256, product rounded half up), so the bytes are the same on every target; `None` for a buffer
/// that is not `w * h * 4` bytes or a degenerate size.
pub(crate) fn shift_tile_phase(
    rgba: &[u8],
    w: u32,
    h: u32,
    frac_x_sub: u32,
    frac_y_sub: u32,
) -> Option<Vec<u8>> {
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || rgba.len() != w.checked_mul(h)?.checked_mul(4)? {
        return None;
    }
    let (fx, fy) = (frac_x_sub.min(256), frac_y_sub.min(256));
    let (wx, wy) = ([256 - fx, fx], [256 - fy, fy]);
    let mut out = vec![0u8; rgba.len()];
    for y in 0..h {
        let rows = [y, (y + h - 1) % h];
        for x in 0..w {
            let cols = [x, (x + w - 1) % w];
            for c in 0..4 {
                let mut acc = 0u32;
                for (j, &row) in rows.iter().enumerate() {
                    for (i, &col) in cols.iter().enumerate() {
                        acc += wx[i] * wy[j] * u32::from(rgba[(row * w + col) * 4 + c]);
                    }
                }
                out[(y * w + x) * 4 + c] = ((acc + 32_768) >> 16) as u8;
            }
        }
    }
    Some(out)
}

#[must_use]
pub fn decode_png(png_bytes: &[u8]) -> Option<ImagePaint> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.set_limits(png::Limits {
        bytes: MAX_DECODE_BYTES,
    });
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let pixel_count = u64::from(info.width) * u64::from(info.height);
    if pixel_count == 0 || pixel_count > MAX_DECODED_PIXELS {
        return None;
    }

    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let output_info = reader.next_frame(&mut buf).ok()?;
    if output_info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let width = output_info.width;
    let height = output_info.height;
    let straight_rgba =
        to_straight_rgba8(&buf[..output_info.buffer_size()], output_info.color_type)?;

    Some(ImagePaint {
        width,
        height,
        premultiplied_rgba: premultiply(&straight_rgba),
        // Pure format decode has no per-shape crop context (the same
        // bytes may back several shapes with different `a:srcRect`s) --
        // `ImageCrop::NONE` here, the caller (`crate::render`'s own
        // paint dispatch) sets the shape's own resolved crop afterward.
        crop: ImageCrop::NONE,
        tile_px: None,
    })
}

/// Decode `jpeg_bytes` into premultiplied RGBA8, the direct JPEG sibling
/// of [`decode_png`] — same module, same [`MAX_DECODED_PIXELS`] budget
/// (shared, not duplicated per format), same [`ImagePaint`] output type,
/// same `None`-on-anything-not-cleanly-decodable REL-REQ-5 contract
/// (never panic, never fabricate a plausible-looking image from bytes
/// that aren't really a decodable JPEG). Design authority:
/// `docs/decisions/media-intake-002-jpeg-raster-decode.md` (the
/// MEDIA-REQ-4 sandboxing-checklist scoring for *using* this decoder on
/// untrusted, embedded bytes) and
/// `docs/decisions/dep-intake-008-zune-jpeg.md` (the crate audit itself
/// — licence, maintenance, unsafe surface, determinism, pins).
///
/// **Dependency safety note, load-bearing, not incidental**: this
/// function's own safety rests on this crate's own `Cargo.toml` pin,
/// `zune-jpeg = { workspace = true }` resolving to exactly `0.5.15` with
/// `default-features = false, features = ["std"]`. That feature pin
/// disables `zune-jpeg`'s own default `x86`/`neon` SIMD-acceleration
/// features, which removes every one of its (96, per
/// `dep-intake-008-zune-jpeg.md` §4) `unsafe` occurrences from the
/// compiled artifact — every single one lives inside those two
/// feature-gated modules and simply does not exist in the binary
/// otherwise. This is a de facto `forbid(unsafe_code)` outcome achieved
/// through Cargo feature selection, not the crate's own unconditional
/// attribute (unlike [`png`], which is `#![forbid(unsafe_code)]`
/// unconditionally regardless of its feature set) — a real, narrower
/// property than `decode_png`'s own dependency enjoys, and one a future
/// edit to this workspace's feature flags for `zune-jpeg` would need to
/// re-verify, not assume still holds.
///
/// **No alpha channel**: baseline JFIF JPEG carries no alpha channel at
/// all, so every pixel this function decodes is fully opaque by
/// construction — the straight-RGB8 bytes `zune_jpeg` returns are widened
/// to straight RGBA8 by appending a constant `255` alpha byte per pixel,
/// then still routed through the same shared [`premultiply`] helper
/// [`decode_png`] uses (premultiplying an always-255 alpha is a
/// mathematical no-op, expected and fine, not a sign anything is wrong —
/// this keeps "one premultiplication policy for this whole module" a
/// real property of the code, not an accident of which format happens to
/// have alpha).
///
/// **Resource ceiling (MEDIA-REQ-4(e))**: [`zune_jpeg::JpegDecoder::
/// decode_headers`] parses only the `SOF` marker (width/height), not the
/// entropy-coded scan data — `width * height` is checked against the
/// *same* shared [`MAX_DECODED_PIXELS`] budget [`decode_png`] already
/// enforces (not duplicated per format) and rejected, before the
/// expensive [`zune_jpeg::JpegDecoder::decode`] call is ever made,
/// mirroring `decode_png`'s own header-check-before-alloc structure
/// exactly. `zune_jpeg`'s own `DecoderOptions::max_scans` is left at its
/// sane library default (100 — a real, upstream-provided mitigation
/// against a progressive-JPEG scan-count DoS vector PNG has no
/// equivalent of) rather than disabled: this function never calls
/// `jpeg_set_max_scans`, so the default already applies via
/// [`zune_jpeg::JpegDecoder::new`]'s own internal `DecoderOptions::
/// default()`.
///
/// `None` on: unparseable/truncated bytes, `width * height` exceeding
/// [`MAX_DECODED_PIXELS`], or a decoded buffer whose length does not
/// equal `width * height * 3` (the expected straight-RGB8 byte count —
/// REL-REQ-5: never read out of bounds, never fabricate, the same
/// posture [`decode_png`] takes checking `output_info.bit_depth` before
/// trusting its own decode buffer).
#[must_use]
pub fn decode_jpeg(jpeg_bytes: &[u8]) -> Option<ImagePaint> {
    let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(jpeg_bytes));
    decoder.decode_headers().ok()?;
    let info = decoder.info()?;
    let pixel_count = u64::from(info.width) * u64::from(info.height);
    if pixel_count == 0 || pixel_count > MAX_DECODED_PIXELS {
        return None;
    }

    let straight_rgb = decoder.decode().ok()?;
    let width = u32::from(info.width);
    let height = u32::from(info.height);
    let expected_len = (width as usize) * (height as usize) * 3;
    if straight_rgb.len() != expected_len {
        return None;
    }
    // Reuses `to_straight_rgba8`'s own `Rgb` arm directly: JPEG's
    // straight-RGB8 -> straight-RGBA8-with-255-alpha transform is
    // byte-for-byte the identical logic PNG's own no-alpha RGB case
    // already needs, regardless of which format the bytes actually came
    // from -- not a near-duplicate worth writing twice.
    let straight_rgba = to_straight_rgba8(&straight_rgb, png::ColorType::Rgb)?;

    Some(ImagePaint {
        width,
        height,
        premultiplied_rgba: premultiply(&straight_rgba),
        crop: ImageCrop::NONE, // see decode_png's own identical note
        tile_px: None,
    })
}

/// Decode `gif_bytes` into premultiplied RGBA8 — the GIF sibling of
/// [`decode_png`]/[`decode_jpeg`], same module, same [`ImagePaint`] output
/// type, same `None`-on-anything-not-cleanly-decodable REL-REQ-5 contract
/// (never panic, never fabricate), but a genuinely different provenance:
/// **no crate dependency at all**. GIF (unlike PNG/JPEG,
/// `docs/decisions/dep-intake-008-zune-jpeg.md`) got no dep-intake round —
/// `docs/decisions/media-intake-002-jpeg-raster-decode.md`'s own "Not
/// adopted this round" list explicitly named GIF as needing "its own new
/// crate and its own dep-intake round"; this function instead promotes GIF
/// straight from MEDIA-REQ-1's "not decoded" posture with a from-scratch
/// GIF87a/GIF89a header parser plus a from-scratch LZW decompressor (the
/// well-documented, historically patent-free-since-2003 algorithm GIF
/// itself specifies) — see
/// `docs/decisions/media-intake-004-gif-raster-decode.md` for the full
/// promotion record (why a dep-intake round is not needed here, and the
/// checklist this round's own honest scoring against MEDIA-REQ-4).
///
/// **Scope, stated plainly, aggressively narrowed for v1**: only the
/// *first* image frame in the stream is ever decoded — animation (any
/// frame after the first, GIF89a's own frame-timing/looping Application
/// Extension data) is out of scope, matching this crate's own "a `p:pic`
/// paints one static poster, never a moving one" posture everywhere else
/// (video gets the same "poster, not playback" treatment, SPEC-17's own
/// video row). A **Graphic Control Extension** immediately preceding that
/// first frame *is* read, but only for its transparent-color-index field
/// (`disposal method`/`delay time`/`user input flag` are animation-only
/// concerns this function has no use for and does not act on).
/// **Interlaced frames are not decoded at all** — [`is_interlaced`] is
/// checked and, if set, this function returns `None` rather than guess at
/// a redraw order it does not implement (the same "explicitly fail closed
/// for a case not implemented" posture [`decode_png`] already takes
/// rejecting non-8-bit depths, not a new pattern invented here). **The
/// decoded image frame must exactly cover the logical screen** (`left ==
/// top == 0`, frame width/height equal the logical screen's own
/// width/height) — GIF's animation model allows a frame to be a smaller
/// sub-region composited onto a persistent canvas at an offset, but a
/// single-frame still image (every real-world case this function has been
/// exercised against) always has its one frame cover the whole screen, so
/// requiring that exactly, and returning `None` otherwise, is a real,
/// disclosed scope limit rather than an attempt at canvas-compositing
/// logic that would need its own separate correctness argument and test
/// coverage this round does not budget for.
///
/// **Resource ceiling (MEDIA-REQ-4(e))**: the Logical Screen Descriptor's
/// `width * height` is checked against the same shared
/// [`MAX_DECODED_PIXELS`] budget [`decode_png`]/[`decode_jpeg`] already
/// enforce, before any color table or pixel buffer is allocated — the same
/// "check the header before allocating the expensive buffer" structure
/// both siblings already establish. **A second, GIF-specific ceiling**:
/// [`lzw_decode`] stops the moment its decoded-index output reaches the
/// frame's own `width * height` pixel count (rather than running until an
/// end-of-information code or end of input), which additionally bounds the
/// classic "LZW decompression bomb" amplification risk (a short compressed
/// stream expanding to an enormous decoded buffer) to that same
/// already-budgeted pixel count — a mitigation PNG/JPEG have no equivalent
/// need for (`flate2`/DCT are not dictionary-replay compression schemes
/// with GIF-style unbounded per-code growth).
///
/// `None` on: unparseable/truncated bytes, a signature other than
/// `GIF87a`/`GIF89a`, `width * height` exceeding [`MAX_DECODED_PIXELS`] (or
/// either being `0`), no color table resolvable for the first frame
/// (neither a Global nor a Local Color Table present), an interlaced first
/// frame, a first frame not exactly covering the logical screen, a
/// corrupt/truncated LZW code stream (an out-of-range code, or fewer bits
/// available than the stream's own declared codes need), a decoded pixel
/// index with no matching color-table entry, or a stream with no Image
/// Descriptor at all before the trailer (`0x3B`) or before running out of
/// bytes.
#[must_use]
pub fn decode_gif(gif_bytes: &[u8]) -> Option<ImagePaint> {
    let mut cur = GifCursor::new(gif_bytes);
    let sig = cur.take(6)?;
    if sig != b"GIF87a" && sig != b"GIF89a" {
        return None;
    }
    let screen_width = cur.u16_le()?;
    let screen_height = cur.u16_le()?;
    let lsd_packed = cur.u8()?;
    let _bg_color_index = cur.u8()?;
    let _pixel_aspect_ratio = cur.u8()?;

    let pixel_count = u64::from(screen_width) * u64::from(screen_height);
    if pixel_count == 0 || pixel_count > MAX_DECODED_PIXELS {
        return None;
    }

    let global_table = if lsd_packed & 0x80 != 0 {
        Some(read_color_table(&mut cur, color_table_len(lsd_packed))?)
    } else {
        None
    };

    let mut transparent_index: Option<u8> = None;
    loop {
        match cur.u8()? {
            // Extension Introducer: a Graphic Control Extension's own
            // transparent-color index is read (and remembered for the
            // very next Image Descriptor only, matching the real spec's
            // own "applies to the graphic rendered next" scoping); every
            // other extension label's data is read and discarded — both
            // shapes are the same "size-prefixed sub-blocks until a zero-
            // size terminator" wire format, so one reader (`sub_blocks`)
            // serves every extension kind uniformly, known or not.
            0x21 => {
                let label = cur.u8()?;
                let data = sub_blocks(&mut cur)?;
                if label == 0xF9 {
                    transparent_index = graphic_control_transparent_index(&data);
                }
            }
            // Image Descriptor: this function's own first (and, per its
            // scope, only) frame.
            0x2C => {
                let left = cur.u16_le()?;
                let top = cur.u16_le()?;
                let frame_width = cur.u16_le()?;
                let frame_height = cur.u16_le()?;
                let id_packed = cur.u8()?;

                if is_interlaced(id_packed) {
                    return None;
                }
                if left != 0
                    || top != 0
                    || frame_width != screen_width
                    || frame_height != screen_height
                {
                    return None;
                }

                let active_table = if id_packed & 0x80 != 0 {
                    read_color_table(&mut cur, color_table_len(id_packed))?
                } else {
                    global_table.clone()?
                };

                let min_code_size = cur.u8()?;
                let lzw_bytes = sub_blocks(&mut cur)?;
                let pixel_total = usize::from(frame_width) * usize::from(frame_height);
                let indices = lzw_decode(&lzw_bytes, min_code_size, pixel_total)?;

                let straight_rgba =
                    indices_to_straight_rgba(&indices, &active_table, transparent_index)?;
                return Some(ImagePaint {
                    width: u32::from(frame_width),
                    height: u32::from(frame_height),
                    premultiplied_rgba: premultiply(&straight_rgba),
                    crop: crate::backend::ImageCrop::NONE,
                    tile_px: None,
                });
            }
            // Trailer with no Image Descriptor ever seen: an empty/
            // frameless stream, nothing to decode.
            0x3B => return None,
            // Any other byte is neither a documented block introducer nor
            // recoverable — REL-REQ-5: fail closed rather than guess at a
            // resync point.
            _ => return None,
        }
    }
}

/// Bounds-checked, panic-free forward-only byte cursor — every [`decode_gif`]
/// read goes through this, the same "never a seek/read driven by a
/// file-declared length beyond what the slice actually holds" discipline
/// [`crate::placeholder`]'s own fixed-offset sniffers already establish,
/// generalized here to a running position since GIF's own block structure
/// (unlike a fixed-offset signature check) genuinely needs one.
struct GifCursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> GifCursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn u8(&mut self) -> Option<u8> {
        let byte = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(byte)
    }

    fn u16_le(&mut self) -> Option<u16> {
        let lo = self.u8()?;
        let hi = self.u8()?;
        Some(u16::from_le_bytes([lo, hi]))
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let slice = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }
}

/// A Logical Screen Descriptor or Image Descriptor packed byte's own
/// "size of color table" field (its low 3 bits, `N`) decoded to an actual
/// table length, `2^(N+1)` entries — the one bit-arithmetic rule both
/// descriptors share (GIF89a \S 23/\S 20).
fn color_table_len(packed: u8) -> usize {
    1usize << ((packed & 0x07) + 1)
}

/// An Image Descriptor packed byte's own interlace flag (bit 6, GIF89a
/// \S 20) — set means the frame's scan lines are stored in the four-pass
/// interlaced order this function does not implement (see [`decode_gif`]'s
/// own doc comment for why that is an explicit, disclosed `None` rather
/// than a guess).
fn is_interlaced(packed: u8) -> bool {
    packed & 0x40 != 0
}

/// Reads `len` 3-byte (R, G, B) entries — a Global or Local Color Table,
/// GIF89a \S 19/\S 21, both byte-identical in shape.
fn read_color_table(cur: &mut GifCursor<'_>, len: usize) -> Option<Vec<[u8; 3]>> {
    let mut table = Vec::with_capacity(len);
    for _ in 0..len {
        let rgb = cur.take(3)?;
        table.push([rgb[0], rgb[1], rgb[2]]);
    }
    Some(table)
}

/// Reads a GIF "Data Sub-blocks" run — a size byte `N` followed by `N`
/// bytes of data, repeated until a zero-size block terminates the run
/// (GIF89a \S 15) — and returns every data byte concatenated in order.
/// The one wire-format reader every block that carries variable-length
/// data uses uniformly: Graphic Control/Comment/Plain Text/Application
/// Extensions (whichever label follows `0x21`) and Image Data (the LZW
/// byte stream following an Image Descriptor's own `0x2C` header) are all,
/// at this layer, nothing more than "however many data sub-blocks happen
/// to follow" — this function does not need to know or care which one it
/// is reading. Bounded by construction: total output can never exceed
/// `gif_bytes.len()` itself, since every byte returned was first read from
/// that same slice via [`GifCursor::take`].
fn sub_blocks(cur: &mut GifCursor<'_>) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let size = cur.u8()?;
        if size == 0 {
            return Some(out);
        }
        out.extend_from_slice(cur.take(usize::from(size))?);
    }
}

/// A Graphic Control Extension's own data sub-block (GIF89a \S 23):
/// packed byte (bit 0 = transparent color flag), delay time (2 bytes,
/// unused — animation timing, out of this function's scope), transparent
/// color index (1 byte). Returns `Some(index)` only when the transparent
/// color flag is actually set (an index present in the bytes but with the
/// flag clear does not mark any color transparent, per spec — the flag,
/// not merely the byte's presence, is authoritative). A malformed
/// extension shorter than the 4 bytes this layout needs is treated as
/// carrying no transparency information at all, not an error — GCE
/// malformation does not invalidate the frame that follows it, since
/// nothing about frame geometry or pixel data depends on it.
fn graphic_control_transparent_index(data: &[u8]) -> Option<u8> {
    let packed = *data.first()?;
    let index = *data.get(3)?;
    (packed & 0x01 != 0).then_some(index)
}

/// Palette-index bytes (`indices`, one per pixel, row-major) resolved
/// through `table` to straight (non-premultiplied) RGBA8 — GIF's own
/// per-pixel color model, the direct sibling of [`to_straight_rgba8`]'s
/// PNG-color-type dispatch but keyed by table lookup instead. `alpha` is
/// `0` for any pixel whose index equals `transparent_index` (Some, from a
/// Graphic Control Extension that set the transparency flag) and `255`
/// otherwise — the one place GIF's own alpha model differs from a
/// straight palette lookup. `None`, REL-REQ-5 fail-closed, if any index is
/// out of `table`'s own bounds (a corrupt/adversarial stream whose LZW
/// data decoded to a pixel index no real color-table entry backs) — never
/// substituted with a guessed color, matching [`to_straight_rgba8`]'s own
/// refusal to guess at an `Indexed` PNG color type it cannot resolve.
fn indices_to_straight_rgba(
    indices: &[u8],
    table: &[[u8; 3]],
    transparent_index: Option<u8>,
) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(indices.len() * 4);
    for &index in indices {
        let rgb = *table.get(usize::from(index))?;
        let alpha = if Some(index) == transparent_index {
            0
        } else {
            255
        };
        out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], alpha]);
    }
    Some(out)
}

/// A GIF-native, LSB-first bit reader over an already-de-block-sized byte
/// stream (the concatenated output of [`sub_blocks`]) — GIF packs
/// variable-width LZW codes starting from each byte's own least
/// significant bit, a code free to span a byte boundary (GIF89a \S 15,
/// Appendix F). `read_bits` returns `None` once the underlying stream runs
/// out of bytes before it can satisfy a full-width request — the exact
/// condition that ends [`lzw_decode`]'s own loop on a truncated stream,
/// never a panic or a zero-padded guess.
struct GifBitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u32,
    bit_count: u32,
}

impl<'a> GifBitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    fn read_bits(&mut self, n: u8) -> Option<u32> {
        while self.bit_count < u32::from(n) {
            let byte = *self.data.get(self.pos)?;
            self.pos += 1;
            self.bit_buf |= u32::from(byte) << self.bit_count;
            self.bit_count += 8;
        }
        let mask = (1u32 << n) - 1;
        let value = self.bit_buf & mask;
        self.bit_buf >>= n;
        self.bit_count -= u32::from(n);
        Some(value)
    }
}

/// The largest code value GIF's own 12-bit code width ever allows
/// (`2^12`) — the dictionary never grows past this many entries (GIF89a
/// Appendix F: "there are only 4,096 possible codes").
const LZW_MAX_TABLE_SIZE: usize = 4096;

/// GIF's own variable-width LZW decompressor (GIF89a Appendix F), applied
/// to `data` (already de-block-sized by [`sub_blocks`]) with the frame's
/// own declared `min_code_size`. Stops the instant `expected_pixels`
/// indices have been produced (see [`decode_gif`]'s own doc comment for
/// why this doubles as this function's resource ceiling) rather than
/// requiring the stream's own End-of-Information code to be reached
/// first — a real, deliberate looseness: a well-formed encoder always
/// emits an EOI shortly after, but this function does not wait for or
/// verify it, matching [`decode_png`]'s own "the declared, not the
/// decoder-preferred, dimensions govern" posture applied to LZW output
/// length instead of PNG `IHDR` fields.
///
/// `None` on: `min_code_size` outside GIF's own valid `2..=8` range, a
/// code appearing before any Clear Code has ever been seen, a code
/// referencing a dictionary entry that does not exist yet (neither an
/// already-defined entry nor the standard "KwKwK" one-past-the-end
/// special case), or a stream that runs out of bits before
/// `expected_pixels` indices have been decoded — REL-REQ-5: a truncated or
/// corrupt LZW stream never silently yields a partial or fabricated image.
#[must_use]
fn lzw_decode(data: &[u8], min_code_size: u8, expected_pixels: usize) -> Option<Vec<u8>> {
    if !(2..=8).contains(&min_code_size) {
        return None;
    }
    let clear_code = u32::from(1u16 << min_code_size);
    let end_code = clear_code + 1;
    let base_table_len = (end_code + 1) as usize;

    let mut reader = GifBitReader::new(data);
    let mut table: Vec<Vec<u8>> = Vec::with_capacity(LZW_MAX_TABLE_SIZE);
    for value in 0..clear_code {
        table.push(vec![u8::try_from(value).ok()?]);
    }
    table.push(Vec::new()); // clear_code slot, never looked up as data
    table.push(Vec::new()); // end_code slot, never looked up as data

    let mut code_size = min_code_size + 1;
    // Owned, not borrowed: `table` is mutated (a new entry pushed) on the
    // same iteration `entry` is read from it, so a `&[u8]` borrowing
    // `table` could not coexist with that push under the borrow checker
    // -- and even if it could, the KwKwK case below synthesizes a value
    // with no single table slot to borrow from at all. One clone per
    // code is the real, accepted cost of that, same "correctness over a
    // micro-optimization this function's own real-world input sizes
    // don't need" posture the rest of this crate already takes.
    let mut prev: Option<Vec<u8>> = None;
    let mut output: Vec<u8> = Vec::with_capacity(expected_pixels);

    loop {
        let code = reader.read_bits(code_size)?;
        if code == clear_code {
            table.truncate(base_table_len);
            code_size = min_code_size + 1;
            prev = None;
            continue;
        }
        if code == end_code {
            return if output.len() >= expected_pixels {
                output.truncate(expected_pixels);
                Some(output)
            } else {
                None
            };
        }

        let entry: Vec<u8> = match usize::try_from(code).ok()?.cmp(&table.len()) {
            std::cmp::Ordering::Less => table[code as usize].clone(),
            std::cmp::Ordering::Equal => {
                // KwKwK: the code being decoded is the very one about to
                // be added to the table -- standard LZW's one legal
                // "forward reference," resolved as (previous entry) +
                // (previous entry's own first byte). Only valid
                // immediately after a real previous entry exists (never
                // right after a Clear Code, `prev` is `None` there).
                let p = prev.as_ref()?;
                let mut synthesized = p.clone();
                synthesized.push(p[0]);
                synthesized
            }
            std::cmp::Ordering::Greater => return None, // out-of-range code: corrupt stream
        };

        output.extend_from_slice(&entry);
        let reached_budget = output.len() >= expected_pixels;
        if reached_budget {
            output.truncate(expected_pixels);
        }

        if let Some(p) = &prev {
            if table.len() < LZW_MAX_TABLE_SIZE {
                let mut new_entry = Vec::with_capacity(p.len() + 1);
                new_entry.extend_from_slice(p);
                new_entry.push(entry[0]);
                table.push(new_entry);
                if table.len() == (1usize << code_size) && code_size < 12 {
                    code_size += 1;
                }
            }
        }

        if reached_budget {
            return Some(output);
        }
        prev = Some(entry);
    }
}

/// `data` (already bit-depth-8, per [`png::Transformations::
/// normalize_to_color8`]) in its own decoded `color_type`, expanded to
/// straight (non-premultiplied) RGBA8 — the same four-way match
/// `tiny_skia::Pixmap::decode_png` itself uses internally for the
/// identical conversion (that method is unavailable here: this
/// workspace's own `tiny-skia` feature pin does not enable
/// `png-format`, a deliberate, narrower Cargo.toml surface than
/// enabling it would need — see this module's own doc comment for why
/// this crate owns PNG decode directly instead).
fn to_straight_rgba8(data: &[u8], color_type: png::ColorType) -> Option<Vec<u8>> {
    match color_type {
        png::ColorType::Rgba => Some(data.to_vec()),
        png::ColorType::Rgb => Some(
            data.chunks_exact(3)
                .flat_map(|rgb| [rgb[0], rgb[1], rgb[2], 255])
                .collect(),
        ),
        png::ColorType::GrayscaleAlpha => Some(
            data.chunks_exact(2)
                .flat_map(|ga| [ga[0], ga[0], ga[0], ga[1]])
                .collect(),
        ),
        png::ColorType::Grayscale => Some(data.iter().flat_map(|&g| [g, g, g, 255]).collect()),
        // Expanded away by `normalize_to_color8` for a well-formed
        // stream; a decoder that still reports Indexed here is treated
        // as an unsupported/anomalous case, not guessed at.
        png::ColorType::Indexed => None,
    }
}

/// Straight RGBA8 -> premultiplied RGBA8: `c' = c * a / 255` per RGB
/// channel (integer division, rounds down), alpha unchanged.
///
/// `pub(crate)`, not private: [`crate::placeholder::metafile_placeholder`]
/// (SPEC-17 MEDIA-REQ-3's deterministic hatch placeholder for recognized-
/// but-undecodable metafile bytes) reuses this exact helper too, keeping
/// "one premultiplication policy for the whole crate" a real property
/// rather than a per-module accident, the same posture this module's own
/// doc comment already claims for [`decode_png`]/[`decode_jpeg`] sharing
/// it.
pub(crate) fn premultiply(straight_rgba: &[u8]) -> Vec<u8> {
    straight_rgba
        .chunks_exact(4)
        .flat_map(|p| {
            let a = u16::from(p[3]);
            let mul = |c: u8| (u16::from(c) * a / 255) as u8;
            [mul(p[0]), mul(p[1]), mul(p[2]), p[3]]
        })
        .collect()
}

/// `p:blipFill/a:blip/a:grayscl` (`ImageCrop::grayscale`, mined by
/// `xenon_core::theme::shape_blip_fill_grayscl`/`xenon_model::lift::
/// mine_blip_grayscl`): convert every pixel of an already-decoded
/// [`crate::backend::ImagePaint::premultiplied_rgba`] buffer in place to
/// its own luminance-gray equivalent — R = G = B = ITU-R BT.601 integer
/// luma, `y = (299*r + 587*g + 114*b + 500) / 1000` (the `+500` rounds to
/// nearest rather than truncating), alpha untouched. BT.601 (not BT.709)
/// because it is the formula ECMA-376/real Office itself documents for
/// `a:grayscl`'s own effect (there is no precedent for this specific
/// formula elsewhere in this codebase to instead reuse — this module's
/// own [`premultiply`] is the only existing per-pixel integer math here,
/// and computes a product, not a weighted luma sum).
///
/// **Applied directly to the already-*premultiplied* bytes, not to
/// straight RGBA8** — this function's only real caller
/// (`xenon_raster::render`'s own per-shape image dispatch) has no straight
/// buffer left to work from by this point (only [`crate::image::decode_png`]/
/// [`decode_jpeg`]/[`decode_gif`] ever see straight bytes, and each
/// premultiplies and discards them before returning). Luminance is a
/// linear weighted sum of R/G/B, so this is exact whenever alpha is 255
/// (premultiplied == straight there — true for every JPEG-sourced image,
/// [`crate::image::decode_jpeg`]'s own "no alpha channel at all" doc
/// comment, and true for this feature's own real-fixture need,
/// `Test_Examples/pptx/oxpt_PB001-Input1.pptx`'s opaque fruit-market
/// photo). For a partially-transparent `a:grayscl` image (no known real
/// fixture in this corpus authors one) this computes luma from the
/// already-alpha-scaled channel values rather than un-premultiplying
/// first — a documented, narrower scope than a literal "convert straight,
/// then premultiply" round trip, not a correctness claim beyond the
/// fully-opaque case.
pub(crate) fn apply_grayscale(premultiplied_rgba: &mut [u8]) {
    for px in premultiplied_rgba.chunks_exact_mut(4) {
        let (r, g, b) = (u32::from(px[0]), u32::from(px[1]), u32::from(px[2]));
        let y = ((299 * r + 587 * g + 114 * b + 500) / 1000) as u8;
        px[0] = y;
        px[1] = y;
        px[2] = y;
    }
}

/// `a:blip/a:duotone` (ECMA-376 §20.1.8.23) — recolor every pixel of an
/// already-decoded [`crate::backend::ImagePaint::premultiplied_rgba`]
/// buffer in place onto the two-color ramp `duotone` carries
/// (`xenon_core::theme::bg_style_slot_blip_duotone`, which has already
/// done all `phClr` substitution and every `a:shade`/`a:tint`/`a:hueMod`/
/// `a:satMod`/`a:lumMod` transform — this function resolves no colors).
///
/// The source pixel's own **luminance** is the only thing that survives:
/// `out = color1 + (y / 255) * (color2 - color1)` per channel, so a black
/// source pixel paints `color1` exactly, a white one paints `color2`
/// exactly, and mid-grays interpolate linearly. The image's own hues are
/// discarded — this is a recolor, not a tint laid over the original.
///
/// `y` is the **same ITU-R BT.601 integer luma [`apply_grayscale`] uses**,
/// `y = (299*r + 587*g + 114*b + 500) / 1000`, deliberately the identical
/// formula so the two blip recolor effects stay mutually consistent (a
/// duotone between pure black and pure white is exactly `a:grayscl`).
/// All arithmetic is integer; each `/255` divide rounds half-up via the
/// doubled `(v * 2 + 255) / 510` form (255 is odd, so unlike
/// [`apply_grayscale`]'s own `+500)/1000` there is no integer half to add
/// directly). No `f32`/`f64` anywhere, same as every other paint-time
/// pixel path in this module.
///
/// **Premultiplied-alpha handling**: unlike [`apply_grayscale`] (which
/// documents computing luma straight off the already-alpha-scaled
/// channels), this un-premultiplies to straight sRGB8 *before* taking
/// luma and re-premultiplies by the untouched source alpha afterward, so
/// a partially-transparent source recolors by its own true color rather
/// than by an alpha-darkened one. For a fully opaque pixel (`a == 255`)
/// the round trip is the exact identity, so the two effects agree
/// bit-for-bit on every opaque image — including this feature's own
/// motivating fixture, whose background is a JPEG and therefore has no
/// alpha channel at all ([`decode_jpeg`]'s own doc comment). A fully
/// transparent pixel (`a == 0`) is left untouched: its premultiplied
/// channels are already `0`, it has no recoverable color to recolor, and
/// it must stay invisible.
///
/// The source alpha is **preserved exactly**. A duotone endpoint color
/// carrying its own `a:alpha` transform is not composed into pixel
/// coverage here — a disclosed, narrower scope (no fixture in this corpus
/// authors one; the motivating theme's own two colors carry only
/// `shade`/`tint`/`hueMod`/`satMod`/`lumMod`), not a correctness claim.
pub(crate) fn apply_duotone(premultiplied_rgba: &mut [u8], duotone: &Duotone) {
    // Round-half-up integer divide by 255, via doubling (255 is odd).
    let div255 = |v: u32| -> u32 { (v * 2 + 255) / 510 };
    let (c1, c2) = (duotone.color1, duotone.color2);
    // The ramp depends only on `y`, and `y` has just 256 possible values,
    // so the whole per-channel interpolation is precomputed once per
    // call rather than per pixel (a full-canvas background is millions of
    // pixels; this is 256 iterations). Deterministic and allocation-free
    // in the hot loop.
    let mut ramp = [[0u8; 3]; 256];
    for (y, out) in ramp.iter_mut().enumerate() {
        let y = u32::try_from(y).unwrap_or(0);
        // e0 + y*(e1-e0)/255, kept non-negative by weighting both
        // endpoints instead of subtracting: (e0*(255-y) + e1*y) / 255.
        // The result is always <= 255, so the u8 narrowing cannot lose.
        let lerp = |e0: u8, e1: u8| -> u8 {
            u8::try_from(div255(u32::from(e0) * (255 - y) + u32::from(e1) * y)).unwrap_or(u8::MAX)
        };
        *out = [lerp(c1.r, c2.r), lerp(c1.g, c2.g), lerp(c1.b, c2.b)];
    }
    for px in premultiplied_rgba.chunks_exact_mut(4) {
        let a = u32::from(px[3]);
        if a == 0 {
            continue; // fully transparent: no color to recolor, stays invisible
        }
        // Un-premultiply to straight sRGB8 (exact identity when a == 255).
        let straight = |c: u8| -> u32 { ((u32::from(c) * 255 + a / 2) / a).min(255) };
        let (r, g, b) = (straight(px[0]), straight(px[1]), straight(px[2]));
        let y = (299 * r + 587 * g + 114 * b + 500) / 1000;
        let mapped = ramp[usize::try_from(y).unwrap_or(0).min(255)];
        // Re-premultiply by the source alpha, which this effect preserves.
        for i in 0..3 {
            px[i] = u8::try_from(div255(u32::from(mapped[i]) * a)).unwrap_or(u8::MAX);
        }
    }
}

/// `a:blip/a:alphaModFix@amt` (`ImageCrop::alpha_pct1000`): scale a
/// decoded image's opacity by `pct1000` (Pct1000, `100_000` = 100%).
///
/// The buffer is **premultiplied** RGBA, which makes this a single
/// uniform scale of all four channels rather than an alpha-only edit:
/// in premultiplied form `(r*a, g*a, b*a, a)`, multiplying `a` by `k`
/// gives `(r*a*k, g*a*k, b*a*k, a*k)` — every channel by `k`. Editing
/// only the alpha byte would leave the colour channels over-bright and
/// composite wrongly, so the loop deliberately touches all four.
///
/// `100_000` (the [`ImageCrop::NONE`] default, and every picture that
/// authors no `a:alphaModFix`) returns immediately, leaving the decoded
/// bytes untouched — REL-REQ-5, no rounding applied to an image that
/// asked for no change. Values above 100% are clamped per channel
/// rather than wrapping; a negative value was already rejected at the
/// mining layer.
pub(crate) fn apply_alpha_mod_fix(premultiplied_rgba: &mut [u8], pct1000: i32) {
    if pct1000 == 100_000 {
        return;
    }
    let k = u32::try_from(pct1000.max(0)).unwrap_or(0);
    for b in premultiplied_rgba.iter_mut() {
        // Round half up, then clamp: `(v * k + 50_000) / 100_000`.
        let v = (u32::from(*b) * k + 50_000) / 100_000;
        *b = u8::try_from(v.min(255)).unwrap_or(u8::MAX);
    }
}

/// One TIFF IFD entry's own value list, normalised to `u64` -- SHORT
/// (type 3), LONG (type 4) and BYTE (type 1) are the only value types
/// [`decode_tiff`] reads, and every tag it cares about uses one of them.
/// Values totalling <= 4 bytes live inline in the entry itself; anything
/// larger is a file offset. `None` on any out-of-bounds window or an
/// unhandled value type -- REL-REQ-5, never a guessed value.
fn tiff_tag_values(bytes: &[u8], entry: &[u8], big_endian: bool) -> Option<Vec<u64>> {
    let rd16 = |b: &[u8]| -> u16 {
        let w = [b[0], b[1]];
        if big_endian {
            u16::from_be_bytes(w)
        } else {
            u16::from_le_bytes(w)
        }
    };
    let rd32 = |b: &[u8]| -> u32 {
        let w = [b[0], b[1], b[2], b[3]];
        if big_endian {
            u32::from_be_bytes(w)
        } else {
            u32::from_le_bytes(w)
        }
    };
    let typ = rd16(entry.get(2..4)?);
    let count = usize::try_from(rd32(entry.get(4..8)?)).ok()?;
    let unit = match typ {
        1 => 1usize,
        3 => 2,
        4 => 4,
        _ => return None,
    };
    let total = unit.checked_mul(count)?;
    let data: &[u8] = if total <= 4 {
        entry.get(8..8 + total)?
    } else {
        let off = usize::try_from(rd32(entry.get(8..12)?)).ok()?;
        bytes.get(off..off.checked_add(total)?)?
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let c = data.get(i * unit..(i + 1) * unit)?;
        out.push(match unit {
            1 => u64::from(c[0]),
            2 => u64::from(rd16(c)),
            _ => u64::from(rd32(c)),
        });
    }
    Some(out)
}

/// Decode a **baseline, uncompressed, strip-organised** TIFF into the
/// premultiplied RGBA8 [`ImagePaint`] this crate paints with -- the same
/// from-scratch, no-new-dependency posture [`decode_gif`] already takes
/// (`media-intake-004-gif-raster-decode.md`'s own precedent: a small
/// decoder written here rather than a new crate audit).
///
/// **Why TIFF at all, and why only this much of it.** SPEC-17
/// MEDIA-REQ-1 lists TIFF as "not decoded", so a picture whose media
/// part is a TIFF paints nothing at all. Measured:
/// `Test_Examples/pptx/poi_ArtisticEffectSample.pptx` slide2 is a photo
/// filling most of the slide, embedded as `ppt/media/image2.tiff`; the
/// COM ground truth shows the photo and this engine showed bare white,
/// covering 8.8% of PowerPoint's own ink. A census of every media part
/// in all 185 corpus decks finds exactly **two** TIFFs (that one and
/// `poi_bug65228`'s `image5.tiff`) and **both are `Compression = 1`,
/// uncompressed** -- so an uncompressed-only decoder covers 100% of the
/// available evidence, and LZW/PackBits/Deflate/JPEG-in-TIFF, tiled
/// layout, planar layout and bit depths other than 8 are left honestly
/// unimplemented rather than written speculatively against no fixture.
///
/// **Accepted, exhaustively**: either byte order (`II` little-endian /
/// `MM` big-endian); the **first** IFD only (a multi-page TIFF paints
/// its first page); `Compression = 1`; `PlanarConfiguration = 1`
/// (chunky) or absent; `Orientation = 1` (top-left) or absent;
/// `FillOrder = 1` or absent; every `BitsPerSample` exactly 8; every
/// `SampleFormat` 1 (unsigned) or absent; `PhotometricInterpretation` 1
/// (BlackIsZero grayscale) or 2 (RGB); `SamplesPerPixel` 1, 3 or 4;
/// strip organisation (`StripOffsets`/`StripByteCounts`/`RowsPerStrip`,
/// the last defaulting to "one strip holds every row").
/// **Everything else returns `None`**, including the presence of any
/// tile tag (`TileWidth`/`TileLength`), which is a different layout this
/// decoder does not attempt to read as though it were strips.
///
/// **Alpha**: `ExtraSamples = 1` is TIFF's *associated* alpha -- those
/// samples are already premultiplied, which is exactly
/// [`ImagePaint::premultiplied_rgba`]'s own contract, so the bytes are
/// used verbatim. `ExtraSamples = 2` (unassociated) or absent on a
/// 4-sample image is straight alpha and goes through the same
/// [`premultiply`] every other decoder in this module uses. Getting this
/// backwards would double-premultiply a whole image, so it is branched
/// on explicitly rather than assumed; `poi_ArtisticEffectSample`'s own
/// TIFF declares `ExtraSamples = 1`.
///
/// **Resource ceiling (MEDIA-REQ-4(e))**: `width * height` is checked
/// against the same shared [`MAX_DECODED_PIXELS`] budget every sibling
/// decoder enforces, read from the IFD, before any pixel buffer is
/// allocated.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn decode_tiff(tiff_bytes: &[u8]) -> Option<ImagePaint> {
    let big_endian = match tiff_bytes.get(0..4)? {
        [0x4D, 0x4D, 0x00, 0x2A] => true,
        [0x49, 0x49, 0x2A, 0x00] => false,
        _ => return None,
    };
    let rd16 = |b: &[u8]| -> u16 {
        let w = [b[0], b[1]];
        if big_endian {
            u16::from_be_bytes(w)
        } else {
            u16::from_le_bytes(w)
        }
    };
    let rd32 = |b: &[u8]| -> u32 {
        let w = [b[0], b[1], b[2], b[3]];
        if big_endian {
            u32::from_be_bytes(w)
        } else {
            u32::from_le_bytes(w)
        }
    };
    let ifd = usize::try_from(rd32(tiff_bytes.get(4..8)?)).ok()?;
    let entry_count = usize::from(rd16(tiff_bytes.get(ifd..ifd.checked_add(2)?)?));

    let mut tags: Vec<(u16, Vec<u64>)> = Vec::with_capacity(entry_count);
    for i in 0..entry_count {
        let at = ifd.checked_add(2)?.checked_add(i.checked_mul(12)?)?;
        let entry = tiff_bytes.get(at..at.checked_add(12)?)?;
        let tag = rd16(entry.get(0..2)?);
        if let Some(values) = tiff_tag_values(tiff_bytes, entry, big_endian) {
            tags.push((tag, values));
        }
        // An entry whose value type this decoder does not read is simply
        // not recorded; the lookups below then treat it as absent. Every
        // tag that matters is either hard-required or has an explicit
        // ECMA/TIFF-specified default, so nothing is silently guessed.
    }
    let get =
        |tag: u16| -> Option<&Vec<u64>> { tags.iter().find(|(t, _)| *t == tag).map(|(_, v)| v) };
    let get_one = |tag: u16| -> Option<u64> { get(tag).and_then(|v| v.first().copied()) };

    // Tiled layout is a different organisation entirely -- refuse rather
    // than read its offsets as though they were strips.
    if get_one(322).is_some() || get_one(323).is_some() {
        return None;
    }
    if get_one(259).unwrap_or(1) != 1 {
        return None; // compression other than "none"
    }
    if get_one(284).unwrap_or(1) != 1 {
        return None; // planar (separate-plane) layout
    }
    if get_one(274).unwrap_or(1) != 1 {
        return None; // any orientation but top-left, row 0 first
    }
    if get_one(266).unwrap_or(1) != 1 {
        return None; // reversed bit fill order
    }
    let width = u32::try_from(get_one(256)?).ok()?;
    let height = u32::try_from(get_one(257)?).ok()?;
    let pixel_count = u64::from(width) * u64::from(height);
    if pixel_count == 0 || pixel_count > MAX_DECODED_PIXELS {
        return None;
    }
    let samples = usize::try_from(get_one(277).unwrap_or(1)).ok()?;
    if !matches!(samples, 1 | 3 | 4) {
        return None;
    }
    let bits = get(258)?;
    if bits.len() != samples || bits.iter().any(|b| *b != 8) {
        return None;
    }
    if get(339).is_some_and(|v| v.iter().any(|f| *f != 1)) {
        return None; // non-unsigned-integer samples
    }
    match (get_one(262)?, samples) {
        (1, 1) | (2, 3) | (2, 4) => {}
        _ => return None,
    }
    let premultiplied_alpha = samples == 4 && get_one(338) == Some(1);

    let offsets = get(273)?;
    let counts = get(279)?;
    if offsets.len() != counts.len() || offsets.is_empty() {
        return None;
    }
    let rows_per_strip = get_one(278).unwrap_or_else(|| u64::from(height)).max(1);
    let row_stride = usize::try_from(width).ok()?.checked_mul(samples)?;
    let total_len = row_stride.checked_mul(usize::try_from(height).ok()?)?;

    // Gather every strip's rows, in order, into one contiguous sample
    // buffer. A strip is allowed to be *longer* than its own rows need
    // (some writers pad the last strip of a file whose height is not a
    // multiple of `RowsPerStrip`); only the rows this image actually
    // declares are taken from each.
    let mut raw: Vec<u8> = Vec::with_capacity(total_len);
    for (i, (&off, &len)) in offsets.iter().zip(counts.iter()).enumerate() {
        let start = usize::try_from(off).ok()?;
        let len = usize::try_from(len).ok()?;
        let strip = tiff_bytes.get(start..start.checked_add(len)?)?;
        let first_row = u64::try_from(i).ok()?.checked_mul(rows_per_strip)?;
        if first_row >= u64::from(height) {
            break;
        }
        let rows_here = rows_per_strip.min(u64::from(height) - first_row);
        let wanted = usize::try_from(rows_here).ok()?.checked_mul(row_stride)?;
        raw.extend_from_slice(strip.get(..wanted)?);
    }
    if raw.len() != total_len {
        return None; // truncated: fewer strip rows than the declared height
    }

    let rgba: Vec<u8> = match samples {
        1 => raw.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        3 => raw
            .chunks_exact(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        _ => raw,
    };
    Some(ImagePaint {
        width,
        height,
        premultiplied_rgba: if premultiplied_alpha {
            rgba
        } else {
            premultiply(&rgba)
        },
        crop: ImageCrop::NONE,
        tile_px: None,
    })
}

/// EMU in one metre, exactly: 1 inch is 2.54 cm by definition and
/// 914_400 EMU, so 1 m = 914_400 * 100 / 2.54 = 36_000_000 EMU with no
/// remainder. Used to convert a PNG `pHYs` "pixels per metre" figure
/// into EMU per pixel without ever leaving integer arithmetic.
const EMU_PER_METRE: i64 = 36_000_000;

/// EMU in one inch (JFIF `units = 1`, "dots per inch").
const EMU_PER_INCH: i64 = 914_400;

/// EMU in one centimetre (JFIF `units = 2`, "dots per cm").
const EMU_PER_CM: i64 = 360_000;

/// One image's own **declared physical resolution** — the metadata that
/// says how large a pixel is in the real world, carried as an exact
/// rational (`num / den` EMU per image pixel) per axis so no precision
/// is lost to an intermediate DPI float.
///
/// **Why this exists at all.** Almost everywhere a raster image appears
/// in a `.pptx` its on-slide size is authored explicitly (`a:ext`), so
/// the image's own opinion about its physical size is irrelevant and
/// this metadata is correctly ignored. The exception is ECMA-376
/// `a:blipFill/a:tile`: a tile's own repeat period is the image's
/// **native size** scaled by `a:tile@sx`/`@sy`, and "native size" is
/// exactly this metadata — not a bare pixel count at some assumed
/// screen DPI. Measured on `Test_Examples/pptx/poi_pptx2svg.pptx`
/// slide1, whose background tiles a 128x128px PNG declaring `pHYs`
/// 2953 px/m (75.006 DPI): PowerPoint's own render repeats it every
/// **164 device px** on a 960x720 canvas (autocorrelation minimum),
/// which is `128 / 75.006 in * 96 px/in = 163.83 px`. Assuming 96 DPI
/// instead gives a 128px period — what this crate painted before, and
/// visibly the wrong texture scale.
///
/// **Scope.** PNG `pHYs` and JPEG JFIF-`APP0` density only. A PNG
/// `pHYs` with `unit = 0` ("unit is unknown", aspect ratio only) and a
/// JFIF `units = 0` (the same, pixel *aspect* ratio) both yield `None`:
/// they carry no physical scale, so there is nothing to honour. Exif
/// (`APP1`) `XResolution`/`YResolution` is **not** read — a JPEG whose
/// only resolution metadata is Exif reports `None` here and falls back
/// to the caller's own default, the same as one carrying no metadata at
/// all. GIF has no physical-resolution field in the format at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageDensity {
    /// EMU per image pixel on the X axis, as `(numerator, denominator)`;
    /// the denominator is always `> 0`.
    pub emu_per_px_x: (i64, i64),
    /// The same, on the Y axis.
    pub emu_per_px_y: (i64, i64),
}

impl ImageDensity {
    /// This density's own native size, in EMU, for an axis `px` pixels
    /// long. `i128` intermediates so a huge declared pixel size on a
    /// large image cannot overflow; the result saturates rather than
    /// wrapping (a saturated value is already far beyond any renderable
    /// canvas, so clamping changes no in-range answer).
    #[must_use]
    pub fn native_x_emu(&self, px: u32) -> i64 {
        Self::axis_emu(px, self.emu_per_px_x)
    }

    /// [`Self::native_x_emu`]'s Y-axis sibling.
    #[must_use]
    pub fn native_y_emu(&self, px: u32) -> i64 {
        Self::axis_emu(px, self.emu_per_px_y)
    }

    fn axis_emu(px: u32, per_px: (i64, i64)) -> i64 {
        let (num, den) = per_px;
        if den <= 0 {
            return 0;
        }
        let v = i128::from(px) * i128::from(num) / i128::from(den);
        i64::try_from(v).unwrap_or(i64::MAX)
    }
}

/// [`ImageDensity`] for `bytes`, dispatching on the format signature —
/// PNG (`\x89PNG\r\n\x1a\n`) then JPEG (`\xFF\xD8`). `None` whenever the
/// bytes are neither format, carry no resolution chunk/segment, or carry
/// one that declares no physical unit; callers then keep whatever
/// default they already had.
///
/// Deliberately a *separate* pass over the bytes rather than a field on
/// [`ImagePaint`]: the decoders above are shared by every image call
/// site in the crate, and only the background-tile path has any use for
/// this, so it is read on demand there instead of widening the type
/// every caller constructs and matches on.
#[must_use]
pub fn image_density(bytes: &[u8]) -> Option<ImageDensity> {
    const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.starts_with(&PNG_SIG) {
        return png_density(bytes);
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return jpeg_density(bytes);
    }
    None
}

/// Big-endian `u32` at `bytes[at..at + 4]`, or `None` if that window
/// runs past the end.
fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let w: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_be_bytes(w))
}

/// Big-endian `u16` at `bytes[at..at + 2]`.
fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    let w: [u8; 2] = bytes.get(at..at + 2)?.try_into().ok()?;
    Some(u16::from_be_bytes(w))
}

/// PNG `pHYs` (spec §11.3.5.3: 4-byte pixels-per-unit X, 4-byte
/// pixels-per-unit Y, 1-byte unit specifier where `1` = metre and `0` =
/// unknown/aspect-only). Walks the chunk list directly rather than
/// reaching into the `png` crate's decoder state, so this stays a plain
/// byte read with no decode cost and no dependence on that crate's own
/// ancillary-chunk surface.
///
/// Stops at the first `IDAT`: `pHYs` is required by the spec to precede
/// the image data, so anything after it is not a resolution declaration
/// this file's own writer intended, and scanning the whole (potentially
/// enormous) pixel payload for one would be wasted work.
fn png_density(bytes: &[u8]) -> Option<ImageDensity> {
    let mut at = 8usize; // past the signature
    loop {
        let len = be_u32(bytes, at)? as usize;
        let kind = bytes.get(at + 4..at + 8)?;
        if kind == b"IDAT" || kind == b"IEND" {
            return None;
        }
        if kind == b"pHYs" {
            let data = bytes.get(at + 8..at + 8 + len)?;
            if data.len() < 9 || data[8] != 1 {
                return None; // unit "unknown": aspect ratio only, no physical scale
            }
            let ppm_x = i64::from(be_u32(data, 0)?);
            let ppm_y = i64::from(be_u32(data, 4)?);
            if ppm_x <= 0 || ppm_y <= 0 {
                return None;
            }
            return Some(ImageDensity {
                emu_per_px_x: (EMU_PER_METRE, ppm_x),
                emu_per_px_y: (EMU_PER_METRE, ppm_y),
            });
        }
        // length + type + data + CRC
        at = at.checked_add(12)?.checked_add(len)?;
    }
}

/// JPEG JFIF `APP0` density (JFIF 1.02 §A: identifier `"JFIF\0"`,
/// 2-byte version, 1-byte units where `1` = dots/inch and `2` =
/// dots/cm, then 2-byte X and Y density). Walks the marker segments
/// from `SOI`, stopping at `SOS` (`0xDA`) — the start of entropy-coded
/// data, past which segment framing no longer applies — or at any
/// standalone/`RST` marker that carries no length.
fn jpeg_density(bytes: &[u8]) -> Option<ImageDensity> {
    let mut at = 2usize; // past SOI
    loop {
        // Markers may be preceded by any number of 0xFF fill bytes.
        while bytes.get(at) == Some(&0xFF) && bytes.get(at + 1) == Some(&0xFF) {
            at = at.checked_add(1)?;
        }
        if *bytes.get(at)? != 0xFF {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        if marker == 0xD8 || marker == 0xD9 || marker == 0xDA || (0xD0..=0xD7).contains(&marker) {
            return None; // no length field, or entropy-coded data begins
        }
        let seg_len = be_u16(bytes, at + 2)? as usize;
        if seg_len < 2 {
            return None;
        }
        let data = bytes.get(at + 4..at + 2 + seg_len)?;
        if marker == 0xE0 && data.starts_with(b"JFIF\0") {
            // "JFIF\0"(5) version(2) units(1) Xdensity(2) Ydensity(2)
            let units = *data.get(7)?;
            let x_den = i64::from(be_u16(data, 8)?);
            let y_den = i64::from(be_u16(data, 10)?);
            if x_den <= 0 || y_den <= 0 {
                return None;
            }
            let per_unit = match units {
                1 => EMU_PER_INCH,
                2 => EMU_PER_CM,
                _ => return None, // 0: pixel aspect ratio only, no physical scale
            };
            return Some(ImageDensity {
                emu_per_px_x: (per_unit, x_den),
                emu_per_px_y: (per_unit, y_den),
            });
        }
        at = at.checked_add(2)?.checked_add(seg_len)?;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    /// **A feathered picture fades at its edges and is untouched in the
    /// middle**, and the fade follows the same eight bands
    /// `crate::render::paint_soft_edge_fill` paints for a solid fill --
    /// so a shape and a picture carrying the same `a:softEdge rad` fall
    /// off over the same distance in the same steps.
    ///
    /// `Test_Examples/pptx/lo_sd_croppedTo0.pptx`'s second `p:pic`
    /// authors `<a:effectLst><a:softEdge rad="127000"/></a:effectLst>`
    /// inside its own `p:spPr`; PowerPoint's own export feathers that
    /// image over roughly 13px where this engine drew it crisp.
    #[test]
    fn feathering_fades_the_edges_and_leaves_the_middle_alone() {
        let (w, h) = (40u32, 40u32);
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        feather_premultiplied_edges(&mut rgba, w, h, (0, 0, w, h), 8.0, 8.0);
        let at = |x: u32, y: u32| rgba[((y * w + x) * 4 + 3) as usize];
        assert_eq!(at(20, 20), 255, "the centre is untouched");
        assert_eq!(at(0, 0), 0, "the very corner is fully transparent");
        assert_eq!(at(0, 20), 0, "and so is the very edge");
        // Monotone inward along one row, and fully opaque once past the
        // innermost band (1.8 x the feather width, i.e. x >= 14 here --
        // the ladder is in `feather_premultiplied_edges`'s own doc).
        let mut prev = 0u8;
        for x in 0..20 {
            let a = at(x, 20);
            assert!(a >= prev, "alpha must not fall going inward at x={x}: {a} after {prev}");
            prev = a;
        }
        assert_eq!(at(15, 20), 255, "past 1.8x the feather, fully opaque");
        // The RGB channels scale with the alpha -- the buffer is
        // premultiplied, so a bright fringe would mean they had not.
        for c in 0..3 {
            assert_eq!(
                rgba[((20 * w + 5) * 4 + c) as usize],
                rgba[((20 * w + 5) * 4 + 3) as usize],
                "channel {c} must track alpha in a premultiplied buffer"
            );
        }
    }

    /// Texels outside the visible region are ZEROED rather than left
    /// alone -- see [`feather_premultiplied_edges`]'s own doc comment for
    /// the hard line a 2-tap filter otherwise paints from an
    /// un-feathered neighbour -- while the visible region itself still
    /// fades from its own edge inward.
    #[test]
    fn feathering_zeroes_the_cropped_away_texels_and_fades_from_its_own_edge() {
        let (w, h) = (40u32, 40u32);
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        // Visible region is the middle 20x20.
        feather_premultiplied_edges(&mut rgba, w, h, (10, 10, 30, 30), 4.0, 4.0);
        let at = |x: u32, y: u32| rgba[((y * w + x) * 4 + 3) as usize];
        assert_eq!(at(0, 0), 0, "outside the crop, zeroed");
        assert_eq!(at(5, 20), 0, "still outside, zeroed");
        assert_eq!(at(10, 20), 0, "the visible region's own edge fades");
        assert_eq!(at(20, 20), 255, "its centre does not");
    }

    /// Degenerate inputs degrade to "change nothing" rather than to a
    /// blank or a panic (REL-REQ-5): a zero or negative feather, an empty
    /// region, and a buffer whose length does not match its dimensions.
    #[test]
    fn feathering_degrades_rather_than_blanking_or_panicking() {
        let (w, h) = (8u32, 8u32);
        let full = vec![255u8; (w * h * 4) as usize];

        let mut a = full.clone();
        feather_premultiplied_edges(&mut a, w, h, (0, 0, w, h), 0.0, 4.0);
        assert_eq!(a, full, "a zero feather changes nothing");

        let mut b = full.clone();
        feather_premultiplied_edges(&mut b, w, h, (4, 4, 4, 4), 4.0, 4.0);
        assert_eq!(b, full, "an empty visible region changes nothing");

        let mut z = full.clone();
        feather_premultiplied_edges(&mut z, w, h, (0, 0, w, h), 2.0, 2.0);
        assert!(
            z.iter().any(|&v| v != 0),
            "a region covering the whole image must not zero all of it"
        );

        let mut c = vec![255u8; 7];
        let before = c.clone();
        feather_premultiplied_edges(&mut c, w, h, (0, 0, w, h), 4.0, 4.0);
        assert_eq!(c, before, "a mismatched buffer is left exactly alone");

        // A feather wider than the region cannot blank it out: the
        // centre still paints.
        let mut e = full.clone();
        feather_premultiplied_edges(&mut e, w, h, (0, 0, w, h), 100.0, 100.0);
        assert!(
            e[((4 * w + 4) * 4 + 3) as usize] > 0,
            "an over-wide feather must still leave a centre"
        );
    }

    use super::*;
    use crate::backend::Rgba8;

    /// Hand-encodes a tiny PNG in memory (via the already-approved `png`
    /// encoder this crate's own `render.rs` already uses for output) so
    /// this test needs no external fixture file — a self-contained round
    /// trip through this workspace's own already-vetted encoder.
    fn encode_test_png(width: u32, height: u32, rgba8: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            writer.write_image_data(rgba8).expect("valid image data");
        }
        out
    }

    #[test]
    fn decode_png_round_trips_a_real_rgba_image() {
        // 2x2: opaque red, opaque green, opaque blue, transparent black.
        let pixels: [u8; 16] = [
            255, 0, 0, 255, //
            0, 255, 0, 255, //
            0, 0, 255, 255, //
            0, 0, 0, 0, //
        ];
        let png_bytes = encode_test_png(2, 2, &pixels);
        let image = decode_png(&png_bytes).expect("a real, well-formed PNG must decode");
        assert_eq!(image.width, 2);
        assert_eq!(image.height, 2);
        assert_eq!(image.premultiplied_rgba.len(), 16);
        // Opaque pixels are unchanged by premultiplication (alpha=255).
        assert_eq!(&image.premultiplied_rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&image.premultiplied_rgba[4..8], &[0, 255, 0, 255]);
        assert_eq!(&image.premultiplied_rgba[8..12], &[0, 0, 255, 255]);
        // Fully transparent: premultiplied RGB collapses to 0 regardless
        // of the (already-zero here) straight RGB, alpha stays 0.
        assert_eq!(&image.premultiplied_rgba[12..16], &[0, 0, 0, 0]);
    }

    #[test]
    fn decode_png_premultiplies_a_genuinely_partial_alpha_pixel() {
        // A single pixel: straight RGB (200, 100, 50), alpha 128 (~50%).
        // Premultiplied: floor(200*128/255)=100, floor(100*128/255)=50,
        // floor(50*128/255)=25 -- independently hand-computed, not just
        // re-deriving the function's own formula.
        let pixels: [u8; 4] = [200, 100, 50, 128];
        let png_bytes = encode_test_png(1, 1, &pixels);
        let image = decode_png(&png_bytes).expect("decodes");
        assert_eq!(image.premultiplied_rgba, vec![100, 50, 25, 128]);
    }

    #[test]
    fn decode_png_handles_rgb_with_no_alpha_channel_as_fully_opaque() {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 1, 1);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            writer
                .write_image_data(&[10, 20, 30])
                .expect("valid image data");
        }
        let image = decode_png(&out).expect("a real RGB (no-alpha) PNG must decode");
        assert_eq!(
            image.premultiplied_rgba,
            vec![10, 20, 30, 255],
            "opaque alpha=255 means premultiplication is a no-op on RGB"
        );
    }

    /// `to_straight_rgba8`'s own `Indexed => None` arm is only ever
    /// reached if `png::Transformations::normalize_to_color8`'s own
    /// `EXPAND` flag somehow failed to convert a real indexed/palette
    /// PNG to direct color first — this test proves the actual, common
    /// real-world case (many optimized/office-embedded PNGs are
    /// palette-based) decodes correctly end to end, rather than only
    /// ever exercising the already-expanded Rgb/Rgba/Grayscale paths.
    #[test]
    fn decode_png_expands_a_real_indexed_palette_image_to_the_correct_rgba() {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 2, 2);
            encoder.set_color(png::ColorType::Indexed);
            encoder.set_depth(png::BitDepth::Eight);
            // Palette: index 0 = red, index 1 = green (RGB triplets).
            encoder.set_palette(vec![255u8, 0, 0, 0, 255, 0]);
            let mut writer = encoder.write_header().expect("valid header");
            // 2x2 pixel indices: red, green, green, red.
            writer
                .write_image_data(&[0u8, 1, 1, 0])
                .expect("valid image data");
        }
        let image = decode_png(&out).expect("a real indexed/palette PNG must decode");
        assert_eq!(image.width, 2);
        assert_eq!(image.height, 2);
        assert_eq!(
            image.premultiplied_rgba,
            vec![
                255, 0, 0, 255, // index 0 -> red, opaque (EXPAND adds full alpha)
                0, 255, 0, 255, // index 1 -> green
                0, 255, 0, 255, // index 1 -> green
                255, 0, 0, 255, // index 0 -> red
            ],
            "palette indices must resolve to their own real RGB entries, \
             not be misread as raw color values or dropped"
        );
    }

    #[test]
    fn decode_png_returns_none_for_unparseable_bytes() {
        assert!(decode_png(&[]).is_none());
        assert!(decode_png(b"not a png").is_none());
        // A real PNG signature with nothing real after it.
        assert!(decode_png(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]).is_none());
    }

    #[test]
    fn decode_png_rejects_a_declared_dimension_exceeding_the_pixel_budget_before_allocating() {
        // A crafted IHDR declaring a pixel count just over the ceiling —
        // built by hand (not the real encoder, which would refuse to
        // write image data this large without actually providing it)
        // to prove the *header-declared* dimensions are checked before
        // any decode buffer is allocated, the MEDIA-REQ-4(e) mitigation
        // this module's own doc comment describes.
        let mut png_bytes = Vec::new();
        png_bytes.extend_from_slice(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
        let width: u32 = 20_000;
        let height: u32 = 20_000; // 400,000,000 px > MAX_DECODED_PIXELS
        let mut ihdr_data = Vec::new();
        ihdr_data.extend_from_slice(&width.to_be_bytes());
        ihdr_data.extend_from_slice(&height.to_be_bytes());
        ihdr_data.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA, no interlace
        push_chunk(&mut png_bytes, b"IHDR", &ihdr_data);
        push_chunk(&mut png_bytes, b"IEND", &[]);

        assert!(
            u64::from(width) * u64::from(height) > MAX_DECODED_PIXELS,
            "sanity: this test's own crafted dimensions must exceed the budget"
        );
        assert!(
            decode_png(&png_bytes).is_none(),
            "an image declaring more pixels than MAX_DECODED_PIXELS must be \
             rejected, not decoded"
        );
    }

    /// Minimal PNG chunk writer (length + type + data + CRC32) for the
    /// one hand-crafted-header test above — this module has no other
    /// need to construct raw PNG bytes itself (every other test uses the
    /// real `png::Encoder`). `crc32_ieee` is a small, self-contained,
    /// independently-verified implementation (see its own test) rather
    /// than a new dependency for one test's own fixture-building need.
    fn push_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
        let len = u32::try_from(data.len()).expect("test data fits u32");
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(chunk_type);
        out.extend_from_slice(data);
        let mut crc_input = Vec::with_capacity(chunk_type.len() + data.len());
        crc_input.extend_from_slice(chunk_type);
        crc_input.extend_from_slice(data);
        out.extend_from_slice(&crc32_ieee(&crc_input).to_be_bytes());
    }

    /// The standard CRC-32/IEEE-802.3 (zlib/PNG) checksum, bit-by-bit —
    /// used only to build this test's own hand-crafted PNG chunks, never
    /// shipped code. Verified below against the textbook `"123456789"`
    /// test vector (`0xCBF43926`) rather than trusted on sight.
    fn crc32_ieee(data: &[u8]) -> u32 {
        let mut crc: u32 = 0xFFFF_FFFF;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = 0u32.wrapping_sub(crc & 1);
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    #[test]
    fn crc32_ieee_matches_the_textbook_test_vector() {
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    }

    /// A real, small, extracted JPEG fixture — `ppt/media/image1.jpeg`
    /// from `Test_Examples/pptx/lo_sd_greysscale-graphic.pptx` (a real
    /// `.pptx` already in this repo's own `Test_Examples` test corpus),
    /// copied byte-for-byte to
    /// `crates/xenon-raster/tests/fixtures/lo_sd_greysscale_image1.jpeg`
    /// via `unzip -p ... ppt/media/image1.jpeg > ...`. JPEG (unlike PNG)
    /// has no pure-Rust encoder available in this workspace to build a
    /// synthetic fixture with, so this module's own JPEG tests use a
    /// real extracted file instead of hand-constructed bytes (not
    /// practical for a real DCT-coded format) — test fixture data only,
    /// no separate vendoring/licence treatment needed, per
    /// `Test_Examples`'s own already-established status as this
    /// workspace's test corpus.
    const REAL_JPEG_FIXTURE: &[u8] =
        include_bytes!("../tests/fixtures/lo_sd_greysscale_image1.jpeg");

    /// The fixture's own real dimensions, determined empirically (not
    /// guessed) by parsing its `SOF0` marker directly: `precision=8,
    /// height=550, width=825, components=3` — read byte-for-byte at
    /// file offset 158 with a throwaway Python probe
    /// (`struct.unpack('>H', ...)` on the two big-endian dimension
    /// fields), then independently cross-checked by calling this
    /// module's own real [`decode_jpeg`] on the fixture and observing
    /// `ImagePaint::width`/`height` match.
    const FIXTURE_WIDTH: u32 = 825;
    const FIXTURE_HEIGHT: u32 = 550;

    #[test]
    fn decode_jpeg_decodes_a_real_extracted_jpeg_with_the_correct_dimensions() {
        let image = decode_jpeg(REAL_JPEG_FIXTURE).expect("a real, well-formed JPEG must decode");
        assert_eq!(image.width, FIXTURE_WIDTH);
        assert_eq!(image.height, FIXTURE_HEIGHT);
        assert_eq!(
            image.premultiplied_rgba.len(),
            (FIXTURE_WIDTH * FIXTURE_HEIGHT * 4) as usize,
            "one RGBA8 (4-byte) pixel per declared source pixel, no more, no fewer"
        );
    }

    /// JPEG's own "no alpha channel at all" contract (baseline JFIF
    /// carries none) — mirrors
    /// `decode_png_handles_rgb_with_no_alpha_channel_as_fully_opaque`'s
    /// own spirit for PNG's no-alpha case, but checked across *every*
    /// pixel of a real, non-synthetic image rather than a single
    /// hand-picked one, since `decode_jpeg` has no PNG-style "this
    /// format happens to carry alpha too" branch to also exercise.
    #[test]
    fn decode_jpeg_reports_every_pixel_as_fully_opaque() {
        let image = decode_jpeg(REAL_JPEG_FIXTURE).expect("decodes");
        assert!(
            image
                .premultiplied_rgba
                .chunks_exact(4)
                .all(|pixel| pixel[3] == 255),
            "JPEG has no alpha channel; every decoded pixel must be alpha=255"
        );
    }

    #[test]
    fn decode_jpeg_returns_none_for_unparseable_bytes() {
        assert!(decode_jpeg(&[]).is_none());
        assert!(decode_jpeg(b"not a jpeg").is_none());
        // A real JPEG SOI marker with nothing real after it.
        assert!(decode_jpeg(&[0xFF, 0xD8]).is_none());
    }

    /// Minimal hand-crafted `SOF0`-then-`SOS` byte stream — no actual
    /// entropy-coded scan data or `EOI` needed, mirroring
    /// `decode_png_rejects_a_declared_dimension_exceeding_the_pixel_budget_before_allocating`'s
    /// own IHDR+IEND-only crafted shape. Determined empirically (via a
    /// throwaway probe against the real `zune_jpeg::JpegDecoder`, not
    /// guessed) that `decode_headers()` only needs to reach the `SOS`
    /// marker's own header fields (component id/table selectors, Ss/Se/
    /// Ah/Al) to set `headers_decoded = true` and return `Ok(())` — it
    /// does not require `DQT`/`DHT` tables to already be registered
    /// (those are only consulted by the actual entropy decode this test
    /// never reaches) nor any scan/`EOI` bytes to follow. `push_sof0`/
    /// `push_minimal_sos` build exactly that minimal-but-real prefix.
    fn push_sof0(out: &mut Vec<u8>, width: u16, height: u16) {
        out.extend_from_slice(&[0xFF, 0xC0]); // SOF0 marker
        out.extend_from_slice(&17u16.to_be_bytes()); // length: 8 + 3*3 components
        out.push(8); // precision
        out.extend_from_slice(&height.to_be_bytes());
        out.extend_from_slice(&width.to_be_bytes());
        out.push(3); // 3 components (Y, Cb, Cr)
        for id in 1u8..=3 {
            out.extend_from_slice(&[id, 0x11, 0x00]); // id, sampling 1x1, qtable 0
        }
    }

    fn push_minimal_sos(out: &mut Vec<u8>) {
        out.extend_from_slice(&[0xFF, 0xDA]); // SOS marker
        out.extend_from_slice(&12u16.to_be_bytes()); // length: 6 + 2*3 components
        out.push(3); // 3 components in scan
        for id in 1u8..=3 {
            out.extend_from_slice(&[id, 0x00]); // id, dc/ac huffman table 0/0
        }
        out.extend_from_slice(&[0x00, 0x3F, 0x00]); // Ss=0, Se=63, Ah/Al=0
    }

    /// `SOI` + a `SOF0` declaring `width`/`height` + a minimal `SOS`
    /// header — real enough for `zune_jpeg::JpegDecoder::decode_headers`
    /// to run to completion and populate `info()`, without needing any
    /// actual entropy-coded pixel data.
    fn craft_jpeg_header_only(width: u16, height: u16) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8]; // SOI marker
        push_sof0(&mut out, width, height);
        push_minimal_sos(&mut out);
        out
    }

    #[test]
    fn decode_jpeg_rejects_a_declared_dimension_exceeding_the_pixel_budget_before_allocating() {
        // Both dimensions individually stay under zune-jpeg's own
        // built-in `DecoderOptions::max_width`/`max_height` default
        // (16,384 each) -- deliberately, so this test's rejection is
        // proven to come from *this module's own* MAX_DECODED_PIXELS
        // check, not incidentally from the upstream crate's own
        // unrelated per-dimension ceiling. Their product,
        // 10_001 * 10_000 = 100,010,000, still exceeds the 100,000,000
        // budget.
        let width: u16 = 10_001;
        let height: u16 = 10_000;
        let crafted = craft_jpeg_header_only(width, height);

        assert!(
            u64::from(width) * u64::from(height) > MAX_DECODED_PIXELS,
            "sanity: this test's own crafted dimensions must exceed the budget"
        );
        // Sanity: decode_headers() genuinely reaches SOS and reports
        // these exact dimensions back -- proving the rejection below is
        // a real budget check on real header-parsed values, not a
        // decode_headers() failure that happens to also return None.
        let mut probe_decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(&crafted));
        probe_decoder
            .decode_headers()
            .expect("this crafted header-only stream must parse cleanly up to SOS");
        let probe_info = probe_decoder
            .info()
            .expect("headers decoded, info must be available");
        assert_eq!(probe_info.width, width);
        assert_eq!(probe_info.height, height);

        assert!(
            decode_jpeg(&crafted).is_none(),
            "an image declaring more pixels than MAX_DECODED_PIXELS must be \
             rejected, not decoded"
        );
    }

    /// media-intake-002's own MEDIA-REQ-4(d) determinism commitment,
    /// gotten from the start for JPEG (recorded, per that same document,
    /// as a real gap `decode_png` did NOT get at its own original
    /// intake).
    #[test]
    fn decode_jpeg_is_deterministic_across_repeated_decodes_of_the_same_bytes() {
        let first = decode_jpeg(REAL_JPEG_FIXTURE).expect("decodes");
        let second = decode_jpeg(REAL_JPEG_FIXTURE).expect("decodes");
        assert_eq!(first.width, second.width);
        assert_eq!(first.height, second.height);
        assert_eq!(
            first.premultiplied_rgba, second.premultiplied_rgba,
            "decoding the same real JPEG bytes twice must produce field-for-field \
             identical ImagePaint output"
        );
    }

    /// REL-REQ-5 / SPEC-14 deterministic mutation soak (the sanctioned
    /// stand-in until libFuzzer targets are approved for this
    /// dependency, `dep-intake-008-zune-jpeg.md` §4's own recorded gap)
    /// — same xorshift64* PRNG shape and same "seeded single-byte
    /// mutations of a real fixture, every outcome must not panic"
    /// posture `xenon-opc`'s own `mutation_soak_never_panics` already
    /// establishes for this workspace, applied here to `decode_jpeg`
    /// specifically per media-intake-002's own commitment that this
    /// decoder gets soak coverage from the start (unlike `decode_png`'s
    /// own original intake, which did not).
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
    }

    #[test]
    fn decode_jpeg_mutation_soak_never_panics() {
        // 64, not `xenon-opc`'s own 512: that soak mutates a small
        // OPC-container fixture (parse-only cost per iteration); this
        // one mutates a real 129KB photographic JPEG and, per iteration,
        // may run a *full* decode -- including, for some single-byte
        // flips, the worst-case up-to-`max_scans`-passes progressive
        // path the `max_scans` ceiling itself exists to bound (see
        // `decode_jpeg`'s own doc comment) -- so its real per-iteration
        // cost is not comparable. 64 seeded single-byte mutations still
        // exercises header, table, and scan-region corruption across the
        // whole file without the runtime this property test's own value
        // does not need to pay for.
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..64 {
            let mut mutated = REAL_JPEG_FIXTURE.to_vec();
            let pos = (rng.next() as usize) % mutated.len();
            let val = (rng.next() & 0xFF) as u8;
            mutated[pos] = val;
            // Outcome (Some or None) is unconstrained; the property this
            // soak proves is that no mutation of a real JPEG's bytes
            // ever makes decode_jpeg panic.
            let _ = decode_jpeg(&mutated);
        }
    }

    // ---- apply_grayscale ---------------------------------------------

    /// The three pure-primary channels, each independently, against the
    /// textbook ITU-R BT.601 integer luma weights this function's own doc
    /// comment states (`299/1000`, `587/1000`, `114/1000`) -- hand-computed
    /// here, not re-derived from the function's own formula:
    /// red `(299*255+500)/1000 = 76745/1000 = 76`,
    /// green `(587*255+500)/1000 = 150185/1000 = 150`,
    /// blue `(114*255+500)/1000 = 29570/1000 = 29`. Alpha (255 throughout)
    /// must stay untouched.
    #[test]
    fn apply_grayscale_converts_pure_primaries_to_the_correct_bt601_luma() {
        let mut pixels = vec![
            255, 0, 0, 255, // pure red
            0, 255, 0, 255, // pure green
            0, 0, 255, 255, // pure blue
        ];
        apply_grayscale(&mut pixels);
        assert_eq!(&pixels[0..4], &[76, 76, 76, 255], "red -> luma 76");
        assert_eq!(&pixels[4..8], &[150, 150, 150, 255], "green -> luma 150");
        assert_eq!(&pixels[8..12], &[29, 29, 29, 255], "blue -> luma 29");
    }

    /// White and black are the two degenerate ends of the luma range --
    /// white must land at 255 (not clamped/overflowed: `(1000*255+500)/
    /// 1000 = 255500/1000 = 255`, integer division truncating the exact
    /// `.5` down, never wrapping past `u8::MAX`), black at 0 exactly.
    #[test]
    fn apply_grayscale_maps_white_to_255_and_black_to_0() {
        let mut pixels = vec![
            255, 255, 255, 255, // white
            0, 0, 0, 255, // black
        ];
        apply_grayscale(&mut pixels);
        assert_eq!(&pixels[0..4], &[255, 255, 255, 255]);
        assert_eq!(&pixels[4..8], &[0, 0, 0, 255]);
    }

    // ---- apply_duotone -----------------------------------------------

    /// `a:duotone`'s two defining endpoints, the only two values ECMA-376
    /// §20.1.8.23 fixes exactly: a fully **black** source pixel
    /// (luminance 0) must paint the first color verbatim, a fully
    /// **white** one (luminance 255) the second color verbatim -- no
    /// blending, no off-by-one, for any endpoint pair. Uses two
    /// deliberately unrelated, non-gray colors so a channel swap or a
    /// reversed ramp cannot pass.
    #[test]
    fn apply_duotone_maps_black_to_color1_and_white_to_color2_exactly() {
        let duotone = Duotone {
            color1: Rgba8 {
                r: 13,
                g: 41,
                b: 46,
                a: 255,
            },
            color2: Rgba8 {
                r: 231,
                g: 246,
                b: 247,
                a: 255,
            },
        };
        let mut pixels = vec![
            0, 0, 0, 255, // black -> color1
            255, 255, 255, 255, // white -> color2
        ];
        apply_duotone(&mut pixels, &duotone);
        assert_eq!(
            &pixels[0..4],
            &[13, 41, 46, 255],
            "black -> color1 verbatim"
        );
        assert_eq!(
            &pixels[4..8],
            &[231, 246, 247, 255],
            "white -> color2 verbatim"
        );
    }

    /// The ramp's midpoint, independently hand-computed rather than
    /// re-derived from the function's own arithmetic. A mid-gray source
    /// pixel `(128,128,128)` has BT.601 luma
    /// `y = (299*128 + 587*128 + 114*128 + 500)/1000 = (128000 + 500)/1000
    /// = 128`. Interpolating black->white endpoints `0`/`200` at `y=128`:
    /// `(0*(255-128) + 200*128) / 255 = 25600/255 = 100.39...`, which the
    /// documented round-half-up divide takes to `100`
    /// (`(25600*2 + 255)/510 = 51455/510 = 100`). All three channels use
    /// the same `y`, so an endpoint pair of `(0,0,0)`/`(200,120,40)` must
    /// give `(100, 60, 20)`: `(120*128*2+255)/510 = 30975/510 = 60` and
    /// `(40*128*2+255)/510 = 10495/510 = 20`.
    #[test]
    fn apply_duotone_interpolates_a_mid_gray_pixel_at_the_hand_computed_ramp_position() {
        let duotone = Duotone {
            color1: Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            color2: Rgba8 {
                r: 200,
                g: 120,
                b: 40,
                a: 255,
            },
        };
        let mut pixels = vec![128, 128, 128, 255];
        apply_duotone(&mut pixels, &duotone);
        assert_eq!(pixels, vec![100, 60, 20, 255]);
    }

    /// A duotone whose endpoints are pure black and pure white is, by
    /// definition, exactly [`apply_grayscale`] -- the identity that keeps
    /// the two blip recolor effects mutually consistent (both use the same
    /// ITU-R BT.601 integer luma, see [`apply_duotone`]'s own doc
    /// comment). Checked over a *real* decoded photo, every pixel, not a
    /// hand-picked few: any divergence in the luma formula or the ramp
    /// arithmetic between the two functions breaks this.
    #[test]
    fn apply_duotone_between_black_and_white_equals_apply_grayscale_on_a_real_photo() {
        let black_to_white = Duotone {
            color1: Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            color2: Rgba8 {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            },
        };
        let mut via_duotone = decode_jpeg(REAL_JPEG_FIXTURE).expect("a real JPEG must decode");
        let mut via_grayscale = decode_jpeg(REAL_JPEG_FIXTURE).expect("a real JPEG must decode");
        apply_duotone(&mut via_duotone.premultiplied_rgba, &black_to_white);
        apply_grayscale(&mut via_grayscale.premultiplied_rgba);
        assert_eq!(
            via_duotone.premultiplied_rgba, via_grayscale.premultiplied_rgba,
            "a black->white duotone must be bit-for-bit identical to a:grayscl"
        );
    }

    /// Alpha handling, the silent-edge-darkening trap: the source alpha
    /// must survive untouched, a fully transparent pixel must stay fully
    /// transparent with its premultiplied channels still `0` (never
    /// resurrected to `color1` -- which is what a naive implementation
    /// that ignores alpha does, producing a visible halo), and a
    /// partially transparent pixel must come back *premultiplied* by its
    /// own alpha.
    ///
    /// Hand-computed for the half-transparent case: the input pixel is
    /// premultiplied `(64,64,64)` at `a=128`, i.e. straight
    /// `(64*255 + 64)/128 = 16384/128 = 128` per channel -- a mid-gray,
    /// luma `128` exactly as above. Against black->white endpoints that
    /// maps to straight `128`, which re-premultiplied by `a=128` is
    /// `(128*128*2 + 255)/510 = 33023/510 = 64`. So the pixel must come
    /// back unchanged at `(64,64,64,128)` -- proving the un-premultiply/
    /// re-premultiply round trip is consistent rather than silently
    /// darkening.
    #[test]
    fn apply_duotone_preserves_alpha_and_leaves_fully_transparent_pixels_untouched() {
        let black_to_white = Duotone {
            color1: Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            color2: Rgba8 {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            },
        };
        let mut pixels = vec![
            0, 0, 0, 0, // fully transparent -- must stay all-zero
            64, 64, 64, 128, // half-transparent mid-gray (see doc comment)
            0, 0, 0, 255, // opaque black -- must reach color1
        ];
        apply_duotone(&mut pixels, &black_to_white);
        assert_eq!(
            &pixels[0..4],
            &[0, 0, 0, 0],
            "a fully transparent pixel has no color to recolor and must stay invisible"
        );
        assert_eq!(
            &pixels[4..8],
            &[64, 64, 64, 128],
            "half-transparent mid-gray must round-trip unchanged, alpha included"
        );
        assert_eq!(&pixels[8..12], &[0, 0, 0, 255]);
    }

    /// A non-primary, non-tie mixed color, independently hand-computed:
    /// raw = 299*10 + 587*20 + 114*30 = 2990 + 11740 + 3420 = 18150;
    /// y = (18150 + 500) / 1000 = 18650 / 1000 = 18 (integer division).
    /// Alpha (200, deliberately not 255, and deliberately not touched by
    /// this function at all -- see its own doc comment on why it operates
    /// on already-premultiplied bytes) must survive unchanged.
    #[test]
    fn apply_grayscale_computes_the_correct_luma_for_an_arbitrary_mixed_pixel() {
        let mut pixels = vec![10, 20, 30, 200];
        apply_grayscale(&mut pixels);
        assert_eq!(pixels, vec![18, 18, 18, 200]);
    }

    /// A real, non-synthetic photo, decoded then grayscale-converted: the
    /// invariant this function must hold for *every* pixel of *any* image
    /// (not just hand-picked ones) is R == G == B, alpha unchanged from
    /// the pre-conversion decode. Reuses the same real extracted JPEG
    /// fixture [`decode_jpeg`]'s own tests already exercise.
    #[test]
    fn apply_grayscale_leaves_every_pixel_of_a_real_photo_with_r_eq_g_eq_b() {
        let mut image = decode_jpeg(REAL_JPEG_FIXTURE).expect("a real JPEG must decode");
        let before_alpha: Vec<u8> = image
            .premultiplied_rgba
            .chunks_exact(4)
            .map(|p| p[3])
            .collect();
        apply_grayscale(&mut image.premultiplied_rgba);
        for (i, px) in image.premultiplied_rgba.chunks_exact(4).enumerate() {
            assert_eq!(
                (px[0], px[1]),
                (px[1], px[2]),
                "pixel {i}: R/G/B must all be equal after grayscale conversion"
            );
            assert_eq!(
                px[3], before_alpha[i],
                "pixel {i}: alpha must be unchanged by grayscale conversion"
            );
        }
    }

    // ---- decode_gif -------------------------------------------------

    /// Writes one LZW code, LSB-first, into `out` -- the exact inverse bit
    /// order [`GifBitReader::read_bits`] consumes, so anything built with
    /// this must round-trip through the real [`lzw_decode`]/[`decode_gif`]
    /// this module ships, not a second, independent bit convention.
    fn emit_lzw_code(
        out: &mut Vec<u8>,
        bit_buf: &mut u32,
        bit_count: &mut u32,
        code: u32,
        code_size: u8,
    ) {
        *bit_buf |= code << *bit_count;
        *bit_count += u32::from(code_size);
        while *bit_count >= 8 {
            out.push((*bit_buf & 0xFF) as u8);
            *bit_buf >>= 8;
            *bit_count -= 8;
        }
    }

    /// A minimal, literal-codes-only LZW encoder -- test-only, and the
    /// direct inverse of [`lzw_decode`] restricted to never emitting a
    /// back-reference code (every pixel index is sent as its own literal
    /// code). This is valid, spec-conformant GIF LZW: GIF89a never
    /// *requires* an encoder to use a back-reference, only permits one --
    /// real encoders compress by using them, but a decoder must accept a
    /// stream that does not. Mirrors [`lzw_decode`]'s own table-growth
    /// bookkeeping exactly (`next_code`/`code_size`, tracked the identical
    /// way `lzw_decode`'s own `table.len()`/`code_size` are, since a real
    /// decoder still grows its dictionary once per decoded code even when
    /// the encoder itself never *reads* those dictionary entries back) so
    /// the two stay in lock-step across a code-size bump mid-stream -- the
    /// `decode_gif_round_trips_a_hand_encoded_real_gif` test below only
    /// passes if this bookkeeping is genuinely correct, not merely
    /// plausible-looking.
    fn lzw_encode_literal_only(indices: &[u8], min_code_size: u8) -> Vec<u8> {
        let clear_code = u32::from(1u16 << min_code_size);
        let end_code = clear_code + 1;
        let mut code_size = min_code_size + 1;
        let mut next_code = end_code + 1;
        let mut out = Vec::new();
        let mut bit_buf: u32 = 0;
        let mut bit_count: u32 = 0;

        emit_lzw_code(
            &mut out,
            &mut bit_buf,
            &mut bit_count,
            clear_code,
            code_size,
        );
        let mut has_prev = false;
        for &idx in indices {
            emit_lzw_code(
                &mut out,
                &mut bit_buf,
                &mut bit_count,
                u32::from(idx),
                code_size,
            );
            if has_prev && next_code < 4096 {
                next_code += 1;
                if next_code == (1u32 << code_size) && code_size < 12 {
                    code_size += 1;
                }
            }
            has_prev = true;
        }
        emit_lzw_code(&mut out, &mut bit_buf, &mut bit_count, end_code, code_size);
        if bit_count > 0 {
            out.push((bit_buf & 0xFF) as u8);
        }
        out
    }

    /// Hand-encodes a small, real, structurally complete GIF87a/89a stream
    /// in memory (signature, Logical Screen Descriptor, Global Color
    /// Table, an optional Graphic Control Extension, one Image Descriptor,
    /// and the real LZW-compressed image data via
    /// [`lzw_encode_literal_only`]) -- this module's own from-scratch
    /// decoder has no pre-approved external GIF encoder to round-trip
    /// against (unlike [`decode_png`]'s own tests, which reuse this
    /// workspace's already-vetted `png::Encoder`), so this test module
    /// builds its own, the same "write it ourselves" posture the decoder
    /// itself takes. `palette.len()` is padded up to whatever power-of-two
    /// Global Color Table size (minimum 4, keeping `min_code_size >= 2`
    /// valid per GIF89a) the real indices need; unused padding entries are
    /// black and never referenced by `indices`.
    fn encode_test_gif(
        width: u16,
        height: u16,
        palette: &[[u8; 3]],
        indices: &[u8],
        transparent_index: Option<u8>,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GIF89a");
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        let mut size_bits: u8 = 0;
        while (1usize << (size_bits + 1)) < palette.len().max(4) {
            size_bits += 1;
        }
        let gct_size = 1usize << (size_bits + 1);
        out.push(0x80 | size_bits); // GCT present; color res/sort bits unused, left 0
        out.push(0); // background color index
        out.push(0); // pixel aspect ratio
        for i in 0..gct_size {
            let rgb = palette.get(i).copied().unwrap_or([0, 0, 0]);
            out.extend_from_slice(&rgb);
        }
        if let Some(t) = transparent_index {
            out.push(0x21); // Extension Introducer
            out.push(0xF9); // Graphic Control Extension label
            out.push(4); // block size
            out.push(0x01); // packed: transparent color flag set
            out.extend_from_slice(&0u16.to_le_bytes()); // delay time (unused)
            out.push(t);
            out.push(0); // block terminator
        }
        out.push(0x2C); // Image Descriptor
        out.extend_from_slice(&0u16.to_le_bytes()); // left
        out.extend_from_slice(&0u16.to_le_bytes()); // top
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.push(0); // packed: no LCT, not interlaced
        let min_code_size = size_bits + 1;
        out.push(min_code_size);
        let lzw_bytes = lzw_encode_literal_only(indices, min_code_size);
        for chunk in lzw_bytes.chunks(255) {
            out.push(u8::try_from(chunk.len()).expect("test chunk always <= 255"));
            out.extend_from_slice(chunk);
        }
        out.push(0); // block terminator
        out.push(0x3B); // Trailer
        out
    }

    /// The GIF sibling of [`decode_png_round_trips_a_real_rgba_image`],
    /// same 2x2 shape deliberately (opaque red, opaque green, opaque blue,
    /// transparent) so the two tests read as direct counterparts: red,
    /// green, blue at indices 0-2, and index 3 (a color that would render
    /// as opaque white if transparency were not honored) marked as the
    /// Graphic Control Extension's own transparent color index.
    #[test]
    fn decode_gif_round_trips_a_hand_encoded_real_gif() {
        let palette: [[u8; 3]; 4] = [
            [255, 0, 0],     // index 0: red
            [0, 255, 0],     // index 1: green
            [0, 0, 255],     // index 2: blue
            [255, 255, 255], // index 3: white, but marked transparent below
        ];
        let indices: [u8; 4] = [0, 1, 2, 3]; // (0,0) (1,0) (0,1) (1,1)
        let gif_bytes = encode_test_gif(2, 2, &palette, &indices, Some(3));
        let image = decode_gif(&gif_bytes).expect("a real, well-formed GIF must decode");
        assert_eq!(image.width, 2);
        assert_eq!(image.height, 2);
        assert_eq!(image.premultiplied_rgba.len(), 16);
        assert_eq!(&image.premultiplied_rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&image.premultiplied_rgba[4..8], &[0, 255, 0, 255]);
        assert_eq!(&image.premultiplied_rgba[8..12], &[0, 0, 255, 255]);
        // The transparency-marked index: premultiplied RGB collapses to 0
        // regardless of the palette's own (white, non-zero) straight RGB,
        // alpha stays 0 -- proving the GCE's transparent-color index was
        // actually read and honored, not merely that alpha defaults to
        // opaque.
        assert_eq!(&image.premultiplied_rgba[12..16], &[0, 0, 0, 0]);
    }

    /// Same encoded bytes as the round-trip test above but with no
    /// Graphic Control Extension at all -- every pixel, including palette
    /// index 3, must be fully opaque. Proves transparency is opt-in (an
    /// absent GCE, not merely an absent transparent-flag bit) rather than
    /// something this decoder infers.
    #[test]
    fn decode_gif_with_no_graphic_control_extension_is_fully_opaque() {
        let palette: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];
        let indices: [u8; 4] = [0, 1, 2, 3];
        let gif_bytes = encode_test_gif(2, 2, &palette, &indices, None);
        let image = decode_gif(&gif_bytes).expect("decodes");
        assert!(
            image
                .premultiplied_rgba
                .chunks_exact(4)
                .all(|pixel| pixel[3] == 255),
            "with no GCE at all, every pixel must be opaque, including the \
             index a GCE would otherwise have marked transparent"
        );
    }

    #[test]
    fn decode_gif_returns_none_for_unparseable_bytes() {
        assert!(decode_gif(&[]).is_none());
        assert!(decode_gif(b"not a gif").is_none());
        // A real signature with nothing real after it.
        assert!(decode_gif(b"GIF89a").is_none());
        // A signature byte-for-byte close but not an exact match.
        assert!(decode_gif(b"GIF89b").is_none());
    }

    #[test]
    fn decode_gif_rejects_a_declared_dimension_exceeding_the_pixel_budget_before_allocating() {
        // Logical Screen Descriptor only -- the pixel-count budget is
        // checked before any color table or pixel buffer is read/
        // allocated, so no further bytes (GCT, Image Descriptor, LZW
        // data) are needed for this rejection to occur, mirroring
        // `decode_png`'s/`decode_jpeg`'s own "before allocating" tests.
        let width: u16 = 20_000;
        let height: u16 = 20_000; // 400,000,000 px > MAX_DECODED_PIXELS
        let mut gif_bytes = Vec::new();
        gif_bytes.extend_from_slice(b"GIF89a");
        gif_bytes.extend_from_slice(&width.to_le_bytes());
        gif_bytes.extend_from_slice(&height.to_le_bytes());
        gif_bytes.push(0x00); // no GCT
        gif_bytes.push(0); // bg color index
        gif_bytes.push(0); // pixel aspect ratio

        assert!(
            u64::from(width) * u64::from(height) > MAX_DECODED_PIXELS,
            "sanity: this test's own crafted dimensions must exceed the budget"
        );
        assert!(
            decode_gif(&gif_bytes).is_none(),
            "an image declaring more pixels than MAX_DECODED_PIXELS must be \
             rejected, not decoded"
        );
    }

    /// This module's own explicit, disclosed v1 scope limit ([`decode_gif`]'s
    /// own doc comment): an interlaced first frame is recognized and
    /// rejected outright, never guessed at. Only the Logical Screen
    /// Descriptor, Global Color Table, and Image Descriptor header (through
    /// its own packed byte) are needed to prove this -- the interlace
    /// check runs before `min_code_size`/LZW data are ever read.
    #[test]
    fn decode_gif_rejects_an_interlaced_frame() {
        let mut gif_bytes = Vec::new();
        gif_bytes.extend_from_slice(b"GIF89a");
        gif_bytes.extend_from_slice(&2u16.to_le_bytes());
        gif_bytes.extend_from_slice(&2u16.to_le_bytes());
        gif_bytes.push(0x81); // GCT present, size bits = 1 (4 entries)
        gif_bytes.push(0);
        gif_bytes.push(0);
        for _ in 0..4 {
            gif_bytes.extend_from_slice(&[0u8, 0, 0]); // 4 black GCT entries
        }
        gif_bytes.push(0x2C); // Image Descriptor
        gif_bytes.extend_from_slice(&0u16.to_le_bytes()); // left
        gif_bytes.extend_from_slice(&0u16.to_le_bytes()); // top
        gif_bytes.extend_from_slice(&2u16.to_le_bytes()); // width
        gif_bytes.extend_from_slice(&2u16.to_le_bytes()); // height
        gif_bytes.push(0x40); // packed: interlace flag set, no LCT

        assert!(
            decode_gif(&gif_bytes).is_none(),
            "an interlaced frame must be rejected, not guessed at"
        );
    }

    /// The other explicit v1 scope limit: a frame that does not exactly
    /// cover the logical screen (here, a 2x2 screen with a 1x1 frame) is
    /// rejected rather than composited -- same "header parsed far enough
    /// to prove the rejection is real, not a parse failure" minimalism as
    /// the interlace test above.
    #[test]
    fn decode_gif_rejects_a_frame_not_covering_the_full_logical_screen() {
        let mut gif_bytes = Vec::new();
        gif_bytes.extend_from_slice(b"GIF89a");
        gif_bytes.extend_from_slice(&2u16.to_le_bytes());
        gif_bytes.extend_from_slice(&2u16.to_le_bytes());
        gif_bytes.push(0x81);
        gif_bytes.push(0);
        gif_bytes.push(0);
        for _ in 0..4 {
            gif_bytes.extend_from_slice(&[0u8, 0, 0]);
        }
        gif_bytes.push(0x2C);
        gif_bytes.extend_from_slice(&0u16.to_le_bytes()); // left
        gif_bytes.extend_from_slice(&0u16.to_le_bytes()); // top
        gif_bytes.extend_from_slice(&1u16.to_le_bytes()); // width -- smaller than the 2x2 screen
        gif_bytes.extend_from_slice(&1u16.to_le_bytes()); // height
        gif_bytes.push(0x00);

        assert!(
            decode_gif(&gif_bytes).is_none(),
            "a frame smaller than the logical screen must be rejected, not \
             composited onto a partially-transparent canvas"
        );
    }

    /// Neither a Global nor a Local Color Table present at all: there is
    /// no palette to resolve any pixel index against, so this must fail
    /// closed rather than guess at colors.
    #[test]
    fn decode_gif_rejects_a_frame_with_no_color_table_at_all() {
        let mut gif_bytes = Vec::new();
        gif_bytes.extend_from_slice(b"GIF89a");
        gif_bytes.extend_from_slice(&2u16.to_le_bytes());
        gif_bytes.extend_from_slice(&2u16.to_le_bytes());
        gif_bytes.push(0x00); // no GCT
        gif_bytes.push(0);
        gif_bytes.push(0);
        gif_bytes.push(0x2C);
        gif_bytes.extend_from_slice(&0u16.to_le_bytes());
        gif_bytes.extend_from_slice(&0u16.to_le_bytes());
        gif_bytes.extend_from_slice(&2u16.to_le_bytes());
        gif_bytes.extend_from_slice(&2u16.to_le_bytes());
        gif_bytes.push(0x00); // no LCT either, not interlaced

        assert!(
            decode_gif(&gif_bytes).is_none(),
            "with no resolvable color table at all, decoding must fail \
             closed rather than fabricate colors"
        );
    }

    /// A real, extracted GIF fixture -- `ppt/media/image1.gif` from
    /// `Test_Examples/pptx/python-pptx_test_slides.pptx` (the exact deck
    /// and media part this crate's own render-dispatch fix targets: a
    /// `descr="python-logo.gif"` picture that rendered blank before
    /// `decode_gif` existed), copied byte-for-byte to
    /// `crates/xenon-raster/tests/fixtures/
    /// python_pptx_test_slides_image1.gif`. A real, single-frame,
    /// non-interlaced, transparent-background GIF89a with a 256-entry
    /// Global Color Table and a Graphic Control Extension (transparent
    /// index 129) -- confirmed by direct inspection of the real file's own
    /// bytes (magic `GIF89a`, Logical Screen Descriptor), not assumed.
    /// Dimensions and the specific pixel values below were independently
    /// cross-checked against the same real bytes decoded by Pillow
    /// (`PIL.Image.open(...).convert("RGBA")`), a second, wholly
    /// independent GIF decoder -- not merely re-deriving whatever this
    /// module's own [`decode_gif`] happens to produce.
    const REAL_GIF_FIXTURE: &[u8] =
        include_bytes!("../tests/fixtures/python_pptx_test_slides_image1.gif");

    #[test]
    fn decode_gif_decodes_a_real_extracted_gif_with_the_correct_dimensions_and_known_pixels() {
        let image = decode_gif(REAL_GIF_FIXTURE).expect("a real, well-formed GIF must decode");
        assert_eq!(image.width, 211);
        assert_eq!(image.height, 71);
        assert_eq!(
            image.premultiplied_rgba.len(),
            211 * 71 * 4,
            "one RGBA8 (4-byte) pixel per declared source pixel, no more, no fewer"
        );
        let pixel = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * 211 + x) * 4) as usize;
            [
                image.premultiplied_rgba[i],
                image.premultiplied_rgba[i + 1],
                image.premultiplied_rgba[i + 2],
                image.premultiplied_rgba[i + 3],
            ]
        };
        // A corner pixel: the logo's own transparent background,
        // independently confirmed via Pillow (alpha 0 at (0,0)).
        assert_eq!(
            pixel(0, 0),
            [0, 0, 0, 0],
            "the transparent background must decode as alpha 0, RGB \
             collapsed to 0 by premultiplication"
        );
        // Three real, opaque interior pixels from the python logo artwork
        // itself, each cross-checked against Pillow's own independent
        // decode of the identical bytes -- opaque (alpha=255), so
        // premultiplication is a no-op and the RGB values match straight.
        assert_eq!(pixel(118, 10), [204, 204, 204, 255]);
        assert_eq!(pixel(119, 10), [153, 153, 153, 255]);
        assert_eq!(pixel(29, 11), [194, 209, 222, 255]);
    }

    #[test]
    fn decode_gif_is_deterministic_across_repeated_decodes_of_the_same_bytes() {
        let first = decode_gif(REAL_GIF_FIXTURE).expect("decodes");
        let second = decode_gif(REAL_GIF_FIXTURE).expect("decodes");
        assert_eq!(first.width, second.width);
        assert_eq!(first.height, second.height);
        assert_eq!(
            first.premultiplied_rgba, second.premultiplied_rgba,
            "decoding the same real GIF bytes twice must produce field-for-\
             field identical ImagePaint output"
        );
    }

    /// REL-REQ-5 / SPEC-14 deterministic mutation soak, the same posture
    /// [`decode_jpeg_mutation_soak_never_panics`] already establishes for
    /// JPEG (reusing that same test's own `Rng` type directly -- one
    /// small, independently-verified PRNG for this whole module's soak
    /// tests, not a second copy).
    #[test]
    fn decode_gif_mutation_soak_never_panics() {
        let mut rng = Rng(0x51A7_E7C0_FFEE_1234);
        for _ in 0..64 {
            let mut mutated = REAL_GIF_FIXTURE.to_vec();
            let pos = (rng.next() as usize) % mutated.len();
            let val = (rng.next() & 0xFF) as u8;
            mutated[pos] = val;
            // Outcome (Some or None) is unconstrained; the property this
            // soak proves is that no mutation of a real GIF's bytes ever
            // makes decode_gif panic.
            let _ = decode_gif(&mutated);
        }
    }
    // ---- a:alphaModFix ----

    /// The identity: `100_000` (fully opaque, and what every picture
    /// authoring no `a:alphaModFix` carries) must leave the buffer
    /// byte-for-byte untouched -- not merely "approximately unchanged"
    /// after a multiply-and-round round trip.
    #[test]
    fn apply_alpha_mod_fix_at_full_opacity_is_a_byte_exact_no_op() {
        let original: Vec<u8> = (0u8..=255).collect();
        let mut buf = original.clone();
        apply_alpha_mod_fix(&mut buf, 100_000);
        assert_eq!(buf, original);
    }

    /// The real fixture's own value, and the reason this scales all four
    /// channels rather than just alpha: the buffer is PREMULTIPLIED, so
    /// `(r*a, g*a, b*a, a)` scaled by k is every channel scaled by k.
    /// `poi_ArtisticEffectSample.pptx` slide2's layout authors
    /// `<a:alphaModFix amt="52000"/>`.
    ///
    /// Hand-computed at 52%, round-half-up: 200 -> (200*52000+50000)/100000
    /// = 10450000/100000 = 104; 100 -> 5250000/100000 = 52; 50 ->
    /// 2650000/100000 = 26; 255 -> 13310000/100000 = 133.
    #[test]
    fn apply_alpha_mod_fix_scales_every_premultiplied_channel_not_just_alpha() {
        let mut buf = vec![200, 100, 50, 255];
        apply_alpha_mod_fix(&mut buf, 52_000);
        assert_eq!(
            buf,
            vec![104, 52, 26, 133],
            "a premultiplied pixel scales uniformly; leaving RGB alone would              composite an over-bright colour"
        );
    }

    /// Degenerate percentages must clamp, never wrap or panic: 0% is
    /// fully transparent, and an over-100% value saturates at 255 per
    /// channel instead of overflowing.
    #[test]
    fn apply_alpha_mod_fix_clamps_degenerate_percentages() {
        let mut zero = vec![200, 100, 50, 255];
        apply_alpha_mod_fix(&mut zero, 0);
        assert_eq!(zero, vec![0, 0, 0, 0]);
        let mut over = vec![200, 100, 50, 255];
        apply_alpha_mod_fix(&mut over, 1_000_000); // 1000%
        assert_eq!(over, vec![255, 255, 255, 255]);
        let mut empty: Vec<u8> = Vec::new();
        apply_alpha_mod_fix(&mut empty, 52_000);
        assert!(empty.is_empty());
    }

    // ---- decode_tiff: baseline uncompressed strip TIFF ----

    /// Builds a real, well-formed uncompressed TIFF in either byte
    /// order: one strip, `samples` samples per pixel, 8 bits each.
    /// `extra_samples` becomes tag 338 when `Some` (1 = associated /
    /// premultiplied alpha, 2 = unassociated / straight).
    fn build_tiff(
        width: u32,
        height: u32,
        samples: u16,
        photometric: u16,
        compression: u16,
        extra_samples: Option<u16>,
        pixels: &[u8],
        big_endian: bool,
    ) -> Vec<u8> {
        let s16 = |v: u16| -> [u8; 2] {
            if big_endian {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        let s32 = |v: u32| -> [u8; 4] {
            if big_endian {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        // Header (8) + pixel data, then the IFD, then any spilled values.
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(if big_endian { b"MM\x00\x2a" } else { b"II\x2a\x00" });
        let ifd_off_pos = out.len();
        out.extend_from_slice(&s32(0)); // patched below
        let strip_off = u32::try_from(out.len()).unwrap();
        out.extend_from_slice(pixels);

        // BitsPerSample needs a spilled array once it exceeds 4 bytes
        // (i.e. more than two SHORTs), which is the 3- and 4-sample case.
        let bps_spill_off = u32::try_from(out.len()).unwrap();
        let spilled_bps = samples > 2;
        if spilled_bps {
            for _ in 0..samples {
                out.extend_from_slice(&s16(8));
            }
        }
        let ifd_off = u32::try_from(out.len()).unwrap();
        out[ifd_off_pos..ifd_off_pos + 4].copy_from_slice(&s32(ifd_off));

        let mut entries: Vec<(u16, u16, u32, [u8; 4])> = Vec::new();
        let inline16 = |v: u16| -> [u8; 4] {
            let b = s16(v);
            // A SHORT value sits in the FIRST two bytes of the 4-byte
            // value field, in both byte orders (TIFF 6.0 §2, "Value
            // Offset"): left-justified, not right-justified.
            [b[0], b[1], 0, 0]
        };
        let inline32 = |v: u32| -> [u8; 4] { s32(v) };
        entries.push((256, 3, 1, inline16(u16::try_from(width).unwrap())));
        entries.push((257, 3, 1, inline16(u16::try_from(height).unwrap())));
        if spilled_bps {
            entries.push((258, 3, u32::from(samples), inline32(bps_spill_off)));
        } else {
            entries.push((258, 3, 1, inline16(8)));
        }
        entries.push((259, 3, 1, inline16(compression)));
        entries.push((262, 3, 1, inline16(photometric)));
        entries.push((273, 4, 1, inline32(strip_off)));
        entries.push((277, 3, 1, inline16(samples)));
        entries.push((278, 3, 1, inline16(u16::try_from(height).unwrap())));
        entries.push((
            279,
            4,
            1,
            inline32(u32::try_from(pixels.len()).unwrap()),
        ));
        entries.push((284, 3, 1, inline16(1)));
        if let Some(es) = extra_samples {
            entries.push((338, 3, 1, inline16(es)));
        }
        entries.sort_by_key(|e| e.0); // TIFF requires ascending tag order

        let mut ifd: Vec<u8> = Vec::new();
        ifd.extend_from_slice(&s16(u16::try_from(entries.len()).unwrap()));
        for (tag, typ, count, value) in &entries {
            ifd.extend_from_slice(&s16(*tag));
            ifd.extend_from_slice(&s16(*typ));
            ifd.extend_from_slice(&s32(*count));
            ifd.extend_from_slice(value);
        }
        ifd.extend_from_slice(&s32(0)); // no next IFD
        out.extend_from_slice(&ifd);
        out
    }

    /// The plain case, in both byte orders: a 2x2 uncompressed RGB TIFF
    /// decodes to the same opaque pixels a PNG of the same image would.
    #[test]
    fn decode_tiff_reads_an_uncompressed_rgb_image_in_either_byte_order() {
        #[rustfmt::skip]
        let px: [u8; 12] = [
            255, 0, 0,    0, 255, 0,
            0, 0, 255,    255, 255, 0,
        ];
        for big_endian in [false, true] {
            let bytes = build_tiff(2, 2, 3, 2, 1, None, &px, big_endian);
            let img = decode_tiff(&bytes)
                .unwrap_or_else(|| panic!("well-formed TIFF must decode (big_endian={big_endian})"));
            assert_eq!((img.width, img.height), (2, 2));
            assert_eq!(&img.premultiplied_rgba[0..4], &[255, 0, 0, 255]);
            assert_eq!(&img.premultiplied_rgba[4..8], &[0, 255, 0, 255]);
            assert_eq!(&img.premultiplied_rgba[8..12], &[0, 0, 255, 255]);
            assert_eq!(&img.premultiplied_rgba[12..16], &[255, 255, 0, 255]);
        }
    }

    /// The discriminating alpha test, and the one mistake that would
    /// silently darken a whole image: TIFF `ExtraSamples = 1` is
    /// *associated* alpha -- already premultiplied -- so those samples
    /// must be used verbatim, while `ExtraSamples = 2` (unassociated) is
    /// straight alpha and must go through `premultiply`.
    ///
    /// One pixel, RGB (200, 100, 50) at alpha 128. Read as associated it
    /// stays (200, 100, 50, 128); read as unassociated it becomes
    /// floor(200*128/255)=100, floor(100*128/255)=50, floor(50*128/255)=25
    /// -- hand-computed, and the same numbers
    /// `decode_png_premultiplies_a_genuinely_partial_alpha_pixel` already
    /// pins for the PNG path.
    #[test]
    fn decode_tiff_associated_alpha_is_not_premultiplied_a_second_time() {
        let px: [u8; 4] = [200, 100, 50, 128];
        let associated = decode_tiff(&build_tiff(1, 1, 4, 2, 1, Some(1), &px, false))
            .expect("associated-alpha TIFF decodes");
        assert_eq!(
            associated.premultiplied_rgba,
            vec![200, 100, 50, 128],
            "ExtraSamples=1 samples are already premultiplied and must be copied verbatim"
        );
        let unassociated = decode_tiff(&build_tiff(1, 1, 4, 2, 1, Some(2), &px, false))
            .expect("unassociated-alpha TIFF decodes");
        assert_eq!(
            unassociated.premultiplied_rgba,
            vec![100, 50, 25, 128],
            "ExtraSamples=2 is straight alpha and must be premultiplied once"
        );
    }

    /// An 8-bit grayscale (`PhotometricInterpretation = 1`,
    /// `SamplesPerPixel = 1`) TIFF expands to opaque RGB.
    #[test]
    fn decode_tiff_expands_grayscale_to_opaque_rgb() {
        let px: [u8; 2] = [0, 255];
        let img = decode_tiff(&build_tiff(2, 1, 1, 1, 1, None, &px, false))
            .expect("grayscale TIFF decodes");
        assert_eq!(img.premultiplied_rgba, vec![0, 0, 0, 255, 255, 255, 255, 255]);
    }

    /// Everything outside the disclosed scope fails closed rather than
    /// being decoded as though it were the supported case. Compression 5
    /// is LZW -- the single most likely real-world TIFF this decoder
    /// cannot read, and reading its bytes as raw samples would produce a
    /// convincing-looking garbage image, which is worse than nothing.
    #[test]
    fn decode_tiff_refuses_every_case_outside_its_disclosed_scope() {
        let px: [u8; 12] = [1; 12];
        assert_eq!(
            decode_tiff(&build_tiff(2, 2, 3, 2, 5, None, &px, false)),
            None,
            "LZW (compression 5) is not implemented and must not be read as raw samples"
        );
        assert_eq!(
            decode_tiff(&build_tiff(2, 2, 3, 3, 1, None, &px, false)),
            None,
            "palette-colour (photometric 3) is not implemented"
        );
        assert_eq!(decode_tiff(b"II\x2a\x00"), None, "header with no IFD");
        assert_eq!(decode_tiff(b"not a tiff at all"), None);
        assert_eq!(decode_tiff(&[]), None);
    }

    /// REL-REQ-5 / SPEC-14: a decoder fed untrusted bytes must never
    /// panic. Truncates a real TIFF at every length, then mutates single
    /// bytes of it -- the same soak shape
    /// [`decode_gif_mutation_soak_never_panics`] already establishes.
    #[test]
    fn decode_tiff_truncation_and_mutation_soak_never_panics() {
        let px: [u8; 48] = [7; 48];
        let bytes = build_tiff(4, 4, 3, 2, 1, None, &px, true);
        for n in 0..bytes.len() {
            let _ = decode_tiff(&bytes[..n]);
        }
        let mut rng = Rng(0x7113_F00D_1234_5678);
        for _ in 0..256 {
            let mut mutated = bytes.clone();
            let pos = (rng.next() as usize) % mutated.len();
            mutated[pos] = (rng.next() & 0xFF) as u8;
            let _ = decode_tiff(&mutated);
        }
    }

    // ---- ImageDensity: PNG `pHYs` / JPEG JFIF `APP0` physical
    // resolution, the input to `a:tile`'s own native-size repeat period.

    /// Encodes a 1x1 PNG carrying a real `pHYs` chunk at `ppm` pixels
    /// per metre (`Unit::Meter`), the exact chunk shape
    /// `Test_Examples/pptx/poi_pptx2svg.pptx`'s own background image
    /// carries.
    fn png_with_phys(ppm: u32, unit: png::Unit) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 1, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_pixel_dims(Some(png::PixelDimensions {
                xppu: ppm,
                yppu: ppm,
                unit,
            }));
            let mut writer = encoder.write_header().expect("valid header");
            writer
                .write_image_data(&[255, 0, 0, 255])
                .expect("valid image data");
        }
        out
    }

    /// The measured, motivating case, asserted as arithmetic rather than
    /// as a rendered pixel: `poi_pptx2svg`'s background PNG is 128x128px
    /// and declares `pHYs` 2953 px/m (= 75.006 DPI), so its own native
    /// size is `128 * 36_000_000 / 2953 = 1_560_447` EMU -- 163.83 device
    /// px at 96 DPI, matching the 164px tile period autocorrelation finds
    /// in PowerPoint's own render of that slide. The pre-existing 96-DPI
    /// assumption would give `128 * 9525 = 1_219_200` EMU (128px), which
    /// is what this crate painted and PowerPoint plainly does not.
    #[test]
    fn png_phys_gives_the_measured_poi_pptx2svg_background_tile_native_size() {
        let density = image_density(&png_with_phys(2953, png::Unit::Meter))
            .expect("a pHYs chunk declaring metres is a physical resolution");
        assert_eq!(density.emu_per_px_x, (36_000_000, 2953));
        assert_eq!(density.native_x_emu(128), 1_560_447);
        assert_eq!(density.native_y_emu(128), 1_560_447);
        // The number that actually reaches the canvas, stated explicitly:
        // 1_560_447 EMU / 9525 EMU-per-px rounds to 164, not 128.
        assert_eq!((density.native_x_emu(128) + 9525 / 2) / 9525, 164);
    }

    /// `pHYs` with unit specifier 0 ("unit is unknown", PNG spec
    /// §11.3.5.3) declares only a pixel *aspect ratio*, no physical
    /// scale -- there is no native size to derive from it, so this must
    /// report `None` and leave the caller on its own default rather than
    /// treat the aspect numbers as though they were pixels-per-metre.
    #[test]
    fn png_phys_with_unspecified_unit_is_not_a_physical_resolution() {
        assert_eq!(image_density(&png_with_phys(2953, png::Unit::Unspecified)), None);
    }

    /// A PNG carrying no `pHYs` at all -- the overwhelmingly common case
    /// -- reports `None`, which is what keeps every image that has no
    /// opinion on its own physical size rendering exactly as before.
    #[test]
    fn png_without_a_phys_chunk_reports_no_density() {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 1, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            writer
                .write_image_data(&[255, 0, 0, 255])
                .expect("valid image data");
        }
        assert_eq!(image_density(&out), None);
    }

    /// A minimal JFIF `APP0` segment: SOI, then `FF E0`, a 16-byte
    /// segment length, `"JFIF "`, version 1.01, `units`, and the two
    /// 16-bit densities. Hand-built rather than encoded, because
    /// [`image_density`] reads marker framing only and never decodes --
    /// so the entropy-coded payload a real JPEG would carry is not
    /// needed to exercise it.
    fn jpeg_with_jfif_density(units: u8, x_den: u16, y_den: u16) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        out.extend_from_slice(b"JFIF ");
        out.extend_from_slice(&[0x01, 0x01, units]);
        out.extend_from_slice(&x_den.to_be_bytes());
        out.extend_from_slice(&y_den.to_be_bytes());
        out.extend_from_slice(&[0, 0]); // thumbnail 0x0
        out.extend_from_slice(&[0xFF, 0xD9]); // EOI
        out
    }

    /// JFIF `units = 1` is dots per inch, so one pixel is
    /// `914_400 / density` EMU: at the JFIF default 72 DPI a 72px axis
    /// is exactly one inch.
    #[test]
    fn jpeg_jfif_dots_per_inch_becomes_emu_per_pixel() {
        let density = image_density(&jpeg_with_jfif_density(1, 72, 72))
            .expect("JFIF units=1 declares dots per inch");
        assert_eq!(density.emu_per_px_x, (914_400, 72));
        assert_eq!(density.native_x_emu(72), 914_400);
    }

    /// JFIF `units = 2` is dots per centimetre -- a different constant,
    /// not a different code path, and the one a European-authored JPEG
    /// is most likely to carry.
    #[test]
    fn jpeg_jfif_dots_per_cm_becomes_emu_per_pixel() {
        let density = image_density(&jpeg_with_jfif_density(2, 100, 50))
            .expect("JFIF units=2 declares dots per cm");
        assert_eq!(density.emu_per_px_x, (360_000, 100));
        assert_eq!(density.emu_per_px_y, (360_000, 50));
        // 100 px at 100 dots/cm is 1 cm = 360_000 EMU; the Y axis is
        // half the resolution, so 100 px there spans twice the distance.
        assert_eq!(density.native_x_emu(100), 360_000);
        assert_eq!(density.native_y_emu(100), 720_000);
    }

    /// JFIF `units = 0` is a pixel *aspect ratio* only (JFIF 1.02 §A) --
    /// the same "no physical scale" case as PNG's own unit 0.
    #[test]
    fn jpeg_jfif_aspect_only_units_are_not_a_physical_resolution() {
        assert_eq!(image_density(&jpeg_with_jfif_density(0, 1, 1)), None);
    }

    /// A tent resample is a weighted mean of the pixels under each destination pixel's footprint, so the expectations below are worked out
    /// from that definition, not read off the code: four pixels `[0, 0, 255, 255]` brought to two have a footprint of two pixels, the tent
    /// weights over the four centres are `(.75, .75, .25, 0)` for the first and `(0, .25, .75, .75)` for the second, and the means are
    /// `63.75 / 1.75 = 36.4` and `382.5 / 1.75 = 218.6`.
    #[test]
    fn a_tent_resample_averages_the_footprint_of_each_destination_pixel() {
        let px = |v: u8| [v, v, v, 255];
        let src: Vec<u8> = [0u8, 0, 255, 255].into_iter().flat_map(px).collect();
        let out = resample_tent(&src, 4, 1, 2, 1).expect("a valid resample");
        assert_eq!(out, vec![36, 36, 36, 255, 219, 219, 219, 255]);
    }

    /// The same size is the identity (the unit tent is 1 at its own centre and 0 at the neighbours'), a flat picture stays flat at any size, and
    /// a premultiplied pixel stays one: an opaque red pixel beside a transparent one makes a half-covered red pixel, `(128, 0, 0, 128)`, not a
    /// red one at half the alpha.
    #[test]
    fn a_tent_resample_is_the_identity_at_the_same_size_and_keeps_premultiplied_pixels_valid() {
        let src: Vec<u8> = (0u8..12)
            .flat_map(|i| [i * 20, i * 7, 255 - i * 10, 255])
            .collect();
        assert_eq!(resample_tent(&src, 4, 3, 4, 3).expect("same size"), src);
        let flat: Vec<u8> = [10u8, 20, 30, 255].repeat(7 * 5);
        for (w, h) in [(3u32, 2u32), (7, 5), (11, 9), (1, 1)] {
            let out = resample_tent(&flat, 7, 5, w, h).expect("a flat resample");
            assert_eq!(out, [10u8, 20, 30, 255].repeat((w * h) as usize), "{w}x{h}");
        }
        let half = resample_tent(&[255, 0, 0, 255, 0, 0, 0, 0], 2, 1, 1, 1).expect("two to one");
        assert_eq!(half, vec![128, 0, 0, 128]);
    }

    /// A degenerate size or a buffer of the wrong length declines.
    #[test]
    fn a_tent_resample_declines_a_degenerate_size_or_a_wrong_length_buffer() {
        assert_eq!(resample_tent(&[0; 16], 2, 2, 0, 1), None);
        assert_eq!(resample_tent(&[0; 16], 0, 2, 1, 1), None);
        assert_eq!(resample_tent(&[0; 15], 2, 2, 1, 1), None);
    }

    /// A phase shift blends each pixel with the one before it, wrapping at the tile's edge: a four-pixel tile `[0, 100, 200, 100]` moved a
    /// quarter of a pixel right is `0.75 * p[m] + 0.25 * p[m - 1]`, `[25, 75, 175, 125]` (the first takes its predecessor from the last), the
    /// same on a column moved down, and no shift is the identity.
    #[test]
    fn a_tile_phase_shift_blends_each_pixel_with_its_predecessor_and_wraps() {
        let px = |v: u8| [v, v, v, 255];
        let tile: Vec<u8> = [0u8, 100, 200, 100].into_iter().flat_map(px).collect();
        let want: Vec<u8> = [25u8, 75, 175, 125].into_iter().flat_map(px).collect();
        assert_eq!(shift_tile_phase(&tile, 4, 1, 64, 0).expect("shifts"), want);
        assert_eq!(shift_tile_phase(&tile, 1, 4, 0, 64).expect("shifts"), want);
        assert_eq!(shift_tile_phase(&tile, 4, 1, 0, 0).expect("shifts"), tile);
        // a flat tile stays flat whatever the shift, and a half pixel averages neighbours
        let flat = [10u8, 20, 30, 255].repeat(6);
        assert_eq!(
            shift_tile_phase(&flat, 3, 2, 77, 201).expect("shifts"),
            flat
        );
        let half = shift_tile_phase(&tile, 4, 1, 128, 0).expect("shifts");
        assert_eq!(
            half.iter().step_by(4).copied().collect::<Vec<u8>>(),
            vec![50, 50, 150, 150]
        );
        assert_eq!(
            shift_tile_phase(&tile, 4, 2, 0, 0),
            None,
            "a buffer of the wrong length declines"
        );
    }

    /// REL-REQ-5: `image_density` is a parser fed untrusted bytes, so it
    /// must fail closed on anything malformed rather than panic. Feeds
    /// it truncations of a real PNG and a real JPEG at every length, plus
    /// bytes of neither format.
    #[test]
    fn image_density_never_panics_on_truncated_or_foreign_bytes() {
        let png = png_with_phys(2953, png::Unit::Meter);
        for n in 0..png.len() {
            let _ = image_density(&png[..n]);
        }
        let jpeg = jpeg_with_jfif_density(1, 300, 300);
        for n in 0..jpeg.len() {
            let _ = image_density(&jpeg[..n]);
        }
        assert_eq!(image_density(b"not an image at all"), None);
        assert_eq!(image_density(&[]), None);
    }
}
