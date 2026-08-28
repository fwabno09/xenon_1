# Font intake 004 — Noto Sans Hebrew Regular/Bold (the coverage set's first face, and the script-coverage fallback tier that reaches it)

Date: 2026-08-28. Process: same discipline as `font-intake-001-carlito.md`
through `font-intake-003-croscore-substitutes.md` (the font-asset analogue
of `docs/dependency-intake.md`) — SPEC-16 FONT-REQ-1/2, `specs/assets.lock`'s
own honesty rule, SPEC-21 (vendored assets carry licence records + SHA-256
pins). Network sanction for this round: the user's own task instruction for
this fixture named the fix directly — "either bundle a font with Hebrew
coverage and route missing-script runs to it, or make
`crate::fonts::host_face` fall back by script/codepoint coverage" — and
this round takes the first, bundled option (see "Decision" for why),
which that instruction's own wording sanctions fetching a Hebrew-coverage
font for. Recorded per this loop's standing verifiability norm, same as
`font-intake-003`'s own sanction paragraph.

**Trigger:** `Test_Examples/pptx/lo_oox_tdf125085_WordArtFontTheme.pptx`
slide 1 authors two pure-Hebrew 36pt runs (`מדינת` / `ישראל`, `a:rPr
lang="he-IL"`, green `00B050`, RTL paragraphs) with no explicit typeface,
so the theme minor font resolves through `family_for_typeface` to Carlito
— which has **zero** Hebrew `cmap` coverage. Real PowerPoint (the
pixel-diff ground truth export at `PPTX_PNG's/
lo_oox_tdf125085_WordArtFontTheme/slide1.png`) paints Hebrew letterforms;
this engine painted ten `.notdef` boxes. The gap predates the WordArt
preset text warp (`fidelity/wordart-warp`) but that branch made it the
fixture's dominant error: the warp now correctly scales the text block to
fill the shape box, so the same wrong glyphs paint at the right, much
larger size (the fixture's blur metric moved 3.561 → 4.637 *because* the
geometry got more correct — more correct-sized wrong ink). The host-font
path (`XENON_HOST_FONTS=1`) does not rescue it either: `host_face`
matches by family name only, the deck names no Hebrew-capable family, and
real Calibri itself has no Hebrew coverage.

## Decision

**Accepted:** two files — `NotoSansHebrew-{Regular,Bold}.ttf` (hinted
static instances, upstream version string `Version 3.001; ttfautohint
(v1.8.4.7-5d5b)`, 26,860 bytes each) — vendored verbatim at
`crates/xenon-core/assets/fonts/noto-sans-hebrew/`, plus the upstream
project's own `OFL.txt` alongside. SHA-256 pins in `specs/assets.lock`
(`bundled-font-noto-sans-hebrew-{regular,bold}`), byte-count + SHA-256 +
sfnt-magic pinned again by `xenon_core::fonts`' own tests, matching every
prior intake's double-pinning.

**This is FONT-REQ-1's "plus Noto coverage set", started — deliberately
one script deep, and deliberately NOT a fifth `FontFamily`.** The four
Croscore families answer "which bundled face substitutes for this
authored typeface *name*"; this face answers "which bundled face can
paint this run's actual *codepoints* when the name-resolved face maps
them to `.notdef`". It is therefore reached only through a new,
dedicated seam — `xenon_core::fonts::coverage_fallback_face`, landed in
the same commit — never through `family_for_typeface` (no authored name
maps to it, and none should: Noto Sans Hebrew is metric-compatible with
nothing this engine substitutes for).

**The routing rule, stated fully** (`coverage_fallback_face`'s own doc
comment is the authoritative copy):

- `crate::render::run_font_bytes` — both of its callers, the
  measure/wrap path (`resolve_run_font`) and the paint path
  (`text_run_to_glyph_run`), now pass the run's own text — performs one
  final coverage check on whichever face name resolution selected (host
  tier and bundled substitution alike).
- If that face maps every non-exempt character of the run (whitespace,
  controls, and common zero-width/directional format characters are
  exempt — see `is_coverage_exempt`), nothing changes: every Latin run
  in every existing fixture takes this early return.
