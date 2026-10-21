# PowerPoint calibration harness

Research tooling, not part of the build. It generates small decks whose every text box is a
controlled experiment, exports them through PowerPoint's own COM exporter (the same pipeline that
produced `PPTX_PNG's`), and joins each exported line with this engine's *exact* baseline so a
rendering rule can be read off the pixels instead of guessed from the corpus. Windows only; needs
a licensed PowerPoint (`POWERPNT.EXE`).

What it established, and what is still open, is in `docs/PROGRESS.md` ("PowerPoint's text is
grid-fitted ...", "PowerPoint's own baseline rule ...", "a:lnSpc ..."). In short: PowerPoint's text
is hinted vertically (heights are whole rows) and its line positions are whole pixels:
`round(shape top + inset) + round(alpha*em + n*pitch*em)`, with the pitch exactly `1.2 s` em for a
percentage line spacing `s` and the first baseline `alpha(s)` as written out in
`crates/xenon-core/src/text.rs` (`first_baseline_ascent_at_spacing_pct1000`).

## Safety

`export_slides.ps1` starts a hidden PowerPoint instance, exports, quits, and **refuses to run if a
`POWERPNT` process already exists** -- it never drives or closes a session somebody is working in.
It only opens decks you point it at, read-only, without a window.

## Workflow

Run from a scratch copy of this directory; the scripts keep their data next to themselves.

```
python gen_first_line_decks.py   calib      # 9 typeface styles x 14 sizes x 24 sub-pixel phases
python gen_multi_line_decks.py   calib2     # 4-line boxes, line spacing 90/100/120%
python gen_anchored_decks.py     calib3     # anchor ctr / b, 1 and 3 lines
powershell -File export_slides.ps1 -DeckDir calib  -OutDir pp_calib  -Filter "calib_*.pptx"
powershell -File export_slides.ps1 -DeckDir calib2 -OutDir pp_calib2 -Filter "calib2_*.pptx"
powershell -File export_slides.ps1 -DeckDir calib3 -OutDir pp_calib3 -Filter "calib3_*.pptx"
set XENON_DUMP_EXE=path\to\xenon_with_baseline_dump.exe
python join_first_line.py    # -> calib_rows.csv
python join_multi_line.py    # -> calib2_rows.csv
python join_anchored.py      # -> calib3_rows.csv
```

The line-spacing sweep needs NO engine build: its boxes sit at known positions, so `Y0` is exact and
the joiner reads each line's baseline straight off the export.

```
python gen_line_spacing_decks.py lnspc core     # a:lnSpc 50-200%: Arial, Calibri, Times New Roman x 10 sizes
python gen_line_spacing_decks.py lnspc_x extra  # Courier New, Cambria, Verdana, Georgia, Tahoma, Segoe UI
python gen_line_spacing_decks.py lnspc_f fine   # 92-108%, and an explicit 100% against none
powershell -File export_slides.ps1 -DeckDir lnspc -OutDir pp_lnspc -Filter "lnspc_*.pptx"
python join_line_spacing.py lnspc pp_lnspc lnspc_rows.csv
python fit_line_spacing.py lnspc_rows.csv        # best (pitch, first baseline) per typeface and spacing
python fit_alpha_intervals.py lnspc_rows.csv     # the feasible first-baseline interval at pitch 1.2 s
```

Anchored text with line spacing (centre/bottom, 1 and 3 lines, 80/90/100/120%, no engine build either):

```
python gen_anchored_spacing_decks.py anch
powershell -File export_slides.ps1 -DeckDir anch -OutDir pp_anch -Filter "anch_*.pptx"
python join_anchored_spacing.py anch pp_anch anch_rows.csv
python fit_anchored.py anch_rows.csv             # block-height model x top rounding x ceil/round, hit rate per spacing
python fit_anchored_intervals.py anch_rows.csv   # feasible block heights per group, next to the candidates
```

Its boxes' heights step through a pixel and their tops through a third of one, so the block's exact top sweeps
every sub-pixel phase and the shape's own fractional top is observed too.

`fit_*` read each face's `usWinAscent`/`usWinDescent` from `C:\Windows\Fonts` to know `r`, the face's
own 100% ascent on the 1.2 em line box (analysis only; nothing of a font is copied). A model that
fits is one whose value lies in every (typeface, spacing) interval: cells are `round(Y0) +
round(alpha*em + n*pitch*em)`, so each one bounds `alpha` to a half-open interval and the answer is
their intersection -- empty means the model class is wrong, not noisy data.

The decks are built on the corpus's `gslides_002_text_heavy_4sl.pptx` package (override with
`XENON_CALIB_TEMPLATE`) with the slide set to 4:3 so an export is exactly 960 x 720.

The joiners need an engine build that prints each fresh baseline. In `paint_glyph_run`
(`xenon-raster/src/render.rs`), where `baseline_y` is computed for a line, add

```rust
eprintln!("BASELINE {} {} {:.5} {:.3} {:.5} 0 {} {}", run.line_index, run.sz_centipt, exact_local,
          quad.corners[0].1, quad.corners[0].1 + exact_local,
          run.font_bytes.map_or(0, |b| b.len()), u8::from(run.bold));
```

(`exact_local` is the baseline before any snapping; fields 3..5 are the exact local y, the shape's
whole-pixel top and the exact device y). Keep that build out of the tree: it is a measuring
instrument.

Each joiner reads PowerPoint's baseline row from the bottom edge of flat-bottomed stems (`H E I L`)
and writes one CSV row per measured line; the fits quoted in `docs/PROGRESS.md` are a few lines of
numpy over those CSVs (feasible-interval fits of `G = floor(Y0 + B)`, hypothesis tables for
`round(Y0) + round(a + n*p)`).

## The glyph-zone tables

`crates/xenon-core/src/glyph_zones.rs` is generated:

1. Copy `zone_probe.rs` to `crates/xenon-raster/examples/` and run it for every installed face:
   `zone_probe "C:/Windows/Fonts/calibri.ttf" csv > hinted_calibri.csv` (hinted heights, ppem
   6..=135) and `... ratios` (unhinted `H x l p` heights at 2048 ppem; multiply by 2048 for the
   `RATIOS` units in `gen_glyph_zones.py`).
2. `python gen_glyph_zones.py` (set `XENON_ZONES_OUT`), then `rustfmt` the result.

Faces measured: Calibri 6.27, Arial 7.06, Times New Roman 7.12, Courier New 6.95, Cambria 6.99
(the versions on the measurement machine). The fonts are read only to derive the numbers; nothing
of them is copied or shipped, and the engine reads no system font at run time.
