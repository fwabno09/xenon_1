//! Reading a query: its kind, its options, pagination, and the errors a
//! malformed one gets.

use super::SUPPORTED_KINDS;
use crate::error::{json_string, XnCode, XnError};
use crate::json::{parse_string, skip_container, skip_value, skip_ws};

/// `{"supported":["document","slide",...]}` — API-REQ-4/5's own required
/// error-detail shape ("unknown kinds return `E_QUERY` with the supported
/// list in the error detail").
fn supported_kinds_detail_json() -> String {
    let items: Vec<String> = SUPPORTED_KINDS.iter().map(|k| json_string(k)).collect();
    format!("{{\"supported\":[{}]}}", items.join(","))
}

/// A caller `query_json` that fails to parse at all, or parses but never
/// names a `"kind"` field — API-REQ-4/5's grammar has no separate code for
/// "malformed request" vs. "unrecognized kind" (the frozen v0.1 catalog,
/// API-REQ-25, has exactly one query-shaped code, `E_QUERY`), so both
/// collapse to the same catalog code with a detail message distinguishing
/// the reason in plain text.
pub(super) fn query_error(reason: &str) -> XnError {
    XnError::with_details(
        XnCode::Query,
        "model_view",
        format!("malformed model_view query_json: {reason}"),
        &supported_kinds_detail_json(),
    )
}

/// A `"kind"` string that parsed fine but names none of
/// [`SUPPORTED_KINDS`] — API-REQ-4/5's literal "unknown kinds return
/// `E_QUERY` with the supported list in the error detail" case.
pub(crate) fn unknown_kind_error(kind: &str) -> XnError {
    XnError::with_details(
        XnCode::Query,
        "model_view",
        format!("unknown model_view query kind {kind:?}"),
        &supported_kinds_detail_json(),
    )
}

/// A `"kind"` string that *is* one of [`SUPPORTED_KINDS`] per the spec
/// text, but that this `Engine` slice does not yet answer (every kind
/// except `"meta"`, `"document"`, and `"diagnostics"`, as of this run).
/// Honesty over silence:
/// the spec's own six-kind grammar is real and the string was recognized as
/// belonging to it — this is not the same failure as a typo'd or made-up
/// kind string, even though the frozen v0.1 catalog has no separate code to
/// say so (no `E_NOT_IMPLEMENTED` exists, and inventing one would violate
/// API-REQ-25's "frozen at v0.1, additive after" — the catalog's fifteen
/// non-`XN_OK` codes are exactly the fifteen the spec text lists, no more).
/// The detail's `message` field is where the distinction actually lives.
pub(crate) fn not_yet_implemented_error(kind: &str) -> XnError {
    XnError::with_details(
        XnCode::Query,
        "model_view",
        format!(
            "model_view query kind {kind:?} is a recognized SPEC-07 query kind, \
             not yet implemented by this Engine slice"
        ),
        &supported_kinds_detail_json(),
    )
}

// v1.9 `xenon inspect --paginate` / CLI-REQ-8)

/// The `offset`/`limit` pagination pair every list-shaped `model_view`
/// response shares (spec07.tex API-REQ-4/5: "pagination \{offset, limit\}
/// -> \{items, total\} on list-shaped responses" — `offset`/`limit` are
/// siblings of `"kind"` in the query envelope, not nested inside any one
/// kind's own filters, so they are parsed once, the same way, for every
/// list kind, not re-derived per kind). App L C.6.2's own list-kind rule
/// ("list kinds return `{items,total,offset,limit}`") and App L C.14's
/// poll-point map (which classifies `model_view`'s kinds as "per page
/// item batch (list kinds), single check (scalar kinds)") agree on which
/// kinds these are: as of this `Engine` slice, `"diagnostics"` (its
/// `items`) and `"document"` (its `parts`) — see [`parse_diagnostics_filter`](super::diagnostics::parse_diagnostics_filter)
/// and [`crate::engine::Engine::model_view_document`] for the two real
/// callers of [`parse_list_pagination`] below.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ListPagination {
    /// 0-based start index into the (post-filter, for kinds that filter)
    /// item list; defaults to `0` when absent. Clamping to the real
    /// `total` is each *caller's* job (this struct only parses the raw
    /// field — it never sees the item count needed to clamp), same
    /// division of labor [`DiagnosticsFilter::offset`](super::diagnostics::DiagnosticsFilter::offset) already had before
    /// this struct existed.
    pub(crate) offset: usize,
    /// `None` when the caller supplied no `"limit"` at all — distinct
    /// from `Some(0)`, a caller that explicitly asked for zero items (a
    /// valid "just tell me the total" request). See
    /// [`crate::engine::Engine::model_view_diagnostics`]'s own doc
    /// comment for what a response's echoed `"limit"` field reports in
    /// the `None` case.
    pub(crate) limit: Option<usize>,
}

