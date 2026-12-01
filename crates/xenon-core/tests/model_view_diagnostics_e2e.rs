//! Real end-to-end proof for [`xenon_core::engine::Engine::model_view`]'s
//! `"diagnostics"` query kind (App L C.6.2:
//! `diagnostics{slide?, class?, min_severity?}`, filtering "last verify's
//! list").
//!
//! **What this file is actually for.** `engine_verify_e2e.rs` already
//! proves a real off-slide defect in a real deck reaches
//! `Engine::verify`'s own report JSON, attributed to the right slide. This
//! file proves the next hop: that the *same* real diagnostics, produced by
//! the *same* real `verify()` call, are also reachable through
//! `Engine::model_view`'s `"diagnostics"` kind -- filtered by `slide`/
//! `class`/`min_severity` and paginated by `offset`/`limit` -- and that the
//! items it returns are byte-identical to what the report JSON itself
//! already says. `model_view` never runs its own verification (App L
//! C.6.2's own "Responses are assembled from the model + sidecars only");
//! this file is the proof that the wiring from `verify`'s retained report
//! to `model_view`'s response actually holds together on a real deck.
//!
//! Real corpus fixture (`three-slides.pptx`) perturbed the same way
//! `engine_verify_e2e.rs` perturbs it, for the same governed-corpus reason
//! given there: two real off-slide shapes are injected, on two *different*
//! slides, so the slide/class/min_severity filters each have a genuine
//! two-vs-one (or two-vs-zero) case to narrow, not just a single-item set
//! a filter could pass through by accident.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_opc::container::{read_inventory, read_member_bytes, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};

fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(corpus_path(name)).unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

fn open_engine(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("open a real, valid deck through the Engine facade")
}

/// Real container round-trip, identical to `engine_verify_e2e.rs`'s own
/// helper of the same name -- duplicated rather than shared for the same
/// reason stated there: Rust integration tests are separate crates and
/// this workspace has no test-support crate.
fn with_replaced_member(original: &[u8], target_name: &str, new_bytes: Vec<u8>) -> Vec<u8> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(original, &limits).expect("read a real fixture's inventory");
    let mut members = Vec::with_capacity(inventory.members.len());
    let mut replaced = false;
    for entry in &inventory.members {
        if entry.name_raw == target_name.as_bytes() {
            replaced = true;
            members.push(compress_member(entry.name_raw.clone(), &new_bytes));
        } else {
            let raw = read_member_raw_bytes(original, entry, &limits)
                .unwrap_or_else(|e| panic!("raw-copy member {:?}: {e}", entry.name_raw));
            members.push(RawMember {
                name: entry.name_raw.clone(),
                method: entry.method,
                crc32: entry.crc32,
                compressed: raw.bytes,
                uncompressed_size: entry.uncompressed_size,
            });
        }
    }
    assert!(
        replaced,
        "target member {target_name:?} was not found in the real archive's own inventory"
    );
    write_zip(&members).expect("reassemble a real, structurally valid ZIP/OPC container")
}

/// Same off-slide shape `engine_verify_e2e.rs` injects.
const OFF_SLIDE_SHAPE_XML: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="TextBox 1"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="-2000000" y="914400"/><a:ext cx="6096000" cy="1143000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>pushed off slide</a:t></a:r></a:p></p:txBody></p:sp>"#;

fn inject_off_slide_shape(slide_xml: &str) -> String {
    let marker = "<p:grpSpPr/>";
    assert_eq!(
        slide_xml.matches(marker).count(),
        1,
        "expected exactly one empty <p:grpSpPr/> to anchor the injected shape after: {slide_xml}"
    );
    slide_xml.replacen(marker, &format!("{marker}{OFF_SLIDE_SHAPE_XML}"), 1)
}

