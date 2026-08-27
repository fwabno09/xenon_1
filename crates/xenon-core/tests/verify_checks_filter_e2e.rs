//! App L C.6.4's `checks?:[class filter]` `VerifyOptions` field, reached
//! end to end through the *production* entry point [`Engine::verify`] --
//! not by calling `crate::verify::wants`/`parse_checks_filter` directly.
//!
//! **The deck under test** is the same "real `minimal` package with
//! `ppt/slides/slide1.xml` substituted" construction
//! `tests/verify_collision_reading_order_e2e.rs` already established (see
//! that file's own doc comment for why: no `corpus/00_smoke` fixture has
//! a shape pair, so none can exercise a pair predicate), reusing that same
//! file's own `SLIDE_COLLIDING_AND_MISORDERED` deck byte-for-byte -- a
//! real deck already proven (by that sibling file's own assertions) to
//! trip *two* detector classes at once, `collision` (1 finding) and
//! `reading-order` (2 findings), with `off-slide` staying silent. That
//! "triggers multiple classes" property is exactly what this file's own
//! `checks:["collision"]` tests need: proof that the other class's
//! findings are actually gated at the detector call site, not merely
//! absent because the input never would have produced them.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_core::verify::verify_document;
use xenon_opc::writer::{compress_member, write_zip};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Identical to `verify_collision_reading_order_e2e.rs`'s own
/// `OTHER_MEMBERS` -- every member of `tools/fixture-src/00_smoke/minimal`
/// except the one part these tests rewrite.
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

/// Byte-for-byte the same deck `verify_collision_reading_order_e2e.rs`
/// proves trips `collision` (1 finding, `TextLow` occluded by the opaque
/// `Cover`) and `reading-order` (2 findings, the two text boxes attach in
/// the wrong order) simultaneously, with `off-slide` silent (every shape
/// is on-slide).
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

