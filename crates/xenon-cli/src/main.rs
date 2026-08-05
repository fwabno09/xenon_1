//! xenon-cli: thin scriptable wrapper over xenon-core (SPEC-11).
//! CLI-INV-1: no capability of its own. CLI-INV-2: --json output byte-deterministic.
//!
//! **First real command** (landed the forty-third run, see
//! `docs/PROGRESS.md` for status): `xenon render FILE [--slide N | --all]
//! [--scale S] -o OUT.png|OUTDIR` -- a thin arg-parsing + exit-code
//! wrapper over [`xenon_core::render::render_slide_by_index`]/
//! [`xenon_core::render::render_all_slides`], themselves composing
//! [`xenon_core::render::render_slide_png_with_theme`] (the CLI-current
//! "richest render entry point", see that function's own doc comment).
//! **`--all` batch mode landed the forty-fifth run**: SPEC-11's own
//! citation (`xenon render FILE [--slide N | --all] [--scale S |
//! --thumb-edge PX] -o PATH_OR_DIR`) names the exact batch semantics this
//! implements -- `-o` names an output *directory* in this mode, every
//! slide-typed part renders to `slideNNN.png` inside it (zero-padded to 3
//! digits, `slide%03d.png`), a per-slide failure is reported on stderr
//! and does not stop the remaining slides unless `--fail-fast` is given,
//! and the process exits 1 if *any* slide failed (0 only if every slide
//! rendered). This is still a **narrow subset** of SPEC-11's full `xenon
//! render` reference, not the whole command:
//!
//! - **No `--thumb-edge`** (the scale/thumb-edge choice SPEC-11 names as
//!   mutually exclusive with `--scale` -- only `--scale` exists).
//! - **No `--json`/`--dpi`/`--config`/`XENON_LOG`/NDJSON streaming** --
//!   none of CLI-REQ-3/4/7/8/9/10's machine-output surface exists yet (no
//!   published JSON schemas to emit per CLI-REQ-10; no config-file
//!   precedence chain; `--all`'s own NDJSON streaming mode, SPEC-11's
//!   "Streaming commands" paragraph, is `--json`-gated and so is out of
//!   scope along with the rest of that surface -- this module's `--all`
//!   is human-output-only).
//! - **No `verify`/`inspect`/`edit`/`serialize`/`timeline`/`schema`
//!   commands** -- only `render`, `open`, and `version` (CLI-REQ-6) exist;
//!   the engine itself has no verify/model-view/IR/changeset surface for
//!   those commands to wrap yet (SPEC-07's real public API -- handles,
//!   transactions, the frozen error catalog -- is still a future ticket,
//!   same posture `xenon-core::render`'s own module doc has stated since
//!   the first rendering slice).
//!
//! **`xenon open FILE [--json]` landed this run** (SPEC-11's own command
//! reference: `xenon open <file>` -- "validates; summary line or JSON
//! {slides, parts, variant}; exit 0/2"): opens the package via
//! [`xenon_core::open::open_summary`] (the composition itself lives in
//! `xenon-core` for the same ARCH-REQ-1 reason `render`'s own module doc
//! comment already states -- this crate cannot reach `xenon-model`
//! directly) and reports the three-fact summary, human-readable by default
//! or as a single JSON object with `--json`. Narrower than SPEC-11's own
//! "Self-contained machine-output contract" section in one documented way:
//! that section says a failed operation's error record belongs on
//! **stdout** as its own JSON document under `--json` (`"the error-0.1
//! record on exit 2"`), but this codebase has no published `error-0.1`
//! schema anywhere yet (CLI-REQ-10 forbids inventing CLI-private JSON
//! shapes, and the engine itself has no error-record surface to wrap, the
//! same honest gap this module's doc comment already records for
//! `render`'s own missing `--json`) -- so `open`'s own error path prints a
//! human-readable message to stderr in both modes, `--json` or not, rather
//! than fabricate a schema. No stdin (`-` for `FILE`) support yet either
//! (CLI-REQ-9), the same omission `render` already has.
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
//! discipline posture as flags (a)-(j). Single-slide `render` never emits
//! exit 1 (no findings/threshold concept applies to rendering one named
//! slide); `render --all` is the first command to actually use it, per
//! SPEC-11's own "exit 1 if any failed" batch-mode citation above.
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
//!
//! **SPEC-19 OBS-REQ-3/4 structured logging (new)**: `main` installs a
//! `xenon_core::obs` JSON-line subscriber for the process (stderr) iff
//! `XENON_LOG` names a recognized level (CLI-REQ-9's one env var; see
//! `xenon_core::obs::parse_xenon_log_level` for the exact set) -- absent or
//! unrecognized, nothing is installed and every `log_event!` call below is
//! a few cheap no-op atomic loads (OBS-REQ-1's default-off posture). `xenon
//! render` emits exactly one `op:"render", stage:"api.dispatch"` line per
//! invocation (`dur_us`/`code` fields; see `xenon_core::obs`'s own module
//! doc comment for why `api.dispatch` is this slice's chosen stage tag).
//! `run_render_single`/`run_render_all` return a plain `u8` exit code
//! (rather than the opaque `std::process::ExitCode`, which stable Rust
//! provides no accessor to read back) so the wrapping `run_render` can log
//! the real outcome code before converting to `ExitCode` at the very end.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::env;
use std::fs;
use std::process::ExitCode;
use std::time::Instant;

