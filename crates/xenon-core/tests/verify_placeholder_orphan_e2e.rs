//! Real end-to-end proof for [`xenon_core::verify::detect_placeholder_orphans`]:
//! sem-08..10 of spec06.tex's "Semantic-oracle check enumeration (the 42)"
//! battery ("orphan placeholders flagged"), the widened
//! `DiagnosticClass::PlaceholderOrphan` taxonomy record's own real
//! detector (not an upstream-mapping pass -- see that function's own doc
//! comment, and `DiagnosticClass::PlaceholderOrphan`'s own doc comment for
//! the severity self-contradiction this class's detector had to resolve).
//!
//! **Why this file perturbs a real corpus fixture's bytes rather than
//! checking in a new one**: the same SPEC-20-governance reason
//! `verify_broken_reference_e2e.rs`'s own top-of-file doc comment already
//! gives for its own dangling-rel proof, and `verify_duplicate_id_e2e.rs`
//! already follows for its own duplicate-cNvPr proof. `one-title.pptx`'s
//! own real `ppt/slides/slide1.xml` (one real `title`-typed placeholder,
//! no `idx`, that genuinely matches its own `ppt/slideLayouts/
//! slideLayout1.xml`'s "Title Only" layout placeholder) is mutated **at
//! test time** to inject two further real `p:sp` placeholder shapes that
//! deliberately have no matching placeholder anywhere on that same real
//! layout, using this workspace's own real IO-A5/IO-A7 container
//! reader/writer -- every untouched member carried through as a raw copy,
//! only the one deliberately mutated slide part recompressed (the
//! identical `with_replaced_members` recipe `verify_broken_reference_e2e.rs`
//! and `verify_duplicate_id_e2e.rs` already establish, duplicated here per
//! this crate's own established "small, genuinely-shared-in-spirit-only
//! helper duplicated per call site" pattern -- Rust test binaries don't
//! share code across separate `tests/*.rs` files without a `tests/common`
//! module this crate does not otherwise have).
//!
//! The real, *unmutated* fixture is the "matched, not flagged" proof: its
//! own single real placeholder (the title) genuinely matches its own real
//! layout's title placeholder (same type, both idx-less), so it must
//! produce zero `PlaceholderOrphan` diagnostics -- proven directly against
//! the real bytes, no mutation involved for that half of the contract.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::path::PathBuf;

use xenon_core::render::slide_part_names;
use xenon_core::verify::verify_document;
use xenon_model::package::Package;
use xenon_opc::container::{read_inventory, read_member_bytes, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, ObjectId, Severity};
use xenon_verify::json::JsonValue;
use xenon_xml::guard::XmlLimits;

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

/// Real container round-trip: every member of `original` is carried
/// through unchanged except each `(target_name, new_bytes)` pair, which is
/// replaced and freshly Deflate-compressed -- the identical `xenon-opc`
/// reader + writer recipe `verify_duplicate_id_e2e.rs`'s own
/// `with_replaced_members` already establishes.
fn with_replaced_members(original: &[u8], replacements: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(original, &limits).expect("read a real fixture's inventory");
    let mut members = Vec::with_capacity(inventory.members.len());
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
        "every target member must be found in the real archive's own inventory"
    );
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

/// Two real `p:sp` placeholder shapes injected onto `one-title.pptx`'s own
/// real slide, neither of which has any matching placeholder on that
/// fixture's own real `slideLayout1.xml` ("Title Only": one `title`-typed,
/// idx-less placeholder and nothing else):
///
/// * `cNvPr id="5"`, `p:ph type="body" idx="99"` -- idx=99 misses (the
///   layout's only placeholder is idx-less), and the same-level
///   type-equivalence fallback also misses (`body`'s equivalence class is
///   `{body, subTitle}`, and the layout placeholder is `title`-typed).
///   Carries its own direct `a:xfrm`, so this is also the "geometry
///   attached when the orphan shape has its own real rect" case.
/// * `cNvPr id="6"`, `p:ph type="ftr"` (no idx) -- `ftr` is an
///   exact-only type class (no equivalence to `title`), so the no-idx
///   branch of `match_placeholder_shape` also misses. No `a:xfrm` of its
///   own, so this is the "no geometry to attach, none fabricated" case,
///   and the "idx absent -> `ph_idx` is JSON `null`, not a fabricated
///   `0`" case.
const ORPHAN_SHAPES_XML: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="5" name="Orphan Body"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="99"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="2286000"/><a:ext cx="4000000" cy="1000000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>orphan body</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="6" name="Orphan Footer"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="ftr"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>orphan footer</a:t></a:r></a:p></p:txBody></p:sp>"#;

