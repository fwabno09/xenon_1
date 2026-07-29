# Dependency intake 007 — unicode-linebreak (round 7, UAX #14 line-break
# opportunity enumeration; corrects a standing crate mislabeling)

Date: 2026-07-29. Process: docs/dependency-intake.md (ARCH-REQ-18/9,
REL-REQ-5, App K B.1/B.2). Network use this round: **crates.io only**, per
the standing sanction — a genuine new fetch (`unicode-linebreak` has never
been a transitive dependency of anything already pinned; `cargo tree -p
xenon-layout` confirms it is a brand-new leaf node). Trigger: SPEC-04 LR-A3
step 4 ("Enumerate break opportunities (UAX #14 classes; kinsoku filter for
CJK-horizontal)" — LR-REQ-7a) is the text-shaping pipeline's next
well-defined, independently-testable piece after the prior round's LR-A3
step 2 script+BiDi run join.

## A correction, stated up front, plainly

Before scoping this round's own work, a genuine discrepancy was found and
is recorded honestly here rather than quietly worked around: `docs/
PROGRESS.md`'s own "In flight"/"Status" prose (fifty-third through
fifty-fifth runs) and dep-intake-004/005/006's own "still open" /
"consequences" sections all named **`unicode-segmentation`** as the crate
"needed for LR-REQ-7a's UAX #14 line-breaking with kinsoku." This is
incorrect. App K B.1's own crate-manifest table — the authoritative
concern-to-crate mapping this whole intake process exists to enforce — has
two **separate** rows:

```
BiDi                  unicode-bidi                          UAX #9
Line break            unicode-linebreak                     UAX #14
Script, segmentation  unicode-script, unicode-segmentation   itemization (B.8)
```

