# Tool intake 001 — cargo-deny (ARCH-REQ-9 / ARCH-REQ-17(b) licence gate)

Date: 2026-08-05. Process: this is a **tool** intake, not a dependency
intake — `docs/dependency-intake.md`'s own "Current baseline" section
already flags the distinction: *"`cargo deny` itself is a tool intake (a
cargo subcommand install) and is wired into CI only when sanctioned."*
Unlike every `dep-intake-*.md` note in this directory, `cargo-deny` is
never a compiled or linked dependency of any workspace crate — it does not
appear in any `Cargo.toml`, does not enter `Cargo.lock`, and ships nothing
into any release artifact. It is a standalone CI binary that inspects the
already-resolved dependency graph from the outside. The intake-scoring
checklist in `docs/dependency-intake.md` (concern/licence/maintenance/
unsafe-surface/determinism/features/pins) is written for *compiled*
dependencies and does not map cleanly onto a CI-only tool; this note uses
the parts that do apply and skips the ones that don't (unsafe surface,
determinism impact, feature-flag pins — none of these are meaningful for a
binary that never links into the engine).

## Trigger

SPEC-02's own ARCH-REQ-17 names, as CI gate (b): `cargo deny check licenses
bans advisories sources`. `.github/workflows/ci.yml`'s own header comment
has listed cargo-deny as "Deferred until their subjects exist... (no deps
yet)" since the CI skeleton was first written (round W1, before any
dependency intake). That premise is now false: eight dependency-intake
rounds (`dep-intake-001`..`dep-intake-008`) have landed eleven direct
crates.io dependencies plus their transitive trees, all recorded with
their SPDX licences in `specs/dependencies-v0.1.toml`. ARCH-REQ-9's licence
gate has had a real subject to check since intake 001 and has not been
checked by any automated tool since.

## Decision

**Accepted, with an honest scope limit stated up front:** this round lands
`deny.toml` (a complete, schema-correct-per-documentation configuration for
`cargo deny check licenses bans advisories sources`) and wires it into
`.github/workflows/ci.yml` via the standard `EmbarkStudios/cargo-deny-action`
GitHub Action. It does **not** install the `cargo-deny` binary locally or
run a real `cargo deny check` in this workspace — that would require a
crates.io (or GitHub Releases) network fetch of a new executable, and no
network sanction for that fetch has been granted this round (every prior
network use recorded in `docs/PROGRESS.md` and `docs/dependency-intake.md`
was an explicitly dated, explicitly scoped "sanctioned crates.io-only
window"; this round carries no such grant, and reaching for one on its own
authority — to install and run an arbitrary third-party binary — is exactly
the kind of unreviewed tool addition the intake discipline exists to
prevent). `curl` to `crates.io`/`static.crates.io` from this run's sandbox
in fact returned HTTP 403, consistent with no such window being open.

Given that constraint, the interim, network-free enforcement is
`crates/xenon-core/tests/license_gate.rs`: a plain `cargo test` that keeps
`deny.toml`'s `[licenses] allow` list in sync with every licence actually
recorded in `specs/dependencies-v0.1.toml`, in both directions (missing
entries and unused/over-broad entries), and checks `deny.toml`'s structural
shape (all four ARCH-REQ-17(b) sections present; `[bans] deny` names
`image` per the F2 amendment). This is real, currently-running, sabotage-
proven enforcement of the licence-gate *data* (the allow-list), not a
substitute for `cargo deny` itself running the real crate-graph traversal,
duplicate-version bans, RustSec advisory-database lookup, or unknown-source
detection that only the actual tool can do (deny.toml's `[advisories]`
`db-urls`/`ignore` and `[sources]` sections in particular have no local
Rust-level equivalent — RustSec advisory data is not vendored anywhere in
this repository).

## What is and isn't proven by this round

**Proven, by an actually-run `cargo test`:**
- `deny.toml`'s licence allow-list is neither missing an identifier any
  pinned dependency needs, nor carrying one nothing needs (both directions
  independently asserted, `license_gate.rs`).
- `deny.toml` has all four ARCH-REQ-17(b) sections and bans the `image`
  crate by name.
- The parser these checks run on reads every documented licence-expression
  shape in the real manifest correctly (single identifier, `OR`-joined,
  mixed `OR`/`AND`, and the legacy slash-separated form `version_check`
  0.9.5 actually carries), and is not fooled by a manifest amended in place
  (a later `[[dependency]]` block correcting an earlier one).

**Not proven, and stated so rather than implied:**
- That `deny.toml`'s TOML is accepted by a real `cargo-deny` binary without
  syntax errors. The config is written from the documented `cargo-deny`
  schema (v2 `[licenses]`/`[advisories]` sections, `[bans]` `skip`/`deny`
  entries, `[sources]` registry allow-list) but has not been fed to the
  actual tool in this repository.
- The RustSec advisory-database check, the duplicate-major-version bans
  check beyond the one hand-coded `skip` entry this note already knows
  about, or the unknown-source/unknown-git checks — none of these have a
  Rust-level stand-in here; they require the real binary.
- CI has never run at all in this repository (`docs/PROGRESS.md`'s
  standing note, unchanged by this round) — the `cargo-deny-action` job
  added to `ci.yml` is, like the rest of that file, unverified against a
  real runner.

A future round with an actual sanctioned tool-install window should:
install `cargo-deny` locally, run `cargo deny check licenses bans
advisories sources` against this exact `deny.toml` and the current
`Cargo.lock`, fix whatever schema or policy mismatches the real tool finds
(this note's honest expectation is that there will be some — hand-written
config against undelegated documentation memory, never executed, is a
plausible source of small schema drift), and update this note's "Not
proven" list to move the newly-verified items into "Proven."

## What landed

- `deny.toml` (workspace root): `[licenses]` allow-list built directly from
  every SPDX identifier appearing in `specs/dependencies-v0.1.toml` as of
  this commit (`MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `Zlib`,
  `0BSD`, `Unlicense`, `Unicode-3.0`); `[bans]` denies `image` by name (F2
  amendment) and records the one known, accepted `miniz_oxide` duplicate-
  version pair as a `skip` entry; `[advisories]`/`[sources]` sections
  present with conservative defaults (`yanked = "deny"`,
  `unknown-registry`/`unknown-git = "deny"`, crates.io as the only allowed
  registry).
