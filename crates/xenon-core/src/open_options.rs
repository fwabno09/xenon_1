//! SPEC-07 App. L C.2 `open(blobs, opts_json)`: the `OpenOptions` grammar
//! [`crate::engine::Engine::open`] actually reads.
//!
//! **The bug this module exists to close.** `Engine::open` took `opts_json`
//! from its very first slice and never looked at it — the parameter was
//! bound to `_opts_json` and every open built `OpcLimits::default()` /
//! `XmlLimits::default()` unconditionally. That is the worst available
//! failure mode for a *limits* argument: a host that tightens a ceiling
//! (HV-REQ-2's "hosted overrides tighter", the exact reason
//! `xenon_opc::container::OpcLimits`'s own `max_total_inflated` doc comment
//! cites) got no error and no effect, so it believed it was sandboxed while
//! running wide-open defaults. Every parse failure below therefore returns a
//! typed [`XnError`]; nothing in this module ever falls back to a default it
//! was asked to replace.
//!
//! **What this slice reads, and what it still does not.** App. L C.2 names
//! four `OpenOptions` groups: resource limits (C.1), FontSet directives
//! (font blob names, embedded-font policy per D8, substitution table
//! override), and `strictness` (the spec's own word is "reserved"). Only the
//! first is implemented here, because it is the only one with a real
//! consumer today: [`crate::engine::Engine::open`] already threads
//! `OpcLimits`/`XmlLimits` into `xenon_model::package::Package::open`, and
//! `Engine` has no FontSet plumbing at all yet (`crate::fonts` is not
//! reachable from `open`). FontSet directives and `strictness` are
//! consequently *unknown fields* to this parser and are ignored by the
//! forward-compatibility rule below — an honest gap, not a claim they are
//! handled.
//!
//! **Two different strictness rules, on purpose.** App. L C.2 says of
//! `opts_json`: "unknown JSON fields are ignored (forward compatibility);
//! null/empty options means defaults", and API-REQ-28 repeats it. This
//! module follows that verbatim at the *top level* of the options object: an
//! option group it does not recognize is skipped whole (that is what lets a
//! newer caller send `{"fonts":{...},"limits":{...}}` to this engine without
//! breaking). It deliberately does **not** extend that leniency *inside* the
//! recognized `"limits"` object, where an unrecognized ceiling name is
//! [`XnCode::InvalidArg`]. The reasoning: forward compatibility protects a
//! caller from an engine that does not yet know a *feature*; a misspelled
//! ceiling name is not a feature request, it is a caller who believes a
//! ceiling is in force when it is not. API-REQ-19 makes limits engine-wide
//! and fixed at `open`, i.e. a safety property, and safety properties fail
//! closed. This is a documented, deliberate narrowing of the spec's blanket
//! sentence to the one place where "ignore it" and "silently unsandboxed"
//! are the same outcome — flagged here rather than buried, so a future
//! reviewer can overturn it on purpose instead of by accident.

use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

use crate::error::{json_string, XnCode, XnError};
use crate::json::{parse_string, parse_unsigned_integer, skip_literal, skip_value, skip_ws};

/// API-REQ-27's `stage` field for every error this module raises. Dotted
/// sub-stage form, matching the spec text's own worked example
/// (`"open.parse_slide"`) and distinguishable from the plain `"open"` stage
/// [`crate::engine::Engine::open`]'s blob-grammar and container errors carry
/// — so a caller reading an `E_INVALID_ARG` record can tell "your options
/// string is wrong" from "your attachments are wrong" without string-matching
/// the message.
const STAGE: &str = "open.options";

