//! `xenon inspect`, one page or all of them.

use super::shared::{
    emit_json_error_record, json_escape_string, open_engine_for, read_input_bytes,
    xn_error_exit_code,
};
use super::USAGE;
use std::process::ExitCode;
use xenon_core::engine::Engine;
use xenon_core::inspect::{
    inspect_view, model_view_query_kind, model_view_response_total, PAGINATED_MODEL_VIEW_KINDS,
};

struct InspectArgs {
    file: String,
    json: bool,
    /// `--kind K` (SPEC-11 v1.9 EXPANSION: `--query JSON | --kind K ...`).
    /// `Some` switches `run_inspect` to the `Engine::model_view`
    /// passthrough; mutually exclusive with `query`, enforced below.
    kind: Option<String>,
    /// `--query JSON` -- the other half of the same alternative; the
    /// caller's raw JSON, kept as typed (not parsed here at all).
    query: Option<String>,
    /// `--paginate` -- switches the `--kind`/`--query` passthrough from
    /// printing one JSON document to streaming NDJSON pages
    /// ([`run_inspect_paginate`]). A bare flag, no value; requires `kind`
    /// or `query` to also be present and to name a list-shaped kind
    /// (checked in `run_inspect`, not here -- see this module's own
    /// top-of-file doc comment for why that check needs the resolved
    /// `query_json`, which this function alone cannot produce for the
    /// `--query` case without a real JSON parse).
    paginate: bool,
}

/// Hand-rolled flag parsing, same value-taking-flag shape
/// `parse_timeline_args`/`parse_schema_args` already use (an indexed
/// `while` loop, since `--kind`/`--query` each consume a second `args[]`
/// slot `parse_open_args`'s simpler `for` loop never needed).
fn parse_inspect_args(args: &[String]) -> Result<InspectArgs, String> {
    let mut file: Option<String> = None;
    let mut json = false;
    let mut kind: Option<String> = None;
    let mut query: Option<String> = None;
    let mut paginate = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--paginate" => paginate = true,
            "--kind" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--kind requires a value".to_string())?;
                kind = Some(v.clone());
            }
            "--query" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--query requires a value".to_string())?;
                query = Some(v.clone());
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
    if kind.is_some() && query.is_some() {
        // SPEC-11's own grammar line spells this as an alternative
        // (`--query JSON | --kind K ...`), not a combinable pair.
        return Err(
            "--kind and --query are mutually exclusive (SPEC-11: `--query JSON | --kind K`)"
                .to_string(),
        );
    }
    Ok(InspectArgs {
        file,
        json,
        kind,
        query,
        paginate,
    })
}

/// The `query_json` this invocation's `--kind`/`--query` flags resolve to,
/// or `None` when neither was given -- [`run_inspect`]'s own cue to fall
/// back to the pre-existing fixed slide/master/notes-master view instead
/// of the `Engine::model_view` passthrough. `--kind K` becomes the
/// one-field envelope `{"kind":K}` (escaped through the same
/// [`json_escape_string`] `run_inspect`'s own fixed-view JSON already
/// uses); `--query JSON` passes through verbatim, unparsed and
/// unvalidated here -- `Engine::model_view` is the sole validator for
/// both, so this function never needs to know the six-kind list itself.
fn inspect_query_json(parsed: &InspectArgs) -> Option<String> {
    match (&parsed.kind, &parsed.query) {
        (Some(kind), None) => Some(format!("{{\"kind\":\"{}\"}}", json_escape_string(kind))),
        (None, Some(query)) => Some(query.clone()),
        (None, None) => None,
        // Unreachable: `parse_inspect_args` already rejects this combination.
        (Some(_), Some(_)) => unreachable!("--kind and --query are mutually exclusive"),
    }
}

