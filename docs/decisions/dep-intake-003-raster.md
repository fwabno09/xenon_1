# Dependency intake 003 — tiny-skia + png (round 3)

Date: 2026-07-27. Process: docs/dependency-intake.md (ARCH-REQ-18/9,
REL-REQ-5, App K B.1/B.2). Network use this round: crates.io cargo fetch
only (the standing "crates.io only via documented intake" constraint; this
note is the documentation). Trigger: the first raster slice (SPEC-05) — a
CPU raster backend and a PNG encoder are both named directly in App K B.1's
locked manifest row and cannot be substituted without a B.1 amendment.

## Decision

**Accepted:** `tiny-skia 0.12.0`, `default-features = false, features =
["std"]` (xenon-raster; RN-REQ-18 backend). **Accepted:** `png 0.18.1`,
default features (xenon-raster; App K B.10's pinned PNG settings —
IHDR/IDAT/IEND only, RGBA8, filter None, compression level 6). Exact `=`
pins in `[workspace.dependencies]`; checksums in `Cargo.lock` and
`specs/dependencies-v0.1.toml` (same commit).

**Not adopted:** `tiny-skia`'s own `png`/`png-format` features — disabled.
Encoding needs exact, contractual control over PNG settings (App K B.10:
no ancillary chunks, fixed compression level, byte-pure hashes); tiny-skia's
built-in PNG path does not expose that knob-for-knob, so the standalone
`png` crate (already B.1-named) owns encoding and tiny-skia owns pixels
only. `tiny-skia`'s `simd` feature — left off for this first slice
(RN-INV-1 same-platform determinism holds either way per B.2's SIMD-is-
deterministic reasoning already accepted for `sha2`/`cpufeatures` in
intake 002; `simd` is deferred rather than rejected, revisit when perf
work needs it — no correctness or determinism argument against it).

## Accepted crate: tiny-skia 0.12.0

1. **Concern served:** App K B.1's raster-backend row (named crate);
   RN-REQ-18's `RasterBackend` shape (`fill_path`/`stroke_path`/
   `blit_glyphs`/`set_clip`/`end`) is implemented against tiny-skia's
   `Pixmap`/`Paint`/`PathBuilder`/`Stroke` API in this commit's
   `xenon-raster` slice (fill/stroke of axis-aligned shape boxes only;
   glyphs and clips are later tickets, not yet called).
2. **Licence:** BSD-3-Clause (crates.io metadata + fetched `Cargo.toml`).
   Apache-2.0-compatible (permissive, no copyleft/patent conflict).
3. **Maintenance:** RazrFalcon/tiny-skia — a maintained, widely-used
   no_std-capable Skia-subset port; 0.12.0 is its current stable line.
   Declared `rust-version` inside our pin.
4. **Unsafe surface (fetched 0.12.0 sources, grep-counted `unsafe` token
   lines under `src/`):** no `forbid(unsafe_code)`; **152** unsafe-token
   lines in `tiny-skia` itself (pixel-buffer raw-pointer access, SIMD
   fill/blend paths behind `cfg` dispatch) + **3** in its `tiny-skia-path`
   sub-crate. This is the real unsafe mass of this intake, expected and
   recorded rather than hidden (same posture as `generic-array` in intake
   002): a CPU rasterizer manipulating raw pixel buffers has no safe-only
   implementation at this performance tier, and B.1 names this exact
   crate rather than deferring to a hand-rolled first-party rasterizer.
5. **Determinism impact:** with `simd` off, tiny-skia's fill/stroke paths
   are the portable scalar implementation — no runtime CPU-feature
   dispatch, no float-precision divergence across repeated same-platform
   runs (RN-INV-1). Cross-platform pixel identity is explicitly NOT
   promised (RN-INV-4) — the pinned-version-participates-in-the-envelope
   posture from App K B.10 applies: upgrading this pin requires
   regenerating goldens.
6. **Feature flags:** `default-features = false, features = ["std"]`.
   `png`/`png-format` off (encoding owned by the `png` crate below);
   `simd` off (deferred, not rejected — see above); `no-std-float` N/A
   (std is on).
7. **Pins:** `tiny-skia = "=0.12.0"` (workspace); checksums
   `47ffee5e…5a91ea` (tiny-skia) / `edca365c…f01fdeeb9` (tiny-skia-path)
   in Cargo.lock + specs/dependencies-v0.1.toml.

## Accepted crate: png 0.18.1

1. **Concern served:** App K B.10's pinned PNG encoder (named crate):
   color type RGBA8, bit depth 8, filter `None`, compression level 6,
   chunk order IHDR→IDAT→IEND, no ancillary chunks (no tEXt/tIME/gAMA/
   iCCP) — every one of these is an explicit `png::Encoder` call in this
   commit's `xenon-raster::write_png`, not a default left implicit.
