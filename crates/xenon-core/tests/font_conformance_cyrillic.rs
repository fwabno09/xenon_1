//! SPEC-16's **second** real acceptance-fixture protocol test (round two of
//! the conformance program `crates/xenon-core/tests/font_conformance.rs`
//! started), extending — not repeating — that first fixture's own
//! methodology to a genuinely different script and a genuinely different
//! glyph-advance shape.
//!
//! **What is different here from `font_conformance.rs`, concretely** (read
//! that file's own module doc comment first; this one only states the
//! deltas):
//! 1. **Script**: Cyrillic uppercase letters (`corpus/07_i18n/txt-gly-
//!    cyrillic-uppercase-baseline.pptx`, the 14-letter run "ДЕЖЗИЙКЛМНОПРС",
//!    U+0414..U+0421), not Latin ASCII digits — the "Latin/Cyrillic/Greek"
//!    row of SPEC-16's own "Script conformance program" table
//!    ("shaped-advance sequences match rustybuzz oracle exactly"), a
//!    different row of that table than the digits fixture exercised.
//! 2. **Non-uniform advances**: every one of these 14 glyphs has its own
//!    distinct `hmtx` advance (970..1751 design units) — the digits
//!    fixture's ten glyphs all shared one tabular advance (1038 units),
//!    which could not have caught a bug that scrambled *which* advance
//!    went with *which* glyph (e.g. an off-by-one zip between the glyph-id
//!    list and the advance list) as long as every value in the list was
//!    still present somewhere. This fixture's own per-position assertions
//!    (below) close exactly that gap: order and pairing both matter here
//!    in a way a uniform-advance fixture cannot test.
//! 3. **Independent oracle, three ways, one of them not skrifa/Rust at
//!    all**: like the digits fixture, this test itself reads the bundled
//!    font's own `cmap`/`hmtx` live via `skrifa` (a different code path
//!    from `rustybuzz`'s shaping engine, the system under test). Beyond
//!    that, every one of this fixture's 14 EMU values was independently
//!    recomputed a *third* way during this fixture's design — a standalone
//!    Python script applying `round_emu`'s own documented half-away-from-
//!    zero formula by hand, zero Rust/skrifa/rustybuzz code involved at
//!    all — and matched exactly (see the checked-in expectation file's own
//!    `derivation_note`).
//! 4. **Kerning-exclusion method, stated as a real empirical result, not
//!    an assumption**: an empirical probe (not committed — see the
//!    manifest's own `notes` field) shaped the *entire* uppercase Cyrillic
//!    alphabet as one 32-letter run and found GPOS-kerning-driven
//!    mismatches (contextual glyph/advance differing from the same letter
//!    shaped alone) at 7 of 32 positions (Г, Т, У, Ф, Ц, Щ, Ю) — this
//!    fixture's own 14-letter run is the longest *contiguous* kerning-free
//!    substring the probe found, the same "isolate the question" posture
//!    the digits fixture's own notes field already established, applied
//!    here to a script where the kerning-affected set is a real, different,
//!    newly-discovered set of pairs (not just "the same Latin ones again").
//!
//! **What this test does not prove** — identical scope statement to
//! `font_conformance.rs`'s own: no PowerPoint/HarfBuzz-C cross-check
//! oracle exists in this environment (SPEC-13 CO-REQ-11 capture
//! infrastructure), and the "100x" FONT-REQ-3 stress claim is same-platform
//! only. This test does not exercise `xenon_core::render`'s own family/
//! weight *re-shaping* path (`resolve_run_font`/`text_run_to_glyph_run`,
//! reached only for non-Regular-Carlito runs) — this fixture's run is
//! plain, unbolded, unitalicized, with no authored `a:latin` override, so
//! it resolves to the same `CARLITO_REGULAR` + `resolve_slide_text_runs`
//! code path the digits fixture already covers; proving the bold/italic/
//! non-Carlito-family reshape path against an independent oracle remains
//! explicitly open scope, not claimed here either.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use skrifa::{FontRef, MetadataProvider};
use xenon_core::fonts::CARLITO_REGULAR;
use xenon_core::render::{render_slide_by_index, slide_part_names};
use xenon_core::text::{resolve_slide_text_runs, ResolvedTextRun};
use xenon_core::theme::{ClrMap, ColorScheme};
use xenon_layout::shape::advance_to_emu;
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

