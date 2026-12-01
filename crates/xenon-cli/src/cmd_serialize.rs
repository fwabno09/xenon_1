//! `xenon serialize`.

use super::shared::{
    emit_json_error_record, open_engine_for, read_input_bytes, xn_error_exit_code,
};
use super::USAGE;
use std::fs;
use std::process::ExitCode;

/// The statement `xenon serialize` prints to stderr after **every**
/// successful run, `--json` or not. See this module's own top-of-file doc
/// comment for why it is unconditional and why it lives on stderr.
///
/// It is a `const` rather than an inline `eprintln!` so a test can assert
/// the user-facing text is the same string the code intends to print,
/// and so this file has exactly one place where the caveat's wording can
/// be weakened.
const SERIALIZE_LOSS_CAVEAT: &str = "\
xenon serialize: WARNING -- the loss report is NOT a verified-clean result.
  No loss detector ran. The report is a fixed constant that labels itself
  \"detector\":\"not-run\",\"mode\":\"unedited-verbatim\", and its empty
  \"explained\"/\"unexplained\" arrays are a structural consequence of a
  zero-edit verbatim round trip (every container member copied through
  unchanged), not the output of a detector -- xenon_core::engine::Engine::
  serialize never calls one. Two conclusions are therefore NOT available:
    * SPEC-11's \"exit 1 if unexplained > 0\" gate cannot fire here, so
      exit 0 means \"the round trip completed\", never \"this deck is
      cleanly preservable\";
    * SPEC-11's own CI example, `xenon serialize FILE --check --json |
      jq -e '.unexplained | length == 0'`, passes without anything having
      been checked.
  The machine-readable form of this warning is the report's own field:
  test `.detector == \"run\"` before trusting the arrays.";

struct SerializeArgs {
    file: String,
    /// `Some` iff bytes are to be written. There is deliberately no
    /// separate `check: bool` field: [`parse_serialize_args`] enforces
    /// that `--check` and `-o` are mutually exclusive AND that exactly one
    /// of them is present, so `out.is_none()` **is** `--check` mode, as a
    /// parser postcondition rather than as two fields that could drift out
    /// of agreement.
    out: Option<String>,
    json: bool,
}

/// Hand-rolled flag parsing, same posture as `parse_render_args`'s own
/// doc comment.
///
/// `--check` and `-o` are mutually exclusive because SPEC-11's own row
/// defines `--check` as "round-trip + loss report, **write nothing**".
/// (The v1.9 expansion's one-line `serialize --check` subsection says "no
/// output file unless `-o`", i.e. that the two compose; this file follows
/// the normative row's stricter reading and rejects the combination rather
/// than silently picking one of two documented behaviors. Noted here
/// because it is another instance of the normative-table-vs-v1.9-text
/// disagreement `docs/Gaps.md` §3 already catalogues for this same spec.)
fn parse_serialize_args(args: &[String]) -> Result<SerializeArgs, String> {
    let mut file: Option<String> = None;
    let mut out: Option<String> = None;
    let mut check = false;
    let mut json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--check" => check = true,
            "--json" => json = true,
            "-o" | "--out" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "-o/--out requires a value".to_string())?;
                out = Some(v.clone());
            }
            // CLI-REQ-9: same "-" carve-out as `parse_open_args`'s own --
            // see that function's comment for why the ordering matters.
            "-" if file.is_none() => {
                file = Some("-".to_string());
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
    if check && out.is_some() {
        return Err("--check writes nothing; it cannot be combined with -o/--out".to_string());
    }
    if !check && out.is_none() {
        return Err(
            "missing required -o/--out OUT.pptx (or pass --check to write nothing)".to_string(),
        );
    }
    Ok(SerializeArgs { file, out, json })
}

/// `xenon serialize FILE [-o OUT.pptx] [--check] [--json]` (SPEC-11's own
/// command-reference row) over [`Engine::serialize`](xenon_core::engine::Engine::serialize). Emits **both** halves
/// of that method's `(bytes, loss_summary_json)` return: the bytes to `-o`
/// (skipped under `--check`), the summary to stdout.
///
/// Read this module's top-of-file doc comment before changing anything
/// that prints: the loss summary is a fixed `"detector":"not-run"`
/// constant, and this command's contract with the user is that it never
/// presents it as a detection result. [`SERIALIZE_LOSS_CAVEAT`] on stderr
/// is load-bearing, not decoration.
///
/// Exit codes: 0 the round trip completed (**not** "the deck is clean" --
/// see the caveat); 2 the engine said no (package will not open; an
/// `E_SERIALIZE`/`E_RESOURCE`/`E_NOT_OPC` from the writer -- under
/// `--json`, the failing `XnError`'s own API-REQ-27 record goes to stdout,
/// [`emit_json_error_record`], the identical gap `open`/`inspect`/`verify`
/// already closed); 3 usage; 4 the input could not be read or `-o` could
/// not be written. Exit 1 is unreachable from this command today,
/// deliberately -- the spec's own exit-1 trigger is `unexplained > 0`, and
/// no detector produces findings to count.
pub(super) fn run_serialize(args: &[String]) -> ExitCode {
    let parsed = match parse_serialize_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon serialize: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon serialize: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let mut engine = match open_engine_for(&bytes) {
        Ok(e) => e,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon serialize: {e}");
            return ExitCode::from(code);
        }
    };

    let (out_bytes, loss_json) = match engine.serialize() {
        Ok(pair) => pair,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon serialize: {e}");
            return ExitCode::from(code);
        }
    };

    // This crate's own comparison of two byte strings it is already
    // holding -- a real computed fact, unlike the loss summary. It is
    // reported and deliberately NOT gated on; see this module's doc
    // comment for why a differing byte stream is not by itself loss.
    let byte_identical = out_bytes == bytes;

    if let Some(out_path) = &parsed.out {
        if let Err(e) = fs::write(out_path, &out_bytes) {
            eprintln!("xenon serialize: cannot write {out_path:?}: {e}");
            return ExitCode::from(4);
        }
    }

    let round_trip = if byte_identical {
        format!(
            "round trip reproduced the input byte-for-byte ({} bytes); this is a byte comparison \
             performed by the CLI, not a loss-detector result",
            out_bytes.len()
        )
    } else {
        format!(
            "round trip produced {} bytes from a {} byte input (not byte-identical); this is a \
             byte comparison performed by the CLI, not a loss-detector result",
            out_bytes.len(),
            bytes.len()
        )
    };

    if parsed.json {
        // CLI-REQ-3/8: stdout carries exactly one JSON document and
        // nothing else -- the engine's loss summary VERBATIM, including
        // its own `"detector":"not-run"` field, which is the machine-
        // readable half of the caveat and must never be stripped here.
        println!("{loss_json}");
        eprintln!("xenon serialize: {round_trip}");
        if let Some(out_path) = &parsed.out {
            eprintln!(
                "xenon serialize: wrote {} ({} bytes)",
                out_path,
                out_bytes.len()
            );
        }
    } else {
        match &parsed.out {
            Some(out_path) => println!(
                "serialized {} -> {} ({} bytes)",
                parsed.file,
                out_path,
                out_bytes.len()
            ),
            None => println!(
                "checked {} ({} bytes round-tripped, nothing written: --check)",
                parsed.file,
                out_bytes.len()
            ),
        }
        println!("{round_trip}");
        println!("loss report: {loss_json}");
    }

    // Unconditional, both modes, always stderr. A successful serialize
    // that printed no caveat would be the exact dishonesty this command
    // exists to avoid.
    eprintln!("{SERIALIZE_LOSS_CAVEAT}");
    ExitCode::SUCCESS
}
