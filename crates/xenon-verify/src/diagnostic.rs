//! SPEC-06 diagnostic taxonomy + the per-record JSON shape (Appendix E).
//!
//! **Scope of this slice**: the nine v0.1 taxonomy classes SPEC-06 itself
//! owns (the class registry table, "Diagnostic class registry (normative;
//! full)"). The upstream-sourced classes `xenon_model::diag::Diagnostic`
//! already carries at lift time (`duplicate-id`, `invalid-value`,
//! `broken-reference`, ...) still need their own mapping pass into this
//! taxonomy (that module's own doc comment: "Mapping into the SPEC-06
//! diagnostic catalog ... lands with the verify layer") -- deliberately
//! **not** done here; that is a second, separate integration slice this
//! run leaves honestly open, not silently folded in.
//!
//! **Later widening**: [`DiagnosticClass`] grew four more variants
//! (`InvalidValue`, `PlaceholderOrphan`, `DuplicateId`,
//! `AutofitMismatch`) from Appendix E's own "Detail-field dictionaries
//! (per class, normative)" section -- the taxonomy slots the
//! semantic-oracle's 42-check battery (spec06.tex "Semantic-oracle check
//! enumeration") needs. That same round closed the "second, separate
//! integration slice" named above for exactly one of these upstream-
//! sourced classes: `xenon_core::verify::map_duplicate_id` now maps
//! `xenon_model::diag::Diagnostic::DuplicateId` into a real
//! `DiagnosticClass::DuplicateId` record. A later round closed it a second
//! time for `placeholder-orphan`: `xenon_core::verify::
//! detect_placeholder_orphans` is a real detector (not an upstream
//! mapping pass -- there is no upstream `xenon_model::diag::Diagnostic`
//! variant for this class; the detection itself, LR-REQ-23 placeholder
//! matching, happens at verify time). A third round closed it again for
//! `invalid-value`: both upstream `InvalidValue` variants
//! (`xenon_model::diag`'s and `xenon_anim::diag`'s) now carry Appendix
//! E's own structured `{attr, raw, handling, clamped_to}` fields at
//! their emission sites, and `xenon_core::verify::map_invalid_value`
//! surfaces them as real `DiagnosticClass::InvalidValue` records.
//! `autofit-mismatch` still has no detector at all -- see each
//! variant's own doc comment for its exact wired/unwired state, the same
//! "taxonomy first, detector later" precedent
//! `DiagnosticClass::UnsupportedFeature` already set before its own
//! detector landed.
//!
//! **Spec self-contradictions this module had to pick a reading for**
//! (recorded here, not just in the PROGRESS.md entry, since the reading
//! is load-bearing for every field name below):
//! - Appendix E's own diagnostic-record JSON disagrees with itself on the
//!   geometry field's key: the older ("One example per emitted class")
//!   section uses `geometry_emu`, while the newer, more detailed
//!   ("Complete per-class diagnostic examples (v1.9)") section uses
//!   `geometry` (plus a sibling `overflow_extent` for the overflow class
//!   specifically). This module follows the v1.9 section's `geometry`
//!   key, the same "newer, more detailed, internally-consistent section
//!   wins over an older condensed one" precedent `docs/PROGRESS.md`
//!   already applies to other spec06-family contradictions.
//! - `move_shape`'s hint-params key is spelled three different ways
//!   across the spec: `{off_emu}` ("Hint parameter dictionaries"),
//!   `{dx_emu,dy_emu}` (Appendix E's off-slide worked example), and
//!   `{dx,dy}` (DX-REQ-18's own normative prose, which is also the only
//!   one of the three that states the 91,440 EMU / 0.1in margin this
//!   module actually applies). This module follows DX-REQ-18's own
//!   `{dx,dy}` spelling -- it is the most specific, most normative
//!   (a REQ's own worked constraint, not a table row) of the three.
//! - [`DiagnosticClass::Contrast`]'s own wire spelling disagrees three
//!   ways. spec06.tex's own "Diagnostic class registry (normative; full)"
//!   table spells the row `contrast/min-size` (`specs/spec06.tex:21`) --
//!   a prose column label for a class that also covers the separate
//!   min-legible-size rule, not necessarily a JSON literal.
//!   `appendix/appE.tex`'s older, condensed "Report JSON Schema
//!   (condensed normative form)" section's `class` enum
//!   (`appendix/appE.tex:35`, the same older section that spells the
//!   geometry field `geometry_emu` above) lists `contrast-min-size`, and
//!   its sibling older "One example per emitted class" worked example
//!   (`appendix/appE.tex:90-91`) matches that spelling. But the newer,
//!   more detailed "Complete per-class diagnostic examples (v1.9)"
//!   section's own worked examples (`appendix/appE.tex:271-284`, both the
//!   scored and the abstention case) spell it plainly `contrast`, and
//!   spec06.tex's own DX-A3 pseudocode independently emits the literal
//!   `emit(contrast, ...)` (`specs/spec06.tex:112,115`). This module
//!   follows `contrast` -- the same "newer, more detailed,
//!   internally-consistent section wins over an older condensed one"
//!   precedent this doc comment already applies to the geometry field
//!   above, and `xenon_core::verify::map_broken_reference`'s own doc
//!   comment applies a second time to `broken-reference`'s severity --
//!   reinforced here by an independent normative source (DX-A3's own
//!   executable pseudocode) landing on the identical spelling. Currently
//!   latent (DX-A3/contrast is one of the classes with no wired detector
//!   yet, so nothing on the wire depends on this today), but pinned by
//!   `contrast_wire_string_is_contrast_not_contrast_min_size` below so a
//!   future DX-A3 implementation inherits the decision rather than
//!   rediscovering it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use sha2::{Digest, Sha256};

