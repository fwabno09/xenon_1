//! SPEC-16's **third** real acceptance-fixture protocol test (round three
//! of the conformance program `font_conformance.rs`/
//! `font_conformance_cyrillic.rs` started), extending that pair's own
//! methodology to a genuinely different script-class edge case: the
//! **missing-glyph / `.notdef` path**, not a fully-covered script.
//!
//! **What is different here, concretely** (read `font_conformance.rs`'s
//! own module doc comment first; this one only states the deltas):
//! 1. **Missing coverage, not a covered script**: the fixture (`corpus/
//!    07_i18n/txt-gly-missing-glyph-notdef-baseline.pptx`) authors one run,
//!    `"A中B中C"` -- three ordinary Latin letters plus two occurrences of
//!    U+4E2D (a CJK ideograph), a codepoint entirely absent from every
//!    bundled engine-only face (`CARLITO_REGULAR`/`CALADEA`/`TINOS`/
//!    `COUSINE` are all Chrome-OS-lineage Latin/Cyrillic/Greek-only faces;
//!    a design-time probe -- not committed, the same "probe first, lock in
//!    numbers second" posture the two predecessor fixtures' own manifest
//!    `notes` fields establish -- confirmed `charmap.map` returns `None`
//!    in Carlito for Devanagari, CJK, Arabic, emoji, Khmer, Hebrew, *and*
//!    Thai codepoints alike; U+4E2D was picked as one representative
//!    missing codepoint to keep the fixture's own oracle isolated to one
//!    variable, deliberately not mixed with an actual RTL/Arabic claim --
//!    see point 4 below for why that's a real, not incidental, scope cut).
//! 2. **What SPEC-16's "Missing-glyph & notdef policy" section actually
//!    specifies is a three-clause policy** (spec quote, `specs/spec16.tex`
//!    §"Missing-glyph & notdef policy"): "(a) A codepoint with no glyph in
//!    the resolved face triggers per-item re-resolution (fallback chain);
//!    (b) if the terminal last-resort face also lacks it, render `.notdef`
//!    (tofu) -- never drop, never substitute a visually-similar codepoint
//!    -- (c) and emit a `font-substitution` warning with
//!    `codepoints:[...]` listed". **This test proves only clause (b)'s
//!    outcome, and only as the codebase stands today.** A grep of
//!    `crates/xenon-core/src` at the time this fixture was added found no
//!    fallback-chain resolution function and no `font-substitution` (or
//!    any) diagnostic type anywhere in this crate's source --
//!    `xenon_core::text::resolve_slide_text_runs` hardcodes
//!    `CARLITO_REGULAR` as the *only* face ever consulted for a plain,
//!    unbolded/unitalicized run with no `a:latin` override (the same fact
//!    `font_conformance_cyrillic.rs`'s own doc comment already states).
//!    There is therefore exactly one face in the "chain", and it is the
//!    terminal face by construction, not because a real fallback chain was
//!    walked and exhausted. This test cannot and does not claim clause (a)
//!    (fallback-chain re-resolution -- there is no second face to fall
//!    back to) or clause (c) (diagnostic emission -- there is no
//!    diagnostic type to check for). What it *does* prove for real: the
//!    terminal behavior clause (b) actually holds for this codebase's one
//!    real face today -- the missing codepoint becomes glyph id 0
//!    (`.notdef`), is never silently dropped from the glyph list, is never
//!    replaced by a different, visually-similar real glyph, and does not
//!    corrupt the glyph id/advance of neighboring, fully-covered Latin
//!    glyphs.
//! 3. **Position-sensitivity the two predecessor fixtures could not test**:
//!    the missing codepoint appears twice, at two different positions
//!    (index 1 and index 3), each immediately preceded and followed by a
//!    real Latin letter. This lets this test assert, per position, that
//!    (i) the two `.notdef` occurrences are two distinct output entries,
//!    never merged into one or deduplicated away, and (ii) each of the
//!    three real Latin glyphs' own id/advance is *exactly* what an
//!    isolated shape of the bare letters alone produces (see
//!    [`neighboring_latin_glyphs_are_unaffected_by_the_adjacent_missing_glyphs`]),
//!    i.e. an adjacent unmapped codepoint does not perturb a shaper-level
//!    cache, a GPOS context window, or an off-by-one index into a
//!    surrounding real glyph's own cmap/hmtx lookup -- a real bug class an
//!    all-covered fixture cannot exercise at all.
//! 4. **Deliberately not an Arabic/RTL/BiDi fixture, stated as a real scope
//!    cut, not an oversight**: SPEC-16's own script-conformance table
//!    lists Arabic/Hebrew shaping as needing "UAX #9 reorder exact;
//!    joining forms per shaper; mirrored glyph selection recorded" -- none
//!    of which this fixture attempts, because (a) no bundled face in this
//!    engine covers Arabic/Hebrew at all (confirmed by the same probe --
//!    every one of those codepoints is *also* a missing-glyph case here,
//!    not a shaped one), so a real Arabic-shaping claim would need a
//!    different, not-yet-bundled font and is out of scope for this round,
//!    and (b) `RustybuzzShaper::shape` (`crates/xenon-layout/src/
//!    shape.rs`) hardcodes `Direction::LeftToRight` unconditionally with
//!    no BiDi reordering step at all -- conflating "this codepoint has no
//!    glyph in our bundled fonts" with "this engine doesn't shape RTL
//!    scripts yet" under one fixture would muddy exactly the kind of
//!    honest, single-variable claim this project's own fixture-design
//!    discipline requires. Both gaps remain explicitly open scope.
//! 5. **What is unchanged from the two predecessor tests' own scope
//!    statement**: no PowerPoint/HarfBuzz-C cross-check oracle exists in
//!    this environment (SPEC-13 CO-REQ-11 capture infrastructure), and the
//!    "100x" FONT-REQ-3 stress claim is same-platform only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use skrifa::{FontRef, MetadataProvider};
use xenon_core::fonts::CARLITO_REGULAR;
use xenon_core::render::{render_slide_by_index, slide_part_names};
use xenon_core::text::{resolve_slide_text_runs, ResolvedTextRun};
use xenon_core::theme::{ClrMap, ColorScheme};
use xenon_layout::shape::{advance_to_emu, RustybuzzShaper, Shaper};
use xenon_model::lift::lift_part;
use xenon_model::package::Package;
use xenon_model::tree::{ShapeNode, ShapeTree};
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// What the engine sets for one glyph advance: PowerPoint lays text out in
/// whole master units (1/8 pt = 1587.5 EMU), so the exact advance is rounded
/// to the nearest unit first. Plain integer arithmetic written out here rather
/// than a call into `xenon_layout::shape`, so the expectation stays
/// independent of the code it checks. Positive inputs only, which is every
/// glyph this fixture shapes.
fn master_grid_advance_emu(units: i64, sz_centipt: i64, upem: u16) -> i64 {
    let num = i128::from(units) * i128::from(sz_centipt) * 8;
    let den = i128::from(upem) * 100;
    let master_units = (num + den / 2).div_euclid(den);
    i64::try_from((master_units * 3175 + 1).div_euclid(2)).expect("fits")
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_pptx(bucket: &str, name: &str) -> Vec<u8> {
    fs::read(repo_root().join("corpus").join(bucket).join(name))
        .unwrap_or_else(|e| panic!("read corpus fixture {bucket}/{name}: {e}"))
}

/// This test's own fixture (SPEC-16's own `07_i18n` conformance bucket --
/// see this module's own doc comment for exactly how it differs from its
/// two predecessors).
fn fixture_bytes() -> Vec<u8> {
    corpus_pptx("07_i18n", "txt-gly-missing-glyph-notdef-baseline.pptx")
}

/// Same open/enumerate/lift sequence the two predecessor files' own
/// `lift_part_tree` helpers use (duplicated, not imported -- Rust
/// integration-test binaries cannot share private helpers across files).
fn lift_part_tree(bytes: &[u8]) -> ShapeTree {
    let package =
        Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "fixture must have exactly one slide part");
    let part_name = &names[0];
    let xml_limits = XmlLimits::default();
    let part = package.part(part_name).expect("part exists");
    let tree = part.xml(&xml_limits).expect("valid xml");
    let mut diags = Vec::new();
    lift_part(tree, part_name, &mut diags)
        .expect("lifts without an internal-invariant error")
        .expect("shape-bearing part")
        .tree
}

