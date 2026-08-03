# Dependency intake 008 — zune-jpeg (+ zune-core), SIMD features disabled

Date: 2026-08-03. Process: `docs/dependency-intake.md`'s own seven-point
intake-scoring checklist (ARCH-REQ-18/ARCH-REQ-9/REL-REQ-5). Companion
document: `docs/decisions/media-intake-002-jpeg-raster-decode.md` scores
the separate SPEC-17 MEDIA-REQ-4 sandboxing checklist for promoting JPEG
from "not decoded" to "decoded" — this doc answers only "is this crate
safe/sound/licensed to add," that one answers "is it safe to actually
decode untrusted JPEG bytes with it."

**Trigger:** the user's own direct request, item 2 of a 10-item survey of
candidate next work presented in this session's own live chat ("JPEG
image decode — SPEC-17 MEDIA-REQ-1's next raster-image row after PNG;
needs a *new* crates.io dependency, its own dep-intake round"), explicitly
picked and confirmed ("start working on 2 aswell make sure it is very
detailed"). `docs/dependency-intake.md`'s own "Intake-approved candidate
set (v1.9)" list does **not** name a JPEG crate at all — unlike several
prior rounds (unicode-bidi, unicode-linebreak) which executed an
already-named v1.9 candidate, this is a genuinely new crate evaluated from
scratch this round, same posture `png`'s own original dep-intake-003
scoring took before anything named it.

## 1. Concern served

App K B.1's "Raster images (JPEG)" row / SPEC-17 MEDIA-REQ-1's own
explicitly-named "first candidate promotion" after PNG. `xenon-raster`
has zero JPEG decode capability today — every `p:pic` shape whose target
media is a JPEG currently renders only its bounds (geometry, stroke),
never its pixels, the same MEDIA-REQ-1 "not decoded" placeholder posture
PNG itself carried before `media-intake-001`.

**The `image` crate remains explicitly rejected** — `docs/
dependency-intake.md`'s own "Deleted from v0.1 by the F2 amendment" note
("no pixel-decode symbol linkable in tier-1 profiles") stands unchanged;
this round evaluates a narrow, JPEG-only decoder instead, the identical
"one format, one small crate" shape `png`'s own acceptance already
established as this workspace's pattern for raster decode.

## 2. Licence

**`zune-jpeg` 0.5.15**: `MIT OR Apache-2.0 OR Zlib` (confirmed directly
from the vendored crate's own `Cargo.toml`, not just crates.io's summary
field — `LICENSE-APACHE`/`LICENSE-MIT`/`LICENSE-ZLIB` all present in the
downloaded `.crate` tarball). Apache-2.0-compatible; strictly more
permissive than this workspace's own Apache-2.0 licensing (a triple-OR
including Apache-2.0 itself).

**`zune-core` 0.5.1`** (zune-jpeg's own one direct dependency — the
*only* transitive dependency this intake adds; confirmed via `cargo
build`'s own resolved `Cargo.lock`, two packages total): same
`MIT OR Apache-2.0 OR Zlib`, confirmed the same way.

Zero other transitive dependencies — `zune-jpeg`'s own downloaded
`Cargo.toml` lists exactly one `[dependencies]` entry (`zune-core`), and
`zune-core`'s own manifest lists none. The smallest possible dependency
footprint for this concern, matching `png`'s own "one small, focused
crate" precedent rather than a multi-format umbrella library.

## 3. Maintenance

- 87,017,367 cumulative downloads at time of this intake (crates.io API,
  fetched directly, not estimated) — this is not a niche or experimental
  crate; it is, among other things, the `image` crate's own current
  default JPEG backend upstream.
- Release cadence: 8 releases in the 3 months immediately preceding this
  intake (`0.5.8` 2025-12-23 through `0.5.15` 2026-03-26, all still
  `MIT OR Apache-2.0 OR Zlib`, none yanked) — actively maintained, not
  dormant.
- Real, findable upstream repository:
  `https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg`
  (a monorepo housing the wider `zune-image` project's own several
  format crates; `zune-jpeg` is one focused member of it).
- MSRV: `rust-version = "1.75.0"` (from the vendored `Cargo.toml`), well
  under this workspace's own pinned toolchain (`rust-toolchain.toml`,
  `1.97.1`) — no MSRV conflict.

## 4. Unsafe surface — the load-bearing finding this intake turns on

**`zune-core` (the transitive dependency): zero real `unsafe` usage.**
Every occurrence of the literal string `"unsafe"` in its source is inside
a doc comment describing a *runtime option flag* (`DecoderOptions::
use_unsafe`, a knob `zune-jpeg` itself reads — see below), not actual
`unsafe` code in `zune-core` itself. Confirmed by grepping the full
vendored source tree.

**`zune-jpeg` itself: 96 raw `unsafe` occurrences across 12 files — but
every single one is compiled out under the exact feature configuration
this intake adopts.** Read directly from the vendored source (not
assumed from the crate's own "safe" tagline in its crates.io
description): all `unsafe` code lives in SIMD-acceleration paths —
`unsafe_utils_avx2.rs`/`unsafe_utils_neon.rs` (x86 AVX2 and ARM NEON
intrinsic helpers), `idct/avx2.rs`/`idct/neon.rs`, `color_convert/
avx.rs`/`color_convert/neon64.rs`, and the AVX2/NEON branches inside
`upsampler.rs`. Every one of these files (or the specific `unsafe` items
inside files that also contain safe scalar code, like `idct.rs`'s
`choose_idct_func`) is gated behind `#[cfg(feature = "x86")]` and/or
`#[cfg(feature = "neon")]` — verified directly, e.g.
`unsafe_utils_avx2.rs`'s own first line is a whole-file
`#![cfg(all(feature = "x86", any(target_arch = "x86", target_arch =
"x86_64")))]`, meaning the entire file compiles to nothing at all unless
that feature is enabled on that target.

