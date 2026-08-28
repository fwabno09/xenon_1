//! **unsupported-script** (spec06.tex "Diagnostic
//! class registry (normative; full)" table row, `specs/spec06.tex:25`,
//! quoted verbatim: "run script outside LR-REQ-10 subset" -> **info**,
//! hint `none`). Unlike `overflow`/`collision`/`contrast`/`reading-order`/
//! `broken-reference`/`duplicate-id`, this class has no `DX-A`-numbered
//! pseudocode section of its own anywhere in spec06.tex (that section's
//! own `DX-A1`..`DX-A6` cover exactly those other six classes and stop --
//! `specs/spec06.tex:82-156`) -- the registry table row above is the only
//! normative description of this detector's own rule.
//!
//! # Where LR-REQ-10's own subset is actually enumerated (a real gap,
//! documented rather than guessed past)
//!
//! `specs/spec04.tex` never spells out LR-REQ-10 itself -- every mention of
//! it (`specs/spec04.tex:31`'s "supported subset LR-REQ-10" summary
//! parenthetical; `appendix/appB.tex:130`'s registry row, "script subset
//! declaration", traced to decision D8, test count `0`, status `P`
//! (pending)) names the requirement without stating which scripts it
//! covers. The one place a concrete script list *is* tied to LR-REQ-10 by
//! name is `specs/spec16.tex`'s own `FONT-REQ-3` ("For every script in the
//! LR-REQ-10 subset: a stress fixture ... must shape to identical glyph
//! streams") together with that same spec's "Script conformance program
//! (per-family detail)" table (`specs/spec16.tex:47-62`), which is the
//! fixture-family breakdown FONT-REQ-3's own "every script" quantifies
//! over. [`SUPPORTED_SCRIPTS`] below is that table's six family rows,
//! mapped onto concrete `unicode_script::Script` values:
//!
//! - "Latin/Cyrillic/Greek" -> `Latin`, `Cyrillic`, `Greek`.
//! - "Arabic/Hebrew" -> `Arabic`, `Hebrew`.
//! - "Devanagari + Indic set" -> `Devanagari` (named explicitly) plus the
//!   nine other scheduled Brahmic scripts conventionally grouped under
//!   "Indic" in the same way ICU/Windows complex-script tooling groups
//!   them: `Bengali`, `Gujarati`, `Gurmukhi`, `Kannada`, `Malayalam`,
//!   `Oriya`, `Sinhala`, `Tamil`, `Telugu`. "Indic set" names no exact
//!   membership anywhere in this workspace's specs -- this is a judgment
//!   call, flagged here rather than silently picked, not a transcription
//!   of a normative list.
//! - "CJK" -> `Han`, `Hiragana`, `Katakana`, `Hangul`, `Bopomofo` (the row
//!   also names ruby as "declared unsupported" -- a rendering-fidelity
//!   statement about a feature, not a script exclusion, so it does not
//!   narrow this set).
//! - "Thai/Lao/Khmer" -> `Thai`, `Lao`, `Khmer`.
//! - "Emoji/symbols" -> no dedicated UAX #24 `Script` value exists for
//!   this row (emoji code points are overwhelmingly `Script::Common`,
//!   already exempt below); it adds nothing to this list.
//!
//! Every other explicit `Script` value UAX #24 defines (`Armenian`,
//! `Georgian`, `Ethiopic`, `Myanmar`, `Thaana`, `Tibetan`, `Mongolian`,
//! and the rest) is therefore outside the v0.1 subset and gets flagged.
//! This is a real, disclosed reading of a genuinely underspecified
//! requirement, not a mapping pass over an already-normative list -- a
//! future D8 ruling that names LR-REQ-10's membership explicitly should
//! be checked against [`SUPPORTED_SCRIPTS`] and this list updated to
//! match, not the other way around.
//!
//! # Real input, no invented plumbing
//!
//! Script classification itself is not invented here: `xenon-layout`'s
//! own [`xenon_layout::itemize::itemize_by_script`] (LR-REQ-4/5, dep-intake
//! 005) already computes real per-run UAX #24 script boundaries -- the
//! same primitive [`xenon_layout::runs::itemize_text_runs`] joins with
//! BiDi levels for LR-A3 step 2 proper. **What is not already wired
//! anywhere in this workspace**, corrected here rather than assumed:
//! neither that itemizer nor its `runs`/`segment` siblings are reachable
//! from any render entry point yet (each module's own doc comment says so
//! plainly, and `xenon-core::text`'s own `ResolvedTextRun::family` doc
//! comment independently confirms it: "no per-character script
//! itemization at this point in the pipeline"), so no resolved scene or
//! shaped-run type anywhere in this workspace already carries a per-run
//! script tag for this detector to simply read. This detector calls
//! `itemize_by_script` itself, directly, on the plain text its caller
//! supplies -- the same "detector does its own real analysis over a real
//! upstream primitive" shape [`crate::collision`]'s opacity classification
//! and [`crate::reading_order`]'s band sort already take, not the
//! "detect upstream, only map the record shape here" shape
//! `xenon_core::verify::map_broken_reference` uses for `broken-reference`
//! (that shape needs an *existing* upstream diagnostic to map, and none
//! exists for script support).
//!
//! Like [`crate::off_slide`]/[`crate::collision`]/[`crate::reading_order`],
//! this crate has no `xenon-model` edge declared (ARCH-REQ-1;
//! `crates/xenon-verify/Cargo.toml`'s own comment), so [`TextShape`] takes
//! plain caller-supplied `(rect, text)` pairs rather than reaching into
//! the model tree itself -- the same "the caller that already lifted the
//! part passes the fact through" posture every other detector in this
//! crate already follows.
//!
//! # Granularity, stated rather than implied
//!
//! The registry rule speaks of a *run's* script, but no per-run resolved
//! geometry exists anywhere in this workspace yet (only per-*shape*
//! `ResolvedRect`, the same boundary [`crate::off_slide`]'s own doc
//! comment names for rotation) -- so, like every other detector in this
//! module, findings are addressed by the shape's own ObjectId + rect
//! (DX-INV-2), not a synthesized sub-shape geometry. A shape's full text
//! content (concatenated across its runs, exactly as the model orders
//! them) is itemized as one string; **one diagnostic is emitted per
//! distinct unsupported [`Script`] found in that shape**, not per
//! character run -- if two separate runs in the same shape both carry
//! (say) Mongolian text, that is one finding, not two, since a second
//! finding at the identical (class, object_id, geometry) triple would
//! carry the identical [`crate::diagnostic::diagnostic_id`] anyway (DX-
//! REQ-19 hashes only those three fields) and so could never be
//! distinguished from the first on the wire. A shape carrying *two
//! different* unsupported scripts (e.g. Mongolian and Tifinagh in the
//! same text box) does still get two findings -- same object/geometry,
//! different `detail.script` -- an accepted, disclosed limitation of
//! DX-REQ-19's own id formula, not something this detector can fix
//! unilaterally.
//!
//! # Detail/message shape
//!
//! `appendix/appE.tex`'s newer, more detailed "Complete per-class
//! diagnostic examples (v1.9)" section (the section
//! `xenon_verify::diagnostic`'s own top-of-file doc comment establishes as
//! the tie-break precedent for every other field-shape disagreement in
//! this taxonomy) has **no `unsupported-script` entry at all** -- a real
//! gap in that section's own "one example per row" completeness claim,
//! not a resolvable disagreement between two readings. The only concrete
//! worked example for this class anywhere in the specs is the older,
//! condensed "One example per emitted class" section
//! (`appendix/appE.tex:118-121`): `detail:"script=Mongolian
//! run_range=[0,14)"`, `message:"script outside the v0.1 shaping subset;
//! best-effort layout"`. This module reuses that message verbatim (the
//! same "copy the spec's own worked message" precedent
//! [`crate::off_slide`]'s `"shape extends beyond slide bounds"` already
//! set) and follows it for the `detail.script` field name, but represents
//! `detail` as this crate's own object shape (`{"script": "..."}`, via
//! [`Diagnostic::with_detail`]) rather than that older section's flat
//! string -- every other class in this crate already made that same
//! object-over-string choice (`diagnostic.rs`'s own doc comment records
//! it for the `geometry`/`geometry_emu` disagreement). `run_range` is not
//! reproduced: it addresses a byte offset into one run's own text, a
//! narrower unit than this detector's per-shape aggregate scope (see
//! above), so a `run_range` here would either be misleadingly narrow or
//! fabricated.
use unicode_script::Script;
use xenon_layout::geometry::ResolvedRect;
use xenon_layout::itemize::itemize_by_script;

