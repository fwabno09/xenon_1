//! Real-file end-to-end proof for the `hList3` ("Table List") computed-
//! layout fallback (`xenon_core::diagram`'s "Table List (hList3)
//! computed-layout fallback" section): `Test_Examples/pptx/
//! lo_sd_table-list.pptx` slide1's diagram frame carries a real
//! `.../diagramDrawing` relationship, but that part's own `dsp:spTree` is
//! completely empty (LibreOffice, this fixture's producer, wrote the
//! relationship without ever populating the cached fallback) — before
//! this fallback existed the frame contributed nothing at all and the
//! whole diagram area rendered background white.
//!
//! Sample-point derivation (EMU, scale 1.0 = 9525 EMU/px, matching
//! `diagram_dsp_e2e.rs`'s own convention): the frame's own `p:xfrm` is
//! off (1524000, 1397000) ext (6096000, 4064000) -> device off
//! (160.0, 146.667) ext (640.0, 426.667) px. `layout1.xml`'s own
//! `composite` node's `constrLst` gives the three full-width bands as
//! fractions of that extent — roof `h=0.3` (device y 146.667..274.667),
//! pillars `t=0.3 h=0.63` (274.667..543.467), base `t=0.93 h=0.07`
//! (543.467..573.333) — and the pillars row splits its own 640px width
//! into two equal 320px columns (this fixture's data has exactly two
//! second-level children, "Child 1"/"Child 2"). Every sample point below
//! was independently confirmed against this exact render (not just hand-
//! derived) — see this crate's own `render_slide` example.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// See `render_e2e.rs`'s own identical helper's doc comment for the full
/// "ad hoc, untracked, not-rights-cleared local corpus, must degrade to a
/// graceful skip" rationale (`Test_Examples/README.md`).
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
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
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let width = info.width;
    let height = info.height;
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

/// `colors1.xml`'s `dkBgShp` styleLbl (roof/base): theme `accent1`
/// (`4F81BD`) with an `a:shade val="80000"` transform, resolved through
/// the same `crate::theme` shade math every other shaded color in this
/// engine uses.
const DK_BG: [u8; 4] = [71, 116, 171, 255];
/// `colors1.xml`'s `node1` styleLbl (the two pillar boxes): theme
/// `accent1` untransformed.
const NODE1: [u8; 4] = [79, 129, 189, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

#[test]
fn real_table_list_fixture_paints_the_computed_hlist3_layout() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_table-list.pptx") else {
        return;
    };
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "exactly one slide part");
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (960, 720),
        "the declared 9144000x6858000 EMU slide at 9525 EMU/px"
    );

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    assert_eq!(
        px(200, 170),
        DK_BG,
        "roof band ('Parent'): dkBgShp fill (accent1 shade 80%) -- before \
         this fallback the whole frame was unpainted background white"
    );
    assert_eq!(
        px(180, 290),
        NODE1,
        "pillar1 ('Child 1'), left half of the pillars row: node1 fill \
         (plain accent1)"
    );
    assert_eq!(
        px(500, 290),
        NODE1,
        "pillarX ('Child 2'), right half of the pillars row -- the \
         'lin' algorithm's equal division landed this column at exactly \
         half the pillars row's own width, matching real PowerPoint's \
         own render of this fixture (see docs/PROGRESS.md)"
    );
    assert_eq!(
        px(200, 558),
        DK_BG,
        "base band (no text): dkBgShp fill, same color as the roof"
    );
    assert_eq!(
        px(100, 170),
        WHITE,
        "left of the frame entirely: still background white -- this \
         fallback paints only the frame's own authored bounds, never a \
         blanket fill of the slide"
    );
}
