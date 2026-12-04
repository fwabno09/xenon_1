// ===========================================================================
// Editing.
//
// **The page composes transactions; it decides nothing about them.** Every
// mutation below is a DM-REQ-17 transaction posted to /api/edit and handed
// straight to Engine::apply_transaction. The op set is the engine's frozen
// three -- set_run_text, set_shape_transform, reset_all -- and this panel
// exposes exactly those three and claims no more. There is no client-side
// validation of targets or ranges: the engine owns that grammar, and a
// second copy here would drift.
//
// What that means for the UI, stated where a user can see it rather than
// buried: no insert, no delete, no style change, no reorder, no slide
// add/remove. Those are not hidden behind a disabled button; they are absent
// because the engine has no op for them.
// ===========================================================================
const EMU_PER_INCH = 914400;

// model_view's "shape"/"text" kinds answer sp and cxnSp. set_shape_transform
// reaches sp, cxnSp and grpSp (a group's own p:grpSpPr), and any shape nested
// inside a group. Pictures and graphic frames are reachable by neither. These
// two facts are the engine's, verified against its own responses at runtime
// below rather than assumed -- a shape row is marked read-only only when the
// engine actually refused the query, and the refusal text it gave is shown.
let slideShapes = [];
// An empty `slideShapes` is ambiguous on its own: it means both "not asked
// yet" and "asked, and this slide really has no shapes". Printing the second
// message for the first case flashed a false statement about the document
// every time a deck opened with the panel up, so the two are tracked apart.
let shapesAsked = false;
let selectedId = null;
let selectedShape = null;
let selectedText = null;
let shapeSeq = 0;
let dirty = false;
/// Whether the document as it is now has been saved to a file (the server's
/// `saved`): edits that are in a file can be left without a question.
let savedCopy = false;
/// The path of the deck that is open, whatever the path box says.
let openPath = "";
/// The answer a question on screen is waiting to give.
let askDone = null;

function markSaved(saved) {
  savedCopy = saved;
  $("saveTop").classList.toggle("dirty", dirty && !saved);
}

/// Xenon's own question. Never the browser's: an embedded browser may
/// switch those off and answer "no" unseen, which looks like a button that
/// does nothing. Resolves to "ok", "other" or null (Cancel, Esc).
function askUser(question) {
  if (askDone) return Promise.resolve(null);
  closePops();
  $("askTitle").textContent = question.title;
  $("askText").textContent = question.text;
  setLabel($("askOk"), question.ok, question.okIcon);
  $("askOk").className = question.danger ? "danger hasIc" : "primary hasIc";
  $("askOther").hidden = !question.other;
  if (question.other) setLabel($("askOther"), question.other, question.otherIcon);
  $("askOther").classList.add("hasIc");
  $("askSheet").hidden = false;
  // After whatever opened it has finished putting the focus back.
  setTimeout(() => { if (askDone) $("askCancel").focus(); }, 0);
  return new Promise((resolve) => { askDone = resolve; });
}

function answerAsk(answer) {
  const done = askDone;
  askDone = null;
  $("askSheet").hidden = true;
  if (document.activeElement) document.activeElement.blur();
  if (done) done(answer);
}

/// Whether the open deck may be left: typing is put away, and work that is
/// in no file is asked about, with saving it one of the answers.
async function okToLeave() {
  if (slideCount === 0) return true;
  if (typing || cellTyping || typingStop) await stopTyping();
  await settleNotes();
  if (!dirty || savedCopy) return true;
  // A deck with a file is saved on the way out, as it would have been a
  // moment later; only if that fails is there anything to ask.
  if (hasOwnFile() && !autosaveHeld) {
    clearTimeout(autosaveTimer);
    if ((await saveHereGuarded(false, true)) === "saved") return true;
  }
  const hasFile = openPath && openPath !== UNSAVED_PATH;
  const answer = await askUser({
    title: "Save your changes?",
    text: "This presentation has changes that aren't saved. If you leave without saving, they will be lost.",
    ok: hasFile ? "Save" : "Save a copy", okIcon: "save",
    other: "Leave without saving", otherIcon: "exit",
  });
  if (answer === "ok") {
    if (hasFile) return saveHere();
    await openSave();
  }
  return answer === "other";
}

