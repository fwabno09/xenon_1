# Media intake 002 — JPEG raster-image decode (v0.1 -> promoted for PNG + JPEG)

Date: 2026-08-03. Process: the media-asset analogue of
`docs/dependency-intake.md`, same as `media-intake-001-png-raster-decode.md`
— governing spec **`specs/spec17.tex`** (SPEC-17), **MEDIA-REQ-1**'s
asset-class policy table, **MEDIA-REQ-4**'s five-point sandboxing-
precondition checklist. Companion document:
`docs/decisions/dep-intake-008-zune-jpeg.md` scores the crate itself
(licence/maintenance/unsafe/determinism/pins) — this doc scores whether
it is sound to actually *use* that crate to decode untrusted, embedded
JPEG bytes reachable from an arbitrary, adversarial `.pptx` file.

**Trigger:** the user's own direct request, item 2 of a 10-item survey
("JPEG image decode... needs a new crates.io dependency, its own
dep-intake round"), picked and confirmed in the user's own live chat
("start working on 2 aswell make sure it is very detailed check and show
at the end to make sure it was done correctly") — the same
directly-verifiable authorization posture `media-intake-001`'s own
trigger section established and this loop's own standing norm requires.

## Decision

**Accepted:** promote raster images' JPEG row from MEDIA-REQ-1's "not
decoded" to "decoded", the exact "first candidate promotion" MEDIA-REQ-1's
own text names PNG and JPEG as the pair for. GIF/BMP/TIFF/WebP remain
"not decoded, bounded placeholder", unchanged.

**MEDIA-REQ-4's five-point checklist, honestly scored (mirroring
`media-intake-001`'s own table shape so the two rounds are directly
comparable):**

| # | Requirement | This round |
|---|---|---|
| (a) | Pure-Rust, `forbid(unsafe)` transitively (else out-of-process) | **Satisfied, but by feature-flag selection rather than the crate's own unconditional attribute** — a real, honestly-flagged difference from `png`'s own unconditional `#![forbid(unsafe_code)]`. See `dep-intake-008-zune-jpeg.md` §4 for the full account: `zune-jpeg`'s 96 `unsafe` occurrences are every one of them gated behind opt-in `x86`/`neon` Cargo features this workspace does not enable (`default-features = false, features = ["std"]`); `zune-core` (its one transitive dependency) has zero real `unsafe` usage at all. Empirically verified end-to-end (not just reasoned from `cfg` attributes): a disposable scratch build with this exact feature set correctly decoded a real embedded JPEG extracted from `Test_Examples/pptx/lo_sd_accent-color.pptx`. **A narrower property than `png`'s own**: this holds only as long as this workspace's own pinned feature set stays as specified — a future edit enabling `x86`/`neon` for a performance reason would need to re-open this checklist row, not silently assume it still passes. |
| (b) | SPEC-14 fuzz-target review with sanitizer coverage | **Not run by this workspace** (same standing project-wide libFuzzer-sanction blocker `media-intake-001` already recorded, unchanged by this round) — **but a real, meaningfully stronger starting position than PNG's own intake had**: `zune-jpeg` ships its own real upstream fuzz targets (`decode_buffer.rs`, `decode_incremental.rs`, `fuzz_idct.rs`, confirmed directly against the live `etemesi254/zune-image` repository, not assumed from a README claim), so this is not an unfuzzed-by-anyone decoder, only one this workspace has not independently re-fuzzed itself yet. Deterministic seeded-mutation soak testing (this crate's own established interim discharge for the standing gap, e.g. `xenon-model`'s own `mutation_soak_never_panics_and_ok_results_still_splice`-style tests) is added this round for `decode_jpeg` specifically — see the implementation's own test list. |
| (c) | Licensing review (D3/D14) | **Satisfied** — see `dep-intake-008-zune-jpeg.md` §2 (`MIT OR Apache-2.0 OR Zlib` for both crates this round adds). |
| (d) | Determinism review (decode output bit-stable, decoder version pinned) | **Satisfied** — see `dep-intake-008-zune-jpeg.md` §5: zero `HashMap`/time/env/RNG usage found in the crate's own source; SIMD disabled means decode takes exactly one code path regardless of host CPU features (a *stronger* story than leaving SIMD enabled, which would still need to trust the crate's own scalar/vector output-parity tests holding on every future version); exact version + checksum pinned in `specs/dependencies-v0.1.toml`. A dedicated "decode twice, same bytes" determinism test is added this round (mirroring `media-intake-001`'s own recorded gap — that round noted PNG had no such dedicated test yet either; JPEG gets one from the start here). |
| (e) | Resource ceilings (pixel-count budget <= 100MP default, dimension ceilings, per-deck decoded-bytes budget) | **Satisfied for the single-image case, same posture and same numeric ceiling as PNG's own scoring, plus one JPEG-specific extra**: `decode_jpeg` calls `JpegDecoder::decode_headers()` (parses only the SOF marker, not the full entropy-coded scan data) to obtain `width`/`height`, rejects (returns `None`, never calls the expensive `decode()`) if `width as u64 * height as u64` exceeds the same [`MAX_DECODED_PIXELS`] = 100,000,000 `decode_png` already enforces (the module's one shared constant, not duplicated per-format) — same "check the header before allocating the expensive buffer" structure `decode_png` established. **JPEG-specific extra**: `DecoderOptions`'s own built-in `max_scans` ceiling (defaults to 100, a real, upstream-provided mitigation against a specific progressive-JPEG scan-count DoS vector PNG has no equivalent of, since PNG has no concept of progressive scan passes) is left at its sane library default rather than disabled, an additional layer PNG's own decode did not need. **Per-deck decoded-bytes budget (a cross-shape running total) is still not implemented**, unchanged from `media-intake-001`'s own identical gap — each image (PNG or JPEG) is still checked independently. |

