//! SPEC-07 §"The read / tool-call API" (API-REQ-4/5): the query grammar
//! *and* the response bodies for [`crate::engine::Engine::model_view`].
//!
//! **The query envelope** is a hand-rolled (no `serde_json` — none exists
//! anywhere in this workspace yet, `crate::error`'s own doc comment says
//! the same) recursive-descent parse, extracting exactly the fields
//! API-REQ-4/5's own grammar names — the `"kind"` selector ("`model_view`
//! query kinds v0.1: `document`, `slide` {index}, `shape` {object_id},
//! `text` {object_id}, `diagnostics` {filters}, `fonts`, and the read-only
//! `meta` kind ... unknown kinds return `E_QUERY` with the supported list
//! in the error detail"), the two parameter fields those kinds take
//! (`index`, `object_id`), and the `{offset, limit}` pagination pair the
//! same requirement puts on "list-shaped responses". Every *other* field a
//! caller sends is skipped structurally, never rejected (API-REQ-28's
//! "Unknown JSON option fields are ignored" forward-compatibility rule).
//!
//! **Which of the six named kinds actually answer, as of this run**:
//! `meta` (versions + slide size; a prior round), and now `document`,
//! `slide`, `shape`, and `text` — every one of them backed end-to-end by
//! capability that already existed in this workspace before this run
//! (`crate::presentation::typed_slide_order`'s resolved slide/layout
//! object graph; `xenon_model::lift::lift_part`'s typed shape tree;
//! `xenon_layout::geometry::resolve_shape_rects`' LR-A6 rect resolution;
//! `xenon_model::object_id::ObjectId`'s SPEC-01 §5.1 derivations). Nothing
//! below computes a fact this engine could not already compute.
//!
//! **`diagnostics` and `fonts` stay a typed, honest `E_QUERY`**
//! ([`not_yet_implemented_error`]) — deliberately, not for lack of room:
//!
//! * `diagnostics` {filters}: a SPEC-06 [`crate::verify::verify_document`]
//!   report does exist, but its own module doc comment states plainly that
//!   7 of the 9 v0.1 detector classes are unimplemented and every oracle
//!   reports `not_run`. A `diagnostics` response assembled from it would
//!   be a *systematically* short list that a caller cannot tell apart from
//!   a genuinely clean document — the exact "null is never readable as
//!   zero loss" failure API-REQ-17 forbids for `loss_summary`, reproduced
//!   one query kind over. The `{filters}` grammar has no definition
//!   anywhere in `specs/` either (Appendix F, the cited authority for
//!   ModelView schemas, is not part of this repo's spec set — verified by
//!   grepping every `spec*.tex` for it: three citations, no document), so
//!   there is nothing to implement the filter half *against*.
//! * `fonts`: [`crate::fonts::FontSet`] is real, but
//!   [`crate::fonts::FontSet::default_engine_only`] is a *constant* — the
//!   same sixteen bundled Croscore faces for every document, because no
//!   `p:embeddedFont` ingestion exists anywhere in this workspace yet
//!   (`crate::fonts`' own module doc comment says so) and nothing reads a
//!   run's authored typeface into a resolution request either. Emitting it
//!   under a *document* query would dress an engine build constant up as a
//!   fact about the caller's file.
//!
//! **Deliberately not a general-purpose JSON library.** The parser below
//! (`skip_value`/`skip_container`) walks arbitrarily nested
//! objects/arrays/strings/numbers/literals correctly, but never
//! *materializes* a general JSON value type: the four known scalar fields
//! are parsed into Rust values and everything else is skipped by *bytes*.
//! The response side is the same posture in the other direction —
//! `format!` against [`crate::error::json_string`]'s escaper, with field
//! order pinned by exact-string tests rather than by a serializer's key
//! ordering guarantee (the identical posture `crate::error::XnError::
//! record`'s own field-order tests already established).

use xenon_layout::geometry::{resolve_shape_rects, ResolvedRect};
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{LiftedPart, RunKind, ShapeNode, ShapeTree};
use xenon_xml::guard::XmlLimits;

use crate::error::{json_string, XnCode, XnError};
use crate::presentation::typed_slide_order;
use crate::render::slide_part_names;

/// Every `model_view` response carries a `modelview_version`
/// (API-REQ-4/5). One constant, so a new kind can never disagree with an
/// old one about which schema version it is answering under.
pub(crate) const MODELVIEW_VERSION: &str = "0.1";

