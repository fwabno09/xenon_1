# Font intake 002 — Carlito Bold/Italic/BoldItalic (the bundled family's remaining three static weights)

Date: 2026-07-31. Process: same discipline as `font-intake-001-carlito.md`
(the font-asset analogue of `docs/dependency-intake.md`) — SPEC-16
FONT-REQ-1/2, `specs/assets.lock`'s own honesty rule, SPEC-21 (vendored
assets carry licence records + SHA-256 pins). Network sanction for this
round: the same non-crates.io source already sanctioned for Regular
(`github.com/google/fonts`), extended to this family's remaining files
at the user's own explicit direction — presented as a multiple-choice
scope question ("Carlito Bold/Italic/BoldItalic" vs. "Caladea" vs. "full
Noto coverage set" vs. "all of the above"), and the narrowest option was
selected.

**Trigger:** `docs/decisions/font-intake-001-carlito.md`'s own "Not
adopted this round" section named Carlito's own Bold/Italic/BoldItalic
styles as the first, cheapest deferred item (same family, same already-
accepted licence, no new provenance question) — explicitly distinct from
Caladea (a different family) and the Noto coverage set (much larger
scope). Until this round, every bold/italic run rendered via a *faux*
transform on Regular's own outlines (a stroke-dilation for bold,
`FAUX_ITALIC_SKEW_KX`'s fixed 12-degree shear for italic,
`docs/PROGRESS.md`'s sixty-fourth run) — a documented, honest
approximation, not the real, hinted bold/italic glyph designs Carlito's
own upstream project actually ships.

## Decision

**Accepted:** `Carlito-Bold.ttf`, `Carlito-Italic.ttf`,
`Carlito-BoldItalic.ttf`, vendored verbatim alongside the already-
accepted `Carlito-Regular.ttf` at `crates/xenon-core/assets/fonts/
carlito/`, embedded via three new `include_bytes!` constants in
`xenon_core::fonts` (`CARLITO_BOLD`/`CARLITO_ITALIC`/
`CARLITO_BOLD_ITALIC`). `OFL.txt` is not re-vendored — the file already
present covers the whole family (one licence file per upstream project,
standard OFL practice; verified by reading the file's own first line,
which names "The Carlito Project Authors" generically, not a
per-style copyright).

A new function, `xenon_core::fonts::carlito_face(bold: bool, italic:
bool) -> &'static [u8]`, selects the matching real weight for a run's
own resolved bold/italic flags — always `Some` in effect (a plain 2x2
match, not an `Option`), since all four combinations now have a real
file. Wired into the render pipeline (`xenon_core::render::
text_run_to_glyph_run` / `xenon_raster::render::paint_glyph_run`, see
`docs/PROGRESS.md` for the exact commit) so a bold or italic run now
shapes and paints against the *real* selected weight instead of Regular
plus a faux transform; the faux-bold/faux-italic code paths
(`xenon_raster::glyph`'s shear, `xenon_raster::backend`'s bold-stroke
parameter) are *not* deleted — they remain the correct fallback for any
future bundled font family that does not ship a full weight set, but no
longer fire for Carlito specifically, since a real matching face is now
always found.

**Not adopted this round, still deferred (same list `font-intake-001`
already named, minus what this round closes):**
- Caladea (the Cambria-substitute serif half of FONT-REQ-1's own named
  pair) — no serif rendering path exists yet; a different family, a
  separate intake decision if pursued.
- The "+ Noto coverage set" FONT-REQ-1/2 also names — non-Latin script
  coverage.
- The full fontmap *substitution-table lookup* by authored `a:latin`/
  `a:ea`/`a:cs` typeface name — `xenon_layout::shape::
  resolve_font_bytes_stub` stays unconditionally `None`; this round adds
  weight selection *within* the one bundled family already in use, not
  family selection *across* multiple bundled families. A deck authored
  with e.g. `a:latin typeface="Times New Roman"` still renders in
  Carlito, exactly as before.
- SPEC-16's own normative FONT-A1 construction algorithm in full: fsType
  licensing-bit checks before activation, cmap-format-4/12 union
  indexing, the SHA-256 FontSet fingerprint (LR-REQ-26), `fontmap_version`
  governance. Four files are now read directly by path/selector; there
  is still no `FontSet` type, no fingerprint, no fsType gate.

## Accepted assets: Carlito Bold, Italic, Bold Italic

1. **Concern served:** SPEC-16 FONT-REQ-1's own named bundled family,
   completing its four conventional static styles — the same family
   `font-intake-001` already accepted, now with real (not faux)
   bold/italic rendering for every deck that authors `a:rPr@b`/`@i`.
2. **Licence:** SIL Open Font License, Version 1.1 (`OFL-1.1`), the same
   already-vendored file (`crates/xenon-core/assets/fonts/carlito/
   OFL.txt`) covers all four weights — confirmed by reading the file
   itself, which names the copyright/reserved-font-name generically for
   the "Carlito" family, not per individual style file.
3. **Provenance:** fetched from the same `google/fonts` `main` branch
   directory as Regular (`https://raw.githubusercontent.com/google/
   fonts/main/ofl/carlito/Carlito-{Bold,Italic,BoldItalic}.ttf`, fetched
   2026-07-31). Each downloaded file's own embedded `name` table records
   "Copyright 2013 The Carlito Project Authors
   (https://github.com/googlefonts/carlito)" plus its own correct style
   name (verified directly via `file`/binary inspection before vendoring,
   not assumed from the URL alone) — confirming genuine, correctly-named
   files, not a truncated or mismatched fetch.
4. **Determinism impact:** three more static (non-variable) TTFs,
   parsed identically on every run by the same already-audited
   `skrifa`/`read-fonts` crates (`dep-intake-004`); no runtime
   generation, no variable-font axis resolution. `include_bytes!` bakes
   the exact bytes into the compiled artifact, verifiable against the
   three new `specs/assets.lock` SHA-256 pins below.
5. **Size:** Bold 682,468 bytes (667 KiB), Italic 615,236 bytes
   (601 KiB), Bold Italic 808,508 bytes (790 KiB) — combined ~2.0 MiB
   added to the compiled artifact, on top of Regular's own 613 KiB
   (`font-intake-001` already flagged this exact cost as the main reason
   the other three weights were deferred that round; recorded here, not
   hidden).
6. **Pins:** SHA-256, each computed directly from the vendored file in
   this repo (not copied from anywhere else):
   - Bold: `bb5d20f79b82599ec72983597437373a80f2d2085fa91fc144fd74e876a594db`
   - Italic: `0b019225e58d702bfedcbd35c21696769f8ee115cb6343f84c2f240312450d1c`
   - Bold Italic: `b32928186c119599e03ca6a1ffc680fdcb7fac95772f4b95d989cf6cd3861517`

   Recorded in `specs/assets.lock`'s own three new `bundled-font-
   carlito-{bold,italic,bolditalic}` entries.

## Consequences retired / still open

- Carlito's own four conventional static weights are now all vendored —
  the "which styles" half of `font-intake-001`'s own deferred list is
  fully closed for this family.
- Every bold/italic run now paints against a real, hinted glyph design
  instead of a synthetic stroke/shear approximation, for the one bundled
  family this engine supports. The faux-transform code itself is kept
  (not deleted) as the correct fallback posture for any future,
  incompletely-weighted bundled font.
- Still open, same as `font-intake-001` already recorded: Caladea, the
  Noto coverage set, the full fontmap substitution table, the entire
  FONT-A1 algorithm (fingerprinting, fsType, cmap union index), host-font
  discovery (`allow_host_fonts`, off by default per LR-REQ-24).
