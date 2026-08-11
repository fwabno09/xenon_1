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
//! (LR-REQ-26), `input document sha256`, real oracle results, and
//! `risk_notes` producers all require inputs/detectors this run did not
//! build (see this crate's own top-level doc comment). Every such field
//! is a plain caller-supplied value here -- this module owns the
//! envelope's *shape and assembly*, not those other detectors' outputs
//! (SPEC-06's own "Must not own: detection inputs").
//!
//! **A16 report-size ceilings are computed here** (Appendix H's A16 row;
//! spec06.tex "Report size accounting (A16 mechanics)") -- see
//! [`MAX_DIAGNOSTICS_PER_CLASS`] / [`MAX_DIAGNOSTICS_TOTAL`] and
//! [`Report::set_diagnostics`]. Assembly is the only correct site for
//! them: it is the one place that sees the whole pooled diagnostic list
//! from every detector at once, so a ceiling here bounds the report no
//! matter which detector (or which future detector) produced the flood.
//!
//! **A third spec self-contradiction this module picked a reading for**:
//! the "Report field dictionary" says `summary.errors/warnings/infos` are
//! "post-truncation counts", while "Report size accounting (A16
//! mechanics)" says "`summary` counts are pre-truncation truths with
//! `dropped_counts` per class". This module follows the field dictionary
//! (post-truncation), for two reasons stated rather than assumed: the
//! field dictionary is the normative *shape* section consumers dispatch
//! on, and post-truncation counts are the reading under which
//! `errors + warnings + infos == diagnostics.len()` -- an invariant a
//! consumer can actually check, and one the pre-truncation reading would
//! quietly break. The honesty the other section is protecting is
//! preserved by `dropped_counts` + `truncated`, which say exactly what
//! was seen but not carried.

use crate::diagnostic::{Diagnostic, DiagnosticClass, Severity};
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
    /// Field dictionary: "any ceiling fired". Set by
    /// [`Report::set_diagnostics`] iff an A16 ceiling actually dropped a
    /// record -- never set speculatively, and never left `false` when a
    /// record was dropped (that combination is the one a consumer could
    /// mistake for a clean report, so it is the pair the tests pin).
    pub truncated: bool,
    /// Per-class A16 drop counts, indexed by
    /// [`DiagnosticClass::index`]. Serialized (as an object keyed by the
    /// wire class id, omitting zero entries) only when `truncated` --
    /// the field dictionary's own "when truncated" nullability rule.
    ///
    /// A fixed-size array rather than a map: ARCH-REQ-18 bans
    /// `HashMap`/`HashSet` on output-affecting paths, and this array
    /// reaches the wire.
    pub dropped_counts: [u32; DiagnosticClass::COUNT],
}