- Otherwise, if Noto Sans Hebrew maps **every** non-exempt character of
  the run, the whole run swaps to it (Bold for a bold run, Regular
  otherwise). All-or-nothing, never a per-character mix: mixing faces
  within one run needs real per-script run itemization (LR-REQ-28 step
  5's general machinery), which this slice does not build.
- Otherwise the run keeps its name-resolved face and degrades exactly as
  before this round — `.notdef` boxes, never something new and worse.

**Companion fix, discovered by this round's own pixel verification, not
planned**: with real Hebrew letterforms painting for the first time, the
fixture rendered **mirrored** — mem leftmost on line 1 where the real
PowerPoint export puts it rightmost (checked programmatically, not by
eye: lamed's ascender, the only ascender in `ישראל`, sits at the *left*
end of the export's line 2, x[75..83] of ink span x[75..302], and sat at
the *right* end of the pre-fix render). Root cause:
`xenon_layout::shape::RustybuzzShaper` forced
`Direction::LeftToRight` on every run since its first landing — painting
RTL runs in logical order — and every RTL script was invisible to that
bug for as long as it shaped to Carlito's `.notdef` boxes, because a
reversed row of identical boxes is the same row. The fix
(`run_is_uniformly_rtl`, same commit): a run shapes RTL **iff** it
contains at least one strongly-RTL character (bidi class `R`/`AL`) and
nothing outside `WS`/`B`/`S`/`BN`/`NSM` — all-or-nothing per buffer,
same posture as the coverage swap and for the same reason (shaping a
mixed run wholesale-RTL would reverse its embedded LTR/digit stretches;
proper per-level sub-run shaping is LR-A3 step 2's still-open
itemization work, for which `xenon_layout::bidi::itemize_by_bidi_level`
already computes levels that nothing yet routes into the shaper).
rustybuzz's RTL output is already reversed into visual order, so every
sequential-paint call site stays correct unchanged and total advance —
hence measurement, wrapping, right-alignment — is unaffected.

**Why the bundled option and not the `host_face` option the task also
offered**: a host-side coverage fallback would fix this fixture only
under `XENON_HOST_FONTS=1`, would make the chosen face depend on
whatever fonts the machine happens to have installed (exactly the
LR-INV-2 determinism trade `host_fonts_enabled`'s doc comment documents
as the reason that tier is permanently opt-in), and would leave the
default/conformance path — the one the fixture fidelity sweep actually
measures — painting boxes forever. The bundled face fixes both paths at
once: on the default path it is deterministic bundled bytes like any
Croscore face; on the host path the swap is *from* a host face *to* a
bundled one, which narrows host variance rather than widening it.

## Not adopted this round, still deferred

- **The rest of the Noto coverage set** (Arabic, CJK, Devanagari,
  Dingbats/Symbols — `fix/bullet-buFont-tofu`'s U+272D case named the
  Dingbats gap explicitly — and every other script). Same
  fixture-driven growth rule as every table in this codebase: one more
  confirmed, pixel-diffed case at a time, each adding its own vendored
  face + `assets.lock` pins + a `coverage_fallback_face` candidate,
  never a speculative bulk vendoring. The candidate list inside
  `coverage_fallback_face` is where the next script slots in.
- **Per-script run itemization** (splitting one mixed-script run into
  same-script sub-runs before shaping — LR-REQ-28 step 5 / LR-REQ-29's
  ranked scorer in general form). Until it exists, a mixed Hebrew+Latin
  *single run* still paints boxes for its Hebrew half (the coverage face
  has no Latin letters, so all-or-nothing declines the swap). The
  fixture's runs are pure-Hebrew, as is typical of real RTL authoring
  (PowerPoint itself splits runs at script boundaries in practice), so
  this remainder is real but narrow.
- **Hebrew italic** — upstream publishes no italic instance at all
  (nine upright weights, nothing else; Hebrew has no italic tradition).
  An italic Hebrew run keeps its weight and drops its slant. Not a gap
  to fill later; a fact about the script recorded so nobody goes
  looking.
- **Light/other weights of Noto Sans Hebrew** — only Regular/Bold are
  vendored, matching the engine's own two-value bold axis. A `sz`-aware
  optical-weight choice has no seam to plug into anyway.

## Accepted assets: Noto Sans Hebrew Regular, Bold

| file | bytes | sha256 |
|------|-------|--------|
| `NotoSansHebrew-Regular.ttf` | 26,860 | `cdefaf8efd47045f6820928eba84db5bed7557539328952b5f828315485e02ee` |
| `NotoSansHebrew-Bold.ttf` | 26,860 | `da9226e886c245a7e11673c24dec82bded64d8574c1e1f03983bf89297d2aaa8` |

(The equal byte counts are a genuine coincidence of the upstream build,
not a copy — the fonts.rs pin test asserts the two byte sequences differ,
precisely because a length check alone could not catch a double-copied
Regular here.)

- **Source**: `https://raw.githubusercontent.com/notofonts/
  notofonts.github.io/main/fonts/NotoSansHebrew/hinted/ttf/` — the Noto
  project's own official built-font distribution repository (upstream
  project `https://github.com/notofonts/hebrew`), fetched 2026-08-28.
  **Why not `google/fonts`, the source all three prior intakes used**:
  its `ofl/notosanshebrew/` directory ships only a variable font
  (`NotoSansHebrew[wdth,wght].ttf` — confirmed by listing the directory
  via the GitHub contents API, 2026-08-28, same method `font-intake-003`
  used for Arimo), and this engine has no variable-font axis-instancing
  support — the exact blocker already recorded for Arimo. Unlike Arimo,
  the Noto project publishes real static instances at its own
  distribution point, so no engine work is needed — but the new source
  is recorded here and in `assets.lock` as a deliberate, sanctioned
  second font source, not silent drift.
