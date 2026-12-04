// --- Save ------------------------------------------------------------------
async function openSave() {
  // What is being typed is part of what is saved.
  if (typing || cellTyping || typingStop) await stopTyping();
  await settleNotes();
  $("saveSheet").hidden = false;
  $("saveMsg").textContent = "";
  $("lossBox").textContent = "Preparing…";
  $("saveMode").textContent = "";
  // A deck that came from a file defaults beside it, with `-edited` so the
  // original is never the destination. A deck created HERE has no file to
  // sit beside -- and deriving one from the "(new presentation)" label
  // produced `(new presentation)-edited.pptx`, a nonsense name that is not
  // even an absolute path, so `/api/save/to` would have resolved it
  // against the server's working directory. Ask the server where a person
  // actually keeps things instead.
  const here = $("path").value.trim();
  if (here === UNSAVED_PATH) {
    $("savePath").value = await defaultNewDeckPath();
  } else {
    const dot = here.lastIndexOf(".");
    $("savePath").value = dot > 0 ? here.slice(0, dot) + "-edited.pptx" : here + "-edited.pptx";
  }

  let res, body;
  try {
    res = await fetch("/api/save", { method: "POST" });
    body = await res.text();
  } catch (e) {
    $("lossBox").textContent = "Could not prepare the file: " + e;
    return;
  }
  if (!res.ok) { $("lossBox").textContent = body; return; }
  let data = null;
  try { data = JSON.parse(body); } catch (e) { /* shown raw below */ }
  // The loss summary is shown as the engine wrote it. The note under it
  // explains what the fields mean without restating them as a verdict.
  $("lossBox").textContent = data ? JSON.stringify(data.loss, null, 2) : body;
  const mode = data && data.loss && data.loss.mode;
  const det = data && data.loss && data.loss.detector;
  $("saveMode").textContent =
    `${data ? data.bytes.toLocaleString() : "?"} bytes staged. `
    + (det === "not-run"
      ? "The engine reports detector:not-run — the empty explained/unexplained arrays mean no loss "
        + "detector ran, not that a detector ran and found nothing."
      : "")
    + (mode ? ` Mode: ${mode}.` : "");
}

/// A plausible absolute destination for a deck that has never been saved.
///
/// Reads the same roots the file picker offers and prefers the user's Home
/// over the process's working directory -- a viewer launched from a build
/// tree should not propose writing a person's new deck into it. Falls back
/// to a bare filename only if the browse endpoint cannot be reached, in
/// which case the save will fail with the server's own message rather than
/// write somewhere surprising.
async function defaultNewDeckPath() {
  try {
    const data = await (await fetch("/api/browse")).json();
    const roots = data.roots || [];
    const pick =
      roots.find((r) => r.label === "Documents") ||
      roots.find((r) => r.label === "Home") ||
      roots[0];
    if (pick && pick.path) {
      const sep = pick.path.includes("\\") ? "\\" : "/";
      const base = pick.path.endsWith(sep) ? pick.path : pick.path + sep;
      return base + (deckTitle || "presentation") + ".pptx";
    }
  } catch (e) { /* fall through to the bare name */ }
  return "presentation.pptx";
}

function closeSave() { $("saveSheet").hidden = true; }

