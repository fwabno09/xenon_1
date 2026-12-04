# arch-003 — What a new slide is made of, and who draws "Click to add title"

Date: 2026-12-03. Requested by the repo owner ("Slide layouts: New slide
opens a small picker ... The slide arrives with boxes in the right
places, in the theme's fonts and colours. Empty boxes don't show when
presenting.").

## 1. Why the decision matters

Until now "New slide" gave an empty slide, and every text box on it was
drawn by hand. Slides made that way do not line up with each other, and
do not follow the theme: a box drawn by hand carries its own place, size
and font.

Two things had to be decided, and they constrain each other.

- **What the slide is in the file.** A .pptx has a mechanism for exactly
  this: a slide is made on a *layout*, and its boxes are *placeholders*
  that take their place and text style from that layout, its master and
  the theme. Whether Xenon uses that mechanism, or imitates its result,
  decides whether PowerPoint and Google Slides see a "title slide" or a
  slide with two text boxes on it.
- **What an empty box looks like in the editor.** An empty placeholder
  draws nothing. Something has to say "Click to add title", and it must
  never be in the slide show, a thumbnail or the saved file. VV-INV-1
  (SPEC-09) bounds the answer: the viewer is not a second rendering
  implementation, and slide pixels come from the engine.

This record covers the five kinds of slide the picker offers, what a new
presentation opens on, and the prompts. It does not cover changing the
layout of a slide that already exists, or editing layouts and masters.

## 2. Options

For the slide:

- **A. Boxes drawn by the page.** The page sends `add_shape` for each
  box of the chosen kind, at places it works out itself.
- **B. Placeholders on whatever layout slide 1 uses.** The engine adds
  title and body placeholders to the slide; the layout is not chosen.
- **C. The deck's own layout of that kind, built if it has none.** The
  engine looks, on the master of the slide being shown, for a layout
  that is the kind asked for (`p:sldLayout@type`, or failing that the
  placeholders it holds). If there is none it builds one on that master
  and the deck keeps it. The slide is made from the layout, with one
  empty placeholder for each of the layout's.
- **D. A fixed set of layouts shipped with Xenon**, copied into every
  deck that is given a slide.

For the prompt:

- **P1. Real text in the box**, removed when the box is typed in.
- **P2. The engine draws it**, in an "editing" render of the slide.
- **P3. The page draws it over the engine's picture**, as chrome like
  the selection frame, from what the engine says about each empty box.

## 3. Pros and cons

| | For | Against |
| --- | --- | --- |
| A | Nothing new in the engine | The boxes are ordinary shapes: they do not follow the theme or the layout, other programs see no title, and the page would hold layout geometry the engine knows better |
| B | Small engine change | Every kind lands on one layout, so the boxes have that layout's places whatever was asked for; two columns cannot be said at all |
| C | Slides of a kind share one layout, so they line up and follow the theme; other programs see the kind by name; a deck's own design is used where it has one | The most engine work; "which layout is this kind" is a judgement on decks whose layouts carry no type; a built layout is something added to the deck that the person did not ask for by name |
| D | Predictable: the same boxes in every deck | Ignores the deck's own design, which is the thing "in the theme's fonts and colours" asks to be kept; grows every deck by a master and its layouts |
| P1 | Simple; shows everywhere | It is slide content: it would be in the slide show, the thumbnails and the file, which the request rules out |
| P2 | Engine pixels only; exact text metrics | A second mode of rendering to keep true to the first; every picture of a slide would have to say which mode it is; the engine draws words that are not in the document |
| P3 | Nothing reaches the document or any engine picture, by construction; no new render mode | The browser, not the engine, sets the prompt's glyphs and line breaks, so it is close to where typed text lands rather than exactly there |

## 4. Evaluation criteria

1. Slides of one kind line up with each other and follow the theme,
   including a theme chosen later.
2. PowerPoint opens the result and sees the kind (layout name,
   placeholder types), not loose text boxes.
3. A deck's own design is used where it has one.
4. A prompt can never be in a slide show, a thumbnail, an export or a
   saved file.
5. VV-INV-1 holds: no slide content is drawn by the page.
6. The op surface grows additively (DM-REQ-17).

## 5. Recommendation

**C with P3**, with these rules:

- The op is `add_slide{layout, near}` (op set 0.27): `layout` names a
  kind (`title`, `title_text`, `two_columns`, `picture_caption`,
  `blank`), `near` the slide whose master the new slide is to share.
  With neither field the op does what it always did.
- The search stays on the near slide's master. Only a master with no
  title and body of its own sends it on to the deck's other masters.
- A built layout places its boxes from the master's own title and body
  placeholders and says nothing about fonts, sizes or colours, so those
  stay the master's and the theme's. Only where the master has neither
  does it give a size and the theme's face by reference. It never
  writes a colour.
- The engine answers, for every text body on a slide, where its text
  sits and what typing in it while empty will look like
  (`slide_shapes_json` → `text_boxes`). The prompt is drawn from that
  answer alone, on the selection overlay, and nothing about it is ever
  sent to the engine.
- A new presentation opens on a title slide made by the same op, and is
  then reopened from the resulting bytes, so that it starts unedited
  and with nothing to undo.

## 6. Why it is recommended

A and B fail criterion 1 or 2: A's boxes are not placeholders, and B
cannot place two columns. D fails criterion 3. Between the prompt
options, P1 fails criterion 4 outright, and P2 meets it only by
discipline (every caller must ask for the right mode), where P3 meets
it by construction: the prompt exists only in the page's overlay, which
the slide show and the strip do not have.

P3 is within VV-INV-1 on the same footing as the selection frame and
the typing field: it shows nothing that is in the document. Its size,
face, colour, alignment and vertical place are the engine's answers.

Measured on 2026-12-03 with the installed PowerPoint, on decks written
by this build:

- A new presentation, the five kinds added to it empty, the five kinds
  with text typed and a picture placed, and a 13-slide deck exported
  from Google Slides with the five kinds added and filled: PowerPoint
  opened all four.
- On the new presentation PowerPoint names the layouts "Title Slide",
  "Title and Text", "Two Columns", "Picture with Caption" and "Blank",
  and reports the boxes as its own placeholder types (centre title,
  subtitle, title, body).
- On the Google Slides deck three kinds were found among the deck's own
  layouts (`TITLE`, `TITLE_AND_BODY`, `TITLE_AND_TWO_COLUMNS`) and one,
  the picture with a caption, was built; the new slides took that
  deck's sizes (a 52 pt title against 60 pt in the new presentation).

## 7. Main risks and disadvantages

- **Which layout is "the kind" is a judgement.** A layout is recognised
  by its declared type, and otherwise by the placeholders it holds. A
  deck whose designer made an unusual layout may be given a built one
  beside it, where a person would have picked the designer's.
- **Built layouts stay in the deck**: at most one per kind per master.
  They are visible to anyone who opens the layout list in PowerPoint.
- **A picture put in a picture box replaces the box.** The picture is
  an ordinary picture at the box's place, cropped to fill it; it is no
  longer bound to the layout, so a later change to the layout does not
  move it. PowerPoint keeps such a picture as a placeholder.
- **The prompt is set by the browser.** Its line breaks and glyph
  shapes can differ from the engine's, most visibly for a long prompt
  in a narrow box. It is the first chrome that looks like slide text,
  and the rule that keeps it chrome — it shows nothing that is in the
  document — has to be kept by whoever changes it next.
- **Empty boxes in decks made elsewhere now show.** Any deck's empty
  placeholders get a dashed outline and a prompt in the editor, where
  they used to be invisible. They are still absent from the slide show.
- **New slides go to the end of the deck**, not after the slide being
  shown. That is the op's existing behaviour and was not changed here.
- **Bulleted prompts follow this branch's engine**, which draws a
  bullet to the left of the box's text edge. When the unmerged fidelity
  line changes where bulleted text sits, the prompt's rule
  (`.phLine.bul`) has to follow it.
- **Only the six placeholder kinds the five layouts use are prompted**
  (title, centre title, subtitle, body, content, picture). An empty
  chart, table or media placeholder in a deck made elsewhere gets no
  prompt.
- **The older, kind-less `add_slide` read `slide1.xml` by name**, and a
  new presentation no longer has a part of that name. It now falls
  back to the first slide in presentation order when that part is
  gone; decks it accepted before are answered as before.

## 8. Status

Accepted and implemented (2026-12-03).
