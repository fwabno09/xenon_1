//! verifies: API-REQ-19 (engine-wide limits fixed at `open`), API-REQ-28
//! (`opts_json` grammar; unknown option fields ignored), API-REQ-25/27
//! (typed catalog error + structured record).
//!
//! **The defect under test.** `xenon_core::engine::Engine::open` accepted an
//! `opts_json` argument from its first slice and never read it: the
//! parameter was bound to `_opts_json` and every open ran on
//! `OpcLimits::default()` / `XmlLimits::default()`. For a *limits* argument
//! that is the worst possible shape of failure — a host tightening a ceiling
//! (App. L C.1's "hosted overrides tighter") received no error and no
//! effect, so it believed it was sandboxed while running wide open.
//!
//! Everything below goes through the real `Engine::open` /
//! `Engine::model_view` entry points on real `.pptx` bytes. There are three
//! things worth proving and each has its own section:
//!
//! 1. **A limit set low genuinely rejects a file that opens fine at
//!    defaults** — separately for the container ceilings (`OpcLimits`, which
//!    surface as `E_RESOURCE`) and the XML ceilings (`XmlLimits`, which
//!    surface as `E_MALFORMED_REQUIRED`). Two different catalog codes from
//!    two different enforcement layers is what makes this a wiring proof
//!    rather than a "some error came out" proof.
//! 2. **The limits survive `open`** (API-REQ-19's "fixed at `open` ...
//!    enforced by every heavy operation"): `Package::open` parses only the
//!    content types and the rels graph, so `presentation.xml` is guarded by
//!    whichever limits the *next* operation passes. A ceiling that is
//!    generous enough for the rels parts but too tight for
//!    `presentation.xml` is therefore observable in `model_view("meta")`'s
//!    answer, and only if the engine actually retained it.
//! 3. **A malformed or unknown-ceiling `opts_json` is a typed error**, never
//!    a silent fall back to defaults — asserted as "no engine was produced",
//!    not merely as "an error was returned".
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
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

/// `Engine::open` on real corpus bytes with the given options.
fn open_corpus(name: &str, opts_json: &str) -> Result<Engine, xenon_core::error::XnError> {
    let bytes = corpus_bytes(name);
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    Engine::open(&blobs, opts_json)
}

// ---------------------------------------------------------------------
// 1. A limit set low really rejects a file that opens fine at defaults
// ---------------------------------------------------------------------

/// Control for both container-ceiling cases below: the same fixture, the
/// same entry point, default options — opens, and reports its real slide
/// count. Without this control an `E_RESOURCE` further down would not prove
/// anything about the *option*, only that the file failed somehow.
#[test]
fn three_slide_fixture_opens_and_counts_three_at_default_limits() {
    let engine = open_corpus("three-slides.pptx", "{}").expect("defaults must open the fixture");
    assert_eq!(engine.slide_count(), 3);
}