/// API-REQ-4/5's own six-kinds-plus-`meta` list, spec order (the spec
/// text's own enumeration order: "`document`, `slide` ..., `shape` ...,
/// `text` ..., `diagnostics` ..., `fonts`, and the read-only `meta` kind").
/// Used both to build the `E_QUERY` detail's `"supported"` array and to
/// distinguish "recognized SPEC-07 kind, not yet implemented" from "not a
/// SPEC-07 kind at all" in [`crate::engine::Engine::model_view`].
pub(crate) const SUPPORTED_KINDS: &[&str] = &[
    "document",
    "slide",
    "shape",
    "text",
    "diagnostics",
    "fonts",
    "meta",
];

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
fn query_error(reason: &str) -> XnError {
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
/// text, but that this `Engine` slice does not yet answer — as of this
/// run exactly two of them, `"diagnostics"` and `"fonts"`, each for the
/// specific reason this module's own top-of-file doc comment states.
/// Honesty over silence: the spec's own six-
/// kind grammar is real and the string was recognized as belonging to it —
/// this is not the same failure as a typo'd or made-up kind string, even
/// though the frozen v0.1 catalog has no separate code to say so (no
/// `E_NOT_IMPLEMENTED` exists, and inventing one would violate API-REQ-25's
/// "frozen at v0.1, additive after" — the catalog's fifteen non-`XN_OK`
/// codes are exactly the fifteen the spec text lists, no more). The
/// detail's `message` field is where the distinction actually lives.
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

/// Skip ASCII JSON whitespace (space, tab, CR, LF — the exact four bytes
/// the JSON grammar, RFC 8259 §2, names as insignificant whitespace).
fn skip_ws(chars: &[char], mut i: usize) -> usize {
    while matches!(chars.get(i), Some(' ' | '\t' | '\r' | '\n')) {
        i += 1;
    }
    i
}

/// Parse a JSON string starting at `chars[i] == '"'`. Returns the
/// unescaped value and the index just past the closing quote. Handles the
/// full RFC 8259 escape set (`\" \\ \/ \b \f \n \r \t \uXXXX`) — deliberately
/// *not* surrogate-pair aware for `\uD800`-`\uDFFF` (a lone/paired
/// surrogate escape is rejected via [`char::from_u32`] returning `None`):
/// none of the six real query kinds' own grammar (App. L C.2) has any
/// documented need for astral-plane characters in a `"kind"` string, and a
/// half-implemented surrogate-pair joiner would be more attack surface than
/// the cases it would fix.
fn parse_string(chars: &[char], i: usize) -> Result<(String, usize), String> {
    if chars.get(i) != Some(&'"') {
        return Err(format!("expected '\"' to start a string at position {i}"));
    }
    let mut j = i + 1;
    let mut out = String::new();
    loop {
        match chars.get(j) {
            None => return Err("unterminated JSON string".to_string()),
            Some('"') => return Ok((out, j + 1)),
            Some('\\') => {
                let esc = *chars
                    .get(j + 1)
                    .ok_or_else(|| "unterminated escape sequence".to_string())?;
                match esc {
                    '"' => {
                        out.push('"');
                        j += 2;
                    }
                    '\\' => {
                        out.push('\\');
                        j += 2;
                    }
                    '/' => {
                        out.push('/');
                        j += 2;
                    }
                    'n' => {
                        out.push('\n');
                        j += 2;
                    }
                    't' => {
                        out.push('\t');
                        j += 2;
                    }
                    'r' => {
                        out.push('\r');
                        j += 2;
                    }
                    'b' => {
                        out.push('\u{8}');
                        j += 2;
                    }
                    'f' => {
                        out.push('\u{c}');
                        j += 2;
                    }
                    'u' => {
                        let hex: String = chars.get(j + 2..j + 6).map_or_else(
                            || Err("truncated \\u escape".to_string()),
                            |cs| Ok(cs.iter().collect()),
                        )?;
                        let cp = u32::from_str_radix(&hex, 16)
                            .map_err(|_| format!("invalid \\u escape hex digits {hex:?}"))?;
                        let ch = char::from_u32(cp)
                            .ok_or_else(|| format!("invalid \\u escape codepoint {cp:#06x}"))?;
                        out.push(ch);
                        j += 6;
                    }
                    other => return Err(format!("unsupported escape sequence \\{other}")),
                }
            }
            Some(&c) => {
                out.push(c);
                j += 1;
            }
        }
    }
}

/// Skip a `true`/`false`/`null` literal, requiring an exact match.
fn skip_literal(chars: &[char], i: usize, lit: &str) -> Result<usize, String> {
    let lit_len = lit.chars().count();
    if chars
        .get(i..i + lit_len)
        .is_some_and(|s| s.iter().copied().eq(lit.chars()))
    {
        Ok(i + lit_len)
    } else {
        Err(format!("expected literal {lit:?}"))
    }
}

/// Skip a JSON number (RFC 8259 §6 grammar, structurally — the digits are
/// never parsed into a Rust numeric type since no caller of this module
/// needs the value, only to skip past it correctly).
fn skip_number(chars: &[char], mut i: usize) -> Result<usize, String> {
    if chars.get(i) == Some(&'-') {
        i += 1;
    }
    let int_start = i;
    while chars.get(i).is_some_and(char::is_ascii_digit) {
        i += 1;
    }
    if i == int_start {
        return Err("invalid number: no integer digits".to_string());
    }
    if chars.get(i) == Some(&'.') {
        i += 1;
        let frac_start = i;
        while chars.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
        if i == frac_start {
            return Err("invalid number: no digits after decimal point".to_string());
        }
    }
    if matches!(chars.get(i), Some('e' | 'E')) {
        i += 1;
        if matches!(chars.get(i), Some('+' | '-')) {
            i += 1;
        }
        let exp_start = i;
        while chars.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
        if i == exp_start {
            return Err("invalid number: no digits in exponent".to_string());
        }
    }
    Ok(i)
}

/// Skip one JSON value of any kind (string/number/`true`/`false`/`null`/
/// object/array), recursively. This is what lets [`extract_top_level_kind`]
/// tolerate arbitrary caller fields it does not itself understand
/// (API-REQ-28's forward-compatibility rule) without needing a full value
/// model — the value's *bytes* are skipped, never built into a Rust value.
fn skip_value(chars: &[char], i: usize) -> Result<usize, String> {
    let i = skip_ws(chars, i);
    match chars.get(i) {
        Some('"') => parse_string(chars, i).map(|(_, next)| next),
        Some('{') => skip_container(chars, i, '{', '}'),
        Some('[') => skip_container(chars, i, '[', ']'),
        Some('t') => skip_literal(chars, i, "true"),
        Some('f') => skip_literal(chars, i, "false"),
        Some('n') => skip_literal(chars, i, "null"),
        Some(c) if *c == '-' || c.is_ascii_digit() => skip_number(chars, i),
        Some(other) => Err(format!(
            "unexpected character {other:?} starting a JSON value"
        )),
        None => Err("unexpected end of input while skipping a JSON value".to_string()),
    }
}

/// Skip a `{...}` or `[...]` container starting at `chars[i] == open`.
/// Object keys are validated as JSON strings but not otherwise inspected —
/// this is a structural skip, not a search (the one field this module
/// searches for, top-level `"kind"`, is handled by
/// [`extract_top_level_kind`] itself, one nesting level up).
fn skip_container(chars: &[char], i: usize, open: char, close: char) -> Result<usize, String> {
    debug_assert_eq!(chars.get(i), Some(&open));
    let mut j = skip_ws(chars, i + 1);
    if chars.get(j) == Some(&close) {
        return Ok(j + 1);
    }
    loop {
        if open == '{' {
            j = skip_ws(chars, j);
            let (_key, next) = parse_string(chars, j)?;
            j = skip_ws(chars, next);
            if chars.get(j) != Some(&':') {
                return Err("expected ':' after an object key".to_string());
            }
            j = skip_value(chars, j + 1)?;
        } else {
            j = skip_value(chars, j)?;
        }
        j = skip_ws(chars, j);
        match chars.get(j) {
            Some(',') => j += 1,
            Some(c) if *c == close => return Ok(j + 1),
            _ => return Err(format!("expected ',' or {close:?} in a JSON container")),
        }
    }
}

/// Parse a JSON *integer* starting at `chars[i]`: [`skip_number`]'s own
/// RFC 8259 §6 grammar scan, then a strict integrality check on the span
/// it covered. `index`/`offset`/`limit` are all whole-number fields
/// (API-REQ-4/5: "indexes are 0-based everywhere (frozen)"), so `1.0` and
/// `1e2` are rejected rather than silently truncated or re-derived — a
/// caller that meant `100` and wrote `1e2` has a bug worth hearing about,
/// and a caller that wrote `1.5` has one this function must not round
/// away. `i64` (not `u32`) so that a *negative* value survives parsing far
/// enough to be reported as a range/grammar violation naming the actual
/// number, rather than collapsing into an anonymous "not a number here".
fn parse_integer(chars: &[char], i: usize) -> Result<(i64, usize), String> {
    let end = skip_number(chars, i)?;
    let text: String = chars
        .get(i..end)
        .ok_or_else(|| "invalid number span".to_string())?
        .iter()
        .collect();
    if text.contains(['.', 'e', 'E']) {
        return Err(format!("{text:?} is not an integer"));
    }
    text.parse::<i64>()
        .map(|n| (n, end))
        .map_err(|_| format!("{text:?} does not fit a signed 64-bit integer"))
}

/// The four fields API-REQ-4/5's own grammar names besides `"kind"`, plus
/// `"kind"` itself, as parsed out of one `query_json` envelope. Every
/// field is `Option` because *which* of them a request must carry depends
/// entirely on its kind (`slide` needs `index`; `shape`/`text` need
/// `object_id`; `document`/`slide` accept `offset`/`limit`; `meta` needs
/// none of them) — that per-kind requirement check is
/// [`crate::engine::Engine::model_view`]'s dispatch, not this parser's.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct RawQuery {
    pub(crate) kind: Option<String>,
    pub(crate) index: Option<i64>,
    pub(crate) object_id: Option<String>,
    pub(crate) offset: Option<i64>,
    pub(crate) limit: Option<i64>,
}

