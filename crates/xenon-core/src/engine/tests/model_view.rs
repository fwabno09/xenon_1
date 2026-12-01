//! The cancel handle, and `model_view`'s meta, document, slide and
//! diagnostics views.

use super::*;

/// SPEC-07's Rust surface listing: every handle this engine hands out
/// shares one epoch counter (API-REQ-24), so a cancel through any of
/// them is visible to a token taken from any other. The real
/// behavioral consequence — a whole-deck render stopping early — is
/// proven through the real entry point in
/// `crates/xenon-core/tests/cancel_e2e.rs`; this is the narrower unit
/// fact that makes it possible.
#[test]
fn cancel_handle_hands_out_clones_of_one_shared_epoch() {
    let engine = open_real_fixture("three-slides.pptx");
    let first = engine.cancel_handle();
    let second = engine.cancel_handle();
    let token = first.token();
    second.cancel();
    assert!(
        token.is_cancelled(),
        "a cancel through one handle must reach a token from another"
    );
    assert_eq!(first.epoch(), 1);
    assert_eq!(second.epoch(), 1);
}

/// Two engines never share a counter — cancelling one document's work
/// must not stop another's. (A process-global cancel flag would pass
/// the test above and fail this one.)
#[test]
fn two_engines_have_independent_cancel_epochs() {
    let a = open_real_fixture("three-slides.pptx");
    let b = open_real_fixture("one-title.pptx");
    let token_b = b.cancel_handle().token();
    a.cancel_handle().cancel();
    assert_eq!(a.cancel_handle().epoch(), 1);
    assert_eq!(b.cancel_handle().epoch(), 0);
    assert!(
        !token_b.is_cancelled(),
        "cancelling one engine must not cancel another"
    );
}

/// Real end-to-end proof of `model_view`'s `"meta"` query kind
/// (API-REQ-4/5): exact JSON shape/field order/values against a real
/// three-slide `.pptx`, the same fixture whose `p:sldSz` is
/// independently confirmed (this run) to be `cx=12192000,cy=6858000`.
/// An exact string match, not a `.contains` check, so field order is
/// pinned too (this module's own doc comment names the same posture
/// `crate::error`'s `record()` tests already use).
#[test]
fn model_view_meta_reports_exact_json_for_three_slide_fixture() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let json = engine
        .model_view(r#"{"kind":"meta"}"#)
        .expect("meta query must succeed");
    assert_eq!(
        json,
        r#"{"modelview_version":"0.1","kind":"meta","slide_count":3,"slide_size_emu":{"cx":12192000,"cy":6858000}}"#
    );
}

