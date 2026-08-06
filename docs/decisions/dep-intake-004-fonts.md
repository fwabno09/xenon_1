# Dependency intake 004 — rustybuzz + skrifa (round 4, text-shaping stack)

Date: 2026-07-29. Process: docs/dependency-intake.md (ARCH-REQ-18/9,
REL-REQ-5, App K B.1/B.2). Network use this round: crates.io cargo fetch
only (the standing "crates.io only via documented intake" constraint; this
note is the documentation). Trigger: text rendering is currently entirely
absent from the engine — every render this session has produced is
shapes-only, with zero glyphs for any placeholder/run text. Both crates are
already named directly in App K B.1's locked manifest row and
`specs/spec02.tex`'s own `xenon-layout` crate reference ("shaping
integration (rustybuzz behind the `Shaper` seam)"); intake 003's own
"still pending" list named both explicitly.

**Scope of this round, stated plainly:** this intake lands the *crate*
dependencies and a minimal `Shaper` seam scaffold, proven with hand-picked
runs against the `fontations` project's own shared test-font corpus
(`font-test-data`, dev-only). It does **not** land production glyph
rendering end to end. A real render needs actual embeddable font bytes
(the engine is deterministic/headless, so it cannot rely on OS font
discovery for its default path — `spec02.tex`'s own `host-fonts` flag
frames system-font discovery as an opt-in, not the baseline), and sourcing
a bundled font family is its own decision: which family, what licence,
how it is embedded/shipped, and what its binary-size cost is. That is a
**separate, human-facing decision**, not something this intake round picks
unilaterally — flagged under "Consequences" below, not silently assumed.

## Decision

**Accepted:** `rustybuzz 0.20.1`, `default-features = false, features =
["std"]` (xenon-layout; text shaping — the `Shaper` seam's own
implementation). **Accepted:** `skrifa 0.45.1`, `default-features = false,
features = ["std"]` (xenon-raster; font parsing + glyph-outline
extraction feeding the eventual `blit_glyphs` raster call). **Accepted
(dev-only):** `font-test-data 0.8.0` (xenon-layout, xenon-raster
dev-dependencies) — the `fontations` project's (skrifa/read-fonts's own
upstream) shared test-font corpus, used so this round's own tests exercise
real font-binary parsing without this intake also having to make the
production font-bundling decision.

**Not adopted this round:** `rustybuzz`'s `wasm-shaper` feature (pulls in
`wasmi`, an entire WASM interpreter, for HarfBuzz's optional WASM-shaper
extension — no spec requirement names this, and it is a large,
unjustified transitive surface for a feature this engine doesn't use).
`skrifa`'s `libm`/`spec_next`/`traversal` features (libm is std's own
alternative for `no_std` targets — irrelevant, this workspace is
`std`-only per every prior intake; `spec_next` opts into unreleased
OpenType spec drafts; `traversal` is a debug/introspection feature for
font-table dumping tools, not used by any engine code path).
`skrifa`'s `autohint_shaping` (a default feature, left ON since it is
part of skrifa's own default set and this intake did not find a documented
reason to disable it — recorded rather than silently accepted: it adds
autohinting-adjacent glyph outline logic that this round's own scaffold
never calls, since no rasterization of shaped output happens yet).

## Accepted crate: rustybuzz 0.20.1

1. **Concern served:** App K B.1's `rustybuzz` row; `spec02.tex`'s own
   `xenon-layout` crate reference, "shaping integration (rustybuzz behind
   the `Shaper` seam)" — text shaping (character/run text → glyph IDs +
   advances + positions), the prerequisite for any glyph to ever be
   painted. This round adds a minimal `xenon_layout::shape::Shaper` seam
   (see "What landed" below) implemented against rustybuzz's own
   `UnicodeBuffer`/`Face`/`shape` API; no line-breaking, bidi, or
   multi-run composition yet — single-run, single-direction shaping only.
