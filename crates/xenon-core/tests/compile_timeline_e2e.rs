//! SPEC-07 API-REQ-18 / App L C.2 end-to-end proof for
//! `xenon_core::engine::Engine::compile_timeline`: real `.pptx` bytes in
//! through the real public entry point, Timeline IR JSON out.
//!
//! **Why this file exists at all.** `xenon-anim` (SPEC-08's compiler) has
//! been real and tested since its own first slice, but until this run
//! nothing in production called it — `crates/xenon-core/tests/anim_e2e.rs`
//! reached into `xenon_anim::node::compile_timing` directly from a test,
//! which proves the compiler works but proves nothing about the engine
//! surface App L C.2 promises callers. Every assertion below therefore
//! goes through `Engine::open` + `Engine::compile_timeline` and nothing
//! else; no test in this file calls `xenon_anim` to *produce* a value
//! (`ObjectId::derive_shape` is used only as an independent sanity anchor
//! for the expected target hex, the same way `anim_e2e.rs` already uses
//! it).
//!
//! The fixture is `corpus/00_smoke/anim-timing.pptx`, built from the
//! checked-in sources at `tools/fixture-src/00_smoke/anim-timing/` by
//! `tools/build_smoke_fixtures.ps1`. It is hand-authored (the ad hoc
//! `Test_Examples/` corpus is untracked and absent from most machines,
//! including CI — see `real_world_poi_keyframes_*` at the bottom of this
//! file, which degrades to a printed skip), and its `p:sldIdLst` is
//! deliberately authored in **reversed** file order so a slide-index
//! mapping that silently fell back to lexicographic part names would
//! address the wrong slide and fail loudly here. See that fixture's own
//! manifest `notes` field for the full list of deliberate choices.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_model::object_id::ObjectId;

const ANIMATED_PART: &str = "/ppt/slides/slide1.xml";

fn corpus_bytes(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {}: {e}", path.display()))
}

fn open_fixture(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("fixture opens")
}

