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
//! **Deliberately not a general-purpose JSON library.** The scanner this
//! module drives ([`crate::json`]) *does* walk arbitrarily nested
//! objects/arrays/strings/numbers/literals correctly (API-REQ-28's own
//! "Unknown JSON option fields are ignored" forward-compatibility rule
//! means a caller's `{"kind":"slide","index":5,"future":{"nested":[1,2]}}`
//! must not fail just because this slice doesn't understand `index` or
//! `future`), but it never *materializes* a general JSON value type and is
//! not `pub` outside this crate — this module exists solely to answer one
//! question: "what string, if any, is `query_json`'s top-level `\"kind\"`
//! field?" A real JSON-value model (for `slide`/`shape`/`text`/
//! `diagnostics` query *parameters*, and for the eventual response bodies
//! those kinds would need) is exactly the "hand-rolled JSON responder...
//! for one simple query" scope line that run's task brief drew, on
//! purpose — a second, larger hand-rolled parser is not free of bugs
//! either, and every kind past `meta` still needs one before it can do
//! anything real.
//!
//! **Where the scanner itself now lives** (moved this run, unchanged in
//! behavior): `skip_ws`/`parse_string`/`skip_value`/`skip_container` and
//! friends were private to this module until [`crate::open_options`]
//! became a second caller that needed the identical primitives to read
//! `Engine::open`'s `opts_json`. They moved verbatim into [`crate::json`]
//! rather than being copied — the same "same crate, same JSON posture, one
//! escaper" reasoning [`crate::error::json_escape_into`] already records
//! for the writing side. Every parser test below still exercises them
//! through [`extract_top_level_kind`], which is how the move is known to
//! have been faithful.

use crate::error::{json_string, XnCode, XnError};
use crate::json::{parse_string, skip_value, skip_ws};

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
