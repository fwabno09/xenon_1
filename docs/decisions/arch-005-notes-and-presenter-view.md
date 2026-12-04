# arch-005 — Where notes are typed, and how the presenter gets a view of their own

Date: 2026-12-03. Requested by the repo owner ("a notes strip under the
slide that saves as you type. "Present with notes" gives the audience
the slide and gives you the current slide, the next one, your notes in
large text, and a timer.").

## 1. Why the decision matters

Notes were typed in a box inside the Slide menu and kept only when a
button was pressed. In the show, the N key put them over the slide,
where the audience reads them too.

Three things had to be decided.

- **Where notes are typed and when they are kept.** A box that needs a
  button loses what was typed whenever the button is forgotten. A box
  that sends every letter makes one Undo step per letter.
- **How two people looking at two screens each get the right picture.**
  The audience needs the slide and nothing else. The presenter needs
  the slide, the next one, the notes and a clock. A web page has one
  window unless it opens another.
- **How a second window squares with SPEC-09.** VV-INV-2 says the
  viewer is local-only by default and emits nothing off the machine;
  until now the page's own test forbade it to open a window at all.
  VV-INV-1 says every slide picture is the engine's.

This record covers the notes strip, the two ways to present, and the
window the audience is given. It does not cover formatting inside notes,
printing notes, a countdown timer, or a laser pointer.

## 2. Options

For the notes:

- **N1. Keep the box in the Slide menu**, with its button.
- **N2. A strip under the slide; every letter is an edit.**
- **N3. A strip under the slide; what is typed is sent when the typing
  pauses (0.6 s) and when the strip is left.** It is sent quietly,
  with no redraw: notes are in no slide's picture. One visit to the
  strip is one step for Undo.

For the show with notes:

- **P1. One window.** Notes over the slide, as the N key already does.
- **P2. Two windows, the second another copy of the page**, opened on
  the page's own address in a "show only" mode, the two kept in step
  by messages between them.
- **P3. Two windows, the second a blank window that this page fills in
  and drives.** It is opened on no address (`window.open("")`), which
  gives a blank page belonging to this page; this page puts two images
  in it and runs the one show on them.
- **P4. Let the browser place the show on the second screen**
  (the Window Management or Presentation API).

For which window is whose (P2 and P3):

- **W1. The window the show is started from becomes the presenter's
  view**, and the new one is the audience's.
- **W2. The other way round.**

## 3. Pros and cons

| | For | Against |
| --- | --- | --- |
| N1 | Nothing to build | Typed notes are lost without the button; notes are out of sight while working on the slide |
| N2 | Nothing typed is ever unsent | One request and one Undo step per letter; Undo becomes useless for anything else after a paragraph of notes |
| N3 | Saves without being asked; Undo steps are visits, not letters; no redraw | For up to 0.6 s the engine is behind the strip, so everything that reads notes or saves must first ask the strip to send (six places) |
| P1 | No second window | The audience reads the notes; no next slide, no clock |
| P2 | Each window is an ordinary page | Two show states to keep in step; the second copy loads the whole editor to show one image; a way for the page to open an address, which VV-INV-2's test exists to rule out |
| P3 | One show state, one place it is run from; the window holds two images and a line of text; no address is ever loaded | The window lives only as long as this page; it can be refused by the browser, so the show must also work without it |
| P4 | The slide would go to the projector by itself | Asks the user for a permission; not available in every browser; the Presentation API shows an address, which is P2's problem again |
| W1 | The presenter stays where the keyboard already is; the new window is the one to drag to the other screen | The audience's window has to be moved and made full screen by hand |
| W2 | The show would stay full screen where it started | The presenter would have to find and arrange a new window while the audience watches |

## 4. Evaluation criteria

1. The audience never sees the notes.
2. Nothing typed in the strip is lost: not by a save, an Undo, a slide
   turn, another edit, or starting the show right after typing.
3. There is one show: the two windows cannot disagree about the slide.
4. VV-INV-1 holds: every slide picture in either window is the
   engine's.
5. VV-INV-2 holds: nothing leaves the machine, and the page gains no
   way to load an address.
6. The show works when a second window cannot be opened.
7. The plain full-screen show is unchanged.

## 5. Recommendation

**N3, P3 and W1**, with these rules:

- The strip sits between the slide and the slide arrows. It shows the
  engine's notes for the slide being looked at, except while it holds
  text that has not been sent. The box and button in the Slide menu
  are removed.
- A slide is identified by its own id, not its number, when its notes
  are sent: slides can be reordered while a send is waiting.
- Before another edit, a save (Ctrl+S, the autosave, Save a copy),
  leaving the deck, Undo or Redo, and the show, the strip sends what
  it holds and waits for the engine.
- Present keeps its meaning (the plain show, F). An arrow joined to it
  offers "Present full screen" and "Present with notes".
- With notes, the audience's window is asked for while the click is
  still being handled, before the show waits for anything: a browser
  opens a window for a page only then. The whole screen is not asked
  for in the presenter's window.
- The one show (`presentShow`, `swapIn`) puts the slide on the
  audience's two images while they have a window, and on this window's
  own otherwise. The presenter's "showing now" is the same picture.
  Transitions play where the audience is looking.
- Keys pressed in either window run the show. In the audience's
  window F fills the screen, as does a double-click, and Esc is left
  to the browser.
- If the window does not open, or is closed, the presenter's view goes
  on alone, says so, and offers a button that tries again.
- The audience's window is closed when the show ends, when the deck is
  closed, and when the page goes away.
- VV-INV-2's test is narrowed, not removed: the page may call
  `window.open` once, in one function, with the empty address, and
  that function may not give the window an address afterwards.

## 6. Why it is recommended

N1 fails criterion 2 and N2 makes Undo impractical. P1 fails criterion
1. P2 meets it but fails criterion 3 by construction (two states) and
weakens criterion 5: the page would have a way to open an address. P4
needs a permission the user would have to understand, and its fallback
is P2 or P3 anyway. P3 keeps one state and loads nothing: a blank
window of the page's own origin holds only what this page writes into
it, which are engine pictures.

W1 was chosen because the presenter's keyboard and attention are
already in the window they clicked in.

Measured on 2026-12-03, on this build:

- Notes typed in the strip were in the engine after the pause, and the
  strip, the page's record and the engine agreed. Turning to another
  slide straight after typing still sent them. Undo took back one
  visit to the strip per step. The autosave wrote them to the file.
- Typing in the strip set off no shortcut of the editor.
- The show with notes was run with a stand-in for the second window (a
  frame handed to the page in place of the window, because the test
  browser refuses windows asked for by automated input). In it the
  slide appeared, a slide's transition played, the hint went away once
  the show had moved, keys pressed there moved the show, and ending
  the show cleared the presenter's view and returned to the editor on
  the slide that was showing.
- With the window refused, the presenter's view worked alone and said
  so.
- The plain show still played transitions, showed notes on N and left
  on Esc.
- 15 page tests were added; the workspace suite stands at 3,436
  passed, 0 failed.

A real second window, opened by a person's click, was not seen in this
work.

## 7. Main risks and disadvantages

- **The second window is unproven on a real click.** A window opened
  blank from a click and filled in by its opener is long-standing
  browser behaviour, but it was exercised here only through the
  stand-in. A browser set to block pop-ups, or an embedded browser,
  may refuse it; the show then runs in one window.
- **The audience's window is placed by hand.** It has to be dragged to
  the other screen and double-clicked. A page cannot do that without
  a permission (P4).
- **A found fault in the plain show was fixed on the way**: the
  "Drawing slide N" message came up during any transition longer than
  0.3 s and stayed on the slide. Its timer is now put away as soon as
  the picture arrives.
- **A transition waits on the audience's window.** If that window is
  minimised, its animation may not finish until it is shown or the
  presenter moves on, and a slide timed to advance by itself waits
  with it.
- **The strip is plain text.** `set_slide_notes`, unchanged by this
  work, writes a slide's notes as plain text. Whether formatting
  inside notes made in another program survives being typed over was
  not checked.
- **Six places must remember to ask the strip to send.** A new feature
  that reads notes or writes the file has to do the same; the page
  tests pin the six.
- **The rule that the page opens no window is weaker by one case.**
  The test now pins that case exactly; a second `window.open`, or an
  address given to the audience's window, fails it.

## 8. Status

Accepted and implemented (2026-12-03).
