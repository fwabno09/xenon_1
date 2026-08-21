//! SPEC-15 OOXML Feature Coverage Matrix -- round-2 extension checks.
//!
//! `crates/xenon-verify/tests/coverage_grid.rs` (round 1, untouched by this
//! file) already proves the *whole* checked-in `tools/coverage-grid.json`
//! is schema-valid, every Modeled row's handler names a real symbol, and
//! every cited fixture resolves to a real corpus manifest -- so it already
//! covers this round's 3 new rows generically, for free, the moment they
//! land in the JSON.
//!
//! This file adds what that generic pass, by construction, cannot: pins
//! specific to the round-2 content itself, so a later silent edit to *this*
//! round's own rows (an id typo, a state flip, a handler quietly repointed
//! at some other symbol that happens to still exist, a row dropped
//! entirely) fails a *targeted* test naming exactly what regressed, not
//! just "some row somewhere is wrong". Per this project's standing test-
//! quality rules: checks ORDER/STRUCTURE (not just presence -- row identity
//! plus exact position among round-1's rows) and OVERWRITING an
//! already-populated value (not just an absent one -- the round-2 rows
//! reuse the "package" family a round-1 row already uses, so a lookup bug
//! that returns the *first* "package" row instead of a *specific* row id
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

/// The exact round-2 row ids, in the exact order this round appended them
/// (immediately after round-1's own 10th and final row,
/// `package-open-rejection-cfb-and-non-opc`).
const ROUND2_ROW_IDS_IN_ORDER: [&str; 3] = [
    "package-variant-detection-transitional-strict",
    "graphicframe-internals-tables-charts-smartart-diagrams-ole",
    "document-kind-field-hardcoded-not-content-type-detected",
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

/// STRUCTURE/ORDER: round 1 landed 10 rows; round 2 appended exactly 3
/// more, in a specific order, and touched none of round 1's own 10. A
/// refactor that re-sorted the array (e.g. alphabetically, or grouped by
/// `family`) would keep every id "present" but silently fail this test --
/// same class of bug `coverage.rs`'s own
/// `parse_grid_preserves_row_order_exactly` unit test guards against for
/// the parser in the abstract; this one pins the real, checked-in file's
/// real order instead of a synthetic snippet.
///
/// The overall row-count assertion below is a whole-file invariant that
/// necessarily grows with every later round's own additions (round 3 added
/// 3 more on top of these 13, per `coverage_grid_round3_rows.rs`'s own
/// identical-in-spirit checks for its own rows, and a later round appended
/// 2 more still -- `raster-image-decode-png-jpeg-gif` and
/// `metafile-emf-wmf-placeholder-poster`, both media-family rows fixing a
/// stale SPEC-15 coverage gap -- bumping the total from 16 to 18) -- bumped
/// from 13 to 16 in round 3, per this test's own doc comment above
/// anticipating exactly this maintenance ("this count needs updating
/// alongside the next round's own edit"). The *slice* below is narrowed
/// from an open-ended `[10..]` to the closed `[10..13]` specifically so
/// this test keeps proving only what it ever claimed -- round 2's own 3
/// rows occupy indices 10..13 -- without also asserting anything about
/// whatever a later round appends after them (that is round 3's own file's
/// job, not this one's).
#[test]
fn round2_rows_are_appended_after_round1s_ten_in_the_authored_order() {
    let grid = load_grid();
    assert_eq!(
        grid.rows.len(),
        18,
        "expected round 1's 10 rows + round 2's 3 + round 3's 3 + 2 later \
         media-family rows == 18 total; got {} -- a row was added, removed, \
         or this count needs updating alongside the next round's own edit",
        grid.rows.len()
    );
    let round2_slice: Vec<&str> = grid.rows[10..13].iter().map(|r| r.row.as_str()).collect();
    assert_eq!(
        round2_slice,
        ROUND2_ROW_IDS_IN_ORDER.to_vec(),
        "rows at indices 10..13 of the file must be exactly round 2's 3 new rows, in \
         the order that round appended them -- round 1's own 10 rows must occupy \
         indices 0..10 untouched, regardless of what any later round appends after \
         index 13"
    );
}

/// OVERWRITE-class check: two of round 2's three new rows share the
/// `"package"` family with round 1's own `package-open-rejection-cfb-and-
/// non-opc` row (three "package"-family rows now exist total). A lookup
/// that filtered by family and grabbed the first/last match instead of the
/// exact row id would silently return the *wrong* row's state/handler here
/// -- this pins each specific id's own value, not "a package row has state
/// X".
#[test]
fn round2_rows_have_the_expected_state_each_pinned_by_its_own_id_not_by_family() {
    let grid = load_grid();

    let package_family_rows: Vec<&GridRow> =
        grid.rows.iter().filter(|r| r.family == "package").collect();
    assert_eq!(
        package_family_rows.len(),
        3,
        "expected 3 'package'-family rows total (round 1's rejection row + \
         round 2's variant-detection and kind-field rows); got {}",
        package_family_rows.len()
    );

    let variant_row = find_row(&grid, "package-variant-detection-transitional-strict");
    assert_eq!(variant_row.family, "package");
    assert_eq!(
        variant_row.state,
        State::Modeled,
        "package-variant-detection-transitional-strict must be state M"
    );
    assert_eq!(
        variant_row.handler.as_deref(),
        Some("xenon_model::package::Part::variant"),
        "handler must point at the real resolving method, not just any package-crate symbol"
    );
    assert!(
        variant_row.fixtures.iter().any(|f| f == "00_smoke/minimal"),
        "variant_row must cite the real corpus fixture its Transitional-detection test uses"
    );

    let graphicframe_row = find_row(
        &grid,
        "graphicframe-internals-tables-charts-smartart-diagrams-ole",
    );
    assert_eq!(graphicframe_row.family, "content-frames");
    assert_eq!(
        graphicframe_row.state,
        State::Preserved,
        "graphicframe-internals-... must be state P (not M -- appendix/appG.tex's \
         optimistic Tables claim is exactly what this row disagrees with)"
    );
    assert!(
        graphicframe_row.handler.is_none(),
        "a P-state row must not carry a handler (handler is M-only, per validate_schema)"
    );

    let kind_row = find_row(
        &grid,
        "document-kind-field-hardcoded-not-content-type-detected",
    );
    assert_eq!(kind_row.family, "package");
    assert_eq!(
        kind_row.state,
        State::Preserved,
        "document-kind-field-hardcoded-... must be state P"
    );
    // Distinguish it from `variant_row` specifically -- both are
    // "package"-family, so a family-keyed (rather than id-keyed) lookup
    // bug would conflate the two and this assertion would still pass if it
    // grabbed `variant_row`'s own state by mistake, since both currently
    // differ (M vs P) -- catching exactly that swap.
    assert_ne!(
        kind_row.state, variant_row.state,
        "the two 'package'-family round-2 rows must be independently \
         distinguishable by id, not collapsed onto one shared state"
    );
}

/// Every round-2 row must carry at least one ticket recording either its
/// fixture-gap reasoning or its disagreement with appendix/appG.tex (this
/// grid's own established practice, per round 1's rows) -- a row with zero
/// tickets and zero fixtures would be an unexplained, unbacked claim.
#[test]
fn round2_rows_each_carry_at_least_one_ticket() {
    let grid = load_grid();
    for row_id in ROUND2_ROW_IDS_IN_ORDER {
        let row = find_row(&grid, row_id);
        assert!(
            !row.tickets.is_empty(),
            "row {row_id:?} must carry at least one ticket documenting its evidence/gap"
        );
    }
}