/// Same real-file proof on a second, differently-sized-count fixture
/// (1 slide, not 3) — guards against `slide_count` inside the `"meta"`
/// response being a copy-pasted constant rather than a genuine call
/// through `Engine::slide_count`.
#[test]
fn model_view_meta_reports_exact_json_for_one_slide_fixture() {
    let mut engine = open_real_fixture("one-title.pptx");
    let json = engine
        .model_view(r#"{"kind":"meta"}"#)
        .expect("meta query must succeed");
    assert_eq!(
        json,
        r#"{"modelview_version":"0.1","kind":"meta","slide_count":1,"slide_size_emu":{"cx":12192000,"cy":6858000}}"#
    );
}

/// Forward-compatible envelope: extra caller fields alongside `"kind"`
/// (API-REQ-28's "Unknown JSON option fields are ignored") must not
/// change the `"meta"` response at all.
#[test]
fn model_view_meta_ignores_unrelated_envelope_fields() {
    let mut engine = open_real_fixture("minimal.pptx");
    let json = engine
        .model_view(r#"{"kind":"meta","future_option":{"nested":[1,2,3]}}"#)
        .expect("meta query with extra fields must still succeed");
    assert!(json.starts_with(r#"{"modelview_version":"0.1","kind":"meta""#));
    assert!(json.contains("\"slide_count\":1"));
}

/// Cross-check property (the task's own "the two can't silently
/// disagree" requirement): `"document"`'s `slide_count`/
/// `slide_size_emu` must be exactly what a direct call through
/// `Engine::slide_count`/`Engine::slide_size_emu` reports, checked on
/// `three-slides.pptx` (`slide_count == 3`) so this is not a
/// coincidence of a count that happens to match on a one-slide deck.
#[test]
fn model_view_document_slide_facts_agree_with_engine_accessors() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let slide_count = engine.slide_count();
    let (cx, cy) = engine.slide_size_emu();
    assert_eq!(slide_count, 3, "fixture assumption for this test");
    let json = engine
        .model_view(r#"{"kind":"document"}"#)
        .expect("document query must succeed");
    assert!(
        json.contains(&format!("\"slide_count\":{slide_count}")),
        "document response {json:?} must echo Engine::slide_count()'s real value"
    );
    assert!(
        json.contains(&format!("\"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}}")),
        "document response {json:?} must echo Engine::slide_size_emu()'s real value"
    );
}

/// The part inventory summary's own internal consistency: `part_count`
/// equals the real length of the `parts` array, and `total_part_bytes`
/// equals the real sum of every entry's own `bytes` field — computed
/// here by re-parsing the response with this crate's own JSON scanner
/// (`crate::json::array_elements`/`object_fields`,
/// `crate::model_view::extract_top_level_raw`/`extract_top_level_integer`),
/// not by re-deriving the fixture's byte counts by hand, so this test
/// would catch a real drift between the count/total fields and the
/// array/per-entry values even if both were wrong the same way.
#[test]
fn model_view_document_part_inventory_is_internally_consistent() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let json = engine
        .model_view(r#"{"kind":"document"}"#)
        .expect("document query must succeed");

    let part_count = crate::model_view::extract_top_level_integer(&json, "part_count")
        .expect("part_count must parse")
        .expect("part_count must be present");
    let total_part_bytes = crate::model_view::extract_top_level_integer(&json, "total_part_bytes")
        .expect("total_part_bytes must parse")
        .expect("total_part_bytes must be present");
    let parts_raw = crate::model_view::extract_top_level_raw(&json, "parts")
        .expect("parts must parse")
        .expect("parts must be present");
    let elements = crate::json::array_elements(&parts_raw).expect("parts must be a JSON array");

    assert!(part_count > 0, "a real .pptx always has at least one part");
    assert_eq!(elements.len() as i64, part_count);

    let mut summed_bytes: i64 = 0;
    for element in &elements {
        let fields =
            crate::json::object_fields(element).expect("each part entry must be an object");
        let bytes_raw = fields
            .iter()
            .filter(|(k, _)| k == "bytes")
            .next_back()
            .map(|(_, v)| v.clone())
            .expect("each part entry must carry a \"bytes\" field");
        summed_bytes += bytes_raw
            .parse::<i64>()
            .expect("bytes must be a JSON integer");
    }
    assert_eq!(summed_bytes, total_part_bytes);
}

/// Forward-compatible envelope, mirroring `"meta"`'s own test: extra
/// caller fields alongside `"kind":"document"` must not change the
/// response at all (API-REQ-28).
#[test]
fn model_view_document_ignores_unrelated_envelope_fields() {
    let mut engine = open_real_fixture("minimal.pptx");
    let json = engine
        .model_view(r#"{"kind":"document","future_option":{"nested":[1,2,3]}}"#)
        .expect("document query with extra fields must still succeed");
    assert!(json.starts_with(r#"{"modelview_version":"0.1","kind":"document""#));
    assert!(json.contains("\"slide_count\":1"));
}

/// Real end-to-end proof of `model_view`'s `"document"` query kind
/// (App L C.6.2), against the real 11-member `minimal.pptx` fixture
/// (`corpus/00_smoke/minimal.pptx`). The exact part list, content
/// types, and decompressed sizes below were independently confirmed
/// this run against the real archive (`python -m zipfile`'s member
/// listing for names/sizes, `[Content_Types].xml`'s own Default/
/// Override rows for content types), not derived from this
/// implementation — the point of an exact string match here (not a
/// `.contains` check) is to pin field order *and* every part entry
/// against ground truth, the same posture `model_view_meta_reports_
/// exact_json_for_three_slide_fixture`'s own doc comment states for
/// `"meta"`.
///
/// **Updated deliberately** when `"document"` became a paginated list
/// kind ([`crate::model_view::document_response_json`]'s own doc
/// comment): the response now ends with the shared `total`/`offset`/
/// `limit` pagination envelope. With no `offset`/`limit` in the
/// query, the whole 11-part inventory is one page, so `total` ==
/// `part_count` == 11, `offset` is `0`, and `limit` echoes the page
/// length actually returned (11) — the same no-limit-supplied echo
/// rule `model_view_diagnostics_before_any_verify_call_is_empty_
/// not_an_error` already pins for `"diagnostics"`.
#[test]
fn model_view_document_reports_exact_json_for_minimal_fixture() {
    let mut engine = open_real_fixture("minimal.pptx");
    let json = engine
        .model_view(r#"{"kind":"document"}"#)
        .expect("document query must succeed");
    assert_eq!(
        json,
        r#"{"modelview_version":"0.1","kind":"document","slide_count":1,"part_count":11,"slide_size_emu":{"cx":12192000,"cy":6858000},"total_part_bytes":7724,"parts":[{"name":"/[Content_Types].xml","content_type":"application/xml","bytes":998},{"name":"/_rels/.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":306},{"name":"/ppt/_rels/presentation.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":448},{"name":"/ppt/presentation.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml","bytes":542},{"name":"/ppt/slideLayouts/_rels/slideLayout1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":315},{"name":"/ppt/slideLayouts/slideLayout1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml","bytes":558},{"name":"/ppt/slideMasters/_rels/slideMaster1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":453},{"name":"/ppt/slideMasters/slideMaster1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml","bytes":959},{"name":"/ppt/slides/_rels/slide1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":315},{"name":"/ppt/slides/slide1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slide+xml","bytes":533},{"name":"/ppt/theme/theme1.xml","content_type":"application/vnd.openxmlformats-officedocument.theme+xml","bytes":2297}],"total":11,"offset":0,"limit":11}"#
    );
}

/// The `"document"` kind's `offset`/`limit` pagination, mirroring the
/// `"diagnostics"` kind's own semantics exactly (one shared parser,
/// [`crate::model_view::parse_list_pagination`]; see
/// `model_view_diagnostics_pagination_slices_the_real_result_set` in
/// `tests/model_view_diagnostics_e2e.rs` for the diagnostics twin of
/// this test): pages slice the `parts` array while `part_count`/
/// `total`/`total_part_bytes` keep describing the whole package, and
/// concatenating every page's entries reassembles the exact
/// unpaginated inventory.
#[test]
fn model_view_document_pagination_slices_the_real_part_inventory() {
    let mut engine = open_real_fixture("minimal.pptx");
    let full = engine
        .model_view(r#"{"kind":"document"}"#)
        .expect("unpaginated document query must succeed");
    let page1 = engine
        .model_view(r#"{"kind":"document","offset":0,"limit":8}"#)
        .expect("first page of 8");
    let page2 = engine
        .model_view(r#"{"kind":"document","offset":8,"limit":8}"#)
        .expect("second page of 8");

    // Whole-package facts unchanged by pagination; the envelope
    // echoes the caller's own limit verbatim (8), even on the short
    // final page.
    assert!(page1.contains(r#""part_count":11"#), "{page1}");
    assert!(
        page1.ends_with(r#""total":11,"offset":0,"limit":8}"#),
        "{page1}"
    );
    assert!(page2.contains(r#""part_count":11"#), "{page2}");
    assert!(
        page2.ends_with(r#""total":11,"offset":8,"limit":8}"#),
        "{page2}"
    );
    assert!(page2.contains(r#""total_part_bytes":7724"#), "{page2}");

    // Page sizes: 8 entries then the remaining 3.
    assert_eq!(page1.matches("{\"name\":").count(), 8, "{page1}");
    assert_eq!(page2.matches("{\"name\":").count(), 3, "{page2}");

    // Pagination completeness: the two pages' entries, concatenated,
    // are byte-identical to the unpaginated inventory (extracted via
    // this crate's own raw-field walker, not re-derived by hand).
    let full_parts = crate::model_view::extract_top_level_raw(&full, "parts")
        .expect("parts parses")
        .expect("parts present");
    let p1 = crate::model_view::extract_top_level_raw(&page1, "parts")
        .expect("parts parses")
        .expect("parts present");
    let p2 = crate::model_view::extract_top_level_raw(&page2, "parts")
        .expect("parts parses")
        .expect("parts present");
    let p1_inner = p1.trim_start_matches('[').trim_end_matches(']');
    let p2_inner = p2.trim_start_matches('[').trim_end_matches(']');
    let reassembled = format!("[{p1_inner},{p2_inner}]");
    assert_eq!(reassembled, full_parts);
}

/// Shared clamp semantics on the `"document"` kind: a well-formed
/// `offset` past the end of the inventory is an empty page (offset
/// echoed clamped to `total`), never an error — and `limit:0` is a
/// valid "just tell me the totals" probe, echoed verbatim. Both rules
/// are the `"diagnostics"` kind's own, exercised here on the second
/// list kind so the shared parser/clamp cannot regress for one kind
/// only.
#[test]
fn model_view_document_pagination_clamps_past_the_end_and_honors_limit_zero() {
    let mut engine = open_real_fixture("minimal.pptx");
    let past_end = engine
        .model_view(r#"{"kind":"document","offset":99,"limit":5}"#)
        .expect("an offset past the end is not an error");
    assert!(
        past_end.contains(r#""parts":[],"total":11,"offset":11,"limit":5}"#),
        "{past_end}"
    );

    let probe = engine
        .model_view(r#"{"kind":"document","offset":0,"limit":0}"#)
        .expect("limit 0 is a valid totals probe");
    assert!(
        probe.contains(r#""parts":[],"total":11,"offset":0,"limit":0}"#),
        "{probe}"
    );
    assert!(probe.contains(r#""part_count":11"#), "{probe}");
}

/// A malformed pagination value on the `"document"` kind is the same
/// caller-mistake `E_QUERY` the `"diagnostics"` kind already surfaces
/// for the identical field — not silently ignored (this kind had no
/// pagination at all before this run) and not silently clamped to a
/// nearby valid value.
#[test]
fn model_view_document_negative_offset_is_e_query() {
    let mut engine = open_real_fixture("minimal.pptx");
    let err = engine
        .model_view(r#"{"kind":"document","offset":-1}"#)
        .expect_err("a negative offset is a caller mistake");
    assert_eq!(err.code(), 11, "{err}");
    assert_eq!(err.name(), "E_QUERY", "{err}");
}

/// Real end-to-end proof of `model_view`'s `"slide"` query kind (App L
/// C.6.2), against the real two-slide `corpus/00_smoke/anim-timing.pptx`
/// fixture: slide 1 authors two real shapes (`p:cNvPr id="2"` "Title 1",
/// `id="3"` "Rectangle 2"), slide 2 authors one (`id="2"` "Title 1"
/// again — a *different* shape, since the derivation key includes the
/// owning part name) — read directly out of
/// `tools/fixture-src` is not needed here: the `p:cNvPr` ids/order are
/// quoted from the real archive member bytes above. This is the
/// "cross-check slide count/dimensions against what
/// `Engine::slide_count`/`slide_size_emu` already report" proof: every
/// value asserted below is read from the same `Engine` handle's own
/// accessors, or derived via the identical
/// [`xenon_model::object_id::ObjectId::derive_shape`]/`derive_part`
/// formula every other real-fixture identity test in this file already
/// uses (never a hand-typed hash literal) — an exact string match, the
/// same posture `model_view_document_reports_exact_json_for_minimal_
/// fixture` already established, so field order is pinned too.
///
/// **Real index-0/index-1 order confirmed against the archive, not
/// assumed from file names.** `anim-timing.pptx`'s own
/// `ppt/presentation.xml` authors `p:sldIdLst` as `[r:id="rId3",
/// r:id="rId2"]`, and `ppt/_rels/presentation.xml.rels` resolves
/// `rId3 -> slides/slide2.xml`, `rId2 -> slides/slide1.xml` — so real
/// index 0 is `slide2.xml` (one shape) and real index 1 is `slide1.xml`
/// (two shapes), the *reverse* of filename order. This is exactly the
/// "presentation order, not lexicographic part-name order" case
/// [`Engine::ordered_slide_part_names`]'s own doc comment calls out,
/// and the reason this fixture — not a same-order one — was chosen:
/// a `"slide"` handler that quietly indexed by filename instead of by
/// `Engine::ordered_slide_part_names()` would still pass a same-order
/// fixture and only fail here.
#[test]
fn model_view_slide_matches_real_two_slide_fixture_content_across_indices() {
    let mut engine = open_real_fixture("anim-timing.pptx");
    assert_eq!(engine.slide_count(), 2, "fixture assumption for this test");
    let (cx, cy) = engine.slide_size_emu();

    let slide1_part = "/ppt/slides/slide1.xml";
    let slide2_part = "/ppt/slides/slide2.xml";
    let layout_part = "/ppt/slideLayouts/slideLayout1.xml";
    let slide1_id = ObjectId::derive_part(slide1_part).to_hex();
    let slide2_id = ObjectId::derive_part(slide2_part).to_hex();
    let layout_id = ObjectId::derive_part(layout_part).to_hex();
    let title_on_slide1 = ObjectId::derive_shape(slide1_part, 2).to_hex();
    let rect_on_slide1 = ObjectId::derive_shape(slide1_part, 3).to_hex();
    let title_on_slide2 = ObjectId::derive_shape(slide2_part, 2).to_hex();

    // Real presentation order, index 0: slide2.xml ("No animation
    // here"), one real shape.
    let json0 = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("slide query for a real in-range index must succeed");
    assert_eq!(
        json0,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"slide\",\"index\":0,\
                 \"object_id\":\"{slide2_id}\",\"part_name\":\"{slide2_part}\",\
                 \"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}},\
                 \"name\":null,\"hidden\":false,\"transition\":null,\"notes\":null,\
                 \"background\":{{\"kind\":\"solid\",\"srgb\":\"FFFFFF\"}},\
                 \"layout_ref\":{{\"object_id\":\"{layout_id}\",\"part_name\":\"{layout_part}\"}},\
                 \"shapes\":[{{\"object_id\":\"{title_on_slide2}\",\"node_kind\":\"sp\"}}]}}"
        ),
        "slide 0 is really slide2.xml (presentation order), its own one-shape tree"
    );

    // Real presentation order, index 1: slide1.xml ("Animated title"),
    // two real shapes in document order.
    let json1 = engine
        .model_view(r#"{"kind":"slide","index":1}"#)
        .expect("slide query for the deck's last real index must succeed");
    assert_eq!(
        json1,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"slide\",\"index\":1,\
                 \"object_id\":\"{slide1_id}\",\"part_name\":\"{slide1_part}\",\
                 \"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}},\
                 \"name\":null,\"hidden\":false,\"transition\":null,\"notes\":null,\
                 \"background\":{{\"kind\":\"solid\",\"srgb\":\"FFFFFF\"}},\
                 \"layout_ref\":{{\"object_id\":\"{layout_id}\",\"part_name\":\"{layout_part}\"}},\
                 \"shapes\":[{{\"object_id\":\"{title_on_slide1}\",\"node_kind\":\"sp\"}},\
                 {{\"object_id\":\"{rect_on_slide1}\",\"node_kind\":\"sp\"}}]}}"
        ),
        "slide 1 is really slide1.xml (presentation order), Title 1 then Rectangle 2"
    );

    // The two slides' same-named "Title 1" shapes must derive to
    // *different* ObjectIds (the part name is part of the derivation
    // key) — the real cross-slide-identity proof the fixture exists to
    // exercise, not just two strings that happen to differ.
    assert_ne!(title_on_slide1, title_on_slide2);
}

/// App L C.6.2's `slide{index}` error list is `E_QUERY`,
/// `E_UNKNOWN_OBJECT`, `E_RANGE`. This is the `E_RANGE` case, proved as
/// a real, typed error (not a panic) against a real three-slide
/// fixture, with the boundary exercised on both sides: every real index
/// `0..slide_count` succeeds, and `slide_count` itself — one past the
/// last real slide — is the first index to fail, carrying
/// `details.slide_count` equal to `Engine::slide_count()`'s own real
/// value (the "two surfaces can't silently disagree" cross-check).
#[test]
fn model_view_slide_out_of_range_index_is_a_real_e_range_error_not_a_panic() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let slide_count = engine.slide_count();
    assert_eq!(slide_count, 3, "fixture assumption for this test");

    for index in 0..slide_count {
        engine
            .model_view(&format!(r#"{{"kind":"slide","index":{index}}}"#))
            .unwrap_or_else(|e| panic!("real in-range index {index} must succeed: {e:?}"));
    }

    let err = engine
        .model_view(&format!(r#"{{"kind":"slide","index":{slide_count}}}"#))
        .expect_err("one past the last real slide must be a real error, not a panic");
    assert_eq!(err.code(), 6);
    assert_eq!(err.name(), "E_RANGE");
    assert!(
        err.record()
            .contains(&format!("\"slide_count\":{slide_count}")),
        "E_RANGE details must echo Engine::slide_count()'s real value, not a stale/guessed one: {}",
        err.record()
    );

    // A large, still-in-`u32` out-of-range index must be the identical
    // real error, not a panic from index arithmetic overflowing.
    let err_far = engine
        .model_view(r#"{"kind":"slide","index":4294967295}"#)
        .expect_err("a large out-of-range index must not panic");
    assert_eq!(err_far.code(), 6);
    assert_eq!(err_far.name(), "E_RANGE");
}

/// A missing, non-integer, or negative `"index"` is a malformed-params
/// case (App L C.6.2: `E_QUERY` for "unknown kind/params"), the same
/// catalog code — not `E_RANGE`, since none of these ever named a real
/// number of slides to compare against.
#[test]
fn model_view_slide_rejects_a_missing_non_integer_or_negative_index_as_e_query() {
    let mut engine = open_real_fixture("one-title.pptx");
    for query in [
        r#"{"kind":"slide"}"#,
        r#"{"kind":"slide","index":"0"}"#,
        r#"{"kind":"slide","index":1.5}"#,
        r#"{"kind":"slide","index":-1}"#,
        r#"{"kind":"slide","index":null}"#,
    ] {
        let err = engine
            .model_view(query)
            .expect_err(&format!("{query} must be rejected, not silently accepted"));
        assert_eq!(err.code(), 11, "{query}");
        assert_eq!(err.name(), "E_QUERY", "{query}");
    }
}

/// Forward-compatible envelope (API-REQ-28), mirroring `"document"`'s
/// own test: an extra caller field alongside `"kind":"slide"` and the
/// real `"index"` must not change the response at all.
#[test]
fn model_view_slide_ignores_unrelated_envelope_fields() {
    let mut engine = open_real_fixture("one-title.pptx");
    let json = engine
        .model_view(r#"{"kind":"slide","index":0,"future_option":{"nested":[1,2,3]}}"#)
        .expect("slide query with extra fields must still succeed");
    assert!(json.starts_with(r#"{"modelview_version":"0.1","kind":"slide","index":0,"#));
    assert!(json.contains(r#""node_kind":"sp""#));
}

/// Real end-to-end proof against the real single-shape, single-slide
/// `corpus/00_smoke/one-title.pptx` fixture: exact JSON, field order and
/// every value pinned (not a `.contains` check), the same posture
/// `model_view_document_reports_exact_json_for_minimal_fixture` already
/// established for `"document"`.
#[test]
fn model_view_slide_reports_exact_json_for_one_title_fixture() {
    let mut engine = open_real_fixture("one-title.pptx");
    let json = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("slide query must succeed");
    let slide_id = ObjectId::derive_part("/ppt/slides/slide1.xml").to_hex();
    let layout_id = ObjectId::derive_part("/ppt/slideLayouts/slideLayout1.xml").to_hex();
    let title_id = ObjectId::derive_shape("/ppt/slides/slide1.xml", 2).to_hex();
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"slide\",\"index\":0,\
                 \"object_id\":\"{slide_id}\",\"part_name\":\"/ppt/slides/slide1.xml\",\
                 \"slide_size_emu\":{{\"cx\":12192000,\"cy\":6858000}},\
                 \"name\":null,\"hidden\":false,\"transition\":null,\"notes\":null,\
                 \"background\":{{\"kind\":\"solid\",\"srgb\":\"FFFFFF\"}},\
                 \"layout_ref\":{{\"object_id\":\"{layout_id}\",\
                 \"part_name\":\"/ppt/slideLayouts/slideLayout1.xml\"}},\
                 \"shapes\":[{{\"object_id\":\"{title_id}\",\"node_kind\":\"sp\"}}]}}"
        )
    );
}

/// A slide with a real, structurally-empty `p:spTree` (`three-
/// slides.pptx`'s own slides, an authored zero-shape spine, not a
/// missing/broken part) must answer a real, empty `"shapes":[]`, not an
/// error — App L C.6.2's `model_view` error list has no
/// `E_MALFORMED_REQUIRED` column, and an empty shape tree is not itself
/// an anomaly.
#[test]
fn model_view_slide_with_no_shapes_reports_an_empty_shapes_array() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let json = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("slide query on a real, shape-empty slide must still succeed");
    assert!(json.contains(r#""shapes":[]}"#), "{json}");
    // Still a real, resolved layout reference — an empty shape tree is
    // not the same fact as a missing layout.
    assert!(json.contains(r#""layout_ref":{"object_id":""#), "{json}");
}

/// `min_severity` is an inclusive floor: `diagnostic.severity <=
/// min_severity` on [`xenon_verify::diagnostic::Severity`]'s own
/// `Error < Warning < Info` scale (documented on
/// [`crate::model_view::DiagnosticsFilter::min_severity`]). Each floor
/// below is asserted against the exact expected surviving count so a
/// reversed comparison (`>=` instead of `<=`) or an off-by-one variant
/// boundary would be caught, not just "some" narrowing.
#[test]
fn model_view_diagnostics_min_severity_narrows_by_severity_floor_on_synthetic_data() {
    let mut engine = engine_with_synthetic_diagnostics_of_every_severity();

    let error_floor = engine
        .model_view(r#"{"kind":"diagnostics","min_severity":"error"}"#)
        .expect("min_severity=error must be accepted");
    assert!(
        error_floor.contains(r#""total":1,"offset":0,"limit":1}"#),
        "only the Error record is at least as severe as the error floor: {error_floor}"
    );
    assert!(
        error_floor.contains(r#""severity":"error""#),
        "{error_floor}"
    );

    let warning_floor = engine
        .model_view(r#"{"kind":"diagnostics","min_severity":"warning"}"#)
        .expect("min_severity=warning must be accepted");
    assert!(
        warning_floor.contains(r#""total":2,"offset":0,"limit":2}"#),
        "Error and Warning both qualify at the warning floor, Info does not: {warning_floor}"
    );
    assert!(
        !warning_floor.contains(r#""severity":"info""#),
        "{warning_floor}"
    );

    let info_floor = engine
        .model_view(r#"{"kind":"diagnostics","min_severity":"info"}"#)
        .expect("min_severity=info must be accepted");
    assert!(
        info_floor.contains(r#""total":3,"offset":0,"limit":3}"#),
        "every severity qualifies at the least restrictive floor: {info_floor}"
    );
}

/// `slide` filtering, including the `0` = document-level convention
/// [`xenon_verify::diagnostic::Diagnostic::slide`] itself uses (real
/// off-slide/attribution data never carries `slide:0` today, so this
/// case is only reachable via the synthetic fixture, not the real-deck
/// e2e suite).
#[test]
fn model_view_diagnostics_slide_filter_finds_the_document_level_record() {
    let mut engine = engine_with_synthetic_diagnostics_of_every_severity();
    let response = engine
        .model_view(r#"{"kind":"diagnostics","slide":0}"#)
        .expect("slide:0 must be accepted");
    assert!(
        response.contains(r#""total":1,"offset":0,"limit":1}"#),
        "{response}"
    );
    assert!(
        response.contains(r#""class":"font-substitution""#),
        "{response}"
    );
    assert!(response.contains(r#""slide":0,"#), "{response}");
}

/// Two filters together must both apply (a logical AND, not either one
/// alone deciding the result) — the class matches two records here, but
/// only one of those two also clears the severity floor.
#[test]
fn model_view_diagnostics_combines_class_and_severity_filters() {
    let mut engine = engine_with_synthetic_diagnostics_of_every_severity();
    let response = engine
        .model_view(r#"{"kind":"diagnostics","class":"overflow","min_severity":"error"}"#)
        .expect("combined filters must be accepted");
    // "overflow" matches only the Warning record; "min_severity:error"
    // (the strictest floor) then excludes it too, so the intersection
    // is empty even though each filter alone would have matched
    // something in this fixture.
    assert_eq!(
        response,
        r#"{"modelview_version":"0.1","kind":"diagnostics","items":[],"total":0,"offset":0,"limit":0}"#
    );

    let response = engine
        .model_view(r#"{"kind":"diagnostics","class":"overflow","min_severity":"warning"}"#)
        .expect("combined filters must be accepted");
    assert!(
        response.contains(r#""total":1,"offset":0,"limit":1}"#),
        "{response}"
    );
    assert!(response.contains(r#""class":"overflow""#), "{response}");
}

/// A kind string outside API-REQ-4/5's six-kind grammar entirely is
/// `E_QUERY` with the supported list named in the detail.
#[test]
fn model_view_rejects_an_unknown_kind() {
    let mut engine = open_real_fixture("minimal.pptx");
    let err = engine
        .model_view(r#"{"kind":"bogus"}"#)
        .expect_err("an unrecognized kind must be rejected");
    assert_eq!(err.code(), 11);
    assert_eq!(err.name(), "E_QUERY");
    assert!(err.record().contains("\"supported\":[\"document\""));
}

/// A kind string that *is* one of the six named in the spec, but that
/// this Engine slice does not yet answer, is still `E_QUERY` (the
/// catalog has no separate "not implemented" code) but with a message
/// distinguishable from the truly-unknown case. Probes `"fonts"` — not
/// `"slide"`, now implemented this run (see `model_view_slide_*`
/// below for its own real coverage) — for a kind this `Engine` slice
/// still genuinely does not answer.
#[test]
fn model_view_reports_a_recognized_but_unimplemented_kind_distinctly() {
    let mut engine = open_real_fixture("minimal.pptx");
    let err = engine
        .model_view(r#"{"kind":"fonts"}"#)
        .expect_err("an unimplemented kind must still fail, honestly");
    assert_eq!(err.code(), 11);
    assert_eq!(err.name(), "E_QUERY");
    assert!(err.message().contains("not yet implemented"));
}

/// Malformed `query_json` (not valid JSON at all) must not panic —
/// real call through `Engine::model_view`, not just the parser's own
/// unit tests in `crate::model_view`.
#[test]
fn model_view_rejects_malformed_query_json_without_panicking() {
    let mut engine = open_real_fixture("minimal.pptx");
    let err = engine
        .model_view("not json at all")
        .expect_err("malformed query_json must be rejected");
    assert_eq!(err.code(), 11);
    assert_eq!(err.name(), "E_QUERY");
}

/// Missing `"kind"` field entirely.
#[test]
fn model_view_rejects_a_query_object_with_no_kind_field() {
    let mut engine = open_real_fixture("minimal.pptx");
    let err = engine
        .model_view(r#"{"index":0}"#)
        .expect_err("a query with no kind field must be rejected");
    assert_eq!(err.code(), 11);
    assert_eq!(err.name(), "E_QUERY");
}
