# tools/refactor -- the scripts behind the file splits

These are the scripts that split the large source files (see
`docs/ENGINEERING.md`, "How a large file is split"). They are migration
aids, kept here while `tools/code-size-baseline.txt` still has entries so
that the work can be continued; they go when that list is empty.

They change source files. Run them on a clean working tree, and commit or
discard what they did before running another.

| | |
| --- | --- |
| `rustsplit.py` | Parses a Rust file into its top-level items (each with its doc comments and attributes), on a comment- and string-masked copy, so text is only ever sliced. `python rustsplit.py FILE.rs` prints the outline. |
| `modsplit.py` | Splits one module file into itself plus submodule files from a *plan* (item or line range -> submodule), then runs `cargo check` in a loop and settles visibility (`pub(super)`), each file's imports, and the parent's re-exports from the compiler's own messages. Ends by checking that every item of the original is present. |
| `modsplit2.py` | The same, plus sharing out one large `impl T { .. }` among the submodules and moving an in-file `mod tests { .. }` to `<module>/tests/`. |
| `doclinks.py` | After a split: repoints the doc links the move left dangling, from rustdoc's own list of unresolved links. |
| `fmt_safe.py` | rustfmt, one file at a time on standard input, for every tracked Rust file **except** those in `protected-files.txt`. The matching check is `tools/check_fmt.py`. |
| `protected-files.txt` | The files the unmerged `fidelity/vertical-glyph-fit` line also changed (`git diff --name-only $(git merge-base HEAD fidelity/vertical-glyph-fit) fidelity/vertical-glyph-fit`). Nothing here may alter one of them until the two lines are integrated; regenerate or empty the list then. CI reads this list (through `tools/protected_files.py`): its format, clippy and test-matrix checks leave out exactly these files, so emptying the list is also what ends that exception (`docs/ENGINEERING.md`, "What CI leaves out until then"). |

## A plan

```python
import modsplit, doclinks

RANGES = {            # submodule -> line ranges of the original file;
    "types": [(482, 585), (2002, 2218)],   # an item belongs to the range
    "detect": [(2220, 3190)],              # its declaration starts in
}
DOCS = {"types": "//! What the detector reports.", "detect": "//! The detector."}

plan = modsplit.plan_from_ranges("crates/xenon-model/src/loss.rs", "xenon-model",
                                 RANGES, DOCS, "model_loss.rs")
s = modsplit.run(plan)        # split, settle against the compiler, verify
doclinks.fix_doc_links(s)     # repoint doc links
```

The first run saves the original under `.orig/` (ignored by git) and every
run starts again from it, so a plan can be adjusted and run again.

## What still has to be checked by hand

- the module documentation of the parent file is all still there
  (`grep -c '^//!'` before and after);
- the test names are the same set before and after, and the suite passes;
- `python tools/check_code_size.py` (moved functions keep their size
  under a new path: `--update-baseline --allow-growth`, and say so in the
  commit).