`zune-jpeg`'s own default features are `["x86", "neon", "std"]`. **This
intake adopts `default-features = false, features = ["std"]`** —
disabling both SIMD features, keeping only `std` (needed for `Vec`/
`std::io` support; the crate also offers a `#![no_std]`-compatible mode
this workspace has no use for). Under this configuration:

- **Empirically verified, not just reasoned about from `cfg` attributes**:
  a disposable scratch crate pinning `zune-jpeg = { version = "=0.5.15",
  default-features = false, features = ["std"] }` was built
  (`cargo build`, clean, two total dependencies resolved) and run against
  a real, extracted embedded JPEG (`ppt/media/image1.jpeg` from
  `Test_Examples/pptx/lo_sd_accent-color.pptx`, a genuine
  photograph-derived JFIF/EXIF file, not a synthetic fixture) —
  `JpegDecoder::decode` returned correct pixel data (174x138 RGB, exactly
  `174 * 138 * 3 = 72,036` bytes), proving the disabled-SIMD scalar-only
  path is not just theoretically unsafe-free but genuinely functional
  end to end.
- With `x86`/`neon` both off, `choose_idct_func`'s own two `#[cfg(feature
  = "x86")]`/`#[cfg(feature = "neon")]` branches (the only call sites that
  ever reach an `unsafe` block in the whole crate, per the source read
  above) do not exist in the compiled binary at all — not a runtime
  branch that happens not to be taken, but code that was never compiled
  in. `zune-core`'s own `DecoderOptions::use_unsafe`/`is_unsafe_enabled`
  flag (the option the doc comments above reference) governs exactly this
  same SIMD gate from the *decoder's own configuration* side; this intake
  does not need to touch it at all, since the *feature flags* already
  remove the code paths those options would otherwise select between.

**Net result, stated plainly**: with the feature set this intake pins,
zero `unsafe` code from either crate is reachable — a de facto
`forbid(unsafe_code)` outcome for this dependency, achieved via Cargo
feature selection rather than the crate's own top-level attribute (unlike
`png`, which is unconditionally `#![forbid(unsafe_code)]` regardless of
its own feature set — a real, honest difference between the two crates'
own postures, not elided). This is a narrower, feature-flag-contingent
safety property, not an intrinsic one — a future edit to this crate's own
default/enabled feature set in this workspace would need to re-check this
finding, not assume it holds forever.

**Fuzzing**: unlike `png`'s own dep-intake-003/media-intake-001, which
recorded "no independent fuzz coverage found, deferred to this
workspace's own standing libFuzzer-sanction blocker" as an open gap,
`zune-jpeg` **ships its own real upstream fuzz targets** — confirmed by
listing `github.com/etemesi254/zune-image`'s own
`crates/zune-jpeg/fuzz/fuzz_targets/` directory directly via the GitHub
API: `decode_buffer.rs`, `decode_incremental.rs`, `fuzz_idct.rs` all
exist. This workspace still cannot run its *own* fuzz targets against
this dependency (the same standing toolchain blocker every prior intake
in this file has recorded), but the crate itself is not
unfuzzed-by-anyone — a meaningfully stronger starting position than
`png`'s own had at its own intake.

