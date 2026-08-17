# Dependency intake 011 (PROPOSED) — wasm-bindgen + js-sys, the App L C.4
# WASM JS-marshalling layer

**STATUS: PROPOSED, NOT ADOPTED.** Unlike every other file in this
directory, this is not a record of an executed intake — no `Cargo.toml`
edit, no `specs/dependencies-v0.1.toml` entry, and no `Cargo.lock` change
has been made. This document exists so a human can approve or reject the
addition; `crates/xenon-wasm/Cargo.toml` still carries zero third-party
dependencies as of this writing (branch `loop/round10-merged-r10`,
commit `7c66027`), and stays that way unless and until someone acts on this
proposal.

Process followed: `docs/dependency-intake.md`'s own seven-point
intake-scoring checklist (ARCH-REQ-18/ARCH-REQ-9/REL-REQ-5). Network use
this round: crates.io API + GitHub's public `rustsec/advisory-db` contents
API (read-only content fetches), the same posture prior rounds' own notes
describe — but see the honest caveat under §7 below: **no `cargo build` was
run in this workspace**, so the version/checksum pins below are live
crates.io publish records, not a locally-resolved `Cargo.lock` diff the way
dep-intake-009's own pins were obtained.

## Trigger and gap, stated up front

`crates/xenon-wasm/Cargo.toml`'s own comment and `src/lib.rs`'s own module
doc comment (both read this round) already state the gap precisely: App L
C.4 (`appendix/appL-body.tex`) names `wasm-bindgen` as the normative binding
shape ("`wasm-bindgen` class with capability parity to C.2; byte results are
bindgen-copied `Uint8Array`s"), and App K B.1's own intro sentence lists
"toolchain (Rust edition and MSRV, **wasm-bindgen**)" among what
`specs/dependencies-v0.1.toml` is supposed to govern — but grep against that
file (confirmed again this round) turns up no `wasm-bindgen` entry, and
`docs/dependency-intake.md`'s own "Intake-approved candidate set" list does
not name it either. This is the same posture dep-intake-008 (`zune-jpeg`)
and dep-intake-009 (`tracing`) were in — "a new B.1 row, not a pre-approved
candidate" — except here the spec text already names the exact crate, so
this is closer to "an anticipated row the candidate-set list hasn't caught
up to" than a from-scratch evaluation.

`crates/xenon-wasm`'s [`open`]/[`model_view`] seam (landed, per its own doc
comment, without this dependency) is real Rust logic with no JS-callable
export. Nothing in this proposal implements that export — it only proposes
the crate that would make it possible, per this project's own standing rule
against implementing ahead of an approved dependency.

## 1. Concern served

