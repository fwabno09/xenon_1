//! PDF export: wraps each of a deck's already-rendered slide rasters as a
//! full-page image on its own PDF page — one combined multi-page file for
//! a whole deck ([`render_all_slides_pdf`]), or a single one-page PDF for
//! one slide ([`render_slide_pdf_with_theme`], wired into
//! [`crate::render::RenderFormat::Pdf`]'s dispatch arm). Not yet named by
//! any spec text with its own requirement ID (SPEC-05 only notes
//! rendering out to "a vector/PDF backend" as something "design must not
//! preclude" — no algorithm, no REQ ID, no owner; `docs/decisions/
//! pdf-import-request.md` records that gap for the *import* direction, the
//! *export* direction's own gap is the same kind of thing) — same
//! "recorded here, spec catches up later" posture `RenderFormat`'s own
//! doc comment already takes for `--format`.
//!
//! See `docs/decisions/pdf-export-001-hand-rolled-writer.md` for:
//! - the hand-rolled-vs-vendored-crate decision (hand-roll; no new
//!   dependency at all this round) and why,
//! - the RN-INV-1 determinism analysis this module's own byte layout
//!   satisfies (fixed sequential object numbering, no `/Info`/`/ID`/
//!   timestamp/producer metadata of any kind, integer-only arithmetic
//!   through the one sanctioned rounding site
//!   [`xenon_layout::math::round_emu`]),
//! - why this module reuses [`crate::render::render_slide_png_with_theme`]
//!   and decodes its PNG bytes back to RGB8 (via
//!   [`xenon_raster::image::decode_png`]) rather than adding a new raw-
//!   pixel-buffer raster entry point (a concurrent session was mid-edit on
//!   `xenon-raster`'s own render/raster/Cargo.toml this run; see that doc
//!   for the full account),
//! - why raw, uncompressed `DeviceRGB` samples are embedded rather than
//!   `/FlateDecode`-compressing them, and
//! - why `MediaBox` comes from the deck's own EMU slide size, not the
//!   rendered pixel dimensions.

use xenon_layout::math::round_emu;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

use crate::presentation::{slide_order, slide_size_emu, DEFAULT_SLIDE_H_EMU, DEFAULT_SLIDE_W_EMU};
use crate::render::{
    render_slide_png_with_theme, slide_part_names, CliRenderError, RenderSlideError,
};

/// 1 point = 12700 EMU exactly (914400 EMU/inch Ć· 72 points/inch — the same
/// ECMA-376 fixed identity this crate's own centipoint conversions already
/// rely on elsewhere), used to turn a slide's EMU size into a PDF
/// `/MediaBox`'s point-space width/height (see this module's own doc
/// comment / the design decision doc for why points come from the deck's
/// EMU size and not the rendered pixel dimensions).
const EMU_PER_POINT: i64 = 12_700;

/// One rendered page's already-decoded pixels, ready to embed as a PDF
/// Image XObject: straight (non-premultiplied) RGB8, row-major,
/// top-to-bottom, exactly `width * height * 3` bytes. No alpha channel —
/// every pixel [`render_slide_png_with_theme`] ever produces is fully
/// opaque already (the raster backend always paints an opaque background
/// first, and "source over an already-opaque destination" compositing can
/// only hold or raise the result's own alpha, never lower it), so
/// premultiplied RGB equals straight RGB here and dropping the alpha byte
/// per pixel loses nothing a PDF `DeviceRGB` page — which has no alpha
/// channel to give one to anyway — would ever show.
struct PdfPage {
    width: u32,
    height: u32,
    rgb8: Vec<u8>,
}

