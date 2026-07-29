//! xenon-cli: thin scriptable wrapper over xenon-core (SPEC-11).
//! CLI-INV-1: no capability of its own. CLI-INV-2: --json output byte-deterministic.
//!
//! **First real command, landed this iteration** (see `docs/PROGRESS.md`
//! for status): `xenon render FILE [--slide N] [--scale S] -o OUT.png` --
//! a thin arg-parsing + exit-code wrapper over
//! [`xenon_core::render::render_slide_by_index`], itself composing
//! [`xenon_core::render::render_slide_png_with_theme`] (the CLI-current
//! "richest render entry point", see that function's own doc comment).
//! This is deliberately a **narrow subset** of SPEC-11's full `xenon
//! render` reference, not the whole command:
//!
//! - **Single-slide mode only.** `--all` batch mode (SPEC-11's
//!   `slide%03d.png` multi-file output + partial-failure/`--fail-fast`
//!   semantics) is not implemented -- `-o` here always names one output
//!   *file*, never a directory.
//! - **No `--json`/`--dpi`/`--thumb-edge`/`--config`/`XENON_LOG`/NDJSON
//!   streaming** -- none of CLI-REQ-3/4/7/8/9/10's machine-output surface
//!   exists yet (no published JSON schemas to emit per CLI-REQ-10; no
//!   config-file precedence chain).
//! - **No `verify`/`open`/`inspect`/`edit`/`serialize`/`timeline`/
//!   `schema` commands** -- only `render` and `version` (CLI-REQ-6) exist;
//!   the engine itself has no verify/model-view/IR/changeset surface for
//!   those commands to wrap yet (SPEC-07's real public API -- handles,
//!   transactions, the frozen error catalog -- is still a future ticket,
//!   same posture `xenon-core::render`'s own module doc has stated since
//!   the first rendering slice).
//!
//! **Exit codes.** SPEC-11 has two textually different exit-code
//! descriptions: CLI-REQ-2's "v1.5 retained" paragraph names only three
//! codes (0 success / 1 diagnostics-at-or-above-threshold / 2 fatal), and
//! a later "v1.9 EXPANSION" section's "Exit-code matrix (normative)"
//! names five (0 clean; 1 findings-at/above-threshold; 2 operation
//! failed; 3 usage error; 4 I/O error outside the engine) and explicitly
//! restates itself as *the* normative matrix. This module follows the
//! five-code v1.9 matrix -- see `docs/PROGRESS.md` flag (k) for the
//! CLI-REQ-2-vs-matrix reconciliation recorded this run, same registry-
//! discipline posture as flags (a)-(j). `render` (this iteration's only
//! engine-touching command) never emits exit 1: that code is reserved for
//! commands with a findings/threshold concept (`verify`, batch `render
//! --all`), neither of which exist here yet.
//!
//! Also note a second, separate matrix contradiction spotted while
//! implementing this: SPEC-11's own "Edge cases" section says a not-found
//! input file is "exit 2, E_INVALID_ARG", while the v1.9 matrix's own
//! category 4 explicitly names "file unreadable" as its example. This
//! module follows the v1.9 matrix (4) for I/O failures reaching neither
//! the arg parser nor the engine, on the reasoning that the matrix's own
//! worked pipeline example (`3|4 => "harness bug ... our invocation/IO,
//! not the deck's fault"`) frames a file the engine never even opened as
//! an invocation/IO problem, not an engine-level finding -- also recorded
//! under flag (k).
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::env;
use std::fs;
use std::process::ExitCode;

use xenon_core::render::{render_slide_by_index, CliRenderError};

const USAGE: &str = "\
usage:
    xenon render FILE [--slide N] [--scale S] -o OUT.png
    xenon version

    FILE          path to a .pptx package
    --slide N     1-based slide index (default: 1, the first slide)
    --scale S     render-scale k as a decimal string, e.g. \"1.5\" (default: \"1.0\")
    -o, --out P   output PNG path (required)

