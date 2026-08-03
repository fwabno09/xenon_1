# Font intake 003 — Tinos, Cousine, Caladea (three more Croscore metric-compatible substitutes)

Date: 2026-08-03. Process: same discipline as `font-intake-001-carlito.md`/
`font-intake-002-carlito-weights.md` (the font-asset analogue of
`docs/dependency-intake.md`) — SPEC-16 FONT-REQ-1/2, `specs/assets.lock`'s
own honesty rule, SPEC-21 (vendored assets carry licence records + SHA-256
pins). Network sanction for this round: the same non-crates.io source
already sanctioned twice for Carlito (`github.com/google/fonts`), extended
to three more families at the user's own explicit direction in their own
live chat session — the user was shown a 10-item candidate list (this
engine's own current gaps), picked item 1 ("typeface-aware font selection
… vendor the remaining open Croscore substitutes … and wire typeface name
→ font bytes"), then explicitly confirmed with "start on 1 make sure it is
very detailed go". Recorded this way, not inferred from a general
"keep implementing" instruction, per this loop's own standing verifiability
norm (see `docs/PROGRESS.md`'s fifty-seventh through sixtieth-run Blockers
entries for why that distinction matters in this repo).

**Trigger:** `font-intake-001-carlito.md`'s own "Not adopted this round"
list, and every entry since, has named the *full fontmap substitution-table
lookup by authored `a:latin`/`a:ea`/`a:cs` typeface name* as a distinct,
still-open axis from "which weight of the one bundled family" — every run
in this engine renders in Carlito today regardless of its own authored
font name. This round closes the asset half of that gap for three more of
Microsoft Office's own most common default typefaces: Times New Roman,
Courier New, and Cambria. (The code half — actually reading a run's
authored typeface and selecting among these families — is a separate,
disjoint piece of work; see "Consequences retired / still open" below for
exactly why it is not landing in the same commit as this decision doc.)

## Decision

**Accepted:** twelve files — `Tinos-{Regular,Bold,Italic,BoldItalic}.ttf`,
`Cousine-{Regular,Bold,Italic,BoldItalic}.ttf`,
`Caladea-{Regular,Bold,Italic,BoldItalic}.ttf` — vendored verbatim at
`crates/xenon-core/assets/fonts/{tinos,cousine,caladea}/`, each family's
own four conventional static weights (matching Carlito's own precedent:
land a complete weight set in one round now that the "does this pay off"
question is already settled by Carlito's own two prior rounds, rather than
repeating the Regular-first-then-weights-later staging that font's own
history used while the question was still open).

**Family → typeface-substitution mapping** (SPEC-16 FONT-REQ-1's own
"Croscore" pairing, the same convention Chrome OS/ChromeOS and LibreOffice
both already use for these exact substitutions):

| Bundled family | Substitutes for            | Upstream project                                          |
|-----------------|-----------------------------|-------------------------------------------------------------|
| Tinos           | Times New Roman / Times     | `https://github.com/googlefonts/tinos`                     |
| Cousine         | Courier New / Courier       | `https://github.com/googlefonts/cousine`                   |
| Caladea         | Cambria                     | `https://github.com/huertatipografica/Caladea`              |

**Arimo (the fourth Croscore family, Arial's substitute) was evaluated and
explicitly NOT vendored this round** — see "Not adopted this round" below
for why; this is a real, load-bearing gap, not an oversight.

## Not adopted this round, still deferred

- **Arimo (Arial substitute) — blocked on a real upstream/engine mismatch,
  not a scope choice.** `google/fonts`' own `ofl/arimo/` directory ships
  only a **variable font** (`Arimo[wght].ttf`, `Arimo-Italic[wght].ttf`,
  confirmed by listing the directory via the GitHub contents API — no
  `Arimo-Regular.ttf`/`Arimo-Bold.ttf`/etc. static files exist there at
  all, unlike Tinos/Cousine/Caladea which each still publish four separate
  static TTFs). This engine's font pipeline has no variable-font
  axis-instancing support anywhere (`xenon_core::fonts`'s own module doc
  comment already names this exact gap: "no runtime generation, no
  variable-font axis resolution" — `font-intake-002`'s own "Determinism
  impact" section makes the same point for Carlito's weights). Vendoring
  the variable file as-is and reading it at a fixed `wght` instance would
  be new, unreviewed engine work (a `fontations`/`skrifa` variation-axis
  read, an EMU-determinism question about which axis value is "the"
  regular/bold instance and whether that resolution is itself
  deterministic across `skrifa` versions) — explicitly out of scope for an
  asset-intake decision alone. **Consequence**: a deck authored with
  `a:latin typeface="Arial"` still renders in Carlito (this engine's
  fallback family, see below), not a real Arial-metric-compatible
  substitute, until either Google re-publishes static Arimo instances or a
  separate, dedicated ticket adds variable-font instancing.
- The full Noto coverage set (non-Latin script coverage) — same still-open
  item both prior font-intake rounds named.
- The **code** side of typeface substitution — actually reading a shape's
  own authored `a:latin`/`a:ea`/`a:cs` typeface name and routing to one of
  these five families (Carlito included) at render time. This decision doc
  and its accompanying `xenon_core::fonts` extension (`FontFamily` enum,
  `resolve_face`, `family_for_typeface`) land the **complete, tested,
  standalone selection engine** in the same commit as this doc — but
  wiring it into `xenon_core::text`/`xenon_core::render`'s actual
  resolution chain (reading `RunProps`' own `a:latin` field, threading a
  resolved family through `ResolvedRunStyle`, replacing the hardcoded
  `carlito_face` call sites in `text_run_to_glyph_run`/
  `wrap_single_run_paragraph`/`wrap_multi_run_paragraph`) is **deliberately
  deferred to an immediate follow-up commit**, not because the work isn't
  ready, but because a live concurrent instance was found, at the start of
  this round and still active as of this doc's own writing, actively
  building unrelated paragraph-alignment resolution in exactly those same
  three files (`xenon_core::render.rs`/`text.rs`,
  `xenon_raster::backend.rs`/`render.rs`) — landing the wiring in the same
  commit would mean editing files mid-edit by another instance. See
  `docs/PROGRESS.md`'s own concurrency note for this run for the full
  account. The selection engine itself has zero file overlap with that
  work and is fully usable the moment the wiring lands.
- SPEC-16's own normative FONT-A1 construction algorithm in full: fsType
  licensing-bit checks before activation, cmap-format-4/12 union indexing,
  the SHA-256 FontSet fingerprint (LR-REQ-26), `fontmap_version`
  governance — same still-open item both prior font-intake rounds named.

## Accepted assets: Tinos, Cousine, Caladea (four static weights each)

1. **Concern served:** SPEC-16 FONT-REQ-1's own named bundled-family
   policy, extending Carlito's own already-accepted "Croscore" pairing
   (Calibri → Carlito) to three more of the same Google-commissioned
   metric-compatible substitute family: Times New Roman → Tinos, Courier
   New → Cousine, Cambria → Caladea — closing the asset half of the
   typeface-substitution gap `font-intake-001` first named.
2. **Licence:** SIL Open Font License, Version 1.1 (`OFL-1.1`) for all
   twelve files, same licence family already accepted for Carlito.
   Cousine and Caladea each ship their own `OFL.txt` in their upstream
   `google/fonts` directory (fetched verbatim, first line read directly:
   `"Copyright 2026 The Cousine Project Authors …"` /
   `"Copyright 2012 The Caladea Project Authors …"`). **Tinos is a real,
   honestly-disclosed exception**: `google/fonts`' own `ofl/tinos/`
   directory ships no standalone `OFL.txt`/`LICENSE.txt`/any case
   variant at all (confirmed by listing the directory's actual contents
   via the GitHub contents API — six files, none a licence file). Licence
   was instead confirmed two independent ways before vendoring anything:
   (a) `ofl/tinos/METADATA.pb`'s own `license: "OFL"` field — Google's own
   canonical, machine-readable catalog record; (b) direct binary
   inspection of the actual fetched `Tinos-Regular.ttf`'s own `name` table
   (hand-parsed from the raw sfnt structure, not assumed), whose nameID 0
   (copyright)/13 (license)/14 (license URL) records read verbatim: *"This
   Font Software is licensed under the SIL Open Font License, Version
   1.1. This license is available with a FAQ at:
   https://openfontlicense.org"* — the licence text actually embedded in
   the exact bytes being vendored, arguably a stronger per-file guarantee
   than a sibling `OFL.txt` copy would have been. `crates/xenon-core/
   assets/fonts/tinos/OFL.txt` was then **constructed**, not fetched
   verbatim: Tinos's own real copyright line (read directly from its own
   binary, above) prepended to the standard OFL 1.1 body text, using
   Cousine's own freshly-fetched `OFL.txt` as the boilerplate source (diffed
   directly against Carlito's own already-vendored `OFL.txt` first, to
   confirm the body text is genuinely standardized across unrelated
   font projects and not something copied from a mismatched source — the
   only differences found were a blank-line formatting nit, the FAQ URL
   host Google updated over time, and trailing-newline presence, not
   substantive licence text).
3. **Provenance:** all twelve `.ttf` files fetched from
   `https://raw.githubusercontent.com/google/fonts/main/ofl/{tinos,
   cousine,caladea}/{Family}-{Style}.ttf` (fetched 2026-08-03). Each
   downloaded file's own embedded `name` table was read directly (the same
   hand-rolled sfnt `name`-table parser used for the Tinos licence
   check above, run against all twelve files, not just one spot check per
   family) confirming the correct family name and a real, non-truncated
   copyright string for every single file — not assumed from the URL
   alone, matching `font-intake-002`'s own verification bar.
