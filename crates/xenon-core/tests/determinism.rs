//! SPEC-10 (Determinism Harness) — DET-REQ-1 / DET-REQ-10 repeated-run
//! protocol, made real rather than only documented.
//!
//! Gap this file closes: nothing in this workspace ever ran the
//! documented repeated-run protocol as an actual test. `render_e2e.rs`'s
//! own RN-INV-1 tests (`python_pptx_render_is_byte_identical_across_two_
//! calls`, `every_00_smoke_fixture_slide_renders_byte_identically_when_
//! recomputed`) call the render path exactly *twice*, always *within
//! the same test process* — real coverage, but not DET-REQ-10's actual
//! protocol shape (an N-repeat same-process leg PLUS a separate
//! fresh-process leg, because "differs only in a fresh process" is a
//! distinct, real bug class — init-order/uninitialized-state
//! nondeterminism — that two same-process calls structurally cannot
//! surface). This file adds both legs for real, using SHA-256 hashing
//! over the render output (DET-REQ-8's canonical hash rule) rather than
//! raw `assert_eq!` on PNG bytes, plus the spec's own explicitly-named
//! "harness self-test" acceptance criterion (see the last test below).
//!
//! Honest scope: DET-REQ-8 lists four hashable artifact classes (PNG
//! frame bytes, canonical report JSON, IR bytes, the DET-REQ-3 geometry
//! fingerprint). Three now have a concrete, callable producer anywhere in
//! this codebase: `xenon_core::render::render_all_slides` (frame bytes);
//! `xenon_layout::scene::geometry_fingerprint` (DET-REQ-3's geometry
//! comparand — canonical SHA-256 over a `ResolvedScene`'s rects and
//! transforms; see that function's own doc comment for the still-missing
//! per-line-glyph half of DET-REQ-3's text, which has no producer of its
//! own yet); and, added in this round, canonical report JSON via
//! `xenon_core::verify::verify_document` -> `Report::to_json_string`
//! (`xenon-verify`'s hand-rolled canonical writer, `crates/xenon-verify/
//! src/json.rs` — the module doc there already asserts fixed field order
//! and sorted free-form maps make its output canonical by construction;
//! this file is what actually *proves* that by repeated-run hash
//! comparison instead of only asserting it). A prior version of this
//! comment claimed report JSON "still ha[d] no producer at all" — that was
//! true when this file was first written but is no longer true; the
//! producer existed already (`Report::to_json_string`, used elsewhere for
//! single-run JSON-shape assertions, e.g. `xenon-cli/tests/verify_cli.rs`)
//! but no test anywhere ran the DET-REQ-10 repeated-run *protocol* over it
//! specifically, so this file's own scope note was stale. IR bytes
//! (`Engine::compile_timeline`'s Timeline IR JSON) likely has a producer
//! too now but is left for a follow-on slice: it needs a stateful,
//! `&mut Engine` call keyed by slide index rather than a plain
//! `&[u8] -> String` free function, so wiring it into this file's
//! same-process/fresh-process harness shape is a distinct, separately-
//! sized piece of work, not a two-line addition. DET-REQ-10's literal
//! counts (100 same-process + 10 fresh-process, CI-tier) are scaled down
//! to the numbers the spec's own "Local determinism loop" section names
//! for local/every-`cargo test` use (10 same-process + 3 fresh-process) so
//! this stays fast enough to run on every invocation, not just nightly.
//! DET-REQ-7's cross-platform matrix is untouched — this only ever runs
//! on whatever single platform executes `cargo test`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};
use xenon_core::render::{render_all_slides, resolve_slide_scene_with_chain, slide_part_names};
use xenon_core::verify::verify_document;
use xenon_layout::scene::geometry_fingerprint;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_pptx_path(name: &str) -> PathBuf {
    repo_root().join("corpus").join("00_smoke").join(name)
}

