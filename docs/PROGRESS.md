# Xenon implementation progress

> The loop's memory. Update at the END of every iteration; read at the START.
> Format: keep the three lists short and concrete (paths, test names, REQ ids).

## Status
- Phase: 0 (W2 in progress)
- Build: **GREEN** — `cargo build --workspace` clean 2026-07-24 (rustc
  1.97.1 via rust-toolchain.toml; first two external deps now compile in).
- Tests: **GREEN** — `cargo test --workspace` 2026-07-24: **43 passed / 0
  failed** (layer_check 3; xenon-opc container_read 9 + member_read 11 +
  inflate_read 7; xenon-xml hardening 13).
- fmt: **GREEN** — `cargo fmt --check` exit 0.
- clippy: **GREEN** — `cargo clippy --workspace --all-targets -- -D
  warnings` exit 0 (verified before the IO-A6 commit; unwrap/expect
  deny-hardening ticket still open, see Next).

## Done (this iteration, 2026-07-24 PM — loop paused by user mid-plan)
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
- (nothing — loop paused by user; tree clean and green)

## Abandoned mid-plan this iteration (redo from scratch next session)
- **xenon-xml RawTree + raw-span capture over quick-xml** (IO-REQ-12/13/25):
  NOT STARTED — quick-xml is wired into xenon-xml/Cargo.toml but no code
  uses it yet (the crate still only ships the guard). Plan was: red tests
  vs corpus/00_smoke part sources (span-concatenation byte identity,
  empty-element form preservation, root xmlns capture), guard in front.
- **Lint hardening ticket**: NOT STARTED — no workspace [lints] table yet;
  unwrap/expect deny (ARCH-REQ-17c) still pending; test files already
  carry `#![allow(clippy::unwrap_used, clippy::expect_used)]` headers in
  the two new opc suites, ready for the deny to land.

## Next (in order)
1. xenon-xml RawTree + raw-span capture (see Abandoned above) +
   quick-xml-side mutation soak mirroring inflate_read.rs's.
2. Lint hardening: workspace [lints] table, deny unwrap/expect in library
   code (allow in tests), disallowed_types/methods stay in clippy.toml;
   fix fallout; keep clippy -D warnings green (SPEC-02/21, ARCH-REQ-17c).
3. Registry-discipline spec amendment for the B.1 "zip" row divergence
   (intake 001 adopted miniz_oxide instead — flagged in the intake note).
4. CI verification: push to a GitHub remote (human action); ci.yml still
   UNVERIFIED. Consider adding `cargo build --locked` intake-manifest
   cross-check job once cargo-deny is sanctioned.
5. Vendor presetShapeDefinitions.xml + real hashes into specs/assets.lock
   (needs its own network + licence sanction; pins still `pending`).
6. W3 per plan: fixgen v0 in Rust replacing build_smoke_fixtures.ps1;
   04_bombs corpus family (generated-at-test bombs per SPEC-03's ZIP64
   fixture note) to hold the container-scale bomb rows.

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
  (d) **NEW: App K B.1 "ZIP read/write" row names the `zip` crate**; intake
      001 discharged the concern with miniz_oxide + the spec's own IO-A5/A6
      pseudocode instead (rationale in the intake note). B.1 needs a
      registry-discipline amendment to record this.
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
  content verification improved this iteration: inflate_read.rs proves
  container bytes == part sources; that is NOT PowerPoint validation.)
- Keynote (.key) request parked pending human decision — see
  `docs/decisions/keynote-request.md`.
