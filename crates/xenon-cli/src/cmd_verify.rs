//! `xenon verify`.

use super::shared::{emit_json_error_record, read_input_bytes};
use super::USAGE;
use std::process::ExitCode;
use xenon_core::verify::verify_document;

/// SPEC-11's `--fail-on` threshold: the lowest diagnostic severity that
/// turns an otherwise-successful `verify` run into exit 1. See this
/// module's own top-of-file doc comment for why all four spellings are
/// accepted (SPEC-11 documents two different, non-identical value lists
/// for this one flag) and why `never` exists at all.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FailOn {
    Error,
    Warning,
    Info,
    Never,
}

fn parse_fail_on(value: &str) -> Result<FailOn, String> {
    match value {
        "error" => Ok(FailOn::Error),
        "warning" => Ok(FailOn::Warning),
        "info" => Ok(FailOn::Info),
        "never" => Ok(FailOn::Never),
        other => Err(format!(
            "--fail-on value {other:?} is not \"error\", \"warning\", \"info\", or \"never\""
        )),
    }
}

/// How many of the report's own diagnostics sit **at or above** the
/// `--fail-on` bar -- SPEC-11's exact phrase, and the reason this is a
/// cumulative sum rather than an equality test: the severity scale is
/// ordered (`xenon_verify::diagnostic::Severity`: `Error < Warning <
/// Info`), so `--fail-on warning` gates on errors as well as warnings,
/// and `--fail-on info` gates on any diagnostic at all. Reading
/// "at or above" as "of exactly this severity" is the natural misreading
/// and would let a deck full of errors pass `--fail-on warning`.
///
/// The counts are the report's own `summary` fields, not something this
/// CLI recomputes by walking `diagnostics[]` (CLI-INV-1) -- which also
/// means the gate uses the same post-truncation counts a consumer reading
/// the JSON sees (`xenon_verify::report::Summary`'s own doc comment:
/// "post-truncation counts", so `errors + warnings + infos ==
/// diagnostics.len()`).
fn findings_at_or_above(errors: u32, warnings: u32, infos: u32, fail_on: FailOn) -> u32 {
    match fail_on {
        FailOn::Never => 0,
        FailOn::Error => errors,
        FailOn::Warning => errors.saturating_add(warnings),
        FailOn::Info => errors.saturating_add(warnings).saturating_add(infos),
    }
}

struct VerifyArgs {
    file: String,
    json: bool,
    fail_on: FailOn,
}

/// Hand-rolled flag parsing, same posture as `parse_open_args`'s own
/// doc comment. Note what is deliberately *not* here: SPEC-11 also names
/// `--no-raster`, `--reference`, `--checks`, `--tolerances`,
/// `--limits-profile`, `--suppressions` and `--bundle` for this command,
/// and every one of them falls through to the `unrecognized flag` arm
/// (exit 3) rather than being accepted and ignored. See this module's own
/// top-of-file doc comment for why an accepted-but-inert flag is the
/// worse of the two honest options here.
fn parse_verify_args(args: &[String]) -> Result<VerifyArgs, String> {
    let mut file: Option<String> = None;
    let mut json = false;
    let mut fail_on: Option<FailOn> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--fail-on" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--fail-on requires a value".to_string())?;
                fail_on = Some(parse_fail_on(v)?);
            }
            // CLI-REQ-9: same "-" carve-out as `parse_open_args`'s own --
            // see that function's comment for why the ordering matters.
            "-" if file.is_none() => file = Some("-".to_string()),
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            positional if file.is_none() => file = Some(positional.to_string()),
            extra => return Err(format!("unexpected extra argument {extra:?}")),
        }
        i += 1;
    }

    let file = file.ok_or_else(|| "missing required FILE argument".to_string())?;
    // SPEC-11 states the default three independent times and agrees with
    // itself every time: the "Global flags" line ("default error"), the
    // CI usage example (`--fail-on error` spelled out), and the TOML
    // configuration reference (`fail_on = "error"`).
    Ok(VerifyArgs {
        file,
        json,
        fail_on: fail_on.unwrap_or(FailOn::Error),
    })
}

