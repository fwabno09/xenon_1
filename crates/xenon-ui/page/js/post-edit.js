/// POST one transaction. Returns the parsed reply on success, null on
/// refusal -- and in both cases logs the engine's own bytes, because a
/// mutation UI that paraphrased a rejection would be hiding the one string
/// that says why.
///
/// `opts.land(result)` names the slide to be on afterwards, for an edit
/// that adds, removes or moves slides; without it the page stays where it
/// is.
async function postEdit(txn, label, group, opts) {
  // Any other change while a crop is open: the crop is made first, so the
  // two do not pull the picture's frame two ways at once.
  if (cropping && label !== "set_picture_crop") await finishCrop(true);
  // Notes typed under the slide are sent before any other change, so the
  // changes reach the engine in the order they were made.
  if (notesDirty) await settleNotes();
  let res, body;
  try {
    res = await fetch("/api/edit", { method: "POST", body: JSON.stringify(withGroup(txn, group)) });
    body = await res.text();
  } catch (e) {
    logEdit(`${opLabel(label)} \u2014 could not reach the viewer: ${e}`, "bad");
    return null;
  }
  if (!res.ok) {
    const why = refusalReason(body);
    logEdit(`${opLabel(label)} \u2014 not applied: ${why}`, "bad", body);
    setStatus(`${opLabel(label)} was not applied`);
    return null;
  }
  logEdit(`${opLabel(label)} \u2014 applied`, "good", body);
  noteEdited();
  let result = null;
  try { result = JSON.parse(body); } catch (e) { /* not a result this page can read */ }
  await redrawAfter(txn, label, result, opts);
  return result;
}

/// An edit was applied: the document has changes that are in no file yet,
/// and there is a step to take back.
function noteEdited() {
  docRev++;
  dirty = true;
  savedCopy = false;
  $("dirtyDot").hidden = false;
  $("saveTop").classList.add("dirty");
  stepTaken();
}

/// The ops after which the slides themselves may be other slides: more or
/// fewer of them, in another order, on another size of page, or the whole
/// document at another of its versions.
const SLIDE_SET_OPS = new Set([
  "add_slide", "delete_slide", "duplicate_slide", "reorder_slide", "set_slide_size", "set_theme",
  "undo", "redo", "reset_all",
]);

function changesSlideSet(txn) {
  return ((txn && txn.ops) || []).some((op) => Object.keys(op || {}).some((name) => SLIDE_SET_OPS.has(name)));
}

/// The slide a changed part belongs to, as its index; -1 for a part that
/// is in no slide's picture (its notes, an image file put into the
/// package, the package's list of types); null for a part this page
/// cannot place, after which no picture can be trusted.
function slideOfPart(part) {
  if (part.startsWith("/ppt/notesSlides/") || part.startsWith("/ppt/media/")) return -1;
  // Which slides there are and in what order: no slide's own picture.
  if (["/[Content_Types].xml", "/ppt/presentation.xml", "/ppt/_rels/presentation.xml.rels"].includes(part)) return -1;
  // A slide's relationships are part of how it is drawn (its pictures).
  const rels = /^\/ppt\/slides\/_rels\/([^/]+)\.rels$/.exec(part);
  const own = rels ? "/ppt/slides/" + rels[1] : part;
  const at = slideFlags.findIndex((f) => f && f.part === own);
  return at >= 0 ? at : null;
}

/// The slides whose pictures an edit changed, by index; null when it
/// changed something that is not one slide's own.
function touchedSlides(result) {
  if (!result) return null;
  const at = (result.dirty_parts || []).map(slideOfPart);
  if (at.some((i) => i === null)) return null;
  return [...new Set(at.filter((i) => i >= 0))];
}

/// The server's account of the deck, or null when it cannot be had.
async function fetchDeckState() {
  try {
    return await (await fetch("/api/deck")).json();
  } catch (e) {
    return null;
  }
}

/// Take from the server's account of the deck what an edit can change
/// about the deck as a whole: whether there are steps to take back or
/// again, its theme, and -- after a step through the history, which can
/// land on the document as it was opened -- whether anything is unsaved.
function noteDeck(deck, label) {
  if (!deck || !deck.open) return;
  paintHistory(deck);
  noteTheme(deck);
  if (WHOLE_DOCUMENT_STEPS.has(label)) {
    dirty = !!deck.edited;
    $("dirtyDot").hidden = !dirty;
    $("saveTop").classList.toggle("dirty", dirty);
  }
}

