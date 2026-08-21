//! SPEC-15 OOXML Feature Coverage Matrix -- round-3 extension checks.
//!
//! `crates/xenon-verify/tests/coverage_grid.rs` (round 1, untouched by this
//! file) already proves the *whole* checked-in `tools/coverage-grid.json`
//! is schema-valid, every Modeled row's handler names a real symbol, and
//! every cited fixture resolves to a real corpus manifest -- so it already
//! covers this round's 3 new rows generically, for free, the moment they
//! land in the JSON.
//!
//! This file adds what that generic pass, by construction, cannot: pins
//! specific to round 3's own content, mirroring
//! `coverage_grid_round2_rows.rs`'s own structure exactly (same doc-comment
//! reasoning, same test shapes) so a later silent edit to *this* round's
//! own rows (an id typo, a state flip, a handler quietly repointed at some
//! other symbol that happens to still exist, a row dropped entirely) fails
//! a *targeted* test naming exactly what regressed, not just "some row
//! somewhere is wrong". Per this project's standing test-quality rules:
//! checks ORDER/STRUCTURE (row identity plus exact position after round
//! 2's own 3 rows) and OVERWRITING an already-populated value (not just an
//! absent one -- two of round 3's three new rows reuse the "theme" family
//! round 1's own `theme-color-scheme` row already uses, so a lookup bug
//! that returns the *first* "theme" row instead of a *specific* row id
//! would silently pass a presence-only check).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use xenon_verify::coverage::{parse_grid, Grid, GridRow, State};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn load_grid() -> Grid {
    let path = workspace_root().join("tools").join("coverage-grid.json");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    parse_grid(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
}

/// The exact round-3 row ids, in the exact order this round appended them
/// (immediately after round 2's own 3rd and final row,
/// `document-kind-field-hardcoded-not-content-type-detected`, at index 12).
const ROUND3_ROW_IDS_IN_ORDER: [&str; 3] = [
    "theme-font-scheme-major-minor-typeface",
    "slide-master-color-map-clrmap",
    "shape-effects-shadow-raw",
];

fn find_row<'a>(grid: &'a Grid, row_id: &str) -> &'a GridRow {
    // Deliberately the naive linear scan a hand-written lookup would use --
    // NOT `grid.rows.iter().find(...)` wrapped in anything cleverer -- so
    // this test's own plumbing cannot mask an accidental duplicate the way
    // a keyed map (last-insert-wins) silently would.
    let matches: Vec<&GridRow> = grid.rows.iter().filter(|r| r.row == row_id).collect();
    assert_eq!(
        matches.len(),
        1,
        "expected exactly one row with id {row_id:?}, found {} -- \
         (0 = row missing/renamed; >1 = a duplicate id slipped past validate_schema \
         at the JSON level, which this file's own load path does not itself re-run)",
        matches.len()
    );
    matches[0]
}

/// STRUCTURE/ORDER: rows 0..10 are round 1's, rows 10..13 are round 2's
/// (both pinned by `coverage_grid_round2_rows.rs`); this round appends
/// exactly 3 more at indices 13..16, in a specific order, touching none of
/// the prior 13. A refactor that re-sorted the array (e.g. alphabetically,
/// or grouped by `family`) would keep every id "present" but silently fail
/// this test. A later round appended 2 more still, at indices 16..18
/// (`raster-image-decode-png-jpeg-gif`, `metafile-emf-wmf-placeholder-poster`
/// -- a stale SPEC-15 media-family coverage fix), which this test's own
/// `[13..16]` slice below deliberately does not assert anything about, the
/// same way this test's own doc comment already disclaims round 2's slice
/// asserting anything about what round 3 appends.
#[test]
fn round3_rows_are_appended_after_round2s_three_in_the_authored_order() {
    let grid = load_grid();
    assert_eq!(
        grid.rows.len(),
        18,
        "expected round 1's 10 + round 2's 3 + round 3's 3 + 2 later \
         media-family rows == 18 total; got {} -- a row was added, removed, \
         or this count needs updating alongside the next round's own edit",
        grid.rows.len()
    );
    let round3_slice: Vec<&str> = grid.rows[13..16].iter().map(|r| r.row.as_str()).collect();
    assert_eq!(
        round3_slice,
        ROUND3_ROW_IDS_IN_ORDER.to_vec(),
        "rows at indices 13..16 of the file must be exactly round 3's 3 new rows, \
         in the order this round appended them -- rounds 1 and 2's own 13 rows \
         must occupy indices 0..13 untouched"
    );
}