/// Parse `query_json` as a top-level JSON object into a [`RawQuery`].
///
/// **Duplicate keys: last one wins** — this project's own standing
/// test-coverage rule calls out "overwriting an already-populated value"
/// as a real, previously-missed bug class, so the loop below deliberately
/// *keeps assigning* on every match rather than short-circuiting on the
/// first hit (an `if slot.is_none()` guard would silently prefer the
/// *first* key instead, and this project has no documented reason to
/// prefer first-over-last for repeated JSON object keys — "last write
/// wins" is what every mainstream JSON decoder this ecosystem's callers
/// are likely to have used already converges on, so it is the least
/// surprising choice here too). The rule applies to *all five* known
/// fields, not just `"kind"`: a `{"index":0,"index":2}` that silently
/// answered for slide 0 would be exactly the same bug one field over.
///
/// **Known fields are type-checked, unknown fields are skipped.**
/// `"kind"`/`"object_id"` must be JSON strings and
/// `"index"`/`"offset"`/`"limit"` must be JSON integers; anything else
/// under those five names is a parse error rather than a silently ignored
/// value, because a caller who sent `{"index":"2"}` asked a question this
/// module would otherwise answer for the *wrong* slide (the field would be
/// skipped and `index` left absent). Every other key is skipped
/// structurally, whatever its value's shape (API-REQ-28's
/// forward-compatibility rule). Content after the top-level object's
/// closing `}` besides trailing whitespace is an error — being strict here
/// catches caller mistakes (a stray trailing comma, a second top-level
/// value) rather than silently ignoring them.
pub(crate) fn parse_query_object(query_json: &str) -> Result<RawQuery, String> {
    let chars: Vec<char> = query_json.chars().collect();
    let mut i = skip_ws(&chars, 0);
    if chars.get(i) != Some(&'{') {
        return Err("query_json must be a JSON object".to_string());
    }
    i = skip_ws(&chars, i + 1);
    let mut out = RawQuery::default();
    if chars.get(i) != Some(&'}') {
        loop {
            i = skip_ws(&chars, i);
            let (key, next) = parse_string(&chars, i)?;
            i = skip_ws(&chars, next);
            if chars.get(i) != Some(&':') {
                return Err("expected ':' after an object key".to_string());
            }
            i = skip_ws(&chars, i + 1);
            // Every assignment below is unconditional -- last-wins, see
            // this function's own doc comment.
            match key.as_str() {
                "kind" => {
                    let (value, next) = parse_string(&chars, i)
                        .map_err(|_| "\"kind\" must be a JSON string".to_string())?;
                    out.kind = Some(value);
                    i = next;
                }
                "object_id" => {
                    let (value, next) = parse_string(&chars, i)
                        .map_err(|_| "\"object_id\" must be a JSON string".to_string())?;
                    out.object_id = Some(value);
                    i = next;
                }
                "index" | "offset" | "limit" => {
                    let (value, next) = parse_integer(&chars, i)
                        .map_err(|why| format!("\"{key}\" must be a JSON integer: {why}"))?;
                    match key.as_str() {
                        "index" => out.index = Some(value),
                        "offset" => out.offset = Some(value),
                        _ => out.limit = Some(value),
                    }
                    i = next;
                }
                _ => i = skip_value(&chars, i)?,
            }
            i = skip_ws(&chars, i);
            match chars.get(i) {
                Some(',') => {
                    i += 1;
                }
                Some('}') => {
                    i += 1;
                    break;
                }
                _ => return Err("expected ',' or '}' in the query object".to_string()),
            }
        }
    } else {
        i += 1;
    }
    let end = skip_ws(&chars, i);
    if end != chars.len() {
        return Err("trailing content after the top-level query object".to_string());
    }
    Ok(out)
}

/// A [`RawQuery`] whose `"kind"` field is known to be present — what
/// [`crate::engine::Engine::model_view`]'s dispatch actually matches on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Query {
    pub(crate) kind: String,
    pub(crate) index: Option<i64>,
    pub(crate) object_id: Option<String>,
    pub(crate) offset: Option<i64>,
    pub(crate) limit: Option<i64>,
}

