//! ARCH-REQ-6 layer check: the workspace-internal dependency graph must be
//! exactly the ARCH-REQ-1 edge set (SPEC-02); any edge not listed is
//! prohibited, including dev- and build-dependency edges (SPEC-02 lists
//! "a test crate importing raster from opc" as a normative forbidden-edge
//! example).
//!
//! Implementation notes:
//! - This scans `crates/*/Cargo.toml` manifests instead of `cargo metadata`
//!   because parsing metadata JSON would need serde_json, and dependency
//!   additions require the ARCH-REQ-9/ARCH-REQ-18 intake step first. For
//!   workspace-internal path dependencies the declared graph and the
//!   resolved graph are identical, so the check is equivalent for the edges
//!   ARCH-REQ-1 governs. Upgrade to `cargo metadata` when serde_json lands
//!   via the sanctioned intake (App K B.1).
//! - Crate-name mapping: ARCH-REQ-1 speaks module names (api/scene/diag);
//!   this workspace uses xenon-core / xenon-raster / xenon-verify (the names
//!   SPEC-02's CI touch map uses).
//! - xenon-xml is not listed in the ARCH-REQ-1 edge set (the edge set
//!   predates the crate). The provisional reading encoded here allows only
//!   model -> xml (RawTree/UnknownBag + part writers live above opc, which
//!   itself "has no XML knowledge" per SPEC-02). Widening this needs a spec
//!   amendment through the registry discipline, not an edit here.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

/// The exact crate set of the workspace (SPEC-02 layout).
const CRATES: &[&str] = &[
    "xenon-anim",
    "xenon-cli",
    "xenon-core",
    "xenon-ffi",
    "xenon-layout",
    "xenon-model",
    "xenon-opc",
    "xenon-raster",
    "xenon-ui",
    "xenon-verify",
    "xenon-viewer",
    "xenon-wasm",
    "xenon-xml",
];

/// ARCH-REQ-1 edge set, mapped to workspace crate names.
const ALLOWED: &[(&str, &[&str])] = &[
    ("xenon-opc", &[]),
    ("xenon-xml", &[]),
    ("xenon-model", &["xenon-opc", "xenon-xml"]),
    ("xenon-layout", &["xenon-model"]),
    ("xenon-raster", &["xenon-layout"]),
    (
        "xenon-verify",
        &["xenon-model", "xenon-layout", "xenon-raster"],
    ),
    ("xenon-anim", &["xenon-model"]),
    (
        "xenon-core",
        &[
            "xenon-opc",
            "xenon-xml",
            "xenon-model",
            "xenon-layout",
            "xenon-raster",
            "xenon-verify",
            "xenon-anim",
        ],
    ),
    ("xenon-ffi", &["xenon-core"]),
    ("xenon-wasm", &["xenon-core"]),
    ("xenon-cli", &["xenon-core"]),
    // ARCH-REQ-1 names `viewer -> api` explicitly, so this edge is the
    // spec's own, not a widening. One documented deviation from the
    // parenthetical: the spec qualifies it "(WASM binding only)", and
    // `xenon-viewer` is a native loopback HTTP server rather than a WASM
    // binding -- because `wasm-bindgen` (the JS marshalling layer the WASM
    // route needs) is still PROPOSED, NOT ADOPTED in
    // `docs/decisions/dep-intake-011-wasm-bindgen.md`, an open decision
    // belonging to the repo owner. The *edge* is unchanged either way
    // (viewer sees only the API crate); only the transport differs, and
    // `xenon-viewer`'s own module doc comment states this in full rather
    // than letting the deviation sit silently in a table.
    //
    // `viewer -> ui`: the page the viewer serves lives in a crate of its
    // own so that the GUI is decoupled from everything else by
    // construction (docs/decisions/arch-001-ui-crate.md). `xenon-ui` is a
    // leaf with NO edges -- it holds only the page's files -- so the GUI
    // cannot reach engine code, and it reaches the engine at runtime only
    // through the viewer's HTTP API. Both halves are checked here: the
    // empty edge list below, and this being the only edge into it.
    ("xenon-viewer", &["xenon-core", "xenon-ui"]),
    ("xenon-ui", &[]),
];

fn edge_allowed(from: &str, to: &str) -> bool {
    ALLOWED
        .iter()
        .find(|(name, _)| *name == from)
        .map(|(_, deps)| deps.contains(&to))
        .unwrap_or(false)
}

/// `[dependencies.xenon-foo]`-style header -> Some("xenon-foo").
fn dep_table_name(section: &str) -> Option<&str> {
    for prefix in ["dependencies.", "dev-dependencies.", "build-dependencies."] {
        if let Some(rest) = section.strip_prefix(prefix) {
            return Some(rest);
        }
    }
    None
}

fn is_dep_section(section: &str) -> bool {
    section == "dependencies"
        || section == "dev-dependencies"
        || section == "build-dependencies"
        || section.ends_with(".dependencies")
        || section.ends_with(".dev-dependencies")
        || section.ends_with(".build-dependencies")
}