/// Parse the shared [`ListPagination`] envelope fields out of
/// `query_json`. Both fields are optional; a present-but-wrong-shaped
/// field (non-integer, negative) is a caller mistake surfaced as
/// `E_QUERY` — the same "unknown ... params" reading of App L C.6.2's
/// error list [`query_error`]'s own doc comment already gives a
/// malformed/unrecognized field, never a value silently coerced into
/// range (a negative `"offset"`/`"limit"` is reported, not clamped to
/// `0` — clamping only ever applies to a well-formed value that is
/// merely *past the end*, per [`ListPagination::offset`]'s own doc
/// comment).
///
/// Extracted here, verbatim (identical validation, identical two error
/// message strings), from what used to be `parse_diagnostics_filter`'s
/// own inline `offset`/`limit` block, when `"document"` became this
/// parser's second caller — one implementation now, not two hand-kept
/// copies that could silently diverge on what a well-formed `offset`/
/// `limit` is (this codebase's standing "second, driftable copy"
/// concern, e.g. [`extract_top_level_kind`]'s own doc comment states the
/// identical reasoning one layer down, for `"kind"` instead of
/// `offset`/`limit`).
pub(crate) fn parse_list_pagination(query_json: &str) -> Result<ListPagination, XnError> {
    let offset =
        match extract_top_level_integer(query_json, "offset").map_err(|r| query_error(&r))? {
            None => 0,
            Some(n) => usize::try_from(n).map_err(|_| {
                query_error(&format!(
                    "\"offset\" must be a non-negative integer, got {n}"
                ))
            })?,
        };

    let limit = match extract_top_level_integer(query_json, "limit").map_err(|r| query_error(&r))? {
        None => None,
        Some(n) => Some(usize::try_from(n).map_err(|_| {
            query_error(&format!(
                "\"limit\" must be a non-negative integer, got {n}"
            ))
        })?),
    };

    Ok(ListPagination { offset, limit })
}

