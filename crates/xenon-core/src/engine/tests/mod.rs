//! The engine's own tests, grouped by what they exercise. This file holds
//! what they share: fixtures and small helpers.

mod changeset;
mod effects_geometry;
mod gradient;
mod later_ops;
mod lift;
mod line_parity;
mod model_view;
mod notes_arrange;
mod opening;
mod picture_fill;
mod serialize;
mod shapes;
mod slide_lifecycle;
mod slide_ops;
mod slide_size;
mod style_lifecycle;
mod text_props;
mod transaction;
mod verify;
mod view_editor;
mod views_after_edit;
mod visibility_transitions;

use super::*;
use std::fs;
use std::path::PathBuf;

fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

fn open_real_fixture(name: &str) -> Engine {
    let bytes = fs::read(corpus_path(name)).expect("read fixture");
    // `bytes` must outlive the `Blob` used to build the `Engine`, but
    // `Engine::open` copies everything it needs out of the package
    // during `Package::open`, so a short-lived local `Vec` is fine.
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    Engine::open(&blobs, "{}").expect("open real fixture")
}

/// A tiny but REAL PNG, so what gets embedded is a file a decoder
/// would accept rather than a byte string standing in for one.
fn tiny_png() -> Vec<u8> {
    fn chunk(tag: &[u8], data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + 12);
        out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(0).to_be_bytes());
        let mut body = tag.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
        out
    }
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }
    // 1x1 truecolour, one uncompressed deflate block.
    let raw = [0u8, 255, 0, 0];
    let mut z = vec![0x78, 0x01, 0x01, 0x04, 0x00, 0xFB, 0xFF];
    z.extend_from_slice(&raw);
    let mut adler_a: u32 = 1;
    let mut adler_b: u32 = 0;
    for &byte in &raw {
        adler_a = (adler_a + u32::from(byte)) % 65521;
        adler_b = (adler_b + adler_a) % 65521;
    }
    z.extend_from_slice(&((adler_b << 16) | adler_a).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(&chunk(b"IHDR", &ihdr));
    png.extend_from_slice(&chunk(b"IDAT", &z));
    png.extend_from_slice(&chunk(b"IEND", b""));
    png
}

/// Base64 of [`tiny_png`], for composing the op.
fn tiny_png_base64() -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = tiny_png();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for slot in 0..4 {
            if slot <= chunk.len() {
                let index = ((n >> (18 - 6 * slot)) & 0x3F) as usize;
                out.push(char::from(ALPHABET[index]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// One part's raw bytes out of a package.
fn member_bytes(bytes: &[u8], part_name: &str) -> Vec<u8> {
    use xenon_opc::container::read_member_bytes;

    let limits = OpcLimits::default();
    let inventory = read_inventory(bytes, &limits).expect("read the package back");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .unwrap_or_else(|| panic!("{part_name} is in the package"));
    read_member_bytes(bytes, entry, &limits)
        .expect("decompress")
        .bytes
}

/// Three shapes of the engine's own making, at known places; the last
/// one rotated 45 degrees. Returns the engine and the ids in order.
fn three_arrangeable_shapes() -> (Engine, Vec<String>) {
    let mut engine = open_real_fixture("one-title.pptx");
    let add = |x: i64, y: i64, w: i64| {
        format!(
            r#"{{"add_shape":{{"slide":0,"kind":"rectangle","off_emu":{{"x":{x},"y":{y}}},"ext_emu":{{"cx":{w},"cy":1000000}}}}}}"#
        )
    };
    let result = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{},{},{}]}}"#,
            add(500_000, 2_000_000, 1_000_000),
            add(4_000_000, 2_600_000, 2_000_000),
            add(9_000_000, 1_500_000, 1_000_000)
        ))
        .expect("three shapes");
    let ids: Vec<String> = result
        .split("\"created\":\"")
        .skip(1)
        .map(|s| s[..32].to_string())
        .collect();
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{}","rot_60kdeg":2700000}}}}]}}"#,
            ids[2]
        ))
        .expect("rotate");
    (engine, ids)
}

fn off_of(engine: &mut Engine, id: &str) -> (i64, i64) {
    let view = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
        .expect("shape view");
    let num = |key: &str| -> i64 {
        let at = view.find(key).expect(key) + key.len();
        view[at..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '-')
            .collect::<String>()
            .parse()
            .expect("number")
    };
    (num("\"x\":"), num("\"y\":"))
}

