//! `xenon edit`.

use super::shared::{
    emit_json_error_record, open_engine_for, read_input_bytes, xn_error_exit_code,
};
use super::USAGE;
use std::fs;
use std::process::ExitCode;

struct EditArgs {
    file: String,
    /// `--txn TXN.json`: a file **path** (SPEC-11's own citation names a
    /// file, not an inline value), read whole and passed to
    /// `Engine::apply_transaction` byte-for-byte -- this crate parses none
    /// of it (CLI-INV-1; `xenon_core::transaction`'s grammar, not
    /// nameable from here since that module is `pub(crate)`, is the only
    /// parser).
    txn_path: String,
    /// `Some` iff the post-apply bytes are to be written. There is
    /// deliberately no separate `dry_run: bool` field: [`parse_edit_args`]
    /// enforces that `--dry-run` and `-o` are mutually exclusive AND that
    /// exactly one of them is present, so `out.is_none()` **is**
    /// `--dry-run` mode, as a parser postcondition rather than as two
    /// fields that could drift out of agreement (same pattern
    /// `SerializeArgs`'s own `out` field already uses for `--check`).
    out: Option<String>,
    json: bool,
}

/// Hand-rolled flag parsing, same posture as `parse_render_args`'s own
/// doc comment. `--changeset-out CS.json` is a SPEC-11-named flag that
/// falls through to the `unrecognized flag` arm (exit 3) rather than being
/// accepted and silently ignored -- see this module's own top-of-file doc
/// comment for the two independent reasons it is not implemented.
fn parse_edit_args(args: &[String]) -> Result<EditArgs, String> {
    let mut file: Option<String> = None;
    let mut txn_path: Option<String> = None;
    let mut out: Option<String> = None;
    let mut dry_run = false;
    let mut json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--txn" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--txn requires a value".to_string())?;
                txn_path = Some(v.clone());
            }
            "-o" | "--out" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "-o/--out requires a value".to_string())?;
                out = Some(v.clone());
            }
            "--dry-run" => dry_run = true,
            "--json" => json = true,
            "--changeset-out" => {
                return Err(
                    "--changeset-out is not implemented: SPEC-11's own App. L C.6.6 ChangeSet \
                     result-projection schema (txn_id/seq) is not published anywhere in this \
                     workspace, and even the untyped ChangeSet this session already tracks is \
                     not nameable from xenon-cli under ARCH-REQ-1 -- see \
                     crates/xenon-cli/src/main.rs's own doc comment"
                        .to_string(),
                );
            }
            // CLI-REQ-9: same "-" carve-out as `parse_open_args`'s own --
            // see that function's comment for why the ordering matters.
            // `FILE` only: `--txn`'s own value is consumed unconditionally
            // by that flag's own arm above regardless of leading '-', so
            // this arm can only ever bind the positional `FILE`.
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
    let txn_path = txn_path.ok_or_else(|| "missing required --txn TXN.json".to_string())?;
    if dry_run && out.is_some() {
        return Err("--dry-run writes nothing; it cannot be combined with -o/--out".to_string());
    }
    if !dry_run && out.is_none() {
        return Err(
            "missing required -o/--out OUT.pptx (or pass --dry-run to write nothing)".to_string(),
        );
    }
    Ok(EditArgs {
        file,
        txn_path,
        out,
        json,
    })
}

