//! Real end-to-end proof for the DX-A5 `broken-reference` widening round:
//! `xenon_core::verify`'s mapping of `xenon_anim::diag::Diagnostic::
//! BrokenTarget` (AC-REQ-2's unresolvable `p:spTgt@spid`, decided by
//! `xenon_anim::target::resolve_spid` at timing-compile time) into a
//! `DiagnosticClass::BrokenReference` record with Appendix E's own
//! `anim_target_missing` detail shape -- reached only through the
//! *production* entry points `verify_document` and `Engine::verify`,
//! never by calling `xenon_anim` or `map_anim_broken_target` directly.
//!
//! Also proven here, because they are the same DX-A5 row's other named
//! sub-cases and the widening round owed each an explicit answer (see
//! `xenon_core::verify::map_anim_broken_target`'s own doc comment for the
//! full decision record):
//!
//! - **notes-slide links** (sem-01..04's "notes link resolves"): no new
//!   detector exists or is needed -- a slide's `notesSlide` relationship
//!   is a plain internal rel edge, so the package-wide dangling-edge pass
//!   already reports a broken one. The dangling/resolvable pair below is
//!   the proof that claim rests on.
//! - **media references**: the dangling-media-edge fact `xenon_anim::
//!   media::collect_media_deps` reports inside the Timeline IR envelope
//!   is *already* in the verify report via the same package-wide pass
//!   (kind `"media"`), so it is deliberately NOT double-mapped from the
//!   IR side -- the anim-media fixture test below pins "exactly one
//!   record for that fact, and no `anim_target_missing` record" so a
//!   future round cannot silently introduce the double-count.
//!
//! Fixture strategy: `corpus/00_smoke/anim-timing.pptx` already authors
//! exactly the positive shape (its manifest: "`p:spTgt spid=\"99\"`
//! targets no shape on the slide on purpose (AC-REQ-2's broken-target
//! row)"), alongside two behaviors whose spids (2, 3) genuinely resolve
//! -- so one fixture proves both "the broken target is reported" and
//! "resolvable targets are not". The pure-negative deck and the notes
//! decks are assembled at test time from real fixture members, the same
//! single-part-substitution / member-rewrite constructions
//! `verify_unsupported_feature_anim_effect_e2e.rs` and
//! `verify_broken_reference_e2e.rs` already use (helpers duplicated per
//! file, this crate's established posture -- `tests/*.rs` binaries share
//! no code without a `tests/common/` none of them otherwise needs).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_core::verify::verify_document;
use xenon_model::object_id::ObjectId;
use xenon_opc::container::{read_inventory, read_member_bytes, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, Severity};
use xenon_verify::json::JsonValue;
use xenon_verify::report::Report;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_pptx(name: &str) -> Vec<u8> {
    let path = repo_root().join("corpus").join("00_smoke").join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {}: {e}", path.display()))
}

fn of_class(report: &Report, class: DiagnosticClass) -> Vec<&Diagnostic> {
    report
        .diagnostics
        .iter()
        .filter(|d| d.class == class)
        .collect()
}

fn detail_str<'a>(pairs: &'a [(String, JsonValue)], key: &str) -> &'a str {
    match pairs.iter().find(|(k, _)| k == key) {
        Some((_, JsonValue::Str(s))) => s,
        other => panic!("expected string detail {key:?}, got {other:?}"),
    }
}

// ---------------------------------------------------------------------
// 1. The positive case, on the real shipped fixture: anim-timing.pptx's
//    own deliberately-unresolvable spid=99 surfaces through
//    verify_document as a real broken-reference record -- and its two
//    genuinely-resolvable sibling targets (spid=2/3) surface as nothing.
// ---------------------------------------------------------------------

