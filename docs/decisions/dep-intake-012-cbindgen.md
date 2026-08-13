# Dependency intake 012 (PROPOSED) — cbindgen, the ARCH-REQ-16 C header
# generator

**STATUS: PROPOSED, NOT ADOPTED.** Like `dep-intake-011-wasm-bindgen.md`,
this is not a record of an executed intake — no `Cargo.toml` edit, no
`specs/dependencies-v0.1.toml` entry, no `deny.toml` edit, and no
`Cargo.lock` change has been made. This document exists so a human can
approve or reject the addition; `crates/xenon-ffi/Cargo.toml` still carries
zero third-party dependencies as of this writing (branch
`loop/round10-merged-r10`, commit `7c66027`), and stays that way unless and
until someone acts on this proposal.

Process followed: `docs/dependency-intake.md`'s own seven-point
intake-scoring checklist (ARCH-REQ-18/ARCH-REQ-9/REL-REQ-5), re-read fresh
this round rather than assumed from any other document's summary of it —
confirmed still present at that path, unchanged in structure from the
version dep-intake-011 cites. Network use this round: crates.io API (crate
metadata, per-version detail, per-version dependency lists) and GitHub's
public REST API (`mozilla/cbindgen` repo metadata and releases, plus
`rustsec/advisory-db`'s contents API for the advisory check) — read-only
content fetches, the same posture dep-intake-011 describes. **Honest
caveat, matching dep-intake-011's own**: no `cargo build`, `cargo add`, or
`cargo tree` was run in this workspace. Every version/licence/checksum
figure below is a live crates.io publish record fetched this round, not a
locally-resolved `Cargo.lock` diff.

## Numbering note

`docs/decisions/` contains `dep-intake-001` through `dep-intake-010`
(executed) on this worktree's own base commit (`7c66027`,
`loop/round10-merged-r10`). `dep-intake-011-wasm-bindgen.md` exists as an
**uncommitted** file in a sibling worktree (`wt-r11merge`, same branch tip)
— `git log --oneline -- docs/decisions/dep-intake-011-wasm-bindgen.md`
there returns nothing, and `git status --porcelain` there shows it as `??`
(untracked). Checked across every local branch this run
(`git for-each-ref` + `git ls-tree` per branch, no checkout): no ref
anywhere in this repository has a committed `dep-intake-011` or
`dep-intake-012` file. This document is therefore the next free number in
the sequence dep-intake-011 itself continues (001–010 executed, 011
proposed-but-uncommitted), filed as `012`. If dep-intake-011 lands under a
different number before this one is acted on, this file's own number should
be reconciled at that time — the same renumbering dep-intake-010 itself
records happening to it (originally claimed "009", collided with the
`tracing` intake, resolved in `tracing`'s favor).

## Trigger and gap, stated up front

`crates/xenon-ffi/src/abi.rs`'s own module doc comment (read this round, at
its current lines 116–124) states the gap in the same terms this task was
handed: *"No `cbindgen` header yet. ARCH-REQ-16 requires the C header to be
generated with a checked-in golden diffed in CI; `cbindgen` is not an
approved dependency under ARCH-REQ-18 (it is absent from
`specs/dependencies-v0.1.toml`), and adding one is an intake-scored change
request, not a side effect of this slice."* `specs/spec02.tex` line 47
(ARCH-REQ-16 itself) names the tool explicitly: *"the C header is generated
by `cbindgen` with a checked-in golden (diff = CI failure)."*
`.github/workflows/ci.yml`'s own header comment (lines 66–70) independently
confirms the same gap from the CI side: *"cbindgen header golden (there IS
an ABI surface as of the xenon-ffi C.7 slice, but cbindgen is not an
ARCH-REQ-18 approved dependency, so the golden has no generator yet —
crates/xenon-ffi/src/abi.rs pins struct layout with const assertions in the
meantime)."* `crates/xenon-ffi/src/guard.rs` line 7 independently
cross-references ARCH-REQ-16 as the reason `extern "C"` is confined to this
one crate. All three files agree with each other and with `docs/
dependency-intake.md`'s own candidate-set list, which — like it did for
`wasm-bindgen` — does **not** name `cbindgen` anywhere in its "Intake-approved
candidate set" section; App K B.1's own crate-manifest table (`appendix/
appK.tex`, grepped this round) has no header-generation row either. This is
the same posture dep-intake-009 (`tracing`) and dep-intake-011
(`wasm-bindgen`) were in: the *normative spec text* (ARCH-REQ-16 itself)
already names the exact tool, but neither the candidate-set list nor App K
B.1's table has caught up to that text yet.

`include/xenon.h` does not exist anywhere in this tree (checked this round:
no file named `xenon.h` under the repository, no `include/` or `bindings/`
directory). `crates/xenon-ffi/src/abi.rs`'s own struct definitions are
written "field-for-field and in order" to match App L C.7's listing, with
`const` layout assertions at the bottom of the file standing in for a real
header today — but nothing generates or checks a header. This proposal
does not implement the header or wire a CI diff-check step; it only
evaluates the dependency ARCH-REQ-16 names as the generator, per this
project's own standing rule against implementing ahead of an approved
dependency (the same rule dep-intake-011 cites for itself).

## 1. Concern served

No existing App K B.1 table row (verified: same 13-row table dep-intake-011
checked, still no "header codegen" or "C ABI tooling" row). The concern is
named in prose, in two places: ARCH-REQ-16 itself ("the C header is
generated by cbindgen with a checked-in golden") and ARCH-REQ-17(f) ("header
golden diff" as CI enforcement item (f)). A registry-disciplined spec edit
should add a "C header codegen" row to App K B.1 naming `cbindgen`
explicitly; until then, this document is that row's proposed record — the
same gap-filling posture dep-intake-009's and dep-intake-011's own notes
established as acceptable for a tool the normative spec text already names
by product but the candidate-set list hasn't caught up to.

## 2. Licence

| Crate | Version (latest stable, fetched live) | Licence |
|---|---|---|
| `cbindgen` | 0.29.4 | `MPL-2.0` |

Source: crates.io API `GET /api/v1/crates/cbindgen`, version-detail record
for `0.29.4` (`"license":"MPL-2.0"`), cross-checked against GitHub's own
repo metadata for `mozilla/cbindgen` (`"license":{"spdx_id":"MPL-2.0",...}`)
— both agree.

**This is a genuinely new licence family for this workspace.**
`deny.toml`'s current `[licenses] allow` list (read this round) is `MIT`,
`Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `Zlib`, `0BSD`, `Unlicense`,
`Unicode-3.0`, `IJG` — no `MPL-2.0` entry. Adopting `cbindgen` under either
of the two shapes discussed in §"Alternatives considered" below would need
a `deny.toml` allow-list addition and a `crates/xenon-core/tests/
license_gate.rs` cross-check update, the same class of change dep-intake-010
made for `jpeg-encoder`'s `IJG` addition. MPL-2.0 is a **weak, file-level
copyleft** licence (modifications to MPL-covered *files* must stay under
MPL if redistributed; it does not propagate to files that merely link
against or invoke MPL-covered code, unlike GPL/LGPL). This workspace would
not modify or redistribute `cbindgen`'s own source under either adoption
shape considered here. **Not legal advice** — a human reviewer should
confirm this reading before treating the licence question as closed; it is
recorded here as a licence-compatibility observation, not a legal
determination.