/// `one-title.pptx` with its one shape given `fill_xml` as its fill
/// choice, spliced in as raw bytes.
///
/// Built by rewriting the package rather than by an engine op,
/// because the point of every caller is a fill this engine cannot
/// itself write.
fn fixture_with_shape_fill(fill_xml: &str) -> Engine {
    use xenon_opc::container::read_member_bytes;

    let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
    let limits = OpcLimits::default();
    let inventory = read_inventory(&original, &limits).expect("read inventory");

    let entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/ppt/slides/slide1.xml"))
        .expect("the slide is in the fixture");
    let slide = read_member_bytes(&original, entry, &limits).expect("decompress");
    let xml = String::from_utf8(slide.bytes).expect("UTF-8");

    // The fixture's shape carries a bare, self-closing `<p:spPr/>`, so
    // the fill goes in by expanding it -- which also puts the fill in
    // the only position `CT_ShapeProperties`'s sequence allows when
    // there is nothing else in there to sit after.
    let patched = xml.replacen("<p:spPr/>", &format!("<p:spPr>{fill_xml}</p:spPr>"), 1);
    assert_ne!(
        patched, xml,
        "the fixture should have a bare p:spPr to fill"
    );

    let bytes = rebuild_package_with_slide(&original, &inventory, &limits, &patched);
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    Engine::open(&blobs, "{}").expect("the patched fixture opens")
}

/// Rewrite a package with slide 1 replaced by `slide_xml`.
fn rebuild_package_with_slide(
    original: &[u8],
    inventory: &xenon_opc::container::PartInventory,
    limits: &OpcLimits,
    slide_xml: &str,
) -> Vec<u8> {
    use xenon_opc::container::read_member_raw_bytes;
    use xenon_opc::writer::{write_zip, RawMember};

    let mut members = Vec::with_capacity(inventory.members.len());
    for entry in &inventory.members {
        if entry.part_name().as_deref() == Some("/ppt/slides/slide1.xml") {
            members.push(xenon_opc::writer::compress_member(
                entry.name_raw.clone(),
                slide_xml.as_bytes(),
            ));
        } else {
            let raw = read_member_raw_bytes(original, entry, limits).expect("raw copy");
            members.push(RawMember {
                name: entry.name_raw.clone(),
                method: entry.method,
                crc32: entry.crc32,
                compressed: raw.bytes,
                uncompressed_size: entry.uncompressed_size,
            });
        }
    }
    write_zip(&members).expect("rebuild the package")
}

/// Mark each slide of the three-slide fixture with its own text, so
/// the slides can be told apart after they move.
///
/// The fixture's slides are all EMPTY, and three empty slides are
/// indistinguishable — a reorder test against them would pass whether
/// or not anything moved. (`add_title` is not usable here: that
/// fixture's layout carries no title placeholder.)
fn marked_three_slides() -> Engine {
    let mut engine = open_real_fixture("three-slides.pptx");
    for (slide, text) in [(0, "ALPHA"), (1, "BRAVO"), (2, "CHARLIE")] {
        let txn = format!(
            r#"{{"ops":[{{"add_shape":{{"slide":{slide},"kind":"rectangle",
                   "off_emu":{{"x":914400,"y":914400}},
                   "ext_emu":{{"cx":3657600,"cy":914400}},"text":"{text}"}}}}]}}"#
        );
        engine.apply_transaction(&txn).expect("mark the slide");
    }
    engine
}

