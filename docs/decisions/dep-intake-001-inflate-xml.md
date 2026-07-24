# Dependency intake 001 — inflate + XML events (round 1)

Date: 2026-07-24. Process: docs/dependency-intake.md (ARCH-REQ-18/9,
REL-REQ-5, App K B.1/B.2). Network sanction for this round: crates.io
cargo fetches only. First intake — this note creates
`specs/dependencies-v0.1.toml`.

## Decision

**Accepted:** `miniz_oxide 0.9.1` (inflate/deflate primitive, xenon-opc)
and `quick-xml 0.41.0` (raw-event XML reader, xenon-xml), exact `=` pins in
the workspace manifest, checksums in `Cargo.lock` and
`specs/dependencies-v0.1.toml` (same commit).

**Scored and not adopted (v0.1):** `zip`, `flate2`, `xml-rs`, `roxmltree`
— rationale below.

**Spec-side flag (human/registry action):** App K B.1's "ZIP read/write"
row names the `zip` crate. This intake discharges that concern differently:
the container read/write algorithms are implemented in xenon-opc from
SPEC-03's own normative pseudocode (IO-A5/A6/A7), with miniz_oxide — which
SPEC-03's pinned writer table names by name ("Deflate, miniz_oxide level 6,
fixed strategy") — as the compression primitive. B.1 should be amended via
the registry discipline to say so; until then this note is the
ARCH-REQ-18-required intake-scored change request on record.

## Accepted crate 1: miniz_oxide 0.9.1

1. **Concern served:** B.1 "ZIP read/write" row's compression primitive;
   IO-A6 streaming inflate with ceilings (SPEC-03); later the writer's
   "Deflate, miniz_oxide level 6" pin (IO-REQ-24, SPEC-03 pinned table —
   the spec names this crate).
2. **Licence:** MIT OR Zlib OR Apache-2.0 (crates.io metadata at intake).
   Apache-2.0-compatible. cargo-deny is not yet installed (tool intake not
   sanctioned); policy check performed manually.
3. **Maintenance:** current release on crates.io at intake date; the
   default Rust backend of flate2 per flate2's own crate description. No
   declared rust-version in its manifest; compiles under the workspace pin
   (rustc 1.97.1), verified by this commit's build.
4. **Unsafe surface:** `#![forbid(unsafe_code)]` at src/lib.rs:25 of the
   fetched 0.9.1 sources; grep over `src/` finds no unsafe blocks (the
   remaining "unsafe" tokens are the forbid attribute and docs). Parses
   untrusted input ⇒ SPEC-14 fuzz obligation, see "Fuzz targets" below.
5. **Determinism impact:** pure-Rust integer LZ77/Huffman; no float, no
   ambient time/RNG/env reads on the inflate path; output is a function of
   input bytes alone. B.2 guardrails unaffected.
6. **Feature flags:** default only (= `with-alloc`). `simd`,
   `serde`, `block-boundary`, `std` stay off. Transitive: adler2 2.0.1
   (0BSD OR MIT OR Apache-2.0; forbid(unsafe_code), "zero unsafe" per its
   own docs).
7. **Pins:** `miniz_oxide = "=0.9.1"` in `[workspace.dependencies]`;
   checksum `b63fbc4a…c4b4c` in Cargo.lock + specs/dependencies-v0.1.toml.

## Accepted crate 2: quick-xml 0.41.0

1. **Concern served:** B.1 "XML events" row (named crate): raw-event mode
   only, DTD disabled, `expand_empty_elements=false`; the RawTree
   raw-span parse (IO-REQ-12/13/25) in xenon-xml behind the SEC-REQ-2
   guard.
2. **Licence:** MIT (crates.io metadata). Apache-2.0-compatible; manual
   policy check as above.
3. **Maintenance:** current release at intake date; declared
   `rust-version = 1.79` — inside the workspace pin (1.97.1). Verified to
   compile by this commit's build.
