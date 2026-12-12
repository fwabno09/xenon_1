# Engineering rules, and where the restructuring stands

This is the short version of how the code is kept maintainable. The
specifications (`specs/`, `appendix/`) say what the engine does; this page
says how the source is organised and which rules a change has to keep.

## The rules

| Rule | How it is held |
| --- | --- |
| No source file over **1,000 lines**; no function over **100 lines of code** | `python tools/check_code_size.py` (CI job `code-size`). Lines of code are counted as `clippy::too_many_lines` counts them. |
| The **GUI is decoupled** from everything else | The page lives in `crates/xenon-ui`, a crate with no dependencies. `crates/xenon-core/tests/layer_check.rs` fails if it gains one, or if anything but `xenon-viewer` depends on it. See `docs/decisions/arch-001-ui-crate.md`. |
| Crates only depend **downward** (opc ← model ← layout ← raster; core on top; cli, ffi, wasm, viewer are leaves) | `layer_check.rs` (ARCH-REQ-1/6). |
| One formatting, the default rustfmt | `python tools/check_fmt.py` (CI job `rust`): `cargo fmt --check`, leaving out the protected files (see "What CI leaves out until then"). |
| No `unsafe` outside `xenon-ffi`; no `unwrap`/`expect` in crate code; no unordered collections or wall clock in the engine | `[workspace.lints]` in `Cargo.toml`, `clippy.toml`, and `python tools/check_clippy.py` (CI job `rust`): clippy over every crate and target with a warning counted as a failure, leaving out the warnings inside protected files. |
| The build and every test are green at every commit | `cargo test --workspace --no-fail-fast` (CI job `rust`). |
| The requirement registry and the test matrix are generated, never edited by hand | `python tools/gen_registry.py --check`, `python tools/gen_registry_table.py --check`, `python tools/gen_test_matrix.py --check` (CI jobs `registry-freshness`, `test-matrix-freshness`). |
| A known finding about a dependency is accepted only in writing: with a reason, a record and, where one was set, an end | `python tools/check_deny.py` (CI job `cargo-deny`, before the tool itself): it reads `deny.toml`'s list of accepted advisories and withdrawn releases. See "One dependency finding is accepted until then". |
| The gates are tested themselves | `python -m unittest discover -s tools -p "test_*.py"` (CI job `tool-tests`). |
| The app never waits on a picture to make an edit | The server holds the engine only for edits and questions; every picture is a *job* (`Engine::render_job`, `lift_job`, `preview_job`) made under the lock and drawn outside it. See `crates/xenon-core/src/engine/jobs.rs`. |
| What the stage shows is the engine's pixels, also while a shape is dragged | The page has no drawing surface (`crates/xenon-ui/tests/invariants.rs`); a held shape is the engine's own picture of it, moved. See `docs/decisions/arch-002-live-drag.md`. |

### The code-size baseline is a ratchet

Files and functions that were already over a limit when the gate was
introduced are listed in `tools/code-size-baseline.txt`. That list only
ever gets shorter: an item on it may shrink but not grow, has to be taken
off once it is back within the limit, and nothing new may be added
(`--update-baseline` refuses unless `--allow-growth` is given, which is
for moves and reformatting, and is said in the commit that does it).

## How the code is laid out

```
crates/
  xenon-opc      the package container: ZIP, parts, relationships
  xenon-xml      hardened XML reading, raw trees
  xenon-model    the document model: lift, edit/ (one file per edit path),
                 emit/ (one file per splice path), loss (the loss detector)
  xenon-layout   text and shape layout
  xenon-raster   rasterising a laid-out slide
  xenon-verify   diagnostics over a document
  xenon-anim     the animation timeline
  xenon-core     the engine: engine/ (open, view, render, mutate_*, apply,
                 history, ...), transaction (the op set), and the resolvers
  xenon-cli      the command-line tool
  xenon-ffi      the C ABI          xenon-wasm   the WASM facade
  xenon-viewer   the application server: one module per responsibility
                 (launch, server, session, render, verify_job, files,
                 document, save, rename, themes) and its tests under
                 src/tests/
  xenon-ui       the GUI: page/ (head, css/, markup/, js/) joined into one
                 page at compile time; its own tests under tests/
tools/           gates and generators (each with its own test file)
```