/// [`parse_query_object`], mapped to the [`XnError`] the caller-facing
/// [`crate::engine::Engine::model_view`] needs: a missing `"kind"` field
/// gets the same treatment as a parse failure (both are "this request does
/// not name a query kind"), per [`query_error`]'s own doc comment.
pub(crate) fn parse_query(query_json: &str) -> Result<Query, XnError> {
    let raw = parse_query_object(query_json).map_err(|reason| query_error(&reason))?;
    let kind = raw
        .kind
        .ok_or_else(|| query_error("query_json has no \"kind\" field"))?;
    Ok(Query {
        kind,
        index: raw.index,
        object_id: raw.object_id,
        offset: raw.offset,
        limit: raw.limit,
    })
}

/// A well-formed slide index that names no slide — SPEC-07's own
/// "Edge cases" list, verbatim: "slide index out of range (`E_RANGE`)".
/// Distinct from a *malformed* index (`{"index":"2"}`, `{"index":-1}`,
/// `{"index":1.5}`), which never becomes a number at all and stays
/// `E_QUERY`: `E_RANGE` means "the request was understood and the number
/// is simply past the end", which is the only reading under which the
/// `total` in the detail is useful to the caller.
fn range_error(index: i64, total: usize) -> XnError {
    XnError::with_details(
        XnCode::Range,
        "model_view",
        format!("slide index {index} is out of range; this document has {total} slide(s)"),
        &format!("{{\"index\":{index},\"total\":{total}}}"),
    )
}

/// A canonical, well-formed `object_id` that matches no object in any
/// slide of this document — SPEC-07's own "Edge cases" list, verbatim:
/// "unknown ObjectId (`E_UNKNOWN_OBJECT`)". A *malformed* id (wrong
/// length, non-hex, uppercase) never gets this far and stays `E_QUERY`,
/// for the same reason [`range_error`]'s own doc comment gives.
fn unknown_object_error(object_id: &str) -> XnError {
    XnError::with_details(
        XnCode::UnknownObject,
        "model_view",
        format!("no object with id {object_id:?} exists in any slide of this document"),
        &format!("{{\"object_id\":{}}}", json_string(object_id)),
    )
}

/// A query kind that requires a parameter the caller did not supply
/// (`slide` without `index`; `shape`/`text` without `object_id`).
pub(crate) fn missing_parameter_error(kind: &str, field: &str) -> XnError {
    XnError::with_details(
        XnCode::Query,
        "model_view",
        format!("model_view query kind {kind:?} requires a {field:?} field"),
        &supported_kinds_detail_json(),
    )
}

/// SPEC-01 §4.2's canonical `ObjectId` rendering — "32 lowercase hex
/// chars" — enforced exactly, uppercase included. Accepting `A3F0...`
/// as an alias for `a3f0...` would mean two distinct spellings of one
/// identity crossing the API, and every id this engine *emits* is
/// lowercase ([`ObjectId::to_hex`]), so a caller echoing back what it was
/// given is never affected; only a caller that hand-uppercased an id is,
/// and telling it so (`E_QUERY`) is better than quietly normalizing.
fn is_canonical_object_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// API-REQ-4/5's pagination pair, resolved against one request:
/// "pagination {offset, limit} -> {items, total} on list-shaped
/// responses". `offset` defaults to 0 and `limit` defaults to *absent*
/// (every remaining item) — the spec names no default page size, and
/// inventing one would silently truncate a caller that asked an
/// unparameterized question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Page {
    offset: usize,
    limit: Option<usize>,
}

impl Page {
    /// The window `[offset, offset+limit)` clamped to `items`, yielded
    /// with each element's own **absolute** index in the unpaginated list.
    /// Absolute (not window-relative) because a paginated response whose
    /// item indexes restarted at 0 on every page would make page 2
    /// indistinguishable from page 1 to anything that stored the ids
    /// against their positions.
    fn window<'a, T>(&self, items: &'a [T]) -> impl Iterator<Item = (usize, &'a T)> {
        let start = self.offset.min(items.len());
        let end = self
            .limit
            .map_or(items.len(), |l| start.saturating_add(l).min(items.len()));
        items
            .get(start..end)
            .unwrap_or(&[])
            .iter()
            .enumerate()
            .map(move |(k, item)| (start + k, item))
    }

    /// The `"offset":N,"limit":N|null,"total":N` triple every list-shaped
    /// response carries, emitted in that fixed order.
    fn envelope_json(&self, total: usize) -> String {
        let limit = self
            .limit
            .map_or_else(|| "null".to_string(), |l| l.to_string());
        format!(
            "\"offset\":{},\"limit\":{limit},\"total\":{total}",
            self.offset
        )
    }
}

/// Resolve a request's `{offset, limit}` into a [`Page`]. A negative
/// value is `E_QUERY`, not a silent clamp to zero: "indexes are 0-based
/// everywhere (frozen)" makes -1 meaningless rather than merely extreme,
/// and a clamp would answer a question the caller did not ask.
pub(crate) fn resolve_page(query: &Query) -> Result<Page, XnError> {
    fn non_negative(field: &str, value: Option<i64>) -> Result<Option<usize>, XnError> {
        match value {
            None => Ok(None),
            Some(n) => usize::try_from(n).map(Some).map_err(|_| {
                XnError::with_details(
                    XnCode::Query,
                    "model_view",
                    format!("{field:?} must be a non-negative integer, got {n}"),
                    &supported_kinds_detail_json(),
                )
            }),
        }
    }
    Ok(Page {
        offset: non_negative("offset", query.offset)?.unwrap_or(0),
        limit: non_negative("limit", query.limit)?,
    })
}

/// One slide of the document, as the read surface addresses it: the part
/// name presentation order resolves to, plus that slide's own resolved
/// slide-layout part name when it has one.
type SlideEntry = (String, Option<String>);