/// The resolved, engine-wide ceilings one `opts_json` describes: defaults
/// (`OpcLimits::default()` / `XmlLimits::default()`, i.e. SPEC-03 IO-REQ-21)
/// with every ceiling the caller named overwritten.
///
/// Both structs are carried, not merged into one, because they are enforced
/// by two different layers (`xenon-opc`'s container reader and `xenon-xml`'s
/// guard) and neither crate may see the other. The *JSON* surface flattens
/// them into a single `"limits"` object anyway — see [`LIMIT_KEYS`].
///
/// `Default` is derived, which is exactly `OpcLimits::default()` +
/// `XmlLimits::default()` field-wise — i.e. SPEC-03 IO-REQ-21's own numbers,
/// pulled from the two structs that own them rather than restated here. That
/// matters more than it looks: a hand-written literal in this file would be a
/// second copy of the ceiling table, free to drift away from the real
/// defaults the rest of the engine enforces.
#[derive(Debug, Clone, Default)]
pub(crate) struct OpenOptions {
    pub(crate) opc_limits: OpcLimits,
    pub(crate) xml_limits: XmlLimits,
}

/// Every ceiling name the `"limits"` object accepts, in the declaration
/// order of the two structs behind them (`OpcLimits`'s six, then
/// `XmlLimits`'s five).
///
/// **Why one flat object rather than `{"opc":{...},"xml":{...}}`**: App. L
/// C.1 calls these "engine-wide" limits, one set fixed at `open` and
/// enforced by every heavy operation — the split into two Rust structs is an
/// ARCH-REQ-1 layering artifact (`xenon-opc` and `xenon-xml` are siblings
/// that cannot see each other), not a distinction the caller has any reason
/// to know about. The eleven names are pairwise distinct, so the flattening
/// is lossless; [`limit_keys_are_unique_and_cover_both_structs`] pins that.
///
/// The names are the Rust field names verbatim, so there is exactly one
/// vocabulary for a ceiling across the JSON surface, the struct
/// definitions, and `ContainerError::Resource`'s own `limit` string (which
/// is what comes *back* in an `E_RESOURCE` record's `details.limit` — a
/// caller can therefore feed a name it read out of an error straight back
/// into an option).
pub(crate) const LIMIT_KEYS: &[&str] = &[
    "max_parts",
    "max_member_name_len",
    "max_eocd_scan",
    "max_total_inflated",
    "max_part_bytes",
    "max_part_ratio",
    "max_depth",
    "max_attrs_per_element",
    "max_name_len",
    "max_value_len",
    "max_nodes",
];

/// `{"supported":["max_parts",...]}` — the same "name what you *would* have
/// accepted" error-detail posture API-REQ-4/5 mandates for `model_view`'s
/// unknown query kinds and [`crate::model_view`] already implements. The
/// catalog gives `open` no query-shaped code, so the code is
/// `E_INVALID_ARG`, but the actionable detail is identical in spirit.
fn supported_limits_detail_json() -> String {
    let items: Vec<String> = LIMIT_KEYS.iter().map(|k| json_string(k)).collect();
    format!("{{\"supported\":[{}]}}", items.join(","))
}

/// `opts_json` did not parse as the `OpenOptions` envelope at all.
fn malformed_error(reason: &str) -> XnError {
    XnError::new(
        XnCode::InvalidArg,
        STAGE,
        format!("malformed open opts_json: {reason}"),
    )
}

/// A recognized `"limits"` object naming a ceiling this engine does not
/// have. See the module doc comment for why this is an error rather than a
/// forward-compatible skip.
fn unknown_limit_error(key: &str) -> XnError {
    XnError::with_details(
        XnCode::InvalidArg,
        STAGE,
        format!(
            "unknown engine limit \"limits.{key}\"; a limit that is not applied \
             is not a limit, so this is rejected rather than ignored"
        ),
        &supported_limits_detail_json(),
    )
}

/// A recognized ceiling whose value is not a usable count. `details` names
/// the offending option with its full dotted path so a caller with a large
/// options object does not have to guess which one it was.
fn bad_limit_value_error(key: &str, reason: &str) -> XnError {
    XnError::with_details(
        XnCode::InvalidArg,
        STAGE,
        format!("engine limit \"limits.{key}\" {reason}"),
        &format!("{{\"option\":{}}}", json_string(&format!("limits.{key}"))),
    )
}

