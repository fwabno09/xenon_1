# Xenon implementation progress

> The loop's memory. Update at the END of every iteration; read at the START.
> Format: keep the three lists short and concrete (paths, test names, REQ ids).

## Status
- Phase: 0 (W1)
- Build: expected green (dependency-free skeleton; VERIFY on first iteration)
- Tests: none yet

## Done
- v1.9 spec archive imported (source of truth; see CLAUDE.md honesty rules)
- Cargo workspace skeleton: 11 crates per SPEC-02 layering, no deps

## In flight
- (nothing)

## Next (W1, in order — plan/plan.tex Phase 0)
1. `git init` + seed commit (if not done)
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
- (none)