/// One pass of the DET-REQ pseudocode's `run_all_ops_hash`, scoped (see
/// module doc) to this codebase's one concrete hashable artifact class:
/// every slide's rendered PNG bytes, in the deck's own resolved order.
/// Hashing `index_1based` alongside each slide's bytes (not just
/// concatenating the bytes) means a reordering bug — same slides, wrong
/// order — changes the hash too, the "check ORDER/STRUCTURE, not just
/// presence" class this project's own standing test discipline names,
/// applied here to render output instead of model structure.
///
/// `inject_fresh_process_variance`, when true, folds this process's own
/// OS pid into the hash — a controlled stand-in for the real "init-order"
/// nondeterminism class (e.g. an uninitialized/unsorted iteration order
/// seeded per-process) that DET-REQ-10 names as the reason a
/// fresh-process leg exists at all: identical across repeats *within*
/// one process, but different across every real fresh process. Used
/// only by the harness sensitivity self-test at the bottom of this file
/// — never enabled in the tests that assert the real engine is
/// deterministic.
fn render_hash(pptx_bytes: &[u8], inject_fresh_process_variance: bool) -> (usize, String) {
    let outcomes = render_all_slides(pptx_bytes, None, None, false)
        .expect("render_all_slides should open this fixture and enumerate its slides");
    let mut hasher = Sha256::new();
    for outcome in &outcomes {
        hasher.update(outcome.index_1based.to_le_bytes());
        let png = outcome
            .result
            .as_ref()
            .unwrap_or_else(|e| panic!("slide {} failed to render: {e}", outcome.index_1based));
        hasher.update((png.len() as u64).to_le_bytes());
        hasher.update(png);
    }
    if inject_fresh_process_variance {
        hasher.update(std::process::id().to_le_bytes());
    }
    (outcomes.len(), format!("{:x}", hasher.finalize()))
}

/// DET-REQ-8's second hashable artifact class made real: "canonical
/// report JSON bytes (the engine's serialization is already canonical —
/// asserted)". This function is the harness's actual check of that
/// parenthetical assertion, not a restatement of it — it runs the real
/// `open -> verify -> serialize` path end to end
/// (`xenon_core::verify::verify_document`, the same free function
/// `xenon-cli`'s own `verify` subcommand calls) and hashes the resulting
/// canonical JSON string's UTF-8 bytes with SHA-256, the exact hash rule
/// DET-REQ-8 names. Hashing the byte length ahead of the bytes themselves
/// (matching `render_hash`'s own per-artifact framing above) means a
/// truncated-vs-padded pair of otherwise-identical-prefix strings cannot
/// collide.
fn report_hash(pptx_bytes: &[u8]) -> String {
    let report = verify_document(pptx_bytes)
        .expect("verify_document should open and verify this fixture");
    let json = report.to_json_string();
    let mut hasher = Sha256::new();
    hasher.update((json.len() as u64).to_le_bytes());
    hasher.update(json.as_bytes());
    format!("{:x}", hasher.finalize())
}

const CHILD_FIXTURE_ENV: &str = "XENON_DET_CHILD_FIXTURE";
const CHILD_INJECT_ENV: &str = "XENON_DET_CHILD_INJECT";
const CHILD_MARKER: &str = "XENON_DET_CHILD_HASH=";
const CHILD_REPORT_MARKER: &str = "XENON_DET_CHILD_REPORT_HASH=";