/// `xenon edit FILE --txn TXN.json [-o OUT.pptx | --dry-run] [--json]`
/// (SPEC-11 v1.9 expansion's own row) over [`Engine::apply_transaction`](xenon_core::engine::Engine::apply_transaction).
/// See this module's own top-of-file doc comment for: the exact 3-of-36
/// write-primitive scope this inherits from DM-REQ-17's frozen v0.1 op
/// grammar (not a limit invented here), why `--dry-run`'s rejection exit
/// code (1) differs from every other command's usual 2-or-3 split, and why
/// `--changeset-out` is rejected rather than silently ignored.
///
/// Exit codes: 0 applied (and, absent `--dry-run`, written to `-o`); 1
/// ONLY for a `--dry-run` run whose transaction was rejected (SPEC-11's
/// own edit-citation sentence); 2 the engine said no -- `Package::open`
/// failed on `FILE`, or (outside `--dry-run`) `apply_transaction` rejected
/// the transaction with a non-`E_INVALID_ARG` code, or an `-o` write's own
/// `E_*` (there is none today: `fs::write` failures are reported as exit 4
/// instead, per the same input/output-vs-engine split every other command
/// here uses); 3 usage (bad/missing/extra flags, `--changeset-out`, or
/// (outside `--dry-run`) `apply_transaction` rejecting with
/// `E_INVALID_ARG` at its own `apply_transaction` stage -- a malformed
/// `--txn` file is the caller's mistake, not the document's, the same
/// `render`-established precedent [`xn_error_exit_code`] already encodes);
/// 4 `FILE`/`--txn` could not be read, or `-o` could not be written. Under
/// `--json`, any failed `apply_transaction` call (exit 1 or 2 alike) also
/// puts the engine's own API-REQ-27 record on stdout
/// ([`emit_json_error_record`]) -- the identical gap `open`/`inspect`/
/// `verify`/`serialize` already closed.
pub(super) fn run_edit(args: &[String]) -> ExitCode {
    let parsed = match parse_edit_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon edit: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon edit: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let txn_json = match fs::read_to_string(&parsed.txn_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("xenon edit: cannot read {:?}: {e}", parsed.txn_path);
            return ExitCode::from(4);
        }
    };

    let mut engine = match open_engine_for(&bytes) {
        Ok(e) => e,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon edit: {e}");
            return ExitCode::from(code);
        }
    };

    let result_json = match engine.apply_transaction(&txn_json) {
        Ok(json) => json,
        Err(e) => {
            // CLI-REQ-2: exit-2/3 failures name their E_* code on stderr,
            // same convention as every other command in this file. No
            // "per-op table (C.6.6)" exists to print instead -- see this
            // module's own top-of-file doc comment for why that citation
            // cannot be honestly implemented. Under `--json`, the same
            // `XnError`'s own API-REQ-27 record also goes to stdout --
            // regardless of which exit code below actually fires, since
            // every one of them represents this same real
            // `apply_transaction` failure.
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon edit: {e}");
            if parsed.out.is_none() {
                // SPEC-11's own edit-citation sentence: "rejection ...
                // exits 1" is written specifically for --dry-run, and
                // applies to ANY apply_transaction rejection under it
                // (E_INVALID_ARG or E_MUTATION_REJECTED alike) -- this is
                // the one command/flag combination where that sentence
                // overrides the general v1.9 matrix mapping.
                return ExitCode::from(1);
            }
            return ExitCode::from(xn_error_exit_code(&e));
        }
    };

    match &parsed.out {
        None => {
            // --dry-run: apply_transaction already ran for real against
            // this process-local Engine (validation is the engine's own,
            // never reimplemented here per CLI-INV-1) -- only the -o write
            // is skipped, and nothing survives this process's exit either
            // way.
            if parsed.json {
                println!("{result_json}");
            } else {
                println!("xenon edit: dry run OK for {}: {result_json}", parsed.file);
            }
        }
        Some(out_path) => {
            // Engine::document_bytes's own doc comment: "exactly what the
            // last successful mutation produced", not a re-serialize with
            // serialize's zero-silent-loss check -- apply_transaction's
            // own adopt_mutation step is what already produced these
            // bytes.
            let out_bytes = engine.document_bytes();
            if let Err(e) = fs::write(out_path, out_bytes) {
                eprintln!("xenon edit: cannot write {out_path:?}: {e}");
                return ExitCode::from(4);
            }
            if parsed.json {
                println!("{result_json}");
                eprintln!("xenon edit: wrote {out_path} ({} bytes)", out_bytes.len());
            } else {
                println!(
                    "edited {} -> {out_path} ({} bytes)",
                    parsed.file,
                    out_bytes.len()
                );
                println!("{result_json}");
            }
        }
    }
    ExitCode::SUCCESS
}
