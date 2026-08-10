//! Real end-to-end proof for SPEC-07 App. L C.2's `thumbnail_png(slide,
//! opts_json)` and the SPEC-05 RN-REQ-8 rule it implements ("thumbnails
//! render *at target size directly* --- scale chosen so the longest edge
//! equals `max_edge_px` (default 256), no upscaling, *never*
//! post-downsampled ... `max_edge` <= 0 is `E_INVALID_ARG`").
//!
//! **Everything here runs through the real public entry point** ---
//! `xenon_core::engine::Engine::open` on real `.pptx` bytes, then
//! `Engine::thumbnail_png` --- and **every dimension claim is read out of
//! a decoded PNG**, never inferred from byte length. A smaller PNG is not
//! evidence of a smaller image (a 1280x720 render of an empty white slide
//! compresses to almost nothing; a 256x144 render of a noisy one could
//! easily be larger), so the `png` dev-dependency this crate already
//! carries decodes the IHDR and the frame for real.
//!
//! **Kept as its own new integration-test file** rather than appended to
//! `render_e2e.rs`/`edit_e2e.rs`/`determinism.rs`: this repo is under
//! heavy concurrent development and those files carry other sessions'
//! work. Nothing here touches them.
//!
//! What this file deliberately does **not** prove, stated so the gap is
//! not mistaken for coverage: nothing about `render_png` (still
//! unimplemented --- see `engine.rs`'s module doc comment), nothing about
//! caching or the per-call container re-open cost, and nothing about
//! visual *quality* of a downscaled render (there is no downscale filter
//! to have quality: RN-REQ-8's whole point is that the small canvas is
//! rasterized directly from the same resolved geometry).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_core::render::render_slide_png_with_theme;
use xenon_opc::writer::{compress_member, write_zip};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_bytes(name: &str) -> Vec<u8> {
    let path = repo_root().join("corpus").join("00_smoke").join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn open_engine(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("real fixture opens")
}

/// Decode a PNG's real pixel dimensions and RGBA8 frame. Asserts the
/// color type/bit depth App K B.10's pinned encoder settings promise, so
/// a silent format change shows up here rather than as a confusing
/// buffer-length mismatch.
fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    assert_eq!(&bytes[0..8], b"\x89PNG\r\n\x1a\n", "must be a real PNG");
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

fn decoded_size(bytes: &[u8]) -> (u32, u32) {
    let (w, h, _) = decode_png(bytes);
    (w, h)
}

/// `corpus/00_smoke/*.pptx` all declare App K's 16:9 default
/// `p:sldSz cx="12192000" cy="6858000"`, which at RN-INV-2's 9525 EMU/px
/// is exactly 1280x720 device px at scale 1.0. Confirmed below against
/// the real full render rather than assumed.
const NATIVE_W: u32 = 1280;
const NATIVE_H: u32 = 720;

/// THE central claim: a thumbnail is a genuinely smaller *image* than the
/// full render of the same slide --- proven with decoded pixel
/// dimensions on both sides, and with the full render produced by the
/// engine's own current richest render entry point
/// (`render_slide_png_with_theme` at `SCALE_FX_ONE`, the exact call
/// `xenon render` and `examples/render_slide.rs` make).
///
/// The exact expected numbers, not just "smaller": 256 is RN-REQ-8's
/// default `max_edge`, so the longest edge must be exactly 256, and the
/// short edge must be the 16:9 partner 144 --- an aspect-ratio-preserving
/// fit, not an independent squash of each axis.
#[test]
fn thumbnail_is_a_genuinely_smaller_image_than_the_full_render_of_the_same_slide() {
    let bytes = corpus_bytes("three-slides.pptx");
    let mut engine = open_engine(&bytes);

    let full = render_slide_png_with_theme(
        &bytes,
        "/ppt/slides/slide1.xml",
        xenon_layout::math::SCALE_FX_ONE,
    )
    .expect("full-scale render of slide 1");
    let (full_w, full_h) = decoded_size(&full);
    assert_eq!(
        (full_w, full_h),
        (NATIVE_W, NATIVE_H),
        "the full render's own decoded size is the baseline everything below compares against"
    );

    let thumb = engine
        .thumbnail_png(0, "{}")
        .expect("default thumbnail of slide 1");
    let (thumb_w, thumb_h) = decoded_size(&thumb);

    assert_eq!(
        (thumb_w, thumb_h),
        (256, 144),
        "RN-REQ-8: default max_edge 256 on a 1280x720 deck, aspect preserved"
    );
    assert!(
        thumb_w < full_w && thumb_h < full_h,
        "thumbnail {thumb_w}x{thumb_h} must be strictly smaller than the full render \
         {full_w}x{full_h} on BOTH axes"
    );
}

/// The `max_edge` option really drives the output size --- four different
/// values, four different decoded sizes, each with the longest edge
/// landing *exactly* on the requested number. This is what makes the
/// 256x144 above a derived result rather than a hardcoded constant that
/// happens to match.
#[test]
fn max_edge_option_sets_the_longest_edge_exactly() {
    let bytes = corpus_bytes("one-title.pptx");
    let mut engine = open_engine(&bytes);

    let cases: &[(i64, u32, u32)] = &[
        (16, 16, 9),
        (64, 64, 36),
        (256, 256, 144),
        (512, 512, 288),
        (1279, 1279, 719),
    ];
    for &(max_edge, want_w, want_h) in cases {
        let png = engine
            .thumbnail_png(0, &format!(r#"{{"max_edge":{max_edge}}}"#))
            .unwrap_or_else(|e| panic!("thumbnail at max_edge={max_edge}: {e}"));
        assert_eq!(
            decoded_size(&png),
            (want_w, want_h),
            "max_edge={max_edge}"
        );
    }
}

/// RN-REQ-8's no-upscaling clause, and the strongest available evidence
/// that a thumbnail is *the same render path* rather than a parallel one:
/// at a `max_edge` above the deck's native size the result must be
/// **byte-identical** to the ordinary full-scale render, not merely the
/// same size. A separate scaling path, an extra resample step, or a
/// near-1.0-but-not-1.0 derived scale would all break this.
#[test]
fn max_edge_above_native_size_never_upscales_and_is_byte_identical_to_the_full_render() {
    let bytes = corpus_bytes("one-title.pptx");
    let mut engine = open_engine(&bytes);

    let full = render_slide_png_with_theme(
        &bytes,
        "/ppt/slides/slide1.xml",
        xenon_layout::math::SCALE_FX_ONE,
    )
    .expect("full-scale render");
    assert_eq!(decoded_size(&full), (NATIVE_W, NATIVE_H));

    for max_edge in [1280i64, 1281, 5000, 1_000_000] {
        let png = engine
            .thumbnail_png(0, &format!(r#"{{"max_edge":{max_edge}}}"#))
            .unwrap_or_else(|e| panic!("thumbnail at max_edge={max_edge}: {e}"));
        assert_eq!(
            decoded_size(&png),
            (NATIVE_W, NATIVE_H),
            "max_edge={max_edge} must render at native scale, never upscaled"
        );
        assert_eq!(
            png, full,
            "max_edge={max_edge} must be byte-identical to the full-scale render"
        );
    }
}

/// Determinism (SPEC-05's §II.4 Hard determinism property, TC-DET-1;
/// API-REQ-26's "per-slide results are byte-identical regardless of call
/// order or interleaving"): two calls on the same `Engine`, and a call on
/// a freshly-opened `Engine`, must all return the same bytes --- and the
/// interleaved third size in between must not perturb them, which is the
/// call-order half of that requirement.
#[test]
fn thumbnail_png_is_byte_deterministic_across_calls_engines_and_interleaving() {
    let bytes = corpus_bytes("three-slides.pptx");
    let mut engine = open_engine(&bytes);

    let first = engine.thumbnail_png(1, "{}").expect("first call");
    let second = engine.thumbnail_png(1, "{}").expect("second call");
    assert_eq!(first, second, "two calls on one Engine must be identical");

    // Interleave a different slide at a different size, then repeat.
    let _other = engine
        .thumbnail_png(2, r#"{"max_edge":64}"#)
        .expect("interleaved call");
    let third = engine.thumbnail_png(1, "{}").expect("post-interleave call");
    assert_eq!(first, third, "an interleaved call must not perturb results");

    let mut fresh = open_engine(&bytes);
    let fourth = fresh.thumbnail_png(1, "{}").expect("fresh-engine call");
    assert_eq!(
        first, fourth,
        "a freshly-opened Engine must produce the same bytes"
    );

    assert!(!first.is_empty(), "a real PNG, not an empty buffer");
    assert_eq!(decoded_size(&first), (256, 144));
}

/// SPEC-07's edge-case list: "slide index out of range (`E_RANGE`)",
/// 0-based per API-REQ-4/5's frozen indexing rule. The three-slide deck
/// accepts 0, 1, 2 and rejects 3 --- so this pins the *base* of the index
/// as well as the bound (a 1-based implementation would reject 0 and
/// accept 3).
#[test]
fn slide_index_is_zero_based_and_out_of_range_is_e_range_with_the_slide_count() {
    let bytes = corpus_bytes("three-slides.pptx");
    let mut engine = open_engine(&bytes);
    assert_eq!(engine.slide_count(), 3);

    for slide in 0u32..3 {
        engine
            .thumbnail_png(slide, "{}")
            .unwrap_or_else(|e| panic!("slide {slide} must be in range: {e}"));
    }

    for slide in [3u32, 4, u32::MAX] {
        let err = engine
            .thumbnail_png(slide, "{}")
            .expect_err("index past the last slide must be rejected");
        assert_eq!(err.code(), 6, "slide={slide}");
        assert_eq!(err.name(), "E_RANGE", "slide={slide}");
        assert!(
            err.record().contains("\"slide_count\":3"),
            "SPEC-12 needs details.slide_count for its 422 body; got {}",
            err.record()
        );
    }
}

/// RN-REQ-8's own explicit clause: "`max_edge` <= 0 is `E_INVALID_ARG`".
/// Proven through the real `Engine` method, and proven to fail *before*
/// the index check by using an out-of-range slide index at the same time
/// --- API-REQ-28's Security line is "every argument validated
/// pre-dispatch", so a malformed option must not depend on the slide
/// index being valid first.
#[test]
fn non_positive_max_edge_is_e_invalid_arg_and_is_checked_pre_dispatch() {
    let bytes = corpus_bytes("minimal.pptx");
    let mut engine = open_engine(&bytes);

    for opts in [r#"{"max_edge":0}"#, r#"{"max_edge":-256}"#] {
        let err = engine
            .thumbnail_png(0, opts)
            .expect_err("max_edge <= 0 must be rejected");
        assert_eq!(err.code(), 1, "{opts}");
        assert_eq!(err.name(), "E_INVALID_ARG", "{opts}");
    }

    // Same bad option, plus a slide index that is itself out of range:
    // the argument grammar must win.
    let err = engine
        .thumbnail_png(99, r#"{"max_edge":0}"#)
        .expect_err("must fail");
    assert_eq!(err.name(), "E_INVALID_ARG");
}

/// A malformed options envelope is `E_INVALID_ARG`, not a panic --- the
/// same no-boundary-panics posture SPEC-07's acceptance criteria demand
/// of every argument that crosses the facade.
#[test]
fn malformed_opts_json_is_e_invalid_arg_without_panicking() {
    let bytes = corpus_bytes("minimal.pptx");
    let mut engine = open_engine(&bytes);

    for opts in [
        "",
        "not json at all",
        "256",
        r#"{"max_edge":"256"}"#,
        r#"{"max_edge":256.5}"#,
        r#"{"max_edge":256"#,
        r#"{"max_edge":256} trailing"#,
    ] {
        let Err(err) = engine.thumbnail_png(0, opts) else {
            panic!("expected an error for opts={opts:?}, got Ok");
        };
        assert_eq!(err.code(), 1, "opts={opts:?}");
        assert_eq!(err.name(), "E_INVALID_ARG", "opts={opts:?}");
    }
}

/// API-REQ-28's forward-compatibility rule ("Unknown JSON option fields
/// are ignored") through the real entry point: option keys this slice
/// does not know --- including `render_png`'s own `scale`, and values
/// containing the structural characters a naive parser would choke on ---
/// must not change the result at all.
#[test]
fn unknown_option_fields_are_ignored_and_do_not_change_the_bytes() {
    let bytes = corpus_bytes("one-title.pptx");
    let mut engine = open_engine(&bytes);

    let plain = engine.thumbnail_png(0, r#"{"max_edge":128}"#).expect("plain");
    let noisy = engine
        .thumbnail_png(
            0,
            r#"{"scale":1.0,"note":"a } brace and a \" quote","nested":{"a":[1,2,null]},"max_edge":128,"future":true}"#,
        )
        .expect("with unknown fields");
    assert_eq!(plain, noisy);
    assert_eq!(decoded_size(&plain), (128, 72));
}

/// OVERWRITE semantics through the real entry point, in both key orders:
/// a repeated `max_edge` resolves to the LAST occurrence. Checked on
/// decoded pixel dimensions, so this is the actual rendered consequence
/// of the rule, not just a parser unit test --- and both orders are
/// exercised so "last wins" cannot be a positional coincidence with
/// "the larger/smaller one wins".
#[test]
fn duplicate_max_edge_keys_resolve_to_the_last_one_end_to_end() {
    let bytes = corpus_bytes("one-title.pptx");
    let mut engine = open_engine(&bytes);

    let last_small = engine
        .thumbnail_png(0, r#"{"max_edge":512,"max_edge":64}"#)
        .expect("duplicate keys, small last");
    assert_eq!(decoded_size(&last_small), (64, 36));

    let last_large = engine
        .thumbnail_png(0, r#"{"max_edge":64,"max_edge":512}"#)
        .expect("duplicate keys, large last");
    assert_eq!(decoded_size(&last_large), (512, 288));
}

// ---------------------------------------------------------------------
// Assembled decks: proofs that need a deck the checked-in corpus does not
// contain. Both build from `tools/fixture-src/00_smoke/three-slides`'s own
// checked-in part sources through `xenon_opc::writer`'s real ZIP/OPC
// assembly, so a failure can only be about the property under test, never
// about hand-rolled container bytes. (Same technique, and same reasoning,
// as `tests/pixel_cap_e2e.rs`.)
// ---------------------------------------------------------------------

/// Every part `tools/fixture-src/00_smoke/three-slides` provides except
/// the two [`build_three_slides_deck`] rewrites (`ppt/presentation.xml`
/// and `ppt/slides/slide3.xml`). Verified against that directory's own
/// listing before writing this test.
const THREE_SLIDES_OTHER_MEMBERS: &[&str] = &[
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
    "ppt/slides/slide1.xml",
    "ppt/slides/slide2.xml",
    "ppt/theme/theme1.xml",
];

/// `slide3.xml`, rewritten to carry one solid-red rectangle so it renders
/// visibly differently from the fixture's own three empty slides. Every
/// namespace declaration and element name is copied from the checked-in
/// `three-slides` sources; only the `p:sp` is new.
const MARKED_SLIDE3_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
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
          <p:cNvPr id="2" name="Marker"/>
          <p:cNvSpPr/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="1000000" y="1000000"/>
            <a:ext cx="4000000" cy="3000000"/>
          </a:xfrm>
          <a:prstGeom prst="rect">
            <a:avLst/>
          </a:prstGeom>
          <a:solidFill>
            <a:srgbClr val="FF0000"/>
          </a:solidFill>
        </p:spPr>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sld>
"#;

/// The two `p:sldId` lines whose `r:id` values [`build_three_slides_deck`]
/// swaps to reverse the deck's first and last slides. Matched as exact
/// single-line substrings of the checked-in source (no whitespace
/// assumptions beyond the one space each element already has).
const SLD_ID_FIRST: &str = r#"<p:sldId id="256" r:id="rId2"/>"#;
const SLD_ID_LAST: &str = r#"<p:sldId id="258" r:id="rId4"/>"#;

/// Build a three-slide deck from the checked-in fixture sources, with
/// `slide3.xml` replaced by [`MARKED_SLIDE3_XML`] and, when
/// `swap_first_and_last` is set, `p:sldIdLst`'s first and last entries
/// pointing at each other's slides. Nothing else changes --- in
/// particular the *part names* are untouched, so lexicographic part order
/// is identical between the two decks and only the recorded presentation
/// order differs.
fn build_three_slides_deck(swap_first_and_last: bool) -> Vec<u8> {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("three-slides");
    let mut members = Vec::new();
    for rel in THREE_SLIDES_OTHER_MEMBERS {
        let path = src.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        members.push(compress_member(rel.as_bytes().to_vec(), &bytes));
    }
    members.push(compress_member(
        b"ppt/slides/slide3.xml".to_vec(),
        MARKED_SLIDE3_XML.as_bytes(),
    ));

    let presentation_src = src.join("ppt").join("presentation.xml");
    let original = fs::read(&presentation_src)
        .unwrap_or_else(|e| panic!("read {}: {e}", presentation_src.display()));
    let original = String::from_utf8(original).expect("presentation.xml is UTF-8");
    assert!(
        original.contains(SLD_ID_FIRST) && original.contains(SLD_ID_LAST),
        "fixture-src/00_smoke/three-slides/ppt/presentation.xml's own p:sldId text \
         ({SLD_ID_FIRST:?} / {SLD_ID_LAST:?}) not found verbatim -- fixture drifted, \
         update this test"
    );
    let presentation = if swap_first_and_last {
        original
            .replace(SLD_ID_FIRST, r#"<p:sldId id="256" r:id="rId4"/>"#)
            .replace(SLD_ID_LAST, r#"<p:sldId id="258" r:id="rId2"/>"#)
    } else {
        original
    };
    members.push(compress_member(
        b"ppt/presentation.xml".to_vec(),
        presentation.as_bytes(),
    ));

    write_zip(&members).expect("write_zip assembles a valid container")
}

/// ORDER semantics, the real claim: `slide` indexes the deck's recorded
/// `p:sldIdLst` presentation order, not lexicographic part-name order.
///
/// Two decks with byte-identical *parts* (same three slide parts, same
/// names, the third carrying a red rectangle) differing only in
/// `p:sldIdLst`: reversing the first and last entries must move the
/// marked slide from index 2 to index 0. Both the "it moved" and the
/// "the other index now holds what used to be at 0" halves are asserted,
/// so a bug that ignored `sldIdLst` entirely (returning slide1 for index
/// 0 in both decks) fails, and so does one that reversed unconditionally.
#[test]
fn slide_index_addresses_presentation_order_not_part_name_order() {
    let normal = build_three_slides_deck(false);
    let swapped = build_three_slides_deck(true);

    let mut normal_engine = open_engine(&normal);
    let mut swapped_engine = open_engine(&swapped);
    assert_eq!(normal_engine.slide_count(), 3);
    assert_eq!(swapped_engine.slide_count(), 3);

    let normal_first = normal_engine.thumbnail_png(0, "{}").expect("normal[0]");
    let normal_last = normal_engine.thumbnail_png(2, "{}").expect("normal[2]");
    let swapped_first = swapped_engine.thumbnail_png(0, "{}").expect("swapped[0]");
    let swapped_last = swapped_engine.thumbnail_png(2, "{}").expect("swapped[2]");

    // The marked slide really does render differently from a blank one:
    // without this the equalities below would be vacuous.
    assert_ne!(
        normal_first, normal_last,
        "the marked slide3 must render differently from the blank slide1 -- \
         if these are equal the marker never painted and this test proves nothing"
    );

    assert_eq!(
        normal_last, swapped_first,
        "swapping p:sldIdLst's first and last entries must move the marked slide to index 0"
    );
    assert_eq!(
        normal_first, swapped_last,
        "...and the blank slide1 to index 2"
    );
    assert_eq!(decoded_size(&normal_last), (256, 144));
}

/// SPEC-14's "render pixels" ceiling reached through `thumbnail_png`, and
/// mapped to the frozen catalog: a hostile `p:sldSz` is harmless at the
/// default `max_edge` (the thumbnail is 256 px on its longest edge no
/// matter what the deck declares) but, at a `max_edge` above native size,
/// RN-REQ-8's no-upscaling rule renders at native scale --- and *that*
/// canvas must be rejected at the named ceiling as `E_RESOURCE` with
/// `details.limit == "pixel_cap"`, not as an internal error.
///
/// This is the one arm of `map_render_slide_error` that is reachable from
/// hostile document bytes rather than from an engine bug, which is why it
/// gets a real deck instead of a unit test.
#[test]
fn hostile_slide_size_is_thumbnailable_but_hits_the_pixel_cap_at_native_scale() {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("minimal");
    const MINIMAL_OTHER_MEMBERS: &[&str] = &[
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
    const ORIGINAL_SLD_SZ: &str = r#"<p:sldSz cx="12192000" cy="6858000"/>"#;

    let mut members = Vec::new();
    for rel in MINIMAL_OTHER_MEMBERS {
        let path = src.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        members.push(compress_member(rel.as_bytes().to_vec(), &bytes));
    }
    let presentation_src = src.join("ppt").join("presentation.xml");
    let original = fs::read(&presentation_src)
        .unwrap_or_else(|e| panic!("read {}: {e}", presentation_src.display()));
    let original = String::from_utf8(original).expect("presentation.xml is UTF-8");
    assert!(
        original.contains(ORIGINAL_SLD_SZ),
        "fixture-src/00_smoke/minimal/ppt/presentation.xml's own p:sldSz text \
         ({ORIGINAL_SLD_SZ:?}) not found verbatim -- fixture drifted, update this test"
    );
    // 20000x720 px at 9525 EMU/px: past SPEC-14's 16384 px/edge ceiling on
    // the long edge, far under the 2^28 px area half (the same value, and
    // the same reasoning, as tests/pixel_cap_e2e.rs).
    let cx = 20_000i64 * 9525;
    let cy = 720i64 * 9525;
    let mutated = original.replace(
        ORIGINAL_SLD_SZ,
        &format!(r#"<p:sldSz cx="{cx}" cy="{cy}"/>"#),
    );
    members.push(compress_member(
        b"ppt/presentation.xml".to_vec(),
        mutated.as_bytes(),
    ));
    let pptx = write_zip(&members).expect("write_zip assembles a valid container");

    let mut engine = open_engine(&pptx);

    // Default max_edge: the ceiling is never approached, because the
    // thumbnail's own canvas is 256 px on its longest edge.
    let thumb = engine
        .thumbnail_png(0, "{}")
        .expect("a 256px thumbnail of a hostile-sized deck is still renderable");
    assert_eq!(
        decoded_size(&thumb),
        (256, 9),
        "20000:720 aspect, fitted to a 256px longest edge"
    );

    // max_edge above native size => no upscaling => native scale =>
    // 20000x720 px => SPEC-14's per-edge ceiling.
    let err = engine
        .thumbnail_png(0, r#"{"max_edge":100000}"#)
        .expect_err("a native-scale 20000x720 canvas must be rejected");
    assert_eq!(err.code(), 4, "E_RESOURCE's catalog number");
    assert_eq!(err.name(), "E_RESOURCE");
    assert!(
        err.record().contains("\"limit\":\"pixel_cap\""),
        "SPEC-14's own error-detail key must reach the caller; got {}",
        err.record()
    );
}