/// Every slide in true presentation order (`p:sldIdLst` resolved through
/// the rel graph, [`typed_slide_order`]), falling back to
/// [`slide_part_names`]'s lexicographic stopgap when the presentation
/// part/`p:sldIdLst`/rels cannot be resolved at all — the exact two-step
/// fallback `crate::render`'s own `ordered_slide_part_names` and
/// [`crate::verify::verify_document`] already use. **One helper, shared by
/// every kind**, so `meta`'s `slide_count`, `document`'s item list, and
/// `slide`'s index resolution can never silently disagree about which
/// slides exist or in what order. In the fallback branch `layout_ref` is
/// `None` for every slide rather than re-derived: [`typed_slide_order`]
/// returning `None` means the rel-graph walk those layout edges are
/// resolved through is exactly what failed.
pub(crate) fn ordered_slides(package: &Package, limits: &XmlLimits) -> Vec<SlideEntry> {
    typed_slide_order(package, limits).map_or_else(
        || {
            slide_part_names(package)
                .into_iter()
                .map(|name| (name, None))
                .collect()
        },
        |slides| {
            slides
                .into_iter()
                .map(|s| (s.part_name, s.layout_ref.map(|l| l.part_name)))
                .collect()
        },
    )
}

/// Lift one shape-bearing part, best effort: `None` for a missing part, a
/// part whose XML does not parse, a part with no `p:cSld/p:spTree` spine,
/// or the detected-impossible [`xenon_model::lift::LiftError::Internal`]
/// class. Identical posture (and identical failure classes) to
/// `crate::render`'s own private `try_lift_named_part` — a read query must
/// degrade to "this slide contributes nothing" rather than failing the
/// whole document, the same way [`crate::verify::verify_document`] degrades
/// an unusable slide to a `skipped_detectors` entry.
fn try_lift(package: &Package, part_name: &str, limits: &XmlLimits) -> Option<LiftedPart> {
    let part = package.part(part_name)?;
    let tree = part.xml(limits).ok()?;
    let mut diags = Vec::new();
    lift_part(tree, part_name, &mut diags).ok().flatten()
}

/// The facts a `slide`/`shape` response states about one shape-tree node,
/// read straight off the lifted node — no derivation, no defaulting.
struct NodeFacts<'a> {
    /// The [`ShapeNode`] variant's own name. **Not SPEC-01's illustrative
    /// `"GenericShape"`**: that example string names no type in this
    /// codebase's model (`xenon_model::tree::ShapeNode`'s five variants
    /// are `Shape`/`Picture`/`Group`/`Connector`/`GraphicFrame`), and
    /// inventing a second vocabulary to satisfy one example would make the
    /// response un-cross-checkable against the model it describes.
    shape_kind: &'static str,
    /// `p:cNvPr@name`, verbatim.
    name: &'a str,
    /// `p:cNvPr@id`, verbatim — SPEC-01's own `source.ooxml_id`.
    ooxml_id: u32,
    /// **True iff this node carries a `p:txBody` at all.** Deliberately
    /// the structural question, not "does it contain any characters": an
    /// authored-but-empty `p:txBody` is a real, addressable text container
    /// (the `text` kind answers for it, with an empty paragraph list), and
    /// a `has_text` that quietly meant "non-blank" would make an empty
    /// title indistinguishable from a picture. `p:pic`/`p:grpSp`/
    /// `p:graphicFrame` have no `p:txBody` in ECMA at all, and
    /// `p:cxnSp`'s `CT_Connector` has none either (see
    /// [`ShapeNode::Connector`]'s own doc comment), so those are
    /// structurally `false`, never merely observed-false.
    has_text: bool,
}

fn node_facts(node: &ShapeNode) -> NodeFacts<'_> {
    match node {
        ShapeNode::Shape(s) => NodeFacts {
            shape_kind: "Shape",
            name: &s.name,
            ooxml_id: s.cnvpr_id,
            has_text: s.body.is_some(),
        },
        ShapeNode::Connector(s) => NodeFacts {
            shape_kind: "Connector",
            name: &s.name,
            ooxml_id: s.cnvpr_id,
            has_text: s.body.is_some(),
        },
        ShapeNode::Picture(p) => NodeFacts {
            shape_kind: "Picture",
            name: &p.name,
            ooxml_id: p.cnvpr_id,
            has_text: false,
        },
        ShapeNode::Group(g) => NodeFacts {
            shape_kind: "Group",
            name: &g.name,
            ooxml_id: g.cnvpr_id,
            has_text: false,
        },
        ShapeNode::GraphicFrame(f) => NodeFacts {
            shape_kind: "GraphicFrame",
            name: &f.name,
            ooxml_id: f.cnvpr_id,
            has_text: false,
        },
    }
}

/// SPEC-01 DM-REQ's own ModelView example field names and order:
/// `"rect_emu": {"x":..,"y":..,"cx":..,"cy":..}`. `null` when the node has
/// no resolvable transform at all — [`resolve_shape_rects`] omits a shape
/// with no `a:xfrm` (and no inherited one: this is *authored* geometry,
/// see [`rect_of`]), and reporting `null` is the only honest answer for a
/// shape whose position genuinely is not stated in the file.
fn rect_json(rect: Option<&ResolvedRect>) -> String {
    rect.map_or_else(
        || "null".to_string(),
        |r| {
            format!(
                "{{\"x\":{},\"y\":{},\"cx\":{},\"cy\":{}}}",
                r.off_x, r.off_y, r.ext_cx, r.ext_cy
            )
        },
    )
}

/// One node's device-space rect out of a part's already-resolved rect list
/// ([`resolve_shape_rects`], LR-A6 group flattening — for a *top-level*
/// node the transform is the identity, so the value equals the shape's own
/// authored `a:off`/`a:ext` exactly; for a node nested in a `p:grpSp` it
/// is that shape mapped through its ancestors' child-space transforms).
///
/// **Placeholder inheritance is deliberately *not* applied here.**
/// `xenon_layout::scene::resolve_scene_with_chain` does resolve a
/// `p:ph`-linked shape's position from its layout/master, but it needs the
/// layout and master *part names*, which only `crate::render`'s own
/// private `find_rel_target` resolves today — reaching it would mean
/// widening `render.rs`'s surface, and `render.rs` carries unrelated
/// concurrent work this run must not touch. So a placeholder that authors
/// no `a:xfrm` of its own reports `rect_emu: null` here, which is a true
/// statement about the *file* ("this slide does not state this shape's
/// geometry") even though it is a narrower statement than the *renderer*
/// makes. Stated plainly rather than papered over; closing it is a
/// follow-up that should thread the chain through, not a reason to
/// fabricate a rect at this layer.
fn rect_of(rects: &[ResolvedRect], id: ObjectId) -> Option<&ResolvedRect> {
    rects.iter().find(|r| r.id == id)
}