/// The fixture's one real authored run's text -- three Latin letters and
/// two occurrences of U+4E2D (a CJK ideograph absent from every bundled
/// face) -- pinned so a future edit to the fixture source is caught
/// immediately, by name.
const FIXTURE_TEXT: &str = "A中B中C";

/// Position-by-position expected glyph ids: `[A, .notdef, B, .notdef, C]`.
/// The two `0`s are the fixture's whole point -- see this module's own doc
/// comment, point 3. Ids for `'A'`/`'B'`/`'C'` independently derived via a
/// live `skrifa::Charmap::map` read in the test below.
const EXPECTED_GLYPH_IDS: [u32; 5] = [3, 0, 6, 0, 7];

/// Position-by-position expected design-unit advances, matching
/// [`EXPECTED_GLYPH_IDS`]. `.notdef`'s own 1038-unit advance was
/// independently confirmed via a live `skrifa` glyph-metrics lookup keyed
/// on glyph id 0 directly (below) -- it is not assumed, borrowed, or
/// hand-picked to equal `txt-gly-latin-digits-baseline`'s own tabular
/// digit advance, even though it happens to (a real, separately-confirmed
/// fact about this specific font's `hmtx` table, recorded in the
/// manifest's own `notes` field).
const EXPECTED_ADVANCE_DESIGN_UNITS: [i64; 5] = [1185, 1038, 1114, 1038, 1092];

