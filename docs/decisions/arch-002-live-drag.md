# arch-002 — What is shown while a shape is held

Date: 2026-12-02. Requested by the repo owner ("go through every editing
feature ... optimize for smoothness").

## 1. Why the decision matters

Dragging a shape is the most common gesture in a slide editor. In Xenon
only the shape's outline followed the pointer; the shape itself stayed
where it was until it was let go, the edit applied and the slide drawn
again (measured: ~140 ms on a 13-slide, 7.5 MB deck), and then jumped.
Resizing and turning were the same.

What may be shown instead is constrained by VV-INV-1 (SPEC-09): the
viewer is never a second rendering implementation, and slide pixels come
from the engine. The page has no drawing surface and a test forbids one.
So the question is not only how to make a held shape follow the pointer,
but how to do it with the engine's pixels and nothing else.

This decision covers what the stage shows during a drag, a resize, a
turn and an arrow-key move. It does not cover how fast the engine draws
a slide, nor what the typing field shows (decided earlier).

## 2. Options

- **A. Outline only** (as it was): the page moves a box; the picture
  changes after the edit.
- **B. Ask the engine for the whole slide at every step**: a "what
  would it look like" render (`preview_png`) requested as fast as it can
  be answered, each answer shown as it arrives.
- **C. Layers**: once per drag the engine renders the slide without the
  held shapes, and the held shapes by themselves (what one render has
  that the other has not); the page lays one over the other and moves
  the second with CSS.
- **D. The page draws the shape itself** (canvas or SVG), from the model.
- **E. C for moving, turning and resizing a picture; B for a change that
  re-lays a shape out** (resizing a text box, dragging a line's end).

## 3. Pros and cons

| | For | Against |
| --- | --- | --- |
| A | Nothing to build; trivially within VV-INV-1 | The shape does not move with the hand; every drag ends in a jump |
| B | Every frame is a true render: text is seen re-wrapping; no compositing | ~120 ms a frame on the measured deck, so about 8 frames a second, trailing the pointer; cost grows with the slide |
| C | The shape follows the pointer at the display's frame rate; engine pixels only | A cut-out's edge pixels carry what was behind them (a rim one pixel wide); a see-through shape cannot be cut out truly; stretching the cut-out of a text box would stretch its text |
| D | Fast, and free of the engine's speed | A second renderer: exactly what VV-INV-1 forbids, and it would drift from the engine |
| E | Each kind of change is shown the way that is true for it | Two mechanisms to keep working instead of one |

## 4. Evaluation criteria

1. VV-INV-1 holds, structurally (no drawing surface in the page).
2. What is shown while the pointer is down is what the slide will be
   when it is let go, or visibly close to it.
3. The shape keeps up with the pointer.
4. The document is never changed by showing a possibility.
5. Cost on a single engine: work done ahead of need must not hold up
   the edit the person then makes.

## 5. Recommendation

**E**, with these rules:

- The layers and previews are engine renders served byte for byte
  (`Engine::lift_job`, `Engine::preview_job`; `/api/lift`,
  `/api/preview`). The page lays them out and moves one; it draws none.
- Laid back in order with nothing moved, the layers are the slide's own
  render pixel for pixel (tested), so a drag begins on exactly the
  picture that was there.
- Shapes drawn over the held ones go in a third layer, so a shape
  dragged under another is seen to go under it.
- Layers are of one state of the document. Every applied edit moves the
  document on, and layers of an earlier state are never put on the
  stage; they come off when the engine's render of the finished edit is
  on it.
- Both are jobs run away from the engine's lock, so fetching them when
  the pointer merely rests on a shape cannot delay an edit.

## 6. Why it is recommended

A is ruled out by criterion 3 and D by criterion 1. Between B, C and E:
C meets criterion 3 where B does not (a frame rate set by the display
against one set by the engine), and B meets criterion 2 where C cannot
(text re-wrapping in a box being resized). E uses each where it is the
true picture: a move, a turn and a picture's resize ARE the same pixels
transformed; a text box's resize is not. Measured on the deck above:
layers ready ~110-130 ms after the pointer comes to rest on a shape; a
preview frame ~120 ms.

## 7. Main risks and disadvantages

- **The cut-out is not a true alpha matte.** Edge pixels are kept whole
  with the old background mixed in; over a very different background a
  one-pixel rim can show until the shape is let go. A shape whose fill
  is partly see-through is left in the backdrop when it lies over the
  held one, so a shape dragged beneath it floats over it during the drag
  and settles under it afterwards.
- **A shape that draws exactly what is behind it has no cut-out** (a box
  filled with the background's own colour): it is shown by its outline
  only, as before.
- **A picture that runs past the slide's edge is cut at the edge** in
  its layer, until it is let go.
- **Two mechanisms.** The rule for which applies (`liftFits`) is one
  function, and a wrong answer shows a stretched preview rather than a
  wrong document; but it is a second path to test.
- **Memory.** A job copies the document's bytes (7.5 MB on the measured
  deck) for the length of one render.
- If the engine's render time grows, B's frame rate falls with it. The
  layers are then not fetched ahead of need (over 350 ms a render), only
  when a drag starts.

## 8. Status

Accepted and implemented (2026-12-02).
