//! SPEC-06 round 8, wired end to end against real `.pptx` bytes: the two
//! detector classes this round adds -- `collision` (DX-A2/DX-REQ-11) and
//! `reading-order` (DX-A4/DX-REQ-10) -- reached through the *production*
//! entry points `xenon_core::verify::verify_document` and
//! `Engine::verify`, not by calling the detectors directly.
//!
//! **Why this file builds its own deck instead of using a corpus fixture
//! as-is.** Every `corpus/00_smoke` fixture is single-shape or
//! shapeless: `minimal` has an empty `p:spTree`, `one-title` has one
//! placeholder with no `a:xfrm` at all, `ascii-text` one text box,
//! `three-slides` three empty slides. None of them can contain a shape
//! pair, so none of them can exercise a *pair* predicate -- and a test
//! that runs a pair detector over a slide with no pairs proves only that
//! it returns empty. The deck here is therefore the real
//! `tools/fixture-src/00_smoke/minimal` package with **one part
//! substituted**: `ppt/slides/slide1.xml`. Every other member --
//! `[Content_Types].xml`, the rels graph, `presentation.xml` (and with it
//! the real `p:sldSz`), the layout, the master, the theme -- is the
//! shipped fixture's own bytes, reassembled with `xenon-opc`'s own
//! writer. It is a real container that opens through the real
//! `Package::open`, the same construction
//! `tests/engine_open_opts_e2e.rs` and `tests/pixel_cap_e2e.rs` already
//! use for their own single-part substitutions.
//!
//! The corpus fixtures are not abandoned: the "a clean real deck stays
//! clean" direction is covered by `verify::tests`' own
//! `verify_document_real_ascii_text_fixture_is_clean` /
//! `..._three_slide_fixture_...` against the shipped corpus bytes, and
//! `one_title_placeholder_without_an_xfrm_reaches_neither_detector`
//! below pins the shipped `one-title.pptx`'s own behavior explicitly.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_core::verify::verify_document;
use xenon_model::object_id::ObjectId;
use xenon_opc::writer::{compress_member, write_zip};
use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, HintAction, Severity};
use xenon_verify::json::JsonValue;
use xenon_verify::report::Report;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Every member of `tools/fixture-src/00_smoke/minimal` except
/// `ppt/slides/slide1.xml`, the one part these tests rewrite. Verified
/// against that directory's own listing; a fixture that grows a member
/// makes the assembled deck fail to open, loudly, rather than silently
/// testing a different package.
const OTHER_MEMBERS: &[&str] = &[
    "[Content_Types].xml",
    "_rels/.rels",
    "ppt/_rels/presentation.xml.rels",
    "ppt/presentation.xml",
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    "ppt/slideLayouts/slideLayout1.xml",
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    "ppt/slideMasters/slideMaster1.xml",
    "ppt/slides/_rels/slide1.xml.rels",
    "ppt/theme/theme1.xml",
];

/// The real `minimal` package with `slide1_xml` substituted for its own
/// (empty-`p:spTree`) slide.
fn build_pptx_with_slide1(slide1_xml: &str) -> Vec<u8> {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("minimal");
    let mut members = Vec::new();
    for rel in OTHER_MEMBERS {
        let path = src.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        members.push(compress_member(rel.as_bytes().to_vec(), &bytes));
    }
    members.push(compress_member(
        b"ppt/slides/slide1.xml".to_vec(),
        slide1_xml.as_bytes(),
    ));
    write_zip(&members).expect("write_zip assembles a valid container")
}

/// The identity `xenon-model` derives for a slide-1 shape with
/// `p:cNvPr@id = cnvpr_id` -- the same `ObjectId::derive_shape` the lift
/// itself calls, so these tests name shapes the way the report does.
fn slide1_shape(cnvpr_id: u32) -> ObjectId {
    ObjectId::derive_shape("/ppt/slides/slide1.xml", cnvpr_id)
}

fn detail(d: &Diagnostic, key: &str) -> JsonValue {
    d.detail
        .as_ref()
        .and_then(|v| v.iter().find(|(k, _)| k == key))
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| panic!("detail {key:?} missing from {d:?}"))
}