/// A three-slide deck with one real off-slide shape on **both** slide 1
/// and slide 2, slide 3 left untouched -- two real diagnostics, on two
/// different slides, both of the one class this workspace's detector set
/// implements (`off-slide`), both `severity:"error"` (the only severity
/// `detect_off_slide` ever emits).
fn three_slide_deck_with_off_slide_shapes_on_slides_one_and_two() -> Vec<u8> {
    let original = corpus_pptx("three-slides.pptx");
    let limits = OpcLimits::default();

    let mut derived = original;
    for slide_part in ["ppt/slides/slide1.xml", "ppt/slides/slide2.xml"] {
        // Re-read the inventory from `derived` on *every* iteration, not
        // once up front from `original` -- `write_zip` (inside
        // `with_replaced_member`) is free to relocate every member's
        // offset when it reassembles the archive, so an `entry` located
        // against the pre-mutation container would describe the wrong
        // byte range once `derived` has already been rewritten once. This
        // is exactly the "stale offset after a prior mutation" trap real
        // multi-step container editing has to avoid, caught here by
        // sabotaging this loop to reuse a single up-front `inventory` and
        // watching `slide2`'s real off-slide diagnostic go missing.
        let inventory = read_inventory(&derived, &limits).expect("read the current inventory");
        let entry = inventory
            .members
            .iter()
            .find(|m| m.name_raw == slide_part.as_bytes())
            .unwrap_or_else(|| panic!("three-slides.pptx has a {slide_part} member"));
        let xml_bytes = read_member_bytes(&derived, entry, &limits)
            .unwrap_or_else(|e| panic!("decode the real {slide_part}: {e}"))
            .bytes;
        let xml =
            String::from_utf8(xml_bytes).unwrap_or_else(|e| panic!("{slide_part} is UTF-8: {e}"));
        let mutated = inject_off_slide_shape(&xml);
        assert_ne!(mutated, xml, "the injection must actually change the bytes");
        derived = with_replaced_member(&derived, slide_part, mutated.into_bytes());
    }
    derived
}