use xenon_core::obs::{self, Level, TraceId};
use xenon_core::open::open_summary;
use xenon_core::render::{render_all_slides, render_slide_by_index, CliRenderError};

const USAGE: &str = "\
usage:
    xenon render FILE [--slide N] [--scale S] -o OUT.png
    xenon render FILE --all [--fail-fast] [--scale S] -o OUTDIR
    xenon open FILE [--json]
    xenon version

    FILE           path to a .pptx package
    --slide N      1-based slide index (default: 1, the first slide)
    --all          render every slide to OUTDIR/slideNNN.png (mutually
                   exclusive with --slide)
    --fail-fast    with --all, stop at the first slide that fails to
                   render instead of continuing past it (ignored without
                   --all)
    --scale S      render-scale k as a decimal string, e.g. \"1.5\" (default: \"1.0\")
    -o, --out P    output PNG path (single-slide mode) or output
                   directory (--all mode, created if missing); required
    --json         (open only) print the {slides,parts,variant} summary as
                   one JSON object on stdout instead of a human line

Only `render` (single-slide or --all batch), `open`, and `version` exist so
far -- see crates/xenon-cli/src/main.rs's own doc comment for the SPEC-11
subset this covers.";

fn main() -> ExitCode {
    let _obs_guard = obs::install_from_env(env!("CARGO_PKG_VERSION"));
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("render") => run_render(&args[1..]),
        Some("open") => run_open(&args[1..]),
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

struct OpenArgs {
    file: String,
    json: bool,
}

/// Hand-rolled flag parsing, same posture as [`parse_render_args`]'s own
/// doc comment (no `clap` without its own dependency intake first).
fn parse_open_args(args: &[String]) -> Result<OpenArgs, String> {
    let mut file: Option<String> = None;
    let mut json = false;

    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            positional if file.is_none() => file = Some(positional.to_string()),
            extra => return Err(format!("unexpected extra argument {extra:?}")),
        }
    }

    let file = file.ok_or_else(|| "missing required FILE argument".to_string())?;
    Ok(OpenArgs { file, json })
}