fn hint_param(d: &Diagnostic, key: &str) -> JsonValue {
    d.hint
        .as_ref()
        .and_then(|h| h.params.iter().find(|(k, _)| k == key))
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| panic!("hint param {key:?} missing from {d:?}"))
}

fn of_class(report: &Report, class: DiagnosticClass) -> Vec<&Diagnostic> {
    report
        .diagnostics
        .iter()
        .filter(|d| d.class == class)
        .collect()
}

// ---------------------------------------------------------------------
// The deck under test
// ---------------------------------------------------------------------

/// Three shapes, all comfortably inside the fixture's real 12,192,000 x
/// 6,858,000 EMU slide (so `off-slide` stays silent and cannot be
/// confused for either detector's work):
///
/// | z | id | box (EMU) | fill | text |
/// |---|----|-----------|------|------|
/// | 0 | 2 `TextLow`  | (1000000, 4000000) 4000000 x 1500000 | `a:noFill` | yes |
/// | 1 | 3 `TextHigh` | (1000000,  500000) 4000000 x 1500000 | `a:noFill` | yes |
/// | 2 | 4 `Cover`    | (1000000, 4000000) 4000000 x 1500000 | `a:solidFill` opaque | no |
///
/// What each detector must therefore find:
///
/// * **collision**: `Cover` is topmost, opaque, and covers `TextLow`
///   exactly (100% of it, 6x10^12 EMU^2 -- far above both the 2%
///   relative and the 1 cm^2 absolute floors). `TextLow` is
///   content-bearing (it has text) so it is a legal victim. `TextHigh`
///   shares no area with anything. Exactly one collision, at `warning`.
/// * **reading-order**: the two text boxes are the only text-bearing
///   shapes (`Cover` has no `p:txBody`), and they are attached
///   bottom-of-the-slide first. Their vertical spans -- [500000,
///   2000000) and [4000000, 5500000) -- do not overlap at all, so they
///   are two bands and the derived order is strictly top-to-bottom:
///   `TextHigh` then `TextLow`. Both diverge from their attachment
///   indices. Exactly two reading-order findings, at `info`.
const SLIDE_COLLIDING_AND_MISORDERED: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="TextLow"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="1000000" y="4000000"/><a:ext cx="4000000" cy="1500000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p><a:r><a:rPr lang="en-US"/><a:t>Bottom of the slide</a:t></a:r></a:p>
        </p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="3" name="TextHigh"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="1000000" y="500000"/><a:ext cx="4000000" cy="1500000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p><a:r><a:rPr lang="en-US"/><a:t>Top of the slide</a:t></a:r></a:p>
        </p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="4" name="Cover"/>
          <p:cNvSpPr/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="1000000" y="4000000"/><a:ext cx="4000000" cy="1500000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>
        </p:spPr>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"#;

/// The same deck with exactly one byte-range changed: `Cover`'s
/// `a:solidFill` becomes `a:noFill`. DX-A2's `known_transparent => skip`
/// arm must then make the collision -- and only the collision --
/// disappear, with the reading-order findings untouched.
fn slide_with_transparent_cover() -> String {
    let out = SLIDE_COLLIDING_AND_MISORDERED.replace(
        "<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>",
        "<a:noFill/>",
    );
    assert_ne!(
        out, SLIDE_COLLIDING_AND_MISORDERED,
        "the substitution must actually fire"
    );
    out
}

/// The same three shapes with the two text boxes' `a:off/@y` values
/// exchanged (`TextLow`, still attached first, is now the *upper* one on
/// the slide), and nothing else touched. Reading-order must fall silent;
/// the collision must survive but rename its victim, since `Cover` never
/// moved and now sits over whichever text box occupies y=4000000 --
/// `TextHigh`, `p:cNvPr@id` 3.
const SLIDE_COLLIDING_ONLY: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="TextLow"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="1000000" y="500000"/><a:ext cx="4000000" cy="1500000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p><a:r><a:rPr lang="en-US"/><a:t>Bottom of the slide</a:t></a:r></a:p>
        </p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="3" name="TextHigh"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="1000000" y="4000000"/><a:ext cx="4000000" cy="1500000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p><a:r><a:rPr lang="en-US"/><a:t>Top of the slide</a:t></a:r></a:p>
        </p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="4" name="Cover"/>
          <p:cNvSpPr/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="1000000" y="4000000"/><a:ext cx="4000000" cy="1500000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>
        </p:spPr>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"#;

