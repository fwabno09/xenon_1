# Font intake 005 — DejaVu Sans (the Lucida Sans Unicode substitute, chosen for proportion as well as width)

Date: 2026-10-12. Process: same discipline as
`font-intake-001-carlito.md` / `font-intake-002-carlito-weights.md` /
`font-intake-003-croscore-substitutes.md` /
`font-intake-004-liberation-sans.md` (the font-asset analogue of
`docs/dependency-intake.md`) — SPEC-16 FONT-REQ-1/2, `specs/assets.lock`'s
own honesty rule, SPEC-21 (vendored assets carry licence records +
SHA-256 pins). Source sanction for this round: **no network fetch at
all**. The four files were copied from `C:\Windows\Fonts\` on the user's
own machine, at the user's own explicit direction in their own live
session — the candidate was named, the measurement that motivated it was
supplied in full before the question was put, the licence class was
stated, and the intake was approved against the two alternatives of
keeping Liberation Sans or reading the system font. Recorded this way,
not inferred from a general "keep improving fidelity" instruction, per
`font-intake-004`'s own standing rule for this series.

**Trigger:** `font-intake-004` routed `Lucida Sans Unicode` to Liberation
Sans as "the nearest bundled face", and said so honestly — its own doc
comment in `xenon_core::fonts::family_for_typeface` recorded the residual
and named the two ways out: *"Closing it needs either a Lucida-metric
face (no free one is known) or deliberate per-family advance
compensation."* The compensation went in first, as this family's `1.0905`
row in `typeface_width_scale_pct1000`. It helped and was not enough. The
face turned out to exist after all.

Three decks in this corpus set a theme's latin slot to Lucida Sans
Unicode — `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`,
`poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` and
`lo_sd_cshapes.pptx`. Between them they own **49 of the 3 383
ground-truth measurement points and 353.87 of the corpus's 1 646.05 total
blur: 21.5% of all remaining error from 1.4% of the slides.** Ten of the
49 were losing to LibreOffice, which does not substitute at all — it
reads the real `l_10646.ttf` off the same Windows box the ground truth
was exported on.

## Decision

**Accepted:** four files —
`DejaVuSans.ttf`, `DejaVuSans-Bold.ttf`, `DejaVuSans-Oblique.ttf`,
`DejaVuSans-BoldOblique.ttf` — vendored verbatim at
`crates/xenon-core/assets/fonts/dejavu-sans/`, with
`crates/xenon-core/assets/fonts/dejavu-sans/LICENSE.txt` alongside, and
`xenon_core::fonts::FontFamily::DejaVuSans` added as the **sixth** bundled
family (four static weights, matching all five existing families' own
complete-weight-set precedent).

**Family → typeface-substitution mapping:**

| Bundled family | Substitutes for       | Upstream project                    |
|-----------------|------------------------|--------------------------------------|
| DejaVu Sans     | Lucida Sans Unicode    | `https://dejavu-fonts.github.io/`   |

`Lucida Sans Unicode` is the **only** name that moves. The Arial block
(`Arial`, `Helvetica`, `Verdana`, `Arial Black`, `Tahoma`) is untouched
and stays on Liberation Sans, which is pinned by
`family_for_typeface_maps_lucida_sans_unicode_to_the_nearest_bundled_face`
so a later edit cannot quietly drag any of them along.

## Why a scalar could not have done it

This is the part worth recording, because the obvious cheaper answer had
already been tried and the reason it caps out is structural rather than a
matter of picking a better number.

A per-family width ratio corrects a **line's total width**. It cannot
touch the shape of a letter, so it is only ever right on average — and
the places it is wrong are exactly the places that matter, because a
line-break decision turns on one word's width, not on the paragraph's.

Measured over every character of slide text in the three decks that
author this family (12 762 characters, 86 distinct, weighted by how often
each actually occurs), against the real `l_10646.ttf`:

| substitute | best achievable scalar | RMS per-character advance error | worst single character |
|---|---|---|---|
| Liberation Sans | `1.0937` | **11.2%** | `J`, 75.6% off |
| Carlito | `1.2039` | 8.0% | `”`, 34.7% off |
| **DejaVu Sans** | **`0.9662`** | **5.7%** | `%`, 37.2% off |
| DejaVu Sans Condensed | `1.0742` | 5.7% | `%`, 37.2% off |

And the vertical half, which no width scalar reaches at all:

| | cap height (`H`) | x-height (`x`) | ascender (`l`) |
|---|---|---|---|
| **Lucida Sans Unicode** | **0.7227 em** | **0.5303** | **0.7710** |
| Liberation Sans | 0.6880 (−4.8%) | 0.5283 (−0.4%) | 0.7246 (−6.0%) |
| **DejaVu Sans** | **0.7290 (+0.9%)** | 0.5469 (+3.1%) | **0.7598 (−1.5%)** |

Liberation Sans is the better match on x-height alone; DejaVu Sans is the
better match on everything else, and decisively so on the two numbers
that set how large the text *looks*. On
`poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 34 that
showed up directly in the ink: PowerPoint's own export draws
`Rev. Dr. Robert Schuller` 34 px tall and 486 px wide, LibreOffice draws
it 34 × 486, and this engine drew it **31 × 497** — simultaneously too
small and too wide, which is precisely the signature a single scalar
cannot fix.

**DejaVu Sans Condensed measures identically** on both axes (it is the
same design, narrowed) and was not chosen: its scalar would have to be
`1.0742`, so the glyphs would be set narrow and then stretched apart,
where DejaVu Sans is set at very nearly its own natural width. Same error
on paper, more distortion in the picture.

## Accepted assets: DejaVu Sans (four static weights)

All four are DejaVu Sans **2.37** (`name` ID 5 reads `Version 2.37`),
vendor `DejaVu fonts team`, `OS/2.fsType` 0 — no embedding restriction —
read from the vendored bytes rather than assumed. Byte counts and SHA-256
pins are in `specs/assets.lock` under
`bundled-font-dejavu-sans-{regular,bold,italic,boldoblique}`.

| file | weight slot | bytes |
|---|---|---|
| `DejaVuSans.ttf` (sub-family `Book`) | Regular | 757 076 |
| `DejaVuSans-Bold.ttf` | Bold | 705 684 |
| `DejaVuSans-Oblique.ttf` | Italic | 635 416 |
| `DejaVuSans-BoldOblique.ttf` | Bold Italic | 643 292 |

**Licence: Bitstream Vera (with the Arev additions), permissive, and
compatible with this project's Apache-2.0 distribution.** No standalone
licence file ships beside the installed font, so
`crates/xenon-core/assets/fonts/dejavu-sans/LICENSE.txt` is constructed
from this exact family's own name-table records — `name` ID 0
(*"Copyright (c) 2003 by Bitstream, Inc. … Copyright (c) 2006 by Tavmjong
Bah … DejaVu changes are in public domain"*) and `name` ID 13, which
carries the full Bitstream Vera and Arev licence texts and is reproduced
verbatim and unaltered, with `name` ID 14's upstream licence URL recorded
alongside. This is the same name-table-derived construction
`font-intake-003` used for Tinos and `font-intake-004` for Liberation
Sans, and for the same reason.

Bitstream Vera reserves the names *Bitstream* and *Vera*. *DejaVu* is not
a reserved name, and these files are redistributed unmodified, so neither
reservation is engaged.

**The `Oblique` faces are obliques, not drawn italics, and that is the
nearer answer rather than a compromise.** Windows ships Lucida Sans
Unicode as a single `l_10646.ttf` with no italic companion, so PowerPoint
synthesises the slant itself. A drawn italic — which is what Liberation
Sans Italic gave these runs before — is a different design, not a slanted
one.

## Fidelity impact

Measured over **all 3 383 ground-truth points**, release build, every
point re-rendered:

- **3 359 byte-identical**, 24 changed — the reach is exactly the three
  decks that name the family, and nothing else moved at all. (The 49
  points split 34 / 14 / 1 across the three decks; `lo_sd_cshapes`'
  single point is the one that did not move, because its own Lucida
  references sit on shapes this engine does not set text in.)
- **Aggregate blur `-29.1267`.** Corpus total **1 646.05 → 1 616.92**.
- 22 of the 24 improved; 2 regressed, one of them by more than 0.5
  (`..._5864_s5` `3.705 → 4.698`, still 7.9 ahead of LibreOffice's
  12.553).
- Slides this engine loses to LibreOffice: **179 → 176**; slides it wins:
  **3 199 → 3 202**; total losing margin **39.22 → 30.44**, a 22% cut
  from one change.

Largest single moves:

| point | before | after | delta |
|---|---|---|---|
| `..._5864_s34` | 23.702 | 18.492 | `-5.210` |
| `GeomLec1_s12` | 14.699 | 11.297 | `-3.402` |
| `..._5864_s6` | 18.086 | 14.736 | `-3.350` |
| `GeomLec1_s13` | 15.737 | 13.080 | `-2.657` |
| `GeomLec1_s7` | 15.747 | 13.560 | `-2.188` |
| `GeomLec1_s8` | 10.109 | 8.185 | `-1.924` |

Three crossed past LibreOffice outright (`GeomLec1_s12`, `GeomLec1_s7`,
`..._5864_s14`) and **none** fell behind it that was not already.

`..._5864_s34` is the clearest reading of what changed: its body
paragraph now breaks line-for-line where PowerPoint breaks it
(`depends upon` / `the effectiveness of cultivation,`) where before it
fitted one extra word on the first line and carried the error down the
whole paragraph. That is the wrap failure the `11.2%` RMS figure
predicts and the `5.7%` one does not.

## Re-measured on the new family, not inherited

`xenon_core::fonts::authored_face_has_no_bold` keeps this family's **bold**
runs on the *regular* substitute face, mirroring PowerPoint's own
synthesis from the single file Windows ships. That rule was established
against Liberation Sans, and its own doc comment said it should be
expected to hold *"unless the substitute family changes"* — which is
exactly what this intake does. It was therefore re-run rather than
assumed: over the 49 points, selecting real DejaVu Sans Bold instead
costs **+51.329 blur** (324.747 → 376.075) across 16 changed slides, not
one of them improved. The rule stands, now on measured grounds twice.

The **faux-bold sweep** recorded in that same doc comment — six stroke
widths, all worse, linear through zero — was **not** re-run. Those rows
describe Liberation Sans, a face this arm no longer selects. They are
kept as the reason the question was closed, explicitly marked as no
longer a current measurement, and anyone reopening it must sweep again.

## Consequences retired / still open

**Retired.** `font-intake-004`'s "the residual is a width gap this engine
cannot close by substitution" is now out of date for this family and has
been rewritten in place rather than left to mislead. The gap was closable;
it just needed a different face.

**Still open, unchanged by this round.**

- **No Lucida-metric face is bundled, because none exists.** DejaVu Sans
  at 5.7% RMS is a smaller error, not a correct one, and this doc claims
  nothing more. Its `0.96620` residual correction stays in
  `typeface_width_scale_pct1000` — pointing *down*, unlike every other row
  there, because DejaVu Sans is slightly wider than Lucida where
  Liberation Sans was narrower. A test pins the direction.
- **The variable-font gap** `font-intake-003`/`-004` both name is
  untouched: this engine still has no axis-instancing support, and an
  `Arimo` arm still must not be added before that is closed.
- **System fonts are still not read.** The alternative of loading the real
  `l_10646.ttf` when the OS has it was put to the user alongside this
  intake and not taken: it would match PowerPoint exactly on this machine
  and make output machine-dependent, against the determinism this engine
  exists for. Vendoring keeps the render reproducible on a host that has
  no Lucida at all.
- **The Noto coverage set** and the normative FONT-A1 algorithm (fsType
  checks, cmap union index, SHA-256 FontSet fingerprint, fontmap_version
  governance) remain unimplemented; this round vendors and hashes files,
  as every round before it has.