If adopted as a `[build-dependencies]` library entry (see §"Alternatives
considered"), the further crates that entry would newly pull in resolve to,
per this round's own crates.io fetches: `heck` (`MIT OR Apache-2.0`),
`indexmap` (`Apache-2.0 OR MIT`), `serde`/`serde_json` (`MIT OR Apache-2.0`
each), `tempfile` (`MIT OR Apache-2.0`), `toml` (`MIT OR Apache-2.0`) — all
already-allowed families, so `MPL-2.0` (from `cbindgen` itself) would be the
only new allow-list entry needed either way.

## 3. Maintenance

- **Repository**: `github.com/mozilla/cbindgen` (crates.io API's own field).
  Not archived (`"archived": false`, GitHub API, checked live this round).
  `pushed_at: 2026-08-09` — four days before this survey (2026-08-13),
  i.e. commits landed on the default branch within the last week. 2,940
  stars, 385 forks, 268 open issues (GitHub API, live). Two listed crates.io
  owners: `emilio` (Emilio Cobos Álvarez) and `eqrion` (Ryan Hunt), both
  established Mozilla/Servo-project engineers — a two-person, not
  single-person, bus factor, though still small relative to e.g.
  `wasm-bindgen`'s broader maintainer set.
- **Downloads**: 96,650,660 total, 12,319,445 recent (crates.io API, live);
  106 published versions total.
- **Release cadence**: fetched the full version list and sorted by date —
  `0.29.4` (2026-06-09), `0.29.3` (2026-05-28), `0.29.2` (2025-10-21),
  `0.29.1` (2025-10-21), `0.29.0` (2025-05-20), `0.28.0` (2025-01-15),
  `0.27.0` (2024-08-10), `0.26.0` (2023-09-13). Historical cadence is
  roughly 1–3 releases/year; the four most recent releases (0.29.1 through
  0.29.4) landed within about eight months of each other, i.e. actively
  maintained right now, not dormant. Not as tight a cadence as
  `wasm-bindgen`'s own (dep-intake-011 recorded a release five days before
  its own survey) — worth naming honestly rather than glossing over.
- **MSRV**: `rust_version = "1.74"` for `0.29.4` (crates.io API's own
  version-detail field), well under this workspace's `1.97.1` pin
  (`rust-toolchain.toml`).
- **Distribution**: `cbindgen` ships **both** a library (`has_lib: true`,
  usable from a `build.rs`) **and** a CLI binary (`bin_names: ["cbindgen"]`,
  installable via `cargo install cbindgen` or a prebuilt download) — see
  §"Alternatives considered" for why this matters. Default feature is
  `["clap"]` (the CLI's own argument-parser dependency); the crate documents
  `default-features = false` as the way to take only the library API.
  GitHub Releases (checked this round, `mozilla/cbindgen`'s own releases
  API) ship prebuilt binaries for `cbindgen-ubuntu22.04` and
  `cbindgen-ubuntu22.04-aarch64` only — **no Windows prebuilt binary**. This
  workspace's own reference dev machine is Windows
  (`x86_64-pc-windows-gnu`, per `rust-toolchain.toml`'s own comment), so a
  prebuilt-binary install would only work unmodified on a Linux CI runner;
  local Windows development would need `cargo install cbindgen` (a
  from-source build, isolated from this workspace's own `Cargo.lock` the
  way any `cargo install` is) either way.

## 4. Unsafe surface

**Same honest limitation dep-intake-011 recorded for itself**: no
line-by-line vendored-source `grep -rn unsafe` was run, because that would
mean fetching the crate source into this workspace ahead of an actual
`cargo add` — out of scope for a read-only survey explicitly told not to
touch `Cargo.toml`. What can be said honestly without that step:

- `cbindgen` is fundamentally different in kind from every dependency
  intake this workspace has done so far, including `wasm-bindgen`: it is a
  **build-time source-to-source code generator**, not a runtime library.
  Under either adoption shape (see below), no `cbindgen` code — safe or
  `unsafe` — is ever compiled into `xenon-ffi`'s own `rlib`/`cdylib`/
  `staticlib` artifacts. Its own internal `unsafe` usage (if any; not
  audited this round) affects only the process that runs the code
  generator, never the shipped library `xn_open`/`xn_render_png`/etc.
  callers link against. This is a strictly narrower risk surface than
  `wasm-bindgen`'s own (which dep-intake-011 flagged as *the* open question,
  because `wasm-bindgen`'s generated shims genuinely do run inside the
  shipped artifact).
- `cbindgen` **parses this workspace's own trusted first-party Rust source**
  (`crates/xenon-ffi/src/abi.rs` and whatever it depends on), not untrusted
  external byte input — the same reasoning dep-intake-009 and dep-intake-011
  used to decline a SPEC-14 fuzz target for `tracing`/`wasm-bindgen`/
  `js-sys`. REL-REQ-5's fuzz-target trigger does not apply here for the same
  reason.
- No RustSec advisory directory exists for `cbindgen` (GitHub contents API
  404 on `crates/cbindgen` in `rustsec/advisory-db`, checked live this
  round). The same check against `heck`, `tempfile`, `toml`, `indexmap`,
  and `serde_json` (the further crates the build-dependency shape would
  pull in) also returned 404 — no advisories on file for any of them
  either.
- If adopted as a `[build-dependencies]` library entry, the pulled-in tree
  includes `syn` with features `["clone-impls", "extra-traits", "fold",
  "full", "parsing", "printing"]` (crates.io API's own per-version
  dependency list for `cbindgen` 0.29.4, not guessed) — a **substantially
  larger** feature widening than dep-intake-011 flagged for its own `syn`
  request (`visit`, `visit-mut`, `full`, `extra-traits`; `syn` is already
  pinned at `2.0.119` with `features = []` via `bytemuck_derive`,
  dep-intake-004). Both proc-macro-only widenings are build-time/host-side
  and do not by themselves add `unsafe` to any *shipped* artifact, but a
  wider `syn` feature set is a wider parse surface for whatever else in the
  proc-macro toolchain runs against it — recorded for the same reason
  dep-intake-011 recorded its own smaller version of this fact.

**No fuzz target proposed**, for the reason stated above (build-time
generator over trusted first-party source, not an untrusted-input parser).

## 5. Determinism impact (B.2 guardrails)

No engine-side effect from the dependency alone: `cbindgen` does not run at
`xenon_core`/`xenon-layout`/`xenon-raster` runtime under either adoption
shape — it runs either once at `cargo build` time (library shape) or as an
out-of-band CI/developer step (CLI shape), and its own output (a `.h`
header file) is not consumed by any render/layout/geometry code path; it is
consumed by *external* C/C++ callers of the FFI boundary. B.2's guardrails
(no float on geometry paths, no `HashMap` iteration reaching output, no
ambient time/RNG/env reads) govern the engine's own resolved-output bytes;
a build-time header generator sits entirely outside that boundary, the same
"side channel, not the computation" reasoning `tracing`'s (dep-intake-009)
and `wasm-bindgen`'s (dep-intake-011) own determinism notes used.

One nuance worth naming honestly: `cbindgen`'s **output** (the generated
header text — field order, comments, `#define` values) is not itself
proven byte-deterministic across `cbindgen` versions or platforms by
anything checked this round; ARCH-REQ-16's own "checked-in golden, diff =
CI failure" design is precisely the mechanism that would catch
non-determinism or drift in that output over time, once it exists. This
proposal does not implement that mechanism (see "What this proposal does
NOT do" below).

## 6. Feature flags (proposed, shape-dependent — see §7)

Two materially different adoption shapes exist; this proposal does not
pick one, because the choice changes what — if anything — needs a
`Cargo.toml`/`specs/dependencies-v0.1.toml` entry at all. Both are laid out
honestly below rather than picking one and hiding the alternative.

### Shape A — CLI tool (`cargo install cbindgen`, tool intake, not a dependency intake)

Never enters `Cargo.toml`, `Cargo.lock`, or `specs/dependencies-v0.1.toml`.
Mirrors `tool-intake-001-cargo-deny.md`'s own precedent exactly: *"cargo-deny
is never a compiled or linked dependency of any workspace crate... It is a
standalone CI binary that inspects the already-resolved dependency graph
from the outside."* Substitute "generates a header from the crate's public
API" for "inspects the dependency graph" and the same sentence describes
`cbindgen` used this way. A repository script (e.g.
`tools/gen_ffi_header.ps1`, mirroring the existing `tools/
build_smoke_fixtures.ps1` and `tools/check_dco.py` precedent of
non-Cargo-graph tooling living under `tools/`) would invoke the installed
binary: `cbindgen --config cbindgen.toml --crate xenon-ffi --output
<path>`. No feature flags apply — the CLI binary is a fixed build of the
crate's own default feature set (`clap` included, since the binary needs
its own argument parser); that default-feature clap dependency is entirely
internal to the standalone tool binary and never touches this workspace's
own graph, exactly as `cargo-deny`'s own internal dependency tree does not
appear in `specs/dependencies-v0.1.toml` today.

### Shape B — build-dependency library (`[build-dependencies]` in `crates/xenon-ffi/Cargo.toml`)

```toml
[build-dependencies]
cbindgen = { version = "=0.29.4", default-features = false }
```

`default-features = false` drops the `clap` CLI dependency (irrelevant to
library use) but does **not** drop `heck`, `indexmap`, `log`,
`proc-macro2`, `quote`, `serde` (features `derive`, `std`), `serde_json`,
`syn` (features listed in §4), `tempfile`, or `toml` (features `parse`,
`serde`, `std`) — all nine of those are **mandatory**, non-optional
dependencies of `cbindgen` itself even with `default-features = false`
(crates.io API's own per-version dependency list for `0.29.4`, confirmed
this round, not guessed from the crate's README). A `build.rs` in
`crates/xenon-ffi` would call `cbindgen::Builder::new().with_crate(...)
.generate()...` and write the header — every `cargo build -p xenon-ffi`
would re-run the generator, which cuts against ARCH-REQ-16's own "checked-in
golden, diff = CI failure" phrasing (that phrasing describes an explicit,
reviewable regeneration-and-compare step, not a silent per-build overwrite)
unless the `build.rs` is specifically written to generate into a temp
location and fail the build on a diff against the checked-in file, rather
than overwriting it — an achievable design, but one this proposal does not
draft.

## 7. Pins (would-be, not yet recorded)

Version/licence data fetched live from the crates.io API this round.
**Checksums below are crates.io's own per-version `cksum` field where
fetched, not a locally-resolved `Cargo.lock` diff** — matching
dep-intake-011's own caveat, the actual intake execution (whichever shape
is chosen) must re-derive them from a real `cargo build`/`cargo install` in
this workspace.