// ---------------------------------------------------------------------
// 1. Both detectors actually fire through the production entry point
// ---------------------------------------------------------------------

#[test]
fn verify_document_reports_the_collision_and_reading_order_findings_of_a_real_deck() {
    let pptx = build_pptx_with_slide1(SLIDE_COLLIDING_AND_MISORDERED);
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    assert_eq!(report.document.slide_count, 1);
    // No `checks` filter (bytes-in entry point) and no unusable detector
    // input -- only the two always-unimplemented classes are named.
    assert_eq!(
        report.skipped_detectors,
        vec![
            "overflow:not_implemented",
            "autofit-mismatch:not_implemented"
        ],
        "{:?}",
        report.skipped_detectors
    );
    assert!(
        of_class(&report, DiagnosticClass::OffSlide).is_empty(),
        "every shape is inside the slide, so off-slide must stay silent"
    );

    // --- collision ---
    let collisions = of_class(&report, DiagnosticClass::Collision);
    assert_eq!(collisions.len(), 1, "{collisions:?}");
    let c = collisions[0];
    assert_eq!(c.severity, Severity::Warning);
    assert_eq!(c.slide, 1);
    assert_eq!(
        c.object_id,
        slide1_shape(2),
        "the occluded shape is TextLow (cNvPr id 2)"
    );
    assert_eq!(
        detail(c, "occluded_by"),
        JsonValue::str(slide1_shape(4).to_hex()),
        "the occluder is Cover (cNvPr id 4)"
    );
    assert_eq!(detail(c, "opacity"), JsonValue::str("known_opaque"));
    assert_eq!(detail(c, "overlap_pct_of_lower"), JsonValue::Int(100));
    // 4,000,000 x 1,500,000 EMU, computed by hand from the authored
    // a:ext above -- the whole of TextLow.
    assert_eq!(detail(c, "overlap_emu2"), JsonValue::Int(6_000_000_000_000));
    assert_eq!(
        c.hint.as_ref().map(|h| h.action),
        Some(HintAction::ReorderZ)
    );
    assert_eq!(
        hint_param(c, "above"),
        JsonValue::str(slide1_shape(4).to_hex())
    );

    // --- reading-order ---
    let ro = of_class(&report, DiagnosticClass::ReadingOrder);
    assert_eq!(ro.len(), 2, "{ro:?}");
    for d in &ro {
        assert_eq!(d.severity, Severity::Info);
        assert_eq!(d.slide, 1);
        assert_eq!(detail(d, "derivation"), JsonValue::str("band_sort_50pct"));
    }
    let low = ro
        .iter()
        .find(|d| d.object_id == slide1_shape(2))
        .expect("a reading-order finding for TextLow");
    assert_eq!(detail(low, "attachment_index"), JsonValue::Int(0));
    assert_eq!(detail(low, "derived_index"), JsonValue::Int(1));
    assert_eq!(
        hint_param(low, "above"),
        JsonValue::str(slide1_shape(3).to_hex()),
        "TextLow belongs immediately above TextHigh in the derived order"
    );

    let high = ro
        .iter()
        .find(|d| d.object_id == slide1_shape(3))
        .expect("a reading-order finding for TextHigh");
    assert_eq!(detail(high, "attachment_index"), JsonValue::Int(1));
    assert_eq!(detail(high, "derived_index"), JsonValue::Int(0));
    // Derived-first: no predecessor to name, so DX-REQ-18's downgrade.
    assert_eq!(high.hint.as_ref().map(|h| h.action), Some(HintAction::None));
    assert_eq!(hint_param(high, "reason"), JsonValue::str("no_safe_hint"));

    // --- the envelope's own counters agree with the records ---
    // infos = 4, not 2: both text shapes (TextLow, TextHigh) author no
    // direct `a:latin`, so both also inherit this deck's own real theme
    // minor-latin slot (`Calibri`) and genuinely substitute to Carlito --
    // two real, separate findings `detect_font_substitution` now reports
    // alongside the two reading-order infos.
    assert_eq!(
        of_class(&report, DiagnosticClass::FontSubstitution).len(),
        2
    );
    assert_eq!(report.summary.errors, 0);
    assert_eq!(report.summary.warnings, 1);
    assert_eq!(report.summary.infos, 4);
    assert!(!report.summary.truncated);
    assert_eq!(report.diagnostics.len(), 5);
}

