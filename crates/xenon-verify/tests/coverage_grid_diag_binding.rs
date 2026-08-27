//! SPEC-15 OOXML-REQ-4 (`specs/spec15.tex:42`), the diagnostics binding:
//! "Preserved-opaque and Approximated families emit exactly the diagnostic
//! class listed in their Appendix-G row; the coverage scanner cross-checks
//! emitted classes against the grid on every corpus run (a family emitting
//! nothing where the grid requires a diagnostic is a defect)."
//!
//! `coverage_grid.rs` proves the grid's other three self-checks against
//! the checked-in `tools/coverage-grid.json`; this file does the same for
//! the fourth, the only one about *runtime behavior* rather than static
//! existence. It drives
//! [`xenon_verify::coverage::check_emitted_diagnostics`] with the real
//! grid's real rows and synthetic emission records.
//!
//! **What this file does not do, stated plainly**: it does not run any
//! fixture. Nothing in `xenon-verify` can -- the crate's dependency edge
//! set is `xenon-layout` + `sha2`, so it cannot open an OPC package. Every
//! diagnostic surface a P/A row in the real grid claims (four rows as of
//! this commit -- see `exactly_four_real_p_or_a_rows_claim_a_diagnostic_class_today`
//! below) is produced one layer above, by `xenon_core::engine::
//! Engine::compile_timeline` (`animation-timing-and-transitions`) or
//! `Engine::verify` (the other three, via `xenon_core::verify::
//! collect_graphic_frame_diagnostics`/`collect_media_poster_diagnostics`).
//! The emissions below are therefore synthetic and labelled as such; the
//! honest consequence for a row with no real run supplied is pinned by
//! `real_grid_with_no_run_data_yields_no_verdicts_not_a_green_tick`, which
//! asserts the un-run grid reports "unknown", not "passing". (A real,
//! non-synthetic run now exists for one of the four rows --
//! `crates/xenon-core/tests/coverage_grid_diag_binding_e2e.rs`, one layer
//! up from this crate, same as the producer note above -- but that file,
//! not this one, is where it is proven; this file's own emissions stay
//! synthetic by construction.)
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use xenon_verify::coverage::{
    check_emitted_diagnostics, claimed_diagnostic_classes, parse_grid, DiagnosticCrossCheck,
    FixtureEmission, Grid, State,
};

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

/// The claim surface of the real grid, pinned by row id. As of this
/// commit exactly four Preserved/Approximated rows name any diagnostic
/// class at all (`animation-timing-and-transitions`, since round 1;
/// `graphicframe-internals-tables-charts-smartart-diagrams-ole`,
/// **deliberately promoted from a dash-run absence by the round that
/// landed `xenon_core::verify::collect_graphic_frame_diagnostics`** for
/// the row's own chart/genuinely-unrecognized-URI sub-case only;
/// `metafile-emf-wmf-placeholder-poster`, added when
/// `collect_media_poster_diagnostics` closed MEDIA-REQ-3's poster-honesty
/// report gap; and `raster-image-decode-png-jpeg-gif`, **deliberately
/// promoted from two by the round that landed the generic
/// unrecognized-raster placeholder** -- that row's `diag` was a dash-run
/// absence record, "an undecodable or unrecognized raster blip simply
/// paints nothing", until `xenon_raster`'s decode dispatch gained its
/// unconditional RN-REQ-1b placeholder arm and
/// `collect_media_poster_diagnostics` gained the matching
/// `raster:unrecognized` emission, at which point the honest record IS a
/// claim); every other P row's `diag` is a dash run plus prose explaining
/// that no such diagnostic exists anywhere in this codebase yet. That
/// asymmetry is the grid's own honest record, and pinning it here means a
/// future row that starts claiming a class cannot slip in without this
/// test noticing -- exactly what happened, on purpose and in the same
/// change as the grid edit, when this test went from exactly-two to
/// exactly-three, and now from exactly-three to exactly-four.
///
/// Row order below follows the row's own position in the checked-in
/// file (`graphicframe-internals-...` sits between
/// `animation-timing-and-transitions` and the two media-family rows,
/// since it was appended in round 2, well before either of those) -- not
/// alphabetical, not insertion-of-this-test order.
#[test]
fn exactly_four_real_p_or_a_rows_claim_a_diagnostic_class_today() {
    let grid = load_grid();
    let claiming: Vec<(&str, Vec<String>)> = grid
        .rows
        .iter()
        .filter(|r| matches!(r.state, State::Preserved | State::Approximated))
        .map(|r| (r.row.as_str(), claimed_diagnostic_classes(&r.diag)))
        .filter(|(_, classes)| !classes.is_empty())
        .collect();

    assert_eq!(
        claiming.len(),
        4,
        "expected exactly four claim-bearing P/A rows; got {claiming:?}"
    );
    assert_eq!(claiming[0].0, "animation-timing-and-transitions");
    assert_eq!(
        claiming[0].1,
        vec![
            "unsupported-feature".to_string(),
            "broken-reference".to_string(),
            "invalid-value".to_string(),
            "invalid-structure".to_string(),
        ]
    );
    assert_eq!(
        claiming[1].0,
        "graphicframe-internals-tables-charts-smartart-diagrams-ole"
    );
    assert_eq!(claiming[1].1, vec!["unsupported-feature".to_string()]);
    assert_eq!(claiming[2].0, "raster-image-decode-png-jpeg-gif");
    assert_eq!(claiming[2].1, vec!["unsupported-feature".to_string()]);
    assert_eq!(claiming[3].0, "metafile-emf-wmf-placeholder-poster");
    assert_eq!(claiming[3].1, vec!["unsupported-feature".to_string()]);
}

