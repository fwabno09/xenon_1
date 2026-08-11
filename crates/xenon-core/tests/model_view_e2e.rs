//! SPEC-07 API-REQ-4/5 (`model_view`): real end-to-end proof for the four
//! query kinds this round added -- `document`, `slide` {index}, `shape`
//! {object_id}, `text` {object_id} -- driven exclusively through the real
//! public entry point [`xenon_core::engine::Engine::model_view`] on real
//! `.pptx` bytes. No internal helper is called directly anywhere in this
//! file: every assertion below is a statement about what an integrator
//! calling `open` + `model_view` actually receives.
//!
//! **Every expected value here was derived from the raw XML and from
//! SPEC-01 §5.1's own `ObjectId` formula by hand, before the code was
//! run** -- not copied out of an implementation's output, and not taken on
//! trust from any pre-existing test's constants:
//!
//! * Geometry/names/ids come from unzipping the corpus `.pptx` and reading
//!   `ppt/slides/slideN.xml` (e.g. `corpus/00_smoke/ascii-text.pptx`'s own
//!   single `p:sp` is `<p:cNvPr id="2" name="TextBox 1"/>` with
//!   `<a:off x="914400" y="914400"/><a:ext cx="6096000" cy="1143000"/>`),
//!   and layout part names from that slide's own `.rels`
//!   (`Target="../slideLayouts/slideLayout1.xml"`, which resolves against
//!   `/ppt/slides/` to `/ppt/slideLayouts/slideLayout1.xml`).
//! * Every 32-hex `object_id` was computed independently with `sha256sum`
//!   over SPEC-01 §5.1's key strings -- shapes
//!   `sha256("/ppt/slides/slide1.xml#cNvPr:2")[0..16]`, parts
//!   `sha256("/ppt/slides/slide1.xml#part")[0..16]`
//!   ([`xenon_model::object_id::ObjectId::derive_part`]'s own documented
//!   key-namespace extension), paragraphs/runs
//!   `sha256("<parent-hex>:p0:r0")[0..16]`.
//!
//! Assertions are **exact whole-response string equality** wherever the
//! response is small enough to write out, so JSON field *order* is pinned
//! too, not just field presence -- the same posture
//! `xenon_core::error::XnError::record`'s own tests and the pre-existing
//! `"meta"` test already established, and the reason no JSON library is
//! needed to make the contract testable.
//!
//! **The multi-shape fixture is assembled here, not checked in**: every
//! `00_smoke` corpus deck has at most one shape per slide, which cannot
//! distinguish document z-order from any other order, cannot exercise
//! pagination, and cannot show a shape *without* an authored `a:xfrm`
//! sitting beside shapes that have one. [`three_shape_deck`] therefore
//! builds a real container through `xenon_opc::writer`'s real ZIP/OPC
//! assembly from `tools/fixture-src/00_smoke/minimal`'s own checked-in
//! part sources, byte for byte, substituting only `ppt/slides/slide1.xml`
//! -- the identical technique `tests/pixel_cap_e2e.rs` already uses, so a
//! failure here can only be about `model_view`, never about container
//! plumbing. Its three shapes carry `cNvPr@id` 7, 3, 5 in that document
//! order, deliberately matching neither id order nor name order
//! ("Gamma", "Beta", "Alpha"), so an implementation that sorted by
//! anything other than document order would be caught.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_opc::writer::{compress_member, write_zip};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_pptx(name: &str) -> Vec<u8> {
    let path = repo_root().join("corpus").join("00_smoke").join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn query(bytes: &[u8], query_json: &str) -> String {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open real fixture");
    engine
        .model_view(query_json)
        .unwrap_or_else(|e| panic!("model_view({query_json}) failed: {}", e.record()))
}

fn query_err(bytes: &[u8], query_json: &str) -> xenon_core::error::XnError {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open real fixture");
    engine
        .model_view(query_json)
        .expect_err("this query must fail")
}

// ---------------------------------------------------------------------
// The synthetic three-shape deck (see this file's own module doc comment)
// ---------------------------------------------------------------------