/// The container ceiling, wired: `three-slides.pptx` holds fifteen ZIP
/// members (verified against the file's own central directory before
/// writing this test), so `max_parts: 4` must be breached during inventory
/// reading — `E_RESOURCE` (code 4) with `details.limit` naming the exact
/// ceiling, exactly as `xenon_opc::container::ContainerError::Resource`
/// carries it. This is the single most load-bearing assertion in this file:
/// it is only reachable if `opts_json` reached `Package::open`.
#[test]
fn a_low_max_parts_rejects_a_fixture_that_opens_at_defaults() {
    let err = open_corpus("three-slides.pptx", r#"{"limits":{"max_parts":4}}"#)
        .expect_err("max_parts:4 must reject a fifteen-member container");
    assert_eq!(err.code(), 4, "record was {}", err.record());
    assert_eq!(err.name(), "E_RESOURCE");
    assert!(
        err.record().contains(r#""details":{"limit":"max_parts"}"#),
        "record was {}",
        err.record()
    );
}

/// The XML ceiling, wired — and reaching a *different* enforcement layer
/// than the test above, so the two cannot both be explained by one field
/// being read twice. `[Content_Types].xml` nests `<Default/>`/`<Override/>`
/// one level inside `<Types>` (depth 2), so `max_depth: 1` breaches the
/// guard on the first part `Package::open` parses, which is that part's
/// fatal class: `E_MALFORMED_REQUIRED` (code 3).
#[test]
fn a_low_max_depth_rejects_a_fixture_that_opens_at_defaults() {
    let err = open_corpus("three-slides.pptx", r#"{"limits":{"max_depth":1}}"#)
        .expect_err("max_depth:1 must reject a depth-2 [Content_Types].xml");
    assert_eq!(err.code(), 3, "record was {}", err.record());
    assert_eq!(err.name(), "E_MALFORMED_REQUIRED");
    assert!(
        err.message().contains("[Content_Types].xml"),
        "message was {}",
        err.message()
    );
}

/// PARTIAL override, not wholesale replacement: naming one ceiling must
/// leave the other ten at their defaults. If the parser built its result
/// from a zeroed struct instead of `Default::default()`, this open would
/// fail — `max_eocd_scan: 0` alone makes every container unreadable — so a
/// successful open here is a real assertion about the other ten fields, not
/// a vacuous one.
#[test]
fn naming_one_ceiling_leaves_the_other_ten_at_their_defaults() {
    let engine = open_corpus("three-slides.pptx", r#"{"limits":{"max_parts":65536}}"#)
        .expect("a single generous ceiling must not disturb the others");
    assert_eq!(engine.slide_count(), 3);
}

/// API-REQ-28's forward-compatibility rule at the top level, with teeth: an
/// option group this engine does not implement is skipped, **and** the
/// `"limits"` next to it still takes effect. A skip that consumed too much
/// (or bailed out early with defaults) would open successfully here; only a
/// correct skip produces the `E_RESOURCE`.
#[test]
fn unknown_option_groups_are_ignored_without_dropping_the_limits_beside_them() {
    let err = open_corpus(
        "three-slides.pptx",
        r#"{"fonts":{"blobs":["extra"],"policy":null},"limits":{"max_parts":4},"strictness":"lax"}"#,
    )
    .expect_err("the limits alongside unknown groups must still apply");
    assert_eq!(err.code(), 4, "record was {}", err.record());
    assert_eq!(err.name(), "E_RESOURCE");
}

/// ORDER/OVERWRITE through the real entry point, not just the parser's unit
/// tests: the same ceiling named twice resolves to the LAST occurrence.
/// Asserted in both directions, so it cannot pass by "the tighter value
/// wins" or "the first value wins" happening to look the same.
#[test]
fn a_repeated_ceiling_resolves_to_the_last_one_through_engine_open() {
    let err = open_corpus(
        "three-slides.pptx",
        r#"{"limits":{"max_parts":65536,"max_parts":4}}"#,
    )
    .expect_err("last-wins: the effective max_parts is 4");
    assert_eq!(err.code(), 4, "record was {}", err.record());

    let engine = open_corpus(
        "three-slides.pptx",
        r#"{"limits":{"max_parts":4,"max_parts":65536}}"#,
    )
    .expect("last-wins: the effective max_parts is 65536");
    assert_eq!(engine.slide_count(), 3);
}

// ---------------------------------------------------------------------
// 2. The limits survive `open` (API-REQ-19)
// ---------------------------------------------------------------------

/// The `p:sldSz` text `tools/fixture-src/00_smoke/minimal/ppt/
/// presentation.xml` actually carries, matched verbatim so a fixture drift
/// fails loudly instead of silently making the test below vacuous.
const ORIGINAL_SLD_SZ: &str = r#"<p:sldSz cx="12192000" cy="6858000"/>"#;

/// A deliberately NON-default slide size: 10in x 5.625in, PowerPoint's own
/// older 16:9 preset. It must differ from
/// `xenon_core::presentation::DEFAULT_SLIDE_W_EMU`/`DEFAULT_SLIDE_H_EMU`
/// (12192000 x 6858000) in BOTH axes, because the whole point of the test
/// below is telling "read from the file" apart from "fell back to the App K
/// default".
const CUSTOM_SLD_SZ: &str = r#"<p:sldSz cx="9144000" cy="5143500"/>"#;

/// Every member of `tools/fixture-src/00_smoke/minimal`, verified against
/// that directory's own listing, except `ppt/presentation.xml` — the one
/// part this builder rewrites. Same assembly approach `tests/
/// pixel_cap_e2e.rs` already uses for its own `p:sldSz` substitution.
const OTHER_MEMBERS: &[&str] = &[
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

/// The minimal deck, reassembled with `sld_sz_xml` substituted into
/// `presentation.xml`.
fn build_pptx_with_sld_sz(sld_sz_xml: &str) -> Vec<u8> {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("minimal");
    let mut members = Vec::new();
    for rel in OTHER_MEMBERS {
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
    let mutated = original.replace(ORIGINAL_SLD_SZ, sld_sz_xml);
    members.push(compress_member(
        b"ppt/presentation.xml".to_vec(),
        mutated.as_bytes(),
    ));

    write_zip(&members).expect("write_zip assembles a valid container")
}

fn meta_of(pptx: &[u8], opts_json: &str) -> String {
    let blobs = [Blob {
        name: "document",
        bytes: pptx,
    }];
    let mut engine =
        Engine::open(&blobs, opts_json).unwrap_or_else(|e| panic!("open({opts_json}): {e}"));
    engine
        .model_view(r#"{"kind":"meta"}"#)
        .expect("the meta query must answer")
}

/// **The API-REQ-19 proof.** `Package::open`'s own XML work is limited to
/// `[Content_Types].xml` and the rels parts, all of which nest exactly one
/// level (depth 2). `presentation.xml` nests two (`<p:presentation>` ->
/// `<p:sldMasterIdLst>` -> `<p:sldMasterId/>`, depth 3) and is parsed
/// lazily, on first touch — here by `model_view("meta")`'s `p:sldSz` read.
///
/// So `max_depth: 2` is a ceiling that `open` itself never notices and that
/// only a *retained* ceiling can enforce afterwards:
///
/// * default limits -> `meta` reports the deck's real, non-default slide
///   size (9144000 x 5143500);
/// * `max_depth: 2` -> the same deck opens, but the `p:sldSz` read is now
///   refused by the guard, so `meta` falls back to the App K default
///   (12192000 x 6858000).
///
/// If `Engine` had kept rebuilding `XmlLimits::default()` after `open` (what
/// it did before this run), both calls would return the same 9144000 —
/// which is precisely the sabotage this test was checked against.
#[test]
fn xml_limits_chosen_at_open_still_govern_a_lazily_parsed_part_afterwards() {
    let pptx = build_pptx_with_sld_sz(CUSTOM_SLD_SZ);

    let at_defaults = meta_of(&pptx, "{}");
    assert_eq!(
        at_defaults,
        r#"{"modelview_version":"0.1","kind":"meta","slide_count":1,"slide_size_emu":{"cx":9144000,"cy":5143500}}"#,
        "at default limits meta must report the deck's own p:sldSz"
    );

    let at_depth_2 = meta_of(&pptx, r#"{"limits":{"max_depth":2}}"#);
    assert_eq!(
        at_depth_2,
        r#"{"modelview_version":"0.1","kind":"meta","slide_count":1,"slide_size_emu":{"cx":12192000,"cy":6858000}}"#,
        "a max_depth chosen at open must still bind when presentation.xml is first touched"
    );
    assert_ne!(
        at_defaults, at_depth_2,
        "the two option strings must not produce identical answers"
    );
}

/// Control for the test above: the *unmodified* minimal deck, reassembled
/// through this file's own zip-assembly path, must open and report the
/// original size — so any difference seen above is caused by the option
/// string, not by this test's packer differing from the real fixture packer.
#[test]
fn the_reassembled_baseline_deck_reports_its_original_slide_size() {
    let pptx = build_pptx_with_sld_sz(ORIGINAL_SLD_SZ);
    assert_eq!(
        meta_of(&pptx, "{}"),
        r#"{"modelview_version":"0.1","kind":"meta","slide_count":1,"slide_size_emu":{"cx":12192000,"cy":6858000}}"#
    );
}

// ---------------------------------------------------------------------
// 3. Bad options are typed errors, never a silent default
// ---------------------------------------------------------------------

/// Malformed `opts_json` must fail with the catalog's argument code at the
/// `"open.options"` stage — and, the part that actually matters, must NOT
/// produce a working engine. Every string here would have opened perfectly
/// happily before this run, silently using defaults.
#[test]
fn malformed_opts_json_is_a_typed_error_not_a_silent_default() {
    for bad in [
        "not json at all",
        "[]",
        "42",
        r#"{"limits":16}"#,
        r#"{"limits":{"max_parts":"lots"}}"#,
        r#"{"limits":{"max_parts":-1}}"#,
        r#"{"limits":{"max_parts":1.5}}"#,
        r#"{"limits":{"max_parts":4}"#,
        r#"{"limits":{"max_parts":4}} trailing"#,
    ] {
        let result = open_corpus("three-slides.pptx", bad);
        let err = match result {
            Ok(engine) => panic!(
                "{bad:?} silently opened with defaults ({} slides) instead of erroring",
                engine.slide_count()
            ),
            Err(e) => e,
        };
        assert_eq!(err.code(), 1, "{bad:?} -> {}", err.record());
        assert_eq!(err.name(), "E_INVALID_ARG", "{bad:?}");
        assert_eq!(err.stage(), "open.options", "{bad:?}");
    }
}

/// A misspelled ceiling name is the exact caller mistake the old
/// `_opts_json` swallowed whole. It is rejected rather than skipped (see
/// `xenon_core::open_options`'s module doc comment for why this one place
/// deliberately does not follow API-REQ-28's blanket "unknown fields are
/// ignored"), and the record names both the offending option and the list of
/// ceilings that would have been accepted.
#[test]
fn a_misspelled_ceiling_name_is_rejected_with_the_supported_list() {
    let err = open_corpus("three-slides.pptx", r#"{"limits":{"max_partz":4}}"#)
        .expect_err("a ceiling that cannot be applied must not be silently ignored");
    assert_eq!(err.code(), 1, "record was {}", err.record());
    assert_eq!(err.name(), "E_INVALID_ARG");
    assert_eq!(err.stage(), "open.options");
    assert!(err.message().contains("max_partz"), "{}", err.message());
    assert!(
        err.record().contains(r#""supported":["max_parts""#),
        "record was {}",
        err.record()
    );
}

/// App. L C.2's "null/empty options means defaults", through the real entry
/// point: all four spellings open the fixture and agree with each other.
#[test]
fn empty_and_null_options_open_exactly_as_defaults_do() {
    for spelling in ["", "   ", "null", "{}"] {
        let engine = open_corpus("three-slides.pptx", spelling)
            .unwrap_or_else(|e| panic!("{spelling:?} must mean defaults: {e}"));
        assert_eq!(engine.slide_count(), 3, "{spelling:?}");
    }
}