use crate::diagnostic::{Diagnostic, DiagnosticClass, GeometryEmu, Hint, HintAction, Severity};
use crate::json::JsonValue;

/// LR-REQ-10's own worked message, `appendix/appE.tex:121`, reused
/// verbatim -- see this module's own doc comment, "Detail/message shape".
const MESSAGE: &str = "script outside the v0.1 shaping subset; best-effort layout";

/// LR-REQ-10's supported-script subset, as this module reads it -- see
/// this module's own top-of-file doc comment for exactly which spec
/// passage justifies each entry and which entries are a documented
/// judgment call rather than a transcription. Declared as a plain slice,
/// not a `HashSet` (ARCH-REQ-18 bans non-deterministic collections on an
/// output-affecting path; a linear scan over ~20 entries is not a
/// performance concern for a per-shape, not per-character, detector).
const SUPPORTED_SCRIPTS: &[Script] = &[
    // Latin/Cyrillic/Greek.
    Script::Latin,
    Script::Cyrillic,
    Script::Greek,
    // Arabic/Hebrew.
    Script::Arabic,
    Script::Hebrew,
    // Devanagari + Indic set.
    Script::Devanagari,
    Script::Bengali,
    Script::Gujarati,
    Script::Gurmukhi,
    Script::Kannada,
    Script::Malayalam,
    Script::Oriya,
    Script::Sinhala,
    Script::Tamil,
    Script::Telugu,
    // CJK.
    Script::Han,
    Script::Hiragana,
    Script::Katakana,
    Script::Hangul,
    Script::Bopomofo,
    // Thai/Lao/Khmer.
    Script::Thai,
    Script::Lao,
    Script::Khmer,
];