4. **Determinism impact:** twelve more static (non-variable) TTFs, parsed
   identically on every run by the same already-audited `skrifa`/
   `read-fonts` crates (`dep-intake-004`) Carlito already uses; no runtime
   generation, no variable-font axis resolution (this is precisely why
   Arimo was excluded this round — see above).
5. **Size:** Tinos 521,588 + 597,880 + 565,016 + 578,976 = 2,263,460 bytes
   (~2.16 MiB); Cousine 296,856 + 298,048 + 306,880 + 308,292 = 1,210,076
   bytes (~1.15 MiB); Caladea 81,600 + 84,492 + 83,780 + 83,356 = 333,228
   bytes (~325 KiB). Combined **~3.62 MiB** added to the compiled
   artifact, on top of Carlito's own four weights (~2.6 MiB) — same
   "recorded here, not hidden" disclosure posture `font-intake-002`
   already established for its own size cost.
6. **Pins:** SHA-256, each computed directly from the vendored file in
   this repo (not copied from anywhere else), each independently
   cross-checked by a second, separate script pass comparing the recorded
   `specs/assets.lock` value against a fresh re-hash of the file on disk
   before this doc was finalized (a real transcription bug — one trailing
   hex digit silently dropped on eleven of twelve hashes during a first,
   manual write of the lock file — was caught this way and fixed before
   landing, not discovered after the fact):
   - Tinos Regular: `60a0e8ef0c04dd5dd69ffe91025fa2ae5836cbd35600a82ba031977557e2cb61`
   - Tinos Bold: `393269dbab8899f938db19783eca5eac92eb431f7ae0ab45b8349ca895f1a06b`
   - Tinos Italic: `5942266ed398b155d7dc23e36833e7ec6be988f2439bdbeb8ef1bede808eaa91`
   - Tinos Bold Italic: `a5de79f0fe863ea0954757acb3d47b3ccd0a930ce3dd5b97230cd3866790a06e`
   - Cousine Regular: `1da22250675fc4c42fcf3a9736c44bc0570516105331443b663fd5cfbd1412fe`
   - Cousine Bold: `17c8a7245156d2253531c9e529474937b09d9f641c5ae7695c5e33f22822eef4`
   - Cousine Italic: `ea2a76ae3d0ece9cd59f0d30fdc08dd70e8f5f457beee5b0852a7b50c2286c7c`
   - Cousine Bold Italic: `848e858726fee0ae27b754e4cd6a2755209bf1428a8c91f747696d58c33906c3`
   - Caladea Regular: `f1e899278b7b4491aba5b6a8253c4b04c050cc59b21865be5c37559a775153cd`
   - Caladea Bold: `ae3cb2dcbc925809dd29d2a44e9802211cab66be541bacbfc9c08c74b27c3742`
   - Caladea Italic: `4359a8e24f748b6447b1ff6d7a174febe70961d29f8bb8634b56dacd740a3deb`
   - Caladea Bold Italic: `ccabaa7b7e2fdf253d2b1a5fa699dd8a3df8d835a9eb285ad82631a677eb76c0`

   Recorded in `specs/assets.lock`'s own twelve new `bundled-font-
   {tinos,cousine,caladea}-{regular,bold,italic,bolditalic}` entries.

## Consequences retired / still open

- Three of Office's four most common default typefaces (Times New Roman,
  Courier New, Cambria) now have a real, metric-compatible open substitute
  vendored, alongside Calibri's own Carlito. Arial's own substitute
  (Arimo) does not — see "Not adopted this round" above for the specific,
  real blocker (upstream ships only a variable font).
- `xenon_core::fonts` gains a `FontFamily` enum (`Carlito`/`Tinos`/
  `Cousine`/`Caladea`), a generalized `resolve_face(family, bold, italic)`
  (the direct multi-family generalization of `carlito_face`, which becomes
  a thin wrapper), and `family_for_typeface(typeface: &str) -> FontFamily`
  — a case-insensitive match against each family's own common Office/CSS
  aliases, falling back to `FontFamily::Carlito` for any unrecognized name
  (REL-REQ-5's "never fabricate, never panic" posture applied to typeface
  lookup: an unknown font name renders exactly as every font renders
  today, not an error). All landed as a complete, independently tested
  subsystem in the same commit as this doc.
- **Still fully open**: actually wiring `family_for_typeface`'s result
  into the render pipeline — no shape renders in anything but Carlito yet,
  since the call sites that would consume the new selection engine
  (`xenon_core::text`/`xenon_core::render`) are mid-edit by a separate,
  live concurrent instance as of this round's own end. This is the
  immediate next step, not a distant one — see `docs/PROGRESS.md`'s own
  `## Next` entry for this exact ticket.
- Still open, same as `font-intake-001`/`font-intake-002` already
  recorded: the Noto coverage set, the full FONT-A1 algorithm
  (fingerprinting, fsType, cmap union index), host-font discovery
  (`allow_host_fonts`, off by default per LR-REQ-24), and now Arimo
  specifically (variable-font-only upstream).
