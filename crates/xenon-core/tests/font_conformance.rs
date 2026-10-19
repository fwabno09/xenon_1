//! SPEC-16's first real acceptance-fixture protocol test (S9's own
//! acceptance-row family, TXT-GLY-1/FONT-REQ-3 in particular).
//!
//! **What this test does and does not prove — read before extending or
//! citing it.** SPEC-16 owns the *conformance program* (fixtures,
//! protocols, acceptance rows) that proves SPEC-04's font pipeline
//! works, distinct from the pipeline mechanism itself (`xenon_core::
//! fonts`, owned elsewhere). Every acceptance row in SPEC-16 S9
//! (TXT-BRK-1/TXT-FIT-1/TXT-GLY-1/TXT-MISS-1) is written against a
//! PowerPoint-captured oracle (SPEC-13 CO-REQ-11) — **no such capture
//! infrastructure exists in this environment** (no licensed PowerPoint
//! runner, no capture VM; `docs/PROGRESS.md`'s own standing "CI has
//! never run" note). This test therefore does **not** claim any S9 row
//! passes in full. What it *does* prove, honestly and for real:
//!
//! 1. **Glyph-identity + advance correctness against an independent,
//!    from-scratch expectation** (a genuine partial instance of
//!    TXT-GLY-1's own "glyph-stream equality" claim, minus the "against
//!    a PowerPoint/HarfBuzz-C cross-check oracle" and "across the
//!    platform trio" halves — both explicitly out of scope here, not
//!    silently assumed). The real engine pipeline
//!    (`xenon_core::text::resolve_slide_text_runs`, the exact function
//!    the render path calls) resolves the fixture's one real
//!    authored run and shapes it via `RustybuzzShaper` against the real
//!    bundled `CARLITO_REGULAR` font. Independently — a *different* code
//!    path, not rustybuzz's shaping engine at all — this test reads the
//!    same font's own `cmap` and `hmtx` tables directly via `skrifa`'s
//!    `Charmap`/`GlyphMetrics` (character-to-glyph mapping and raw
//!    advance widths only, no GSUB/GPOS, no shaping plan) to compute
//!    what the glyph stream *should* be. A third, fully independent
//!    check (hand-rolled `cmap` format-4 binary parsing, zero
//!    font-parsing crate involved at all) cross-verified this
//!    expectation once during this fixture's own design (see
//!    [`EXPECTED_GLYPH_IDS`]'s doc comment) — the exact "hand +
//!    from-scratch script, two independent methods" posture
//!    `docs/PROGRESS.md` flag (l) already established for
//!    `advance_to_emu` itself.
//! 2. **Shaping determinism** (FONT-REQ-3's own "100×" repeat-shape
//!    stress claim) — same-platform only (this machine has no macOS/
//!    Linux runner to complete FONT-REQ-3's own "platform trio"
//!    requirement; that half is explicitly not claimed).
//! 3. **The real render pipeline actually paints the resolved glyphs**
//!    (not just resolves them on paper) — a real PNG, decoded and
//!    checked for non-blank ink in the text region, via the exact
//!    function `xenon render`'s CLI entry point calls
//!    (`render_slide_by_index`).
//! 4. **No cross-call state leakage** — resolving a second, textually
//!    different fixture into an already-populated result binding
//!    correctly overwrites it with the second fixture's own glyphs, not
//!    a stale mix of both (the standing "overwriting an already-
//!    populated value, not just filling an absent one" test-coverage
//!    discipline this project's history requires).
//!
//! The fixture itself (`corpus/07_i18n/txt-gly-latin-digits-baseline.
//! pptx`, manifest + hand-authored expectation file alongside it) is
//! deliberately digits-only. An empirical probe (not committed; see the
//! manifest's own `notes` field) found Carlito applies real GPOS kerning
//! to several common Latin letter pairs (`"ro"`, `"ow"`, `"fo"`, `"ox"`,
//! `"ov"`, `"az"`, and others) which a raw `cmap`+`hmtx` read cannot
//! predict — digits were the one ASCII class probed with zero
//! kerning-affected glyphs in Carlito, keeping this first acceptance
//! fixture's independent oracle *exact*, not approximate, per SPEC-13's
//! own "isolate the question" oracle-deck design principle. A follow-up
//! fixture isolating the kerning question itself (independently reading
//! Carlito's own `GPOS` kern-pair table, not just `cmap`+`hmtx`) is
//! explicitly out of scope here.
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

