//! SPEC-19 v1.9 EXPANSION, "Bundle privacy audit (the release-time check)":
//!
//! > Per release, the bundle builder's output is audited mechanically:
//! > build bundles from the red-fixture set (hostile names, script-bearing
//! > text, PII-shaped strings in decks) with default flags -> scan every
//! > bundle file against the content-detector battery (the deck strings
//! > must appear nowhere: not in logs (allowlist), not in repro.sh (paths
//! > templated), not in manifest options (redaction list) -- the scan
//! > greps for the fixtures' known sentinel strings, which the fixtures
//! > embed for exactly this purpose); then rebuild with
//! > `--bundle-include-input` and assert the input appears only under
//! > `input/` (consent's scope is a directory, verified).
//!
//! This is that mechanical audit, real and executable rather than a review
//! opinion. `corpus/00_smoke/priv-audit-sentinel.pptx` is the red fixture
//! (its own manifest.json documents the intent): its one visible text run
//! carries three deliberate, fabricated sentinel substrings -- a
//! "hostile"-shaped unique token, a PII-shaped email address, and a
//! hostile/traversal-shaped path -- picked to be vanishingly unlikely to
//! appear in any bundle artifact by accident. `SENTINELS` below are those
//! exact substrings (kept as byte-for-byte literals so a future edit to
//! the fixture's own XML is a visible diff against this file, not a silent
//! divergence).
//!
//! Two bundle ops exist in this workspace (`xenon_core::bundle`'s own
//! `build_render_debug_bundle`/`build_verify_debug_bundle`); this audit
//! runs both, because `report.json` (verify-only) is a bundle member type
//! `build_render_debug_bundle` never produces at all, and the spec's own
//! "scan every bundle file" is not satisfied by auditing only one op's
//! member set.
//!
//! Requirement ids exercised: OBS-REQ-2 (content-free discipline -- the
//! actual property under test here), OBS-REQ-7 (default-excludes-the-deck
//! debug bundles, `--include-input`'s consent scope), and DET-REQ-4
//! (SPEC-19's own chapter header: "failure bundles are this format" --
//! `build_verify_debug_bundle`'s content-freeness matters for a *failed*
//! verify's bundle too, not only a clean one).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use xenon_core::bundle::{build_render_debug_bundle, build_verify_debug_bundle, RenderBundleOptions};
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};

/// The red fixture's own three deliberate sentinel substrings (see
/// `tools/fixture-src/00_smoke/priv-audit-sentinel/ppt/slides/slide1.xml`
/// and `corpus/00_smoke/priv-audit-sentinel.manifest.json` for the intent
/// this file's own doc comment above restates). All fabricated: no real
/// person, address, or filesystem path.
const SENTINELS: &[&str] = &[
    "xnpriv7f3ac91db8c2sentinel",
    "jane.doe+leaktest@example-pii.test",
    "..\\..\\secrets\\passwd-sentinel",
];

const INPUT_MEMBER: &str = "input/deck.pptx";

fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

fn read_red_fixture() -> Vec<u8> {
    let bytes = std::fs::read(corpus_path("priv-audit-sentinel.pptx")).expect("read red fixture");
    // Sanity: the fixture itself must actually carry every sentinel this
    // audit looks for, or a fixture-authoring mistake would make every
    // check below vacuously pass for the wrong reason (the deck strings
    // never being scanned for were "found nowhere" is meaningless if they
    // are not in the deck to begin with). The .pptx is itself a ZIP with
    // Deflate-compressed members (`tools/build_smoke_fixtures.ps1`'s own
    // `CompressionLevel::Optimal`), so this must scan *decompressed*
    // member content, not the raw file bytes -- a plaintext substring
    // does not generally survive as a contiguous run post-compression.
    let members = decompressed_members(&bytes);
    for sentinel in SENTINELS {
        assert!(
            members
                .iter()
                .any(|(_, m)| m.windows(sentinel.len()).any(|w| w == sentinel.as_bytes())),
            "red fixture's own decompressed .pptx member content must contain \
             sentinel {sentinel:?}: {:?}",
            members.iter().map(|(n, _)| n).collect::<Vec<_>>()
        );
    }
    bytes
}

