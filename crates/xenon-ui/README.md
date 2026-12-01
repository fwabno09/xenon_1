# xenon-ui — the GUI

The page a person sees and works in when they run `xenon-viewer`: its
markup, its styles and its script. Nothing else lives here.

## The rule this crate exists to hold

**The GUI is decoupled from the rest.** This crate has no dependencies —
not the engine, not the viewer, nothing third-party — so GUI code cannot
call engine code. At runtime the page reaches the engine in one way only:
same-origin `fetch` calls to the viewer's `/api/*` endpoints.

- `crates/xenon-core/tests/layer_check.rs` fails if this crate gains a
  workspace dependency, or if any crate other than `xenon-viewer` depends
  on it.
- `docs/decisions/arch-001-ui-crate.md` records the decision.

## Layout

```
page/
  head.html        the document head (and the invariants the page holds)
  css/*.css        styles, one file per area of the screen
  markup/*.html    markup, one file per area of the screen
  js/*.js          script, one file per feature
src/lib.rs         joins the files into `PAGE`, in the order listed there
```

`src/lib.rs` is the page's table of contents: `PAGE` is the files joined
in the order of its list, with the few tags that hold them together
written between them. There is no build step and no bundler.

## Working on the script

All the files under `page/js/` share one `<script>` element, so:

- a function declared in any file can be called from any other;
- a top-level `let` or `const` must appear (in the order of `src/lib.rs`)
  before the first top-level statement that reads it;
- one name, one function: `no_function_name_is_declared_twice_in_the_page`
  fails otherwise.

Keep files and functions small: `tools/check_code_size.py` fails for a file
over 1,000 lines or a function over 100 lines of code.

## What the page must never do

Stated at the top of `page/head.html` and pinned by tests:

- **VV-INV-1** — draw a slide. Every slide picture is an `<img>` of bytes
  the engine rendered; there is no `<canvas>` and no drawing code.
- **VV-INV-2** — load anything off this machine.
- **VV-INV-3** — change the verify report it was given.
