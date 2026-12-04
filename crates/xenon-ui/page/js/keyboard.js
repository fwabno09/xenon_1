// --- The keyboard ----------------------------------------------------------------
//
// One listener, and a list of who may claim a key, in order: saving; a
// question that is open; a crop; a drag; a table's line being dragged; the
// slide show; the home page; an open sheet; the kinds of slide; and last
// the editor's own shortcuts.
// Each claimant answers true when the key is its to deal with -- whether
// or not it did anything with it -- and the key goes no further.

/// Ctrl+S is Xenon's everywhere, typing included -- never the browser's
/// "save this web page".
function keySave(e) {
  if (!((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "s")) return false;
  e.preventDefault();
  if (document.activeElement === $("deckName")) $("deckName").blur();
  if (!askDone && !presenting && $("start").hidden && slideCount > 0) saveHere();
  return true;
}

/// A question has the keyboard to itself until it is answered.
function keyAsk(e) {
  if (!askDone) return false;
  if (e.key === "Escape") { answerAsk(null); e.preventDefault(); }
  else if (e.key === "Tab") {
    const choices = [...$("askSheet").querySelectorAll("button:not([hidden])")];
    const at = choices.indexOf(document.activeElement) + (e.shiftKey ? -1 : 1);
    choices[(at + choices.length) % choices.length].focus();
    e.preventDefault();
  }
  return true;
}

/// Cropping: Enter keeps the crop, Esc puts it back as it was (or, while
/// a mark is held, lets go of it where it started).
function keyCrop(e) {
  if (!cropping || presenting) return false;
  const tag = e.target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || e.target.isContentEditable) return false;
  if (e.key === "Escape") {
    if (cropping.drag) cropCancelDrag();
    else finishCrop(false);
    e.preventDefault();
    return true;
  }
  if (e.key === "Enter") { finishCrop(true); e.preventDefault(); return true; }
  if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "z" && !e.shiftKey) {
    finishCrop(false);
    e.preventDefault();
    return true;
  }
  return false;
}

/// Esc while dragging: everything back where it was.
function keyDragCancel(e) {
  if (!(e.key === "Escape" && drag && drag.moved)) return false;
  cancelDrag();
  e.preventDefault();
  return true;
}

/// Presentation mode owns the keyboard while it is up.
function keyPresent(e) {
  if (!presenting) return false;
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
    default: return true;
  }
  flashPresentUi();
  e.preventDefault();
  return true;
}

/// The start screen owns the keyboard while it is up: there is no deck to
/// page through, and `n`/`o` are the two things worth a shortcut here.
function keyHome(e) {
  if ($("start").hidden || !$("picker").hidden) return false;
  if (!$("aboutSheet").hidden) {
    if (e.key === "Escape") { closeAbout(); e.preventDefault(); }
    return true;
  }
  const tag = e.target.tagName;
  if (tag === "INPUT") return true;
  if (e.key === "o") { openPicker(); e.preventDefault(); }
  else if (e.key === "n") { newDeck(); e.preventDefault(); }
  return true;
}

/// A modal likewise: Esc closes it, and nothing else pages the deck behind
/// it. Checked before the INPUT guard so Esc works from the path box.
function keySheets(e) {
  if (keyVersions(e)) return true;
  if ($("picker").hidden && $("saveSheet").hidden && $("aboutSheet").hidden && $("chartSheet").hidden) return false;
  if (e.key === "Escape") { closePicker(); closeSave(); closeAbout(); closeChartSheet(); e.preventDefault(); }
  return true;
}

/// The editor itself: everything a key does when nothing above claimed it.
function keyEditor(e) {
  if (e.key === "?" && e.target.tagName !== "INPUT" && e.target.tagName !== "TEXTAREA") {
    openAbout();
    e.preventDefault();
    return true;
  }
  // Typing in a field is typing, not navigating -- including the edit
  // panel's own textareas, which the original INPUT-only guard missed.
  const tag = e.target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || e.target.isContentEditable) return true;
  // A pop-up that is open takes Esc before anything else does.
  if (e.key === "Escape" && (!$("palette").hidden || !$("menu").hidden || !$("insertPop").hidden
      || !$("linkPop").hidden || !$("themePop").hidden || optionsOpen)) {
    closePops();
    e.preventDefault();
    return true;
  }
  if (keyEditCommand(e)) return true;
  // Ctrl+T is the browser's, and so on: a single-key shortcut is a key
  // pressed on its own.
  if (e.ctrlKey || e.metaKey || e.altKey) return true;
  // With a shape selected the arrow keys move IT, as in every slide editor;
  // Esc lets go of it and they page through the slides again.
  if (selectedId && e.key.startsWith("Arrow")) {
    const step = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    keyNudge(step[0], step[1], e.shiftKey);
    e.preventDefault();
    return true;
  }
  if (keyShortcut(e, tag)) e.preventDefault();
  return true;
}

