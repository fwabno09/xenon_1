//! Real end-to-end proof for SPEC-07's `thumbnail_png(slide, opts_json)`
//! (Rust surface listing / App. L C.2) as SPEC-05 RN-REQ-8 (amended v1.7)
//! defines it: "thumbnails render *at target size directly* --- scale
//! chosen so the longest edge equals `max_edge_px` (default 256), no
//! upscaling, *never* post-downsampled ... `max_edge` <= 0 is
//! `E_INVALID_ARG`".
//!
//! Everything here goes through the real public entry point
//! (`xenon_core::engine::Engine::open` then `Engine::thumbnail_png`) on
//! real `.pptx` bytes, and every dimension claim is read out of a
//! **decoded** PNG via the already-intake-approved `png` crate --- never
//! inferred from byte length, which would prove nothing about pixels (a
//! smaller PNG can trivially be a *larger* image of flatter content).
//!
//! **Kept as its own integration-test file** rather than appended to
//! `render_e2e.rs`: that file is repeatedly named across this project's
//! history as live, actively-changing concurrent-work surface, and nothing
//! here needs anything from it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_core::render::render_slide_png_with_theme;
use xenon_layout::math::SCALE_FX_ONE;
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

fn open_engine(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("open real fixture")
}

/// Decode a PNG to `(width, height, rgba8 pixels)` with the real `png`
/// decoder --- the same helper shape `render_e2e.rs` already uses. The
/// color-type/bit-depth assertions are not decoration: they make the
/// returned pixel buffer's stride unambiguous, so a pixel-equality claim
/// below really is a claim about pixels.
fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let (width, height) = (info.width, info.height);
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

// ---------------------------------------------------------------------
// The headline property: a thumbnail is a genuinely smaller *image*.
// ---------------------------------------------------------------------

