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
//! rendered). **`--format png|jpeg` added** (JPEG output encode,
//! `docs/decisions/dep-intake-010-jpeg-encoder.md` /
//! `docs/decisions/media-intake-003-jpeg-raster-encode.md`): defaults to
//! `png` -- every invocation that never passes this flag behaves exactly
//! as before this flag existed, single-slide or `--all` alike; `--all`
//! mode's own per-slide file extension follows the selected format
//! (`slideNNN.png` vs `slideNNN.jpeg`), while single-slide mode's `-o`
//! path is always written exactly as given (its extension is cosmetic,
//! not format-selecting -- `--format` alone chooses the actual bytes).
//! **`--format pdf` added** (`docs/decisions/
//! pdf-export-001-hand-rolled-writer.md`): single-slide mode needs no
//! special-casing at all -- `render_slide_by_index` already dispatches
//! `--format pdf` to a one-page-PDF encode the same way it dispatches
//! `png`/`jpeg`, and `run_render_single` writes whatever bytes come back
//! to `-o` unchanged, format-agnostic as it always was. `--all --format
//! pdf` is the one real shape change: unlike every other `--all` mode,
//! `-o` names a single output *file* (one combined multi-page PDF for the
//! whole deck), not a directory -- unlike `slideNNN.{png,jpeg}`,
//! individual pages cannot be split back out of one PDF file, so there is
//! no per-slide file-naming scheme to parallel. `--fail-fast` is accepted
//! but has no additional effect in this combination: a combined multi-page
//! PDF already has nothing "continue past a failing slide" could mean
//! (see that design doc's own §7), so the first per-slide failure always
//! aborts the whole `--all --format pdf` call, `--fail-fast` or not. This
//! is still a **narrow subset** of SPEC-11's full `xenon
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
//! - **No `verify`/`edit`/`serialize` commands** -- the engine itself has
//!   no verify/changeset CLI-facing composition for those commands to wrap
//!   yet (SPEC-07's real public API -- handles, transactions -- is still a
//!   future ticket, same posture `xenon-core::render`'s own module doc has
//!   stated since the first rendering slice). `inspect`, `timeline` and
//!   `schema` have since landed; see their own sections below.
//!
//! **`xenon timeline FILE [--slide N]` landed this run** (SPEC-11's own
//! command-reference row: `xenon timeline <file>` / `--slide <n>` / "IR
//! JSON"). It is the CLI half of the `Engine::compile_timeline` slice: two
//! calls on `xenon-core`'s already-public engine surface
//! ([`xenon_core::engine::Engine::open`] then
//! [`xenon_core::engine::Engine::compile_timeline`]) and nothing else --
//! unlike `open`/`inspect`/`render`, this command needed **no** new
//! `xenon-core` composition module, because both halves are already
//! `xenon-core`-public types and so are reachable across the ARCH-REQ-1
//! edge as-is (CLI-INV-1 is about not owning capability, not about the
//! number of calls made).
//!
//! Three things about `timeline` are deliberate and worth stating rather
//! than leaving to be discovered:
//!
//! 1. **The IR it prints is admittedly partial, and this command says so
//!    on stderr, every run.** `crates/xenon-core/src/timeline.rs`'s own
//!    module doc comment counts Appendix E §3's leaf fields (about thirty)
//!    and states that the emitter fills seven of them, naming the ones it
//!    cannot fill (`transition`, `edges`, `media_deps`, `effect`, `class`,
//!    `delay_ms`, `dir`, `iterate`, `autoreverse`) because no layer below
//!    computes them. A CLI that printed that document with no further
//!    comment would silently upgrade "seven of about thirty fields" into
//!    "the IR". So [`TIMELINE_COVERAGE_NOTE`] is written to **stderr** on
//!    every successful `timeline` run, and the same facts are in `--help`.
//!    Stderr, not stdout, on two independent grounds: CLI-REQ-3 ("engine
//!    JSON verbatim on stdout, logs on stderr only") and CLI-INV-2 (same
//!    input + flags => byte-identical stdout) -- SPEC-11's own machine-
//!    output contract paragraph puts `timeline` in the single-document
//!    list ("stdout carries exactly one JSON document ... and nothing
//!    else; humans live on stderr"), so the caveat has exactly one legal
//!    home and this is it. It is unconditional rather than behind a
//!    `--quiet`/`--verbose` flag, because a caveat a pipeline never sees
//!    is a caveat only the careful reader gets, and stdout is already
//!    unpolluted by it.
//! 2. **`--slide N` is 1-based here and 0-based in the document it
//!    prints, and neither number is rewritten.** This binary's existing
//!    `render --slide N` is 1-based (SPEC-11's CLI grammar), while
//!    `Engine::compile_timeline`'s parameter is 0-based (App L C.6's
//!    boundary rule, restated in API-REQ-4/5 as "indexes are 0-based
//!    everywhere (frozen)") -- that method's own doc comment already
//!    flags the two conventions as genuinely different rather than
//!    reconcilable. So this command subtracts one when it calls the
//!    engine, and does **not** touch the `"slide"` field inside the
//!    returned document: rewriting engine JSON before printing it is
//!    exactly what CLI-REQ-3's "verbatim" forbids. `xenon timeline deck
//!    --slide 2` therefore prints `"slide":1`, on purpose; `--help` says
//!    so.
//! 3. **`--slide 0` is a usage error (exit 3), which `render --slide 0`
//!    is not.** Under a 1-based grammar there is no slide 0, and this
//!    command's own parser knows that before any engine work starts --
//!    the v1.9 exit-code matrix's category 3. `render` predates this and
//!    routes the same input through the engine to an exit-2
//!    `SlideIndexOutOfRange` (`crates/xenon-core/src/render.rs`'s own
//!    `requested == 0` arm); that divergence inside one binary is real
//!    and is recorded here rather than silently harmonized, because
//!    changing `render`'s exit code is a behavior change to a shipped
//!    command and belongs to whoever owns that command's goldens.
//!
//! There is no `--json` flag on `timeline`: the command has exactly one
//! output shape (the IR document) and no human-readable alternative
//! rendering to toggle away from, so a flag that changed nothing would be
//! a worse contract than no flag at all. Its stdout already meets the
//! single-document rule unconditionally.
//!
//! **`xenon schema [--kind K]` landed this run too** (SPEC-11's own
//! command-reference row `xenon schema` / `--kind report|modelview|ir|
//! changeset` / "the JSON Schema document", and CLI-REQ-10's "xenon
//! schema can print each"). See [`xenon_core::schema`]'s own module doc
//! comment for the repository-wide search that motivated its shape: this
//! workspace contains **no** `.schema.json` file at all, so for all but
//! one kind the honest answer is a named, cited "not published by this
//! build", not a fabricated document. The one exception is `error`, whose
//! schema `xenon-core` now generates from the record builder that
//! actually produces the records -- see that module for what "published"
//! does and does not mean there. `schema`'s own caveat line goes to
//! stderr for the same CLI-REQ-3/CLI-INV-2 reason `timeline`'s does.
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
//! **`xenon inspect FILE [--json]` landed this run** (SPEC-11 v1.9
//! expansion's own `xenon inspect FILE [--query JSON | --kind K ...]
//! [--paginate]`: "thin `model_view` passthrough"): opens the package via
//! [`xenon_core::inspect::inspect_view`] (the composition itself lives in
//! `xenon-core`, same ARCH-REQ-1 reason `open`'s own doc comment already
//! states) and reports every resolved slide (id, part name, resolved
//! layout part name), every resolved slide master, and the optional notes
//! master -- human-readable by default, or as a single JSON object with
//! `--json`. See `xenon_core::inspect`'s own module doc comment for a
//! registry-discipline note this run recorded: SPEC-11 names this same
//! read-only surface twice under two different command names (`read` in
//! the "Command reference (normative)" table, `inspect` in the later
//! "v1.9 EXPANSION" section) that never cross-reference each other; this
//! module follows the v1.9 `inspect` name, per this run's own assignment
//! and the "Self-contained machine-output contract" section's own
//! single-document-commands list (which names `inspect`, not `read`).
//! Narrower than SPEC-11's full citation in the same two documented ways
//! `open` already has: no published `error-0.1` schema (a failed
//! `inspect --json` prints a human-readable message to stderr, not a
//! stdout JSON error record), and no `--query`/`--kind`/`--paginate`
//! selection surface (always the full slide/master/notes-master list, no
//! NDJSON streaming).
//!
//! `inspect`'s own `--json` shape embeds real, package-authored part names
//! verbatim (unlike `open`'s own `{slides,parts,variant}` shape, where
//! every field is a plain integer or one of three fixed ASCII strings
//! needing no escaping) -- so this module's own [`json_escape_string`] is
//! the first hand-rolled JSON string escaper in this codebase (still no
//! `serde_json` dependency: ARCH-REQ-9/18 intake, same posture `open`'s own
//! JSON already established).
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
//!
//! **SPEC-19 OBS-REQ-7 `report.json` (new, round 3)**: `xenon debug-bundle
//! FILE --op verify -o OUT.zip` captures `xenon_core::verify::
//! verify_document` (a real `.pptx` -> [`xenon_verify::report::Report`]
//! run) instead of a render, writing the bundle's `report.json` member --
//! see `xenon_core::bundle`'s own module doc comment for the exact bundle
//! shape this produces and does not yet produce (`stage_trace.json`
//! remains absent, same as before). `--op` defaults to `render` (every
//! existing invocation that never passes it keeps behaving exactly as
//! before this flag existed); `--slide`/`--scale`/`--format` are rejected
//! together with `--op verify` rather than silently ignored, since
//! `verify_document` has no such options to apply them to. `xenon repro`
//! itself needs no `--op` flag at all -- it reads the bundle's own
//! recorded `manifest.json` `"op"` field
//! ([`xenon_core::bundle::reproduce_debug_bundle`]) and reproduces
//! whichever operation the bundle actually captured.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::env;
use std::fs;
use std::process::ExitCode;
use std::time::Instant;