/// The fixture's own authored run size (`a:rPr@sz="4000"`, 40pt).
const FIXTURE_SZ_CENTIPT: i64 = 4000;

/// `advance_to_emu(advance_units, 4000, 2048)` applied to each of
/// [`EXPECTED_ADVANCE_DESIGN_UNITS`] in order -- independently
/// hand-recomputed via `round_emu`'s own documented half-away-from-zero
/// formula in [`every_expected_advance_emu_entry_matches_advance_to_emu_for_its_own_design_unit_entry`]
/// below, mirroring the two predecessor tests' own analogous checks.
const EXPECTED_ADVANCE_EMU: [i64; 5] = [293_936, 257_473, 276_324, 257_473, 270_867];

/// Every one of [`EXPECTED_ADVANCE_EMU`]'s 5 entries must equal
/// `advance_to_emu` applied to the matching [`EXPECTED_ADVANCE_DESIGN_UNITS`]
/// entry, position by position -- the same array-wide check the Cyrillic
/// fixture's own analogous test performs, extended here with a fully
/// hand-applied (not `advance_to_emu`-derived) half-away-from-zero
/// recomputation for every position, not just one representative sample,
/// since this fixture's own array is short enough to do exhaustively.
#[test]
fn every_expected_advance_emu_entry_matches_advance_to_emu_for_its_own_design_unit_entry() {
    for i in 0..EXPECTED_GLYPH_IDS.len() {
        let units = EXPECTED_ADVANCE_DESIGN_UNITS[i];
        let numerator = i128::from(units) * i128::from(FIXTURE_SZ_CENTIPT) * 127;
        let denominator = 2048i128;
        let quotient = numerator / denominator;
        let remainder = numerator % denominator;
        let hand_rounded = if remainder * 2 >= denominator {
            quotient + 1
        } else {
            quotient
        };
        assert_eq!(
            hand_rounded,
            i128::from(EXPECTED_ADVANCE_EMU[i]),
            "hand-applied half-away-from-zero rounding must match the pinned constant at position {i}"
        );
        assert_eq!(
            advance_to_emu(units, FIXTURE_SZ_CENTIPT, 2048),
            EXPECTED_ADVANCE_EMU[i],
            "the real engine conversion function must agree with the from-scratch hand \
             computation at position {i}"
        );
    }
}