fn inject_shapes(slide_xml: &str, shapes_xml: &str) -> String {
    let marker = "<p:grpSpPr/>";
    assert_eq!(
        slide_xml.matches(marker).count(),
        1,
        "expected exactly one empty <p:grpSpPr/> to anchor the injected shapes after: {slide_xml}"
    );
    slide_xml.replacen(marker, &format!("{marker}{shapes_xml}"), 1)
}

fn detail<'a>(d: &'a Diagnostic, key: &str) -> &'a JsonValue {
    let pairs = d
        .detail
        .as_ref()
        .expect("placeholder-orphan always carries detail");
    pairs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("expected detail key {key:?} in {pairs:?}"))
}

fn detail_str<'a>(d: &'a Diagnostic, key: &str) -> &'a str {
    match detail(d, key) {
        JsonValue::Str(s) => s,
        other => panic!("expected string detail {key:?}, got {other:?}"),
    }
}

fn detail_int(d: &Diagnostic, key: &str) -> i64 {
    match detail(d, key) {
        JsonValue::Int(n) => *n,
        other => panic!("expected int detail {key:?}, got {other:?}"),
    }
}

fn detail_bool(d: &Diagnostic, key: &str) -> bool {
    match detail(d, key) {
        JsonValue::Bool(b) => *b,
        other => panic!("expected bool detail {key:?}, got {other:?}"),
    }
}

/// Real presentation-order part name for `one-title.pptx`'s own single
/// slide, independently resolved through the exact same production lookup
/// `verify_document` itself uses internally -- not a literal string
/// guessed independent of the real API, matching
/// `verify_duplicate_id_e2e.rs`'s own `slide2_part_name` precedent.
fn slide1_part_name(bytes: &[u8]) -> String {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(bytes, &opc_limits, &xml_limits).expect("open derived deck");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "one-title.pptx has exactly one slide part");
    names[0].clone()
}

/// The negative half of the contract: the real, unmutated `one-title.pptx`
/// fixture's own one real placeholder (title, idx-less) genuinely matches
/// its own real layout's title placeholder (also idx-less) -- a matching
/// placeholder must produce **no** `PlaceholderOrphan` diagnostic.
#[test]
fn verify_document_reports_no_placeholder_orphan_for_a_real_matched_title() {
    let bytes = corpus_pptx("one-title.pptx");
    let report = verify_document(&bytes).expect("verify a real, well-formed fixture");
    assert_eq!(report.document.slide_count, 1);
    let orphans: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.class == DiagnosticClass::PlaceholderOrphan)
        .collect();
    assert!(
        orphans.is_empty(),
        "the real title placeholder matches its own real layout's title \
         placeholder and must not be flagged: {orphans:?}"
    );
    assert!(
        !report
            .skipped_detectors
            .iter()
            .any(|s| s.starts_with("placeholder-orphan:")),
        "placeholder-orphan has a real detector and is not caller-filtered \
         here, so it must never appear in skipped_detectors[]: {:?}",
        report.skipped_detectors
    );
}

