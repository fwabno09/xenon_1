//! CO-REQ-8 corpus manifest schema validation.
//!
//! Validates the JSON shape spec13.tex's CO-REQ-8 defines:
//! `{id, sha256, bucket, source{kind, url?, ref?}, licence{spdx?,
//! terms_ref}, redistributable, sensitivity, oracle, feature_tags[],
//! expected{behavior_ref}, added, retired?{date, reason, successor?}}`.
//!
//! Extra fields beyond this set (this project's current manifests also
//! carry `intake`, `intent`, `notes`) are tolerated, not rejected --
//! CO-REQ-8 defines the required machine-readable core, not a closed
//! field set, and rejecting project-specific extensions would make every
//! existing manifest in `corpus/00_smoke` "invalid" for no CO-REQ-8 reason.

use crate::json::Json;

const VALID_SENSITIVITY: &[&str] = &["none", "review"];
const VALID_ORACLE: &[&str] = &[
    "spec",
    "invariant",
    "observed",
    "regression",
    "security",
    "perf",
];
const VALID_SOURCE_KIND: &[&str] = &["public", "synthetic", "donated"];

/// A manifest that has passed schema validation, holding just the fields
/// the corpus-level cross-checks (`corpus.rs`) need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestSummary {
    pub id: String,
    pub bucket: String,
    pub sha256: String,
}