/// The direct PDF sibling of [`crate::render::render_slide_png_with_theme`]/
/// [`crate::render::render_slide_jpeg_with_theme`] — same signature, one
/// slide in, that slide's own encoded bytes out — wired as
/// [`crate::render::RenderFormat::Pdf`]'s dispatch target inside
/// [`crate::render::render_slide_by_index`], so `xenon render --slide N
/// --format pdf -o OUT.pdf` produces a genuine one-page PDF the same way
/// `--format png`/`--format jpeg` already produce one-image files.
///
/// Renders via the existing, unmodified [`render_slide_png_with_theme`]
/// (byte-identical to what `--format png` itself would write), then
/// decodes those PNG bytes back to raw RGB8 and wraps them as a one-page
/// PDF — see this module's own doc comment for why (reuse, not
/// re-render). The deck's own EMU slide size (falling back to
/// [`DEFAULT_SLIDE_W_EMU`]/[`DEFAULT_SLIDE_H_EMU`] if `presentation.xml`'s
/// own `p:sldSz` doesn't resolve, the same defensive posture
/// [`crate::presentation::slide_size_emu`]'s other callers already take)
/// sets the page's own physical `MediaBox`, independent of `scale_fx` —
/// see the design decision doc §6 for why that independence is
/// deliberate, not an oversight.
pub fn render_slide_pdf_with_theme(
    pptx_bytes: &[u8],
    part_name: &str,
    scale_fx: i64,
) -> Result<Vec<u8>, RenderSlideError> {
    let png_bytes = render_slide_png_with_theme(pptx_bytes, part_name, scale_fx)?;
    let page = png_bytes_to_pdf_page(&png_bytes)?;
    let (w_emu, h_emu) = deck_slide_size_emu(pptx_bytes)?;
    let (page_w_pt, page_h_pt) = emu_size_to_pdf_points(w_emu, h_emu);
    encode_pdf(&[page], page_w_pt, page_h_pt)
}

/// Open `pptx_bytes`, render **every** slide-typed part in
/// [`crate::presentation::slide_order`]'s true presentation order
/// (falling back to [`slide_part_names`]'s lexicographic stopgap exactly
/// as [`crate::render::render_all_slides`]'s own private
/// `ordered_slide_part_names` helper does), and combine every slide's own
/// rendered page into **one** multi-page PDF byte buffer — the whole-deck
/// counterpart to [`render_slide_pdf_with_theme`], and the function
/// `xenon-cli`'s `xenon render --all --format pdf -o OUT.pdf` calls (`-o`
/// names a single output *file* in this mode, unlike `--all`'s own
/// PNG/JPEG behavior where it names a directory — see
/// `crates/xenon-cli/src/main.rs`'s own doc comment).
///
/// **All-or-nothing, deliberately** (see the design decision doc §7 for
/// the full reasoning): unlike [`crate::render::render_all_slides`]
/// (independent per-slide outcomes, since each slide becomes its own
/// PNG/JPEG *file*), a multi-page PDF is one file — the first per-slide
/// render failure aborts the whole call with that slide's own
/// [`RenderSlideError`] (wrapped as [`CliRenderError::Render`]); there is
/// no `fail_fast` parameter because there is nothing to toggle between.
///
/// A failure that prevents *any* slide from being attempted at all
/// (invalid `scale`, package-open failure, zero slide-typed parts) is a
/// top-level `Err`, the same posture every other engine-level render
/// composition in this crate already takes.
pub fn render_all_slides_pdf(
    pptx_bytes: &[u8],
    scale: Option<&str>,
) -> Result<Vec<u8>, CliRenderError> {
    let scale_fx = match scale {
        Some(s) => xenon_layout::math::parse_scale_fx(s)
            .ok_or_else(|| CliRenderError::InvalidScale(s.to_string()))?,
        None => xenon_layout::math::SCALE_FX_ONE,
    };

    let xml_limits = XmlLimits::default();
    let package = Package::open(pptx_bytes, &OpcLimits::default(), &xml_limits)
        .map_err(CliRenderError::Package)?;

    let names = slide_order(&package, &xml_limits).unwrap_or_else(|| slide_part_names(&package));
    if names.is_empty() {
        return Err(CliRenderError::NoSlideParts);
    }

    let (w_emu, h_emu) =
        slide_size_emu(&package, &xml_limits).unwrap_or((DEFAULT_SLIDE_W_EMU, DEFAULT_SLIDE_H_EMU));
    let (page_w_pt, page_h_pt) = emu_size_to_pdf_points(w_emu, h_emu);

    let mut pages = Vec::with_capacity(names.len());
    for part_name in &names {
        let png_bytes = render_slide_png_with_theme(pptx_bytes, part_name, scale_fx)
            .map_err(CliRenderError::Render)?;
        pages.push(png_bytes_to_pdf_page(&png_bytes).map_err(CliRenderError::Render)?);
    }

    encode_pdf(&pages, page_w_pt, page_h_pt).map_err(CliRenderError::Render)
}