`unicode-linebreak` is the crate whose entire purpose is implementing UAX
#14 (confirmed directly against its own crate-level doc comment: "//!
Implementation of the Line Breaking Algorithm described in \[Unicode
Standard Annex #14\]\[UAX14\]"). `unicode-segmentation` is a *different*
crate (grapheme-cluster/word/sentence boundaries, UAX #29), assigned to the
"Script, segmentation" row for itemization purposes (B.8's own pipeline
step 3, "split by script") — not line-breaking at all. `docs/dependency-
intake.md`'s own "Intake-approved candidate set" list has in fact always
named both crates separately (`... unicode-bidi · unicode-linebreak ·
unicode-script · unicode-segmentation · icu4x ...`) — the master list was
never wrong; only the running prose summaries repeatedly mislabeled which
one discharges LR-REQ-7a. This round adds the crate the spec actually
calls for (`unicode-linebreak`); `unicode-segmentation` remains unadded,
still on the "still pending" list, for its own genuinely different reason
(itemization/grapheme boundaries, not line-breaking) — not touched by this
round, and not to be conflated with it again.

## Scope of this round, stated plainly

This intake adds `unicode-linebreak 0.1.5` as a **direct** `xenon-layout`
dependency and lands `xenon_layout::linebreak::enumerate_break_
opportunities` — LR-A3 step 4's first clause: given a `&str`, enumerate
every UAX #14 break opportunity (byte offset + `Mandatory`/`Allowed`),
delegating the crate's own default-tailored pair-table algorithm entirely
(not reimplemented).

It does **not** land: spec16.tex's own *additional* kinsoku tailoring
beyond the bare UAX #14 algorithm (the small-kana / iteration-mark /
prolonged-sound-mark exceptions, extra ASCII forms, and the oshidashi/
oikomi "declared unsupported" diagnostic) — a curated per-codepoint
override table checked against that section's own normative list, real
separate scope, flagged for a future run; LR-A3 steps 5-7 (greedy line
fill, justification, tabs, vertical stacking) that would actually *consume*
these opportunities; mapping these byte offsets through glyph cluster
indices (B.8's own pipeline step 5 wording, needs real shaped runs from
`crate::shape`); or joining this module's output with the already-landed
script/BiDi run set (`crate::runs::itemize_text_runs`) into one final LR-A3
run-and-break structure.

## Decision

**Accepted:** `unicode-linebreak 0.1.5`. The crate has no `[features]`
table at all (confirmed by reading its published `Cargo.toml`/
`Cargo.toml.orig` directly) — nothing to select, no default-vs-non-default
distinction exists. It is `#![no_std]` (its own `lib.rs` header), pure
Unicode-derived static-table lookup, no external data-file loading at
runtime, same posture `unicode-script`'s table-driven design already has.

## Intake scoring (docs/dependency-intake.md's own 7-point checklist)

1. **Concern served:** App K B.1's "Line break" row (`unicode-linebreak`)
   — SPEC-04 LR-A3 step 4 / LR-REQ-7a. (See the correction section above:
   this is *not* the "Script, segmentation" row.)
2. **Licence:** `Apache-2.0` (crate manifest's own `license` field,
   `LICENSE` file present in the vendored source tree at `crates/registry/
   src/…/unicode-linebreak-0.1.5/LICENSE`) — a single-licence Apache-2.0
   crate (not the usual `MIT OR Apache-2.0` disjunction most of this
   manifest carries), but Apache-2.0 is exactly this workspace's own
   licence (`Cargo.toml`'s `[workspace.package] license = "Apache-2.0"`),
   so compatibility is immediate, not merely satisfied by a disjunction.
3. **Maintenance:** authored by Axel Forsman (`axelf4`); `rust-version =
   "1.56"` in its own generated `Cargo.toml`, well under this workspace's
   `1.97.1` pin. `UNICODE_VERSION` constant in `lib.rs` reports conformance
   to Unicode 15.0.0. Single-purpose, narrowly-scoped crate (304 total
   lines across `lib.rs`/`shared.rs`/`tables.rs`) — a materially smaller
   maturity/community profile than `unicode-bidi`'s Servo-project
   pedigree, but the algorithm itself (UAX #14's pair-table) is a fixed,
   well-specified Unicode standard with little room for divergent
   implementation choices, and the crate's own doc-tested example
   (`assert!(linebreaks("a b \nc").eq([...]))`, run as part of its own
   `cargo test`) is exactly the kind of self-verifying artifact that
   reduces reliance on the maintainer's own ongoing diligence.
4. **Unsafe surface:** **zero** — grep-confirmed directly against the
   vendored `0.1.5` source tree (`grep -rn unsafe src/` over all three
   files, zero hits). The whole crate is safe-Rust table lookups and
   iterator combinators only.  No fuzz target is added this round: this
   crate does not parse any untrusted *byte* format (REL-REQ-5's
   fuzz-target trigger is for parsers of untrusted input like the
   font/ZIP/XML stacks) — it operates on already-decoded `&str` text the
   model lift already validated as well-formed UTF-8, the same posture
   `unicode-bidi`/`unicode-script` were accepted under.
5. **Determinism impact:** none — `linebreaks()` is a pure function of its
   `&str` input plus the crate's own compiled-in static tables
   (`BREAK_PROP_TRIE_INDEX`/`BREAK_PROP_TRIE_DATA`/`PAIR_TABLE`); no float,
   no ambient time/RNG/env reads. `enumerate_break_opportunities`'s own
   output (`Vec<LineBreakOpportunity>`, in byte order) is a plain forward
   `.map().collect()` over the crate's own already-ordered iterator — no
   non-deterministic iteration reaching output.
6. **Feature flags:** none exist for this crate (see "Decision" above) —
   nothing to approve or decline.
7. **Pins:** `unicode-linebreak = "=0.1.5"` (workspace); checksum
   `3b09c83c3c29d37506a3e260c08c03743a6bb66a9cd432c6934ab501a190571f`
   (`Cargo.lock`, freshly resolved this round — confirmed via `cargo tree
   -p xenon-layout`: the crate is a genuine leaf node, pulling in **zero**
   transitive dependencies of its own).

## What landed

- `xenon_layout::linebreak` (new module): [`BreakOpportunity`] (a local
  mirror of the crate's own two-variant enum — the same "don't leak a
  third-party enum through this engine's public API" discipline
  `xenon_raster::backend`'s `LineCap`/`LineJoin` already established for
  `tiny_skia`'s equivalents), [`LineBreakOpportunity`],
  [`enumerate_break_opportunities`].
- Empirically confirmed (scratch, deleted-after-use example,
  `crates/xenon-layout/examples/scratch_linebreak_probe.rs`) before writing
  any test: the bare UAX #14 algorithm already forbids a break right after
  an opening CJK bracket/quote and right before a closing one (Unicode's
  own `Line_Break` property classes `OP`/`CL` — e.g. `"「こんにちは」"`
  produces no break opportunity at either the byte offset right after `「`
  or right before `」`), which is a real, if partial, discharge of
  spec16.tex's own kinsoku-set requirement for the characters Unicode's own
  property table already covers correctly — see the module's own doc
  comment for exactly what remains open on top of that (the JIS-specific
  additions spec16.tex itself enumerates).
- **Not wired into any render entry point** — same "primitive exists, not
  yet reachable" posture every prior text-pipeline slice (`itemize_by_
  script`, `itemize_by_bidi_level`, the `Shaper` seam, `advance_to_emu`,
  `itemize_text_runs`) has carried.

## Tests

`xenon_layout::linebreak`'s own inline `#[cfg(test)]` module, 8 tests,
every expected value empirically probed against the real
`unicode-linebreak 0.1.5` crate first (the scratch example above) rather
than assumed from its prose documentation alone:

- Empty-input zero-break-opportunities.
- The crate's own published doc example (`"Hello world!"` -> allowed break
  after "Hello", mandatory at end of text).
- An embedded line feed (`"a b \nc"`) producing a mandatory break distinct
  from (and before) the final end-of-text mandatory one.
- A single long unbreakable word: zero *allowed* breaks, only the final
  mandatory one at `text.len()` — the exact shape LR-REQ-7b.4's own
  "unbreakable over-wide token overflows" case depends on.
- CJK text with no spaces at all: an allowed break between (almost) every
  character pair, confirming the fill algorithm doesn't need whitespace
  for CJK.
- Two dedicated kinsoku-adjacent tests: a closing CJK quote forbids the
  break immediately before it, and an opening CJK quote forbids the break
  immediately after it — both confirming the "for free" partial kinsoku
  coverage the "What landed" section above claims, rather than merely
  asserting it in prose.
- A general "offsets are non-decreasing, never exceed `text.len()`, always
  land on a real char boundary, and the final entry is always `Mandatory`
  at `text.len()`" property check over seven varied inputs (empty, plain
  ASCII, mixed-script, CJK, zero-width-space, trailing space, hyphenated) —
  the same style `itemize_by_script`/`itemize_by_bidi_level`'s own
  equivalents use.

**Red-then-green, genuinely run**: temporarily swapped the `Mandatory`/
`Allowed` mapping in `enumerate_break_opportunities` (`Mandatory =>
BreakOpportunity::Allowed, Allowed => BreakOpportunity::Mandatory`),
reran `cargo test -p xenon-layout --lib linebreak::` — exactly 5 of the 8
tests failed, every one whose assertion depends on which specific kind a
break carries (`two_ascii_words_...`, `an_embedded_line_feed_...`,
`a_single_unbreakable_word_...`, `cjk_text_with_no_spaces_...`, and the
general tiling/monotonicity property test's own "final entry must be
Mandatory" clause), each failure's printed `left`/`right` showing the two
kinds swapped exactly as predicted; the other 3 (empty-input, and the two
kinsoku tests, which only assert that no break exists at a given offset at
all, never inspecting its kind) correctly stayed green throughout, since
swapping the kind mapping cannot change *whether* an offset is present.
Reverted to the correct mapping and reconfirmed all 8 green again.

## Verification

`cargo build --workspace` clean. `cargo test --workspace`: baseline
independently re-confirmed at the bare `4bbeeb8` tree (this round's own
diff not yet applied) at **518** passed / 0 failed — two independent counts
(the aggregate `test result:` sum and a raw `grep -c '\.\.\. ok$'`, both
agreeing), 0 `SKIPPED:` lines (the real `Test_Examples/` corpus is present
on this machine, so every corpus-gated test genuinely executed), exactly
matching `docs/PROGRESS.md`'s own committed baseline — then with this
round's own changes in place: **526** passed (+8, all in
`xenon_layout::linebreak`) / 0 failed, again both counting methods
agreeing, again 0 `SKIPPED:` lines. `cargo fmt --check` clean. `cargo
clippy --workspace --all-targets -- -D warnings` clean. `layer_check.rs`'s
`layer_dag_matches_arch_req_1` reconfirmed green — this intake only adds an
external-crate edge (`xenon-layout -> unicode-linebreak`), never an
internal `xenon-*` edge, so the ARCH-REQ-1 workspace-internal DAG is
untouched by construction (`cargo tree -p xenon-layout` also directly
confirms `unicode-linebreak` pulls in zero further transitive crates).
This round does not itself touch any render path (same posture every prior
text-pipeline primitive lands under), so no CLI re-render was performed —
there is no new rendering capability to show yet.

## Consequences retired / still open

- `xenon-layout` gains a fourth direct external dependency (alongside
  `rustybuzz`, `unicode-script`, `unicode-bidi`); `Cargo.lock`/
  `specs/dependencies-v0.1.toml` both updated in this same commit
  (ARCH-REQ-18 pin discipline).
- The standing `unicode-segmentation` mislabeling (see the correction
  section above) is retired: future notes should describe
  `unicode-segmentation` only in its correct role (itemization/grapheme
  boundaries, B.8's own "Script, segmentation" row), not as an LR-REQ-7a
  dependency.
- Still open, unaffected by this round: `unicode-segmentation` itself
  (grapheme/word-boundary iteration for itemization, its own genuinely
  different "still pending" reason) remains unadded; spec16.tex's own
  *additional* kinsoku tailoring beyond the bare UAX #14 algorithm; LR-A4
  face resolution (needs the font-bundling decision); LR-A3 steps 5-7
  (greedy fill, justification, tabs, vertical stacking) entirely
  unimplemented; joining this module's break opportunities with the
  already-landed script+BiDi run set into one final structure.
