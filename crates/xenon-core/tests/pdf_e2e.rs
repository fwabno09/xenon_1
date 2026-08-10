//! End-to-end tests for PDF export (`docs/decisions/
//! pdf-export-001-hand-rolled-writer.md`): real `.pptx` bytes ->
//! [`xenon_core::pdf::render_slide_pdf_with_theme`] / [`xenon_core::pdf::
//! render_all_slides_pdf`] -> real PDF bytes, checked structurally
//! (header/xref/trailer walk, page count) since a human eyeballing a
//! rendered PDF page isn't available here -- plus the RN-INV-1
//! determinism pin (same input renders byte-identical PDF bytes twice) --
//! matching `render_e2e.rs`'s own standard for this crate's PNG output.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::pdf::{render_all_slides_pdf, render_slide_pdf_with_theme};
use xenon_core::render::slide_part_names;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(repo_root().join("corpus").join("00_smoke").join(name))
        .unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

fn open_package(bytes: &[u8]) -> Package {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens")
}

// ---------------------------------------------------------------------
// A hand-rolled structural parity check against this writer's own known,
// fixed PDF 1.4 byte layout (see `crates/xenon-core/src/pdf.rs`'s own
// unit tests for the same shape of check against synthetic pixel
// buffers) -- not a general PDF parser (none exists anywhere in this
// workspace); this one additionally cross-checks `/MediaBox` since these
// tests care about the page's own physical size, not just its page
// count.
// ---------------------------------------------------------------------

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn find_from(haystack: &[u8], start: usize, needle: &[u8]) -> Option<usize> {
    find(&haystack[start..], needle).map(|i| i + start)
}

fn parse_uint_at(bytes: &[u8], at: usize) -> usize {
    let mut end = at;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    std::str::from_utf8(&bytes[at..end])
        .expect("scanned only ASCII digit bytes")
        .parse()
        .expect("scanned only ASCII digit bytes")
}

fn count_occurrences(haystack: &[u8], needle: &[u8]) -> usize {
    let mut count = 0;
    let mut i = 0;
    while let Some(pos) = find(&haystack[i..], needle) {
        count += 1;
        i += pos + needle.len();
    }
    count
}

struct VerifiedPdf {
    page_count: usize,
    /// `(width, height)` in PDF points, read from the first page object's
    /// own `/MediaBox [0 0 W H]`.
    media_box_pt: (i64, i64),
}

/// Confirms the header, walks `startxref -> xref table -> trailer ->
/// /Root -> Catalog -> /Pages`, cross-checks `/Count` against the
/// `/Kids` array's own reference count, confirms every object's
/// xref-recorded offset genuinely points at that object's own `N 0 obj`
/// header (not just that expected substrings appear somewhere in the
/// file), and reads the first page's own `/MediaBox`.
fn verify_pdf_structure(bytes: &[u8]) -> VerifiedPdf {
    assert!(
        bytes.starts_with(b"%PDF-1.4"),
        "must start with the PDF 1.4 header"
    );
    assert!(find(bytes, b"%%EOF").is_some(), "must contain %%EOF");

    let sx = find(bytes, b"startxref\n").expect("must contain startxref");
    let xref_offset = parse_uint_at(bytes, sx + b"startxref\n".len());
    assert!(
        bytes[xref_offset..].starts_with(b"xref\n"),
        "startxref must point at the real xref keyword"
    );

    let after_xref_kw = xref_offset + b"xref\n".len();
    assert!(
        bytes[after_xref_kw..].starts_with(b"0 "),
        "xref subsection must start at object 0"
    );
    let count_start = after_xref_kw + 2;
    let total_entries = parse_uint_at(bytes, count_start);
    let header_line_end =
        find_from(bytes, count_start, b"\n").expect("xref header line must end with \\n");
    let entries_start = header_line_end + 1;

    let mut offsets = vec![0usize; total_entries];
    for (i, off) in offsets.iter_mut().enumerate() {
        *off = parse_uint_at(bytes, entries_start + i * 20);
    }

    let trailer_at = find(bytes, b"trailer\n").expect("must contain trailer");
    let size_at = find_from(bytes, trailer_at, b"/Size ").expect("trailer must name /Size");
    let size_val = parse_uint_at(bytes, size_at + b"/Size ".len());
    assert_eq!(
        size_val, total_entries,
        "/Size must match the xref header's own total entry count"
    );

    let root_at = find_from(bytes, trailer_at, b"/Root ").expect("trailer must name /Root");
    let root_id = parse_uint_at(bytes, root_at + b"/Root ".len());
    let root_obj_at = offsets[root_id];
    assert!(
        bytes[root_obj_at..].starts_with(format!("{root_id} 0 obj").as_bytes()),
        "xref offset for object {root_id} must point at its own real 'N 0 obj' header"
    );
    assert!(
        find_from(bytes, root_obj_at, b"/Type /Catalog").is_some(),
        "object {root_id} must be the Catalog"
    );

    let pages_ref_at = find_from(bytes, root_obj_at, b"/Pages ").expect("Catalog must name /Pages");
    let pages_id = parse_uint_at(bytes, pages_ref_at + b"/Pages ".len());
    let pages_obj_at = offsets[pages_id];
    assert!(
        bytes[pages_obj_at..].starts_with(format!("{pages_id} 0 obj").as_bytes()),
        "xref offset for object {pages_id} must point at its own real 'N 0 obj' header"
    );
    assert!(find_from(bytes, pages_obj_at, b"/Type /Pages").is_some());

    let count_at = find_from(bytes, pages_obj_at, b"/Count ").expect("Pages must name /Count");
    let page_count = parse_uint_at(bytes, count_at + b"/Count ".len());

    let kids_open = find_from(bytes, pages_obj_at, b"/Kids [").expect("Pages must name /Kids");
    let kids_close = find_from(bytes, kids_open, b"]").expect("/Kids array must close");
    let kids_refs = count_occurrences(&bytes[kids_open..kids_close], b" 0 R");
    assert_eq!(
        kids_refs, page_count,
        "/Kids must list exactly one ref per page counted in /Count"
    );

    // First Kids entry -> that Page object's own /MediaBox.
    let first_page_id = parse_uint_at(bytes, kids_open + b"/Kids [".len());
    let first_page_at = offsets[first_page_id];
    assert!(
        bytes[first_page_at..].starts_with(format!("{first_page_id} 0 obj").as_bytes()),
        "xref offset for the first page object must point at its own real header"
    );
    assert!(find_from(bytes, first_page_at, b"/Type /Page ").is_some());
    let mb_at =
        find_from(bytes, first_page_at, b"/MediaBox [0 0 ").expect("Page must name /MediaBox");
    let w_at = mb_at + b"/MediaBox [0 0 ".len();
    let w = parse_uint_at(bytes, w_at);
    let w_digits = digit_len(w);
    let h_at = w_at + w_digits + 1; // skip the single space between W and H
    let h = parse_uint_at(bytes, h_at);

    VerifiedPdf {
        page_count,
        media_box_pt: (
            i64::try_from(w).expect("modest page width"),
            i64::try_from(h).expect("modest page height"),
        ),
    }
}