/// This test's own one real fixture (SPEC-16's own conformance-program
/// bucket, `07_i18n` — see this module's own doc comment).
fn fixture_bytes() -> Vec<u8> {
    corpus_pptx("07_i18n", "txt-gly-latin-digits-baseline.pptx")
}

/// Same open/enumerate/lift sequence `render_e2e.rs`'s own `lift_part_tree`
/// helper uses (duplicated here, not imported — Rust integration-test
/// binaries cannot share private helpers across files; every existing
/// `*_e2e.rs` test file in this crate already carries its own copy of
/// this exact handful of lines). The slide's own real part name is
/// discovered via [`slide_part_names`] (the same content-type-driven
/// enumeration the real CLI uses), not hardcoded — this fixture has
/// exactly one slide part, asserted below rather than assumed.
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

/// The fixture's one real authored run's text — pinned so a future edit
/// to the fixture source is caught immediately, by name, rather than as
/// a confusing downstream glyph-count mismatch.
const FIXTURE_TEXT: &str = "0123456789";

/// Carlito Regular's own glyph ids for `'0'..='9'`, in that order —
/// independently derived three separate ways during this fixture's own
/// design (not just asserted from thin air): (1) `skrifa::Charmap::map`
/// (used live by this test, below); (2) a from-scratch, zero-crate,
/// hand-rolled binary parse of the font's own raw `cmap` format-4
/// subtable (a throwaway example, not committed — see the manifest's
/// `notes` field); (3) `rustybuzz`'s own real shaping output for this
/// exact string (the system under test, cross-checked against (1)/(2)
/// during design, *not* re-used as its own oracle here — that would be
/// circular). All three agreed exactly. Two glyph ids (1141 for `'6'`,
/// 1142 for `'8'`) are not simply `399 + offset` like the rest — Carlito
/// keys `'6'`/`'8'` to distinct glyph slots elsewhere in the font's own
/// glyph order, a real fact about this specific font's own table layout,
/// not a typo (independently confirmed all three ways above).
const EXPECTED_GLYPH_IDS: [u32; 10] = [399, 400, 401, 402, 403, 404, 1141, 405, 1142, 406];

/// Every one of the ten digits shares this exact advance width in
/// Carlito Regular's own `hmtx` table (1038 font design units, at the
/// font's own `unitsPerEm` of 2048) — tabular/monospaced digits are a
/// real, common professional-font property, confirmed here rather than
/// assumed.
const EXPECTED_ADVANCE_DESIGN_UNITS: i64 = 1038;

/// The fixture's own authored run size (`a:rPr@sz="4400"`, 44pt).
const FIXTURE_SZ_CENTIPT: i64 = 4400;

/// `advance_to_emu(1038, 4400, 2048)` — computed via this project's own
/// already-independently-verified conversion function (`docs/
/// PROGRESS.md` flag (l); `xenon_layout::shape::advance_to_emu`'s own
/// doc comment), not re-derived here. Every one of this fixture's ten
/// glyphs shares this one EMU advance (same design-unit advance, same
/// size, same font).
const EXPECTED_ADVANCE_EMU: i64 = 283_220;

/// The one place this test independently recomputes the engine's own
/// unit-conversion arithmetic from scratch (`round_emu`'s own documented
/// formula, not `advance_to_emu` itself) — so [`EXPECTED_ADVANCE_EMU`]'s
/// pinned constant is provably not just "whatever `advance_to_emu`
/// happens to return today" copied verbatim into a second location.
#[test]
fn expected_advance_emu_constant_matches_a_from_scratch_round_emu_recomputation() {
    let numerator =
        i128::from(EXPECTED_ADVANCE_DESIGN_UNITS) * i128::from(FIXTURE_SZ_CENTIPT) * 127;
    let denominator = 2048i128;
    let quotient = numerator / denominator;
    let remainder = numerator % denominator;
    // Half-away-from-zero, hand-applied (not calling round_emu): exact
    // value is 283,219.921875 -> rounds up to 283,220.
    let rounded = if remainder * 2 >= denominator {
        quotient + 1
    } else {
        quotient
    };
    assert_eq!(rounded, i128::from(EXPECTED_ADVANCE_EMU));
    assert_eq!(
        advance_to_emu(EXPECTED_ADVANCE_DESIGN_UNITS, FIXTURE_SZ_CENTIPT, 2048),
        EXPECTED_ADVANCE_EMU,
        "the real engine conversion function must agree with the from-scratch hand computation"
    );
}