use xenon_core::bundle::{
    build_render_debug_bundle, build_verify_debug_bundle, reproduce_debug_bundle,
    RenderBundleOptions, ReproOutcome, ReproResult, VerifyReproOutcome,
};
use xenon_core::engine::{Blob, Engine};
use xenon_core::inspect::inspect_view;
use xenon_core::obs::{self, Level, TraceId};
use xenon_core::open::open_summary;
use xenon_core::pdf::render_all_slides_pdf;
use xenon_core::render::{render_all_slides, render_slide_by_index, CliRenderError};
use xenon_core::schema;

const USAGE: &str = "\
usage:
    xenon render FILE [--slide N] [--scale S] [--format png|jpeg|pdf] -o OUT
    xenon render FILE --all [--fail-fast] [--scale S] [--format png|jpeg|pdf] -o OUTDIR|OUT.pdf
    xenon open FILE [--json]
    xenon inspect FILE [--json]
    xenon timeline FILE [--slide N]
    xenon schema [--kind KIND]
    xenon debug-bundle FILE [--op render|verify] [--slide N] [--scale S] [--format F] [--include-input] -o OUT.zip
    xenon repro BUNDLE.zip [--input FILE] [--force]
    xenon version

    FILE           path to a .pptx package
    --slide N      1-based slide index (default: 1, the first slide)
    --all          render every slide (mutually exclusive with --slide);
                   with --format pdf, combines every slide into ONE
                   multi-page PDF at -o (a file, not a directory);
                   otherwise renders OUTDIR/slideNNN.{png,jpeg}
    --fail-fast    with --all, stop at the first slide that fails to
                   render instead of continuing past it (ignored without
                   --all; has no additional effect with --format pdf,
                   which already always stops at the first failure --
                   see crates/xenon-cli/src/main.rs's own doc comment)
    --scale S      render-scale k as a decimal string, e.g. \"1.5\" (default: \"1.0\")
    --format F     output encode format, \"png\", \"jpeg\", or \"pdf\" (default:
                   \"png\" -- every invocation that never passes this flag
                   renders exactly as before this flag existed)
    -o, --out P    output path (single-slide mode, or --all --format pdf:
                   exactly the file named, whatever its extension --
                   --format controls the actual bytes written, not this
                   path) or output directory (--all mode without
                   --format pdf, created if missing); required
    --json         (open/inspect only) print the summary/model-view as one
                   JSON object on stdout instead of human-readable lines
    --kind KIND    (schema only) print one schema document instead of the
                   publication table; run `xenon schema` with no --kind to
                   see every kind SPEC-11/CLI-REQ-10 names and whether this
                   build publishes it
    --op OP        (debug-bundle only) which operation to capture, 'render'
                   (default) or 'verify' -- 'verify' runs
                   xenon_core::verify::verify_document instead of a render
                   and writes report.json into the bundle (SPEC-19
                   OBS-REQ-7); --slide/--scale/--format are rejected
                   together with '--op verify' (verify_document has no
                   such options)
    --include-input (debug-bundle only) bundle the input deck itself under
                   input/deck.pptx; ABSENT by default (SPEC-19 OBS-REQ-7 --
                   privacy-safe reproducible bug reports)
    --input FILE   (repro only) re-supply the deck a bundle built without
                   --include-input; checked against the bundle's own
                   recorded input SHA-256, never trusted blindly
    --force        (repro only) proceed despite an engine-version mismatch
                   between the bundle and this binary (SPEC-19 Edge cases)

