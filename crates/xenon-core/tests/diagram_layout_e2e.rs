//! Real-file coverage for laying out a SmartArt diagram whose drawing
//! part carries no geometry (`xenon_core::diagram_layout`).
//!
//! `Test_Examples/pptx/lo_sd_table-list.pptx` ships
//! `ppt/diagrams/drawing1.xml` as a 436-byte empty shell — a `dsp:spTree`
//! holding a `dsp:nvGrpSpPr` and nothing else, zero `dsp:sp`, zero
//! `a:xfrm`. The engine's whole SmartArt path reads that part, so this
//! frame painted nothing at all and the slide was the corpus's worst
//! fixture at `blur_abs` 47.616 with 0.00% of PowerPoint's own ink
//! covered.
//!
//! The layout (`hList3`, "Table List") is four bands: a `roof` across the
//! top 30%, a `pillars` row from 30% to 93% split equally among its
//! children, and a `base` across the bottom 7%. Those fractions are the
//! layout definition's own `dgm:constr` values, and the presentation tree
//! that says which node is which is already resolved inside `data1.xml`.
//!
//! **Every expected value below is read out of PowerPoint's own
//! COM-exported 960x720 PNG of this slide, at the same pixel** — never
//! captured from this engine's output.
//!
//! The `BANDS`/`OUTSIDE` sample points all sit in flat fill, clear of
//! any glyph, so they measure the boxes and their colours and nothing
//! else. Where the glyphs land is pinned separately, and against the
//! same export, by
//! [`real_world_lo_sd_table_list_centres_its_text_where_powerpoint_does`].
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::render_slide_png_with_theme;
use xenon_layout::math::SCALE_FX_ONE;

/// `Test_Examples/pptx/{name}` — this repo's own untracked, ad hoc,
/// not-rights-cleared local corpus (`Test_Examples/README.md`). Copied
/// (not imported — integration test files are separate crates, no shared
/// `tests/common` module exists) from `render_e2e.rs`'s own identically
/// named helper: `None`, with a `SKIPPED` message, rather than a panic,
/// on a machine without the corpus populated.
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("Test_Examples")
        .join("pptx")
        .join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/pptx/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md; this \
             test only runs on a machine that has that folder populated)"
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

/// `(x, y, PowerPoint's own exported RGB there, label)`.
///
/// The frame is 640x426.7 device px at (160, 146.7), so `roof` spans
/// y 147..274, `pillars` y 277..542 split at x 480, and `base`
/// y 543..573. Two points per band, on both sides of the pillar split,
/// so a diagram that resolved only one band — or divided the row
/// unequally — could not pass. `dkBgShp` is `accent1` (4F81BD) shaded to
/// 80%; `node1` is `accent1` untouched.
const BANDS: &[(u32, u32, [u8; 3], &str)] = &[
    (250, 165, [71, 116, 171], "roof, left of centre (dkBgShp)"),
    (700, 165, [71, 116, 171], "roof, right of centre (dkBgShp)"),
    (250, 520, [79, 129, 189], "pillar1, the left half of the row (node1)"),
    (700, 520, [79, 129, 189], "pillarX, the right half of the row (node1)"),
    (400, 558, [71, 116, 171], "base, the bottom 7% band (dkBgShp)"),
];

/// Points outside the frame, which must stay the slide's own white
/// however the diagram is laid out. A layout that sized its root to
/// anything but the frame's own `a:ext` would bleed into at least one of
/// these.
const OUTSIDE: &[(u32, u32, &str)] = &[
    (400, 140, "above the frame's top edge"),
    (400, 600, "below the frame's bottom edge"),
    (120, 300, "left of the frame's left edge"),
];

