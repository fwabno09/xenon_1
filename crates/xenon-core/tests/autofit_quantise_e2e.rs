//! `a:normAutofit/@fontScale` whole-point quantisation
//! (`xenon_core::text`'s own `autofit_scaled_sz_centipt`), measured
//! **from inside the engine** against the two real fixtures that
//! established the rule.
//!
//! # Why this file exists as a separate, pixel-free test
//!
//! The quantisation was first verified by rendering the fixture and
//! measuring the PNG. Every such measurement on `poi_pptx2svg.pptx` is
//! confounded, because the size change *causes a rewrap*: the affected
//! paragraph goes from 3 lines to 4, so word-group counts, line ink
//! extents and band heights all compare different content before and
//! after. Three separate pixel instruments were tried and rejected on
//! this fixture -- line pitch (this deck authors an exact `a:lnSpc/
//! a:spcPts` on every paragraph, so pitch is size-independent), band
//! height (the rewrap moves letters between lines), and whole-line ink
//! extent (invalid whenever a line's word count changes). A pixel
//! reading of the first line even suggested the size had *not* changed,
//! which is what put the implementing commit on hold.
//!
//! These assertions replace all of that with two numbers taken from the
//! engine itself, through the real production entry point
//! [`xenon_core::render::resolve_slide_scene_with_theme`]:
//!
//! 1. the `sz_centipt` that reaches the shaper, and
//! 2. the **sum of the shaped `x_advance`s** the shaper produced at it.
//!
//! (2) is the one that matters, and it is why this file does not merely
//! re-assert (1). `ResolvedTextRun::sz_centipt` only reports the size the
//! resolver *chose*; the advance sum is evidence the shaper actually
//! *used* it. `xenon_layout::shape::ShapedGlyph::to_emu` scales every
//! advance by `sz_centipt` and rounds it to a whole master unit (1/8 pt,
//! `advance_to_master_units`), so the advance total moves with the size
//! to within that rounding. Each
//! `assert_ne!` below names the total the same text shapes to at the
//! **un-quantised** size: if the quantisation were reported but not
//! applied to the shaping, the total would land on that value and the
//! test would fail. Without those, an equality on the resolved size
//! alone would pass even if the shaper ignored it entirely.
//!
//! Every constant here was measured in this repo by dumping the resolved
//! runs for these two files with, and then without, the quantisation.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::fonts::CARLITO_REGULAR;
use xenon_core::render::resolve_slide_scene_with_theme;
use xenon_core::text::ResolvedTextRun;
use xenon_layout::shape::{shapeable_text, RustybuzzShaper, Shaper};
use xenon_model::object_id::ObjectId;

/// `Test_Examples/pptx/{name}` -- this repo's own untracked, ad hoc,
/// not-rights-cleared local corpus (`Test_Examples/README.md`). Copied
/// (not imported -- integration test files are separate crates, no
/// shared `tests/common` module exists) from `render_e2e.rs`'s own
/// identically named/behaved helper: `None`, with a `SKIPPED` message,
/// rather than a panic, on a machine without that folder, so the suite
/// stays hermetic on a fresh clone.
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

/// Every run of one shape's one paragraph, in document order.
fn paragraph_runs<'a>(
    runs: &'a [ResolvedTextRun],
    shape: &ObjectId,
    paragraph_index: u32,
) -> Vec<&'a ResolvedTextRun> {
    let mut v: Vec<_> = runs
        .iter()
        .filter(|r| r.shape_id == *shape && r.paragraph_index == paragraph_index)
        .collect();
    v.sort_by_key(|r| r.run_index);
    v
}

/// The total shaped horizontal advance of a paragraph, in EMU -- the
/// engine-side equivalent of "how wide is this text", with no wrap, no
/// alignment and no rasterisation in the way, so it is unaffected by the
/// rewrap that confounds every pixel measurement on this fixture.
fn advance_sum_emu(runs: &[&ResolvedTextRun]) -> i64 {
    runs.iter()
        .flat_map(|r| r.glyphs_emu.iter())
        .map(|g| g.x_advance)
        .sum()
}

