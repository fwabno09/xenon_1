# Dependency intake 010 — jpeg-encoder, "simd"/"benchmark" features disabled

> Renumbered from an originally-claimed 009 after a same-session collision
> with a separate, concurrent dependency intake (`tracing`, SPEC-19
> OBS-REQ-3/4 structured logging) that also claimed 009 — resolved in
> tracing's favor since its own registration reached `Cargo.toml`/
> `specs/dependencies-v0.1.toml`/`docs/dependency-intake.md` first. No
> other content in this document changed.

Date: 2026-08-05. Process: `docs/dependency-intake.md`'s own seven-point
intake-scoring checklist (ARCH-REQ-18/ARCH-REQ-9/REL-REQ-5). Companion
document: `docs/decisions/media-intake-003-jpeg-raster-encode.md` scores
the separate question of whether it is sound to actually *use* this crate
to encode this engine's own rasterized pixel buffer — this doc answers
only "is this crate safe/sound/licensed to add."

**Trigger:** a direct task request to add a real JPEG *encoder* alongside
the already-existing JPEG *decoder* (`zune-jpeg`, `dep-intake-008-zune-
jpeg.md`) — `xenon-raster` can decode embedded JPEG pictures but had no
way to *produce* JPEG output bytes at all; every render path (`xenon
render`) could only ever write PNG. `docs/dependency-intake.md`'s own
"Intake-approved candidate set (v1.9)" list does not name a JPEG encoder
crate at all — a genuinely new crate evaluated from scratch this round,
same posture `dep-intake-008-zune-jpeg.md` itself took for the decode
side (neither PNG nor JPEG decode/encode was pre-named in that v1.9 list
before its own round landed it).

## 1. Concern served