**No known RustSec advisories**: `rustsec/advisory-db`'s own
`crates/`-directory listing contains no `zune-jpeg` or `zune-core` entry
at all (checked directly against the live GitHub repository, not a stale
local mirror).

## 5. Determinism impact (B.2 guardrails)

- Zero `HashMap` usage anywhere in `zune-jpeg`'s own source (grepped
  directly) — no iteration-order-dependent output.
- Zero `SystemTime`/`std::env`/`rand::` usage anywhere in the source —
  no ambient time, environment, or randomness reaching decode output.
- With SIMD disabled (per §4 above), decode takes exactly one code path
  regardless of the host CPU's own actual feature set — a *stronger*
  determinism story than leaving SIMD enabled would have been (even
  though the crate's own test suite, `idct.rs`'s `idct_test0` etc., does
  assert its scalar and vector IDCT paths produce bit-identical output,
  disabling the vector path entirely removes any dependency on that
  guarantee continuing to hold in a future crate version).
- **One honest, narrow float note**: the scalar IDCT (`idct/scalar.rs`)
  internally computes a single fixed-point constant via `f2f(x: f32) ->
  i32 { (x * 4096.0 + 0.5) as i32 }`, called exactly twice, both times on
  the same hardcoded literal (`f2f(1.175875602)`, the standard AAN/IDCT
  cosine-basis constant every practical JPEG decoder implementation
  world-wide uses) — not per-pixel or input-data-dependent floating
  point, a single deterministic constant-folding-shaped computation on a
  fixed literal, not the kind of data-dependent float drift B.2's own
  guardrails are concerned with. Recorded for completeness, not treated
  as a real determinism risk.
- This crate's own decoded pixel bytes then feed
  `xenon_raster::image`'s own existing integer-only premultiplication
  path (see the companion media-intake doc) — no additional float
  arithmetic is introduced downstream of the decode call itself.

## 6. Feature flags

`default-features = false`, `features = ["std"]` — explicitly disables
this crate's own default `x86`/`neon` SIMD-acceleration features (§4
above is the reason: doing so removes 100% of this crate's own `unsafe`
code from the compiled artifact). `zune-core` has no relevant feature
flags of its own affected by this choice (`std` is the only feature
`zune-jpeg` itself requests from it).

## 7. Pins

Recorded in `specs/dependencies-v0.1.toml`'s own two new `[[dependency]]`
entries (exact versions + registry checksums, both obtained directly from
a real `cargo build`'s own generated `Cargo.lock`, not copied from
crates.io's display page):

- `zune-jpeg` `0.5.15`,
  checksum `27bc9d5b815bc103f142aa054f561d9187d191692ec7c2d1e2b4737f8dbd7296`
- `zune-core` `0.5.1`,
  checksum `cb8a0807f7c01457d0379ba880ba6322660448ddebc890ce29bb64da71fb40f9`

## Not adopted this round, explicitly deferred

- GIF, BMP, TIFF, WebP decode — all remain MEDIA-REQ-1's placeholder
  posture; each would need its own separate crate and its own dep-intake
  round, same posture this note's own trigger text already states.
- Re-enabling `x86`/`neon` SIMD acceleration — would reintroduce real
  `unsafe` code for a performance gain this engine (a correctness/
  determinism-focused layout and verification engine, not a
  high-throughput image pipeline) has no stated requirement for yet; a
  future performance ticket could reopen this specific tradeoff with its
  own justification, not silently flip the feature flags.
- Running this workspace's own fuzz targets against `zune-jpeg` — still
  blocked on the standing project-wide libFuzzer-sanction gap, unchanged
  by this intake.

## Consequences retired / still open

- This workspace now has a real, narrowly-scoped, empirically-verified-
  unsafe-free-under-its-pinned-feature-set JPEG decoder available to
  `xenon-raster`. See `media-intake-002-jpeg-raster-decode.md` for the
  actual MEDIA-REQ-4 promotion decision and its own honest scoring.
- Still open, unchanged by this round: GIF/BMP/TIFF/WebP decode, this
  workspace's own fuzz-tooling sanction, the wider `image` crate's own
  standing rejection (unaffected — this intake reinforces the "narrow,
  single-format crates" pattern rather than reopening that question).