/// Not a standalone test in its own right — a no-op whenever
/// `CHILD_FIXTURE_ENV` is unset, which is the case for every normal
/// `cargo test` invocation (so it contributes one trivially-passing
/// test, nothing more). `cargo test` has no built-in way to fork a bare
/// child running "just this one test" any other way, so the driver
/// function below re-invokes this exact same compiled test binary
/// (`std::env::current_exe()`) with `--exact determinism_child_entry
/// --nocapture` and this env var set, and reads the printed hash back
/// off the child's stdout. This is how DET-REQ-10's fresh-process leg
/// gets made real inside a plain `cargo test` run.
///
/// Prints *both* the render-hash marker and the report-hash marker every
/// time: one child process, one real `Package::open` of the fixture
/// bytes, both DET-REQ-8 artifact classes hashed off that same open —
/// exactly mirroring the spec's own `run_all_ops_hash` pseudocode ("one
/// hash over the concatenated canonical outputs", §"Determinism harness
/// pseudocode"), except kept as two separate markers rather than one
/// concatenated hash so a caller that only wants one leg (e.g. the
/// render-only fresh-process sensitivity self-test below) can ignore the
/// marker it does not need instead of the two artifact classes silently
/// masking each other inside a single combined digest.
#[test]
fn determinism_child_entry() {
    let Ok(fixture) = std::env::var(CHILD_FIXTURE_ENV) else {
        return;
    };
    let inject = std::env::var(CHILD_INJECT_ENV).is_ok();
    let bytes = fs::read(&fixture).unwrap_or_else(|e| panic!("read {fixture}: {e}"));
    let (_, hash) = render_hash(&bytes, inject);
    println!("{CHILD_MARKER}{hash}");
    println!("{CHILD_REPORT_MARKER}{}", report_hash(&bytes));
    std::process::exit(0);
}

/// Spawns one fresh child process running exactly [`determinism_child_entry`]
/// on `fixture_path` and returns its raw stdout (both markers, one per
/// line) for a caller to pick a marker out of. Shared by
/// [`run_fresh_process_hash`] and [`run_fresh_process_report_hash`] so
/// there is exactly one place that knows how to spawn the child — two
/// independent spawn implementations could drift (e.g. one forgetting
/// `--nocapture`, silently swallowing the very stdout the harness reads
/// hashes back from).
fn spawn_child_stdout(fixture_path: &Path, inject: bool) -> String {
    let exe = std::env::current_exe().expect("current_exe should resolve inside a test binary");
    let mut cmd = Command::new(exe);
    cmd.arg("--exact")
        .arg("determinism_child_entry")
        .arg("--nocapture")
        .env(CHILD_FIXTURE_ENV, fixture_path);
    if inject {
        cmd.env(CHILD_INJECT_ENV, "1");
    }
    let output = cmd.output().expect("spawn fresh child test process");
    assert!(
        output.status.success(),
        "child determinism run exited non-zero (status {:?}); stdout={} stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn run_fresh_process_hash(fixture_path: &Path, inject: bool) -> String {
    let stdout = spawn_child_stdout(fixture_path, inject);
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(CHILD_MARKER))
        .unwrap_or_else(|| panic!("child produced no render-hash marker; stdout was: {stdout}"))
        .to_string()
}

/// DET-REQ-8/DET-REQ-10 fresh-process leg for canonical report JSON: same
/// spawn mechanism as [`run_fresh_process_hash`], reading the report-hash
/// marker instead of the render-hash marker off the same child's stdout.
/// No `inject` parameter — the pid-injection sensitivity self-test is
/// exercised once, generically, via the render-hash leg
/// (`harness_sensitivity_self_test_detects_injected_fresh_process_divergence`
/// below); the spec's own acceptance criterion ("harness sensitivity test
/// green") is a single named test, not one instance per artifact class.
fn run_fresh_process_report_hash(fixture_path: &Path) -> String {
    let stdout = spawn_child_stdout(fixture_path, false);
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(CHILD_REPORT_MARKER))
        .unwrap_or_else(|| panic!("child produced no report-hash marker; stdout was: {stdout}"))
        .to_string()
}

/// DET-REQ-10's same-process leg (10x — the spec's own "Local
/// determinism loop" section's stated local-dev count) on a real corpus
/// fixture with actual authored shape/text content: 10 sequential
/// `render_all_slides` calls on the identical input bytes must all hash
/// identically, and must all agree on slide *count* too.
#[test]
fn same_process_ten_repeats_are_hash_identical_ascii_text() {
    let bytes = fs::read(corpus_pptx_path("ascii-text.pptx")).expect("read ascii-text.pptx");
    let mut counts = Vec::new();
    let mut hashes = Vec::new();
    for _ in 0..10 {
        let (count, hash) = render_hash(&bytes, false);
        counts.push(count);
        hashes.push(hash);
    }
    assert!(
        counts.iter().all(|c| *c == counts[0]),
        "DET-REQ-10: slide count must be stable across same-process repeats, got {counts:?}"
    );
    assert!(
        hashes.iter().all(|h| h == &hashes[0]),
        "DET-REQ-1/DET-REQ-10: 10 same-process repeats diverged: {hashes:?}"
    );
}

