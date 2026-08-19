# Font intake 004 — corpus-driven Latin substitute audit (null result: zero new families vendored)

Date: 2026-08-19. Process: same discipline as `font-intake-001-carlito.md`/
`font-intake-002-carlito-weights.md`/`font-intake-003-croscore-substitutes.md`
(the font-asset analogue of `docs/dependency-intake.md`) — SPEC-16
FONT-REQ-1/2, `specs/assets.lock`'s own honesty rule, SPEC-21 (vendored
assets carry licence records + SHA-256 pins). Unlike the three prior
rounds, **this round adds zero new font files** — it is filed as a decision
doc anyway because the audit itself is real, load-bearing work: it
independently re-verifies `font-intake-003`'s own "Arimo not adopted"
finding against the live upstream source rather than assuming it's still
true, and closes off several other superficially-plausible candidates with
real evidence rather than leaving them as unexamined temptations for a
future round. No live user chat session was available this round to ask
authorization questions of; nothing here required one, since nothing was
fetched or vendored.

**Trigger:** a corpus-driven audit — tally every `a:latin`/`a:ea`/`a:cs`
typeface actually authored across all 135 fixtures in `Test_Examples/pptx/`
(slide/slideLayout/slideMaster/theme XML parts), find which named families
`family_for_typeface` has no substitute for today, and check each one
against a real, current (fetched today, not recalled from training data)
look at `github.com/google/fonts` for a genuinely OFL/Apache-2.0,
metrically-compatible, statically-filed substitute — the same class of
substitute Carlito/Tinos/Cousine/Caladea already are.

## Method: the corpus tally