use crate::json::JsonValue;
pub use xenon_layout::geometry::ObjectId;

/// DX-REQ-8's severity scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Content lost/hidden/unreadable.
    Error,
    /// Visible but likely defective.
    Warning,
    /// Advisory/provenance.
    Info,
}

impl Severity {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        }
    }
}

/// The nine v0.1 diagnostic classes (spec06.tex "Diagnostic class
/// registry (normative; full)"), plus four more from Appendix E's own
/// "Detail-field dictionaries (per class, normative)" section
/// (`appendix/appE.tex:346-367`) that this later widening adds. Declared
/// in the registry table's own row order for the first nine so the
/// derived [`Ord`] *is* the "class enum order" the "Report assembly
/// order" section sorts by; the four additions are appended after in the
/// order that dictionary section itself lists them (`invalid-value` on
/// its own, then the bundled "placeholder-orphan / duplicate-id /
/// autofit-mismatch" subsection, in that literal order) -- a documented
/// choice, not a normative one, since no registry-table row order exists
/// yet for classes the registry table itself predates (DX-INV-1: additive
/// with a schema-minor bump, so their relative sort position is new
/// territory, not a restatement of an existing rule).
///
/// **This widening's own provenance**: spec06.tex's "Semantic-oracle
/// check enumeration (the 42)" section names `duplicate-id` (sem-11),
/// `invalid-value` (sem-14..42's dominant failure class),
/// `placeholder-orphan` (sem-08..10), and `autofit-mismatch` (sem-28..30)
/// among the 42 checks that battery owns -- these four variants are the
/// taxonomy slots that battery's own failure classes need and did not
/// have before this widening. See each variant's own doc comment for its
/// detail-field dictionary and severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagnosticClass {
    Overflow,
    Collision,
    OffSlide,
    Contrast,
    ReadingOrder,
    BrokenReference,
    /// spec06.tex's own class registry row (`specs/spec06.tex:24`): "any
    /// LR-A4 outcome $\neq$ step-1/2 exact match" -- info, `embed_font`
    /// hint. Detail dictionary (`appendix/appE.tex:352-353`): `requested`
    /// (required unless `reason:"missing_glyphs"`), `used` (required
    /// except the tofu case), `reason` (required; one of
    /// `"not_in_fontset"|"embedding_restricted"|"missing_glyphs"|
    /// "face_parse_failed"`), `metric_compatible` (required when `used`
    /// present), `layout_affecting` (required), `codepoints[]` (required
    /// for `missing_glyphs`), `provenance` (optional; fontmap version
    /// string).
    ///
    /// **Severity is a spec self-contradiction, resolved to a per-`reason`
    /// reading, not the quick-reference card's own gloss.** Appendix E's
    /// "Class quick-reference" card (`appendix/appE.tex:376`) glosses this
    /// class `(info/warning by layout_affecting)` -- but no worked example
    /// or detail dictionary anywhere ties severity to `layout_affecting`;
    /// every concrete source instead ties it to `reason`: spec06.tex's own
    /// registry table fixes the base rule `info` unconditionally; both
    /// `appendix/appE.tex` worked examples with `reason:"not_in_fontset"`
    /// (one `metric_compatible:true`, `appendix/appE.tex:249-256`; SPEC-16
    /// `specs/spec16.tex:43`'s own Cyrillic/Calibri example, also `info`)
    /// are `info` regardless of `metric_compatible`; SPEC-16's own
    /// "Missing-glyph & notdef policy" (`specs/spec16.tex:70`) and
    /// "Resolution & fallback" Example 3 (`specs/spec16.tex:45`) both
    /// independently state `reason:"missing_glyphs"` (tofu) and
    /// `reason:"embedding_restricted"` are `warning` -- matching
    /// `appendix/appE.tex:257-263`'s own tofu worked example. The
    /// quick-reference card's own governing rule
    /// (`appendix/appE.tex`, "Class quick-reference" preamble: "the card
    /// is intentionally redundant with the full dictionaries above") means
    /// it is a *projection*, not an independent source -- the same
    /// "newer/more-detailed/internally-consistent wins" precedent this
    /// file's own top-of-file doc comment already applies to `contrast`'s
    /// wire spelling and `placeholder-orphan`'s severity resolves this one
    /// the same way, in the projection's own stated favor of what it
    /// projects *from*. **This crate's own detector
    /// (`xenon_core::verify::detect_font_substitution`) only ever emits
    /// `reason:"not_in_fontset"`** (the only reason honestly derivable
    /// without embedded-font ingestion, a cmap union index, or general
    /// font-byte parse-failure detection -- see that function's own doc
    /// comment), so severity is `info` for every record this workspace
    /// currently produces; a future detector for the other three reasons
    /// would need `warning` for `missing_glyphs`/`embedding_restricted`
    /// specifically, not a blanket `layout_affecting`-keyed rule.
    FontSubstitution,
    UnsupportedScript,
    UnsupportedFeature,
    /// SPEC-01 §"Part-name normalization & classification" / Appendix E's
    /// `invalid-value` detail dictionary (`appendix/appE.tex:362-363`): a
    /// value that parses but is not usable as declared -- absorbed
    /// safely, never escalated. `detail` is a closed set: `attr`
    /// (required; element/attr path), `raw` (required; capped 256 bytes,
    /// escaped), `handling` (required;
    /// `"attribute_ignored_default_used"|"clamped"|"element_skipped"`),
    /// `clamped_to` (required only when `handling == "clamped"`).
    /// Severity is fixed `info` (Appendix E's "Severity policy rationale":
    /// "the producer's bug, absorbed safely; escalation would punish the
    /// wrong party").
    ///
    /// Sourced upstream by
    /// [`xenon_model::diag::Diagnostic::InvalidValue`] (pushed at
    /// package-open and per-part lift time for several IO-A1/IO-A8/A14/
    /// DM-A1 anomalies) and `xenon_anim::diag::Diagnostic::InvalidValue`
    /// (AC-REQ-11 clock-value clamps at timing-compile time), and named
    /// by several of the semantic-oracle's 42 checks (sem-14..sem-30,
    /// sem-37..sem-42) as their dominant failure class. **Wired**: both
    /// upstream variants carry the structured `{attr, raw, handling,
    /// clamped_to}` dictionary at their emission sites, and
    /// `xenon_core::verify::map_invalid_value` maps all three streams
    /// (package-open, per-slide lift, per-slide timing compile) into
    /// real records -- see that function's own doc comment for the
    /// part-level `object_id` and slide-attribution rules, and for what
    /// stays deliberately unmapped (`UnparseableClockValue`'s
    /// kept-raw handling fits none of the closed three spellings).
    InvalidValue,
    /// SPEC-01 DM-A2 / Appendix E's `placeholder-orphan` detail
    /// dictionary (`appendix/appE.tex:364-365`): a slide placeholder
    /// (`p:ph`) whose `idx`/`type` has no matching layout placeholder
    /// (LR-REQ-23's idx-first/type-fallback rule, queried layout-only --
    /// see `xenon_core::verify::detect_placeholder_orphans`'s own doc
    /// comment for exactly why only the layout level is asked), so the
    /// master chain is used instead (semantic-oracle checks sem-08..sem-10:
    /// "orphan placeholders flagged"). `detail` is a closed, fully
    /// required set: `ph_type`, `ph_idx`, `layout_has_match` (Appendix E's
    /// own dictionary: "Presence rules for all three [classes] are total
    /// (every listed field required)") -- `ph_idx` uses the newly added
    /// [`crate::json::JsonValue::Null`] when the placeholder's own `idx`
    /// is absent (a title placeholder, most commonly): the field is
    /// "required" as a *key*, not as a guaranteed non-null *value*, the
    /// same reading `broken-reference`'s own `expected_part`/`target`
    /// "exactly one, by mode" pairing already takes for "required, but
    /// which required field varies".
    ///
    /// **Severity: a three-way spec self-contradiction, resolved to
    /// `info`, not silently picked.** Appendix E's own "Complete per-class
    /// diagnostic examples (v1.9)" worked example
    /// (`appendix/appE.tex:306-308`, the newer, dated, most-detailed
    /// section) labels this class `(info)`. Its "Class quick-reference"
    /// card (`appendix/appE.tex:376`) labels it `(warning)` instead, and
    /// its "Severity policy rationale" subsection
    /// (`appendix/appE.tex:367`, part of "Detail-field dictionaries (per
    /// class, normative)") omits `placeholder-orphan` entirely -- unlike
    /// every other class there, which each get an explicit argued reason.
    /// This module follows the v1.9 worked example's `info` --
    /// two independent reasons, not one:
    /// (1) the same "newer, more detailed, internally-consistent section
    /// wins over an older/thinner one" precedent this file's own
    /// top-of-file doc comment already applies to `contrast`'s wire
    /// spelling and the `geometry`/`geometry_emu` field-naming
    /// contradiction; and
    /// (2) the quick-reference card's own governing rule
    /// (`appendix/appE.tex`, "Class quick-reference" section preamble)
    /// states plainly that it is "intentionally redundant with the full
    /// dictionaries above" -- a *projection* of the Severity-policy-
    /// rationale subsection, not an independent normative source. Since
    /// that source subsection never actually states a reason for
    /// `placeholder-orphan` (the omission noted above), the quick-
    /// reference's `warning` label has nothing underneath it to be a
    /// projection *of* -- it is the one card entry the appendix's own
    /// "redundant projection" self-description cannot actually back,
    /// which further weakens it relative to the v1.9 example's concrete,
    /// worked `(info)` case. `info` is also the more conservative
    /// real-world reading: LR-A1 step 3's own "skip missing level" rule
    /// means a layout-orphaned placeholder routinely still inherits real
    /// geometry/formatting from the master (this module's own worked
    /// example message: "master chain used") -- an advisory/provenance
    /// fact (DX-REQ-8's own `info` definition) more often than a "visibly
    /// defective" one (`warning`).
    ///
    /// **Real detector wired**: `xenon_core::verify::
    /// detect_placeholder_orphans`, over
    /// [`xenon_layout::placeholder::resolve_placeholder_property`] (LR-A1
    /// step 3's own generic matching/level-walk function, already real
    /// for the geometry category) called with `master_tree: None` -- see
    /// that function's own doc comment for the full wiring.
    PlaceholderOrphan,
    /// SPEC-01 §5 / B.4 / DM-A1 step 4 -- Appendix E's `duplicate-id`
    /// detail dictionary (`appendix/appE.tex:364-365`): a `p:cNvPr@id`
    /// value repeated within one part; the first occurrence keeps its
    /// derived [`ObjectId`], every later one takes a deterministic
    /// `:dup<ordinal>` suffix (semantic-oracle check sem-11: "cNvPr ids
    /// unique per part (else :dup path taken)"). `detail` is a closed,
    /// fully required set: `cnvpr_id` (the repeated authored id),
    /// `ordinal` (1-based; the first duplicate is `1`), `suffix` (the
    /// literal string `:dup<ordinal>` actually assigned). Severity is
    /// fixed `warning` (Appendix E's "Severity policy rationale":
    /// "identity ambiguity threatens agent addressing").
    ///
    /// **Real detector wired this round** (see
    /// `xenon_core::verify::map_duplicate_id`): the detection itself
    /// already existed at the model/lift layer
    /// ([`xenon_model::diag::Diagnostic::DuplicateId`], pushed by
    /// `xenon_model::lift::Ctx::alloc_id` since DM-A1 was first
    /// implemented) but its per-part local list was never read past lift
    /// time before this round -- exactly the "detection site is
    /// upstream, the reporting contract lives here" split
    /// `xenon_core::verify::map_broken_reference`'s own doc comment
    /// already established for `broken-reference`, applied here to the
    /// case spec06.tex's own DX-A6 paragraph names for `duplicate-id`
    /// specifically.
    DuplicateId,
    /// SPEC-04 LR-A5 / Appendix E's `autofit-mismatch` detail dictionary
    /// (`appendix/appE.tex:364-365`): a shape's stored `a:normAutofit`
    /// scale disagrees with the scale this engine would recompute from
    /// the shape's current text/box -- evidence the file's own stored
    /// claim is stale after an edit (semantic-oracle checks sem-28..30
    /// cover the adjacent `normAutofit`/`spAutoFit` structural checks;
    /// this class is the *value* divergence, not a *presence* conflict).
    /// `detail` is a closed, fully required set: `stored_font_scale`,
    /// `recomputed_font_scale` (both thousandths-of-percent integers,
    /// matching `a:normAutofit@fontScale`'s own units), `note`
    /// (free-form context, e.g. `"text_mutated_this_session"`). Severity
    /// is fixed `warning` (Appendix E's "Severity policy rationale":
    /// "stored-vs-recomputed divergence after edits means the file's own
    /// claim is stale").
    ///
    /// **Taxonomy only in this slice** -- no detector wired. Blocked on
    /// the same gap `xenon_core::verify`'s own top-of-file doc comment
    /// already names for `overflow`: recomputing an autofit scale needs
    /// `xenon-layout`'s autofit bisection, which that crate's own doc
    /// comment lists among its unimplemented pieces.
    AutofitMismatch,
}