- **Licence**: SIL OFL-1.1 (`licence_spdx = "OFL-1.1"`), same licence
  family as all sixteen Croscore files. `OFL.txt` vendored verbatim from
  the upstream project repo (its copyright line says 2022; the binaries'
  own embedded copyright strings say 2024 — both recorded honestly in
  `assets.lock`; the licence terms are identical OFL-1.1 either way).
  No reserved-font-name conflict: this engine does not modify or rename
  the fonts.
- **Embedding rights**: `OS/2.fsType = 0x0000` (installable, no
  restriction) in both files, read from the real bytes.
- **Coverage facts, verified against the vendored bytes' own `cmap`**
  (pinned by fonts.rs tests): full Hebrew block coverage including
  points/nikkud (the fixture's own strings map entirely to real glyphs,
  147 mapped codepoints per face); **no** Latin letters, **no** ASCII
  digits — which is what forces, and justifies, the all-or-nothing swap
  rule above.

## Determinism impact

None on the default path's guarantees, by construction: both reachable
fallback faces are `include_bytes!`-bundled, so LR-INV-2's byte-identical
output across machines holds exactly as before — the *outputs change*
versus the previous release of this engine (Hebrew runs gain real
letterforms; that is the point), but they change identically everywhere.
The coverage decision itself is a pure function of the run's own text and
the selected face's own bundled/indexed bytes — no environment, no
time, no filesystem. FONT-REQ-1(b)'s canonical `engine-only` conformance
FontSet (`FontSet::default_engine_only`) is deliberately untouched this
round: `coverage_fallback_face` is a render-path seam, not a `FontSet`
member, so the LR-REQ-26 fingerprint of the existing sixteen-face set is
unchanged — folding coverage faces into `FontSet`/FONT-A1 properly
belongs to the still-open normative-FONT-A1 work, not to this slice.

## Consequences retired / still open

- **Retired**: the fixture's dominant error. Verified against the real
  PowerPoint export both on this branch alone (boxes → Hebrew
  letterforms at the nominal 36pt layout, lamed's ascender leftmost
  matching the export) and merged with `fidelity/wordart-warp` via a
  throwaway local merge (clean code merge; only the PROGRESS.md run
  entries conflicted). Measured ladder, one identically-computed
  Gaussian-blur (σ=2 grayscale, mean abs) diff score plus supporting
  stats, all against the export at 907×605: master baseline blur 3.516
  (ink bbox x[182..299] y[89..178], 2.514% pixels >20, mean abs 3.636);
  warp-only blur **4.472** (bbox x[78..297] y[84..274] — reproducing
  the warp round's own reported ink bbox exactly, so the baseline is
  the genuine article; 3.476%, 4.923); warp+this-fix blur **3.604**
  (bbox x[78..299] y[114..278], 2.619%, 3.880). The warp branch's
  regression on this fixture is more than repaid; the residual diff is
  the coverage face's own letterform design vs. whatever Hebrew face
  PowerPoint's fallback picked, plus a vertical placement difference
  (render ink starts y=114 vs. the export's y=75) that is warp
  vertical-extent territory, not font territory. A Latin control
  (`poi_alterman_security.pptx` slide 1) renders **byte-identical** to
  master on this branch — the new tier is a proven no-op for covered
  runs.
- **Retired**: "the Noto coverage set is entirely absent" — every prior
  intake's still-open list carried it; it is now one script deep with a
  real routing seam to grow along.
- **Still open**: everything in "Not adopted this round" above; the
  `xenon_layout::shape::resolve_font_bytes_stub` seam (untouched); the
  stale trailing claim inside `assets.lock`'s `bundled-fonts` entry that
  typeface selection is "not yet wired into rendering" (long since wired,
  `font-intake-003`'s own follow-up — left uncorrected there this round
  to keep this change's `assets.lock` edit surface minimal; noted here so
  the staleness is on record).