/// Sanity pin, independent of `checks`: proves the deck really does trip
/// both classes at once through the exact same production entry point
/// (`Engine::verify`) the `checks`-filtered tests below use, so a future
/// edit that accidentally silences one of the two classes fails *this*
/// test rather than making the filtered tests below pass for the wrong
/// reason (a filter can't be proven to remove something that was never
/// there).
#[test]
fn unfiltered_verify_reports_both_collision_and_reading_order_and_names_only_the_unimplemented_classes(
) {
    let pptx = build_pptx_with_slide1(SLIDE_COLLIDING_AND_MISORDERED);
    let blobs = [Blob {
        name: "document",
        bytes: &pptx,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open the assembled deck");
    let json = engine.verify("{}").expect("verify with no checks filter");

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
    // Both text shapes author no direct `a:latin`, so they also inherit
    // this deck's own theme minor-latin slot (`Calibri`) and genuinely
    // substitute to Carlito -- two real, separate findings
    // `detect_font_substitution` now reports alongside collision/
    // reading-order.
    assert_eq!(
        json.matches("\"class\":\"font-substitution\"").count(),
        2,
        "report_json: {json}"
    );

    // No `checks` field at all -> every implemented class ran, so
    // `skipped_detectors[]` names only the two classes this workspace has
    // no detector for at all, never a `:filtered` entry.
    assert!(
        json.contains(
            "\"skipped_detectors\":[\"overflow:not_implemented\",\"autofit-mismatch:not_implemented\"]"
        ),
        "report_json: {json}"
    );
    assert!(!json.contains(":filtered"), "report_json: {json}");

    // The bytes-in entry point must agree byte-for-byte (same property
    // the sibling collision/reading-order file pins for the pre-`checks`
    // detectors).
    let direct = verify_document(&pptx)
        .expect("verify_document")
        .to_json_string();
    assert_eq!(json, direct);
}

/// The real behavior this task adds: `checks:["collision"]` must make
/// `reading-order`'s two real findings disappear from a deck that (per
/// the test above) genuinely produces them when unfiltered -- gated at
/// the detector call site, not merely absent -- and must name every class
/// this call did not run, `reading-order` included, in
/// `skipped_detectors[]` with a `:filtered` reason distinct from the
/// classes named `:not_implemented` regardless of `checks`.
#[test]
fn checks_limited_to_collision_reports_only_collision_and_names_every_other_class_filtered() {
    let pptx = build_pptx_with_slide1(SLIDE_COLLIDING_AND_MISORDERED);
    let blobs = [Blob {
        name: "document",
        bytes: &pptx,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open the assembled deck");
    let json = engine
        .verify(r#"{"checks":["collision"]}"#)
        .expect("verify with checks limited to collision");

    // --- only the requested class's diagnostics appear ---
    assert_eq!(
        json.matches("\"class\":\"collision\"").count(),
        1,
        "the requested class's real finding must still appear: {json}"
    );
    assert_eq!(
        json.matches("\"class\":\"reading-order\"").count(),
        0,
        "reading-order must not run when checks excludes it, even though \
         this exact deck produces two real findings for it when \
         unfiltered: {json}"
    );

    // --- every other class is named in skipped_detectors[], `:filtered` ---
    // Includes 3 of the 4 Appendix E semantic-oracle classes a sibling
    // round widened DiagnosticClass with (invalid-value, placeholder-orphan,
    // duplicate-id) -- duplicate-id now has a real detector, but
    // `checks: ["collision"]` still excludes it, so it is correctly
    // `:filtered` here too, same as every other non-requested class, real
    // detector or not. `font-substitution` now belongs in this list too
    // (this round gave it a real detector; before, it was unconditionally
    // `:not_implemented` regardless of `checks`) -- even though this exact
    // deck's two text shapes would genuinely trip it when unfiltered
    // (proven by the sibling unfiltered test above), `checks:
    // ["collision"]` must still silence it here. `autofit-mismatch` is
    // deliberately NOT in this list: a later round added it to
    // `UNIMPLEMENTED_CLASSES` alongside `overflow`, and
    // `verify_package_cancellable`'s own `:filtered` loop skips every class
    // `UNIMPLEMENTED_CLASSES` names regardless of `checks` (see that
    // function's own doc comment: "the two are mutually exclusive tags: an
    // unimplemented class asked for via `checks` is `not_implemented`,
    // never also `filtered`") -- it is asserted separately below, with
    // `overflow`, as `:not_implemented` instead.
    for class in [
        "off-slide",
        "contrast",
        "reading-order",
        "broken-reference",
        "font-substitution",
        "unsupported-script",
        "unsupported-feature",
        "invalid-value",
        "placeholder-orphan",
        "duplicate-id",
    ] {
        assert!(
            json.contains(&format!("\"{class}:filtered\"")),
            "{class} must be named filtered in skipped_detectors[]: {json}"
        );
    }
    assert!(
        !json.contains("\"collision:filtered\""),
        "the requested class itself must never be named filtered: {json}"
    );
    assert!(
        !json.contains("\"autofit-mismatch:filtered\""),
        "autofit-mismatch is in UNIMPLEMENTED_CLASSES now, so it must never \
         read `:filtered` even though `checks` also excludes it: {json}"
    );

    // --- the two genuinely-unimplemented classes are still named, same
    //     reason as the unfiltered case, never `:filtered` ---
    assert!(
        json.contains("\"overflow:not_implemented\""),
        "report_json: {json}"
    );
    assert!(
        !json.contains("\"overflow:filtered\""),
        "report_json: {json}"
    );
    assert!(
        json.contains("\"autofit-mismatch:not_implemented\""),
        "report_json: {json}"
    );
    assert!(
        !json.contains("\"font-substitution:not_implemented\""),
        "font-substitution has a real detector now, so under this filter it must read \
         `:filtered`, never `:not_implemented`: {json}"
    );

    // exactly 12 skipped_detectors entries: the 10 filtered classes above
    // (6 original + font-substitution + 3 Appendix E semantic-oracle
    // classes) + the 2 always-unimplemented classes (overflow,
    // autofit-mismatch) -- no per-slide degradation entries, since this
    // deck opens and lifts cleanly.
    let skipped_start = json
        .find("\"skipped_detectors\":[")
        .expect("skipped_detectors field present");
    let skipped_end = json[skipped_start..]
        .find(']')
        .map(|off| skipped_start + off)
        .expect("skipped_detectors array closes");
    let skipped_segment = &json[skipped_start..=skipped_end];
    assert_eq!(
        skipped_segment.matches(',').count() + 1,
        12,
        "skipped_detectors[] must name exactly 12 classes: {skipped_segment}"
    );
}

/// An unrecognized name inside `checks` is a caller mistake -- App L
/// C.6.4's own Errors line, verbatim: "E_INVALID_ARG (unknown check names
/// -- listed)" -- never a silently-empty filter that just happens to run
/// nothing.
#[test]
fn an_unrecognized_check_name_is_e_invalid_arg_not_a_silent_empty_filter() {
    let pptx = build_pptx_with_slide1(SLIDE_COLLIDING_AND_MISORDERED);
    let blobs = [Blob {
        name: "document",
        bytes: &pptx,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open the assembled deck");
    let err = engine
        .verify(r#"{"checks":["not-a-real-class"]}"#)
        .expect_err("an unrecognized checks entry must be rejected");
    assert_eq!(err.name(), "E_INVALID_ARG");
    assert!(
        err.message().contains("not-a-real-class"),
        "the bad name itself must be in the message: {}",
        err.message()
    );
    assert!(
        err.message().contains("collision"),
        "the recognized-class list must be in the message so a caller can \
         self-correct: {}",
        err.message()
    );
}
