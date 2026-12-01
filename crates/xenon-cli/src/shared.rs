//! What the subcommands share: reading the input, opening an engine over
//! it, and turning an engine error into an exit code and a JSON record.

use std::fs;
use std::io::{self, Read};
use xenon_core::engine::{Blob, Engine};
use xenon_core::error::{XnCode, XnError};

/// CLI-REQ-9: `-` as a `FILE` argument means "read the package from stdin"
/// instead of opening a named path. Shared by every subcommand whose `FILE`
/// argument names a `.pptx` package to read (`render`, `open`, `inspect`,
/// `verify`, `thumbnails`, `serialize`, `edit`) so the stdin-vs-path branch
/// exists in exactly one place rather than drifting across seven
/// near-identical copies of it.
///
/// Returns the exact same `io::Result<Vec<u8>>` shape `fs::read` already
/// does, so every existing call site's `match fs::read(&parsed.file) { Ok(b)
/// => ..., Err(e) => ... }` arm needs no change beyond the function name --
/// an I/O failure reading stdin reaches the identical "cannot read {file:?}:
/// {e}" / exit-4 path a not-found file already takes, not a new ad hoc one.
/// Empty or malformed stdin is not an I/O error at all here: `read_to_end`
/// still returns `Ok` with a short/garbage byte vector, and that vector
/// fails later at the same engine-level open/parse call a corrupt on-disk
/// file would, with the same `E_*` diagnostic -- this function has no
/// opinion on package validity, exactly like `fs::read` never did.
pub(super) fn read_input_bytes(path: &str) -> io::Result<Vec<u8>> {
    if path == "-" {
        let mut buf = Vec::new();
        io::stdin().read_to_end(&mut buf)?;
        Ok(buf)
    } else {
        fs::read(path)
    }
}

/// Minimal, allocation-cheap JSON string escaper (RFC 8259 `string`
/// production) -- `inspect`'s own JSON shape embeds real,
/// package-authored part names verbatim, unlike `open`'s own
/// `{slides,parts,variant}` shape where every field is a plain integer or
/// one of three fixed ASCII strings needing no escaping at all (see that
/// call site's own comment). No `serde_json`: a new JSON dependency needs
/// its own ARCH-REQ-9/18 intake first, same posture this crate's
/// `Cargo.toml` doc comment already states for `clap`.
pub(super) fn json_escape_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// A frozen-catalog [`XnError`] -> v1.9 exit-code-matrix slot, for the two
/// commands that drive [`Engine`] directly (`thumbnails`, `serialize`).
/// The pre-existing `cli_render_error_exit_code` does the same job for
/// `render`'s own richer-but-CLI-private `CliRenderError`; this is the
/// same policy expressed against the frozen error catalog instead.
///
/// One split, one reason. `E_INVALID_ARG` means two genuinely different
/// things depending on *where* it was raised:
///
/// - Raised at an operation's own stage (`"thumbnail_png"`), it is the
///   engine rejecting a value **the user typed on the command line** --
///   here, `--px` failing SPEC-05 RN-REQ-8's "`max_edge` <= 0 is
///   `E_INVALID_ARG`". That is the matrix's slot 3, "usage error (bad
///   flags)", and it is the exact same call this file already makes for
///   `render`'s `--scale`/`--format` (`CliRenderError::InvalidScale |
///   InvalidFormat => 3`).
/// - Raised at `open*` stages, it is API-REQ-28's blob-grammar check
///   looking at the **document** (a zero-length file is the reachable
///   case from this CLI, which always names `blobs[0]` `"document"` and
///   always passes `"{}"` as `opts_json`). That is the engine looking at
///   real input and saying no -- slot 2, exactly like every other
///   package-open refusal (`E_NOT_OPC`, `E_MALFORMED_REQUIRED`, ...).
///
/// Every other catalog code maps to 2. `E_RANGE` in particular: an
/// in-grammar `--slide N` that simply exceeds this deck's slide count is a
/// fact about the deck, not about the invocation, so it is 2 -- the same
/// slot `CliRenderError::SlideIndexOutOfRange` already gets. Slots 3 and 4
/// are reached without this function at all (arg parsing, and `fs`
/// failures, respectively).
pub(super) fn xn_error_exit_code(e: &XnError) -> u8 {
    if e.code() == XnCode::InvalidArg.as_i32() && !e.stage().starts_with("open") {
        3
    } else {
        2
    }
}

/// SPEC-11's own "Self-contained machine-output contract" (quoted in this
/// module's top-of-file doc comment, `open`'s own paragraph: "the error-0.1
/// record on exit 2"): under `--json`, a failed operation's error record
/// belongs on stdout as its own JSON document. `record` is always an
/// already-built API-REQ-27 record -- [`XnError::record`] itself, or one of
/// [`xenon_core::open::CliOpenError::record`]/
/// [`xenon_core::inspect::CliInspectError::record`]'s identical-shape
/// equivalent for the two commands whose failure type isn't `XnError`
/// directly -- never reshaped here (CLI-REQ-3/CLI-REQ-10).
///
/// This is additive only: it prints to stdout when (and only when) `json`
/// is true, and never touches the existing human-readable stderr line or
/// the exit code every call site already had -- both stay exactly what
/// they were before this helper existed, `--json` or not.
pub(super) fn emit_json_error_record(json: bool, record: &str) {
    if json {
        println!("{record}");
    }
}

/// Open one `.pptx` byte blob as an [`Engine`], with the API-REQ-28
/// attachment grammar spelled the one way this CLI ever spells it
/// (`blobs[0].name == "document"`, no further attachments, no open
/// options). Shared by `thumbnails`/`serialize`/`edit`/`timeline` so the
/// four cannot drift apart on the envelope.
///
/// Returns the engine's own [`XnError`] on failure rather than printing or
/// picking an exit code itself: three of the four callers (`serialize`,
/// `edit`, `timeline`) also need to gate an `error-0.1` record on their own
/// `--json` flag ([`emit_json_error_record`]), which this shared helper has
/// no way to know about without a parameter every non-`--json` caller
/// (`thumbnails`) would have to pass as a constant `false` -- returning the
/// typed error and letting each of the four call sites print it themselves
/// matches every other failure branch in this file already, and keeps this
/// helper's contract (\"open the blob, or hand back why not\") unchanged by
/// a flag it does not itself own.
pub(super) fn open_engine_for(bytes: &[u8]) -> Result<Engine, XnError> {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}")
}
