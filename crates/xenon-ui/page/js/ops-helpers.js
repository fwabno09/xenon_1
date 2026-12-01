/// Re-read the deck and, when a caller names one, land on `index`,
/// clamped into range.
///
/// Every lifecycle op changes the slide COUNT or the ORDER, so the strip,
/// the counter and the cached count all have to come from the engine
/// again -- a repaint of the current slide alone would leave the page
/// describing a deck that no longer exists.
///
/// **`index` is optional, and that is the fix for the counter reading
/// "NaN / 4" on every load.** This file used to declare `refreshDeck`
/// TWICE -- a no-argument one up by `applyDeck` and this one. Two
/// function declarations of the same name in one classic script are not
/// an error: the later simply wins. So the page's own boot call,
/// `refreshDeck()`, reached THIS function with `index === undefined`,
/// and `Math.min(undefined, n)` is `NaN`, so `current` became `NaN` the
/// moment the deck finished loading. The counter said so; what it cost
/// was every feature that indexes by the current slide -- the shape list
/// came back as a raw `E_QUERY` record, which is to say the whole edit
/// panel was dead on arrival until the user clicked a thumbnail.
///
/// The duplicate is gone and the clamp now runs only for a caller that
/// actually named a slide. `applyDeck` already lands on slide 0, so the
/// boot path needs no index and asks for no second render.
async function refreshDeck(index) {
  const state = await (await fetch("/api/deck")).json();
  applyDeck(state);
  if (slideCount > 0 && Number.isInteger(index)) {
    await showSlide(Math.max(0, Math.min(index, slideCount - 1)));
  }
}

// ---------------------------------------------------------------------------
// The twelve later ops. Each is the same three steps -- read a field,
// refuse an empty one here rather than at the engine, post one op -- so
// they share two helpers instead of twelve near-identical bodies.
// ---------------------------------------------------------------------------

/// Post one op against the selected RUN.
async function runOp(op, fields) {
  if (!selectedId) return;
  await postEdit({ ops: [{ [op]: { target: runTarget(), ...fields } }] }, op);
}

/// Post one paragraph-spacing op, whose value is percent OR points.
///
/// The two are a choice in the document and a choice here: the op
/// refuses a request naming both, so the caller picks one field.
async function spacingOp(op, field, raw) {
  if (!selectedId) return;
  const n = Math.round(Number(raw));
  if (!Number.isFinite(n) || String(raw).trim() === "") {
    logEdit(`Enter a value in ${field} first`, "bad");
    return;
  }
  await postEdit(
    { ops: [{ [op]: { target: paraTarget(), [field]: n } }] },
    op
  );
}

/// Post one op against the selected PARAGRAPH or the shape itself.
async function shapeOp(op, target, fields) {
  if (!selectedId) return;
  await postEdit({ ops: [{ [op]: { target, ...fields } }] }, op);
}

async function applyFont() {
  const typeface = $("tFont").value.trim();
  if (!typeface) { logEdit("Enter a font name first", "bad"); return; }
  await runOp("set_run_font", { typeface });
}

async function applyHl() {
  const hex = normHex("tHl");
  if (!hex) { logEdit("Highlight must be a six-digit hex value, such as FFEB3B", "bad"); return; }
  await runOp("set_run_highlight", { color_rgb: hex });
}

async function applySpc() {
  const v = intOrNull("tSpc");
  if (v === null) { logEdit("Enter a letter spacing in hundredths of a point", "bad"); return; }
  await runOp("set_run_spacing", { spacing_centipt: v });
}

async function applyBase() {
  const v = intOrNull("tBase");
  if (v === null) { logEdit("Enter a baseline shift, such as 30000 for superscript", "bad"); return; }
  await runOp("set_run_baseline", { baseline_pct1000: v });
}

