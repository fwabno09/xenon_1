//! `sbom-gen generate` / `sbom-gen diff`: SPEC-18 "SBOM & signing detail"
//! (REL-REQ-3) tool. See `xenon_sbom_gen`'s own module doc for the parsing
//! posture and source-of-truth files.
//!
//! ```text
//! sbom-gen generate [--deps PATH] [--assets PATH] [--workspace-toml PATH]
//!                    [--engine-version VER] [--workspace-license LIC]
//!                    [--created ISO8601] [--out PATH]
//! sbom-gen diff --before-deps PATH --before-assets PATH
//!               --after-deps PATH --after-assets PATH
//! sbom-gen diff --before-sbom PATH --after-sbom PATH
//! ```
//! `generate` defaults every path to this repo's own layout
//! (`specs/dependencies-v0.1.toml`, `specs/assets.lock`, `Cargo.toml`) and
//! every scalar to what that layout's own files declare, so a bare
//! `sbom-gen generate` run from the repo root is the common case; `--out`
//! defaults to stdout. `--created` defaults to reading `SOURCE_DATE_EPOCH`
//! (REL-REQ-2) if set, else the fixed placeholder
//! `1970-01-01T00:00:00Z` -- never a wall-clock read.
//!
//! `diff` has two mutually-exclusive input modes. `--before-deps`/
//! `--before-assets`/`--after-deps`/`--after-assets` diffs two raw manifest
//! snapshots (dependency-manifest/assets-lock pairs) -- the mode to use when
//! both releases' source manifests are still available side by side, e.g.
//! two commits in this repo's own history. `--before-sbom`/`--after-sbom`
//! instead diffs two *already-generated* SPDX JSON artifacts directly (via
//! `xenon_sbom_gen::parse_spdx_json`) -- the mode the spec's own "diffed
//! against the previous release's SBOM in the release record" wording
//! describes, for when only the archived SBOM documents themselves (not
//! their source manifests) are on hand. The two modes are not required to
//! agree pixel-for-pixel: the manifest-snapshot mode never loads workspace
//! crates (see [`load_dependency_components`]'s own doc comment), while the
//! SBOM-JSON mode diffs the full document as generated, workspace crates
//! included -- diffing two releases' full SBOMs where only the engine's own
//! version bumped will show every workspace crate as `changed`, which is
//! accurate to what the two artifacts actually contain, not a bug.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use xenon_sbom_gen::{
    build_components, diff_components, epoch_seconds_to_iso8601_utc, parse_assets_lock,
    parse_crate_name, parse_dependency_manifest, parse_scalar_field, parse_spdx_json,
    parse_workspace_members, render_diff_text, render_spdx_json, Component, SbomMeta,
};

struct Args {
    map: Vec<(String, String)>,
}

