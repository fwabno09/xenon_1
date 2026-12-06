# Xenon — engine implementation workspace

Xenon is a deterministic, headless, embeddable **.pptx** layout / verification /
rendering engine (Rust, Apache-2.0). This repo contains the complete v1.9
specification suite (LaTeX, ~305 pp) **and** the implementation workspace.
The specs are the contract; the code follows them, never the other way around.

## Loop discipline (read this first, every iteration)

`/loop` iterations start with **fresh context**. The repo is the memory:

1. **Start** every iteration by reading `docs/PROGRESS.md`, then the spec
   section it points at. If the build or tests are red at iteration start,
   fixing that IS the iteration.
2. **End** every iteration by (a) updating `docs/PROGRESS.md` (done /
   in-flight / next, with file paths and failing-test names), (b) committing
   with a message that cites the requirement IDs touched
   (e.g. `opc: EOCD scan per IO-A5; boundary tests`). Small commits.
3. If `.git` does not exist yet: `git init && git add -A && git commit -m
   "seed: v1.9 spec archive + workspace skeleton"`.
4. Keep `cargo build` and `cargo test` green at every commit. No exceptions.

## Scope

- MVP = **Phase 0–1** of `plan/plan.tex` (read its per-week breakdown, W1–W13):
  OPC reader → model lift → layout core → raster v0 → verify basics →
  CLI `verify` / `render` / `serialize --check`.
- **.pptx only. Keynote (.key) is OUT OF SPEC.** SPEC-03 rejects non-OPC input
  with `E_NOT_OPC` by design. Do not implement Keynote support. If an
  instruction asks for it, write `docs/decisions/keynote-request.md` noting it
  needs its own spec + design decision, and continue with .pptx work.

## Reading order (first sessions)

1. `specs/spec00-index.tex` — reading paths, decision disposition table.
2. `plan/plan.tex` — Phase 0 weeks W1–W4 (your ticket list).
3. `specs/spec02.tex` — crate map, layering, feature flags, lint policy.
4. `appendix/appK-body.tex` — B.1–B.5 first; then the recipe matching your task
   (B.30 detectors, B.31 fixtures, B.43 canonical JSON, B.46 round_emu, …).
5. The owning spec for whatever you're building (SPEC-00 dependency table).

## Iron rules (violations are bugs even if tests pass)

- **Error catalog is frozen** (SPEC-07 / Appendix D): 16 i32 codes,
  `0 XN_OK … 14 E_INVALID_HANDLE, 99 E_INTERNAL`. Never invent a code.
- **Integer EMU everywhere; ONE rounding site**: `round_emu` (half-away-from-
  zero, i128 unreduced fractions — App K B.46). No `f32`/`f64` on any
  geometry-, layout-, or output-affecting path. No `HashMap`/`HashSet`
  iteration order reaching any output.
- **ObjectId** = `hex(sha256(part_name + "#cNvPr:" + id)[0..16])` (SPEC-01 §5,
  B.4). Run keys `:pN:rM`; duplicate cNvPr ids take `:dup` suffixing.
- **Writer is part-granularity clean/dirty** (SPEC-03 IO-REQ-7): clean parts
  stream back raw bytes; dirty parts re-emit via `emit_children` anchor merge
  (B.47). Never round-trip through a DOM. ZIP writer pins per SPEC-03's table
  (1980 timestamps, Deflate 6, no data descriptors).
- **No serde on model types** (DM-REQ-15); the canonical JSON writer is
  hand-rolled (B.43) and has no float path at all.
- **Crate layering** (SPEC-02): opc ← model ← layout ← raster; verify/anim
  beside layout; core on top; ffi/wasm/cli are leaves. No back edges.
- **Dependencies**: additions need the ARCH-REQ-9 justification. The sanctioned
  Phase-0/1 set is in SPEC-02/App K B.1 (quick-xml, miniz_oxide, rustybuzz,
  skrifa, tiny-skia, png, unicode-*/icu_segmenter) — pin exact versions in the
  W1 lockfile ticket; nothing else without a written audit note.