/// The core positive proof: two real placeholders authored on the real
/// `one-title.pptx` slide, neither matching anything on its own real
/// layout, each produce exactly one real `DiagnosticClass::PlaceholderOrphan`
/// record with the full Appendix E detail dictionary
/// (`ph_type`/`ph_idx`/`layout_has_match`, all present as keys), `info`
/// severity (this class's own resolved severity -- see
/// `DiagnosticClass::PlaceholderOrphan`'s own doc comment), no hint
/// (Appendix E's quick-reference: this class's hint action is `none`),
/// and the correct real `object_id` -- while the real, still-present title
/// placeholder on the same slide stays unflagged alongside them.
#[test]
fn verify_document_finds_real_orphan_placeholders_on_a_mutated_fixture() {
    let original = corpus_pptx("one-title.pptx");
    let slide1_name = "ppt/slides/slide1.xml";
    let original_slide1 = read_text_member(&original, slide1_name);
    let mutated_slide1 = inject_shapes(&original_slide1, ORPHAN_SHAPES_XML);
    assert_ne!(mutated_slide1, original_slide1);

    let derived_bytes =
        with_replaced_members(&original, &[(slide1_name, mutated_slide1.into_bytes())]);

    let expected_part = slide1_part_name(&derived_bytes);
    let expected_body_id = ObjectId::derive_shape(&expected_part, 5);
    let expected_ftr_id = ObjectId::derive_shape(&expected_part, 6);

    let report = verify_document(&derived_bytes).expect("verify the derived, still-valid deck");
    assert_eq!(report.document.slide_count, 1);

    let mut orphans: Vec<&Diagnostic> = report
        .diagnostics
        .iter()
        .filter(|d| d.class == DiagnosticClass::PlaceholderOrphan)
        .collect();
    assert_eq!(
        orphans.len(),
        2,
        "exactly the two injected orphan placeholders, and no others \
         (the real title placeholder still matches its layout): {:?}",
        report.diagnostics
    );
    orphans.sort_by_key(|d| d.object_id);
    let mut by_id: std::collections::BTreeMap<ObjectId, &Diagnostic> =
        std::collections::BTreeMap::new();
    for d in &orphans {
        by_id.insert(d.object_id, d);
    }

    // The `body idx=99` shape: has its own real `a:xfrm`, so geometry must
    // be attached, real, and exact.
    let body = *by_id
        .get(&expected_body_id)
        .expect("the body/idx=99 shape's own real ObjectId must be among the findings");
    assert_eq!(body.severity, Severity::Info);
    assert_eq!(body.slide, 1);
    assert_eq!(detail_str(body, "ph_type"), "body");
    assert_eq!(detail_int(body, "ph_idx"), 99);
    assert!(!detail_bool(body, "layout_has_match"));
    assert!(
        body.hint.is_none(),
        "Appendix E's own quick-reference card: placeholder-orphan's hint action is none"
    );
    let geometry = body
        .geometry
        .expect("the body shape's own direct a:xfrm must produce real, attached geometry");
    assert_eq!(geometry.x, 914_400);
    assert_eq!(geometry.y, 2_286_000);
    assert_eq!(geometry.cx, 4_000_000);
    assert_eq!(geometry.cy, 1_000_000);

    // The `ftr`, idx-less shape: no `a:xfrm` of its own (geometry must be
    // absent, never fabricated), and `ph_idx` must be JSON `null` -- not a
    // fabricated `0`, which would collide with a real `idx="0"` placeholder.
    let ftr = *by_id
        .get(&expected_ftr_id)
        .expect("the ftr shape's own real ObjectId must be among the findings");
    assert_eq!(ftr.severity, Severity::Info);
    assert_eq!(ftr.slide, 1);
    assert_eq!(detail_str(ftr, "ph_type"), "ftr");
    assert_eq!(
        detail(ftr, "ph_idx"),
        &JsonValue::Null,
        "idx-less placeholder must serialize ph_idx as JSON null, not a fabricated 0"
    );
    assert!(!detail_bool(ftr, "layout_has_match"));
    assert!(
        ftr.geometry.is_none(),
        "no direct a:xfrm was authored on this shape"
    );
    assert!(ftr.hint.is_none());

    // The real title placeholder (cNvPr id=2) must still not appear among
    // the orphans -- proves the detector didn't just flag every
    // placeholder on the slide.
    let title_id = ObjectId::derive_shape(&expected_part, 2);
    assert!(
        !by_id.contains_key(&title_id),
        "the real, still-matching title placeholder must not be flagged"
    );

    // Not a blanket `report.summary` assertion: the two injected shapes
    // are also real, non-empty text runs, so unrelated detectors sharing
    // this same per-slide pass (contrast, in particular) may legitimately
    // emit their own findings for them -- this test's own contract is
    // `placeholder-orphan`'s behavior specifically, already fully pinned
    // above by the class-filtered `orphans` list.
}
