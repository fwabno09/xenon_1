# PROGRESS.md-style entry (staged, not yet merged into the live file)

**Do not copy this file's path into the live tree's `docs/PROGRESS.md` verbatim
— re-key it as a normal dated/numbered entry in that file's own running
format when it is actually appended there. This file exists only so this
dispatched investigation's findings survive as a reviewable, committed
artifact in its own isolated worktree, per its own instructions not to touch
the live `docs/PROGRESS.md` directly (another session has it mid-merge).**

---

- **NEW, 2026-08-11, dispatched single-bug investigation —
  `Test_Examples/pptx/poi_pptx2svg.pptx` slide1's `a:buChar`/Wingdings
  bullet glyphs render as Carlito's own real `.notdef` ("tofu") glyph.
  Diagnosed to an exact codepoint/font/code-path; NOT fixed — blocked on
  the same font-bundling authorization boundary
  `docs/decisions/font-intake-001-carlito.md` already established for
  Carlito itself.**

  **Symptom (visually confirmed both by the dispatching session's own
  side-by-side comparison against a real PowerPoint COM-automation export,
  and independently re-confirmed here by actually building and running
  this engine's own `xenon render` CLI against the fixture):** every one
  of "Content Placeholder 4" (`id="5"`)'s four bulleted paragraphs on
  slide1 — not just the two the dispatching prompt named ("Body
  Formatting" and its own `lvl="1"` child) but *all four*, including the
  shape's first paragraph and its final "A quick brown fox..." pangram
  paragraph — paint a small hollow-box-with-a-mark-inside placeholder
  glyph in the bullet position instead of a recognizable icon glyph. Real
  PowerPoint (per the dispatching session's own account) renders a small
  book/notepad-style icon there instead.

  **Root cause, exact:** every one of those four paragraphs authors its
  own direct-on-paragraph (not inherited from `p:txStyles`/layout/master —
  each `<a:pPr>` carries its own copy) bullet pair:
  ```xml
  <a:buFont typeface="Wingdings" charset="2"/>
  <a:buChar char="✭"/>
  ```
  (`ppt/slides/slide1.xml`, all four `<a:pPr>` blocks belonging to shape
  `id="5"`). **The stored character is U+272D, Unicode name "OUTLINED
  BLACK STAR"** (also seen referred to by the closely related "BLACK
  CENTRE WHITE STAR" label for its neighbor U+272C — this fixture's own
  byte is U+272D specifically, confirmed via `ord()` on the extracted XML
  text). **This is a real, standard, already-assigned Unicode
  character in the Dingbats block (U+2700–U+27BF) — it is *not* a
  Private-Use-Area codepoint**, correcting the dispatching prompt's own
  "very likely PUA" hypothesis; investigating first rather than assuming,
  as instructed, is what surfaced this correction. The practical
  consequence is the same either way (see below), but the reason is more
  precisely: this is a codepoint whose *standard* Unicode meaning ("a
  star") is being repurposed by the document author, via the named
  Wingdings font, to select whatever unrelated glyph (evidently something
  book/notepad-shaped) sits at that position in the real Wingdings font's
  own internal cmap — a well-known, real-world quirk of how OOXML
  documents encode symbol-font bullet/run characters (Wingdings ships with
  cmap entries mapping *both* its legacy `0xF000+byte` PUA range *and* a
  set of "friendly" real-Unicode codepoints like this one to the same
  glyphs, specifically so tools that don't have the legacy PUA convention
  memorized — this fixture is a POI-generated file, per its own filename —
  can still pick *some* real Unicode codepoint to store). Xenon has no way
  to know, from the codepoint alone, that "star" is not what's actually
  wanted here; only the real Wingdings font's own cmap+glyf tables know
  that, and Wingdings itself is Microsoft-proprietary, not bundled, and
  not open-licensed.

  **Exact code path (traced, not guessed) — `a:buFont` IS read and IS
  wired through; that is not the gap:**
  - `crates/xenon-core/src/text.rs`'s `resolve_shape_paragraph_bullets`
    (feeding `resolve_slide_paragraph_bullets`) already reads
    `a:buFont@typeface` verbatim into
    `ResolvedParagraphBullet::font_typeface` for every paragraph.
  - `crates/xenon-core/src/render.rs`'s `build_glyph_runs`, in its own
    `a:buChar`-bullet-painting pass (around its `bullet_font_bytes`
    local), already *uses* that value:
    `pb.font_typeface.as_deref().map(|tf|
    resolve_face(family_for_typeface(tf), false, false))
    .unwrap_or(reference_font_bytes)` — i.e. it does look up a real font
    face keyed off the authored `buFont` typeface name, not just reuse
    the run's own body font unconditionally (a second dispatching-prompt
    hypothesis this run's own reading of the code rules out).
  - The actual gap is one level down, in
    `crates/xenon-core/src/fonts.rs`'s `family_for_typeface` (a small,
    explicitly-documented, flat exact-name table): it recognizes exactly
    six aliases — `Calibri`→Carlito, `Times New Roman`/`Times`→Tinos,
    `Courier New`/`Courier`→Cousine, `Cambria`→Caladea — this engine's
    four bundled Croscore text-font substitutes. `"Wingdings"` is not one
    of them, so (by that function's own documented, deliberate
    "anything else falls back to Carlito" rule — the same rule that also
    covers `"Arial"`, empty strings, and every other unrecognized name)
    it silently resolves to Carlito.
  - Carlito is a plain Latin/Cyrillic/Greek sans-serif text face (a
    Calibri substitute) with no symbol/dingbat glyph repertoire to speak
    of. Verified directly against the actual vendored file
    (`crates/xenon-core/assets/fonts/carlito/Carlito-Regular.ttf`, via
    `fontTools.ttLib`'s cmap reader): **U+272D has no glyph in Carlito**,
    and Carlito's entire Dingbats-block coverage is 10 of the block's 192
    codepoints (U+2776–U+277F, the circled-digit dingbats — glyphs for
    "①②③…", unrelated in shape to anything usable here). The other three
    bundled families (Tinos, Cousine, Caladea — all plain Latin text
    faces, same check performed the same way) have **zero** Dingbats-block
    coverage each.
  - The shaper therefore resolves U+272D to glyph id 0 in Carlito, and
    what gets painted is **Carlito's own real, embedded `.notdef` glyph**
    — confirmed directly from the font file (via `fontTools`): a genuine
    4-contour outline, bounding box `(43,0)`–`(985,1383)` in a
    2048-unit-per-em face, i.e. an intentionally-designed "hollow box with
    a mark inside" glyph baked into Carlito itself by its own font
    authors. **This is not a Xenon-authored placeholder-drawing routine —
    there is no separate ad hoc "ugly tofu box" code in this engine to
    swap for something nicer.** Xenon is doing exactly what any
    standards-conformant OpenType shaper/renderer does when asked to
    paint a codepoint absent from the selected font: paint that font's
    own defined `.notdef` glyph. This rules out the dispatching prompt's
    named alternative-outcome ("Xenon already has some fallback/tofu-box
    rendering path... swap it for a nicer minimal fallback... without
    needing any new font asset") — there is no such Xenon-side path here
    to narrow-fix; the box comes from the bundled font file itself.

  **Visual re-confirmation, this run:** built `xenon-cli` at commit
  `84c2864` (see "Build note" below for why not the commit named in the
  dispatch) and ran `xenon render Test_Examples/pptx/poi_pptx2svg.pptx
  --slide 1 --scale 3 -o poi_slide1.png` against a locally-copied instance
  of the exact same fixture (`Test_Examples/` is untracked in this repo,
  so it does not exist in a fresh worktree checkout by default — copied
  in, not otherwise modified). Confirms the symptom exactly as described:
  a small hollow-box-with-interior-mark glyph in place of the bullet on
  all four of that shape's paragraphs.

  **Why this is not independently fixable without new authorization** —
  same boundary `font-intake-001-carlito.md` already established
  (bundling even the *first, already-spec-named* font family required an
  explicit, live, in-chat "keep it" from the human user before being
  treated as authorized project history — a spec citation or a
  decision-doc claim alone was explicitly *not* accepted as sufficient,
  per that same doc's history and `docs/PROGRESS.md`'s own fifty-
  seventh-through-sixtieth-run entries about it). Fixing this for real
  needs one of:
  1. **A new bundled symbol/dingbat font asset** covering U+272D (and
     realistically the rest of the Dingbats block, since this is very
     unlikely to be the only such bullet character in other fixtures/real
     decks). Checked, not assumed: **Google's Noto Sans Symbols2 is
     OFL-licensed and does cover the Dingbats block** (per its own Noto
     docs specimen page: ~2,655 characters across 26 Unicode blocks,
     named as covering "dingbats, arrows, and chess symbols" among
     others) — a real, license-compatible candidate exists, unlike a
     scenario where none did. DejaVu Sans/Serif (a separate, Bitstream-
     Vera-derived permissive license, not OFL) also has substantial but
     *incomplete* Dingbats coverage (one cited source: 145/192 codepoints
     for the Sans Mono Bold cut) as a fallback comparison point. Either
     way this is a **new vendored binary font asset**, the same
     `dependency-intake.md`-analogous process (`specs/assets.lock` SHA-256
     pin, licence file vendored verbatim, a new
     `docs/decisions/font-intake-00N-*.md`) `font-intake-001-carlito.md`
     itself had to go through, gated the same way on an explicit human
     "keep it" in chat, not implied by this being merely a plausible
     next step.
  2. **A hand-authored, codepoint-specific fallback glyph mapping**
     instead (e.g. "if a bullet's resolved font is a known symbol font
     and the requested codepoint has no glyph, substitute glyph X") — the
     dispatching prompt itself named this as the other option and flagged
     it as **also** crossing the same authorization boundary as (1), not
     as a lesser, pre-approved alternative; this run has not implemented
     it, per that instruction.
  3. **Note, so a future authorized attempt is not over-promised:** even
     with (1) actually bundled, the *best* honestly achievable outcome is
     "paint a real generic outlined-star glyph instead of a tofu box" —
     not "match real PowerPoint's own Wingdings rendering pixel-for-
     pixel." The dispatching session's own comparison reports PowerPoint
     showing a book/notepad-shaped icon at this exact position, not a
     star — meaning Wingdings' own internal glyph table does not actually
     agree with U+272D's standard Unicode meaning at this position (the
     "friendly Unicode" encoding is a best-effort stand-in chosen by
     whatever tool authored this file, not a promise of visual fidelity).
     Only the real Wingdings.ttf itself — Microsoft-proprietary, not
     OFL/redistributable, not a candidate for this engine's bundling
     policy at all — could reproduce that exact glyph.

  **Build note, unrelated to the bullet bug itself but worth recording
  here since it cost real time this run and will hit the next isolated-
  worktree investigation too:** the specific commit the dispatching
  session named as "known-good" (`776ff53`) **does not compile standalone
  on its own tree** — `crates/xenon-core/src/render.rs` at that commit
  already destructures `resolve_slide_background_image(...)`'s return as
  `Some((bytes, tile)) => ...`, but `crates/xenon-core/src/image.rs` at
  that same commit still returns plain `Option<Vec<u8>>` (no tile). Bisected
  directly (`git show <rev>:path`, no extra worktrees needed): the
  destructuring call site was introduced at `4e65930` ("raster: decal
  semantics for out-of-bounds a:srcRect crops") without a matching update
  to `image.rs`'s own return type in the same commit, and `776ff53` is a
  descendant of `4e65930` that never picked up the matching fix (very
  likely because that fix is exactly the kind of change presently
  mid-conflict in the live `fidelity/integration` merge the dispatching
  session flagged — `image.rs` and `render.rs` are both on its own
  do-not-touch list for that exact reason). Worked around by resetting
  this run's own already-isolated worktree branch (`fix/bullet-buFont-
  tofu`, which had zero commits of its own yet at that point, so this
  was a no-op for anything real) back one step further to `84c2864`
  ("raster+core: connector line arrowheads"), the nearest ancestor
  confirmed (by the same bisection) to still have the pre-refactor,
  internally-consistent one-`Option<Vec<u8>>`-return-value form on both
  sides — confirmed to build clean in release mode from there. All of
  this bug's own relevant bullet/font-resolution code
  (`resolve_slide_paragraph_bullets`, `family_for_typeface`,
  `build_glyph_runs`'s bullet-painting pass) already exists unchanged at
  `84c2864`, so this substitution does not weaken anything about the
  diagnosis above.

  **Outcome: diagnosed, not fixed, blocked on font-bundling
  authorization** — the same accepted, honest "investigated, real fix
  needs a human OK first" result pattern this project already has
  precedent for. No code changes made in this worktree. This file itself
  is the only new content, committed on its own branch so the finding
  survives as more than an agent's own self-report.