A one-off script (not committed — this is analysis tooling, not engine
code) unzipped all 135 `.pptx` fixtures and regex-matched
`<a:latin typeface="...">`/`<a:ea .../>`/`<a:cs .../>` across every
`ppt/slides/slide*.xml`, `ppt/slideLayouts/*.xml`, `ppt/slideMasters/*.xml`,
and `ppt/theme/*.xml` part. `poi_Divino_Revelado.pptx` could not be opened
as a zip archive at all (`File is not a zip file`) and contributed nothing
to the tally — this is the same fixture Part 2 of this round's own task
independently investigates (still genuinely unobtainable; see
`docs/PROGRESS.md`'s own Part-2 flag entry for this round).

**Full tally, typefaces already covered by `family_for_typeface` excluded**
(Calibri/Calibri Light → Carlito already; Times New Roman/Times → Tinos
already; Courier New/Courier → Cousine already; Cambria/Cambria Math →
Caladea already), sorted by occurrence count, non-Latin-script names
grouped separately at the bottom:

| Typeface (as authored) | Occurrences | Fixtures | Verified outcome |
|---|---|---|---|
| Arial (+ Arial Black/Narrow/Bold, "arial") | 2,154+ | 43 | **Real Croscore substitute exists (Arimo) — blocked, see below** |
| DejaVu Sans | 284 | 7 | Disqualified: wrong licence, not on Google Fonts |
| Verdana | 104 | 7 | No genuine metric-compatible Google Fonts substitute found |
| Segoe UI (+ Segoe UI Light, "Segoe") | 65 | ~6 | No genuine metric-compatible Google Fonts substitute found |
| Swiss 72 1 BT | 149 | 1 | Obscure commercial font, no known open substitute |
| Expert Sans Regular (+ Light/Extra Light) | 158 | 3 | Obscure commercial font, no known open substitute |
| Graphik (+ Semibold) | 117 | 1 | Commercial branding font, no known open substitute |
| Consolas | 16 | 3 | No genuine metric-compatible Google Fonts substitute found |
| Century Gothic | 6 | 3 | No genuine metric-compatible Google Fonts substitute found |
| Garamond | 10 | 3 | Not a single well-defined metric target, no verified clone |
| Palatino Linotype | 29 | 1 | No genuine metric-compatible Google Fonts substitute found |
| Gill Sans MT (+ Gill Sans) | 28 | 1 | No genuine metric-compatible Google Fonts substitute found |
| Lucida Sans Unicode | 23 | 3 | No genuine metric-compatible Google Fonts substitute found |
| Myriad Pro | 23 | 1 | No genuine metric-compatible Google Fonts substitute found |
| Tahoma | 16 | 1 | No genuine metric-compatible Google Fonts substitute found |
| Franklin Gothic Medium/Book | 4 | 2 | No genuine metric-compatible Google Fonts substitute found |
| Helvetica / Helvetica Neue (+ Medium) | 20 | 2 | Not Arial; Arimo not claimed compatible with Helvetica either |
| Arial Bold (explicit, distinct entry) | 9 | 1 | Same Arimo blocker as Arial |
| Script MT Bold, GT Sectra Fine Rg, Levenim MT,
  Roboto (Light), Source Sans Pro, Open Sans,
  Labil Grotesk (50/Office), Novecento Book,
  Krona One, Informal Roman, Algerian, Andale Mono,
  Bradley Hand ITC, Monaco, Corbel, Candara | ≤34 each | 1 each | One-off/low-count fixtures; no systematic case for any of these |
| **Noto Sans** | 866 | 1 (`lo_sd_slide-section-test.pptx`) | **Real family, real OFL Google Fonts hosting — blocked, see below** |
| ＭＳ Ｐゴシック, MS Mincho, MS Gothic, MS PGothic,
  SimSun, 宋体, 黑体, STCaiyun, Microsoft YaHei,
  ヒラギノ角ゴ (ProN W6/W3, Pro W3), Noto Serif CJK TC | 470+ | ~10 | **CJK — explicitly out of scope per this round's own task** |
| Levenim MT, Gisha, Noto Serif Hebrew | 27 | ~2 | **Hebrew — explicitly out of scope per this round's own task** |

Georgia and Comic Sans MS — both named as illustrative *possible* examples
in this round's own task briefing — **do not appear anywhere in this
corpus** (confirmed by a case-insensitive re-check of the full tally
output, not just absence from the table above). Gelasio and Comic Neue are
therefore not evaluated as fetch candidates at all: there is no fixture
either would improve, and fetching a font no fixture calls for would be
scope creep with no verifiable payoff, the same discipline
`family_for_typeface`'s own doc comment already applies to Arial ("a
deliberate, named fallback, not a gap waiting to be filled in casually").

## The one real candidate: Arial → Arimo (still blocked, re-verified today)

`font-intake-003-croscore-substitutes.md` already found, on 2026-08-03,
that `google/fonts`' own `ofl/arimo/` directory ships only a variable font
(`Arimo[wght].ttf`, `Arimo-Italic[wght].ttf`) with no static
Regular/Bold/Italic/BoldItalic files, and that this engine's font pipeline
has no variable-font axis-instancing support to consume one even if
vendored. **This round re-fetched that same directory listing live today
(2026-08-19, `https://api.github.com/repos/google/fonts/contents/ofl/arimo`)
rather than trusting the sixteen-day-old prior finding, and confirms
nothing has changed**: still exactly
`Arimo-Italic[wght].ttf`/`Arimo[wght].ttf`/`DESCRIPTION.en_us.html`/
`METADATA.pb`/`OFL.txt`/`config.yaml`, still no static per-weight file.
Cross-checked against `en.wikipedia.org/wiki/Croscore_fonts`, which
confirms Arimo is genuinely the Arial-substitute half of the same
Google-commissioned, Apache-2.0/OFL, metric-compatible Croscore/Crosextra
set Carlito/Tinos/Cousine/Caladea already come from — so this is a real,
qualifying candidate on every axis *except* the one that actually blocks
it. The blocker is unchanged, independently re-confirmed, and is not a
scope choice this round is declining to revisit — it is a genuine upstream
publication fact this round has no ability to change. Vendoring the
variable file and reading it at a fixed `wght` instance remains exactly
the kind of new, unreviewed engine work (`fontations`/`skrifa`
variation-axis instancing, plus a fresh EMU-determinism question about
whether that resolution is stable across `skrifa` versions) `font-intake-003`
already correctly scoped out of an asset-intake decision — this round does
not attempt it either, for the same reason, and it is explicitly outside
what this round's own task briefing authorized ("following the exact
pattern already used for the 4 existing families" — the existing pattern
is `include_bytes!` over a static file; there is no static file to include).