| Crate | Version | Applies under | Licence |
|---|---|---|---|
| `cbindgen` | 0.29.4 | Shape A (tool) or Shape B (build-dep) | `MPL-2.0` |
| `heck` | 0.5.0 (latest satisfying `^0.5`) | Shape B only | `MIT OR Apache-2.0` |
| `indexmap` | 2.14.0 (latest; `^2.1.0` required) | Shape B only | `Apache-2.0 OR MIT` |
| `serde` | 1.0.229 (latest; `^1.0.103` required, `derive`+`std` features) | Shape B only | `MIT OR Apache-2.0` |
| `serde_json` | (latest satisfying `^1.0`, not individually re-fetched this round) | Shape B only | `MIT OR Apache-2.0` (same licence family as `serde`, both `dtolnay`-maintained) |
| `tempfile` | 3.27.0 (latest; `^3` required) | Shape B only | `MIT OR Apache-2.0` |
| `toml` | 0.9.12+spec-1.1.0 (latest satisfying `^0.9`, features `parse`+`serde`+`std`) | Shape B only | `MIT OR Apache-2.0` |
| `log`, `proc-macro2`, `quote` | existing pins | Shape B only, unchanged | already in `specs/dependencies-v0.1.toml` |
| `syn` | 2.0.119 (existing pin) | Shape B only, **features widen** | see §4/§6 |