Only `render` (single-slide) and `version` exist so far -- see
crates/xenon-cli/src/main.rs's own doc comment for the SPEC-11 subset
this covers.";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("render") => run_render(&args[1..]),
        Some("version") => run_version(),
        Some("--help") | Some("-h") => {
            eprintln!("{USAGE}");
            ExitCode::SUCCESS
        }
        None => {
            eprintln!("xenon: no command given\n{USAGE}");
            ExitCode::from(3)
        }
        Some(other) => {
            eprintln!("xenon: unknown command {other:?}\n{USAGE}");
            ExitCode::from(3)
        }
    }
}

/// CLI-REQ-6: "prints engine + schema versions triple". Only the engine
/// half of that triple is meaningful yet -- there is no published JSON
/// schema surface for a "schema version" to name (CLI-REQ-10 is still
/// entirely unimplemented, see this module's own doc comment) -- so this
/// prints the crate version alone rather than fabricate a schema version
/// number nothing publishes.
fn run_version() -> ExitCode {
    println!(
        "xenon {} (engine only; no published JSON schema surface yet, see CLI-REQ-10)",
        env!("CARGO_PKG_VERSION")
    );
    ExitCode::SUCCESS
}

struct RenderArgs {
    file: String,
    slide: Option<u32>,
    scale: Option<String>,
    out: String,
}

/// Hand-rolled flag parsing (no `clap`: a new external dependency needs
/// its own ARCH-REQ-9/18 intake note before landing, and this command's
/// flag set is small enough not to need one yet).
fn parse_render_args(args: &[String]) -> Result<RenderArgs, String> {
    let mut file: Option<String> = None;
    let mut slide: Option<u32> = None;
    let mut scale: Option<String> = None;
    let mut out: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--slide" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--slide requires a value".to_string())?;
                let n: u32 = v
                    .parse()
                    .map_err(|_| format!("--slide value {v:?} is not a non-negative integer"))?;
                slide = Some(n);
            }
            "--scale" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--scale requires a value".to_string())?;
                scale = Some(v.clone());
            }
            "-o" | "--out" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "-o/--out requires a value".to_string())?;
                out = Some(v.clone());
            }
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            positional if file.is_none() => {
                file = Some(positional.to_string());
            }
            extra => {
                return Err(format!("unexpected extra argument {extra:?}"));
            }
        }
        i += 1;
    }

    let file = file.ok_or_else(|| "missing required FILE argument".to_string())?;
    let out = out.ok_or_else(|| "missing required -o/--out OUT.png".to_string())?;
    Ok(RenderArgs {
        file,
        slide,
        scale,
        out,
    })
}

fn run_render(args: &[String]) -> ExitCode {
    let parsed = match parse_render_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon render: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match fs::read(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon render: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let png_bytes = match render_slide_by_index(&bytes, parsed.slide, parsed.scale.as_deref()) {
        Ok(bytes) => bytes,
        Err(e) => {
            let code = match &e {
                // A malformed --scale value, caught before any engine
                // work happens, is a usage error, not an engine finding.
                CliRenderError::InvalidScale(_) => 3,
                // Everything else here is the engine looking at real
                // package/slide-selection content and saying no.
                CliRenderError::Package(_)
                | CliRenderError::NoSlideParts
                | CliRenderError::SlideIndexOutOfRange { .. }
                | CliRenderError::Render(_) => 2,
            };
            eprintln!("xenon render: {e}");
            return ExitCode::from(code);
        }
    };

    match fs::write(&parsed.out, &png_bytes) {
        Ok(()) => {
            println!(
                "rendered {} -> {} ({} bytes)",
                parsed.file,
                parsed.out,
                png_bytes.len()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("xenon render: cannot write {:?}: {e}", parsed.out);
            ExitCode::from(4)
        }
    }
}
