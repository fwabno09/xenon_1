//! SPEC-19 OBS-REQ-2 grep-lint: "Logs and metrics never contain deck
//! bytes, text runs, media, filenames beyond what the caller passed as an
//! explicit label, or any content-derived string other than: SHA-256
//! fingerprints, ObjectIds, part names, sizes, counts, codes, and
//! durations. A grep-lint over log call sites enforces the allowlist (same
//! mechanism as ARCH-REQ-17d)." ARCH-REQ-17d's own mechanism (SPEC-02's CI
//! rule (d)) is "grep-lint... (allowlist file, reviewed)" -- this file is
//! that mechanism for OBS-REQ-2: a workspace-wide source-text scan against
//! `xenon_core::obs::FIELD_KEY_ALLOWLIST` (the reviewed allowlist file's
//! role, here a `pub const` rather than a separate text file, equally
//! greppable/reviewable) and `xenon_core::obs::STAGE_VOCABULARY`, plus a
//! chokepoint check that nothing outside `xenon-core/src/obs.rs` calls
//! `tracing::` directly.
//!
//! Same scanning style as `layer_check.rs` (reads source text with
//! `std::fs`, no new parsing-crate dependency) and the same "red fixture"
//! discipline the v1.9 EXPANSION's own text asks for ("the OBS-REQ-2
//! grep-lint enforces the closed key set, red fixtures included") --
//! `tests/fixtures/obs_lint_red/*.rs.txt` are real, checked-in,
//! deliberately-bad source snippets (never compiled: they live under a
//! `tests/` subdirectory, which Cargo's `tests/*.rs` auto-discovery does
//! not reach, and carry a non-`.rs` extension besides) that this file's
//! own tests prove the extraction/check logic actually flags.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("obs_lint_red")
        .join(name)
}

fn collect_rs_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files_recursive(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// The real scan surface: every `crates/*/src/**/*.rs` file (recursive)
/// plus every top-level `crates/*/tests/*.rs` file -- exactly Cargo's own
/// `tests/*.rs` auto-discovery scope, so fixtures under `tests/fixtures/`
/// (deliberately bad, never-compiled data) are excluded by construction,
/// not by an explicit skip-list that could rot.
fn workspace_source_files() -> Vec<PathBuf> {
    let crates_dir = workspace_root().join("crates");
    let mut files = Vec::new();
    let mut crate_dirs: Vec<PathBuf> = fs::read_dir(&crates_dir)
        .expect("read crates/ dir")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    crate_dirs.sort();
    for crate_dir in crate_dirs {
        collect_rs_files_recursive(&crate_dir.join("src"), &mut files);
        if let Ok(entries) = fs::read_dir(crate_dir.join("tests")) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                    files.push(path);
                }
            }
        }
    }
    files.sort();
    files
}

fn obs_chokepoint_file() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("xenon-core")
        .join("src")
        .join("obs.rs")
}

/// This lint file's own path -- excluded from the "no raw `tracing::`"
/// check below because its own doc comments and string-literal test
/// fixtures legitimately *mention* `tracing::` in prose (quoting SPEC-19,
/// describing what the check does, building sample call-site text for the
/// parser self-tests). Every *other* check in this file (the allowlist/
/// stage checks, the vacuousness check) still scans this file normally --
/// it has no real `log_event!` call sites of its own to flag either way.
fn self_file() -> PathBuf {
    // Built the same way `workspace_source_files()` builds every path
    // (via `workspace_root()`, not `CARGO_MANIFEST_DIR` directly) so the
    // `==` comparison at the call site actually matches -- `PathBuf`
    // equality is textual/component-wise, not canonicalizing, so the two
    // constructions are not interchangeable despite naming the same file.
    workspace_root()
        .join("crates")
        .join("xenon-core")
        .join("tests")
        .join("obs_lint.rs")
}