/// What `text` shapes to at `sz_centipt` -- computed here rather than
/// pinned as a literal, through the same shaper and the same
/// `ShapedGlyph::to_emu` the engine uses. `ResolvedTextRun::glyphs_emu` is
/// always shaped against Carlito Regular (`upem` 2048), so this is the
/// total the run's own glyphs must land on at the size the resolver
/// *claims* it chose; the totals at the **un-quantised** sizes are the
/// ones that must not be.
fn carlito_total_emu(text: &str, sz_centipt: i64) -> i64 {
    RustybuzzShaper
        .shape(CARLITO_REGULAR, &shapeable_text(text))
        .expect("Carlito shapes the fixture text")
        .glyphs
        .iter()
        .map(|g| g.to_emu(sz_centipt, 2048).x_advance)
        .sum()
}

fn runs_total_emu(runs: &[&ResolvedTextRun], sz_centipt: i64) -> i64 {
    runs.iter()
        .map(|r| carlito_total_emu(&r.text, sz_centipt))
        .sum()
}

/// `Test_Examples/pptx/poi_pptx2svg.pptx` slide1 "Content Placeholder 4"
/// (`p:cNvPr id="5"`) authors `<a:normAutofit fontScale="85000"
/// lnSpcReduction="10000"/>`, and its four paragraphs carry authored
/// sizes 2000 / 2000 / 1600 / 2800 (plus one 4700 run). That single
/// shape therefore exercises **three of the four** non-integer autofit
/// products in the whole corpus at once, alongside a paragraph whose
/// product is already a whole point:
///
/// | para | authored | x 85% | exact | quantised |
/// |---|---|---|---|---|
/// | 0 | `sz="2000"` | | **17.00** | 17pt — CONTROL, must not move |
/// | 2 | `sz="1600"` | | 13.60 | **14pt** |
/// | 3 | `sz="2800"` | | 23.80 | **24pt** |
/// | 3 run 6 | `sz="4700"` | | 39.95 | **40pt** |
///
/// Paragraph 0 is the control that makes this quantisation rather than a
/// different scale factor: a shape-wide rescale would have moved it too.
#[test]
fn poi_pptx2svg_content_placeholder_quantises_three_sizes_and_leaves_the_whole_one_alone() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };
    let slide1 = "/ppt/slides/slide1.xml";
    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    let content = ObjectId::derive_shape(slide1, 5); // "Content Placeholder 4"

    // --- CONTROL: 2000 x 85% = 1700 exactly, already a whole point ---
    let para0 = paragraph_runs(&scene.text_runs, &content, 0);
    assert!(!para0.is_empty(), "sanity: paragraph 0 resolves runs");
    for r in &para0 {
        assert_eq!(
            r.sz_centipt, 1700,
            "sz=\"2000\" x 85% = 17.00pt is already whole -- the quantisation must \
             leave it exactly where the plain multiply put it, run {}",
            r.run_index
        );
    }

    // --- para 2: 1600 x 85% = 13.60 -> 14pt ---
    let para2 = paragraph_runs(&scene.text_runs, &content, 2);
    assert_eq!(
        para2.len(),
        7,
        "sanity: paragraph 2 has seven authored runs -- if this changed, the \
         advance totals below are measuring different text"
    );
    assert_eq!(
        para2[0].text, "Being ",
        "sanity: paragraph 2 run 0 is the \"Being \" run the advance totals were \
         measured against"
    );
    for r in &para2 {
        assert_eq!(
            r.sz_centipt, 1400,
            "sz=\"1600\" x 85% = 13.60pt must quantise to a whole 14pt, run {}",
            r.run_index
        );
        assert_ne!(
            r.sz_centipt, 1360,
            "regression: the un-quantised 13.60pt reached the shaper, run {}",
            r.run_index
        );
    }

    // The shaper genuinely shaped at 14pt, not merely reported it.
    let para2_adv = advance_sum_emu(&para2);
    let para2_at_1400 = runs_total_emu(&para2, 1400);
    let para2_at_1360 = runs_total_emu(&para2, 1360);
    assert_eq!(
        para2_adv, para2_at_1400,
        "paragraph 2's shaped advance total must be the 14pt one"
    );
    assert_ne!(
        para2_adv, para2_at_1360,
        "regression: the resolver reported 14pt but the shaper still shaped the \
         glyphs at 13.60pt -- the size never reached the advances"
    );
    // The two totals are 1400/1360 apart to within the grid rounding: each of
    // para 2's 297 glyphs is off by at most half a master unit (794 EMU) at
    // either size. Cross-multiplied, that bounds the residual at
    // (1360 + 1400) * 794 * 297 = 6.5e8, against the ~8.4e8 a total at the
    // wrong size would miss by.
    assert!(
        (para2_adv * 1360 - para2_at_1360 * 1400).abs() <= (1360 + 1400) * 794 * 297,
        "paragraph 2 must be 1400/1360 wider at the quantised size, to within the \
         master-unit rounding; got {para2_adv} against {para2_at_1360} at 13.60pt"
    );

    // --- para 3: 2800 x 85% = 23.80 -> 24pt, and one 4700 run:
    //     4700 x 85% = 39.95 -> 40pt ---
    let para3 = paragraph_runs(&scene.text_runs, &content, 3);
    let a_run = para3.first().expect("paragraph 3 run 0 resolves");
    assert_eq!(
        a_run.text, "A",
        "sanity: paragraph 3 run 0 is the pangram's \"A\""
    );
    assert_eq!(
        a_run.sz_centipt, 2400,
        "sz=\"2800\" x 85% = 23.80pt must quantise to a whole 24pt"
    );
    assert_ne!(
        a_run.sz_centipt, 2380,
        "regression: the un-quantised 23.80pt reached the shaper"
    );
    assert_eq!(
        a_run.glyphs_emu.iter().map(|g| g.x_advance).sum::<i64>(),
        carlito_total_emu("A", 2400),
        "the single \"A\" glyph must be shaped at 24pt"
    );
    assert_ne!(
        a_run.glyphs_emu.iter().map(|g| g.x_advance).sum::<i64>(),
        carlito_total_emu("A", 2380),
        "regression: \"A\" was still shaped at the un-quantised 23.80pt"
    );

    let fox = para3
        .iter()
        .find(|r| r.text == "fox")
        .expect("the pangram's own larger-sized \"fox\" run resolves");
    assert_eq!(
        fox.sz_centipt, 4000,
        "sz=\"4700\" x 85% = 39.95pt must quantise to a whole 40pt -- the corpus's \
         closest non-integer product to the next whole point"
    );
    assert_ne!(
        fox.sz_centipt, 3995,
        "regression: the un-quantised 39.95pt reached the shaper"
    );
    assert_eq!(
        fox.glyphs_emu.iter().map(|g| g.x_advance).sum::<i64>(),
        carlito_total_emu("fox", 4000),
        "\"fox\" must be shaped at 40pt"
    );
    assert_ne!(
        fox.glyphs_emu.iter().map(|g| g.x_advance).sum::<i64>(),
        carlito_total_emu("fox", 3995),
        "regression: \"fox\" was still shaped at the un-quantised 39.95pt"
    );
}