impl DiagnosticClass {
    /// Every class, in the registry table's own row order (= [`Ord`]
    /// order, pinned by
    /// `class_enum_order_matches_the_registry_table_row_order` below).
    ///
    /// Exists so per-class bookkeeping can be a fixed-size array indexed
    /// by [`DiagnosticClass::index`] rather than a map: ARCH-REQ-18 bans
    /// `HashMap`/`HashSet` on output-affecting paths, and the A16 per-class
    /// drop counts in [`crate::report::Summary`] are exactly such a path
    /// (they reach the wire). A 9-slot array is also allocation-free on
    /// the hot path, which matters because the A16 ceiling logic runs on
    /// every report assembly, not only on the hostile ones.
    pub const ALL: [DiagnosticClass; DiagnosticClass::COUNT] = [
        DiagnosticClass::Overflow,
        DiagnosticClass::Collision,
        DiagnosticClass::OffSlide,
        DiagnosticClass::Contrast,
        DiagnosticClass::ReadingOrder,
        DiagnosticClass::BrokenReference,
        DiagnosticClass::FontSubstitution,
        DiagnosticClass::UnsupportedScript,
        DiagnosticClass::UnsupportedFeature,
        DiagnosticClass::InvalidValue,
        DiagnosticClass::PlaceholderOrphan,
        DiagnosticClass::DuplicateId,
        DiagnosticClass::AutofitMismatch,
    ];