2. **Licence:** MIT OR Apache-2.0.
3. **Maintenance:** `image-rs/image-png` — the same organization/tree
   that owns the broader `image` crate this project already rejected for
   pixel-decode (B.1's v1.8 finding F2); this intake is encode-only,
   scoped to `xenon-raster`, and does not reopen that finding — no
   pixel-decode symbol is introduced (`png::Decoder` is never called by
   engine code; only `png::Encoder`).
4. **Unsafe surface:** 1 unsafe-token line in `png` itself (a documented
   scratch-buffer resize). Default features pull real transitive weight
   (below) — recorded in full, not trimmed silently.
5. **Determinism impact:** deterministic encoder settings fully pinned by
   this commit's call site (filter `None`, fixed compression level);
   `png`'s own compression backend choice among its transitive deflate
   implementations does not affect the *decoded* pixel content (lossless
   format) and this project never diffs PNG bytes directly — frame
   goldens compare decoded pixels or documented byte-exact settings, per
   App K B.10; this ticket does not yet add a goldens suite (raster v0
   has no reference images to diff against — future ticket).
6. **Feature flags:** default (`benchmarks`/`unstable`/`zlib-rs` all
   off already at default — nothing trimmed further; trimming below
   default risked disabling required encode paths without a documented
   feature map, so this intake leaves it at upstream default rather than
   guess).
7. **Pins:** `png = "=0.18.1"` (workspace); checksum `60769b8b…05128a61`
   in Cargo.lock + specs/dependencies-v0.1.toml.

## Transitive tree (all recorded in specs/dependencies-v0.1.toml)

Resolved for x86_64-pc-windows-gnu (this commit's `cargo build`):

- **arrayref 0.3.9** (BSD-2-Clause) — 18 unsafe-token lines (fixed-size
  slice-to-array casts; tiny-skia's own convention for buffer views).
- **arrayvec 0.7.8** (MIT OR Apache-2.0) — 58 unsafe-token lines
  (stack-allocated vec internals; widely-vetted, pre-`MaybeUninit`-era
  API still in common use).
- **bytemuck 1.25.2** (Zlib OR Apache-2.0 OR MIT) — **389** unsafe-token
  lines, the largest count in this tree by far; recorded plainly: this
  crate's entire purpose is safe-*interface* pod-casting built on
  necessarily-unsafe transmutes, one of the most widely-audited crates in
  the ecosystem for exactly this reason (used by tiny-skia for pixel
  buffer reinterpretation).
- **strict-num 0.1.1** (MIT) — 8 unsafe-token lines (non-NaN float
  wrapper; used by tiny-skia-path's geometry, not by anything in our own
  code paths since raster v0 works in integer EMU until the final
  tiny-skia call).
- **log 0.4.33** (MIT OR Apache-2.0) — 8 unsafe-token lines (the standard
  logging facade; xenon-raster does not install a logger, so this is a
  no-op dependency at runtime — no SPEC-19 observability surface
  implied).
- **cfg-if** — already in the tree (intake 002, via `sha2`); reused, no
  new entry.
- **bitflags 2.13.1** (MIT OR Apache-2.0) — 4 unsafe-token lines
  (png's chunk-flags type).
- **crc32fast 1.5.0** (MIT OR Apache-2.0) — 6 unsafe-token lines (PNG
  chunk CRC32; SIMD-accelerated with scalar fallback, same
  determinism-unaffected-by-dispatch reasoning as intake 002's
  cpufeatures).
- **fdeflate 0.3.7** (MIT OR Apache-2.0) — 1 unsafe-token line; png's
  fast default DEFLATE encoder.
- **flate2 1.1.9** (MIT OR Apache-2.0) — 37 unsafe-token lines; png's
  fallback DEFLATE path (FFI-free `miniz_oxide` backend selected below,
  not the system-zlib backend — no C toolchain / cc dependency pulled).
- **simd-adler32 0.3.10** (MIT) — 36 unsafe-token lines (Adler-32 for
  flate2/miniz_oxide's zlib wrapper).
- **miniz_oxide 0.8.9** (MIT OR Zlib OR Apache-2.0) — 4 unsafe-token
  lines. **Recorded divergence:** this is a *second, older* miniz_oxide
  version alongside the `miniz_oxide 0.9.1` already pinned directly for
  `xenon-opc`'s IO-A6 inflate path (intake 001). Cargo resolves two
  copies because `png`→`flate2`→`miniz_oxide` floats on its own
  semver-compatible range rather than our workspace's exact pin. This
  does not create a determinism or correctness problem (the two copies
  never share state; `xenon-opc`'s ZIP reader never calls into `png`'s
  copy or vice versa) but it is real supply-chain duplication, recorded
  here rather than hidden — a future SPEC-02 dependency-hygiene pass
  could pin `png`'s transitive `miniz_oxide` if/when `png` exposes that
  knob, or accept the duplication permanently as the cost of two
  independently-versioned upstream trees.

## Consequences

- `xenon-raster` gains its first real dependencies and its first
  non-empty source; `xenon-layout` gains its first dependency
  (`xenon-model`, path-internal, no intake needed).
- The workspace dependency tree now carries two `miniz_oxide` versions
  (0.9.1 direct, 0.8.9 transitive via png/flate2) — see the recorded
  divergence above; not a blocker, flagged for a future hygiene pass.
- Still pending, each needing its own intake round: rustybuzz,
  skrifa/read-fonts, icu4x, unicode-*, slotmap, indexmap, thiserror,
  serde/serde_json.
- cargo-deny / cargo-vet wiring remains a tool intake (not sanctioned).