4. **Unsafe surface:** `#![forbid(unsafe_code)]` at src/lib.rs:47 of the
   fetched 0.41.0 sources; grep finds no unsafe blocks outside docs.
   Parses untrusted input ⇒ SPEC-14 fuzz obligation, see below.
5. **Determinism impact:** byte-slice event reader; no float on the event
   path; no HashMap iteration reaches xenon-xml output (we consume events
   + byte offsets in document order only); no ambient reads.
6. **Feature flags:** none (quick-xml's default feature set is empty).
   `encoding` deliberately off: undeclared-encoding documents are treated
   as UTF-8, per IO-REQ-25's canonical-form posture. Transitive: memchr
   2.8.3 (Unlicense OR MIT; the one accepted crate with real unsafe — 340
   unsafe-token lines in fetched sources, SIMD search paths; accepted as a
   universally-vetted primitive, recorded here rather than hidden).
7. **Pins:** `quick-xml = "=0.41.0"`; checksum `e660451e…3ec1` in
   Cargo.lock + specs/dependencies-v0.1.toml.

## Alternatives scored, not adopted

- **zip (9.0.0-pre2 at intake):** B.1's named crate for the container
  concern. Rejected for v0.1: (a) its reader owns EOCD/CD handling and
  cannot express SPEC-03's normative semantics already implemented and
  tested here (last-valid-candidate EOCD scan with `scanned_tail_bytes`
  detail, quarantine-preserving inventory, CD-order member slots); (b) its
  extraction API does not expose the IO-A6 per-chunk ceiling loop
  (ratio/declared-size aborts mid-member); (c) head-of-line version is a
  pre-release, and the majors have been moving fast — a poor pin target;
  (d) transitive surface (flate2, crc32fast, optional crypto features) is
  strictly larger than miniz_oxide alone. Re-scored when the writer ticket
  (IO-A7) lands if assembling ZIP output by hand proves worse than the
  reader was.
- **flate2 1.1.9:** wrapper whose default backend is miniz_oxide; adds
  optional C backends (zlib-ng etc.) — supply-chain and determinism
  surface with no gain, since IO-A6 needs the raw streaming state machine
  miniz_oxide exposes directly.
- **xml-rs (1.0.0):** owned-string pull events, no byte-span access —
  cannot support raw-span capture (IO-REQ-25) or the B.5 verbatim
  re-emission strategy.
- **roxmltree (0.21.1):** read-only DOM; no event mode, no raw spans; the
  DOM round-trip is exactly the normalization trap B.5 forbids.

## Fuzz targets (REL-REQ-5 / SPEC-14 obligation)

Both accepted crates parse untrusted input. Standing obligations:
- Deterministic seeded mutation soaks live in the regular test suites as
  of this iteration (`xenon-opc/tests/inflate_read.rs`,
  `xenon-xml/tests/rawtree.rs` soak cases): fixture bytes mutated by a
  seeded xorshift battery must produce Ok or a typed error — never a
  panic (IO-REQ-15).
- Full libFuzzer targets (`fuzz_zip`, `fuzz_xml`) require cargo-fuzz +
  nightly, i.e. tool installs outside this round's network sanction.
  **Pending human sanction; recorded in PROGRESS.md.** Until they run,
  this intake's fuzz obligation is only partially discharged — stated
  plainly rather than claimed done.

## Consequences retired / still open

- xenon-opc now inflates (IO-A2/IO-A6 ceilings enforced); the
  "no inflate" baseline consequence in docs/dependency-intake.md is
  retired this iteration.
- xenon-xml gains the RawTree raw-span parse; the guard stays in front.
- Still zero-dependency: every other workspace crate. Still pending: sha2
  (fixture hashing stays in the PowerShell builder), thiserror, serde
  (report emission only), and the layout/raster/font stack — each needs
  its own intake round.
- cargo-deny / cargo-vet wiring remains a tool intake (not sanctioned this
  round).
