// --- Speaker notes, under the slide -----------------------------------------------
//
// The strip under the slide holds what to say on it. What is typed there
// goes to the engine when the typing pauses and when the strip is left
// (`set_slide_notes`), quietly: notes are in no slide's picture, so nothing
// is drawn again. One visit to the strip is one step back for Undo.
//
// Notes are the engine's, like everything else in the document: the strip
// shows what the engine last reported for the slide, except while it holds
// text the engine has not been sent yet.
// ---------------------------------------------------------------------------

/// How long the typing has to pause before what was typed is sent.
const NOTES_PAUSE_MS = 600;
/// Notes typed and not yet sent: which slide they are for (`id`, the
/// slide's own id), what they now are (`text`), the step they belong to
/// for Undo (`group`), and the timer that will send them.
let notesDirty = null;
/// How many sends are on their way, and the queue they take turns on.
let notesBusy = 0;
let notesLane = Promise.resolve();
/// The slide whose notes the strip is showing, by the slide's own id.
let notesShown = null;
/// The step for Undo that this visit to the strip is.
let notesGroup = null;
/// Which deck the strip is working on: a send that was queued for a deck
/// that has since been closed is not made.
let notesDeck = 0;

/// The notes of slide `n` as the engine last reported them.
function notesOf(n) {
  const f = slideFlags[n];
  return (f && f.notes) || "";
}

/// Text as notes can hold it: one line feed between lines, and nothing
/// else that is neither a letter nor a tab.
function cleanNotes(value) {
  return String(value).replace(/\r\n?/g, "\n").replace(/[\x00-\x08\x0b-\x1f\x7f]/g, "");
}

/// The strip shows the notes of the slide being looked at. What has been
/// typed outranks what the engine last reported, until it has been sent.
function paintNotesStrip() {
  const box = $("notesStrip");
  $("notesBar").hidden = slideCount === 0;
  if (slideCount === 0) return;
  const f = slideFlags[current];
  const id = f ? f.id : null;
  // Until the engine has said what the slide's notes are, there is
  // nothing to type on top of.
  box.readOnly = !f;
  // Turned to another slide: what was typed for the one left is sent.
  if (notesDirty && notesDirty.id !== id) sendNotes();
  if (notesShown === id && (notesDirty || notesBusy)) return;
  const text = notesOf(current);
  if (box.value !== text) box.value = text;
  notesShown = id;
}

/// Something was typed in the strip: it is sent when the typing pauses.
function notesTyped() {
  const f = slideFlags[current];
  if (!f) return;
  if (!notesGroup) notesGroup = newGroup("notes");
  if (notesDirty) {
    if (notesDirty.id !== f.id) sendNotes();
    else clearTimeout(notesDirty.timer);
  }
  notesDirty = {
    id: f.id, text: cleanNotes($("notesStrip").value), group: notesGroup,
    timer: setTimeout(sendNotes, NOTES_PAUSE_MS),
  };
  notesShown = f.id;
}

/// Send the notes that were typed, in their turn. The slide is found
/// again by its own id: it may have another number by then.
function sendNotes() {
  const d = notesDirty;
  if (!d) return notesLane;
  clearTimeout(d.timer);
  notesDirty = null;
  notesBusy++;
  const deck = notesDeck;
  notesLane = notesLane.then(async () => {
    try {
      const at = deck === notesDeck ? slideFlags.findIndex((f) => f && f.id === d.id) : -1;
      if (at < 0 || notesOf(at) === d.text) return;
      const sent = await sendTxn([{ set_slide_notes: { slide: at, text: d.text } }], "set_slide_notes", d.group);
      // The engine keeps notes exactly as they are sent: what it holds
      // now is what was typed.
      if (sent && deck === notesDeck && slideFlags[at] && slideFlags[at].id === d.id) slideFlags[at].notes = d.text;
    } finally {
      notesBusy--;
      // Nothing more on its way: the strip shows the engine's notes again.
      if (!notesBusy && !notesDirty) paintNotesStrip();
    }
  }).catch(() => {});
  return notesLane;
}

/// Everything typed in the strip has reached the engine: asked for before
/// anything that saves the document, steps through its history, or shows
/// the notes somewhere else.
function settleNotes() {
  if (notesDirty) sendNotes();
  return notesLane;
}

/// The deck is closed, or another has taken its place: nothing typed for
/// the old one is sent to the new.
function dropNotes() {
  if (notesDirty) clearTimeout(notesDirty.timer);
  notesDirty = null;
  notesShown = null;
  notesGroup = null;
  notesDeck++;
  paintNotesStrip();
}

/// The strip was left: what it holds is sent, and the next visit is
/// another step for Undo.
function notesLeft() {
  sendNotes();
  notesGroup = null;
}

/// Keys in the strip. Esc leaves it; everything else is typing.
function notesKeyDown(e) {
  if (e.key !== "Escape") return;
  e.preventDefault();
  e.stopPropagation();
  $("notesStrip").blur();
}