## The second real candidate: literal Noto Sans (also blocked, newly found)

One fixture (`lo_sd_slide-section-test.pptx`) authors `a:latin
typeface="Noto Sans"` directly — not asking for a *substitute*, since Noto
Sans is itself a real, genuinely OFL-licensed, genuinely Google-Fonts-hosted
family (`fonts.google.com/noto/specimen/Noto+Sans`). This is a
categorically different case from every other row in the table above: no
metric-compatibility judgment call is needed at all, since the deck asks
for this exact font by name. On inspection, though, the actual authored
runs that carry this typeface and also carry real visible text
(`<a:t>` content) are single ASCII digit characters ("1"/"2"/"3") used as
slide-number badges — every other `a:latin typeface="Noto Sans"` occurrence
in this fixture sits on an `<a:endParaRPr>` (an empty paragraph's own
end-of-run style marker, never painted) rather than a real run, so the
practical visual impact of having real Noto Sans bytes available, versus
today's Carlito fallback, is a handful of single-digit glyphs on one
fixture — genuinely minor, disclosed as such rather than oversold.

**Also blocked, on the identical constraint as Arimo**: a live check of
`https://api.github.com/repos/google/fonts/contents/ofl/notosans` today
(2026-08-19) shows exactly `NotoSans-Italic[wdth,wght].ttf`/
`NotoSans[wdth,wght].ttf` plus metadata/licence files — variable-font-only,
no static per-weight file, same as Arimo and (checked for completeness,
though no fixture needs it) Gelasio (`ofl/gelasio/` — also
`Gelasio[wght].ttf`/`Gelasio-Italic[wght].ttf` only). Google Fonts appears
to have moved its own newer/actively-maintained families to variable-only
publication broadly, not as an isolated Arimo-specific gap — a real trend
this round observed directly rather than inferred. The same
"no variable-font instancing support in this engine's pipeline" blocker
that stops Arimo stops this too, and for the same reason this round does
not build that support to unblock either one.

## Disqualified on licence/source grounds: DejaVu Sans

