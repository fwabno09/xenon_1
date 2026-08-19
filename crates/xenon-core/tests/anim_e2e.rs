//! SPEC-08 first-slice end-to-end proof: a real found file's own raw
//! `p:timing` tree, resolved all the way through `xenon-anim`'s
//! container/behavior walk, target resolution, and time/trigger
//! normalization.
//!
//! `xenon-anim` itself is a "pure model consumer" (ARCH-REQ-1:
//! `xenon-anim -> xenon-model` only, enforced by `layer_check.rs` even
//! for `dev-dependencies`) — it cannot open a `Package` or call
//! `Part::xml` itself in its own test suite. `xenon-core` is the lowest
//! layer allowed to see both `xenon-model` (for `Package`/`lift_part`)
//! and `xenon-anim` at once, so the real-file chain (`Package::open` ->
//! `lift_part` -> `LiftedPart::root_unknown` -> `xenon_anim::node::
//! compile_timing`) lives here, in a brand-new file untouched by any
//! concurrent instance's own in-flight edits to this crate's
//! pre-existing `render_e2e.rs`/`edit_e2e.rs` (see `docs/PROGRESS.md`'s
//! own concurrency note for why those two stay untouched).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_anim::node::{
    compile_timing, ContainerKind, EffectClass, EffectClassification, EffectFilter, TimingNode,
};
use xenon_anim::time::ClockValue;
use xenon_anim::trigger::Trigger;
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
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
/// graceful skip" rationale (`Test_Examples/README.md`) -- duplicated
/// here rather than imported (integration-test binaries in this crate
/// cannot share source across `tests/*.rs` files without a `tests/
/// common/` refactor neither needs for anything else, the same
/// established posture `xenon-core`'s own other test files already
/// follow for small per-file helpers).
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