`debug-bundle --op verify` covers SPEC-19 OBS-REQ-7's `report.json` member
(a real xenon_core::verify::verify_document run); `stage_trace.json` still
does not exist in any bundle (this workspace has no OBS-REQ-6 render-trace
producer yet, see crates/xenon-core/src/bundle.rs's own doc comment).
`xenon repro` reproduces either op automatically from the bundle's own
recorded manifest.json 'op' field -- no --op flag needed on repro itself.

`timeline` prints the Timeline IR document on stdout and NOTHING else, so
it is safe to pipe into jq. That document is PARTIAL and this command says
so on stderr every run: it fills 7 of Appendix E section 3's ~30 leaf
fields. Absent, because no layer below the serializer computes them:
transition, edges, media_deps, effect, class, delay_ms, dir, iterate,
autoreverse. Keys that ARE present but are NOT Appendix E fields (named
extensions, not schema fields): span_end_ms, start_ms, element, ctn_id,
fill, node_type, nav_triggers, approx, from_ctn_id, diagnostics. See
crates/xenon-core/src/timeline.rs's own module doc comment for the full
accounting. `timeline --slide N` is 1-based like `render --slide N`, but
the printed document's own \"slide\" field is the 0-based App L C.6 index
the engine was called with, reproduced verbatim (CLI-REQ-3) -- so
`--slide 2` prints \"slide\":1. `--slide 0` is a usage error (exit 3).

`schema` with no --kind prints a publication table; with --kind it prints
one JSON Schema document (exit 0) or reports that kind as unpublished
(exit 2). This workspace contains no .schema.json file at all, so all but
one kind are honestly reported as unpublished rather than fabricated; the
exception is `error`, generated by xenon-core from its own error-record
builder. Run `xenon schema` for the exact list.

Only `render` (single-slide or --all batch), `open`, `inspect`,
`timeline`, `schema`, `debug-bundle`, `repro`, and `version` exist so far
-- see crates/xenon-cli/src/main.rs's own doc comment for the SPEC-11
subset this covers.";

fn main() -> ExitCode {
    let _obs_guard = obs::install_from_env(env!("CARGO_PKG_VERSION"));
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("render") => run_render(&args[1..]),
        Some("open") => run_open(&args[1..]),
        Some("inspect") => run_inspect(&args[1..]),
        Some("timeline") => run_timeline(&args[1..]),
        Some("schema") => run_schema(&args[1..]),
        Some("debug-bundle") => run_debug_bundle(&args[1..]),
        Some("repro") => run_repro(&args[1..]),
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

/// Minimal, allocation-cheap JSON string escaper (RFC 8259 `string`
/// production) -- `inspect`'s own JSON shape embeds real,
/// package-authored part names verbatim, unlike `open`'s own
/// `{slides,parts,variant}` shape where every field is a plain integer or
/// one of three fixed ASCII strings needing no escaping at all (see that
/// call site's own comment). No `serde_json`: a new JSON dependency needs
/// its own ARCH-REQ-9/18 intake first, same posture this crate's
/// `Cargo.toml` doc comment already states for `clap`.
fn json_escape_string(s: &str) -> String {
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

struct InspectArgs {
    file: String,
    json: bool,
}

/// Hand-rolled flag parsing, identical shape to [`parse_open_args`].
fn parse_inspect_args(args: &[String]) -> Result<InspectArgs, String> {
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
    Ok(InspectArgs { file, json })
}

/// `xenon inspect FILE [--json]` (SPEC-11 v1.9 expansion's own command
/// reference row) -- see [`xenon_core::inspect`]'s own module doc comment
/// and this module's own top-of-file doc comment for the exact scope this
/// covers and does not. Exit codes: 0 (opens cleanly), 2 (`Package::open`
/// failed -- an `E_*`-named engine finding), 3 (usage: missing/extra args,
/// unrecognized flag), 4 (the input file itself could not be read -- the
/// identical v1.9-exit-code-matrix precedent `run_open`'s own doc comment
/// already applies).
fn run_inspect(args: &[String]) -> ExitCode {
    let parsed = match parse_inspect_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon inspect: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match fs::read(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon inspect: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let view = match inspect_view(&bytes) {
        Ok(v) => v,
        Err(e) => {
            // CLI-REQ-2: exit-2 failures name an E_* code on stderr, same
            // as `run_open`'s own identical handling.
            eprintln!("xenon inspect: {e}");
            return ExitCode::from(2);
        }
    };

    if parsed.json {
        // One JSON document on stdout, nothing else (CLI-REQ-8); the
        // shape is a documented, narrower-than-SPEC-11-schema surface --
        // see this module's own top-of-file doc comment.
        let mut out = String::from("{\"slides\":[");
        for (i, slide) in view.slides.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let layout = match &slide.layout_part_name {
                Some(name) => format!("\"{}\"", json_escape_string(name)),
                None => "null".to_string(),
            };
            out.push_str(&format!(
                "{{\"index\":{},\"id\":\"{}\",\"part_name\":\"{}\",\"layout_part_name\":{}}}",
                i + 1,
                slide.id.to_hex(),
                json_escape_string(&slide.part_name),
                layout,
            ));
        }
        out.push_str("],\"masters\":[");
        for (i, master) in view.masters.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"index\":{},\"id\":\"{}\",\"part_name\":\"{}\"}}",
                i + 1,
                master.id.to_hex(),
                json_escape_string(&master.part_name),
            ));
        }
        out.push_str("],\"notes_master\":");
        match &view.notes_master {
            Some(nm) => out.push_str(&format!(
                "{{\"id\":\"{}\",\"part_name\":\"{}\"}}",
                nm.id.to_hex(),
                json_escape_string(&nm.part_name),
            )),
            None => out.push_str("null"),
        }
        out.push('}');
        println!("{out}");
    } else {
        println!(
            "inspected {}: {} slide(s), {} master(s), notes-master: {}",
            parsed.file,
            view.slides.len(),
            view.masters.len(),
            if view.notes_master.is_some() {
                "yes"
            } else {
                "no"
            }
        );
        for (i, slide) in view.slides.iter().enumerate() {
            println!(
                "  slide {}: id={} part={} layout={}",
                i + 1,
                slide.id.to_hex(),
                slide.part_name,
                slide.layout_part_name.as_deref().unwrap_or("(none)"),
            );
        }
        for (i, master) in view.masters.iter().enumerate() {
            println!(
                "  master {}: id={} part={}",
                i + 1,
                master.id.to_hex(),
                master.part_name,
            );
        }
        if let Some(nm) = &view.notes_master {
            println!(
                "  notes-master: id={} part={}",
                nm.id.to_hex(),
                nm.part_name
            );
        }
    }
    ExitCode::SUCCESS
}