#[test]
fn real_world_lo_sd_table_list_lays_out_hlist3_from_its_layout_definition() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_table-list.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (960, 720),
        "4:3 slide at scale 1.0 per its own sldSz -- the sample coordinates below are \
         in this exact device grid and are meaningless in any other"
    );
    let px = |x: u32, y: u32| -> [u8; 3] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };

    for &(x, y, expected, label) in BANDS {
        assert_eq!(
            px(x, y),
            expected,
            "({x}, {y}) {label}: PowerPoint's own export reads {expected:?} there. \
             Plain white means the diagram resolved no shapes at all -- the drawing \
             part is an empty shell, so this band exists only if \
             diagram_layout::synthesize_diagram_shapes laid it out."
        );
    }
    for &(x, y, label) in OUTSIDE {
        assert_eq!(
            px(x, y),
            [255, 255, 255],
            "({x}, {y}) {label}: must stay the slide's own white -- the laid-out \
             diagram may not extend past the graphic frame's own a:ext"
        );
    }
}

/// The white-glyph ink box inside `(x0, y0)..=(x1, y1)`, as the two sums
/// `(min_x + max_x, min_y + max_y)` — twice the ink's own centre, in
/// integers, so a half-pixel centre needs no float comparison.
///
/// "White" is `min(R, G, B) > 200`, which separates the `lt1` glyph fill
/// from the `accent1` band under it (`min` there is 79) in both
/// PowerPoint's export and this engine's. Each window is inset from its
/// band so the band's own white outline — and the white divider between
/// the two pillars — stays outside it.
fn white_ink_centre_sums(pixels: &[u8], width: u32, rect: (u32, u32, u32, u32)) -> (u32, u32) {
    let (x0, y0, x1, y1) = rect;
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (u32::MAX, 0u32, u32::MAX, 0u32);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let i = ((y * width + x) * 4) as usize;
            if pixels[i].min(pixels[i + 1]).min(pixels[i + 2]) > 200 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    assert!(min_x <= max_x, "no white ink at all in {rect:?}");
    (min_x + max_x, min_y + max_y)
}

/// **Where PowerPoint puts this diagram's three labels, measured off its
/// own export.**
///
/// `hList3` gives every text node `<dgm:alg type="tx"/>` with no
/// `dgm:param` children, and that algorithm's own defaults are
/// `txAnchorVert="mid"` / `parTxLTRAlign="ctr"` — so all three labels
/// belong centred both ways in their bands, which is exactly what
/// PowerPoint's own 960x720 COM export of this slide shows: "Parent"'s
/// white ink spans x 387..575, y 185..231; "Child 1"'s x 204..435,
/// y 375..433; "Child 2"'s x 524..755, y 375..433.
///
/// **Every number below is read out of that PNG at that pixel**, never
/// captured from this engine. The 3px tolerance covers two known,
/// separately disclosed gaps that move the ink's *extent* without moving
/// its centre: this engine shapes against Carlito where PowerPoint used
/// Calibri, and its constraint-only font fit lands the roof at 53pt
/// against PowerPoint's ~55 (`fit_font_size_centipt`'s own note).
///
/// Before diagram text was placed in a text box at all, this render put
/// "Parent"'s ink at x 175..356, y 174..218 — centre sums (531, 392)
/// against PowerPoint's (962, 416). The three assertions below therefore
/// separate the fix from its absence by hundreds of pixels, not by the
/// tolerance.
#[test]
fn real_world_lo_sd_table_list_centres_its_text_where_powerpoint_does() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_table-list.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!((width, height), (960, 720));

    // (window inset inside the band, PowerPoint's own (x, y) centre sums,
    // label). Roof is y 147..274 and pillars y 277..542, split at x 480;
    // every window keeps 5px clear of those edges.
    let cases: &[((u32, u32, u32, u32), (u32, u32), &str)] = &[
        ((170, 155, 790, 265), (962, 416), "\"Parent\" across the roof"),
        ((170, 285, 470, 535), (639, 808), "\"Child 1\" in the left pillar"),
        ((490, 285, 790, 535), (1279, 808), "\"Child 2\" in the right pillar"),
    ];
    for &(rect, (want_x, want_y), label) in cases {
        let (got_x, got_y) = white_ink_centre_sums(&pixels, width, rect);
        assert!(
            got_x.abs_diff(want_x) <= 6 && got_y.abs_diff(want_y) <= 6,
            "{label}: ink centre sums (min+max) are ({got_x}, {got_y}); \
             PowerPoint's own export reads ({want_x}, {want_y}). Tolerance is \
             6, i.e. 3px of centre."
        );
    }
}

