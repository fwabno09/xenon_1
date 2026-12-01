# arch-001 — The GUI lives in a crate of its own (`xenon-ui`)

Date: 2026-11-30. Requested by the repo owner ("make sure the GUI is
decoupled from the rest").

## 1. Why the decision matters

`xenon-viewer` held the whole GUI as one 12,161-line `ui.html`, compiled
into the same crate as the HTTP server, the session state and the file
handling, and the server's tests asserted on the page's source text. A
change to the page and a change to the server were therefore the same
crate, the same file set and the same test module. That makes the GUI
hard to read, hard to change safely, and impossible to hold apart from
the server by anything stronger than habit.

The engine was already separate (the page reaches it only over
`/api/*`), so this decision is about the remaining coupling: GUI source
versus server source.

## 2. Options

- **A. Leave it**: one `ui.html` inside `xenon-viewer`.
- **B. Same crate, own folder**: split the page into small files under
  `crates/xenon-viewer/ui/`, joined at compile time.
- **C. Own crate, no dependencies** (`xenon-ui`): the page's files and a
  `PAGE` constant; `xenon-viewer` depends on it.
- **D. Own crate, separate static files served one by one** (and, later,
  ES modules).

## 3. Pros and cons

| Option | Pros | Cons |
| --- | --- | --- |
| A | No work; nothing can break. | Every problem above stays. |
| B | Small files; no change to the crate map or the layer check. | The separation is a convention: server code and page files share a crate, so nothing stops either reaching into the other. |
| C | The separation is checked by the compiler and by `layer_check.rs`: a crate with no dependencies cannot call engine or server code. Page-only tests can live with the page. The served bytes can be kept identical, so the move itself carries no behaviour risk. | One more crate in the workspace; the crate set in `layer_check.rs` (and SPEC-02's table at its next revision) gains a row. |
| D | Per-file caching and clearer browser debugging; a path to ES modules. | Load order across files becomes a runtime concern (a top-level reference to a function in a later file fails), and there is no JavaScript test runner in the toolchain to catch it. Larger behaviour risk for the same structural gain. |

## 4. Evaluation criteria

1. Is the decoupling enforced, or only intended?
2. Risk of changing what the app does.
3. Cost against the dependency and crate-map rules (ARCH-REQ-1/6/18).
4. Does it leave later improvements open (API client module, ES modules)?

## 5. Recommendation

**C**, done in two verifiable steps: first cut the page into files whose
join is byte-for-byte the old `ui.html`; only then regroup or refactor.

## 6. Why

C is the only option where criterion 1 is met by construction, and its
first step meets criterion 2 exactly (the served page's SHA-256 is
unchanged: `a5e72a38…daac1b` before and after). It adds no third-party
dependency, so ARCH-REQ-18 is untouched. It does not close off D: the
files are already separate, and serving them one by one later changes
only `src/lib.rs` and the viewer's routes.

## 7. Risks and disadvantages

- The crate set grows by one, which SPEC-02's layout table does not yet
  list. `layer_check.rs` carries the new row and points here; the table
  should gain it at the next spec revision.
- All script files still share one global scope, so the split by itself
  does not give the script internal module boundaries. That is a later,
  separate step.
- Tests in `xenon-viewer` that pin page text still read the page (now
  through `xenon_ui::PAGE`) until they are moved; until then a page change
  can still fail a viewer test.

## 8. Status

Accepted (2026-11-30). Edge set: `xenon-viewer -> xenon-ui`; `xenon-ui`
has no edges.