/// The exact stderr caveat every successful `xenon timeline` run prints,
/// held as one named constant so the integration tests can assert against
/// the real string rather than a paraphrase of it.
///
/// Its content is a projection of `crates/xenon-core/src/timeline.rs`'s
/// own "Honest coverage" section -- that module counts Appendix E §3's
/// leaf fields and names the nine it cannot fill plus the ten keys it
/// emits that are *not* Appendix E fields. Reproduced here rather than
/// re-derived: this crate cannot compute the accounting itself (it does
/// not compile the timeline), so the alternative to a maintained copy is
/// no user-facing disclosure at all. If `timeline.rs`'s coverage changes,
/// this constant must change with it -- `timeline_coverage_note_matches_
/// the_serializer_module_doc_comment` in `tests/timeline_cli.rs` reads
/// that file and fails when the two drift.
const TIMELINE_COVERAGE_NOTE: &str = "\
xenon timeline: PARTIAL IR. This document fills 7 of Appendix E section 3's
  ~30 leaf fields. Absent (no layer below the serializer computes them):
  transition, edges, media_deps, effect, class, delay_ms, dir, iterate,
  autoreverse.
  Present but NOT Appendix E fields (named extensions): span_end_ms,
  start_ms, element, ctn_id, fill, node_type, nav_triggers, approx,
  from_ctn_id, diagnostics.
  Full accounting: crates/xenon-core/src/timeline.rs's module doc comment.";

