//! ARCH-REQ-9 / ARCH-REQ-17(b) licence-gate drift guard.
//!
//! SPEC-02's own CI enforcement list names, as gate (b), "cargo deny check
//! licenses bans advisories sources" -- but as of this test's own creation
//! no `cargo-deny` binary install has been sanctioned in this workspace
//! (see `docs/decisions/tool-intake-001-cargo-deny.md`), so the real tool
//! cannot run here yet. This test is the interim, network-free mechanism:
//! it keeps the root `deny.toml`'s `[licenses] allow` list and
//! `specs/dependencies-v0.1.toml`'s own recorded `license = "..."` fields
//! in sync, in both directions --
//!
//! - every SPDX licence identifier any pinned dependency actually carries
//!   must already be present in `deny.toml`'s allow-list (otherwise a
//!   future dependency intake could quietly introduce a copyleft licence
//!   and nothing here -- or `cargo deny`, once installed -- would ever see
//!   it fail), and
//! - `deny.toml`'s allow-list must not carry any identifier that no pinned
//!   dependency actually needs (an over-broad allow-list is a silent hole:
//!   it means a *future* dependency could carry that licence and slip
//!   through without any review ever having looked at it for this specific
//!   crate).
//!
//! It also checks `deny.toml`'s structural shape (the four ARCH-REQ-17(b)
//! sections all present; the `[bans] deny` list actually names `image` per
//! the F2 amendment recorded in `docs/dependency-intake.md`) -- presence of
//! the file alone would not catch a `deny.toml` that forgot a whole
//! section.
//!
//! Implementation notes (same posture as `layer_check.rs`): hand-rolled
//! line scanning instead of a TOML-parsing crate, because parsing real TOML
//! would need `toml`/`serde`, and pulling in a new dependency to check the
//! dependency gate is circular. Both files here are simple enough
//! (line-oriented, one `key = "value"` per line, no nested inline tables in
//! the fields this test reads) that a small hand parser is exact, not an
//! approximation.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Split a licence expression into its atomic SPDX identifiers. Deliberately
/// coarse: this is a drift *detector* over the leaf identifiers an
/// allow-list must cover, not a full SPDX boolean-expression evaluator (the
/// same simplification `cargo-deny`'s own `allow` list operates under --
/// every leaf identifier in the expression must be individually permitted).
/// Splits on every one of " OR ", " AND ", and a bare "/" so both the
/// modern SPDX form ("MIT OR Apache-2.0") and the legacy pre-SPDX
/// slash-separated form a few older crates still carry ("MIT/Apache-2.0",
/// e.g. `version_check`) land on the same identifier set. Also strips outer
/// parentheses from each split token (`"(MIT OR Apache-2.0) AND IJG"` ->
/// `["MIT", "Apache-2.0", "IJG"]`, not `["(MIT", "Apache-2.0)", "IJG"]`) --
/// grouping parens carry precedence, not identifier content, and this
/// function already discards precedence by treating AND/OR as equivalent
/// flat separators, so dropping the parens is the same simplification
/// applied consistently, not a new one.
fn split_license_expr(expr: &str) -> Vec<String> {
    expr.replace(" OR ", "/")
        .replace(" AND ", "/")
        .split('/')
        .map(|s| {
            s.trim()
                .trim_start_matches('(')
                .trim_end_matches(')')
                .trim()
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// One `[[dependency]]` record's `name`/`license` fields, as recorded in
/// `specs/dependencies-v0.1.toml`.
struct DepRecord {
    name: String,
    license: String,
}

/// Parse every `[[dependency]]` block's `name = "..."` and
/// `license = "..."` lines out of the ARCH-REQ-18 manifest. Fails closed:
/// a `[[dependency]]` block missing either field panics rather than being
/// silently skipped (an incomplete record would otherwise never contribute
/// its licence to the allow-list check below, which is exactly the kind of
/// silent gap this test exists to prevent elsewhere).
fn parse_dependency_manifest(text: &str) -> Vec<DepRecord> {
    let mut records = Vec::new();
    let mut cur_name: Option<String> = None;
    let mut cur_license: Option<String> = None;
    let mut in_block = false;

    fn flush(name: &mut Option<String>, license: &mut Option<String>, out: &mut Vec<DepRecord>) {
        if name.is_some() || license.is_some() {
            let n = name.take().expect("[[dependency]] block missing `name`");
            let l = license
                .take()
                .expect("[[dependency]] block missing `license`");
            out.push(DepRecord {
                name: n,
                license: l,
            });
        }
    }

    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('#') {
            continue;
        }
        if line == "[[dependency]]" {
            flush(&mut cur_name, &mut cur_license, &mut records);
            in_block = true;
            continue;
        }
        if line.starts_with('[') && line != "[[dependency]]" {
            // Any other table header ends the current dependency block.
            flush(&mut cur_name, &mut cur_license, &mut records);
            in_block = false;
            continue;
        }
        if !in_block {
            continue;
        }
        if let Some(rest) = line.strip_prefix("name") {
            if let Some(v) = value_of(rest) {
                cur_name = Some(v);
            }
        } else if let Some(rest) = line.strip_prefix("license") {
            if let Some(v) = value_of(rest) {
                cur_license = Some(v);
            }
        }
    }
    flush(&mut cur_name, &mut cur_license, &mut records);
    records
}

/// `  = "value" # trailing comment` -> Some("value"), for a line already
/// stripped of its leading key.
fn value_of(after_key: &str) -> Option<String> {
    let after_key = after_key.trim_start();
    let after_eq = after_key.strip_prefix('=')?.trim_start();
    let mut chars = after_eq.chars();
    if chars.next()? != '"' {
        return None;
    }
    let rest = chars.as_str();
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Extract `deny.toml`'s `[licenses] allow = [...]` list.
fn parse_deny_allow_list(text: &str) -> Vec<String> {
    let mut in_licenses = false;
    let mut in_allow = false;
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        // Full-line `#` comments (this project's own convention for
        // explaining a specific allow-list entry, e.g. dep-intake-010's
        // IJG justification) must never reach the tokenizer below --
        // without this, a comment word list like "real, distinct" would
        // itself split on the comma and get misread as bogus allow-list
        // entries. A trailing inline `# ...` after real content is
        // stripped the same way; no real SPDX identifier or TOML token in
        // this file ever contains a literal `#`.
        let line = match line.find('#') {
            Some(idx) => line[..idx].trim(),
            None => line,
        };
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && !line.starts_with("[[") {
            in_licenses = line.trim_start_matches('[').trim_end_matches(']') == "licenses";
            continue;
        }
        if !in_licenses {
            continue;
        }
        if line.starts_with("allow") && line.contains('=') {
            in_allow = true;
        }
        if in_allow {
            for tok in line.split(',') {
                let tok = tok
                    .trim()
                    .trim_start_matches("allow")
                    .trim_start()
                    .trim_start_matches('=')
                    .trim()
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .trim()
                    .trim_matches('"');
                if !tok.is_empty() {
                    out.push(tok.to_string());
                }
            }
            if line.contains(']') {
                in_allow = false;
            }
        }
    }
    out
}

/// Does `deny.toml`'s `[bans] deny` list name the given crate?
fn deny_bans_deny_list_names(text: &str, crate_name: &str) -> bool {
    let mut in_bans = false;
    let mut in_deny_list = false;
    let mut depth: i32 = 0;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') && !line.starts_with("[[") {
            in_bans = line.trim_start_matches('[').trim_end_matches(']') == "bans";
            continue;
        }
        if !in_bans {
            continue;
        }
        if !in_deny_list && line.starts_with("deny") && line.contains('=') {
            in_deny_list = true;
        }
        if in_deny_list {
            depth += line.matches('[').count() as i32;
            depth -= line.matches(']').count() as i32;
            if line.contains(&format!("\"{crate_name}\"")) {
                return true;
            }
            if depth <= 0 && line.contains(']') {
                in_deny_list = false;
            }
        }
    }
    false
}