/// Decompresses every member of a bundle ZIP into `(member_name,
/// decompressed_bytes)` pairs -- the real "scan every bundle file" surface
/// the spec's own text names (as opposed to scanning the ZIP's raw
/// deflate-compressed bytes, where a leaked string could be present in the
/// plaintext yet not appear as a contiguous substring post-compression --
/// scanning decompressed content is the only check that cannot produce a
/// false-negative "clean" verdict this way).
fn decompressed_members(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(zip, &limits).expect("bundle is a valid ZIP");
    inventory
        .members
        .iter()
        .map(|m| {
            let name = String::from_utf8(m.name_raw.clone()).expect("utf8 member name");
            let bytes = read_member_bytes(zip, m, &limits)
                .expect("member decompresses")
                .bytes;
            (name, bytes)
        })
        .collect()
}

/// Whether `bytes` contains `sentinel` as a contiguous substring, looking
/// through one further layer of ZIP nesting if `bytes` is itself a ZIP
/// container. This matters for exactly one real bundle member:
/// `input/deck.pptx` is the original `.pptx` -- itself a ZIP whose own
/// parts (e.g. `ppt/slides/slide1.xml`) are Deflate-compressed -- embedded
/// unmodified inside the *outer* bundle ZIP. A naive scan of
/// `input/deck.pptx`'s own (correctly decompressed, at the outer layer)
/// bytes would still not find the sentinel as a plaintext substring,
/// because it sits one more compression layer down; recursing here is
/// what makes "the sentinel actually shows up under input/" a real,
/// non-vacuous finding rather than a false negative from stopping one
/// layer too early. Recursion is bounded by construction: `read_inventory`
/// fails (returns `Err`, short-circuiting to the plain substring check)
/// for anything that is not itself a well-formed ZIP, and a `.pptx`'s own
/// parts are plain XML/media, never further nested archives.
fn bytes_contain_sentinel(bytes: &[u8], sentinel: &str) -> bool {
    if bytes
        .windows(sentinel.len().max(1))
        .any(|w| w == sentinel.as_bytes())
    {
        return true;
    }
    let limits = OpcLimits::default();
    if let Ok(inventory) = read_inventory(bytes, &limits) {
        for m in &inventory.members {
            if let Ok(inner) = read_member_bytes(bytes, m, &limits) {
                if bytes_contain_sentinel(&inner.bytes, sentinel) {
                    return true;
                }
            }
        }
    }
    false
}

/// Every sentinel-bearing occurrence found across a bundle's decompressed
/// members, as `"member_name: sentinel"` strings -- empty means clean.
fn find_sentinel_leaks<'a>(
    members: &'a [(String, Vec<u8>)],
    skip_member: Option<&str>,
) -> Vec<String> {
    let mut hits = Vec::new();
    for (name, bytes) in members {
        if Some(name.as_str()) == skip_member {
            continue;
        }
        for sentinel in SENTINELS {
            if bytes_contain_sentinel(bytes, sentinel) {
                hits.push(format!("{name}: {sentinel}"));
            }
        }
    }
    hits
}

// ==================== default flags: input/ absent, zero leaks ====================

#[test]
fn render_bundle_with_default_flags_leaks_no_sentinel_anywhere() {
    let deck = read_red_fixture();
    let zip = build_render_debug_bundle(&deck, &RenderBundleOptions::default(), "0.1.0", false)
        .expect("bundle assembles");
    let members = decompressed_members(&zip);

    assert!(
        !members.iter().any(|(name, _)| name == INPUT_MEMBER),
        "default flags (no --include-input) must produce a bundle with no \
         input/ member at all: {:?}",
        members.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );

    let leaks = find_sentinel_leaks(&members, None);
    assert!(
        leaks.is_empty(),
        "render bundle built with default flags leaked deck content: {leaks:#?}"
    );
}