/// The refusal, pinned on a real file rather than a synthetic one.
///
/// `lo_sd_smartart-org-chart2.pptx` is also an empty-shell diagram and
/// also reaches the fallback, but its layout is `orgChart1`, which needs
/// the `hierRoot`/`hierChild`/`conn` algorithm family this module does
/// not implement. It must keep painting nothing.
///
/// That is a deliberate choice, not an oversight: a blank frame is an
/// obvious failure a reader can see, while a diagram laid out by the
/// wrong algorithm looks authoritative and would have to be disbelieved
/// pixel by pixel. The gate is on the layout's own `uniqueId` rather than
/// on the algorithm names it happens to use, because four of this
/// corpus's five empty-shell diagrams name only algorithms `hList3` also
/// uses while still needing constraint machinery this module lacks.
#[test]
fn real_world_lo_sd_smartart_org_chart2_is_refused_rather_than_laid_out_wrongly() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_smartart-org-chart2.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!((width, height), (960, 720));
    let non_white = pixels
        .chunks_exact(4)
        .filter(|p| p[0..3] != [255, 255, 255])
        .count();
    assert_eq!(
        non_white, 0,
        "an orgChart1 diagram must resolve NO shapes -- painting it with the four \
         algorithms hList3 needs would place every node confidently wrong. If this \
         starts failing because org charts were genuinely implemented, replace this \
         test with real pixel pins against PowerPoint; do not simply delete it."
    );
}

/// `(x, y, PowerPoint's own exported RGB there, label)` for
/// `lo_sd_smartart-linear-rule-vert.pptx`, the corpus's `list1`
/// ("Vertical Box List") fixture — a `roundRect` per item over a
/// full-width outlined `rect` that the negative space pulls up over it.
///
/// **Every value is read out of PowerPoint's own COM-exported 960x720 PNG
/// of this slide, at the same pixel**, and every one of these fifteen
/// points is currently an exact match. They are chosen to sit in flat
/// fill, at least 4px clear of any edge this engine's disclosed ~5px
/// `primFontSz` residual could move (see `diagram_layout`'s own module
/// doc), and clear of every glyph.
///
/// Three of them are load-bearing beyond "the diagram exists":
///
///   - `(70, 200)` and `(70, 250)` are inside `parentLeftMargin`, the
///     5%-wide spacer that pushes each rounded rectangle right. It
///     carries `presStyleLbl="node1"` — the *same* label as the rectangle
///     — so without `dgm:shape@hideGeom="1"` it paints an accent1 slab
///     there. PowerPoint's export is white.
///   - `(400, 260)` is in the band where `childText`'s box overlaps the
///     rounded rectangle above it. `childText`'s `conFgAcc1` fill is
///     `lt1`, so painting it in tree order rather than at its own
///     `zOrderOff="-2"` turns this pixel white.
const LIST1_BANDS: &[(u32, u32, [u8; 3], &str)] = &[
    (150, 230, [79, 129, 189], "row 1 rounded rect, left end"),
    (400, 230, [79, 129, 189], "row 1 rounded rect, middle"),
    (650, 230, [79, 129, 189], "row 1 rounded rect, right end"),
    (400, 260, [79, 129, 189], "row 1 rect, under childText's own box"),
    (400, 386, [79, 129, 189], "row 2 rounded rect"),
    (400, 415, [79, 129, 189], "row 2 rounded rect, lower half"),
    (150, 590, [79, 129, 189], "row 3 rounded rect, left end"),
    (650, 590, [79, 129, 189], "row 3 rounded rect, right end"),
    (400, 541, [79, 129, 189], "row 3 rounded rect, middle"),
    (70, 200, [255, 255, 255], "parentLeftMargin, row 1 (hideGeom)"),
    (70, 250, [255, 255, 255], "parentLeftMargin, row 1 lower (hideGeom)"),
    (800, 250, [255, 255, 255], "childText interior, right of the rect"),
    (850, 300, [255, 255, 255], "childText interior, right of the rect"),
    (400, 150, [255, 255, 255], "above the frame's top edge"),
    (400, 660, [255, 255, 255], "below the frame's bottom edge"),
];