/// The parser must not read a row's *absence* prose as a claim. Two of
/// the real grid's P rows (`shape-fills-lines-preset-geometry-raw`,
/// `shape-effects-shadow-raw`) write `"---"` and then explain,
/// parenthetically, that no `unsupported-feature` diagnostic is
/// implemented anywhere -- a substring scan would turn each of those into
/// a demand for the very diagnostic the row says does not exist. (This
/// count is corrected from a stale "Four" found while re-verifying this
/// file for an unrelated change -- the loop below's own `mentions_a_class_
/// in_prose` also picks up every *claim*-bearing row's diag, so a reader
/// counting every substring hit would land on a different, larger number;
/// the loop's own dash-run branch is what actually isolates the absence
/// subset this count describes.)
#[test]
fn real_p_rows_that_document_an_absence_are_read_as_claiming_nothing() {
    let grid = load_grid();
    let mentions_a_class_in_prose: Vec<&str> = grid
        .rows
        .iter()
        .filter(|r| matches!(r.state, State::Preserved | State::Approximated))
        .filter(|r| r.diag.contains("unsupported-feature"))
        .map(|r| r.row.as_str())
        .collect();
    assert!(
        mentions_a_class_in_prose.len() >= 2,
        "this test is only meaningful while the real grid still contains rows whose prose \
         mentions a class name; got {mentions_a_class_in_prose:?}"
    );

    for row_id in mentions_a_class_in_prose {
        let row = grid.rows.iter().find(|r| r.row == row_id).unwrap();
        let claimed = claimed_diagnostic_classes(&row.diag);
        let starts_with_a_dash_run = row.diag.trim_start().starts_with("---");
        if starts_with_a_dash_run {
            assert!(
                claimed.is_empty(),
                "row {row_id:?} documents an absence but was read as claiming {claimed:?}"
            );
        }
    }
}

/// The honesty property of this whole slice: with no run data supplied,
/// the real grid produces no violations *and* no verifications -- every
/// claim lands in `not_observed`. A check that reported "clean" here
/// would be asserting a runtime fact nobody measured.
#[test]
fn real_grid_with_no_run_data_yields_no_verdicts_not_a_green_tick() {
    let grid = load_grid();
    let result = check_emitted_diagnostics(&grid, &[]);
    assert_eq!(
        result.violations,
        Vec::<String>::new(),
        "no fixture ran, so nothing can be a defect"
    );
    assert_eq!(
        result.verified,
        Vec::<String>::new(),
        "no fixture ran, so nothing can be verified either"
    );
    assert_eq!(
        result.not_observed.len(),
        2,
        "not_observed: {:?}",
        result.not_observed
    );
    assert!(
        result.not_observed[0].contains("animation-timing-and-transitions")
            && result.not_observed[0].contains("00_smoke/anim-timing"),
        "not_observed: {:?}",
        result.not_observed
    );
    assert!(
        result.not_observed[1].contains("animation-timing-and-transitions")
            && result.not_observed[1].contains("00_smoke/anim-media"),
        "not_observed: {:?}",
        result.not_observed
    );
}