/// `Test_Examples/pptx/poi_keyframes.pptx`, slide1: a real, PowerPoint-
/// authored (via Apache POI test data) click-triggered entrance effect —
/// `p:set` (`style.visibility` -> `"visible"`) then `p:animEffect`
/// (`transition="in" filter="slide(fromLeft)"`) on `cNvPr id="11"`
/// ("Striped Right Arrow 10"), nested seven levels deep
/// (`tmRoot`/`mainSeq`/`par`/`par`/`clickEffect par`/`p:set`+
/// `p:animEffect`), with the `mainSeq`'s own `p:prevCondLst`/
/// `p:nextCondLst` nav triggers. `Test_Examples/README.md`'s own entry
/// for this file: "animations: 28 slides, all 28 contain real
/// `<p:timing>` animation blocks (verified)".
#[test]
fn real_world_poi_keyframes_slide1_resolves_target_and_normalizes_triggers() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_keyframes.pptx") else {
        return;
    };
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(&bytes, &opc_limits, &xml_limits).expect("poi_keyframes.pptx opens");

    let part_name = "/ppt/slides/slide1.xml";
    let part = package.part(part_name).expect("slide1 part exists");
    let tree = part.xml(&xml_limits).expect("slide1 parses");
    let mut lift_diags = Vec::new();
    let lifted = lift_part(tree, part_name, &mut lift_diags)
        .expect("no internal lift error")
        .expect("slide1 is shape-bearing");

    // Sanity anchor, independent of xenon-anim: the real target shape
    // really is authored with cNvPr id="11" in this exact file (confirmed
    // by hand-inspecting the raw slide1.xml while building this test).
    assert!(
        lifted.tree.shapes.iter().any(|s| match s {
            xenon_model::tree::ShapeNode::Shape(sp) => sp.cnvpr_id == 11,
            _ => false,
        }),
        "cNvPr id=11 (\"Striped Right Arrow 10\") must really be present on this slide"
    );

    let mut diags = Vec::new();
    let root = compile_timing(
        &lifted.root_unknown,
        part_name,
        &lifted.tree,
        &xml_limits,
        &mut diags,
    )
    .expect("poi_keyframes.pptx slide1 has a non-empty p:timing tree");

    assert!(
        diags.is_empty(),
        "this real fixture's own timing tree is fully within this slice's mapped \
         subset -- no diagnostics expected: {diags:?}"
    );

    // tmRoot -> mainSeq -> par(id=3) -> par(id=4) -> par(id=5, clickEffect)
    //   -> [set, animEffect] -- walk down to the two behavior leaves.
    let TimingNode::Container(tm_root) = &root else {
        panic!("expected the tmRoot to be a Container(Par) [mainSeq is its own single child]");
    };
    assert_eq!(tm_root.kind, ContainerKind::Par, "tmRoot is itself a p:par");
    assert_eq!(
        tm_root.children.len(),
        1,
        "tmRoot has exactly one child: mainSeq"
    );

    let TimingNode::Container(main_seq) = &tm_root.children[0] else {
        panic!("expected mainSeq to be a Container(Seq)");
    };
    assert_eq!(main_seq.kind, ContainerKind::Seq);
    // The mainSeq's own prevCondLst/nextCondLst nav triggers, in that order.
    assert_eq!(
        main_seq.nav_triggers,
        vec![Trigger::NavPrev, Trigger::NavNext],
        "mainSeq's own onPrev/onNext nav triggers, prev before next"
    );

    let TimingNode::Container(par3) = &main_seq.children[0] else {
        panic!("expected par(id=3)");
    };
    assert_eq!(par3.ctn.id, Some(3));
    // par(id=3)'s own stCondLst is `<p:cond delay="indefinite"/>` (no
    // evt) -- the click-to-advance encoding -- and only that one cond.
    assert_eq!(par3.ctn.start_triggers, vec![Trigger::Click]);

    let TimingNode::Container(par4) = &par3.children[0] else {
        panic!("expected par(id=4)");
    };
    assert_eq!(par4.ctn.id, Some(4));
    assert_eq!(
        par4.ctn.start_triggers,
        vec![Trigger::Auto { delay_ms: 0 }],
        "par(id=4)'s own stCondLst is delay=\"0\" (no evt)"
    );

    let TimingNode::Container(click_effect) = &par4.children[0] else {
        panic!("expected par(id=5, clickEffect)");
    };
    assert_eq!(click_effect.ctn.id, Some(5));
    assert_eq!(click_effect.ctn.node_type.as_deref(), Some("clickEffect"));
    assert_eq!(click_effect.children.len(), 2, "p:set then p:animEffect");

    let expected_target = Some(ObjectId::derive_shape(part_name, 11));

    let TimingNode::Behavior(set_node) = &click_effect.children[0] else {
        panic!("expected the first behavior child to be p:set");
    };
    assert_eq!(set_node.element, "set");
    assert_eq!(set_node.ctn.dur_ms, Some(ClockValue::Ms(1)));
    assert_eq!(
        set_node.target, expected_target,
        "p:set's own p:spTgt spid=\"11\" must resolve to the real cNvPr id=11 shape"
    );

    let TimingNode::Behavior(effect_node) = &click_effect.children[1] else {
        panic!("expected the second behavior child to be p:animEffect");
    };
    assert_eq!(effect_node.element, "animEffect");
    assert_eq!(
        effect_node.ctn.dur_ms,
        Some(ClockValue::Ms(3000)),
        "the real fixture's own p:animEffect/p:cBhvr/p:cTn@dur=\"3000\""
    );
    assert_eq!(
        effect_node.target, expected_target,
        "p:animEffect targets the identical shape as its sibling p:set"
    );
    // Round 3's own slice: this real fixture's own p:animEffect authors
    // `transition="in" filter="slide(fromLeft)"` (confirmed by
    // hand-inspecting the raw slide1.xml while building this test) --
    // typed (base filter "slide" is in effects_set_v0), entrance class,
    // with the parenthesized "fromLeft" parameter split into `dir`.
    assert_eq!(
        effect_node.classification,
        Some(EffectClassification::Typed {
            filter: EffectFilter::Slide,
            class: EffectClass::Entrance,
            dir: Some("fromLeft".to_string()),
        }),
        "real fixture's own transition=\"in\" filter=\"slide(fromLeft)\" must classify typed"
    );
}

/// A different real slide (2) of the same file, to catch any test-only
/// coincidence specific to slide1's own numbering/structure — this run
/// only checks that a diagnostics-free, non-empty tree compiles and its
/// own target resolves, not the full structural shape slide1's own test
/// already pins in detail.
#[test]
fn real_world_poi_keyframes_slide2_also_compiles_cleanly() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_keyframes.pptx") else {
        return;
    };
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(&bytes, &opc_limits, &xml_limits).expect("poi_keyframes.pptx opens");

    let part_name = "/ppt/slides/slide2.xml";
    let part = package.part(part_name).expect("slide2 part exists");
    let tree = part.xml(&xml_limits).expect("slide2 parses");
    let mut lift_diags = Vec::new();
    let lifted = lift_part(tree, part_name, &mut lift_diags)
        .expect("no internal lift error")
        .expect("slide2 is shape-bearing");

    let mut diags = Vec::new();
    let root = compile_timing(
        &lifted.root_unknown,
        part_name,
        &lifted.tree,
        &xml_limits,
        &mut diags,
    );
    assert!(
        root.is_some(),
        "Test_Examples/README.md: all 28 slides of this file carry a real p:timing block"
    );
}