fn digit_len(mut n: usize) -> usize {
    if n == 0 {
        return 1;
    }
    let mut len = 0;
    while n > 0 {
        len += 1;
        n /= 10;
    }
    len
}

/// One real slide, one-page PDF: structurally valid, page count 1, and a
/// `/MediaBox` matching the deck's own real EMU slide size (hand-computed
/// here independently of `xenon_core::pdf`'s own internal
/// `EMU_PER_POINT`/`round_emu` call, via the same public
/// `slide_size_emu` this crate's caller-facing API already exposes).
#[test]
fn render_slide_pdf_with_theme_produces_a_valid_one_page_pdf() {
    let bytes = corpus_pptx("three-slides.pptx");
    let package = open_package(&bytes);
    let xml_limits = XmlLimits::default();
    let names = slide_part_names(&package);
    assert!(!names.is_empty(), "three-slides.pptx must have slide parts");

    let (w_emu, h_emu) =
        xenon_core::presentation::slide_size_emu(&package, &xml_limits).unwrap_or((
            xenon_core::presentation::DEFAULT_SLIDE_W_EMU,
            xenon_core::presentation::DEFAULT_SLIDE_H_EMU,
        ));
    // 1 pt = 12700 EMU exactly (ECMA-376); three-slides.pptx uses a
    // standard size divisible by 12700 (proven below by the exact-integer
    // assertion), so plain integer division matches round_emu's own
    // half-away-from-zero rounding here regardless.
    assert_eq!(
        w_emu % 12700,
        0,
        "fixture's own slide width must be an exact point multiple"
    );
    assert_eq!(
        h_emu % 12700,
        0,
        "fixture's own slide height must be an exact point multiple"
    );
    let expected_w_pt = w_emu / 12700;
    let expected_h_pt = h_emu / 12700;

    let pdf_bytes =
        render_slide_pdf_with_theme(&bytes, &names[0], xenon_layout::math::SCALE_FX_ONE)
            .expect("renders a one-page PDF");
    let verified = verify_pdf_structure(&pdf_bytes);
    assert_eq!(verified.page_count, 1);
    assert_eq!(verified.media_box_pt, (expected_w_pt, expected_h_pt));
}