/// Depth-first search for a node by its canonical hex id, in document
/// order, descending into every `p:grpSp` — the identical traversal
/// [`xenon_model::index::ModelIndex::build`] registers ids under, so the
/// two can never disagree about which ids exist.
///
/// **Why not [`xenon_model::index::ModelIndex`] itself** (which would be
/// `O(log n)` instead of this `O(n)` scan, and whose own module doc
/// comment notes it still has "no consumer yet"): its lookups are keyed by
/// [`ObjectId`], and no `ObjectId::from_hex` exists — the type is
/// deliberately opaque with only *derivation* constructors. Adding one is
/// a `xenon-model` public-API change, a different crate under concurrent
/// change this run does not need to touch to answer the query correctly;
/// comparing canonical renderings needs nothing new. Worth revisiting when
/// a caller appears for whom the scan is actually the cost that matters.
fn find_node_by_hex<'t>(tree: &'t ShapeTree, hex: &str) -> Option<&'t ShapeNode> {
    fn walk<'t>(nodes: &'t [ShapeNode], hex: &str) -> Option<&'t ShapeNode> {
        for node in nodes {
            if node.id().to_hex() == hex {
                return Some(node);
            }
            if let ShapeNode::Group(g) = node {
                if let Some(found) = walk(&g.children, hex) {
                    return Some(found);
                }
            }
        }
        None
    }
    walk(&tree.shapes, hex)
}

/// Find `hex` in the first slide (presentation order) that contains it,
/// and build a response from it. Slides only — layouts, masters, and the
/// notes master are *not* searched: they are separate objects with their
/// own identities, and a `shape`/`text` query that silently answered from
/// a layout would attribute a master's content to the caller's slide.
/// That narrowing is real and stated, not an oversight.
fn with_object<R>(
    package: &Package,
    limits: &XmlLimits,
    hex: &str,
    build: impl Fn(&str, &LiftedPart, &ShapeNode) -> R,
) -> Option<R> {
    for (part_name, _layout) in ordered_slides(package, limits) {
        let Some(lifted) = try_lift(package, &part_name, limits) else {
            continue;
        };
        if let Some(node) = find_node_by_hex(&lifted.tree, hex) {
            return Some(build(&part_name, &lifted, node));
        }
    }
    None
}

/// The `"document"` query kind: the document's slide list, in true
/// presentation order, paginated.
///
/// **Honest scope.** SPEC-07 names this kind `document` with no parameter
/// list and no field list anywhere in this repo's spec set, so this is the
/// document's *slide index* — the one document-level list every other kind
/// is addressed through (`slide {index}` indexes into exactly this list).
/// Slide masters, the notes master, and the theme are **not** included,
/// even though `crate::presentation::typed_master_order`/
/// `typed_notes_master` would supply them: a list-shaped response's
/// `{items, total}` pagination contract (API-REQ-4/5) has exactly one list
/// to page over, and folding three sibling lists into one response would
/// either break that contract or force an arbitrary interleaving. A future
/// slice that wants them should add sibling kinds, not overload this one.
pub(crate) fn document_response(package: &Package, limits: &XmlLimits, page: &Page) -> String {
    let slides = ordered_slides(package, limits);
    let items: Vec<String> = page
        .window(&slides)
        .map(|(index, (part_name, layout))| {
            let layout_json = layout
                .as_deref()
                .map_or_else(|| "null".to_string(), json_string);
            format!(
                "{{\"index\":{index},\"object_id\":{},\"part_name\":{},\"layout_part_name\":{layout_json}}}",
                json_string(&ObjectId::derive_part(part_name).to_hex()),
                json_string(part_name),
            )
        })
        .collect();
    format!(
        "{{\"modelview_version\":\"{MODELVIEW_VERSION}\",\"kind\":\"document\",{},\"items\":[{}]}}",
        page.envelope_json(slides.len()),
        items.join(",")
    )
}

/// The `"slide"` query kind: one slide's own top-level shapes, in z-order,
/// paginated.
///
/// **Top-level only.** A `p:grpSp`'s children are not listed as items of
/// their own (the group itself is one item); they remain reachable by
/// `shape`/`text` query, which does descend into groups. Listing a
/// flattened tree here would make `total` count objects the caller cannot
/// tell the nesting of, and adding a `depth`/`parent` field is a shape
/// decision for a spec that does not yet describe this response at all.
///
/// # Errors
/// `E_RANGE` when `index` names no slide; `E_QUERY` when `index` is
/// negative (see [`range_error`]'s own doc comment for why those two are
/// deliberately different codes).
pub(crate) fn slide_response(
    package: &Package,
    limits: &XmlLimits,
    index: i64,
    page: &Page,
) -> Result<String, XnError> {
    let slides = ordered_slides(package, limits);
    let idx = usize::try_from(index).map_err(|_| {
        XnError::with_details(
            XnCode::Query,
            "model_view",
            format!("\"index\" must be a non-negative integer, got {index}"),
            &supported_kinds_detail_json(),
        )
    })?;
    let (part_name, _layout) = slides.get(idx).ok_or_else(|| range_error(index, slides.len()))?;

    // A slide with no `p:cSld/p:spTree` spine, or one whose part/XML/lift
    // fails, is a slide with no addressable shapes -- not an error (see
    // `try_lift`'s own doc comment).
    let lifted = try_lift(package, part_name, limits);
    let (nodes, rects) = lifted.as_ref().map_or_else(
        || (&[] as &[ShapeNode], Vec::new()),
        |l| (l.tree.shapes.as_slice(), resolve_shape_rects(&l.tree)),
    );

    let items: Vec<String> = page
        .window(nodes)
        .map(|(z_index, node)| {
            let facts = node_facts(node);
            format!(
                "{{\"z_index\":{z_index},\"object_id\":{},\"shape_kind\":\"{}\",\"name\":{},\
                 \"ooxml_id\":{},\"has_text\":{},\"rect_emu\":{}}}",
                json_string(&node.id().to_hex()),
                facts.shape_kind,
                json_string(facts.name),
                facts.ooxml_id,
                facts.has_text,
                rect_json(rect_of(&rects, node.id())),
            )
        })
        .collect();

    Ok(format!(
        "{{\"modelview_version\":\"{MODELVIEW_VERSION}\",\"kind\":\"slide\",\"index\":{idx},\
         \"object_id\":{},\"part_name\":{},{},\"items\":[{}]}}",
        json_string(&ObjectId::derive_part(part_name).to_hex()),
        json_string(part_name),
        page.envelope_json(nodes.len()),
        items.join(",")
    ))
}