/// `xenon open FILE [--json]` (SPEC-11's own command reference row) --
/// see this module's own top-of-file doc comment for the exact scope this
/// covers and does not. Exit codes: 0 (opens cleanly), 2
/// (`Package::open` failed -- an `E_*`-named engine finding), 3 (usage:
/// missing/extra args, unrecognized flag), 4 (the input file itself could
/// not be read -- an invocation/IO problem the engine never got to look
/// at, same v1.9-exit-code-matrix precedent `run_render`'s own
/// `cli_render_error_exit_code` doc comment already applies for a
/// not-found `FILE`).
fn run_open(args: &[String]) -> ExitCode {
    let parsed = match parse_open_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon open: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match fs::read(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon open: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let summary = match open_summary(&bytes) {
        Ok(s) => s,
        Err(e) => {
            // CLI-REQ-2: exit-2 failures name an E_* code on stderr --
            // `CliOpenError`'s own `Display` already does this (it wraps
            // `PackageError`, whose `Display` emits `E_MALFORMED_REQUIRED`
            // or the container layer's own `E_NOT_OPC`/`E_ENCRYPTED`/
            // `E_RESOURCE`).
            eprintln!("xenon open: {e}");
            return ExitCode::from(2);
        }
    };

    if parsed.json {
        // Hand-rolled, not a `serde_json` value: every field here is
        // either a plain integer or one of `PackageVariant`'s three fixed
        // strings, so there is no untrusted text needing escaping, and a
        // new JSON dependency needs its own ARCH-REQ-9/18 intake first
        // (same posture this crate's own `Cargo.toml` doc comment already
        // states for `clap`). CLI-INV-2: identical input bytes always
        // produce this exact same string.
        println!(
            "{{\"slides\":{},\"parts\":{},\"variant\":\"{}\"}}",
            summary.slides, summary.parts, summary.variant
        );
    } else {
        println!(
            "opened {}: {} slide(s), {} part(s), variant {}",
            parsed.file, summary.slides, summary.parts, summary.variant
        );
    }
    ExitCode::SUCCESS
}

struct RenderArgs {
    file: String,
    slide: Option<u32>,
    all: bool,
    fail_fast: bool,
    scale: Option<String>,
    out: String,
}

/// Hand-rolled flag parsing (no `clap`: a new external dependency needs
/// its own ARCH-REQ-9/18 intake note before landing, and this command's
/// flag set is small enough not to need one yet).
fn parse_render_args(args: &[String]) -> Result<RenderArgs, String> {
    let mut file: Option<String> = None;
    let mut slide: Option<u32> = None;
    let mut all = false;
    let mut fail_fast = false;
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
            "--all" => {
                all = true;
            }
            "--fail-fast" => {
                fail_fast = true;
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
    if all && slide.is_some() {
        return Err("--all and --slide are mutually exclusive".to_string());
    }
    if fail_fast && !all {
        return Err("--fail-fast only applies to --all".to_string());
    }
    Ok(RenderArgs {
        file,
        slide,
        all,
        fail_fast,
        scale,
        out,
    })
}

/// SPEC-19 OBS-REQ-3/4 wrapper: times the whole `render` invocation, runs
/// it via [`run_render_dispatch`], emits exactly one structured log line
/// (op `"render"`, stage `"api.dispatch"` -- see this module's own top doc
/// comment) with the elapsed microseconds and the real numeric exit code,
/// then converts to the opaque [`ExitCode`] `main`'s dispatcher expects.
fn run_render(args: &[String]) -> ExitCode {
    let trace = TraceId::new_random();
    let started = Instant::now();
    let code = run_render_dispatch(args);
    let dur_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    xenon_core::log_event!(
        Level::INFO,
        &trace,
        "render",
        "api.dispatch",
        dur_us = dur_us,
        code = u64::from(code),
    );
    ExitCode::from(code)
}

fn run_render_dispatch(args: &[String]) -> u8 {
    let parsed = match parse_render_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon render: {e}\n{USAGE}");
            return 3;
        }
    };

    let bytes = match fs::read(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon render: cannot read {:?}: {e}", parsed.file);
            return 4;
        }
    };

    if parsed.all {
        run_render_all(&parsed, &bytes)
    } else {
        run_render_single(&parsed, &bytes)
    }
}

