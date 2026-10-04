# Font intake 004 — Liberation Sans (the Arial/Helvetica metric substitute Arimo could not be)

Date: 2026-10-04. Process: same discipline as `font-intake-001-carlito.md`/
`font-intake-002-carlito-weights.md`/`font-intake-003-croscore-substitutes.md`
(the font-asset analogue of `docs/dependency-intake.md`) — SPEC-16
FONT-REQ-1/2, `specs/assets.lock`'s own honesty rule, SPEC-21 (vendored
assets carry licence records + SHA-256 pins). Source sanction for this
round: **no network fetch at all**. The four files were copied from
`C:\Windows\Fonts\` on the user's own machine, at the user's own explicit
direction in their own live session — the intake was named, the four
source paths given, the licence class stated, and the metric measurement
supplied, with the instruction that the intake is approved and not to be
re-litigated. Recorded this way, not inferred from a general "keep
improving fidelity" instruction, per this loop's own standing
verifiability norm.

**Trigger:** `font-intake-003`'s own "Not adopted this round" section
named Arial's missing substitute as "a real, load-bearing gap, not an
oversight", and the corpus has since made that gap the single largest
measurable one left. From the corpus-wide error attribution carried out
before this intake and supplied to it: **35.3% of all remaining fidelity
error (949 of 2,686 total blur) sits behind typeface names this engine
does not bundle**, and Arial alone accounts for 538.4 of it across 106
slides — the largest single block by a wide margin. (An independent
re-count made for this doc finds `Arial` authored in **99** of the 3,383
measurement points' own `ppt/slides/slideN.xml` parts; the remaining
handful of the 106 inherit it from a layout or master, which the
slide-part scan deliberately does not chase. Both numbers are recorded
rather than one being silently preferred.) Every one of those slides
renders in Carlito, which is **12.6% narrower than Arial** and carries a
different line box entirely, so the error is not a subtle hinting
difference: it is every advance and every baseline on the slide.

## Decision

**Accepted:** four files —
`LiberationSans-{Regular,Bold,Italic,BoldItalic}.ttf` — vendored verbatim
at `crates/xenon-core/assets/fonts/liberation-sans/`, with
`crates/xenon-core/assets/fonts/liberation-sans/OFL.txt` alongside, and
`xenon_core::fonts::FontFamily::LiberationSans` added as the fifth bundled
family (four static weights, matching all four existing families' own
complete-weight-set precedent).

**Family → typeface-substitution mapping:**

| Bundled family  | Substitutes for     | Upstream project                                      |
|------------------|----------------------|---------------------------------------------------------|
| Liberation Sans  | Arial / Helvetica    | `https://github.com/liberationfonts/liberation-fonts`  |

**Why Liberation Sans and not Arimo**, Arial's own Croscore pairing and
the family `font-intake-003` actually went looking for: that round's
blocker is unchanged and still real — `google/fonts`' own `ofl/arimo/`
ships only a variable font (`Arimo[wght].ttf`), and this engine has no
variable-font axis-instancing support anywhere. **This round does not
solve that blocker; it routes around it.** Liberation Sans is the same
Steve Matteson / Ascender Corporation Arial-metric design Arimo itself
derives from, and still publishes four separate static TTFs, so it
delivers the identical metric result without needing the instancing work
first. The variable-font gap stays open, and an `Arimo` arm still must not
be added before it is closed — `family_for_typeface`'s own doc comment
says so in those terms.