/// The checked-in expectation file (`corpus/07_i18n/txt-gly-missing-glyph-
/// notdef-baseline.expect.json`) is meant for human review alongside this
/// test -- the same cheap, dependency-free textual consistency check both
/// predecessor tests already perform.
#[test]
fn checked_in_expectation_file_is_textually_consistent_with_this_tests_own_pinned_constants() {
    let path = repo_root()
        .join("corpus")
        .join("07_i18n")
        .join("txt-gly-missing-glyph-notdef-baseline.expect.json");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read expectation file {}: {e}", path.display()));
    for gid in EXPECTED_GLYPH_IDS {
        assert!(
            text.contains(&gid.to_string()),
            "expectation file must mention glyph id {gid}"
        );
    }
    for emu in EXPECTED_ADVANCE_EMU {
        assert!(
            text.contains(&emu.to_string()),
            "expectation file must mention the pinned EMU advance {emu}"
        );
    }
    assert!(
        text.contains(FIXTURE_TEXT),
        "expectation file must mention the fixture's own authored text"
    );
}

fn fixture_shape_tree() -> ShapeTree {
    lift_part_tree(&fixture_bytes())
}

fn only_shape(tree: &ShapeTree) -> &xenon_model::tree::Shape {
    let [ShapeNode::Shape(shape)] = tree.shapes.as_slice() else {
        panic!(
            "fixture must lift to exactly one shape, got {}",
            tree.shapes.len()
        );
    };
    shape
}

/// Structural check: exactly one shape, one paragraph, one run, and that
/// run's own text is exactly the fixture's authored mixed-coverage string,
/// in order, unmodified -- proving the missing codepoint survives the
/// lift step itself as a real character, not stripped or replaced before
/// shaping ever runs.
#[test]
fn fixture_lifts_to_exactly_one_shape_one_paragraph_one_run_with_the_exact_authored_text() {
    let tree = fixture_shape_tree();
    let shape = only_shape(&tree);
    let body = shape.body.as_ref().expect("shape has a text body");
    assert_eq!(
        body.paragraphs.len(),
        1,
        "fixture is authored with exactly one paragraph"
    );
    let runs = &body.paragraphs[0].runs;
    assert_eq!(runs.len(), 1, "fixture is authored with exactly one run");
    assert_eq!(
        runs[0].text, FIXTURE_TEXT,
        "the lifted run's own text must equal the fixture's authored mixed-coverage string, \
         verbatim and in order -- including the two U+4E2D codepoints, not stripped at lift time"
    );
    assert_eq!(
        runs[0].r_pr.as_ref().and_then(|p| p.sz_centipt),
        Some(4000),
        "the fixture's own authored a:rPr@sz must survive the lift unchanged"
    );
}

