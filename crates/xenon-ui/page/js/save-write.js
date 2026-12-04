function downloadSaved() {
  // Named after the presentation, as Google Slides names its downloads.
  const here = $("savePath").value.trim() || "edited.pptx";
  const leaf = deckTitle ? deckTitle + ".pptx" : here.split(/[\\/]/).pop() || "edited.pptx";
  // A navigation, not a fetch: the browser's own download path is what puts
  // the file where the user chose, and it needs a real request to follow.
  const a = document.createElement("a");
  a.href = "/api/save/bytes?name=" + encodeURIComponent(leaf);
  a.download = leaf;
  document.body.append(a);
  a.click();
  a.remove();
  $("saveMsg").className = "hint";
  $("saveMsg").textContent = "Downloaded as " + leaf;
}

async function writeSaved() {
  const target = $("savePath").value.trim();
  if (!target) return;
  $("saveWrite").disabled = true;
  try {
    let res = await fetch("/api/save/to", { method: "POST", body: target });
    let body = await res.text();
    // A file is already there: replaced only if the person says so. The
    // old one is kept as a version of that file, and this becomes the
    // file the presentation saves to.
    if (res.status === 409 && /"exists":true/.test(body)) {
      const leaf = target.split(/[\\/]/).pop();
      const answer = await askUser({
        title: `Replace ${leaf}?`,
        text: `There is already a file called ${leaf} there. Replace it with this presentation? The old one is kept (History can bring it back), and this presentation is saved there from now on.`,
        ok: "Replace it", okIcon: "save", danger: true,
      });
      if (answer !== "ok") {
        $("saveMsg").className = "hint";
        $("saveMsg").textContent = "Not saved \u2014 choose another name, or replace it";
        return;
      }
      res = await fetch("/api/save/to?replace=1", { method: "POST", body: target });
      body = await res.text();
    }
    $("saveMsg").className = res.ok ? "hint" : "hint warn";
    $("saveMsg").textContent = res.ok ? "Saved to " + target : body;
    if (res.ok) {
      const state = await (await fetch("/api/deck")).json();
      markSaved(!!state.saved);
      if (state.saved) { dirty = false; $("dirtyDot").hidden = true; }
      // A new presentation's first save, or a file replaced: that is now
      // the presentation's own file. The name shows it, and Ctrl+S and
      // saving automatically write there from now on.
      if (state.path && state.path !== UNSAVED_PATH && state.path !== openPath) {
        openPath = state.path;
        autosaveHeld = null;
        paintSaveState("saved", "All changes saved to " + state.path);
        showTitle(state.title, state.path);
      }
    }
  } catch (e) {
    $("saveMsg").className = "hint warn";
    $("saveMsg").textContent = "Could not save: " + e;
  } finally {
    $("saveWrite").disabled = false;
  }
}

