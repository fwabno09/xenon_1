/// Create a brand-new deck from the engine's own blank template.
async function newDeck() {
  $("startNew").disabled = true;
  setStatus("Creating…");
  try {
    const res = await fetch("/api/new", { method: "POST" });
    const data = await res.json();
    if (!res.ok) {
      startError(data.error || "could not create a presentation");
      setStatus("");
      return;
    }
    applyDeck(data);
    showStart(false);
    // A new deck is made to be edited, and the tools for that are already
    // on screen: the bar above the slide. The side panel stays shut until
    // it is asked for.
    setStatus("New presentation \u2014 choose Text box, then drag on the slide");
  } catch (e) {
    startError("could not create a presentation: " + e);
  } finally {
    $("startNew").disabled = false;
  }
}

/// Close the current deck and return to the start screen.
///
/// Closes on the SERVER, not just on the page: the start screen means "no
/// deck open", and a page showing it while the server still held a session
/// would be contradicted by the next reload.
///
/// Unsaved edits are discarded, because the viewer holds no document state
/// of its own to carry forward -- so ask first when there are any.
async function goHome() {
  if (!(await okToLeave())) return;
  closePops();
  setStatus("Closing…");
  try {
    const res = await fetch("/api/close", { method: "POST" });
    const data = await res.json();
    if (!res.ok) { setStatus(data.error || "close failed"); return; }
    // Torn down inline rather than through exitPresent(), which ends by
    // re-showing a slide -- and there is no longer a deck to show.
    if (presenting) {
      presenting = false;
      stopPresenter();
      $("present").hidden = true;
      tryFullscreen(false);
    }
    applyDeck(data);
    setStatus("Ready");
  } catch (e) {
    setStatus("Could not close the presentation: " + e);
  }
}