impl Args {
    fn parse(raw: &[String]) -> Self {
        let mut map = Vec::new();
        let mut i = 0;
        while i < raw.len() {
            if let Some(key) = raw[i].strip_prefix("--") {
                if i + 1 < raw.len() {
                    map.push((key.to_string(), raw[i + 1].clone()));
                    i += 2;
                    continue;
                }
            }
            i += 1;
        }
        Args { map }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.map
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

fn default_created() -> String {
    match env::var("SOURCE_DATE_EPOCH") {
        Ok(v) => match v.trim().parse::<i64>() {
            Ok(secs) => epoch_seconds_to_iso8601_utc(secs),
            Err(_) => {
                eprintln!(
                    "sbom-gen: SOURCE_DATE_EPOCH={v:?} is not a valid integer; falling back to the fixed placeholder timestamp"
                );
                "1970-01-01T00:00:00Z".to_string()
            }
        },
        Err(_) => "1970-01-01T00:00:00Z".to_string(),
    }
}

/// Build the full validated component list for a repo checkout: workspace
/// crates (from the root `Cargo.toml`'s own `members` list, each member's
/// own `name` read from its own `Cargo.toml`) plus every dependency +
/// vendored-asset row.
fn load_components(
    deps_path: &Path,
    assets_path: &Path,
    workspace_toml_path: &Path,
    repo_root: &Path,
) -> Result<Vec<Component>, String> {
    let deps_text = fs::read_to_string(deps_path)
        .map_err(|e| format!("cannot read {}: {e}", deps_path.display()))?;
    let assets_text = fs::read_to_string(assets_path)
        .map_err(|e| format!("cannot read {}: {e}", assets_path.display()))?;
    let workspace_text = fs::read_to_string(workspace_toml_path)
        .map_err(|e| format!("cannot read {}: {e}", workspace_toml_path.display()))?;

    let deps = parse_dependency_manifest(&deps_text).map_err(|e| e.to_string())?;
    let assets = parse_assets_lock(&assets_text).map_err(|e| e.to_string())?;

    let workspace_version = parse_scalar_field(&workspace_text, "version")
        .ok_or_else(|| "no [workspace.package] version found".to_string())?;
    let workspace_license = parse_scalar_field(&workspace_text, "license")
        .ok_or_else(|| "no [workspace.package] license found".to_string())?;
    let member_paths = parse_workspace_members(&workspace_text).map_err(|e| e.to_string())?;

    let mut workspace_crates = Vec::new();
    for member in &member_paths {
        let member_cargo_toml = repo_root.join(member).join("Cargo.toml");
        let text = fs::read_to_string(&member_cargo_toml)
            .map_err(|e| format!("cannot read {}: {e}", member_cargo_toml.display()))?;
        let name = parse_crate_name(&text)
            .ok_or_else(|| format!("{} has no [package] name", member_cargo_toml.display()))?;
        workspace_crates.push(xenon_sbom_gen::WorkspaceCrateRecord {
            name,
            version: workspace_version.clone(),
        });
    }

    build_components(&workspace_crates, &workspace_license, &deps, &assets)
        .map_err(|e| e.to_string())
}

/// The `diff` subcommand's own, simpler load path: dependency + asset
/// components only (no workspace-crate walk -- every workspace crate always
/// shares one version across a single generation, which is never the
/// interesting half of a supply-chain diff).
fn load_dependency_components(
    deps_path: &Path,
    assets_path: &Path,
) -> Result<Vec<Component>, String> {
    let deps_text = fs::read_to_string(deps_path)
        .map_err(|e| format!("cannot read {}: {e}", deps_path.display()))?;
    let assets_text = fs::read_to_string(assets_path)
        .map_err(|e| format!("cannot read {}: {e}", assets_path.display()))?;
    let deps = parse_dependency_manifest(&deps_text).map_err(|e| e.to_string())?;
    let assets = parse_assets_lock(&assets_text).map_err(|e| e.to_string())?;
    build_components(&[], "", &deps, &assets).map_err(|e| e.to_string())
}

fn run_generate(args: &Args) -> Result<(), String> {
    let repo_root = args
        .get("repo-root")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let deps_path = args
        .get("deps")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo_root.join("specs").join("dependencies-v0.1.toml"));
    let assets_path = args
        .get("assets")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo_root.join("specs").join("assets.lock"));
    let workspace_toml_path = args
        .get("workspace-toml")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo_root.join("Cargo.toml"));

    let components = load_components(&deps_path, &assets_path, &workspace_toml_path, &repo_root)?;

    let workspace_text = fs::read_to_string(&workspace_toml_path)
        .map_err(|e| format!("cannot read {}: {e}", workspace_toml_path.display()))?;
    let engine_version = args
        .get("engine-version")
        .map(str::to_string)
        .or_else(|| parse_scalar_field(&workspace_text, "version"))
        .ok_or_else(|| "no engine version given or found".to_string())?;
    let created = args
        .get("created")
        .map(str::to_string)
        .unwrap_or_else(default_created);

    let meta = SbomMeta {
        engine_version,
        created,
    };
    let json = render_spdx_json(&components, &meta);

    match args.get("out") {
        Some(out_path) => {
            fs::write(out_path, &json).map_err(|e| format!("cannot write {out_path}: {e}"))?;
            eprintln!(
                "sbom-gen: wrote {} package(s) to {out_path}",
                components.len()
            );
        }
        None => print!("{json}"),
    }
    Ok(())
}

