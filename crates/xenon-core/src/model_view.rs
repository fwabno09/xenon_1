//! SPEC-07 §"The read / tool-call API" (API-REQ-4/5): the query-kind
//! grammar for [`crate::engine::Engine::model_view`].
//!
//! **Round 2's slice**: a hand-rolled (no `serde_json` — none exists
//! anywhere in this workspace yet, `crate::error`'s own doc comment says
//! the same) recursive-descent parse of the `query_json` envelope, enough
//! to extract the top-level `"kind"` string field per API-REQ-4/5's own
//! grammar ("`model_view` query kinds v0.1: `document`, `slide` {index},
//! `shape` {object_id}, `text` {object_id}, `diagnostics` {filters},
//! `fonts`, and the read-only `meta` kind ... unknown kinds return
//! `E_QUERY` with the supported list in the error detail"), plus the one
//! query kind that run's `Engine::model_view` answered: `meta`.
//!
//! **This run's slice**: a second real query kind, `slide {index}` —
//! [`extract_top_level_index`]/[`parse_slide_index`] below extract and
//! validate the `"index"` field the same targeted way [`extract_top_level_
//! kind`]/[`parse_query_kind`] already extract `"kind"`, and
//! [`crate::engine::Engine::model_view_slide`] composes the result over
//! [`crate::presentation::typed_slide_order`]'s already-landed typed
//! presentation graph (real `ObjectId`s + resolved `layout_ref`, round 1's
//! own SPEC-01 work) rather than re-deriving anything. `document`, `shape`,
//! `text`, `diagnostics`, and `fonts` still parse fine (this module doesn't
//! care what "object_id"/"filters" values, if present, actually are — it
//! only needs the fields the one kind it *does* answer needs) but
//! `Engine::model_view` itself still reports them as a *documented,
//! not-yet-implemented* case, distinct from a truly unrecognized string —
//! see [`not_yet_implemented_error`]'s own doc comment for why both still
//! map to the same `E_QUERY` catalog code.
//!
//! **Deliberately not a general-purpose JSON library.** The parser below
//! (`skip_value`/`skip_container`) *does* walk arbitrarily nested
//! objects/arrays/strings/numbers/literals correctly (API-REQ-28's own
//! "Unknown JSON option fields are ignored" forward-compatibility rule
//! means a caller's `{"kind":"slide","index":5,"future":{"nested":[1,2]}}`
//! must not fail just because this slice doesn't understand `future`), but
//! it never *materializes* a general JSON value type and is not `pub`
//! outside this crate — it exists solely to answer two targeted questions
//! ("what string, if any, is `query_json`'s top-level `\"kind\"` field?"
//! and, new this run, "what non-negative integer, if any, is its top-level
//! `\"index\"` field?"), each via its own small dedicated scan rather than
//! a shared general JSON-value model. A real JSON-value model (for
//! `shape`/`text`/`diagnostics` query *parameters*, and for the eventual
//! response bodies those kinds would need) remains exactly the
//! "hand-rolled JSON responder... for one simple query at a time" scope
//! line this project's task briefs keep drawing, on purpose — a second,
//! larger hand-rolled parser is not free of bugs either, and every kind
//! past `meta`/`slide` still needs one before it can do anything real.

use crate::error::{json_string, XnCode, XnError};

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
/// text, but that this `Engine` slice does not yet answer (every kind
/// except `"meta"`/`"slide"`, as of this round). Honesty over silence: the
/// spec's own six-kind grammar is real and the string was recognized as
/// belonging to it —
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