/// OVERWRITE-class check: two of round 3's three new rows
/// (`theme-font-scheme-major-minor-typeface`,
/// `slide-master-color-map-clrmap`) share the `"theme"` family with round
/// 1's own `theme-color-scheme` row (three "theme"-family rows now exist
/// total). A lookup that filtered by family and grabbed the first/last
/// match instead of the exact row id would silently return the *wrong*
/// row's state/handler here -- this pins each specific id's own value, not
/// "a theme row has state X". The two rows also deliberately differ in
/// state from each other (P vs M) despite sharing both family and owning
/// module, so a bug collapsing them onto one shared state is caught too.
#[test]
fn round3_rows_have_the_expected_state_each_pinned_by_its_own_id_not_by_family() {
    let grid = load_grid();

    let theme_family_rows: Vec<&GridRow> =
        grid.rows.iter().filter(|r| r.family == "theme").collect();
    assert_eq!(
        theme_family_rows.len(),
        3,
        "expected 3 'theme'-family rows total (round 1's theme-color-scheme + \
         round 3's font-scheme and clrmap rows); got {}",
        theme_family_rows.len()
    );

    let font_scheme_row = find_row(&grid, "theme-font-scheme-major-minor-typeface");
    assert_eq!(font_scheme_row.family, "theme");
    assert_eq!(
        font_scheme_row.state,
        State::Preserved,
        "theme-font-scheme-major-minor-typeface must be state P -- no production \
         code anywhere resolves a:fontScheme/a:majorFont/a:minorFont"
    );
    assert!(
        font_scheme_row.handler.is_none(),
        "a P-state row must not carry a handler (handler is M-only, per validate_schema)"
    );
    assert!(
        !font_scheme_row.fixtures.is_empty(),
        "theme-font-scheme-major-minor-typeface must cite real fixtures -- every \
         corpus theme part genuinely carries a non-trivial a:fontScheme"
    );
    assert!(
        font_scheme_row.tickets.is_empty(),
        "theme-font-scheme-major-minor-typeface needs no fixture-gap ticket -- it \
         already cites non-empty real fixtures"
    );

    let clrmap_row = find_row(&grid, "slide-master-color-map-clrmap");
    assert_eq!(clrmap_row.family, "theme");
    assert_eq!(
        clrmap_row.state,
        State::Modeled,
        "slide-master-color-map-clrmap must be state M -- p:clrMap is genuinely \
         typed, tested, and wired into the real render path"
    );
    assert_eq!(
        clrmap_row.handler.as_deref(),
        Some("xenon_core::theme::read_clr_map"),
        "handler must point at the real resolving function, not just any theme-crate symbol"
    );
    assert!(
        clrmap_row.fixtures.iter().any(|f| f == "00_smoke/minimal"),
        "clrmap_row must cite the real corpus fixture its identity-mapping is proven against"
    );
    // Distinguish it from `font_scheme_row` specifically -- both are
    // "theme"-family, so a family-keyed (rather than id-keyed) lookup bug
    // would conflate the two and this assertion would still pass if it
    // grabbed `font_scheme_row`'s own state by mistake, since both
    // currently differ (P vs M) -- catching exactly that swap.
    assert_ne!(
        clrmap_row.state, font_scheme_row.state,
        "the two 'theme'-family round-3 rows must be independently \
         distinguishable by id, not collapsed onto one shared state"
    );

    let shadow_row = find_row(&grid, "shape-effects-shadow-raw");
    assert_eq!(shadow_row.family, "effects");
    assert_eq!(
        shadow_row.state,
        State::Preserved,
        "shape-effects-shadow-raw must be state P -- appendix/appG.tex's optimistic \
         'Approximated' claim for this family is exactly what this row disagrees with"
    );
    assert!(
        shadow_row.handler.is_none(),
        "a P-state row must not carry a handler (handler is M-only, per validate_schema)"
    );
    assert!(
        shadow_row.fixtures.is_empty() && !shadow_row.tickets.is_empty(),
        "shape-effects-shadow-raw has no corpus-registered fixture (a real, \
         verified fixture-gap -- no 00_smoke/07_i18n fixture authors a shape-level \
         a:effectLst) so it must carry a fixture-gap ticket instead"
    );
}

/// `effects` is a genuinely new family this round -- exactly one row so far
/// (`shape-effects-shadow-raw`), distinct from round 1's own `fills` family
/// (`shape-fills-lines-preset-geometry-raw`) even though both describe
/// unmodeled `p:spPr` children -- appendix/appG.tex's own table (and this
/// grid's own existing rows) already treat fills/lines/geometry and
/// effects as separate families, so this pins that the two stay separate
/// rather than a future edit quietly merging them.
#[test]
fn effects_family_is_new_and_distinct_from_the_existing_fills_family() {
    let grid = load_grid();
    let effects_rows: Vec<&GridRow> = grid.rows.iter().filter(|r| r.family == "effects").collect();
    assert_eq!(
        effects_rows.len(),
        1,
        "expected exactly 1 'effects'-family row (shape-effects-shadow-raw); got {}",
        effects_rows.len()
    );
    assert_eq!(effects_rows[0].row, "shape-effects-shadow-raw");

    let fills_row = find_row(&grid, "shape-fills-lines-preset-geometry-raw");
    assert_eq!(
        fills_row.family, "fills",
        "the pre-existing fills row must keep its own distinct family, not be \
         folded into 'effects' by this round's own addition"
    );
}
