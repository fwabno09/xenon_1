# Dependency intake 009 — tracing (+ tracing-core, pin-project-lite), the
# SPEC-19 structured-logging facade

Date: 2026-08-05. Process: `docs/dependency-intake.md`'s own seven-point
intake-scoring checklist (ARCH-REQ-18/ARCH-REQ-9/REL-REQ-5). Network use
this round: **crates.io + the public RustSec advisory-db GitHub repository
(read-only content fetches)**, the same crates.io-only-plus-published-
advisory-lookup posture every prior round in this file has used.

> Amended 2026-12-06 by dep-intake-013
> (`docs/decisions/dep-intake-013-pin-project-lite-update.md`): the pinned
> `pin-project-lite` is now **0.2.19**. Its author withdrew 0.2.17 from
> crates.io. Everything below about `pin-project-lite` 0.2.17 (its
> licence, its count of `unsafe`, its checksum) is the record of what was
> measured on 2026-08-05 and is left as written; the current figures are
> in dep-intake-013. Nothing about `tracing` or `tracing-core` changed.

**Trigger:** SPEC-19 (Observability, Logging, Metrics & Debug Bundles),
specifically OBS-REQ-3 ("Log records are structured... levels
error/warn/info/debug/trace") and OBS-REQ-4 (per-operation trace ids). No
logging or tracing crate exists anywhere in this workspace today (grep-
confirmed against `Cargo.toml`/`Cargo.lock` before starting this intake).

## A gap, stated up front, plainly

Unlike most prior rounds in this file (unicode-bidi, unicode-linebreak,
unicode-script), this crate is **not** named anywhere in `docs/
dependency-intake.md`'s own "Intake-approved candidate set (B.1, v1.9)"
list (`zip · quick-xml · rustybuzz · unicode-bidi · unicode-linebreak ·
unicode-script · unicode-segmentation · icu4x slices · skrifa/read-fonts ·
tiny-skia · slotmap · indexmap · sha2 · thiserror · serde + serde_json`) —
no logging/tracing crate appears in that list at all, and no App K B.1 row
for "structured logging" was found either (App K's own tables are the
authoritative crate-manifest mapping every table-driven prior round in this
file cites, but are not reproduced as their own file under `specs/`; this
round's own scoring bullet 1 below records the gap rather than assuming a
row that was not actually found). This is the same posture dep-intake-008
(`zune-jpeg`) was in ("a genuinely new crate evaluated from scratch this
round"): `docs/dependency-intake.md`'s own scoring checklist's bullet 1
explicitly anticipates this ("which B.1 table row (**or new row + spec
amendment via the registry discipline**) this crate discharges") — this
intake is that "new row" case, not a pre-approved-candidate execution. A
registry-disciplined spec edit should add a "Logging" row to App K B.1
naming `tracing` explicitly; until then, this document is that row's
record.

## 1. Concern served

SPEC-19 OBS-REQ-3's structured NDJSON log schema and OBS-REQ-4's trace ids
— no existing row; a new one, as above. `xenon_core::obs` (this round's own
new module) is the sole consumer.

## 2. Licence

- **`tracing` 0.1.44**: `MIT` (crates.io API's own `license` field for this
  exact version, fetched directly — `{"license":"MIT", ...}`). MIT is
  Apache-2.0-compatible, the same standing this workspace's other
  single-licence crates (`unicode-linebreak`'s bare `Apache-2.0`) hold.
- **`tracing-core` 0.1.36** (mandatory dependency of `tracing`, resolved
  via `cargo build`'s own `Cargo.lock`, not guessed): `MIT` (same API
  fetch method).
- **`pin-project-lite` 0.2.17** (`tracing`'s other mandatory dependency):
  `Apache-2.0 OR MIT`.
- **`once_cell`** (pulled in only by `tracing-core`'s own `std` feature,
  which this intake enables): **already a pinned dependency of this
  workspace** since dep-intake-004 (`specs/dependencies-v0.1.toml`'s
  existing `once_cell 1.21.4` entry, `used_by = ["read-fonts"]`) —
  `tracing-core`'s own `^1.13.0` requirement resolves to the *same already-
  pinned 1.21.4*, confirmed by `cargo build`'s own `Cargo.lock` diff
  showing zero version change for this package. **Net new transitive
  crates from this whole intake: exactly two** (`tracing-core`,
  `pin-project-lite`) — `once_cell` gains a second `used_by` entry, not a
  new pin.

All four licences are Apache-2.0-compatible; no copyleft anywhere in the
tree this intake adds or touches.

## 3. Maintenance

- `tracing` is a `tokio-rs` project crate (`repository =
  "https://github.com/tokio-rs/tracing"`, confirmed from the crates.io API
  response, not assumed from the name) — the same organization that
  publishes `tokio` itself; a foundational, widely-depended-on crate in the
  Rust async/observability ecosystem (750,601,278 cumulative downloads,
  170,688,003 recent, per the crates.io API's own live numbers fetched this
  round — not estimated).
- `rust_version = "1.65.0"` (from the crates.io API's own version-detail
  response for 0.1.44), well under this workspace's `1.97.1` pin
  (`rust-toolchain.toml`).
- Release cadence: `tracing` 0.1.44 published 2025-12-18 (crates.io API's
  own `created_at`/`updated_at` timestamps) — actively maintained, not
  dormant; `num_versions: 46` total releases.
- `tracing-core` (same publisher, same repository) and `pin-project-lite`
  (a separate, also well-established `taiki-e`-maintained crate,
  169,684,249 cumulative downloads) are both mature, widely-used crates in
  their own right.

## 4. Unsafe surface

Grep-confirmed directly against the vendored `0.1.44`/`0.1.36`/`0.2.17`
source trees (`grep -rn unsafe src/`), **not** assumed from any crate's own
"safe" framing:

- **`tracing` 0.1.44**: 7 real `unsafe` keyword occurrences (direct
  line-by-line inspection, excluding a doc comment's own use of the word
  "unsafety" in prose, which the raw substring grep also matched): 5 in
  `instrument.rs`'s `Instrumented` future-wrapper (pin-projection casts
  feeding `Pin::map_unchecked`/`map_unchecked_mut`, plus the `into_inner`
  ManuallyDrop-based destructuring), 1 `unsafe impl Sync for
  PhantomNotSend` marker in `span.rs`, and 1 `str::from_utf8_unchecked` in
  `lib.rs`'s internal const-fn helper for raw-identifier (`r#foo`) field
  names, documented sound by its own inline `// SAFETY:` comment (bytes
  provably derived from an already-valid UTF-8 string with only ASCII
  `r#` removed). **This intake's own call sites never construct an
  `Instrumented` value or use a raw-identifier field name at all**
  (`crate::log_event!` only ever calls the bare `tracing::event!` macro on
  plain, synchronous code with ordinary field names — no `#[instrument]`,
  no `.instrument()`, no async spans) — this unsafe surface is compiled
  into the `tracing` crate's own artifact regardless, but is dead code
  from this workspace's own call graph.
- **`tracing-core` 0.1.36**: 33 total lines match the string `unsafe`
  (`grep -rn`); 28 are real `unsafe` keyword usages (`unsafe {`, `unsafe
  fn`, `unsafe impl`) by direct line-by-line inspection, the rest being
  comments/doc-text that merely mention the word. These fall into three
  groups: (a) the static callsite registry's atomic linked-list traversal
  (`callsite.rs`, `dispatcher.rs`) — the mechanism every `tracing::event!`
  macro invocation's `static __CALLSITE` participates in, genuinely
  exercised by this intake's own real call site; (b) a vendored `spin`-
  lock/`Once` fallback (`spin/mutex.rs`, `spin/once.rs`) used only on
  platforms without a working `std::sync::Once`/atomics-backed
  alternative — on this workspace's own `x86_64-pc-windows-gnu` target,
  `tracing-core`'s own `#[cfg]` gating selects the `std`-backed
  implementation instead (confirmed by reading `lazy.rs`'s own
  target-conditional `pub(crate) use` at the top of the file), so the
  vendored spinlock code is not the path actually compiled in for this
  workspace; (c) `Subscriber::downcast_raw`'s type-erasure support
  (`subscriber.rs`) — required by the trait `JsonLineSubscriber` in this
  round's own `xenon_core::obs` module implements, but this workspace's
  own implementation never itself calls unsafe code — it only satisfies a
  safe trait method with a default body the crate provides.
- **`pin-project-lite` 0.2.17**: 9 real `unsafe` keyword occurrences
  (`unsafe {`/`unsafe fn`, direct line-by-line inspection after excluding
  the crate's own `/*! ... */` top-of-file block doc comment, which
  accounts for most of the 20 raw grep hits and merely *discusses* safety
  in prose), all inside the `pin_project_lite::pin_project!` declarative
  macro's own expansion templates (pin-projection field-access casts, a
  `PinnedDrop` guard). This workspace's own code never invokes
  `pin_project!` at all — it is pulled
  in only because `tracing` itself uses it internally for the same
  `Instrumented` wrapper named above; the macro's *templates* are compiled
  into `tracing`'s own artifact regardless of whether anything outside
  `tracing` ever invokes the macro a second time.
- **`once_cell`**: already scored at dep-intake-004 (this round adds no
  new usage pattern — `tracing-core`'s own `std` feature uses `once_cell`'s
  ordinary safe `OnceCell`/`Lazy` API, the same kind of usage `read-fonts`
  already exercises).

**Net honest summary**: real `unsafe` code exists in all three newly-added
crates, but it clusters almost entirely around async/future instrumentation
(`Instrumented`, `pin_project!`) this intake's own call sites never
exercise, plus `tracing-core`'s own static-callsite-registry internals
(genuinely exercised, but a well-established, widely-audited mechanism —
`tracing` is used by `tokio` itself and a very large fraction of the async
Rust ecosystem, giving this specific code path far more real-world
execution history than a brand-new or niche crate would have).

**No fuzz target added this round**: `tracing`/`tracing-core`/
`pin-project-lite` parse no untrusted *byte* format (REL-REQ-5's fuzz-
target trigger is for parsers of untrusted input, e.g. the font/ZIP/XML
stacks) — they operate on already-validated Rust values the caller
constructs directly (a `&str`, a `u64`, ...), the same posture
`unicode-linebreak`/`unicode-bidi` were accepted under.

**RustSec advisories** (checked directly against the live
`rustsec/advisory-db` GitHub repository's own `crates/<name>/` directory
listing, not a stale local mirror):

- `tracing`: **one** advisory on file, `RUSTSEC-2023-0078` (a stack
  use-after-free in `tracing::instrument::Instrumented::into_inner`,
  affecting `>= 0.1.38, < 0.1.40`; patched `>= 0.1.40`). **This intake pins
  0.1.44, already inside the patched range** — and, independently, this
  intake's own call sites never call `into_inner` (or construct
  `Instrumented` at all, per §4 above), so this workspace is unaffected
  twice over (by version *and* by non-use).
- `tracing-core`: no advisory directory exists (confirmed: the GitHub
  contents API returns 404 for `crates/tracing-core`).
- `pin-project-lite`: no advisory directory exists (same 404 confirmation).
- `once_cell`: one pre-existing advisory, `RUSTSEC-2019-0017` (unsound
  panic-during-init path, affecting `>= 0.2.5, < 1.0.1`; patched
  `>= 1.0.1`) — already noted as not-applicable at dep-intake-004 time
  (this workspace pins `1.21.4`, far above the patched threshold);
  unchanged by this round.

## 5. Determinism impact (B.2 guardrails)

- No `HashMap`/`HashSet` reaching any output path — `tracing-core`'s own
  field/metadata machinery uses fixed-size arrays and a `Vec`-backed
  registry, not hash-based iteration order.
- No ambient time/RNG read by `tracing`/`tracing-core`/`pin-project-lite`
  themselves — **this workspace's own `xenon_core::obs::TraceId::
  new_random`/`wall_clock_now` are the only wall-clock/entropy reads this
  round introduces**, and both are scoped to the logging side channel by
  construction (see `xenon_core::obs`'s own module doc comment): OBS-REQ-3
  itself states logging "runs on a side channel fed by value snapshots,
  never interleaved with computation", so ambient time/entropy reaching a
  log line is the documented, intended behavior, not a determinism
  violation — no render/serialize/verify output path calls into `obs` at
  all in this round's own real call site (`xenon-cli`'s `render` command
  logs *around* the render call, never inside data that reaches the PNG
  bytes; proven end to end by
  `crates/xenon-cli/tests/obs_logging.rs::xenon_log_trace_does_not_change_the_rendered_png_bytes`,
  see this commit's own test suite).
- `tracing::event!`'s own dispatch is a pure function of its declared
  fields plus the currently-installed subscriber (a thread-local, set only
  by `xenon_core::obs::install_from_env`/`JsonLineSubscriber` construction
  in this workspace) — no global mutable state this workspace itself
  introduces beyond that single, intentional, opt-in thread-local.
- clippy's own `disallowed-methods` lint (`clippy.toml`, ARCH-REQ-11 ambient-
  input ban) *did* catch `SystemTime::now()` in this round's own
  `xenon_core::obs` module during development — resolved by a single,
  documented, centralized `#[allow(clippy::disallowed_methods)]` wrapper
  function (`wall_clock_now`) rather than suppressing the lint broadly,
  matching this workspace's own "visible, greppable opt-out" convention
  (the same one the root `Cargo.toml` already documents for
  `unwrap_used`/`expect_used` in tests). This is the one deliberate,
  reviewed exception the ARCH-REQ-11 ban itself anticipates: a log
  timestamp, by definition, needs real wall-clock time.

## 6. Feature flags

`tracing = { version = "=0.1.44", default-features = false, features =
["std"] }`. `tracing`'s own default feature set is `["std", "attributes"]`
— **this intake declines `attributes`** (which would pull in
`tracing-attributes`, a proc-macro crate depending on `syn`/`quote`/
`proc-macro2`, purely to support the `#[instrument]` attribute macro this
round's own call sites never use — `crate::log_event!` only ever expands to
the bare `tracing::event!` macro). The `log` feature (a bridge to the `log`
facade crate, already present in this tree transitively via `tiny-skia`/
`rustybuzz` per dep-intake-003/004's own entries, "no logger installed
anywhere in this workspace, so a no-op dependency at runtime") is also
declined — this workspace's logging now has a real installed subscriber
path (`xenon_core::obs`), but bridging the unrelated `log` facade's own
call sites into it is explicitly out of scope for this slice.

`tracing-core`'s own feature set is fixed by `tracing`'s `std = ["tracing-
core/std"]` forwarding — not independently configured by this workspace.
`pin-project-lite` has no `[features]` table at all (confirmed via its own
published `Cargo.toml`) — nothing to select.

## 7. Pins

Recorded in `specs/dependencies-v0.1.toml`'s three new `[[dependency]]`
entries (`tracing` direct; `tracing-core`/`pin-project-lite` transitive) —
exact versions + registry checksums obtained directly from this round's own
`cargo build`-generated `Cargo.lock`, not copied from crates.io's display
page:

- `tracing` `0.1.44`,
  checksum `63e71662fa4b2a2c3a26f570f037eb95bb1f85397f3cd8076caed2f026a6d100`
- `tracing-core` `0.1.36`,
  checksum `db97caf9d906fbde555dd62fa95ddba9eecfd14cb388e4f491a66d74cd5fb79a`
- `pin-project-lite` `0.2.17`,
  checksum `a89322df9ebe1c1578d689c92318e070967d1042b512afbe49518723f4e6d5cd`

`once_cell`'s existing `1.21.4` entry gains `xenon-core`'s `tracing`
dependency chain to its own `used_by` provenance note; its pin is
unchanged.

## What landed

- `xenon_core::obs` (new module, `crates/xenon-core/src/obs.rs`): OBS-REQ-3's
  NDJSON schema (`{ts, level, trace, op, stage, fields, engine}`, the v1.9
  EXPANSION's own worked-example key order), OBS-REQ-4's `TraceId`, the
  closed `FIELD_KEY_ALLOWLIST`/`STAGE_VOCABULARY` (SPEC-19's own "Stage
  tree" table, transcribed in full), `JsonLineSubscriber` (a minimal
  hand-written `tracing::Subscriber`), `install_from_env` (`XENON_LOG`
  support, CLI-REQ-9), and the `log_event!` macro every real call site in
  this workspace is required to go through (see the module's own doc
  comment for the full "what this slice does/does not land" account).
- One real call site: `xenon-cli`'s `render` command
  (`crates/xenon-cli/src/main.rs`) now installs a subscriber from
  `XENON_LOG` and logs one `op:"render", stage:"api.dispatch"` line per
  invocation.
- `crates/xenon-core/tests/obs_lint.rs`: the OBS-REQ-2 grep-lint (workspace
  source-text scan for the field-key allowlist, the stage vocabulary, and
  the "no raw `tracing::` outside `obs.rs`" chokepoint), plus red fixtures
  under `crates/xenon-core/tests/fixtures/obs_lint_red/`.
- `crates/xenon-cli/tests/obs_logging.rs`: real end-to-end proof through
  the actual `xenon` binary — `XENON_LOG` unset/unrecognized emits nothing;
  `XENON_LOG=info` emits exactly one content-free NDJSON line with the
  documented shape; `XENON_LOG=trace` does not change a single byte of the
  rendered PNG (OBS-REQ-3's own determinism clause).

## Not adopted this round, explicitly deferred

- The literal `feature = "obs"` Cargo feature gate OBS-REQ-1's own text
  names — this slice compiles the facility unconditionally and gates
  emission purely at runtime (see `xenon_core::obs`'s own module doc
  comment for the full honest accounting of this gap).
- `debug`/`trace` levels being compiled out of release builds.
- Target-scoped `XENON_LOG` filtering (`xenon_core=debug,...`-style
  directives) — only a bare global level name is supported this round.
- Metrics (OBS-REQ-5), render trace (OBS-REQ-6), debug bundles
  (OBS-REQ-7/8), and the entire hosted-service surface (OBS-REQ-9) —
  SPEC-19 is large; this is its first vertical sliver.
- Wiring logging into any stage besides the one CLI call site above (the
  `open.*`/`layout.*`/`raster.*`/... stages in `STAGE_VOCABULARY` have no
  real call site yet — the vocabulary is transcribed in full so the next
  slice's own lint needs no changes when one is added).
- `tracing-attributes`/`#[instrument]`, the `log` facade bridge — both
  explicitly declined this round (§6).

## Consequences retired / still open

- This workspace now has a real, minimal, in-tree-verified structured-
  logging facade satisfying OBS-REQ-3/4's schema and trace-id
  requirements, with a real enforced OBS-REQ-2 content-free lint.
- A registry-disciplined spec edit should add a "Logging" row to App K
  B.1 naming `tracing` (the gap this intake's own opening section
  records); until then, this document is that row's record, the same
  posture dep-intake-005's own "promoted from transitive" note and
  dep-intake-008's "genuinely new crate evaluated from scratch" note both
  already established as acceptable when the candidate-set list itself
  needs to catch up to real, spec-driven implementation work.
- Still open, unaffected by this round: everything listed under "Not
  adopted this round" above; the wider SPEC-19 surface (metrics, render
  trace, debug bundles, hosted observability) remains entirely
  unimplemented.
