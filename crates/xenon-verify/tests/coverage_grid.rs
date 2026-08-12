//! SPEC-15 OOXML Feature Coverage Matrix: proves the checked-in
//! `tools/coverage-grid.json` is real, not aspirational prose --
//! (1) schema-valid per the spec's own CI-validation rules, (2) every
//! Modeled row's `handler` names a symbol that actually exists in this
//! exact commit's source, and (3) every fixture id any row cites resolves
//! to a real, manifest-registered corpus fixture (OOXML-REQ-5).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use xenon_verify::coverage::{
    check_fixtures_exist, check_handlers_exist, parse_grid, validate_schema,
};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn load_grid() -> xenon_verify::coverage::Grid {
    let path = workspace_root().join("tools").join("coverage-grid.json");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    parse_grid(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
}

#[test]
fn coverage_grid_json_is_schema_valid() {
    let grid = load_grid();
    assert_eq!(grid.coverage_version, "0.1.0");
    assert!(!grid.rows.is_empty(), "grid must not be empty");
    let violations = validate_schema(&grid);
    assert!(
        violations.is_empty(),
        "tools/coverage-grid.json schema violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn coverage_grid_modeled_rows_point_to_real_symbols() {
    let grid = load_grid();
    let violations = check_handlers_exist(&grid, &workspace_root());
    assert!(
        violations.is_empty(),
        "tools/coverage-grid.json names a handler that does not exist in source:\n{}",
        violations.join("\n")
    );
}

#[test]
fn coverage_grid_fixtures_resolve_to_real_corpus_manifests() {
    let grid = load_grid();
    let violations = check_fixtures_exist(&grid, &workspace_root());
    assert!(
        violations.is_empty(),
        "tools/coverage-grid.json cites a fixture that does not resolve to a real, \
         id-matching corpus manifest:\n{}",
        violations.join("\n")
    );
}

/// OOXML-REQ-1: "Every OOXML construct the corpus exercises must map to
/// exactly one state in the grid". A narrower, mechanically-checkable
/// reading of that for this seed: every real 00_smoke fixture id must be
/// cited by at least one grid row (a fixture nobody's row names would be
/// evidence sitting idle, unlinked from any claim it supports).
#[test]
fn every_00_smoke_fixture_is_cited_by_at_least_one_row() {
    let grid = load_grid();
    let corpus_dir = workspace_root().join("corpus").join("00_smoke");
    let mut fixture_ids: Vec<String> = std::fs::read_dir(&corpus_dir)
        .expect("read corpus/00_smoke")
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stem = name.strip_suffix(".manifest.json")?;
            Some(format!("00_smoke/{stem}"))
        })
        .collect();
    fixture_ids.sort();
    assert!(!fixture_ids.is_empty(), "corpus/00_smoke has no manifests");

    for fixture_id in &fixture_ids {
        let cited = grid
            .rows
            .iter()
            .any(|r| r.fixtures.iter().any(|f| f == fixture_id));
        assert!(
            cited,
            "fixture {fixture_id:?} exists in corpus/00_smoke but no grid row cites it"
        );
    }
}