/// The core protocol test: the real engine's resolved-and-EMU-converted
/// glyph stream for the fixture's one run must equal, glyph-for-glyph and
/// **in order**, an expectation computed via a genuinely different code
/// path (`skrifa`'s `cmap`/`hmtx` reading, not rustybuzz's shaping engine)
/// -- **and**, distinctly from both predecessor fixtures, this run's
/// expectation includes two positions where the independent oracle itself
/// predicts "no cmap entry at all", not just a different real glyph.
#[test]
fn resolved_glyph_stream_matches_the_independent_cmap_hmtx_expectation_in_order() {
    let tree = fixture_shape_tree();
    let runs = resolve_slide_text_runs(&tree, &ClrMap::default(), &ColorScheme::default());
    assert_eq!(
        runs.len(),
        1,
        "exactly one resolved text run for this single-shape, single-paragraph, single-run fixture"
    );
    let run = &runs[0];
    assert_eq!(run.text, FIXTURE_TEXT);
    assert_eq!(run.sz_centipt, 4000);
    assert_eq!(
        run.glyphs_emu.len(),
        EXPECTED_GLYPH_IDS.len(),
        "one glyph slot per authored character -- the two missing-glyph codepoints must occupy \
         their own slots, never dropped, never merged with a neighbor"
    );

    // Sanity: this fixture's own point is that positions 1 and 3 are
    // genuinely missing-glyph, confirmed independently against a live
    // charmap read, not merely pinned to 0 by assumption.
    let font = FontRef::new(CARLITO_REGULAR).expect("bundled Carlito Regular parses");
    let charmap = font.charmap();
    let metrics = font.glyph_metrics(
        skrifa::instance::Size::unscaled(),
        skrifa::instance::LocationRef::default(),
    );
    let upem = font
        .metrics(
            skrifa::instance::Size::unscaled(),
            skrifa::instance::LocationRef::default(),
        )
        .units_per_em;
    assert_eq!(upem, 2048, "sanity: Carlito's own documented upem");

    for (i, ch) in FIXTURE_TEXT.chars().enumerate() {
        let charmap_result = charmap.map(ch as u32);
        if ch == '中' {
            assert!(
                charmap_result.is_none(),
                "U+4E2D must have no cmap entry in Carlito Regular at position {i} -- this \
                 fixture's whole premise depends on a genuine missing-glyph condition, not a \
                 lookup bug"
            );
        } else {
            assert!(
                charmap_result.is_some(),
                "the fixture's own Latin letters must each have a real cmap entry at position {i} \
                 (char {ch:?})"
            );
        }
        let expected_gid = charmap_result.map_or(0u32, |g| g.into());
        assert_eq!(
            expected_gid, EXPECTED_GLYPH_IDS[i],
            "this test's own pinned glyph-id table must itself agree with a live skrifa charmap \
             read at position {i} (char {ch:?})"
        );

        // For .notdef, glyph metrics must be looked up on glyph id 0
        // directly (skrifa's own "missing glyph" sentinel), not skipped.
        let glyph_for_metrics = charmap_result.unwrap_or(skrifa::GlyphId::new(0));
        let expected_advance_units = metrics
            .advance_width(glyph_for_metrics)
            .unwrap_or_else(|| panic!("hmtx must have an advance for glyph {expected_gid}"))
            as i64;
        assert_eq!(
            expected_advance_units, EXPECTED_ADVANCE_DESIGN_UNITS[i],
            "this test's own pinned advance constant must itself agree with a live skrifa hmtx \
             read at position {i} (char {ch:?})"
        );
        let expected_advance_emu = advance_to_emu(expected_advance_units, FIXTURE_SZ_CENTIPT, upem);
        assert_eq!(
            expected_advance_emu, EXPECTED_ADVANCE_EMU[i],
            "this test's own pinned EMU table must itself agree with a live conversion at \
             position {i} (char {ch:?})"
        );

        let got = &run.glyphs_emu[i];
        assert_eq!(
            got.glyph_id, expected_gid,
            "glyph id mismatch at position {i} (char {ch:?}): the real engine's shaped output \
             must match the independent cmap-derived expectation, including the two missing-\
             glyph positions resolving to .notdef (0), never a dropped slot or a substituted \
             visually-similar glyph"
        );
        assert_eq!(
            got.x_advance,
            master_grid_advance_emu(expected_advance_units, FIXTURE_SZ_CENTIPT, upem),
            "x_advance (EMU) mismatch at position {i} (char {ch:?})"
        );
        assert_eq!(
            got.y_advance, 0,
            "purely horizontal text must never carry a vertical advance"
        );
        assert_eq!(
            got.x_offset, 0,
            "no GPOS positioning offset expected for these plain glyphs"
        );
        assert_eq!(got.y_offset, 0);
    }

    // The two .notdef occurrences are two distinct list entries, not
    // deduplicated into one -- explicit beyond the per-position loop
    // above, stated as its own assertion so a future refactor that
    // accidentally collapses repeated glyph ids is caught by name.
    let notdef_positions: Vec<usize> = run
        .glyphs_emu
        .iter()
        .enumerate()
        .filter(|(_, g)| g.glyph_id == 0)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        notdef_positions,
        vec![1, 3],
        "exactly two .notdef entries, at the fixture's own authored positions 1 and 3 -- not \
         deduplicated, not shifted, not merged"
    );
}