/// Whether `script` is inside the v0.1 [`SUPPORTED_SCRIPTS`] subset.
/// `Script::Common` is always supported -- it carries no script identity
/// of its own (digits, punctuation, whitespace; UAX #24's own "extends
/// the surrounding run" neutral, per [`itemize_by_script`]'s own doc
/// comment), so flagging it would not describe any real authored script.
/// `Script::Inherited`/`Script::Unknown` never reach here in practice --
/// `itemize_by_script` never returns either as a run's own resolved
/// `script` (its doc comment: both are neutrals that extend a
/// surrounding run, and the empty-input/all-neutral-input fallback is
/// `Common`, not `Unknown`) -- but both are matched explicitly rather
/// than falling through to the "unsupported" arm on principle: an
/// unassigned/combining code point is not evidence of an unsupported
/// *script*, the one thing this detector claims to measure.
fn is_supported(script: Script) -> bool {
    matches!(script, Script::Common | Script::Inherited | Script::Unknown)
        || SUPPORTED_SCRIPTS.contains(&script)
}

/// One text-bearing shape as this detector sees it -- see this module's
/// own doc comment, "Real input, no invented plumbing".
#[derive(Debug, Clone)]
pub struct TextShape {
    /// The shape's resolved device-space rectangle (SPEC-04 output);
    /// `rect.id` is this finding's `object_id` (DX-INV-2).
    pub rect: ResolvedRect,
    /// The shape's full text content, concatenated across every run in
    /// document order (paragraph breaks may or may not be represented by
    /// the caller -- itemization does not care, since no supported/
    /// unsupported script boundary can ever fall on a paragraph-break
    /// character itself).
    pub text: String,
}