    /// The v0.1 class count widened to thirteen: the original nine
    /// (spec06.tex "Diagnostic class registry (normative; full)") plus
    /// the four Appendix E adds in its "Detail-field dictionaries (per
    /// class, normative)" section (`InvalidValue`, `PlaceholderOrphan`,
    /// `DuplicateId`, `AutofitMismatch`). Additions are additive with a
    /// schema minor bump (DX-INV-1), so this widening is a deliberate,
    /// visible edit, never an inferred one.
    pub const COUNT: usize = 13;

    /// This class's slot in [`DiagnosticClass::ALL`]. Written as an
    /// explicit `match` rather than a `position()` search so the mapping
    /// is a compile-time-total function (a new enum variant fails to
    /// compile here instead of silently landing in slot 0), and pinned
    /// against `ALL` by `class_index_round_trips_through_all` below.
    #[must_use]
    pub fn index(self) -> usize {
        match self {
            DiagnosticClass::Overflow => 0,
            DiagnosticClass::Collision => 1,
            DiagnosticClass::OffSlide => 2,
            DiagnosticClass::Contrast => 3,
            DiagnosticClass::ReadingOrder => 4,
            DiagnosticClass::BrokenReference => 5,
            DiagnosticClass::FontSubstitution => 6,
            DiagnosticClass::UnsupportedScript => 7,
            DiagnosticClass::UnsupportedFeature => 8,
            DiagnosticClass::InvalidValue => 9,
            DiagnosticClass::PlaceholderOrphan => 10,
            DiagnosticClass::DuplicateId => 11,
            DiagnosticClass::AutofitMismatch => 12,
        }
    }

