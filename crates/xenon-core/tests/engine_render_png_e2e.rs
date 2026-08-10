//! SPEC-07 API-REQ-1/26: end-to-end proof of [`xenon_core::engine::Engine::
//! render_png`] on real corpus `.pptx` files, driven **only** through the
//! `Engine` facade — every render in this file starts at
//! `Engine::open(&[Blob{name:"document", ..}], "{}")` and goes through the
//! method under test, never by calling `xenon_core::render`'s own entry
//! points to produce the bytes being checked.
//!
//! `xenon_core::render::render_slide_by_index` *does* appear here, but only
//! as the **oracle** on the other side of an equality assertion: it is the
//! composition `xenon-cli` already calls (SPEC-11 `xenon render`), so
//! asserting byte-equality against it is what pins the two facts a comment
//! could otherwise quietly get wrong — that `Engine::render_png`'s 0-based
//! index (API-REQ-4/5, "indexes are 0-based everywhere (frozen)") maps onto
//! the CLI's 1-based `--slide N` by exactly one, and that both reach the
//! *same* renderer and encoder (`render_slide_png_with_theme`, App K B.10's
//! pinned PNG settings) rather than two paths that could drift.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_core::render::render_slide_by_index;
use xenon_opc::container::{read_inventory, read_member_bytes, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};

fn corpus_pptx(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {}: {e}", path.display()))
}

fn open_engine(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("open real corpus fixture")
}

/// Width, height, and RGBA8 pixels of a PNG — the same decode
/// `render_e2e.rs` already uses, repeated here (rather than shared) because
/// Rust integration tests are separate crates with no shared module.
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

/// The eight-byte PNG signature (ISO/IEC 15948 §5.2) — checked directly on
/// the returned `Vec<u8>` so "real PNG bytes" is proven at the byte level,
/// not only by a decoder that might tolerate a wrapper.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Axis-aligned bounding box `(min_x, min_y, max_x, max_y)` of every
/// non-white pixel, or `None` for an entirely blank canvas.
fn non_white_bbox(width: u32, height: u32, pixels: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (u32::MAX, u32::MAX, 0u32, 0u32);
    let mut found = false;
    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) * 4) as usize;
            if pixels[i..i + 4] != [255, 255, 255, 255] {
                found = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    found.then_some((min_x, min_y, max_x, max_y))
}

/// `corpus/00_smoke/three-slides.pptx` is a real, structurally valid
/// three-slide deck whose three slides are all *empty* (`<p:spTree>` with
/// nothing but the group spine) — verified by reading
/// `tools/fixture-src/00_smoke/three-slides/ppt/slides/slide1.xml`, and
/// confirmed the hard way when this file's first draft asserted a
/// non-blank render and failed. That makes it perfect for count/range
/// tests and useless for proving that a slide *index* selects the slide it
/// claims to: three identical blank canvases are equal no matter which
/// index produced them.
///
/// So this helper builds a real variant of it in memory: each of the three
/// slides gets one solid-red rectangle at a **different horizontal third**
/// of the canvas, via the same real `xenon-opc` reader+writer round trip
/// `verify_document_e2e.rs`'s own `with_replaced_member` already uses
/// (untouched members raw-copied with their original method/CRC, only the
/// rewritten ones freshly Deflate-compressed — IO-REQ-6/7). The result is
/// a genuine `.pptx` that `Engine::open` opens like any other, and whose
/// rendered slides are distinguishable by *where the ink is*, so an
/// off-by-one or an ignored index is directly visible.
fn three_slides_with_distinct_shapes() -> Vec<u8> {
    let original = corpus_pptx("three-slides.pptx");
    let limits = OpcLimits::default();
    let inventory = read_inventory(&original, &limits).expect("read the fixture's own inventory");

    // Thirds of the 12192000 x 6858000 EMU canvas this fixture declares.
    let offsets = [
        ("slide1.xml", 0i64),
        ("slide2.xml", 4_064_000),
        ("slide3.xml", 8_128_000),
    ];

    let mut members = Vec::with_capacity(inventory.members.len());
    let mut rewritten = 0usize;
    for entry in &inventory.members {
        let name = String::from_utf8_lossy(&entry.name_raw).to_string();
        let offset = offsets
            .iter()
            .find(|(leaf, _)| name.ends_with(leaf))
            .map(|(_, off)| *off);
        match offset {
            Some(off_x) => {
                let xml = read_member_bytes(&original, entry, &limits)
                    .unwrap_or_else(|e| panic!("inflate {name}: {e}"));
                let xml = String::from_utf8(xml.bytes).expect("slide XML is UTF-8");
                let patched = inject_red_rect(&xml, off_x);
                members.push(compress_member(entry.name_raw.clone(), patched.as_bytes()));
                rewritten += 1;
            }
            None => {
                let raw = read_member_raw_bytes(&original, entry, &limits)
                    .unwrap_or_else(|e| panic!("raw-copy {name}: {e}"));
                members.push(RawMember {
                    name: entry.name_raw.clone(),
                    method: entry.method,
                    crc32: entry.crc32,
                    compressed: raw.bytes,
                    uncompressed_size: entry.uncompressed_size,
                });
            }
        }
    }
    assert_eq!(
        rewritten, 3,
        "all three slide parts must have been rewritten"
    );
    write_zip(&members).expect("reassemble a real, structurally valid ZIP/OPC container")
}

