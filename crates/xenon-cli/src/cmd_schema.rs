//! `xenon schema`.

use super::USAGE;
use std::process::ExitCode;
use xenon_core::schema::{known_kinds, schema_document, SchemaError};

struct SchemaArgs {
    /// `None` means no `--kind` was given at all -- a usage error (see
    /// [`run_schema`]'s own doc comment for why this command does not
    /// invent a no-flag "list everything" mode SPEC-11 never describes).
    kind: Option<String>,
}

/// Hand-rolled flag parsing, same posture as `parse_render_args`'s own
/// doc comment. `--json` is accepted and silently ignored, for the same
/// reason `parse_timeline_args`'s own doc comment gives: the document
/// this command prints is already the one and only JSON Schema document,
/// with no separate human-summary form to switch away from.
fn parse_schema_args(args: &[String]) -> Result<SchemaArgs, String> {
    let mut kind: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--kind" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--kind requires a value".to_string())?;
                kind = Some(v.clone());
            }
            "--json" => {}
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            extra => {
                return Err(format!("unexpected extra argument {extra:?}"));
            }
        }
        i += 1;
    }

    Ok(SchemaArgs { kind })
}

/// `xenon schema --kind report|modelview|ir|changeset [--json]` (SPEC-11's
/// own command-reference row) -- a thin wrapper over
/// [`xenon_core::schema::schema_document`], which owns the whole
/// publication decision; this file adds no schema content of its own
/// (CLI-INV-1). Takes no FILE: SPEC-11's row names none, and
/// `xenon_core::schema` needs none -- every kind's publication status is a
/// fact about this BUILD, not about any one document.
///
/// **`--kind` is required.** CLI-REQ-10 frames this command as "CLI is
/// self-describing for agents", which could argue for a no-flag mode that
/// lists every kind -- but neither SPEC-11's row nor CLI-REQ-10's own
/// sentence describes one, and inventing CLI surface nothing asks for is
/// exactly what this codebase's own scope discipline (see this module's
/// top-of-file doc comment, repeated at every landed command) argues
/// against. A caller who wants the known-kinds list gets it for free in
/// the usage error `--kind` alone, or any unknown `--kind`, already
/// prints.
///
/// **What "the JSON Schema document" actually is here**, per the honest
/// accounting `xenon_core::schema`'s own module doc comment builds: six of
/// the seven kinds this command accepts (`report`, `modelview`, `ir`,
/// `changeset`, `lossreport`, `frames-metadata`, `version`) are
/// **unpublished** -- no `.schema.json` artifact exists anywhere in this
/// repository for any of them, confirmed by the repository-wide search
/// that module's doc comment records. Asking for one of those six prints
/// the checked, kind-specific reason to stderr and exits 2, never a
/// fabricated document. Only `--kind error` is published, and even that is
/// *derived* from [`xenon_core::error::XnCode`]'s real catalog rather than
/// transcribed from any spec prose -- see `xenon_core::schema`'s own doc
/// comment for exactly how strong a claim "published" is there.
///
/// **`--json` is accepted but changes nothing**, same reasoning
/// [`run_timeline`](super::cmd_timeline::run_timeline)'s own doc comment gives: the successful output IS a
/// JSON document already (that is the whole point of this command), so
/// there is no separate human form for the flag to switch away from.
///
/// Exit codes: 0 the kind is published, document printed to stdout; 2 the
/// kind is real (SPEC-11/CLI-REQ-10 name it) but this build publishes no
/// document for it; 3 usage (missing/unrecognized `--kind`, an unknown
/// kind token, bad/extra flags).
pub(super) fn run_schema(args: &[String]) -> ExitCode {
    let parsed = match parse_schema_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon schema: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let Some(kind) = parsed.kind else {
        eprintln!(
            "xenon schema: missing required --kind (known kinds: {})\n{USAGE}",
            known_kinds()
        );
        return ExitCode::from(3);
    };

    match schema_document(&kind) {
        Ok(doc) => {
            println!("{doc}");
            ExitCode::SUCCESS
        }
        Err(SchemaError::UnknownKind { requested, known }) => {
            eprintln!("xenon schema: unknown --kind {requested:?} (known kinds: {known})");
            ExitCode::from(3)
        }
        Err(e @ SchemaError::Unpublished { .. }) => {
            eprintln!("xenon schema: {e}");
            ExitCode::from(2)
        }
    }
}