/// This fixture's own genuinely new claim (see this module's own doc
/// comment, point 3): a codepoint with no glyph in the font must not
/// corrupt the shaping of its *neighbors*. Shapes the bare Latin letters
/// alone (no missing-glyph neighbor present at all) and asserts each
/// letter's own glyph id/advance is identical to what it resolves to
/// inside the real fixture, at the matching position. A shaper-level bug
/// that leaked context across a `.notdef` boundary (e.g. an incorrectly
/// windowed GPOS lookup, or an off-by-one that shifted which hmtx entry a
/// neighbor reads) would only be caught by a comparison like this one --
/// neither predecessor fixture has an uncovered neighbor to compare
/// against at all.
#[test]
fn neighboring_latin_glyphs_are_unaffected_by_the_adjacent_missing_glyphs() {
    let isolated = RustybuzzShaper
        .shape(CARLITO_REGULAR, "ABC")
        .expect("bare ASCII shapes");
    assert_eq!(
        isolated.glyphs.len(),
        3,
        "sanity: three glyphs for three letters"
    );

    let tree = fixture_shape_tree();
    let runs = resolve_slide_text_runs(&tree, &ClrMap::default(), &ColorScheme::default());
    let run = &runs[0];

    let fixture_letter_positions = [(0usize, 0usize), (2, 1), (4, 2)]; // (fixture idx, isolated idx)
    for (fixture_idx, isolated_idx) in fixture_letter_positions {
        let fixture_glyph = &run.glyphs_emu[fixture_idx];
        let isolated_glyph = &isolated.glyphs[isolated_idx];
        assert_eq!(
            fixture_glyph.glyph_id, isolated_glyph.glyph_id,
            "letter at fixture position {fixture_idx} must resolve to the same glyph id as when \
             shaped with no missing-glyph neighbor at all"
        );
        let isolated_advance_emu =
            master_grid_advance_emu(isolated_glyph.x_advance, FIXTURE_SZ_CENTIPT, 2048);
        assert_eq!(
            fixture_glyph.x_advance, isolated_advance_emu,
            "letter at fixture position {fixture_idx} must carry the same EMU advance as when \
             shaped in isolation -- an adjacent .notdef must not perturb a real neighbor's own \
             advance"
        );
    }
}

/// FONT-REQ-3's own "100x" repeat-shape stress claim, applied to this
/// fixture -- same-platform scope only (this module's own doc comment
/// states exactly what is and is not claimed).
#[test]
fn resolved_glyph_stream_is_byte_identical_across_one_hundred_independent_resolutions() {
    let bytes = fixture_bytes();
    let mut previous: Option<Vec<ResolvedTextRun>> = None;
    for i in 0..100u32 {
        let tree = lift_part_tree(&bytes);
        let runs = resolve_slide_text_runs(&tree, &ClrMap::default(), &ColorScheme::default());
        if let Some(prev) = &previous {
            assert_eq!(
                &runs,
                prev,
                "resolution #{i} diverged from resolution #{}: shaping must be deterministic \
                 even for a run containing missing-glyph codepoints",
                i.saturating_sub(1)
            );
        }
        previous = Some(runs);
    }
}