**`Helvetica` maps to the same family, by the table's own existing
convention.** Two arms already in that function pair a Microsoft name with
the older name whose metrics it was built to match — `Times New
Roman`/`Times` to Tinos, `Courier New`/`Courier` to Cousine — and
Arial/Helvetica is exactly that relationship (Arial was designed to
Helvetica's advance widths, which is why PDF's core-14 and every
PostScript interpreter substitute the two for each other). Mapping only
`Arial` would leave the function inconsistent with itself. **Stated
plainly: this arm moves no pixel of the current corpus, measured.**
`Helvetica` is named somewhere on the layout/master/theme chain of 6 of
the 3,383 measurement points (and in none of their own slide parts,
against `Arial`'s 99), and **none of those 6 renders changed** in the
full-corpus A/B below — no run on them actually resolves through that
name. So the arm is a consistency choice backed by the table's own
precedent, not a measured improvement, and is reported as such.

## Not adopted this round, still deferred

- **Changing the generic unrecognized-name fallback from Carlito to
  Liberation Sans — TRIED, MEASURED, AND REJECTED ON THE NUMBERS.** It was
  plausible in both directions: the corpus's single worst slide,
  `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 34, is
  Lucida Sans Unicode, where Carlito is 16.3% too narrow and an
  Arial-metric face only 9.5% too narrow — but the same default also
  catches serif and display families, where Liberation Sans is worse than
  Tinos. So it was built as its own variant and A/B'd over the full
  corpus rather than argued about.

  **Result: +28.031 blur — a regression.** Corpus total would go
  2536.986 → 2565.017, giving back 18% of everything this intake just
  won. 126 renders changed: **46 improved, 79 worsened**, 21 regressions
  above 0.5. The upside was real but narrow (`…GeomLec1_s13` 20.157 →
  10.722, the `lo_sd_slide-sections` family ≈ −2 each); the downside was
  larger and broader (`poi_customGeo_s34` 10.716 → 24.093, `_s35` 4.382 →
  17.097, `_s45` 3.276 → 13.719, `lo_oox_tdf139618_WordArtBitmapFill`
  13.877 → 18.687).

  The specific hypothesis about slide 34 was only half right: its blur did
  improve, 23.957 → 23.360 (−0.598), but its SSIM got *worse*, 0.6512 →
  0.6443, and it stays far behind LibreOffice's 18.077 / 0.6778. A 0.6
  gain on the worst slide does not pay for +28 across the corpus.

  The variant was therefore reverted and is not committed;
  `family_for_typeface` keeps `FontFamily::Carlito` as its default, with
  an inline comment saying so. Revisit only per-family (Lucida Sans
  Unicode on its own evidence, say), not by moving the blanket default.
- **`Arial Narrow` / `Helvetica Neue` and other prefix matches.** Both are
  separate designs with their own advance widths; routing them to an
  Arial-metric face would be a different, unmeasured claim. The exact-name
  boundary is pinned by its own test
  (`family_for_typeface_does_not_prefix_match_arial_narrow_or_helvetica_neue`).
- **Arimo**, same variable-font-only blocker as `font-intake-003`
  recorded. Unchanged.
- **The other unbundled families the same corpus measurement named**:
  Lucida Sans Unicode (22 slides, 276.4 blur), Verdana, Tahoma, Arial
  Black and the rest (~30 slides, ~134 blur). Each is its own intake
  question with its own licence and metric analysis; none is answered by
  this one.
- SPEC-16's own normative FONT-A1 construction algorithm in full — same
  still-open item all three prior font-intake rounds named.

## Accepted assets: Liberation Sans (four static weights)

1. **Concern served:** SPEC-16 FONT-REQ-1's bundled-family policy, applied
   to the one Office default typeface that still had no substitute at all.
   `family_for_typeface` now maps `Arial` and `Helvetica` to
   `FontFamily::LiberationSans` instead of letting both fall through to
   the generic Carlito default.
2. **Licence:** SIL Open Font License, Version 1.1 (`OFL-1.1`) — the same
   licence class as all four families this repo already vendors, and
   compatible with Apache-2.0 distribution. Confirmed by direct binary
   inspection of each of the four vendored files' own `name` table
   (hand-parsed from the raw sfnt structure, not assumed, and not read
   from any description of the files): nameID 13 reads verbatim *"Licensed
   under the SIL Open Font License, Version 1.1"* and nameID 14
   *"http://scripts.sil.org/OFL"* in all four. nameID 0 reads *"Digitized
   data copyright (c) 2010 Google Corporation. / Copyright (c) 2012 Red
   Hat, Inc."*; nameID 8/9 give vendor *Ascender Corporation* and designer
   *Steve Matteson*; nameID 5 gives *Version 2.1.5*. Liberation Sans
   declares **no Reserved Font Name**.

   `crates/xenon-core/assets/fonts/liberation-sans/OFL.txt` was
   **constructed, not fetched verbatim** — the same honestly-disclosed
   route `font-intake-003` took for Tinos, and for the same reason: no
   standalone licence file ships beside an installed font. Its header is
   those exact name-table records (copyright, licence statement, and the
   font's *own* declared `http://scripts.sil.org/OFL` URL, not a different
   one); its body is byte-identical to the standard OFL 1.1 text already
   vendored for Tinos, verified by diffing the two files' bodies after
   construction (`diff` reports no difference).
3. **Provenance:** copied from `C:\Windows\Fonts\LiberationSans-{Regular,
   Bold,Italic,BoldItalic}.ttf` on the user's own machine, 2026-10-04 — a
   local file copy, no network fetch, which is why the SHA-256 pins below
   matter more here than for a URL-sourced family: they are the only thing
   that makes "these exact bytes" reproducible for anyone else. Each
   vendored copy's hash was verified equal to its source file's own hash
   after copying. Upstream project, for anyone reproducing the set:
   `https://github.com/liberationfonts/liberation-fonts` (release 2.1.5).