/// `xenon verify FILE [--json] [--fail-on LEVEL]` (SPEC-11's own command
/// reference row: "report JSON (`--json`) or human summary; exit per
/// `--fail-on`"). Thin wrapper over
/// [`xenon_core::verify::verify_document`] -- no detection, counting, or
/// report-shaping happens here (CLI-INV-1); see this module's own
/// top-of-file doc comment for why this entry point and not
/// [`xenon_core::engine::Engine::verify`], and for the five documented
/// ways this is narrower than SPEC-11's full `verify` citation.
///
/// **Exit codes, quoted from spec11.tex's generated `xenon-verify(1)`
/// EXIT STATUS block** (the one place the whole matrix is spelled for
/// this specific command): "0 operation succeeded; no findings at or
/// above `--fail-on` / 1 operation succeeded; findings at or above
/// `--fail-on` / 2 operation failed; an error record was emitted / 3
/// usage error 4 I/O error outside the engine". The v1.9 per-command
/// section agrees ("Exit: 0 clean (per `--fail-on`), 1 findings at/above
/// the bar, 2 operation error"), as does the "Exit-code matrix
/// (normative)" and the pipeline worked example's own case arms ("1
/// gates, 2 triages the *deck*, 3/4 triage the *pipeline*").
///
/// The distinction that matrix turns on, restated because inverting it is
/// the likely bug: **findings are not failures**. A deck whose report
/// carries three off-slide errors verified *successfully* -- the engine
/// did exactly what it was asked -- so it exits 1 (or 0 under `--fail-on
/// never`), and the full report still goes to stdout. Exit 2 is only for
/// a run that could not be performed at all, which for this command means
/// `Package::open` rejecting the input (`E_NOT_OPC`, `E_ENCRYPTED`,
/// `E_MALFORMED_REQUIRED`, `E_RESOURCE`) before any detector ran; there
/// is deliberately no path from a *finding* to exit 2, and none from a
/// malformed deck to exit 1. Exit 4 covers the file this process could
/// not even read, which the engine never saw -- the same
/// v1.9-matrix-over-"Edge cases" reading `run_open`'s own doc comment
/// already applies, and for the same reason.
pub(super) fn run_verify(args: &[String]) -> ExitCode {
    let parsed = match parse_verify_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon verify: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon verify: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let report = match verify_document(&bytes) {
        Ok(r) => r,
        Err(e) => {
            // CLI-REQ-2: exit-2 failures name an E_* code on stderr.
            // `XnError`'s own `Display` is `{name} ({stage}): {message}`,
            // so this line leads with the catalog symbol without this
            // crate naming the type (which is why the grep-claim in
            // `xenon_core::error`'s own test doc comment -- "xenon-cli
            // never names XnError" -- stays true after this command
            // landed). Under `--json`, the same `XnError`'s own
            // pre-built API-REQ-27 record also goes to stdout -- the
            // identical gap `open`/`inspect` just closed, closed here too.
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon verify: {e}");
            return ExitCode::from(2);
        }
    };

    let gating = findings_at_or_above(
        report.summary.errors,
        report.summary.warnings,
        report.summary.infos,
        parsed.fail_on,
    );

    if parsed.json {
        // CLI-REQ-3/8: stdout is exactly this one document and nothing
        // else, and CLI-REQ-10's "no CLI-private JSON shapes" is honored
        // by emitting the engine's own canonical report bytes verbatim
        // rather than reformatting them. CLI-INV-2 follows from
        // `to_json_string` being canonical: same input, same flags, same
        // bytes.
        println!("{}", report.to_json_string());
    } else {
        println!(
            "verified {}: {} slide(s), {} error(s), {} warning(s), {} info(s)",
            parsed.file,
            report.document.slide_count,
            report.summary.errors,
            report.summary.warnings,
            report.summary.infos,
        );
        for d in &report.diagnostics {
            // Appendix E's own convention: slide 0 means the finding is
            // document-level (a broken relationship on presentation.xml,
            // say), not "slide zero".
            if d.slide == 0 {
                println!(
                    "  document: {} {}: {}",
                    d.severity.as_str(),
                    d.class.as_str(),
                    d.message
                );
            } else {
                println!(
                    "  slide {}: {} {}: {}",
                    d.slide,
                    d.severity.as_str(),
                    d.class.as_str(),
                    d.message
                );
            }
        }
        // DX-INV-5: a detector whose input turned out unusable is listed,
        // never silently absent -- so the human surface has to show these
        // too, or it would read as a clean run.
        for skipped in &report.skipped_detectors {
            println!("  skipped detector: {skipped}");
        }
        if report.summary.truncated {
            println!(
                "  (A16 ceilings truncated this report: {} diagnostic(s) dropped)",
                report.summary.dropped_total()
            );
        }
    }

    if gating > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