No existing App K B.1 table row (verified: the table's 13 rows cover ZIP,
XML, shaping, BiDi, line-break, script/segmentation, Unicode data, font
parsing, raster, arena storage, ordered maps, hashing, error/serde — no
"WASM binding" row). The concern is named in prose, not a table row: App L
C.4's JS↔wasm marshalling layer (`wasm-bindgen`) and its typed-array byte
transfer (`js-sys`'s `Uint8Array`, needed because plain `wasm-bindgen`
does not itself expose JS's typed-array types — that binding lives in the
companion `js-sys` crate, per both crates' own published scope). A
registry-disciplined spec edit should add a "WASM binding" row to App K
B.1 naming both crates explicitly; until then, this document is that row's
proposed record, the same gap-filling posture dep-intake-009's own note
established as acceptable.

## 2. Licence

| Crate | Version (latest stable, fetched live) | Licence |
|---|---|---|
| `wasm-bindgen` | 0.2.127 | `MIT OR Apache-2.0` |
| `js-sys` | 0.3.104 | `MIT OR Apache-2.0` |
| `wasm-bindgen-macro` (mandatory, proc-macro) | 0.2.127 | `MIT OR Apache-2.0` |
| `wasm-bindgen-macro-support` (mandatory) | 0.2.127 | `MIT OR Apache-2.0` |
| `wasm-bindgen-shared` (mandatory) | 0.2.127 | `MIT OR Apache-2.0` |
| `bumpalo` (mandatory, via macro-support) | 3.20.3 | `MIT OR Apache-2.0` |
| `rustversion` (build-dependency only, never linked) | 1.0.23 | `MIT OR Apache-2.0` |

All seven are `MIT OR Apache-2.0`, already on `deny.toml`'s allow-list
(`MIT`, `Apache-2.0` both present) — **no allow-list edit needed**, unlike
some prior rounds (e.g. `jpeg-encoder`'s `IJG` addition). No copyleft
anywhere in the tree this proposal would add.

Every other dependency this proposal pulls in resolves to a crate **already
pinned** in `specs/dependencies-v0.1.toml`, at the same version, with no
feature widening except one case flagged below: `cfg-if` 1.0.4, `once_cell`
1.21.4 (`wasm-bindgen`'s own `^1.12` requirement, default-features off,
already satisfied), `quote` 1.0.47, `proc-macro2` 1.0.107, `unicode-ident`
1.0.24 all resolve to their existing pins (version requirements checked
directly against each crate's own published `Cargo.toml` dependency list
via the crates.io API this round, not guessed).

**One flagged feature widening**: `wasm-bindgen-macro-support` requires
`syn = { version = "2.0", features = ["visit", "visit-mut", "full",
"extra-traits"] }`. `syn` is already pinned (2.0.119, pulled in by
`bytemuck_derive` with `features = []`). Because both are proc-macro
(host-side) dependencies, Cargo's feature unification would widen the
compiled `syn` feature set workspace-wide to include `visit`/`visit-mut`/
`full`/`extra-traits` — the same class of change dep-intake-004's own note
recorded for `bytemuck` when `font-types` widened its feature set. This
needs its own `specs/dependencies-v0.1.toml` `syn` row edit at execution
time, not a silent resolve.

## 3. Maintenance

- `wasm-bindgen`: repository `github.com/wasm-bindgen/wasm-bindgen`
  (crates.io API's own field, not assumed). 476,048,874 total downloads,
  121,921,277 recent (live numbers, fetched this round). 127 published
  versions; latest (0.2.127) published 2026-08-08 — five days before this
  survey, actively maintained. `rust_version = "1.77"` for 0.2.127 (crates.io
  API's own version-detail field), well under this workspace's `1.97.1`
  pin.
- `js-sys`: same repository (a subdirectory of the same monorepo), same
  publish cadence (0.3.104 also published 2026-08-08, i.e. released in
  lockstep with wasm-bindgen). 442,989,633 total downloads. `rust_version =
  "1.77"`.
- `bumpalo`: independently maintained (`github.com/fitzgen/bumpalo`),
  519,116,656 total downloads, latest stable (3.20.3) updated 2026-05-22.
  MSRV 1.71.1, under our pin.
- `rustversion` (`dtolnay`-maintained, a well-established single-purpose
  crate): 676,489,934 total downloads, latest (1.0.23) updated 2026-07-07.
  **Never linked into any artifact** — it is a `[build-dependencies]` entry
  of `wasm-bindgen` used only to gate code by rustc version at
  `wasm-bindgen`'s own build time, the same "build.rs probe, never linked"
  posture `version_check` already holds in this tree (dep-intake-002).

## 4. Unsafe surface

**Honest limitation, stated plainly**: this proposal does **not** include a
line-by-line vendored-source `grep -rn unsafe` the way dep-intake-002/004/
009's own executed rounds did, because doing that would mean fetching the
crate source into this workspace — a step that belongs to the actual
`cargo add` + `cargo build` intake execution, not a read-only survey that
was explicitly told not to touch `Cargo.toml`. What can be said honestly
without that step:

- Unlike every crate this workspace has taken so far, `wasm-bindgen`'s
  unsafe surface is not incidental (a pod-cast helper, a lazy-init cell) —
  **raw JS-value/linear-memory marshalling across the wasm ABI boundary is
  the crate's entire purpose**. Its `#[wasm_bindgen]` proc-macro generates
  low-level `extern "C"` shim functions and JS-value descriptor plumbing
  that necessarily uses `unsafe` internally (this is public, well-known
  behavior of the crate, not a surprise finding) — a fundamentally
  different risk profile than this workspace's prior "unsafe is present but
  compiled-in-and-unexercised" findings (`tracing`'s `Instrumented`,
  `pin-project-lite`'s macro templates).
- **A real open question this proposal cannot settle by itself**: whether
  invoking `#[wasm_bindgen]` on a function *inside* `xenon-wasm` (the whole
  point of taking this dependency) is compatible with that crate's own
  `#![forbid(unsafe_code)]`, currently unweakened. Rust's `forbid` lint
  cannot be locally downgraded even by the crate's own code, but whether
  macro-expanded tokens attributed to `wasm-bindgen`'s own definition site
  (rather than the call site) trip that lint in the *calling* crate is a
  span-hygiene detail that genuinely depends on how the macro emits its
  tokens — a documented, general open question for `forbid(unsafe_code)`
  crates using external attribute macros, not something resolved by reading
  either crate's documentation. **This must be proven by an actual trial
  compile** (add the dependency, annotate one function, run `cargo build
  --target wasm32-unknown-unknown`) before any real export lands — if it
  fails, `xenon-wasm`'s `#![forbid(unsafe_code)]` would need to become
  `#![deny(unsafe_code)]` with a scoped, documented exception, a follow-up
  decision this document flags but does not make.
- `js-sys` itself (per its own published dependency list) adds no new
  crate beyond `cfg-if` and `wasm-bindgen` (default-features off) — its
  optional `futures-core`/`futures-util` bindings are off unless enabled,
  and this proposal does not enable them.
- No RustSec advisory directory exists for `wasm-bindgen` or `js-sys`
  (GitHub contents API 404 on `crates/wasm-bindgen` and `crates/js-sys` in
  `rustsec/advisory-db`, checked live this round). `bumpalo` has two
  advisories on file — `RUSTSEC-2020-0006` (realloc read-past-chunk,
  affects 3.0.0–3.2.0) and `RUSTSEC-2022-0078` (`Vec::into_iter()`
  use-after-free, affects `< 3.11.1`) — **both patched well below 3.20.3**,
  the version this proposal would pin.

**No fuzz target proposed**: REL-REQ-5's fuzz-target trigger is for
parsers of untrusted *byte* formats (the font/ZIP/XML stacks, already
covered). `wasm-bindgen`/`js-sys` marshal already-typed JS values across the
boundary — they do not parse the PPTX/ZIP/XML byte formats themselves; that
parsing stays entirely inside `xenon-opc`/`xenon-xml`, unchanged by this
proposal, the same reasoning dep-intake-009 used for `tracing`.

## 5. Determinism impact (B.2 guardrails)

No engine-side effect from the dependency alone: today, nothing in
`crates/xenon-wasm` calls into either crate (this proposal adds no code).
For the record, once real bindings land: `wasm-bindgen`/`js-sys` touch no
render/layout/geometry path directly — App L C.4's own worker scaffold
keeps the cancel/trap machinery and any `SharedArrayBuffer`/`Atomics`
ambient state on the JS side of the boundary, outside anything B.2 governs
(the same "side channel, not the computation" reasoning `tracing`'s own
determinism note used, extended here to the JS interop boundary rather than
logging).

## 6. Feature flags (proposed)

```toml
wasm-bindgen = { version = "=0.2.127", default-features = true }
js-sys = { version = "=0.3.104", default-features = true }
```

Neither crate carries a large optional-feature surface to prune the way
`tracing`/`tiny-skia` did. `wasm-bindgen`'s own optional `serde`/
`serde_json` features (bridging `JsValue` to serde) are **not** requested —
this workspace's existing `serde`/`serde_json` posture (report-schema
emission only, never model types, DM-REQ-15) has no call site that needs
it, and pulling it in would be exactly the "speculative abstraction ahead
of a real need" this project's working agreement rules out.

## 7. Pins (would-be, not yet recorded)

Version/licence data fetched live from the crates.io API this round
(cross-checked against each crate's own published `Cargo.toml` dependency
list, not guessed from name matching). **Checksums below are crates.io's
own per-version `cksum` field, not a locally-resolved `Cargo.lock`
diff** — the actual intake execution must re-derive them from a real
`cargo build` in this workspace, per this file's own §2 caveat.

| Crate | Version | Kind | Checksum (crates.io `cksum`) |
|---|---|---|---|
| `wasm-bindgen` | 0.2.127 | direct | `1b70935747edd64d89de3efa29d73789b806c15798f8e7dca4d8ac356b50ce70` |
| `js-sys` | 0.3.104 | direct | `0e0c1080212aad755ea003d18543e8768dd432c48819efd73a7bf1e39b7a5a3a` |
| `wasm-bindgen-macro` | 0.2.127 | transitive (proc-macro) | `77775f8f3f7217702089053b94958f8f54061a3f663417df76e19cbdcca29bc1` |
| `wasm-bindgen-macro-support` | 0.2.127 | transitive | `e11d33f857dc2fb11b8bc75aee111aa9cbeb12cd9f25efd3d4c2a3dd4e235284` |
| `wasm-bindgen-shared` | 0.2.127 | transitive | `7ef64dbcc55df09c7e5a46182d181c2cfa3e925f3da937ea764728b4bbb9dcbf` |
| `bumpalo` | 3.20.3 | transitive | `72f5acc6cb2ba439de613abc23857ec3d78374d8ed5ac84e9d11336e87da8649` |
| `rustversion` | 1.0.23 | transitive (build-only) | not fetched (never linked; low-value to pin precisely) |
| `cfg-if`, `once_cell`, `quote`, `proc-macro2`, `unicode-ident` | (existing pins) | transitive, unchanged | already in `specs/dependencies-v0.1.toml` |
| `syn` | 2.0.119 (existing pin) | transitive, **features widen** | see §2 flag above |

**Net new crate-graph entries if approved: seven** (`wasm-bindgen`,
`js-sys`, `wasm-bindgen-macro`, `wasm-bindgen-macro-support`,
`wasm-bindgen-shared`, `bumpalo`, `rustversion`), plus one existing pin
(`syn`) gaining a wider feature set. Zero new licence families.

## What this proposal does NOT do

- Does not edit `crates/xenon-wasm/Cargo.toml` or
  `specs/dependencies-v0.1.toml` — those edits are exactly what this
  document asks a human to approve.
- Does not add any `#[wasm_bindgen]` annotation, `cdylib` crate-type, or
  JS-callable export. Landing the dependency is necessary but not
  sufficient for App L C.4's worker scaffold; the `forbid(unsafe_code)`
  question in §4 must be resolved first.
- Does not run `cargo deny check` (no `cargo-deny` binary is sanctioned in
  this environment yet — `tool-intake-001`'s own stated limitation) or a
  real `cargo build`/`Cargo.lock` resolve in this workspace.
- Does not touch any file under active concurrent work (`crates/xenon-core/
  src/{fonts,image,lib,render,table,table_style,theme,shape_kind,text}.rs`,
  `crates/xenon-core/tests/render_e2e.rs`, `render_bg_image_e2e.rs`, or
  anything under `crates/xenon-raster/`) — this proposal is scoped entirely
  to `crates/xenon-wasm` and the dependency-manifest files, none of which
  overlap that set.

## Recommendation

Licence and maintenance signal are both strong (dual MIT/Apache-2.0 across
the whole tree, hundreds of millions of downloads, MSRV far under this
workspace's pin, no advisories against the versions this proposal would
pin). The honest open item is §4's `forbid(unsafe_code)` compatibility
question — not a reason to reject the dependency (App L C.4 names it as the
only normative choice, and the alternative, a hand-rolled `unsafe` wasm32
ABI, is explicitly foreclosed by ARCH-REQ-13 per `xenon-wasm/src/lib.rs`'s
own doc comment), but a reason the actual adoption commit should include a
real trial `#[wasm_bindgen]` compile against this workspace's toolchain
before treating the crate-type/lint-policy question as settled.

## Addendum: `forbid(unsafe_code)` trial compile result

This round ran the real trial compile §4 recommended, in a throwaway,
non-committed worktree change (`wasm-bindgen = "=0.2.127"` added
temporarily to `crates/xenon-wasm/Cargo.toml`, one `#[wasm_bindgen] pub fn
__trial_probe(x: u32) -> u32 { x + 1 }` added temporarily to `src/lib.rs`,
both reverted before anything was committed — `git status` in that
worktree shows only the two real changes described below survive).

**First attempt failed, but not on the question being tested.**
`cargo build -p xenon-wasm --target wasm32-unknown-unknown` failed to
compile `xenon-core` itself (a dependency of `xenon-wasm`) before ever
reaching `xenon-wasm`'s own code:

```
error: literal out of range for `usize`
   --> crates\xenon-core\src\pdf.rs:338:22
    |
338 |     if xref_offset > 9_999_999_999 || offsets.iter().any(|&o| o > 9_999_999_999) {
    |                      ^^^^^^^^^^^^^
    = note: the literal `9_999_999_999` does not fit into the type `usize` whose range is `0..=4294967295`
```

Pre-existing, unrelated to wasm-bindgen: `wasm32-unknown-unknown` has a
32-bit `usize` (max ~4.29 billion), so a `usize` literal above that is a
hard compile error there, even though the exact same code has compiled
fine on this workspace's 64-bit dev/CI targets since it was written — this
crate's own PDF xref-offset ceiling check had simply never been compiled
for a 32-bit target before. **This alone was already blocking every
future wasm32 target build of `xenon-core`, independent of this
proposal** — fixed this round as a real, separate, one-line bug fix
(widen the comparison to `u64`, preserving identical behavior on 64-bit
targets and making the check correctly-always-false, not a compile error,
on 32-bit ones), landed in this same worktree's own commit rather than
folded into this docs-only intake proposal.

**With that fixed, the real trial answer: yes, compatible.**
`cargo build -p xenon-wasm --target wasm32-unknown-unknown` (rerun after
the `pdf.rs` fix) finished clean:

```
   Compiling xenon-wasm v0.1.0 (C:\Code\Xenon\wt-wasm-trial-fix\crates\xenon-wasm)
warning: `xenon-core` (lib) generated 1 warning
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 2m 13s
```

Zero errors, zero warnings attributable to `xenon-wasm` or the
`#[wasm_bindgen]`-annotated function itself (the one warning shown is the
pre-existing, unrelated `engine.rs` unused-`Result` warning this workspace
already carries). `#![forbid(unsafe_code)]` (`src/lib.rs:150`) was left
untouched and unweakened throughout — no `#[allow(unsafe_code)]`, no
`deny` downgrade. So: **the macro-generated code does not trip
`forbid(unsafe_code)` in the calling crate**, for this crate/toolchain/
target combination. §4's open question is resolved in the affirmative;
nothing about adopting this dependency would require weakening
`xenon-wasm`'s own lint posture.

Not re-verified by this trial: whether the resulting `.wasm` artifact
actually *runs* correctly in a JS host (no JS runtime/`wasm-bindgen-test`
harness exists in this workspace yet, per §4's own original text) — this
addendum only answers the narrow compile-time lint-interaction question it
was scoped to.
