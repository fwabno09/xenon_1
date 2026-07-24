# Xenon implementation progress

> The loop's memory. Update at the END of every iteration; read at the START.
> Format: keep the three lists short and concrete (paths, test names, REQ ids).

## Status
- Phase: 0 (W1)
- Build: **GREEN** — `cargo build` finished clean in 0.53s on 2026-07-24
  (cargo/rustc 1.97.1, toolchain stable-x86_64-pc-windows-gnu).
- Tests: **GREEN** — `cargo test` 2026-07-24: 3 passed / 0 failed
  (`crates/xenon-core/tests/layer_check.rs`), all other crates 0 tests.
- fmt/clippy: **NOT RUN** — rustfmt/clippy components not installed for the
  active toolchain (verified: `cargo fmt --version` / `cargo clippy --version`
  both error). Configs exist but are unverified.

## Done
- v1.9 spec archive imported (source of truth; see CLAUDE.md honesty rules)
- Cargo workspace skeleton: 11 crates per SPEC-02 layering, no deps
- W1 item 1: `git init` + seed commit `b4b28f5` (76 files) + `.gitignore`
- `docs/decisions/keynote-request.md`: Keynote parked (needs human decision)
- **Toolchain installed** (human action, mid-iteration 2026-07-24): rustup with
  cargo/rustc 1.97.1; default host toolchain **stable-x86_64-pc-windows-gnu**
  because MSVC Build Tools are absent (the msvc toolchain is installed but
  cannot link). First real `cargo build`/`cargo test` recorded above.
- `corpus/00_smoke/`: 4 fixtures (`minimal`, `one-title`, `ascii-text`,
  `three-slides`) + per-fixture CO-REQ-8 manifests with B.72 intent records
  (commit `447f95e`). Sources under `tools/fixture-src/00_smoke/` (LF-pinned);
  deterministic builder `tools/build_smoke_fixtures.ps1`.
  Verified: XML well-formedness (DTD prohibited), same-machine double-build
  byte-identity, zip round-open byte-compare. NOT verified: ECMA-376 schema,
  PowerPoint acceptance, engine round-trip (B.31 `serialize --check` gate).
- `specs/assets.lock` skeleton (commit `203d82c`): presetShapeDefinitions,
  icu_segmenter Unicode data, unicode-* data, bundled-fonts slots — **all pins
  `pending`** (nothing fetched; fabricated hashes forbidden).
- ARCH-REQ-6 layer check (commit `5e965d2`):
  `crates/xenon-core/tests/layer_check.rs` encodes the ARCH-REQ-1 edge set
  (manifest-level scan; see file header for why not `cargo metadata` yet).
  GREEN: 3 tests passed. Lint baseline `rustfmt.toml` + `clippy.toml`
  (ARCH-REQ-18 disallowed-types, ARCH-REQ-11 SystemTime ban) — UNVERIFIED
  (components missing).
- Registry freshness probe (informal, PowerShell — Python absent): appB.tex
  enumeration vs `tools/registry.csv` vs `appendix/appB-registry-table.tex`:
  324 ids each, identical sets, identical order, no duplicates. This is an
  ID-level probe, NOT the authoritative F7a byte-diff (needs the Python tools).

## In flight
- (nothing)

## Next (W1 → W2, in order)
1. Toolchain pin ticket: add `rust-toolchain.toml` pinning 1.97.1 /
   x86_64-pc-windows-gnu (needs network or toolchain aliasing — rustup will
   try to fetch the exact-version toolchain name; do it together with
   installing the rustfmt + clippy components).
2. First real `cargo fmt --check` + `cargo clippy -- -D warnings` runs; then
   harden per SPEC-02/21 (deny unwrap_used/expect_used in engine crates,
   workspace `[lints]` tables, red fixtures under `ci/lint-fixtures/`).
3. CI skeleton (`.github/`): tier-1 pipeline green on empty crates (W1 exit
   artifact) incl. registry-diff + layer-check + corpus-manifest jobs.
4. Registry-diff gate for real (F7a): needs Python installed (or a reviewed
   port of `tools/gen_registry.py` into the harness).
5. Dependency intake (ARCH-REQ-18): `specs/dependencies-v0.1.toml` +
   `Cargo.lock` pins + audit notes (needs network; nothing added until then).
6. W2 start, red-then-green against `corpus/00_smoke`: `xenon-xml` hardened
   layer (DTD/entity rejection, ceilings, raw spans) and `xenon-opc` read path
   (EOCD scan per IO-A5; part inventory vs fixture manifests).
7. Vendor `presetShapeDefinitions.xml` + real hashes into `specs/assets.lock`
   (network + licence review; replaces `pending` entries honestly).

## Blockers / flags for humans
- **Toolchain pin note (replaces the resolved no-toolchain blocker):**
  installed 2026-07-24 = stable **1.97.1**, host toolchain
  **x86_64-pc-windows-gnu** (deliberate: MSVC Build Tools absent, so the msvc
  toolchain cannot link). Pin these exact values in the W1 toolchain file.
  rustfmt/clippy components still missing (network needed to add).
- **No Python on this machine** — Microsoft Store stub only. Blocks running
  `tools/gen_registry.py` / `gen_registry_table.py` (F7a byte-diff gate) and
  any Python-based fixture tooling. Informal ID-level probe found no drift.
- **No sanctioned network fetches yet** for asset vendoring or crates.io
  deps — every `specs/assets.lock` pin is `pending`; workspace still has zero
  dependencies.
- **Spec gaps found while encoding the layer check** (need spec-side fixes via
  registry discipline, not code-side improvisation):
  (a) ARCH-REQ-1's edge set predates the `xenon-xml` crate — no normative
      placement; `layer_check.rs` provisionally allows only `model -> xml`.
  (b) SPEC-02 v1.9 names drift internally: crate-by-crate reference says
      `xenon-render`/`xenon-diag`; the CI touch map and this repo use
      `xenon-raster`/`xenon-verify`.
  (c) SPEC-02 workspace listing says `fixtures/`; DEV-REQ-1 + CLAUDE.md say
      `corpus/` — repo follows `corpus/`.
- 00_smoke fixtures are **not yet PowerPoint- or engine-validated** (B.31
  gate); manifests carry per-fixture validation status honestly.
- Keynote (.key) request parked pending human decision — see
  `docs/decisions/keynote-request.md`.