/// The full render of `three-slides.pptx`'s first slide and its default
/// thumbnail, both decoded, both dimensions asserted exactly.
///
/// The full-render baseline is produced by the same
/// `render_slide_png_with_theme` the CLI and `examples/render_slide.rs`
/// call, at `SCALE_FX_ONE` --- so "smaller than the full render" is
/// measured against this engine's real scale-1.0 output, not against a
/// number this test made up.
#[test]
fn default_thumbnail_is_a_strictly_smaller_image_than_the_full_render() {
    let bytes = corpus_pptx("three-slides.pptx");
    let full = render_slide_png_with_theme(&bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
        .expect("the full-scale render of slide 1 succeeds");
    let (full_w, full_h, _) = decode_png(&full);
    // 12192000 x 6858000 EMU at 9525 EMU/px (RN-INV-2) = 1280 x 720 px.
    assert_eq!((full_w, full_h), (1280, 720));

    let mut engine = open_engine(&bytes);
    let thumb = engine
        .thumbnail_png(0, "{}")
        .expect("default thumbnail of slide 0 succeeds");
    let (thumb_w, thumb_h, _) = decode_png(&thumb);

    // SPEC-05's default: longest edge == 256 px, aspect preserved by the
    // single global render scale (there is only one `k`).
    assert_eq!(
        (thumb_w, thumb_h),
        (256, 144),
        "the default thumbnail must be exactly 256 px on its longest edge"
    );
    assert!(
        thumb_w < full_w && thumb_h < full_h,
        "thumbnail {thumb_w}x{thumb_h} must be strictly smaller than the full render \
         {full_w}x{full_h} in BOTH dimensions"
    );
    // 256x144 = 36,864 px against 1280x720 = 921,600 px: exactly 1/25th of
    // the full render's pixel count (scale 1/5 in each dimension). Stated
    // as an inequality so the claim is "at most a twenty-fifth", not a
    // restatement of the exact dimensions already asserted above.
    assert!(
        u64::from(thumb_w) * u64::from(thumb_h) * 25 <= u64::from(full_w) * u64::from(full_h),
        "a 256-px thumbnail of a 1280x720 slide must be at most 1/25th of the full \
         render's pixel count, not a marginally-shrunk copy of it"
    );
}

/// `max_edge` is genuinely read out of `opts_json` and genuinely drives the
/// output size: three different requested values, three different decoded
/// longest edges. A hardcoded 256 (or any constant) fails every row but the
/// first.
#[test]
fn requested_max_edge_becomes_the_decoded_longest_edge() {
    let bytes = corpus_pptx("three-slides.pptx");
    let mut engine = open_engine(&bytes);

    for (max_edge, expected) in [(256u32, (256u32, 144u32)), (100, (100, 56)), (64, (64, 36))] {
        let png = engine
            .thumbnail_png(0, &format!("{{\"max_edge\":{max_edge}}}"))
            .expect("thumbnail with an explicit max_edge succeeds");
        let (w, h, _) = decode_png(&png);
        assert_eq!(
            (w, h),
            expected,
            "max_edge={max_edge} must produce {expected:?}, got {w}x{h}"
        );
        assert_eq!(
            w, max_edge,
            "the LONGEST edge must equal the requested max_edge exactly (RN-REQ-8)"
        );
    }
}

/// RN-REQ-8's "no upscaling", literally: a `max_edge` far larger than the
/// slide's own scale-1.0 size must render at scale 1.0, i.e. produce the
/// byte-identical output of the full render --- not a blown-up image.
#[test]
fn a_max_edge_larger_than_the_slide_never_upscales() {
    let bytes = corpus_pptx("three-slides.pptx");
    let full = render_slide_png_with_theme(&bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
        .expect("full render succeeds");
    let (full_w, full_h, _) = decode_png(&full);

    let mut engine = open_engine(&bytes);
    let png = engine
        .thumbnail_png(0, r#"{"max_edge":4000}"#)
        .expect("an oversized max_edge is not an error, just a clamp to scale 1.0");
    let (w, h, _) = decode_png(&png);
    assert_eq!(
        (w, h),
        (full_w, full_h),
        "max_edge=4000 on a 1280x720 slide must clamp to scale 1.0, never upscale to 4000 px"
    );
    assert_eq!(
        png, full,
        "clamping to scale 1.0 must reproduce the full render byte for byte, not \
         re-encode something subtly different"
    );

    // The boundary itself: max_edge exactly equal to the longest edge is
    // still scale 1.0 (`<=`, not `<`), and one below it really does scale.
    let at_edge = engine
        .thumbnail_png(0, r#"{"max_edge":1280}"#)
        .expect("max_edge exactly at the slide's own size succeeds");
    assert_eq!(decode_png(&at_edge).0, 1280);
    let below_edge = engine
        .thumbnail_png(0, r#"{"max_edge":1279}"#)
        .expect("max_edge one below the slide's own size succeeds");
    assert_eq!(
        decode_png(&below_edge).0,
        1279,
        "one pixel below the slide's own longest edge must actually scale, proving the \
         no-upscale guard is a boundary and not a blanket bypass"
    );
}

/// A `max_edge` at the very top of `i64` must clamp to scale 1.0 like any
/// other oversized request — **not panic**.
///
/// This is not a hypothetical: the scale is derived by inverting the
/// backend's own `round_emu(emu * k, 9525 * 65536)` mapping, and
/// `round_emu`'s own doc comment says in as many words that it *panics*
/// when the quotient does not fit in `i64`. A caller-supplied `max_edge`
/// is the one input that can drive that quotient arbitrarily high, so the
/// "does the slide already fit?" early return in `thumbnail_scale_fx` is
/// load-bearing for range, not merely for the no-upscale outcome (the
/// clamp covers that outcome too). This test exists because sabotaging
/// that early return left every *other* test in this file green.
#[test]
fn thumbnail_png_survives_an_absurdly_large_max_edge() {
    let bytes = corpus_pptx("three-slides.pptx");
    let full = render_slide_png_with_theme(&bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
        .expect("full render succeeds");
    let mut engine = open_engine(&bytes);
    for max_edge in [i64::MAX, i64::MAX - 1, 1 << 62, 4_000_000_000i64] {
        let png = engine
            .thumbnail_png(0, &format!("{{\"max_edge\":{max_edge}}}"))
            .unwrap_or_else(|e| panic!("max_edge={max_edge} must not error: {e}"));
        assert_eq!(
            png, full,
            "max_edge={max_edge} must clamp to scale 1.0, reproducing the full render"
        );
        assert_eq!(decode_png(&png).0, 1280);
    }
}

// ---------------------------------------------------------------------
// Determinism (RN-INV-1 / SPEC-07 API-REQ-26's "byte-identical
// regardless of call order or interleaving").
// ---------------------------------------------------------------------

/// Two calls on the same `Engine`, then a call on a *freshly opened*
/// `Engine` over the same bytes: all three byte-identical, and their
/// decoded pixel buffers identical too (so this is a claim about the image,
/// not only about the encoder's framing).
#[test]
fn thumbnail_png_is_deterministic_across_calls_and_across_engine_instances() {
    let bytes = corpus_pptx("three-slides.pptx");

    let mut engine = open_engine(&bytes);
    let first = engine
        .thumbnail_png(1, r#"{"max_edge":128}"#)
        .expect("first");
    let second = engine
        .thumbnail_png(1, r#"{"max_edge":128}"#)
        .expect("second");
    assert_eq!(
        first, second,
        "two thumbnail_png calls with identical arguments must be byte-identical"
    );

    // Interleave a *different* request between two identical ones. The
    // `assert_ne!` below is not decoration: without it the interleaved call
    // could itself be serving a stale result, which makes the call-order
    // assertion after it vacuously true. Established by sabotage, not by
    // reasoning --- a one-entry result cache keyed on the slide index alone
    // (ignoring `opts_json`) passed this whole test until this line existed,
    // because the interleaved call was handed the same stale entry.
    let other = engine
        .thumbnail_png(1, r#"{"max_edge":64}"#)
        .expect("other");
    assert_ne!(
        other, first,
        "the interleaved call must genuinely be a different render, or the call-order \
         assertion below proves nothing"
    );
    let third = engine
        .thumbnail_png(1, r#"{"max_edge":128}"#)
        .expect("third");
    assert_eq!(
        first, third,
        "API-REQ-26: per-slide results are byte-identical regardless of call order or \
         interleaving"
    );

    let mut fresh = open_engine(&bytes);
    let from_fresh = fresh
        .thumbnail_png(1, r#"{"max_edge":128}"#)
        .expect("fresh engine");
    assert_eq!(
        first, from_fresh,
        "a second Engine over the same bytes must produce the same thumbnail"
    );

    let (w1, h1, px1) = decode_png(&first);
    let (w3, h3, px3) = decode_png(&third);
    assert_eq!((w1, h1), (w3, h3));
    assert_eq!(px1, px3, "decoded pixels must be identical, not just bytes");
    assert_eq!((w1, h1), (128, 72));
}

// ---------------------------------------------------------------------
// Slide selection: 0-based, in true presentation order.
// ---------------------------------------------------------------------

/// Every part `tools/fixture-src/00_smoke/three-slides` provides, verified
/// against that directory's own listing, except the two this test rewrites
/// (`ppt/presentation.xml` and the three slide parts).
const THREE_SLIDES_SHARED_MEMBERS: &[&str] = &[
    "[Content_Types].xml",
    "_rels/.rels",
    "ppt/_rels/presentation.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    "ppt/slideLayouts/slideLayout1.xml",
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    "ppt/slideMasters/slideMaster1.xml",
    "ppt/slides/_rels/slide1.xml.rels",
    "ppt/slides/_rels/slide2.xml.rels",
    "ppt/slides/_rels/slide3.xml.rels",
    "ppt/theme/theme1.xml",
];

/// A slide whose only shape is a solid rectangle of the given colour and
/// width --- enough that the three slides in the deck below rasterize to
/// three visibly different images. Literal `srgbClr`, so no theme/clrMap
/// resolution is involved and a failure here can only be about slide
/// selection.
fn slide_with_rect(color_hex: &str, cx_emu: i64) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx_emu}" cy="3429000"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:srgbClr val="{color_hex}"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>"#
    )
    .into_bytes()
}

/// The `three-slides` fixture sources, reassembled through the real
/// `xenon_opc::writer` ZIP/OPC packer, with two substitutions:
///
/// 1. each `slideN.xml` gets a distinct solid rectangle, so the three
///    slides rasterize differently at all; and
/// 2. `p:sldIdLst` is written in **reverse** rel order (`rId4, rId3,
///    rId2` -> `slide3, slide2, slide1`).
///
/// (2) is what makes the selection test meaningful: presentation order and
/// lexicographic part-name order now disagree, so an implementation that
/// indexed `slide_part_names` directly (the documented lexicographic
/// stopgap) would answer `slide1.xml` for index 0 where the deck says
/// `slide3.xml`.
fn build_reversed_order_three_slide_deck() -> Vec<u8> {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("three-slides");
    let mut members = Vec::new();
    for rel in THREE_SLIDES_SHARED_MEMBERS {
        let path = src.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        members.push(compress_member(rel.as_bytes().to_vec(), &bytes));
    }

    // Distinct colour AND distinct width per slide, so neither a colour
    // mix-up nor a geometry mix-up can pass unnoticed.
    for (n, (color, cx)) in [
        ("FF0000", 2_000_000i64),
        ("00FF00", 5_000_000),
        ("0000FF", 9_000_000),
    ]
    .into_iter()
    .enumerate()
    {
        members.push(compress_member(
            format!("ppt/slides/slide{}.xml", n + 1).into_bytes(),
            &slide_with_rect(color, cx),
        ));
    }

    let presentation_src = src.join("ppt").join("presentation.xml");
    let original = fs::read(&presentation_src)
        .unwrap_or_else(|e| panic!("read {}: {e}", presentation_src.display()));
    let original = String::from_utf8(original).expect("presentation.xml is UTF-8");
    const ORIGINAL_SLD_ID_LST: &str = r#"<p:sldId id="256" r:id="rId2"/>
    <p:sldId id="257" r:id="rId3"/>
    <p:sldId id="258" r:id="rId4"/>"#;
    assert!(
        original.contains(ORIGINAL_SLD_ID_LST),
        "fixture-src/00_smoke/three-slides/ppt/presentation.xml's own p:sldIdLst text not \
         found verbatim -- fixture drifted, update this test"
    );
    const REVERSED_SLD_ID_LST: &str = r#"<p:sldId id="258" r:id="rId4"/>
    <p:sldId id="257" r:id="rId3"/>
    <p:sldId id="256" r:id="rId2"/>"#;
    let mutated = original.replace(ORIGINAL_SLD_ID_LST, REVERSED_SLD_ID_LST);
    members.push(compress_member(
        b"ppt/presentation.xml".to_vec(),
        mutated.as_bytes(),
    ));

    write_zip(&members).expect("write_zip assembles a valid container")
}

/// ORDER, not merely presence: on a deck whose `p:sldIdLst` is the reverse
/// of its part-name order, `thumbnail_png(0, ..)` must be the thumbnail of
/// `slide3.xml` and `thumbnail_png(2, ..)` that of `slide1.xml`. Each
/// index's output is compared byte-for-byte against a direct render of the
/// part it is *supposed* to be, at the very same scale --- so this pins the
/// mapping, not just "the three outputs happen to differ".
#[test]
fn slide_indexes_are_zero_based_and_follow_presentation_order_not_part_name_order() {
    let pptx = build_reversed_order_three_slide_deck();
    let mut engine = open_engine(&pptx);
    assert_eq!(engine.slide_count(), 3);

    // 12192000 EMU / 9525 = 1280 px at scale 1.0; max_edge 128 => k = 1/10.
    let scale_fx = SCALE_FX_ONE / 10;
    let expected_parts = [
        "/ppt/slides/slide3.xml",
        "/ppt/slides/slide2.xml",
        "/ppt/slides/slide1.xml",
    ];
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for (index, part) in expected_parts.iter().enumerate() {
        let thumb = engine
            .thumbnail_png(u32::try_from(index).unwrap(), r#"{"max_edge":128}"#)
            .expect("thumbnail of an in-range slide succeeds");
        let direct = render_slide_png_with_theme(&pptx, part, scale_fx)
            .expect("direct render of the expected part succeeds");
        assert_eq!(
            thumb, direct,
            "thumbnail_png({index}) must be {part} (p:sldIdLst order), not the \
             lexicographically-{index}th part"
        );
        assert_eq!(decode_png(&thumb).0, 128);
        seen.push(thumb);
    }
    assert_ne!(seen[0], seen[1], "the fixture's slides must differ at all");
    assert_ne!(seen[1], seen[2], "the fixture's slides must differ at all");
}

/// The `E_RANGE` boundary on the same 3-slide deck: index 2 is the last
/// valid one, index 3 is not, and the record carries SPEC-12's own
/// `details.slide_count`.
#[test]
fn an_out_of_range_slide_index_is_e_range_with_the_slide_count_detail() {
    let bytes = corpus_pptx("three-slides.pptx");
    let mut engine = open_engine(&bytes);
    assert_eq!(engine.slide_count(), 3);

    engine
        .thumbnail_png(2, "{}")
        .expect("index 2 is the last valid 0-based index of a 3-slide deck");

    let err = engine
        .thumbnail_png(3, "{}")
        .expect_err("index 3 is one past the end of a 3-slide deck");
    assert_eq!(err.code(), 6);
    assert_eq!(err.name(), "E_RANGE");
    assert!(
        err.record().contains("\"slide_count\":3"),
        "E_RANGE's record must carry details.slide_count (SPEC-12), got {}",
        err.record()
    );

    let far = engine
        .thumbnail_png(u32::MAX, "{}")
        .expect_err("u32::MAX must not panic or wrap into a valid index");
    assert_eq!(far.code(), 6);
}

// ---------------------------------------------------------------------
// `opts_json` validation (SPEC-05 RN-REQ-8 / API-REQ-28).
// ---------------------------------------------------------------------

#[test]
fn a_non_positive_max_edge_is_e_invalid_arg() {
    let bytes = corpus_pptx("three-slides.pptx");
    let mut engine = open_engine(&bytes);
    for opts in [
        r#"{"max_edge":0}"#,
        r#"{"max_edge":-1}"#,
        r#"{"max_edge":-256}"#,
    ] {
        let err = engine.thumbnail_png(0, opts).expect_err(
            "SPEC-05 RN-REQ-8: max_edge <= 0 is E_INVALID_ARG, never a silently-defaulted \
             or zero-sized render",
        );
        assert_eq!(err.code(), 1, "{opts:?} must map to E_INVALID_ARG");
        assert_eq!(err.name(), "E_INVALID_ARG");
        assert!(
            err.message().contains("max_edge"),
            "the message must name the offending option, got {}",
            err.message()
        );
    }
}

#[test]
fn a_malformed_or_mistyped_opts_json_is_e_invalid_arg() {
    let bytes = corpus_pptx("three-slides.pptx");
    let mut engine = open_engine(&bytes);
    for opts in [
        "",
        "not json",
        "[]",
        r#"{"max_edge":"256"}"#,
        r#"{"max_edge":25.6}"#,
        r#"{"max_edge":null}"#,
        r#"{"max_edge":256} trailing"#,
    ] {
        let err = engine
            .thumbnail_png(0, opts)
            .expect_err("a malformed opts_json must be rejected, not silently defaulted");
        assert_eq!(err.code(), 1, "{opts:?} must map to E_INVALID_ARG");
        assert_eq!(err.name(), "E_INVALID_ARG");
    }
}

/// API-REQ-28's forward-compatibility rule: option fields this slice does
/// not understand must be ignored, and must not change the output.
#[test]
fn unknown_option_fields_are_ignored() {
    let bytes = corpus_pptx("three-slides.pptx");
    let mut engine = open_engine(&bytes);
    let plain = engine
        .thumbnail_png(0, r#"{"max_edge":96}"#)
        .expect("plain");
    let with_extras = engine
        .thumbnail_png(
            0,
            r#"{"future":{"nested":[1,2,3]},"max_edge":96,"dpi":192,"note":"a } brace"}"#,
        )
        .expect("unknown fields must not fail the call");
    assert_eq!(plain, with_extras);
}

// ---------------------------------------------------------------------
// The property that separates "render at target size" from "render then
// shrink" (RN-REQ-8's "never post-downsampled").
// ---------------------------------------------------------------------

const MINIMAL_SHARED_MEMBERS: &[&str] = &[
    "[Content_Types].xml",
    "_rels/.rels",
    "ppt/_rels/presentation.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    "ppt/slideLayouts/slideLayout1.xml",
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    "ppt/slideMasters/slideMaster1.xml",
    "ppt/slides/_rels/slide1.xml.rels",
    "ppt/slides/slide1.xml",
    "ppt/theme/theme1.xml",
];

/// `tools/fixture-src/00_smoke/minimal`, reassembled through the real
/// packer with only `p:sldSz` substituted --- the same construction
/// `tests/pixel_cap_e2e.rs` uses for the same reason (a failure can then
/// only be about the declared slide size, never about this test's own
/// container plumbing).
fn build_minimal_with_sld_sz(sld_sz_xml: &str) -> Vec<u8> {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("minimal");
    let mut members = Vec::new();
    for rel in MINIMAL_SHARED_MEMBERS {
        let path = src.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        members.push(compress_member(rel.as_bytes().to_vec(), &bytes));
    }
    let presentation_src = src.join("ppt").join("presentation.xml");
    let original = fs::read(&presentation_src)
        .unwrap_or_else(|e| panic!("read {}: {e}", presentation_src.display()));
    let original = String::from_utf8(original).expect("presentation.xml is UTF-8");
    const ORIGINAL_SLD_SZ: &str = r#"<p:sldSz cx="12192000" cy="6858000"/>"#;
    assert!(
        original.contains(ORIGINAL_SLD_SZ),
        "fixture-src/00_smoke/minimal/ppt/presentation.xml's own p:sldSz text \
         ({ORIGINAL_SLD_SZ:?}) not found verbatim -- fixture drifted, update this test"
    );
    let mutated = original.replace(ORIGINAL_SLD_SZ, sld_sz_xml);
    members.push(compress_member(
        b"ppt/presentation.xml".to_vec(),
        mutated.as_bytes(),
    ));
    write_zip(&members).expect("write_zip assembles a valid container")
}

/// The behavioural difference RN-REQ-8's "at target size directly ...
/// never post-downsampled" actually buys, proven rather than asserted: a
/// deck declaring a 20000x720 px slide **cannot be rendered at scale 1.0
/// at all** (SPEC-14's 16384 px/edge `pixel_cap`, the exact deck
/// `tests/pixel_cap_e2e.rs` pins), yet its thumbnail succeeds --- which is
/// only possible because the small canvas is what gets allocated in the
/// first place. Any implementation that rendered full-size and then shrank
/// would fail this test with `E_RESOURCE`.
#[test]
fn thumbnail_of_a_deck_too_large_to_render_at_full_scale_still_succeeds() {
    let cx = 20_000i64 * 9525; // 20000 px at scale 1.0
    let cy = 720i64 * 9525; // 720 px
    let pptx = build_minimal_with_sld_sz(&format!(r#"<p:sldSz cx="{cx}" cy="{cy}"/>"#));

    let full_err = render_slide_png_with_theme(&pptx, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
        .expect_err("scale 1.0 must be refused by the pixel cap -- the premise of this test");
    assert!(
        full_err.to_string().contains("pixel_cap"),
        "the premise must fail specifically at the pixel cap, got: {full_err}"
    );

    let mut engine = open_engine(&pptx);
    let thumb = engine
        .thumbnail_png(0, "{}")
        .expect("the thumbnail must succeed even though the full render cannot");
    let (w, h, _) = decode_png(&thumb);
    assert_eq!(
        (w, h),
        (256, 9),
        "the 20000x720 slide's default thumbnail is 256 px on its longest edge"
    );
}

/// The same ceiling still reaches the caller as `E_RESOURCE` when the
/// *requested* thumbnail is itself too large --- so the no-upscale clamp
/// above is not quietly swallowing SPEC-14's ceiling, it just does not
/// trigger it at ordinary sizes.
#[test]
fn a_max_edge_that_cannot_dodge_the_pixel_cap_is_e_resource() {
    let cx = 20_000i64 * 9525;
    let cy = 720i64 * 9525;
    let pptx = build_minimal_with_sld_sz(&format!(r#"<p:sldSz cx="{cx}" cy="{cy}"/>"#));
    let mut engine = open_engine(&pptx);

    // max_edge >= the slide's own 20000 px => no upscaling => scale 1.0 =>
    // the canvas is the same one the pixel cap already refuses.
    let err = engine
        .thumbnail_png(0, r#"{"max_edge":20000}"#)
        .expect_err("a scale-1.0 thumbnail of an over-cap slide must still be refused");
    assert_eq!(err.code(), 4, "record: {}", err.record());
    assert_eq!(err.name(), "E_RESOURCE");
    assert!(
        err.record().contains("\"limit\":\"pixel_cap\""),
        "E_RESOURCE must name the ceiling it hit, got {}",
        err.record()
    );
}