/// Collect workspace-internal dependency names from one Cargo.toml.
/// Fails closed: an internal crate referenced under a renamed key is a
/// violation by construction (the check cannot see through renames).
fn internal_deps(manifest: &str, manifest_name: &str) -> Vec<String> {
    let mut deps = Vec::new();
    let mut in_dep_section = false;
    for raw in manifest.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            let section = line.trim_start_matches('[').trim_end_matches(']').trim();
            if let Some(name) = dep_table_name(section) {
                in_dep_section = false;
                if name.trim_matches('"').starts_with("xenon-") {
                    deps.push(name.trim_matches('"').to_string());
                }
            } else {
                in_dep_section = is_dep_section(section);
            }
            continue;
        }
        if !in_dep_section || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(eq) = line.find('=') {
            let key = line[..eq].trim().trim_matches('"');
            if key.starts_with("xenon-") {
                deps.push(key.to_string());
            } else if line.contains("xenon-") {
                panic!(
                    "{manifest_name}: internal crate referenced under a renamed \
                     key; layer_check requires the real crate name: {line}"
                );
            }
        }
    }
    deps
}

#[test]
fn layer_dag_matches_arch_req_1() {
    let crates_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("crates");
    let mut names: Vec<String> = Vec::new();
    let mut violations: Vec<String> = Vec::new();

    for entry in fs::read_dir(&crates_dir).expect("read crates/ dir") {
        let entry = entry.expect("crates/ dir entry");
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry
            .file_name()
            .into_string()
            .expect("crate dir name is UTF-8");
        let manifest =
            fs::read_to_string(entry.path().join("Cargo.toml")).expect("read crate Cargo.toml");
        for dep in internal_deps(&manifest, &name) {
            if !edge_allowed(&name, &dep) {
                violations.push(format!("{name} -> {dep}"));
            }
        }
        names.push(name);
    }

    names.sort();
    let found: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    let mut expected: Vec<&str> = CRATES.to_vec();
    expected.sort();
    assert_eq!(
        found, expected,
        "crate set drift vs SPEC-02 layout; update ARCH-REQ-1 mapping via a \
         spec-cited change, not by editing this list casually"
    );

    violations.sort();
    assert!(
        violations.is_empty(),
        "forbidden dependency edges (ARCH-REQ-1): {violations:?}"
    );
}

/// Parser self-test (red-fixture discipline, App C): every TOML dependency
/// declaration form the check must see is exercised here.
#[test]
fn internal_deps_parser_reads_all_toml_dep_forms() {
    let sample = r#"
[package]
name = "xenon-sample"

[dependencies]
xenon-opc = { path = "../xenon-opc" }
quick-xml = "0.31"

[dev-dependencies]
xenon-layout = { path = "../xenon-layout" }

[build-dependencies.xenon-model]
path = "../xenon-model"
"#;
    let mut deps = internal_deps(sample, "xenon-sample");
    deps.sort();
    assert_eq!(deps, vec!["xenon-layout", "xenon-model", "xenon-opc"]);
}

#[test]
#[should_panic(expected = "renamed")]
fn internal_deps_parser_fails_closed_on_renames() {
    let sample = "[dependencies]\nopc = { package = \"xenon-opc\", path = \"../xenon-opc\" }\n";
    let _ = internal_deps(sample, "xenon-sample");
}

/// ARCH-REQ-1's own text calls out three edges by name as
/// "Forbidden-edge examples (normative test fixtures)": `layout -> scene`
/// (inversion), `model -> verify` (diagnostics are produced about the
/// model, not by it), and `opc -> model` (cycle) -- plus ARCH-REQ-17(a),
/// which requires the DAG lint to run "including forbidden-edge fixtures
/// red-test". `layer_dag_matches_arch_req_1` only ever walks *today's real*
/// `crates/*/Cargo.toml`, so none of those three fixtures is exercised
/// unless some future PR happens to introduce exactly that bad edge; a
/// silent bug in `edge_allowed`/`internal_deps` that started permitting one
/// of them would ship unnoticed. This drives the three named examples
/// through the same manifest-parsing path `layer_dag_matches_arch_req_1`
/// uses (not just `ALLOWED` in isolation) and asserts each is rejected.
#[test]
fn forbidden_edges_from_arch_req_1_examples_are_rejected() {
    // (crate under test, forbidden dependency, SPEC-02's own label for the edge)
    let cases: &[(&str, &str, &str)] = &[
        ("xenon-layout", "xenon-raster", "layout->scene (inversion)"),
        (
            "xenon-model",
            "xenon-verify",
            "model->verify (diagnostics are produced about the model, not by it)",
        ),
        ("xenon-opc", "xenon-model", "opc->model (cycle)"),
    ];

    for (from, to, label) in cases {
        let manifest = format!(
            "[package]\nname = \"{from}\"\n\n[dependencies]\n{to} = {{ path = \"../{to}\" }}\n"
        );
        let deps = internal_deps(&manifest, from);
        assert_eq!(
            deps,
            vec![(*to).to_string()],
            "fixture setup broken: {from}'s synthetic manifest should declare exactly {to}"
        );
        assert!(
            !edge_allowed(from, to),
            "ARCH-REQ-1 forbidden edge slipped through: {label} ({from} -> {to}) \
             must be rejected by edge_allowed"
        );
    }
}