/// Opens `pptx_bytes` a second time (the same "each engine entry point
/// re-resolves from raw bytes independently" pattern
/// [`crate::render::render_slide_by_index`]'s own doc comment already
/// documents and accepts) purely to read `presentation.xml`'s own
/// `p:sldSz` — far cheaper than a full scene resolve, since it never
/// touches model-lift/layout/theme at all.
fn deck_slide_size_emu(pptx_bytes: &[u8]) -> Result<(i64, i64), RenderSlideError> {
    let xml_limits = XmlLimits::default();
    let package = Package::open(pptx_bytes, &OpcLimits::default(), &xml_limits)
        .map_err(RenderSlideError::Package)?;
    Ok(slide_size_emu(&package, &xml_limits).unwrap_or((DEFAULT_SLIDE_W_EMU, DEFAULT_SLIDE_H_EMU)))
}

/// EMU width/height -> PDF-point width/height, via [`round_emu`] (the one
/// sanctioned rounding site) and [`EMU_PER_POINT`]'s exact identity — see
/// this module's own doc comment / the design decision doc §6 for why
/// this is independent of any render-scale knob.
fn emu_size_to_pdf_points(w_emu: i64, h_emu: i64) -> (i64, i64) {
    (
        round_emu(i128::from(w_emu), i128::from(EMU_PER_POINT)),
        round_emu(i128::from(h_emu), i128::from(EMU_PER_POINT)),
    )
}

/// Decode `png_bytes` (produced moments earlier by
/// [`render_slide_png_with_theme`] in the very same call) back to a
/// [`PdfPage`] via [`xenon_raster::image::decode_png`] — the same decoder
/// already shipped for embedded `p:pic` picture fills
/// (`media-intake-001-png-raster-decode.md`), reused here rather than a
/// new one written for this module. `None` (decode failure) should not be
/// reachable in practice — the bytes were just produced by this crate's
/// own pinned PNG encoder moments earlier — but is still handled as a
/// real, non-panicking error rather than assumed away (REL-REQ-5
/// discipline).
fn png_bytes_to_pdf_page(png_bytes: &[u8]) -> Result<PdfPage, RenderSlideError> {
    let image = xenon_raster::image::decode_png(png_bytes).ok_or_else(|| {
        RenderSlideError::Raster(
            "post-render PNG decode failed unexpectedly (internal invariant: bytes were just \
             produced by this crate's own PNG encoder)"
                .to_string(),
        )
    })?;
    Ok(PdfPage {
        width: image.width,
        height: image.height,
        rgb8: rgba8_to_rgb8(&image.premultiplied_rgba),
    })
}

/// Straight/premultiplied RGBA8 (identical for the always-fully-opaque
/// input this module's own caller guarantees, see [`PdfPage`]'s own doc
/// comment) -> RGB8, dropping the alpha byte per pixel.
fn rgba8_to_rgb8(rgba8: &[u8]) -> Vec<u8> {
    rgba8
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect()
}

/// Append one indirect PDF object (`N 0 obj\n<body>\nendobj\n`) to `buf`,
/// recording its own byte offset (measured from the start of `buf`) into
/// `offsets[id]` for the xref table [`encode_pdf`] writes once, after
/// every object already exists. `offsets[0]` is never read (object `0` is
/// the xref table's own fixed free-list head, written directly by
/// [`encode_pdf`], not through this function).
fn push_object(buf: &mut Vec<u8>, offsets: &mut [usize], id: u32, body: &[u8]) {
    offsets[id as usize] = buf.len();
    buf.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
    buf.extend_from_slice(body);
    buf.extend_from_slice(b"\nendobj\n");
}