/// This test's own fixture (SPEC-16's own `07_i18n` conformance bucket —
/// see this module's own doc comment for exactly how it differs from
/// `font_conformance.rs`'s digits fixture).
fn fixture_bytes() -> Vec<u8> {
    corpus_pptx("07_i18n", "txt-gly-cyrillic-uppercase-baseline.pptx")
}

/// Same open/enumerate/lift sequence `font_conformance.rs`'s own
/// `lift_part_tree` helper uses (duplicated, not imported — Rust
/// integration-test binaries cannot share private helpers across files;
/// every existing `*_e2e.rs`/`font_conformance.rs` test file in this crate
/// already carries its own copy of this exact handful of lines).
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

/// The fixture's one real authored run's text — 14 uppercase Cyrillic
/// letters, Д (U+0414) through С (U+0421) inclusive, pinned so a future
/// edit to the fixture source is caught immediately, by name, rather than
/// as a confusing downstream glyph-count mismatch.
const FIXTURE_TEXT: &str = "ДЕЖЗИЙКЛМНОПРС";

/// Carlito Regular's own glyph ids for each letter of [`FIXTURE_TEXT`], in
/// that exact order — independently derived via a live `skrifa::Charmap::
/// map` read in the test below, and cross-checked once more during this
/// fixture's design against the `derivation_note` field of the checked-in
/// expectation file (a from-scratch Python recomputation of the EMU values
/// these glyph ids feed into — see this module's own doc comment, point 3).
/// Several of these (1679, 2485, 1798, 1719, 1824, 1855, 1656) are not
/// small sequential offsets from their neighbors — a real fact about
/// Carlito's own Cyrillic glyph-index layout (mirroring the analogous '6'/
/// '8' observation `font_conformance.rs` already recorded for Latin
/// digits), not a typo.
const EXPECTED_GLYPH_IDS: [u32; 14] = [
    243, 1679, 244, 245, 246, 2485, 247, 248, 1798, 1719, 1824, 252, 1855, 1656,
];

/// Carlito Regular's own `hmtx` design-unit advance for each letter of
/// [`FIXTURE_TEXT`], in the same order as [`EXPECTED_GLYPH_IDS`] —
/// deliberately **non-uniform** (970..1751), unlike the digits fixture's
/// tabular, all-identical advances: this is the property that lets this
/// fixture's own per-position assertions below catch a glyph-id/advance
/// pairing bug (e.g. an off-by-one zip) that a uniform-advance fixture
/// could not.
const EXPECTED_ADVANCE_DESIGN_UNITS: [i64; 14] = [
    1319, 1000, 1640, 970, 1314, 1314, 1112, 1251, 1751, 1276, 1356, 1273, 1058, 1092,
];

/// The fixture's own authored run size (`a:rPr@sz="3200"`, 32pt).
const FIXTURE_SZ_CENTIPT: i64 = 3200;

/// `advance_to_emu(advance_units, 3200, 2048)` applied to each of
/// [`EXPECTED_ADVANCE_DESIGN_UNITS`] in order — independently recomputed a
/// third way (standalone Python, `round_emu`'s own half-away-from-zero
/// formula applied by hand, zero Rust/skrifa/rustybuzz involved) during
/// this fixture's design; see the checked-in expectation file's own
/// `derivation_note`.
const EXPECTED_ADVANCE_EMU: [i64; 14] = [
    261_739, 198_438, 325_438, 192_484, 260_747, 260_747, 220_663, 248_245, 347_464, 253_206,
    269_081, 252_611, 209_947, 216_694,
];

