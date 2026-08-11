//! SPEC-07 §"The read / tool-call API" (API-REQ-4/5): the query-kind
//! grammar for [`crate::engine::Engine::model_view`].
//!
//! **This run's real slice**: a hand-rolled (no `serde_json` — none exists
//! anywhere in this workspace yet, `crate::error`'s own doc comment says
//! the same) recursive-descent parse of the `query_json` envelope, enough
//! to extract the top-level `"kind"` string field per API-REQ-4/5's own
//! grammar ("`model_view` query kinds v0.1: `document`, `slide` {index},
//! `shape` {object_id}, `text` {object_id}, `diagnostics` {filters},
//! `fonts`, and the read-only `meta` kind ... unknown kinds return
//! `E_QUERY` with the supported list in the error detail"), plus the one
//! query kind [`crate::engine::Engine::model_view`] actually answers this
//! run: `meta`. The other six kinds parse fine (this module doesn't care
//! what "index"/"object_id"/"filters" values, if present, actually are —
//! it only needs the outer `"kind"` field) but `Engine::model_view` itself
//! reports them as a *documented, not-yet-implemented* case, distinct from
//! a truly unrecognized string — see [`not_yet_implemented_error`]'s own
//! doc comment for why both still map to the same `E_QUERY` catalog code.
//!
//! **Deliberately not a general-purpose JSON library.** The parser below
//! (`skip_value`/`skip_container`) *does* walk arbitrarily nested
//! objects/arrays/strings/numbers/literals correctly (API-REQ-28's own
//! "Unknown JSON option fields are ignored" forward-compatibility rule
//! means a caller's `{"kind":"slide","index":5,"future":{"nested":[1,2]}}`
//! must not fail just because this slice doesn't understand `index` or
//! `future`), but it never *materializes* a general JSON value type, never
//! parses numbers into a Rust numeric type, and is not `pub` outside this
//! crate — it exists solely to answer one question: "what string, if any,
//! is `query_json`'s top-level `\"kind\"` field?" A real JSON-value model
//! (for `slide`/`shape`/`text`/`diagnostics` query *parameters*, and for
//! the eventual response bodies those kinds would need) is exactly the
//! "hand-rolled JSON responder... for one simple query" scope line this
//! run's task brief drew, on purpose — a second, larger hand-rolled parser
//! is not free of bugs either, and every kind past `meta` still needs one
//! before it can do anything real.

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
/// except `"meta"`, this run). Honesty over silence: the spec's own six-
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
///
/// `pub(crate)` (with [`parse_string`], [`skip_number`], and [`skip_value`]
/// below) as of the `render_png` slice: [`crate::render_opts`] needs the
/// same four scanning primitives to read `render_png`'s own `opts_json`
/// envelope, and a second hand-rolled copy of a JSON scanner in this crate
/// is exactly what [`crate::error::json_escape_into`]'s own `pub(crate)`
/// promotion already refused for the escaping direction ("same crate, same
/// JSON posture, one escaper"). The module doc comment's "not `pub`
/// outside this crate" line still holds verbatim — `pub(crate)` is not a
/// public API commitment, and no general JSON *value* model is exposed
/// here either way.
pub(crate) fn skip_ws(chars: &[char], mut i: usize) -> usize {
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
pub(crate) fn parse_string(chars: &[char], i: usize) -> Result<(String, usize), String> {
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
pub(crate) fn skip_number(chars: &[char], mut i: usize) -> Result<usize, String> {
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
pub(crate) fn skip_value(chars: &[char], i: usize) -> Result<usize, String> {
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
/// **Why this lives in a module named for `model_view`**: the JSON scanner
/// it needs (`skip_container`/`skip_value`/`parse_string`) is here, and is
/// the only one in this workspace. A second, separately-written copy next
/// to its other caller would be a second home for the same string-escape
/// and nesting bugs — the exact trap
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
        let err = not_yet_implemented_error("slide");
        assert_eq!(err.code(), 11);
        assert!(err.message().contains("not yet implemented"));
        assert_ne!(err.message(), unknown_kind_error("slide").message());
    }

    /// API-REQ-28's forward-compatibility rule, applied to an *options*
    /// envelope rather than a query one: an object whose every field this
    /// engine slice ignores must still validate, at any nesting depth and
    /// with every JSON value type present. `{}` in particular is the
    /// envelope [`crate::engine::Engine::verify`]'s own real-fixture tests
    /// pass.
    #[test]
    fn validate_options_object_accepts_empty_and_arbitrary_option_objects() {
        assert!(validate_options_object("{}").is_ok());
        assert!(validate_options_object(r#"{"raster":false}"#).is_ok());
        assert!(validate_options_object(
            r#"{"raster":true,"reference":{"blob_names":["ref1","ref2"]},"tolerances_version":"0.1","checks":["off-slide"],"future":null}"#
        )
        .is_ok());
        // Whitespace (including newlines/tabs) between every token.
        assert!(validate_options_object("  {\n\t\"raster\" : false\r\n}  ").is_ok());
    }

    /// Not-an-object shapes are the caller mistake App. L C.6.4 assigns
    /// `E_INVALID_ARG` — including the empty string, which is the single
    /// most likely accidental argument.
    #[test]
    fn validate_options_object_rejects_values_that_are_not_a_json_object() {
        assert!(validate_options_object("").is_err());
        assert!(validate_options_object("   ").is_err());
        assert!(validate_options_object("null").is_err());
        assert!(validate_options_object("42").is_err());
        assert!(validate_options_object(r#""raster""#).is_err());
        assert!(validate_options_object(r#"[{"raster":false}]"#).is_err());
    }

    /// Structurally broken objects, and the two-top-level-values case a
    /// naive "starts with `{`" check would wave through.
    #[test]
    fn validate_options_object_rejects_truncated_and_doubled_envelopes() {
        assert!(validate_options_object(r#"{"raster":false"#).is_err());
        assert!(validate_options_object(r#"{"raster":}"#).is_err());
        assert!(validate_options_object(r#"{raster:false}"#).is_err());
        assert!(validate_options_object(r#"{"raster":false,}"#).is_err());
        assert!(validate_options_object(r#"{"raster":false} {"raster":true}"#).is_err());
        assert!(validate_options_object(r#"{"raster":false} trailing"#).is_err());
    }

    /// The same string-awareness trap the query-side scanner tests pin: a
    /// `}` living inside a string *value* must not be mistaken for the
    /// envelope's own closing brace (which would make the doubled-envelope
    /// rejection above fire on a perfectly legal single object).
    #[test]
    fn validate_options_object_is_string_aware_not_brace_counting() {
        assert!(
            validate_options_object(r#"{"note":"a } brace and a \" quote","raster":false}"#)
                .is_ok()
        );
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