## How a large file is split

Mechanically, and checkably:

1. Items are **moved, not retyped**: a script slices the original file
   and writes each item, with its comments, into the file it now belongs
   to. Afterwards every item (and method, and test) is looked up in the
   result; none may be missing.
2. The **compiler settles the rest**: an item another file now needs
   becomes `pub(super)`; each new file keeps the imports it uses and
   loses the ones reported unused; items that were `pub` or `pub(crate)`
   are re-exported from the parent, so paths from outside do not change.
3. Doc links the move left dangling are repointed.
4. The test names before and after are compared, and the suite is run.

A function is shortened the ordinary way -- by naming its steps -- and
then checked against the build before it wherever that is possible (the
same requests to the old and new server; the same texts through the old
and new grammar checker).

## What is left

`python tools/check_code_size.py --report` prints the live list. The work
is ordered by one constraint:

**The rendering work on the unmerged `fidelity/vertical-glyph-fit` line
changes 301 files.** A file that line also changed is not touched here --
not split, not reformatted, not one byte -- because a moved or
reformatted file can no longer be merged with the changes made to it
over there. Those files (the renderer, text layout, themes, fonts: 19 of
the files over 1,000 lines, 34 of the functions over 100, the 15 files
`cargo fmt --check` still lists and all 44 remaining clippy findings)
are done after the two lines are integrated. The list is
`tools/refactor/protected-files.txt`.

### What CI leaves out until then

CI (`.github/workflows/ci.yml`) runs on every push to `main` and on every
pull request. Three of its checks would fail on protected files alone,
which nothing here may fix. They read the list (through
`tools/protected_files.py`) and leave out exactly what is on it:

| Check | What it leaves out (measured on 2026-12-06) |
| --- | --- |
| `tools/check_fmt.py` | the 15 protected files rustfmt would change |
| `tools/check_clippy.py` | 44 warnings, all of them inside 11 protected files |
| `tools/gen_test_matrix.py --check` | the stored `tools/test-matrix.csv`, which is on the list itself and out of date: 118 lines stored, 322 generated |

Each run prints what it left out, and on GitHub also shows it as a notice
on the run's page, so a green run says what it did not check. Nothing
else is left out: a finding in any other file fails the job, and so does
an error (as opposed to a warning) in any file.

The registry checks leave nothing out. `appendix/appB.tex` and the two
files generated from it are on the list as well, so none of them changes
here and the three stay in step.

The exception ends with the list. As part of integrating the two lines:
empty `tools/refactor/protected-files.txt`, format the files, fix the
clippy findings, run `python tools/gen_test_matrix.py --write`, and
decide again about the text shaper (next section). From the commit that
empties the list the three checks hold for every file, with no change to
the workflow.

### One dependency finding is accepted until then

The `cargo-deny` job's first run on GitHub (2026-12-06) failed. One
finding was the project's own configuration and is changed. The other two
were about dependencies, and the owner decided both the same day:

- `pin-project-lite` 0.2.17, which `tracing` depends on, had been
  withdrawn from crates.io by its author. It was updated to 0.2.19
  (`docs/decisions/dep-intake-013-pin-project-lite-update.md`).
- `rustybuzz`, the text shaper, was declared unmaintained by its
  maintainer (RUSTSEC-2026-0206). No vulnerability is reported.
  Replacing it changes text layout, which lives in protected files, so
  the notice is accepted in `deny.toml` **until the integration, and no
  longer**.

