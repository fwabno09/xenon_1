//! The SPEC-06 Report envelope (DX-REQ-3..5) + assembly order (DX-INV-3).
//!
//! **Envelope shape, a spec self-contradiction this module picked a
//! reading for**: spec06.tex itself defines two different, incompatible
//! top-level Report shapes -- the "Report envelope (expanded field
//! reference)" / "Report field dictionary" / "Report assembly order"
//! sections (three internally-consistent v1.9-era sections, using
//! `report_version`/`engine`/`determinism_envelope`/`document`/`summary`
//! with `abstentions`+`truncated`/`oracles`/`skipped_detectors`/
//! `diagnostics`/`risk_notes`) versus Appendix E's older, condensed
//! "Report JSON Schema" section (`schema_version`/`engine_version`/
//! `input_sha256`/`fontset_fingerprint`/`platform_triple` as direct
//! top-level fields, and a `summary` shape needing `slides`+
//! `unexplained_losses` instead of `abstentions`). This module follows
//! the three-section v1.9 majority in spec06.tex itself (same "newer,
//! more detailed, mutually-consistent material overrides one older
//! condensed section" precedent `docs/PROGRESS.md`'s own flags (h)/(i)/
//! (j)/(k)/(l)/(m) already establish for this project) -- Appendix E is
//! still the source for the *per-diagnostic-record* shape, since the
//! envelope section explicitly defers to it there
//! (`"diagnostics":[ ... ] // Appendix E records`).
//!
//! **What this slice deliberately does not compute**: `fontset_fp`
//! (LR-REQ-26), `input document sha256`, real oracle results, A16
//! truncation, and `risk_notes` producers all require inputs/detectors
//! this run did not build (see this crate's own top-level doc comment).
//! Every such field is a plain caller-supplied value here -- this module
//! owns the envelope's *shape and assembly*, not those other detectors'
//! outputs (SPEC-06's own "Must not own: detection inputs").

use crate::diagnostic::{Diagnostic, Severity};
use crate::json::JsonValue;

/// The quadruple DX-REQ-13/14 calls "byte-equality precondition" for a
/// determinism comparison across two runs/engines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeterminismEnvelope {
    pub engine: String,
    pub fontset_fp: String,
    pub coverage_version: String,
    pub tolerances_version: String,
}

impl DeterminismEnvelope {
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("engine".to_string(), JsonValue::str(self.engine.clone())),
            (
                "fontset_fp".to_string(),
                JsonValue::str(self.fontset_fp.clone()),
            ),
            (
                "coverage_version".to_string(),
                JsonValue::str(self.coverage_version.clone()),
            ),
            (
                "tolerances_version".to_string(),
                JsonValue::str(self.tolerances_version.clone()),
            ),
        ])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentInfo {
    pub slide_count: u32,
    /// pptx/ppsx/potx/pptm (field dictionary's own enum).
    pub kind: &'static str,
    pub sha256: String,
}

impl DocumentInfo {
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            (
                "slide_count".to_string(),
                JsonValue::Int(i64::from(self.slide_count)),
            ),
            ("kind".to_string(), JsonValue::str(self.kind)),
            ("sha256".to_string(), JsonValue::str(self.sha256.clone())),
        ])
    }
}

/// DX-REQ-19's oracle-section status vocabulary (partial-report rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OracleStatus {
    Ran,
    NotRun,
    Unavailable,
    Failed,
}

impl OracleStatus {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            OracleStatus::Ran => "ran",
            OracleStatus::NotRun => "not_run",
            OracleStatus::Unavailable => "unavailable",
            OracleStatus::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OracleSection {
    pub status: OracleStatus,
    /// Machine-actionable closed enum string, present when not `ran`
    /// (field dictionary: "when not ran").
    pub reason: Option<String>,
    /// Present when `ran`.
    pub findings: Option<u32>,
}

impl OracleSection {
    #[must_use]
    pub fn not_run(reason: impl Into<String>) -> OracleSection {
        OracleSection {
            status: OracleStatus::NotRun,
            reason: Some(reason.into()),
            findings: None,
        }
    }

    #[must_use]
    pub fn unavailable(reason: impl Into<String>) -> OracleSection {
        OracleSection {
            status: OracleStatus::Unavailable,
            reason: Some(reason.into()),
            findings: None,
        }
    }

    #[must_use]
    pub fn ran(findings: u32) -> OracleSection {
        OracleSection {
            status: OracleStatus::Ran,
            reason: None,
            findings: Some(findings),
        }
    }

    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let mut pairs = vec![("status".to_string(), JsonValue::str(self.status.as_str()))];
        if let Some(reason) = &self.reason {
            pairs.push(("reason".to_string(), JsonValue::str(reason.clone())));
        }
        if let Some(findings) = self.findings {
            pairs.push(("findings".to_string(), JsonValue::Int(i64::from(findings))));
        }
        JsonValue::Object(pairs)
    }
}

