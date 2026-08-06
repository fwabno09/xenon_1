//! Real-file end-to-end proof for this session's run-list-structural
//! primitives, `xenon_model::edit::{insert_run_and_reserialize,
//! delete_run_and_reserialize}` -- the sibling-insertion/removal
//! counterpart of `set_run_text_and_reserialize`, which only ever REPLACES
//! an EXISTING run's own text and can neither grow nor shrink a
//! paragraph's own run count.
//!
//! Deliberately a **standalone file** (not an addition to
//! `crates/xenon-core/tests/edit_e2e.rs`): this repo is under heavy
//! concurrent multi-agent development as of this slice, and that file
//! (like `crates/xenon-model/{src/edit.rs,src/emit.rs,tests/edit.rs}`)
//! carries unrelated, independently in-flight changes — the same
//! "standalone file, no shared `tests/common` module, cannot collide"
//! posture `crates/xenon-model/tests/edit_xfrm_attr_overwrite.rs` already
//! established as this repo's own precedent for exactly this situation.
//!
//! Uses `corpus/00_smoke/ascii-text.pptx` (the formal, synthetic,
//! Apache-2.0, manifest-tracked fixture set — always present, unlike
//! `Test_Examples/`, so these tests never need a graceful skip). Its own
//! `p:cNvPr id="2"` shape has exactly one run ("The quick brown fox jumps
//! over the lazy dog 0123456789.") followed by a real, authored
//! `<a:endParaRPr lang="en-US"/>` — hand-verified against the fixture's
//! raw `ppt/slides/slide1.xml` before writing this file, not assumed. This
//! is, in fact, the single most informative real fixture available for
//! this task: `corpus/00_smoke` has no pre-existing MULTI-run paragraph
//! anywhere (confirmed by a grep across every part of every `00_smoke`
//! fixture before writing this file — every real paragraph there has
//! either zero or exactly one run), so every test below exercises
//! INSERT/DELETE against this exact one-run-plus-trailing-`a:endParaRPr`
//! shape — precisely the shape that most directly stresses
//! `xenon_model::emit::emit_paragraph_with_appended_run`'s own
//! trailing-bag-content placement fix (see that function's own doc
//! comment): appending a second run after the only existing one must not
//! sandwich `a:endParaRPr` between them.
//!
//! Every test proves its own edit through the same two independent,
//! completely unmodified, real engine read paths every other test in
//! this crate's own `edit_e2e.rs` sibling uses:
//!
//! (a) `Package::open` + `lift_part` + `xenon_core::text::
//!     resolve_slide_text_runs` — the model-level text resolver (already
//!     one-`ResolvedTextRun`-per-run, "no run silently dropped", that
//!     module's own doc comment);
//! (b) `xenon_core::render::render_slide_png_with_theme` — a real render,
//!     pixel evidence that the inserted/deleted run's own text actually
//!     painted (or stopped painting).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::render_slide_png_with_theme;
use xenon_core::text::resolve_slide_text_runs;
use xenon_core::theme::{ClrMap, ColorScheme};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::edit::{delete_run_and_reserialize, insert_run_and_reserialize};
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// `corpus/00_smoke/{name}` -- same helper shape `edit_e2e.rs`'s own
/// `corpus_pptx` already establishes, duplicated here rather than shared
/// (this file's own doc comment: no `tests/common` module).
fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(repo_root().join("corpus").join("00_smoke").join(name))
        .unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