/// The standing "overwriting an already-populated value, not just filling
/// an absent one" test-coverage discipline, applied here across SPEC-16's
/// third fixture specifically: resolve the (fully-covered) Cyrillic
/// fixture into a `let mut` binding first, then resolve *this* module's
/// own missing-glyph fixture into the same binding -- the second,
/// overwriting call must fully reflect the second fixture's own 5-glyph,
/// missing-glyph-bearing content, not a stale mix of the first fixture's
/// 14-glyph, fully-covered content.
#[test]
fn resolving_the_missing_glyph_fixture_into_an_already_populated_cyrillic_binding_fully_overwrites_it(
) {
    let cyrillic_bytes = corpus_pptx("07_i18n", "txt-gly-cyrillic-uppercase-baseline.pptx");
    let cyrillic_tree = lift_part_tree(&cyrillic_bytes);
    let mut runs =
        resolve_slide_text_runs(&cyrillic_tree, &ClrMap::default(), &ColorScheme::default());
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].text, "ДЕЖЗИЙКЛМНОПРС",
        "sanity: the first call really did resolve the Cyrillic fixture"
    );
    assert_eq!(
        runs[0].glyphs_emu.len(),
        14,
        "the Cyrillic fixture's own fourteen glyphs"
    );
    assert!(
        runs[0].glyphs_emu.iter().all(|g| g.glyph_id != 0),
        "sanity: the Cyrillic fixture has zero missing-glyph entries -- its own defining property"
    );

    // Overwrite, not append: same binding, this module's own fixture.
    let missing_glyph_tree = fixture_shape_tree();
    runs = resolve_slide_text_runs(
        &missing_glyph_tree,
        &ClrMap::default(),
        &ColorScheme::default(),
    );

    assert_eq!(
        runs.len(),
        1,
        "the overwritten result must reflect only the second fixture's own one run"
    );
    assert_eq!(
        runs[0].text, FIXTURE_TEXT,
        "the overwritten result's text must be this module's own fixture's text, not the \
         Cyrillic fixture's"
    );
    assert_eq!(
        runs[0].glyphs_emu.len(),
        5,
        "the overwritten result must have exactly this fixture's own five glyph slots, not the \
         Cyrillic fixture's fourteen -- a stale/leaked-state bug would show 14 here"
    );
    let gids: Vec<u32> = runs[0].glyphs_emu.iter().map(|g| g.glyph_id).collect();
    assert_eq!(
        gids,
        EXPECTED_GLYPH_IDS.to_vec(),
        "the overwritten result's glyph ids must be exactly this fixture's own, in order, \
         including both .notdef positions -- not a stale mix of the fully-covered Cyrillic run"
    );
}

/// Ties the shaping-level proof above to something actually observable:
/// the real render pipeline (the exact function `xenon render`'s CLI entry
/// point calls, `render_slide_by_index`) must paint real, non-blank ink
/// for this fixture's real Latin letters, not silently drop the whole run
/// (or panic) just because it also contains missing-glyph codepoints.
#[test]
fn real_cli_render_entry_point_paints_non_blank_ink_for_the_resolved_fixture() {
    let bytes = fixture_bytes();
    let png_bytes =
        render_slide_by_index(&bytes, Some(1), None, None).expect("the fixture must render");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert!(width > 0 && height > 0);
    let bbox = non_white_bbox(width, height, &pixels);
    assert!(
        bbox.is_some(),
        "the fixture's own real Latin letters must paint non-blank ink somewhere on the slide, \
         even with two missing-glyph codepoints interleaved among them"
    );
    let (bx0, by0, bx1, by1) = bbox.expect("checked above");
    assert!(
        bx1 > bx0 && by1 > by0,
        "painted ink must occupy a real area, not a single pixel"
    );

    // Render-level determinism (RN-INV-1's own claim, exercised again here
    // specifically through a fixture containing missing-glyph codepoints):
    // repeat renders must be byte-identical PNGs.
    for _ in 0..5 {
        let again = render_slide_by_index(&bytes, Some(1), None, None).expect("re-render");
        assert_eq!(
            again, png_bytes,
            "render must be byte-identical on repeat invocation"
        );
    }
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let width = info.width;
    let height = info.height;
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

fn non_white_bbox(width: u32, height: u32, pixels: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;
    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) * 4) as usize;
            if pixels[i..i + 4] != [255, 255, 255, 255] {
                found = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if found {
        Some((min_x, min_y, max_x, max_y))
    } else {
        None
    }
}
