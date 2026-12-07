# Contributing to Xenon

Xenon is an Apache-2.0 project. This page walks a first contribution
through, in the order DEV-REQ-8 (`specs/spec21.tex`) asks for: build, run
the tests, what to read, the requirement-ID discipline, and the sign-off.

The specifications are the contract. Where code and a spec disagree, one
of them has a bug, and the change that fixes it says which.

## 1. Build

The toolchain is pinned in `rust-toolchain.toml` (Rust 1.97.1 with
`rustfmt` and `clippy`); `rustup` installs it the first time `cargo` runs
in the repository.

```
cargo build --release
```

On Windows the reference machine uses the `x86_64-pc-windows-gnu` host;
the comment in `rust-toolchain.toml` says why.

## 2. Run the tests

While working, run the tests of the crate you are changing:

```
cargo test -p xenon-viewer
```

Before you send a change, run all of them. `--no-fail-fast` keeps one
failing crate from hiding the others.

```
cargo test --workspace --no-fail-fast
```

Some end-to-end tests read sample presentations from a `Test_Examples/`
folder that is not part of this repository. Where the folder is absent
those tests print `SKIPPED` and pass, so a green run on a fresh clone does
not cover them.

The other checks a change has to pass:

```
python tools/check_fmt.py
python tools/check_clippy.py
python tools/check_code_size.py
```

The first two are `cargo fmt --check` and `cargo clippy --workspace
--all-targets -- -D warnings`, except that they leave out the files listed
in `tools/refactor/protected-files.txt`. Those files may not be touched
yet (`docs/ENGINEERING.md` says why), so neither check can ask for them to
be fixed; each run prints what it left out. The plain cargo commands
report those files as well. Do not format the whole workspace:
`python tools/refactor/fmt_safe.py <path prefix> ...` formats the Rust
files under the paths you give it and leaves the protected ones alone.

The scripts under `tools/` have tests of their own, and CI runs them too:

```
python -m unittest discover -s tools -p "test_*.py"
```

## 3. What to read first

1. `README.md`, then `docs/ENGINEERING.md`: how the crates are laid out
   and the rules a change has to keep.
2. `CLAUDE.md`, "Iron rules" and "Honesty rules": what counts as a bug
   even when the tests pass (the frozen error catalog, integer EMU with
   one rounding site, no unordered collection reaching an output, the
   crate layering, no number that was not measured here).
3. The specifications, in the order SPEC-00 gives a new engine
   contributor (`specs/spec00-index.tex`, "Reading paths by audience"):
   SPEC-00, SPEC-01, SPEC-03, Appendix K B.1 to B.5, the crate you will
   touch (the SPEC-02 map), that crate's spec and its Appendix K recipes,
   then SPEC-21 for the workflow. Keep Appendix B open while you write.

The `.tex` files under `specs/`, `appendix/` and `plan/` are the source of
truth. `Xenon-Specifications-and-Plan-v1.9.pdf` is a rendering of them and
can be older than they are.

## 4. Requirement IDs

Every normative statement in the suite has an id (`IO-REQ-7`, `VV-INV-1`,
...). `appendix/appB.tex` enumerates the requirements (`-REQ-`), one row
each; the invariants (`-INV-`) are stated in the specs and have no row
there.

- Never invent or renumber an id. To add one, edit `appendix/appB.tex`,
  regenerate `tools/registry.csv` and the rendered table with
  `python tools/gen_registry.py --write` and
  `python tools/gen_registry_table.py --write`, and commit the three
  together. CI runs both with `--check`. (For now all three files are on
  the protected list, so a new id has to wait for the integration that
  list is waiting for; `--write` refuses to change a protected file.)
- A change to what the engine does (anything under `crates/*/src/`) cites
  the ids it implements or amends in the pull request, and updates the
  spec text and the Appendix B rows in the same pull request (DEV-REQ-2).
  A change that alters no documented behaviour says `no-normative-change`
  instead. The CI job `pr-requirement-id` checks this; the pull request
  template explains the three ways to satisfy it. The job reads what is
  written under the description's `## Requirement IDs` heading and not
  what is inside an HTML comment, so the template GitHub fills in is
  refused until that line is filled in. It checks that an id has the
  right form, not that the id exists.
- Tests bind requirements by citing their ids in a doc comment or an
  adjacent comment. `tools/gen_test_matrix.py` derives
  `tools/test-matrix.csv` from those citations, and CI compares the
  checked-in file with a fresh run
  (`python tools/gen_test_matrix.py --check`). For now the checked-in
  file is on the protected list and out of date: CI reports that and
  does not fail on it, and the file is regenerated (`--write`) when it
  leaves the list.

## 5. Tests come with the change

- Red, then green: the fixture and the failing test exist before the fix
  (DEV-REQ-3). A new fixture gets its manifest and intent record under
  `corpus/`.
- Goldens are created or updated only with `UPDATE_GOLDENS=1`, looked at
  before they are committed, and never updated all at once. A pull request
  that changes goldens names the fixtures and the reason.
- A change to parser code brings a fuzz seed (DEV-REQ-3).
- A new dependency, or a different version of one already used, needs an
  intake record first: `docs/dependency-intake.md`.
- A finding the dependency check is told to overlook (an entry in
  `deny.toml`'s `ignore` list) needs a reason there and a record under
  `docs/decisions/`. `python tools/check_deny.py` checks both.

## 6. Sign your commits (DCO)

Contributions are accepted under the Developer Certificate of Origin 1.1,
with no contributor licence agreement: what you send in is licensed as the
project is, Apache-2.0 (DEV-REQ-9).

```
git commit -s
```

`-s` adds a `Signed-off-by: Your Name <you@example.com>` line. Its e-mail
address must be the commit author's. The CI job `dco-check`
(`tools/check_dco.py`) checks every non-merge commit of a pull request.

## 7. Pull requests and review

- Fill in `.github/PULL_REQUEST_TEMPLATE.md`; its sections are the review
  checklist.
- Parser code, the ABI and WASM boundary, determinism-relevant code
  (layout, scene) and the release pipeline need two approvals; everything
  else needs one (DEV-REQ-4).
- A change a user would notice adds a changelog fragment
  (`changelog/README.md`).
- A change that would alter a design decision, a spec invariant, a schema
  major version, or lower the coverage grid starts as an RFC, not as a
  pull request (DEV-REQ-7). Decision records live in `docs/decisions/`.

## 8. Issues

Use the templates: bug, fidelity gap, feature or coverage request. A
security problem is never filed as a public issue; `SECURITY.md` gives the
private channel.

## 9. A first contribution

Issues meant as a starting point carry the `good-first` label (the label
set is SPEC-21's, "Issue taxonomy"). They are chosen away from the parser
and from determinism-relevant code: the application and its page
(`crates/xenon-viewer`, `crates/xenon-ui`), command-line ergonomics,
fixtures, and documentation (DEV-REQ-8).