    /// The wire/JSON class id. DX-A1/DX-A2/DX-A3's own pseudocode emits
    /// literal `class=overflow`/`collision`/`contrast` -- this module
    /// follows those executable spellings for the three classes where the
    /// registry table's prose header ("collision/occlusion",
    /// "contrast/min-size") could otherwise be misread as the wire name.
    /// `contrast` additionally disagrees with Appendix E's own older,
    /// condensed JSON Schema enum (`contrast-min-size`) -- see this
    /// module's own top-of-file doc comment for the full three-way
    /// spelling and the "newer section wins" precedent that decided it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            DiagnosticClass::Overflow => "overflow",
            DiagnosticClass::Collision => "collision",
            DiagnosticClass::OffSlide => "off-slide",
            DiagnosticClass::Contrast => "contrast",
            DiagnosticClass::ReadingOrder => "reading-order",
            DiagnosticClass::BrokenReference => "broken-reference",
            DiagnosticClass::FontSubstitution => "font-substitution",
            DiagnosticClass::UnsupportedScript => "unsupported-script",
            DiagnosticClass::UnsupportedFeature => "unsupported-feature",
            DiagnosticClass::InvalidValue => "invalid-value",
            DiagnosticClass::PlaceholderOrphan => "placeholder-orphan",
            DiagnosticClass::DuplicateId => "duplicate-id",
            DiagnosticClass::AutofitMismatch => "autofit-mismatch",
        }
    }
}

/// DX-REQ-12's versioned hint-action enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintAction {
    EnableAutofit,
    ResizeShape,
    MoveShape,
    ReduceText,
    ReorderZ,
    AdjustColor,
    AdjustFontSize,
    EmbedFont,
    FixReference,
    /// No mechanically-actionable hint (includes DX-REQ-18's
    /// no-safe-hint downgrade).
    None,
}

impl HintAction {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            HintAction::EnableAutofit => "enable_autofit",
            HintAction::ResizeShape => "resize_shape",
            HintAction::MoveShape => "move_shape",
            HintAction::ReduceText => "reduce_text",
            HintAction::ReorderZ => "reorder_z",
            HintAction::AdjustColor => "adjust_color",
            HintAction::AdjustFontSize => "adjust_font_size",
            HintAction::EmbedFont => "embed_font",
            HintAction::FixReference => "fix_reference",
            HintAction::None => "none",
        }
    }
}

/// DX-REQ-12: hints are versioned so a future param-schema change is
/// visible per record. `0.1` matches Appendix E's own worked examples
/// (some of which spell it `"0.1"`, others `"0.1.0"` -- another of this
/// appendix's small internal spellings; `"0.1"` is the more common of the
/// two across the v1.9 "Complete per-class diagnostic examples" section).
pub const HINTS_VERSION: &str = "0.1";

/// A repair hint: an action plus enough parameters to apply it mechanically
/// without re-analysis (DX-REQ-18).
#[derive(Debug, Clone, PartialEq)]
pub struct Hint {
    pub action: HintAction,
    /// Free-form params, canonicalized (sorted keys) at serialization time
    /// via [`JsonValue::object_sorted`] -- callers may build this vec in
    /// whatever order is convenient.
    pub params: Vec<(String, JsonValue)>,
}