/// Every part `tools/fixture-src/00_smoke/minimal` provides, verified
/// against that directory's own listing before writing this test, except
/// `ppt/slides/slide1.xml` (the one part substituted below).
const MINIMAL_OTHER_MEMBERS: &[&str] = &[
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

/// Three top-level shapes in one `p:spTree`, in this document order:
///
/// | z | `cNvPr@id` | name    | `a:xfrm`                              | `p:txBody`          |
/// |---|-----------|---------|---------------------------------------|---------------------|
/// | 0 | 7         | "Gamma" | off(100000,200000) ext(300000,400000) | absent              |
/// | 1 | 3         | "Beta"  | off(500000,600000) ext(700000,800000) | 2 paras, 2+1 runs   |
/// | 2 | 5         | "Alpha" | **absent** (`<p:spPr/>`)              | 1 para, 1 run       |
///
/// Chosen so that document order, `cNvPr@id` order, and name order are
/// three *different* orders; so that a shape with no authored geometry
/// sits between/after shapes that have some; and so one shape has more
/// than one paragraph and one paragraph has more than one run (a `text`
/// response that flattened either level would be caught).
const THREE_SHAPE_SLIDE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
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
          <p:cNvPr id="7" name="Gamma"/>
          <p:cNvSpPr/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="100000" y="200000"/>
            <a:ext cx="300000" cy="400000"/>
          </a:xfrm>
        </p:spPr>
      </p:sp>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="3" name="Beta"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="500000" y="600000"/>
            <a:ext cx="700000" cy="800000"/>
          </a:xfrm>
        </p:spPr>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle/>
          <a:p>
            <a:r>
              <a:rPr lang="en-US"/>
              <a:t>Hello </a:t>
            </a:r>
            <a:r>
              <a:rPr lang="en-US" b="1"/>
              <a:t>world</a:t>
            </a:r>
          </a:p>
          <a:p>
            <a:r>
              <a:rPr lang="en-US"/>
              <a:t>Second</a:t>
            </a:r>
          </a:p>
        </p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="5" name="Alpha"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr/>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle/>
          <a:p>
            <a:r>
              <a:rPr lang="en-US"/>
              <a:t>No geometry</a:t>
            </a:r>
          </a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sld>
"#;

fn three_shape_deck() -> Vec<u8> {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("minimal");
    let mut members = Vec::new();
    for rel in MINIMAL_OTHER_MEMBERS {
        let path = src.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        members.push(compress_member(rel.as_bytes().to_vec(), &bytes));
    }
    members.push(compress_member(
        b"ppt/slides/slide1.xml".to_vec(),
        THREE_SHAPE_SLIDE_XML.as_bytes(),
    ));
    write_zip(&members).expect("assemble the three-shape .pptx")
}

// Hand-computed SPEC-01 §5.1 identities (see this file's module doc
// comment for the exact key strings and the tool used).
const SLIDE1_PART_ID: &str = "c95465136006e7aecbc3ac1081ded0bd";
const SLIDE2_PART_ID: &str = "ed46e68458c3694013da3b7769374da7";
const SLIDE3_PART_ID: &str = "1b717a9fe24ce4b28ece58a4f4f6a81e";
const SHAPE_CNVPR2_ID: &str = "5329802510274a490de252469825e827";
const GAMMA_ID: &str = "740aae14f70f4e1b00c60ea53f15cf02";
const BETA_ID: &str = "d76fd4bea74786d36916e50d876cfaf3";
const ALPHA_ID: &str = "4862f94a3f7efb60b9dc0fe86ecc6388";

// ---------------------------------------------------------------------
// kind: "document"
// ---------------------------------------------------------------------

/// Exact whole-response equality on a real three-slide deck: presentation
/// order, the part-derived id of each slide, each slide's own resolved
/// layout part name, and the `{offset, limit, total}` pagination envelope
/// API-REQ-4/5 puts on list-shaped responses.
#[test]
fn document_lists_every_slide_in_presentation_order_with_exact_json() {
    let json = query(&corpus_pptx("three-slides.pptx"), r#"{"kind":"document"}"#);
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"document\",\"offset\":0,\"limit\":null,\"total\":3,\"items\":[\
             {{\"index\":0,\"object_id\":\"{SLIDE1_PART_ID}\",\"part_name\":\"/ppt/slides/slide1.xml\",\"layout_part_name\":\"/ppt/slideLayouts/slideLayout1.xml\"}},\
             {{\"index\":1,\"object_id\":\"{SLIDE2_PART_ID}\",\"part_name\":\"/ppt/slides/slide2.xml\",\"layout_part_name\":\"/ppt/slideLayouts/slideLayout1.xml\"}},\
             {{\"index\":2,\"object_id\":\"{SLIDE3_PART_ID}\",\"part_name\":\"/ppt/slides/slide3.xml\",\"layout_part_name\":\"/ppt/slideLayouts/slideLayout1.xml\"}}]}}"
        )
    );
}