/// Bring the page up to date with an edit the engine has just applied.
///
/// The picture of the slide being looked at is asked for first, and the
/// shapes on it right behind; thumbnails wait until that picture is in
/// (`holdThumbs`). It used to go one thing after another -- the deck, the
/// thumbnail, the slide, each shape, every slide's marks -- and the slide
/// itself came second to its own thumbnail.
async function redrawAfter(txn, label, result, opts) {
  const before = slideFlags[current] && slideFlags[current].id;
  holdThumbs();
  let shapes;
  let touched = null;
  try {
    const deckAsked = fetchDeckState();
    if (changesSlideSet(txn)) {
      await slidesChanged(txn, label, result, await deckAsked);
    } else {
      // Which slides there are cannot have changed: what the deck says of
      // itself is taken when it arrives, and nothing waits for it.
      deckAsked.then((deck) => noteDeck(deck, label));
      touched = touchedSlides(result);
      // Pictures that may be out of date stay up until their new ones are
      // drawn: all of them, when what changed cannot be placed.
      staleThumbs(touched || [...Array(slideCount).keys()]);
    }
    // Where to be afterwards: where the caller says; else with the slide
    // that was being looked at, wherever it now is (a step back through
    // the history can move it); else at the same place in the deck.
    const follow = before ? slideFlags.findIndex((f) => f && f.id === before) : -1;
    const land = opts && opts.land ? opts.land(result) : follow >= 0 ? follow : current;
    const target = Math.max(0, Math.min(Number.isInteger(land) ? land : current, slideCount - 1));
    const after = slideFlags[target] && slideFlags[target].id;
    // The same place in the deck can hold another slide now (the one that
    // was here was deleted): that is a slide turned to, not drawn again.
    const drawn = showSlide(target, { turned: !!before && !!after && before !== after, shapes: false });
    shapes = loadShapes();
    await drawn;
  } finally {
    releaseThumbs();
  }
  await shapes;
  await marksAfter(touched, changesSlideSet(txn));
  await typingFollowsEdit();
}

/// After an edit that may have changed which slides there are: take the
/// deck's count and page size, read what each slide now is, and carry
/// every picture that is still good to where its slide went.
async function slidesChanged(txn, label, result, deck) {
  noteDeck(deck, label);
  let sized = false;
  if (deck && deck.open) {
    sized = deck.slide_cx_emu !== slideCx || deck.slide_cy_emu !== slideCy;
    slideCount = deck.slide_count;
    if (deck.slide_cx_emu > 0) slideCx = deck.slide_cx_emu;
    if (deck.slide_cy_emu > 0) slideCy = deck.slide_cy_emu;
    // A size change resizes every thumbnail and every overlay box, and a
    // count change can bring the strip a scrollbar: both re-measure.
    measureThumb();
    if (sized) sizeStage();
  }
  // One slide moved: every picture is still a picture of its slide, so
  // the pictures move with them and nothing is drawn again.
  const moved = !sized ? reorderIn(txn) : null;
  if (moved && slideFlags.length === slideCount) {
    permuteThumbs(moved.from, moved.to);
    return;
  }
  const was = slideFlags;
  const now = await fetchSlideFlags();
  if (now) slideFlags = now;
  if (!now || sized) dropThumbs();
  else {
    rekeyThumbs(was, now);
    // Of the pictures carried over, those of slides the edit changed are
    // drawn again -- every one, when it changed something they all share.
    staleThumbs(touchedSlides(result) || [...Array(slideCount).keys()]);
  }
  current = Math.max(0, Math.min(current, slideCount - 1));
}

/// The slides' marks after an edit. An edit to the slide being shown had
/// them read with its shapes (`loadShapes`); another slide an edit
/// touched is read by itself; and when what changed cannot be placed,
/// every slide is read.
async function marksAfter(touched, slideSet) {
  if (slideSet) {
    paintStrip();
    paintSlideControls();
    return;
  }
  if (!touched || slideFlags.length !== slideCount) {
    await refreshSlideFlags();
    return;
  }
  await Promise.all(touched.filter((i) => i !== current).map(refreshSlideFlag));
}

/// An edit that drew the slide again while text is being typed -- one made
/// from the Text dropdown, say. The typing field is covering that text, so
/// it has to show the change too; and where the edit changed the text
/// itself (a paragraph added or removed there), the field takes the
/// engine's text, or the next commit of typing would quietly put the old
/// text back. Typing the engine has not been sent yet is the one thing
/// that outranks it: that is kept, and sent in its turn.
async function typingFollowsEdit() {
  const t = typing;
  if (!t) return;
  const unsent = typeValue() !== modelText(t.base);
  const model = await fetchTextModel(t.id);
  if (!model || typing !== t) return;
  t.base = model;
  t.stale = false;
  if (!unsent && typeValue() !== modelText(model)) {
    fillTypeBox(model, true);
    t.value = typeValue();
    const end = t.value.length;
    t.sel = [Math.min(t.sel[0], end), Math.min(t.sel[1], end)];
    layoutTypeBox();
    if (document.activeElement === $("typeBox")) setTypeSel(t.sel[0], t.sel[1]);
    return;
  }
  restyleTypeBox(t, false);
}