fn read(rel: &str) -> String {
    let path = workspace_root().join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn deny_toml_allow_list_covers_every_pinned_dependency_license() {
    let manifest = read("specs/dependencies-v0.1.toml");
    let deny = read("deny.toml");

    let deps = parse_dependency_manifest(&manifest);
    assert!(
        deps.len() >= 30,
        "sanity floor: expected at least 30 [[dependency]] records in \
         specs/dependencies-v0.1.toml, found {} -- parser likely broken",
        deps.len()
    );

    let allow: BTreeSet<String> = parse_deny_allow_list(&deny).into_iter().collect();
    assert!(
        !allow.is_empty(),
        "deny.toml [licenses] allow list parsed empty -- parser or file is broken"
    );

    let mut missing: Vec<String> = Vec::new();
    for dep in &deps {
        for token in split_license_expr(&dep.license) {
            if !allow.contains(&token) {
                missing.push(format!(
                    "{} needs \"{}\" ({})",
                    dep.name, token, dep.license
                ));
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "specs/dependencies-v0.1.toml records a licence not yet permitted by \
         deny.toml's [licenses] allow list -- add it to deny.toml (with a \
         reviewed reason) before this can be anything but a silent hole: \
         {missing:?}"
    );
}

#[test]
fn deny_toml_allow_list_has_no_unused_entries() {
    // The reverse direction: every identifier deny.toml permits must be
    // load-bearing for at least one pinned dependency. An allow-list entry
    // nothing currently needs is exactly the kind of over-broad grant that
    // would let a *future*, never-individually-reviewed dependency slip
    // through on that licence alone.
    let manifest = read("specs/dependencies-v0.1.toml");
    let deny = read("deny.toml");

    let deps = parse_dependency_manifest(&manifest);
    let mut used: BTreeSet<String> = BTreeSet::new();
    for dep in &deps {
        for token in split_license_expr(&dep.license) {
            used.insert(token);
        }
    }

    let allow = parse_deny_allow_list(&deny);
    assert!(
        !allow.is_empty(),
        "deny.toml [licenses] allow list parsed empty -- parser or file is broken"
    );

    let mut unused: Vec<&String> = allow.iter().filter(|id| !used.contains(*id)).collect();
    unused.sort();
    assert!(
        unused.is_empty(),
        "deny.toml's [licenses] allow list permits identifiers no pinned \
         dependency currently needs -- remove them (or, if a dependency \
         intake really does need one, add it there in the same commit): \
         {unused:?}"
    );

    // Structure, not just membership: no duplicate entries either (a
    // careless hand-edit could list the same identifier twice without
    // changing behaviour but signalling the file was edited without care).
    let mut sorted = allow.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(
        sorted.len(),
        allow.len(),
        "deny.toml's [licenses] allow list has duplicate entries: {allow:?}"
    );
}

#[test]
fn deny_toml_has_all_four_arch_req_17b_sections_and_bans_image() {
    let deny = read("deny.toml");
    for section in ["[licenses]", "[bans]", "[advisories]", "[sources]"] {
        assert!(
            deny.contains(section),
            "deny.toml is missing the {section} section required by \
             ARCH-REQ-17(b) (\"cargo deny check licenses bans advisories \
             sources\" names all four)"
        );
    }
    assert!(
        deny_bans_deny_list_names(&deny, "image"),
        "deny.toml's [bans] deny list must name \"image\" -- the F2 \
         amendment (docs/dependency-intake.md) deletes the `image` crate \
         from the v0.1 candidate set; MEDIA-REQ-1/App K B.1 require no \
         pixel-decode symbol from it be linkable in engine profiles"
    );
}

/// Parser self-test: every licence-expression shape this test suite relies
/// on (single identifier, `OR`-joined pair, mixed `OR`/`AND`, legacy
/// slash-separated) must split to the exact expected leaf set.
#[test]
fn split_license_expr_handles_every_shape_in_the_real_manifest() {
    assert_eq!(split_license_expr("MIT"), vec!["MIT"]);
    assert_eq!(
        split_license_expr("MIT OR Apache-2.0"),
        vec!["MIT", "Apache-2.0"]
    );
    assert_eq!(
        split_license_expr("MIT OR Zlib OR Apache-2.0"),
        vec!["MIT", "Zlib", "Apache-2.0"]
    );
    assert_eq!(
        split_license_expr("MIT OR Apache-2.0 AND Unicode-3.0"),
        vec!["MIT", "Apache-2.0", "Unicode-3.0"]
    );
    // Legacy pre-SPDX slash form (version_check 0.9.5's actual manifest
    // field, recorded verbatim in specs/dependencies-v0.1.toml).
    assert_eq!(
        split_license_expr("MIT/Apache-2.0"),
        vec!["MIT", "Apache-2.0"]
    );
    // Parenthesized OR-group combined with a top-level AND (jpeg-encoder's
    // real manifest field, dep-intake-010) -- the grouping parens must not
    // leak into the split identifiers themselves.
    assert_eq!(
        split_license_expr("(MIT OR Apache-2.0) AND IJG"),
        vec!["MIT", "Apache-2.0", "IJG"]
    );
}

/// Parser self-test for `parse_dependency_manifest`, including the
/// "overwriting" shape: a manifest amended in place (a later
/// `[[dependency]]` block for a name that already appeared earlier, the
/// real shape a dependency-intake amendment takes when it revises an
/// existing pin rather than adding a new one) must be read fresh every
/// call -- the second record's licence must win for that occurrence, not
/// get silently dropped or merged with the first.
#[test]
fn parse_dependency_manifest_reads_every_block_including_amended_duplicates() {
    let sample = r#"
[[dependency]]
name = "alpha"
version = "1.0.0"
license = "MIT"
kind = "direct"

[[dependency]]
name = "beta"
license = "MIT OR Apache-2.0"
kind = "transitive"

# A later block amending an earlier name's recorded licence (the real shape
# an intake correction takes -- e.g. dep-intake-007's own documented
# correction of a prior round's misattribution). Both occurrences must be
# seen; this parser makes no attempt to deduplicate by name, so a
# real-world amendment must physically replace the old block, and this test
# proves both blocks are visible to catch the case where it doesn't.
[[dependency]]
name = "alpha"
license = "MIT OR Apache-2.0"
kind = "direct"
"#;
    let recs = parse_dependency_manifest(sample);
    let licenses: Vec<(&str, &str)> = recs
        .iter()
        .map(|d| (d.name.as_str(), d.license.as_str()))
        .collect();
    assert_eq!(
        licenses,
        vec![
            ("alpha", "MIT"),
            ("beta", "MIT OR Apache-2.0"),
            ("alpha", "MIT OR Apache-2.0"),
        ]
    );

    // A second, independent parse of *different* text must reflect only
    // that text -- proving there is no hidden cross-call cache that could
    // let a stale licence value survive an amendment.
    let amended_only = r#"
[[dependency]]
name = "alpha"
license = "Apache-2.0"
kind = "direct"
"#;
    let recs2 = parse_dependency_manifest(amended_only);
    assert_eq!(recs2.len(), 1);
    assert_eq!(recs2[0].license, "Apache-2.0");
}

#[test]
#[should_panic(expected = "missing `license`")]
fn parse_dependency_manifest_fails_closed_on_missing_license() {
    let sample = "[[dependency]]\nname = \"alpha\"\nkind = \"direct\"\n";
    let _ = parse_dependency_manifest(sample);
}