/// Same protocol, a second real fixture with a different shape/text mix
/// (three slides instead of one) so this isn't a single-fixture fluke.
#[test]
fn same_process_ten_repeats_are_hash_identical_three_slides() {
    let bytes = fs::read(corpus_pptx_path("three-slides.pptx")).expect("read three-slides.pptx");
    let mut counts = Vec::new();
    let mut hashes = Vec::new();
    for _ in 0..10 {
        let (count, hash) = render_hash(&bytes, false);
        counts.push(count);
        hashes.push(hash);
    }
    assert_eq!(
        counts[0], 3,
        "three-slides.pptx should resolve to exactly 3 slides"
    );
    assert!(
        counts.iter().all(|c| *c == counts[0]),
        "slide count unstable across same-process repeats: {counts:?}"
    );
    assert!(
        hashes.iter().all(|h| h == &hashes[0]),
        "10 same-process repeats diverged: {hashes:?}"
    );
}

/// DET-REQ-10's fresh-process leg (3x — the spec's own local-loop count)
/// — genuinely new coverage class, not exercised anywhere else in this
/// workspace: spawns 3 real independent child processes, each opening
/// and rendering the same fixture from a cold process start, and
/// compares their hashes against each other AND against one
/// same-process computation.
#[test]
fn fresh_process_three_repeats_are_hash_identical_ascii_text() {
    let path = corpus_pptx_path("ascii-text.pptx");
    let bytes = fs::read(&path).expect("read ascii-text.pptx");
    let (_, in_process_hash) = render_hash(&bytes, false);

    let mut hashes = vec![in_process_hash];
    for _ in 0..3 {
        hashes.push(run_fresh_process_hash(&path, false));
    }
    assert!(
        hashes.iter().all(|h| h == &hashes[0]),
        "DET-REQ-10: fresh-process runs (or the in-process baseline) diverged: {hashes:?}"
    );
}

/// The spec's own explicitly-named acceptance test ("Test plan &
/// acceptance": "The harness self-tests: injected nondeterminism ...
/// must be caught ... (detector sensitivity check)") — proof this
/// harness would actually notice a real divergence, not just that it
/// happens to pass on decks that are already stable.
///
/// `inject_fresh_process_variance=true` folds each process's own OS pid
/// into the hash — a controlled stand-in for a real init-order bug
/// (e.g. an unsorted/uninitialized iteration order reseeded per
/// process) that must be: (a) invisible to the same-process leg (the
/// pid is constant across repeats within one process — checked below,
/// so this self-test cannot pass merely by being a generic hash
/// breaker), and (b) caught by the fresh-process leg (two independent
/// child processes have different real pids). This mirrors the spec's
/// own edge-case wording verbatim ("divergence only in fresh-process
/// runs ... bundle marks `fresh_process_only`").
#[test]
fn harness_sensitivity_self_test_detects_injected_fresh_process_divergence() {
    let path = corpus_pptx_path("ascii-text.pptx");
    let bytes = fs::read(&path).expect("read ascii-text.pptx");

    // Same-process sanity: the injected pid must be stable across this
    // process's own repeats (proves the injection is specifically a
    // fresh-process-only divergence, not a plain hash-breaker that would
    // make this self-test meaningless).
    let (_, a) = render_hash(&bytes, true);
    let (_, b) = render_hash(&bytes, true);
    assert_eq!(
        a, b,
        "sanity: injected pid must be stable within one process's own repeats"
    );

    // Fresh-process leg: two independently spawned children must now
    // disagree with each other (different real OS pids).
    let child_a = run_fresh_process_hash(&path, true);
    let child_b = run_fresh_process_hash(&path, true);
    assert_ne!(
        child_a, child_b,
        "harness sensitivity self-test FAILED: injected fresh-process \
         nondeterminism was not detected -- two independent child \
         processes produced the identical hash, which should be \
         statistically near-impossible with a live OS pid folded in"
    );
}