/// Parse `json` as a top-level JSON object and return the **raw source
/// text** of its field named `key`, if any (`Ok(None)` when the object
/// parses but has no such key at all). Every other field's value is
/// skipped structurally via [`skip_value`], which is what lets both
/// callers tolerate arbitrary fields they do not understand (API-REQ-28's
/// "Unknown JSON option fields are ignored" forward-compatibility rule).
/// The returned slice is the value's own bytes exactly as the caller wrote
/// them (`"meta"` *including* its quotes, `256`, `{"a":1}`), leaving the
/// typed interpretation to the caller — [`extract_top_level_kind`] wants a
/// JSON string, [`extract_top_level_integer`] wants a JSON integer, and
/// neither has to teach this walker about the other's type.
///
/// **Duplicate keys: last one wins** — this project's own standing
/// test-coverage rule calls out "overwriting an already-populated value" as
/// a real, previously-missed bug class, so this function's own loop
/// deliberately *keeps assigning* on every match rather than
/// short-circuiting on the first hit (a `if found.is_none() { … }` guard
/// would silently prefer the *first* key instead and this project has no
/// documented reason to prefer first-over-last for repeated JSON object
/// keys — "last write wins" is the behavior every mainstream JSON decoder
/// this ecosystem's callers are likely to have used already converges on,
/// so it is the least surprising choice here too). **Because the walker
/// now skips every occurrence structurally and only *then* types the
/// surviving one, last-wins holds even when the losing duplicate has a
/// different JSON type** (`{"kind":5,"kind":"meta"}` answers `"meta"`);
/// a previous, `kind`-specialized loop typed each occurrence as it went
/// and so rejected that input outright, contradicting the very rule its own
/// doc comment stated. Any content after the top-level object's closing `}`
/// besides trailing whitespace is an error — being strict here catches
/// caller mistakes (a stray trailing comma, a second top-level value)
/// rather than silently ignoring them.
pub(crate) fn extract_top_level_raw(json: &str, key: &str) -> Result<Option<String>, String> {
    let chars: Vec<char> = json.chars().collect();
    let mut i = skip_ws(&chars, 0);
    if chars.get(i) != Some(&'{') {
        return Err("expected a top-level JSON object".to_string());
    }
    i = skip_ws(&chars, i + 1);
    let mut found: Option<String> = None;
    if chars.get(i) != Some(&'}') {
        loop {
            i = skip_ws(&chars, i);
            let (k, next) = parse_string(&chars, i)?;
            i = skip_ws(&chars, next);
            if chars.get(i) != Some(&':') {
                return Err("expected ':' after an object key".to_string());
            }
            let value_start = skip_ws(&chars, i + 1);
            let value_end = skip_value(&chars, value_start)?;
            if k == key {
                // last-wins: see doc comment above.
                found = Some(chars[value_start..value_end].iter().collect());
            }
            i = skip_ws(&chars, value_end);
            match chars.get(i) {
                Some(',') => {
                    i += 1;
                }
                Some('}') => {
                    i += 1;
                    break;
                }
                _ => return Err("expected ',' or '}' in the top-level object".to_string()),
            }
        }
    } else {
        i += 1;
    }
    let end = skip_ws(&chars, i);
    if end != chars.len() {
        return Err("trailing content after the top-level object".to_string());
    }
    Ok(found)
}

/// [`extract_top_level_raw`] for the one field API-REQ-4/5's query
/// envelope names, typed as the JSON string the grammar requires
/// (`Ok(None)` when the object parses but has no `"kind"` key at all; an
/// `Err` when it is present but is not a string).
pub(crate) fn extract_top_level_kind(query_json: &str) -> Result<Option<String>, String> {
    match extract_top_level_raw(query_json, "kind")? {
        None => Ok(None),
        Some(raw) => {
            let raw_chars: Vec<char> = raw.chars().collect();
            parse_string(&raw_chars, 0)
                .map(|(value, _)| Some(value))
                .map_err(|_| "\"kind\" must be a JSON string".to_string())
        }
    }
}

/// [`extract_top_level_raw`], generalized from [`extract_top_level_kind`]
/// to an arbitrary field name — the shape the `"diagnostics"` query kind's
/// own `class`/`min_severity` filter fields need (App L C.6.2:
/// `diagnostics{slide?, class?, min_severity?}`), and that `extract_top_
/// level_kind` could itself have been expressed in terms of; left as two
/// separate functions rather than folding `extract_top_level_kind` into a
/// one-line wrapper around this one so `extract_top_level_kind`'s own
/// error message (`"\"kind\" must be a JSON string"`, asserted verbatim by
/// this module's own tests) stays exactly as it already was rather than
/// picking up this function's more generic, key-parameterized wording.
pub(crate) fn extract_top_level_string(json: &str, key: &str) -> Result<Option<String>, String> {
    match extract_top_level_raw(json, key)? {
        None => Ok(None),
        Some(raw) => {
            let raw_chars: Vec<char> = raw.chars().collect();
            parse_string(&raw_chars, 0)
                .map(|(value, _)| Some(value))
                .map_err(|_| format!("field {key:?} must be a JSON string"))
        }
    }
}