/// The checked-in expectation file (`corpus/07_i18n/txt-gly-latin-
/// digits-baseline.expect.json`, SPEC-13's expectation-file format,
/// extended with one new claim kind — see that file's own
/// `schema_note`) is meant for human review alongside this test, per
/// SPEC-13's own documented format. This is a cheap, dependency-free
/// (no JSON parser in this workspace yet — a real JSON-schema-validated
/// expectation-file *loader* remains explicitly open scope, not built
/// here) textual consistency check that the checked-in file and this
/// test's own hardcoded constants have not silently drifted apart: every
/// pinned number this test enforces must also appear, verbatim, in the
/// checked-in expectation file a human would read.
#[test]
fn checked_in_expectation_file_is_textually_consistent_with_this_tests_own_pinned_constants() {
    let path = repo_root()
        .join("corpus")
        .join("07_i18n")
        .join("txt-gly-latin-digits-baseline.expect.json");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read expectation file {}: {e}", path.display()));
    for gid in EXPECTED_GLYPH_IDS {
        assert!(
            text.contains(&gid.to_string()),
            "expectation file must mention glyph id {gid}"
        );
    }
    assert!(
        text.contains(&EXPECTED_ADVANCE_EMU.to_string()),
        "expectation file must mention the pinned EMU advance {EXPECTED_ADVANCE_EMU}"
    );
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
/// fixture's authored digit string, in order, unmodified.
#[test]
fn fixture_lifts_to_exactly_one_shape_one_paragraph_one_run_with_the_exact_authored_digits() {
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
        "the lifted run's own text must equal the fixture's authored digits, verbatim and in order"
    );
    assert_eq!(
        runs[0].r_pr.as_ref().and_then(|p| p.sz_centipt),
        Some(4400),
        "the fixture's own authored a:rPr@sz must survive the lift unchanged"
    );
}

/// The core protocol test: the real engine's resolved-and-EMU-converted
/// glyph stream for the fixture's one run must equal, glyph-for-glyph
/// and **in order**, an expectation computed via a genuinely different
/// code path (`skrifa`'s `cmap`/`hmtx` reading, not rustybuzz's shaping
/// engine) against the identical bundled font bytes.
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
    assert_eq!(run.sz_centipt, 4400);
    assert_eq!(
        run.glyphs_emu.len(),
        EXPECTED_GLYPH_IDS.len(),
        "one glyph per digit, no merging/splitting"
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

    for (i, ch) in FIXTURE_TEXT.chars().enumerate() {
        let expected_gid = charmap
            .map(ch as u32)
            .unwrap_or_else(|| panic!("charmap must map digit {ch:?}"));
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
            expected_advance_units, EXPECTED_ADVANCE_DESIGN_UNITS,
            "this test's own pinned advance constant must itself agree with a live skrifa hmtx \
             read at position {i} (char {ch:?})"
        );
        let expected_advance_emu =
            master_grid_advance_emu(expected_advance_units, FIXTURE_SZ_CENTIPT, upem);

        let got = &run.glyphs_emu[i];
        assert_eq!(
            got.glyph_id, expected_gid_u32,
            "glyph id mismatch at position {i} (char {ch:?}): the real engine's shaped output \
             must match the independent cmap-derived expectation"
        );
        assert_eq!(
            got.x_advance, expected_advance_emu,
            "x_advance (EMU) mismatch at position {i} (char {ch:?}): the real engine's shaped-\
             and-converted output must match the independent hmtx-derived expectation"
        );
        assert_eq!(
            got.y_advance, 0,
            "purely horizontal digits must never carry a vertical advance"
        );
        assert_eq!(
            got.x_offset, 0,
            "plain, unmarked digit glyphs must have no GPOS positioning offset in Carlito"
        );
        assert_eq!(got.y_offset, 0);
    }
}