/// The one place this test independently recomputes the engine's own
/// unit-conversion arithmetic from scratch (`round_emu`'s own documented
/// formula, not `advance_to_emu` itself) for one representative value —
/// the widest glyph in this fixture (М, 1751 design units, index 8) — so
/// [`EXPECTED_ADVANCE_EMU`]'s pinned constants are provably not just
/// "whatever `advance_to_emu` happens to return today" copied verbatim
/// into a second location. Mirrors `font_conformance.rs`'s own analogous
/// test exactly, applied to a different (and non-exact-half) input this
/// time: `1751 * 3200 * 127 = 711,606,400`; `711,606,400 / 2048 =
/// 347,464.0625`, which rounds down (not an exact half) to 347,464.
#[test]
fn widest_glyph_expected_advance_emu_matches_a_from_scratch_round_emu_recomputation() {
    let advance_units = EXPECTED_ADVANCE_DESIGN_UNITS[8];
    assert_eq!(advance_units, 1751, "sanity: index 8 is the М glyph");
    let numerator = i128::from(advance_units) * FIXTURE_SZ_CENTIPT as i128 * 127;
    let denominator = 2048i128;
    let quotient = numerator / denominator;
    let remainder = numerator % denominator;
    assert_eq!(numerator, 711_606_400, "hand-computed numerator");
    // Half-away-from-zero, hand-applied (not calling round_emu): exact
    // value is 347,464.0625 -> rounds down (remainder*2 < denominator).
    let rounded = if remainder * 2 >= denominator {
        quotient + 1
    } else {
        quotient
    };
    assert_eq!(rounded, i128::from(EXPECTED_ADVANCE_EMU[8]));
    assert_eq!(
        advance_to_emu(advance_units, FIXTURE_SZ_CENTIPT, 2048),
        EXPECTED_ADVANCE_EMU[8],
        "the real engine conversion function must agree with the from-scratch hand computation"
    );
}

/// Every one of [`EXPECTED_ADVANCE_EMU`]'s 14 entries must equal
/// `advance_to_emu` applied to the matching [`EXPECTED_ADVANCE_DESIGN_UNITS`]
/// entry, position by position — not just the one hand-verified sample
/// above. This is the array-wide sibling of that single-sample test.
#[test]
fn every_expected_advance_emu_entry_matches_advance_to_emu_for_its_own_design_unit_entry() {
    for i in 0..EXPECTED_GLYPH_IDS.len() {
        assert_eq!(
            advance_to_emu(EXPECTED_ADVANCE_DESIGN_UNITS[i], FIXTURE_SZ_CENTIPT, 2048),
            EXPECTED_ADVANCE_EMU[i],
            "mismatch at position {i} (glyph id {})",
            EXPECTED_GLYPH_IDS[i]
        );
    }
}

/// The checked-in expectation file (`corpus/07_i18n/txt-gly-cyrillic-
/// uppercase-baseline.expect.json`) is meant for human review alongside
/// this test. This is the same cheap, dependency-free textual consistency
/// check `font_conformance.rs`'s own analogous test performs: every pinned
/// number/string this test enforces must also appear, verbatim, in the
/// checked-in expectation file a human would read.
#[test]
fn checked_in_expectation_file_is_textually_consistent_with_this_tests_own_pinned_constants() {
    let path = repo_root()
        .join("corpus")
        .join("07_i18n")
        .join("txt-gly-cyrillic-uppercase-baseline.expect.json");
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

/// The one real authored run in the fixture, resolved through the exact
/// same open -> lift -> shape tree the render path uses.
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

/// Structural check (not just "some text exists somewhere"): exactly one
/// shape, one paragraph, one run, and that run's own text is exactly the
/// fixture's authored Cyrillic string, in order, unmodified.
#[test]
fn fixture_lifts_to_exactly_one_shape_one_paragraph_one_run_with_the_exact_authored_letters() {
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
        "the lifted run's own text must equal the fixture's authored Cyrillic letters, verbatim \
         and in order"
    );
    assert_eq!(
        runs[0].r_pr.as_ref().and_then(|p| p.sz_centipt),
        Some(3200),
        "the fixture's own authored a:rPr@sz must survive the lift unchanged"
    );
}