/// The core proof: `model_view`'s `"diagnostics"` kind, with no filters,
/// returns exactly the two real off-slide diagnostics `verify()` found --
/// same count, same slides, same class/severity -- and each returned item
/// is byte-identical to that diagnostic's own JSON inside the report
/// `verify()` returned (proving `model_view` is reading the *same* data,
/// not a second, possibly-diverging computation).
#[test]
fn model_view_diagnostics_with_no_filter_matches_the_real_verify_report_exactly() {
    let derived = three_slide_deck_with_off_slide_shapes_on_slides_one_and_two();
    let mut engine = open_engine(&derived);
    assert_eq!(engine.slide_count(), 3);

    let report = engine
        .verify("{}")
        .expect("verify a derived-but-valid deck through the Engine");
    assert_eq!(
        report.matches(r#""class":"off-slide""#).count(),
        2,
        "two off-slide shapes were injected, on two different slides: {report}"
    );
    // Both injected shapes' own runs also author no direct `a:latin`, so
    // both also inherit this fixture's own real theme minor-latin slot
    // (`Calibri`) and genuinely substitute to Carlito -- two more real,
    // separate findings alongside the two off-slide ones.
    assert_eq!(
        report.matches(r#""class":"font-substitution""#).count(),
        2,
        "{report}"
    );

    let response = engine
        .model_view(r#"{"kind":"diagnostics"}"#)
        .expect("query the diagnostics kind after a real verify()");
    assert!(
        response.starts_with(r#"{"modelview_version":"0.1","kind":"diagnostics","items":["#),
        "{response}"
    );
    assert!(
        response.ends_with(r#""total":4,"offset":0,"limit":4}"#),
        "no filter/limit was given, so total == returned count == 4 (2 off-slide + 2 \
         font-substitution): {response}"
    );
    assert_eq!(
        response.matches(r#""class":"off-slide""#).count(),
        2,
        "{response}"
    );
    assert_eq!(
        response.matches(r#""class":"font-substitution""#).count(),
        2,
        "{response}"
    );
    assert_eq!(
        response.matches(r#""severity":"error""#).count(),
        2,
        "{response}"
    );
    assert_eq!(
        response.matches(r#""severity":"info""#).count(),
        2,
        "{response}"
    );
    assert!(response.contains(r#""slide":1,"#), "{response}");
    assert!(response.contains(r#""slide":2,"#), "{response}");
    assert!(
        response.contains(r#""action":"move_shape""#),
        "the hint DX-REQ-18 attaches to an off-slide diagnostic must survive \
         into the model_view item, not just the report: {response}"
    );

    // Extract each item's own JSON object out of `response` and confirm it
    // is a verbatim substring of the report -- proving `model_view` is not
    // re-deriving or re-formatting the diagnostic, just filtering the same
    // records `Report::to_json` already serialized.
    let items_start = response.find("\"items\":[").expect("items array") + "\"items\":[".len();
    let items_end = response.rfind("],\"total\"").expect("items array close");
    let items_json = &response[items_start..items_end];
    for item in split_top_level_json_objects(items_json) {
        assert!(
            report.contains(&item),
            "model_view item not found verbatim in the real verify() report:\n\
             item: {item}\nreport: {report}"
        );
    }
}

/// Splits a comma-joined sequence of top-level `{...}` JSON objects (no
/// nested braces inside strings in these particular payloads) back into
/// its individual object strings, for the byte-identity check above.
fn split_top_level_json_objects(items_json: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    for c in items_json.chars() {
        match c {
            '{' => {
                depth += 1;
                current.push(c);
            }
            '}' => {
                depth -= 1;
                current.push(c);
                if depth == 0 {
                    out.push(std::mem::take(&mut current));
                }
            }
            ',' if depth == 0 => {}
            _ => {
                if depth > 0 {
                    current.push(c);
                }
            }
        }
    }
    out
}

/// The `slide` filter must narrow to exactly the diagnostic on that real
/// slide, not the other one -- the same ORDER bug class
/// `engine_verify_e2e.rs` guards against for `verify` itself, now for the
/// filter that reads its output.
#[test]
fn model_view_diagnostics_slide_filter_narrows_to_the_matching_slide_only() {
    let derived = three_slide_deck_with_off_slide_shapes_on_slides_one_and_two();
    let mut engine = open_engine(&derived);
    engine.verify("{}").expect("verify the derived deck");

    let slide1 = engine
        .model_view(r#"{"kind":"diagnostics","slide":1}"#)
        .expect("query diagnostics filtered to slide 1");
    // 2, not 1: the injected shape's own inherited-Calibri substitution
    // (same object_id, same slide) is a second real diagnostic alongside
    // off-slide -- see `model_view_diagnostics_with_no_filter_matches_the_
    // real_verify_report_exactly`'s own comment for the full account.
    assert!(
        slide1.contains(r#""total":2,"offset":0,"limit":2}"#),
        "{slide1}"
    );
    assert!(slide1.contains(r#""slide":1,"#), "{slide1}");
    assert!(!slide1.contains(r#""slide":2,"#), "{slide1}");

    let slide2 = engine
        .model_view(r#"{"kind":"diagnostics","slide":2}"#)
        .expect("query diagnostics filtered to slide 2");
    assert!(
        slide2.contains(r#""total":2,"offset":0,"limit":2}"#),
        "{slide2}"
    );
    assert!(slide2.contains(r#""slide":2,"#), "{slide2}");
    assert!(!slide2.contains(r#""slide":1,"#), "{slide2}");

    // A slide with no real diagnostic must narrow to an empty, still
    // well-shaped page, not an error.
    let slide3 = engine
        .model_view(r#"{"kind":"diagnostics","slide":3}"#)
        .expect("query diagnostics filtered to a clean slide");
    assert_eq!(
        slide3,
        r#"{"modelview_version":"0.1","kind":"diagnostics","items":[],"total":0,"offset":0,"limit":0}"#
    );
}

/// The `class` filter, against real detector output: the one class this
/// workspace's detector set actually produces (`"off-slide"`) must pass
/// both real diagnostics through unfiltered, while a different, equally
/// real SPEC-06 class name (`"overflow"`, a registered class this slice's
/// detector set does not implement) must narrow the result to nothing --
/// proving the filter is a real per-record class comparison, not a no-op
/// that would let anything through.
#[test]
fn model_view_diagnostics_class_filter_narrows_by_real_class_name() {
    let derived = three_slide_deck_with_off_slide_shapes_on_slides_one_and_two();
    let mut engine = open_engine(&derived);
    engine.verify("{}").expect("verify the derived deck");

    let matching = engine
        .model_view(r#"{"kind":"diagnostics","class":"off-slide"}"#)
        .expect("filter by the class every real diagnostic here actually has");
    assert!(
        matching.contains(r#""total":2,"offset":0,"limit":2}"#),
        "{matching}"
    );

    let non_matching = engine
        .model_view(r#"{"kind":"diagnostics","class":"overflow"}"#)
        .expect("filter by a real but absent class");
    assert_eq!(
        non_matching,
        r#"{"modelview_version":"0.1","kind":"diagnostics","items":[],"total":0,"offset":0,"limit":0}"#
    );
}

/// `min_severity` against real detector output: `detect_off_slide` only
/// ever emits `Severity::Error`, the most severe level on DX-REQ-8's
/// scale, so every `min_severity` floor (`"error"`, `"warning"`, `"info"`)
/// must let a real off-slide diagnostic through -- confirming the plumbing
/// does not accidentally *drop* real error diagnostics at any floor;
/// `engine::tests` in `engine.rs` covers the narrowing case with
/// hand-built `Diagnostic` records of every severity, against the same
/// real filtering code this test calls.
///
/// **Updated this round**: this deck's two injected shapes also each
/// genuinely substitute their own inherited Calibri to Carlito
/// (`detect_font_substitution`, `Severity::Info`) -- this workspace's
/// detector set is no longer error-only, so this test now *does* have a
/// real narrowing case of its own: `min_severity="error"`/`"warning"`
/// must exclude the two info-severity font-substitution findings (leaving
/// just the two off-slide errors), while `"info"` -- the least
/// restrictive floor -- must admit all four.
#[test]
fn model_view_diagnostics_min_severity_passes_real_error_diagnostics_at_every_floor() {
    let derived = three_slide_deck_with_off_slide_shapes_on_slides_one_and_two();
    let mut engine = open_engine(&derived);
    engine.verify("{}").expect("verify the derived deck");

    for floor in ["error", "warning"] {
        let response = engine
            .model_view(&format!(
                r#"{{"kind":"diagnostics","min_severity":"{floor}"}}"#
            ))
            .unwrap_or_else(|e| panic!("min_severity={floor:?} must be accepted: {e:?}"));
        assert!(
            response.contains(r#""total":2,"offset":0,"limit":2}"#),
            "min_severity={floor:?} must not drop a real error diagnostic, and must still \
             exclude the two info-severity font-substitution findings: {response}"
        );
        assert!(
            !response.contains(r#""severity":"info""#),
            "min_severity={floor:?} is stricter than info: {response}"
        );
    }

    let info_floor = engine
        .model_view(r#"{"kind":"diagnostics","min_severity":"info"}"#)
        .expect("min_severity=\"info\" must be accepted");
    assert!(
        info_floor.contains(r#""total":4,"offset":0,"limit":4}"#),
        "the least restrictive floor must admit all four real diagnostics: {info_floor}"
    );
}

/// Pagination against a real four-item result set: `offset`/`limit` slice
/// the page while `total` keeps reporting the full filtered count.
///
/// **Updated this round**: `total` is 4, not 2 (each injected shape's own
/// inherited-Calibri substitution is a second real diagnostic alongside
/// its off-slide finding -- see the sibling tests' own comments for the
/// full account). Report assembly order is (slide, class, object_id);
/// `FontSubstitution` sorts after `OffSlide` in the registry table's own
/// class order, so the real four-item sequence is [slide1 off-slide,
/// slide1 font-substitution, slide2 off-slide, slide2 font-substitution]
/// -- page 2 (offset 1) is therefore the *first* shape's own
/// font-substitution finding, not a second off-slide one.
#[test]
fn model_view_diagnostics_pagination_slices_the_real_result_set() {
    let derived = three_slide_deck_with_off_slide_shapes_on_slides_one_and_two();
    let mut engine = open_engine(&derived);
    engine.verify("{}").expect("verify the derived deck");

    let page1 = engine
        .model_view(r#"{"kind":"diagnostics","offset":0,"limit":1}"#)
        .expect("first page of 1");
    assert!(
        page1.contains(r#""total":4,"offset":0,"limit":1}"#),
        "{page1}"
    );
    assert_eq!(
        page1.matches(r#""class":"off-slide""#).count(),
        1,
        "{page1}"
    );
    assert!(page1.contains(r#""slide":1,"#), "{page1}");

    let page2 = engine
        .model_view(r#"{"kind":"diagnostics","offset":1,"limit":1}"#)
        .expect("second page of 1");
    assert!(
        page2.contains(r#""total":4,"offset":1,"limit":1}"#),
        "{page2}"
    );
    assert_eq!(
        page2.matches(r#""class":"font-substitution""#).count(),
        1,
        "{page2}"
    );
    assert!(page2.contains(r#""slide":1,"#), "{page2}");

    // The two pages together must cover two different real diagnostics
    // (pagination completeness, App L C.6.2's own test note) -- not
    // necessarily two different slides any more, since this slide's own
    // pair now sorts adjacently.
    assert_ne!(
        page1, page2,
        "adjacent pages must yield two different records"
    );

    // Past the real end: an empty, still well-shaped page, `total`
    // unchanged, `offset` clamped to `total`, and `limit` still echoed
    // verbatim (the caller asked for 1, and gets told 1 was the cap even
    // though zero were actually available past the clamp).
    let past_end = engine
        .model_view(r#"{"kind":"diagnostics","offset":5,"limit":1}"#)
        .expect("an offset past the end is not an error");
    assert_eq!(
        past_end,
        r#"{"modelview_version":"0.1","kind":"diagnostics","items":[],"total":4,"offset":4,"limit":1}"#
    );
}

/// Documented default behavior (no separate `E_*` catalog code exists for
/// "you haven't called a different method yet"): a fresh handle that never
/// called `verify` reports an empty diagnostics list, not an error and not
/// a fabricated "clean document" claim.
#[test]
fn model_view_diagnostics_before_any_verify_call_is_empty_not_an_error() {
    let mut engine = open_engine(&corpus_pptx("three-slides.pptx"));
    let response = engine
        .model_view(r#"{"kind":"diagnostics"}"#)
        .expect("diagnostics kind must succeed even with no prior verify() call");
    assert_eq!(
        response,
        r#"{"modelview_version":"0.1","kind":"diagnostics","items":[],"total":0,"offset":0,"limit":0}"#
    );
}

/// An unrecognized `class`/`min_severity` value is a caller mistake
/// (App L C.6.2: `E_QUERY` for "unknown kind/params"), not a filter that
/// silently matches nothing.
#[test]
fn model_view_diagnostics_rejects_an_unrecognized_class_or_severity() {
    let derived = three_slide_deck_with_off_slide_shapes_on_slides_one_and_two();
    let mut engine = open_engine(&derived);
    engine.verify("{}").expect("verify the derived deck");

    let err = engine
        .model_view(r#"{"kind":"diagnostics","class":"not-a-real-class"}"#)
        .expect_err("an unrecognized class must be rejected");
    assert_eq!(err.code(), 11);
    assert_eq!(err.name(), "E_QUERY");

    let err = engine
        .model_view(r#"{"kind":"diagnostics","min_severity":"catastrophic"}"#)
        .expect_err("an unrecognized severity must be rejected");
    assert_eq!(err.code(), 11);
    assert_eq!(err.name(), "E_QUERY");
}