/// `u64` (what [`parse_unsigned_integer`] yields) down to the narrower type
/// a particular ceiling field uses, reporting the overflow against the
/// option's own name instead of silently saturating.
fn narrow_u32(key: &str, value: u64) -> Result<u32, XnError> {
    u32::try_from(value).map_err(|_| {
        bad_limit_value_error(
            key,
            &format!("value {value} is outside this ceiling's u32 range"),
        )
    })
}

/// See [`narrow_u32`]. `usize` is target-dependent, so this really can fail
/// on a 32-bit build (wasm32, the binding target API-REQ-11 names) for a
/// value that would be fine on a 64-bit host — reported, never truncated.
fn narrow_usize(key: &str, value: u64) -> Result<usize, XnError> {
    usize::try_from(value).map_err(|_| {
        bad_limit_value_error(
            key,
            &format!("value {value} is outside this target's usize range"),
        )
    })
}

/// Apply one `"limits"` entry. Assignment is unconditional and cumulative
/// over whatever `opts` already holds: a ceiling named twice (in one
/// `"limits"` object, or across two of them in the same envelope) therefore
/// resolves to the **last** occurrence, and a ceiling named once leaves the
/// other ten at their defaults. Both halves of that rule are deliberate —
/// last-wins matches [`crate::model_view::extract_top_level_kind`]'s own
/// documented duplicate-key behavior (and every mainstream JSON decoder a
/// caller is likely to have encoded with), and partial override is what
/// makes `{"limits":{"max_parts":16}}` mean "tighten this one ceiling"
/// rather than "zero the other ten", which is the reading that would turn a
/// one-line option into an unopenable engine.
fn assign_limit(opts: &mut OpenOptions, key: &str, value: u64) -> Result<(), XnError> {
    match key {
        "max_parts" => opts.opc_limits.max_parts = value,
        "max_member_name_len" => opts.opc_limits.max_member_name_len = narrow_usize(key, value)?,
        "max_eocd_scan" => opts.opc_limits.max_eocd_scan = narrow_usize(key, value)?,
        "max_total_inflated" => opts.opc_limits.max_total_inflated = value,
        "max_part_bytes" => opts.opc_limits.max_part_bytes = value,
        "max_part_ratio" => opts.opc_limits.max_part_ratio = value,
        "max_depth" => opts.xml_limits.max_depth = narrow_u32(key, value)?,
        "max_attrs_per_element" => opts.xml_limits.max_attrs_per_element = narrow_u32(key, value)?,
        "max_name_len" => opts.xml_limits.max_name_len = narrow_usize(key, value)?,
        "max_value_len" => opts.xml_limits.max_value_len = narrow_usize(key, value)?,
        "max_nodes" => opts.xml_limits.max_nodes = value,
        other => return Err(unknown_limit_error(other)),
    }
    Ok(())
}

/// Parse the `"limits"` object's body starting at `chars[i] == '{'`,
/// applying every entry to `opts`. Returns the index just past the closing
/// `}`.
fn parse_limits_object(chars: &[char], i: usize, opts: &mut OpenOptions) -> Result<usize, XnError> {
    if chars.get(i) != Some(&'{') {
        return Err(malformed_error(
            "\"limits\" must be a JSON object of ceiling-name/integer pairs",
        ));
    }
    let mut j = skip_ws(chars, i + 1);
    if chars.get(j) == Some(&'}') {
        return Ok(j + 1);
    }
    loop {
        j = skip_ws(chars, j);
        let (key, next) = parse_string(chars, j).map_err(|r| malformed_error(&r))?;
        j = skip_ws(chars, next);
        if chars.get(j) != Some(&':') {
            return Err(malformed_error("expected ':' after a \"limits\" key"));
        }
        // The name is checked before the value so a typo'd ceiling reports
        // the typo (with the supported list) rather than complaining about
        // whatever value happened to follow it.
        if !LIMIT_KEYS.contains(&key.as_str()) {
            return Err(unknown_limit_error(&key));
        }
        j = skip_ws(chars, j + 1);
        let (value, next) = parse_unsigned_integer(chars, j)
            .map_err(|reason| bad_limit_value_error(&key, &reason))?;
        assign_limit(opts, &key, value)?;
        j = skip_ws(chars, next);
        match chars.get(j) {
            Some(',') => j += 1,
            Some('}') => return Ok(j + 1),
            _ => {
                return Err(malformed_error(
                    "expected ',' or '}' in the \"limits\" object",
                ))
            }
        }
    }
}