/// Assemble `pages` into one PDF byte buffer, hand-rolled PDF 1.4, every
/// page's own `/MediaBox` fixed at `page_w_pt` x `page_h_pt` points (one
/// deck has exactly one `p:sldSz`, never a per-slide override, so one
/// shared box for every page is correct, not a simplification) with that
/// page's own raster image stretched to fill it exactly (a `cm`
/// content-stream matrix scaling the image-space unit square to the full
/// page rectangle, then `/Im0 Do`). See the design decision doc for the
/// hand-rolled-vs-vendored reasoning and the full RN-INV-1 determinism
/// analysis this byte layout satisfies.
///
/// Classic (non-cross-reference-stream) xref table; fixed, sequential
/// object numbering — `1` Catalog, `2` Pages, then three objects per page
/// (Page, Image XObject, Content stream) in that order, so object `N`'s
/// own kind is always statically knowable from its number alone. No
/// compression filter on the image samples (raw `DeviceRGB`, see the
/// design decision doc §4) and no `/Info`/`/ID`/timestamp/producer
/// metadata of any kind.
fn encode_pdf(
    pages: &[PdfPage],
    page_w_pt: i64,
    page_h_pt: i64,
) -> Result<Vec<u8>, RenderSlideError> {
    if pages.is_empty() {
        return Err(RenderSlideError::Raster(
            "encode_pdf: at least one page is required".to_string(),
        ));
    }
    if page_w_pt <= 0 || page_h_pt <= 0 {
        return Err(RenderSlideError::Raster(format!(
            "encode_pdf: non-positive page size {page_w_pt}x{page_h_pt}pt"
        )));
    }
    for page in pages {
        let expected_len = usize::try_from(page.width)
            .ok()
            .zip(usize::try_from(page.height).ok())
            .and_then(|(w, h)| w.checked_mul(h))
            .and_then(|px| px.checked_mul(3));
        if page.width == 0 || page.height == 0 || Some(page.rgb8.len()) != expected_len {
            return Err(RenderSlideError::Raster(format!(
                "encode_pdf: page pixel buffer size {} does not match {}x{}x3",
                page.rgb8.len(),
                page.width,
                page.height
            )));
        }
    }

    let object_count: u32 = 2 + 3 * u32::try_from(pages.len()).map_err(|_| {
        RenderSlideError::Raster("encode_pdf: too many pages to number as PDF objects".to_string())
    })?;
    let mut offsets = vec![0usize; (object_count + 1) as usize];
    let mut buf = Vec::new();

    // PDF 1.4 header + the spec's own recommended 4-high-bit-byte binary
    // marker comment (ISO 32000-1 7.5.2) — fixed bytes, nothing
    // environment- or time-derived.
    buf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let page_ids: Vec<u32> = (0..pages.len())
        .map(|i| 3 + u32::try_from(i).unwrap_or(u32::MAX) * 3)
        .collect();

    let mut kids = String::new();
    for id in &page_ids {
        kids.push_str(&format!("{id} 0 R "));
    }
    let pages_body = format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.trim_end(),
        pages.len()
    );
    push_object(
        &mut buf,
        &mut offsets,
        1,
        b"<< /Type /Catalog /Pages 2 0 R >>",
    );
    push_object(&mut buf, &mut offsets, 2, pages_body.as_bytes());

    for (page, &page_id) in pages.iter().zip(page_ids.iter()) {
        let image_id = page_id + 1;
        let content_id = page_id + 2;

        let page_body = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w_pt} {page_h_pt}] \
             /Resources << /XObject << /Im0 {image_id} 0 R >> >> /Contents {content_id} 0 R >>"
        );
        push_object(&mut buf, &mut offsets, page_id, page_body.as_bytes());

        let mut image_body = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB \
             /BitsPerComponent 8 /Length {} >>\nstream\n",
            page.width,
            page.height,
            page.rgb8.len()
        )
        .into_bytes();
        image_body.extend_from_slice(&page.rgb8);
        image_body.extend_from_slice(b"\nendstream");
        push_object(&mut buf, &mut offsets, image_id, &image_body);

        let content = format!("q\n{page_w_pt} 0 0 {page_h_pt} 0 0 cm\n/Im0 Do\nQ");
        let content_body = format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        );
        push_object(&mut buf, &mut offsets, content_id, content_body.as_bytes());
    }

    let xref_offset = buf.len();
    // Compared as u64 rather than usize: the 10_000_000_000 threshold itself
    // doesn't fit in a 32-bit usize (wasm32-unknown-unknown's own width),
    // which made this a hard compile error there, not just a moot check --
    // widening the comparison keeps this correct on 64-bit targets and
    // makes it compile (and remain, correctly, always-false, since a
    // 32-bit usize can never reach 10 GB) on 32-bit ones.
    if xref_offset as u64 > 9_999_999_999 || offsets.iter().any(|&o| o as u64 > 9_999_999_999) {
        // The xref table's own fixed 10-digit offset field (ISO 32000-1
        // 7.5.4) cannot represent a byte offset >= 10^10 (10 GB) — a
        // document nowhere near this engine's realistic scope. Reject
        // rather than silently emit a corrupt (wrong-width) xref table.
        return Err(RenderSlideError::Raster(
            "encode_pdf: output exceeds the classic xref table's 10-digit offset limit".to_string(),
        ));
    }
    buf.extend_from_slice(format!("xref\n0 {}\n", object_count + 1).as_bytes());
    buf.extend_from_slice(b"0000000000 65535 f\r\n");
    for offset in offsets.iter().skip(1) {
        buf.extend_from_slice(format!("{offset:010} 00000 n\r\n").as_bytes());
    }
    buf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            object_count + 1
        )
        .as_bytes(),
    );

    Ok(buf)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn solid_page(width: u32, height: u32, rgb: [u8; 3]) -> PdfPage {
        let px = (width as usize) * (height as usize);
        let mut rgb8 = Vec::with_capacity(px * 3);
        for _ in 0..px {
            rgb8.extend_from_slice(&rgb);
        }
        PdfPage {
            width,
            height,
            rgb8,
        }
    }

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

    /// A hand-rolled structural parity check against this module's own
    /// known, fixed byte layout — not a general PDF parser (none exists
    /// anywhere in this workspace, and this format is simple/fixed enough
    /// not to need one): follows `startxref` to the real xref table,
    /// reads every object's own real recorded byte offset from it, then
    /// walks `trailer -> /Root -> Catalog -> /Pages -> the Pages tree's
    /// own /Count and /Kids`, jumping to each object's own xref-recorded
    /// offset and confirming it genuinely starts with that object's own
    /// `N 0 obj` header — proving the xref table's own claims match
    /// reality, not just that certain substrings appear somewhere.
    fn verify_pdf_structure(bytes: &[u8], expected_pages: usize) {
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
            // Every xref entry is exactly 20 bytes (ISO 32000-1 7.5.4);
            // entry 0 is the fixed free-list head, harmless to also parse
            // here (never used below).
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
        let pages_ref_at =
            find_from(bytes, root_obj_at, b"/Pages ").expect("Catalog must name /Pages");
        let pages_id = parse_uint_at(bytes, pages_ref_at + b"/Pages ".len());

        let pages_obj_at = offsets[pages_id];
        assert!(
            bytes[pages_obj_at..].starts_with(format!("{pages_id} 0 obj").as_bytes()),
            "xref offset for object {pages_id} must point at its own real 'N 0 obj' header"
        );
        assert!(find_from(bytes, pages_obj_at, b"/Type /Pages").is_some());

        let count_at =
            find_from(bytes, pages_obj_at, b"/Count ").expect("Pages object must name /Count");
        let count_val = parse_uint_at(bytes, count_at + b"/Count ".len());
        assert_eq!(
            count_val, expected_pages,
            "/Count must equal the real page count"
        );

        let kids_open = find_from(bytes, pages_obj_at, b"/Kids [").expect("Pages must name /Kids");
        let kids_close = find_from(bytes, kids_open, b"]").expect("/Kids array must close");
        let kids_refs = count_occurrences(&bytes[kids_open..kids_close], b" 0 R");
        assert_eq!(
            kids_refs, expected_pages,
            "/Kids must list exactly one ref per page"
        );

        // Every page object itself is real: its own xref-recorded offset
        // starts with its own header and names /Type /Page (not /Pages).
        for id in 1..=u32::try_from(size_val - 1).expect("modest object count") {
            let at = offsets[id as usize];
            if find_from(bytes, at, b"/Type /Page ").is_some() {
                assert!(
                    bytes[at..].starts_with(format!("{id} 0 obj").as_bytes()),
                    "object {id}'s own xref offset must point at its own header"
                );
            }
        }
    }

    #[test]
    fn encode_pdf_rejects_zero_pages() {
        assert!(encode_pdf(&[], 100, 100).is_err());
    }

    #[test]
    fn encode_pdf_rejects_non_positive_page_size() {
        let pages = [solid_page(1, 1, [1, 2, 3])];
        assert!(encode_pdf(&pages, 0, 100).is_err());
        assert!(encode_pdf(&pages, 100, -5).is_err());
    }

    #[test]
    fn encode_pdf_rejects_a_mismatched_pixel_buffer() {
        let bad = PdfPage {
            width: 4,
            height: 4,
            rgb8: vec![0u8; 10], // not 4*4*3
        };
        assert!(encode_pdf(&[bad], 100, 100).is_err());
    }

    #[test]
    fn encode_pdf_writes_a_structurally_valid_single_page_pdf() {
        let pages = [solid_page(2, 3, [10, 20, 30])];
        let bytes = encode_pdf(&pages, 200, 300).expect("valid input encodes");
        verify_pdf_structure(&bytes, 1);
    }

    #[test]
    fn encode_pdf_writes_a_structurally_valid_multi_page_pdf() {
        let pages = [
            solid_page(2, 2, [255, 0, 0]),
            solid_page(3, 3, [0, 255, 0]),
            solid_page(4, 1, [0, 0, 255]),
        ];
        let bytes = encode_pdf(&pages, 720, 540).expect("valid input encodes");
        verify_pdf_structure(&bytes, 3);
    }

    #[test]
    fn encode_pdf_embeds_the_real_pixel_bytes_uncompressed() {
        let pixel = [7u8, 8, 9];
        let pages = [solid_page(5, 5, pixel)];
        let bytes = encode_pdf(&pages, 100, 100).expect("valid input encodes");
        // Raw RGB8, no compression filter: the exact 75-byte (5*5*3)
        // pixel run must appear byte-for-byte, uncompressed, in the
        // output -- proving §4's "no /Filter" design decision is real,
        // not just documented.
        let mut needle = Vec::new();
        for _ in 0..25 {
            needle.extend_from_slice(&pixel);
        }
        assert!(
            find(&bytes, &needle).is_some(),
            "the raw, uncompressed pixel run must appear verbatim in the output"
        );
        assert!(
            find(&bytes, b"/Filter").is_none(),
            "no /Filter key should be present at all (raw samples only)"
        );
    }

    #[test]
    fn encode_pdf_is_deterministic_across_repeated_calls() {
        let pages = [solid_page(6, 4, [1, 2, 3]), solid_page(6, 4, [4, 5, 6])];
        let first = encode_pdf(&pages, 432, 288).expect("encodes");
        let pages_again = [solid_page(6, 4, [1, 2, 3]), solid_page(6, 4, [4, 5, 6])];
        let second = encode_pdf(&pages_again, 432, 288).expect("encodes");
        assert_eq!(
            first, second,
            "identical input must render byte-identical PDF bytes"
        );
    }

    #[test]
    fn encode_pdf_never_writes_producer_or_id_metadata() {
        let pages = [solid_page(1, 1, [0, 0, 0])];
        let bytes = encode_pdf(&pages, 10, 10).expect("encodes");
        for forbidden in [
            &b"/Producer"[..],
            &b"/CreationDate"[..],
            &b"/ModDate"[..],
            &b"/Info"[..],
            &b"/ID"[..],
        ] {
            assert!(
                find(&bytes, forbidden).is_none(),
                "must never emit {:?} (RN-INV-1: no producer/timestamp/ID metadata)",
                std::str::from_utf8(forbidden).unwrap_or("?")
            );
        }
    }

    #[test]
    fn emu_size_to_pdf_points_matches_the_ecma_identity_by_hand() {
        // A standard 4:3 slide, 9144000 x 6858000 EMU (10in x 7.5in) --
        // 9144000 / 12700 = 720 exactly, 6858000 / 12700 = 540 exactly,
        // hand-verified, not just re-deriving the function's own formula.
        assert_eq!(emu_size_to_pdf_points(9_144_000, 6_858_000), (720, 540));
        // Standard 16:9 widescreen, 12192000 x 6858000 EMU: 12192000 /
        // 12700 = 960 exactly, 6858000 / 12700 = 540 exactly.
        assert_eq!(emu_size_to_pdf_points(12_192_000, 6_858_000), (960, 540));
    }

    #[test]
    fn rgba8_to_rgb8_drops_only_the_alpha_byte() {
        let rgba = [1u8, 2, 3, 255, 4, 5, 6, 255];
        assert_eq!(rgba8_to_rgb8(&rgba), vec![1, 2, 3, 4, 5, 6]);
    }
}