/// The `"shape"` query kind: one object by id — SPEC-01 DM-REQ's own
/// worked ModelView example, field for field (`object_id`, the object's
/// class, `rect_emu`, `has_text`, `source: {part, ooxml_id}`).
///
/// **One deliberate divergence from that example, stated plainly**: the
/// example spells the object's class under the key `"kind"` and the query
/// under `"op"`. Every response this module emits already spells the
/// *query* kind under `"kind"` (the `meta` kind, a prior round, is pinned
/// to that shape by its own test), so the object's class is `shape_kind`
/// here. Reusing `"kind"` for two different meanings across kinds would be
/// worse than one renamed field; the spec text's own authority for the
/// example is "authoritative schema in SPEC-07/Appendix F", and no
/// Appendix F exists in this repo's spec set to settle it.
///
/// # Errors
/// `E_UNKNOWN_OBJECT` when no slide in the document contains `hex`.
pub(crate) fn shape_response(
    package: &Package,
    limits: &XmlLimits,
    hex: &str,
) -> Result<String, XnError> {
    with_object(package, limits, hex, |part_name, lifted, node| {
        let facts = node_facts(node);
        let rects = resolve_shape_rects(&lifted.tree);
        format!(
            "{{\"modelview_version\":\"{MODELVIEW_VERSION}\",\"kind\":\"shape\",\"object_id\":{},\
             \"shape_kind\":\"{}\",\"name\":{},\"has_text\":{},\"rect_emu\":{},\
             \"source\":{{\"part\":{},\"ooxml_id\":{}}}}}",
            json_string(&node.id().to_hex()),
            facts.shape_kind,
            json_string(facts.name),
            facts.has_text,
            rect_json(rect_of(&rects, node.id())),
            json_string(part_name),
            facts.ooxml_id,
        )
    })
    .ok_or_else(|| unknown_object_error(hex))
}