/// Validates a parsed manifest document against CO-REQ-8's schema.
///
/// Returns every violation found (not just the first), so a single run
/// reports the full defect list -- matching the spec's own "manifest CI
/// validation (schema + hash match)" acceptance bar, where "schema" means
/// every field, not "stop at the first miss".
pub fn validate_schema(doc: &Json) -> Result<ManifestSummary, Vec<String>> {
    let mut errors: Vec<String> = Vec::new();

    if doc.as_object().is_none() {
        return Err(vec![
            "top-level manifest value must be a JSON object".to_string()
        ]);
    }

    let id = require_string(doc, "id", &mut errors);
    let sha256 = require_string(doc, "sha256", &mut errors);
    let bucket = require_string(doc, "bucket", &mut errors);

    if let Some(sha) = &sha256 {
        if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            errors.push(format!(
                "sha256 must be exactly 64 hex characters, got {:?} ({} chars)",
                sha,
                sha.len()
            ));
        } else if sha.chars().any(|c| c.is_ascii_uppercase()) {
            errors.push(format!("sha256 must be lowercase hex, got {sha:?}"));
        }
    }

    match doc.get("source") {
        Some(source) if source.as_object().is_some() => {
            if let Some(kind) = require_string(source, "kind", &mut errors) {
                if !VALID_SOURCE_KIND.contains(&kind.as_str()) {
                    errors.push(format!(
                        "source.kind must be one of {VALID_SOURCE_KIND:?}, got {kind:?}"
                    ));
                }
            }
        }
        Some(_) => errors.push("source must be an object".to_string()),
        None => errors.push("missing required field: source".to_string()),
    }

    match doc.get("licence") {
        Some(licence) if licence.as_object().is_some() => {
            require_string(licence, "terms_ref", &mut errors);
        }
        Some(_) => errors.push("licence must be an object".to_string()),
        None => errors.push("missing required field: licence".to_string()),
    }

    match doc.get("redistributable") {
        Some(Json::Bool(_)) => {}
        Some(_) => errors.push("redistributable must be a boolean".to_string()),
        None => errors.push("missing required field: redistributable".to_string()),
    }

    if let Some(sensitivity) = require_string(doc, "sensitivity", &mut errors) {
        if !VALID_SENSITIVITY.contains(&sensitivity.as_str()) {
            errors.push(format!(
                "sensitivity must be one of {VALID_SENSITIVITY:?}, got {sensitivity:?}"
            ));
        }
    }

    if let Some(oracle) = require_string(doc, "oracle", &mut errors) {
        if !VALID_ORACLE.contains(&oracle.as_str()) {
            errors.push(format!(
                "oracle must be one of {VALID_ORACLE:?}, got {oracle:?}"
            ));
        }
    }

    match doc.get("feature_tags") {
        Some(Json::Array(items)) => {
            for (i, item) in items.iter().enumerate() {
                if item.as_str().is_none() {
                    errors.push(format!("feature_tags[{i}] must be a string"));
                }
            }
        }
        Some(_) => errors.push("feature_tags must be an array".to_string()),
        None => errors.push("missing required field: feature_tags".to_string()),
    }

    match doc.get("expected") {
        Some(expected) if expected.as_object().is_some() => {
            require_string(expected, "behavior_ref", &mut errors);
        }
        Some(_) => errors.push("expected must be an object".to_string()),
        None => errors.push("missing required field: expected".to_string()),
    }

    if let Some(added) = require_string(doc, "added", &mut errors) {
        if !is_iso_date(&added) {
            errors.push(format!(
                "added must be an ISO YYYY-MM-DD date, got {added:?}"
            ));
        }
    }

    // `retired` is optional, but if present must carry its own required
    // sub-fields (CO-REQ-8: `retired?{date, reason, successor?}`).
    if let Some(retired) = doc.get("retired") {
        match retired.as_object() {
            Some(_) => {
                if let Some(date) = require_string(retired, "date", &mut errors) {
                    if !is_iso_date(&date) {
                        errors.push(format!(
                            "retired.date must be an ISO YYYY-MM-DD date, got {date:?}"
                        ));
                    }
                }
                require_string(retired, "reason", &mut errors);
                if let Some(successor) = retired.get("successor") {
                    if successor.as_str().is_none() {
                        errors.push("retired.successor must be a string when present".to_string());
                    }
                }
            }
            None => errors.push("retired must be an object when present".to_string()),
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    // Every `require_string` call above succeeded (errors is empty), so
    // these are all `Some`.
    Ok(ManifestSummary {
        id: id.unwrap_or_default(),
        bucket: bucket.unwrap_or_default(),
        sha256: sha256.unwrap_or_default(),
    })
}

/// Reads a required string field from an object-shaped `Json` value,
/// pushing a descriptive error (and returning `None`) if it is absent or
/// not a string.
fn require_string(doc: &Json, key: &str, errors: &mut Vec<String>) -> Option<String> {
    match doc.get(key) {
        Some(Json::String(s)) => Some(s.clone()),
        Some(_) => {
            errors.push(format!("field {key:?} must be a string"));
            None
        }
        None => {
            errors.push(format!("missing required field: {key}"));
            None
        }
    }
}

/// Structural (not just lexical) ISO-8601 calendar-date check: 4 digits,
/// '-', 2 digits, '-', 2 digits, with month/day range checks. Deliberately
/// not a full calendar validator (no leap-year day-count check) -- that
/// level of precision is not what CO-REQ-8 needs; catching `2026-13-40` or
/// `07-24-2026` (wrong order) is.
fn is_iso_date(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 10 {
        return false;
    }
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits_ok = |slice: &[u8]| slice.iter().all(|b| b.is_ascii_digit());
    if !digits_ok(&bytes[0..4]) || !digits_ok(&bytes[5..7]) || !digits_ok(&bytes[8..10]) {
        return false;
    }
    let month: u32 = s[5..7].parse().unwrap_or(0);
    let day: u32 = s[8..10].parse().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn valid_manifest_json() -> &'static str {
        r#"{
          "id": "00_smoke/minimal",
          "sha256": "2ccc090242bcb411a1960cfda3b461e0e32226434fd04bba482bd8e542058a7c",
          "bucket": "00_smoke",
          "source": { "kind": "synthetic", "ref": "tools/fixture-src/00_smoke/minimal" },
          "licence": { "spdx": "Apache-2.0", "terms_ref": "workspace licence" },
          "redistributable": true,
          "sensitivity": "none",
          "oracle": "invariant",
          "feature_tags": ["presentation", "slide"],
          "expected": { "behavior_ref": "TC-PRES-1" },
          "added": "2026-07-24"
        }"#
    }

    #[test]
    fn accepts_a_valid_manifest() {
        let doc = parse(valid_manifest_json()).unwrap();
        let summary = validate_schema(&doc).unwrap();
        assert_eq!(summary.id, "00_smoke/minimal");
        assert_eq!(summary.bucket, "00_smoke");
        assert_eq!(summary.sha256.len(), 64);
    }

    #[test]
    fn accepts_the_optional_retired_block() {
        let json = valid_manifest_json().replace(
            "\"added\": \"2026-07-24\"",
            "\"added\": \"2026-07-24\", \"retired\": {\"date\": \"2026-08-01\", \"reason\": \"superseded\"}",
        );
        let doc = parse(&json).unwrap();
        assert!(validate_schema(&doc).is_ok());
    }

    #[test]
    fn rejects_missing_required_field() {
        let json = valid_manifest_json().replace("\"bucket\": \"00_smoke\",", "");
        let doc = parse(&json).unwrap();
        let errs = validate_schema(&doc).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("bucket")), "{errs:?}");
    }

    #[test]
    fn rejects_bad_sha256_length() {
        let json = valid_manifest_json().replace(
            "2ccc090242bcb411a1960cfda3b461e0e32226434fd04bba482bd8e542058a7c",
            "deadbeef",
        );
        let doc = parse(&json).unwrap();
        let errs = validate_schema(&doc).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("sha256")), "{errs:?}");
    }

    #[test]
    fn rejects_unknown_oracle_value() {
        let json =
            valid_manifest_json().replace("\"oracle\": \"invariant\"", "\"oracle\": \"vibes\"");
        let doc = parse(&json).unwrap();
        let errs = validate_schema(&doc).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("oracle")), "{errs:?}");
    }

    #[test]
    fn rejects_unknown_sensitivity_value() {
        let json = valid_manifest_json()
            .replace("\"sensitivity\": \"none\"", "\"sensitivity\": \"secret\"");
        let doc = parse(&json).unwrap();
        let errs = validate_schema(&doc).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("sensitivity")), "{errs:?}");
    }

    #[test]
    fn rejects_non_boolean_redistributable() {
        let json = valid_manifest_json()
            .replace("\"redistributable\": true", "\"redistributable\": \"yes\"");
        let doc = parse(&json).unwrap();
        let errs = validate_schema(&doc).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("redistributable")),
            "{errs:?}"
        );
    }

    #[test]
    fn rejects_non_string_feature_tag() {
        let json = valid_manifest_json().replace(
            "\"feature_tags\": [\"presentation\", \"slide\"]",
            "\"feature_tags\": [\"presentation\", 42]",
        );
        let doc = parse(&json).unwrap();
        let errs = validate_schema(&doc).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("feature_tags[1]")),
            "{errs:?}"
        );
    }

    #[test]
    fn rejects_malformed_date() {
        let json =
            valid_manifest_json().replace("\"added\": \"2026-07-24\"", "\"added\": \"07-24-2026\"");
        let doc = parse(&json).unwrap();
        let errs = validate_schema(&doc).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("added")), "{errs:?}");
    }

    #[test]
    fn rejects_incomplete_retired_block() {
        // `retired` present but missing its own required `reason` field --
        // presence of the parent key is not enough (order/structure, not
        // just presence).
        let json = valid_manifest_json().replace(
            "\"added\": \"2026-07-24\"",
            "\"added\": \"2026-07-24\", \"retired\": {\"date\": \"2026-08-01\"}",
        );
        let doc = parse(&json).unwrap();
        let errs = validate_schema(&doc).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("reason")), "{errs:?}");
    }

    #[test]
    fn tolerates_project_extension_fields() {
        // This project's real manifests carry `intake`/`intent`/`notes`
        // beyond CO-REQ-8's core -- those must not be rejected.
        let json = valid_manifest_json().replace(
            "\"added\": \"2026-07-24\"",
            "\"added\": \"2026-07-24\", \"notes\": \"anything\"",
        );
        let doc = parse(&json).unwrap();
        assert!(validate_schema(&doc).is_ok());
    }
}