/// PAGINATION, on the same real deck: a middle window must carry the
/// *absolute* index of the item it returns (1, not 0), the real
/// unpaginated `total` (3, not 1), and the exact slide that actually sits
/// at that position -- so a paginator that sliced from the wrong end, that
/// renumbered items per page, or that reported the page size as the total
/// all fail here.
#[test]
fn document_pagination_returns_the_right_window_with_absolute_indexes() {
    let json = query(
        &corpus_pptx("three-slides.pptx"),
        r#"{"kind":"document","offset":1,"limit":1}"#,
    );
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"document\",\"offset\":1,\"limit\":1,\"total\":3,\"items\":[\
             {{\"index\":1,\"object_id\":\"{SLIDE2_PART_ID}\",\"part_name\":\"/ppt/slides/slide2.xml\",\"layout_part_name\":\"/ppt/slideLayouts/slideLayout1.xml\"}}]}}"
        )
    );
}

/// An offset past the end is an empty page, not an error and not a clamp
/// to the last item -- and `total` still reports the real count, so a
/// caller paging forward can tell "past the end" from "empty document".
#[test]
fn document_offset_past_the_end_is_an_empty_page_with_a_real_total() {
    let json = query(
        &corpus_pptx("three-slides.pptx"),
        r#"{"kind":"document","offset":99}"#,
    );
    assert_eq!(
        json,
        "{\"modelview_version\":\"0.1\",\"kind\":\"document\",\"offset\":99,\"limit\":null,\"total\":3,\"items\":[]}"
    );
}

// ---------------------------------------------------------------------
// kind: "slide"
// ---------------------------------------------------------------------

/// Exact whole-response equality against `ascii-text.pptx`'s single real
/// shape, every field cross-checked against the unzipped
/// `ppt/slides/slide1.xml` quoted in this file's module doc comment.
#[test]
fn slide_reports_one_real_shape_with_exact_json() {
    let json = query(
        &corpus_pptx("ascii-text.pptx"),
        r#"{"kind":"slide","index":0}"#,
    );
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"slide\",\"index\":0,\"object_id\":\"{SLIDE1_PART_ID}\",\
             \"part_name\":\"/ppt/slides/slide1.xml\",\"offset\":0,\"limit\":null,\"total\":1,\"items\":[\
             {{\"z_index\":0,\"object_id\":\"{SHAPE_CNVPR2_ID}\",\"shape_kind\":\"Shape\",\"name\":\"TextBox 1\",\
             \"ooxml_id\":2,\"has_text\":true,\"rect_emu\":{{\"x\":914400,\"y\":914400,\"cx\":6096000,\"cy\":1143000}}}}]}}"
        )
    );
}

/// Z-ORDER, the headline structural claim: three shapes whose document
/// order (7, 3, 5) matches neither their `cNvPr@id` order nor their name
/// order come back in document order, each with its own real geometry --
/// and the third, which authors no `a:xfrm` at all, reports
/// `rect_emu: null` rather than borrowing a neighbour's rect or being
/// dropped from the list.
#[test]
fn slide_reports_shapes_in_document_z_order_not_id_or_name_order() {
    let json = query(&three_shape_deck(), r#"{"kind":"slide","index":0}"#);
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"slide\",\"index\":0,\"object_id\":\"{SLIDE1_PART_ID}\",\
             \"part_name\":\"/ppt/slides/slide1.xml\",\"offset\":0,\"limit\":null,\"total\":3,\"items\":[\
             {{\"z_index\":0,\"object_id\":\"{GAMMA_ID}\",\"shape_kind\":\"Shape\",\"name\":\"Gamma\",\"ooxml_id\":7,\
             \"has_text\":false,\"rect_emu\":{{\"x\":100000,\"y\":200000,\"cx\":300000,\"cy\":400000}}}},\
             {{\"z_index\":1,\"object_id\":\"{BETA_ID}\",\"shape_kind\":\"Shape\",\"name\":\"Beta\",\"ooxml_id\":3,\
             \"has_text\":true,\"rect_emu\":{{\"x\":500000,\"y\":600000,\"cx\":700000,\"cy\":800000}}}},\
             {{\"z_index\":2,\"object_id\":\"{ALPHA_ID}\",\"shape_kind\":\"Shape\",\"name\":\"Alpha\",\"ooxml_id\":5,\
             \"has_text\":true,\"rect_emu\":null}}]}}"
        )
    );
}

