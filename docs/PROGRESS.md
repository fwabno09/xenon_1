# Xenon implementation progress

> The loop's memory. Update at the END of every iteration; read at the START.
> Format: keep the three lists short and concrete (paths, test names, REQ ids).

## Status
- Phase: 0 (W1)
- Build: **UNVERIFIED — no Rust toolchain on this machine** (see Blockers).
  Do NOT claim green until `cargo build` has actually been run here.
- Tests: none yet (cannot run until toolchain exists)

## Done
- v1.9 spec archive imported (source of truth; see CLAUDE.md honesty rules)
- Cargo workspace skeleton: 11 crates per SPEC-02 layering, no deps
- W1 item 1: `git init` + seed commit `b4b28f5` (76 files) + `.gitignore`
- `docs/decisions/keynote-request.md`: Keynote (.key) read support was
  requested via a loop prompt; out of spec (SPEC-03 IO-A5 rejects non-OPC
  as `E_NOT_OPC` by design) — needs human decision + spec addendum first.
  No Keynote code written.

## In flight
- (nothing)

## Next (W1, in order — plan/plan.tex Phase 0)
1. **FIRST: re-check toolchain** (`cargo --version`). If present, run
   `cargo build` + `cargo test` and record the REAL result here.
2. Confirm `cargo build` green; add the workspace lint baseline
   (fmt + clippy -D warnings) — SPEC-02/21
3. Layer-check test: parse `cargo metadata`, fail on back-edges (ARCH-REQ-6)
4. `corpus/00_smoke/` first fixtures + manifest format (App C, B.31)
5. Registry freshness check wired as a test: run `tools/gen_registry.py`
   + `gen_registry_table.py`, diff against checked-in outputs (F7a pattern)
6. `specs/assets.lock`: record presetShapeDefinitions + Unicode data pins
   (entries may remain `pending` where upstream hashes aren't fetched yet —
   pending is honest, fabricated hashes are not)

## Blockers / flags for humans
- **BLOCKER (2026-07-24): no Rust toolchain installed.** `cargo`, `rustc`,
  `rustup` are absent: not on PATH, no `%USERPROFILE%\.cargo` or `.rustup`,
  nothing in Program Files / AppData / registry uninstall keys. The loop is
  instructed not to install toolchains. **Human action:** install rustup
  (https://rustup.rs), pin the toolchain per the W1 toolchain-pin ticket
  (plan/plan.tex W1 row), then the loop can resume at Next item 1.
  All cargo-dependent W1 items (lint baseline, layer-check test, registry
  freshness test) are parked behind this.
- Keynote (.key) request parked pending human decision — see
  `docs/decisions/keynote-request.md`.