/// Fixed order (semantic->geometry->perceptual), per "Report assembly
/// order (normative)": "oracle sections appended in fixed order".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Oracles {
    pub semantic: OracleSection,
    pub geometry: OracleSection,
    pub perceptual: OracleSection,
}

impl Oracles {
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("semantic".to_string(), self.semantic.to_json()),
            ("geometry".to_string(), self.geometry.to_json()),
            ("perceptual".to_string(), self.perceptual.to_json()),
        ])
    }
}

/// Post-truncation severity counts (field dictionary: "post-truncation
/// counts"). Always freshly recomputed from `diagnostics` by
/// [`Report::set_diagnostics`] -- never accumulated across calls (see
/// that method's own doc comment).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Summary {
    pub errors: u32,
    pub warnings: u32,
    pub infos: u32,
    /// A diagnostic counts as an abstention when its `detail` carries
    /// `status:"abstained"` -- DX-A3's own literal detail shape
    /// (`detail{status:"abstained",...}`) is the only place the spec
    /// defines what an abstention record actually looks like, so this is
    /// a structural (class-agnostic), not a class-name-based, count --
    /// any future detector that abstains the same way is counted for
    /// free, without a per-class special case here.
    pub abstentions: u32,
    pub truncated: bool,
}

impl Summary {
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("errors".to_string(), JsonValue::Int(i64::from(self.errors))),
            (
                "warnings".to_string(),
                JsonValue::Int(i64::from(self.warnings)),
            ),
            ("infos".to_string(), JsonValue::Int(i64::from(self.infos))),
            (
                "abstentions".to_string(),
                JsonValue::Int(i64::from(self.abstentions)),
            ),
            ("truncated".to_string(), JsonValue::Bool(self.truncated)),
        ])
    }
}

fn is_abstention(diag: &Diagnostic) -> bool {
    diag.detail.as_ref().is_some_and(|pairs| {
        pairs
            .iter()
            .any(|(k, v)| k == "status" && *v == JsonValue::str("abstained"))
    })
}

/// The full SPEC-06 Report (v1.9 envelope shape; see module doc comment).
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub report_version: &'static str,
    pub engine: String,
    pub determinism_envelope: DeterminismEnvelope,
    pub document: DocumentInfo,
    pub summary: Summary,
    pub oracles: Oracles,
    pub skipped_detectors: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
    /// Presence facts (ActiveX etc.) -- no producer wired this slice, so
    /// always empty in practice; the field is real schema shape, not a
    /// stub that would need renaming later.
    pub risk_notes: Vec<JsonValue>,
}

/// `report_version` (field dictionary: "schema id; consumers dispatch on
/// it"). `"0.1"` matches the majority spelling across Appendix E's own
/// v1.9 worked examples (see `diagnostic.rs`'s `HINTS_VERSION` doc
/// comment for the same appendix's minority `"0.1.0"` spelling elsewhere).
pub const REPORT_VERSION: &str = "0.1";

impl Report {
    #[must_use]
    pub fn new(
        engine: String,
        determinism_envelope: DeterminismEnvelope,
        document: DocumentInfo,
        oracles: Oracles,
    ) -> Report {
        Report {
            report_version: REPORT_VERSION,
            engine,
            determinism_envelope,
            document,
            summary: Summary::default(),
            oracles,
            skipped_detectors: Vec::new(),
            diagnostics: Vec::new(),
            risk_notes: Vec::new(),
        }
    }

