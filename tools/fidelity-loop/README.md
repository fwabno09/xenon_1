# fidelity-loop: the measurement harness for the rendering loop

These are the scripts the fidelity work is scored and A/B-tested with. They used to live
in a session scratchpad and a temp cleanup wiped them twice, so they are kept here.

**The score** is `blur_abs`: the mean absolute difference between the engine's render and
PowerPoint's own export of the same slide, both blurred with a Gaussian of sigma 2 (lower is
better; the corpus total over 3,383 slides was 518.259 at `824d470`).

> The kernel must be `gaussian_filter(sigma=2.0, mode="nearest", truncate=3.0)` (a 13-tap
> kernel). scipy's default `truncate=4.0` scores the same tip 517.667 and silently re-bases
> the whole history. `fid2.py selftest` proves the kernel against a hand-rolled one.

## Setup

* Ground truth: `$XENON_ROOT/PPTX_PNG's/<deck>/slide<N>.png` (PowerPoint exports; default root `C:\Code\Xenon`).
* Decks: `$XENON_ROOT/Test_Examples/**` (override with `XENON_TEST_EXAMPLES`).
* Python 3 with `numpy`, `scipy`, `Pillow`, and `pymupdf` for the LibreOffice side.
* A build that was never rendered is not evidence: check a build is alive with
  `xenon render` (it prints `usage:`), not by its exit code.

## The loop

| script | what it does |
| --- | --- |
| `render_gt.py EXE OUT_DIR [workers]` | render every ground-truth point (about 90 s at 8 workers) |
| `score_all.py RENDER_DIR OUT.csv [workers]` | score a render directory into `name,blur` |
| `ab_fast.sh NAME BASE_DIR BASE_CSV` | release-build the checkout, render all points, byte-compare against the baseline renders, score only the changed ones and print the per-slide and corpus delta. Set `LOOP_DIR` (scratch) and `XENON_WT` (the checkout) |
| `ab_sel.py EXE OUT BASE_CSV SUBSTR...` | render and score only the slides whose name contains a substring |
| `side3.py`, `ba_montage.py`, `cmp_lo.py` | PowerPoint / engine / difference montages (before-after, and against LibreOffice) |
| `lo_run.py OUT [workers] [substr...]` | LibreOffice: deck to PDF, page to PNG at the ground truth's size, scored with the same metric (about 55 min for the corpus at 3 workers) |
| `lo_compare.py XENON.csv LO.csv [top_n]` | slide-by-slide standing against LibreOffice |
| `chart_stats.py CSV` | blur by family and deck |
| `merge_ab.py BASE.csv ABF.log OUT.csv` | fold an `ab_fast.sh` report into a baseline CSV (the next ticket's baseline) |
| `cmp_auto.py NAME ENGINE_DIR LO_DIR OUT.png`, `zoom3.py`, `zoomba.py` | auto-cropped PowerPoint / engine / LibreOffice / difference montages, and magnified crops (PowerPoint, engine, LibreOffice; PowerPoint, before, after) |
| `merge_runs_experiment.py OUT_DIR`, `render_alt.py EXE ALT_DIR OUT_DIR BASE_CSV` | what-if experiments on the decks themselves: write copies with adjacent same-format runs merged, render and score only those against a baseline (this is how cross-run kerning was sized before it was built) |
| `patchlib.py`, `fmt_mine.py`, `fmt_mine_crlf.py`, `clippy_mine.py` | line-ending-preserving source patches, and rustfmt / clippy output restricted to lines the branch changed (never run `cargo fmt --all`: the tree is not rustfmt-clean) |

Environment overrides: `XENON_ROOT`, `XENON_GT_ROOT`, `XENON_PPTX_DIR`, `XENON_TEST_EXAMPLES`,
`XENON_SOFFICE`, `XENON_WT`, `LOOP_DIR`.
