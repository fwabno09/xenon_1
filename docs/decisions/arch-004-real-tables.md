# arch-004 — What a table is in the file, and how its cells are typed in

Date: 2026-12-03. Requested by the repo owner ("Real tables: a true
table. Tab moves between cells, a "+" at the edge adds a row or column,
and you drag a border to resize. It opens as a table in PowerPoint and
Google Slides, and inserting it becomes one step.").

## 1. Why the decision matters

Insert > Table used to draw a table: one box per cell, grouped. Such a
table cannot be given a row, other programs see a group of rectangles,
and it was the slowest thing in the editor (measured: 0.8 s for 3 by 4
cells, over 2 s for 6 by 6, because every box was its own edit). Tables
made in PowerPoint could be moved in Xenon, but their cells could not
be typed in.

Three things had to be decided.

- **What the table is in the file.** A .pptx has a table object
  (`a:tbl` in a `p:graphicFrame`). Using it, or imitating its look,
  decides whether PowerPoint and Google Slides see a table.
- **How a cell is typed in.** VV-INV-1 (SPEC-09) says slide pixels come
  from the engine and the viewer is not a second renderer. The engine
  on this branch draws a slide in tens of milliseconds, which is too
  slow to redraw for every letter.
- **Who decides how tall a row is.** PowerPoint grows a row to fit its
  text when it opens a file. This branch's renderer draws rows at the
  height the file states and nothing else.

This record covers inserting a table, typing in cells, adding, removing
and resizing rows and columns, and tables that arrive from other
programs. It does not cover formatting cells (fill, text size, borders),
merging or splitting cells, or table styles.

## 2. Options

For the table:

- **A. Keep the grouped boxes**, and make inserting them one edit.
- **B. A real table, edited by table ops in the engine.** `add_table`
  writes an `a:tbl`; seven more ops change one thing each (a cell's
  text, a row or column put in or taken out, a column's width, a row's
  height).
- **C. A real table, edited by the page**, which would send the
  engine a replacement for the table's XML.

For typing:

- **T1. Every letter is an edit and a redraw.** Only engine pixels are
  ever seen.
- **T2. A field over the cell, dressed as the engine's picture.** A
  text area with the cell's text size, colour and margins, its first
  line standing where the engine stands it. What is typed is sent when
  the typing pauses and when the cell is left, without a redraw; the
  slide is drawn again when the typing leaves the table, or sooner when
  a row changes height.
- **T3. An HTML table over the whole table**, every cell a field.

For row height:

- **H1. Leave it as the file states.**
- **H2. The page asks for it.** With a cell's text it sends the height
  the row needs by PowerPoint's rule (each line 1.2 times the text's
  size, plus the cell's margins), when that is more than the row has.
- **H3. The engine grows the row itself** inside `set_table_cell_text`.

## 3. Pros and cons

| | For | Against |
| --- | --- | --- |
| A | No new ops | Still not a table to any other program; rows cannot be added without rebuilding the group; tables from elsewhere stay untypable |
| B | Other programs see a table; each edit is small and can be undone on its own; the engine checks every edit (ranges, merged cells, sizes) | Eight ops to specify, parse, apply, map to changes and test; the largest addition to the op set so far |
| C | Fewest ops | The page would hold file-format knowledge; the engine could not say what changed, so undo and the change mapping (DM-REQ-17) would be coarse; a malformed table would be the page's to prevent |
| T1 | Nothing but engine pixels | A redraw per letter is visibly behind the typing on this branch; unusable for Tab-ing through cells |
| T2 | Typing is immediate; one field, so one place where the look is matched to the engine's | The browser sets the letters while typing, so they can differ from the engine's by a fraction of a pixel; the match has to be kept when the engine's table text changes |
| T3 | Familiar; arrow keys and selection across cells would come cheaply | A second drawing of the whole table in the browser: every cell's look would be the page's, which is what VV-INV-1 rules out |
| H1 | Nothing to do | Text of two lines runs out of its row in Xenon, and PowerPoint then shows the same file with a taller row than Xenon did |
| H2 | The file states what PowerPoint would make of it, so both show the same row; the rule is in one place | The rule is in the page, not the engine; it counts typed lines only, because this branch's renderer does not wrap cell text |
| H3 | The rule would be the engine's | The engine would change a row the edit did not name; it needs text measurement (wrapping) that only the unmerged fidelity renderer has |

## 4. Evaluation criteria

1. PowerPoint opens the result and reports a table, including after
   rows and columns have been added and cells typed in.
2. A table made elsewhere can be typed in and resized.
3. Typing feels immediate, and Tab moves between cells.
4. Nothing shifts when typing starts or ends.
5. VV-INV-1 holds: what the slide shows once the typing is over is the
   engine's render and nothing else.
6. The op surface grows additively, with its change mapping and the
   viewer extended in the same commit (DM-REQ-17).
7. Nothing typed is lost when a second edit arrives while the first is
   on its way.

## 5. Recommendation

**B with T2 and H2**, with these rules:

- Op set 0.28 adds `add_table`, `set_table_cell_text`,
  `insert_table_row`, `delete_table_row`, `insert_table_column`,
  `delete_table_column`, `set_table_column_width` and
  `set_table_row_height`. A table keeps at least one row and one
  column, at most 75 of each; a row or column measures between 0.1 inch
  and 56 inches.
- The frame is kept the size of its grid after every edit that changes
  the grid.
- A new table states its own look in every cell (fill, text colour,
  14-point text, hairline borders) on the "no style" table style, so it
  looks the same in Xenon and in PowerPoint without Xenon having to
  apply a table style.
- A table with merged cells can be typed in and its lines dragged. Its
  rows and columns cannot be added or removed: the engine refuses, and
  the editor says so instead of offering it.
- The engine reports, with a slide's shapes, each table's column
  widths, row heights and cells (text, size, colour, fill, what is
  merged). The field and the chrome are placed from that report alone.
- One typing session lasts while the typing stays in a table. All it
  asks of the engine goes through one queue, in order. A structure edit
  made during it (the "+", the Table menu, a dragged line) first sends
  what the cell holds.
- Each visit to a cell is one step for Undo.
- The page's stand-in table is removed. Charts and diagrams are still
  composed from shapes; this record does not change them.

## 6. Why it is recommended

A fails criteria 1 and 2. C meets them but moves file-format knowledge
into the page and weakens criterion 6. T1 fails criterion 3 on this
branch. T3 fails criterion 5. T2 is on the same footing as the field
for a shape's text (accepted earlier): the browser's letters are seen
only while a cell is being typed in, and the picture that remains is
the engine's.

H2 was chosen over H3 because the engine on this branch cannot measure
wrapped text, and over H1 because H1 lets Xenon and PowerPoint disagree
about the same file.

Measured on 2026-12-03, on this build:

- Inserting a 3 by 4 table through the editor took 35 ms (the engine's
  share about 12 ms), against 0.8 s for the stand-in.
- At four times zoom the field's text and the engine's picture of the
  same cell coincide (same left edge, same baseline).
- A cell given a second line had its row set to 40.8 pt, the height
  PowerPoint's rule gives for two lines of 14-point text.
- A deck made by the installed PowerPoint (one plain table, one with
  merged cells) was edited in the editor — cells typed in, a row and a
  column added, a merged cell typed in — saved, and opened again by
  PowerPoint. PowerPoint reported both as tables, with the added row
  and column carrying the table's own style, the typed text in place
  and the merged cells still merged.
- 46 tests were added (model, transaction, engine and page); the
  workspace suite stands at 3,421 passed, 0 failed.

Google Slides was not checked: there is no way to open a file in it
from this machine. The table is the standard object, which is what it
reads.

## 7. Main risks and disadvantages

- **Xenon's own picture of a table is plainer than PowerPoint's on this
  branch.** Long text in a cell is not wrapped, rows do not grow for
  wrapped text, lines in a cell are one text size apart (PowerPoint:
  1.2), table styles are not applied to text (a styled heading row's
  white bold text is drawn black and regular), and merged cells are
  drawn as separate cells. The unmerged fidelity line changes most of
  this. The field copies whatever the engine draws, so when the
  engine's table text changes, `dressCell` and `rowNeed` in the page
  have to follow it.
- **The row-height rule is in the page.** Another client of the engine
  that sets cell text gets no row growth unless it asks for it.
- **Typing in a cell replaces the whole cell's text**, in the look of
  its first run. A cell with mixed formatting made elsewhere loses the
  mix when it is typed in.
- **No cell formatting.** Fill, text size and colour of a cell cannot
  be changed in the editor yet.
- **Merged tables are second-class**: no adding or removing of rows
  and columns.
- **A table from another program keeps its table style**, which this
  branch's renderer applies to fills but not to text, so such a table
  can look different in Xenon and in PowerPoint until the fidelity
  line lands. The file itself is not changed by that.
- **Eight more ops** to keep true to the spec, each with its range
  checks and refusals.

## 8. Status

Accepted and implemented (2026-12-03).