**Sandboxing-posture section's remaining asks** (feature-flag canary,
determinism goldens participating in frame hashes, its own fuzz corpus)
remain the same process/release-management asks `media-intake-001`
already recorded as open — unchanged by this round.

## Design: `decode_jpeg`, sharing `decode_png`'s own module and contract

`xenon_raster::image::decode_jpeg(jpeg_bytes: &[u8]) -> Option<ImagePaint>`
— the direct JPEG sibling of the existing `decode_png`, same module
(`crates/xenon-raster/src/image.rs`), same [`MAX_DECODED_PIXELS`]
constant (shared, not duplicated), same `ImagePaint` output type, same
`None`-on-anything-not-cleanly-decodable contract (REL-REQ-5: never
panic, never fabricate). JPEG has **no alpha channel** at all (baseline
JFIF carries none); every decoded pixel is therefore fully opaque by
construction — `decode_jpeg` still routes through the module's existing
shared `premultiply` helper for a single "one premultiplication policy
for this whole module" reason, even though premultiplying an always-255
alpha is provably a no-op (the exact edge case
`decode_png_handles_rgb_with_no_alpha_channel_as_fully_opaque`'s own test
already documents for PNG's own no-alpha case).

**No format sniffing/dispatch added this round** — same posture
`media-intake-001`'s own "Not adopted" section already recorded for PNG:
`decode_png` and `decode_jpeg` are two independent, format-specific
functions; nothing in this crate yet tries PNG-then-JPEG (or inspects a
magic number) to pick which one to call on a given media part's bytes.
That dispatch is `xenon-raster`'s own paint-time call site's job (see
"Not yet wired" below) — this round adds the second decoder, not the
dispatch logic that will eventually choose between them.

## Not adopted this round, explicitly deferred

- GIF, BMP, TIFF, WebP decode — all still MEDIA-REQ-1's placeholder
  posture; each needs its own new crate and its own dep-intake round,
  unchanged from `media-intake-001`'s own list.
- `p:pic`'s own crop (`a:srcRect`)/`prstGeom`-clipped picture shapes —
  same unimplemented gap `media-intake-001` already recorded, format-
  agnostic, not reopened or narrowed by adding a second decoder.
- Content-type/extension-vs-bytes mismatch diagnostics — same gap,
  unchanged; `decode_jpeg` simply attempts JPEG decode on whatever bytes
  resolve and returns `None` on failure, no diagnostic emitted (this
  engine still has no diagnostic-plumbing path reaching the render entry
  point).
- **Format dispatch at the actual paint call site** — `xenon_raster::
  render`'s own image-painting call site (currently `crate::image::
  decode_png(raw_bytes)` unconditionally) is **not touched this round**.
  A separate, live concurrent instance has had `crates/xenon-raster/src/
  render.rs` (the exact file this dispatch lives in) mid-edit for
  unrelated paragraph-alignment work for this entire session — the same
  reason `font-intake-003`'s own selection engine landed unwired this
  same session. `decode_jpeg` is a complete, independently tested,
  ready-to-call function the moment that file is free; wiring it in
  (try PNG first, then JPEG, on decode failure — or sniff the SOI/IHDR
  magic bytes first — is the concrete design choice that follow-up still
  needs to make) is the immediate next step, not a distant one.
- `a:blip@r:link` (externally-linked media) — never fetched, unchanged,
  MEDIA-REQ-6's own already-settled posture.

## Consequences retired / still open

- JPEG joins PNG as a genuinely decodable raster-image format — the
  decode *capability* exists and is fully tested and verified end-to-end
  against a real embedded JPEG, closing MEDIA-REQ-1's own explicitly-
  named "first candidate promotion" pair in full.
- Still open: every deferred item above, the standing project-wide
  fuzz-tooling blocker, and — the one item genuinely new to this round —
  actually reaching a `p:pic` whose media is a JPEG through the real
  render pipeline, which needs the deferred paint-site wiring above.
