//! `xenon-corpus-check` -- CLI front end for CO-REQ-8 manifest validation.
//!
//! Usage: `xenon-corpus-check <path-to-corpus-root>`
//! (e.g. `xenon-corpus-check ../../corpus` run from this crate's own
//! directory, or any absolute path to a `corpus/`-shaped directory tree:
//! a directory of bucket subdirectories, each holding
//! `<name>.manifest.json` + `<name>.<ext>` fixture pairs).
//!
//! Exit code 0 and a summary line on success; exit code 1 and every
//! problem found (not just the first) on failure -- this is the
//! CI-enforcement CO-REQ-8 calls for ("a fixture without a valid manifest
//! is not in the corpus (CI-enforced)").
#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use xenon_corpus::corpus::validate_corpus_root;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let corpus_root = match args.next() {
        Some(a) => PathBuf::from(a),
        None => {
            eprintln!("usage: xenon-corpus-check <path-to-corpus-root>");
            return ExitCode::FAILURE;
        }
    };

    let (ok, errors) = validate_corpus_root(&corpus_root);

    if !errors.is_empty() {
        eprintln!("xenon-corpus-check: {} problem(s) found:", errors.len());
        for e in &errors {
            eprintln!("  - {e}");
        }
        return ExitCode::FAILURE;
    }

    println!(
        "xenon-corpus-check: {} fixture(s) validated cleanly under {}",
        ok.len(),
        corpus_root.display()
    );
    ExitCode::SUCCESS
}