#[test]
fn verify_bundle_with_default_flags_leaks_no_sentinel_anywhere() {
    let deck = read_red_fixture();
    let zip =
        build_verify_debug_bundle(&deck, "0.1.0", false).expect("bundle assembles");
    let members = decompressed_members(&zip);

    assert!(
        !members.iter().any(|(name, _)| name == INPUT_MEMBER),
        "default flags (no --include-input) must produce a bundle with no \
         input/ member at all: {:?}",
        members.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
    // The verify op's own report.json member must actually be present for
    // this to be a meaningful audit of it too (a red fixture this small
    // and well-formed must verify successfully).
    assert!(
        members.iter().any(|(name, _)| name == "report.json"),
        "expected a successful verify to produce report.json: {:?}",
        members.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );

    let leaks = find_sentinel_leaks(&members, None);
    assert!(
        leaks.is_empty(),
        "verify bundle built with default flags leaked deck content: {leaks:#?}"
    );
}

// ==================== --include-input: consent's scope is a directory ====================

#[test]
fn render_bundle_with_include_input_confines_every_sentinel_to_input_directory() {
    let deck = read_red_fixture();
    let zip = build_render_debug_bundle(&deck, &RenderBundleOptions::default(), "0.1.0", true)
        .expect("bundle assembles");
    let members = decompressed_members(&zip);

    assert!(
        members.iter().any(|(name, _)| name == INPUT_MEMBER),
        "--include-input must produce an input/deck.pptx member: {:?}",
        members.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );

    // Sanity: the detector must actually find the sentinels *somewhere*
    // (inside input/deck.pptx) -- otherwise "found nowhere else" would be
    // trivially true because the check itself never fires on real content.
    let leaks_including_input = find_sentinel_leaks(&members, None);
    assert!(
        !leaks_including_input.is_empty(),
        "expected every sentinel to be found inside input/deck.pptx when \
         --include-input is set; the detector found nothing at all, which \
         means it cannot be trusted to have found nothing elsewhere either"
    );
    assert!(
        leaks_including_input
            .iter()
            .all(|hit| hit.starts_with(&format!("{INPUT_MEMBER}: "))),
        "with --include-input, every sentinel hit must be inside {INPUT_MEMBER} \
         only: {leaks_including_input:#?}"
    );

    // The real check: with input/ excluded from the scan, zero leaks
    // remain -- consent's scope is exactly that one directory.
    let leaks_excluding_input = find_sentinel_leaks(&members, Some(INPUT_MEMBER));
    assert!(
        leaks_excluding_input.is_empty(),
        "render bundle with --include-input leaked deck content outside \
         input/: {leaks_excluding_input:#?}"
    );
}

#[test]
fn verify_bundle_with_include_input_confines_every_sentinel_to_input_directory() {
    let deck = read_red_fixture();
    let zip = build_verify_debug_bundle(&deck, "0.1.0", true).expect("bundle assembles");
    let members = decompressed_members(&zip);

    assert!(
        members.iter().any(|(name, _)| name == INPUT_MEMBER),
        "--include-input must produce an input/deck.pptx member: {:?}",
        members.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
    assert!(
        members.iter().any(|(name, _)| name == "report.json"),
        "expected a successful verify to produce report.json: {:?}",
        members.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );

    let leaks_including_input = find_sentinel_leaks(&members, None);
    assert!(
        !leaks_including_input.is_empty(),
        "expected every sentinel to be found inside input/deck.pptx when \
         --include-input is set; the detector found nothing at all, which \
         means it cannot be trusted to have found nothing elsewhere either"
    );
    assert!(
        leaks_including_input
            .iter()
            .all(|hit| hit.starts_with(&format!("{INPUT_MEMBER}: "))),
        "with --include-input, every sentinel hit must be inside {INPUT_MEMBER} \
         only (report.json included): {leaks_including_input:#?}"
    );

    let leaks_excluding_input = find_sentinel_leaks(&members, Some(INPUT_MEMBER));
    assert!(
        leaks_excluding_input.is_empty(),
        "verify bundle with --include-input leaked deck content outside \
         input/ (report.json included): {leaks_excluding_input:#?}"
    );
}

// ==================== detector self-test (red fixture discipline) ====================

#[test]
fn find_sentinel_leaks_actually_discriminates_a_hand_forged_leak() {
    // Proves `find_sentinel_leaks` itself flags a real leak, independent of
    // whether `xenon_core::bundle` ever produces one -- the same "the check
    // must be proven to discriminate, not just assumed to" posture
    // `crates/xenon-core/tests/obs_lint.rs`'s own red fixtures hold.
    let clean = vec![("manifest.json".to_string(), b"nothing interesting".to_vec())];
    assert!(find_sentinel_leaks(&clean, None).is_empty());

    let mut leaked = clean.clone();
    leaked.push((
        "repro.sh".to_string(),
        format!("# oops: {}", SENTINELS[1]).into_bytes(),
    ));
    let hits = find_sentinel_leaks(&leaked, None);
    assert_eq!(hits, vec![format!("repro.sh: {}", SENTINELS[1])]);

    // `skip_member` genuinely excludes only the named member, not every
    // member -- the same hit must reappear once repro.sh is no longer
    // skipped.
    assert!(find_sentinel_leaks(&leaked, Some("repro.sh")).is_empty());
    assert_eq!(find_sentinel_leaks(&leaked, Some("manifest.json")), hits);
}