impl Hint {
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("action".to_string(), JsonValue::str(self.action.as_str())),
            ("hints_version".to_string(), JsonValue::str(HINTS_VERSION)),
            (
                "params".to_string(),
                JsonValue::object_sorted(self.params.clone()),
            ),
        ])
    }
}

/// A shape's resolved device-space rectangle, EMU (DX-INV-2: every
/// diagnostic addressable by ObjectId + EMU geometry).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeometryEmu {
    pub x: i64,
    pub y: i64,
    pub cx: i64,
    pub cy: i64,
}

impl GeometryEmu {
    #[must_use]
    pub fn to_json(self) -> JsonValue {
        JsonValue::Object(vec![
            ("x".to_string(), JsonValue::Int(self.x)),
            ("y".to_string(), JsonValue::Int(self.y)),
            ("cx".to_string(), JsonValue::Int(self.cx)),
            ("cy".to_string(), JsonValue::Int(self.cy)),
        ])
    }

    /// DX-REQ-19's quantization: floor each axis to the nearest 1,000-EMU
    /// grid line (the REQ names the grid, not the rounding direction;
    /// floor is chosen -- documented here, not guessed silently -- for
    /// the same reason a fixed rounding rule matters anywhere else in this
    /// workspace: two engine runs must quantize the *same* raw geometry to
    /// the *same* bucket, and floor is the simplest rule that is trivially
    /// its own inverse-stable neighbor check (`v` and `v+999` both floor
    /// to the same bucket; `v` and `v-1` do not, which is exactly the
    /// "long-lived but not identity-across-real-moves" property the id is
    /// for).
    fn quantized(self) -> (i64, i64, i64, i64) {
        const GRID: i64 = 1_000;
        let q = |v: i64| v.div_euclid(GRID) * GRID;
        (q(self.x), q(self.y), q(self.cx), q(self.cy))
    }
}

/// DX-REQ-19: a diagnostic's long-lived public identity -- 128-bit
/// truncated SHA-256 of (class, object_id, quantized geometry).
#[must_use]
pub fn diagnostic_id(
    class: DiagnosticClass,
    object_id: ObjectId,
    geometry: Option<GeometryEmu>,
) -> [u8; 16] {
    // `geometry: None` has no normative hashing rule in DX-REQ-19 either
    // (every worked example in Appendix E that omits `geometry` also
    // happens to be a class this slice doesn't emit) -- a fixed all-zero
    // bucket is used so the function is still total and deterministic;
    // flagged here rather than silently picked.
    let (x, y, cx, cy) = geometry.map_or((0, 0, 0, 0), GeometryEmu::quantized);
    let mut input = String::new();
    input.push_str(class.as_str());
    input.push('\0');
    input.push_str(&object_id.to_hex());
    input.push('\0');
    input.push_str(&format!("{x},{y},{cx},{cy}"));
    let digest = Sha256::digest(input.as_bytes());
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

/// Render a 128-bit id as 32 lowercase hex chars (same convention
/// [`ObjectId::to_hex`] uses on every other JSON surface in this
/// workspace).
#[must_use]
pub fn hex16(bytes: [u8; 16]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(32);
    for b in bytes {
        out.push(HEX[usize::from(b >> 4)] as char);
        out.push(HEX[usize::from(b & 0x0f)] as char);
    }
    out
}

/// One SPEC-06 Report diagnostic record (Appendix E per-class shape).
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub diagnostic_id: [u8; 16],
    pub class: DiagnosticClass,
    pub severity: Severity,
    /// 0 = document-level (Appendix E JSON schema's own convention).
    pub slide: u32,
    pub object_id: ObjectId,
    pub geometry: Option<GeometryEmu>,
    pub message: String,
    pub detail: Option<Vec<(String, JsonValue)>>,
    pub hint: Option<Hint>,
}

impl Diagnostic {
    /// Construct a diagnostic, deriving `diagnostic_id` from `class` +
    /// `object_id` + `geometry` per DX-REQ-19 -- callers never fabricate
    /// the id themselves, so it can never drift from what the formula
    /// says for the record's own fields.
    #[must_use]
    pub fn new(
        class: DiagnosticClass,
        severity: Severity,
        slide: u32,
        object_id: ObjectId,
        geometry: Option<GeometryEmu>,
        message: impl Into<String>,
    ) -> Diagnostic {
        Diagnostic {
            diagnostic_id: diagnostic_id(class, object_id, geometry),
            class,
            severity,
            slide,
            object_id,
            geometry,
            message: message.into(),
            detail: None,
            hint: None,
        }
    }

    #[must_use]
    pub fn with_detail(mut self, detail: Vec<(String, JsonValue)>) -> Diagnostic {
        self.detail = Some(detail);
        self
    }

    #[must_use]
    pub fn with_hint(mut self, hint: Hint) -> Diagnostic {
        self.hint = Some(hint);
        self
    }

