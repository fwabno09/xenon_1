//! Real-`.pptx`-bytes, real-public-API end-to-end proof that a
//! `p:graphicFrame` carrying DrawingML's own table graphic-data
//! (`a:graphicData@uri` = `xenon_core::table::TABLE_GRAPHIC_DATA_URI`,
//! payload `a:tbl`) actually reaches the canvas.
//!
//! Before `xenon_core::table` existed, every `p:graphicFrame` was
//! classified unpaintable (`xenon_core::shape_kind::slide_unpaintable_ids`)
//! and dropped from the scene outright by
//! `xenon_core::render::resolve_slide_render_inputs`, so a slide whose
//! *only* content is a table rendered as a completely blank canvas --
//! measured against a real PowerPoint PNG export of the same slide, the
//! entire table (cell grid, cell text) was missing. These tests pin the
//! three things that must now be true instead, each at a coordinate
//! derived from the fixture's own authored EMU geometry rather than from
//! eyeballing the output:
//!
//! 1. the cell grid's own interior **horizontal** rules paint,
//! 2. the cell grid's own interior **vertical** rules paint,
//! 3. each cell's own `a:txBody` text paints inside that cell's box.
//!
//! Deliberately a **brand-new file** rather than an addition to
//! `render_e2e.rs`: this project's own established precedent
//! (`preset_geometry_shapes.rs`'s and `stroke_existence_fallback_e2e.rs`'s
//! own doc comments) is to open a standalone file rather than touch one
//! with concurrent work in flight, and the zip/PNG helpers below are
//! intentionally self-contained copies for that same reason (integration
//! test files are separate crates -- there is no shared `tests/common`
//! module to import from).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::render_slide_png_with_theme;
use xenon_layout::math::SCALE_FX_ONE;

/// `Test_Examples/google_slides/{name}` -- this repo's own untracked, ad
/// hoc, not-rights-cleared local corpus (`Test_Examples/README.md`).
/// Same "`None` + a `SKIPPED` line rather than a panic" posture as
/// `render_bg_image_e2e.rs`'s own identically shaped helper, so this
/// suite still passes cleanly on a machine without the corpus populated.
fn google_slides_fixture_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("Test_Examples")
        .join("google_slides")
        .join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/google_slides/{name} not present (ad hoc, \
             untracked, not-rights-cleared local corpus -- see \
             Test_Examples/README.md; this test only runs on a machine that has \
             that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

/// Count pixels inside the half-open device-pixel rect `[x0, x1) x [y0,
/// y1)` whose maximum RGB channel is at or below `max_channel` -- i.e.
/// "visibly darker than the white slide background". Deliberately a
/// *count* rather than a single-pixel probe: a one-pixel assertion is
/// brittle against a half-pixel anti-aliasing shift, while "at least N
/// dark pixels along this whole rule" stays true for any reasonable
/// rasterization of the same line.
fn dark_pixels_in(
    pixels: &[u8],
    width: u32,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    max_channel: u8,
) -> usize {
    let mut n = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * width + x) * 4) as usize;
            let (r, g, b) = (pixels[i], pixels[i + 1], pixels[i + 2]);
            if r.max(g).max(b) <= max_channel {
                n += 1;
            }
        }
    }
    n
}

/// The fixture: `gslides_004_table_heavy_3sl.pptx` slide1 is a 12192000 x
/// 6858000 EMU slide whose entire `p:spTree` is one `p:graphicFrame` at
/// `off=(685800, 900000)`, `ext=(7772400, 4400000)`, holding a 2-column x
/// 3-row `a:tbl` (`a:gridCol@w` = 3886200 each, `a:tr@h` = 1466667 each).
/// At scale 1 (9525 EMU/px) that puts the grid's own rules at exactly:
/// verticals x = 72, 480, 888; horizontals y = 94.49, 248.49, 402.49,
/// 556.49 -- the coordinates every assertion below is derived from (never
/// read back off a rendered image).
const TABLE_FIXTURE: &str = "gslides_004_table_heavy_3sl.pptx";