/// PAGINATION over that same z-ordered list: the middle window is the
/// middle shape, at absolute `z_index` 1, with the real total of 3.
#[test]
fn slide_pagination_windows_the_z_ordered_shape_list() {
    let json = query(
        &three_shape_deck(),
        r#"{"kind":"slide","index":0,"offset":1,"limit":1}"#,
    );
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"slide\",\"index\":0,\"object_id\":\"{SLIDE1_PART_ID}\",\
             \"part_name\":\"/ppt/slides/slide1.xml\",\"offset\":1,\"limit\":1,\"total\":3,\"items\":[\
             {{\"z_index\":1,\"object_id\":\"{BETA_ID}\",\"shape_kind\":\"Shape\",\"name\":\"Beta\",\"ooxml_id\":3,\
             \"has_text\":true,\"rect_emu\":{{\"x\":500000,\"y\":600000,\"cx\":700000,\"cy\":800000}}}}]}}"
        )
    );
}

/// A real slide that genuinely has no shapes (`three-slides.pptx`'s second
/// slide has an empty `p:spTree` -- confirmed by unzipping it) answers
/// with an empty item list and `total: 0`, not an error: "this slide has
/// nothing on it" is a true answer, and it must be distinguishable from
/// the out-of-range case below.
#[test]
fn slide_with_an_empty_sp_tree_answers_with_zero_items_not_an_error() {
    let json = query(
        &corpus_pptx("three-slides.pptx"),
        r#"{"kind":"slide","index":1}"#,
    );
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"slide\",\"index\":1,\"object_id\":\"{SLIDE2_PART_ID}\",\
             \"part_name\":\"/ppt/slides/slide2.xml\",\"offset\":0,\"limit\":null,\"total\":0,\"items\":[]}}"
        )
    );
}

/// SPEC-07 "Edge cases": "slide index out of range (`E_RANGE`)" -- code 6,
/// with the real total in the record so the caller can correct itself.
#[test]
fn slide_index_past_the_last_slide_is_e_range() {
    let err = query_err(
        &corpus_pptx("three-slides.pptx"),
        r#"{"kind":"slide","index":3}"#,
    );
    assert_eq!(err.code(), 6);
    assert_eq!(err.name(), "E_RANGE");
    assert!(err.record().contains("\"total\":3"), "{}", err.record());
}

/// A *malformed* index is a different failure from an out-of-range one:
/// `E_QUERY` (11), never `E_RANGE`. All three malformed shapes the grammar
/// admits are checked -- a negative integer, a non-integer number, and a
/// string -- because each is rejected by a different branch of the parser.
#[test]
fn slide_with_a_malformed_index_is_e_query_not_e_range() {
    let deck = corpus_pptx("three-slides.pptx");
    for q in [
        r#"{"kind":"slide","index":-1}"#,
        r#"{"kind":"slide","index":1.5}"#,
        r#"{"kind":"slide","index":"1"}"#,
        r#"{"kind":"slide"}"#,
    ] {
        let err = query_err(&deck, q);
        assert_eq!(err.code(), 11, "query {q}");
        assert_eq!(err.name(), "E_QUERY", "query {q}");
    }
}

/// OVERWRITE semantics on a request parameter, not just on `"kind"`: a
/// duplicated `"index"` must resolve to the *last* one. Proven by asking
/// for `{"index":0,"index":1}` on a deck whose slides 0 and 1 have
/// different part names, so a first-wins parser answers with a visibly
/// different slide rather than merely a differently-labelled one.
#[test]
fn duplicate_index_keys_resolve_to_the_last_one() {
    let deck = corpus_pptx("three-slides.pptx");
    let last_wins = query(&deck, r#"{"kind":"slide","index":0,"index":1}"#);
    assert!(
        last_wins.contains("\"part_name\":\"/ppt/slides/slide2.xml\""),
        "{last_wins}"
    );
    // And the reverse order, so this is a genuine last-wins rule rather
    // than a first-vs-second-position coincidence.
    let reverse = query(&deck, r#"{"kind":"slide","index":1,"index":0}"#);
    assert!(
        reverse.contains("\"part_name\":\"/ppt/slides/slide1.xml\""),
        "{reverse}"
    );
}

// ---------------------------------------------------------------------
// kind: "shape"
// ---------------------------------------------------------------------

/// SPEC-01 DM-REQ's own worked ModelView example, field for field, against
/// a real shape: `object_id`, the object's class, `rect_emu {x,y,cx,cy}`,
/// `has_text`, and `source {part, ooxml_id}`.
#[test]
fn shape_by_object_id_matches_the_spec01_example_shape_exactly() {
    let json = query(
        &corpus_pptx("ascii-text.pptx"),
        &format!("{{\"kind\":\"shape\",\"object_id\":\"{SHAPE_CNVPR2_ID}\"}}"),
    );
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"shape\",\"object_id\":\"{SHAPE_CNVPR2_ID}\",\
             \"shape_kind\":\"Shape\",\"name\":\"TextBox 1\",\"has_text\":true,\
             \"rect_emu\":{{\"x\":914400,\"y\":914400,\"cx\":6096000,\"cy\":1143000}},\
             \"source\":{{\"part\":\"/ppt/slides/slide1.xml\",\"ooxml_id\":2}}}}"
        )
    );
}

