# Xenon

Xenon is software for PowerPoint (`.pptx`) presentations: an app that
opens, shows and edits them, and the engine the app is built on. The app
runs on your own computer, in your web browser, and the presentations you
open are not sent anywhere.

**[Download Xenon for Windows](../../releases/download/preview-2026-12-12.2/Xenon-preview-2026-12-12.2-setup.exe)**
(a preview). Open the downloaded file and click "Install".

This is the second preview of 2026-12-12. The antivirus that comes with
Windows stopped the first one by mistake on some computers. This one is
built in another way, and before the link was put here its installer was
tried on ten of GitHub's Windows machines with that antivirus switched
on: none of them stopped it. Installing it replaces the first one.

![Xenon with a presentation open](docs/images/xenon-editor.png)

Xenon is at an early stage. A slide can look different from how
PowerPoint shows it, and some things PowerPoint can do are missing.

- **Trying it.** On Windows 10 or 11: download the installer with the
  link above, open it and click "Install". It installs Xenon for you
  alone, asks for no administrator's password, and starts Xenon in your
  web browser; afterwards Xenon is in your Start menu and on your
  desktop. To remove it, uninstall "Xenon (preview)" in the "Apps"
  settings of Windows. The installer carries no publisher's signature,
  so Windows may show "Windows protected your PC" (click "More info",
  then "Run anyway"), and an antivirus may object; if one does, do not
  switch it off, tell whoever sent you here. The preview is built from
  the source here by this repository's own workflow, and it is not an
  official release: [its page](../../releases/tag/preview-2026-12-12.2)
  names the commit it was built from, and also holds a zip of the same
  program for anyone who prefers not to install. There is no download
  for other systems. Building Xenon yourself needs a programmer's tools:
  see "Build, test, run" below.
- **Saying what you think.** Tell whoever sent you here what you did,
  what you expected, and what happened instead. You can also
  [open an issue](../../issues), which needs a free GitHub account. The
  forms there are written for programmers; the preview's `READ ME FIRST`
  file says what to enter where they ask for a version.

Xenon is open source, under the Apache License 2.0 (`LICENSE`).

The rest of this page is for people who work on the code.

---

A deterministic, headless, embeddable **.pptx** engine -- layout,
verification, rendering and editing -- written in Rust (Apache-2.0), with
a command-line tool and a local application built on it.

The specifications (`specs/`, `appendix/`, `plan/`; the rendered suite is
`Xenon-Specifications-and-Plan-v1.9.pdf`) are the contract: the code
follows them, not the other way round.

## What is in the box

| | |
| --- | --- |
| `xenon` (`crates/xenon-cli`) | the command-line tool: `open`, `inspect`, `verify`, `render`, `thumbnails`, `serialize`, `edit`, `timeline`, `schema`, `debug-bundle`, `repro` |
| `xenon-viewer` (`crates/xenon-viewer`, `crates/xenon-ui`) | the application: a loopback-only server over the engine and the page it serves -- open, edit, present and verify a presentation in a browser, on this machine only |
| the engine (`crates/xenon-core` and the crates under it) | open a package, read its model, lay out and render slides, verify, apply transactions, write it back |
| `crates/xenon-ffi`, `crates/xenon-wasm` | the C ABI and the WASM facade |

`docs/ENGINEERING.md` has the layout of the crates and the rules a change
has to keep.

## Build, test, run

The toolchain is pinned in `rust-toolchain.toml`.

```
cargo build --release
cargo test --workspace --no-fail-fast
```

```
target/release/xenon --help
target/release/xenon-viewer [FILE.pptx] [--port N] [--open]
```

`xenon-viewer` binds 127.0.0.1 only and loads nothing off this machine.
Started with no option at all, as a double-click starts it, it opens its
page in the default browser. With any option it does so only if `--open`
asks (`docs/decisions/arch-007-starting-as-an-application.md`).

## The checks a change has to pass

```
python tools/check_fmt.py
python tools/check_clippy.py
cargo test --workspace --no-fail-fast
python tools/check_code_size.py
```

The first two are `cargo fmt --check` and `cargo clippy --workspace
--all-targets -- -D warnings` with one exception: a listed set of files
that may not be touched yet is left out, and every run says what it left
out. `docs/ENGINEERING.md` says which files and why. The other jobs in CI
(`.github/workflows/ci.yml`) are described there, job by job.

## Where to read next

- `CLAUDE.md` -- the working rules for this repository (scope, the frozen
  surfaces, how goldens and fixtures are handled).
- `docs/ENGINEERING.md` -- how the source is organised, the size limits
  and how they are enforced, and what is still to do.
- `docs/decisions/` -- one record per decision: dependencies, fonts,
  media formats, architecture.
- `CONTRIBUTING.md` -- how to send a change: the tests, the requirement
  IDs, the sign-off.
- `SECURITY.md`, `LICENSE`, `NOTICE`.