/// The unsupported-script detector: emits one info diagnostic per (shape,
/// distinct unsupported script) pair found in `shapes`' own text -- see
/// this module's own doc comment, "Granularity", for exactly why that is
/// the unit and not "per run" or "per shape".
#[must_use]
pub fn detect_unsupported_script(shapes: &[TextShape], slide: u32) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for shape in shapes {
        // Insertion-ordered dedup, not a `HashSet` (ARCH-REQ-18) -- a
        // shape's own distinct-unsupported-script count is bounded by
        // however many scripts UAX #24 defines, never a hostile-input
        // scaling concern.
        let mut seen: Vec<Script> = Vec::new();
        for run in itemize_by_script(&shape.text) {
            if is_supported(run.script) || seen.contains(&run.script) {
                continue;
            }
            seen.push(run.script);
            let geometry = GeometryEmu {
                x: shape.rect.off_x,
                y: shape.rect.off_y,
                cx: shape.rect.ext_cx,
                cy: shape.rect.ext_cy,
            };
            out.push(
                Diagnostic::new(
                    DiagnosticClass::UnsupportedScript,
                    Severity::Info,
                    slide,
                    shape.rect.id,
                    Some(geometry),
                    MESSAGE,
                )
                .with_detail(vec![(
                    "script".to_string(),
                    JsonValue::str(run.script.full_name()),
                )])
                .with_hint(Hint {
                    action: HintAction::None,
                    params: vec![],
                }),
            );
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_layout::geometry::ObjectId;

    fn shape(key: &str, text: &str) -> TextShape {
        TextShape {
            rect: ResolvedRect {
                id: ObjectId::from_key(key),
                off_x: 914_400,
                off_y: 914_400,
                ext_cx: 6_096_000,
                ext_cy: 1_143_000,
                rot_60kdeg: 0,
            },
            text: text.to_string(),
        }
    }

    // Real script text used across this module's tests, not placeholder
    // ASCII stand-ins: Mongolian ("ᠮᠣᠩᠭᠣᠯ", Mongolian script, outside the
    // v0.1 subset) and Tifinagh ("ⵜⵉⴼⵉⵏⴰⵖ", also outside it) as the two
    // unsupported scripts; Latin, Cyrillic, Arabic, Devanagari, Han, and
    // Thai as representative supported scripts, one from each
    // `SUPPORTED_SCRIPTS` family.

    #[test]
    fn pure_latin_text_emits_nothing() {
        let shapes = [shape("a", "The quick brown fox jumps over the lazy dog.")];
        let out = detect_unsupported_script(&shapes, 1);
        assert!(out.is_empty(), "pure Latin text must never false-positive");
    }

    #[test]
    fn every_supported_family_representative_emits_nothing_on_its_own() {
        // One representative per SUPPORTED_SCRIPTS family (see this
        // module's own top-of-file doc comment) -- each checked in total
        // isolation so a single mis-mapped family cannot hide behind
        // another family's own pass.
        let cases = [
            ("latin", "Hello world"),
            ("cyrillic", "Привет мир"),
            ("greek", "Γειά σου Κόσμε"),
            ("arabic", "مرحبا بالعالم"),
            ("hebrew", "שלום עולם"),
            ("devanagari", "नमस्ते दुनिया"),
            ("bengali", "ওহে বিশ্ব"),
            ("han", "你好世界"),
            ("hiragana", "こんにちは"),
            ("katakana", "コンピュータ"),
            ("hangul", "안녕하세요"),
            ("thai", "สวัสดีชาวโลก"),
            ("lao", "ສະບາຍດີ"),
            ("khmer", "សួស្តី"),
        ];
        for (key, text) in cases {
            let shapes = [shape(key, text)];
            let out = detect_unsupported_script(&shapes, 1);
            assert!(
                out.is_empty(),
                "supported-script text {text:?} ({key}) must not be flagged, got {out:?}"
            );
        }
    }

    #[test]
    fn digits_and_punctuation_only_text_emits_nothing() {
        // All-Common text (itemize_by_script's own degenerate fallback) --
        // must not be misread as "no explicit script -> Unknown ->
        // unsupported".
        let shapes = [shape("a", "123-456, 78.90%!")];
        let out = detect_unsupported_script(&shapes, 1);
        assert!(out.is_empty());
    }

    #[test]
    fn empty_text_emits_nothing() {
        let shapes = [shape("a", "")];
        let out = detect_unsupported_script(&shapes, 1);
        assert!(out.is_empty());
    }

    #[test]
    fn pure_mongolian_text_emits_exactly_one_finding_with_correct_location_and_detail() {
        let shapes = [shape("mongol-shape", "ᠮᠣᠩᠭᠣᠯ")];
        let out = detect_unsupported_script(&shapes, 3);
        assert_eq!(out.len(), 1);
        let d = &out[0];
        assert_eq!(d.class, DiagnosticClass::UnsupportedScript);
        assert_eq!(d.severity, Severity::Info);
        assert_eq!(d.slide, 3);
        assert_eq!(
            d.object_id,
            ObjectId::from_key("mongol-shape"),
            "diagnostic must target the real shape's own ObjectId"
        );
        assert_eq!(
            d.geometry,
            Some(GeometryEmu {
                x: 914_400,
                y: 914_400,
                cx: 6_096_000,
                cy: 1_143_000
            }),
            "diagnostic must carry the real shape's own resolved rect (DX-INV-2)"
        );
        assert_eq!(d.message, MESSAGE);
        let detail = d.detail.as_ref().expect("detail present");
        assert_eq!(
            detail,
            &vec![("script".to_string(), JsonValue::str("Mongolian"))]
        );
        let hint = d.hint.as_ref().expect("hint present");
        assert_eq!(hint.action, HintAction::None);
        assert!(hint.params.is_empty());
    }

    #[test]
    fn mixed_supported_and_unsupported_script_runs_flags_only_the_unsupported_one() {
        // The task's own "real test" shape: one shape whose text mixes a
        // supported-script run ("Hello, ") with an unsupported-script run
        // (Mongolian) -- only the unsupported portion may produce a
        // finding, and the supported portion must never contribute one of
        // its own.
        let shapes = [shape("mixed", "Hello, ᠮᠣᠩᠭᠣᠯ world")];
        let out = detect_unsupported_script(&shapes, 2);
        assert_eq!(
            out.len(),
            1,
            "exactly one finding: the Latin portions must not also flag, got {out:?}"
        );
        let detail = out[0].detail.as_ref().expect("detail present");
        assert_eq!(
            detail,
            &vec![("script".to_string(), JsonValue::str("Mongolian"))]
        );
    }

    #[test]
    fn only_the_unsupported_shape_is_flagged_when_multiple_shapes_are_present() {
        let shapes = [
            shape("latin-shape", "Hello world"),
            shape("mongol-shape", "ᠮᠣᠩᠭᠣᠯ"),
            shape("cyrillic-shape", "Привет"),
        ];
        let out = detect_unsupported_script(&shapes, 1);
        assert_eq!(out.len(), 1, "only the Mongolian shape must be flagged");
        assert_eq!(out[0].object_id, ObjectId::from_key("mongol-shape"));
    }

    #[test]
    fn two_distinct_unsupported_scripts_in_one_shape_each_get_their_own_finding() {
        let shapes = [shape("multi", "ᠮᠣᠩᠭᠣᠯ ⵜⵉⴼⵉⵏⴰⵖ")];
        let out = detect_unsupported_script(&shapes, 1);
        assert_eq!(out.len(), 2, "two distinct unsupported scripts: {out:?}");
        let scripts: Vec<&JsonValue> = out
            .iter()
            .map(|d| {
                let detail = d.detail.as_ref().expect("detail present");
                &detail
                    .iter()
                    .find(|(k, _)| k == "script")
                    .expect("script key present")
                    .1
            })
            .collect();
        assert!(scripts.contains(&&JsonValue::str("Mongolian")));
        assert!(scripts.contains(&&JsonValue::str("Tifinagh")));
    }

    #[test]
    fn repeated_unsupported_script_within_one_shape_is_deduplicated_to_one_finding() {
        // Two separate Mongolian-script runs (split by an intervening
        // Latin word) in the same shape must still produce exactly one
        // finding -- see this module's own doc comment, "Granularity",
        // for why a second same-script finding at an identical (class,
        // object_id, geometry) triple would be indistinguishable on the
        // wire from the first.
        let shapes = [shape("dup", "ᠮᠣᠩᠭᠣᠯ and ᠮᠣᠩᠭᠣᠯ again")];
        let out = detect_unsupported_script(&shapes, 1);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn diagnostic_id_is_deterministic_for_identical_input() {
        let shapes = [shape("mongol-shape", "ᠮᠣᠩᠭᠣᠯ")];
        let a = detect_unsupported_script(&shapes, 1);
        let b = detect_unsupported_script(&shapes, 1);
        assert_eq!(a, b, "same input must produce byte-identical findings");
    }

    #[test]
    fn multiple_unsupported_shapes_each_get_their_own_diagnostic_order_independent_of_detection_order(
    ) {
        let shapes = [shape("z", "ᠮᠣᠩᠭᠣᠯ"), shape("a", "ᠮᠣᠩᠭᠣᠯ")];
        let out = detect_unsupported_script(&shapes, 0);
        assert_eq!(out.len(), 2, "both unsupported shapes must be reported");
        let ids: std::collections::BTreeSet<_> = out.iter().map(|d| d.object_id).collect();
        assert_eq!(
            ids,
            [ObjectId::from_key("z"), ObjectId::from_key("a")]
                .into_iter()
                .collect()
        );
    }
}