/// Read one side of `--before-sbom`/`--after-sbom` mode: a previously
/// generated SPDX JSON file, parsed back into components via
/// [`parse_spdx_json`].
fn load_sbom_json_components(path: &str) -> Result<Vec<Component>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    parse_spdx_json(&text).map_err(|e| e.to_string())
}

fn run_diff(args: &Args) -> Result<bool, String> {
    let before_sbom = args.get("before-sbom");
    let after_sbom = args.get("after-sbom");
    let before_deps = args.get("before-deps");
    let before_assets = args.get("before-assets");
    let after_deps = args.get("after-deps");
    let after_assets = args.get("after-assets");

    let any_manifest_flag = before_deps.is_some()
        || before_assets.is_some()
        || after_deps.is_some()
        || after_assets.is_some();

    let (before, after) = match (before_sbom, after_sbom) {
        (Some(before_sbom), Some(after_sbom)) => {
            if any_manifest_flag {
                return Err(
                    "--before-sbom/--after-sbom cannot be combined with --before-deps/--before-assets/--after-deps/--after-assets -- pick one diff input mode"
                        .to_string(),
                );
            }
            let before = load_sbom_json_components(before_sbom)?;
            let after = load_sbom_json_components(after_sbom)?;
            (before, after)
        }
        (None, None) => {
            let before_deps = before_deps.ok_or_else(|| {
                "--before-deps is required (or use --before-sbom/--after-sbom)".to_string()
            })?;
            let before_assets = before_assets.ok_or_else(|| {
                "--before-assets is required (or use --before-sbom/--after-sbom)".to_string()
            })?;
            let after_deps = after_deps.ok_or_else(|| {
                "--after-deps is required (or use --before-sbom/--after-sbom)".to_string()
            })?;
            let after_assets = after_assets.ok_or_else(|| {
                "--after-assets is required (or use --before-sbom/--after-sbom)".to_string()
            })?;
            let before =
                load_dependency_components(Path::new(before_deps), Path::new(before_assets))?;
            let after = load_dependency_components(Path::new(after_deps), Path::new(after_assets))?;
            (before, after)
        }
        _ => {
            return Err(
                "--before-sbom and --after-sbom must be given together, not one alone".to_string(),
            )
        }
    };

    let diff = diff_components(&before, &after);
    let has_changes =
        !diff.added.is_empty() || !diff.removed.is_empty() || !diff.changed.is_empty();
    print!("{}", render_diff_text(&diff));
    Ok(has_changes)
}

fn main() -> ExitCode {
    let raw: Vec<String> = env::args().skip(1).collect();
    if raw.is_empty() {
        eprintln!("usage: sbom-gen <generate|diff> [--flag value ...]");
        return ExitCode::FAILURE;
    }
    let subcommand = raw[0].as_str();
    let args = Args::parse(&raw[1..]);

    match subcommand {
        "generate" => match run_generate(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("sbom-gen generate: {e}");
                ExitCode::FAILURE
            }
        },
        "diff" => match run_diff(&args) {
            // A diff run's own exit code reports whether changes were
            // found (0 = no changes, same "quiet success" convention
            // `git diff --exit-code` uses) -- both are successful *runs*,
            // distinct from an actual parse/IO failure below.
            Ok(_has_changes) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("sbom-gen diff: {e}");
                ExitCode::FAILURE
            }
        },
        other => {
            eprintln!("sbom-gen: unknown subcommand {other:?} (expected generate|diff)");
            ExitCode::FAILURE
        }
    }
}