/// The core protocol test: the real engine's resolved-and-EMU-converted
/// glyph stream for the fixture's one run must equal, glyph-for-glyph and
/// **in order**, an expectation computed via a genuinely different code
/// path (`skrifa`'s `cmap`/`hmtx` reading, not rustybuzz's shaping engine)
/// against the identical bundled font bytes — **and** each glyph's own
/// individually-distinct advance must land at its own matching position,
/// not merely appear somewhere in the output (see this module's own doc
/// comment, point 2, for why non-uniform advances matter here).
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
    assert_eq!(run.sz_centipt, 3200);
    assert_eq!(
        run.glyphs_emu.len(),
        EXPECTED_GLYPH_IDS.len(),
        "one glyph per Cyrillic letter, no merging/splitting"
    );

    // Sanity: this fixture's own expectation table is genuinely
    // non-uniform (guards against a copy-paste of the digits fixture's
    // own tabular-advance pattern into this file by mistake).
    let distinct_advances: std::collections::BTreeSet<i64> =
        EXPECTED_ADVANCE_EMU.iter().copied().collect();
    assert!(
        distinct_advances.len() > 1,
        "this fixture's whole point is non-uniform advances; got only one distinct value"
    );

    // Live independent oracle: skrifa's own cmap + hmtx reading, zero
    // rustybuzz/GSUB/GPOS involvement.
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
        let expected_gid = charmap
            .map(ch as u32)
            .unwrap_or_else(|| panic!("charmap must map Cyrillic letter {ch:?}"));
        let expected_gid_u32: u32 = expected_gid.into();
        assert_eq!(
            expected_gid_u32, EXPECTED_GLYPH_IDS[i],
            "this test's own pinned glyph-id table must itself agree with a live skrifa charmap \
             read at position {i} (char {ch:?})"
        );
        let expected_advance_units = metrics
            .advance_width(expected_gid)
            .unwrap_or_else(|| panic!("hmtx must have an advance for glyph {expected_gid_u32}"))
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
            got.glyph_id, expected_gid_u32,
            "glyph id mismatch at position {i} (char {ch:?}): the real engine's shaped output \
             must match the independent cmap-derived expectation"
        );
        assert_eq!(
            got.x_advance,
            master_grid_advance_emu(expected_advance_units, FIXTURE_SZ_CENTIPT, upem),
            "x_advance (EMU) mismatch at position {i} (char {ch:?}): the real engine's shaped-\
             and-converted output must match the independent hmtx-derived expectation (on the \
             master-unit grid) -- and, critically, this glyph's own distinct advance, not some \
             other position's"
        );
        assert_eq!(
            got.y_advance, 0,
            "purely horizontal Cyrillic text must never carry a vertical advance"
        );
        assert_eq!(
            got.x_offset, 0,
            "plain, unmarked Cyrillic glyphs must have no GPOS positioning offset in this \
             kerning-free 14-letter run"
        );
        assert_eq!(got.y_offset, 0);
    }
}

/// FONT-REQ-3's own "100x" repeat-shape stress claim, applied to this
/// fixture — same-platform scope only (this module's own doc comment
/// states exactly what is and is not claimed). Each iteration re-opens and
/// re-lifts the package from scratch (not just re-calling shape on a
/// cached tree) so this also guards against a future accidental cache
/// keyed incorrectly across distinct opens of the identical bytes.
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
                "resolution #{i} diverged from resolution #{}: shaping must be deterministic",
                i.saturating_sub(1)
            );
        }
        previous = Some(runs);
    }
}