struct TimelineArgs {
    file: String,
    /// 1-based, as typed on the command line; `None` means "not given",
    /// which [`run_timeline`] treats as slide 1. Converted to the
    /// engine's 0-based index at the call site, never here -- see this
    /// module's own doc comment, point 2.
    slide_1based: Option<u32>,
}

/// Hand-rolled flag parsing, same posture as [`parse_render_args`]'s own
/// doc comment. `--slide 0` is rejected here, before any engine work, for
/// the reason this module's doc comment gives (point 3).
fn parse_timeline_args(args: &[String]) -> Result<TimelineArgs, String> {
    let mut file: Option<String> = None;
    let mut slide_1based: Option<u32> = None;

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
                if n == 0 {
                    return Err(
                        "--slide is 1-based; 0 is not a slide index (the first slide is --slide 1)"
                            .to_string(),
                    );
                }
                slide_1based = Some(n);
            }
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            positional if file.is_none() => file = Some(positional.to_string()),
            extra => return Err(format!("unexpected extra argument {extra:?}")),
        }
        i += 1;
    }

    let file = file.ok_or_else(|| "missing required FILE argument".to_string())?;
    Ok(TimelineArgs { file, slide_1based })
}

/// `xenon timeline FILE [--slide N]` (SPEC-11's own command-reference
/// row: `xenon timeline <file>` / `--slide <n>` / "IR JSON").
///
/// The whole body is: read the file, [`Engine::open`] it, call
/// [`Engine::compile_timeline`] with the 1-based `--slide` converted to
/// that method's 0-based parameter, print the returned document on stdout
/// unchanged, print [`TIMELINE_COVERAGE_NOTE`] on stderr. Nothing about
/// the document is inspected, reformatted or re-keyed on the way through
/// (CLI-REQ-3: "engine JSON verbatim on stdout"); this crate does not even
/// link a JSON parser.
///
/// Exit codes, following the v1.9 matrix this module's own doc comment
/// already reconciles: 0 (compiled); 2 (`Engine::open` or
/// `compile_timeline` returned an [`xenon_core::error::XnError`] -- an `E_*`-named engine
/// finding, printed via that type's own `Display`, which leads with the
/// catalog symbol as CLI-REQ-2 requires); 3 (usage: missing/extra args,
/// unrecognized flag, `--slide 0`); 4 (the input file itself could not be
/// read -- the same invocation/IO precedent `run_open`'s doc comment
/// states).
///
/// **This is the first consumer of [`xenon_core::error::XnError`] outside
/// `xenon-core`.** `crates/xenon-core/src/error.rs`'s own doc comments
/// said, correctly at the time, that "`xenon-cli` never mentions
/// `XnError`" and asked to be re-checked rather than assumed when that
/// changed; this run changes it and updates those comments. Note what is
/// still *not* consumed: [`xenon_core::error::XnError::record`], the
/// API-REQ-27 JSON record.
/// SPEC-11's machine-output contract puts that record on stdout as the
/// sole document on exit 2 **under `--json`**, and `timeline` has no
/// `--json` flag (see this module's doc comment), so the failure path here
/// prints `Display` to stderr like every other command in this binary.
/// Wiring the record to stdout needs the `--json` machine-mode surface
/// that CLI-REQ-3/7/8 describe and that this binary still does not have.
fn run_timeline(args: &[String]) -> ExitCode {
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

    // 1-based CLI grammar -> 0-based engine index. `parse_timeline_args`
    // has already rejected 0, so this subtraction cannot underflow; it is
    // written as `- 1` rather than `saturating_sub(1)` precisely so that a
    // future edit which drops that guard panics loudly in a test instead
    // of silently aliasing `--slide 0` onto the first slide.
    let slide_0based = parsed.slide_1based.unwrap_or(1) - 1;

    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = match Engine::open(&blobs, "{}") {
        Ok(e) => e,
        Err(e) => {
            eprintln!("xenon timeline: {e}");
            return ExitCode::from(2);
        }
    };

    let ir_json = match engine.compile_timeline(slide_0based) {
        Ok(json) => json,
        Err(e) => {
            eprintln!("xenon timeline: {e}");
            return ExitCode::from(2);
        }
    };

    // stdout: exactly one JSON document, byte-for-byte as the engine built
    // it (CLI-REQ-8 single-document rule + CLI-INV-2 determinism).
    println!("{ir_json}");
    // stderr: the humans' stream, per SPEC-11's own machine-output
    // contract paragraph.
    eprintln!("{TIMELINE_COVERAGE_NOTE}");
    ExitCode::SUCCESS
}

/// The exact stderr caveat `xenon schema --kind K` prints alongside a
/// published document, held as a named constant for the same reason
/// [`TIMELINE_COVERAGE_NOTE`] is.
///
/// It exists because "published" means something much narrower here than
/// Appendix E's "repository files ... validated in CI against every
/// fixture" — see [`xenon_core::schema`]'s own module doc comment, which
/// this note summarizes. Printing the document with no such line would let
/// an agent conclude the CI-validated artifact set exists.
const SCHEMA_PUBLICATION_NOTE: &str = "\
xenon schema: this document is GENERATED by xenon-core from the code that
  builds the records it describes -- it is NOT one of Appendix E's thirteen
  repository .schema.json artifacts. No .schema.json file exists anywhere in
  this workspace, no JSON Schema validator is linked, and CI validates no
  fixture against it. It also diverges from App L C.8's abridged skeleton in
  three documented places (required[] includes details; stage/message carry
  no pattern/maxLength, because the builder enforces none; the code and name
  enums include XN_OK). See crates/xenon-core/src/schema.rs.";