// ---------------------------------------------------------------------
// 2. Each detector's own decisive input really is decisive
// ---------------------------------------------------------------------

#[test]
fn a_transparent_occluder_removes_the_collision_and_leaves_reading_order_alone() {
    // DX-A2's `known_transparent => skip`, proven by a one-element edit
    // to the authored XML rather than by a hand-built input struct: the
    // geometry, the z order and the text are byte-identical to the
    // previous test's deck.
    let pptx = build_pptx_with_slide1(&slide_with_transparent_cover());
    let report = verify_document(&pptx).expect("verify");
    assert!(
        of_class(&report, DiagnosticClass::Collision).is_empty(),
        "an a:noFill occluder must not assert a collision: {:?}",
        report.diagnostics
    );
    assert_eq!(
        of_class(&report, DiagnosticClass::ReadingOrder).len(),
        2,
        "the fill change must not disturb the reading-order findings"
    );
    // Same two font-substitution findings as the previous test (the fill
    // change touches only `Cover`, not either text shape's own inherited
    // typeface).
    assert_eq!(
        of_class(&report, DiagnosticClass::FontSubstitution).len(),
        2
    );
    assert_eq!(report.summary.warnings, 0);
    assert_eq!(report.summary.infos, 4);
}

#[test]
fn attaching_the_text_boxes_top_first_silences_reading_order_only() {
    // The mirror-image control: same three shapes, same fills, but the
    // two text boxes swap their `a:off/@y`, so attachment order now
    // matches the derived (top-to-bottom) order.
    let pptx = build_pptx_with_slide1(SLIDE_COLLIDING_ONLY);
    let report = verify_document(&pptx).expect("verify");
    assert!(
        of_class(&report, DiagnosticClass::ReadingOrder).is_empty(),
        "attachment order now matches the derived order: {:?}",
        report.diagnostics
    );
    // `Cover` did not move, so it now sits over whichever text box is at
    // y=4000000 -- TextHigh (cNvPr id 3) after the swap.
    let collisions = of_class(&report, DiagnosticClass::Collision);
    assert_eq!(collisions.len(), 1, "{collisions:?}");
    assert_eq!(collisions[0].object_id, slide1_shape(3));
    // Same two font-substitution findings as the sibling decks above (both
    // text shapes still author no direct `a:latin`, regardless of which
    // one sits on top).
    assert_eq!(
        of_class(&report, DiagnosticClass::FontSubstitution).len(),
        2
    );
    assert_eq!(report.summary.infos, 2);
    assert_eq!(report.summary.warnings, 1);
}

// ---------------------------------------------------------------------
// 3. The frozen `Engine::verify` surface carries them too
// ---------------------------------------------------------------------