fn open_package(bytes: &[u8]) -> Package {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens")
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let width = info.width;
    let height = info.height;
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

fn count_non_background_pixels(pixels: &[u8], background: (u8, u8, u8)) -> usize {
    pixels
        .chunks_exact(4)
        .filter(|p| (p[0], p[1], p[2]) != background)
        .count()
}

const PART: &str = "/ppt/slides/slide1.xml";
const TARGET_CNVPR_ID: u32 = 2;
const TARGET_PARAGRAPH: u32 = 0;

fn resolved_run_texts(pptx_bytes: &[u8], shape_id: ObjectId) -> Vec<String> {
    let package = open_package(pptx_bytes);
    let part = package.part(PART).expect("slide1 part present");
    let tree = xenon_xml::rawtree::RawTree::parse(part.bytes(), &XmlLimits::default())
        .expect("slide1 parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, PART, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    let mut runs: Vec<_> =
        resolve_slide_text_runs(&lifted.tree, &ClrMap::default(), &ColorScheme::default())
            .into_iter()
            .filter(|r| r.shape_id == shape_id && r.paragraph_index == TARGET_PARAGRAPH)
            .collect();
    runs.sort_by_key(|r| r.run_index);
    runs.into_iter().map(|r| r.text).collect()
}

fn part_xml(pptx_bytes: &[u8]) -> String {
    let package = open_package(pptx_bytes);
    String::from_utf8_lossy(package.part(PART).expect("part present").bytes()).into_owned()
}

/// **The critical regression case, on a real, PowerPoint-shaped file.**
/// See this file's own doc comment for why `ascii-text.pptx`'s own
/// one-run-plus-`a:endParaRPr` shape is the most informative real fixture
/// available for this: appending a fresh SECOND run after the only
/// existing one must not sandwich `a:endParaRPr` between them
/// (`xenon_model::emit::emit_paragraph_with_appended_run`'s own
/// trailing-bag-content fix).
#[test]
fn real_file_insert_run_appends_after_the_last_run_and_renders_the_change() {
    let original = corpus_pptx("ascii-text.pptx");
    let shape_id = ObjectId::derive_shape(PART, TARGET_CNVPR_ID);

    // Fixture precondition, checked live.
    let before_texts = resolved_run_texts(&original, shape_id);
    assert_eq!(
        before_texts,
        vec!["The quick brown fox jumps over the lazy dog 0123456789."],
        "fixture precondition: exactly one run"
    );
    let before_xml = part_xml(&original);
    assert!(
        before_xml.contains("<a:endParaRPr"),
        "fixture precondition: a trailing a:endParaRPr is really authored"
    );

    let original_render = render_slide_png_with_theme(&original, PART, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);
    let background = (original_pixels[0], original_pixels[1], original_pixels[2]);
    let original_ink = count_non_background_pixels(&original_pixels, background);

    const NEW_RUN_TEXT: &str = " ADDED BY insert_run_and_reserialize";
    let edited = insert_run_and_reserialize(
        &original,
        PART,
        shape_id,
        TARGET_PARAGRAPH,
        1, // append: at_run_index == the paragraph's own runs.len()
        NEW_RUN_TEXT.to_string(),
    )
    .unwrap_or_else(|e| panic!("insert must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    let after_texts = resolved_run_texts(&edited, shape_id);
    assert_eq!(
        after_texts,
        vec![
            "The quick brown fox jumps over the lazy dog 0123456789.".to_string(),
            NEW_RUN_TEXT.to_string(),
        ],
        "resolve_slide_text_runs must report both the original AND the newly-inserted run, in \
         order -- no run silently dropped"
    );

    // The structural safety net this whole primitive exists for: a:endParaRPr
    // must still be the LAST child of a:p, strictly after the new run.
    let edited_xml = part_xml(&edited);
    let new_run_pos = edited_xml
        .find("ADDED BY insert_run_and_reserialize")
        .expect("new run text present in the re-emitted XML");
    let end_para_rpr_pos = edited_xml
        .find("<a:endParaRPr")
        .expect("a:endParaRPr must still be present, not dropped");
    assert!(
        new_run_pos < end_para_rpr_pos,
        "REGRESSION: the newly-appended run landed AFTER a:endParaRPr -- ECMA-376 \
         CT_TextParagraph-invalid (endParaRPr, when present, must be the paragraph's own \
         trailing child) -- got XML: {edited_xml}"
    );
    assert!(
        !edited_xml[end_para_rpr_pos..].contains("<a:r>"),
        "no a:r may appear after a:endParaRPr -- got XML: {edited_xml}"
    );

    // -------------------------------------------------------- proof (b)
    let edited_render = render_slide_png_with_theme(&edited, PART, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("edited render must succeed: {e}"));
    let (edited_w, edited_h, edited_pixels) = decode_png(&edited_render);
    assert_eq!(
        (edited_w, edited_h),
        (orig_w, orig_h),
        "inserting a run must not change the rendered slide's own pixel dimensions"
    );
    let edited_ink = count_non_background_pixels(&edited_pixels, background);
    assert!(
        edited_ink > original_ink,
        "expected MORE painted ink after appending visible text; before={original_ink} \
         after={edited_ink}"
    );
    assert_ne!(
        original_pixels, edited_pixels,
        "the rendered pixels must actually change after inserting a run"
    );
}

/// Deleting a paragraph's own LAST remaining run is legal (ECMA-376
/// `CT_TextParagraph`'s own `(EG_TextRun)*`, `minOccurs="0"`) — proved on
/// the same real fixture, both that the run's own text genuinely stops
/// resolving/rendering, and that `a:endParaRPr` survives.
#[test]
fn real_file_delete_run_removes_the_only_run_and_renders_the_change() {
    let original = corpus_pptx("ascii-text.pptx");
    let shape_id = ObjectId::derive_shape(PART, TARGET_CNVPR_ID);

    let original_render = render_slide_png_with_theme(&original, PART, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let (orig_w, orig_h, original_pixels) = decode_png(&original_render);
    let background = (original_pixels[0], original_pixels[1], original_pixels[2]);
    let original_ink = count_non_background_pixels(&original_pixels, background);
    assert!(
        original_ink > 0,
        "fixture precondition: real text really paints ink"
    );

    let edited = delete_run_and_reserialize(&original, PART, shape_id, TARGET_PARAGRAPH, 0)
        .unwrap_or_else(|e| panic!("delete must succeed: {e}"));

    // -------------------------------------------------------- proof (a)
    let after_texts = resolved_run_texts(&edited, shape_id);
    assert!(
        after_texts.is_empty(),
        "resolve_slide_text_runs must report zero runs for this shape/paragraph after deleting \
         the only one"
    );
    let edited_xml = part_xml(&edited);
    assert!(
        edited_xml.contains("<a:endParaRPr"),
        "a:endParaRPr must survive deleting the paragraph's own only run -- got XML: {edited_xml}"
    );
    assert!(
        !edited_xml.contains("The quick brown fox"),
        "the deleted run's own text must genuinely be gone -- got XML: {edited_xml}"
    );

    // -------------------------------------------------------- proof (b)
    let edited_render = render_slide_png_with_theme(&edited, PART, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("edited render must succeed: {e}"));
    let (edited_w, edited_h, edited_pixels) = decode_png(&edited_render);
    assert_eq!((edited_w, edited_h), (orig_w, orig_h));
    let edited_ink = count_non_background_pixels(&edited_pixels, background);
    assert!(
        edited_ink < original_ink,
        "expected LESS painted ink after deleting the only run's own text; \
         before={original_ink} after={edited_ink}"
    );
}

/// Composability/round-trip proof: insert a run, then delete that exact
/// run back out -- the re-emitted part must render BYTE-IDENTICALLY to
/// the untouched original (not merely "close"), the strongest evidence
/// available that neither primitive silently perturbs anything beyond its
/// own stated target.
#[test]
fn real_file_insert_then_delete_the_same_run_renders_byte_identically_to_the_original() {
    let original = corpus_pptx("ascii-text.pptx");
    let shape_id = ObjectId::derive_shape(PART, TARGET_CNVPR_ID);

    let inserted = insert_run_and_reserialize(
        &original,
        PART,
        shape_id,
        TARGET_PARAGRAPH,
        1,
        "temporary".to_string(),
    )
    .unwrap_or_else(|e| panic!("insert must succeed: {e}"));
    let round_tripped = delete_run_and_reserialize(&inserted, PART, shape_id, TARGET_PARAGRAPH, 1)
        .unwrap_or_else(|e| panic!("delete must succeed: {e}"));

    assert_eq!(
        resolved_run_texts(&round_tripped, shape_id),
        resolved_run_texts(&original, shape_id),
    );

    let original_render = render_slide_png_with_theme(&original, PART, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("original render must succeed: {e}"));
    let round_tripped_render = render_slide_png_with_theme(&round_tripped, PART, SCALE_FX_ONE)
        .unwrap_or_else(|e| panic!("round-tripped render must succeed: {e}"));
    assert_eq!(
        original_render, round_tripped_render,
        "insert-then-delete-the-same-run must render byte-for-byte identically to the \
         untouched original"
    );
}