struct SchemaArgs {
    kind: Option<String>,
}

/// Hand-rolled flag parsing, same posture as [`parse_render_args`]'s own
/// doc comment.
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
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            extra => return Err(format!("unexpected extra argument {extra:?}")),
        }
        i += 1;
    }

    Ok(SchemaArgs { kind })
}

/// `xenon schema [--kind KIND]` (SPEC-11's own command-reference row
/// `xenon schema` / `--kind report|modelview|ir|changeset` / "the JSON
/// Schema document", and CLI-REQ-10's "xenon schema can print each").
///
/// The design decision this command embodies is [`xenon_core::schema`]'s,
/// not this crate's: a repository-wide search for `*.schema.json` finds
/// nothing, so rather than fabricate documents, that module records one
/// checked reason per unpublished kind and generates the single schema
/// the code genuinely pins (`error-0.1`). This function is the printer
/// (CLI-INV-1) — it owns the argument grammar and the exit codes and
/// nothing else.
///
/// Exit codes: 0 (printed the publication table, or a published
/// document); 2 (the named kind is real and spec-named but this build
/// publishes no document for it — an operation that failed for a stated
/// engine-level reason, the same v1.9-matrix slot `open`'s package
/// failures use); 3 (usage: unknown/invented `--kind`, unrecognized flag,
/// extra argument).
///
/// The 2-vs-3 split is [`xenon_core::schema::SchemaError`]'s own typed
/// distinction, not a string match here: `UnknownKind` means the caller
/// asked for something that is not a schema kind at all (a usage error
/// the CLI can answer from its own argument grammar), while `Unpublished`
/// means the request was well-formed and the engine could not satisfy it.
fn run_schema(args: &[String]) -> ExitCode {
    let parsed = match parse_schema_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon schema: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let Some(kind) = parsed.kind else {
        // No --kind: the publication table itself, on stdout. This is
        // human-readable text, not JSON, and deliberately so -- a JSON
        // table would be a CLI-private shape, exactly what CLI-REQ-10
        // forbids, and there is no published schema for "the list of
        // schemas" to emit it against.
        println!(
            "xenon schema: {} kind(s) named by SPEC-11 / CLI-REQ-10; \
             {} published by this build.",
            schema::SCHEMA_KINDS.len(),
            schema::SCHEMA_KINDS
                .iter()
                .filter(|e| e.status == schema::SchemaStatus::Published)
                .count(),
        );
        for entry in schema::SCHEMA_KINDS {
            match entry.status {
                schema::SchemaStatus::Published => {
                    println!(
                        "  {:<16} {:<32} PUBLISHED   ({})",
                        entry.kind, entry.id, entry.cited_by
                    );
                }
                schema::SchemaStatus::Unpublished { reason } => {
                    println!(
                        "  {:<16} {:<32} unpublished ({})",
                        entry.kind, entry.id, entry.cited_by
                    );
                    println!("      why: {reason}");
                }
            }
        }
        println!("run `xenon schema --kind KIND` to print a published document");
        return ExitCode::SUCCESS;
    };

    match schema::schema_document(&kind) {
        Ok(doc) => {
            // One JSON document on stdout and nothing else (CLI-REQ-8);
            // the caveat goes to stderr for the same CLI-REQ-3/CLI-INV-2
            // reason `timeline`'s does.
            println!("{doc}");
            eprintln!("{SCHEMA_PUBLICATION_NOTE}");
            ExitCode::SUCCESS
        }
        Err(e @ schema::SchemaError::UnknownKind { .. }) => {
            eprintln!("xenon schema: {e}\n{USAGE}");
            ExitCode::from(3)
        }
        Err(e @ schema::SchemaError::Unpublished { .. }) => {
            eprintln!("xenon schema: {e}");
            ExitCode::from(2)
        }
    }
}

struct RenderArgs {
    file: String,
    slide: Option<u32>,
    all: bool,
    fail_fast: bool,
    scale: Option<String>,
    format: Option<String>,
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
    let mut format: Option<String> = None;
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
            "--format" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--format requires a value".to_string())?;
                format = Some(v.clone());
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
        format,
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
        // `--all --format pdf` is the one combination that produces a
        // single combined file rather than one file per slide (see this
        // module's own doc comment) -- routed to its own function rather
        // than folded into `run_render_all`'s own directory-of-files
        // shape, which does not apply here.
        if parsed.format.as_deref() == Some("pdf") {
            run_render_all_pdf(&parsed, &bytes)
        } else {
            run_render_all(&parsed, &bytes)
        }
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
        // A malformed --scale/--format value, caught before any engine
        // work happens, is a usage error, not an engine finding.
        CliRenderError::InvalidScale(_) | CliRenderError::InvalidFormat(_) => 3,
        // Everything else here is the engine looking at real
        // package/slide-selection content and saying no.
        CliRenderError::Package(_)
        | CliRenderError::NoSlideParts
        | CliRenderError::SlideIndexOutOfRange { .. }
        | CliRenderError::Render(_) => 2,
    }
}

