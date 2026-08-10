//! Integration tests for the actual, compiled `sbom-gen` binary -- run
//! through `env!("CARGO_BIN_EXE_sbom-gen")`, not by calling
//! `xenon_sbom_gen`'s functions directly, the same standard
//! `tools/changelog-lint/tests/cli.rs` and `crates/xenon-cli/tests/
//! render_cli.rs` hold themselves to.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::{Command, Output};

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// This crate's own real, checked-in repo root (`tools/sbom-gen/../..`) --
/// used to run `sbom-gen generate` against the ACTUAL, real
/// `specs/dependencies-v0.1.toml` / `specs/assets.lock` / `Cargo.toml` this
/// repo ships, per this project's standing preference for real-file
/// end-to-end proof over synthetic fixtures where practical.
fn repo_root() -> PathBuf {
    manifest_dir().join("..").join("..")
}

fn fixture(rel: &str) -> PathBuf {
    manifest_dir().join("tests").join("fixtures").join(rel)
}

fn run(args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_sbom-gen"));
    cmd.args(args);
    // Never let this machine's own ambient environment perturb a
    // determinism-sensitive test -- SOURCE_DATE_EPOCH is exactly the kind
    // of ambient input REL-REQ-2 names as a build input this tool must
    // read deliberately, not accidentally inherit.
    cmd.env_remove("SOURCE_DATE_EPOCH");
    cmd.output().expect("spawn sbom-gen binary")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

// ---------------- generate: real repo files (end-to-end) ----------------

#[test]
fn generate_against_the_real_repo_manifests_succeeds_and_includes_a_real_workspace_crate() {
    let root = repo_root();
    let out = run(&[
        "generate",
        "--repo-root",
        root.to_str().expect("utf8 path"),
        "--created",
        "1970-01-01T00:00:00Z",
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let json = stdout(&out);
    assert!(json.contains("\"name\": \"xenon-core\""), "{json}");
    assert!(json.contains("\"name\": \"quick-xml\""), "{json}");
}

/// OVERWRITE, against real data: `specs/dependencies-v0.1.toml` genuinely
/// pins two different `miniz_oxide` versions at once (0.9.1 direct via
/// xenon-opc, 0.8.9 transitive via png/flate2). Both must reach the real
/// generated SBOM.
#[test]
fn generate_against_the_real_repo_keeps_both_miniz_oxide_versions() {
    let root = repo_root();
    let out = run(&[
        "generate",
        "--repo-root",
        root.to_str().expect("utf8 path"),
        "--created",
        "1970-01-01T00:00:00Z",
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let json = stdout(&out);
    let count = json.matches("\"name\": \"miniz_oxide\"").count();
    assert_eq!(
        count, 2,
        "expected both real miniz_oxide versions (0.9.1 direct, 0.8.9 transitive), got {count} in:\n{json}"
    );
    assert!(json.contains("\"versionInfo\": \"0.9.1\""), "{json}");
    assert!(json.contains("\"versionInfo\": \"0.8.9\""), "{json}");
}

/// The real `specs/assets.lock` carries many `status = "pending-*"` rows
/// (fontset/geometry/Unicode data not yet vendored) alongside real
/// `"vendored"` font files -- the generated SBOM must include the latter
/// and exclude the former, against the actual current file content.
#[test]
fn generate_against_the_real_repo_excludes_pending_assets_and_includes_vendored_ones() {
    let root = repo_root();
    let out = run(&[
        "generate",
        "--repo-root",
        root.to_str().expect("utf8 path"),
        "--created",
        "1970-01-01T00:00:00Z",
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let json = stdout(&out);
    assert!(
        json.contains("\"name\": \"bundled-font-carlito-regular\""),
        "a real vendored font must appear:\n{json}"
    );
    assert!(
        !json.contains("presetShapeDefinitions"),
        "a still-pending asset must never appear in a generated SBOM:\n{json}"
    );
}

#[test]
fn generate_output_is_byte_identical_across_two_runs_given_the_same_inputs() {
    let root = repo_root();
    let args = [
        "generate",
        "--repo-root",
        root.to_str().expect("utf8 path"),
        "--created",
        "1970-01-01T00:00:00Z",
    ];
    let first = run(&args);
    let second = run(&args);
    assert!(first.status.success() && second.status.success());
    assert_eq!(
        first.stdout, second.stdout,
        "generation must be deterministic"
    );
}

#[test]
fn generate_writes_to_a_file_when_out_is_given() {
    let root = repo_root();
    let out_dir = std::env::temp_dir().join(format!("xenon-sbom-gen-test-{}", std::process::id()));
    std::fs::create_dir_all(&out_dir).expect("create temp dir");
    let out_path = out_dir.join("sbom.spdx.json");
    let out = run(&[
        "generate",
        "--repo-root",
        root.to_str().expect("utf8 path"),
        "--created",
        "1970-01-01T00:00:00Z",
        "--out",
        out_path.to_str().expect("utf8 path"),
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let written = std::fs::read_to_string(&out_path).expect("read written sbom");
    assert!(written.contains("\"spdxVersion\": \"SPDX-2.3\""));
    let _ = std::fs::remove_dir_all(&out_dir);
}

// ---------------- diff: synthetic before/after fixtures ----------------

#[test]
fn diff_reports_additions_removals_and_a_version_change() {
    let out = run(&[
        "diff",
        "--before-deps",
        fixture("before/dependencies.toml").to_str().expect("utf8"),
        "--before-assets",
        fixture("before/assets.lock").to_str().expect("utf8"),
        "--after-deps",
        fixture("after/dependencies.toml").to_str().expect("utf8"),
        "--after-assets",
        fixture("after/assets.lock").to_str().expect("utf8"),
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("+ tracing"), "{text}");
    assert!(text.contains("+ bundled-font-tinos-regular"), "{text}");
    assert!(text.contains("- old-crate"), "{text}");
    assert!(text.contains("~ png:"), "{text}");
}

/// OVERWRITE (diff, real-shaped fixture): the `after` snapshot drops just
/// the 0.8.9 transitive `miniz_oxide` row while keeping 0.9.1 -- this must
/// surface as `changed` (a smaller-but-nonempty after-set), never as a
/// silent no-op and never as an incorrect full `removed`.
#[test]
fn diff_reports_losing_one_of_two_simultaneous_versions_as_changed_not_removed_or_silent() {
    let out = run(&[
        "diff",
        "--before-deps",
        fixture("before/dependencies.toml").to_str().expect("utf8"),
        "--before-assets",
        fixture("before/assets.lock").to_str().expect("utf8"),
        "--after-deps",
        fixture("after/dependencies.toml").to_str().expect("utf8"),
        "--after-assets",
        fixture("after/assets.lock").to_str().expect("utf8"),
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("~ miniz_oxide:"),
        "expected miniz_oxide to be reported as changed, got:\n{text}"
    );
    assert!(
        !text.contains("- miniz_oxide"),
        "miniz_oxide 0.9.1 still ships after -- it must not be reported as fully removed:\n{text}"
    );
}

/// STRUCTURE: a component unchanged on both sides (the carlito font, and
/// the still-pending, still-excluded presetShapeDefinitions) must not
/// appear anywhere in the diff output at all.
#[test]
fn diff_says_nothing_about_unchanged_or_still_pending_components() {
    let out = run(&[
        "diff",
        "--before-deps",
        fixture("before/dependencies.toml").to_str().expect("utf8"),
        "--before-assets",
        fixture("before/assets.lock").to_str().expect("utf8"),
        "--after-deps",
        fixture("after/dependencies.toml").to_str().expect("utf8"),
        "--after-assets",
        fixture("after/assets.lock").to_str().expect("utf8"),
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    assert!(!text.contains("carlito"), "{text}");
    assert!(!text.contains("presetShapeDefinitions"), "{text}");
    assert!(!text.contains("quick-xml"), "{text}");
}

#[test]
fn diff_of_identical_snapshots_reports_no_changes() {
    let out = run(&[
        "diff",
        "--before-deps",
        fixture("before/dependencies.toml").to_str().expect("utf8"),
        "--before-assets",
        fixture("before/assets.lock").to_str().expect("utf8"),
        "--after-deps",
        fixture("before/dependencies.toml").to_str().expect("utf8"),
        "--after-assets",
        fixture("before/assets.lock").to_str().expect("utf8"),
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "no component changes\n");
}

// ---------------- diff: two already-generated SPDX JSON artifacts ----------------
//
// These exercise the gap this round closes: `sbom-gen diff` reading two
// previously-*generated* SBOM documents directly (`--before-sbom`/
// `--after-sbom`), not just two raw manifest snapshots. Each test first
// shells out to `sbom-gen generate` against the real repo's workspace
// layout (so real workspace-crate rows are present on both sides, held
// constant) but with `--deps`/`--assets` pointed at the same synthetic
// before/after fixtures the manifest-diff tests above use, writes each
// generated document to a temp file, then diffs those two files.

fn generate_sbom_json(deps_fixture: &str, assets_fixture: &str, out_path: &std::path::Path) {
    let root = repo_root();
    let out = run(&[
        "generate",
        "--repo-root",
        root.to_str().expect("utf8 path"),
        "--deps",
        fixture(deps_fixture).to_str().expect("utf8"),
        "--assets",
        fixture(assets_fixture).to_str().expect("utf8"),
        "--created",
        "1970-01-01T00:00:00Z",
        "--out",
        out_path.to_str().expect("utf8 path"),
    ]);
    assert!(
        out.status.success(),
        "sbom-gen generate failed: {}",
        stderr(&out)
    );
}

/// Same expectations as `diff_reports_additions_removals_and_a_version_change`
/// (the raw-manifest-snapshot test above), but reached through two fully
/// generated SPDX JSON artifacts instead -- proving the JSON round trip
/// (generate -> write -> `--before-sbom`/`--after-sbom` -> parse -> diff) is
/// the exact same comparison as diffing the manifests directly, for the
/// dependency/asset half of the document.
#[test]
fn diff_of_two_generated_sbom_json_artifacts_reports_the_same_changes_as_the_manifest_diff() {
    let dir = std::env::temp_dir().join(format!(
        "xenon-sbom-gen-json-diff-test-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let before_path = dir.join("before.spdx.json");
    let after_path = dir.join("after.spdx.json");
    generate_sbom_json(
        "before/dependencies.toml",
        "before/assets.lock",
        &before_path,
    );
    generate_sbom_json("after/dependencies.toml", "after/assets.lock", &after_path);

    let out = run(&[
        "diff",
        "--before-sbom",
        before_path.to_str().expect("utf8"),
        "--after-sbom",
        after_path.to_str().expect("utf8"),
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("+ tracing"), "{text}");
    assert!(text.contains("+ bundled-font-tinos-regular"), "{text}");
    assert!(text.contains("- old-crate"), "{text}");
    assert!(text.contains("~ png:"), "{text}");
    // Workspace crates are identical on both sides (same --repo-root,
    // same --created, both generated in this same test) -- they must
    // contribute nothing to this diff, same STRUCTURE guarantee the
    // manifest-diff "says nothing about unchanged" test checks.
    assert!(!text.contains("xenon-core"), "{text}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// OVERWRITE, through the JSON path: losing one of two simultaneous
/// `miniz_oxide` versions must still show as `changed`, not `removed` or a
/// silent no-op, when the comparison is done via two generated documents.
#[test]
fn diff_of_two_generated_sbom_json_artifacts_reports_partial_version_loss_as_changed() {
    let dir = std::env::temp_dir().join(format!(
        "xenon-sbom-gen-json-diff-partial-test-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let before_path = dir.join("before.spdx.json");
    let after_path = dir.join("after.spdx.json");
    generate_sbom_json(
        "before/dependencies.toml",
        "before/assets.lock",
        &before_path,
    );
    generate_sbom_json("after/dependencies.toml", "after/assets.lock", &after_path);

    let out = run(&[
        "diff",
        "--before-sbom",
        before_path.to_str().expect("utf8"),
        "--after-sbom",
        after_path.to_str().expect("utf8"),
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("~ miniz_oxide:"),
        "expected miniz_oxide to be reported as changed, got:\n{text}"
    );
    assert!(
        !text.contains("- miniz_oxide"),
        "miniz_oxide 0.9.1 still ships after -- must not be reported as fully removed:\n{text}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn diff_of_two_identical_generated_sbom_json_artifacts_reports_no_changes() {
    let dir = std::env::temp_dir().join(format!(
        "xenon-sbom-gen-json-diff-identical-test-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let before_path = dir.join("before.spdx.json");
    generate_sbom_json(
        "before/dependencies.toml",
        "before/assets.lock",
        &before_path,
    );

    let out = run(&[
        "diff",
        "--before-sbom",
        before_path.to_str().expect("utf8"),
        "--after-sbom",
        before_path.to_str().expect("utf8"),
    ]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "no component changes\n");

    let _ = std::fs::remove_dir_all(&dir);
}

/// Mixing the two diff input modes must be a clear, named CLI error, not a
/// silent pick of one mode over the other.
#[test]
fn diff_rejects_mixing_sbom_json_flags_with_manifest_snapshot_flags() {
    // Both --before-sbom/--after-sbom paths point at a REAL, successfully
    // generated SBOM document (not a nonexistent placeholder path) -- if the
    // mixing guard were ever silently dropped, the command would happily
    // read these real files and ignore --before-deps entirely, succeeding
    // instead of failing. Using real paths is what makes this test a check
    // on the guard specifically, not an incidental "file not found" failure
    // that would pass even with the guard deleted.
    let dir = std::env::temp_dir().join(format!(
        "xenon-sbom-gen-mixed-flags-test-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let sbom_path = dir.join("before.spdx.json");
    generate_sbom_json("before/dependencies.toml", "before/assets.lock", &sbom_path);

    let out = run(&[
        "diff",
        "--before-sbom",
        sbom_path.to_str().expect("utf8"),
        "--after-sbom",
        sbom_path.to_str().expect("utf8"),
        "--before-deps",
        fixture("before/dependencies.toml").to_str().expect("utf8"),
    ]);
    assert!(
        !out.status.success(),
        "mixing --before-sbom with --before-deps must fail, not silently pick a mode and succeed"
    );
    let err = stderr(&out);
    assert!(err.contains("cannot be combined"), "{err}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// Giving only one of `--before-sbom`/`--after-sbom` (without the manifest
/// flags either) must fail with a clear reason, not panic or silently diff
/// against an empty component list.
#[test]
fn diff_rejects_before_sbom_given_alone_without_after_sbom() {
    let out = run(&["diff", "--before-sbom", "before.spdx.json"]);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(
        err.contains("--before-sbom and --after-sbom must be given together"),
        "{err}"
    );
}

/// A `--before-sbom` path that isn't valid JSON at all must fail the run
/// with a named parse reason, not panic.
#[test]
fn diff_rejects_a_before_sbom_file_that_is_not_valid_json() {
    let dir = std::env::temp_dir().join(format!(
        "xenon-sbom-gen-json-diff-bad-json-test-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let bad_path = dir.join("not-json.txt");
    std::fs::write(&bad_path, "this is not json at all").expect("write bad fixture");

    let out = run(&[
        "diff",
        "--before-sbom",
        bad_path.to_str().expect("utf8"),
        "--after-sbom",
        bad_path.to_str().expect("utf8"),
    ]);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("malformed"), "{err}");

    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------- validation failure surfaces as a real CLI error ----------------

#[test]
fn a_vendored_asset_with_a_pending_hash_fails_the_run_with_a_named_reason() {
    let out = run(&[
        "diff",
        "--before-deps",
        fixture("invalid/empty_dependencies.toml")
            .to_str()
            .expect("utf8"),
        "--before-assets",
        fixture("invalid/assets_vendored_but_pending_hash.lock")
            .to_str()
            .expect("utf8"),
        "--after-deps",
        fixture("invalid/empty_dependencies.toml")
            .to_str()
            .expect("utf8"),
        "--after-assets",
        fixture("invalid/assets_vendored_but_pending_hash.lock")
            .to_str()
            .expect("utf8"),
    ]);
    assert!(
        !out.status.success(),
        "a vendored-but-pending asset must fail the run, not silently ship a fabricated SBOM entry"
    );
    let err = stderr(&out);
    assert!(err.contains("bundled-fonts"), "{err}");
    assert!(err.contains("pending"), "{err}");
}