- `crates/xenon-core/tests/license_gate.rs`: 6 tests (3 substantive
  assertions + 3 parser self-tests), all currently green.
- `.github/workflows/ci.yml`: new `cargo-deny` job running
  `EmbarkStudios/cargo-deny-action@v2` against this `deny.toml`; the file's
  own header comment (which previously listed cargo-deny as "deferred...
  no deps yet") updated to reflect that the premise no longer holds and to
  point at this note.
- `docs/dependency-intake.md`: a new dated status note recording this
  round, in the same style as the eight `dep-intake-*` rounds' own notes.

## Tests

`crates/xenon-core/tests/license_gate.rs`, `cargo test -p xenon-core --test
license_gate`:

1. `deny_toml_allow_list_covers_every_pinned_dependency_license` — every
   licence token any `[[dependency]]` record in
   `specs/dependencies-v0.1.toml` carries is in `deny.toml`'s allow-list.
2. `deny_toml_allow_list_has_no_unused_entries` — the reverse direction,
   plus a duplicate-entry structural check.
3. `deny_toml_has_all_four_arch_req_17b_sections_and_bans_image` —
   structural presence of `[licenses]`/`[bans]`/`[advisories]`/`[sources]`,
   and the `image`-crate ban.
4. `split_license_expr_handles_every_shape_in_the_real_manifest` — parser
   self-test over every licence-expression shape actually present in the
   manifest.
5. `parse_dependency_manifest_reads_every_block_including_amended_duplicates`
   — parser self-test proving an in-place manifest amendment (a later
   `[[dependency]]` block for a name that appeared earlier) is read fresh,
   not cached or merged with the stale value; a second, independent parse
   call over different text reflects only that text.
6. `parse_dependency_manifest_fails_closed_on_missing_license` —
   `#[should_panic]`, a malformed record (missing `license`) panics rather
   than being silently skipped.

**Red-then-green, genuinely run (sabotage-then-revert):** temporarily
removed `"BSD-3-Clause"` (tiny-skia's/tiny-skia-path's licence) from
`deny.toml`'s allow-list and reran the suite —
`deny_toml_allow_list_covers_every_pinned_dependency_license` failed, its
`missing` list naming `tiny-skia needs "BSD-3-Clause" (BSD-3-Clause)` and
`tiny-skia-path needs "BSD-3-Clause" (BSD-3-Clause)` exactly, all six other
tests staying green (the failure is specific to the removed entry, not a
broad breakage). Separately, temporarily added an unused
`"GPL-3.0-only"` entry to the allow-list and reran — this time
`deny_toml_allow_list_has_no_unused_entries` failed, naming
`["GPL-3.0-only"]` exactly, again with every other test green. Both
sabotage edits reverted to the exact original file content
(`sha256sum deny.toml` before the first sabotage, after the second revert:
identical), full suite reconfirmed green.

## Verification

See the commit message / `PROGRESS.md`-style entry for this round's literal
`cargo test --workspace`, `cargo fmt --check`, and
`cargo clippy --workspace --all-targets -- -D warnings` output counts —
recorded once, not duplicated here to avoid the two ever drifting apart.

## Consequences retired / still open

- Retired: "no cargo-deny licence/advisory/source gate exists anywhere"
  (ARCH-REQ-9) is no longer true of the *configuration and CI wiring* —
  `deny.toml` exists, is exercised by a real test, and is wired into
  `ci.yml`. It remains true of the *tool itself actually running
  anywhere* — see "What is and isn't proven" above.
- Still open: the real `cargo-deny` binary install and first real run
  (needs a sanctioned network/tool-install window); the RustSec advisory
  database has no local presence at all; ARCH-REQ-15's feature-flag matrix
  and ARCH-REQ-12's panic-containment gates (the other two gaps this
  round's audit found) are untouched, left for separate, equally
  well-scoped rounds.

## The first real run (added 2026-12-06)

Everything above records the round that wrote `deny.toml` without the
tool. The tool has now run once: GitHub Actions run 47585761254 on
2026-12-06 (`EmbarkStudios/cargo-deny-action@v2`, the `master` line at
9c8944e, the job took 32 seconds). The job **failed**. Its last line:

```
advisories FAILED, bans FAILED, licenses ok, sources ok
```

The run's summary page lists three failed jobs under "Annotations" and
this one is not among them; the job page shows it failed.

What that run settles from "Not proven" above:

- A real `cargo-deny` read `deny.toml` and reported nothing about the file
  itself.
- `licenses ok` and `sources ok`: the allow-list and the registry rule,
  checked by the tool against the real dependency graph, held.

What it found:

1. **bans: the workspace's own path dependencies count as wildcards.**
   `wildcards = "deny"` reported every crate that depends on a sibling by
   path with no version requirement: nine crates, sixteen dependencies
   (`xenon-core` alone has seven). **Changed**: `allow-wildcard-paths =
   true`. By cargo-deny's documentation, with that setting path and git
   dependencies of private crates are no longer reported; every crate of
   this workspace is private (`publish = false`). By `cargo metadata` on
   `main`: all fifteen workspace crates have an empty `publish` list, and
   ten of them have path dependencies, eighteen in all. Run against the
   tool in the second run (below): `bans ok`.
2. **advisories: RUSTSEC-2026-0206, `rustybuzz` is unmaintained.**
   `rustybuzz` 0.20.1 is `xenon-layout`'s shaper (dep-intake-004). The
   advisory (reported 2026-07-11, issued 2026-07-12) is an information
   notice: the maintainer has said the crate will get no further fixes.
   It names no vulnerability and no patched version, and points to
   `harfrust` as the maintained alternative. **Accepted until the
   fidelity line is integrated** (below).
3. **advisories: `pin-project-lite` 0.2.17 is yanked.** It is in the tree
   only as a dependency of `tracing` 0.1.44 (dep-intake-009); no code of
   this workspace calls its macro. Its changelog says that 0.2.19
   (2026-12-02) fixes cases where the macro accepted input it should have
   rejected, one of which allows a drop guarantee to be violated, and
   marks releases 0.2.7 to 0.2.18 as yanked for that. crates.io lists
   0.2.19 as not yanked. **Updated to 0.2.19** (below).

Findings 2 and 3 are each a decision about a dependency, which this
project makes through an intake-scored change request (ARCH-REQ-18) and
an assessment by the owner (REL-REQ-10), not as a side effect of making
CI pass. So both were first left standing, with the job failing on them,
and put to the owner, who decided both on 2026-12-06.

### `pin-project-lite`: updated

The lockfile moved to 0.2.19. The scoring, the reading of the difference
between the two versions and the new pin are in
`docs/decisions/dep-intake-013-pin-project-lite-update.md`. Nothing is
ignored in `deny.toml` for it, and `yanked` stays at `"deny"`.

### RUSTSEC-2026-0206 (`rustybuzz`): accepted, with an end

The assessment (REL-REQ-10):

- **What it says.** The crate is unmaintained. The advisory's entry in
  the RustSec database (read 2026-12-06) has
  `informational = "unmaintained"` and an empty list of patched
  versions, and it is the only advisory on file for `rustybuzz`.
- **What it means here.** `rustybuzz` shapes text for `xenon-layout`, its
  only direct dependent, behind the `Shaper` seam of dep-intake-004. It
  is pinned by version and checksum, so what is built does not change.
  What the notice changes is what happens next: a fault found in 0.20.1
  from now on will not be fixed by its maintainer.
- **Why it is not replaced now.** A replacement shaper is a dependency
  intake of its own, and it changes text layout. The layout files are
  among those the unmerged fidelity line also changed, which this line
  does not touch until the two are integrated (`docs/ENGINEERING.md`,
  "What is left").
- **Decision.** Accept the notice until that integration, then decide
  again. `deny.toml` carries one `ignore` entry for this id, with the
  reason. cargo-deny still fails on any other advisory, a new one for
  `rustybuzz` included.

The end is enforced, not left to memory. `tools/check_deny.py` (a step
of the `cargo-deny` job, with its own tests in
`tools/test_check_deny.py`) fails on this entry once
`tools/refactor/protected-files.txt` is empty, and emptying that list is
part of integrating the two lines. The same gate requires every `ignore`
entry to have a reason and to be named by a file in this directory, and
prints each accepted finding on every run, on GitHub also as a notice on
the run's page.

The entry has no expiry date, though cargo-deny offers one: the
condition is the integration, not a day, and a date would turn the job
red with no change to the repository.

### What was still untested when these changes were made

`cargo-deny` is not installed on the development machine, so none of the
three changes had been run against the tool when it was made: not
`allow-wildcard-paths`, not the `ignore` entry, not the lockfile without
the yanked release. The next hosted run was their test, and it is
recorded below ("The second run"). `tools/check_deny.py` shows only that
`deny.toml` is valid TOML and keeps this project's own rules for it.

The run was of the `master` line. On `main`, before the update above, the
55 third-party packages in `Cargo.lock` were the same as there (name,
version, checksum); the update changed one of them. `deny.toml` was
byte-identical to that run's before the changes recorded here. The
workspace has two more crates than `master` (`xenon-ui`,
`xenon-viewer`), which declare their dependencies on siblings the same
way.

## The second run (added 2026-12-06)

GitHub Actions run 47705222723, the same day: a push to `main` at
4b1b96d. It is the first run of the tool on `main`, and the first with
the three changes above. The job **passed**, in 51 seconds.

`tools/check_deny.py` ran first and printed the one accepted advisory,
which the run's summary page shows as a notice. Then the action
(`EmbarkStudios/cargo-deny-action@v2`, which installed cargo-deny 0.22.2
and, from `rust-toolchain.toml`, Rust 1.97.1) ran
`check licenses bans advisories sources`, with `--all-features`, which
is the action's default, and printed one line:

```
advisories ok, bans ok, licenses ok, sources ok
```

cargo-deny printed nothing else: no error, and no warning at the action's
log level, which is `warn`. (The lines before it in the job's log are
rustup's, from the action installing the pinned toolchain into its
container. One of them begins `error:` and says that the toolchain
`rust-toolchain.toml` names is not installed; rustup installs it in the
lines that follow.)

What that settles, by the tool:

- **bans.** With `allow-wildcard-paths = true` the workspace's own path
  dependencies are not reported.
- **advisories, the yanked release.** With `pin-project-lite` at 0.2.19
  the tool reports no yanked release in `Cargo.lock`, and `yanked` is
  still `"deny"`.
- **advisories, RUSTSEC-2026-0206.** With the `ignore` entry the advisory
  does not fail the job. The tool's documentation says an `ignore` entry
  that matches nothing is reported as a warning; none was printed.
- **licenses, sources.** They passed, as in the first run.

What it does not settle:

- The advisory database changes daily. `advisories ok` says what the
  database held when the job ran (2026-12-06, 21:40 UTC); the job can
  turn red later with no change to this repository.
- `cargo-deny` is still not installed on the development machine. A
  change to `deny.toml` or to `Cargo.lock` meets the tool only on GitHub;
  before that, `tools/check_deny.py` and
  `crates/xenon-core/tests/license_gate.rs` are what check it.
- The decision about `rustybuzz` is open again when the fidelity line is
  integrated, as recorded above.
