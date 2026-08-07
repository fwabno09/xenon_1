//! Real-world verification for `xenon_core::embedded_fonts` (SPEC-04
//! "FontSet and font resolution", LR-REQ-24/25) against genuine
//! `Test_Examples/pptx` fixtures that actually carry a real
//! `p:embeddedFontLst` -- found by scanning all 235 `Test_Examples/{pptx,
//! google_slides}` files for `embeddedFont` inside `ppt/presentation.xml`
//! while building this module: exactly two matches,
//! `lo_sd_multiplelayoutfooter.pptx` (LibreOffice-produced, one
//! `p:regular` slot) and `poi_placeholder-layout-color.pptx` (Apache
//! POI-produced, three `p:embeddedFont` entries / six total slots across
//! `regular`/`bold`/`italic`/`boldItalic`).
//!
//! **Both real fixtures' own `fntdata` parts are a real, genuine EOT
//! (Embedded OpenType) container** -- not plain sfnt bytes: independently
//! confirmed by hand-decoding the leading 12 bytes of each part as the W3C
//! EOT header's own `EOTSize`/`FontDataSize`/`Version` little-endian
//! `u32` fields (`EOTSize` exactly matches each part's own byte length;
//! `Version` reads `0x00020002`, a real, valid EOT version constant) --
//! not the hand-wavy "probably obfuscated" guess `crate::embedded_fonts`'s
//! own module doc comment could have gotten away with. This engine has no
//! EOT/legacy-obfuscation decoder (a real, separate, nontrivial future
//! ticket -- SPEC-16's own "Embedded font part formats" section names it),
//! so these tests assert the *honest*, currently-correct behavior for
//! that case: real relationship/rel-graph resolution and real byte
//! extraction both succeed and are exact, while `fs_type` correctly comes
//! back `None` (unparseable-as-sfnt, not a fabricated 0 or a false
//! restriction) -- proving the ingestion pipeline degrades exactly as
//! documented on genuinely messy real-world input, not just on synthetic
//! fixtures.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::embedded_fonts::resolve_embedded_font_candidates;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Same skip-if-absent posture `crates/xenon-core/tests/render_e2e.rs`'s
/// own `test_examples_pptx_or_skip` already established (duplicated here
/// per that module's own doc comment: `Test_Examples/` is an ad hoc,
/// untracked, not-rights-cleared local corpus, deliberately absent on a
/// fresh checkout/CI, so any test reading from it must degrade to a
/// loud, honest skip rather than fail the whole suite).
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/pptx/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- this test only runs on a machine \
             that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

fn open_package(bytes: &[u8]) -> Package {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens")
}

/// The W3C EOT header's own `EOTSize` (first 4 bytes, little-endian
/// `u32`) -- used only to independently re-confirm (not just assert from
/// this doc comment) that a given real `fntdata` part really is an EOT
/// container before this test relies on that fact.
fn eot_size(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// The W3C EOT header's own `Version` field (bytes 8..12, little-endian
/// `u32`); a real EOT file's version is one of `0x00010000`/`0x00020001`/
/// `0x00020002`.
fn eot_version(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]])
}

#[test]
fn lo_sd_multiplelayoutfooter_real_embedded_font_resolves_to_the_real_eot_bytes_with_no_fs_type() {
    let Some(pptx) = test_examples_pptx_or_skip("lo_sd_multiplelayoutfooter.pptx") else {
        return;
    };
    let package = open_package(&pptx);
    let candidates = resolve_embedded_font_candidates(&package, &XmlLimits::default());

    assert_eq!(
        candidates.len(),
        1,
        "this real file's own ppt/presentation.xml carries exactly one \
         p:embeddedFont with one p:regular slot -- hand-verified against \
         the raw XML while building this test"
    );
    let c = &candidates[0];
    assert_eq!(c.family, "Labil Grotesk 50");
    assert!(!c.bold && !c.italic);

    // Real EOT container, independently reconfirmed here (not merely
    // asserted in this file's own doc comment).
    assert_eq!(eot_size(&c.bytes) as usize, c.bytes.len());
    assert_eq!(eot_version(&c.bytes), 0x0002_0002);

    // Exact byte length this real part is known to have (independently
    // confirmed via `python -m zipfile`/`zipfile.ZipFile` while building
    // this test, not merely trusted from the resolver under test).
    assert_eq!(c.bytes.len(), 57_570);

    assert_eq!(
        c.fs_type, None,
        "a real EOT container is not a bare sfnt -- skrifa correctly fails to \
         parse it, and this module's own documented posture is to activate \
         rather than fabricate a restriction for unparseable bytes"
    );
}

#[test]
fn poi_placeholder_layout_color_resolves_all_six_real_embedded_font_slots_across_three_entries() {
    let Some(pptx) = test_examples_pptx_or_skip("poi_placeholder-layout-color.pptx") else {
        return;
    };
    let package = open_package(&pptx);
    let candidates = resolve_embedded_font_candidates(&package, &XmlLimits::default());

    assert_eq!(
        candidates.len(),
        6,
        "this real file's own ppt/presentation.xml carries three p:embeddedFont \
         entries: Arial Black (bold only), Krona One (regular only), Roboto (all \
         four slots) -- 1 + 1 + 4 = 6, hand-verified against the raw XML"
    );

    // Structural/order check: entries in document order (Arial Black,
    // Krona One, Roboto), each entry's own slots in the fixed
    // regular/bold/italic/boldItalic order.
    assert_eq!(candidates[0].family, "Arial Black");
    assert!(candidates[0].bold && !candidates[0].italic);

    assert_eq!(candidates[1].family, "Krona One");
    assert!(!candidates[1].bold && !candidates[1].italic);

    assert_eq!(candidates[2].family, "Roboto");
    assert!(!candidates[2].bold && !candidates[2].italic);
    assert_eq!(candidates[3].family, "Roboto");
    assert!(candidates[3].bold && !candidates[3].italic);
    assert_eq!(candidates[4].family, "Roboto");
    assert!(!candidates[4].bold && candidates[4].italic);
    assert_eq!(candidates[5].family, "Roboto");
    assert!(candidates[5].bold && candidates[5].italic);

    // Every one of the six is a real, distinct EOT container (not six
    // copies of the same bytes, and not fabricated/empty).
    let mut lens: Vec<usize> = candidates.iter().map(|c| c.bytes.len()).collect();
    lens.sort_unstable();
    lens.dedup();
    assert_eq!(
        lens.len(),
        6,
        "all six embedded fonts must be distinct real files"
    );
    for c in &candidates {
        assert_eq!(eot_size(&c.bytes) as usize, c.bytes.len());
        assert_eq!(
            c.fs_type, None,
            "real EOT bytes; see this file's own top doc comment"
        );
    }
}
