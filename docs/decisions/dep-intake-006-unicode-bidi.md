# Dependency intake 006 — unicode-bidi (round 6, BiDi paragraph-level
# resolution)

Date: 2026-07-29. Process: docs/dependency-intake.md (ARCH-REQ-18/9,
REL-REQ-5, App K B.1/B.2). Network use this round: **crates.io only**, per
the standing sanction — a genuine new fetch (`unicode-bidi` has never been a
transitive dependency of anything already pinned; it is a distinct crate
from the already-present `unicode-bidi-mirroring`, a small glyph-mirroring
lookup table pulled in by `rustybuzz` since dep-intake-004 — the two share a
name prefix but are unrelated crates with unrelated authors' own APIs).
Trigger: SPEC-04 LR-A9 step 2 ("UAX #9 bidi resolution at paragraph
embedding level … flag recorded in provenance") is the text-shaping
pipeline's next well-defined, independently-testable piece after
dep-intake-005's script itemization — both the dependency
(`docs/dependency-intake.md`'s own intake-approved candidate list already
names `unicode-bidi`) and the algorithm slot were already flagged "still
pending" by dep-intake-004 and dep-intake-005 in turn.

## Scope of this round, stated plainly

This intake adds `unicode-bidi 0.3.18` as a **direct** `xenon-layout`
dependency and lands `xenon_layout::bidi::itemize_by_bidi_level` — LR-A9
step 2's own paragraph-embedding-level resolution: given one paragraph's
assembled run text and its `a:pPr@rtl` value (`Some(bool)` when the
attribute is present, `None` when absent), resolve the paragraph's own base
embedding level (explicit override, or UAX #9 rules P2/P3's first-strong-
character heuristic when unset — the exact "flag recorded in provenance"
LR-A9 names), then split the paragraph's text into maximal same-embedding-
level byte ranges via the crate's own full UAX #9 explicit/weak/neutral/
implicit resolution (steps X1-I2, delegated entirely, not reimplemented).

It does **not** land: L1-L4 (actual visual reordering + the line-edge
trailing-whitespace reset — LR-A3 step 4's own later "BiDi reorder per
line," which needs real line boxes to reorder within, so cannot exist until
line-breaking does); joining these BiDi runs with
[`xenon_layout::itemize::itemize_by_script`]'s own script runs and LR-A4
face-resolution boundaries into one combined LR-A3-step-2 run set (a
caller's job once face resolution exists — needs the still-open,
human-facing font-bundling decision); or LR-A3 steps 4-7 (line breaking,
justification, tabs, vertical stacking) generally, all still entirely
unimplemented.

## Decision

**Accepted:** `unicode-bidi 0.3.18`, default features (`hardcoded-data` +
`std`). Both are needed: `hardcoded-data` compiles in the crate's own
Unicode-derived static tables (no external data-file loading at runtime,
same posture `unicode-script`'s table-driven design already has); `std` is
required simply because this workspace does not build any crate `no_std`.
The non-default features (`bench_it`, `flame`, `flame_it`, `flamer`,
`serde`, `smallvec`, `unstable`, `with_serde`) are all either dev-only
instrumentation or opt-in `serde`/`smallvec` integrations this engine has no
use for (DM-REQ-15 already bans `serde` on model types, and this crate's own
`bidi.rs` module has no serialization surface at all) — left off.

## Intake scoring (docs/dependency-intake.md's own 7-point checklist)

1. **Concern served:** App K B.1's "BiDi" row (`unicode-bidi`) — SPEC-04
   LR-A9 step 2 / LR-REQ-4/5.
2. **Licence:** `MIT OR Apache-2.0` (crate manifest's own `license` field,
   `LICENSE-APACHE`/`LICENSE-MIT` both present in the vendored source tree
   at `crates/registry/src/…/unicode-bidi-0.3.18/`). Apache-2.0-compatible,
   same disjunction every other crate in this manifest already carries.
3. **Maintenance:** authored by the Servo Project Developers (the reference
   implementation this crate is literally named for — the same team whose
   work underlies Firefox's own bidi engine lineage); `rust-version =
   "1.47.0"` in its own generated `Cargo.toml`, well under this workspace's
   `1.97.1` pin. `unicode-bidi` is one of the most widely depended-on crates
   in the entire Rust ecosystem for this exact concern (text-shaping and
   browser-engine-adjacent crates overwhelmingly standardize on it), a
   materially different maturity profile than a narrow single-purpose
   utility crate.
4. **Unsafe surface:** exactly **one** `unsafe` block in the whole crate
   (grep-confirmed directly against the vendored `0.3.18` source tree, every
   file under `src/`) — `Level::from_slice_unchecked`
   (`src/level.rs:207`), a `slice::from_raw_parts` reinterpret-cast from
   `&[u8]` to `&[Level]`, justified by its own doc comment and a
   `debug_assert_eq!` on the two types' sizes: `Level` is `#[repr(
   transparent)]` over a single `u8` field, so the cast is a standard,
   narrowly-scoped, well-documented same-size/same-layout reinterpret, not a
   novel unsafety surface. (This function is not itself called by
   `itemize_by_bidi_level` — the module only ever calls the crate's own safe
   `BidiInfo::new`/`get_base_direction_full` entry points — but the whole
   crate's unsafe surface is recorded here regardless, same discipline
   dep-intake-004's own transitive-tree audit followed.) No fuzz target is
   added this round: this crate does not parse any untrusted *byte* format
   (REL-REQ-5's fuzz-target trigger is for parsers of untrusted input like
   the font/ZIP/XML stacks) — it operates on already-decoded `&str` text
   the model lift already validated as well-formed UTF-8.
5. **Determinism impact:** none — `BidiInfo::new`/`get_base_direction_full`
   are pure functions of their `&str` input plus the (also pure, table-
   driven) `HardcodedBidiData` source; no float, no ambient time/RNG/env
   reads, no `HashMap`/`HashSet` iteration reaching output.
   `itemize_by_bidi_level`'s own output (`Vec<BidiRun>`, in byte order) is
   likewise a plain forward scan over the crate's own `Vec<Level>`, pushed
   in order — no non-deterministic iteration anywhere in this module either.
6. **Feature flags:** default features only (`hardcoded-data`, `std`) — see
   "Decision" above for why both are needed and why the rest are declined.
7. **Pins:** `unicode-bidi = "=0.3.18"` (workspace); checksum
   `5c1cb5db39152898a79168971543b1cb5020dff7fe43c8dc468b0885f5e29df5`
   (`Cargo.lock`, freshly resolved this round — confirmed via `cargo tree -p
   xenon-layout`: the crate is a genuine leaf node, pulling in **zero**
   transitive dependencies of its own under this feature set).

## What landed

- `xenon_layout::bidi` (new module): [`ParaLevelSource`], [`BidiRun`],
  [`BidiItemization`], [`itemize_by_bidi_level`] — resolves one paragraph's
  base embedding level (explicit `a:pPr@rtl` or UAX #9 P2/P3's first-strong
  heuristic, with provenance recorded via `ParaLevelSource`) and its text's
  own maximal same-embedding-level byte ranges (UAX #9 steps X1-I2).
- A deliberate, empirically-verified design choice, not a convenience
  shortcut: the resolved base level (however obtained) is always passed as
  `unicode-bidi`'s own `default_para_level: Some(_)` argument to a single
  whole-text `BidiInfo::new` call, rather than letting the crate re-derive
  each of its own internal Unicode-paragraph-separator-delimited
  sub-paragraphs' levels independently (its `None`-mode default behavior).
  This matters because `unicode-bidi` itself re-splits on any embedded UAX
  #9 class-`B` control character (`\n`, `\r`, U+2029, U+001C-1E, U+0085),
  while this engine's own `Paragraph` (one `a:p`) is the single unit LR-A9
  resolves one base level for — a stray control byte inside an assembled
  run's text (not forbidden by the XML schema, even though normal authoring
  represents soft breaks as separate `a:br` elements instead) must not
  silently fracture that one paragraph into several independently-based
  ones. For the heuristic (`explicit_rtl: None`) case specifically, the
  base level itself comes from `unicode_bidi::get_base_direction_full`
  rather than a plain `BidiInfo::new(text, None).paragraphs[0].level`
  read, precisely because the latter would only inspect the first
  Unicode-paragraph and default to LTR if *it* alone had no strong
  character — even when a later part of the very same xenon paragraph does
  (`get_base_direction_full`'s own documented contract explicitly continues
  scanning past a `B`-class character exactly for this reason).
- **Not wired into any render entry point** — same "primitive exists, not
  yet reachable" posture every prior text-pipeline slice
  (`itemize_by_script`, the `Shaper` seam, `advance_to_emu`) has carried.

## Tests

`xenon_layout::bidi`'s own inline `#[cfg(test)]` module, 12 tests, every
assertion derived from values **empirically probed** against the real
`unicode-bidi 0.3.18` crate before being written (a scratch, deleted-after-
use example, `crates/xenon-layout/examples/scratch_bidi_probe.rs`) rather
than assumed from its prose documentation alone:

- Empty-input zero-runs, both with the heuristic (defaults to LTR
  provenance) and with an explicit override (provenance still recorded as
  `Explicit` even though there is no text to produce a run from).
- Pure-Latin and pure-Hebrew single-run cases (level 0 and level 1
  respectively, heuristic-derived).
- Digits-only text (no strong character at all) defaulting to LTR per UAX
  #9 rule P3 specifically, not merely "happens to be 0."
- An explicit RTL override raising plain Latin text's own *resolved* level
  to 2 (not 0, and not the base level 1 either) — proving the override
  actually reaches the per-byte resolution, not just the reported
  `para_level` scalar.
- The RTL-override sibling for Hebrew text forced LTR (paragraph level 0,
  but the Hebrew text's own resolved level still rises to 1).
- A mixed Hebrew/digit/Latin paragraph: the base level follows the
  paragraph's own first strong (Hebrew) character even though a Latin word
  appears later, and the text splits into more than one run, opening at
  level 1 and closing at level 2.
- The "all-neutral first line" case (`"123\nשלום"`): confirms the module
  uses `get_base_direction_full` rather than a naive first-substring-only
  read, since a plain per-substring P2/P3 application to `"123\n"` alone
  would wrongly default to LTR.
- The "explicit override across an embedded separator" case
  (`"abc\nשלום"`, `explicit_rtl: Some(true)`): confirms the forced level
  genuinely propagates through `BidiInfo::new`'s own resolution for *every*
  one of the crate's own internally-detected sub-paragraphs, not merely the
  first one — the Latin prefix must itself rise to level 2, not stay at its
  own independently-auto-detected level 0.
- A general "runs exactly tile the input, no gap/overlap, concatenation
  reconstructs the original text" property check (the same style
  `itemize_by_script`'s own equivalent test uses) over eight cases,
  including several of the mixed/override/embedded-separator ones above.
- A UTF-8 char-boundary correctness check (slicing every returned range
  panics on a bad boundary, not just asserts wrong).

**Red-then-green, genuinely run**: temporarily replaced the forced
`Some(para_level)` argument to `BidiInfo::new` with a hardcoded `None`
(defeating the whole "propagate one base level through the crate's own
resolution" mechanism this intake's own "What landed" section describes),
reran `cargo test -p xenon-layout --lib bidi::` — exactly the two tests
that specifically exercise that propagation
(`an_explicit_rtl_override_raises_plain_latin_text_to_a_uniform_level_two_run`
and
`an_explicit_override_forces_every_internal_sub_paragraph_across_an_embedded_separator_to_the_same_base`)
failed, both for the exact predicted reason (resolved levels stayed at
their own independently-auto-detected values — 0 instead of 2 in both
cases — rather than reflecting the forced override), while the other ten
tests (whose expected values happen not to depend on that specific
mechanism) stayed green throughout; then restored the correct `Some(
para_level)` call and reconfirmed all 12 green again.

## Verification

`cargo build --workspace` clean. `cargo test --workspace`: independently
re-derived from a bare `8b9ec6e` tree (this intake's own diff `git stash`-ed
out first) at **497** passed / 0 failed, matching `docs/PROGRESS.md`'s own
committed baseline exactly (two independent counts: the aggregate `test
result:` sum, and a raw `grep -c '\.\.\. ok$'`, both agreeing, zero
`SKIPPED:` lines — the real `Test_Examples/` corpus is present on this
machine, so every corpus-gated test genuinely executed) — then the stash
was restored and the full suite re-run with this intake's own changes in
place: **509** passed (12 new, all in `xenon_layout::bidi`) / 0 failed,
again by both counting methods, again zero `SKIPPED:` lines. `cargo fmt
--check` clean (after one real `cargo fmt` pass — several of this module's
own multi-line `assert_eq!` calls needed reflowing). `cargo clippy
--workspace --all-targets -- -D warnings` clean. `layer_check.rs`'s
`layer_dag_matches_arch_req_1` reconfirmed green — this intake only adds an
external-crate edge (`xenon-layout -> unicode-bidi`), never an internal
`xenon-*` edge, so the ARCH-REQ-1 workspace-internal DAG is untouched by
construction (`cargo tree` also directly confirms `unicode-bidi` itself
pulls in zero further transitive crates under this feature set, so no other
edge exists to check).

## Consequences retired / still open

- `xenon-layout` gains a third direct external dependency (alongside
  `rustybuzz` and `unicode-script`); `Cargo.lock`/
  `specs/dependencies-v0.1.toml` both updated in this same commit
  (ARCH-REQ-18 pin discipline).
- Still open, unaffected by this round: `unicode-segmentation`
  (grapheme/word/line-boundary iteration, needed for LR-REQ-7a's UAX #14
  line-breaking with kinsoku) remains on the "still pending, needs its own
  intake" list; LR-A4 face resolution (needs the font-bundling decision);
  joining BiDi runs with script runs and resolved faces into one LR-A3
  step-2 run set; LR-A3 steps 4-7 (line breaking, justification, tabs,
  vertical stacking, and the actual UAX #9 L1-L4 visual reordering)
  entirely unimplemented.