/// `xenon inspect FILE [--json]` / `xenon inspect FILE [--query JSON |
/// --kind K] [--paginate]` (SPEC-11 v1.9 expansion's own command reference
/// row) -- see [`xenon_core::inspect`]'s own module doc comment and this
/// module's own top-of-file doc comment (the original gap note, the entry
/// closing it for `--kind`/`--query`, and the later entry closing it for
/// `--paginate`) for the exact scope this covers and does not. Exit codes:
/// 0 (opens cleanly / `model_view` answered / paginated stream completed
/// with every page fetched), 1 is never used by this command (no
/// findings/threshold concept applies to a read-only view), 2
/// (`Package::open` failed, or -- `--kind`/`--query`/`--paginate` only --
/// `Engine::model_view` itself returned `E_QUERY` at any point, including
/// mid-stream under `--paginate`; both are `E_*`-named engine findings), 3
/// (usage: missing/extra args, unrecognized flag, `--kind`/`--query` both
/// given, or -- `--paginate` only -- neither `--kind` nor `--query` given,
/// or the resolved kind is not list-shaped, [`PAGINATED_MODEL_VIEW_KINDS`]),
/// 4 (the input file itself could not be read -- the identical
/// v1.9-exit-code-matrix precedent `run_open`'s own doc comment already
/// applies).
pub(super) fn run_inspect(args: &[String]) -> ExitCode {
    let parsed = match parse_inspect_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon inspect: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    // `--paginate`: dispatched before the ordinary `--kind`/`--query`
    // passthrough below (returns from this branch unconditionally, same
    // "handled here, does not fall through" shape that passthrough
    // itself already has beneath the fixed-view path) -- see this
    // module's own top-of-file doc comment for the two judgment calls
    // this branch encodes (which kinds are eligible, and why the check
    // happens before any file is opened).
    if parsed.paginate {
        return run_inspect_paginate_command(&parsed);
    }

    // SPEC-11 v1.9 EXPANSION's `--query JSON | --kind K` alternative: a
    // thin `Engine::model_view` passthrough, dispatched here and returned
    // from before this function's own pre-existing fixed-view code path
    // below -- which stays byte-for-byte unchanged beneath this branch, so
    // today's no-flag behavior cannot regress.
    if let Some(query_json) = inspect_query_json(&parsed) {
        let bytes = match read_input_bytes(&parsed.file) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("xenon inspect: cannot read {:?}: {e}", parsed.file);
                return ExitCode::from(4);
            }
        };
        let mut engine = match open_engine_for(&bytes) {
            Ok(e) => e,
            Err(e) => {
                let code = xn_error_exit_code(&e);
                emit_json_error_record(parsed.json, e.record());
                eprintln!("xenon inspect: {e}");
                return ExitCode::from(code);
            }
        };
        return match engine.model_view(&query_json) {
            Ok(doc) => {
                // Verbatim engine JSON, one document, nothing else
                // (CLI-REQ-3/8) -- same "no separate human form exists"
                // posture `run_timeline`/`run_schema` already take for
                // their own single-shape outputs; unconditional on
                // `parsed.json`, for the same reason.
                println!("{doc}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                let code = xn_error_exit_code(&e);
                eprintln!("xenon inspect: {e}");
                ExitCode::from(code)
            }
        };
    }

    let bytes = match read_input_bytes(&parsed.file) {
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
            // as `run_open`'s own identical handling -- including the
            // `--json` error-0.1 record now closing the identical gap
            // `run_open` itself just closed.
            emit_json_error_record(parsed.json, &e.record());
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

/// `xenon inspect --paginate`'s internal page size (items per `model_view`
/// call / per `"page"` NDJSON frame) -- one CLI-owned constant, not a
/// user-facing flag (SPEC-11's own grammar line names no such flag, only
/// `[--paginate]`, a bare switch).
///
/// **The design decision this module's own top-of-file doc comment names
/// and this constant is the concrete answer to.** App L C.14's poll-point
/// map names `model_view`'s own granularity for list kinds as "per page
/// item batch" -- i.e. in this spec's own vocabulary, "a page" *is* the
/// unit `model_view` would poll a cancellation token at, if one were
/// threaded through it (`crate::cancel`'s module doc comment: `model_view`
/// polls nothing today, an honestly-scoped gap, not a mechanism this run
/// invents). Choosing a page size therefore doubles as choosing that
/// granularity ahead of any future wiring, which argues for *smaller*
/// pages -- each one bounded, fast to serialize, and (per C.14's own
/// worst-case-bound argument for other operations) individually cheap
/// regardless of how large the full deck's item count is. `10` is picked
/// as a conservative, round default in that spirit: small enough that no
/// single `model_view` call or NDJSON line is ever large just because the
/// underlying list is, large enough to avoid degenerate one-item-per-line
/// overhead for a realistic deck's diagnostics or part inventory. It is
/// not tuned to any one test fixture's item count (`minimal.pptx`'s real
/// 11-part inventory splitting into a 10-item and a 1-item page under this
/// default is a consequence of that fixture's own real part count, useful
/// for this crate's own integration tests, not the reason `10` was
/// chosen).
const INSPECT_PAGE_SIZE: usize = 10;

/// `--paginate`'s own pre-flight usage checks (SPEC-11's grammar names
/// `--paginate` as compatible with either half of `--query JSON | --kind
/// K`, so this accepts both, exactly like `inspect_query_json` does for
/// the non-paginated passthrough) plus the real file-open, kept out of
/// [`run_inspect`] itself only to keep that function's own top-level
/// branch structure flat. Everything checked here happens **before any
/// file is opened** -- both because these are genuine usage mistakes
/// (SPEC-11's exit-code matrix slot 3, the same "checked before any I/O"
/// posture `parse_inspect_args`'s own `--kind`/`--query` mutual-exclusion
/// check already has), and because once real NDJSON output starts
/// (`start`, [`run_inspect_paginate`]) there is no way to retract it and
/// report a usage error instead.
///
/// # Errors / exit codes
/// 3 when `--paginate` was given with neither `--kind` nor `--query` (no
/// kind to page over at all -- the fixed default view has no `model_view`
/// shape, pagination-or-not), or when the resolved kind is not one of
/// [`PAGINATED_MODEL_VIEW_KINDS`] (this module's own top-of-file doc
/// comment states why that is a usage error, not an engine query
/// forwarded and left to fail). A malformed `--query` envelope maps
/// through [`xn_error_exit_code`] like every other engine-shaped error in
/// this file (in practice always `E_QUERY`, exit 2) -- it is the same
/// malformed-request problem `Engine::model_view` itself would report had
/// `--paginate` been omitted, not a new usage-error case invented for
/// this flag. 4 when the file itself cannot be read; 2 when
/// `Package::open` fails.
fn run_inspect_paginate_command(parsed: &InspectArgs) -> ExitCode {
    let Some(query_json) = inspect_query_json(parsed) else {
        eprintln!(
            "xenon inspect: --paginate requires --kind K or --query JSON (SPEC-11: \
             `xenon inspect FILE [--query JSON | --kind K ...] [--paginate]`)\n{USAGE}"
        );
        return ExitCode::from(3);
    };

    let kind = match model_view_query_kind(&query_json) {
        Ok(k) => k,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            eprintln!("xenon inspect: {e}");
            return ExitCode::from(code);
        }
    };
    if !PAGINATED_MODEL_VIEW_KINDS.contains(&kind.as_str()) {
        eprintln!(
            "xenon inspect: --paginate only supports list-shaped model_view kinds ({}); \
             {kind:?} is not one of them (App L C.14: \"model_view: per page item batch \
             (list kinds), single check (scalar kinds)\")\n{USAGE}",
            PAGINATED_MODEL_VIEW_KINDS.join(", "),
        );
        return ExitCode::from(3);
    }

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon inspect: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };
    let mut engine = match open_engine_for(&bytes) {
        Ok(e) => e,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            // Package-open failure happens before any NDJSON `start`
            // frame -- ordinary single-document error handling, same as
            // the non-paginated `--kind`/`--query` passthrough's own
            // identical branch a few lines up, not a streaming-mode
            // error frame (there is no stream to be "mid" of yet).
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon inspect: {e}");
            return ExitCode::from(code);
        }
    };

    run_inspect_paginate(&mut engine, &kind, &query_json)
}