/// The animated slide is `/ppt/slides/slide1.xml` but presentation-order
/// slide **2** (the fixture's `p:sldIdLst` is deliberately reversed in
/// file order -- its manifest and `compile_timeline_e2e.rs` both pin
/// this), so this test also proves the record's `slide` field went
/// through the real presentation-order mapping, not a filename guess.
#[test]
fn verify_document_reports_the_real_broken_anim_target_on_the_shipped_fixture() {
    let report =
        verify_document(&corpus_pptx("anim-timing.pptx")).expect("the shipped fixture verifies");
    assert_eq!(report.document.slide_count, 2);

    let broken = of_class(&report, DiagnosticClass::BrokenReference);
    assert_eq!(
        broken.len(),
        1,
        "exactly one of the fixture's three animation targets is authored broken \
         (spid=99; spid=2 and spid=3 both resolve): {:?}",
        report.diagnostics
    );
    let d = broken[0];
    assert_eq!(
        d.severity,
        Severity::Warning,
        "Appendix E's v1.9 worked example (\"timing-broken-target (warning)\") and its own \
         severity-policy rationale both say warning, the same reading map_broken_reference \
         already follows for the rel-edge sub-case"
    );
    assert_eq!(
        d.slide, 2,
        "slides/slide1.xml is presentation-order slide 2 in this fixture, by design"
    );
    assert_eq!(
        d.object_id,
        ObjectId::derive_part("/ppt/slides/slide1.xml"),
        "the missing shape has no real ObjectId to address (DX-INV-2 forbids fabricating \
         the one it would have had), so the record anchors to the slide part"
    );
    assert!(
        d.geometry.is_none(),
        "no real geometry exists for a shape that does not exist"
    );
    assert_eq!(
        d.message, "animation targets shape id 99 which does not exist",
        "Appendix E's own worked-example message shape, with the real spid"
    );

    let detail = d.detail.as_ref().expect("detail is always present");
    assert_eq!(
        detail.len(),
        3,
        "exactly the worked example's three keys, nothing fabricated: {detail:?}"
    );
    assert_eq!(detail_str(detail, "context"), "timing");
    assert_eq!(detail_str(detail, "mode"), "anim_target_missing");
    assert_eq!(
        detail_str(detail, "spid"),
        "99",
        "spid is a JSON *string* in the worked example, kept exactly so"
    );
    assert!(
        d.hint.is_none(),
        "the worked example carries no hint, and fix_reference's params want a rel_id \
         this record honestly does not have: {:?}",
        d.hint
    );

    // The fixture's two placeholder-orphan infos (one per slide, both
    // title placeholders with no layout match) predate this round and
    // must survive alongside the new record -- pooling, not replacement.
    // Two more infos now join them: both slides' own title placeholders
    // author no direct `a:latin`, so both inherit this fixture's own real
    // theme *major*-latin slot (`Calibri Light`, the title slot) and
    // genuinely substitute to Carlito -- `detect_font_substitution`'s own
    // real, separate findings, pooled in alongside everything else.
    let font_subs = of_class(&report, DiagnosticClass::FontSubstitution);
    assert_eq!(font_subs.len(), 2, "{:?}", report.diagnostics);
    for d in &font_subs {
        assert_eq!(d.severity, Severity::Info);
        let detail = d.detail.as_ref().expect("detail always present");
        assert_eq!(detail_str(detail, "requested"), "Calibri Light");
        assert_eq!(detail_str(detail, "used"), "Carlito");
    }
    assert_eq!(report.summary.warnings, 1);
    assert_eq!(report.summary.errors, 0);
    assert_eq!(report.summary.infos, 4);
    assert_eq!(report.diagnostics.len(), 5);
}

// ---------------------------------------------------------------------
// 2. The frozen Engine::verify surface carries it too, byte-identically.
// ---------------------------------------------------------------------

#[test]
fn engine_verify_json_carries_the_timing_broken_reference_for_the_same_fixture() {
    let bytes = corpus_pptx("anim-timing.pptx");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open the shipped fixture");
    let json = engine.verify("{}").expect("verify must answer");

    assert_eq!(
        json.matches("\"class\":\"broken-reference\"").count(),
        1,
        "report_json: {json}"
    );
    assert!(json.contains("\"mode\":\"anim_target_missing\""), "{json}");
    assert!(json.contains("\"context\":\"timing\""), "{json}");
    assert!(json.contains("\"spid\":\"99\""), "{json}");

    // Byte-for-byte identical to the bytes-in entry point, so the two
    // paths cannot drift.
    let direct = verify_document(&bytes).expect("verify").to_json_string();
    assert_eq!(json, direct);
}