4. **Metric identity with Arial — measured, not assumed, and twice:**
   - **Vertical metrics**: 2048 units per em, `hhea` ascender 1854,
     descender -434, lineGap 67. Real Monotype Arial
     (`C:\Windows\Fonts\arial.ttf`, the exact file PowerPoint rendered the
     ground-truth corpus with on this machine) declares the same four
     numbers. Carlito declares 2048/1950/-550/0 — a different line box,
     which is why Arial-in-Carlito mis-places baselines as well as
     mis-measuring advances.
   - **Advance widths**: summing per-character advances over an
     82-character pangram covering both ASCII cases and the digits gives
     **89,693 design units for Liberation Sans and 89,693 for Arial** —
     identical, not merely close. Carlito gives 78,428: **12.6% narrow**.
   Both measurements were taken twice by independent implementations — a
   hand-rolled sfnt `cmap`/`hmtx`/`head`/`hhea` walk outside the repo, and
   `skrifa` inside it — which agree exactly. Both are pinned as tests
   (`the_arial_substitute_carries_arials_own_vertical_metrics`,
   `the_arial_substitute_is_advance_identical_to_arial_over_a_pangram`,
   `every_liberation_sans_weight_carries_arials_own_vertical_metrics`), so
   a careless later re-pointing of the Arial arm fails loudly instead of
   silently regressing. Both were written **before** the implementation
   and observed to fail against it with exactly the Carlito numbers above.
5. **Embedding permissions:** `OS/2.fsType` is `0` (no restriction bits)
   in all four files, read from the vendored bytes themselves by this
   crate's own
   `read_fs_type_from_font_bytes_reads_the_real_installable_value_from_every_bundled_regular_face`
   test rather than asserted here. Worth recording as a contrast: real
   Monotype Arial's own `fsType` is `0x0008` (editable-embedding) —
   precisely the kind of restriction an engine-bundled set must not
   inherit, and an independent reason the substitute is the right artifact
   to ship even on a machine where Arial itself is present.