/// Inject this page's `offset`/`limit` into an already-resolved
/// `query_json` envelope, overriding any `offset`/`limit` it already
/// carries while leaving every other field -- including kind-specific
/// filters like `"diagnostics"`' own `min_severity`, which a real
/// `--query --paginate` caller may have supplied -- exactly as written.
///
/// **Why textual splice, not a JSON merge.** `query_json` is known
/// well-formed here (the caller already ran it through
/// [`xenon_core::inspect::model_view_query_kind`] successfully, which
/// only returns `Ok` for exactly one well-formed top-level JSON object
/// with nothing trailing it) -- so its trimmed form ends in exactly one
/// `}`, unambiguously. Appending `,"offset":O,"limit":L` immediately
/// before that closing brace produces a second, *later* `"offset"`/
/// `"limit"` occurrence if the caller's own JSON already had one; the
/// engine's own query-envelope reader
/// (`xenon_core::model_view::extract_top_level_raw`'s documented
/// last-wins duplicate-key rule) resolves that in favor of this
/// injected, later pair, so this page's own values always win without
/// this function needing to find and remove any pre-existing occurrence
/// itself -- one guaranteed-safe append, not a second JSON parser.
///
/// # Panics
/// If `query_json` does not end (after trailing whitespace) in `}` --
/// unreachable from [`run_inspect_paginate_command`]'s own call site,
/// which only ever calls this after [`xenon_core::inspect::
/// model_view_query_kind`] already proved that invariant.
fn inject_pagination(query_json: &str, offset: usize, limit: usize) -> String {
    let trimmed = query_json.trim_end();
    assert!(
        trimmed.ends_with('}'),
        "inject_pagination: query_json must already be a well-formed JSON object \
         (caller must validate via model_view_query_kind first): {query_json:?}"
    );
    let body = &trimmed[..trimmed.len() - 1];
    format!("{body},\"offset\":{offset},\"limit\":{limit}}}")
}

