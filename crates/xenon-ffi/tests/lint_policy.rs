//! Drift guard for the one deliberate hole in SPEC-02's workspace lint
//! policy (ARCH-REQ-13 / ARCH-REQ-17(c)).
//!
//! **The hazard this exists to catch.** Every other workspace crate carries
//! `[lints] workspace = true` and therefore inherits whatever the root
//! `Cargo.toml` says. `xenon-ffi` cannot: App L C.3 makes it the workspace's
//! only `unsafe`, and `unsafe_code = "forbid"` is not overridable even by a
//! commented per-site `#[allow]` (`error[E0453]`), so this crate spells its
//! lint table out locally with `deny` instead. Cargo has no "inherit and
//! override one key" form, so that local table is a *copy* — and a copy
//! silently rots. If somebody adds a row to `[workspace.lints.clippy]`,
//! every crate but this one picks it up, and this crate quietly becomes the
//! least-linted crate in the workspace while being the only one allowed to
//! write `unsafe`. That is the exact inversion the policy is meant to
//! prevent.
//!
//! So this test asserts the two tables are identical **except** for the one
//! documented difference. It is a text comparison of two `Cargo.toml`s
//! rather than a `toml`-crate parse because no TOML parser is an
//! ARCH-REQ-18-approved dependency; the parsing below is deliberately
//! narrow (flat `key = "value"` rows inside a named section) and would
//! rather fail loudly on a shape it does not understand than guess.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

/// The one sanctioned difference between the two tables.
const DIFFERING_KEY: &str = "unsafe_code";
const WORKSPACE_LEVEL: &str = "forbid";
const FFI_LEVEL: &str = "deny";

fn repo_file(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join(relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Flat `key = "value"` rows of one `[section]`, in file order.
fn section_rows(manifest: &str, section: &str) -> Vec<(String, String)> {
    let header = format!("[{section}]");
    let mut rows = Vec::new();
    let mut inside = false;
    for raw in manifest.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            inside = line == header;
            continue;
        }
        if !inside || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .unwrap_or_else(|| panic!("unparsable row in [{section}]: {line}"));
        rows.push((
            key.trim().to_string(),
            value.trim().trim_matches('"').to_string(),
        ));
    }
    rows
}

#[test]
fn ffi_clippy_lints_match_the_workspace_table_exactly() {
    let root = repo_file("Cargo.toml");
    let ffi = repo_file("crates/xenon-ffi/Cargo.toml");

    let workspace_clippy = section_rows(&root, "workspace.lints.clippy");
    let ffi_clippy = section_rows(&ffi, "lints.clippy");

    assert!(
        !workspace_clippy.is_empty(),
        "[workspace.lints.clippy] should not be empty; if the policy really \
         moved elsewhere, this test needs updating with it"
    );
    assert_eq!(
        ffi_clippy, workspace_clippy,
        "xenon-ffi's local [lints.clippy] has drifted from \
         [workspace.lints.clippy]. It is a hand-maintained copy (Cargo has no \
         inherit-and-override form) and MUST be re-synced: this crate is the \
         one allowed to write `unsafe`, so it must never be the least-linted."
    );
}

#[test]
fn ffi_rust_lints_differ_from_the_workspace_table_only_by_the_unsafe_code_level() {
    let root = repo_file("Cargo.toml");
    let ffi = repo_file("crates/xenon-ffi/Cargo.toml");

    let workspace_rust = section_rows(&root, "workspace.lints.rust");
    let ffi_rust = section_rows(&ffi, "lints.rust");

    assert_eq!(
        workspace_rust,
        vec![(DIFFERING_KEY.to_string(), WORKSPACE_LEVEL.to_string())],
        "[workspace.lints.rust] gained or lost a row; xenon-ffi's local copy \
         must be re-synced by hand and this test updated deliberately"
    );
    assert_eq!(
        ffi_rust,
        vec![(DIFFERING_KEY.to_string(), FFI_LEVEL.to_string())],
        "xenon-ffi must deny (not forbid, not allow) unsafe_code: `forbid` \
         makes the App L C.3 exception uncompilable, `allow` would let an \
         undocumented `unsafe` in without a per-site opt-out"
    );
}

/// The inheritance form and the local form are mutually exclusive in Cargo;
/// having both, or reverting to the inherited one, would silently restore
/// `forbid` and break every `#[allow(unsafe_code)]` site in this crate.
#[test]
fn ffi_does_not_also_inherit_the_workspace_lints_table() {
    let ffi = repo_file("crates/xenon-ffi/Cargo.toml");
    let inherits = ffi
        .lines()
        .map(str::trim)
        .any(|line| line == "workspace = true" || line == "[lints]");
    assert!(
        !inherits,
        "crates/xenon-ffi/Cargo.toml must not carry `[lints] workspace = true` \
         alongside its local [lints.rust]/[lints.clippy] tables"
    );
}