/// The whole point of the run, in one assertion: the exact IR JSON bytes
/// `Engine::compile_timeline` produces for a real `.pptx` carrying a real
/// `<p:timing>` block.
///
/// An exact string equality, not a `contains` check, deliberately — it
/// pins, all at once:
///
/// - **Node order.** `nodes[]` is a pre-order walk, which is AC-REQ-10's
///   own id order. Note `n10`/`n11`/`n12` follow `n9`: any implementation
///   that sorted ids as strings would emit `n1, n10, n11, n12, n2, …` and
///   fail here, and any implementation that emitted children before
///   parents would fail here too.
/// - **Which node got which id, duration, and target.** The two behaviors
///   under the click effect (`n6` `p:set` `dur="1"`, `n7` `p:animEffect`
///   `dur="500"`) both target `cNvPr id="2"`, while `n10` (`dur="2000"`)
///   targets `cNvPr id="3"` — a pairing that any swap of document order
///   breaks visibly rather than silently.
/// - **The AC-REQ-2 broken-target row.** `spid="99"` matches no shape, so
///   `n12` survives with `"target":null` *and* a `broken-reference`
///   diagnostic. The node is never dropped.
/// - **The unmapped-element row.** `p:animClr` is a real ECMA-376 timing
///   behavior that `xenon_anim::node`'s `BEHAVIOR_TAGS` does not list, so
///   it compiles to an `opaque` node carrying the v1.9 mapping table's own
///   `approx:"unmapped_element"` mark plus an `unsupported-feature`
///   diagnostic — the IR saying what it did not understand (AC-REQ-3).
/// - **The flattening pass's absolute times.** `n8`'s `start_ms` is 500,
///   inherited from where its `p:seq` sibling's span ended (`n7`'s
///   `dur="500"`), and `span_end_ms` is 2500 (`n10`'s 2000 ms starting at
///   500).
/// - **Diagnostic order.** Compile order (document order) survives: the
///   `p:animClr` finding precedes the `spid="99"` finding, because that
///   is the order the walk met them.
/// - **End conditions (trigger-table row 7), presence AND absence.** `n5`
///   carries the fixture's two-condition `p:endCondLst` as
///   `end_triggers` (resolved click target first, `on-begin` ctn 8
///   second — document order), `n2` carries `endSync="3"` verbatim as
///   `end_sync`, and — because this is an exact-bytes equality over the
///   whole document — every OTHER node provably emits neither key
///   (absence is key omission, the only absence shape Appendix E's
///   schema has; see `xenon_core::timeline`'s own module doc comment).
///   `compile_timeline_carries_end_conditions_through_the_engine` below
///   restates these as named, targeted assertions.
///
/// One deliberately-pinned oddity worth naming so a future reader does not
/// "fix" it by accident: `n3` is click-gated (`<p:cond delay="indefinite"/>`
/// -> `{"edge":"on_click"}`) yet still carries a concrete `"start_ms":0`.
/// That is `xenon_anim::flatten`'s own documented, disclosed residual gap
/// — the spec's restated `assign()` formula gives `Seq` no `+ child.delay`
/// term at all, so a `Seq` child's own click gate is not consulted. This
/// test pins the behavior that exists; changing it is a `xenon-anim`
/// decision (and a spec question), not a serializer one.
#[test]
fn compile_timeline_emits_exact_ir_json_for_the_real_animated_slide() {
    let bytes = corpus_bytes("anim-timing.pptx");
    let mut engine = open_fixture(&bytes);

    // Independent anchors: recomputed here from the B.4 identity formula
    // rather than pasted as literals, so this test cannot drift from the
    // ObjectId derivation the rest of the engine uses.
    let shape2 = ObjectId::derive_shape(ANIMATED_PART, 2).to_hex();
    let shape3 = ObjectId::derive_shape(ANIMATED_PART, 3).to_hex();

    let expected = format!(
        concat!(
            r#"{{"ir_version":"0.1","slide":1,"span_end_ms":2500,"nodes":["#,
            r#"{{"id":"n1","kind":"par","start_ms":0,"ctn_id":1,"node_type":"tmRoot","duration_ms":"indefinite","#,
            r#""repeat":{{"until_next_click":true}},"children":["n2"]}},"#,
            r#"{{"id":"n2","kind":"seq","start_ms":0,"ctn_id":2,"node_type":"mainSeq","duration_ms":"indefinite","#,
            r#""repeat":{{"until_next_click":true}},"end_sync":"3","#,
            r#""nav_triggers":[{{"relation":"nav-prev"}},{{"relation":"nav-next"}}],"children":["n3","n8"]}},"#,
            r#"{{"id":"n3","kind":"par","start_ms":0,"ctn_id":3,"fill":"hold","trigger":{{"edge":"on_click"}},"children":["n4"]}},"#,
            r#"{{"id":"n4","kind":"par","start_ms":0,"ctn_id":4,"fill":"hold","trigger":{{"relation":"after-previous","delay_ms":0}},"children":["n5"]}},"#,
            r#"{{"id":"n5","kind":"par","start_ms":0,"ctn_id":5,"fill":"hold","node_type":"clickEffect","#,
            r#""trigger":{{"relation":"after-previous","delay_ms":0}},"#,
            r#""end_triggers":[{{"edge":"on_click","target":{{"object_id":"{shape3}"}}}},{{"relation":"on-begin","from_ctn_id":8}}],"#,
            r#""children":["n6","n7"]}},"#,
            r#"{{"id":"n6","kind":"effect","element":"set","start_ms":0,"ctn_id":6,"fill":"hold","duration_ms":1,"target":{{"object_id":"{shape2}"}}}},"#,
            r#"{{"id":"n7","kind":"effect","element":"animEffect","start_ms":0,"ctn_id":7,"duration_ms":500,"target":{{"object_id":"{shape2}"}}}},"#,
            r#"{{"id":"n8","kind":"par","start_ms":500,"ctn_id":8,"fill":"hold","trigger":{{"relation":"after-previous","delay_ms":500}},"children":["n9"]}},"#,
            r#"{{"id":"n9","kind":"par","start_ms":500,"ctn_id":9,"fill":"hold","node_type":"afterEffect","#,
            r#""trigger":{{"relation":"after-previous","delay_ms":0}},"children":["n10","n11","n12"]}},"#,
            r#"{{"id":"n10","kind":"effect","element":"animEffect","start_ms":500,"ctn_id":10,"duration_ms":2000,"target":{{"object_id":"{shape3}"}}}},"#,
            r#"{{"id":"n11","kind":"opaque","approx":"unmapped_element","reason":"unsupported-effect:p:animClr","#,
            r#""start_ms":500,"source":{{"part":"/ppt/slides/slide1.xml"}}}},"#,
            r#"{{"id":"n12","kind":"effect","element":"set","start_ms":500,"ctn_id":12,"fill":"hold","duration_ms":1,"#,
            r#""repeat":{{"count_x1000":2000}},"target":null}}"#,
            r#"],"diagnostics":["#,
            r#"{{"class":"unsupported-feature","detail":"unmapped timing element p:animClr"}},"#,
            r#"{{"class":"broken-reference","detail":"p:spTgt@spid=99 does not resolve to a shape on this slide"}}"#,
            r#"],"requires_media_runtime":false,"media_deps":[]}}"#
        ),
        // Explicit named arguments: `format_args!` cannot capture from the
        // surrounding scope when the format string is itself expanded from
        // a macro (`concat!`), so `{shape2}`/`{shape3}` have to be bound
        // here rather than picked up implicitly.
        shape2 = shape2,
        shape3 = shape3,
    );

    let json = engine
        .compile_timeline(1)
        .expect("slide index 1 is in range and compiles");
    assert_eq!(json, expected);
}

