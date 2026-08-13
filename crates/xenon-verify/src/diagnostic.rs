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
/// registry (normative; full)"). Declared in the registry table's own
/// row order so the derived [`Ord`] *is* the "class enum order" the
/// "Report assembly order" section sorts by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagnosticClass {
    Overflow,
    Collision,
    OffSlide,
    Contrast,
    ReadingOrder,
    BrokenReference,
    FontSubstitution,
    UnsupportedScript,
    UnsupportedFeature,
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
    ];

    /// The frozen v0.1 class count (spec06.tex "Diagnostic class registry
    /// (normative; full)" -- nine rows). Additions are additive with a
    /// schema minor bump (DX-INV-1), so this widening is a deliberate,
    /// visible edit, never an inferred one.
    pub const COUNT: usize = 9;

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
