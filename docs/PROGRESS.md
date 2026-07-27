# Xenon implementation progress

> The loop's memory. Update at the END of every iteration; read at the START.
> Format: keep the three lists short and concrete (paths, test names, REQ ids).

## Status
- Phase: 0 (W2 in progress)
- Build: **GREEN** — `cargo build --workspace` clean 2026-07-27 (rustc
  1.97.1 via rust-toolchain.toml).
- Tests: **GREEN** — `cargo test --workspace` 2026-07-27: **66 passed / 0
  failed** (layer_check 3; xenon-opc container_read 9 + member_read 11 +
  inflate_read 7; xenon-xml hardening 13 + rawtree 11 + emit_children 12).
- fmt: **GREEN** — `cargo fmt --check` exit 0.
- clippy: **GREEN** — `cargo clippy --workspace --all-targets -- -D
  warnings` exit 0, now WITH the hardened lint set (workspace [lints]
  table: forbid unsafe_code, deny clippy::unwrap_used/expect_used; tests
  opt out via explicit per-file allow headers).

## Done (this iteration, 2026-07-27 second run — Next item 1)
- **`emit_children`, red-then-green** (`crates/xenon-xml/src/emit.rs`,
  `tests/emit_children.rs`, 12 tests; red = E0432 with tests present,
  impl absent): the App K B.5 normative two-stream merge with B.47's
  anchor vocabulary (`Anchor::{AtStart, AfterTyped(u32), AtEnd}`), public
  surface `UnknownChild`/`UnknownBag` (recorded order), `TypedChild`
  trait (`ordinal: Option<u32>` — the "writer knows their serialized
  identities" hook; `None` = mutation-created, never attracts anchors) +
  `RawTypedChild`, and `emit_children` itself. Pinned by tests: the three
  flush points; anchor degradation as an emit-time projection (nearest
  surviving predecessor; no-predecessor case joins the start point;
  anchors past every surviving ordinal land in B.47's tail bucket AFTER
  the AtEnd entries — the spec's pinned tail order); the headline B.47
  property (re-adding a deleted sibling restores baseline bytes exactly,
  both middle and trailing deletion variants); B.5's "recurses, same
  rule" via a nested TypedChild; totality on orphan/duplicate ordinals
  (no panic/no error path — holds under the deny unwrap/expect lint
  set); and the emit-side identity property: every element of every
  checked-in 00_smoke part source re-emits its content region
  byte-for-byte under all-typed / all-unknown / alternating projections
  (the splice-identity suite's twin, other direction). Unknown-attribute
  companion rule (typed attrs then unknown attrs, recorded order) is
  documented in the module docs as the element writer's plain
  concatenation — lands with the model-side writer (W4). The xml crate
  now carries the full surface SPEC-02's crate reference names. REQ:
  IO-REQ-7 (amended v1.7), SPEC-03 write path, App K B.5/B.47, IO-REQ-25
  posture.

## Done (previous iteration, 2026-07-27 — resumed after pause; both
## Abandoned items redone from scratch as planned, then one Next item)
- **xenon-xml RawTree, red-then-green** (`crates/xenon-xml/src/rawtree.rs`,
  `tests/rawtree.rs`, 11 tests; red = E0432 with tests present, impl
  absent): span-preserving parse over quick-xml (raw-event mode,
  `expand_empty_elements=false`); guard_scan is the enforced front door
  (hostile inputs return `XmlError::Guard(GuardViolation::…)` before
  quick-xml runs — DTD/laughs/entity/depth all pinned); splice identity
  (start tag + children + end tag) byte-exact across all 48 00_smoke part
  sources plus strict no-gap/no-overlap tiling asserts; empty-form flag
  (`<a/>` vs `<a></a>`) + root xmlns decls verbatim-in-order; attrs raw and
  ordered; refs stored as Ref nodes, never expanded; DM-REQ-19 ceiling
  re-bound on materialized nodes; post-guard breakage (mismatched end tag,
  duplicate attr) is typed `XmlError::Parse`; 512-case seeded mutation
  soak mirroring inflate_read.rs, accepted mutants must still splice
  byte-identically. REQ: IO-REQ-12/25 (+13 posture note: laziness lives
  with Part in the opc layer), SEC-REQ-2, DM-REQ-19, IO-REQ-15.
- **Lint hardening ticket** (workspace Cargo.toml + all 11 crate
  manifests): `[workspace.lints]` — rust.unsafe_code=forbid,
  clippy.unwrap_used/expect_used=deny; every crate opts in via `[lints]
  workspace = true`. Deny verified to fire in lib code by a temporary
  probe (not committed) and in the 2 test files that lacked headers;
  fallout fixed by adding the sanctioned
  `#![allow(clippy::unwrap_used, clippy::expect_used)]` headers
  (hardening.rs, layer_check.rs, container_read.rs). disallowed_types/
  methods stay in clippy.toml. REQ: ARCH-REQ-17c, SPEC-02/21.
- **App K B.1 amendment landed** (flag (d) below discharged): ZIP row now
  records miniz_oxide as primitive under first-party IO-A5/A6/A7 code,
  amendment paragraph in the B.1 F2 style citing intake 001;
  gen_registry.py rerun — registry.csv content identical (no REQ IDs
  touched). REQ: ARCH-REQ-18/9.

## Done (earlier iteration, 2026-07-24 PM — loop paused by user mid-plan)
- **W2 member access, red-then-green** (`crates/xenon-opc/src/container.rs`,
  `tests/member_read.rs`, 11 tests; red = E0432/E0599/E0560 with tests
  present, impl absent): local-header consultation (LH trusted for data
  offset only; CD authoritative), LH/CD name-mismatch smuggling row ->
  risk note, size-mismatch -> container note, bit-3 data-descriptor
  zero-size convention exempt, bad-LH / out-of-range data fail closed as
  recoverable `MemberMalformed`; stored-member (method 0) byte access with
  `declared_size` + `max_part_bytes` ceilings; IO-A2 step-1 declared-sum
  gate `max_total_inflated` (4 GiB default) — the "5 GB deck" edge row
  dies E_RESOURCE pre-inflate. REQ: IO-A2/A5/A6, IO-REQ-21, SEC-REQ-3.
- **Dependency intake round 1 EXECUTED** (sanctioned crates.io window):
  accepted **miniz_oxide 0.9.1** (MIT OR Zlib OR Apache-2.0; xenon-opc;
  default features only) and **quick-xml 0.41.0** (MIT; MSRV 1.79;
  xenon-xml; no features). Scored and NOT adopted: zip (9.0.0-pre2 —
  cannot express SPEC-03's pinned EOCD/quarantine semantics; pre-release
  head), flate2, xml-rs, roxmltree. Records:
  `docs/decisions/dep-intake-001-inflate-xml.md` (7-point checklist,
  measured unsafe surface: forbid(unsafe_code) in miniz_oxide/quick-xml/
  adler2; memchr SIMD unsafe recorded) + **`specs/dependencies-v0.1.toml`
  created** (exact pins, Cargo.lock checksums, licences, features, incl.
  transitive adler2 2.0.1 / memchr 2.8.3). Exact `=` pins in
  `[workspace.dependencies]`. REQ: ARCH-REQ-18/9, REL-REQ-5 (partial —
  fuzz obligation below).
- **IO-A6 streaming inflate, red-then-green** (`tests/inflate_read.rs`,
  7 tests; red = 4 runtime failures against the pre-intake placeholder):
  per-chunk counter vs max_part_bytes / declared size / 1000:1 ratio;
  hostile + truncated streams -> typed MemberMalformed (IO-REQ-15); all
  00_smoke deflate members inflate **byte-for-byte equal** to
  tools/fixture-src part sources (B.14 ticket-1 acceptance now covers
  content, not just names); real >1000:1 zeros bomb aborted at the
  DEFAULT ratio ceiling; 512-case seeded xorshift mutation soak
  (REL-REQ-5 stand-in). REQ: IO-A2/A6, IO-REQ-15/21.
- (Everything in the previous iteration's Done list stands; see git log.)

## In flight
- (nothing — iteration closed with the tree clean and green)

## Next (in order)
1. UnknownBag capture + `Part.xml: OnceCell<RawTree>` lazy wiring
   (IO-REQ-13/16) — needs the xenon-opc Part/rels layer (IO-A1 rel graph,
   content-types map) or the start of xenon-model lift (W4); pick
   whichever slice is smaller after reading SPEC-03 §IO-A1. Note: the bag
   types now live in `xenon_xml::emit` (`UnknownBag` stores materialized
   bytes; capture hands it `RawTree::bytes(span)` — revisit only if the
   SPEC-03 memory policy wants spans instead of copies).
   PLACEMENT FINDING (2026-07-27, from §IO-A1 + layer_check): IO-A1's
   inputs are *parsed* [Content_Types].xml / .rels — XML — and the
   ARCH-REQ-1 provisional edge set gives xenon-opc NO edge to xenon-xml
   ("opc has no XML knowledge"); only xenon-model may see both. So the
   rel-graph/content-types slice lands in xenon-model (start of the W4
   lift), or waits on the flag-(a) spec amendment if it is to live in
   opc. Don't put XML-consuming code in xenon-opc as things stand.
2. CI verification: push to a GitHub remote (human action); ci.yml still
   UNVERIFIED. Consider adding `cargo build --locked` intake-manifest
   cross-check job once cargo-deny is sanctioned.
3. Vendor presetShapeDefinitions.xml + real hashes into specs/assets.lock
   (needs its own network + licence sanction; pins still `pending`).
4. W3 per plan: fixgen v0 in Rust replacing build_smoke_fixtures.ps1;
   04_bombs corpus family (generated-at-test bombs per SPEC-03's ZIP64
   fixture note) to hold the container-scale bomb rows.
5. Remaining registry-discipline spec gaps from the flags below:
   ARCH-REQ-1 edge-set placement of xenon-xml (flag a) and the SPEC-02
   internal naming drift (flags b/c) — spec-side edits, same discipline
   as the 2026-07-27 B.1 amendment.

## Blockers / flags for humans
- **Spec gaps found while encoding the layer check** (spec-side fixes via
  registry discipline needed, not code-side improvisation):
  (a) **ARCH-REQ-1's edge set predates the `xenon-xml` crate** — no
      normative placement; `layer_check.rs` provisionally allows only
      `model -> xml`.
  (b) **SPEC-02 v1.9 names drift internally**: crate-by-crate reference
      says `xenon-render`/`xenon-diag`; the CI touch map and this repo use
      `xenon-raster`/`xenon-verify`.
  (c) SPEC-02 workspace listing says `fixtures/`; DEV-REQ-1 + CLAUDE.md say
      `corpus/` — repo follows `corpus/`.
  (d) ~~App K B.1 "ZIP read/write" row names the `zip` crate~~ —
      **amended 2026-07-27** (commit "spec: App K B.1 ZIP row…"): row +
      amendment paragraph land the intake-001 divergence; human review of
      the wording welcome. (a)–(c) remain open.
- **CI has never run** — no runner locally; needs a GitHub remote + first
  push (human action).
- **libFuzzer targets (fuzz_zip/fuzz_xml) pending sanction**: cargo-fuzz +
  nightly are tool/toolchain installs outside the intake-001 network
  window. Deterministic seeded soaks stand in (inflate_read.rs); the
  REL-REQ-5 fuzz obligation is only PARTIALLY discharged until real fuzz
  targets run.
- **Network sanction consumed**: intake 001 used the crates.io-only
  window. assets.lock pins still `pending`; sha2/thiserror/serde and the
  layout/font/raster stack each need their own intake round.
- **rustup default-host changed** on this machine (msvc -> gnu, 2026-07-24)
  so the version-only channel pin resolves to the linkable toolchain; if
  MSVC Build Tools ever get installed, revisit (the pin file documents it).
- 00_smoke fixtures still not PowerPoint- or engine-validated (B.31 gate);
  manifests carry per-fixture validation status honestly. (Engine-side
  verification so far: inflate_read.rs proves container bytes == part
  sources; rawtree.rs proves every part source parses and splices
  byte-identically; emit_children.rs proves every element re-emits its
  content region byte-for-byte under typed/unknown projections. None of
  these is PowerPoint validation.)
- Keynote (.key) request parked pending human decision — see
  `docs/decisions/keynote-request.md`.