`python tools/check_deny.py` holds that end. It runs in the `cargo-deny`
job before the tool and fails on the accepted advisory once the protected
list is empty. On every run it prints what `deny.toml` accepts, on GitHub
also as a notice, like the three checks above. The record is
`docs/decisions/tool-intake-001-cargo-deny.md`, "The first real run".

cargo-deny itself is not installed on the development machine, so what
the tool makes of a change shows only on GitHub. It passed there on the
first run after these changes (2026-12-06, the first run of CI on
`main`, in which every job passed). The workflow's header
(`.github/workflows/ci.yml`, STATUS) records what has been seen there,
and what has not.

### The rest

Everything else is being worked down, largest first: the remaining large
modules of `xenon-core` and `xenon-model`, the long functions (most of
them one large `match` or one long recording primitive), the large test
files, and two enums whose variants carry so much documentation that the
file holding each is over the limit by itself (`edit/error.rs`,
`loss/op_kind.rs`).

## The Windows preview

A download on the project's page is built by GitHub, by
`.github/workflows/preview.yml`, and by nothing else: SPEC-18 REL-REQ-1
allows no hand-built release. The records are
`docs/decisions/release-001-windows-preview-built-by-ci.md`, for the
installer `release-002-windows-preview-installer.md`, and for the
toolchain and the antivirus trial
`release-003-windows-preview-toolchain.md`; the workflow's header says
what each job does and what has been seen of it.

To make a preview of a commit that is on `main`:

1. Tag the commit `preview-YYYY-MM-DD` (a further one on the same day is
   `preview-YYYY-MM-DD.2`) and push the tag. Another name that begins
   with `preview-` fails the run.
2. The `preview` workflow runs for the tag. When its `package` and
   `tests` jobs are green, its `publish` job creates a pre-release under
   that tag, holding the installer, the zip, the SHA-256 of each and the
   SBOM. `package` is not green if Windows' antivirus, switched on for
   the purpose, reports the installed program: read that step's notice
   on the run's page before giving anybody the link.
3. Point the download link at the top of `README.md` at the new tag's
   installer (`tools/test_preview_zip.py` holds the link against the
   names the tools give).

A published preview is not replaced; a newer one gets a newer tag.

The steps are tools, each with its tests beside it
(`tools/test_preview_*.py`). All but two run on a Windows development
machine as well: the build needs Microsoft's build tools, which that
machine does not have, and the antivirus trial changes the antivirus'
settings and refuses to run anywhere but on a hosted runner.

| Tool | What it does |
| --- | --- |
| `tools/preview_build.py` | builds the program for `x86_64-pc-windows-msvc` with the builder's paths rewritten out of it and Microsoft's C runtime inside it; `--tests` runs the workspace's tests and `--sbom` writes the SBOM, with the same toolchain |
| `tools/preview_test_report.py` | when those tests fail, names the failed ones and what each printed on the run's own page, which GitHub shows to anybody (a job's log only to somebody signed in) |
| `tools/preview_notices.py` | collects the licence texts of the crates inside the program |
| `tools/preview_zip.py` | names the build after its git ref and puts the zip together |
| `tools/preview_check.py` | fails if the program needs a DLL that is not a part of Windows, or if a path of the builder is left in any file of the zip |
| `tools/preview_smoke.py` | unpacks the zip into an empty folder and starts what is inside, as a command and as a double-click does |
| `tools/preview_installer.py` | `compile` makes the installer from the zip's files with Inno Setup's compiler; `try` installs it for the account that runs it, starts what it installed, installs over it and removes it again (it refuses where Xenon is installed already) |
| `tools/preview_antivirus.ps1` | on a hosted runner only: switches Windows' antivirus on, shows with the standard test file that it reports at all, installs the installer as a downloaded file, starts Xenon from the Start menu and fails if the antivirus reports it or takes it away within three minutes |
| `tools/preview_icon.py` | draws `tools/preview-package/xenon.ico` from the tab icon's numbers; run by hand when the mark changes |

A zip or an installer made on a development machine is for trying the
recipe. It is not put on the page.