/// Insert one solid-red rectangle at `off_x` EMU right after `slide_xml`'s
/// empty `<p:grpSpPr/>` — the same anchor point (and the same
/// known-good-sibling-order reasoning) `verify_document_e2e.rs`'s own
/// injector uses. A solid fill, not the `<a:noFill/>` that injector uses,
/// because `render_slide_png_with_theme` paints only what a shape actually
/// authors: an unfilled, unstroked rectangle would render nothing at all
/// and defeat the point.
fn inject_red_rect(slide_xml: &str, off_x: i64) -> String {
    const RED_RECT_TEMPLATE: &str = concat!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Rect 1"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>"#,
        r#"<p:spPr><a:xfrm><a:off x="OFF_X" y="1000000"/>"#,
        r#"<a:ext cx="2032000" cy="2286000"/></a:xfrm>"#,
        r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#,
        r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></p:spPr>"#,
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody></p:sp>"#,
    );
    let marker = "<p:grpSpPr/>";
    assert_eq!(
        slide_xml.matches(marker).count(),
        1,
        "expected exactly one empty <p:grpSpPr/> to anchor the injected shape after: {slide_xml}"
    );
    let shape = RED_RECT_TEMPLATE.replace("OFF_X", &off_x.to_string());
    slide_xml.replacen(marker, &format!("{marker}{shape}"), 1)
}

/// The headline end-to-end fact: a real `.pptx` opened through
/// `Engine::open` renders through `Engine::render_png` itself to real,
/// decodable, correctly-sized, non-blank PNG bytes.
#[test]
fn engine_render_png_returns_real_decodable_non_blank_png_bytes() {
    let bytes = three_slides_with_distinct_shapes();
    let mut engine = open_engine(&bytes);

    let png = engine.render_png(0, "{}").expect("render slide 0");

    assert_eq!(
        png.get(..8),
        Some(&PNG_SIGNATURE[..]),
        "render_png must return actual PNG bytes"
    );
    let (w, h, pixels) = decode_png(&png);
    // 12192000 x 6858000 EMU at 9525 EMU/px (RN-INV-2) — the same slide
    // size `model_view {"kind":"meta"}` reports for this fixture.
    assert_eq!((w, h), (1280, 720), "slide size in device pixels");
    assert_eq!(pixels.len() as u32, w * h * 4, "RGBA8 buffer size");
    assert!(
        non_white_bbox(w, h, &pixels).is_some(),
        "a slide carrying a real filled shape must not rasterize to a blank white canvas"
    );
}

/// API-REQ-4/5's frozen 0-based indexing, against SPEC-11's 1-based
/// `--slide N`: `Engine::render_png(i, "{}")` must be **byte-identical** to
/// the CLI composition's `slide_index_1based = i + 1`, for every slide of a
/// three-slide deck. Byte-identity (not "both are PNGs of the same size")
/// simultaneously proves the off-by-one mapping and that both routes reach
/// the same renderer/encoder.
#[test]
fn engine_render_png_index_is_zero_based_against_the_cli_one_based_oracle() {
    let bytes = three_slides_with_distinct_shapes();
    let mut engine = open_engine(&bytes);
    assert_eq!(engine.slide_count(), 3, "fixture precondition");

    for i in 0..3u32 {
        let via_engine = engine
            .render_png(i, "{}")
            .unwrap_or_else(|e| panic!("render_png({i}): {e}"));
        let via_cli = render_slide_by_index(&bytes, Some(i + 1), None, Some("png"))
            .unwrap_or_else(|e| panic!("render_slide_by_index({}): {e}", i + 1));
        assert_eq!(
            via_engine,
            via_cli,
            "Engine::render_png({i}) must equal the CLI's --slide {}",
            i + 1
        );
    }
}