/// Fully independent resolution of a real corpus fixture: fresh
/// `Package::open`, fresh lift, fresh `resolve_scene_with_chain` call
/// (all inside `resolve_slide_scene_with_chain`), starting from the
/// identical on-disk bytes each time -- no shared intermediate value
/// between the two runs at all, not even the `Package`.
fn geometry_fingerprints_for(bytes: &[u8]) -> Vec<String> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(bytes, &opc_limits, &xml_limits).expect("open should succeed on a fixture");
    let names = slide_part_names(&package);
    assert!(
        !names.is_empty(),
        "fixture should contain at least one slide part"
    );
    names
        .iter()
        .map(|name| {
            let scene = resolve_slide_scene_with_chain(bytes, name)
                .unwrap_or_else(|e| panic!("resolve {name}: {e:?}"));
            geometry_fingerprint(&scene)
        })
        .collect()
}

/// DET-REQ-3: `xenon_layout::scene::geometry_fingerprint` is the geometry
/// half of the cross-platform determinism comparand DET-REQ-2/DET-REQ-7
/// need to compare across platforms without ever shipping raw pixels.
/// Its core promise -- two *independent* resolutions of the identical
/// input must fingerprint identically -- is proven here at the real-file
/// level (not just the hand-built-`ResolvedScene` unit tests in
/// `xenon-layout/src/scene.rs`): two full from-scratch pipeline runs
/// (`Package::open` -> lift -> `resolve_scene_with_chain` ->
/// `geometry_fingerprint`), starting from the same fixture bytes, on two
/// real corpus decks (a single-slide and a three-slide fixture, so this
/// is not a single-fixture fluke), per slide.
#[test]
fn geometry_fingerprint_is_identical_across_two_independent_real_pptx_resolves() {
    let mut first_slide_fingerprints = Vec::new();
    for fixture in ["ascii-text.pptx", "three-slides.pptx"] {
        let bytes =
            fs::read(corpus_pptx_path(fixture)).unwrap_or_else(|e| panic!("read {fixture}: {e}"));
        let run_a = geometry_fingerprints_for(&bytes);
        let run_b = geometry_fingerprints_for(&bytes);
        assert_eq!(
            run_a, run_b,
            "DET-REQ-3: two independent resolves of {fixture} produced \
             different geometry fingerprints (per-slide, in order)"
        );
        if fixture == "three-slides.pptx" {
            assert_eq!(run_a.len(), 3, "three-slides.pptx should have 3 slides");
        }
        first_slide_fingerprints.push(run_a[0].clone());
    }
    // Sanity floor: a constant-string or otherwise degenerate
    // `geometry_fingerprint` implementation would make every equality
    // check above pass vacuously. ascii-text.pptx's own slide1 resolves
    // one real xfrm-bearing shape (the fixture render_e2e.rs's own
    // `ascii_text_...` tests pin at off(914400,914400)
    // ext(6096000,1143000)); three-slides.pptx's own slide1 is a bare
    // `<p:spTree>` with zero shapes (see `tools/fixture-src/00_smoke/
    // three-slides/ppt/slides/slide1.xml`) — their fingerprints must
    // differ.
    assert_ne!(
        first_slide_fingerprints[0], first_slide_fingerprints[1],
        "ascii-text.pptx's one-shape slide1 must not fingerprint the same \
         as three-slides.pptx's zero-shape slide1"
    );
}

// ---- DET-REQ-8 canonical report JSON, DET-REQ-10 repeated-run protocol
// ---- (same-process + fresh-process legs), the gap this round closes.