/// `list1` laid out from its own constraint list, pinned against
/// PowerPoint.
///
/// Before this, `lo_sd_smartart-linear-rule-vert.pptx` painted **nothing
/// at all** — its `ppt/diagrams/drawing1.xml` is the same 436-byte empty
/// shell `lo_sd_table-list.pptx` ships — and it was the corpus's worst
/// remaining fixture at `blur_abs` 37.201 with 0.00% of PowerPoint's own
/// ink covered.
///
/// The whole layout follows from three numbers in `layout1.xml`'s root
/// `constrLst`, applied to the frame's own 8229600x4525963 `a:ext`:
/// each row is `0.82 * primFontSz` tall, each `negativeSpace` is
/// `-0.41 * primFontSz`, each `childText` is `0.70 * primFontSz`, and
/// `primFontSz` is whatever makes the three of them fill the frame. That
/// the negative space is exactly *half* a row is visible in PowerPoint's
/// own export as each rounded rectangle's vertical centre landing on the
/// top edge of the outlined box below it, on all three rows.
#[test]
fn real_world_lo_sd_smartart_linear_rule_vert_lays_out_list1_from_its_layout_definition() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_smartart-linear-rule-vert.pptx")
    else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (960, 720),
        "4:3 slide at scale 1.0 per its own sldSz -- the sample coordinates below are \
         in this exact device grid and are meaningless in any other"
    );
    let px = |x: u32, y: u32| -> [u8; 3] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };
    for &(x, y, expected, label) in LIST1_BANDS {
        assert_eq!(
            px(x, y),
            expected,
            "({x}, {y}) {label}: PowerPoint's own export reads {expected:?} there. \
             Plain white where a band is expected means the diagram resolved no \
             shapes at all -- the drawing part is an empty shell, so every rectangle \
             on this slide exists only if diagram_layout::synthesize_diagram_shapes \
             laid it out."
        );
    }

    // The full-width `childText` boxes are the only thing on this slide
    // that reaches the frame's own left and right edges, so the accent1
    // ink's horizontal extent measures them directly. PowerPoint's own
    // export puts their 3px strokes at x 47..49 and 911..913, i.e. box
    // edges at 48 and 912 -- exactly the frame's own 457200 EMU offset
    // and 8229600 EMU width -- and its topmost/bottommost accent1 ink at
    // y 175 and 639.
    let mut bbox: Option<(u32, u32, u32, u32)> = None;
    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) * 4) as usize;
            let d = |a: u8, b: u8| u32::from(a.abs_diff(b));
            if d(pixels[i], 79).max(d(pixels[i + 1], 129)).max(d(pixels[i + 2], 189)) < 40 {
                bbox = Some(match bbox {
                    None => (x, y, x, y),
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                });
            }
        }
    }
    let (x0, y0, x1, y1) = bbox.expect("the diagram paints some accent1 ink at all");
    assert!(
        x0.abs_diff(47) <= 2 && x1.abs_diff(913) <= 2,
        "accent1 ink spans x {x0}..{x1}; PowerPoint's own export spans 47..913. The \
         childText boxes are constrained to the frame's full width, so a horizontal \
         miss here is a wrong box rather than the disclosed font-size residual."
    );
    assert!(
        y0.abs_diff(175) <= 2 && y1.abs_diff(639) <= 2,
        "accent1 ink spans y {y0}..{y1}; PowerPoint's own export spans 175..639. \
         Tolerance 2 is the difference between a 3px pen and a 1px one, not \
         layout slack."
    );

    // **The six horizontal rules, at PowerPoint's own stroke centres.**
    // This is the assertion the whole vertical model answers to: the row
    // pitch, the negative space that is exactly half a row, and the
    // whole-unit primFontSz of 37 all have to be right together for
    // these to land. Solving primFontSz to fill the frame exactly
    // (37.755) puts them at 227/326, 385/485, 543/643 instead.
    //
    // Measured in the left margin (x 60..85), which is clear of the
    // rounded rectangles (they start at x 91) and of every glyph, so the
    // only ink in the window is the three childText boxes' own top and
    // bottom strokes. Each stroke is collapsed to its CENTRE row, so a
    // 3px pen (PowerPoint's, covering 229..231) and a 1px one (this
    // engine's, covering 230) both read 230.
    const LIST1_RULE_ROWS: &[u32] = &[230, 328, 385, 483, 541, 638];
    let inked = |y: u32| {
        (60..85).any(|x| {
            let i = ((y * width + x) * 4) as usize;
            pixels[i].min(pixels[i + 1]).min(pixels[i + 2]) < 230
        })
    };
    let mut centres: Vec<u32> = Vec::new();
    let mut run_start: Option<u32> = None;
    for y in 0..height {
        match (inked(y), run_start) {
            (true, None) => run_start = Some(y),
            (false, Some(s)) => {
                centres.push((s + y - 1) / 2);
                run_start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = run_start {
        centres.push((s + height - 1) / 2);
    }
    assert_eq!(
        centres.len(),
        LIST1_RULE_ROWS.len(),
        "expected {} horizontal rules in the left margin (the three childText \
         boxes' top and bottom edges), found {centres:?}",
        LIST1_RULE_ROWS.len()
    );
    for (got, &want) in centres.iter().zip(LIST1_RULE_ROWS) {
        assert!(
            got.abs_diff(want) <= 1,
            "childText rule centres are {centres:?}; PowerPoint's own export puts \
             them at {LIST1_RULE_ROWS:?}."
        );
    }
}

/// The three column head colours of `lo_sd_fill-color-list.pptx`, read
/// out of PowerPoint's own COM-exported 960x540 PNG at those pixels.
///
/// These are `accent2`, `accent3` and `accent4` untouched, and getting
/// them means resolving `colors1.xml`'s five-entry `alignNode1` list
/// against each column's own `dgm:prSet@presStyleIdx` (0, 1, 2). Reading
/// only the list's first entry -- which is all `hList3` and `list1` ever
/// need, since their lists hold one colour -- paints three red columns.
const HLIST1_HEADS: &[(u32, u32, [u8; 3], &str)] = &[
    (200, 140, [192, 80, 77], "column A head (accent2)"),
    (450, 140, [155, 187, 89], "column B head (accent3)"),
    (700, 140, [128, 100, 162], "column C head (accent4)"),
];

/// Points that must stay the slide's own white: the two gaps between
/// columns, and outside the frame on all four sides.
const HLIST1_WHITE: &[(u32, u32, &str)] = &[
    (360, 300, "the gap between columns A and B"),
    (600, 300, "the gap between columns B and C"),
    (480, 80, "above the columns, inside the frame"),
    (480, 520, "below the columns, inside the frame"),
    (60, 270, "left of the frame"),
    (900, 270, "right of the frame"),
];

/// `hList1` laid out from its own constraint list, pinned against
/// PowerPoint.
///
/// `lo_sd_fill-color-list.pptx` ships **no `ppt/diagrams/drawing1.xml` at
/// all** -- not even the empty shell the other two fixtures carry -- so
/// this slide painted nothing and stood at `blur_abs` 29.966 with 0.00%
/// of PowerPoint's own ink covered.
///
/// Three numbers decide the whole picture, and each is checked below at
/// PowerPoint's own pixels:
///
///   - **Columns.** The root row gives each `composite` `w = 1.0 * w` and
///     each `space` `0.14 * w(composite)`, i.e. 3.28 rows' worth for three
///     columns, so the row overflows and is scaled to fit. That puts the
///     column edges at x 132/346, 373/587 and 614/828.
///   - **Head height.** `parTx` is `0.8 * primFontSz` bounded by
///     `h <= 0.4 * w` **of its own column**, and at 65 the bound is what
///     binds: 84px of a 211.6px column. Halving the frame's width in a
///     rewritten copy moves it to 42px of 105.8, which is how that bound
///     was identified rather than guessed at.
///   - **Column height.** `0.4 * w + 1.22 * primFontSz` = 384px in a
///     462px frame, so nothing shrinks, the column shrink-wraps to its own
///     content (`dgm:rule type="h" val="INF"`) and the row centres it --
///     leaving 38px of white above the first band and 37px below the last,
///     which is exactly what PowerPoint's export shows.
///
/// **Two things are deliberately not pinned, both measured rather than
/// assumed.** The bodies' fill is 9 levels lighter here than in
/// PowerPoint's export (this engine 234,213,213 against 225,204,204 on
/// column A) -- that is the shared `a:tint`+`a:alpha` chain, not this
/// layout, and LibreOffice misses the same value in the same direction
/// (232,208,207). And PowerPoint draws a soft drop shadow down the right
/// and bottom of every column, worth 21.5% of this fixture's remaining
/// pixel error; that is `dgm:scene3d`/`sp3d`, a subsystem this module
/// does not reach into.
#[test]
fn real_world_lo_sd_fill_color_list_lays_out_hlist1_from_its_layout_definition() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_fill-color-list.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (960, 540),
        "16:9 slide at scale 1.0 per its own sldSz -- the sample coordinates below \
         are in this exact device grid and are meaningless in any other"
    );
    let px = |x: u32, y: u32| -> [u8; 3] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };

    for &(x, y, expected, label) in HLIST1_HEADS {
        assert_eq!(
            px(x, y),
            expected,
            "({x}, {y}) {label}: PowerPoint's own export reads {expected:?} there. \
             Plain white means the diagram resolved no shapes at all -- this deck \
             ships no drawing part whatsoever, so every column exists only if \
             diagram_layout::synthesize_diagram_shapes laid it out. Three columns \
             of the SAME colour means the presStyleIdx colour cycle was not read."
        );
    }
    for &(x, y, label) in HLIST1_WHITE {
        assert_eq!(
            px(x, y),
            [255, 255, 255],
            "({x}, {y}) {label}: must stay the slide's own white"
        );
    }

    // Per column, in a strip clear of its centred glyph: the head band's
    // own top and bottom rows, and the body band's bottom. PowerPoint's
    // export reads 104, 187 and 490 for all three columns.
    //
    // The head's bottom row is the load-bearing one: it is the `0.4 * w`
    // bound, and without it the band is `0.8 * primFontSz` -- 196px, more
    // than twice as tall.
    for &(x, head, label) in &[
        (150u32, [192u8, 80, 77], "column A"),
        (400, [155, 187, 89], "column B"),
        (650, [128, 100, 162], "column C"),
    ] {
        let is_head = |y: u32| {
            let got = px(x, y);
            got.iter()
                .zip(head.iter())
                .all(|(a, b)| a.abs_diff(*b) <= 8)
        };
        let rows: Vec<u32> = (0..height).filter(|&y| is_head(y)).collect();
        assert!(
            !rows.is_empty(),
            "{label}: no head band at all in the column strip at x={x}"
        );
        let (top, bottom) = (rows[0], rows[rows.len() - 1]);
        assert!(
            top.abs_diff(104) <= 2 && bottom.abs_diff(187) <= 2,
            "{label}: head band spans y {top}..{bottom}; PowerPoint's own export \
             spans 104..187. The top is the row's own vertical centring of a \
             shrink-wrapped column; the bottom is the `h <= 0.4 * w` bound."
        );
        // The body's last row, at a tolerance tight enough to exclude
        // PowerPoint's own drop shadow (a neutral grey 14 away from these
        // pale fills, and which this engine now draws too --
        // `real_world_lo_sd_fill_color_list_paints_the_dgm_pt_outer_shadow`
        // is what pins it, and the +/-10 window here is what keeps this
        // band-edge measurement independent of it).
        let body_last = (300..height)
            .filter(|&y| {
                let got = px(x, y);
                got != [255, 255, 255]
                    && got.iter().all(|c| *c > 150)
                    && got
                        .iter()
                        .zip(px(x, 300).iter())
                        .all(|(a, b)| a.abs_diff(*b) <= 10)
            })
            .next_back();
        let body_last = body_last.unwrap_or_else(|| panic!("{label}: no body band"));
        assert!(
            body_last.abs_diff(490) <= 3,
            "{label}: body band ends at y {body_last}; PowerPoint's own export ends \
             at 490. That edge is `0.4 * w + 1.22 * primFontSz` from the column's \
             own top."
        );
    }
}