// ---------------------------------------------------------------------
// 3. App L C.6.4 `checks` interaction: a caller asking for ONLY
//    broken-reference still gets the timing sub-case -- the shared
//    compile_timing call site must run for this class on its own, not
//    only when unsupported-feature happens to be wanted too.
// ---------------------------------------------------------------------

#[test]
fn checks_filtered_to_broken_reference_alone_still_reports_the_timing_target() {
    let bytes = corpus_pptx("anim-timing.pptx");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open the shipped fixture");
    let json = engine
        .verify(r#"{"checks":["broken-reference"]}"#)
        .expect("verify with checks limited to broken-reference");

    assert!(
        json.contains("\"mode\":\"anim_target_missing\""),
        "the timing sub-case belongs to broken-reference and must run under its own \
         checks gate: {json}"
    );
    assert_eq!(
        json.matches("\"class\":\"broken-reference\"").count(),
        1,
        "report_json: {json}"
    );
    // The filtered-out classes really are filtered -- this fixture
    // produces two placeholder-orphan records unfiltered, so their
    // absence here is a real assertion, not a vacuous one.
    assert_eq!(
        json.matches("\"class\":\"placeholder-orphan\"").count(),
        0,
        "report_json: {json}"
    );
    assert!(json.contains("\"placeholder-orphan:filtered\""), "{json}");
    assert!(json.contains("\"unsupported-feature:filtered\""), "{json}");
}

// ---------------------------------------------------------------------
// 4. The pure negative case: a deck whose one timing target RESOLVES
//    produces no broken-reference record at all.
// ---------------------------------------------------------------------

/// Every member of `tools/fixture-src/00_smoke/minimal` except
/// `ppt/slides/slide1.xml`, the one part this test substitutes -- the
/// identical construction (and member list)
/// `verify_unsupported_feature_anim_effect_e2e.rs` already uses.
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

fn build_minimal_pptx_with_slide1(slide1_xml: &str) -> Vec<u8> {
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
        slide1_xml.as_bytes(),
    ));
    write_zip(&members).expect("write_zip assembles a valid container")
}

/// One real shape (`p:cNvPr id="2"`) animated by one `p:set` whose
/// `p:spTgt spid="2"` resolves to it -- a deliberately boring, fully
/// typed, fully resolvable timing tree. `p:set` rather than
/// `p:animEffect` so this deck exercises the broken-reference gate in
/// isolation: no effect classification is even in play.
const SLIDE_WITH_RESOLVABLE_TIMING_TARGET: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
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
          <p:cNvPr id="2" name="Resolvable"/>
          <p:cNvSpPr/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="1000000" y="1000000"/><a:ext cx="2000000" cy="1000000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        </p:spPr>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle/>
          <a:p><a:endParaRPr lang="en-US"/></a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
  <p:timing>
    <p:tnLst>
      <p:par>
        <p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot">
          <p:childTnLst>
            <p:set>
              <p:cBhvr>
                <p:cTn id="2" dur="1"/>
                <p:tgtEl><p:spTgt spid="2"/></p:tgtEl>
              </p:cBhvr>
            </p:set>
          </p:childTnLst>
        </p:cTn>
      </p:par>
    </p:tnLst>
  </p:timing>
</p:sld>
"#;

#[test]
fn a_resolvable_timing_target_produces_no_broken_reference_finding() {
    let pptx = build_minimal_pptx_with_slide1(SLIDE_WITH_RESOLVABLE_TIMING_TARGET);
    let report = verify_document(&pptx).expect("verify");
    assert!(
        of_class(&report, DiagnosticClass::BrokenReference).is_empty(),
        "a p:spTgt@spid that resolves must produce nothing under broken-reference: {:?}",
        report.diagnostics
    );
    assert!(
        report.diagnostics.is_empty(),
        "this deck is authored clean in every other class too: {:?}",
        report.diagnostics
    );
}

