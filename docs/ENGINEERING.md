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
| One formatting, the default rustfmt | `cargo fmt --check` (see "What is left" for the files that do not pass yet, and why). |
| No `unsafe` outside `xenon-ffi`; no `unwrap`/`expect` in crate code; no unordered collections or wall clock in the engine | `[workspace.lints]` in `Cargo.toml`, `clippy.toml`. |
| The build and every test are green at every commit | `cargo test --workspace --no-fail-fast`. |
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
                 (server, session, render, verify_job, files, document,
                 save, rename, themes) and its tests under src/tests/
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

Everything else is being worked down, largest first: the remaining large
modules of `xenon-core` and `xenon-model`, the long functions (most of
them one large `match` or one long recording primitive), the large test
files, and two enums whose variants carry so much documentation that the
file holding each is over the limit by itself (`edit/error.rs`,
`loss/op_kind.rs`).