DejaVu Sans is the one candidate multiple independent web sources describe
as "metrically compatible with Verdana" (7 fixtures in this corpus name
Verdana, the highest-count uncovered family after Arial). Checked directly
rather than accepted from search-result phrasing: `fonts.google.com/specimen/DejaVu+Sans`
returns HTTP 404 — **DejaVu Sans is not hosted on Google Fonts at all**; it
is an independent project distributed from `dejavu-fonts.github.io`, under
the Bitstream Vera License plus public-domain additions, not OFL-1.1 or
Apache-2.0. This round's own task briefing requires the substitute be
"AVAILABLE FROM GOOGLE FONTS specifically (the same source/license class as
the already-authorized Carlito)" — DejaVu Sans fails both the source and
the licence-class test, so it is not adopted regardless of whatever
metric-compatibility merit the "similar to Verdana" claim might have on its
own (a claim this round also did not find a rigorous, glyph-by-glyph
citation for, as distinct from "both are humanist screen-optimized sans
fonts that look alike" — a real but different, weaker claim than the
Croscore family's own engineered-to-match design brief).

## Disqualified for want of a genuine metric-compatible substitute: Verdana, Segoe UI, Century Gothic, Consolas, Tahoma, Garamond, Palatino Linotype, Gill Sans MT, Lucida Sans Unicode, Myriad Pro, Franklin Gothic

Checked each of Verdana, Segoe UI, and Century Gothic (the three
highest-count remaining families after Arial/DejaVu/Noto) via direct web
search rather than recollection. None returned a family that is (a) hosted
on Google Fonts, (b) OFL/Apache-2.0 licensed, and (c) actually engineered
as a metric clone of the named commercial font, the way Carlito/Tinos/
Cousine/Caladea/Arimo were:
- **Segoe UI**: no Google Fonts candidate at all. The closest real
  metric-compatible effort is Microsoft's own **Selawik**
  (`github.com/microsoft/Selawik`) — not on Google Fonts, and reported
  even by its own advocates as not matching Segoe UI's kerning exactly.
  Fails the source requirement outright.
- **Verdana**: only DejaVu Sans (see above, disqualified) and generic
  "looks similar" suggestions (Open Sans) came up — Open Sans was never
  designed as a Verdana metric clone, just another neutral, legible
  screen-oriented sans; adopting it as a "substitute" would be an
  unverifiable visual judgment call, not the kind of engineered
  compatibility claim this round's own bar requires.
- **Century Gothic**: search results (Spartan, Montserrat, Questrial,
  Didact Gothic) are all "fonts that look geometric and similar," not fonts
  built to match Century Gothic's own per-glyph advance widths. None of the
  four is described anywhere as a metric clone the way Croscore fonts are
  described relative to their MS-core-font targets.

The remaining lower-count families (Consolas, Tahoma, Garamond, Palatino
Linotype, Gill Sans MT, Lucida Sans Unicode, Myriad Pro, Franklin Gothic —
each 1-3 fixtures) were not individually web-searched given this pattern
and their low fixture counts; nothing found while researching the top three
suggested a Google-commissioned metric-compatible programme reaches any of
them either (the entire known set is the five Croscore/Crosextra families
plus Gelasio, all already accounted for above). If a future round finds
real evidence otherwise for one of these specifically, that is new
information this round did not have, not a contradiction of this round's
own more limited claim.

## Decision

**Accepted:** nothing. Zero new font files fetched, zero new
`include_bytes!` constants, zero `family_for_typeface` match arms added,
zero `specs/assets.lock` entries added. `crates/xenon-core/src/fonts.rs`
is unmodified except for one new doc-comment cross-reference (see below).

**Not adopted, with real, individually-checked reasons for each**: Arial
(Arimo — variable-font-only upstream, re-confirmed live), literal Noto Sans
(also variable-font-only upstream, newly found), DejaVu Sans for Verdana
(wrong licence, not on Google Fonts), and Segoe UI/Century Gothic/Verdana's
other suggested substitutes (none is a genuine engineered metric clone
hosted under OFL/Apache-2.0 on Google Fonts).

**One small code change made anyway**: `family_for_typeface`'s own doc
comment (`crates/xenon-core/src/fonts.rs`) gets one new sentence
cross-referencing this audit next to its existing Arial/Arimo discussion,
so a future reader hitting the same "why not just add Arimo" question finds
the re-verification immediately rather than re-doing this whole audit from
scratch believing `font-intake-003`'s finding might be stale.

## Consequences retired / still open

- The "which other font families does this corpus actually need" question
  is now answered with a real, corpus-wide, todays-date-verified tally —
  not a guess at what a corpus "probably" contains. Future rounds do not
  need to re-tally from scratch; they should re-run the same kind of live
  upstream check before trusting this round's "still blocked" findings if
  much time has passed, the same discipline this round applied to
  `font-intake-003`'s own prior finding.
- **Still fully open, unchanged by this round**: variable-font
  axis-instancing support does not exist anywhere in this engine's font
  pipeline. Until it does, Arial (2,154 occurrences, 43 of 135 fixtures —
  the single largest uncovered typeface by a wide margin) has no bundled
  substitute at all and falls back to Carlito, exactly as
  `family_for_typeface`'s own doc comment already discloses. This is the
  single highest-value piece of remaining font work in this engine, and it
  is blocked on an engine capability gap, not a licensing or sourcing one —
  worth a human's attention as its own, separately-scoped ticket (see
  `docs/PROGRESS.md`'s own flag entry for this round).
- CJK and Hebrew script coverage (≈480 occurrences combined across ~12
  fixtures) remains completely out of scope, per this round's own explicit
  task boundary — left as a documented floor, not attempted, not estimated,
  not partially faked with a Latin-only font that happens to share a
  handful of code points.
- `poi_Divino_Revelado.pptx`'s zip-open failure (encountered incidentally
  while building this round's own tally, before Part 2 of this round's own
  task investigated it independently and in more depth) is cross-referenced
  here for continuity but not re-litigated — see `docs/PROGRESS.md`'s own
  Part-2 entry for the full account.