`toml` 0.9.12's own `parse`/`serde`/`std` feature set pulls in further
mandatory entries of its own (`serde_spanned`, `toml_datetime`, at minimum
— confirmed via `toml`'s own crates.io dependency list this round) and
likely `winnow`/`indexmap`/`serde_core` depending on exact feature
resolution; this proposal did **not** walk that sub-tree to full depth
(honest limitation, stated plainly rather than implied away) — a real
`cargo add`/`cargo tree` under Shape B would need to.

**Net new crate-graph entries if approved under Shape A: zero** (nothing
enters `Cargo.toml`/`Cargo.lock`/`specs/dependencies-v0.1.toml`; `cbindgen`
becomes a `tools/`-invoked external binary, recorded the way
`tool-intake-001-cargo-deny.md` records `cargo-deny`). **Net new
crate-graph entries if approved under Shape B: at least six** (`cbindgen`,
`heck`, `indexmap`, `serde`, `serde_json`, `tempfile`, `toml`, plus
whatever `toml`'s own sub-tree resolves to beyond the two names identified
above), plus one existing pin (`syn`) gaining a much wider feature set than
dep-intake-011's own request. One new licence family (`MPL-2.0`, from
`cbindgen` itself) either way.

## Alternatives considered

- **Hand-maintained header, no generator at all.** `crates/xenon-ffi/
  src/abi.rs` already carries this as its interim state — struct
  definitions written field-for-field to match App L C.7 plus `const`
  layout assertions, with no `include/xenon.h` file. This satisfies none of
  ARCH-REQ-16's actual text ("the C header is generated by cbindgen with a
  checked-in golden") and would mean permanently forking the spec's own
  named mechanism; the layout-assertion interim is reasonable as a
  stopgap (which is exactly how `abi.rs`'s own doc comment frames it) but
  is not a substitute for a generated, diffed header, and this proposal
  does not recommend making the stopgap permanent.
- **A different C-header generator.** No alternative was evaluated in
  depth this round because ARCH-REQ-16 names `cbindgen` specifically, the
  same posture dep-intake-011 was in for `wasm-bindgen` (App L C.4 names
  it, foreclosing a from-scratch tool search per ARCH-REQ-13's cross-
  reference in that document). Worth recording for completeness: `cbindgen`
  is the de facto standard for this exact job in the Rust ecosystem (used
  by Firefox/WebRender, `wasmtime`'s C API, and numerous other
  `extern "C"`-surface projects), which is presumably why the spec names it
  by product rather than by category.
- **Shape A (CLI tool intake) vs. Shape B (build-dependency library
  intake) — the real fork in this proposal.** Laid out in full in §6/§7
  above rather than picked for the reader. Shape A mirrors this
  workspace's own `cargo-deny` precedent exactly (a CI/developer-invoked
  external binary, zero `Cargo.lock` footprint, license-gate discipline
  handled outside `deny.toml`'s per-dependency allow-list the way
  `tool-intake-001`'s own note describes) and best matches ARCH-REQ-16's
  "checked-in golden, diff = CI failure" phrasing, which describes an
  explicit compare-and-fail step rather than a per-build regeneration.
  Shape A's own honest cost: like `cargo-deny` itself (`tool-intake-001`'s
  own still-open item), it needs a sanctioned tool-install window before it
  can actually run anywhere, and — per §3's Windows-binary-availability
  finding — that install is a source build (`cargo install cbindgen`) on
  this workspace's own Windows dev machine either way, prebuilt binaries
  only covering the Linux CI side. Shape B guarantees the header can never
  be forgotten (it is regenerated by the same `cargo build` that already
  runs), at the honest cost of six-plus new pinned crates and a
  substantially widened `syn` feature set for a job that never ships code
  into any release artifact. **This proposal's own reading, stated as a
  recommendation rather than a decision**: Shape A is the better fit for
  this workspace's existing tooling precedent and for ARCH-REQ-16's own
  "checked-in golden, diff = CI failure" wording, but this is a judgment
  call for the human reviewer, not a foreclosed question — a reviewer who
  values Shape B's "cannot silently drift out of date within a single
  `cargo build`" property may reasonably choose it instead.