/// Parse `query_json` as a top-level JSON object and return its `"kind"`
/// field's string value, if any (`Ok(None)` when the object parses but has
/// no `"kind"` key at all). **Duplicate `"kind"` keys: last one wins** —
/// this project's own standing test-coverage rule calls out "overwriting
/// an already-populated value" as a real, previously-missed bug class, so
/// this function's own loop deliberately *keeps assigning* to `kind` on
/// every match rather than short-circuiting on the first hit (a `if
/// kind.is_none() { kind = Some(value) }` guard would silently prefer the
/// *first* key instead and this project has no documented reason to prefer
/// first-over-last for repeated JSON object keys — "last write wins" is the
/// behavior every mainstream JSON decoder this ecosystem's callers are
/// likely to have used already converges on, so it is the least surprising
/// choice here too). Every field that is not `"kind"`, and any content
/// after the top-level object's closing `}` besides trailing whitespace,
/// is an error — being strict here catches caller mistakes (a stray
/// trailing comma, a second top-level value) rather than silently ignoring
/// them.
pub(crate) fn extract_top_level_kind(query_json: &str) -> Result<Option<String>, String> {
    let chars: Vec<char> = query_json.chars().collect();
    let mut i = skip_ws(&chars, 0);
    if chars.get(i) != Some(&'{') {
        return Err("query_json must be a JSON object".to_string());
    }
    i = skip_ws(&chars, i + 1);
    let mut kind: Option<String> = None;
    if chars.get(i) != Some(&'}') {
        loop {
            i = skip_ws(&chars, i);
            let (key, next) = parse_string(&chars, i)?;
            i = skip_ws(&chars, next);
            if chars.get(i) != Some(&':') {
                return Err("expected ':' after an object key".to_string());
            }
            i = skip_ws(&chars, i + 1);
            if key == "kind" {
                let (value, next) = parse_string(&chars, i)
                    .map_err(|_| "\"kind\" must be a JSON string".to_string())?;
                kind = Some(value); // last-wins: see doc comment above.
                i = next;
            } else {
                i = skip_value(&chars, i)?;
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
    Ok(kind)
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

/// A `"slide"` query's own `E_RANGE` catalog error (frozen v0.1 catalog,
/// API-REQ-25; the spec's own "Edge cases" section names this exact case:
/// "slide index out of range (`E_RANGE`)"). Carries the offending `index`
/// and the resolved `slide_count` in `details` — API-REQ-27's own worked
/// example ("`budget/limit/observed`") for what a structured error record's
/// `details` should hold, applied here as "the bound and the observed
/// value", the same posture `crate::error::resource_detail` already
/// establishes for `E_RESOURCE`.
pub(crate) fn slide_index_out_of_range_error(index: u64, slide_count: usize) -> XnError {
    XnError::with_details(
        XnCode::Range,
        "model_view",
        format!("slide index {index} out of range (slide_count={slide_count})"),
        &format!("{{\"index\":{index},\"slide_count\":{slide_count}}}"),
    )
}

/// Parse a JSON integer literal starting at `chars[i]`: a plain, non-empty
/// run of ASCII digits with **no** leading `-`, no fractional part, and no
/// exponent. Returns the parsed value and the index just past the last
/// digit. API-REQ-4/5's own "indexes are 0-based everywhere" rule is why a
/// leading `-` is rejected outright rather than accepted and later found
/// out-of-range the slow way.
///
/// **Saturates rather than erroring on digit-string overflow**: a literal
/// too long to fit `u64` (extremely unlikely from a real caller, but not
/// something a hand-rolled parser gets to assume away) collapses to
/// `u64::MAX` instead of failing the parse. Every real deck's slide count
/// fits comfortably in a `u32`, so a saturated `u64::MAX` is *already*
/// out-of-range for any document that will ever exist — letting the
/// ordinary bounds check downstream reject it as `E_RANGE` (a `slide`
/// query kind, addressed but pointing nowhere real) is more useful to a
/// caller than folding "syntactically a number, just an absurdly large
/// one" into the *same* `E_QUERY` bucket a truly malformed request gets.
fn parse_uint_literal(chars: &[char], i: usize) -> Result<(u64, usize), String> {
    let start = i;
    let mut j = i;
    while chars.get(j).is_some_and(char::is_ascii_digit) {
        j += 1;
    }
    if j == start {
        return Err("\"index\" must be a non-negative integer literal".to_string());
    }
    let mut value: u64 = 0;
    for &c in &chars[start..j] {
        let digit = u64::from(c as u32 - u32::from(b'0'));
        value = value.saturating_mul(10).saturating_add(digit);
    }
    Ok((value, j))
}

/// [`extract_top_level_kind`]'s own sibling scan, hunting `query_json`'s
/// top-level `"index"` field instead of `"kind"` — the `slide {index}`
/// query kind's own parameter (API-REQ-4/5). Structurally the identical
/// walk (same whitespace/comma/closing-brace rules, same tolerance for
/// arbitrary sibling fields of any JSON type via [`skip_value`]) but for a
/// different field name and a different value grammar (a bare non-negative
/// integer via [`parse_uint_literal`], not a string). **Duplicate `"index"`
/// keys: last one wins**, the identical "overwriting an already-populated
/// value" posture [`extract_top_level_kind`]'s own doc comment already
/// argues for and tests.
pub(crate) fn extract_top_level_index(query_json: &str) -> Result<Option<u64>, String> {
    let chars: Vec<char> = query_json.chars().collect();
    let mut i = skip_ws(&chars, 0);
    if chars.get(i) != Some(&'{') {
        return Err("query_json must be a JSON object".to_string());
    }
    i = skip_ws(&chars, i + 1);
    let mut index: Option<u64> = None;
    if chars.get(i) != Some(&'}') {
        loop {
            i = skip_ws(&chars, i);
            let (key, next) = parse_string(&chars, i)?;
            i = skip_ws(&chars, next);
            if chars.get(i) != Some(&':') {
                return Err("expected ':' after an object key".to_string());
            }
            i = skip_ws(&chars, i + 1);
            if key == "index" {
                let (value, next) = parse_uint_literal(&chars, i)?;
                index = Some(value); // last-wins: see doc comment above.
                i = next;
            } else {
                i = skip_value(&chars, i)?;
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
    Ok(index)
}

/// [`extract_top_level_index`], mapped to the [`XnError`]
/// [`crate::engine::Engine::model_view_slide`] needs: a missing `"index"`
/// field, or one that fails to parse as a non-negative integer literal, is
/// `E_QUERY` (the same "malformed request" bucket [`parse_query_kind`]'s
/// own missing-`"kind"` case uses — the frozen v0.1 catalog has no separate
/// code for "this request's kind-specific parameter is missing/wrong-
/// shaped"). An index that parses fine but names a slide past the end of
/// the document is a *different*, later failure — [`slide_index_out_of_
/// range_error`], `E_RANGE` — deliberately not conflated with this
/// function's own parse-level `E_QUERY`.
pub(crate) fn parse_slide_index(query_json: &str) -> Result<u64, XnError> {
    match extract_top_level_index(query_json) {
        Ok(Some(index)) => Ok(index),
        Ok(None) => Err(query_error(
            "the \"slide\" query kind requires an \"index\" field",
        )),
        Err(reason) => Err(query_error(&reason)),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn extracts_kind_from_a_minimal_object() {
        assert_eq!(
            extract_top_level_kind(r#"{"kind":"meta"}"#).unwrap(),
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
            extract_top_level_kind(json).unwrap(),
            Some("slide".to_string())
        );
    }

    /// STRUCTURE, not just presence: whitespace (including newlines/tabs)
    /// between every token must not change the parse result.
    #[test]
    fn tolerates_arbitrary_whitespace_between_tokens() {
        let json = "{\n\t \"kind\"\r\n :  \"fonts\"  \n}";
        assert_eq!(
            extract_top_level_kind(json).unwrap(),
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
            extract_top_level_kind(r#"{"kind":"document","kind":"meta"}"#).unwrap(),
            Some("meta".to_string())
        );
        // And the reverse order, so this isn't secretly a
        // first-vs-second-position coincidence rather than a genuine
        // last-wins rule.
        assert_eq!(
            extract_top_level_kind(r#"{"kind":"meta","kind":"document"}"#).unwrap(),
            Some("document".to_string())
        );
    }

    #[test]
    fn missing_kind_field_is_ok_none_not_an_error() {
        assert_eq!(extract_top_level_kind(r#"{"other":1}"#).unwrap(), None);
        assert_eq!(extract_top_level_kind(r#"{}"#).unwrap(), None);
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
            extract_top_level_kind(json).unwrap(),
            Some("meta".to_string())
        );
    }

    /// Same trap, one level of nesting deeper: a `}`/`"` inside a string
    /// value that itself lives inside a nested object value.
    #[test]
    fn skips_a_nested_object_containing_a_string_with_braces_without_confusion() {
        let json = r#"{"filters":{"note":"closes with } then \" a quote"},"kind":"diagnostics"}"#;
        assert_eq!(
            extract_top_level_kind(json).unwrap(),
            Some("diagnostics".to_string())
        );
    }

    #[test]
    fn rejects_a_top_level_value_that_is_not_an_object() {
        assert!(extract_top_level_kind(r#""meta""#).is_err());
        assert!(extract_top_level_kind("42").is_err());
        assert!(extract_top_level_kind("null").is_err());
    }

    #[test]
    fn rejects_an_unterminated_object() {
        assert!(extract_top_level_kind(r#"{"kind":"meta""#).is_err());
    }

    #[test]
    fn rejects_a_kind_value_that_is_not_a_string() {
        assert!(extract_top_level_kind(r#"{"kind":5}"#).is_err());
        assert!(extract_top_level_kind(r#"{"kind":null}"#).is_err());
    }

    #[test]
    fn rejects_trailing_content_after_the_object_closes() {
        assert!(extract_top_level_kind(r#"{"kind":"meta"} garbage"#).is_err());
        assert!(extract_top_level_kind(r#"{"kind":"meta"}{"kind":"fonts"}"#).is_err());
    }

    #[test]
    fn parse_query_kind_maps_a_missing_kind_field_to_e_query() {
        let err = parse_query_kind(r#"{}"#).unwrap_err();
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
        assert!(err.record().contains("\"supported\":[\"document\""));
    }

    #[test]
    fn parse_query_kind_maps_malformed_json_to_e_query_not_a_panic() {
        let err = parse_query_kind("not json at all").unwrap_err();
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
        // "shape", not "slide" this round: "slide" is now a real,
        // implemented query kind (see `crate::engine::Engine::
        // model_view_slide`), so it is no longer a faithful example of the
        // "recognized but not yet implemented" bucket this function
        // documents. This function itself doesn't care what string it's
        // given (it never consults `SUPPORTED_KINDS` or dispatches
        // anything) -- the rename is purely about not leaving a stale,
        // now-misleading example behind.
        let err = not_yet_implemented_error("shape");
        assert_eq!(err.code(), 11);
        assert!(err.message().contains("not yet implemented"));
        assert_ne!(err.message(), unknown_kind_error("shape").message());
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

    // ---------------------------------------------------------------
    // "index" extraction (new this round: the `slide {index}` query kind).
    // ---------------------------------------------------------------

    #[test]
    fn extracts_index_from_a_minimal_object() {
        assert_eq!(
            extract_top_level_index(r#"{"kind":"slide","index":2}"#).unwrap(),
            Some(2)
        );
    }

    /// Forward compatibility, the same posture
    /// [`ignores_unrelated_fields_of_every_json_type_around_kind`] already
    /// establishes for `"kind"`: unrelated fields of every JSON type,
    /// around `"index"` in either position, must not break extraction.
    #[test]
    fn ignores_unrelated_fields_of_every_json_type_around_index() {
        let json = r#"{"kind":"slide","nested":{"a":[1,2,3],"b":null},"flag":true,"index":7,"tail":false}"#;
        assert_eq!(extract_top_level_index(json).unwrap(), Some(7));
    }

    /// STRUCTURE, not just presence: whitespace between every token must
    /// not change the parse result.
    #[test]
    fn tolerates_arbitrary_whitespace_around_index() {
        let json = "{\n\t \"index\"\r\n :  42  \n}";
        assert_eq!(extract_top_level_index(json).unwrap(), Some(42));
    }

    /// The OVERWRITE bug class this project's standing rule names: two
    /// different `"index"` values in the same object resolve
    /// deterministically to the *last* one, not the first, in both key
    /// orders (guards against an `is_none()`-guarded loop that would
    /// silently keep the first instead).
    #[test]
    fn duplicate_index_keys_resolve_to_the_last_one() {
        assert_eq!(
            extract_top_level_index(r#"{"index":1,"index":2}"#).unwrap(),
            Some(2)
        );
        assert_eq!(
            extract_top_level_index(r#"{"index":2,"index":1}"#).unwrap(),
            Some(1)
        );
    }

    #[test]
    fn missing_index_field_is_ok_none_not_an_error() {
        assert_eq!(
            extract_top_level_index(r#"{"kind":"slide"}"#).unwrap(),
            None
        );
        assert_eq!(extract_top_level_index(r#"{}"#).unwrap(), None);
    }

    #[test]
    fn zero_is_a_valid_index() {
        assert_eq!(extract_top_level_index(r#"{"index":0}"#).unwrap(), Some(0));
    }

    /// A negative literal is not "a non-negative integer" at all --
    /// API-REQ-4/5's own "indexes are 0-based everywhere" rule -- so this
    /// must be a parse error, not a value that later merely fails the
    /// bounds check the same way an oversized index would.
    #[test]
    fn rejects_a_negative_index() {
        assert!(extract_top_level_index(r#"{"index":-1}"#).is_err());
    }

    #[test]
    fn rejects_a_fractional_index() {
        assert!(extract_top_level_index(r#"{"index":1.5}"#).is_err());
    }

    #[test]
    fn rejects_an_index_that_is_a_json_string_not_a_number() {
        assert!(extract_top_level_index(r#"{"index":"2"}"#).is_err());
    }

    /// A digit string too long to fit `u64` saturates to `u64::MAX`
    /// instead of erroring -- see [`parse_uint_literal`]'s own doc comment
    /// for why that is more useful to a caller than folding it into the
    /// same `E_QUERY` bucket a truly malformed request gets.
    #[test]
    fn an_overflowing_index_literal_saturates_instead_of_erroring() {
        let json = r#"{"index":999999999999999999999999999999}"#;
        assert_eq!(extract_top_level_index(json).unwrap(), Some(u64::MAX));
    }

    #[test]
    fn parse_slide_index_maps_a_missing_index_field_to_e_query() {
        let err = parse_slide_index(r#"{"kind":"slide"}"#).unwrap_err();
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
        assert!(err.message().contains("\"index\""));
    }

    #[test]
    fn parse_slide_index_maps_a_non_integer_index_to_e_query() {
        let err = parse_slide_index(r#"{"kind":"slide","index":"nope"}"#).unwrap_err();
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
    }

    #[test]
    fn parse_slide_index_returns_the_parsed_value_on_success() {
        assert_eq!(parse_slide_index(r#"{"index":5}"#).unwrap(), 5);
    }

    #[test]
    fn slide_index_out_of_range_error_is_e_range_with_index_and_count_in_details() {
        let err = slide_index_out_of_range_error(3, 3);
        assert_eq!(err.code(), 6);
        assert_eq!(err.name(), "E_RANGE");
        assert!(err
            .record()
            .contains("\"details\":{\"index\":3,\"slide_count\":3}"));
    }

    /// The "overwriting an already-populated value" bug class again, this
    /// time for `details`: two different `(index, slide_count)` pairs must
    /// not collapse to the same record (a plausible bug if either argument
    /// were accidentally hardcoded rather than interpolated).
    #[test]
    fn slide_index_out_of_range_error_details_reflect_the_specific_values_not_a_constant() {
        let a = slide_index_out_of_range_error(5, 3);
        let b = slide_index_out_of_range_error(9, 1);
        assert_ne!(a.record(), b.record());
        assert!(a.record().contains("\"index\":5"));
        assert!(a.record().contains("\"slide_count\":3"));
        assert!(b.record().contains("\"index\":9"));
        assert!(b.record().contains("\"slide_count\":1"));
    }
}
