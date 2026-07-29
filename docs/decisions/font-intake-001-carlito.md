# Font intake 001 — Carlito Regular (the bundled engine-only FontSet's first file)

Date: 2026-07-29. Process: this is the font-asset analogue of
`docs/dependency-intake.md` (same discipline, applied to a vendored binary
asset rather than a crate) — SPEC-16 FONT-REQ-1/2, `specs/assets.lock`'s
own honesty rule ("a hash appears here only after the exact bytes were
fetched and hashed in this repo... NEVER replace pending with an invented
value"), SPEC-21 (vendored assets carry licence records + SHA-256 pins).
Network sanction for this round: a direct, user-authorized fetch from
`github.com/google/fonts` (a non-crates.io source — every dependency
intake to date has been crates.io-only; this is the first round outside
that window, done at the user's own explicit direction after seeing a
demo that used the same source).

**Trigger:** text rendering was completely blocked on "which font to
bundle" — every prior run touching the text-shaping pipeline (dep-intakes
004–007, the `Shaper`/`itemize`/`bidi`/linebreak modules) explicitly
flagged this as the one remaining decision before any glyph could reach a
pixel. `specs/spec16.tex`'s own FONT-REQ-1 already names the answer at
the policy level ("engine-only bundled metric-compatible set —
Carlito/Caladea-class + Noto coverage set") and FONT-REQ-2 names the exact
substitution pair (`Calibri -> Carlito`, `Cambria -> Caladea`) — this
round vendors the first concrete file of that already-decided policy
rather than inventing a new one (an earlier same-session demo used Arimo,
the Arial-substitute Chrome-OS-lineage family, before this spec text was
read closely; Arimo is not what FONT-REQ-1/2 actually name — Carlito is,
since Calibri, not Arial, has been PowerPoint's own default body font
since Office 2007).

## Decision

**Accepted:** `Carlito-Regular.ttf`, vendored verbatim at
`crates/xenon-core/assets/fonts/carlito/Carlito-Regular.ttf`, embedded via
`include_bytes!` in a new `xenon_core::fonts` module. `OFL.txt` (the
upstream licence file) vendored alongside it at the same path.

**Not adopted this round, explicitly deferred:**
- Carlito's own Bold/Italic/BoldItalic styles (four files exist upstream;
  only Regular is vendored — no style/weight matching exists in code yet
  regardless).
- Caladea (the Cambria-substitute serif half of FONT-REQ-1's own named
  pair) — no serif rendering path exists yet.
- The "+ Noto coverage set" and "extended mapping" FONT-REQ-1/2 also name
  — non-Latin script coverage and the full fontmap substitution table for
  every other authored typeface name.
- SPEC-16's own normative FONT-A1 construction algorithm in full: fsType
  licensing-bit checks before activation, cmap-format-4/12 union
  indexing, the SHA-256 FontSet fingerprint (LR-REQ-26), `fontmap_version`
  governance. This round vendors one file and reads it directly by path —
  there is no `FontSet` type, no fingerprint, no fsType gate. A real
  conformance-grade FontSet is a substantially larger ticket this round
  does not claim to discharge.
- Substitution-table *lookup*: `xenon-core`'s own text-run resolver (this
  same run, see `docs/PROGRESS.md`) uses Carlito for **every** shape's
  text regardless of its own authored `a:latin`/`a:ea`/`a:cs` typeface
  name — there is no name-matching step at all yet, honest and stated
  plainly rather than implied to be smarter than it is.

## Accepted asset: Carlito Regular

1. **Concern served:** SPEC-16 FONT-REQ-1's own named bundled family (the
   Calibri-substitute half); the one asset every text-shaping primitive
   landed this session (dep-intake-004's `Shaper` seam, `itemize`,
   `bidi`, the LR-A3 step 3 EMU conversion) has been waiting on to reach
   an actual pixel.
2. **Licence:** SIL Open Font License, Version 1.1 (`OFL-1.1`), vendored
   verbatim at `crates/xenon-core/assets/fonts/carlito/OFL.txt`. The OFL
   is explicitly designed to permit exactly this use (bundling,
   embedding, redistribution unmodified or modified) — "Copyright 2013
   The Carlito Project Authors (https://github.com/googlefonts/carlito),
   with Reserved Font Name \"Carlito\"" (the licence file's own first
   line, quoted verbatim here since `specs/assets.lock`'s own
   `licence_ref` field points back to the vendored file itself as the
   source of truth, not this note).
3. **Provenance:** fetched from `google/fonts`'s own `main` branch
   (`https://raw.githubusercontent.com/google/fonts/main/ofl/carlito/
   Carlito-Regular.ttf`), the same repository Google publishes every
   Google Fonts family from, including the Chrome-OS-lineage
   metric-compatible set SPEC-16 itself names. Upstream project:
   `https://github.com/googlefonts/carlito`.
4. **Determinism impact:** a static (non-variable) TTF — `skrifa`/
   `read-fonts` parse it identically on every run (the same crates
   already audited for determinism in dep-intake-004); no runtime
   generation, no variable-font axis resolution needed for this file.
   `include_bytes!` bakes the exact bytes into the compiled artifact —
   the same bytes, byte-for-byte, on every build from this commit,
   verifiable against the `sha256` pin below.
5. **Size:** 628,032 bytes (613 KiB), embedded directly in the `xenon-core`
   binary/library via `include_bytes!` — a real, recorded binary-size
   cost, not hidden. Bold/Italic/BoldItalic/Caladea would each add a
   similar amount; deferred (see above) partly for this reason, not only
   scope discipline.
6. **Pin:** SHA-256
   `f6418f708baede9789daef5d458c0f53d2a888af9820e8062934e504fedc6595`,
   recorded in `specs/assets.lock`'s own `bundled-font-carlito-regular`
   entry (same commit) — computed directly from the vendored file in this
   repo, not copied from anywhere else, per the lock file's own honesty
   rule.

## Consequences retired / still open

- `xenon-core` gains its first vendored binary asset and its first
  `assets/` directory.
- The "which font" blocker every text-pipeline run since dep-intake-004
  named is retired for a single-family, Regular-only, no-substitution-
  table first slice — real glyphs can now reach real pixels for the
  first time, see `docs/PROGRESS.md`'s own entry for what this session
  actually wires that vendoring into.
- Still open: Caladea, Carlito's own other three styles, the Noto
  coverage set, the full fontmap substitution table, the entire FONT-A1
  algorithm (fingerprinting, fsType, cmap union index), host-font
  discovery (`allow_host_fonts`, explicitly off by default per LR-REQ-24
  and not implemented at all here regardless).