/// Splits `s` on top-level commas (outside `(...)`/`[...]`/`{...}` nesting
/// and outside `"..."` string literals) -- needed because a `log_event!`
/// argument's own value can itself contain commas (`format!("{a}, {b}")`,
/// a nested call `f(1, 2)`) that must not be mistaken for argument
/// separators.
fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escape = false;
    let mut start = 0usize;
    for (i, c) in s.char_indices() {
        if in_string {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                result.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = s[start..].trim();
    if !last.is_empty() {
        result.push(last);
    }
    result
}

/// Finds every `log_event!( ... )` call site in `text` (matching balanced
/// parens, respecting nested parens/strings) and returns each one's raw
/// argument-list text.
fn find_log_event_call_args(text: &str) -> Vec<&str> {
    let marker = "log_event!";
    let mut out = Vec::new();
    let mut search_from = 0usize;
    while let Some(rel) = text[search_from..].find(marker) {
        let marker_end = search_from + rel + marker.len();
        let rest = &text[marker_end..];
        let Some(open_offset) = rest.find('(') else {
            break;
        };
        if !rest[..open_offset].trim().is_empty() {
            // Not actually a `log_event!(` call (e.g. a doc comment
            // mentioning the macro's name) -- keep scanning past it.
            search_from = marker_end;
            continue;
        }
        let open_abs = marker_end + open_offset;
        let mut depth = 0i32;
        let mut in_string = false;
        let mut escape = false;
        let mut close_abs = None;
        for (i, c) in text[open_abs..].char_indices() {
            if in_string {
                if escape {
                    escape = false;
                } else if c == '\\' {
                    escape = true;
                } else if c == '"' {
                    in_string = false;
                }
                continue;
            }
            match c {
                '"' => in_string = true,
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close_abs = Some(open_abs + i);
                        break;
                    }
                }
                _ => {}
            }
        }
        match close_abs {
            Some(close_abs) => {
                out.push(&text[open_abs + 1..close_abs]);
                search_from = close_abs + 1;
            }
            None => break,
        }
    }
    out
}

/// Extracts field-key identifiers from a `log_event!` call's argument-list
/// text: the grammar is `level, trace, op, stage, key1 = val1, key2 =
/// val2, ...`, so this skips the first 4 positional arguments and, for
/// each remaining one, takes the identifier before its first top-level
/// `=`. Preserves order and duplicates (does not dedupe into a set) --
/// deliberately, so a duplicate key at one call site remains visible
/// rather than silently disappearing (the "check overwriting" concern
/// applies to this extraction too).
fn field_keys_in_call(args: &str) -> Vec<String> {
    split_top_level_commas(args)
        .into_iter()
        .skip(4)
        .filter_map(|seg| seg.split('=').next())
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
        .collect()
}

fn stage_arg_in_call(args: &str) -> Option<String> {
    let parts = split_top_level_commas(args);
    parts.get(3).map(|s| s.trim().trim_matches('"').to_string())
}

// ---- the real, enforced checks ----

#[test]
fn no_raw_tracing_macro_calls_outside_the_sanctioned_chokepoint() {
    let chokepoint = obs_chokepoint_file();
    let this_file = self_file();
    let mut violations = Vec::new();
    for path in workspace_source_files() {
        if path == chokepoint || path == this_file {
            continue;
        }
        let text = fs::read_to_string(&path).expect("read source file");
        if text.contains("tracing::") {
            violations.push(path.display().to_string());
        }
    }
    assert!(
        violations.is_empty(),
        "raw `tracing::` usage outside the sanctioned xenon-core/src/obs.rs \
         chokepoint (SPEC-19 OBS-REQ-2): {violations:#?}"
    );
}