/// Each slide's text, in presentation order — what the deck actually
/// reads like, rather than which parts happen to exist.
fn slide_texts(engine: &mut Engine) -> Vec<String> {
    let mut out = Vec::new();
    for index in 0..engine.slide_count() {
        let query = format!(r#"{{"kind":"slide","index":{index}}}"#);
        let view = engine.model_view(&query).expect("slide view");
        // The shape ids are enough to fetch each shape's text, but the
        // marker text is simpler to read straight out of the part.
        let part = view
            .split(r#""part_name":""#)
            .nth(1)
            .and_then(|t| t.split('"').next())
            .expect("a part name")
            .to_string();
        out.push(part);
    }
    out
}

/// One part's decompressed text, for the assertions above.
fn part_text(bytes: &[u8], part_name: &str) -> String {
    use xenon_opc::container::read_member_bytes;

    let limits = OpcLimits::default();
    let inventory = read_inventory(bytes, &limits).expect("read the package back");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .unwrap_or_else(|| panic!("{part_name} is in the package"));
    let member = read_member_bytes(bytes, entry, &limits).expect("decompress");
    String::from_utf8(member.bytes).expect("UTF-8")
}

/// The first shape id on the slide at `index`, in presentation order.
fn first_shape_id(engine: &mut Engine, index: u32) -> String {
    let query = format!(r#"{{"kind":"slide","index":{index}}}"#);
    let view = engine.model_view(&query).expect("slide view");
    let key = r#""object_id":""#;
    let from = view.rfind(key).expect("a shape on this slide") + key.len();
    let len = view[from..].find('"').expect("a closed string");
    view[from..from + len].to_string()
}

/// The edited slide's XML, straight out of the engine's own
/// serialization — the only way to check what an op actually wrote,
/// rather than what it reported.
fn slide_one_xml(engine: &mut Engine) -> String {
    use xenon_opc::container::read_member_bytes;

    // `serialize` hands back the bytes AND its own loss summary; only
    // the bytes matter here.
    let (bytes, _loss) = engine.serialize().expect("serialize the edited package");
    let limits = OpcLimits::default();
    let inventory = read_inventory(&bytes, &limits).expect("read the package back");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/ppt/slides/slide1.xml"))
        .expect("the edited slide is in the package");
    let member = read_member_bytes(&bytes, entry, &limits).expect("decompress the slide");
    String::from_utf8(member.bytes).expect("slide XML is UTF-8")
}

/// A hand-built [`xenon_verify::report::Report`] carrying one
/// diagnostic of every [`xenon_verify::diagnostic::Severity`], on three
/// different `slide` numbers (`0` = document-level, `1`, `2`) and two
/// different classes — real production types, assembled the same way
/// [`Engine::verify`] itself would, and installed directly on
/// `last_report` (this module can reach that private field because
/// `tests` is `engine`'s own child module).
///
/// **Why hand-built rather than a real `verify()` call, here
/// specifically.** [`crate::verify::verify_package_cancellable`]'s only
/// detector, `off-slide`, only ever emits `DiagnosticClass::OffSlide` at
/// `Severity::Error` (`xenon_verify::off_slide`'s own detector body) —
/// there is no real corpus fixture or injected defect that could put a
/// `Warning` or `Info` diagnostic into a genuine report today. The
/// `min_severity` *narrowing* case (a floor that actually excludes a
/// less-severe record) is real production logic
/// (`Engine::model_view_diagnostics`'s own filter chain) that this
/// workspace's current detector set cannot exercise end-to-end; this
/// fixture exercises that exact code path with real, correctly-shaped
/// domain objects instead of leaving it unpinned.
/// `crates/xenon-core/tests/model_view_diagnostics_e2e.rs` covers the
/// slide/class filters (and the `min_severity`-does-not-drop-a-real-
/// error case) against a genuine `verify()` call on a real corpus
/// fixture; this fixture is this crate's complement for the one
/// dimension that requires severities the real pipeline cannot yet
/// produce.
fn engine_with_synthetic_diagnostics_of_every_severity() -> Engine {
    use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, ObjectId, Severity};
    use xenon_verify::report::{DeterminismEnvelope, DocumentInfo, OracleSection, Oracles, Report};

    let mut engine = open_real_fixture("three-slides.pptx");
    let mut report = Report::new(
        "xenon-test".to_string(),
        DeterminismEnvelope {
            engine: "xenon-test".to_string(),
            fontset_fp: "test".to_string(),
            coverage_version: "0.1".to_string(),
            tolerances_version: "0.1".to_string(),
        },
        DocumentInfo {
            slide_count: 3,
            kind: "pptx",
            sha256: "unset".to_string(),
        },
        Oracles {
            semantic: OracleSection::not_run("test fixture"),
            geometry: OracleSection::not_run("test fixture"),
            perceptual: OracleSection::not_run("test fixture"),
        },
    );
    report.set_diagnostics(vec![
        Diagnostic::new(
            DiagnosticClass::OffSlide,
            Severity::Error,
            1,
            ObjectId::from_key("shape-error-slide1"),
            None,
            "an error on slide 1",
        ),
        Diagnostic::new(
            DiagnosticClass::Overflow,
            Severity::Warning,
            2,
            ObjectId::from_key("shape-warning-slide2"),
            None,
            "a warning on slide 2",
        ),
        Diagnostic::new(
            DiagnosticClass::FontSubstitution,
            Severity::Info,
            0,
            ObjectId::from_key("doc-level-info"),
            None,
            "a document-level info finding",
        ),
    ]);
    engine.last_report = Some(report);
    engine
}

/// PowerPoint's own "On-screen Show (16:10)" page setup, in EMU. Chosen
/// over the more obvious 4:3 (9144000 x 6858000) precisely because
/// *both* components differ from
/// [`crate::presentation::DEFAULT_SLIDE_W_EMU`]/`DEFAULT_SLIDE_H_EMU`
/// (4:3 shares the default's `cy`, so half of a fallback-instead-of-read
/// bug would slip through unnoticed).
const PERTURBED_SLDSZ: (i64, i64) = (9_144_000, 5_715_000);

/// Real container round-trip that replaces exactly one member's bytes,
/// carrying every other member through as an untouched raw copy
/// (original method/CRC/compressed bytes) — the same real IO-A5/IO-A7
/// reader+writer machinery, and the same
/// don't-recompress-clean-parts discipline (IO-REQ-6/7), that
/// `crates/xenon-core/tests/verify_document_e2e.rs`'s own
/// `with_replaced_member` helper already uses to derive a perturbed
/// deck from a governed corpus fixture rather than checking a new
/// fixture into `corpus/` (SPEC-20 territory this crate must not own).
fn with_replaced_member(original: &[u8], target_name: &str, new_bytes: Vec<u8>) -> Vec<u8> {
    use xenon_opc::container::{read_inventory, read_member_raw_bytes};
    use xenon_opc::writer::{compress_member, write_zip, RawMember};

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

/// `three-slides.pptx`'s real bytes with its `ppt/presentation.xml`
/// re-authored to declare [`PERTURBED_SLDSZ`] instead of the 16:9
/// default. Everything else in the archive — content types, rels,
/// every slide/layout/master/theme part — is carried through
/// byte-identically, so `p:sldSz` is provably the only difference.
fn three_slides_with_perturbed_slide_size() -> Vec<u8> {
    use xenon_opc::container::{read_inventory, read_member_bytes};

    let original = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
    let limits = OpcLimits::default();
    let inventory = read_inventory(&original, &limits).expect("read inventory");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw == b"ppt/presentation.xml")
        .expect("three-slides.pptx has a ppt/presentation.xml member");
    let xml = String::from_utf8(
        read_member_bytes(&original, entry, &limits)
            .expect("decode the real presentation.xml")
            .bytes,
    )
    .expect("presentation.xml is UTF-8");

    let authored = r#"<p:sldSz cx="12192000" cy="6858000"/>"#;
    assert_eq!(
        xml.matches(authored).count(),
        1,
        "expected exactly one authored p:sldSz to rewrite in: {xml}"
    );
    let (cx, cy) = PERTURBED_SLDSZ;
    let rewritten = xml.replacen(authored, &format!(r#"<p:sldSz cx="{cx}" cy="{cy}"/>"#), 1);
    assert_ne!(rewritten, xml, "the rewrite must actually change the bytes");

    with_replaced_member(&original, "ppt/presentation.xml", rewritten.into_bytes())
}

/// Every checked-in `corpus/00_smoke` package. The same four
/// `crates/xenon-opc/tests/roundtrip_write.rs` uses one layer down —
/// deliberately the identical set, so a fixture that stops round-
/// tripping fails at both layers and the difference between "the
/// writer broke" and "the Engine wiring broke" is visible from which
/// suites go red.
const SMOKE_FIXTURES: [&str; 4] = ["ascii-text", "minimal", "one-title", "three-slides"];

fn smoke_fixture_bytes(name: &str) -> Vec<u8> {
    let path = corpus_path(&format!("{name}.pptx"));
    fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn open_bytes(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("open document bytes")
}

/// Byte comparison that fails with the first differing offset and both
/// lengths instead of dumping two multi-kilobyte `Vec<u8>` literals
/// into the test log (what a bare `assert_eq!` on these would do).
fn assert_byte_identical(label: &str, got: &[u8], want: &[u8]) {
    if got == want {
        return;
    }
    let first_diff = (0..got.len().min(want.len())).find(|&i| got[i] != want[i]);
    panic!(
        "{label}: not byte-identical (got {} bytes, want {} bytes, first differing \
             offset {first_diff:?})",
        got.len(),
        want.len()
    );
}

/// `corpus/00_smoke/one-title.pptx` slide 1's own real title shape
/// (`p:cNvPr id="2"`, read out of `tools/fixture-src/00_smoke/
/// one-title/ppt/slides/slide1.xml`), holding one paragraph's one run.
const ONE_TITLE_SHAPE_CNVPR_ID: u32 = 2;

const SLIDE1_PART: &str = "/ppt/slides/slide1.xml";

fn one_title_shape() -> ObjectId {
    ObjectId::derive_shape(SLIDE1_PART, ONE_TITLE_SHAPE_CNVPR_ID)
}

fn touch_rows(cs: &ChangeSet) -> Vec<(&str, Option<&str>)> {
    cs.touches()
        .iter()
        .map(|t| (t.part.as_str(), t.node_path.as_deref()))
        .collect()
}
