document.addEventListener("keydown", (e) => {
  // Ctrl+S is Xenon's everywhere, typing included -- never the browser's
  // "save this web page".
  if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "s") {
    e.preventDefault();
    if (document.activeElement === $("deckName")) $("deckName").blur();
    if (!askDone && !presenting && $("start").hidden && slideCount > 0) saveHere();
    return;
  }
  // A question has the keyboard to itself until it is answered.
  if (askDone) {
    if (e.key === "Escape") { answerAsk(null); e.preventDefault(); }
    else if (e.key === "Tab") {
      const choices = [...$("askSheet").querySelectorAll("button:not([hidden])")];
      const at = choices.indexOf(document.activeElement) + (e.shiftKey ? -1 : 1);
      choices[(at + choices.length) % choices.length].focus();
      e.preventDefault();
    }
    return;
  }
  // Cropping: Enter keeps the crop, Esc puts it back as it was (or, while
  // a mark is held, lets go of it where it started).
  if (cropping && !presenting) {
    const tag = e.target.tagName;
    if (tag !== "INPUT" && tag !== "TEXTAREA" && !e.target.isContentEditable) {
      if (e.key === "Escape") {
        if (cropping.drag) cropCancelDrag();
        else finishCrop(false);
        e.preventDefault();
        return;
      }
      if (e.key === "Enter") { finishCrop(true); e.preventDefault(); return; }
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "z" && !e.shiftKey) {
        finishCrop(false);
        e.preventDefault();
        return;
      }
    }
  }
  if (e.key === "Escape" && drag && drag.moved) {
    cancelDrag();
    e.preventDefault();
    return;
  }
  // Presentation mode owns the keyboard while it is up.
  if (presenting) {
    switch (e.key) {
      // Hidden slides are skipped, as in PowerPoint. Starting the show
      // ON a hidden slide still shows it -- the presenter chose it.
      // Down is NEXT and Up is PREVIOUS, here and in the editor -- the
      // strip's own top-to-bottom order.
      case "ArrowRight": case "ArrowDown": case "PageDown": case " ": case "Enter": presentNext(); break;
      case "ArrowLeft": case "ArrowUp": case "PageUp": case "Backspace": presentShow(nextShown(presentAt - 1, -1)); break;
      case "Home": presentShow(nextShown(0, 1)); break;
      case "End": presentShow(nextShown(slideCount - 1, -1)); break;
      case "Escape": case "f": exitPresent(); break;
      case "n": case "N": togglePresentNotes(); break;
      default: return;
    }
    flashPresentUi();
    e.preventDefault();
    return;
  }
  // The start screen owns the keyboard while it is up: there is no deck to
  // page through, and `n`/`o` are the two things worth a shortcut here.
  if (!$("start").hidden && $("picker").hidden) {
    if (!$("aboutSheet").hidden) {
      if (e.key === "Escape") { closeAbout(); e.preventDefault(); }
      return;
    }
    const tag = e.target.tagName;
    if (tag === "INPUT") return;
    if (e.key === "o") { openPicker(); e.preventDefault(); }
    else if (e.key === "n") { newDeck(); e.preventDefault(); }
    return;
  }
  // A modal likewise: Esc closes it, and nothing else pages the deck behind
  // it. Checked before the INPUT guard so Esc works from the path box.
  if (!$("picker").hidden || !$("saveSheet").hidden || !$("aboutSheet").hidden || !$("chartSheet").hidden) {
    if (e.key === "Escape") { closePicker(); closeSave(); closeAbout(); closeChartSheet(); e.preventDefault(); }
    return;
  }
  if (e.key === "?" && e.target.tagName !== "INPUT" && e.target.tagName !== "TEXTAREA") {
    openAbout();
    e.preventDefault();
    return;
  }
  // Typing in a field is typing, not navigating -- including the edit
  // panel's own textareas, which the original INPUT-only guard missed.
  const tag = e.target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || e.target.isContentEditable) return;
  // A pop-up that is open takes Esc before anything else does.
  if (e.key === "Escape" && (!$("palette").hidden || !$("menu").hidden || !$("insertPop").hidden
      || !$("linkPop").hidden || !$("themePop").hidden || optionsOpen)) {
    closePops();
    e.preventDefault();
    return;
  }
  // Copy, cut, paste, duplicate, select all -- on the slide, not in a field
  // (fields were turned away above and keep the browser's own).
  if ((e.ctrlKey || e.metaKey) && !e.altKey && slideCount > 0) {
    // Undo and redo, by the keys every editor uses. (In a field, typing
    // included, the browser's own undo has them: see the guard above.)
    const key = e.key.toLowerCase();
    if (key === "z" || key === "y") {
      stepHistory(key === "z" && !e.shiftKey);
      e.preventDefault();
      return;
    }
    const act = {
      c: () => copySelection(false), x: () => copySelection(true), v: pasteClip,
      d: duplicateSelected, a: selectAllShapes,
    }[key];
    if (act) { act(); e.preventDefault(); return; }
  }
  // Ctrl+T is the browser's, and so on: a single-key shortcut is a key
  // pressed on its own.
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  // With a shape selected the arrow keys move IT, as in every slide editor;
  // Esc lets go of it and they page through the slides again.
  if (selectedId && e.key.startsWith("Arrow")) {
    const step = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    keyNudge(step[0], step[1], e.shiftKey);
    e.preventDefault();
    return;
  }
  switch (e.key) {
    // Down is NEXT and Up is PREVIOUS: the way the strip runs, and the way
    // it was settled ("flip it so down is next and up is previous", after
    // a first request the other way round). With a shape selected these
    // two never get here: the arrows move the shape (above).
    case "ArrowRight": case "ArrowDown": case "PageDown": showSlide(current + 1); break;
    case "ArrowLeft":  case "ArrowUp":   case "PageUp":   showSlide(current - 1); break;
    case "Enter":
      if (!selectedId || tag === "BUTTON") return;
      // Enter on a picture crops it; on anything else, types in it.
      if (picked.size === 1 && (slideShapes.find((x) => x.id === selectedId) || {}).kind === "pic") startCrop(selectedId);
      else startTyping(selectedId, { say: true });
      break;
    case "Delete": case "Backspace": if (selectedId) deleteSelected(); else return; break;
    case "Home": showSlide(0); break;
    case "End": showSlide(slideCount - 1); break;
    case "v": if (!$("verifyBtn").disabled) runVerify(); break;
    case "o": openPicker(); break;
    case "e": if (slideCount > 0) toggleEdit(); break;
    case "t": if (slideCount > 0) armDraw("textbox"); break;
    case "f": if (!$("presentBtn").disabled) enterPresent(); break;
    case "Escape":
      if (drawKind) disarmDraw();
      else if (clip && clip.cut) { clip = null; paintOverlay(); paintStrip(); setStatus("Cut cancelled"); }
      else if (verifyJob !== null) cancelVerify();
      else if (selectedId) clearSelection();
      else return;
      break;
    default: return;
  }
  e.preventDefault();
});

refreshDeck();