/// Parse `opts_json` into the engine-wide ceilings
/// [`crate::engine::Engine::open`] hands to
/// `xenon_model::package::Package::open` (and, per API-REQ-19, retains for
/// every later operation).
///
/// Accepted envelopes: an empty or whitespace-only string, the literal
/// `null`, and any JSON object — App. L C.2's "null/empty options means
/// defaults", spelled out for both spellings a caller might reach for.
/// Anything else (a bare number, an array, trailing content after the
/// object, a stray comma) is [`XnCode::InvalidArg`]: strictness here catches
/// the caller mistake instead of pretending it asked for defaults.
///
/// # Errors
/// [`XnCode::InvalidArg`] when the envelope does not parse, when `"limits"`
/// is not an object, when it names a ceiling outside [`LIMIT_KEYS`], or when
/// a ceiling's value is not a non-negative integer inside that ceiling's own
/// range. Never returns defaults on any of those paths.
pub(crate) fn parse_open_options(opts_json: &str) -> Result<OpenOptions, XnError> {
    let mut opts = OpenOptions::default();
    let chars: Vec<char> = opts_json.chars().collect();
    let mut i = skip_ws(&chars, 0);

    // "null/empty options means defaults" (App. L C.2), both spellings.
    if i == chars.len() {
        return Ok(opts);
    }
    if chars.get(i) == Some(&'n') {
        let next = skip_literal(&chars, i, "null").map_err(|r| malformed_error(&r))?;
        if skip_ws(&chars, next) != chars.len() {
            return Err(malformed_error(
                "trailing content after a null options value",
            ));
        }
        return Ok(opts);
    }
    if chars.get(i) != Some(&'{') {
        return Err(malformed_error(
            "opts_json must be a JSON object, or empty/null for defaults",
        ));
    }

    i = skip_ws(&chars, i + 1);
    if chars.get(i) == Some(&'}') {
        i += 1;
    } else {
        loop {
            i = skip_ws(&chars, i);
            let (key, next) = parse_string(&chars, i).map_err(|r| malformed_error(&r))?;
            i = skip_ws(&chars, next);
            if chars.get(i) != Some(&':') {
                return Err(malformed_error("expected ':' after an options key"));
            }
            i = skip_ws(&chars, i + 1);
            if key == "limits" {
                i = parse_limits_object(&chars, i, &mut opts)?;
            } else {
                // API-REQ-28 / App. L C.2 forward compatibility: an option
                // group this engine does not implement (FontSet directives,
                // `strictness`, anything added after v0.1) is skipped whole.
                // See the module doc comment for why the same leniency stops
                // at the boundary of the `"limits"` object.
                i = skip_value(&chars, i).map_err(|r| malformed_error(&r))?;
            }
            i = skip_ws(&chars, i);
            match chars.get(i) {
                Some(',') => i += 1,
                Some('}') => {
                    i += 1;
                    break;
                }
                _ => return Err(malformed_error("expected ',' or '}' in the options object")),
            }
        }
    }

    if skip_ws(&chars, i) != chars.len() {
        return Err(malformed_error(
            "trailing content after the top-level options object",
        ));
    }
    Ok(opts)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// The flattening in [`LIMIT_KEYS`] is only lossless if the two structs'
    /// field names are pairwise distinct, and only complete if every field of
    /// both is listed. Both halves are checked here rather than assumed:
    /// uniqueness directly, coverage by counting against the two structs'
    /// documented field counts (six + five).
    #[test]
    fn limit_keys_are_unique_and_cover_both_structs() {
        let mut sorted = LIMIT_KEYS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            LIMIT_KEYS.len(),
            "a duplicated ceiling name would make the flat \"limits\" object ambiguous"
        );
        assert_eq!(
            LIMIT_KEYS.len(),
            11,
            "OpcLimits has six ceilings and XmlLimits five; update this test with the struct"
        );
    }

    /// Every name [`LIMIT_KEYS`] advertises must actually be assignable —
    /// otherwise the error detail would promise a ceiling that
    /// [`assign_limit`]'s `match` still rejects.
    #[test]
    fn every_advertised_limit_key_is_actually_assignable() {
        for key in LIMIT_KEYS {
            let mut opts = OpenOptions::default();
            assign_limit(&mut opts, key, 7)
                .unwrap_or_else(|e| panic!("{key} is advertised but not assignable: {e}"));
        }
    }

    /// Each key must reach its OWN field: a copy-paste slip in
    /// [`assign_limit`]'s match arms (two arms writing the same field) would
    /// pass a per-key smoke test but is caught here, because setting exactly
    /// one key must leave the other ten at their defaults.
    #[test]
    fn each_limit_key_writes_exactly_one_field_and_leaves_the_rest_default() {
        let defaults = OpenOptions::default();
        for key in LIMIT_KEYS {
            let mut opts = OpenOptions::default();
            assign_limit(&mut opts, key, 7).unwrap();
            let changed = [
                (
                    "max_parts",
                    opts.opc_limits.max_parts != defaults.opc_limits.max_parts,
                ),
                (
                    "max_member_name_len",
                    opts.opc_limits.max_member_name_len != defaults.opc_limits.max_member_name_len,
                ),
                (
                    "max_eocd_scan",
                    opts.opc_limits.max_eocd_scan != defaults.opc_limits.max_eocd_scan,
                ),
                (
                    "max_total_inflated",
                    opts.opc_limits.max_total_inflated != defaults.opc_limits.max_total_inflated,
                ),
                (
                    "max_part_bytes",
                    opts.opc_limits.max_part_bytes != defaults.opc_limits.max_part_bytes,
                ),
                (
                    "max_part_ratio",
                    opts.opc_limits.max_part_ratio != defaults.opc_limits.max_part_ratio,
                ),
                (
                    "max_depth",
                    opts.xml_limits.max_depth != defaults.xml_limits.max_depth,
                ),
                (
                    "max_attrs_per_element",
                    opts.xml_limits.max_attrs_per_element
                        != defaults.xml_limits.max_attrs_per_element,
                ),
                (
                    "max_name_len",
                    opts.xml_limits.max_name_len != defaults.xml_limits.max_name_len,
                ),
                (
                    "max_value_len",
                    opts.xml_limits.max_value_len != defaults.xml_limits.max_value_len,
                ),
                (
                    "max_nodes",
                    opts.xml_limits.max_nodes != defaults.xml_limits.max_nodes,
                ),
            ];
            let touched: Vec<&str> = changed
                .iter()
                .filter(|(_, differs)| *differs)
                .map(|(name, _)| *name)
                .collect();
            assert_eq!(
                touched,
                vec![*key],
                "setting {key:?} to 7 must change exactly that one field"
            );
        }
    }

    #[test]
    fn empty_and_null_and_empty_object_options_all_mean_defaults() {
        let defaults = OpenOptions::default();
        for spelling in ["", "   ", "\n\t", "null", " null ", "{}", " { } "] {
            let opts = parse_open_options(spelling)
                .unwrap_or_else(|e| panic!("{spelling:?} must mean defaults: {e}"));
            assert_eq!(
                opts.opc_limits.max_parts, defaults.opc_limits.max_parts,
                "{spelling:?}"
            );
            assert_eq!(
                opts.xml_limits.max_depth, defaults.xml_limits.max_depth,
                "{spelling:?}"
            );
        }
    }

    /// API-REQ-28 forward compatibility at the TOP level: an option group
    /// this engine has no implementation for is skipped, and — the part that
    /// matters — the `"limits"` sitting next to it is still applied. A skip
    /// that swallowed the rest of the object would pass a "did not error"
    /// test but fail this one.
    #[test]
    fn unknown_top_level_option_groups_are_skipped_without_losing_limits() {
        let opts = parse_open_options(
            r#"{"fonts":{"blobs":["a","b"],"policy":null},"strictness":"lax","limits":{"max_parts":16},"trailing_future":[1,2,{"deep":true}]}"#,
        )
        .expect("unknown groups are ignored for forward compatibility");
        assert_eq!(opts.opc_limits.max_parts, 16);
        // ...and nothing else moved.
        assert_eq!(
            opts.xml_limits.max_depth,
            XmlLimits::default().max_depth,
            "an unrelated group must not disturb the other ceilings"
        );
    }

    /// The OVERWRITE/ORDER rule, both spellings: a ceiling named twice
    /// resolves to the LAST value, whether the repetition is inside one
    /// `"limits"` object or across two of them. Asserted in both directions
    /// so this cannot pass by coincidence of which value is larger.
    #[test]
    fn a_repeated_ceiling_resolves_to_the_last_occurrence() {
        let opts = parse_open_options(r#"{"limits":{"max_parts":9999,"max_parts":16}}"#).unwrap();
        assert_eq!(opts.opc_limits.max_parts, 16);
        let opts = parse_open_options(r#"{"limits":{"max_parts":16,"max_parts":9999}}"#).unwrap();
        assert_eq!(opts.opc_limits.max_parts, 9999);
        let opts = parse_open_options(r#"{"limits":{"max_parts":9999},"limits":{"max_parts":16}}"#)
            .unwrap();
        assert_eq!(opts.opc_limits.max_parts, 16);
        let opts = parse_open_options(r#"{"limits":{"max_parts":16},"limits":{"max_parts":9999}}"#)
            .unwrap();
        assert_eq!(opts.opc_limits.max_parts, 9999);
    }

    /// Two `"limits"` objects naming DIFFERENT ceilings merge rather than the
    /// second replacing the first wholesale — the documented cumulative rule
    /// in [`assign_limit`]'s comment, pinned so a future rewrite cannot
    /// change it silently.
    #[test]
    fn two_limits_objects_naming_different_ceilings_both_apply() {
        let opts =
            parse_open_options(r#"{"limits":{"max_parts":16},"limits":{"max_depth":4}}"#).unwrap();
        assert_eq!(opts.opc_limits.max_parts, 16);
        assert_eq!(opts.xml_limits.max_depth, 4);
    }

    #[test]
    fn a_misspelled_ceiling_name_is_rejected_and_names_the_supported_list() {
        let err = parse_open_options(r#"{"limits":{"max_partz":16}}"#).unwrap_err();
        assert_eq!(err.code(), 1);
        assert_eq!(err.name(), "E_INVALID_ARG");
        assert_eq!(err.stage(), "open.options");
        assert!(err.message().contains("max_partz"), "{}", err.message());
        assert!(err.record().contains("\"supported\":[\"max_parts\""));
    }

    #[test]
    fn a_ceiling_value_that_is_not_a_non_negative_integer_is_rejected() {
        for bad in [
            r#"{"limits":{"max_parts":"lots"}}"#,
            r#"{"limits":{"max_parts":-1}}"#,
            r#"{"limits":{"max_parts":1.5}}"#,
            r#"{"limits":{"max_parts":1e6}}"#,
            r#"{"limits":{"max_parts":true}}"#,
            r#"{"limits":{"max_parts":null}}"#,
            r#"{"limits":{"max_parts":[16]}}"#,
        ] {
            let err = parse_open_options(bad)
                .err()
                .unwrap_or_else(|| panic!("{bad} must be rejected"));
            assert_eq!(err.code(), 1, "{bad}");
            assert_eq!(err.stage(), "open.options", "{bad}");
        }
    }

    /// The narrowing boundary: `max_depth` is a `u32`, so `u32::MAX` is fine
    /// and one past it is a typed error naming the option — never a silent
    /// truncation to a *smaller* (i.e. tighter than requested, or worse,
    /// wrapped-to-tiny) ceiling.
    #[test]
    fn a_ceiling_past_its_own_type_range_is_rejected_not_truncated() {
        let ok = parse_open_options(r#"{"limits":{"max_depth":4294967295}}"#).unwrap();
        assert_eq!(ok.xml_limits.max_depth, u32::MAX);
        let err = parse_open_options(r#"{"limits":{"max_depth":4294967296}}"#).unwrap_err();
        assert_eq!(err.code(), 1);
        assert!(err.message().contains("u32 range"), "{}", err.message());
        assert!(err.record().contains(r#""option":"limits.max_depth""#));
    }

    #[test]
    fn a_limits_value_that_is_not_an_object_is_rejected() {
        for bad in [
            r#"{"limits":16}"#,
            r#"{"limits":"max_parts=16"}"#,
            r#"{"limits":[{"max_parts":16}]}"#,
            r#"{"limits":null}"#,
        ] {
            let err = parse_open_options(bad)
                .err()
                .unwrap_or_else(|| panic!("{bad} must be rejected"));
            assert_eq!(err.code(), 1, "{bad}");
        }
    }

    #[test]
    fn a_malformed_envelope_is_rejected_rather_than_read_as_defaults() {
        for bad in [
            "not json at all",
            "[]",
            "42",
            "true",
            r#""limits""#,
            r#"{"limits":{"max_parts":16}"#,
            r#"{"limits":{"max_parts":16},}"#,
            r#"{"limits":{"max_parts":16}} garbage"#,
            r#"{"limits":{"max_parts":16}}{"limits":{"max_depth":4}}"#,
            "nul",
            "nullx",
        ] {
            let err = parse_open_options(bad)
                .err()
                .unwrap_or_else(|| panic!("{bad:?} must be rejected, not read as defaults"));
            assert_eq!(err.code(), 1, "{bad:?}");
            assert_eq!(err.name(), "E_INVALID_ARG", "{bad:?}");
            assert_eq!(err.stage(), "open.options", "{bad:?}");
        }
    }

    /// Whitespace between every token must not change the parse — the same
    /// structural check [`crate::model_view`]'s own parser tests carry.
    #[test]
    fn tolerates_arbitrary_whitespace_between_tokens() {
        let opts = parse_open_options("{\n\t \"limits\" \r\n : {  \"max_parts\"  :\t16 \n } \n}")
            .expect("whitespace is insignificant");
        assert_eq!(opts.opc_limits.max_parts, 16);
    }

    /// Zero is a legal (if hostile-to-yourself) ceiling: this parser's job is
    /// to transmit the caller's intent faithfully, not to invent a floor no
    /// spec text defines. Recorded as a test so the permissiveness is a
    /// decision rather than an oversight.
    #[test]
    fn a_zero_ceiling_is_accepted_and_transmitted_verbatim() {
        let opts = parse_open_options(r#"{"limits":{"max_parts":0,"max_nodes":0}}"#).unwrap();
        assert_eq!(opts.opc_limits.max_parts, 0);
        assert_eq!(opts.xml_limits.max_nodes, 0);
    }
}