Extends App K B.10's own pinned raster-**encode** contract (SPEC-05),
which today names only PNG ("the pinned `png` crate; color type RGBA8,
bit depth 8, filter `None`, compression level 6, ... metadata-free so
hashes are pure functions of pixels"), to a second output format —
`xenon_raster::render::encode_jpeg`, the direct sibling of the existing
`encode_png`. **Not** a MEDIA-REQ-1/MEDIA-REQ-4 concern (that family
governs *decoding* untrusted embedded picture bytes read out of a
`.pptx`'s own media parts) — this is the reverse direction, output only:
`encode_jpeg`'s only input is this engine's own already-rasterized,
already-bounded RGBA8 pixel buffer (`crate::backend::RgbaBuf`), never
bytes parsed from an external file. See `media-intake-003-jpeg-raster-
encode.md` for the full account of why that distinction matters and
which invariant (RN-INV-1, byte-determinism) actually governs this
addition instead.

**The `image` crate remains explicitly rejected**, same standing posture
`dep-intake-008-zune-jpeg.md` §1 already restated for the decode side —
this round evaluates a narrow, JPEG-only encoder instead, the same "one
format, one small crate" pattern `png`/`zune-jpeg` already established.

## 2. Licence

**`jpeg-encoder` 0.7.1**: `(MIT OR Apache-2.0) AND IJG` (confirmed
directly from the vendored crate's own `Cargo.toml`, not just crates.io's
summary field). This is a *conjunction*, not the simple disjunction every
other dependency in this workspace carries so far — it means two
different sets of terms both apply, not "pick one":

- The bulk of the crate (including its own public API, `Encoder`,
  `ImageBuffer`, the writer/marker/huffman/quantization modules) is dual
  `MIT OR Apache-2.0` — strictly compatible with this workspace's own
  Apache-2.0 licensing, same as every other dependency here.
- **`src/fdct.rs`** (the scalar forward-DCT this crate's own default,
  non-`simd` build actually calls) is a direct Rust port of the
  Independent JPEG Group's (IJG) reference forward-DCT code — its own
  file header says so explicitly ("Ported from mozjpeg to rust... This
  file was part of the Independent JPEG Group's software: Copyright (C)
  1991-1996, Thomas G. Lane"). This file (and `src/avx2/fdct.rs`, the
  SIMD-only sibling this workspace's own feature pin never compiles, see
  §4) is covered by the separate IJG licence, reproduced by the crate's
  own upstream `LICENSE-IJG` documentation file (itself sourced, per its
  own text, from a Chromium-local copy of the original IJG README — a
  real, previously-vetted-by-a-major-project provenance trail, not
  invented for this intake).

**The IJG licence is permissive** (BSD-family-shaped: "use, copy, modify,
and distribute this software... for any purpose, without fee"), but it
carries a **real, distinct attribution condition** neither MIT nor
Apache-2.0 requires in this exact shape: "(2) If only executable code is
distributed, then the accompanying documentation must state that 'this
software is based in part on the work of the Independent JPEG Group'."
This is the reason a top-level `NOTICE` file was added to this repository
alongside this intake (previously absent) — reproducing the IJG licence's
full text and its required attribution sentence, satisfying condition (2)
for any distributed build of `xenon-raster`/`xenon-cli`, and condition (1)
("this README file must be included... if source is distributed") for
this repository's own source form. This is a compliance *action* taken as
part of this intake, not merely a documented future gap — see the
`NOTICE` file itself, and this intake's own "Consequences" section below.

**No copyleft, no obligation on this project's own code**: the IJG
licence's conditions are attribution/notice requirements on *this specific
third-party code*, not a requirement that any of this project's own
source be relicensed or disclosed — compatible with Apache-2.0 the same
way a NOTICE-file-satisfied attribution requirement always is (Apache-2.0
§4(d) itself contemplates exactly this "carry third-party attribution
notices in a NOTICE file" mechanism).

## 3. Maintenance

- 7,065,468 cumulative downloads at time of this intake (crates.io API,
  fetched directly) — a real, actively-used crate, smaller than
  `zune-jpeg`'s own 87M (that crate is the wider `image` ecosystem's
  default JPEG *decode* backend; this one has no equivalently dominant
  single consumer this intake could verify) but far from niche or
  experimental.
- Release cadence: 0.7.1 (2026-07-27, days before this intake), 0.7.0
  (2026-01-20), 0.6.1 (2025-03-23), 0.6.0 (2023-10-09), 0.5.1
  (2022-03-31) — actively maintained across multiple years, no version
  yanked (checked directly against the crates.io API's own per-version
  listing).
- Real, findable upstream repository:
  `https://github.com/vstroebel/jpeg-encoder`, 238 commits on `main`, a
  `fuzz/` directory (see §4), and a GitHub Actions CI badge in its own
  README.
- **Single maintainer** (one name visible across the repository's own
  contributor listing) — a real, honestly-recorded bus-factor concern,
  same posture this intake process asks every round to record plainly
  rather than omit.
- MSRV: `rust-version = "1.87"`, `edition = "2024"` (from the vendored
  `Cargo.toml`) — under this workspace's own pinned toolchain
  (`rust-toolchain.toml`, `1.97.1`), no conflict.
- **Considered and not selected**: a live crates.io search for "jpeg
  encoder" surfaced several newer pure-Rust alternatives (`mozjpeg-rs`,
  `libjpeg-turbo-rs`, `zenjpeg`, `oxideav-mjpeg`, `rusty_jpeg`,
  `jpegli-rs`) — all with meaningfully lower download counts (61,460 down
  to 204) and none independently audited this round; `jpeg-encoder` is
  the clear, most-adopted, longest-track-record pure-Rust JPEG encoder
  available, the same "pick the established, focused crate" reasoning
  `png`/`zune-jpeg` themselves were chosen under.

## 4. Unsafe surface — the load-bearing finding this intake turns on

**Zero `unsafe` code compiles under this intake's own chosen feature
set — compiler-enforced, not just reasoned from `cfg` gates.** Read
directly from the vendored source: `src/lib.rs` carries
`#![cfg_attr(not(feature = "simd"), forbid(unsafe_code))]` at the crate's
own top level. This workspace pins `default-features = false, features =
["std"]` — the crate's own default feature set is already just `["std"]`
(`default = ["std"]` in its own `Cargo.toml`; `simd`/`benchmark` are both
separate, non-default opt-ins), so this pin changes nothing about which
features are enabled and exists purely for the same defensive,
explicit-over-implicit reason `dep-intake-008-zune-jpeg.md`'s own
identical-shaped pin already established: a future upstream default
change cannot silently re-enable `simd` under us without this workspace's
own `Cargo.toml` line changing too.

With `simd` off, `forbid(unsafe_code)` is **unconditionally active** on
this crate for this build — not a runtime branch that happens not to be
taken, and not this workspace's own reasoning about which files get
compiled in (`zune-jpeg`'s own posture, per `dep-intake-008` §4): the
Rust compiler itself refuses to accept any `unsafe` block anywhere in the
crate under this configuration. This is a **strictly stronger, more
directly verifiable property** than `zune-jpeg`'s own (that crate's
`unsafe`-freedom under its pinned feature set rests on this workspace's
own read of which `#[cfg(...)]`-gated files happen not to be included,
verified by grepping the source and by an empirical build — real
evidence, but not compiler-enforced the way a literal `forbid` attribute
is) — closer to `png`'s own unconditional `#![forbid(unsafe_code)]`,
except still feature-gated rather than truly unconditional in the
crate's own manifest. A future edit enabling `simd` for this workspace
would need to re-open this exact finding, not assume it still holds.

**Every `unsafe` occurrence in the crate, read directly (not assumed from
the "No unsafe by default" README claim), corrected after an independent
review caught a miscount in an earlier draft of this document**: 6 raw
`unsafe` tokens exist in the whole vendored source tree (not 4, this
doc's own original count) — `src/avx2/fdct.rs:63,477,487` (3
occurrences: a load/store pair plus one further intrinsic call) and
`src/avx2/ycbcr.rs:50,144,221` (3 occurrences: a `transmute`, one
intrinsic block, and one further `unsafe` block that lives inside a
`#[cfg(test)]`/`#[test]`-gated function, `avx_matches_scalar_rgb` —
confirmed directly by reading the surrounding lines, not assumed from
the count alone). Both files live under `src/avx2.rs`'s own module
declaration, itself gated `#[cfg(all(feature = "simd", any(target_arch
= "x86", target_arch = "x86_64")))]`. With `simd` disabled, `mod avx2;`
does not exist in the compiled crate at all (not merely dead code
inside an existing module — the module declaration itself is
conditionally compiled out), so none of these 6 occurrences are even
parsed into this build, let alone reachable — the miscorrected number
changes nothing about that conclusion, since all 6 sit behind the same
compiled-out gate.

**Empirically verified, not just reasoned about from `cfg` attributes**:
a disposable scratch crate pinning `jpeg-encoder = { version = "=0.7.1",
default-features = false, features = ["std"] }` (plus, for the round-trip
check below, this workspace's own already-approved `zune-jpeg =
{ version = "=0.5.15", default-features = false, features = ["std"] }`)
was built and run. `cargo build`/`cargo run --release` both succeeded
cleanly; the encoder produced a real JPEG (1,045 bytes for a 64x48
synthetic gradient test image) whose first 20 bytes matched the exact
expected fixed APP0/JFIF header (`FF D8 FF E0 00 10 4A 46 49 46 00 01 02
00 00 01 00 01 00 00`); the same bytes round-tripped through
`zune_jpeg::JpegDecoder` (this workspace's own already-pinned decoder,
not the encoder's own crate) to the correct 64x48 dimensions with a
0.604 average per-channel absolute pixel difference from the original
(small, consistent with real, working lossy compression at quality 90,
not a corrupt or garbage encode); a byte-scan of the full output
confirmed exactly one APP0 marker and zero COM/other-APPn markers; and
encoding the identical input twice produced byte-identical output. See
`media-intake-003-jpeg-raster-encode.md` for the full determinism/
metadata-freedom account this evidence supports.

**Fuzzing**: `jpeg-encoder` ships its own real upstream `fuzz/` directory
(confirmed directly against the live `vstroebel/jpeg-encoder` GitHub
repository listing, not assumed) — a real, independent starting position,
same "not unfuzzed-by-anyone, only not independently re-fuzzed by this
workspace yet" posture `dep-intake-008-zune-jpeg.md` §4 already recorded
for `zune-jpeg`. This workspace still cannot run its own fuzz targets
(the same standing project-wide libFuzzer-sanction blocker every prior
intake in this file has recorded).

**No known RustSec advisories**: `rustsec/advisory-db`'s own `crates/`
directory listing has no `jpeg-encoder` entry (a direct HTTP request to
`github.com/RustSec/advisory-db/tree/main/crates/jpeg-encoder` returns
404 — checked directly, not assumed from a stale local mirror, same
methodology `dep-intake-008` used for `zune-jpeg`).

## 5. Determinism impact (B.2 guardrails)

- **Zero `HashMap`/`HashSet` usage anywhere in the crate's own source**
  (grepped directly) — no iteration-order-dependent output.
- **Zero `SystemTime`/`std::env`/`rand::` usage anywhere in the source**
  — no ambient time, environment, or randomness reaching encode output.
- **Zero floating-point arithmetic anywhere in the encode path this
  workspace's own pinned settings actually exercise** — grepped `src/
  fdct.rs` (the forward DCT), `src/quantization.rs` (the standard Annex K
  quantization tables + quality-scaling arithmetic), `src/huffman.rs`
  (the fixed Annex K Huffman code tables), and `src/marker.rs`: zero
  `f32`/`f64`/decimal-point literals found in any of them. This is a
  **stronger** starting position than `zune-jpeg`'s own *decode*-side
  scalar IDCT, which `dep-intake-008` §5 recorded as carrying two `f32`
  operations on a single hardcoded literal (judged fine, but a real,
  present float use `jpeg-encoder`'s own encode path simply does not
  have at all).
- **Fixed, deterministic quantization/Huffman tables**: `QuantizationTable
  Type::Default` resolves to the crate's own `DEFAULT_LUMA_TABLES`/
  `DEFAULT_CHROMA_TABLES` static arrays (Annex K of ITU-T T.81, "based on
  tables from mozjpeg jcparam.c" per the source's own comment) scaled by
  the caller's `quality` value via fixed integer arithmetic; the standard
  Huffman code tables (`default_luma_dc/ac`, `default_chroma_dc/ac`) are
  likewise static arrays, used unmodified whenever
  `optimize_huffman_table` is `false` (this workspace's own pinned
  setting, `media-intake-003`'s own §"Design" section) — no
  image-content-dependent table construction happens at all under these
  settings.
- **Fixed APP0/JFIF header, no ambient data**: `write_header`'s own
  16-byte APP0 segment (`"JFIF\0"`, version `0x01 0x02`, a density unit
  + X/Y density pair, a zero-sized thumbnail) is a pure function of the
  `PixelDensity` the caller configured — this workspace's own pinned call
  never invokes `set_density`, leaving the crate's own fixed
  `PixelDensity::default()` (`{density: (1, 1), unit:
  PixelAspectRatio}`) — no timestamp, no host information, nothing
  ambient reaches this header at all.
- This crate's own encoded bytes are the final render-path output (no
  further processing downstream), unlike `zune-jpeg`'s own decoded pixels
  which still feed this workspace's premultiplication path — nothing
  downstream of this call site to separately audit.

## 6. Feature flags

`default-features = false`, `features = ["std"]` — the crate's own
default feature set already resolves to exactly this (`default =
["std"]`); pinned explicitly anyway for the same defensive,
future-version-safe reason `dep-intake-008-zune-jpeg.md`'s identical-
shaped pin already established, not because the plain default would
currently differ. `simd` (SIMD-accelerated forward-DCT/YCbCr conversion,
x86/x86_64 only) and `benchmark` (exposes otherwise-private benchmarking
symbols) both stay disabled — `simd` for the exact unsafe-surface reason
§4 details; `benchmark` because this workspace has no use for its own
additional exported symbols and disabling it is strictly narrower.

## 7. Pins

Recorded in `specs/dependencies-v0.1.toml`'s own new `[[dependency]]`
entry (exact version + checksum obtained directly from a real `cargo
build`'s own generated `Cargo.lock`, not copied from crates.io's display
page):

- `jpeg-encoder` `0.7.1`,
  checksum `a0370574b86f7eca156b9f298392b5e69a23f8c86f3f865add60bbc2e79467a6`

**Zero transitive dependencies** — the vendored crate's own normalized
`Cargo.toml` lists an entirely empty `[dependencies]` table (only a
`[dev-dependencies.jpeg-decoder]` entry, never compiled into anything
this workspace ships); a real `cargo build`'s own resolved `Cargo.lock`
in the disposable scratch crate confirmed exactly two packages total
(this crate and the scratch binary depending on it) — the smallest
possible dependency footprint this intake process has seen so far,
narrower even than `zune-jpeg`'s own single transitive dependency
(`zune-core`).

## Not adopted this round, explicitly deferred

- Re-enabling `simd`/`benchmark` — would reintroduce real `unsafe` code
  for a performance gain this engine (a correctness/determinism-focused
  layout and verification engine, not a high-throughput image pipeline)
  has no stated requirement for; a future performance ticket could reopen
  this specific tradeoff with its own justification.
- Progressive JPEG, custom quantization tables, optimized Huffman tables,
  chroma subsampling, restart intervals, APP-segment/ICC-profile/EXIF
  embedding — all real capabilities this crate exposes and this intake
  deliberately does not use; see `media-intake-003-jpeg-raster-encode.md`
  for the fixed-settings rationale.
- Running this workspace's own fuzz targets against `jpeg-encoder` —
  still blocked on the standing project-wide libFuzzer-sanction gap.

## Consequences retired / still open

- This workspace now has a real, narrowly-scoped, compiler-enforced-
  unsafe-free-under-its-pinned-feature-set JPEG **encoder** available to
  `xenon-raster`, the direct output-side counterpart to `zune-jpeg`'s own
  decode-side capability. See `media-intake-003-jpeg-raster-encode.md`
  for the actual encode-settings decision and its own honest scoring.
- **A top-level `NOTICE` file now exists** (previously absent from this
  repository), carrying the IJG licence's required attribution text —
  closes this intake's own §2 finding rather than leaving it open.
- Still open, unchanged by this round: this workspace's own fuzz-tooling
  sanction, GIF/BMP/TIFF/WebP decode (unrelated — output-format work does
  not touch the decode-side placeholder posture at all), and the wider
  `image` crate's own standing rejection (unaffected — this intake
  reinforces the "narrow, single-format crates" pattern rather than
  reopening that question).
