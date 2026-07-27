# Dependency intake 002 — sha2 (round 2)

Date: 2026-07-27. Process: docs/dependency-intake.md (ARCH-REQ-18/9,
REL-REQ-5, App K B.1/B.2). Network use this round: crates.io cargo fetch
only (the standing "crates.io only via documented intake" constraint; this
note is the documentation). Trigger: the W3–4 model-lift ticket — ObjectId
derivation is truncated SHA-256 (SPEC-01 §5.1, App K B.4) and cannot land
without a hash implementation; B.1's hashing row names `sha2`.

## Decision

**Accepted:** `sha2 0.10.9` (xenon-model; later xenon-core for envelope
fingerprints per B.1), exact `=` pin in the workspace manifest, checksums
in `Cargo.lock` and `specs/dependencies-v0.1.toml` (same commit).

**Not adopted:** `sha2 0.11.0` — head-of-line new major (new digest/
hybrid-array API generation); the same "poor pin target" reasoning that
kept `zip 9.0.0-pre2` out in intake 001. Re-score when the 0.11 line has
settled, via its own intake round. Hand-rolling SHA-256 first-party was
also rejected: B.1 names `sha2`, and a first-party implementation would
need a registry-disciplined B.1 amendment plus its own correctness
burden for zero supply-chain gain (the RustCrypto tree below is small and
widely vetted).

## Accepted crate: sha2 0.10.9

1. **Concern served:** App K B.1 "Hashing" row (named crate): ObjectId =
   `hex(sha256(key)[0..16])` (B.4, SPEC-01 §5.1); later the envelope
   fingerprints and the B.11-family diagnostic ids
   (`hex(sha256(canonical_tuple)[0..16])`).
2. **Licence:** MIT OR Apache-2.0 (crates.io metadata + fetched
   `Cargo.toml`). Apache-2.0-compatible. cargo-deny still not sanctioned;
   manual policy check as in intake 001.
3. **Maintenance:** RustCrypto/hashes workspace; 0.10.x is the mature,
   widely-deployed line (0.10.9 current on the line at intake date). No
   declared `rust-version` in the fetched manifest; compiles under the
   workspace pin (rustc 1.97.1), verified by this commit's build.
4. **Unsafe surface (fetched 0.10.9 sources, x86_64-pc-windows-gnu
   path):** no `forbid(unsafe_code)`; 29 unsafe-token lines, all in the
   compression backends: `src/sha256.rs`/`src/sha512.rs` (one
   layout-transmute of `GenericArray<u8,64>` to `[u8;64]` per compress
   call) and the `x86.rs`/`aarch64.rs`/`loongarch64_asm.rs` SIMD modules
   (SHA-NI intrinsics behind cpufeatures runtime detection). Does NOT
   parse untrusted input (fixed-size block compression over bytes we
   feed it) ⇒ no SPEC-14 fuzz-target obligation attaches; the standing
   NIST-vector unit tests in our code (lift_p0 ObjectId vectors,
   PowerShell-computed independently) pin correctness at the use site.
5. **Determinism impact:** SHA-256 is fully specified; soft and SHA-NI
   paths produce identical bytes for identical input, so the cpufeatures
   runtime dispatch cannot reach output ordering or values (B.2
   guardrails unaffected; no float, no ambient reads beyond one-time
   CPUID feature detection which selects between bit-identical
   implementations).
6. **Feature flags:** default only (= `std`). `asm`, `oid`, `compress`,
   `force-soft`, `force-soft-compact`, `loongarch64_asm` stay off (the
   optional `sha2-asm` crate is therefore never pulled).
7. **Pins:** `sha2 = "=0.10.9"` in `[workspace.dependencies]`; checksum
   `a7507d81…b283` in Cargo.lock + specs/dependencies-v0.1.toml.

## Transitive tree (all recorded in specs/dependencies-v0.1.toml)

Resolved for x86_64-pc-windows-gnu (`cargo tree --target
x86_64-pc-windows-gnu -e normal,build`):

- **digest 0.10.7** (MIT OR Apache-2.0) — trait surface;
  `#![forbid(unsafe_code)]`.
- **crypto-common 0.1.7** (MIT OR Apache-2.0) — `#![forbid(unsafe_code)]`.
- **block-buffer 0.10.4** (MIT OR Apache-2.0) — 4 unsafe-token lines
  (fixed-size buffer slicing; RustCrypto-maintained).
- **generic-array 0.14.7** (MIT) — 78 unsafe-token lines, the real unsafe
  mass of this tree (type-level fixed arrays; `ArrayLength` marker
  impls, slice casts). Universally-vetted primitive underneath the whole
  RustCrypto 0.10 generation; accepted and recorded rather than hidden,
  same posture as memchr in intake 001. Build-dependency:
  **version_check 0.9.5** (MIT/Apache-2.0; build.rs only, not linked
  into any artifact).
- **typenum 1.20.1** (MIT OR Apache-2.0) — `#![forbid(unsafe_code)]`;
  declared rust-version 1.41.0 (inside our pin).
- **cfg-if 1.0.4** (MIT OR Apache-2.0) — macro-only, no unsafe.
- **cpufeatures 0.2.17** (MIT OR Apache-2.0) — 9 unsafe-token lines
  (CPUID/feature-register reads for runtime dispatch). Its `libc
  0.2.189` dependency is **target-specific (aarch64 linux/apple et al.)**:
  it lands in Cargo.lock (cross-platform lockfile) but is never compiled
  for x86_64-pc-windows-gnu — verified by the target-filtered cargo tree
  above.

## Consequences

- xenon-model gains ObjectId derivation (SPEC-01 §5 / B.4); the
  "fixture hashing stays in the PowerShell builder" consequence in
  docs/dependency-intake.md is unchanged (manifest SHA-256s still
  builder-verified; migrating them to engine code is a separate ticket).
- Still pending, each needing its own intake round: thiserror, serde/
  serde_json (report emission only), slotmap, indexmap, and the
  layout/font/raster stack.
- cargo-deny / cargo-vet wiring remains a tool intake (not sanctioned).