/// The second, independent deck and the second typeface (this shape
/// authors Arial Bold, where `poi_pptx2svg` above is Calibri) --
/// `Test_Examples/pptx/poi_aptia.pptx` slide1 "Rectangle 2"
/// (`p:cNvPr id="4"`) authors `<a:normAutofit fontScale="62500"
/// lnSpcReduction="20000"/>` over `sz="4400"`: 44pt x 62.5% = **27.50pt
/// -> 28pt**. A different scale factor and a different fractional part
/// from every case in the sibling test above, so the two together pin
/// the rule rather than one file's arithmetic.
///
/// The sibling shape `p:cNvPr id="5"` on the same slide authors no
/// `a:normAutofit` at all and is checked here as the cross-shape
/// control: the scale must not leak out of the shape that declares it.
#[test]
fn poi_aptia_rectangle_quantises_arial_bold_and_does_not_leak_to_a_sibling_shape() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_aptia.pptx") else {
        return;
    };
    let slide1 = "/ppt/slides/slide1.xml";
    let scene = resolve_slide_scene_with_theme(&bytes, slide1).expect("resolves");
    let rect = ObjectId::derive_shape(slide1, 4); // "Rectangle 2"
    let sibling = ObjectId::derive_shape(slide1, 5); // no autofit of its own

    let para0 = paragraph_runs(&scene.text_runs, &rect, 0);
    assert!(!para0.is_empty(), "sanity: \"Rectangle 2\" resolves runs");
    for r in &para0 {
        assert_eq!(
            r.sz_centipt, 2800,
            "sz=\"4400\" x 62.5% = 27.50pt must quantise to a whole 28pt, run {}",
            r.run_index
        );
        assert_ne!(
            r.sz_centipt, 2750,
            "regression: the un-quantised 27.50pt reached the shaper, run {}",
            r.run_index
        );
    }

    // Same shaper-actually-used-it check as the sibling test.
    let run0 = para0[0];
    assert_eq!(
        run0.text, "Role of the F",
        "sanity: run 0 is the run the advance totals were measured against"
    );
    let adv = run0.glyphs_emu.iter().map(|g| g.x_advance).sum::<i64>();
    assert_eq!(
        adv,
        carlito_total_emu(&run0.text, 2800),
        "run 0 must be shaped at 28pt"
    );
    assert_ne!(
        adv,
        carlito_total_emu(&run0.text, 2750),
        "regression: the resolver reported 28pt but the shaper still shaped the \
         glyphs at 27.50pt"
    );

    // Cross-shape control: a sibling shape on the same slide that
    // declares no a:normAutofit keeps its own authored size untouched.
    let sib = paragraph_runs(&scene.text_runs, &sibling, 0);
    assert!(!sib.is_empty(), "sanity: the sibling shape resolves runs");
    for r in &sib {
        assert_eq!(
            r.sz_centipt, 2800,
            "a sibling shape declaring no a:normAutofit must keep its own authored \
             size -- neither scaled nor quantised by the neighbour's fontScale"
        );
    }
}