/// The *same* derived id in a *different* document resolves to that
/// document's own shape -- `one-title.pptx`'s slide 1 also carries
/// `p:cNvPr id="2"`, so the id is identical, but the shape is named
/// "Title 1" and (`<p:spPr/>`, confirmed by unzipping) authors no
/// geometry at all. This is the guard against a `shape` response whose
/// name/rect came from anywhere but the object actually found.
#[test]
fn shape_reports_a_placeholder_with_no_authored_xfrm_as_a_null_rect() {
    let json = query(
        &corpus_pptx("one-title.pptx"),
        &format!("{{\"kind\":\"shape\",\"object_id\":\"{SHAPE_CNVPR2_ID}\"}}"),
    );
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"shape\",\"object_id\":\"{SHAPE_CNVPR2_ID}\",\
             \"shape_kind\":\"Shape\",\"name\":\"Title 1\",\"has_text\":true,\"rect_emu\":null,\
             \"source\":{{\"part\":\"/ppt/slides/slide1.xml\",\"ooxml_id\":2}}}}"
        )
    );
}

/// Each of the three synthetic shapes resolves to *itself* by id -- so a
/// lookup that returned the first shape of the part regardless of the id
/// asked for, or that matched on a prefix, is caught.
#[test]
fn shape_lookup_resolves_each_distinct_id_to_its_own_shape() {
    let deck = three_shape_deck();
    for (id, name, ooxml_id) in [
        (GAMMA_ID, "Gamma", 7),
        (BETA_ID, "Beta", 3),
        (ALPHA_ID, "Alpha", 5),
    ] {
        let json = query(
            &deck,
            &format!("{{\"kind\":\"shape\",\"object_id\":\"{id}\"}}"),
        );
        assert!(json.contains(&format!("\"name\":\"{name}\"")), "{json}");
        assert!(json.contains(&format!("\"ooxml_id\":{ooxml_id}")), "{json}");
        assert!(json.contains(&format!("\"object_id\":\"{id}\"")), "{json}");
    }
}

/// SPEC-07 "Edge cases": "unknown ObjectId (`E_UNKNOWN_OBJECT`)" -- code 7
/// for a canonical id that names nothing.
#[test]
fn shape_with_an_unknown_but_canonical_object_id_is_e_unknown_object() {
    let err = query_err(
        &corpus_pptx("ascii-text.pptx"),
        r#"{"kind":"shape","object_id":"00000000000000000000000000000000"}"#,
    );
    assert_eq!(err.code(), 7);
    assert_eq!(err.name(), "E_UNKNOWN_OBJECT");
}

/// A *malformed* object_id is a different failure from an unknown one:
/// `E_QUERY` (11). Too short, non-hex, uppercase (SPEC-01 §4.2's canonical
/// rendering is lowercase), and absent are all checked.
#[test]
fn shape_with_a_malformed_object_id_is_e_query_not_e_unknown_object() {
    let deck = corpus_pptx("ascii-text.pptx");
    for q in [
        r#"{"kind":"shape","object_id":"abc"}"#,
        r#"{"kind":"shape","object_id":"zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"}"#,
        r#"{"kind":"shape","object_id":"5329802510274A490DE252469825E827"}"#,
        r#"{"kind":"shape"}"#,
    ] {
        let err = query_err(&deck, q);
        assert_eq!(err.code(), 11, "query {q}");
        assert_eq!(err.name(), "E_QUERY", "query {q}");
    }
}