impl Summary {
    /// Total records the A16 ceilings dropped, across all classes.
    #[must_use]
    pub fn dropped_total(&self) -> u32 {
        self.dropped_counts.iter().sum()
    }

    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let mut pairs = vec![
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
        ];
        if self.truncated {
            // Zero-count classes are omitted rather than written as `0`:
            // `dropped_counts` is the disclosure of what was *not*
            // carried, and a wall of zeroes for the eight classes a
            // hostile deck did not flood is noise, not disclosure. Keys
            // are sorted (`object_sorted`) because this is a free-form
            // map, the same canonical-map rule `detail` and hint `params`
            // already follow -- class registry order would also be
            // deterministic, but the crate has exactly one convention for
            // maps and this is it.
            let mut drops = Vec::new();
            for class in DiagnosticClass::ALL {
                let dropped = self.dropped_counts[class.index()];
                if dropped > 0 {
                    drops.push((
                        class.as_str().to_string(),
                        JsonValue::Int(i64::from(dropped)),
                    ));
                }
            }
            pairs.push((
                "dropped_counts".to_string(),
                JsonValue::object_sorted(drops),
            ));
        }
        JsonValue::Object(pairs)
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

/// **A16 per-class diagnostic ceiling.** Appendix H's A16 row names the
/// abuse case -- "report-size bomb: deck engineered to emit millions of
/// diagnostics (T1)" -- and its required mitigation: "per-class and total
/// diagnostic ceilings with `truncated:true` envelope marker + counts
/// (honesty preserved: truncation is declared, never silent)".
///
/// **Why this number**: spec06.tex's "Report size accounting (A16
/// mechanics)" fixes it -- "per-class cap applies first (10k default),
/// then the total cap (50k)". It is a *default* in the spec's sense (the
/// limits profile carries it like every other ceiling); this constant is
/// where a future profile plumbing lands, and until that exists a named
/// constant with the spec's own number is the honest form -- not a magic
/// literal buried in the assembly loop.
///
/// **Why per-class at all**, given the total cap below already bounds
/// size: one flooding class must not be able to evict every other class's
/// findings. A deck that provokes 5M `overflow` records would, under a
/// total-only cap, produce a report containing nothing but `overflow` --
/// technically bounded, practically useless, and it would hide the one
/// `broken-reference` the operator needed to see. The per-class cap keeps
/// the report's *shape* representative, not just its bytes small.
pub const MAX_DIAGNOSTICS_PER_CLASS: usize = 10_000;

/// **A16 total diagnostic ceiling**, applied after
/// [`MAX_DIAGNOSTICS_PER_CLASS`].
///
/// **Why this number**: spec06.tex's "Report size accounting (A16
/// mechanics)" fixes it at 50k and shows the arithmetic that justifies
/// it -- "a worst-case record ~700 bytes canonical; 50k records ~35MB --
/// the cap exists so hosted response sizes and viewer memory have a
/// ceiling to design against". 35MB is a number an HTTP response budget
/// and a viewer's memory budget can be sized against; unbounded is not.
///
/// Note the per-class cap alone does **not** imply this one: nine classes
/// x 10k = 90k records ~= 63MB, so the total cap is load-bearing rather
/// than decorative.
pub const MAX_DIAGNOSTICS_TOTAL: usize = 50_000;

/// The two-stage rule ("per-class cap applies first, then the total cap")
/// only means anything while the per-class cap is the smaller of the two;
/// at or above the total cap it would be dead code that reads like a
/// mitigation. Enforced at compile time rather than in a test so a future
/// limits-profile edit that inverts them cannot ship at all -- a ceiling
/// that silently stops being a ceiling is precisely the A16 failure mode.
const _: () = assert!(
    MAX_DIAGNOSTICS_PER_CLASS < MAX_DIAGNOSTICS_TOTAL,
    "A16: the per-class ceiling must stay below the total ceiling"
);

/// Apply the A16 ceilings to an **already canonically sorted** diagnostic
/// list, returning the retained records (still in canonical order) and
/// the per-class drop counts.
///
/// **Determinism is the whole point, so the ordering contract is stated
/// explicitly**: this function is only ever called on a list that
/// [`Report::set_diagnostics`] has already sorted into the "Report
/// assembly order" canonical order. Truncating *after* the sort, never
/// before, is what makes the retained subset a pure function of the
/// document rather than of detector scheduling: two runs that pool the
/// same findings in different insertion orders sort to the same sequence,
/// so they see the same candidates in the same positions and drop the
/// same ones. Truncating before the sort would make the surviving subset
/// depend on which detector happened to run first -- DX-INV-3 ("pure
/// function of inputs") violated silently, and, per spec06.tex, "the
/// report goldens couldn't exist for hostile fixtures".
///
/// **Which records are dropped** (spec06.tex, "Report size accounting"):
/// "truncation drops *lowest severity first, then highest slide index
/// first* within a class". Equivalently, records are *kept* in ascending
/// `(severity, slide)` order -- [`Severity`]'s own `Ord` is
/// `Error < Warning < Info`, so ascending severity keeps errors and sheds
/// advisories, and ascending slide keeps the front of the deck. Ties are
/// broken by canonical position, which the stable sort supplies for free.
///
/// **The total-cap drop order is a documented reading, not a quotation**:
/// the spec states the drop order "within a class" and does not restate
/// it for the total cap. The same `(severity, slide, canonical position)`
/// keep-order is applied globally here -- it is the only choice that is
/// both deterministic and consistent with the per-class rule; the
/// alternative (proportional per-class shaving) would be deterministic
/// too but would let a slide-1 error be evicted by a slide-300 advisory
/// of another class, which inverts the stated priority.
fn apply_a16_ceilings(sorted: Vec<Diagnostic>) -> (Vec<Diagnostic>, [u32; DiagnosticClass::COUNT]) {
    let mut dropped = [0u32; DiagnosticClass::COUNT];

    // Fast path, and the overwhelmingly common one: a list no longer than
    // the per-class cap cannot exceed either ceiling (any single class is
    // at most the whole list, and the per-class cap is below the total
    // cap). Real decks land here, so the ceiling logic costs them one
    // integer comparison and zero allocations.
    if sorted.len() <= MAX_DIAGNOSTICS_PER_CLASS {
        return (sorted, dropped);
    }

    // Keep-priority over positions in the canonical list. `sort_by_key` is
    // stable, so equal `(severity, slide)` pairs stay in ascending
    // canonical-position order -- the third sort key, obtained without
    // spelling it out.
    let keep_key = |i: &usize| (sorted[*i].severity, sorted[*i].slide);

    let mut keep = vec![false; sorted.len()];

    // Stage 1: per-class cap.
    let mut per_class: Vec<Vec<usize>> = vec![Vec::new(); DiagnosticClass::COUNT];
    for (i, diag) in sorted.iter().enumerate() {
        per_class[diag.class.index()].push(i);
    }
    for class in DiagnosticClass::ALL {
        let slot = class.index();
        let group = &mut per_class[slot];
        if group.len() > MAX_DIAGNOSTICS_PER_CLASS {
            group.sort_by_key(keep_key);
            let over = group.len() - MAX_DIAGNOSTICS_PER_CLASS;
            dropped[slot] = dropped[slot].saturating_add(u32::try_from(over).unwrap_or(u32::MAX));
            group.truncate(MAX_DIAGNOSTICS_PER_CLASS);
        }
        for &i in group.iter() {
            keep[i] = true;
        }
    }

    // Stage 2: total cap, over whatever stage 1 left. Rebuilt in canonical
    // order (ascending position) so the stable sort's tie-break below is
    // canonical position again, exactly as in stage 1.
    let mut survivors: Vec<usize> = (0..sorted.len()).filter(|&i| keep[i]).collect();
    if survivors.len() > MAX_DIAGNOSTICS_TOTAL {
        survivors.sort_by_key(keep_key);
        for &i in &survivors[MAX_DIAGNOSTICS_TOTAL..] {
            keep[i] = false;
            let slot = sorted[i].class.index();
            dropped[slot] = dropped[slot].saturating_add(1);
        }
    }

    let retained = sorted
        .into_iter()
        .zip(keep)
        .filter_map(|(diag, kept)| kept.then_some(diag))
        .collect();
    (retained, dropped)
}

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
    ///
    /// **A16 ceilings fire here, after the sort.** The list is bounded by
    /// [`MAX_DIAGNOSTICS_PER_CLASS`] then [`MAX_DIAGNOSTICS_TOTAL`] (see
    /// [`apply_a16_ceilings`] for the ordering contract and the drop
    /// rule), and `summary.truncated` / `summary.dropped_counts` record
    /// what that cost -- so a consumer can never mistake a truncated
    /// report for a clean one. Severity counts are tallied from the
    /// *retained* list (the field dictionary's "post-truncation counts";
    /// see this module's doc comment for the spec contradiction that
    /// reading resolves).
    pub fn set_diagnostics(&mut self, mut diagnostics: Vec<Diagnostic>) {
        diagnostics.sort_by_key(|d| (d.slide, d.object_id, d.class, d.diagnostic_id));

        let (diagnostics, dropped_counts) = apply_a16_ceilings(diagnostics);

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
        summary.dropped_counts = dropped_counts;
        // Derived from the drop counts rather than tracked separately:
        // `truncated == true` with an all-zero `dropped_counts` (or the
        // reverse) is then unrepresentable, so the "declared, never
        // silent" property A16 asks for cannot drift apart from the
        // numbers that justify it.
        summary.truncated = summary.dropped_total() > 0;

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

    // ---- A16 report-size ceilings (Appendix H A16; spec06.tex "Report
    // size accounting (A16 mechanics)") ----

    /// `n` diagnostics of one class, all the same severity and slide,
    /// each with its own `ObjectId` (so the canonical sort is a total
    /// order over them and "which ones survived" is a meaningful
    /// question, not a coin flip between indistinguishable records).
    fn flood(class: DiagnosticClass, severity: Severity, slide: u32, n: usize) -> Vec<Diagnostic> {
        (0..n)
            .map(|i| diag(class, severity, slide, &format!("flood#{i}")))
            .collect()
    }

    #[test]
    fn a16_ceilings_are_the_numbers_spec06_actually_names() {
        // Every other ceiling test below is written *relative to* the
        // constants on purpose -- that keeps them testing the mechanism
        // if a limits profile ever moves the numbers. This test is the
        // one that pins the numbers themselves, so "quietly raise the
        // ceiling until the hostile fixture fits" is a red test rather
        // than a silent loosening of a security mitigation.
        assert_eq!(
            MAX_DIAGNOSTICS_PER_CLASS, 10_000,
            "spec06.tex 'Report size accounting (A16 mechanics)': \
             per-class cap applies first (10k default)"
        );
        assert_eq!(
            MAX_DIAGNOSTICS_TOTAL, 50_000,
            "spec06.tex 'Report size accounting (A16 mechanics)': \
             then the total cap (50k)"
        );
        // Their *ordering* invariant is a compile-time `const _` next to
        // the constants themselves, not an assertion here -- see the
        // comment on it for why that belongs in production code.
    }

    #[test]
    fn a_report_under_the_per_class_ceiling_is_not_marked_truncated() {
        let mut report = base_report();
        report.set_diagnostics(flood(
            DiagnosticClass::Overflow,
            Severity::Error,
            1,
            MAX_DIAGNOSTICS_PER_CLASS,
        ));

        assert_eq!(report.diagnostics.len(), MAX_DIAGNOSTICS_PER_CLASS);
        assert!(
            !report.summary.truncated,
            "exactly-at-the-cap must not be reported as truncated -- the cap is a \
             ceiling on what is carried, not an exclusive bound"
        );
        assert_eq!(report.summary.dropped_total(), 0);
        assert_eq!(
            report.summary.errors, MAX_DIAGNOSTICS_PER_CLASS as u32,
            "nothing dropped, so the post-truncation count is the full count"
        );
        assert!(
            !report.to_json_string().contains("dropped_counts"),
            "an untruncated report must not carry the truncation-only field"
        );
    }

    #[test]
    fn per_class_ceiling_caps_the_list_and_declares_the_truncation() {
        // One class flooded past its own ceiling: the A16 abuse case in
        // miniature (a hostile deck provoking an unbounded number of
        // diagnostics of one kind).
        const OVER: usize = 25;
        let mut report = base_report();
        report.set_diagnostics(flood(
            DiagnosticClass::Overflow,
            Severity::Error,
            1,
            MAX_DIAGNOSTICS_PER_CLASS + OVER,
        ));

        assert_eq!(
            report.diagnostics.len(),
            MAX_DIAGNOSTICS_PER_CLASS,
            "the carried list must be bounded by the per-class ceiling"
        );
        assert!(
            report.summary.truncated,
            "truncation must be declared, never silent (A16)"
        );
        assert_eq!(report.summary.dropped_total(), OVER as u32);
        assert_eq!(
            report.summary.dropped_counts[DiagnosticClass::Overflow.index()],
            OVER as u32,
            "the drop must be attributed to the class that actually flooded"
        );
        assert_eq!(
            report.summary.dropped_counts[DiagnosticClass::Collision.index()],
            0,
            "a class that emitted nothing must not be blamed for drops"
        );

        // Structurally distinguishable from a clean report, on the wire
        // and not merely in the Rust struct: a consumer reading JSON sees
        // both the flag and the per-class disclosure.
        let json = report.to_json_string();
        assert!(json.contains(r#""truncated":true"#), "{json:.400}");
        assert!(
            json.contains(&format!(r#""dropped_counts":{{"overflow":{OVER}}}"#)),
            "{json:.400}"
        );
    }

    #[test]
    fn one_flooding_class_cannot_evict_another_classs_findings() {
        // The reason the per-class cap exists at all (see the constant's
        // own doc comment): under a total-only ceiling, a deck that
        // provokes a flood of one class would bury the single finding an
        // operator actually needed.
        let mut diagnostics = flood(
            DiagnosticClass::Overflow,
            Severity::Warning,
            1,
            MAX_DIAGNOSTICS_PER_CLASS + 500,
        );
        diagnostics.push(diag(
            DiagnosticClass::BrokenReference,
            Severity::Error,
            9,
            "the-one-that-matters",
        ));

        let mut report = base_report();
        report.set_diagnostics(diagnostics);

        assert_eq!(
            report
                .diagnostics
                .iter()
                .filter(|d| d.class == DiagnosticClass::BrokenReference)
                .count(),
            1,
            "the lone broken-reference must survive the overflow flood"
        );
        assert_eq!(
            report.summary.dropped_counts[DiagnosticClass::BrokenReference.index()],
            0
        );
    }

    #[test]
    fn truncation_drops_lowest_severity_first_even_from_the_lowest_slide() {
        // spec06.tex: "truncation drops lowest severity first, then
        // highest slide index first". This case separates the two keys:
        // the over-cap records are `info` on slide 1 (the *best* slide to
        // be on) while the cap-many keepers are `error` on slide 9. A
        // slide-primary drop rule would shed the slide-9 errors instead.
        let mut diagnostics = flood(
            DiagnosticClass::Overflow,
            Severity::Error,
            9,
            MAX_DIAGNOSTICS_PER_CLASS,
        );
        diagnostics.push(diag(DiagnosticClass::Overflow, Severity::Info, 1, "info#a"));
        diagnostics.push(diag(DiagnosticClass::Overflow, Severity::Info, 1, "info#b"));

        let mut report = base_report();
        report.set_diagnostics(diagnostics);

        assert_eq!(report.diagnostics.len(), MAX_DIAGNOSTICS_PER_CLASS);
        assert_eq!(report.summary.infos, 0, "both advisories must be dropped");
        assert_eq!(report.summary.errors, MAX_DIAGNOSTICS_PER_CLASS as u32);
        assert_eq!(report.summary.dropped_total(), 2);
    }

    #[test]
    fn truncation_drops_highest_slide_first_within_one_severity() {
        // Same severity throughout, so the slide key is the only thing
        // that can decide -- and the back of the deck is what goes.
        let mut diagnostics = flood(
            DiagnosticClass::Collision,
            Severity::Warning,
            1,
            MAX_DIAGNOSTICS_PER_CLASS,
        );
        diagnostics.push(diag(
            DiagnosticClass::Collision,
            Severity::Warning,
            7,
            "late#a",
        ));
        diagnostics.push(diag(
            DiagnosticClass::Collision,
            Severity::Warning,
            7,
            "late#b",
        ));

        let mut report = base_report();
        report.set_diagnostics(diagnostics);

        assert_eq!(report.diagnostics.len(), MAX_DIAGNOSTICS_PER_CLASS);
        assert!(
            report.diagnostics.iter().all(|d| d.slide == 1),
            "the two slide-7 records must be the ones dropped"
        );
        assert_eq!(report.summary.dropped_total(), 2);
    }

    #[test]
    fn truncation_is_byte_identical_across_shuffled_input_orders() {
        // DX-INV-3 applied to the hostile case: truncation happens after
        // the canonical sort, so which records survive is a function of
        // the document, never of detector scheduling. Truncating before
        // the sort would pass every other test in this file and fail
        // exactly this one.
        let base: Vec<Diagnostic> = (0..MAX_DIAGNOSTICS_PER_CLASS + 40)
            .map(|i| {
                let severity = match i % 3 {
                    0 => Severity::Error,
                    1 => Severity::Warning,
                    _ => Severity::Info,
                };
                diag(
                    DiagnosticClass::Overflow,
                    severity,
                    (i % 11) as u32,
                    &format!("mixed#{i}"),
                )
            })
            .collect();

        // A fixed, reproducible permutation (odd-indexed records first,
        // then even ones reversed) -- no RNG, so a failure here is
        // reproducible rather than a flake.
        let shuffled: Vec<Diagnostic> = base
            .iter()
            .skip(1)
            .step_by(2)
            .chain(base.iter().step_by(2).rev())
            .cloned()
            .collect();
        assert_eq!(shuffled.len(), base.len());

        let mut r1 = base_report();
        r1.set_diagnostics(base);
        let mut r2 = base_report();
        r2.set_diagnostics(shuffled);

        assert!(r1.summary.truncated, "the fixture must actually truncate");
        assert_eq!(
            r1.to_json_string(),
            r2.to_json_string(),
            "a truncated report must be byte-identical across input orders"
        );
    }

    #[test]
    fn total_ceiling_bounds_the_report_when_every_class_sits_at_its_own_cap() {
        // The per-class cap alone permits 9 x 10k = 90k records, well
        // past the 50k total ceiling -- so this is the case that proves
        // the total cap is load-bearing rather than decorative. Six
        // classes at their own cap (60k) is the smallest fixture that
        // clears 50k while still leaving classes untouched.
        const CLASSES: usize = 6;
        let mut diagnostics = Vec::with_capacity(CLASSES * MAX_DIAGNOSTICS_PER_CLASS);
        for (n, class) in DiagnosticClass::ALL.into_iter().take(CLASSES).enumerate() {
            for i in 0..MAX_DIAGNOSTICS_PER_CLASS {
                // Severity constant per class, ascending with the class
                // index, so the global keep-order has something to bite
                // on: the last classes are the advisory ones and are what
                // the total cap should shed.
                let severity = match n {
                    0 | 1 => Severity::Error,
                    2 | 3 => Severity::Warning,
                    _ => Severity::Info,
                };
                diagnostics.push(diag(class, severity, 1, &format!("c{n}#{i}")));
            }
        }
        assert_eq!(diagnostics.len(), CLASSES * MAX_DIAGNOSTICS_PER_CLASS);

        let mut report = base_report();
        report.set_diagnostics(diagnostics);

        assert_eq!(
            report.diagnostics.len(),
            MAX_DIAGNOSTICS_TOTAL,
            "the total ceiling must bound the report even when no single \
             class exceeded its own ceiling"
        );
        assert!(report.summary.truncated);
        // `saturating_sub`, not `-`: these expectations are derived from
        // the constants, and a *lowered* ceiling must land here as a
        // readable assertion failure rather than as a const-eval overflow
        // that never reaches the assertion at all.
        assert_eq!(
            report.summary.dropped_total(),
            ((CLASSES * MAX_DIAGNOSTICS_PER_CLASS).saturating_sub(MAX_DIAGNOSTICS_TOTAL)) as u32
        );
        // Lowest severity first, globally: the two `info` classes are
        // what the total cap sheds, and the errors are untouched.
        assert_eq!(report.summary.errors, 2 * MAX_DIAGNOSTICS_PER_CLASS as u32);
        assert_eq!(
            report.summary.warnings,
            2 * MAX_DIAGNOSTICS_PER_CLASS as u32
        );
        assert_eq!(
            report.summary.infos,
            MAX_DIAGNOSTICS_TOTAL.saturating_sub(4 * MAX_DIAGNOSTICS_PER_CLASS) as u32
        );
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