/// The index must actually *select the right slide*, which byte-equality
/// against an oracle cannot prove on its own (if the oracle shared the same
/// off-by-one, both would agree and both would be wrong). Each of this
/// deck's three slides carries a filled rectangle in a different horizontal
/// third of the canvas, so the rendered ink's own position says which slide
/// was drawn: `render_png(0)` must put ink on the left, `render_png(1)` in
/// the middle, `render_png(2)` on the right — strictly increasing, in that
/// order.
#[test]
fn engine_render_png_renders_the_slide_its_index_names_not_a_neighbour() {
    let bytes = three_slides_with_distinct_shapes();
    let mut engine = open_engine(&bytes);

    let mut boxes = Vec::new();
    for i in 0..3u32 {
        let png = engine
            .render_png(i, "{}")
            .unwrap_or_else(|e| panic!("render_png({i}): {e}"));
        let (w, h, pixels) = decode_png(&png);
        let bbox = non_white_bbox(w, h, &pixels)
            .unwrap_or_else(|| panic!("slide {i} rendered blank; its rectangle is missing"));
        boxes.push(bbox);
    }

    // Left third, middle third, right third — the EMU offsets
    // `three_slides_with_distinct_shapes` injected, in slide order.
    assert!(
        boxes[0].0 < boxes[1].0 && boxes[1].0 < boxes[2].0,
        "ink must move left-to-right as the slide index advances, got {boxes:?}"
    );
    assert!(
        boxes[0].2 < boxes[1].2 && boxes[1].2 < boxes[2].2,
        "each slide's rectangle must end further right than the previous one, got {boxes:?}"
    );
}

