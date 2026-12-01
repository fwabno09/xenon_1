//! Reading the query: `kind`, options, and what is refused.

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
    let json =
        r#"{"index":5,"nested":{"a":[1,2,3],"b":null},"flag":true,"kind":"slide","tail":false}"#;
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

/// The same last-wins rule, across *different JSON types* — the case
/// the pre-[`extract_top_level_raw`] loop got wrong (it typed each
/// occurrence as it walked, so a non-string first duplicate aborted the
/// whole parse instead of losing to the later one). Both orders are
/// asserted so this is a genuine "the surviving occurrence decides"
/// rule, not a coincidence of which position happens to be a string.
#[test]
fn duplicate_kind_keys_of_mixed_json_types_still_resolve_to_the_last_one() {
    assert_eq!(
        extract_top_level_kind(r#"{"kind":5,"kind":"meta"}"#).unwrap(),
        Some("meta".to_string())
    );
    assert!(
        extract_top_level_kind(r#"{"kind":"meta","kind":5}"#).is_err(),
        "a non-string LAST occurrence must still lose the type check"
    );
}

/// `max_edge`'s own extraction (`Engine::thumbnail_png`'s one option):
/// present, absent, and negative — the negative case must come back as
/// a *value*, not a parse error, because SPEC-05 RN-REQ-8's
/// "`max_edge` <= 0 is `E_INVALID_ARG`" is the caller's judgement to
/// make.
#[test]
fn extracts_an_integer_option_including_zero_and_negative_values() {
    assert_eq!(
        extract_top_level_integer(r#"{"max_edge":128}"#, "max_edge").unwrap(),
        Some(128)
    );
    assert_eq!(
        extract_top_level_integer(r#"{}"#, "max_edge").unwrap(),
        None
    );
    assert_eq!(
        extract_top_level_integer(r#"{"other":1}"#, "max_edge").unwrap(),
        None
    );
    assert_eq!(
        extract_top_level_integer(r#"{"max_edge":0}"#, "max_edge").unwrap(),
        Some(0)
    );
    assert_eq!(
        extract_top_level_integer(r#"{"max_edge":-7}"#, "max_edge").unwrap(),
        Some(-7)
    );
}

/// The non-integer JSON shapes [`skip_value`] would happily walk past
/// must all be rejected rather than silently truncated or coerced.
#[test]
fn rejects_non_integer_json_values_for_an_integer_option() {
    for bad in [
        r#"{"max_edge":1.9}"#,
        r#"{"max_edge":1e3}"#,
        r#"{"max_edge":"256"}"#,
        r#"{"max_edge":true}"#,
        r#"{"max_edge":null}"#,
        r#"{"max_edge":[256]}"#,
        r#"{"max_edge":{"px":256}}"#,
    ] {
        assert!(
            extract_top_level_integer(bad, "max_edge").is_err(),
            "{bad} must not parse as an integer option"
        );
    }
}

/// A digit string too large for `i64` must fail loudly, never wrap or
/// saturate into the render-scale arithmetic.
#[test]
fn rejects_an_integer_option_outside_i64() {
    assert!(extract_top_level_integer(r#"{"max_edge":99999999999999999999}"#, "max_edge").is_err());
}

/// Same last-wins rule for the integer extractor, and the same
/// forward-compatible tolerance of unrelated neighbouring fields.
#[test]
fn integer_option_is_last_wins_and_ignores_unrelated_fields() {
    assert_eq!(
        extract_top_level_integer(r#"{"max_edge":64,"max_edge":256}"#, "max_edge").unwrap(),
        Some(256)
    );
    assert_eq!(
        extract_top_level_integer(
            r#"{"future":{"a":[1,2]},"max_edge":32,"scale":"1.0"}"#,
            "max_edge"
        )
        .unwrap(),
        Some(32)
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
        validate_options_object(r#"{"note":"a } brace and a \" quote","raster":false}"#).is_ok()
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