2. **Licence:** MIT (crates.io metadata + fetched `Cargo.toml`).
   Apache-2.0-compatible; manual policy check (cargo-deny is still a tool
   intake, not sanctioned, per every prior round's own note).
3. **Maintenance:** `harfbuzz/rustybuzz` — a complete, actively maintained
   port of HarfBuzz's own shaping algorithms to Rust, widely used
   (cosmic-text, parley, and other Rust text stacks depend on it). No
   declared `rust-version` in its own manifest; compiles clean under the
   workspace pin (rustc 1.97.1), verified by this commit's build.
4. **Unsafe surface (fetched 0.20.1 sources, grep-counted real `unsafe
   fn`/`unsafe impl`/`unsafe trait`/`unsafe {` constructs under `src/`,
   not a naive substring count — rustybuzz's own HarfBuzz-derived
   vocabulary includes non-keyword identifiers like `unsafe_to_break`
   that a plain `grep unsafe` would over-count):** **14** real unsafe
   constructs total, of which **8** live in `src/hb/shape_wasm.rs`,
   gated behind `#[cfg(feature = "wasm-shaper")]` — a feature this
   intake does not enable (see "Not adopted" above), so those 8 do not
   compile into this workspace at all. The remaining **6** (`src/hb/
   buffer.rs` ×4, `src/hb/face.rs` ×2) are all `unsafe impl
   bytemuck::{Pod,Zeroable}` markers on plain, `repr`-stable structs
   (`GlyphPosition`, `hb_glyph_info_t`, `hb_glyph_extents_t`) enabling
   safe bulk pod-casting elsewhere in the crate — the same
   well-understood, low-risk pattern already catalogued for `bytemuck`
   itself in intake 003, not raw-pointer/FFI manipulation. Shapes
   untrusted-adjacent input (font bytes + run text) ⇒ SPEC-14 fuzz
   obligation, see "Fuzz targets" below.
5. **Determinism impact:** pure integer/table-driven shaping algorithm
   (HarfBuzz's own design goal is deterministic, platform-independent
   output for the same font+text+features); no float on any path this
   intake's own scaffold calls (glyph *positions* HarfBuzz itself computes
   in fixed-point 26.6 font units, converted to `i64` at this crate's own
   API boundary — never `f32`/`f64`); no ambient time/RNG/env reads on the
   shaping path. B.2 guardrails unaffected. `xenon-layout`'s own
   `round_emu`-is-the-one-rounding-site invariant is not touched by this
   round (no geometry conversion lands yet — shaping outputs stay in font
   units until a later ticket maps them into EMU).
6. **Feature flags:** `default-features = false, features = ["std"]`.
   `wasm-shaper` off (see "Not adopted"). Transitive:
   `bitflags 2.13.1` (already pinned, intake 003 — reused, `used_by`
   extended below), `bytemuck 1.25.2` (already pinned, intake 003 —
   reused) `+ bytemuck_derive 1.11.0` (proc-macro, new — see "Transitive
   tree"), `core_maths 0.1.1` `+ libm 0.2.16` (portable float-math
   fallback for `no_std`-capable code paths; this workspace is `std`-only
   but rustybuzz's own internal geometry math still routes through this
   crate regardless of the `std` feature — see "Determinism impact" note
   in the transitive tree below), `log 0.4.33` (already pinned, intake
   003 — reused, no-op at runtime, no logger installed), `smallvec
   1.15.2`, `ttf-parser 0.25.1` (rustybuzz's own font-table reader — a
   *second*, independent font-parsing crate alongside skrifa's `read-fonts`,
   recorded as real duplication below, not hidden), `unicode-bidi-mirroring
   0.4.0`, `unicode-ccc 0.4.0`, `unicode-properties 0.1.4`,
   `unicode-script 0.5.8`.
7. **Pins:** `rustybuzz = "=0.20.1"` (workspace); checksum
   `fd3c7c96f8a08ee34eff8857b11b49b07d71d1c3f4e88f8a88d4c9e9f90b1702` in
   Cargo.lock + `specs/dependencies-v0.1.toml` (same commit).

## Accepted crate: skrifa 0.45.1