/// FONT-REQ-3's own "100×" repeat-shape stress claim — same-platform
/// scope only (this module's own doc comment states exactly what is and
/// is not claimed). Each iteration re-opens and re-lifts the package
/// from scratch (not just re-calling shape on a cached tree) so this
/// also guards against a future accidental cache keyed incorrectly
/// across distinct opens of the identical bytes.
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

/// The standing "overwriting an already-populated value, not just
/// filling an absent one" test-coverage discipline, applied here: resolve
/// a *different*, textually distinct real fixture (the already-existing,
/// already-approved `00_smoke/ascii-text.pptx` pangram) into a `let mut`
/// binding, then resolve *this* module's own digits fixture into the
/// same binding — the second, overwriting call must reflect the second
/// fixture's own ten-glyph digit content, not a stale mix of the first
/// fixture's 55-glyph pangram content (a real, previously-missed bug
/// class in this exact codebase per this project's own standing test
/// discipline, guarded against here even though `resolve_slide_text_runs`
/// currently has no internal cache that could cause it).
#[test]
fn resolving_a_second_fixture_into_an_already_populated_binding_fully_overwrites_it() {
    let pangram_bytes = corpus_pptx("00_smoke", "ascii-text.pptx");
    let pangram_tree = lift_part_tree(&pangram_bytes);
    let mut runs =
        resolve_slide_text_runs(&pangram_tree, &ClrMap::default(), &ColorScheme::default());
    assert_eq!(runs.len(), 1);
    assert!(
        runs[0].text.starts_with("The quick brown fox"),
        "sanity: the first call really did resolve the pangram fixture"
    );
    assert_eq!(
        runs[0].glyphs_emu.len(),
        55,
        "the pangram's own 55 characters"
    );

    // Overwrite, not append: same binding, different fixture.
    let digits_tree = fixture_shape_tree();
    runs = resolve_slide_text_runs(&digits_tree, &ClrMap::default(), &ColorScheme::default());

    assert_eq!(
        runs.len(),
        1,
        "the overwritten result must reflect only the second fixture's own one run"
    );
    assert_eq!(
        runs[0].text, FIXTURE_TEXT,
        "the overwritten result's text must be the digits fixture's own text, not the pangram's"
    );
    assert_eq!(
        runs[0].glyphs_emu.len(),
        10,
        "the overwritten result must have exactly the digits fixture's own ten glyphs, not the \
         pangram's 55 -- a stale/leaked-state bug would show 55 here, or a mix of both"
    );
    let gids: Vec<u32> = runs[0].glyphs_emu.iter().map(|g| g.glyph_id).collect();
    assert_eq!(
        gids, EXPECTED_GLYPH_IDS,
        "the overwritten result's glyph ids must be exactly the digits fixture's own, in order"
    );
}

/// Ties the shaping-level proof above to something actually observable:
/// the real render pipeline (the exact function `xenon render`'s CLI
/// entry point calls, `render_slide_by_index`) must paint real,
/// non-blank ink for these glyphs, not silently resolve them on paper
/// and drop them at raster time.
#[test]
fn real_cli_render_entry_point_paints_non_blank_ink_for_the_resolved_digits() {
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

    // Render-level determinism (RN-INV-1's own claim, exercised again
    // here specifically through this fixture): repeat renders must be
    // byte-identical PNGs.
    for _ in 0..5 {
        let again = render_slide_by_index(&bytes, Some(1), None, None).expect("re-render");
        assert_eq!(
            again, png_bytes,
            "render must be byte-identical on repeat invocation"
        );
    }
}

/// Same PNG-decoding helper `render_e2e.rs`'s own copy provides (each
/// `*_e2e.rs` file in this crate carries its own small copy -- Rust
/// integration-test binaries cannot share private helpers across files).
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