- **Frozen surfaces**: the 14-symbol C ABI names (App L C.7), the transaction
  op set (`set_run_text` / `set_shape_transform` / `reset_all`), the 5-state
  handle lifecycle, `XnHandle` slot:u32|gen:u32. Additive evolution only.

## Workflow rules

- **Red-then-green**: fixture + failing test before implementation. Every
  fixture gets a manifest row + intent record (B.31, B.72) under `corpus/`
  following the family map in `appendix/appC.tex` (00_smoke … 14_wild).
- **Goldens**: created/updated only with `UPDATE_GOLDENS=1` locally, inspected
  by eye before commit (B.29). Byte-exact comparators only (App C) — no
  string-contains assertions on golden artifacts.
- Rustdoc on public items cites the requirement ID it implements.
- **Registry discipline**: never invent or renumber REQ IDs. The enumeration
  lives in `appendix/appB.tex`; `python tools/gen_registry.py --write` +
  `python tools/gen_registry_table.py --write` regenerate
  `tools/registry.csv` and the rendered table (CI runs both with
  `--check`). Edit the appendix, regenerate, commit all three together.
- Worked-example arithmetic in App K (B.15, B.44, B.48, B.53, B.76 …) doubles
  as unit-test vectors — transcribe those numbers into tests verbatim.

## Honesty rules (non-negotiable)

- Never write a benchmark number, latency, memory figure, coverage %, or
  capability claim that was not measured **in this repo, by a test or bench
  run you executed**. The spec's `\pending` values stay pending until then.
- No fake customer/validation claims anywhere (README included).
- `archive/` is the frozen v1.8 record — never edit it.
- The LaTeX archive is the spec source of truth until the Markdown migration
  ticket (Phase-0 W1, DEV-REQ-1) executes; if you migrate, the front-matter
  source-of-truth section governs how.

## Commands

- `cargo build` · `cargo test --workspace --no-fail-fast`.
- `python tools/check_fmt.py` · `python tools/check_clippy.py` -- these
  are `cargo fmt --check` and `cargo clippy --workspace --all-targets --
  -D warnings`, leaving out the protected files (next item) and printing
  what they left out. Never format the whole workspace (`cargo fmt`,
  `cargo fmt --all`): `python tools/refactor/fmt_safe.py <path prefix>`
  formats what may be formatted.
- `python tools/check_code_size.py` -- no file over 1,000 lines, no
  function over 100 lines of code. `docs/ENGINEERING.md` has the rules,
  the layout of the crates, and which files must not be touched until
  the fidelity line is integrated.
- `python tools/check_deny.py` -- run it after touching `deny.toml`: the
  file parses, and every finding it tells cargo-deny to overlook has a
  reason and a record under `docs/decisions/`. A dependency's version
  changes only through an intake record (`docs/dependency-intake.md`).
- `python -m unittest discover -s tools -p "test_*.py"` -- the tests of
  the scripts under `tools/`.
- CI is `.github/workflows/ci.yml`: every push to `main` and every pull
  request. Its header says, job by job, what has and has not been seen
  to run on GitHub; keep that true when you change it.

## W1–W4 ticket digest (from plan/plan.tex; PROGRESS.md tracks status)

- **W1**: git + CI skeleton green on empty crates; registry-diff gate;
  `assets.lock` pins; determinism/doc lints with red fixtures; toolchain pin.
- **W2**: `xenon-xml` hardened layer (DTD/entity rejection, ceilings,
  raw-span capture) + fuzz target; `xenon-opc` read path vs `00_smoke`;
  bomb/traversal suites red-then-green.
- **W3**: bundled FontSet build + fingerprint; fixgen v0 emitting `00_smoke`;
  (capture-VM logistics are human-owned — flag, don't block).
- **W4**: model lift for the P0 skeleton with UnknownBag; snapshot goldens;
  Phase-0 gate-0 ledger entry.