/// The `"scale"` option, in both spellings SPEC-07's own chapter uses (the
/// Rust sketch's JSON number, the WASM worker protocol's JSON string), each
/// byte-identical to the CLI's own `--scale 2.0` and each doubling the
/// canvas against the default — so this proves the option is *threaded
/// through to the renderer*, not merely parsed and dropped.
#[test]
fn engine_render_png_honors_the_scale_option_in_both_json_spellings() {
    let bytes = three_slides_with_distinct_shapes();
    let mut engine = open_engine(&bytes);

    let unscaled = engine.render_png(0, "{}").expect("default scale");
    let (w1, h1, _) = decode_png(&unscaled);

    let via_string = engine
        .render_png(0, r#"{"scale":"2.0"}"#)
        .expect("string-spelled scale");
    let via_number = engine
        .render_png(0, r#"{"scale":2.0}"#)
        .expect("number-spelled scale");
    let via_cli = render_slide_by_index(&bytes, Some(1), Some("2.0"), Some("png"))
        .expect("CLI --scale 2.0 oracle");

    assert_eq!(
        via_string, via_cli,
        "string scale must match the CLI oracle"
    );
    assert_eq!(
        via_number, via_string,
        "the JSON-number and JSON-string spellings of \"scale\" must agree byte-for-byte"
    );
    assert_ne!(
        via_string, unscaled,
        "scale 2.0 must not produce the scale-1.0 image"
    );

    let (w2, h2, _) = decode_png(&via_string);
    assert_eq!((w2, h2), (w1 * 2, h1 * 2), "scale 2.0 doubles the canvas");
}

/// Unknown option fields are ignored (API-REQ-28's forward-compatibility
/// rule), all the way through the real method: an options object carrying
/// fields this slice has never heard of must render exactly what `"{}"`
/// renders, and one that *also* carries a real `"scale"` must still honor it.
#[test]
fn engine_render_png_ignores_unknown_option_fields_without_changing_output() {
    let bytes = corpus_pptx("one-title.pptx");
    let mut engine = open_engine(&bytes);

    let plain = engine.render_png(0, "{}").expect("plain");
    let with_noise = engine
        .render_png(0, r#"{"future":{"a":[1,2,null]},"dpi":300,"raster":true}"#)
        .expect("unknown fields must be ignored, not rejected");
    assert_eq!(plain, with_noise);

    let noisy_scale = engine
        .render_png(0, r#"{"future":[1],"scale":"1.5","tail":"x"}"#)
        .expect("unknown fields around a real scale");
    let cli_scale =
        render_slide_by_index(&bytes, Some(1), Some("1.5"), Some("png")).expect("CLI oracle");
    assert_eq!(noisy_scale, cli_scale);
}

/// SPEC-07's own edge-case list: "slide index out of range (`E_RANGE`)".
/// The first out-of-range index is exactly `slide_count()` because the
/// index space is 0-based — asserted against the live `slide_count()`, so
/// the two can never drift apart silently.
#[test]
fn engine_render_png_rejects_an_out_of_range_index_with_e_range() {
    let bytes = corpus_pptx("three-slides.pptx");
    let mut engine = open_engine(&bytes);
    let count = engine.slide_count();
    assert_eq!(count, 3, "fixture precondition");

    // The last valid index must still succeed...
    engine
        .render_png(count - 1, "{}")
        .expect("the last 0-based index must be in range");

    // ...and the very next one must not.
    for out_of_range in [count, count + 1, u32::MAX] {
        let err = engine
            .render_png(out_of_range, "{}")
            .expect_err("index at or past slide_count must be rejected");
        assert_eq!(err.code(), 6, "index {out_of_range}");
        assert_eq!(err.name(), "E_RANGE", "index {out_of_range}");
        assert_eq!(err.stage(), "render_png", "index {out_of_range}");
        assert!(
            err.record().contains(r#""available":3"#),
            "the record must name the real slide count: {}",
            err.record()
        );
    }
}

/// A deck with exactly one slide: index 0 renders, index 1 is `E_RANGE`.
/// Guards against a range check that happens to be right only for the
/// three-slide fixture (e.g. a hardcoded bound).
#[test]
fn engine_render_png_range_bound_tracks_the_actual_deck_not_a_constant() {
    let bytes = corpus_pptx("one-title.pptx");
    let mut engine = open_engine(&bytes);
    assert_eq!(engine.slide_count(), 1, "fixture precondition");

    engine
        .render_png(0, "{}")
        .expect("slide 0 of a 1-slide deck");
    let err = engine
        .render_png(1, "{}")
        .expect_err("slide 1 of a 1-slide deck must be out of range");
    assert_eq!(err.code(), 6);
    assert!(
        err.record().contains(r#""available":1"#),
        "{}",
        err.record()
    );
}

/// Argument validation happens **pre-dispatch** (SPEC-07 §Security: "every
/// argument validated pre-dispatch (`E_INVALID_ARG`)"), reported through
/// the real method rather than only through the options parser's own unit
/// tests.
#[test]
fn engine_render_png_rejects_malformed_opts_json_with_e_invalid_arg() {
    let bytes = corpus_pptx("minimal.pptx");
    let mut engine = open_engine(&bytes);

    for opts in [
        "",
        "not json",
        "[]",
        r#"{"scale":"0"}"#,
        r#"{"scale":"16.5"}"#,
        r#"{"scale":-2}"#,
        r#"{"scale":null}"#,
    ] {
        let err = engine
            .render_png(0, opts)
            .expect_err("malformed opts_json must be rejected");
        assert_eq!(err.code(), 1, "opts {opts:?}");
        assert_eq!(err.name(), "E_INVALID_ARG", "opts {opts:?}");
        assert_eq!(err.stage(), "render_png", "opts {opts:?}");
    }
}

/// An invalid argument must be rejected *before* any rendering is
/// attempted — so a bad `"scale"` combined with an out-of-range index
/// reports the argument failure, and (the part that actually matters) a bad
/// `"scale"` on a *valid* index leaves the engine able to render normally
/// afterwards: the failed call must not have consumed or corrupted the
/// retained document bytes.
#[test]
fn engine_render_png_recovers_normally_after_a_rejected_call() {
    let bytes = three_slides_with_distinct_shapes();
    let mut engine = open_engine(&bytes);

    let good_before = engine.render_png(1, "{}").expect("baseline render");
    let _ = engine
        .render_png(1, r#"{"scale":"99"}"#)
        .expect_err("out-of-range scale must be rejected");
    let _ = engine
        .render_png(99, "{}")
        .expect_err("out-of-range index must be rejected");
    let good_after = engine
        .render_png(1, "{}")
        .expect("render after two failures");

    assert_eq!(
        good_before, good_after,
        "a rejected call must leave later renders byte-identical"
    );
}

/// API-REQ-26: "Per-slide results are byte-identical regardless of call
/// order or interleaving." Rendered in a deliberately scrambled order on
/// one engine, and compared against a *fresh* engine rendering each slide
/// as its very first operation — so neither call order within an engine nor
/// prior-call state can change a slide's bytes.
#[test]
fn engine_render_png_results_are_independent_of_call_order() {
    let bytes = three_slides_with_distinct_shapes();

    let mut scrambled = open_engine(&bytes);
    let s2_first = scrambled.render_png(2, "{}").expect("slide 2");
    let s0_mid = scrambled.render_png(0, "{}").expect("slide 0");
    let _scaled = scrambled
        .render_png(1, r#"{"scale":"1.5"}"#)
        .expect("an interleaved scaled render");
    let s2_again = scrambled.render_png(2, "{}").expect("slide 2 again");
    let s1_last = scrambled.render_png(1, "{}").expect("slide 1");

    assert_eq!(
        s2_first, s2_again,
        "repeating a call must be byte-identical"
    );

    for (index, expected) in [(0u32, &s0_mid), (1, &s1_last), (2, &s2_first)] {
        let mut fresh = open_engine(&bytes);
        let first_call = fresh
            .render_png(index, "{}")
            .unwrap_or_else(|e| panic!("fresh engine slide {index}: {e}"));
        assert_eq!(
            &first_call, expected,
            "slide {index} must render identically as a first call and mid-sequence"
        );
    }
}