/// The standing "overwriting an already-populated value, not just filling
/// an absent one" test-coverage discipline, applied here across SPEC-16's
/// own *two* acceptance fixtures specifically (a different pairing from
/// `font_conformance.rs`'s own pangram-then-digits overwrite test): resolve
/// the digits fixture (10 glyphs, one shared tabular advance) into a
/// `let mut` binding first, then resolve *this* module's own Cyrillic
/// fixture (14 glyphs, all-distinct advances) into the same binding — the
/// second, overwriting call must fully reflect the second fixture's own
/// 14-glyph, non-uniform-advance content, not a stale mix of the first
/// fixture's 10-glyph uniform-advance content (a real, previously-missed
/// bug class in this exact codebase per this project's own standing test
/// discipline, guarded against here even though `resolve_slide_text_runs`
/// currently has no internal cache that could cause it).
#[test]
fn resolving_the_cyrillic_fixture_into_an_already_populated_digits_binding_fully_overwrites_it() {
    let digits_bytes = corpus_pptx("07_i18n", "txt-gly-latin-digits-baseline.pptx");
    let digits_tree = lift_part_tree(&digits_bytes);
    let mut runs =
        resolve_slide_text_runs(&digits_tree, &ClrMap::default(), &ColorScheme::default());
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].text, "0123456789",
        "sanity: the first call really did resolve the digits fixture"
    );
    assert_eq!(
        runs[0].glyphs_emu.len(),
        10,
        "the digits fixture's own ten glyphs"
    );
    let digits_advances: std::collections::BTreeSet<i64> =
        runs[0].glyphs_emu.iter().map(|g| g.x_advance).collect();
    assert_eq!(
        digits_advances.len(),
        1,
        "sanity: the digits fixture really is all-one-advance (its own defining property)"
    );

    // Overwrite, not append: same binding, this module's own fixture.
    let cyrillic_tree = fixture_shape_tree();
    runs = resolve_slide_text_runs(&cyrillic_tree, &ClrMap::default(), &ColorScheme::default());

    assert_eq!(
        runs.len(),
        1,
        "the overwritten result must reflect only the second fixture's own one run"
    );
    assert_eq!(
        runs[0].text, FIXTURE_TEXT,
        "the overwritten result's text must be the Cyrillic fixture's own text, not the digits'"
    );
    assert_eq!(
        runs[0].glyphs_emu.len(),
        14,
        "the overwritten result must have exactly the Cyrillic fixture's own fourteen glyphs, \
         not the digits fixture's ten -- a stale/leaked-state bug would show 10 here, or a mix \
         of both"
    );
    let gids: Vec<u32> = runs[0].glyphs_emu.iter().map(|g| g.glyph_id).collect();
    assert_eq!(
        gids, EXPECTED_GLYPH_IDS,
        "the overwritten result's glyph ids must be exactly the Cyrillic fixture's own, in order"
    );
    let advances: Vec<i64> = runs[0].glyphs_emu.iter().map(|g| g.x_advance).collect();
    let expected_on_the_grid: Vec<i64> = EXPECTED_ADVANCE_DESIGN_UNITS
        .iter()
        .map(|&units| master_grid_advance_emu(units, FIXTURE_SZ_CENTIPT, 2048))
        .collect();
    assert_eq!(
        advances, expected_on_the_grid,
        "the overwritten result's advances must be exactly the Cyrillic fixture's own \
         non-uniform sequence, in order -- not the digits fixture's stale uniform value"
    );
}

/// Ties the shaping-level proof above to something actually observable:
/// the real render pipeline (the exact function `xenon render`'s CLI entry
/// point calls, `render_slide_by_index`) must paint real, non-blank ink
/// for these Cyrillic glyphs, not silently resolve them on paper and drop
/// them at raster time.
#[test]
fn real_cli_render_entry_point_paints_non_blank_ink_for_the_resolved_cyrillic_letters() {
    let bytes = fixture_bytes();
    let png_bytes =
        render_slide_by_index(&bytes, Some(1), None, None).expect("the fixture must render");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert!(width > 0 && height > 0);
    let bbox = non_white_bbox(width, height, &pixels);
    assert!(
        bbox.is_some(),
        "the fixture's own real text run must paint non-blank ink somewhere on the slide"
    );
    let (bx0, by0, bx1, by1) = bbox.expect("checked above");
    assert!(
        bx1 > bx0 && by1 > by0,
        "painted ink must occupy a real area, not a single pixel"
    );

    // Render-level determinism (RN-INV-1's own claim, exercised again here
    // specifically through this fixture): repeat renders must be
    // byte-identical PNGs.
    for _ in 0..5 {
        let again = render_slide_by_index(&bytes, Some(1), None, None).expect("re-render");
        assert_eq!(
            again, png_bytes,
            "render must be byte-identical on repeat invocation"
        );
    }
}

/// Same PNG-decoding helper `font_conformance.rs`'s/`render_e2e.rs`'s own
/// copies provide (each `*_e2e.rs`/font-conformance test file in this
/// crate carries its own small copy -- Rust integration-test binaries
/// cannot share private helpers across files).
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