/// A [`CliRenderError`] that happens before any per-slide work starts
/// (invalid `--scale`, package-open failure, zero slide-typed parts) --
/// shared between single-slide and `--all` mode, since both call this
/// same classification (see each `CliRenderError` variant's own doc
/// comment on [`xenon_core::render::CliRenderError`] for why each maps
/// where it does).
fn cli_render_error_exit_code(e: &CliRenderError) -> u8 {
    match e {
        // A malformed --scale value, caught before any engine work
        // happens, is a usage error, not an engine finding.
        CliRenderError::InvalidScale(_) => 3,
        // Everything else here is the engine looking at real
        // package/slide-selection content and saying no.
        CliRenderError::Package(_)
        | CliRenderError::NoSlideParts
        | CliRenderError::SlideIndexOutOfRange { .. }
        | CliRenderError::Render(_) => 2,
    }
}

fn run_render_single(parsed: &RenderArgs, bytes: &[u8]) -> u8 {
    let png_bytes = match render_slide_by_index(bytes, parsed.slide, parsed.scale.as_deref()) {
        Ok(bytes) => bytes,
        Err(e) => {
            let code = cli_render_error_exit_code(&e);
            eprintln!("xenon render: {e}");
            return code;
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
            0
        }
        Err(e) => {
            eprintln!("xenon render: cannot write {:?}: {e}", parsed.out);
            4
        }
    }
}

/// SPEC-11's `xenon render --all` batch mode: every slide-typed part
/// renders to `OUTDIR/slideNNN.png` (zero-padded to 3 digits, the
/// `slide%03d.png` citation); a per-slide failure prints to stderr and
/// (absent `--fail-fast`) does not stop the remaining slides; the process
/// exits 1 if *any* slide failed, 0 only if every slide rendered. `-o`
/// names the output *directory* here, not a file -- created via
/// `create_dir_all` if it does not already exist.
fn run_render_all(parsed: &RenderArgs, bytes: &[u8]) -> u8 {
    if let Err(e) = fs::create_dir_all(&parsed.out) {
        eprintln!(
            "xenon render --all: cannot create output directory {:?}: {e}",
            parsed.out
        );
        return 4;
    }

    let outcomes = match render_all_slides(bytes, parsed.scale.as_deref(), parsed.fail_fast) {
        Ok(outcomes) => outcomes,
        Err(e) => {
            let code = cli_render_error_exit_code(&e);
            eprintln!("xenon render --all: {e}");
            return code;
        }
    };

    let mut rendered = 0usize;
    let mut failed = 0usize;
    for outcome in &outcomes {
        let png_bytes = match &outcome.result {
            Ok(b) => b,
            Err(e) => {
                failed += 1;
                eprintln!("xenon render --all: slide {}: {e}", outcome.index_1based);
                continue;
            }
        };
        let out_path = format!("{}/slide{:03}.png", parsed.out, outcome.index_1based);
        match fs::write(&out_path, png_bytes) {
            Ok(()) => {
                rendered += 1;
                println!(
                    "rendered slide {} -> {out_path} ({} bytes)",
                    outcome.index_1based,
                    png_bytes.len()
                );
            }
            Err(e) => {
                failed += 1;
                eprintln!("xenon render --all: cannot write {out_path:?}: {e}");
            }
        }
    }

    if parsed.fail_fast && failed > 0 {
        // render_all_slides's own fail_fast contract (see its doc
        // comment) means `outcomes` simply stops after the first
        // failure -- slides after it were never attempted, so there is
        // no per-slide record to report for them, only this summary.
        let last_attempted = outcomes.last().map_or(0, |o| o.index_1based);
        eprintln!(
            "xenon render --all: stopped after slide {last_attempted} (--fail-fast); \
             {rendered} rendered, {failed} failed, remaining slides not attempted"
        );
    } else {
        println!("xenon render --all: {rendered} rendered, {failed} failed");
    }

    if failed > 0 {
        1
    } else {
        0
    }
}
