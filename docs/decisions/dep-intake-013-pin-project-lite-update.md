# Dependency intake 013 — pin-project-lite 0.2.17 to 0.2.19 (a version change)

Date: 2026-12-06. Process: the seven-point scoring of
`docs/dependency-intake.md`, applied to a version change of a crate that
is already pinned (ARCH-REQ-18: "No substitutions without an intake-scored
change request"). Approved by the owner on 2026-12-06, before the
lockfile was changed.

Numbers 011 and 012 in this directory are proposals that were not
adopted. 013 was unused on every branch of the repository when this was
written.

## Why

`pin-project-lite` 0.2.17 was withdrawn ("yanked") from crates.io by its
author. This project's dependency check refuses a yanked release
(`deny.toml`, `yanked = "deny"`; SPEC-02 names yanked versions among what
cargo-deny bans), and the first hosted run of that check (GitHub Actions
run 47585761254, 2026-12-06) failed on it:
`error[yanked]: detected yanked crate`, for `pin-project-lite 0.2.17`.
That run reported no advisory for the crate, only the yank.

What crates.io listed on 2026-12-06 (its versions API): 0.2.7 to 0.2.18,
twelve releases, all yanked; 0.2.19, created 2026-12-02, not yanked.

The reason, from the `CHANGELOG.md` inside the 0.2.19 package: 0.2.19
fixes four cases where the macro accepted input it should have refused.

1. `project_replace` and a `PinnedDrop` implementation in the same call.
   The changelog says this one allows the drop guarantee of `Pin` to be
   violated.
2. A handwritten `Drop` implementation when the `PinnedDrop`
   implementation is disabled by `cfg`.
3. A `PinnedDrop` implementation for a different type.
4. A trait name other than `Unpin` in `#[project(!Unpin)]`.

The changelog marks each release from 0.2.7 to 0.2.18 as yanked because
of a bug fixed in 0.2.19.

## What the crate is to this project

A transitive dependency and nothing more (dep-intake-009). By
`cargo metadata`, its only direct dependent is `tracing` 0.1.44, whose
only direct dependent is `xenon-core`. `tracing` asks for `0.2.9` or any
later 0.2 release, so 0.2.19 satisfies it without a change to `tracing`.
No Rust file of this repository names the crate or its macro.

`tracing` 0.1.44 calls the macro twice (`src/instrument.rs`, lines 236
and 254):

- `WithDispatch<T>`: no `PinnedDrop`, no `project_replace`.
- `Instrumented<T>`: `#[project = ...]`, `#[project_ref = ...]`, and
  `impl<T> PinnedDrop for Instrumented<T>`, with no attribute on it.

Neither call uses any of the four forms above. So nothing here was
relying on what 0.2.17 wrongly accepted, and the update is made because
the project does not build on a withdrawn release, not because a fault
was found in this project's use of it.

## The scoring

1. **Concern served.** Unchanged: `tracing`'s pin-projection helper for
   its future wrappers (dep-intake-009, section 1).
2. **Licence.** `Apache-2.0 OR MIT` (the `license` field of the 0.2.19
   package's `Cargo.toml`), as before. `LICENSE-APACHE` and `LICENSE-MIT`
   are byte for byte the files 0.2.17 carried. Both identifiers are
   already on `deny.toml`'s allow-list.
3. **Maintenance.** Same repository
   (`https://github.com/taiki-e/pin-project-lite`); the package records
   commit `84b4841c36fc562b54b8c4be8f31d741cf20dc83`. `rust-version` is
   1.37, as before, against this workspace's 1.97.1. The author found
   the fault, released the fix, and withdrew the affected releases.
4. **Unsafe surface.** The crate is one compiled file, `src/lib.rs`
   (1,770 lines in 0.2.17, 1,846 in 0.2.19; the difference is 137 lines
   added and 61 removed). Lines containing the string `unsafe`: 20
   before, 23 now. Of those, uses of the keyword itself:
   - 9 in both versions, the same ones: five `unsafe { }` blocks in the
     macro's templates, and two `unsafe fn` with one block each in the
     support module's two guard types;
   - 3 new: `unsafe trait GeneratedDrop<Marker>` and
     `unsafe impl GeneratedDrop<()> for ()` in the support module, and
     an `unsafe impl` of that trait in the `PinnedDrop` template. The
     trait has no methods; the three are a marker the macro uses to
     tell its own destructor from a handwritten one. 0.2.19 adds no
     `unsafe` block and no `unsafe fn`.

   The other 11 lines are documentation, lint names, and macro names
   that contain the word, the same 11 in both versions.

   The template's new `unsafe impl` is emitted only when the
   `PinnedDrop` implementation carries an attribute. `tracing`'s does
   not, so that line is not part of what `tracing` compiles to.

   The crate reads no untrusted bytes, so REL-REQ-5's fuzz-target rule
   does not apply, as at dep-intake-009.

   Advisories: on 2026-12-06 the RustSec advisory database had no
   directory for `pin-project-lite` (the same check dep-intake-009
   made, with the same result).
5. **Determinism.** Unchanged. The crate is `#![no_std]`, a declarative
   macro and a small support module; a search of `src/lib.rs` for hash
   collections, clocks, random numbers and environment reads finds
   none.
6. **Feature flags.** None to choose: the package has no `[features]`
   table and no `[dependencies]`, in either version. Its
   dev-dependencies changed (`rustversion` out, `build-context` in);
   cargo does not build a dependency's dev-dependencies. `build = false`
   in both versions: no build script.
7. **Pins.** `Cargo.lock` and `specs/dependencies-v0.1.toml`, in the
   commit that adds this note:
   - `pin-project-lite` `0.2.19`, checksum
     `f120c8d5021b34abd2f2ffd7ee96687cbcd6c54a3e68d86b6169f4a5cd480ffe`
     (was `0.2.17`,
     `a89322df9ebe1c1578d689c92318e070967d1042b512afbe49518723f4e6d5cd`).

   Nothing else in `Cargo.lock` changed: one entry, two lines.

## What changed in the source

Read in full, as the difference between the two unpacked packages.

- The `PinnedDrop` arm of the macro now also receives the name given to
  `project_replace`, and matches only when there is none. That is fix 1.
- What the macro writes for a `PinnedDrop` type is restructured. Beside
  the destructor it now writes a function that takes a pointer to the
  struct, and inside the destructor a closure that calls that function
  and is never run: the two exist to make the compiler check that the
  `PinnedDrop` implementation is for this type (fix 3). When the
  implementation carries attributes, the macro also writes the marker
  `unsafe impl` and a check that the type's destructor is the generated
  one (fix 2). The part of the destructor that runs is what it was: pin
  `self`, call the user's `drop` body once.
- The `!Unpin` arm matches the literal `Unpin` where it matched any
  identifier (fix 4).
- For a type without `PinnedDrop`, the check that the type has no `Drop`
  implementation now also covers unsized types (`?Sized`); the
  changelog lists a fix of that check under 0.2.18.
- The support module gains the marker trait, a helper type
  (`DetectDrop`, safe code) and a function with an empty body
  (`verify_drop`), and re-exports `Sized`.
- Documentation and comments.

The other differing files are the package's own tests, its changelog and
its manifest.

## What was downloaded

From crates.io, on 2026-12-06:

- the index entry, by `cargo update -p pin-project-lite --precise 0.2.19`;
- `pin-project-lite-0.2.19.crate`, 33,860 bytes; its SHA-256 is the
  checksum above;
- `libc-0.2.189.crate`, 851,502 bytes. This one was not intended:
  `cargo fetch --locked` fetches for every target platform, and `libc`
  is in the lockfile for platforms other than this machine's
  (`cpufeatures` depends on it there; its entry in
  `specs/dependencies-v0.1.toml` says so). It was already pinned, its
  SHA-256 is the lockfile's checksum, and nothing in the repository
  changed because of it.

## What was verified, and what was not

`cargo check -p tracing -p xenon-core --locked` passes with 0.2.19 on the
development machine (Windows). The commit that adds this note states the
result of the whole test suite and of every CI job's commands, run on
that machine in a clean checkout.

Not verified when this note was written: cargo-deny itself had not been
run on this lockfile. It is not installed on the development machine, so
the next hosted run was the test that the yank finding is gone.

Added 2026-12-06, after that run (GitHub Actions run 47705222723, `main`
at 4b1b96d, the commit that carries this update): cargo-deny 0.22.2
printed `advisories ok, bans ok, licenses ok, sources ok` for this
lockfile, so the yank finding is gone. The same run built the workspace
with 0.2.19 on Linux and ran its tests: 3,456 passed, none failed.

`docs/PROGRESS.md` is not updated: it is one of the files not to be
touched until the fidelity line is integrated (`docs/ENGINEERING.md`).