/// SPEC-08 trigger-table row 7 ("repeat + end conditions |
/// `{repeat_x1000, end:trigger?}` | `endSync` recorded verbatim (consumer
/// semantics)", `specs/spec08.tex:114`) end to end: the fixture's slide 1
/// authors a two-condition `p:endCondLst` on `cTn id="5"` and
/// `endSync="3"` on `cTn id="2"` (see the fixture manifest's own `notes`
/// item 4, including why `endSync` is authored in the attribute form
/// `xenon_anim` actually reads), and both must survive the whole real
/// pipeline — `.pptx` bytes -> `Engine::open` -> `Engine::compile_timeline`
/// -> IR JSON — as the named extension fields `end_triggers`/`end_sync`
/// (Appendix E §3's node object has no end-condition key at all — the
/// verified schema gap `xenon_core::timeline`'s module doc comment
/// documents; the emitted names/shapes are that module's disclosed
/// choice).
///
/// The exact-JSON test above already pins these bytes as part of the whole
/// document; this test restates the end-condition claims narrowly so a
/// future change that breaks THIS contract fails with a message about end
/// conditions rather than a 2,000-character full-document diff:
///
/// - the `end_triggers` OR-list crosses in full, in document order, with
///   the same `Trigger -> JSON` mapping start triggers use — including a
///   RESOLVED click-target ObjectId in end position (`spid="3"` is a real
///   shape), which is the part a hand-rolled second mapping would most
///   plausibly break;
/// - `end_sync` crosses verbatim (`"3"`, a JSON string — never
///   reinterpreted as a number, never resolved to a node id);
/// - exactly one node in the whole document carries each key: absence on
///   the other ten nodes is total key omission (Appendix E's only
///   absence shape — its node object requires just `id`/`kind` and
///   defines no null/empty sentinel), not `null` and not `[]`.
#[test]
fn compile_timeline_carries_end_conditions_through_the_engine() {
    let bytes = corpus_bytes("anim-timing.pptx");
    let mut engine = open_fixture(&bytes);
    let json = engine
        .compile_timeline(1)
        .expect("slide index 1 is in range and compiles");

    let shape3 = ObjectId::derive_shape(ANIMATED_PART, 3).to_hex();
    assert!(
        json.contains(&format!(
            r#""end_triggers":[{{"edge":"on_click","target":{{"object_id":"{shape3}"}}}},{{"relation":"on-begin","from_ctn_id":8}}]"#
        )),
        "n5's two-condition p:endCondLst must cross in document order with \
         the resolved end-position click target: {json}"
    );
    assert!(
        json.contains(r#""end_sync":"3","#),
        "n2's endSync=\"3\" must cross verbatim as a JSON string: {json}"
    );

    // Absence really is key omission, document-wide: the fixture authors
    // end conditions on exactly one node each, so exactly one occurrence
    // of each key may exist -- an emitter that started printing
    // `"end_triggers":[]` or `"end_sync":null` for the other ten nodes
    // fails here by count.
    assert_eq!(
        json.matches(r#""end_triggers":"#).count(),
        1,
        "exactly one node (n5) authors an endCondLst: {json}"
    );
    assert_eq!(
        json.matches(r#""end_sync":"#).count(),
        1,
        "exactly one node (n2) authors endSync: {json}"
    );
}

/// AC-REQ-9/AC-REQ-10 through the real `Engine::compile_timeline` entry
/// point: `corpus/00_smoke/anim-media.pptx` (see that fixture's own
/// manifest `notes` field) authors one `p:video` targeting a shape whose
/// own `a:videoFile@r:link` resolves to a real, present `ppt/media/
/// media1.mp4` part, and one `p:audio` targeting a shape whose own
/// `a:audioFile@r:link` names a `Relationship` row (`rId3`) whose own
/// `Target` (`ppt/media/media2.mp4`) is never actually included in the
/// package — a genuine dangling reference (SPEC-17's "missing media
/// part"), not merely a missing relationship row. Asserts, all at once:
/// `requires_media_runtime` flips `true`; `media_deps` lists **both**
/// names, lexicographically sorted (`"../media/media2.mp4"` before
/// `"/ppt/media/media1.mp4"` — `.` is `0x2E`, `/` is `0x2F`); and the
/// broken one produces a real `broken-reference` diagnostic naming the
/// dangling relationship, never a silent drop.
#[test]
fn compile_timeline_populates_media_deps_for_a_resolvable_and_a_broken_media_reference() {
    let bytes = corpus_bytes("anim-media.pptx");
    let mut engine = open_fixture(&bytes);
    let json = engine
        .compile_timeline(0)
        .expect("slide index 0 is in range");

    assert!(
        json.contains(r#""requires_media_runtime":true"#),
        "two real media triggers must set requires_media_runtime: {json}"
    );
    assert!(
        json.contains(r#""media_deps":["../media/media2.mp4","/ppt/media/media1.mp4"]"#),
        "media_deps must list both names, lexicographically sorted: {json}"
    );
    assert!(
        json.contains(
            r#"{"class":"broken-reference","detail":"media relationship \"rId3\" does not resolve to a present part (media_deps still lists \"../media/media2.mp4\")"}"#
        ),
        "the dangling audio reference must be diagnosed, not silently dropped: {json}"
    );
    // The resolvable video reference must NOT itself have produced a
    // second, spurious broken-reference diagnostic -- exactly one
    // BrokenMediaReference in the whole diagnostics array.
    assert_eq!(
        json.matches(r#""class":"broken-reference","detail":"media relationship"#)
            .count(),
        1,
        "only the dangling reference is broken, not the resolvable one: {json}"
    );
}

/// spec08.tex's own edge-case table, first row: "Empty `p:timing` -> IR
/// with no nodes; no diagnostics". This fixture's presentation-order
/// slide 0 (`/ppt/slides/slide2.xml`) authors no `p:timing` element at
/// all, which the compiler treats identically — the document still comes
/// back, versioned, with an empty `nodes[]`, rather than an error or a
/// missing answer.
#[test]
fn compile_timeline_emits_an_empty_but_versioned_ir_for_a_slide_without_timing() {
    let bytes = corpus_bytes("anim-timing.pptx");
    let mut engine = open_fixture(&bytes);
    let json = engine
        .compile_timeline(0)
        .expect("slide index 0 is in range");
    assert_eq!(
        json,
        r#"{"ir_version":"0.1","slide":0,"span_end_ms":null,"nodes":[],"diagnostics":[],"requires_media_runtime":false,"media_deps":[]}"#
    );
}

/// The index -> part mapping goes through true presentation order
/// (`p:sldIdLst` resolved through the rel graph), not lexicographic part
/// names. This fixture authors `sldId 256 -> rId3 -> slides/slide2.xml`
/// and `sldId 257 -> rId2 -> slides/slide1.xml`, so a lexicographic
/// fallback would hand index 0 the *animated* `slide1.xml` and index 1 the
/// empty `slide2.xml` — exactly backwards from what this asserts.
///
/// The `source.part` field on the opaque node is what makes this
/// independently checkable: it names the part the IR was actually
/// compiled from, so index 1 is provably reading `slide1.xml`.
#[test]
fn compile_timeline_addresses_slides_in_presentation_order_not_file_order() {
    let bytes = corpus_bytes("anim-timing.pptx");
    let mut engine = open_fixture(&bytes);
    assert_eq!(engine.slide_count(), 2, "fixture is a two-slide deck");

    let first = engine.compile_timeline(0).expect("index 0 in range");
    let second = engine.compile_timeline(1).expect("index 1 in range");

    assert!(
        first.contains(r#""nodes":[]"#),
        "presentation-order slide 0 is slides/slide2.xml, which has no p:timing: {first}"
    );
    assert!(
        second.contains(r#""source":{"part":"/ppt/slides/slide1.xml"}"#),
        "presentation-order slide 1 must really be compiled from slides/slide1.xml: {second}"
    );
    assert!(
        !second.contains(r#""nodes":[]"#),
        "presentation-order slide 1 is the animated one: {second}"
    );
}

/// AC-INV-1/DET-REQ-3: the IR is byte-stable. Two calls on the same engine
/// for the same slide must produce identical bytes (there is no cache yet
/// — see `Engine::compile_timeline`'s own doc comment — so this really is
/// two independent compilations, which makes it a determinism check rather
/// than a cache-hit check).
#[test]
fn compile_timeline_is_byte_stable_across_repeated_calls() {
    let bytes = corpus_bytes("anim-timing.pptx");
    let mut engine = open_fixture(&bytes);
    let a = engine.compile_timeline(1).expect("first call");
    let b = engine.compile_timeline(1).expect("second call");
    assert_eq!(a, b, "recompiling the same slide must be byte-identical");
}

/// Two engines opened independently from the same bytes agree byte for
/// byte — the cross-instance half of AC-INV-1 (nothing in the compile
/// path may depend on allocation addresses, hash iteration order, or any
/// other per-process accident).
#[test]
fn compile_timeline_is_byte_stable_across_independent_engines() {
    let bytes = corpus_bytes("anim-timing.pptx");
    let mut one = open_fixture(&bytes);
    let mut two = open_fixture(&bytes);
    assert_eq!(
        one.compile_timeline(1).expect("engine one"),
        two.compile_timeline(1).expect("engine two")
    );
}

/// App D's operation x error matrix gives `compile_timeline` an `E_RANGE`
/// (6) column; this is that path. Indexes are 0-based (App L C.6), so a
/// two-slide deck's valid range is `0..=1` and `2` is the first
/// out-of-range value — the off-by-one a 1-based reading would let
/// through.
#[test]
fn compile_timeline_rejects_an_out_of_range_slide_index() {
    let bytes = corpus_bytes("anim-timing.pptx");
    let mut engine = open_fixture(&bytes);
    let err = engine
        .compile_timeline(2)
        .expect_err("index 2 is past the end of a two-slide deck");
    assert_eq!(err.code(), 6);
    assert_eq!(err.name(), "E_RANGE");
    assert!(
        err.record().contains(r#""slide_count":2"#),
        "the error record must carry the real deck size: {}",
        err.record()
    );
}

/// The 0-based convention is load-bearing in the other direction too:
/// index 0 must be *valid* on a one-slide deck (a 1-based implementation
/// would reject it or alias it to nothing), and index 1 must not be.
#[test]
fn compile_timeline_treats_zero_as_the_first_slide_not_as_out_of_range() {
    let bytes = corpus_bytes("one-title.pptx");
    let mut engine = open_fixture(&bytes);
    let json = engine
        .compile_timeline(0)
        .expect("index 0 is the first slide of a one-slide deck");
    assert!(
        json.starts_with(r#"{"ir_version":"0.1","slide":0,"#),
        "{json}"
    );
    let err = engine
        .compile_timeline(1)
        .expect_err("a one-slide deck has no index 1");
    assert_eq!(err.name(), "E_RANGE");
}

// ---------------------------------------------------------------------
// Real-world corpus (untracked; degrades to a printed skip)
// ---------------------------------------------------------------------

/// See `anim_e2e.rs`'s own identical helper's doc comment for the full
/// "ad hoc, untracked, not-rights-cleared local corpus, must degrade to a
/// graceful skip" rationale (`Test_Examples/README.md`) -- duplicated here
/// rather than imported, the same established posture this crate's other
/// integration-test files already follow for small per-file helpers
/// (`tests/*.rs` binaries cannot share source without a `tests/common/`
/// refactor none of them needs for anything else).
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

/// The same entry point against a genuinely PowerPoint-authored file
/// (`Test_Examples/pptx/poi_keyframes.pptx`, via Apache POI's test data —
/// `Test_Examples/README.md`: "animations: 28 slides, all 28 contain real
/// `<p:timing>` animation blocks (verified)"). `anim_e2e.rs` already pins
/// that file's slide-1 tree in structural detail *below* the Engine; this
/// checks that the same file survives the full `Engine::compile_timeline`
/// path and produces the IR shape a consumer would actually receive.
///
/// Asserted narrowly on purpose: the hand-authored fixture above is where
/// exact bytes are pinned (it is present on every machine), so this one
/// checks the claims that are robust to the file's own details — real
/// nodes, real resolved target, and the `n`+ordinal id scheme.
#[test]
fn real_world_poi_keyframes_slide1_compiles_through_the_engine() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_keyframes.pptx") else {
        return;
    };
    let mut engine = open_fixture(&bytes);
    let json = engine
        .compile_timeline(0)
        .expect("slide index 0 is in range");

    assert!(
        json.starts_with(r#"{"ir_version":"0.1","slide":0,"#),
        "{json}"
    );
    assert!(
        json.contains(r#"{"id":"n1","kind":"par""#),
        "the tmRoot is a p:par and claims the first pre-order id: {json}"
    );
    assert!(
        json.contains(r#""nav_triggers":[{"relation":"nav-prev"},{"relation":"nav-next"}]"#),
        "this file's own mainSeq authors prevCondLst then nextCondLst: {json}"
    );
    // AC-REQ-11's fourth clause (docs/Gaps.md §4's "until-next-click gap",
    // closed this round): this real file's own tmRoot/mainSeq nodes
    // (`p:cTn id="1" dur="indefinite" ... nodeType="tmRoot"` and
    // `p:cTn id="2" dur="indefinite" nodeType="mainSeq"`, hand-verified in
    // the raw slide1.xml while building this assertion) author no
    // `repeatCount` at all, so both must derive `repeat.until_next_click`
    // -- not just the hand-authored `anim-timing.pptx` fixture the exact-
    // JSON test above already pins.
    assert_eq!(
        json.matches(r#""duration_ms":"indefinite","repeat":{"until_next_click":true}"#)
            .count(),
        2,
        "both tmRoot (n1) and mainSeq (n2) must derive repeat.until_next_click: {json}"
    );
    // The real shape this deck animates on slide 1 is cNvPr id="11"
    // ("Striped Right Arrow 10") -- the same anchor anim_e2e.rs verifies
    // independently against the lifted shape tree.
    let arrow = ObjectId::derive_shape("/ppt/slides/slide1.xml", 11).to_hex();
    assert!(
        json.contains(&format!(r#""target":{{"object_id":"{arrow}"}}"#)),
        "p:spTgt spid=\"11\" must resolve through the engine path too: {json}"
    );
}

/// Every slide of the same real file compiles through the engine without
/// panicking and without ever returning an error — spec08.tex's own
/// "compilation never fails; problems are diagnostics" contract, exercised
/// across 28 real authored timing trees rather than one.
#[test]
fn real_world_poi_keyframes_every_slide_compiles_without_erroring() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_keyframes.pptx") else {
        return;
    };
    let mut engine = open_fixture(&bytes);
    let count = engine.slide_count();
    assert!(count > 0, "the file has slides");
    let mut non_empty = 0_u32;
    for i in 0..count {
        let json = engine
            .compile_timeline(i)
            .unwrap_or_else(|e| panic!("slide {i} must compile, not error: {e}"));
        assert!(json.contains(r#""ir_version":"0.1""#), "slide {i}: {json}");
        if !json.contains(r#""nodes":[]"#) {
            non_empty += 1;
        }
    }
    assert_eq!(
        non_empty, count,
        "README.md records that all {count} slides carry a real p:timing block"
    );
}
