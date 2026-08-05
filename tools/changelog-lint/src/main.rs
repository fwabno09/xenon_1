//! `changelog-lint [FILE...]`: SPEC-18 "Changelog fragment format" gate.
//! Lints each given file with [`xenon_changelog_lint::lint_fragment`]. With
//! no arguments, scans `changelog/*.md` under the current directory (the
//! CI-run mode: no per-file argument list to maintain in the workflow
//! itself). Exits 0 only if every fragment checked is well-formed; exits 1
//! and prints every violation found otherwise. A missing `changelog/`
//! directory with no explicit file arguments is not an error -- a repo with
//! no pending fragments is a normal steady state, not a lint failure --
//! so that case exits 0 with a note on stderr instead.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use xenon_changelog_lint::lint_fragment;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let files: Vec<PathBuf> = if args.is_empty() {
        match discover_changelog_fragments(Path::new("changelog")) {
            Some(found) => found,
            None => {
                eprintln!("changelog-lint: no changelog/ directory found here; nothing to lint");
                return ExitCode::SUCCESS;
            }
        }
    } else {
        args.into_iter().map(PathBuf::from).collect()
    };

    if files.is_empty() {
        eprintln!("changelog-lint: changelog/ directory has no *.md fragments; nothing to lint");
        return ExitCode::SUCCESS;
    }

    let mut any_failed = false;
    for file in &files {
        let text = match fs::read_to_string(file) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("changelog-lint: {}: cannot read file: {e}", file.display());
                any_failed = true;
                continue;
            }
        };
        match lint_fragment(&text) {
            Ok(()) => {}
            Err(issues) => {
                any_failed = true;
                eprintln!("changelog-lint: {}: FAIL", file.display());
                for issue in issues {
                    eprintln!("  - {issue}");
                }
            }
        }
    }

    if any_failed {
        ExitCode::FAILURE
    } else {
        println!("changelog-lint: {} fragment(s) OK", files.len());
        ExitCode::SUCCESS
    }
}

/// `None` if `dir` doesn't exist at all; `Some(vec)` (possibly empty) of
/// every `*.md` file directly inside it, sorted for deterministic order
/// (ARCH-REQ-18: no ambient-order iteration reaching an output path -- a
/// bare `read_dir` iteration order is filesystem-dependent, not something
/// this tool's pass/fail result or printed order should ride on).
fn discover_changelog_fragments(dir: &Path) -> Option<Vec<PathBuf>> {
    if !dir.is_dir() {
        return None;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return Some(Vec::new()),
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "md"))
        .collect();
    found.sort();
    Some(found)
}