#[test]
fn real_world_table_heavy_slide1_paints_its_interior_horizontal_cell_rules() {
    let Some(bytes) = google_slides_fixture_or_skip(TABLE_FIXTURE) else {
        return;
    };
    let png = render_slide_png_with_theme(&bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
        .expect("renders the table slide");
    let (w, h, px) = decode_png(&png);
    assert_eq!((w, h), (1280, 720), "fixture slide size at scale 1");

    // The row-1/row-2 boundary (authored y = 900000 + 1466667 EMU =
    // 248.49px) sampled across the *interior* of column 1 only, well
    // clear of both vertical rules and of any cell text.
    let on_rule = dark_pixels_in(&px, w, 120, 247, 440, 250, 96);
    assert!(
        on_rule >= 250,
        "the row-1/row-2 cell rule must paint across column 1's interior \
         (expected >=250 dark px in a 320x3 band centered on it, found \
         {on_rule}) -- a blank band here is the whole-table-missing bug"
    );

    // Guard against "the renderer just filled the frame dark": a band
    // three quarters of the way down row 2, far from every rule, must
    // stay background-white.
    let off_rule = dark_pixels_in(&px, w, 120, 330, 440, 333, 96);
    assert_eq!(
        off_rule, 0,
        "cell interiors must stay unpainted (this fixture authors no cell \
         fill at all) -- found {off_rule} dark px mid-row"
    );
}

#[test]
fn real_world_table_heavy_slide1_paints_its_interior_vertical_cell_rules() {
    let Some(bytes) = google_slides_fixture_or_skip(TABLE_FIXTURE) else {
        return;
    };
    let png = render_slide_png_with_theme(&bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
        .expect("renders the table slide");
    let (w, _h, px) = decode_png(&png);

    // The column-1/column-2 boundary: authored x = 685800 + 3886200 EMU =
    // exactly 480.0px. Sampled down row 2's interior (rows 260..390),
    // clear of every horizontal rule and of any cell text.
    //
    // This engine resolves geometry to integer device pixels before paint
    // (`emu_to_px_scaled`), so a hairline rule occupies exactly one whole
    // column -- column 480, the one the true hairline covers most
    // (`xenon_core::table::push_cell_rules` explains the rule). Real
    // PowerPoint instead anti-aliases this particular rule across columns
    // 479 and 480 at 50% each, because the authored edge lands exactly on
    // a pixel boundary; that residual is a documented consequence of the
    // engine's integer-pixel geometry and is asserted here as the
    // *current, intended* behavior rather than papered over.
    let solid = dark_pixels_in(&px, w, 480, 260, 481, 390, 64);
    assert_eq!(
        solid, 130,
        "the column-1/column-2 rule must paint column 480 solid down all 130 \
         sampled rows of row 2's interior, found {solid}"
    );
    // ...and exactly one column wide: the neighbouring columns must stay
    // background-white. A regression to the earlier stroke-based grid
    // (which straddled two columns and over-darkened shared interior
    // edges by compositing two 50%-covered passes) would fail here.
    let neighbours = dark_pixels_in(&px, w, 479, 260, 480, 390, 250)
        + dark_pixels_in(&px, w, 481, 260, 482, 390, 250);
    assert_eq!(
        neighbours, 0,
        "a hairline rule must occupy exactly one device column; found \
         {neighbours} painted px in the two neighbouring columns"
    );
}

#[test]
fn real_world_table_heavy_slide1_paints_each_cells_own_text() {
    let Some(bytes) = google_slides_fixture_or_skip(TABLE_FIXTURE) else {
        return;
    };
    let png = render_slide_png_with_theme(&bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
        .expect("renders the table slide");
    let (w, _h, px) = decode_png(&png);

    // Each cell's own text box starts at that cell's own left edge plus
    // the ECMA default `a:tcPr@marL` (91440 EMU = 9.6px) and its own top
    // edge plus `@marT` (45720 EMU = 4.8px). Sampling a generous box that
    // covers the first line of each of the six cells' own text.
    let cells: [(u32, u32, &str); 6] = [
        (72, 94, "row 1 / col 1"),
        (480, 94, "row 1 / col 2"),
        (72, 248, "row 2 / col 1"),
        (480, 248, "row 2 / col 2"),
        (72, 402, "row 3 / col 1"),
        (480, 402, "row 3 / col 2"),
    ];
    for (cx, cy, label) in cells {
        // x: left edge + marL .. + 200px; y: top edge + marT .. + 32px --
        // deliberately excludes the cell's own top/left rules.
        let glyph_px = dark_pixels_in(&px, w, cx + 12, cy + 6, cx + 212, cy + 34, 128);
        assert!(
            glyph_px >= 60,
            "{label}'s own a:txBody text must paint inside its cell \
             (expected >=60 dark glyph px, found {glyph_px})"
        );
    }
}