/// Copy, cut, paste, duplicate, select all, undo and redo -- on the slide,
/// not in a field (fields are turned away before this and keep the
/// browser's own).
function keyEditCommand(e) {
  if (!((e.ctrlKey || e.metaKey) && !e.altKey && slideCount > 0)) return false;
  // Undo and redo, by the keys every editor uses. (In a field, typing
  // included, the browser's own undo has them: see the guard in keyEditor.)
  const key = e.key.toLowerCase();
  if (key === "z" || key === "y") {
    stepHistory(key === "z" && !e.shiftKey);
    e.preventDefault();
    return true;
  }
  const act = {
    c: () => copySelection(false), x: () => copySelection(true), v: pasteClip,
    d: duplicateSelected, a: selectAllShapes,
    // With Ctrl these are the browser's own zoom, which would resize the
    // whole page: here they resize the slide.
    "=": () => zoomStep(1), "+": () => zoomStep(1), "-": () => zoomStep(-1), "_": () => zoomStep(-1),
    "0": () => setZoom(null),
  }[key];
  if (!act) return false;
  act();
  e.preventDefault();
  return true;
}

/// Enter on the selected shape `s`: a picture is cropped, an empty picture
/// box asks for its picture, a table is typed in from its first cell, and
/// anything else is typed in.
function keyEnterOnShape(s) {
  if (picked.size === 1 && s && s.kind === "pic") startCrop(selectedId);
  else if (promptKind(s) === "picture") choosePictureFor(selectedId);
  else if (s && tableOf(s.id)) startCellTyping(s.id, 0, 0, "all");
  else startTyping(selectedId, { say: true });
}

/// A key pressed on its own in the editor. True when it did something
/// (and so must not also do what the browser would do with it).
function keyShortcut(e, tag) {
  switch (e.key) {
    // Down is NEXT and Up is PREVIOUS: the way the strip runs, and the way
    // it was settled ("flip it so down is next and up is previous", after
    // a first request the other way round). With a shape selected these
    // two never get here: the arrows move the shape (see keyEditor).
    case "ArrowRight": case "ArrowDown": case "PageDown": showSlide(current + 1); break;
    case "ArrowLeft":  case "ArrowUp":   case "PageUp":   showSlide(current - 1); break;
    case "Enter":
      if (!selectedId || tag === "BUTTON") return false;
      keyEnterOnShape(slideShapes.find((x) => x.id === selectedId));
      break;
    case "Delete": case "Backspace": if (selectedId) deleteSelected(); else return false; break;
    case "Home": showSlide(0); break;
    case "End": showSlide(slideCount - 1); break;
    case "v": if (!$("verifyBtn").disabled) runVerify(); break;
    case "o": openPicker(); break;
    case "e": if (slideCount > 0) toggleEdit(); break;
    case "t": if (slideCount > 0) armDraw("textbox"); break;
    case "f": if (!$("presentBtn").disabled) enterPresent(); break;
    case "+": case "=": zoomStep(1); break;
    case "-": zoomStep(-1); break;
    case "0": setZoom(null); break;
    case "Escape":
      if (drawKind) disarmDraw();
      else if (clip && clip.cut) { clip = null; paintOverlay(); paintStrip(); setStatus("Cut cancelled"); }
      else if (verifyJob !== null) cancelVerify();
      else if (selectedId) clearSelection();
      else return false;
      break;
    default: return false;
  }
  return true;
}

/// Who may claim a key, first to last.
const KEY_CLAIMS = [keySave, keyAsk, keyCrop, keyDragCancel, keyTableDrag, keyPresent, keyHome,
  keySheets, keySlideKinds, keyEditor];

document.addEventListener("keydown", (e) => {
  for (const claim of KEY_CLAIMS) {
    if (claim(e)) return;
  }
});

refreshDeck();