    /// Appendix E's fixed per-record field order (order is semantic here
    /// -- these are not a free-form map, so no sorting is applied, unlike
    /// `detail`/hint `params`).
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let mut pairs = vec![
            (
                "diagnostic_id".to_string(),
                JsonValue::str(hex16(self.diagnostic_id)),
            ),
            ("class".to_string(), JsonValue::str(self.class.as_str())),
            (
                "severity".to_string(),
                JsonValue::str(self.severity.as_str()),
            ),
            ("slide".to_string(), JsonValue::Int(i64::from(self.slide))),
            (
                "object_id".to_string(),
                JsonValue::str(self.object_id.to_hex()),
            ),
        ];
        if let Some(geometry) = self.geometry {
            pairs.push(("geometry".to_string(), geometry.to_json()));
        }
        pairs.push(("message".to_string(), JsonValue::str(self.message.clone())));
        if let Some(detail) = &self.detail {
            pairs.push((
                "detail".to_string(),
                JsonValue::object_sorted(detail.clone()),
            ));
        }
        if let Some(hint) = &self.hint {
            pairs.push(("hint".to_string(), hint.to_json()));
        }
        JsonValue::Object(pairs)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn oid(key: &str) -> ObjectId {
        ObjectId::from_key(key)
    }

    #[test]
    fn class_enum_order_matches_the_registry_table_row_order() {
        // "Report assembly order" sorts by class enum order; this pins
        // that the *derived* Ord actually matches the registry table's
        // own row sequence, not just "some" order -- the exact bug class
        // a reordered `match`/enum-declaration edit could introduce
        // silently (Ord still compiles, just means something different).
        let classes = [
            DiagnosticClass::Overflow,
            DiagnosticClass::Collision,
            DiagnosticClass::OffSlide,
            DiagnosticClass::Contrast,
            DiagnosticClass::ReadingOrder,
            DiagnosticClass::BrokenReference,
            DiagnosticClass::FontSubstitution,
            DiagnosticClass::UnsupportedScript,
            DiagnosticClass::UnsupportedFeature,
        ];
        for w in classes.windows(2) {
            assert!(
                w[0] < w[1],
                "{:?} must sort before {:?} (registry table order)",
                w[0],
                w[1]
            );
        }
    }

    #[test]
    fn widened_classes_sort_after_every_original_registry_table_class() {
        // The four widening additions are appended after the original
        // nine (this file's own top-of-file "Later widening" note): no
        // registry-table row order exists for them, but they must still
        // sort strictly after the whole original set, never interleaved
        // -- an interleaved `Ord` would silently reorder the original
        // nine's own already-pinned "Report assembly order" positions.
        let originals = [
            DiagnosticClass::Overflow,
            DiagnosticClass::Collision,
            DiagnosticClass::OffSlide,
            DiagnosticClass::Contrast,
            DiagnosticClass::ReadingOrder,
            DiagnosticClass::BrokenReference,
            DiagnosticClass::FontSubstitution,
            DiagnosticClass::UnsupportedScript,
            DiagnosticClass::UnsupportedFeature,
        ];
        let widened = [
            DiagnosticClass::InvalidValue,
            DiagnosticClass::PlaceholderOrphan,
            DiagnosticClass::DuplicateId,
            DiagnosticClass::AutofitMismatch,
        ];
        for &orig in &originals {
            for &new in &widened {
                assert!(
                    orig < new,
                    "{orig:?} (original nine) must sort before {new:?} (widened four)"
                );
            }
        }
        for w in widened.windows(2) {
            assert!(
                w[0] < w[1],
                "{:?} must sort before {:?} (this file's own declared widening order)",
                w[0],
                w[1]
            );
        }
    }

    #[test]
    fn widened_classes_wire_strings_match_appendix_e(
    ) {
        // Appendix E's own worked examples (`appendix/appE.tex:299-325`)
        // and Detail-field dictionaries section spell all four plainly,
        // with no three-way disagreement like `contrast`'s -- pinned here
        // so a future edit cannot silently rename the wire id.
        assert_eq!(DiagnosticClass::InvalidValue.as_str(), "invalid-value");
        assert_eq!(
            DiagnosticClass::PlaceholderOrphan.as_str(),
            "placeholder-orphan"
        );
        assert_eq!(DiagnosticClass::DuplicateId.as_str(), "duplicate-id");
        assert_eq!(
            DiagnosticClass::AutofitMismatch.as_str(),
            "autofit-mismatch"
        );
    }

    #[test]
    fn class_index_round_trips_through_all() {
        // `index()` is a hand-written match and `ALL` a hand-written
        // array; nothing but this test stops the two from drifting apart,
        // and a drift would silently mis-attribute A16 per-class drop
        // counts to the wrong class name on the wire.
        assert_eq!(DiagnosticClass::ALL.len(), DiagnosticClass::COUNT);
        for (slot, class) in DiagnosticClass::ALL.into_iter().enumerate() {
            assert_eq!(
                class.index(),
                slot,
                "{class:?} claims slot {} but sits at {slot} in ALL",
                class.index()
            );
        }
    }

