# Dependency intake 005 — unicode-script promoted to a direct dependency
# (round 5, script itemization)

Date: 2026-07-29. Process: docs/dependency-intake.md (ARCH-REQ-18/9,
REL-REQ-5, App K B.1/B.2). Network use this round: **none** — the crate is
already fetched and pinned (it has been a *transitive* dependency of
`rustybuzz` since dep-intake-004, audited there in full). This round is a
usage-scope change, not a new-crate fetch: `xenon-layout` now depends on
`unicode-script` **directly** so `xenon_layout::itemize::itemize_by_script`
can call its `Script`/`UnicodeScript` API itself, instead of the crate only
ever being reachable indirectly through rustybuzz's own internal
shaper-plan selection. Trigger: SPEC-04 LR-A3 step 2 ("itemize runs by
script … direction … resolved face") is the next well-defined,
independently-testable piece of the text-shaping pipeline after the
previous run's step-3 unit-conversion slice — the script half is buildable
today (pure Unicode-table lookup, no font or BiDi dependency); the
direction and face-resolution halves are not (see "Scope" below).

## Scope of this round, stated plainly

This intake **only** changes `unicode-script`'s dependency `kind` from
`transitive` to `direct` in `specs/dependencies-v0.1.toml` and adds the
corresponding `[dependencies]` line to `crates/xenon-layout/Cargo.toml` —
**same exact version already resolved and pinned** (`0.5.8`, same
checksum), zero new transitive surface, zero Cargo.lock entries added
(only `xenon-layout`'s own `dependencies = [...]` list in the lockfile
gains an edge to an already-present package node). It lands
`xenon_layout::itemize::itemize_by_script`, a script-only itemizer (UAX
#24's script-run splitting, `Common`/`Inherited`/`Unknown` extend the
surrounding explicit-script run, no bracket-pairing per UAX #24 §5.1). It
does **not** land BiDi (UAX #9 direction — needs its own `unicode-bidi`
intake, still on the "still pending" list dep-intake-004 recorded) or
face-resolution joins (LR-A4 — needs the still-open, human-facing
font-bundling decision dep-intake-004 flagged). A caller assembling the
full LR-A3 step-2 run set still has to intersect this module's script
ranges with BiDi levels and resolved-face boundaries once those exist —
not attempted here, and not implied to be "most of the work already done"
either: BiDi and face resolution are each their own real ticket.

## Decision

**Accepted (promoted from transitive to direct):** `unicode-script
0.5.8`, default features (xenon-layout; `itemize::itemize_by_script`'s own
`Script`/`UnicodeScript` lookups). No feature-flag change from its
existing transitive resolve.

## Re-audit of the existing intake-004 record (nothing changed, re-verified anyway)

The crate's own review from intake 004 stands unchanged — re-checked here
rather than assumed stale, since a promotion from transitive to direct
usage is exactly the kind of change that should prompt a fresh look, even
if the record itself doesn't move:

1. **Concern served:** App K B.1's "Script, segmentation" row
   (`unicode-script`, `unicode-segmentation`) — itemization (B.8's own
   pipeline step 3, "split by script"). Previously only exercised
   indirectly via rustybuzz's own shaper-plan selection; now also called
   directly by this crate's own itemizer.
2. **Licence:** MIT OR Apache-2.0 (crates.io metadata, unchanged).
   Apache-2.0-compatible.
3. **Maintenance:** unchanged since intake 004 (same version, same
   `unicode-rs` org maintenance posture already reviewed there).
4. **Unsafe surface:** zero (`#![cfg_attr(not(test), no_std)]`, pure
   table-driven lookups over `const` data — grep-reconfirmed on the exact
   vendored `0.5.8` source tree, `crates/registry/src/…/unicode-script-0.5.8/
   src/{lib.rs,tables.rs}`: no `unsafe` token in either file).
5. **Determinism impact:** none — pure `char -> Script` table lookup
   (`impl From<char> for Script`, table-driven, `#[derive(Clone, Copy,
   PartialEq, Eq, Debug, Hash)]` on `Script` itself), no float, no
   ambient time/RNG/env reads. `itemize_by_script`'s own output is a
   `Vec<ScriptRun>` keyed by byte-range and derived purely from the input
   `&str`'s own Unicode codepoints — no `HashMap`/`HashSet` iteration
   reaches it (a plain forward scan + `Vec::push`).
6. **Feature flags:** default features (the crate has none to speak of
   beyond a `bench` dev-feature this workspace never enables).
7. **Pins:** `unicode-script = "=0.5.8"` (workspace); checksum
   `383ad40bb927465ec0ce7720e033cb4ca06912855fc35db31b5755d0de75b1ee` —
   **unchanged** from intake 004's own transitive pin, since `Cargo.lock`
   already carried this exact `(version, checksum)` pair; this intake only
   adds the `xenon-layout -> unicode-script` edge to that existing node.

## What landed

- `xenon_layout::itemize` (new module): [`ScriptRun`], [`itemize_by_script`]
  — maximal same-`Script` byte ranges over an input `&str`, per UAX #24's
  script-run splitting convention (`Common`/`Inherited`/`Unknown`
  characters extend the surrounding explicit-script run rather than
  forcing their own boundary; no bracket-pairing per UAX #24 §5.1,
  flagged in the module's own doc comment as not attempted). Pure,
  synchronous, no I/O, no font dependency at all — genuinely a Unicode-
  table-only computation, provable without touching the still-open
  font-bundling decision.
- **Not wired into any render entry point** — same "primitive exists, not
  yet reachable" posture `xenon_layout::shape`'s own `Shaper`/
  `advance_to_emu` already carry. A future LR-A3 step-2 driver would call
  this alongside a BiDi pass and LR-A4 face resolution (both still open)
  to build the full run set `shape::Shaper::shape` then consumes per run.

## Tests

`xenon_layout::itemize`'s own inline `#[cfg(test)]` module, 9 tests:
empty-input zero-runs; pure-ASCII single-Latin-run; pure-digit/punctuation
single-Common-run; a real Latin/Han two-way split with exact byte-range
assertions; leading-Common-merges-forward; trailing/interior-Common-stays-
attached; a three-way Latin/Han/Latin switch with digits attached to the
first Latin run; a general "runs exactly tile the input, no gap/overlap,
concatenation reconstructs the original string" property check over five
real multi-script strings (including Cyrillic, Katakana, Arabic); and a
UTF-8 char-boundary correctness check (a bad byte-range would panic on
slicing, not just assert wrong — the test performs the slice itself).
**Red-then-green, genuinely run**: temporarily forced `is_neutral` to a
hardcoded `false` (defeating the whole Common/Inherited/Unknown-extends
rule), reran `cargo test -p xenon-layout --lib itemize::` — 4 of 9 tests
failed for the exact predicted reason (spaces/digits/punctuation each
splitting off into their own spurious `Common` run instead of attaching to
their neighbor, e.g. `"Hello World"` itemizing to three runs instead of
one), then restored the correct logic and reconfirmed all 9 green (with a
`touch` to defeat a stale-mtime incremental-build false negative caught
mid-check — recorded so a future run recognizes the same symptom instead
of misreading it as a real regression).

## Verification

`cargo build --workspace` clean. `cargo test --workspace`: 485 -> **494**
passed (9 new, all in `xenon-layout`), 0 failed — counted two independent
ways (aggregate `test result:` sum and raw `grep -c '\.\.\. ok$'`), both
agreeing; 0 `SKIPPED` lines (the real `Test_Examples/` corpus is present
on this machine, so every corpus-gated test genuinely executed). `cargo
fmt --check` clean. `cargo clippy --workspace --all-targets -- -D
warnings` clean. `layer_check.rs`'s `layer_dag_matches_arch_req_1`
reconfirmed green — this intake only adds an external-crate edge
(`xenon-layout -> unicode-script`), never an internal `xenon-*` edge, so
the ARCH-REQ-1 workspace-internal DAG is untouched by construction.

## Consequences retired / still open

- `xenon-layout` gains a second direct external dependency (alongside
  `rustybuzz`); `Cargo.lock`/`specs/dependencies-v0.1.toml` both updated
  in this same commit (ARCH-REQ-18 pin discipline).
- Still open, unaffected by this round: BiDi (needs its own
  `unicode-bidi` intake — "still pending" list, dep-intake-004); LR-A4
  face resolution (needs the font-bundling decision); UAX #24 §5.1
  bracket-pairing (flagged as not attempted, this module's own doc
  comment); LR-A3 steps 4-7 (line breaking, justification, tabs,
  vertical stacking) entirely unimplemented.
- `unicode-segmentation` (grapheme/word/line-boundary iteration, the
  other half of App K B.1's "Script, segmentation" row) remains on the
  "still pending, needs its own intake" list — not touched by this round.