/// The real `--paginate` page loop: repeated [`Engine::model_view`] calls
/// over `base_query_json` (already known well-formed and to name a
/// [`PAGINATED_MODEL_VIEW_KINDS`] `kind`, both checked by
/// [`run_inspect_paginate_command`] before this is ever called), each
/// page's `offset` advanced by [`INSPECT_PAGE_SIZE`], printed as one
/// NDJSON frame per line (App L C.12's framing rule, restated in this
/// spec's own "Self-contained machine-output contract" section): a
/// `"start"` frame first, one `"page"` frame per successful `model_view`
/// call (verbatim engine JSON nested under `"data"` -- CLI-REQ-3's
/// "engine JSON verbatim" discipline extended to a streaming frame,
/// exactly the way C.12's own render example nests an `error-0.1` record
/// under `slide_error`'s own `"error"` field), and a `"done"` frame last,
/// exactly once, whose `"exit"` field is always the same code this
/// function itself returns (C.12: "`done.exit` equal to the process exit
/// code, pipelines can act before process teardown").
///
/// **Always at least one page, even for an empty result set.** The first
/// `model_view` call happens unconditionally; a `total:0` response (e.g.
/// `"diagnostics"` before any `verify` call on this same `Engine` --
/// `Engine::model_view_diagnostics`'s own doc comment) still gets one
/// `"page"` frame reporting that emptily, not zero page frames left for a
/// consumer to infer from their absence.
///
/// **A `model_view` error at any page (including the first) ends the
/// stream honestly, not silently.** Pagination here is a strictly
/// sequential walk over contiguous, caller-controlled `offset` values
/// into a real, already-open `Engine` -- unlike `render --all`'s
/// independent per-slide attempts, one page failing gives no reason to
/// expect a later page would succeed, so this does not attempt to
/// "continue past" a failure the way that command's own `--fail-fast`
/// paragraph describes for itself. Instead: one `"page_error"` frame
/// (the real `error-0.1` record nested under `"error"`, C.12's own
/// `slide_error` shape generalized) immediately followed by `"done"`,
/// both before this function returns.
fn run_inspect_paginate(engine: &mut Engine, kind: &str, base_query_json: &str) -> ExitCode {
    println!(
        "{{\"event\":\"start\",\"command\":\"inspect\",\"kind\":\"{}\"}}",
        json_escape_string(kind)
    );

    let mut offset = 0usize;
    let mut page_index: u64 = 0;
    loop {
        let page_query = inject_pagination(base_query_json, offset, INSPECT_PAGE_SIZE);
        match engine.model_view(&page_query) {
            Ok(doc) => {
                println!("{{\"event\":\"page\",\"index\":{page_index},\"data\":{doc}}}");
                page_index += 1;
                let Some(total) = model_view_response_total(&doc) else {
                    // Unreachable for a real `PAGINATED_MODEL_VIEW_KINDS`
                    // response (both always carry a "total" field, see
                    // `model_view_response_total`'s own doc comment) --
                    // treated as "no more pages" rather than looping
                    // forever or panicking on an internal-contract
                    // violation this function did not itself cause.
                    break;
                };
                offset += INSPECT_PAGE_SIZE;
                if offset >= total {
                    break;
                }
            }
            Err(e) => {
                let code = xn_error_exit_code(&e);
                println!(
                    "{{\"event\":\"page_error\",\"index\":{page_index},\"error\":{}}}",
                    e.record()
                );
                println!("{{\"event\":\"done\",\"pages\":{page_index},\"exit\":{code}}}");
                eprintln!("xenon inspect: {e}");
                return ExitCode::from(code);
            }
        }
    }

    println!("{{\"event\":\"done\",\"pages\":{page_index},\"exit\":0}}");
    ExitCode::SUCCESS
}