/// The case that rounds **DOWN**, on the real fixture -- the only one in
/// the corpus that separates the implemented rule from a *ceiling*.
///
/// Every other measured autofit product has a fractional part `>= 0.5`
/// and rounds up, which a ceiling implementation reproduces exactly, so
/// the two tests above would pass unchanged under one.
/// `Test_Examples/pptx/poi_aptia.pptx` slide **3** "Content Placeholder 2"
/// (`p:cNvPr id="14339"`) authors `<a:normAutofit fontScale="92500"
/// lnSpcReduction="20000"/>` over ten `sz="2400"` paragraphs: 24pt x
/// 92.5% = **22.20pt**, where half-away-from-zero gives 22pt and ceiling
/// gives 23pt.
///
/// A real PowerPoint export of that slide renders it at **22pt**. Ground
/// truth is the 960x720 export of this deck's slide 3; the size was read
/// out of it by fitting its own ink widths to Arial's real `glyf`/`hmtx`
/// metrics across the shape's eleven rendered lines -- mean **21.999pt**,
/// sd 0.072, range 21.83..22.08, with 23.00pt a full point away. The same
/// fit recovers **31.95pt** for that slide's title, which authors no
/// `a:normAutofit` and is therefore known to be exactly 32pt, so the
/// measurement chain is validated against a known answer on the very same
/// image. Bullets on this shape are the same navy as the body text, so
/// each line's text-left edge was located from its own `marL` rather than
/// by colour, and every line's measured left edge agrees with that
/// prediction to within 2px.
#[test]
fn poi_aptia_slide3_rounds_a_sub_half_product_down_and_is_not_a_ceiling() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_aptia.pptx") else {
        return;
    };
    let slide3 = "/ppt/slides/slide3.xml";
    let scene = resolve_slide_scene_with_theme(&bytes, slide3).expect("resolves");
    let content = ObjectId::derive_shape(slide3, 14339); // "Content Placeholder 2"

    // Paragraph 2 is "apprentice conditions", the first bulleted line and
    // one of the eleven the export was measured across.
    let para2 = paragraph_runs(&scene.text_runs, &content, 2);
    assert_eq!(
        para2.first().map(|r| r.text.as_str()),
        Some("apprentice conditions"),
        "sanity: paragraph 2 is the line the ground-truth fit was measured on"
    );

    let mut checked = 0;
    for para in 1..=10 {
        for r in paragraph_runs(&scene.text_runs, &content, para) {
            assert_eq!(
                r.sz_centipt, 2200,
                "sz=\"2400\" x 92.5% = 22.20pt must quantise DOWN to a whole 22pt, \
                 paragraph {para} run {}",
                r.run_index
            );
            assert_ne!(
                r.sz_centipt, 2300,
                "regression: the quantiser is a CEILING -- a real PowerPoint export \
                 of this slide renders 22.20pt at 22pt, not 23pt, paragraph {para}"
            );
            assert_ne!(
                r.sz_centipt, 2220,
                "regression: the un-quantised 22.20pt reached the shaper, \
                 paragraph {para}"
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 10,
        "sanity: expected at least one run in each of the ten authored \
         paragraphs, checked only {checked}"
    );
}
