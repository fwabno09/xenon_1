/// Delete the slide being viewed. Not asked first: Undo brings it back.
async function deleteSlide() {
  if (slideCount <= 1) {
    logEdit("This is the only slide; a presentation must keep at least one", "bad");
    return;
  }
  if (typing || cellTyping || typingStop) await stopTyping();
  const wasAt = current;
  // The slide that was here is gone, so there is no "stay where you
  // were": whatever now occupies this position is shown, or the new last.
  const gone = await postEdit({ ops: [{ delete_slide: { slide: current } }] }, "delete_slide", null,
    { land: () => wasAt });
  if (gone) setStatus(`Slide ${wasAt + 1} deleted \u2014 Ctrl+Z brings it back`);
}

/// Copy the slide being viewed, and follow the copy.
async function duplicateSlide() {
  const wasAt = current;
  if (typing || cellTyping || typingStop) await stopTyping();
  // The copy is inserted directly after the source, so that is where to go.
  await postEdit({ ops: [{ duplicate_slide: { slide: current } }] }, "duplicate_slide", null,
    { land: () => wasAt + 1 });
}

/// Move the slide being viewed to `to` (0-based).
async function moveSlide(to) {
  await reorderSlide(current, to);
}

/// Move slide `from` to `to` (both 0-based), and go to it: a person who
/// moved a slide wants to be looking at it, wherever it now is.
async function reorderSlide(from, to) {
  if (to === from) return;
  if (to < 0 || to >= slideCount) {
    logEdit(`There is no slide ${to + 1}; this presentation has ${slideCount}`, "bad");
    return;
  }
  if (typing || cellTyping || typingStop) await stopTyping();
  const done = await postEdit({ ops: [{ reorder_slide: { slide: from, to } }] }, "reorder_slide", null,
    { land: () => to });
  if (!done) return;
  setStatus(`Slide moved to position ${to + 1} \u2014 Ctrl+Z puts it back`);
}

/// The one slide a transaction moves, as `{from, to}`; null for anything
/// else.
function reorderIn(txn) {
  const ops = (txn && txn.ops) || [];
  const op = ops.length === 1 && ops[0] && ops[0].reorder_slide;
  if (!op || !Number.isInteger(op.slide) || !Number.isInteger(op.to)) return null;
  return { from: op.slide, to: op.to };
}

/// Where the slide at `k` is after the slide at `from` moved to `to`.
function slideAfterMove(k, from, to) {
  if (k === from) return to;
  if (from < to && k > from && k <= to) return k - 1;
  if (to < from && k >= to && k < from) return k + 1;
  return k;
}

/// The slide at `from` moved to `to`: every picture, mark and the slide
/// being looked at go with their slides. The strip's rows stay where they
/// are and are handed the pictures now theirs, which they already hold --
/// so the strip shows the move at once, with nothing drawn again.
function permuteThumbs(from, to) {
  const at = (k) => slideAfterMove(k, from, to);
  const cache = [...thumbCache].map(([k, url]) => [at(k), url]);
  const ver = [...thumbVer].map(([k, v]) => [at(k), v]);
  const stale = [...thumbStale].map(at);
  thumbCache.clear();
  thumbVer.clear();
  thumbStale.clear();
  for (const [k, url] of cache) thumbCache.set(k, url);
  for (const [k, v] of ver) thumbVer.set(k, v);
  for (const k of stale) thumbStale.add(k);
  // Pictures being drawn were asked for by position: a slide that has
  // moved would have its picture land on another. They are let go.
  thumbQueue.length = 0;
  thumbInFlight.clear();
  thumbGen++;
  if (slideFlags.length === slideCount) {
    const flags = slideFlags.slice();
    const [mark] = flags.splice(from, 1);
    flags.splice(to, 0, mark);
    slideFlags = flags;
  }
  current = at(current);
}

