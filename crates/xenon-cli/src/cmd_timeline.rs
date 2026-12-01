//! `xenon timeline`.

use super::shared::{emit_json_error_record, open_engine_for, xn_error_exit_code};
use super::USAGE;
use std::fs;
use std::process::ExitCode;
use xenon_core::error::XnCode;

/// The statement `xenon timeline` prints to stderr after every successful
/// compile, `--json` or not -- same unconditional/stderr-only posture
/// `SERIALIZE_LOSS_CAVEAT` already established for `serialize`'s own
/// honesty requirement, and for the same reason: a machine-readable
/// document that looks complete but is not needs the gap stated in words,
/// not left for a reader to discover by comparing against Appendix E
/// themselves. `xenon_core::timeline`'s own module doc comment is the
/// source of the field count and the field list below;
/// this constant restates it rather than letting `xenon-cli` grow its own,
/// possibly-drifting account of the same gap.
///
/// A `const` (not an inline `eprintln!`) for the same reason
/// `SERIALIZE_LOSS_CAVEAT` is: a test can assert the exact user-facing
/// text, and this file has exactly one place the wording can be weakened.
const TIMELINE_PARTIAL_IR_CAVEAT: &str = "\
xenon timeline: NOTE -- this IR document is PARTIAL, not the full Appendix E
  section 3 schema. xenon-anim's compiler does not model edges or per-node
  effect/class classification, so this document never carries \"edges\",
  or a node's \"effect\", \"class\", \"delay_ms\", \"dir\", \"iterate\", or
  \"autoreverse\" -- not because this slide lacks them, but because
  nothing in this build computes them yet.
  What IS real: the slide's \"transition\" (kind, dir, duration_ms,
  advance; plain or PowerPoint's mc:AlternateContent form; duration_ms is
  null unless the slide authors p14:dur), and node identity, kind, target
  object, duration, children, triggers, and reasons for every timing node
  this build understands, in AC-REQ-10's own id order -- plus media_deps[]
  and requires_media_runtime, populated from every p:audio/p:video media
  trigger this slide authors (a broken one still lists its own name, per
  AC-REQ-9). See
  xenon_core::timeline's own module doc comment for the exact
  field-by-field account this note summarizes.";

struct TimelineArgs {
    file: String,
    /// SPEC-11 surface units: 1-based, the same convention every other
    /// `--slide` flag in this file uses. Converted to the engine's 0-based
    /// index exactly once, in [`run_timeline`].
    slide_1based: u32,
    /// Still a no-op for a *successful* compile ([`run_timeline`]'s own doc
    /// comment states why), but no longer discarded: a FAILED compile now
    /// gates its `error-0.1` record on this flag, the identical
    /// `--json`-gated stdout behavior every other command in this file
    /// already has on its own failure path.
    json: bool,
}

/// Hand-rolled flag parsing, same posture as `parse_render_args`'s own
/// doc comment. `--json` no longer parses to nothing -- see
/// [`run_timeline`]'s own doc comment for the one place it now matters
/// (the failure path) and the one place it still does not (a successful
/// compile's single output shape).
///
/// `--slide 0` is rejected here as a usage error, the same posture
/// `parse_thumbnails_args` already takes and for the same reason
/// (SPEC-11's `--slide` is 1-based; the first slide is `--slide 1`).
fn parse_timeline_args(args: &[String]) -> Result<TimelineArgs, String> {
    let mut file: Option<String> = None;
    let mut slide: Option<u32> = None;
    let mut json = false;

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
            "--json" => json = true,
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
    let slide_1based = slide.unwrap_or(1);
    if slide_1based == 0 {
        return Err(
            "--slide is 1-based (SPEC-11); 0 names no slide -- the first slide is --slide 1"
                .to_string(),
        );
    }
    Ok(TimelineArgs {
        file,
        slide_1based,
        json,
    })
}

/// `xenon timeline FILE [--slide N] [--json]` (SPEC-11's own command
/// reference row: `xenon timeline <file>` / `--slide <n>` / "IR JSON") -- a
/// thin wrapper over [`xenon_core::engine::Engine::compile_timeline`]
/// (App L C.2 / API-REQ-18), which owns the whole `xenon-anim` compile;
/// this file adds no compilation capability of its own (CLI-INV-1).
///
/// **`--json` changes nothing about a SUCCESSFUL compile's output.** Unlike
/// `verify`/`inspect`/`serialize`, whose SPEC-11 rows literally say "...
/// JSON (`--json`) or human summary", this row's own "Output/exit" column
/// names exactly one shape -- "IR JSON" -- with no alternate human form
/// documented anywhere. So a successful run prints the same thing in either
/// mode: `Engine::compile_timeline`'s own JSON document, verbatim, on
/// stdout, nothing else (CLI-REQ-3/8). `--json` is still parsed and
/// accepted -- CLI-REQ-8 lists `timeline` among the "single-document
/// commands", so a script that always passes the flag must not be refused.
///
/// **`--json` DOES gate the failure path**, same as every other command in
/// this file: SPEC-11's own "Self-contained machine-output contract"
/// names this as a real, separate half of the same contract, not tied to
/// whether a command has an alternate human success shape to switch away
/// from -- a failed compile under `--json` now puts the engine's own
/// API-REQ-27 error record on stdout ([`emit_json_error_record`]) in
/// addition to the unchanged stderr line, the identical gap `open`/
/// `inspect`/`verify`/`serialize`/`edit` already closed.
///
/// **The honesty this command is required to carry**, per this run's own
/// brief: [`TIMELINE_PARTIAL_IR_CAVEAT`] goes to stderr on every successful
/// compile, `--json` or not -- the same unconditional/stderr-only posture
/// `SERIALIZE_LOSS_CAVEAT` already established for `serialize`'s own
/// honesty requirement, for the same reason (stderr costs stdout's
/// one-JSON-document rule nothing).
///
/// Exit codes: 0 compiled (compilation itself never fails -- App L C.2
/// says problems become `diagnostics[]` entries inside the document, see
/// `Engine::compile_timeline`'s own doc comment); 2 the engine said no
/// about the *document* (a package that will not open, `E_RANGE` for a
/// `--slide N` past the end of this deck); 3 usage (bad/extra flags,
/// `--slide 0`, missing FILE); 4 the input file could not be read.
pub(super) fn run_timeline(args: &[String]) -> ExitCode {
    let parsed = match parse_timeline_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon timeline: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match fs::read(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon timeline: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let mut engine = match open_engine_for(&bytes) {
        Ok(e) => e,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon timeline: {e}");
            return ExitCode::from(code);
        }
    };

    // The ONE index conversion in this command -- see
    // `parse_thumbnails_args`'s own comment for why this cannot underflow
    // (`--slide 0` was already rejected during parsing).
    let slide_0based = parsed.slide_1based - 1;

    let ir = match engine.compile_timeline(slide_0based) {
        Ok(doc) => doc,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon timeline: {e}");
            if e.code() == XnCode::Range.as_i32() {
                eprintln!(
                    "xenon timeline: (--slide {} is 1-based per SPEC-11; the engine's index \
                     space is 0-based per API-REQ-4/5, so it was passed as index {slide_0based})",
                    parsed.slide_1based
                );
            }
            return ExitCode::from(code);
        }
    };

    println!("{ir}");
    eprintln!("{TIMELINE_PARTIAL_IR_CAVEAT}");
    ExitCode::SUCCESS
}