## Blast radius

- **Shape A (CLI tool)**: build-time and CI-time only, and only when the
  header-generation/diff step is actually invoked — never part of a normal
  `cargo build`/`cargo test` of the workspace. Realistic CI shape: a new
  job (or a step within the existing `rust` job) that (1) installs
  `cbindgen` (no ready-made GitHub Action exists for it the way
  `EmbarkStudios/cargo-deny-action` exists for `cargo-deny` — this would be
  a hand-written `cargo install cbindgen` step or a manual binary download
  from the Linux release asset, since GitHub Actions runners for this
  workspace would plausibly be Linux-hosted even though local dev is
  Windows), (2) runs it against `crates/xenon-ffi` with a checked-in
  `cbindgen.toml` config, (3) diffs the freshly generated header against
  the checked-in `include/xenon.h`, and (4) fails the job on any diff —
  this is ARCH-REQ-17(f) itself ("header golden diff"). This never touches
  the compiled `xenon-ffi` artifact and never runs during a developer's
  ordinary `cargo build`.
- **Shape B (build-dependency)**: every `cargo build -p xenon-ffi` (and by
  extension every `cargo build --workspace`, since `xenon-ffi` is a
  workspace member) compiles `cbindgen` and its host-side dependency tree
  once (cached by Cargo thereafter, same as any other build-dependency) and
  a `build.rs` invocation runs on every build unless explicitly cached/
  gated. The generated header still needs a separate CI diff-check step to
  satisfy ARCH-REQ-17(f)'s "diff = CI failure" wording — Shape B does not
  eliminate the need for that CI job, it only changes where the generator
  itself lives.