/// DET-REQ-10's same-process leg, applied to canonical report JSON rather
/// than frame bytes: 10 sequential `verify_document` calls on the
/// identical input bytes must all serialize to byte-identical canonical
/// JSON (per DET-REQ-8's "canonical report JSON bytes ... hashed
/// SHA-256"). Each call is a fully independent `Package::open` + verify
/// pass (`verify_document` takes raw bytes, not a shared `Package`), so
/// this is not just re-serializing one cached `Report` ten times.
#[test]
fn same_process_ten_repeats_report_json_is_hash_identical_ascii_text() {
    let bytes = fs::read(corpus_pptx_path("ascii-text.pptx")).expect("read ascii-text.pptx");
    let hashes: Vec<String> = (0..10).map(|_| report_hash(&bytes)).collect();
    assert!(
        hashes.iter().all(|h| h == &hashes[0]),
        "DET-REQ-8/DET-REQ-10: 10 same-process report-JSON repeats diverged: {hashes:?}"
    );
}

/// Same protocol, the three-slide fixture (a different diagnostic surface
/// shape: `document.slide_count` is 3, not 1, and `off_slide`'s own
/// per-slide loop actually iterates more than once) so this is not a
/// single-fixture, single-slide fluke.
#[test]
fn same_process_ten_repeats_report_json_is_hash_identical_three_slides() {
    let bytes = fs::read(corpus_pptx_path("three-slides.pptx")).expect("read three-slides.pptx");
    let hashes: Vec<String> = (0..10).map(|_| report_hash(&bytes)).collect();
    assert!(
        hashes.iter().all(|h| h == &hashes[0]),
        "10 same-process report-JSON repeats diverged: {hashes:?}"
    );
}

/// DET-REQ-10's fresh-process leg (3x — the spec's own local-loop count,
/// see `fresh_process_three_repeats_are_hash_identical_ascii_text` above
/// for the same count applied to render hashes) for canonical report
/// JSON: 3 independent child processes, each opening and verifying the
/// same fixture from a cold process start, must all agree with each
/// other and with one same-process computation. This is the report-JSON
/// half of the same init-order/uninitialized-state bug class the
/// render-hash fresh-process leg already covers — a class two
/// same-process calls structurally cannot surface (see this file's own
/// module doc comment).
#[test]
fn fresh_process_three_repeats_report_json_is_hash_identical_ascii_text() {
    let path = corpus_pptx_path("ascii-text.pptx");
    let bytes = fs::read(&path).expect("read ascii-text.pptx");
    let in_process_hash = report_hash(&bytes);

    let mut hashes = vec![in_process_hash];
    for _ in 0..3 {
        hashes.push(run_fresh_process_report_hash(&path));
    }
    assert!(
        hashes.iter().all(|h| h == &hashes[0]),
        "DET-REQ-10: fresh-process report-JSON runs (or the in-process \
         baseline) diverged: {hashes:?}"
    );
}

/// Sanity floor for `report_hash` itself, the same discipline
/// `different_input_yields_a_different_fingerprint`-style checks apply
/// elsewhere in this workspace: a constant-string or otherwise degenerate
/// `report_hash` would make every equality assertion above pass
/// vacuously (a function that always returns `"deadbeef"` is trivially
/// "stable across repeats"). ascii-text.pptx and three-slides.pptx have
/// different `document.slide_count` values (1 vs 3) baked directly into
/// the canonical JSON, so their report hashes must differ.
#[test]
fn report_hash_differs_for_fixtures_with_different_slide_counts() {
    let ascii = fs::read(corpus_pptx_path("ascii-text.pptx")).expect("read ascii-text.pptx");
    let three = fs::read(corpus_pptx_path("three-slides.pptx")).expect("read three-slides.pptx");
    assert_ne!(
        report_hash(&ascii),
        report_hash(&three),
        "ascii-text.pptx (1 slide) and three-slides.pptx (3 slides) must not \
         collide on report-JSON hash"
    );
}