fn run_render_single(parsed: &RenderArgs, bytes: &[u8]) -> u8 {
    let out_bytes = match render_slide_by_index(
        bytes,
        parsed.slide,
        parsed.scale.as_deref(),
        parsed.format.as_deref(),
    ) {
        Ok(bytes) => bytes,
        Err(e) => {
            let code = cli_render_error_exit_code(&e);
            eprintln!("xenon render: {e}");
            return code;
        }
    };

    match fs::write(&parsed.out, &out_bytes) {
        Ok(()) => {
            println!(
                "rendered {} -> {} ({} bytes)",
                parsed.file,
                parsed.out,
                out_bytes.len()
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
/// renders to `OUTDIR/slideNNN.{png,jpeg}` (zero-padded to 3 digits, the
/// `slide%03d.png` citation, extended to `--format jpeg`'s own
/// `slide%03d.jpeg`); a per-slide failure prints to stderr and (absent
/// `--fail-fast`) does not stop the remaining slides; the process exits 1
/// if *any* slide failed, 0 only if every slide rendered. `-o` names the
/// output *directory* here, not a file -- created via `create_dir_all` if
/// it does not already exist.
fn run_render_all(parsed: &RenderArgs, bytes: &[u8]) -> u8 {
    if let Err(e) = fs::create_dir_all(&parsed.out) {
        eprintln!(
            "xenon render --all: cannot create output directory {:?}: {e}",
            parsed.out
        );
        return 4;
    }

    let outcomes = match render_all_slides(
        bytes,
        parsed.scale.as_deref(),
        parsed.format.as_deref(),
        parsed.fail_fast,
    ) {
        Ok(outcomes) => outcomes,
        Err(e) => {
            let code = cli_render_error_exit_code(&e);
            eprintln!("xenon render --all: {e}");
            return code;
        }
    };

    // `render_all_slides` above already validated `parsed.format` (an
    // invalid value returns `Err(CliRenderError::InvalidFormat)` before
    // any `SlideRenderOutcome` ever exists, handled above) -- by this
    // point it is genuinely `None`/`Some("png")`/`Some("jpeg")`, so a
    // literal string match here picks the matching file extension without
    // re-validating anything itself (CLI-INV-1: file *naming* is this
    // crate's own presentation concern, not a second copy of the engine's
    // own format-parsing/validation logic).
    let ext = if parsed.format.as_deref() == Some("jpeg") {
        "jpeg"
    } else {
        "png"
    };

    let mut rendered = 0usize;
    let mut failed = 0usize;
    for outcome in &outcomes {
        let out_bytes = match &outcome.result {
            Ok(b) => b,
            Err(e) => {
                failed += 1;
                eprintln!("xenon render --all: slide {}: {e}", outcome.index_1based);
                continue;
            }
        };
        let out_path = format!("{}/slide{:03}.{ext}", parsed.out, outcome.index_1based);
        match fs::write(&out_path, out_bytes) {
            Ok(()) => {
                rendered += 1;
                println!(
                    "rendered slide {} -> {out_path} ({} bytes)",
                    outcome.index_1based,
                    out_bytes.len()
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

/// `xenon render --all --format pdf`: combines every slide-typed part
/// into **one** multi-page PDF (`xenon_core::pdf::render_all_slides_pdf`,
/// `docs/decisions/pdf-export-001-hand-rolled-writer.md`), written to `-o`
/// as a single file -- unlike every other `--all` mode, `-o` is never
/// treated as a directory here (no `create_dir_all` call), the same
/// "write exactly the path given" contract single-slide mode's own
/// `run_render_single` already has, since there is exactly one output
/// file to name either way.
///
/// All-or-nothing: the first slide that fails to render aborts the whole
/// call (mapped through the same [`cli_render_error_exit_code`] every
/// other `CliRenderError` already uses) -- there is no partial-PDF/
/// `--fail-fast` concept here, see `xenon_core::pdf::render_all_slides_pdf`'s
/// own doc comment for why.
fn run_render_all_pdf(parsed: &RenderArgs, bytes: &[u8]) -> u8 {
    let pdf_bytes = match render_all_slides_pdf(bytes, parsed.scale.as_deref()) {
        Ok(b) => b,
        Err(e) => {
            let code = cli_render_error_exit_code(&e);
            eprintln!("xenon render --all: {e}");
            return code;
        }
    };

    match fs::write(&parsed.out, &pdf_bytes) {
        Ok(()) => {
            println!(
                "rendered {} -> {} ({} bytes, multi-page PDF)",
                parsed.file,
                parsed.out,
                pdf_bytes.len()
            );
            0
        }
        Err(e) => {
            eprintln!("xenon render --all: cannot write {:?}: {e}", parsed.out);
            4
        }
    }
}

struct DebugBundleArgs {
    file: String,
    op: String,
    slide: Option<u32>,
    scale: Option<String>,
    format: Option<String>,
    include_input: bool,
    out: String,
}

/// Hand-rolled flag parsing, same posture as [`parse_render_args`]'s own
/// doc comment. `--op` defaults to `"render"` (SPEC-19 round 2's original,
/// only op) -- every existing call site that never passes `--op` parses
/// identically to before this flag existed.
fn parse_debug_bundle_args(args: &[String]) -> Result<DebugBundleArgs, String> {
    let mut file: Option<String> = None;
    let mut op: Option<String> = None;
    let mut slide: Option<u32> = None;
    let mut scale: Option<String> = None;
    let mut format: Option<String> = None;
    let mut include_input = false;
    let mut out: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--op" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--op requires a value".to_string())?;
                op = Some(v.clone());
            }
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
            "--format" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--format requires a value".to_string())?;
                format = Some(v.clone());
            }
            "--include-input" => {
                include_input = true;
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
    let out = out.ok_or_else(|| "missing required -o/--out OUT.zip".to_string())?;
    let op = op.unwrap_or_else(|| "render".to_string());
    if op != "render" && op != "verify" {
        return Err(format!("--op value {op:?} is not \"render\" or \"verify\""));
    }
    if op == "verify" && (slide.is_some() || scale.is_some() || format.is_some()) {
        return Err(
            "--slide/--scale/--format are not valid with --op verify (verify_document takes no such options)"
                .to_string(),
        );
    }
    Ok(DebugBundleArgs {
        file,
        op,
        slide,
        scale,
        format,
        include_input,
        out,
    })
}

/// `xenon debug-bundle FILE [--op render|verify] ... -o OUT.zip` (SPEC-19
/// OBS-REQ-7). Builds a bundle for one `render`- or `verify`-shaped
/// invocation (`--op`, default `render`) and writes it to `-o` -- succeeds
/// (exit 0) whether the *captured* operation itself succeeded or failed,
/// since a bundle documenting a failure is the whole point (DET-REQ-4).
/// See `xenon_core::bundle`'s own module doc comment for exactly what this
/// bundle format does and does not contain yet.
fn run_debug_bundle(args: &[String]) -> ExitCode {
    let parsed = match parse_debug_bundle_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon debug-bundle: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match fs::read(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon debug-bundle: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let build_result = if parsed.op == "verify" {
        build_verify_debug_bundle(&bytes, env!("CARGO_PKG_VERSION"), parsed.include_input)
    } else {
        let options = RenderBundleOptions {
            slide: parsed.slide,
            scale: parsed.scale.clone(),
            format: parsed.format.clone(),
        };
        build_render_debug_bundle(
            &bytes,
            &options,
            env!("CARGO_PKG_VERSION"),
            parsed.include_input,
        )
    };
    let bundle_bytes = match build_result {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon debug-bundle: failed to assemble bundle: {e}");
            return ExitCode::from(2);
        }
    };

    match fs::write(&parsed.out, &bundle_bytes) {
        Ok(()) => {
            println!(
                "wrote debug bundle {} -> {} ({} bytes)",
                parsed.file,
                parsed.out,
                bundle_bytes.len()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("xenon debug-bundle: cannot write {:?}: {e}", parsed.out);
            ExitCode::from(4)
        }
    }
}

struct ReproArgs {
    bundle: String,
    input: Option<String>,
    force: bool,
}

fn parse_repro_args(args: &[String]) -> Result<ReproArgs, String> {
    let mut bundle: Option<String> = None;
    let mut input: Option<String> = None;
    let mut force = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--input" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--input requires a value".to_string())?;
                input = Some(v.clone());
            }
            "--force" => {
                force = true;
            }
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            positional if bundle.is_none() => {
                bundle = Some(positional.to_string());
            }
            extra => {
                return Err(format!("unexpected extra argument {extra:?}"));
            }
        }
        i += 1;
    }

    let bundle = bundle.ok_or_else(|| "missing required BUNDLE argument".to_string())?;
    Ok(ReproArgs {
        bundle,
        input,
        force,
    })
}

/// `xenon repro BUNDLE.zip [--input FILE] [--force]` (SPEC-19 OBS-REQ-8):
/// re-runs the exact recorded operation and reports whether the outcome
/// matches. Exit codes: 0 identical; 1 reproduced but diverged (a real
/// finding, same "1 = findings" v1.9 exit-code-matrix slot `render --all`
/// already uses for "some slides failed"); 2 could not even attempt
/// reproduction (bad bundle, missing/mismatched input, refused version
/// mismatch); 3 usage; 4 I/O.
fn run_repro(args: &[String]) -> ExitCode {
    let parsed = match parse_repro_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon repro: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bundle_bytes = match fs::read(&parsed.bundle) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon repro: cannot read {:?}: {e}", parsed.bundle);
            return ExitCode::from(4);
        }
    };

    let supplied = match &parsed.input {
        Some(path) => match fs::read(path) {
            Ok(b) => Some(b),
            Err(e) => {
                eprintln!("xenon repro: cannot read --input {path:?}: {e}");
                return ExitCode::from(4);
            }
        },
        None => None,
    };

    match reproduce_debug_bundle(
        &bundle_bytes,
        supplied.as_deref(),
        env!("CARGO_PKG_VERSION"),
        parsed.force,
    ) {
        Ok(ReproResult::Render(manifest, ReproOutcome::Identical)) => {
            println!(
                "reproduced {}: identical outcome (trace {})",
                parsed.bundle, manifest.trace
            );
            ExitCode::SUCCESS
        }
        Ok(ReproResult::Render(manifest, ReproOutcome::Diverged { recorded, actual })) => {
            eprintln!(
                "xenon repro: {} diverged from its recorded outcome (trace {})\n  recorded: {recorded:?}\n  actual:   {actual:?}",
                parsed.bundle, manifest.trace
            );
            ExitCode::from(1)
        }
        Ok(ReproResult::Verify(manifest, VerifyReproOutcome::Identical)) => {
            println!(
                "reproduced {}: identical report (trace {})",
                parsed.bundle, manifest.trace
            );
            ExitCode::SUCCESS
        }
        Ok(ReproResult::Verify(manifest, VerifyReproOutcome::Diverged { recorded, actual })) => {
            eprintln!(
                "xenon repro: {} diverged from its recorded report (trace {})\n  recorded: {recorded:?}\n  actual:   {actual:?}",
                parsed.bundle, manifest.trace
            );
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("xenon repro: {e}");
            ExitCode::from(2)
        }
    }
}