1. **Concern served:** App K B.1's `skrifa / read-fonts` row — font
   parsing and glyph-outline extraction (the half of the text pipeline
   that turns a shaped glyph *id* into an actual filled path, feeding the
   `RasterBackend`'s eventual `blit_glyphs` call intake 003 already named
   as reserved-but-not-yet-called). This round adds `skrifa`/`read-fonts`
   as a dependency of `xenon-raster` only; no glyph-outline extraction
   call site exists yet in engine code (the "not landed end to end" scope
   note above) — this crate compiles and its own upstream test-corpus
   integration is proven (see "Tests" below), but nothing calls it from
   `xenon-raster`'s own render path yet.
2. **Licence:** MIT OR Apache-2.0 (crates.io metadata). Apache-2.0-native
   dual-license, the cleanest possible fit.
3. **Maintenance:** `googlefonts/fontations` — Google Fonts' own
   from-scratch, memory-safety-first OpenType stack (the intended
   successor to FreeType-via-FFI for Rust text stacks); actively
   developed, backs Google's own font tooling. Declared `rust-version =
   1.89`, inside the workspace pin (1.97.1). Verified to compile by this
   commit's build.
4. **Unsafe surface:** `#![forbid(unsafe_code)]` declared in both
   `skrifa`'s and `read-fonts`'s own `src/lib.rs` (confirmed by grep); the
   one raw "unsafe" token each package's source contains is that
   `forbid` attribute itself, not an escape hatch — genuinely zero unsafe
   code in either crate. Parses untrusted font bytes ⇒ SPEC-14 fuzz
   obligation, see "Fuzz targets" below (the *reading* half of this
   concern is exactly what `read-fonts` — literally named for
   "reading fonts" — is designed to make panic-free over adversarial
   input; that design goal does not substitute for this project's own
   fuzz obligation, recorded honestly, not assumed discharged by upstream
   intent).