- **Neither shape touches** `crates/xenon-core`, `crates/xenon-layout`,
  `crates/xenon-raster`, `crates/xenon-model`, `crates/xenon-opc`, or
  `crates/xenon-xml` — the concern is scoped entirely to `xenon-ffi`'s own
  `extern "C"` surface (`src/abi.rs`, `src/buf.rs`) and, under Shape A, a
  new `tools/`-level script plus a `.github/workflows/ci.yml` job. Neither
  shape adds, removes, or modifies any `xn_*` symbol, `XnHandle`
  semantics, or error code — this proposal is about the *generator*, not
  the ABI surface itself, which already exists and is unaffected either
  way.
- **Neither shape is reversible-for-free once a golden header is checked
  in and external C/C++ consumers exist**: ARCH-REQ-16's own "checked-in
  golden" framing means `include/xenon.h` becomes a versioned artifact
  consumers may compile against, same as any public header. That is a
  consequence of ARCH-REQ-16 itself, not of choosing `cbindgen` — recorded
  here because it is a real cost of executing *either* shape of this
  proposal, not a reason to prefer one over the other.

## What this proposal does NOT do

- Does not edit `crates/xenon-ffi/Cargo.toml`, `specs/
  dependencies-v0.1.toml`, or `deny.toml` — those edits (and the Shape A/
  Shape B choice they'd reflect) are exactly what this document asks a
  human to approve.
- Does not create `include/xenon.h`, `cbindgen.toml`, or any `tools/`
  header-generation script. Landing either shape of this proposal is
  necessary but not sufficient for ARCH-REQ-16's own "checked-in golden"
  requirement — a golden file has to be generated and reviewed once
  `cbindgen` itself is actually available in some environment, which this
  proposal does not do.
- Does not add a CI job implementing ARCH-REQ-17(f)'s header-golden diff
  check. `.github/workflows/ci.yml`'s own header comment already names
  this as deferred; this proposal does not un-defer it.
- Does not run `cargo deny check` (no `cargo-deny` binary is sanctioned in
  this environment yet — `tool-intake-001`'s own stated limitation,
  unchanged since) or a real `cargo build`/`cargo install`/`Cargo.lock`
  resolve in this workspace.
- Does not walk `toml` 0.9.12's own sub-tree to full depth (see §7's own
  honest limitation) or vendor-and-grep `cbindgen`'s own source for a line
  count of internal `unsafe` usage (see §4's own honest limitation).
- Does not touch any file under active concurrent work (`crates/xenon-core/
  src/{fonts,image,lib,render,table,table_style,theme,shape_kind,text}.rs`,
  `crates/xenon-core/tests/render_e2e.rs`, `render_bg_image_e2e.rs`, or
  anything under `crates/xenon-raster/`) — this proposal is scoped entirely
  to `crates/xenon-ffi`, the dependency-manifest files, and this decision
  record, none of which overlap that set.

## Recommendation

Licence signal is workable but not free: `MPL-2.0` is a new, weak
file-level-copyleft family for this workspace, needing one `deny.toml`
allow-list line and a `license_gate.rs` cross-check update, regardless of
which adoption shape is chosen. Maintenance signal is solid — an
actively-pushed (four days before this survey), Mozilla-owned,
two-maintainer, ~97M-download tool with no RustSec advisories, MSRV far
under this workspace's pin — though its release cadence is slower and its
maintainer count smaller than `wasm-bindgen`'s own, worth naming rather
than glossing over. The unsafe-surface question is structurally simpler
than `wasm-bindgen`'s own, because `cbindgen`'s output never ships inside
any compiled artifact and its input is this workspace's own trusted source,
not untrusted external bytes. The real open decision this proposal
surfaces and does not make on its own authority is Shape A vs. Shape B —
tool intake (mirroring `cargo-deny`, zero `Cargo.lock` footprint, better
fit for ARCH-REQ-16's own "diff = CI failure" wording, but needing a
tool-install window this environment does not currently have) versus
dependency intake (a `[build-dependencies]` entry, guaranteed-fresh
generation, at the cost of six-plus new pinned crates and a substantially
widened `syn` feature set for code that never ships). Either shape still
leaves ARCH-REQ-17(f)'s CI diff-check job, and the golden header file
itself, as separate, not-yet-drafted follow-up work.