#[test]
fn engine_verify_json_carries_both_new_classes_for_the_same_deck() {
    // App L C.2's frozen `verify(opts_json) -> report_json`: the classes
    // must be reachable through the *public* JSON surface, not only
    // through the in-crate `Report` struct. This is the check that would
    // fail if the detectors were wired into `verify_document` alone and
    // `Engine::verify` had kept its own separate path.
    let pptx = build_pptx_with_slide1(SLIDE_COLLIDING_AND_MISORDERED);
    let blobs = [Blob {
        name: "document",
        bytes: &pptx,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open the assembled deck");
    let json = engine.verify("{}").expect("verify must answer");

    assert_eq!(
        json.matches("\"class\":\"collision\"").count(),
        1,
        "report_json: {json}"
    );
    assert_eq!(
        json.matches("\"class\":\"reading-order\"").count(),
        2,
        "report_json: {json}"
    );
    // Both text shapes' own inherited Calibri -> Carlito substitutions.
    assert_eq!(
        json.matches("\"class\":\"font-substitution\"").count(),
        2,
        "report_json: {json}"
    );
    assert!(json.contains("\"opacity\":\"known_opaque\""));
    assert!(json.contains("\"derivation\":\"band_sort_50pct\""));
    assert!(json.contains("\"errors\":0,\"warnings\":1,\"infos\":4"));

    // Byte-for-byte identical to the bytes-in entry point, so the two
    // paths cannot drift (the same property `engine.rs`'s own tests pin
    // for the pre-existing detectors).
    let direct = verify_document(&pptx).expect("verify").to_json_string();
    assert_eq!(json, direct);
}

// ---------------------------------------------------------------------
// 4. DX-INV-3: the report is a pure function of its inputs
// ---------------------------------------------------------------------

#[test]
fn the_same_deck_verifies_to_byte_identical_json_across_repeated_runs() {
    let pptx = build_pptx_with_slide1(SLIDE_COLLIDING_AND_MISORDERED);
    let first = verify_document(&pptx).expect("verify").to_json_string();
    for _ in 0..8 {
        let again = verify_document(&pptx).expect("verify").to_json_string();
        assert_eq!(again, first, "DX-INV-3: reports must be reproducible");
    }
}

// ---------------------------------------------------------------------
// 5. The shipped corpus fixtures, unchanged, stay honest
// ---------------------------------------------------------------------

#[test]
fn one_title_placeholder_without_an_xfrm_reaches_neither_geometry_detector() {
    // `corpus/00_smoke/one-title.pptx`'s only shape is a `title`
    // placeholder authored with `<p:spPr/>` -- no `a:xfrm` at all -- so
    // `resolve_shape_rects` yields no rect for it (xenon-layout's own
    // documented "omission, not a wrong answer" rule for inherited
    // placeholder boxes). Collision/reading-order both consume rects, so
    // both see an empty slide. Pinned here so the day placeholder
    // inheritance lands, this test fails and the scope note in
    // `verify.rs`'s doc comment gets updated instead of quietly becoming
    // false.
    //
    // **Not diagnostic-free overall** (title/collision/reading-order only,
    // this test's own actual scope, hence the rename from its own former
    // "...reaches_neither_detector"): the placeholder's own run authors no
    // direct `a:latin`, so -- needing no rect at all, unlike the two
    // geometry detectors above -- it inherits the fixture's own theme
    // *major*-latin slot (`Calibri Light`, the title slot; distinct from
    // `ascii-text.pptx`'s minor-latin `Calibri` case elsewhere in this
    // suite) and genuinely substitutes to Carlito. `"Calibri Light"` is
    // not one of `family_for_typeface`'s six named aliases, so this
    // lands on Carlito via the catch-all fallback, not a designed
    // Croscore pairing -- `metric_compatible:false`.
    let bytes = fs::read(
        repo_root()
            .join("corpus")
            .join("00_smoke")
            .join("one-title.pptx"),
    )
    .expect("read the shipped one-title fixture");
    let report = verify_document(&bytes).expect("verify");
    assert_eq!(report.document.slide_count, 1);
    assert!(
        of_class(&report, DiagnosticClass::Collision).is_empty(),
        "no rect means no collision input: {:?}",
        report.diagnostics
    );
    assert!(
        of_class(&report, DiagnosticClass::ReadingOrder).is_empty(),
        "no rect means no reading-order input: {:?}",
        report.diagnostics
    );
    let subs = of_class(&report, DiagnosticClass::FontSubstitution);
    assert_eq!(subs.len(), 1, "{:?}", report.diagnostics);
    let d = subs[0];
    assert_eq!(d.severity, Severity::Info);
    assert_eq!(d.geometry, None, "no a:xfrm means no rect to attach either");
    assert_eq!(
        d.message,
        "Calibri Light substituted with Carlito (not metric-compatible)"
    );
    assert_eq!(detail(d, "requested"), JsonValue::str("Calibri Light"));
    assert_eq!(detail(d, "used"), JsonValue::str("Carlito"));
    assert_eq!(detail(d, "metric_compatible"), JsonValue::Bool(false));
    assert_eq!(detail(d, "layout_affecting"), JsonValue::Bool(true));
    assert_eq!(report.diagnostics.len(), 1);
}