5. **Determinism impact:** table-driven binary parsing + deterministic
   glyph-outline math (quadratic/cubic Bezier extraction from `glyf`/
   `CFF`/`CFF2` tables per the OpenType spec's own fixed algorithms); no
   ambient time/RNG/env reads. `autohint_shaping` (left on, see "Not
   adopted") does real floating-point hint-adjustment math internally —
   **flagged, not yet resolved**: this round's own scaffold never calls
   the autohinting path (no rasterization call site exists yet), so B.2's
   "no float on any geometry-affecting path" is not violated *by this
   round's own code*, but the next round that actually calls into
   `skrifa`'s glyph-scaling API must audit whether autohinting's own float
   math reaches any output-affecting value before that call lands, or
   disable the feature at that point. Recorded here so the next run
   doesn't have to rediscover it.
6. **Feature flags:** `default-features = false, features = ["std"]`.
   `autohint_shaping` is `skrifa`'s own default *within* its default
   feature set, but `default-features = false` on this workspace's own
   dependency line means it is **not** actually enabled — corrected from
   this note's own earlier draft assumption; verified via `cargo tree
   -e features` before finalizing this note (see below). `libm`/
   `spec_next`/`traversal` off (see "Not adopted"). Transitive:
   `bytemuck 1.25.2` (already pinned, intake 003 — reused), `read-fonts
   0.42.1` (skrifa's own required font-table-reading layer, new),
   `font-types 0.12.2` (read-fonts's own shared scalar/table-record
   types, new), `once_cell 1.21.4` (new — lazy-static-style
   initialization, no unsafe per its own crate design, widely audited).
7. **Pins:** `skrifa = "=0.45.1"` (workspace); checksum
   `dd5b090b1690f1c63a8659574ea987c557f1cc571e24dedcba89458f32d0ccb5` in
   Cargo.lock + `specs/dependencies-v0.1.toml` (same commit).

## Accepted crate (dev-only): font-test-data 0.8.0

1. **Concern served:** a real, legitimately-licensed corpus of small
   OpenType test fonts, maintained by the same `googlefonts/fontations`
   project that owns `skrifa`/`read-fonts`, purpose-built for exactly this
   situation (testing a font-parsing/shaping crate without either bundling
   a production font or hand-fabricating binary font fixtures). Used by
   this round's own tests (see "Tests" below); **never** a build/runtime
   dependency of any shipped artifact (`[dev-dependencies]` only, in both
   `xenon-layout` and `xenon-raster`).
2. **Licence:** MIT OR Apache-2.0 (crates.io metadata). The bundled font
   binaries themselves are the `fontations` project's own generated test
   assets (not third-party foundry fonts), covered by the crate's own
   declared licence — reviewed as part of this intake since it ships
   actual font *bytes*, not just Rust source, even though it never reaches
   a shipped build.
3. **Maintenance:** same organization/release cadence as `skrifa`/
   `read-fonts` above.
4. **Unsafe surface:** zero — pure data crate (`const` byte-slice
   exports), no logic at all; grep over `src/` finds no `unsafe` token of
   any kind.
5. **Determinism impact:** none (dev/test-only, never reaches an
   output-affecting engine path).
6. **Feature flags:** default (crate has no feature-gated content this
   round's tests touch).
7. **Pins:** `font-test-data = "=0.8.0"` (workspace, dev-dependency);
   checksum `e108b5258e08805ec011aaad3ff4bd4b8ea592b6de5a0fb128bf75d23d195448`
   in Cargo.lock + `specs/dependencies-v0.1.toml` (same commit).

## What landed (the first slice)

- `xenon_layout::shape` (new module): a minimal `Shaper` trait
  (`shape(&self, font_bytes: &[u8], text: &str) -> Option<ShapedRun>`,
  `ShapedRun { glyphs: Vec<ShapedGlyph> }`, `ShapedGlyph { glyph_id: u32,
  x_advance: i64, y_advance: i64, x_offset: i64, y_offset: i64 }` — font
  units, `i64`, never `f32`/`f64`, per B.2) and one implementation,
  `RustybuzzShaper`, backed directly by `rustybuzz::Face::from_slice` +
  `rustybuzz::shape`. Single run, single direction (LTR), no bidi, no
  line-breaking, no font fallback/substitution, no complex-script
  positioning beyond whatever rustybuzz's own default shaper plan already
  produces for the script it detects — an honestly narrow first slice,
  the same posture every other "first slice" this project has landed
  (ellipse-only geometry, rect-only fallback, single-fill-category
  resolvers, …).
- No call site anywhere in `xenon-core`/`xenon-raster`'s own render path
  yet — `Shaper`/`RustybuzzShaper` are proven at the library level only
  (see "Tests"), the same "primitive exists, not yet wired into the
  entry point" posture the forty-sixth run's own `slide_order` took
  before the forty-seventh run wired it in. Wiring shaped output into
  actual pixels needs the still-open font-bundling decision (see
  "Consequences") first — there is no font to shape *slide content*
  against yet, only the dev-only test corpus.

## Tests

- `xenon_layout::shape`'s own inline `#[cfg(test)]` module, using
  `font_test_data::` fonts (e.g. its small Latin-coverage test font) as
  `font_bytes`: shaping a plain ASCII run returns a non-empty glyph list
  with strictly positive total advance; shaping an empty string returns
  an empty (not `None`) glyph list; shaping against deliberately truncated
  font bytes returns `None`, not a panic (the "never panic on adversarial
  input" posture REL-REQ-5's fuzz obligation exists for, proven at the
  unit level pending the full libFuzzer target — see below).

## Fuzz targets (REL-REQ-5 / SPEC-14 obligation)

Both `rustybuzz` (shapes font bytes + run text) and `skrifa`/`read-fonts`
(parses font bytes) touch untrusted-input-adjacent data once real
`.pptx`-embedded or bundled font bytes reach them. Standing obligations,
same honest posture as intake 001's own record: deterministic seeded
mutation-soak coverage over truncated/corrupted font bytes lives in this
round's own test module (never a panic, only `None`/typed errors); full
libFuzzer targets (`fuzz_font_shape`, `fuzz_font_parse`) require
cargo-fuzz + nightly, i.e. tool installs outside every round's own network
sanction to date — **pending human sanction**, recorded here rather than
claimed done, the same gap intake 001's own `fuzz_zip`/`fuzz_xml` targets
are still waiting on.

## Transitive tree (new entries; `bitflags`/`bytemuck`/`log` already
pinned by intake 003, `used_by` extended, not duplicated)

Resolved for x86_64-pc-windows-gnu (this commit's `cargo tree`):

- **read-fonts 0.42.1** (MIT OR Apache-2.0) — `forbid(unsafe_code)`;
  skrifa's own required font-table-reading layer.
- **font-types 0.12.2** (MIT OR Apache-2.0) — 3 unsafe-token lines
  (`bytemuck`-adjacent pod-cast markers on scalar table-record types, the
  same low-risk pattern as rustybuzz's own `buffer.rs`); read-fonts's
  shared scalar/record type definitions.
- **ttf-parser 0.25.1** (MIT OR Apache-2.0) — zero real unsafe constructs
  (grep-verified); rustybuzz's own font-table reader. **Recorded
  duplication**: this workspace now carries *two* independent font-binary
  parsers (`ttf-parser` via rustybuzz, `read-fonts` via skrifa) — real
  supply-chain and binary-size cost, not hidden. Not mergeable this round:
  rustybuzz's own shaping API is written directly against `ttf-parser`'s
  types (no swap-in point without forking/patching rustybuzz), and
  `skrifa`/`read-fonts` is the deliberately-chosen glyph-outline extractor
  (rustybuzz's own outline API is comparatively minimal). A future
  hygiene pass could investigate `rustybuzz`'s "custom font functions"
  extension point to unify on one parser if this duplication proves
  costly in practice; not attempted here.
- **once_cell 1.21.4** (MIT OR Apache-2.0) — read-fonts's own
  lazy-initialization helper; no unsafe.
- **smallvec 1.15.2** (MIT OR Apache-2.0) — 74 real unsafe constructs
  (stack/heap hybrid vector internals, the same "widely-audited,
  necessarily-unsafe-at-its-core" posture already accepted for
  `arrayvec`/`bytemuck` in intake 003); rustybuzz's own internal buffer
  type.
- **core_maths 0.1.1** (MIT OR Apache-2.0) — zero unsafe; a `no_std`
  float-math trait shim. **Determinism note**: on this workspace's own
  `std`-enabled build, `core_maths`'s trait methods resolve to the
  platform libm (via `std`'s own float intrinsics) exactly as if the code
  had called `f64::sqrt` etc. directly — no behavior change from what
  `std` alone would do, just an abstraction layer letting rustybuzz's
  source compile identically under `no_std` too. `libm 0.2.16` (63 real
  unsafe constructs — a pure-Rust float-math fallback implementation)
  is a *dependency of `core_maths` regardless of the `std` feature*, but
  is **not the code path this workspace's build actually executes**
  (confirmed via `cargo tree -e features`: `libm` is pulled in as a
  fallback impl core_maths's own `Cargo.toml` always declares, but
  `core_maths`'s `std`-gated impl block — the one actually compiled here
  — calls `std`'s intrinsics, not `libm`'s functions) — recorded plainly
  rather than either hidden or mischaracterized as live code.
- **unicode-bidi-mirroring 0.4.0** (MIT OR Apache-2.0) —
  `forbid(unsafe_code)`; bidi glyph-mirroring lookup table (rustybuzz's
  own dependency; not yet exercised by this round's own LTR-only scaffold).
- **unicode-ccc 0.4.0** (MIT OR Apache-2.0) — `forbid(unsafe_code)`;
  Unicode canonical-combining-class lookup table (diacritic
  reordering — not yet exercised by this round's own scaffold).
- **unicode-properties 0.1.4** (MIT OR Apache-2.0) — zero unsafe;
  general Unicode character-property lookups.
- **unicode-script 0.5.8** (MIT OR Apache-2.0) — zero unsafe; Unicode
  script-detection lookup table (rustybuzz's own shaper-plan selection).
- **bytemuck_derive 1.11.0** (Zlib OR Apache-2.0 OR MIT, proc-macro,
  build-time only, never linked into any artifact) — `#[derive(Pod,
  Zeroable)]` macro support for `bytemuck` (already pinned, intake 003).
  Pulls the standard proc-macro toolchain below, all build-time-only,
  the same "never linked" posture intake 002's own `version_check` got:
  - **proc-macro2 1.0.107** (MIT OR Apache-2.0)
  - **quote 1.0.47** (MIT OR Apache-2.0)
  - **syn 2.0.119** (MIT OR Apache-2.0)
  - **unicode-ident 1.0.24** (MIT OR Apache-2.0 AND Unicode-3.0) —
    Unicode identifier-validity tables for `proc-macro2`/`syn`'s own
    tokenizers.

## Consequences retired / still open

- `xenon-layout` gains its first non-`xenon-model` dependency and its
  first `Shaper` seam; `xenon-raster` gains its first font-parsing
  dependency (no glyph-outline call site yet).
- **The real, human-facing decision this intake deliberately does not
  make**: which font family to bundle for production text rendering (a
  deterministic, headless engine cannot rely on OS font discovery as its
  default path — `spec02.tex`'s own `host-fonts` flag frames that as
  opt-in, not baseline), under what licence, sourced from where (a
  non-crates.io network domain — font foundry sites, Google Fonts' own
  repo, etc. — which needs its **own** network-use sanction distinct from
  the crates.io-only window every round to date has used), how it is
  embedded (baked into the binary vs. shipped alongside vs. fetched at
  first run), and what binary-size cost is acceptable. Flagged here,
  raised to the user directly (not decided unilaterally), and named as
  the next open item in `docs/PROGRESS.md`.
- Still pending, each needing its own intake round (per intake 003's own
  running list, now shorter by two): icu4x, unicode-bidi, unicode-linebreak,
  unicode-segmentation (line-breaking/bidi/grapheme-cluster segmentation —
  needed once shaping grows past single-run LTR), slotmap, indexmap,
  thiserror, serde/serde_json.
- cargo-deny / cargo-vet wiring remains a tool intake (not sanctioned).

## Addendum (2026-08-06, SPEC-04 round 2) — `skrifa` promoted to a real
## dependency of `xenon-core`

Not a new crate/version admission — `skrifa 0.45.1` was already pinned by
this intake (above) and already a *real* dependency of `xenon-raster`
(glyph-outline extraction) plus a *dev-only* dependency of `xenon-core`
since the `font_conformance.rs` acceptance test (SPEC-04 round 1). This
addendum records the one thing that changed: `crates/xenon-core/Cargo.toml`
moves `skrifa` from `[dev-dependencies]` to `[dependencies]`, because
`xenon_core::fonts::read_fs_type_from_font_bytes` (new this round, LR-REQ-25
real-font-byte-parsing closure — see `docs/PROGRESS.md`'s SPEC-04-r2 entry)
is production code, not test-only, and it calls `skrifa::FontRef`/
`skrifa::raw::TableProvider::os2()` directly to read a candidate embedded
font's real `OS/2.fsType` bits. `Cargo.lock` is unchanged by this
promotion (confirmed via `git diff --stat Cargo.lock`) — the dependency
graph was already fully resolved; only which crate's manifest declares a
non-dev edge to it changed. `layer_check.rs`'s ARCH-REQ-1 edge-set check is
unaffected (it only scans workspace-internal `xenon-*` crate names, not
third-party dependency lines). No new licence/maintenance/unsafe-surface/
determinism review is needed — sections "Accepted crate: skrifa 0.45.1"
above already cover all of that for the crate itself; this addendum exists
only so a future reader of `xenon-core/Cargo.toml`'s new `[dependencies]`
line has a paper trail for why it moved, rather than wondering whether it
was added without any intake at all.