6. **Determinism impact:** four more static (non-variable) TTFs, parsed
   identically on every run by the same already-audited `skrifa`/
   `read-fonts` crates (`dep-intake-004`) all four existing families use.
   No runtime generation, no variable-font axis resolution — which is
   exactly why this family rather than Arimo. The FontSet face count rises
   from 16 to 20; Liberation Sans is **appended** to both
   `engine_bundled_candidates` and `FALLBACK_FAMILIES` rather than
   inserted, so every pre-existing face index and every already-measured
   coverage fallback (the Hebrew fixture's own Carlito→Tinos hop) is
   unchanged by construction, not merely by luck.
7. **Size:** 410,712 + 414,456 + 415,816 + 408,996 = **1,649,980 bytes
   (~1.57 MiB)** added to the compiled artifact, on top of Carlito's four
   weights (~2.6 MiB) and `font-intake-003`'s twelve (~3.62 MiB) — same
   "recorded here, not hidden" disclosure posture every prior round took
   for its own size cost.
8. **Pins:** SHA-256, each computed in this repo from the vendored file
   (and cross-checked against a fresh re-hash of the source file before
   this doc was written):
   - Liberation Sans Regular: `76d04c18ea243f426b7de1f3ad208e927008f961dc5945e5aad352d0dfde8ee8`
   - Liberation Sans Bold: `788abee4c806d660e8aee46689dd8540cd4bb98da03dcc9d171ce3efd99a9173`
   - Liberation Sans Italic: `e5bae5c4cde31f22142753855f4f8fb86da6ff39955ed3c0a11248b0d16948b0`
   - Liberation Sans Bold Italic: `698da70fc191cc5f33ad4d6d3fe830fe4624b898ea2e3169955928b7c491f1ee`

   Recorded in `specs/assets.lock`'s own four new
   `bundled-font-liberation-sans-{regular,bold,italic,bolditalic}`
   entries, which also carry the licence refs and the metric measurement
   above.

## Fidelity impact

Pinned here so the claim and the measurement cannot drift apart. The
metric is `blur_abs` = mean |gaussian_blur(ours, σ=2.0) −
gaussian_blur(PowerPoint, σ=2.0)| over the full 3,383-point ground-truth
corpus, A/B'd against this branch's own immediately preceding render.

**Measured**, on the binary built from the commit that added this file.
Full corpus, 3,383 of 3,383 points rendered and scored, binary
health-probed before and after the run:

| | blur sum | mean |
|---|---|---|
| before (`all_just`) | 2690.777 | 0.7954 |
| after  (`all_libsans`) | **2536.986** | **0.7499** |
| delta | **−153.791** | −0.0455 |

**−153.791 blur, −5.72% of all remaining corpus error, from one font.**
217 of the 3,383 renders changed; the other 3,166 are byte-identical, so
they contribute exactly zero to that delta and the changed-set delta *is*
the corpus delta. Within the changed set the error fell 1066.453 →
912.662, **−14.42%**. 209 of the 217 improved, 8 moved the wrong way.

The attribution is clean: **all 217 changed renders are slides that can
reach `Arial`** through their own slide part or their layout/master/theme
chain — zero changed renders fall outside that set. Of the 560 points that
can reach Arial, the 99 that name it in the slide part itself account for
−13.159 of the gain; the remaining −140.632 is on slides that inherit it
from a theme font scheme, which is where this corpus's big Arial decks
actually declare it.

Largest single gains: `poi_alterman_security_s19` 19.182 → 12.081
(−7.101), `_s18` 19.904 → 13.127 (−6.777), `_s16` 18.663 → 12.291
(−6.372), `poi_aptia_s3` 7.585 → 2.107 (−5.478), `poi_aptia_s8` 10.127 →
4.662 (−5.465).

**Four regressions above 0.5, and all four are the same effect, named
rather than written off**: `poi_alterman_security_s12` (+7.149),
`poi_alterman_security` slide 1 (+6.136), `poi_2411-Performance_Up_s35`
(+2.805), `poi_aptia` slide 1 (+1.200). None is a wrong glyph or a wrong
size — in each, a line that PowerPoint fits now wraps one word early
*because the advances are finally Arial-wide instead of Carlito-narrow*.
Measured on `poi_alterman_security` slide 12: its 40pt bold-italic title
line is **844.5 px** of text in an **844.8 px** box, so it fits real Arial
by 0.3 px and we land on the wrong side of that edge. Measured on
`poi_2411-Performance_Up_s35` by per-line ink extents against PowerPoint's
own export: the title matches at **402 px vs 402 px** and two body lines
at **750 vs 750** and **352 vs 353** — the glyph widths are right to
within a pixel — while one body line reads 737 against PowerPoint's 731
and is the one that wraps. So these four slides are evidence of a
remaining sub-pixel line-breaking discrepancy (plausibly pair kerning this
engine does not apply where PowerPoint does; the legacy `kern` table is
not the source — none of the measured strings has a pair in it — so GPOS
is the place to look), **not** evidence against the substitution. They are
worth their own ticket and are not fixed here.

The other four wrong-direction movements are negligible:
`poi_alterman_security_s23` +0.109,
`poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1_s10` +0.080,
`lo_sd_tdf106638` +0.004, `poi_aascu.org_hbcu_leadershipsummit_cooper__s14`
+0.001.

The corpus's worst slide,
`poi_aascu.org_workarea_downloadasset.aspx_id_5864_s34`, is **byte-identical
before and after** (same SHA-256) and did not move: 23.957 blur / 0.6512
SSIM, still behind LibreOffice's 18.077 / 0.6778. It inherits Lucida Sans
Unicode, which reaches the generic fallback this round deliberately did not
touch — see "Not adopted this round" above. Nothing here improves it, and
this doc does not claim otherwise.

## Consequences retired / still open

- All four of Office's most common default typefaces — Calibri, Times New
  Roman, Courier New, Cambria — plus **Arial**, the one the previous round
  had to leave behind, now have a real, metric-compatible open substitute
  vendored. `font-intake-003`'s own "Arial's own substitute does not" line
  is retired.
- `xenon_core::fonts::FontFamily` gains a fifth variant,
  `resolve_face` a fifth arm, `family_for_typeface` two more mapped names
  (eight total), `engine_bundled_candidates` and `FALLBACK_FAMILIES` a
  fifth family each — all appended, so no existing resolution changes.
- **Still open, and deliberately so**: the generic unrecognized-name
  fallback remains Carlito. See "Not adopted this round" above; it is the
  immediate next measurable step, not a distant one, and the one that
  stands to move the corpus's current worst slide.
- Still open, same as all three prior rounds recorded: the Noto coverage
  set, the full FONT-A1 algorithm (fingerprinting beyond what landed,
  cmap union index, `fontmap_version` governance), and Arimo specifically
  (variable-font-only upstream).
