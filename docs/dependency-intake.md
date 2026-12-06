# Dependency intake (ARCH-REQ-18 / ARCH-REQ-9) — process + current baseline

> Status note (2026-07-24, round 1 executed): intake 001 accepted
> miniz_oxide 0.9.1 (xenon-opc) and quick-xml 0.41.0 (xenon-xml) under a
> sanctioned crates.io-only network window; `specs/dependencies-v0.1.toml`
> now exists and is the pinned manifest this document describes. See
> `docs/decisions/dep-intake-001-inflate-xml.md` for the scoring record.
> The "Current baseline" section below is kept as the historical record of
> the pre-intake state; the consequences it lists are retired or amended
> per the intake note.
>
> Status note (2026-07-27, round 2 executed): intake 002 accepted
> sha2 0.10.9 (xenon-model) for ObjectId derivation (SPEC-01 §5.1 / App K
> B.4); see `docs/decisions/dep-intake-002-sha2.md`. The round-1 "No
> `sha2`" consequence below is retired for engine code; fixture-manifest
> hashing stays in the PowerShell builder until its own ticket.
>
> Status note (2026-07-27, round 3 executed): intake 003 accepted
> tiny-skia 0.12.0 + png 0.18.1 (xenon-raster) for the CPU raster backend
> and pinned PNG encoder; see `docs/decisions/dep-intake-003-raster.md`.
>
> Status note (2026-07-29, round 4 executed): intake 004 accepted
> rustybuzz 0.20.1 (xenon-layout, text shaping behind the `Shaper` seam)
> and skrifa 0.45.1 (xenon-raster, font parsing/glyph-outline extraction),
> plus font-test-data 0.8.0 (dev-only); see
> `docs/decisions/dep-intake-004-fonts.md`. This round lands the crates and
> a minimal `Shaper` seam proven against the dev-only test-font corpus —
> it does **not** land production glyph rendering, which needs a separate,
> still-open decision about which font family to bundle and how (a
> non-crates.io network sanction, distinct from every round's own
> crates.io-only window).
>
> Status note (2026-07-29, round 5 executed): intake 005 promoted
> unicode-script 0.5.8 from a transitive-only (rustybuzz) dependency to a
> direct xenon-layout one, for `itemize::itemize_by_script` (SPEC-04 LR-A3
> step 2's script half, UAX #24); see
> `docs/decisions/dep-intake-005-unicode-script.md`. No new crate fetch, no
> version/feature change — same pin already resolved by intake 004.
>
> Status note (2026-07-29, round 6 executed): intake 006 accepted
> unicode-bidi 0.3.18 (xenon-layout, direct — a genuine new crates.io fetch,
> unrelated to the already-present transitive `unicode-bidi-mirroring`) for
> `bidi::itemize_by_bidi_level` (SPEC-04 LR-A9 step 2, UAX #9 paragraph
> embedding-level resolution); see
> `docs/decisions/dep-intake-006-unicode-bidi.md`. Zero new transitive
> dependencies (`unicode-bidi` is a leaf node under its default feature
> set).
>
> Status note (2026-07-29, round 7 executed): intake 007 accepted
> unicode-linebreak 0.1.5 (xenon-layout, direct — a genuine new crates.io
> fetch, zero transitive dependencies of its own, `#![no_std]`) for
> `linebreak::enumerate_break_opportunities` (SPEC-04 LR-A3 step 4's own
> "Enumerate break opportunities (UAX #14 classes...)" clause, LR-REQ-7a);
> see `docs/decisions/dep-intake-007-unicode-linebreak.md`. **This intake
> also corrects a standing mislabeling**: rounds 4-6's own "still open"
> notes (and several `docs/PROGRESS.md` entries) had named
> `unicode-segmentation` as the crate needed for "LR-REQ-7a's UAX #14
> line-breaking" — but App K B.1's own crate-manifest table assigns UAX #14
> to a distinct row, `unicode-linebreak`, and assigns `unicode-segmentation`
> to the separate "Script, segmentation" / itemization row (grapheme/word
> boundaries feeding B.8's own itemization step, not line-breaking at all).
> `unicode-linebreak` is the crate this round actually adds;
> `unicode-segmentation` remains on the "still pending" list below for its
> own, different reason (itemization, not line-breaking) — see the intake
> note's own "Scope" section for the full correction.
>
> Status note (2026-08-03, round 8 executed, retroactively noted here):
> intake 008 accepted zune-jpeg 0.5.15 (+ zune-core 0.5.1) for JPEG raster
> *decode* (App K B.1, SPEC-17 MEDIA-REQ-1's second raster-image row); see
> `docs/decisions/dep-intake-008-zune-jpeg.md` and
> `docs/decisions/media-intake-002-jpeg-raster-decode.md`. This round's own
> concurrent instance landed the crate, `specs/dependencies-v0.1.toml`
> entries, and the decision docs, but did not add its own status note here
> — recorded now, by the round 9 instance below, rather than left missing
> a second time.
>
> Status note (2026-08-05, round 9 executed): intake 009 accepted `tracing`
> 0.1.44 (xenon-core, direct — `default-features = false, features =
> ["std"]`, declining the `attributes`/`log` features) plus its two
> mandatory dependencies `tracing-core` 0.1.36 and `pin-project-lite`
> 0.2.17, for SPEC-19 OBS-REQ-3/4's structured NDJSON logging schema and
> trace ids (`xenon_core::obs`); see `docs/decisions/dep-intake-009-
> tracing.md`. **Not a pre-named v1.9 candidate**: unlike most prior
> rounds, no logging/tracing crate appears anywhere in this file's own
> "Intake-approved candidate set" list, and no App K B.1 row for
> "structured logging" was found either — the same "genuinely new crate
> evaluated from scratch" posture round 8 (`zune-jpeg`) was in; a
> registry-disciplined spec edit should add a "Logging" row to App K B.1.
> `once_cell` (already pinned since round 4) gains a second `used_by` entry
> for `tracing-core`'s own `std` feature — same already-resolved `1.21.4`
> pin, no version change.
>
> Status note (2026-08-05, tool intake executed): tool-intake-001 lands
> `deny.toml` (workspace root) and wires a `cargo-deny` job into
> `.github/workflows/ci.yml`, closing the "`cargo deny` itself is a tool
> intake... wired into CI only when sanctioned" line at the bottom of this
> document's "Current baseline" section below — that line is now stale
> (kept as historical record, per this document's own top-of-file
> convention). No `cargo-deny` binary install happened this round (no
> sanctioned network/tool-install window); see
> `docs/decisions/tool-intake-001-cargo-deny.md` for the full honest scope
> statement, including what is and is not actually proven. The interim
> enforcement of `deny.toml`'s licence allow-list is a real, currently
> passing `cargo test` (`crates/xenon-core/tests/license_gate.rs`).
>
> Status note (2026-08-05, round 10 executed): intake 010 accepted
> jpeg-encoder 0.7.1 (xenon-raster, direct, zero transitive dependencies of
> its own) for JPEG raster *output* encode — the reverse direction of round
> 8's decode work, App K B.10's pinned-encoder-settings precedent extended
> to a second output format; see `docs/decisions/dep-intake-010-jpeg-
> encoder.md` and `docs/decisions/media-intake-003-jpeg-raster-encode.md`.
> **Renumbered from an originally-claimed "009"**: round 9 above
> independently claimed that number the same day for `tracing`, a genuine
> registry-numbering collision between two concurrent instances that could
> not see each other's in-flight work; resolved in `tracing`'s favor since
> its own decision doc, `Cargo.lock`, and `xenon-core/src/lib.rs`
> registration had already landed under 009 by the time this collision was
> found.
>
> Status note (2026-12-06, the first real cargo-deny run and what followed):
> the `cargo-deny` job ran for the first time on GitHub and failed; the
> record is `docs/decisions/tool-intake-001-cargo-deny.md`, "The first real
> run". Two things about dependencies came out of it, both decided by the
> owner that day. Intake 013 moved `pin-project-lite` (round 9's
> transitive crate) from 0.2.17 to 0.2.19, because its author withdrew
> 0.2.17 from crates.io; see
> `docs/decisions/dep-intake-013-pin-project-lite-update.md`. And the
> advisory RUSTSEC-2026-0206 (`rustybuzz`, round 4's shaper, is
> unmaintained; no vulnerability is reported) is accepted in `deny.toml`
> until the fidelity line is integrated, when it has to be decided again;
> `tools/check_deny.py` enforces that. Numbers 011 and 012 under
> `docs/decisions/` are proposals that were not adopted. With both in
> place the `cargo-deny` job passed on its next run, the first on `main`
> (run 47705222723, the same day): "advisories ok, bans ok, licenses ok,
> sources ok".

## The rule

- **ARCH-REQ-18 (SPEC-02 §5, App K B.1):** direct dependencies are the
  intake-approved set pinned in `specs/dependencies-v0.1.toml` plus the
  hash-pinned `Cargo.lock`. **No substitutions without an intake-scored
  change request.** CI verifies the lockfile hash, rejects unlisted direct
  dependencies and unapproved features, and runs the advisory audit.
- **ARCH-REQ-9 (D3):** the licence gate — `cargo deny check licenses bans
  advisories sources` per merge (ARCH-REQ-17b), with a red-team fixture
  proving a copyleft transitive dependency turns CI red.
- **REL-REQ-5 (SPEC-18):** every new dependency requires a review note
  covering **licence, maintenance, unsafe surface**; parser-adjacent deps
  (font stack, ZIP, XML) additionally get `cargo vet`-style audit records
  and a SPEC-14 fuzz target **before** adoption.
- **CLAUDE.md iron rule:** nothing outside the sanctioned set lands without
  a written audit note.

## Intake scoring — what a change request must record

Derived from B.1 + REL-REQ-5 + ARCH-REQ-17; one note per candidate crate,
checked in under `docs/decisions/` before the `Cargo.toml` edit:

1. **Concern served** — which B.1 table row (or new row + spec amendment via
   the registry discipline) this crate discharges.
2. **Licence** — SPDX id; Apache-2.0 compatibility; cargo-deny policy result.
3. **Maintenance** — release cadence, bus factor, MSRV policy vs our pin
   (`rust-toolchain.toml`, 1.97.1).
4. **Unsafe surface** — `unsafe` count/rationale; whether the crate parses
   untrusted input (if yes: fuzz target stood up at intake, SPEC-14).
5. **Determinism impact** — B.2 guardrails: no float on geometry paths, no
   HashMap iteration reaching output, no ambient time/RNG/env reads.
6. **Feature flags** — exact feature set enabled (unapproved features are a
   CI reject, ARCH-REQ-18).
7. **Pins** — exact version + checksum into `specs/dependencies-v0.1.toml`
   and `Cargo.lock` in the same commit.

## Intake-approved candidate set (B.1, v1.9 — candidates, not yet added)

zip · quick-xml (raw-event mode, DTD disabled, `expand_empty_elements=false`)
· rustybuzz · unicode-bidi · unicode-linebreak · unicode-script ·
unicode-segmentation · icu4x slices · skrifa / read-fonts · tiny-skia ·
slotmap · indexmap · sha2 · thiserror · serde + serde_json (report schema
emission only — **never** on model types, DM-REQ-15).

Deleted from v0.1 by the F2 amendment: the `image` crate (no pixel-decode
symbol linkable in tier-1 profiles; Phase-2 promotion list only,
MEDIA-REQ-4).

## Current baseline (verified 2026-07-24)

**Zero external dependencies.** `Cargo.lock` (committed, version 4) contains
exactly the 11 workspace crates and no third-party packages; every crate's
`Cargo.toml` declares no `[dependencies]` outside the workspace (enforced
shape-wise by `crates/xenon-core/tests/layer_check.rs`, which fails closed on
renamed keys). The CI skeleton builds with `--locked`, so an unreviewed
lockfile change fails the pipeline.

Consequences accepted while the baseline holds:

- No ZIP inflate in `xenon-opc` — the read path stops at the container
  inventory (EOCD scan + central-directory walk, IO-A5); part-content
  decompression lands with the `zip`/`miniz_oxide` intake.
- No `quick-xml` — `xenon-xml` currently ships only the pre-parse hardening
  guard (SEC-REQ-2 ceilings); the RawTree pull-parser wrapper lands with the
  quick-xml intake.
- No `sha2` — fixture SHA-256s in corpus manifests are verified by
  `tools/build_smoke_fixtures.ps1` at build time, not by engine tests.
- `cargo deny` itself is a tool intake (a cargo subcommand install) and is
  wired into CI only when sanctioned.