/// The mechanism, driven by the real grid row rather than a synthetic one:
/// a supplied emission carrying one of the four classes that row claims
/// satisfies OOXML-REQ-4 for that row/fixture pair.
///
/// The emission is synthetic and deliberately so -- see this file's own
/// module comment. What it proves is that the cross-check reads the real
/// row's real `diag` string and the real fixture id out of the checked-in
/// grid, so the only piece a corpus run would replace is the input.
#[test]
fn real_grid_row_is_satisfied_by_an_emission_carrying_a_claimed_class() {
    let grid = load_grid();
    let emissions = [FixtureEmission::new(
        "00_smoke/anim-timing",
        &["broken-reference"],
    )];
    let result = check_emitted_diagnostics(&grid, &emissions);
    assert_eq!(result.violations, Vec::<String>::new());
    // The row's other fixture (00_smoke/anim-media) received no emission in
    // this test, so it stays an honest unknown rather than counting as
    // verified by association with its sibling fixture.
    assert_eq!(
        result.not_observed.len(),
        1,
        "not_observed: {:?}",
        result.not_observed
    );
    assert!(
        result.not_observed[0].contains("animation-timing-and-transitions")
            && result.not_observed[0].contains("00_smoke/anim-media"),
        "not_observed: {:?}",
        result.not_observed
    );
    assert_eq!(result.verified.len(), 1, "verified: {:?}", result.verified);
    assert!(result.verified[0].contains("animation-timing-and-transitions"));
}

/// The defect OOXML-REQ-4 actually names, on the real row: the fixture
/// ran and emitted nothing from the claimed set.
#[test]
fn real_grid_row_emitting_nothing_is_reported_as_the_defect_the_req_names() {
    let grid = load_grid();

    let ran_silently = [FixtureEmission::new("00_smoke/anim-timing", &[])];
    let silent = check_emitted_diagnostics(&grid, &ran_silently);
    assert_eq!(silent.verified, Vec::<String>::new());
    assert_eq!(
        silent.violations.len(),
        1,
        "violations: {:?}",
        silent.violations
    );
    assert!(
        silent.violations[0].contains("animation-timing-and-transitions")
            && silent.violations[0].contains("nothing at all")
            && silent.violations[0].contains("OOXML-REQ-4"),
        "violations: {:?}",
        silent.violations
    );

    // Same defect, other shape: it emitted, but nothing the row claims.
    let ran_wrong = [FixtureEmission::new(
        "00_smoke/anim-timing",
        &["off-slide", "font-substitution"],
    )];
    let wrong = check_emitted_diagnostics(&grid, &ran_wrong);
    assert_eq!(wrong.verified, Vec::<String>::new());
    assert_eq!(
        wrong.violations.len(),
        1,
        "violations: {:?}",
        wrong.violations
    );
    assert!(
        wrong.violations[0].contains("[off-slide, font-substitution]"),
        "violations: {:?}",
        wrong.violations
    );
}

/// Rows that claim no diagnostic stay out of the result entirely, even
/// when their own fixtures are supplied as having emitted nothing. The
/// real grid has several such rows sharing fixtures with claim-bearing
/// ones (`00_smoke/minimal` is cited by five rows), so this is not a
/// hypothetical interaction.
#[test]
fn real_no_claim_rows_are_unaffected_by_run_data_for_their_fixtures() {
    let grid = load_grid();
    let emissions = [
        FixtureEmission::new("00_smoke/minimal", &[]),
        FixtureEmission::new("00_smoke/one-title", &[]),
        FixtureEmission::new("00_smoke/ascii-text", &[]),
        FixtureEmission::new("00_smoke/three-slides", &[]),
    ];

    // Sanity: those fixtures really are cited by P rows of the real grid,
    // otherwise this test would pass vacuously.
    let p_rows_citing: Vec<&str> = grid
        .rows
        .iter()
        .filter(|r| r.state == State::Preserved)
        .filter(|r| r.fixtures.iter().any(|f| f == "00_smoke/minimal"))
        .map(|r| r.row.as_str())
        .collect();
    assert!(
        !p_rows_citing.is_empty(),
        "expected at least one P row citing 00_smoke/minimal"
    );

    let result = check_emitted_diagnostics(&grid, &emissions);
    assert_eq!(
        result.violations,
        Vec::<String>::new(),
        "a row promising no diagnostic cannot be contradicted by silence"
    );
    assert_eq!(result.verified, Vec::<String>::new());
    // The only claim-bearing row that cites any fixture at all
    // (animation-timing-and-transitions; the raster and metafile claim
    // rows both carry `fixtures: []` behind their own fixture-gap
    // tickets) had neither of its two fixtures (00_smoke/anim-timing,
    // 00_smoke/anim-media) among the supplied emissions, so both stay an
    // honest unknown.
    assert_eq!(
        result.not_observed.len(),
        2,
        "not_observed: {:?}",
        result.not_observed
    );
}

/// `DiagnosticCrossCheck` is `Default`-comparable, which several checks
/// above rely on to say "nothing at all was reported" in one assertion
/// rather than three that could drift apart.
#[test]
fn empty_grid_produces_an_entirely_empty_cross_check() {
    let grid = parse_grid(r#"{"coverage_version":"0.1.0","rows":[]}"#).unwrap();
    assert_eq!(
        check_emitted_diagnostics(&grid, &[]),
        DiagnosticCrossCheck::default()
    );
}
