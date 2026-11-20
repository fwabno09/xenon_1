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

Paragraph spacing (`a:spcBef` / `a:spcAft`, points and percent, alone and with `a:lnSpc`, one and two sizes; a
NEGATIVE result -- the engine's model was already exact, so nothing changed):

```
python gen_para_spacing_decks.py para uniform ; python gen_para_spacing_decks.py para_m mixed
powershell -File export_slides.ps1 -DeckDir para -OutDir pp_para -Filter "para_*.pptx"
python join_para_spacing.py para pp_para para_rows.csv   # (likewise para_m -> para_m_rows.csv)
python fit_para_spacing.py para_rows.csv                 # feasible (first baseline, pitch) per group vs the candidate readings
python fit_para_mixed.py para_m_rows.csv                 # the step between paragraphs of two sizes, spcBef/spcAft readings
```

Where does PowerPoint stop hinting, and what does it draw instead (no engine build either)?

```
python gen_hint_threshold_decks.py hint                  # "HEIL", 8 boxes per slide, 6 styles x 13 sizes 18-26 pt
XENON_HINT_SIZES=2200,2210,2220,2230,2240,2250 XENON_HINT_STYLES=arial_r,times_r,calibri_r python gen_hint_threshold_decks.py hint2
powershell -File export_slides.ps1 -DeckDir hint -OutDir pp_hint -Filter "hint_*.pptx"
python report_hint_threshold.py hint pp_hint             # whole-row baselines, stem heights, baseline fractions per size
python report_hint_threshold.py hint pp_hint --boxes times_r 2600   # per box: exact text top next to the stem's edges
```

Result: an em of 29.47 px (22.1 pt) is hinted (every baseline on a whole row, whole-pixel heights), one of 29.60 px
(22.2 pt) is not, in Arial, Times New Roman and Calibri alike. From there up the export's coverage comes in
quarter-pixel steps vertically (eighths across) and a stem's edges sit out at the quarter beyond the true ones;
the true baseline is the shape's exact top plus the text top plus `round(ascent)` and the bottom edge shown is that
taken UP to a quarter. `GlyphZones::HINTED_BELOW_PPEM`, `vertical_fit`'s natural heights and
`render::unhinted_baseline` are those findings.

Where does a line of text START horizontally, and where does each glyph go? (the export side needs no engine build; render the same
decks with `xenon render DECK.pptx --slide N --scale 1.0 -o OURS/xph_<key>/slide<N>.png`):

```
python gen_xphase_decks.py xph                         # "HEIL", 8 boxes whose left edge steps through a pixel in eighths
XENON_XPH_TEXT=llllllllll XENON_XPH_SIZES=10,12,14,18,24,32,44 XENON_XPH_STYLES=arial_r,calibri_r python gen_xphase_decks.py xph2
powershell -File export_slides.ps1 -DeckDir xph -OutDir pp_xph -Filter "xph_*.pptx"     # and xph2 -> pp_xph2
python report_xphase.py xph pp_xph OURS                # first-stem edge by phase, export vs ours
python report_xphase.py xph2 pp_xph2 OURS2 --run       # ten stems, one per glyph: left edges and the spacings between them
```

Result (`render::text_origin_x`, `render::glyph_offset_px`): the first glyph of a hinted line sits on a WHOLE pixel,
`round_half_up(exact shape left + line start on the master-unit grid)` (12 pt: 36, 267, 499, 730, 37, 268, 499, 730 for the eight
boxes), an unhinted one on the nearest eighth of the exact position (the export's coverage across is in eighths), and every glyph
after it a whole pixel on: `round_half_up(cumulative advance in master units / 6)`, never each advance rounded and summed (Arial
18 pt, 32 units: stems 5 6 5 5 6 5 5 6 5 apart; 24 pt, 43 units: 7 7 8 7 7 7 7 7 8; 32 pt, 57 units: 10 9 10 9 ...). The export has no
horizontal hinting: a stem sits at its exact left bearing from the whole-pixel origin.

Negative results, kept so they are not re-run: `gen_width_decks.py` + `report_widths.py` (string widths, kerning pairs, spaces: the
engine is within +-1.5 px of the export on strings up to 800 px, kerning agrees, nothing to change) and `gen_rect_edge_decks.py` +
`report_rect_edges.py` (the edges of a filled rectangle at a fractional position land on WHOLE pixels in the export, exactly where this
engine's whole-pixel quads put them: fills are not drawn from the exact quad).

Shape placement (positive, landed): `gen_shape_aa_decks.py` + `report_shape_aa.py` (64 shapes per kind on every eighth-pixel phase: an axis-aligned shape of any preset has its left/top rounded to the nearest pixel, a rect rotated 7.5 or 15 degrees is not snapped and sits at a constant (+0.094, +0.157) px from its exact geometry, curved/slanted axis-aligned shapes carry a further small offset after the snap), `gen_rot_offset_decks.py` + `report_rot_offset.py` (rect/ellipse/triangle/diamond at 5..85 degrees, 40/60 px: (+0.093, +0.156) at every angle) and `gen_rot_size_decks.py` + `report_rot_size.py` (fractional sizes and positions: no rounding of either; mass within 0.2% of the exact area). Rule: `xenon_raster::render::slanted_shape_quad`, (+3/32, +5/32) px on the exact quad of a shape rotated by anything but a multiple of 90 degrees. The three reports read this engine's render the same way (`xenon render deck.pptx --slide N --scale 1.0`).

Exact line spacing (`a:lnSpc/a:spcPts`) -- `python gen_line_spacing_decks.py lnx exact` writes spacings as NEGATIVE hundredths of a point
(meta spacing -2000 = 20 pt) and the same joiner reads them. Result: an exact line is the percentage of the 1.2 em box it is,
`S / (1.2 size)` (`text::exact_spacing_as_pct1000`), pitch `S`, first baseline where that percentage puts it (`0.75 S` past the type's own
box on every face and size), the step between two paragraphs through their boxes.

`a:normAutofit fontScale` (`gen_fontscale_decks.py`, `report_fontscale.py`): a NEGATIVE result -- over eight scales and eight base sizes in
Calibri and Arial the export's cap heights (hinted rows) and ink widths match this engine's, so the effective size, fractional ones
included, is right.

Outer shadows (`gen_shadow_decks.py`, `report_shadow_edges.py`; `XENON_SHADOW_RADII=... XENON_SHADOW_NAME=shadow2` for fractional radii):
the shadow is a Gaussian-blurred silhouette with sigma = blurRad / 3 (the edge fits to 0.002 at 4, 8, 16 and 24 px and at six fractional radii);
a shape with an outline casts the shadow of fill plus line.

Hyperlinks (`gen_hyperlink_decks.py`, `report_hyperlinks.py`): eight 44 pt bold boxes, each a hyperlink with a different mix of an empty or a real
relationship id, an authored fill, `u="none"` and the Office 2019 `hlinkClr val="tx"` extension (order matters in the XML: `a:latin` before
`a:hlinkClick`). Result: every link is the theme's `hlink` colour whatever fill it authors and is underlined even with `u="none"`; only the
extension lets the run's own colour through (`text::run_is_hyperlink`).

Underline, strikethrough, double and heavy underline (`gen_underline_decks.py`, `report_underline.py`, `fit_underline_model.py`,
`gdi_underline_metrics.ps1`): one slide per size, a plain "HI" box above boxes with each decoration and a tail of no-break spaces (so the stroke
is read where there is no glyph ink); `XENON_UL_PPEMS="8-80"` makes one slide per whole pixel em (size = em * 0.75 pt). Result: both strokes
are WHOLE rows -- the real face's `post`/OS/2 value scaled to the integer em and rounded half up, at least one row -- hung on the floor of the
baseline, with whole-pixel ends; PowerPoint's rows equal GDI's `otmsUnderscorePosition`/`Size` at all 150 (face, weight, em) points and the plain
model at all but Arial Bold (ems 15 and 24) and Courier New (11, and one row high over most of the bold). `GlyphZones::decoration` carries the
numbers. Not modelled: `dbl` and `heavy` (their rows are in the same report). Cambria's decks also show the engine's baseline one row low at hinted
sizes and its no-break space too wide (right ends up to 9 px long).

Kerning (`gen_width_decks.py` with `XENON_WID_KERN=none|0|1200|1400`, `XENON_WID_FACES="Arial,Verdana,..."`, `XENON_WID_SIZES`, `XENON_WID_STRINGS`;
`report_widths.py` reads the ink widths, the engine's kerned and unkerned widths come from two builds): PowerPoint kerns a run from the size its `kern`
names up (`kern="1200"`: from 12 pt, `"1400"`: from 14 pt, `"0"`: never) and, with `kern` absent in a document that defines no text style, exactly as
`kern="1200"` does -- for every face tried. A document that defines the style at the run's level (the master's title/body style of a placeholder,
the presentation's default text style of a text box) without a `kern` has none (`alterman_security`'s title placeholder is unkerned while a text box
is kerned: `gen_title_kern_probe.py` on the real package, letters and spaces alike). This is `ResolvedTextRun::kerning`.

Wrap thresholds (`gen_wrap_threshold_decks.py`, `report_wrap_threshold.py`; `XENON_WRAP_STRINGS`, `_SIZE`, `_STYLES`, `_RANGE`, `_COMPAT`, `_INS`, `_ALGN`,
`_WARP`): boxes whose widths step one master unit (1/6 px) around a string's advance width A, one line or wrapped per box, read as a threshold offset
from A. PowerPoint keeps the last word in a box one master unit wider than A in most cases (the engine, at A, is within 1-2 units of it either way);
an italic overhang, `compatLnSpc`, centred text, insets and `prstTxWarp` do not move it. It is what found the kerning rule: the one title that
wrapped in the export while the same run in a text box did not.

Italic outlines (`fit_italic_outlines.py`; the per-glyph alignment that found it lives with the A/B harness, not here): a bundled italic face
draws its glyphs off where the authored face's real italic does -- Liberation Sans Italic 24 thousandths of an em left of Arial Italic's (a pixel
at 28 pt on every glyph of an italic run), Cousine 66 left of Courier New's, Carlito and Caladea lean 4 and 3.4 degrees less than Calibri and
Cambria. The tool rasterises both faces of each pair at 1000 px to the em and compares the ink's x-centroid per glyph and per 1/50 em band; its rows
are `xenon_core::fonts::typeface_italic_correction`. Upright and bold agree to a few thousandths.

Margins (`gen_margin_decks.py`, `report_margins.py`): a line of 20 pt Calibri bold in a `wrap="none"` and a `wrap="square"` text box, aligned left / centre / right, under
`marL` 0 / 48 px, a hanging indent and a first-line indent. The engine matches the export to 0.4 px in every one of the 24 cells -- the margins of an ordinary text box are right
under both wrap modes -- which is what located the cooper_ title shift elsewhere: in the INHERITANCE of a placeholder's `marL` (the presentation's default text style leaked into it).

Line breaks inside an indented paragraph (`gen_br_indent_decks.py`, `pp_lines_batch.ps1`, `export_slides.ps1` with ABSOLUTE paths, `report_br_indent.py`): ten 300 px boxes holding "Alpha" `a:br` "Beta" `a:br` "Gamma" (and a long last segment that wraps) under a hanging indent, a first-line indent, a mark with no `@indent`, a hanging mark and no indent. PowerPoint starts every line after an `a:br` at `marL` -- no first-line indent, no mark advance -- and gives it the continuation box's room; the engine handed each segment the paragraph's first-line indent and budget (the line starts now agree to the pixel).

Table text widths (`gen_table_width_decks.py`, `report_table_widths.py`): single-column tables, one kerning-sensitive string per row, no fill and no borders, cell margins 0, the run's `kern`
1200 / absent / 0, at 10-20 pt in Arial and Calibri. Table text is kerned by the rule text boxes are: from the size `kern` names (12 pt by default); at 10 and 11 pt the export sets "AVATAR
WAVE" 5-7 px wider than a kerned line, from 12 pt it is kerned, `kern="0"` is plain at every size.

Line breaks (`gen_break_decks.py`, `report_breaks.py`): one box per character C holding "xx nnnnnnCnnnnnnnn" in a box one word wide (Calibri 20 pt, widths read from the installed face);
a break after C puts "xx nnnnnnC" on line 1, none leaves "xx" alone. Of 67 characters PowerPoint breaks after only the hyphen-minus, the en and em dashes and the soft hyphen (and at
spaces); the engine's UAX #14 also broke after `/ ! ? } |`, an ellipsis and U+2010, which `xenon_layout::linebreak::NO_BREAK_AFTER` now forbids.

Text shadows (`gen_text_shadow_decks.py`, `report_text_shadow.py`, `fit_text_shadow_law.py`): a bold black "I" per box, the run's `a:outerShdw`
stepped through blur, distance, direction and alpha, at one size per slide; box 0 is the unshadowed ink. The report fits the shadow of the stem as that
ink shifted by dx, blurred by a Gaussian of sigma and darkened by alpha (along a row through the stem and down a column through it), and the sweep
(`XENON_TSHADOW_SIZES`, `XENON_TSHADOW_SETTINGS`, `XENON_TSHADOW_FACE`, `_BOLD`, `_PLACE=sppr` for an effect on the shape) shows one thing: a run's
shadow distance and blur are not the authored EMU but `0.9847 * (size / 72 pt)^(2/3)` of them (about half at 28 pt, 1.38x at 120 pt), the same for every
face tried; a shadow on the SHAPE (a no-fill text box casting the glyphs') is unscaled and is `blurRad / 3` at every size. It is the law
`xenon_core::render::text_effect_scale_ppm` carries.

Text reflections (`gen_text_reflection_decks.py`, `report_text_reflection.py`): the same bold black "I" per box with a run's `a:reflection` (`trefl_a` the fade, `trefl_c` the
blur, `trefl_d` the distance and the pad past `endPos`, `trefl_b` the content: a descender, two lines, a bottom-anchored frame, the effect on the shape). PowerPoint mirrors EACH LINE
about its baseline (not the ink bottom: an "Ig" reflects like an "I"; two paragraphs reflect line by line) and fades the copy down a linear alpha ramp over `u = depth / (|sy| L)`
(`stA` up to `stPos`, `endA` at `endPos`, held beyond it), `L` being the baseline's distance below the top of the line box (`first_baseline_ascent_at_spacing_pct1000` x size at single spacing:
fitted 35.7 / 61.55 / 92.9 px at 28 / 48 / 72 pt Arial, rms 0.002 of alpha over six settings per size). The blur is the text-shadow law (sigma = a third of `blurRad` x
`text_effect_scale_ppm`); `dist` is NOT the shadow's: the gap is `dist x size in points x 11/192` (4.125 x `dist` at 72 pt, linear in the size over 2 to 16 pt of `dist`), the ramp then
starts at `gap (1 - |sy| / 2)` and ends at `gap + |sy| L`. A reflection on the SHAPE of a no-fill text box mirrors the whole box about its bottom edge instead (not modelled). Carried by
`xenon_core::render::run_reflection_paint` and `xenon_raster::render::paint_glyph_reflection`.

Ring WordArt (`gen_warp_decks.py OUT warp_cases_ring.json`, `report_warp_ring.py EXPORT_DIR warp_cases_ring.json`): `textRingInside` / `textRingOutside` frames holding a row of bold
`I` bars and `.` dots, over frame sizes, `adj` values and strings with and without leading / trailing spaces. The two guide paths are ONE ellipse (half-width `w / 2`, half-height
`r = adj h / 200000`) against the frame's top and against its bottom, so the line's band is `h - 2r` high (121 / 61 / 151 / 3 px of 300 at `adj` 60000 / 80000 / 50000 / 99000); the line is
spread round the perimeter BY ARC LENGTH (bars evenly spaced along the arc: not in angle, not in x), its first half on the far arc and its second half mirrored on the near one
(`textRingOutside` the other way round); "the line" is its ink from the first letter's left edge to the last letter's right edge, a leading or trailing space counting for its whole
advance. One thing has no rule: PowerPoint spreads the line over the whole perimeter or over 48/49 of it, each path on its own (`u_bottom / u_top` is one of 0.9799 / 1.0000 / 1.0207 --
700 x 300 leans one way, 700 x 301 not at all, 500 x 200 the other way), so the letters lean by up to 2% of the perimeter. The engine takes 48/49 on both paths (the commoner state, and the
one both rings of `lo_sd_tdf114848` slide 2 are in): `xenon_raster::backend::RingWarp`.

Gradient text fills (`gen_text_gradient_decks.py`, `report_text_gradient.py EXPORT_DIR tgrad_cases.txt`): bold capitals filled with a four-band STAIRCASE gradient (black, grey,
black, grey: two stops at each of 25 / 50 / 75 %), so each black/grey boundary inside a letter is a quarter of the gradient's box whatever curve the colours are blended along.
PowerPoint lays ONE gradient over the run's whole LINE: down, the line's own box (38.4 px quarters from the line's top at 96 pt Arial: 1.2 em, the baseline 0.9724 em below its
top; the same on the second line of a two-line box, behind a smaller run on the same line, under a descender, and at 150% line spacing, where the box stays the line's own);
across, from the line's pen origin to the end of its last advance, over every run of the line and with leading and trailing spaces counted. A line a WordArt warp bends is filled
in DEVICE space over the warped ink's bounding box: the bands stay straight while the letters wave. The blend is a shape's (two stops end to end ease on the erf S-curve, five
blend in plain sRGB). Carried by `xenon_core::render::run_text_gradient_paint` and `xenon_raster::backend::TextGradientPaint`. The same lab showed the engine's warped letters
overshooting their band: see the next entry.

WordArt line fit and guide paths (`gen_warp_decks.py OUT CASES.json` with `warp_cases_fit.json`, `warp_cases_bars.json` or `warp_cases_span.json`; export with
`export_slides.ps1 -SkipFailed`, because PowerPoint itself cannot save one of the bar slides -- sixteen bars under `textWave1` at `adj` 20000; `report_warp_fit.py EXPORT_DIR
CASES.json [--spans]`, `report_warp_bars.py EXPORT_DIR CASES.json`). Three decks, three questions.
*The fit* (`warp_cases_fit.json`: rows of H, I, T, L, J, A, with and without spaces, at 14 to 72 pt, `wrap` none and square, insets 0 to 48 px, one and two lines, three
alignments, Arial Bold and Arial Black): PowerPoint lays the line out as ordinary text at its AUTHORED size -- pens on whole pixels, unhinted outlines at the rounded em -- and
stretches the laid-out line's INK edge to edge over the shape's exact rectangle, across (first letter's left ink edge to last letter's right one, a leading or trailing space
counting for its advance) and down (the ink's top and bottom onto the band); insets, wrap mode and font size move nothing. Several lines share one scale, the widest line's ink
being the frame's width, a narrower one sitting by its alignment.
*The guide paths* (`warp_cases_bars.json`: sixteen upright bars per line under every band preset, in 700 x 300 and 500 x 400 px frames and in the corpus's own): a point `u`
along the line and `v` down its ink lands `v` of the way along the STRAIGHT segment from the top path's point at `u` to the bottom path's, each taken by ARC LENGTH (every bar
side is straight to 0.06 px; `x = u w` is 1.5 to 8 px off on a curve), so letters LEAN wherever the two paths differ in shape. The paths are ECMA-376's: `textDeflateInflate`'s
quadratic, the waves' one cubic per period (`adj1` 12500 / 6250), the cans' half-ellipse (`adj` 85714 / 14286, pinned to 66667..100000 / 0..33333), the triangles' two segments.
*The 48/49 state* (`warp_cases_span.json`: `textPlain` at every whole pixel width from 780 to 905 and fourteen fractional ones, `textTriangleInverted` and `textDeflateInflate`
over 76 frames): PowerPoint walks a guide path in 49 equal steps, from single-precision points and a double-precision length `L`, and loses the last step whenever
`(L / 49) * 49` rounds to more than `L`; the line is then spread over 48/49 of the path (18 px short at the end of a 900 px line). For straight paths the test reproduces every
state measured -- the 20 short whole-pixel widths (residues 2, 5, 15, 18, 25, 28, 38, 41 modulo 49, from 784 px up) among 151, and 84 of 84 paths of the triangle sweep, the
two-segment ones included. A CURVED path's `L` comes from PowerPoint's own flattening: uniform subdivision in 2 to 1024 pieces, de Casteljau halving and forward differencing,
in single and double precision, were all tried against 76 measured curve states and none does better than calling every curve whole (9 of 76 wrong). Carried by
`xenon_raster::backend::WarpGuides`, `GuidePath::cut_short`, `WarpLineBox` and `xenon_raster::render::warp_line_inks`.

Line references (`gen_line_ref_decks.py`, `report_line_ref.py`): twelve filled rectangles under no `p:style`, `lnRef idx="0"`, `"1"` and `"2"` (the
last two name a green), each with an `a:ln` that states only a width, a dash, a join or line ends, or none. PowerPoint draws no outline on any
box without a style or with `idx="0"` -- ECMA's "no line" slot -- whatever its `a:ln` states about geometry, and draws the green one, at the
authored width, under `idx="1"`/`"2"`. It is what found the three overlay rectangles of `poi_customGeo` slide 15 that this engine outlined in
black.

Pictures (`gen_picture_decks.py`, `fit_picture_kernel.py`): one test image (a black/white step edge, a frequency chirp and 1-pixel noise, or a real
PNG through `XENON_PIC_FILE`) drawn once per slide at a scale factor, with an optional `srcRect` crop (`XENON_PIC_CROP`), a fractional left edge
(`XENON_PIC_XOFF`) and an sRGB tag (`XENON_PIC_SRGB`). `fit_picture_kernel.py` resamples the same source with candidate kernels (box, triangle,
Catmull-Rom, Mitchell, cubic B-spline, Lanczos, nearest, each with and without a minification pre-filter) and reports which one the export
agrees with per band and scale. It has not reached the engine: the working model is that the destination rectangle's edges are rounded to the
nearest pixel, a downscale is an exact power-of-two box prefilter followed by a stretched cubic, and the maths is in sRGB space.

Pair kerning (`corpus_pairs.py`, `gen_pair_list.py`, `measure_pair_kerning.ps1`, `pair_kern.rs`, `report_pair_kerning.py`): no pixels at all. A throwaway
presentation in a hidden PowerPoint instance holds one text box (no wrap, no insets, 100 pt) whose text is set to each string of a list, and
`TextRange.Characters(i, 1).BoundLeft` is the pen position of character i. The left of character 2 minus the left of character 1 is the first
character's advance (the real face's, rounded to a whole master unit) plus the pair's kerning -- a whole number of font units for every Latin pair
(`BoundWidth` adds a constant 0.005 pt). 2 382 strings take 34 s. `report_pair_kerning.py` sets PowerPoint's kerns against this engine's shaper
(`pair_kern.rs`, copied under `crates/xenon-layout/examples/`, prints the kern the shaper applies) over the pairs the corpus's text holds, weighted by
use: Calibri against Carlito agree to the unit on the letter, digit, space and punctuation-and-space pairs (all 266 204 corpus occurrences of the
1 200 letter pairs), and disagree only on the 15 pairs holding a hyphen-minus -- Calibri, in all four weights and Light, has no kerning there, Carlito
has up to -160 units (`xenon_core::fonts::kern_exemptions_for_font`). Arial/Liberation Sans and Times New Roman/Tinos agree on every class;
Cambria/Caladea differ on hyphen and space pairs (taking them out is corpus-neutral); Verdana/DejaVu Sans, Tahoma/Liberation Sans and Georgia (no
kerning at all, where the generic fallback Carlito has 261 letter pairs) differ pair by pair. **Lucida Sans Unicode** (`XENON_PAIR_FONT=l_10646.ttf gen_pair_list.py corpus_pairs.csv OUT.csv 2`, 1 829 pairs, 100 pt): PowerPoint sets NO kerning on any pair (every pair is its first character's plain advance), where DejaVu Sans kerns 131 of them (`Te` -348 units, `r.` -188 ... on 15 500 corpus letter-pair uses): the stand-in is exempt from every pair (`KernExemptions::every_pair`, -20.08).

Character positions (`measure_char_lefts.ps1`, `char_advances.rs`, `report_char_lefts.py`): the same oracle on a whole styled line instead of a pair --
`Characters(i, 1).BoundLeft` for every character i of one text box holding the runs of a RUNS csv (`bold,underline,cps`) in one face at one size
(195 characters in a few seconds). `char_advances.rs` (copied under `crates/xenon-layout/examples/`, or built as a stand-alone crate that depends on
`xenon-layout`) prints each glyph's plain and kerned advance in font units, and `report_char_lefts.py` sets four advance rules against PowerPoint's
positions. What it found: PowerPoint's pen position is the sum of the plain advance rounded to a master unit (1/8 pt) and the pair kern in font units,
scaled and NOT rounded (Calibri 14 pt: all 195 characters within the 0.01 pt PowerPoint reports; Arial 20 pt: 157 of 157; Times New Roman 24 pt: 144 of
157 and the rest within 0.015 pt). The engine used to round the kerned advance as a whole, 0.40 / 0.44 / 0.31 pt off by the end of those lines (Calibri with the hyphen exemption).

SmartArt text (`pp_smartart_lines.ps1`, `report_smartart_lines.py`): the line audit's counterpart for diagram labels, which the engine lays out in a path of its
own (`xenon_core::render::diagram_shape_glyph_runs`). `SmartArt.AllNodes(i).Shapes(j).TextFrame2.TextRange.Lines(k, 1).BoundLeft/Top/Width/Height` gives every
line of every node in the diagram's own frame (points); a SmartArt inside a group is reached through `GroupItems`, and `TextFrame` (not `TextFrame2`) comes
back null. 25 slides take 40 s. The engine's side is a measuring `eprintln!` kept out of the tree, at the end of `diagram_shape_glyph_runs`:
`DSP|off_x|off_y|ext_x|ext_y|line_index|sz_centipt|left_emu|baseline_emu|advance_emu|glyphs` (frame-relative EMU; left = the shape's `off_x` + the run's
`line_start_offset_emu`, baseline = `off_y` + `line_top_offset_emu` + `(line_index + 1) * sz_centipt * 127`). `report_smartart_lines.py` matches nodes by extent,
then compares line counts, left edges, the step between consecutive same-size lines and the baseline against the line's centre, by size. It found: lines
centred by their trailing spaces too, a mixed-size paragraph left unwrapped, `a:lnSpc/a:spcPts` read as 100%, a trailing space counted against the fit.

Table text (`pp_table_lines.ps1`, `report_table_lines.py`): the same for table cells, whose text the engine also lays out apart from the ordinary path
(`xenon_core::render::table_cell_paint_additions`). `Table.Cell(r, c).Shape.TextFrame.TextRange.Lines(i, 1).BoundLeft/Top/Width/Height` per line (cell-relative:
`BoundLeft` is the cell's own inset for a left-aligned line), 1 069 lines of the 36 table slides that are not the synthetic table-heavy decks in about 90 s. The
engine's side is a measuring `eprintln!` kept out of the tree before the `glyph_runs.push` of the cell's text:
`TBL|row|col|line_index|sz_centipt|left_emu|baseline_emu|advance_emu|cell_x0|cell_y0|cell_x1|cell_y1` (absolute EMU: `left` = `x0` + the cell's left margin + the
line's start offset and alignment shift, `baseline` = `y0` + `line_top_offset_emu` + `(line_index + 1) * sz_centipt * 127`). Horizontal placement agrees to 0.3 pt on
97% of the lines and the step between lines on 206 of 215 pairs; what was missing was the AUTHORED face's treatment of the glyphs.

Outline warp (`gen_outline_fit.py`, run with `python -I`; it reads the real faces from `C:\Windows\Fonts` for analysis only, nothing of them is copied; about 36 minutes for the six faces on a loaded machine, the workers plain subprocesses writing a resumable per-glyph cache under `%TEMP%\xenon_outline_fit`): the bundled substitutes have the real faces' advances and not their outlines (Calibri's `f` reaches 35 font units further right than Carlito's, Carlito's `@` is 14% narrower, and inside a glyph the stems, bowls and crossbars sit a few hundredths of an em off), so even with the pen position exact the same glyph's ink sits in another place. Each glyph is moved along x by a piecewise-linear shift through 13 nodes at the SUBSTITUTE's own ink-mass quantiles of its columns (2% to 98%, constant beyond the outer two), and in height above the baseline by one through 13 nodes at the quantiles of its rows; the engine applies the height warp BEFORE its face-level vertical fit, so that is fitted under the fit's unhinted form (the five landmark heights of the substitute mapped onto the real face's), and the x-warp last, on the result. The shifts minimise the squared distance between the Gaussian-blurred renders (EM 100; the blur radii of 14, 20, 28, 44, 64 and 90 ppem slides, sigma 2 slide px) of the real glyph and the warped substitute (L-BFGS-B, analytic gradient), the slope bounded to 0.3..3 and penalised for leaving 1 (`RHO`). Keyed by the SUBSTITUTE's glyph id, in 2048ths of an em, written to `crates/xenon-core/src/outline_fit.rs`; a glyph the warps improve by less than 3% is left out. `python -I gen_outline_fit.py OUT.rs [FACE ...]` (no face named: every `FACES` entry; the result goes through `rustfmt`). History: a 2-parameter fit (`x_real = a * x_substitute + b` by ink-mass quantiles; fitting the bounding box was far weaker) gave -58.04 for Calibri alone and -2.80 for Times New Roman and Courier New, and measured WORSE for Arial (+0.42 over 92 slides) and Cambria (+0.45 over 9); the 13-node x-warp took -35.91 more, the height warp and the refitted x-warp -51.98 more, and the same warp for Arial -15.32 (the affine verdict was about the affine fit; Cambria's warp was tried too and is neutral). The italic faces of Calibri, Times New Roman, Courier New and Arial (`ITALICS`, in the default set; -4.29 and -7.16) are fitted with the engine's `ItalicCorrection` taken back out of the real glyph, because the engine applies it after the warp. Cambria's warp measured neutral (+0.03) and is not wired. A proxy decides such questions without a corpus run: the L1 distance between the blurred renders of the real and the substitute face, as a share of the unmoved glyph's (Calibri, 30 most frequent characters: quantile table 0.75, best affine 0.71, 5 nodes 0.59, 9 nodes 0.54, 13 nodes 0.51, 25 nodes 0.49; with a height warp too 0.15 to 0.22). What it cannot see is hinting: at 21 to 24 px PowerPoint's horizontal strokes are about 15% thinner than an unhinted fit leaves them (`poi_60810`, +2.69 over its 28 slides). A third stage, `gen_outline_grid.py OUTLINE_FIT.rs [FACE ...]` (about 6 minutes a face on 8 workers; resumable, cache under `%TEMP%/xenon_outline_fit/grid`; it reads the table back out of the generated file, so a table whose 1-D rows are not in the cache can still be given grids), adds a 2-D residual grid per glyph: a 4 x 6 lattice of displacement nodes over the warped ink box, fitted as a pull-back on the same blurred distance and converted to the forward shifts the engine applies, bilinear between nodes, applied last (the lattice grew from 4 x 6 to 8 x 10 and the penalty from 0.2 to 0.1: the proxy's share left 0.035 -> 0.019 on Calibri, and the corpus took another -12.8 over all faces; `XENON_GRID_NX/_NY/_LAMBDA/_WORKERS` set them, and the lattice must match `xenon_raster::backend::OUTLINE_GRID_NX/_NY`). Proxy, Calibri's common letters: 0.10 of the unmoved distance left after the two 1-D warps, 0.03-0.05 after the grid (`proxy_grid.py`: 4 x 6 0.031, 5 x 7 0.026, 6 x 8 0.024 at lambda 0.1; a dense field 0.005). Calibri and Calibri Bold: -16.57 over 3,273 slides, 92% of it at 29.5 px to the em and over.

Advance tables (`gen_advance_table.py`, `python -I gen_advance_table.py OUT.rs`; it reads the real face's `hmtx` only): a substitute that is not metric-compatible was set at ONE uniform width ratio (`fonts::typeface_width_scale_pct1000`), which puts a line's total width back and every glyph in the wrong place -- DejaVu Sans against Lucida Sans Unicode scatters by 5 to 12% per glyph (`e` and `a` 6 to 7% too wide, `i`, `l` and `f` 8% too narrow), 3 px of pen error on average at 24 px and 5 px at the end of a line. For every codepoint both faces have, the real face's advance is recorded under the SUBSTITUTE's glyph id (`crates/xenon-core/src/advance_tables.rs`, generated); the engine writes those numbers over a copy of the substitute's `hmtx` once (`fonts::with_advances`, in place, same length) and sets Lucida runs in that derived face (`FontFamily::DejaVuSansLucida`; its italic runs are the same face, because PowerPoint shears Lucida's regular), so shaping, measuring, wrapping and the painter's pen walk all read the right advances without being told (-32.43 over the corpus, 23 slides and none worse). A ratio threaded through the 64 sites that carry `width_scale_pct1000` could not promise that. `zone_probe.rs` has the `csv` mode (hinted heights 6..=135 ppem) the zone-table section below describes; `LUCIDA_SANS_UNICODE` was made with it from `l_10646.ttf` (-4.26). The generator is generic now (`TABLES`: real face file, stand-in, name; scaled by units per em, `.ttc` collections read at font number 0) and two more faces went through it: Palatino Linotype on Tinos (four weights, 1 044 glyphs each; `FontFamily::TinosPalatino`, -4.16 on `aascu` 5864 slide 3) and Cambria on Caladea (four weights, 429-434 glyphs; `FontFamily::CaladeaCambria`, -4.19 on 9 slides). `gen_pair_list.py` reads `.ttc` collections too, which is how Cambria's pair kerning was checked first: it mostly agrees with Caladea's GPOS, so the stand-in's kerning is kept.

Synthetic styles (`gen_width_decks.py` styles `lu_r`, `lu_b`, `lu_i`, `lu_bi`; `report_synth_style.py`): a face with one weight and no italic (Lucida Sans Unicode) is bolded and slanted by PowerPoint itself. Four decks (regular, bold, italic, bold italic; 24, 48 and 96 pt; `XENON_WID_STYLES=lu_r,lu_b,lu_i,lu_bi XENON_WID_SIZES=24,48,96 XENON_WID_STRINGS="HIlxo mnrw|Euclid wrote|0123456789"`), exported with `export_slides.ps1` (ABSOLUTE `-DeckDir` / `-OutDir`: PowerPoint resolves them itself), and the report reads the italic's per-row ink centroid against the regular's (a straight line in the height above the baseline: its slope is the shear, **0.342**, its intercept under 0.01 em, advances unchanged -- `fonts::typeface_italic_correction`, -14.23 over the corpus) and the bold's stems, ink area and extents (strokes about 0.016 em thicker, ink area x1.16 to 1.19, extents and pen unmoved; not wired yet).

Chart lab (`chart_oracle.ps1`, `gen_chart_decks.py`, `chart_sweep.py`, `sweep_chart_*.py`, `fit_chart_title_wrap.py`): PowerPoint's chart object model (`Shape.Chart`: `PlotArea.InsideLeft/Top/Width/Height` and `.Left/...`, `ChartTitle` and `Legend` rectangles, `Axes(2).MinimumScale/MaximumScale/MajorUnit`, tick-label font/orientation, `ChartGroups(1).GapWidth/Overlap`, series data-label flags) read on COPIES of decks, one CSV row per property (`chart_oracle.ps1 -InCsv deck,slide,label -OutCsv label,part,k,v`; absolute paths, refuses to run beside a PowerPoint that is already up; ~30 charts a minute). `gen_chart_decks.py CASES.json` writes synthetic decks (one slide and one generated chart part per case: kind col|bar|line|pie|scatter, frame size, title text/size, legend position/size, base/category/value text sizes and weights, categories, series, axis min/max/major, gap/overlap, data labels, tick marks; <= 60 per deck) that PowerPoint lays out like the real ones (`poi_bar-chart`'s rectangles reproduce to 3 decimals), and `chart_sweep.py` runs a case list end to end (`run(name, cases) -> {label: {part: {k: v}}}`). **Every rectangle is in the object model's own coordinates, whose origin is 4 pt inside the frame.** Fitted so far (all in points; `fit_chart_title_wrap.py` and the `sweep_chart_*.py` scripts reproduce them): title top 2, height lines x 1.2207 sz + 3, width the shaped text + 6, centred at W/2 - 4 + 4, wrap limit on the text 0.8 W - 7.5; right legend width widest text + 1.099 sz + 6 and height n x (1.209 sz + 6), horizontal legend items text + 1.5125 sz; plot outer margins left 7, top 7 (or title/legend bottom + 11), right W - 15 (or legend left - 11), bottom H - 15 (or legend top - 11); plot inside = outer minus label bands (left: widest left label + 0.9275 sz - 4.5; bottom: 1.856 sz - 4.5 + 1.2207 sz per extra wrapped line; top: max(0, 0.61 sz - 6); right: half the last bottom label for bar and scatter). Text widths are the engine shaper's kerned advances (`pair_kern.rs`-style example `text_width`), which equal PowerPoint's to 0.005 pt.

Chart text placement (`chart_ink_labels_run.py`, `chart_cmp_textpos.py`, `chart_cmp_legend.py`, `chart_cmp_title.py`, `chart_ink_legend.py`, `chart_cmp_ink.py`,
`sweep_chart_dlbl.py`, `chart_eligibility.py`; run from the lab directory that holds `chartsweep/`, after exporting the sweep decks with `export_slides.ps1`):
the object model gives every rectangle but not where the TEXT sits in it, so the same synthetic charts are exported to PNG and the ink measured against the
rectangles (good to a pixel, 0.75 pt). Chart text lives in a line box about 1.21 sz tall with its baseline 0.89 sz below the top: a label on a gridline or
a slot is that box centred there (baseline 0.2855 sz below the centre); labels at the left of the plot end 0.9275 sz before it; the row under the plot has
its baseline 0.45 pt + 1.538 sz below the plot's bottom edge (the old heuristics put it 0.29 em lower, 6.5 px at 18 pt on `poi_line-chart`); a title's first
baseline is 0.75 pt + 1.0155 sz below its rectangle's top, and so is a data label's inside its box. A legend entry is 3 pt of padding, then the box: a column's
swatch (0.56 sz square, bottom on the baseline) starts 0.2825 sz + 2.125 pt in and its text 1.0875 sz + 1.5 pt; a row's entries are NOT spread over the
rectangle (the first swatch 1.2 pt + 0.371 sz + 0.0557 x all the text in, each entry advancing by 1.1442 x its text + 1.2858 sz; line keys: a 21.75 pt line from 3.2 pt in,
the text at 25.25 pt, 2 pt + 0.0557 x in and 1.1442 x text + 27 pt apart in a row); a column wraps its entries past ~27% of the frame and a row past the frame less 48 pt
(not modelled). A clustered bar's data label (`sweep_chart_dlbl.py`, the `dlbl` part of `chart_oracle.ps1`): text + 6 by line + 3 pt, 3 pt beyond the bar's end
(below it for a negative value, left of it for a negative horizontal bar), centred on the bar; a line chart's sits right of its point (6.5 pt) centred on it.
`chart_eligibility.py` lists why each chart of the corpus is or is not covered by the fitted layout.
Automatic value axis (`sweep_chart_axis.py`, `sweep_chart_axis_height.py`, `sweep_chart_axis_width.py`, `sweep_chart_axis_digits.py`, `fit_chart_axis_budget.py`):
the axis is the data plus 5% of its range each way, rounded OUT to a multiple of the smallest 1/2/5 x 10^k major unit that leaves at most N intervals; zero-based
unless the data sit within a sixth of their top (`(max - min) / max <= 1/6`: then half the range below the lowest value), ending at 0 for data below zero
(`-2.1..3.3` -> -3..4, `24` -> 0..30 by 5, `95..100` -> 92..101); N = min(10, floor((L - 14 pt) / (1.12 sz))) for a vertical axis of plot height L and
floor(L / (3 sz + 7 pt)) for a horizontal one (the digits of the labels do not matter), held between 2 and 10; 442 synthetic charts, every cell fits.
Clustered data labels (`sweep_chart_dlbl.py`, `chart_cmp_dlbl.py`): see above.
Chart rules are CRISP (read off PowerPoint's own PNGs of `poi_aascu` slide 7 and `poi_line-chart`; no object-model sweep needed): gridlines, axis lines, tick marks,
the plot's border and bar outlines are whole pixels, each in the pixel that holds the rule's centre (floor: slide 7's seven gridlines at y 83.72, 172.53, ... 616.61 are the
rows 83, 172, ... 616, its bars' 1 pt outlines at x 53.0 / 60.73 the columns 53 / 60) and as wide as the width rounds to, at least one pixel (0.25 pt and 1.33 px both one);
the engine used to antialias them across two rows in a lighter shade (the table-grid rule). Default axis lines and gridlines are 1 px `868686`; a major tick mark (`out`;
absent means ECMA's `cross`) is 7/24 of the axis text's size long beyond the rule's edge (7 px beside 18 pt labels, 6 px beside 16 pt, 3 px beside 8 pt).

Line audit (`pp_lines_batch.ps1`, `pp_lines_run.py`, `corpus_points.py`, `render_dump.py`, `line_audit.py`): PowerPoint's own line layout for the whole
corpus, still without pixels. `pp_lines_run.py` copies every deck that has a ground truth into `deck_copies/` and has `pp_lines_batch.ps1` open the
copies read-only in a hidden window (batches, with a watchdog that kills a hung PowerPoint), one CSV per deck: every text line of every shape (groups
included) as `Lines(i).BoundLeft/Top/Width/Height` in points, with the shape's box, rotation and autosize (262 decks in 12 minutes). The engine's
side is a measuring `eprintln!` kept out of the tree, at the end of `xenon_core::render::build_glyph_runs`:

```rust
if std::env::var_os("XENON_DUMP_LINES").is_some() {
    for (id, g) in &out {
        let (x0, y0, x1, y1) = scene.shapes.iter().find(|s| s.id == *id).map_or((0, 0, 0, 0), |s| s.device_aabb());
        let glyphs: Vec<String> = g.glyphs.iter().map(|gl| format!("{}:{}", gl.glyph_id, gl.x_advance)).collect();
        eprintln!("LD|{x0}|{y0}|{x1}|{y1}|{}|{}|{}|{}|{}|{}", g.line_index, g.line_start_offset_emu, g.line_top_offset_emu,
                  g.sz_centipt, g.baseline_from_line_index.map_or(-1, i64::from), glyphs.join(","));
    }
}
```

`render_dump.py` renders every point with that variable set and keeps the `LD|` lines; `line_audit.py` matches the shapes by device box, then
PowerPoint's non-blank lines to the engine's in order, one CSV row per pair. PowerPoint's `BoundWidth` counts a wrapped line's trailing space and, on a
paragraph's last line, one more space-width for the paragraph mark (centring ignores it: centred lines agree to 0.1 pt). On 2026-10-22: 3,893 of 3,906
matched shapes have PowerPoint's line count, the line origin agrees to 0.25 pt on 97% of the 5 801 lines, a wrapped line's width to 0.5 pt on 88% and a
paragraph's last line's on 95%; what is left is the Lucida decks, WordArt and vertical text, tab stops, and the level margin below. `gen_level_decks.py` (three slides of nine
paragraphs at `lvl` 0..8, bullet / no bullet / `buNone`, in four packages: no `p:defaultTextStyle`, one defining only `lvl1pPr`, the standard
ladder, and one with `lvl2pPr marL="100000"`) gave the rule `a_text_box_indents_each_level_36_pt_when_the_deck_has_no_default_text_style` pins: with no
default text style at all level N of a text box starts 36 N pt in (39.69 + 36 N pt with Arial 18 pt and zero insets, a bullet adding its own width);
with a style that does not define the level, not at all.

The vertical half (`vline_audit.py`, fed by a second measuring `eprintln!` in `xenon_raster::render`'s per-shape glyph-run loop, right after the
`paint_glyph_run` call: `BL|{quad_subpx[0].0}|{quad_subpx[0].1}|{run.line_index}|{run.sz_centipt}|{used_baseline_y:.4}` for each fresh, non-bullet line;
the baseline is local to the shape's top) compares the pitch of consecutive same-size lines. PowerPoint's line box carries the paragraph's space-before
on its first line and its space-after on its last (aptia slide 8: 34.56 pt = 28.8 + 20% of 28.8), so neither the top-to-top nor the bottom-to-bottom
pitch is the baseline pitch; 98.1% of the 1 672 pairs agree to 1 px under one of the two and the 31 that agree under neither are that convention again
(aptia, customGeo slide 20), CJK and WordArt: no engine fault found there.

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

## Shape edges: PowerPoint's rasteriser

PowerPoint (GDI+ `SmoothingModeAntiAlias`) fills a path as a flattened polygon whose coverage is a count of 32 point samples (8 across and 4 down per pixel, at the sub-cell origins), after
every vertex has been rounded to a sixteenth of a pixel: a straight edge's corners UP, a curve's control points UP and the vertices its flattening produces to NEAREST
(`crates/xenon-raster/src/gdip.rs`). The labs that found it, in order (export each deck with `export_slides.ps1`, 1280 x 720 unless it builds a 4:3 slide):

* `gen_ellipse_edge_decks.py` + `report_ellipse_edges.py`: 48 discs of 40 and 40.5 px on every eighth of a pixel. The edge coverages are multiples of 1/32 (point samples), the box snaps to whole pixels.
* `gen_ellipse_size_decks.py` (`XENON_ELLIPSE_SET=a|b`) + `fit_ellipse_polygon.py`: circles from 6 to 640 px and two ellipses: a flattened quarter arc is the smallest power of two of equal parameter steps with
  `d0 <= 0.23 m^2` (`d0`: the larger distance of a control point from the chord), except right at the thresholds (radius 9 to 11, 40 to 50, 160), where PowerPoint's count is not a uniform power of two (open).
* `gen_rot_offset_decks.py` (4:3): rects, ellipses, triangles and diamonds at 18 angles and three sizes. The old `(+3/32, +5/32)` placement shift of a turned shape was the sampler's own `(2/32, 4/32)` plus the `1/32` an
  average round-up adds.
* `gen_roundrect_decks.py`: round rects with corner radii from 4 to 100 px.
* `fit_fixed_point.py ROT_EXPORT RR_EXPORT ELL_EXPORT`: a numpy copy of the sampler scored against those exports (the rotated-shape lab's `rot_offset`, the round-rect lab's `roundrect`, the disc lab's
  `ellipse_edges`): straight-edged shapes from their exact corners rounded up are exact (0.0 units a size class for 40 and 100 px), and the control-point x flattened-vertex rounding grid for curves.

PowerPoint's PEN (the outline of a shape), measured on three more labs and fitted with `fit_pen.py STROKES_EXPORT STROKES0_EXPORT STROKES_THIN_EXPORT`:

* `gen_stroke_decks.py` (strokes.pptx): squares, lines, ellipses and triangles TURNED 5 to 85 degrees, pens 0.75 to 4.5 pt. A turned shape's pen is its EXACT width but never under one pixel, and its outline is the polygon
  of the offset segments, perpendicular to them, from corners rounded up to 1/16 px.
* `gen_stroke0_decks.py` (strokes0.pptx): six kinds UNTURNED at eighth-pixel positions. The pen is a whole number of pixels, an odd pen is centred on pixel centres (the path moves (+0.5, +0.5)), and a ONE-pixel pen is a thin line:
  each segment a parallelogram whose thickness runs along the MINOR axis (a 45 degree line carries 1/sqrt(2) of the ink per pixel of length).
* `gen_stroke_thin_decks.py` (strokes_thin.pptx): turned squares and lines with pens 0.25 to 1.5 pt: 0.25, 0.5 and 0.75 pt all carry 1.00 px.

## Shape gradients: the blend, the axis, the translucent segment

`gen_gradient_law_decks.py OUT_DIR` writes two decks of plain rectangles filled with `a:gradFill` and a case list for each (every case with its slide and its box in px); export both with
`export_slides.ps1`, then read them with the two reports. Each report also takes an ENGINE's renders of the same deck under the same names (`xenon render DECK --slide N --scale 1.0`), which is
how a change is scored on the lab before it goes near the corpus.

* `grad.pptx` + `report_gradient_law.py EXPORT_DIR grad_cases.json [--only SUBSTR] [--profile]`: 54 cases on 10 slides, bars 900 px long for the linear ones. The report reads each bar's profile
  and says, segment by segment, whether it is the straight sRGB blend or the EASED one (an erf S-curve in a 2.2-power space, GDI+'s sigma bell), with each stop's colour read off the export at the
  stop itself. What it found:
  * **the eased blend is a two-colour gradient's**: exactly two stops, one at 0 and one at 100000 (black to white reads 186 at the middle, where the straight blend has 128), OR exactly three
    stops whose outer two sit at 0 and 100000 and carry the SAME colour -- a mirrored two-colour gradient, eased in both halves wherever the middle stop sits (40, 50 or 55 %). Everything else is
    the straight blend: two stops that do not span the whole range (20..100, 0..80, 30..70, even 1..100 and 0..99), three different colours, a mirror whose ends differ by one grey level, a mirror
    whose ends sit at 10 and 90 %, four stops and more, palindromes of four and five. The legacy `a:gamma` / `a:invGamma` wrapper a converted `.ppt` carries is NOT what decides: a wrapped
    three-colour gradient is straight, a wrapped two-colour one eased like an unwrapped one.
  * **a path gradient** (`a:path` circle / rect / shape): two stops end to end are eased like a linear gradient's; the MIRRORED three-stop one is blended in the 2.2-power space WITHOUT the
    S-curve (black to white: 89 to 91 a tenth of the way, 186 to 187 at the half, 243 at nine tenths; the S-curve would have 55 a tenth of the way).
  * **a translucent segment between two colours is three straight pieces**: at the segment's start, thirds and end the colour and the alpha are the straight blends of the two stops', and
    between those four nodes PREMULTIPLIED colour and alpha run straight (black at 50 % to opaque white over a white slide: 127 / 141 / 185 / 255 at the nodes, the kinks at 0.333 - 0.336 and
    0.669 - 0.673 of the segment). A fade (one colour, two alphas) is unaffected.
* `gradang.pptx` + `report_gradient_angle.py EXPORT_DIR gradang_cases.json [--only SUBSTR]`: 75 cases on 11 slides, one straight three-colour ramp (so the picture is a plane) at eleven angles,
  with `scaled` 0, 1 and absent, in boxes of three shapes. The report fits the plane in each box: which way the ramp runs and where along it the four corners sit. `scaled="0"` and no attribute at
  all are the authored angle. `scaled="1"` is the gradient a SQUARE would have, stretched to the box: the axis points along `(h cos a, w sin a)`, i.e. at `atan2(w sin a, h cos a)` -- 45 degrees
  becomes 53.13 in a 280 x 210 px box, 71.57 in 420 x 140 and 33.69 in 200 x 300, so a 45 degree gradient's bands run along the box's own diagonal. (ECMA-376's wording reads as
  `(w cos a, h sin a)`; PowerPoint's export is the other one.) Either way the ramp runs from corner to corner along its axis.

Carried by `xenon_core::theme` (`gradient_interpolation_of`, `path_gradient_interpolation_of`, `lin_is_scaled`), `xenon_layout::color` (`GradientInterpolation`, `lerp_gamma22_8`,
`lerp_premul_thirds8`) and `xenon_raster::backend::linear_gradient_shader`.

## 3-D shapes: light rigs, materials, bevels

A shape under `a:scene3d` is lit, and its `a:sp3d` bevel shaded (`crates/xenon-raster/src/light3d.rs`). `gen_3d_decks.py OUT_DIR` writes the decks that
measured it, all of plain shapes under `<a:camera prst="orthographicFront"/>`, each with a `<deck>_cases.json` (every case with its slide and its box in px);
export them with `export_slides.ps1`. Every reader also takes an ENGINE's renders of the same deck under the same names.

* `face3d.pptx` + `report_3d_face.py EXPORT_DIR face3d_cases.json [--csv OUT.csv] [--controls]`: a small rectangle per light rig (27) x material (14), a
  slide per base colour (6). The middle of each is the FACE colour, the surface looking straight at the camera. The last slide's controls say what switches
  the renderer on: an `a:scene3d` ALONE lights the shape (default material `warmMatte`); an `a:sp3d` without one is inert.
* `matcap3d.pptx` + `report_3d_matcap.py EXPORT_DIR matcap3d_cases.json [--npz OUT.npz] [--sheet OUT.png]`: HEMISPHERES -- a disc whose circle bevel is as
  wide and as high as its radius. With a front orthographic camera and directional lights the shading depends on the surface normal only, so the picture of
  a hemisphere is the whole colour-by-normal map of its rig, material and base colour. `--npz` stores each on a 65 x 65 grid of normals.
* `ramp3d.pptx` and `quant3d.pptx` (86 and 256 grey levels under a handful of rig / material pairs): the arithmetic. It is done in GAMMA space on the 8-bit
  values, `out = base * D + S`, and the diffuse product of a solid fill is kept at 129 LEVELS -- `v = floor(x * 128 / 255)`, `out = round(v * 255 / 128 + S)`:
  0 of 253 levels wrong under `contrasting` (factor 1) and under `harsh` (0.84). Below the middle the export only ever holds even values, above it odd ones.
* `side3d.pptx` + `report_3d_side.py EXPORT_DIR side3d_cases.json [--json OUT.json]`: every bevel preset seen EDGE-ON (the camera turned 90 degrees): the
  strip's front outline is the profile itself, to half a pixel in 150 (`angle` is a straight line, `circle` a quarter circle). The outline is the running
  maximum of the profile, so where a profile comes back down behind its own rim (relaxedInset, softRound, slope, hardEdge) the rest is read off
  `profile3d.pptx`'s lit cross-sections: `report_3d_slopes.py EXPORT_DIR profile3d_cases.json MATCAP.npz [--json OUT.json]`, good to a quarter of the slope.
* `bevel3d.pptx`: every preset at three sizes on a wide rectangle, other outlines, a contour, an extrusion. Not fitted from: the deck the model is checked on.
* `ctrl3d.pptx`: what else the renderer touches. The see-through materials really are (a green backdrop shows through `clear` and `translucentPowder`,
  not through `powder`); the OUTLINE is part of the lit surface (the bevel starts at the line's outer edge and the line's colour is lit); TEXT is not lit;
  a gradient fill is lit pixel by pixel, without the 129 levels; a shape turned 180 degrees has its dark edge on top (the lights turn with the shape).
* `thru3d.pptx`: the see-through materials as hemispheres over white and over green: `clear` is `1 - 0.9 n_z` opaque and `translucentPowder` `0.7 n_z`
  (`n_z` the normal's component towards the viewer), under either rig and on either base, to two decimals.
* `flip3d.pptx`: a flip moves nothing (the lit picture of a flipped rectangle is the unflipped one's).
* `theme3d.pptx`: a theme whose third effect style carries the Office theme's shadow, `threePt` rig and 5 pt x 2 pt bevel. A shape inherits `a:scene3d`
  and `a:sp3d` from it SEPARATELY, whatever its own effect list says: its own `a:scene3d` changes the light and keeps the theme's bevel, its own `a:sp3d`
  replaces the bevel and keeps the theme's light, an empty `a:sp3d` takes the bevel away, and an empty `a:effectLst` takes only the shadow.

`fit_3d_model.py MATCAP.npz FACE.csv SIDE.json SLOPES.json OUT.json [--rust OUT.rs] [--quick]` fits the model and writes the table module
(`crates/xenon-raster/src/light3d_tables.rs` is its `--quick --rust` output; `--quick` only shortens the optimiser's restarts):

* a RIG is an ambient term and two or three directional lights (fit to a matte hemisphere within 0.4 to 2 levels on a base of 64), plus a highlight at the
  half vector of each light and the view. `contrasting` and `flat` light nothing diffusely (a factor of exactly 1): all their light is highlight;
* a MATERIAL scales the highlight (`ks`) and sets its sharpness; `flat` ignores the diffuse light; `dkEdge` darkens and `softEdge` / `metal` glow towards
  grazing normals; `softmetal` / `legacyMetal` tint part of the highlight with the base colour; `powder` is half base and half white;
* the FACE values are in the fit with a heavy weight, because a flat face is exact where a hemisphere's highlight is smeared by PowerPoint's own mesh:
  the model's faces are within 0.04 to 0.9 levels of the export for twelve of the fourteen materials (`powder` and `translucentPowder` 3.4).

Engine against PowerPoint on the decks themselves (mean absolute difference per case, summed; `face3d` 2,316 cases, `bevel3d` 61, `matcap3d` 306):
88,804 -> 13,597 (the middle of a face: 45.7 levels -> 0.5), 830 -> 217, 8,705 -> 1,193. Not modelled: the contour, the extrusion and the bottom bevel
(none shows from the front, the contour's ring apart), a rig's `lat` / `lon`, any camera but the front one, and the 3-D of text (`a:bodyPr/a:scene3d`).