/// The `"text"` query kind: one object's paragraph/run tree, with the
/// SPEC-01 §5.1 derived identity of every paragraph and run alongside its
/// own 0-based document-order index.
///
/// Every id emitted here is [`ObjectId::paragraph_id`]/[`ObjectId::run_id`]
/// of the owning shape — the exact keys
/// [`xenon_model::index::ModelIndex::build`] registers, so an id read out
/// of this response is the same id that index would resolve.
///
/// **Not paginated**, unlike `document`/`slide`: API-REQ-4/5 puts
/// `{offset, limit} -> {items, total}` on "list-shaped responses", and
/// this response's top level is one *object* whose paragraph list is a
/// nested field (each paragraph carrying a further nested run list).
/// Paging a two-level nesting needs a shape decision — which level pages,
/// and what `total` then means — that the spec text does not make.
///
/// A node with no `p:txBody` at all (`p:pic`, `p:grpSp`, `p:graphicFrame`,
/// `p:cxnSp`, or a `p:sp` that simply has none) answers with
/// `has_text: false` and an empty paragraph list rather than an error: the
/// object exists and the honest answer to "what text does it hold" is
/// "none", which is not the same failure as an id that names nothing.
///
/// # Errors
/// `E_UNKNOWN_OBJECT` when no slide in the document contains `hex`.
pub(crate) fn text_response(
    package: &Package,
    limits: &XmlLimits,
    hex: &str,
) -> Result<String, XnError> {
    with_object(package, limits, hex, |part_name, _lifted, node| {
        let facts = node_facts(node);
        let shape_id = node.id();
        let body = match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => s.body.as_ref(),
            ShapeNode::Picture(_) | ShapeNode::Group(_) | ShapeNode::GraphicFrame(_) => None,
        };
        let paragraphs: Vec<String> = body
            .map(|b| {
                b.paragraphs
                    .iter()
                    .enumerate()
                    .map(|(pi, para)| {
                        // Saturating, never panicking, on a position past
                        // u32 -- the same posture ModelIndex::build's own
                        // walk takes for the identical index cast, and the
                        // reason it takes it (DM-REQ-19's 2^22-element
                        // per-part ceiling makes this unreachable, but a
                        // panic in a read query never is acceptable).
                        let pi32 = u32::try_from(pi).unwrap_or(u32::MAX);
                        let runs: Vec<String> = para
                            .runs
                            .iter()
                            .enumerate()
                            .map(|(ri, run)| {
                                let ri32 = u32::try_from(ri).unwrap_or(u32::MAX);
                                let run_kind = match run.kind {
                                    RunKind::Text => "text",
                                    RunKind::LineBreak => "line_break",
                                    RunKind::Field { .. } => "field",
                                };
                                format!(
                                    "{{\"index\":{ri},\"object_id\":{},\"run_kind\":\"{run_kind}\",\"text\":{}}}",
                                    json_string(&shape_id.run_id(pi32, ri32).to_hex()),
                                    json_string(&run.text),
                                )
                            })
                            .collect();
                        format!(
                            "{{\"index\":{pi},\"object_id\":{},\"runs\":[{}]}}",
                            json_string(&shape_id.paragraph_id(pi32).to_hex()),
                            runs.join(",")
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        format!(
            "{{\"modelview_version\":\"{MODELVIEW_VERSION}\",\"kind\":\"text\",\"object_id\":{},\
             \"has_text\":{},\"source\":{{\"part\":{},\"ooxml_id\":{}}},\"paragraphs\":[{}]}}",
            json_string(&shape_id.to_hex()),
            facts.has_text,
            json_string(part_name),
            facts.ooxml_id,
            paragraphs.join(",")
        )
    })
    .ok_or_else(|| unknown_object_error(hex))
}

/// The `object_id`-taking kinds' shared front half: pull the field, check
/// it against SPEC-01 §4.2's canonical rendering, and hand the validated
/// hex to the responder. Split out so `shape` and `text` can never drift
/// apart on which ids they accept.
///
/// # Errors
/// `E_QUERY` when `object_id` is absent or not canonical.
pub(crate) fn require_object_id<'q>(kind: &str, query: &'q Query) -> Result<&'q str, XnError> {
    let hex = query
        .object_id
        .as_deref()
        .ok_or_else(|| missing_parameter_error(kind, "object_id"))?;
    if !is_canonical_object_id(hex) {
        return Err(XnError::with_details(
            XnCode::Query,
            "model_view",
            format!(
                "\"object_id\" must be 32 lowercase hex characters (SPEC-01 4.2), got {hex:?}"
            ),
            &supported_kinds_detail_json(),
        ));
    }
    Ok(hex)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn extracts_kind_from_a_minimal_object() {
        assert_eq!(
            parse_query_object(r#"{"kind":"meta"}"#).unwrap().kind,
            Some("meta".to_string())
        );
    }

    /// Forward compatibility (API-REQ-28): unrelated fields, including a
    /// nested object and an array, must not break extraction of the one
    /// field this module cares about, regardless of whether "kind" comes
    /// first or last among the object's keys.
    #[test]
    fn ignores_unrelated_fields_of_every_json_type_around_kind() {
        let json = r#"{"index":5,"nested":{"a":[1,2,3],"b":null},"flag":true,"kind":"slide","tail":false}"#;
        assert_eq!(
            parse_query_object(json).unwrap().kind,
            Some("slide".to_string())
        );
    }

    /// STRUCTURE, not just presence: whitespace (including newlines/tabs)
    /// between every token must not change the parse result.
    #[test]
    fn tolerates_arbitrary_whitespace_between_tokens() {
        let json = "{\n\t \"kind\"\r\n :  \"fonts\"  \n}";
        assert_eq!(
            parse_query_object(json).unwrap().kind,
            Some("fonts".to_string())
        );
    }

    /// The OVERWRITE bug class this project's standing rule names: two
    /// different `"kind"` values in the same object must resolve
    /// deterministically to the *last* one, not silently keep the first
    /// (a plausible bug if the loop used an `is_none()` guard instead of
    /// unconditional assignment).
    #[test]
    fn duplicate_kind_keys_resolve_to_the_last_one() {
        assert_eq!(
            parse_query_object(r#"{"kind":"document","kind":"meta"}"#).unwrap().kind,
            Some("meta".to_string())
        );
        // And the reverse order, so this isn't secretly a
        // first-vs-second-position coincidence rather than a genuine
        // last-wins rule.
        assert_eq!(
            parse_query_object(r#"{"kind":"meta","kind":"document"}"#).unwrap().kind,
            Some("document".to_string())
        );
    }

    #[test]
    fn missing_kind_field_is_ok_none_not_an_error() {
        assert_eq!(parse_query_object(r#"{"other":1}"#).unwrap().kind, None);
        assert_eq!(parse_query_object(r#"{}"#).unwrap().kind, None);
    }

    /// A `}` character *inside* a skipped string value must not be
    /// mistaken for the object's own closing brace, and an escaped quote
    /// inside that same string must not be mistaken for the string's own
    /// terminator — the exact "structural character embedded in string
    /// content" trap a naive brace-counting skip (instead of a real
    /// string-aware one) would fall into.
    #[test]
    fn skips_a_string_value_containing_braces_and_an_escaped_quote_without_confusion() {
        let json = r#"{"other":"a \" quote, a } brace, a : colon","kind":"meta"}"#;
        assert_eq!(
            parse_query_object(json).unwrap().kind,
            Some("meta".to_string())
        );
    }

    /// Same trap, one level of nesting deeper: a `}`/`"` inside a string
    /// value that itself lives inside a nested object value.
    #[test]
    fn skips_a_nested_object_containing_a_string_with_braces_without_confusion() {
        let json = r#"{"filters":{"note":"closes with } then \" a quote"},"kind":"diagnostics"}"#;
        assert_eq!(
            parse_query_object(json).unwrap().kind,
            Some("diagnostics".to_string())
        );
    }

    #[test]
    fn rejects_a_top_level_value_that_is_not_an_object() {
        assert!(parse_query_object(r#""meta""#).is_err());
        assert!(parse_query_object("42").is_err());
        assert!(parse_query_object("null").is_err());
    }

    #[test]
    fn rejects_an_unterminated_object() {
        assert!(parse_query_object(r#"{"kind":"meta""#).is_err());
    }

    #[test]
    fn rejects_a_kind_value_that_is_not_a_string() {
        assert!(parse_query_object(r#"{"kind":5}"#).is_err());
        assert!(parse_query_object(r#"{"kind":null}"#).is_err());
    }

    #[test]
    fn rejects_trailing_content_after_the_object_closes() {
        assert!(parse_query_object(r#"{"kind":"meta"} garbage"#).is_err());
        assert!(parse_query_object(r#"{"kind":"meta"}{"kind":"fonts"}"#).is_err());
    }

    #[test]
    fn parse_query_maps_a_missing_kind_field_to_e_query() {
        let err = parse_query(r#"{}"#).unwrap_err();
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
        assert!(err.record().contains("\"supported\":[\"document\""));
    }

    #[test]
    fn parse_query_maps_malformed_json_to_e_query_not_a_panic() {
        let err = parse_query("not json at all").unwrap_err();
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
    }

    #[test]
    fn unknown_kind_error_names_the_offending_string_and_the_supported_list() {
        let err = unknown_kind_error("bogus");
        assert_eq!(err.code(), 11);
        assert!(err.message().contains("\"bogus\""));
        assert!(err.record().contains("\"supported\":["));
        assert!(err.record().contains("\"meta\""));
    }

    #[test]
    fn not_yet_implemented_error_is_still_e_query_but_a_different_message() {
        let err = not_yet_implemented_error("slide");
        assert_eq!(err.code(), 11);
        assert!(err.message().contains("not yet implemented"));
        assert_ne!(err.message(), unknown_kind_error("slide").message());
    }

    #[test]
    fn supported_kinds_list_matches_spec_text_exactly_in_order() {
        assert_eq!(
            SUPPORTED_KINDS,
            &[
                "document",
                "slide",
                "shape",
                "text",
                "diagnostics",
                "fonts",
                "meta"
            ]
        );
    }
}
