//! `xenon open`.

use super::shared::{emit_json_error_record, read_input_bytes};
use super::USAGE;
use std::process::ExitCode;
use xenon_core::open::open_summary;

struct OpenArgs {
    file: String,
    json: bool,
}

/// Hand-rolled flag parsing, same posture as `parse_render_args`'s own
/// doc comment (no `clap` without its own dependency intake first).
fn parse_open_args(args: &[String]) -> Result<OpenArgs, String> {
    let mut file: Option<String> = None;
    let mut json = false;

    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            // CLI-REQ-9: a literal "-" names stdin, not a flag -- caught
            // here, before the generic `starts_with('-')` flag-rejection
            // arm below would otherwise swallow it as an unrecognized
            // flag (a real bug this exact ordering fixes: a bare "-"
            // starts with '-' too). Guarded on `file.is_none()` so a
            // SECOND bare "-" (FILE already set) still falls through to
            // the same "extra argument" rejection every other repeated
            // positional gets.
            "-" if file.is_none() => file = Some("-".to_string()),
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
pub(super) fn run_open(args: &[String]) -> ExitCode {
    let parsed = match parse_open_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon open: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match read_input_bytes(&parsed.file) {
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
            // `E_RESOURCE`). Under `--json`, the same failure's API-REQ-27
            // record also goes to stdout (SPEC-11's own "Self-contained
            // machine-output contract" -- see this module's top-of-file
            // doc comment, `open`'s own paragraph, for the gap this
            // closes); the stderr line above is unchanged either way.
            emit_json_error_record(parsed.json, &e.record());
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