/// [`extract_top_level_raw`] typed as a JSON **integer** — the shape
/// [`crate::engine::Engine::thumbnail_png`]'s `max_edge` option needs
/// (SPEC-05 RN-REQ-8's "`max_edge` $\le$ 0 is `E_INVALID_ARG`" is the
/// *caller's* check, deliberately not this function's: a `0` or `-1` that
/// really is in the JSON must reach the caller as a value so the caller can
/// produce that specific catalog error, rather than being flattened into a
/// generic parse failure here).
///
/// Only the integer subset of JSON numbers is accepted. `1.9`, `1e3`,
/// `"256"`, `true`, `null`, `[256]` and `{"px":256}` are all rejected, even
/// though [`skip_value`] happily walks past every one of them structurally
/// — a pixel count is a count, and silently truncating `1.9` to `1` (or
/// coercing a stringly-typed `"256"`) is exactly the sort of quiet
/// reinterpretation API-REQ-28's "every argument validated pre-dispatch"
/// rule exists to prevent. Out-of-`i64` values are rejected by the same
/// step, so no caller-supplied digit string can reach the render-scale
/// arithmetic as a wrapped or saturated number.
///
/// **One check, not two.** An earlier draft validated the sign-and-digits
/// shape by hand *before* calling [`str::parse`]. Sabotaging that check
/// away left every test in this module green, which is the definition of
/// dead code: `str::parse::<i64>` already rejects every non-integer form
/// [`skip_value`] can hand us. (`parse` additionally accepts a leading `+`,
/// which `skip_value` itself rejects one step earlier — RFC 8259 has no
/// `+` in its number grammar — so the laxer parser cannot widen what
/// reaches here.) The one deliberate leniency: `skip_value`'s number
/// scanner does not enforce JSON's no-leading-zero rule, so `0256` parses
/// as `256`.
pub(crate) fn extract_top_level_integer(json: &str, key: &str) -> Result<Option<i64>, String> {
    let Some(raw) = extract_top_level_raw(json, key)? else {
        return Ok(None);
    };
    raw.parse::<i64>()
        .map(Some)
        .map_err(|_| format!("field {key:?} must be a JSON integer within i64, got {raw}"))
}

/// Structurally validate an API-REQ-28 options envelope: `opts_json` must
/// be exactly one well-formed JSON object, optionally surrounded by
/// insignificant whitespace, and nothing else. Every field *inside* it is
/// skipped, never inspected — API-REQ-28's own forward-compatibility rule
/// ("Unknown JSON option fields are ignored") makes an options object this
/// engine slice does not understand a non-event, while a caller that
/// passed something that is not an options object at all (a bare string, a
/// truncated object, two top-level values) has made a real, reportable
/// mistake that App. L C.6.4 assigns `E_INVALID_ARG`.
///
/// Uses [`crate::json`]'s shared scanner (`skip_container`/`skip_value`/
/// `parse_string`) — the only one in this workspace. A second,
/// separately-written copy next to its other caller would be a second home
/// for the same string-escape and nesting bugs — the exact trap
/// `skips_a_string_value_containing_braces_and_an_escaped_quote_without_confusion`
/// below exists to pin. This does not make the scanner a general-purpose
/// JSON library (see this module's own doc comment): nothing is
/// materialized, and the function answers exactly one yes/no question
/// about the input's outermost shape.
pub(crate) fn validate_options_object(opts_json: &str) -> Result<(), String> {
    let chars: Vec<char> = opts_json.chars().collect();
    let start = skip_ws(&chars, 0);
    if chars.get(start) != Some(&'{') {
        return Err("opts_json must be a JSON object".to_string());
    }
    let end = skip_ws(&chars, skip_container(&chars, start, '{', '}')?);
    if end != chars.len() {
        return Err("trailing content after the top-level options object".to_string());
    }
    Ok(())
}

/// [`extract_top_level_kind`], mapped to the [`XnError`] the caller-facing
/// [`crate::engine::Engine::model_view`] needs: a missing `"kind"` field
/// gets the same treatment as a parse failure (both are "this request does
/// not name a query kind"), per [`query_error`]'s own doc comment.
pub(crate) fn parse_query_kind(query_json: &str) -> Result<String, XnError> {
    match extract_top_level_kind(query_json) {
        Ok(Some(kind)) => Ok(kind),
        Ok(None) => Err(query_error("query_json has no \"kind\" field")),
        Err(reason) => Err(query_error(&reason)),
    }
}