#[test]
fn every_real_log_event_call_site_uses_only_allowlisted_field_keys() {
    let mut violations = Vec::new();
    for path in workspace_source_files() {
        let text = fs::read_to_string(&path).expect("read source file");
        for args in find_log_event_call_args(&text) {
            for key in field_keys_in_call(args) {
                if !xenon_core::obs::is_allowed_field_key(&key) {
                    violations.push(format!("{}: field key {key:?}", path.display()));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "log_event! call sites using a field key outside FIELD_KEY_ALLOWLIST \
         (SPEC-19 OBS-REQ-2): {violations:#?}"
    );
}

#[test]
fn every_real_log_event_call_site_names_a_known_stage() {
    let mut violations = Vec::new();
    for path in workspace_source_files() {
        let text = fs::read_to_string(&path).expect("read source file");
        for args in find_log_event_call_args(&text) {
            if let Some(stage) = stage_arg_in_call(args) {
                if !xenon_core::obs::is_known_stage(&stage) {
                    violations.push(format!("{}: stage {stage:?}", path.display()));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "log_event! call sites naming a stage outside SPEC-19's Stage tree \
         table: {violations:#?}"
    );
}

#[test]
fn at_least_one_real_log_event_call_site_exists_so_this_lint_is_not_vacuous() {
    let mut count = 0usize;
    for path in workspace_source_files() {
        let text = fs::read_to_string(&path).expect("read source file");
        count += find_log_event_call_args(&text).len();
    }
    assert!(
        count >= 1,
        "expected at least one real log_event! call site (xenon-cli's \
         render command) -- if this is legitimately zero, the checks above \
         are vacuously true and this test should fail loudly instead of \
         silently passing"
    );
}

// ---- red fixtures: prove the checks above actually discriminate ----

#[test]
fn red_fixture_bad_field_key_is_flagged_by_the_key_check() {
    let text = fs::read_to_string(fixture_path("bad_field_key.rs.txt")).expect("read fixture");
    let mut found = false;
    for args in find_log_event_call_args(&text) {
        for key in field_keys_in_call(args) {
            if !xenon_core::obs::is_allowed_field_key(&key) {
                found = true;
            }
        }
    }
    assert!(
        found,
        "the red fixture must contain a log_event! field key outside \
         FIELD_KEY_ALLOWLIST for this test to mean anything"
    );
}

#[test]
fn red_fixture_raw_tracing_call_is_flagged_by_the_chokepoint_check() {
    let text = fs::read_to_string(fixture_path("raw_tracing_call.rs.txt")).expect("read fixture");
    assert!(
        text.contains("tracing::"),
        "the red fixture must contain a raw tracing:: call for this test to \
         mean anything"
    );
}

#[test]
fn red_fixture_unknown_stage_is_flagged_by_the_stage_check() {
    let text = fs::read_to_string(fixture_path("unknown_stage.rs.txt")).expect("read fixture");
    let mut found = false;
    for args in find_log_event_call_args(&text) {
        if let Some(stage) = stage_arg_in_call(args) {
            if !xenon_core::obs::is_known_stage(&stage) {
                found = true;
            }
        }
    }
    assert!(
        found,
        "the red fixture must name a stage outside STAGE_VOCABULARY for \
         this test to mean anything"
    );
}

// ---- parser self-tests (App C red-fixture discipline: exercise every
// shape the extraction logic must handle, same posture layer_check.rs's
// own `internal_deps_parser_reads_all_toml_dep_forms` takes) ----

#[test]
fn split_top_level_commas_respects_nested_parens_and_strings() {
    let s = "Level::INFO, &trace, \"render\", \"api.dispatch\", \
             dur_us = format!(\"{a}, {b}\"), code = f(1, 2)";
    let parts = split_top_level_commas(s);
    assert_eq!(parts.len(), 6, "{parts:?}");
    assert_eq!(parts[4], "dur_us = format!(\"{a}, {b}\")");
    assert_eq!(parts[5], "code = f(1, 2)");
}

#[test]
fn find_log_event_call_args_extracts_exactly_the_balanced_parens_content() {
    let text = "before\nxenon_core::log_event!(Level::INFO, &trace, \"render\", \
                \"api.dispatch\", dur_us = f(1, 2));\nafter";
    let calls = find_log_event_call_args(text);
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(
        calls[0],
        "Level::INFO, &trace, \"render\", \"api.dispatch\", dur_us = f(1, 2)"
    );
}

#[test]
fn find_log_event_call_args_finds_every_call_site_not_just_the_first() {
    let text = "log_event!(a, b, \"x\", \"api.dispatch\", n = 1);\n\
                log_event!(a, b, \"y\", \"api.dispatch\", n = 2);";
    let calls = find_log_event_call_args(text);
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[0].contains("n = 1"));
    assert!(calls[1].contains("n = 2"));
}

#[test]
fn field_keys_in_call_skips_the_four_positional_args_and_preserves_duplicate_order() {
    let keys = field_keys_in_call(
        "Level::INFO, &trace, \"render\", \"api.dispatch\", a = 1, b = 2, a = 3",
    );
    assert_eq!(
        keys,
        vec!["a", "b", "a"],
        "duplicate keys must be preserved in call order, not deduplicated \
         away -- a duplicate key at a real call site is itself a bug worth \
         seeing"
    );
}

#[test]
fn stage_arg_in_call_strips_the_surrounding_string_quotes() {
    let stage = stage_arg_in_call("Level::INFO, &trace, \"render\", \"api.dispatch\", n = 1");
    assert_eq!(stage.as_deref(), Some("api.dispatch"));
}
