/// POST one transaction. Returns the parsed reply on success, null on
/// refusal -- and in both cases logs the engine's own bytes, because a
/// mutation UI that paraphrased a rejection would be hiding the one string
/// that says why.
async function postEdit(txn, label, group) {
  // Any other change while a crop is open: the crop is made first, so the
  // two do not pull the picture's frame two ways at once.
  if (cropping && label !== "set_picture_crop") await finishCrop(true);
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
  dirty = true;
  savedCopy = false;
  $("dirtyDot").hidden = false;
  $("saveTop").classList.add("dirty");
  stepTaken();
  // The document changed, so pictures of it are out of date -- but which?
  // An edit to something on a slide changes that slide's own part and no
  // other, and then only that slide's thumbnail is drawn again, keeping its
  // old picture until the new one is ready. Anything wider (slides added,
  // removed or reordered, the page size, a part that is not a slide) and
  // no picture can be trusted to be of the slide it sits on: those are all
  // dropped, below. Speaker notes are not in any picture.
  let touched = null;
  try {
    const parts = (JSON.parse(body).dirty_parts || []).filter((part) => !part.startsWith("/ppt/notesSlides/"));
    const at = parts.map((part) => slideFlags.findIndex((f) => f && f.part === part));
    if (at.every((i) => i >= 0)) touched = at;
  } catch (e) { /* not a result this page can read: every picture is redrawn */ }
  let reshaped = false;
  // Re-read the deck's own state, because an edit can now change the slide
  // COUNT (`add_slide`). The strip is sized from `slideCount`, so a stale
  // one would leave a new slide with no thumbnail and no way to reach it.
  // Asked of the server rather than predicted from the op, for the same
  // reason `/api/deck` reads the engine rather than a cache.
  try {
    const deck = await (await fetch("/api/deck")).json();
    paintHistory(deck);
    // A step through the history can land on the document as it was
    // opened, which has nothing left to save.
    if (deck.open && WHOLE_DOCUMENT_STEPS.has(label)) {
      dirty = !!deck.edited;
      $("dirtyDot").hidden = !dirty;
      $("saveTop").classList.toggle("dirty", dirty);
    }
    // A size change resizes every thumbnail and every overlay box, so
    // it has to re-measure exactly as a count change does.
    const sizeChanged = deck.open
      && (deck.slide_cx_emu !== slideCx || deck.slide_cy_emu !== slideCy);
    if (deck.open && (deck.slide_count !== slideCount || sizeChanged)) {
      slideCount = deck.slide_count;
      if (deck.slide_cx_emu > 0) slideCx = deck.slide_cx_emu;
      if (deck.slide_cy_emu > 0) slideCy = deck.slide_cy_emu;
      measureThumb();
      reshaped = true;
    }
  } catch (e) { /* the strip keeps its old count; the next open fixes it */ }
  // A slide moved: every picture is still a picture of its slide, so the
  // pictures move with them rather than all being drawn again.
  const moved = !reshaped ? reorderIn(txn) : null;
  if (moved) permuteThumbs(moved.from, moved.to);
  else if (touched && !reshaped) staleThumbs(touched);
  else dropThumbs();
  paintStrip();
  await showSlide(current);
  await loadShapes();
  await refreshSlideFlags();
  await typingFollowsEdit();
  try { return JSON.parse(body); } catch (e) { return null; }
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