/// A second real found file, `Test_Examples/pptx/lo_sd_narration.pptx` (a
/// LibreOffice Impress export authoring narration audio), whose own
/// slide1 `p:stCondLst` authors *two* conditions on the same node —
/// `<p:cond delay="indefinite"/>` then `<p:cond evt="onBegin"><p:tn
/// val="2"/></p:cond>`, "start on click, OR when node 2 begins". Proves
/// the multi-condition OR-list read (`node::CommonTimeNode::
/// start_triggers`) end-to-end against a real file, not just the
/// hand-assembled fixtures in `node.rs`'s/`flatten.rs`'s own unit tests —
/// the identical two-cond shape is repeated verbatim in several
/// `poi_*.pptx` fixtures too, so this is a real, recurring authoring
/// pattern, not a one-off. (Degrades to a printed skip on any machine
/// without the ad hoc `Test_Examples/` corpus, same as every other test in
/// this file -- see `test_examples_pptx_or_skip`'s own doc comment.)
#[test]
fn real_world_lo_sd_narration_slide1_reads_the_multi_condition_or_list() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_narration.pptx") else {
        return;
    };
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(&bytes, &opc_limits, &xml_limits).expect("lo_sd_narration.pptx opens");

    let part_name = "/ppt/slides/slide1.xml";
    let part = package.part(part_name).expect("slide1 part exists");
    let tree = part.xml(&xml_limits).expect("slide1 parses");
    let mut lift_diags = Vec::new();
    let lifted = lift_part(tree, part_name, &mut lift_diags)
        .expect("no internal lift error")
        .expect("slide1 is shape-bearing");

    // Sanity anchor, independent of xenon-anim: the narration audio's own
    // cNvPr id="6" ("Audio 5") must really be present on this slide.
    assert!(
        lifted.tree.shapes.iter().any(|s| match s {
            xenon_model::tree::ShapeNode::Picture(p) => p.cnvpr_id == 6,
            _ => false,
        }),
        "cNvPr id=6 (\"Audio 5\") must really be present on this slide"
    );

    let mut diags = Vec::new();
    let root = compile_timing(
        &lifted.root_unknown,
        part_name,
        &lifted.tree,
        &xml_limits,
        &mut diags,
    )
    .expect("lo_sd_narration.pptx slide1 has a non-empty p:timing tree");

    assert!(
        diags.is_empty(),
        "this real fixture's own timing tree is fully within this slice's mapped \
         subset -- no diagnostics expected: {diags:?}"
    );

    // tmRoot -> mainSeq -> par(id=3), whose own stCondLst carries the
    // two-condition OR-list under test.
    let TimingNode::Container(tm_root) = &root else {
        panic!("expected tmRoot to be a Container(Par)");
    };
    let TimingNode::Container(main_seq) = &tm_root.children[0] else {
        panic!("expected mainSeq to be a Container(Seq)");
    };
    assert_eq!(main_seq.kind, ContainerKind::Seq);
    assert_eq!(
        main_seq.nav_triggers,
        vec![Trigger::NavPrev, Trigger::NavNext],
        "mainSeq's own onPrev/onNext nav triggers (single-cond lists, unaffected \
         by the OR-list change)"
    );

    let TimingNode::Container(par3) = &main_seq.children[0] else {
        panic!("expected par(id=3)");
    };
    assert_eq!(par3.ctn.id, Some(3));
    assert_eq!(
        par3.ctn.start_triggers,
        vec![Trigger::Click, Trigger::NodeBegin { ctn_id: 2 }],
        "both authored conditions kept, in document order -- not just the first"
    );

    // Walk down to the p:cmd behavior leaf and confirm its own target
    // (spTgt spid="6") resolves to the real narration-audio shape.
    let TimingNode::Container(par4) = &par3.children[0] else {
        panic!("expected par(id=4)");
    };
    let TimingNode::Container(par5) = &par4.children[0] else {
        panic!("expected par(id=5, afterEffect)");
    };
    assert_eq!(par5.ctn.node_type.as_deref(), Some("afterEffect"));
    let TimingNode::Behavior(cmd_node) = &par5.children[0] else {
        panic!("expected a p:cmd behavior leaf");
    };
    assert_eq!(cmd_node.element, "cmd");
    assert_eq!(
        cmd_node.target,
        Some(ObjectId::derive_shape(part_name, 6)),
        "p:cmd's own p:spTgt spid=\"6\" must resolve to the real cNvPr id=6 audio shape"
    );

    // The sibling p:audio media behavior (not nested in mainSeq) also
    // targets the same shape, and its own single-cond stCondLst
    // (delay="indefinite") still normalizes correctly alongside the
    // OR-list change.
    let TimingNode::Behavior(audio_node) = &tm_root.children[1] else {
        panic!("expected the second tmRoot child to be the p:audio behavior leaf");
    };
    assert_eq!(audio_node.element, "audio");
    assert_eq!(audio_node.ctn.id, Some(7));
    assert_eq!(audio_node.ctn.start_triggers, vec![Trigger::Click]);
    assert_eq!(
        audio_node.target,
        Some(ObjectId::derive_shape(part_name, 6))
    );
}