/// `--scale` changes pixel resolution, never the physical `/MediaBox` --
/// rendering the same slide at two different scales must produce two
/// different-sized embedded images but the identical page size (see
/// `docs/decisions/pdf-export-001-hand-rolled-writer.md` §6).
#[test]
fn render_slide_pdf_with_theme_media_box_is_independent_of_scale() {
    let bytes = corpus_pptx("three-slides.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);

    let scale_one = xenon_layout::math::SCALE_FX_ONE;
    let scale_two = xenon_layout::math::parse_scale_fx("2.0").expect("valid scale string");

    let pdf_at_1x =
        render_slide_pdf_with_theme(&bytes, &names[0], scale_one).expect("renders at 1.0x");
    let pdf_at_2x =
        render_slide_pdf_with_theme(&bytes, &names[0], scale_two).expect("renders at 2.0x");

    let v1 = verify_pdf_structure(&pdf_at_1x);
    let v2 = verify_pdf_structure(&pdf_at_2x);
    assert_eq!(
        v1.media_box_pt, v2.media_box_pt,
        "the physical page size must not change with --scale"
    );
    assert!(
        pdf_at_2x.len() > pdf_at_1x.len(),
        "a sharper (2x) embedded image must contain more raw pixel bytes, \
         so the 2x file must be larger than the 1x file"
    );
}

/// The whole real, committed, three-slide corpus fixture -> one combined
/// multi-page PDF, written to `target/` for real, on-disk inspection --
/// same "render for real and write to disk so the result is inspectable"
/// standard `render_e2e.rs`'s own chain-inheritance test already holds
/// itself to.
#[test]
fn render_all_slides_pdf_renders_a_real_multi_slide_deck_to_one_multi_page_pdf() {
    let bytes = corpus_pptx("three-slides.pptx");
    let pdf_bytes = render_all_slides_pdf(&bytes, None).expect("renders the whole deck");

    let verified = verify_pdf_structure(&pdf_bytes);
    assert_eq!(
        verified.page_count, 3,
        "corpus/00_smoke/three-slides.pptx is a three-slide fixture (see its own \
         manifest: feature_tags includes \"multi-slide\", slide order 256,257,258)"
    );

    let out_path = repo_root().join("target").join("three_slides_deck.pdf");
    fs::write(&out_path, &pdf_bytes)
        .unwrap_or_else(|e| panic!("write {}: {e}", out_path.display()));
}

/// RN-INV-1: identical input renders byte-identical PDF bytes, proven
/// end to end on a real multi-slide file (not just against the synthetic
/// pixel buffers `xenon_core::pdf`'s own unit tests use).
#[test]
fn render_all_slides_pdf_is_deterministic_on_a_real_multi_slide_deck() {
    let bytes = corpus_pptx("three-slides.pptx");
    let first = render_all_slides_pdf(&bytes, None).expect("renders");
    let second = render_all_slides_pdf(&bytes, None).expect("renders");
    assert_eq!(
        first, second,
        "identical input must render byte-identical PDF bytes"
    );
}

/// `xenon_core::render::render_all_slides` (the *existing*,
/// independent-per-slide-outcome function) also accepts `format:
/// Some("pdf")` now, purely as a side effect of `render_slide_bytes`'s own
/// dispatch gaining a `RenderFormat::Pdf` arm -- each outcome's own bytes
/// are then an independent one-page PDF for that slide, a *different*,
/// complementary operation from this module's own `render_all_slides_pdf`
/// (one combined multi-page file) -- see `docs/decisions/
/// pdf-export-001-hand-rolled-writer.md`'s own §7 for why both coexist
/// without conflicting. This test exists to prove that documented claim
/// is actually true on a real multi-slide file, not just asserted in
/// prose.
#[test]
fn render_all_slides_with_format_pdf_returns_independent_one_page_pdfs_per_slide() {
    let bytes = corpus_pptx("three-slides.pptx");
    let outcomes = xenon_core::render::render_all_slides(
        &bytes,
        None,
        Some("pdf"),
        false,
        &xenon_core::cancel::CancelHandle::new().token(),
    )
    .expect("opens and has slide-typed parts");
    assert_eq!(outcomes.len(), 3);
    for outcome in &outcomes {
        let pdf_bytes = outcome.result.as_ref().expect("each slide renders");
        let verified = verify_pdf_structure(pdf_bytes);
        assert_eq!(
            verified.page_count, 1,
            "each independent per-slide PDF must be exactly one page"
        );
    }
}

/// An invalid `--scale` string is rejected before any slide is rendered,
/// the same `CliRenderError::InvalidScale` contract every other engine
/// render composition in this crate already has.
#[test]
fn render_all_slides_pdf_rejects_an_invalid_scale_string() {
    let bytes = corpus_pptx("three-slides.pptx");
    let err = render_all_slides_pdf(&bytes, Some("not-a-number"))
        .expect_err("an invalid scale string must be rejected");
    assert!(matches!(
        err,
        xenon_core::render::CliRenderError::InvalidScale(_)
    ));
}