// ---------------------------------------------------------------------
// kind: "text"
// ---------------------------------------------------------------------

/// Exact whole-response equality for a real single-run shape, including
/// the SPEC-01 §5.1 derived paragraph and run identities (hand-computed:
/// `sha256("<shape-hex>:p0")` and `sha256("<shape-hex>:p0:r0")`).
#[test]
fn text_reports_a_real_runs_characters_and_derived_ids_exactly() {
    let json = query(
        &corpus_pptx("ascii-text.pptx"),
        &format!("{{\"kind\":\"text\",\"object_id\":\"{SHAPE_CNVPR2_ID}\"}}"),
    );
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"text\",\"object_id\":\"{SHAPE_CNVPR2_ID}\",\
             \"has_text\":true,\"source\":{{\"part\":\"/ppt/slides/slide1.xml\",\"ooxml_id\":2}},\
             \"paragraphs\":[{{\"index\":0,\"object_id\":\"01a34e9b8e43fb028156d46890b28d75\",\"runs\":[\
             {{\"index\":0,\"object_id\":\"a1cc8ef8e8c8d1b21d66079c7c01170c\",\"run_kind\":\"text\",\
             \"text\":\"The quick brown fox jumps over the lazy dog 0123456789.\"}}]}}]}}"
        )
    );
}

/// STRUCTURE, not just presence: two paragraphs, the first holding *two*
/// runs, come back as a two-level nesting in document order with per-level
/// 0-based indexes and per-level derived ids -- so an implementation that
/// concatenated runs, flattened paragraphs, or reused one paragraph's id
/// for the next is caught. Every id here was computed by hand from
/// `sha256("d76fd4be...:p<N>[:r<M>]")`.
#[test]
fn text_preserves_paragraph_and_run_nesting_and_order() {
    let json = query(
        &three_shape_deck(),
        &format!("{{\"kind\":\"text\",\"object_id\":\"{BETA_ID}\"}}"),
    );
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"text\",\"object_id\":\"{BETA_ID}\",\
             \"has_text\":true,\"source\":{{\"part\":\"/ppt/slides/slide1.xml\",\"ooxml_id\":3}},\
             \"paragraphs\":[\
             {{\"index\":0,\"object_id\":\"346ff151a819e377c6aebf238d73ea4b\",\"runs\":[\
             {{\"index\":0,\"object_id\":\"16148672aa1bd93f42dd7a2f592cb057\",\"run_kind\":\"text\",\"text\":\"Hello \"}},\
             {{\"index\":1,\"object_id\":\"682aab67d8acdc5d1fb11c275506b063\",\"run_kind\":\"text\",\"text\":\"world\"}}]}},\
             {{\"index\":1,\"object_id\":\"908d56837747dbb2426b5235ac2ddcf9\",\"runs\":[\
             {{\"index\":0,\"object_id\":\"28b53d9f0b2f7031b767ba24a8d61eee\",\"run_kind\":\"text\",\"text\":\"Second\"}}]}}]}}"
        )
    );
}

/// A real object that carries no `p:txBody` at all answers `has_text:
/// false` with an empty paragraph list -- an honest "no text here", never
/// an error and never a fabricated empty paragraph.
#[test]
fn text_on_a_shape_without_a_txbody_is_an_empty_answer_not_an_error() {
    let json = query(
        &three_shape_deck(),
        &format!("{{\"kind\":\"text\",\"object_id\":\"{GAMMA_ID}\"}}"),
    );
    assert_eq!(
        json,
        format!(
            "{{\"modelview_version\":\"0.1\",\"kind\":\"text\",\"object_id\":\"{GAMMA_ID}\",\
             \"has_text\":false,\"source\":{{\"part\":\"/ppt/slides/slide1.xml\",\"ooxml_id\":7}},\
             \"paragraphs\":[]}}"
        )
    );
}

/// `text` and `shape` must agree on which ids they accept: the same
/// unknown-but-canonical id is `E_UNKNOWN_OBJECT` for both.
#[test]
fn text_with_an_unknown_object_id_is_e_unknown_object() {
    let err = query_err(
        &corpus_pptx("ascii-text.pptx"),
        r#"{"kind":"text","object_id":"00000000000000000000000000000000"}"#,
    );
    assert_eq!(err.code(), 7);
    assert_eq!(err.name(), "E_UNKNOWN_OBJECT");
}
