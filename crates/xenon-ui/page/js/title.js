// --- The presentation's name ----------------------------------------------------
//
// The name at the top is the presentation's title, and is where it is
// renamed: click it, type, and press Enter (or click away). A presentation
// with a file has the file renamed, in the same folder, and is saved there
// from then on; one with no file yet keeps the name for its first save.
// Esc leaves the name as it was. Downloads are named after it.

/// The presentation's title as last shown ("" for a new one not yet named).
let deckTitle = "";

function showTitle(title, path) {
  const el = $("deckName");
  deckTitle = String(title || "");
  el.hidden = false;
  el.value = deckTitle || "Untitled presentation";
  el.dataset.was = el.value;
  el.title = path && path !== UNSAVED_PATH
    ? `${path}\nClick to rename`
    : "Click to name this presentation";
  document.title = (deckTitle || "Untitled") + " \u2014 Xenon";
}

async function renameDeck() {
  const el = $("deckName");
  const wanted = el.value.trim();
  if (!wanted || wanted === el.dataset.was) {
    el.value = el.dataset.was || "";
    return;
  }
  let res, body;
  try {
    res = await fetch("/api/rename", { method: "POST", body: wanted });
    body = await res.json().catch(() => ({}));
  } catch (e) {
    el.value = el.dataset.was || "";
    setStatus("Could not rename: " + e);
    return;
  }
  if (!res.ok) {
    el.value = el.dataset.was || "";
    const why = String(body.error || "It could not be renamed");
    // Said where the name is, and on the status line: the name is put
    // back as it was, outlined for a moment.
    setStatus("Not renamed — " + why);
    el.title = why;
    el.classList.add("bad");
    setTimeout(() => el.classList.remove("bad"), 2500);
    return;
  }
  openPath = body.path;
  $("path").value = body.path;
  showTitle(body.title, body.path);
  setStatus(body.path === UNSAVED_PATH
    ? `Named \u201c${body.title}\u201d \u2014 it is saved under this name the first time`
    : `Renamed to ${String(body.path).split(/[\\/]/).pop()}`);
}

$("deckName").addEventListener("focus", () => {
  const el = $("deckName");
  // A new presentation's placeholder name is replaced, not added to.
  if (!deckTitle) el.value = "";
  else el.select();
});
$("deckName").addEventListener("keydown", (e) => {
  const el = $("deckName");
  if (e.key === "Enter") { e.preventDefault(); el.blur(); }
  else if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    el.value = el.dataset.was || "";
    el.dataset.cancel = "1";
    el.blur();
  }
});
$("deckName").addEventListener("blur", () => {
  const el = $("deckName");
  if (el.dataset.cancel) {
    delete el.dataset.cancel;
    el.value = el.dataset.was || "";
    return;
  }
  renameDeck();
});