// ---------------------------------------------------------------------
// 5. Notes-slide links, both directions -- the DX-A5 sub-case that
//    needed a proof, not a detector (see this file's own top doc
//    comment).
// ---------------------------------------------------------------------

/// Real container round-trip with replacements AND additions: every
/// member of `original` carried through unchanged except the named
/// replacements, plus each addition appended as a fresh member -- the
/// `verify_broken_reference_e2e.rs` `with_replaced_members` recipe,
/// extended with an add list (that file's own richer tests never needed
/// to *add* a member; the resolvable-notes deck below does, because no
/// corpus fixture ships any notesSlide part).
fn with_members(
    original: &[u8],
    replacements: &[(&str, Vec<u8>)],
    additions: &[(&str, Vec<u8>)],
) -> Vec<u8> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(original, &limits).expect("read a real fixture's inventory");
    let mut members = Vec::with_capacity(inventory.members.len() + additions.len());
    let mut replaced_count = 0usize;
    for entry in &inventory.members {
        if let Some((_, new_bytes)) = replacements
            .iter()
            .find(|(name, _)| entry.name_raw == name.as_bytes())
        {
            replaced_count += 1;
            members.push(compress_member(entry.name_raw.clone(), new_bytes));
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
    assert_eq!(
        replaced_count,
        replacements.len(),
        "every replacement target must be found in the real archive's own inventory"
    );
    for (name, bytes) in additions {
        members.push(compress_member(name.as_bytes().to_vec(), bytes));
    }
    write_zip(&members).expect("reassemble a real, structurally valid ZIP/OPC container")
}

fn read_text_member(bytes: &[u8], name: &str) -> String {
    let limits = OpcLimits::default();
    let inventory = read_inventory(bytes, &limits).expect("read inventory");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw == name.as_bytes())
        .unwrap_or_else(|| panic!("{name} present in the real archive"));
    let raw = read_member_bytes(bytes, entry, &limits).expect("decode member");
    String::from_utf8(raw.bytes).expect("member is UTF-8")
}

const NOTES_SLIDE_REL: &str = r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide1.xml"/>"#;

/// Author a `notesSlide` relationship onto `three-slides.pptx`'s own real
/// slide2 rels part (which today carries exactly its one slideLayout
/// edge).
fn three_slides_with_notes_rel_on_slide2(original: &[u8]) -> String {
    let rels = read_text_member(original, "ppt/slides/_rels/slide2.xml.rels");
    assert!(
        !rels.contains("notesSlide"),
        "fixture assumption: slide2 has no notes link of its own: {rels}"
    );
    let marker = "</Relationships>";
    assert_eq!(rels.matches(marker).count(), 1);
    rels.replace(marker, &format!("{NOTES_SLIDE_REL}{marker}"))
}

/// A minimal, well-formed `p:notes` part -- the real ECMA-376 spine
/// (`p:cSld/p:spTree` with the mandatory group header), shapeless, enough
/// to be a genuinely present, genuinely resolvable notes part.
const NOTES_SLIDE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:notes>
"#;

/// sem-01..04's "notes link resolves", broken for real: slide2's notes
/// link names a `notesSlide1.xml` that is not in the package. The
/// package-wide dangling-edge pass must report it -- attributed to slide
/// 2, kind `"other"` (Appendix E's closed kind enum has no notes value;
/// see `broken_reference_kind`'s own doc comment), mode `"dangling_id"`.
#[test]
fn a_dangling_notes_slide_link_is_reported_through_the_package_wide_pass() {
    let original = corpus_pptx("three-slides.pptx");
    let mutated_rels = three_slides_with_notes_rel_on_slide2(&original);
    let derived = with_members(
        &original,
        &[(
            "ppt/slides/_rels/slide2.xml.rels",
            mutated_rels.into_bytes(),
        )],
        &[],
    );

    let report = verify_document(&derived).expect("verify the derived, still-valid deck");
    assert_eq!(report.document.slide_count, 3);
    assert_eq!(
        report.diagnostics.len(),
        1,
        "exactly one dangling edge was authored: {:?}",
        report.diagnostics
    );
    let d = &report.diagnostics[0];
    assert_eq!(d.class, DiagnosticClass::BrokenReference);
    assert_eq!(d.severity, Severity::Warning);
    assert_eq!(
        d.slide, 2,
        "the notes link lives on ppt/slides/slide2.xml, presentation-order slide 2"
    );
    let detail = d.detail.as_ref().expect("detail present");
    assert_eq!(
        detail_str(detail, "kind"),
        "other",
        "no notes-specific value exists in Appendix E's closed kind enum"
    );
    assert_eq!(detail_str(detail, "mode"), "dangling_id");
    assert_eq!(detail_str(detail, "rel_id"), "rId9");
    assert_eq!(
        detail_str(detail, "target"),
        "../notesSlides/notesSlide1.xml"
    );
}