    /// Replace the diagnostics list wholesale: sorts into the "Report
    /// assembly order" canonical order and **recomputes `summary` from
    /// scratch** (every counter reset to zero before tallying the new
    /// list) -- calling this a second time with a different/smaller list
    /// must not leave stale counts from the first call lingering (the
    /// exact "overwrite an already-populated value" bug class a `+=`
    /// instead of a fresh `Summary::default()` would introduce; pinned by
    /// `summary_recompute_replaces_stale_counts_not_just_new_ones` below).
    ///
    /// **Sort key, a documented simplification**: the spec's own order is
    /// `(slide, band-sorted object order, class enum order,
    /// diagnostic_id)`; "band-sorted object order" is DX-A4's spatial
    /// reading-order derivation, not implemented this slice (a separate,
    /// larger ticket). `ObjectId`'s own byte order stands in for it here
    /// (documented, not silent -- `ObjectId`'s own doc comment already
    /// states that ordering "is byte order ... never semantics", so nothing
    /// downstream can have been relying on it carrying reading order).
    pub fn set_diagnostics(&mut self, mut diagnostics: Vec<Diagnostic>) {
        diagnostics.sort_by_key(|d| (d.slide, d.object_id, d.class, d.diagnostic_id));

        let mut summary = Summary::default();
        for d in &diagnostics {
            match d.severity {
                Severity::Error => summary.errors += 1,
                Severity::Warning => summary.warnings += 1,
                Severity::Info => summary.infos += 1,
            }
            if is_abstention(d) {
                summary.abstentions += 1;
            }
        }
        // `truncated` stays false: A16 ceiling accounting isn't
        // implemented this slice (no detector here can emit more than a
        // handful of records), so asserting anything else would be
        // fabricated, not measured.
        summary.truncated = false;

        self.diagnostics = diagnostics;
        self.summary = summary;
    }

    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            (
                "report_version".to_string(),
                JsonValue::str(self.report_version),
            ),
            ("engine".to_string(), JsonValue::str(self.engine.clone())),
            (
                "determinism_envelope".to_string(),
                self.determinism_envelope.to_json(),
            ),
            ("document".to_string(), self.document.to_json()),
            ("summary".to_string(), self.summary.to_json()),
            ("oracles".to_string(), self.oracles.to_json()),
            (
                "skipped_detectors".to_string(),
                JsonValue::Array(
                    self.skipped_detectors
                        .iter()
                        .cloned()
                        .map(JsonValue::str)
                        .collect(),
                ),
            ),
            (
                "diagnostics".to_string(),
                JsonValue::Array(self.diagnostics.iter().map(Diagnostic::to_json).collect()),
            ),
            (
                "risk_notes".to_string(),
                JsonValue::Array(self.risk_notes.clone()),
            ),
        ])
    }

    #[must_use]
    pub fn to_json_string(&self) -> String {
        self.to_json().to_canonical_string()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::diagnostic::{DiagnosticClass, GeometryEmu, ObjectId};

    fn oid(key: &str) -> ObjectId {
        ObjectId::from_key(key)
    }

    fn base_report() -> Report {
        Report::new(
            "0.1.0".to_string(),
            DeterminismEnvelope {
                engine: "0.1.0".to_string(),
                fontset_fp: "unset".to_string(),
                coverage_version: "0.1".to_string(),
                tolerances_version: "unset".to_string(),
            },
            DocumentInfo {
                slide_count: 1,
                kind: "pptx",
                sha256: "deadbeef".to_string(),
            },
            Oracles {
                semantic: OracleSection::not_run("not_implemented"),
                geometry: OracleSection::unavailable("no_reference_blobs"),
                perceptual: OracleSection::not_run("raster:false"),
            },
        )
    }

    fn diag(class: DiagnosticClass, severity: Severity, slide: u32, key: &str) -> Diagnostic {
        Diagnostic::new(
            class,
            severity,
            slide,
            oid(key),
            Some(GeometryEmu {
                x: 0,
                y: 0,
                cx: 100,
                cy: 100,
            }),
            "msg",
        )
    }

    #[test]
    fn set_diagnostics_sorts_by_slide_first_regardless_of_input_order() {
        // Same object + class on both records (ties on the other two sort
        // keys) isolates "slide is the primary sort key".
        let d_s2 = diag(DiagnosticClass::Overflow, Severity::Error, 2, "a");
        let d_s1 = diag(DiagnosticClass::Overflow, Severity::Error, 1, "a");

        let mut report = base_report();
        report.set_diagnostics(vec![d_s2, d_s1]); // deliberately slide-2-then-1

        let slides: Vec<u32> = report.diagnostics.iter().map(|d| d.slide).collect();
        assert_eq!(
            slides,
            vec![1, 2],
            "slide must sort ascending, not input order"
        );
    }

    #[test]
    fn set_diagnostics_sorts_by_class_enum_order_when_slide_and_object_tie() {
        // Same slide + same object (ties on the other two sort keys)
        // isolates "class enum order is the tertiary sort key" --
        // Overflow < Collision per the registry table's own row order.
        let collision_first = diag(DiagnosticClass::Collision, Severity::Warning, 1, "a");
        let overflow_second = diag(DiagnosticClass::Overflow, Severity::Error, 1, "a");

        let mut report = base_report();
        report.set_diagnostics(vec![collision_first, overflow_second]); // input: Collision, Overflow

        let classes: Vec<DiagnosticClass> = report.diagnostics.iter().map(|d| d.class).collect();
        assert_eq!(
            classes,
            vec![DiagnosticClass::Overflow, DiagnosticClass::Collision],
            "Overflow must sort before Collision (registry table row order), not input order"
        );
    }

    #[test]
    fn set_diagnostics_sorts_by_object_id_when_slide_and_class_tie() {
        // Same slide + same class (ties on the other two sort keys)
        // isolates "object_id is the secondary sort key". `ObjectId`'s own
        // order is SHA-256-derived (unrelated to the input key string), so
        // the expected order is computed from the same `Ord` impl the
        // production code uses, rather than a guessed literal -- this
        // still catches a real regression (e.g. sorting were dropped, or
        // keyed on something else entirely), it just doesn't hardcode
        // which of "x"/"y" happens to hash lower.
        let mut expected_ids = vec![oid("x"), oid("y")];
        expected_ids.sort();

        let by_id = |id: ObjectId| {
            Diagnostic::new(
                DiagnosticClass::Overflow,
                Severity::Error,
                1,
                id,
                Some(GeometryEmu {
                    x: 0,
                    y: 0,
                    cx: 100,
                    cy: 100,
                }),
                "msg",
            )
        };

        let mut report = base_report();
        // Feed them in the reverse of the expected order.
        report.set_diagnostics(vec![by_id(expected_ids[1]), by_id(expected_ids[0])]);

        let ids: Vec<ObjectId> = report.diagnostics.iter().map(|d| d.object_id).collect();
        assert_eq!(ids, expected_ids);
    }

    #[test]
    fn set_diagnostics_is_order_independent_byte_for_byte() {
        let a = diag(DiagnosticClass::Overflow, Severity::Error, 1, "a");
        let b = diag(DiagnosticClass::Collision, Severity::Warning, 1, "b");
        let c = diag(DiagnosticClass::OffSlide, Severity::Error, 2, "c");

        let mut r1 = base_report();
        r1.set_diagnostics(vec![a.clone(), b.clone(), c.clone()]);
        let mut r2 = base_report();
        r2.set_diagnostics(vec![c, a, b]);

        assert_eq!(
            r1.to_json_string(),
            r2.to_json_string(),
            "DX-INV-3: shuffled detector/insertion order must produce a byte-identical report"
        );
    }

    #[test]
    fn summary_recompute_replaces_stale_counts_not_just_new_ones() {
        let mut report = base_report();
        // First population: 1 error, 1 warning.
        report.set_diagnostics(vec![
            diag(DiagnosticClass::Overflow, Severity::Error, 1, "a"),
            diag(DiagnosticClass::Collision, Severity::Warning, 1, "b"),
        ]);
        assert_eq!(report.summary.errors, 1);
        assert_eq!(report.summary.warnings, 1);

        // Second population (e.g. after a fix + re-verify): only 1 info.
        // A `+=`-style accumulation bug would leave errors/warnings at
        // their stale 1/1 values instead of resetting to 0.
        report.set_diagnostics(vec![diag(
            DiagnosticClass::ReadingOrder,
            Severity::Info,
            1,
            "c",
        )]);
        assert_eq!(
            report.summary.errors, 0,
            "stale error count from the first population must not survive"
        );
        assert_eq!(
            report.summary.warnings, 0,
            "stale warning count from the first population must not survive"
        );
        assert_eq!(report.summary.infos, 1);
    }

    #[test]
    fn abstention_is_counted_structurally_from_the_detail_marker() {
        let abstained = Diagnostic::new(
            DiagnosticClass::Contrast,
            Severity::Info,
            5,
            oid("run#1"),
            None,
            "contrast not scored: effective background is a gradient",
        )
        .with_detail(vec![
            ("status".to_string(), JsonValue::str("abstained")),
            ("reason".to_string(), JsonValue::str("gradient_background")),
        ]);
        let not_abstained = diag(DiagnosticClass::FontSubstitution, Severity::Info, 1, "x");

        let mut report = base_report();
        report.set_diagnostics(vec![abstained, not_abstained]);
        assert_eq!(report.summary.abstentions, 1);
        assert_eq!(report.summary.infos, 2);
    }

    #[test]
    fn to_json_string_emits_the_envelope_field_order() {
        let report = base_report();
        let json = report.to_json_string();
        let order = [
            "\"report_version\"",
            "\"engine\"",
            "\"determinism_envelope\"",
            "\"document\"",
            "\"summary\"",
            "\"oracles\"",
            "\"skipped_detectors\"",
            "\"diagnostics\"",
            "\"risk_notes\"",
        ];
        let mut last = 0usize;
        for key in order {
            let pos = json[last..]
                .find(key)
                .unwrap_or_else(|| panic!("missing {key} in {json}"));
            last += pos + key.len();
        }
    }

    #[test]
    fn oracle_section_json_omits_absent_optional_fields() {
        let ran = OracleSection::ran(3).to_json().to_canonical_string();
        assert_eq!(ran, r#"{"status":"ran","findings":3}"#);
        let unavailable = OracleSection::unavailable("no_reference_blobs")
            .to_json()
            .to_canonical_string();
        assert_eq!(
            unavailable,
            r#"{"status":"unavailable","reason":"no_reference_blobs"}"#
        );
    }
}