/// **The shadow PowerPoint draws on every one of this diagram's six
/// bands, and where its authoring lives.**
///
/// `lo_sd_fill-color-list.pptx` has no drawing part at all, so every
/// shape here is one `crate::diagram_layout` synthesized — and each of
/// them authors, on its own `dgm:spPr` inside `data1.xml`:
///
/// ```text
/// <a:effectLst><a:outerShdw blurRad="50800" dist="38100" dir="2700000"
///   algn="tl" rotWithShape="0">
///   <a:prstClr val="black"><a:alpha val="40000"/></a:prstClr>
/// </a:outerShdw></a:effectLst>
/// ```
///
/// which is 4pt of blur, 3pt of offset at 45 degrees (down and right),
/// black at 40%. Six of them: three on the `desTx` **presentation**
/// points and three on the `A`/`B`/`C` **data** points whose `parTx`
/// header band stores none of its own. The engine read neither — no
/// diagram code path looked at `a:effectLst` at all — so all six bands
/// rendered flat.
///
/// **The measurement that makes this checkable to the exact byte.** Each
/// body band's own fill is `lt1` at 90% alpha, so a shadow behind it is
/// not merely a fringe outside its edge: it darkens the band's whole
/// interior, and PowerPoint's own 960x540 COM export says by exactly how
/// much. At (250, 300), (430, 300) and (670, 300) — one flat interior
/// point per column, clear of every glyph and every edge — that export
/// reads (225, 204, 204), (216, 224, 205) and (211, 206, 218). This
/// engine rendered (234, 213, 213), (225, 233, 214) and (220, 215, 227):
/// nine levels light on all nine channels, the exact amount 40% black
/// under a 90%-alpha white overlay is worth. These are equality
/// assertions, not tolerances.
///
/// **The fringe outside the band** is checked structurally rather than
/// by value, and deliberately. PowerPoint's own ramp below column A's
/// bottom edge is 167, 178, 197, 218, 237, 248, 253 (y 491..497 at
/// x = 250) — a fit of `A(s) = 0.4 * PHI(-s / sigma)` to it lands
/// `sigma = 1.755px` against a `blurRad` of 5.333px, i.e. `blurRad /
/// 3.04`, where `xenon_raster::render::paint_outer_shadow` builds its
/// ring stack at `blurRad / 2.5`. That constant is the raster layer's,
/// is shared with every non-diagram shadow in the engine, and is not
/// this test's subject; what is this test's subject is that the ramp
/// exists at all, is neutral grey, decays monotonically to white, and
/// dies within PowerPoint's own eight pixels instead of running on.
#[test]
fn real_world_lo_sd_fill_color_list_paints_the_dgm_pt_outer_shadow() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_fill-color-list.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (960, 540),
        "16:9 slide at scale 1.0 per its own sldSz -- every coordinate below is in \
         this exact device grid"
    );
    let px = |x: u32, y: u32| -> [u8; 3] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };

    // The shadow read THROUGH each 90%-alpha body band, at PowerPoint's
    // own exported value. Without the shadow behind it each of these is
    // exactly nine levels lighter on every channel.
    for &(x, y, expected, unshadowed, label) in &[
        (250u32, 300u32, [225u8, 204, 204], [234u8, 213, 213], "column A body"),
        (430, 300, [216, 224, 205], [225, 233, 214], "column B body"),
        (670, 300, [211, 206, 218], [220, 215, 227], "column C body"),
    ] {
        let got = px(x, y);
        assert_eq!(
            got, expected,
            "({x}, {y}) {label}: PowerPoint's own export reads {expected:?} there. \
             {unshadowed:?} is this same band with no shadow behind it -- the band's \
             own fill is lt1 at 90% alpha, so the a:outerShdw on its dgm:spPr shows \
             through its whole interior, not just past its edge."
        );
    }

    // The header bands are opaque, so the same shadow must NOT tint
    // them: a shadow leaking through an opaque fill would show up here
    // and nowhere else.
    for &(x, y, expected, label) in &[
        (250u32, 140u32, [192u8, 80, 77], "column A header"),
        (430, 140, [155, 187, 89], "column B header"),
        (670, 140, [128, 100, 162], "column C header"),
    ] {
        assert_eq!(
            px(x, y),
            expected,
            "({x}, {y}) {label}: PowerPoint's own export reads {expected:?} -- an \
             opaque band's own fill, unchanged by the shadow behind it"
        );
    }

    // The fringe below column A's bottom edge. PowerPoint's export puts
    // the band's last row at y 490 and its shadow at y 491..497,
    // reaching white at 498.
    let x = 250;
    let first_grey = (485..510)
        .find(|&y| {
            let [r, g, b] = px(x, y);
            r == g && g == b && r < 255
        })
        .expect("a neutral grey shadow row below column A -- before the a:effectLst \
                 was read, every row below the band was pure white");
    assert!(
        (489..=492).contains(&first_grey),
        "column A's shadow starts at y {first_grey}; PowerPoint's own export starts \
         it at 491, one row below its band. More than a row or two away means the \
         dist/dir decomposition (38100 EMU at 45 degrees = +2.83px, +2.83px) is wrong, \
         not just the falloff."
    );
    let mut prev = px(x, first_grey)[0];
    let mut last_grey = first_grey;
    for y in (first_grey + 1)..510 {
        let [r, g, b] = px(x, y);
        assert!(
            r == g && g == b,
            "({x}, {y}): a drop shadow over white is neutral grey; got {:?}",
            [r, g, b]
        );
        if r == 255 {
            break;
        }
        assert!(
            r >= prev,
            "({x}, {y}): the shadow must decay monotonically away from the band; \
             {r} is darker than {prev} one row up"
        );
        prev = r;
        last_grey = y;
    }
    assert!(
        last_grey - first_grey <= 8,
        "column A's shadow spans y {first_grey}..{last_grey}; PowerPoint's own export \
         spans 491..497, seven rows. A ramp that runs much further has the wrong blur \
         radius, and one that never reaches white is not a drop shadow at all."
    );
    assert!(
        (0..height).all(|y| px(900, y) == [255, 255, 255]),
        "x = 900 is clear of every column and of every shadow in PowerPoint's own \
         export; the widened silhouette may not reach it"
    );
}