/// The same notes link, made genuinely resolvable (the part really added,
/// with its `[Content_Types].xml` override): no finding of any class. The
/// honest negative twin -- proof the pass reports broken notes links, not
/// the mere presence of notes links.
#[test]
fn a_resolvable_notes_slide_link_produces_nothing() {
    let original = corpus_pptx("three-slides.pptx");
    let mutated_rels = three_slides_with_notes_rel_on_slide2(&original);

    let content_types = read_text_member(&original, "[Content_Types].xml");
    let ct_marker = "</Types>";
    assert_eq!(content_types.matches(ct_marker).count(), 1);
    let mutated_ct = content_types.replace(
        ct_marker,
        &format!(
            "{}{}",
            r#"<Override PartName="/ppt/notesSlides/notesSlide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"/>"#,
            ct_marker
        ),
    );

    let derived = with_members(
        &original,
        &[
            (
                "ppt/slides/_rels/slide2.xml.rels",
                mutated_rels.into_bytes(),
            ),
            ("[Content_Types].xml", mutated_ct.into_bytes()),
        ],
        &[(
            "ppt/notesSlides/notesSlide1.xml",
            NOTES_SLIDE_XML.as_bytes().to_vec(),
        )],
    );

    let report = verify_document(&derived).expect("verify the derived deck");
    assert_eq!(report.document.slide_count, 3);
    assert!(
        report.diagnostics.is_empty(),
        "a notes link that resolves is not broken -- nothing to report: {:?}",
        report.diagnostics
    );
}

// ---------------------------------------------------------------------
// 6. The media decision, pinned: the dangling media relationship is
//    reported exactly once (by the package-wide rel-graph pass), never a
//    second time from the Timeline IR's own BrokenMediaReference.
// ---------------------------------------------------------------------

/// `anim-media.pptx` authors one resolvable video reference (`rId2` ->
/// present `media1.mp4`) and one dangling audio reference (`rId3` ->
/// absent `media2.mp4`); both `p:spTgt@spid`s resolve (its own manifest
/// and `compile_timeline_e2e.rs` pin the IR side of this). Through
/// `verify_document`, that must come out as exactly ONE broken-reference
/// record -- the rel-graph pass's own `kind:"media"` dangling-edge record
/// -- with no `anim_target_missing` record and no duplicate of the media
/// fact, per the documented decision in `map_anim_broken_target`'s doc
/// comment.
#[test]
fn the_dangling_media_relationship_is_reported_exactly_once_never_double_mapped() {
    let report =
        verify_document(&corpus_pptx("anim-media.pptx")).expect("the shipped fixture verifies");
    assert_eq!(report.document.slide_count, 1);
    assert_eq!(
        report.diagnostics.len(),
        1,
        "one authored defect, one record: {:?}",
        report.diagnostics
    );
    let d = &report.diagnostics[0];
    assert_eq!(d.class, DiagnosticClass::BrokenReference);
    assert_eq!(d.slide, 1);
    let detail = d.detail.as_ref().expect("detail present");
    assert_eq!(detail_str(detail, "kind"), "media");
    assert_eq!(detail_str(detail, "mode"), "dangling_id");
    assert_eq!(detail_str(detail, "rel_id"), "rId3");
    assert!(
        !detail.iter().any(|(k, _)| k == "context" || k == "spid"),
        "this is the rel-edge record, not a timing record: {detail:?}"
    );
}