    #[test]
    fn contrast_wire_string_is_contrast_not_contrast_min_size() {
        // Pins the three-way spelling disagreement recorded in this
        // module's own top-of-file doc comment: spec06.tex's registry
        // table says `contrast/min-size` (prose column label), Appendix
        // E's older condensed "Report JSON Schema" section's `class` enum
        // (and its matching "One example per emitted class" worked
        // example) says `contrast-min-size`, while Appendix E's newer
        // v1.9 "Complete per-class diagnostic examples" section and
        // spec06.tex's own DX-A3 pseudocode both independently say
        // `contrast`. This class is currently undetected (no DX-A3
        // detector is wired yet), so nothing on the wire depends on this
        // spelling today -- this test exists so a future DX-A3
        // implementation cannot silently regress the already-decided
        // choice.
        assert_eq!(DiagnosticClass::Contrast.as_str(), "contrast");
    }

    #[test]
    fn diagnostic_id_is_deterministic_for_identical_inputs() {
        let g = GeometryEmu {
            x: 100,
            y: 200,
            cx: 300,
            cy: 400,
        };
        let a = diagnostic_id(DiagnosticClass::OffSlide, oid("shape#1"), Some(g));
        let b = diagnostic_id(DiagnosticClass::OffSlide, oid("shape#1"), Some(g));
        assert_eq!(a, b);
    }

    #[test]
    fn diagnostic_id_differs_across_class_object_or_geometry() {
        let g1 = GeometryEmu {
            x: 0,
            y: 0,
            cx: 1_000_000,
            cy: 1_000_000,
        };
        let g2 = GeometryEmu {
            x: 5_000_000,
            y: 0,
            cx: 1_000_000,
            cy: 1_000_000,
        };
        let base = diagnostic_id(DiagnosticClass::OffSlide, oid("shape#1"), Some(g1));
        let diff_class = diagnostic_id(DiagnosticClass::Collision, oid("shape#1"), Some(g1));
        let diff_object = diagnostic_id(DiagnosticClass::OffSlide, oid("shape#2"), Some(g1));
        let diff_geom = diagnostic_id(DiagnosticClass::OffSlide, oid("shape#1"), Some(g2));
        assert_ne!(base, diff_class);
        assert_ne!(base, diff_object);
        assert_ne!(base, diff_geom);
    }

    #[test]
    fn diagnostic_id_is_stable_within_the_1000_emu_quantization_grid() {
        // The whole point of DX-REQ-19's quantization: a diagnostic_id
        // must survive a sub-grid nudge (e.g. a later engine patch's
        // rounding changing by a few EMU) so external systems can still
        // track the "same" finding across runs.
        let g_a = GeometryEmu {
            x: 100,
            y: 100,
            cx: 500,
            cy: 500,
        };
        let g_b = GeometryEmu {
            x: 999,
            y: 100,
            cx: 500,
            cy: 500,
        };
        let a = diagnostic_id(DiagnosticClass::OffSlide, oid("shape#1"), Some(g_a));
        let b = diagnostic_id(DiagnosticClass::OffSlide, oid("shape#1"), Some(g_b));
        assert_eq!(
            a, b,
            "x=100 and x=999 both floor into the [0,1000) grid bucket"
        );

        let g_c = GeometryEmu {
            x: 1_000,
            y: 100,
            cx: 500,
            cy: 500,
        };
        let c = diagnostic_id(DiagnosticClass::OffSlide, oid("shape#1"), Some(g_c));
        assert_ne!(a, c, "x=1000 crosses into the next grid bucket");
    }

    #[test]
    fn diagnostic_to_json_emits_the_appendix_e_field_order() {
        let d = Diagnostic::new(
            DiagnosticClass::OffSlide,
            Severity::Error,
            2,
            oid("shape#off"),
            Some(GeometryEmu {
                x: 11_430_000,
                y: 1_828_800,
                cx: 2_743_200,
                cy: 1_828_800,
            }),
            "shape extends beyond slide bounds",
        )
        .with_hint(Hint {
            action: HintAction::MoveShape,
            params: vec![
                ("dy".to_string(), JsonValue::Int(0)),
                ("dx".to_string(), JsonValue::Int(-2_194_560)),
            ],
        });
        let json = d.to_json().to_canonical_string();
        // Field order is the schema's own order (diagnostic_id, class,
        // severity, slide, object_id, geometry, message, hint) -- checked
        // as one substring so a reordering regression fails this test,
        // not just a "field present somewhere" check.
        let expected_prefix = format!(
            "{{\"diagnostic_id\":\"{}\",\"class\":\"off-slide\",\"severity\":\"error\",\
             \"slide\":2,\"object_id\":\"{}\",\
             \"geometry\":{{\"x\":11430000,\"y\":1828800,\"cx\":2743200,\"cy\":1828800}},\
             \"message\":\"shape extends beyond slide bounds\",\
             \"hint\":{{\"action\":\"move_shape\",\"hints_version\":\"0.1\",\
             \"params\":{{\"dx\":-2194560,\"dy\":0}}}}}}",
            hex16(d.diagnostic_id),
            d.object_id.to_hex()
        );
        assert_eq!(json, expected_prefix);
        // hint.params sorted (dx before dy) even though the caller above
        // built the vec dy-then-dx -- proves object_sorted is actually
        // wired through Hint::to_json, not just unit-tested in isolation.
        assert!(json.contains("\"params\":{\"dx\":-2194560,\"dy\":0}"));
    }
}
