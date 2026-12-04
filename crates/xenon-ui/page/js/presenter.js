// --- Present with notes -----------------------------------------------------------
//
// The show in two windows. This window turns into the presenter's own
// view: the slide now showing, the one after it, the notes in large text
// and a clock. The audience is given a window of their own that holds the
// slide and nothing else, to be put on the screen they look at.
//
// Every slide in either window is the engine's picture in an <img>, as in
// the plain show. The audience's window is a blank page that this one
// fills in and drives, so there is one show and one place it is run from:
// the same `presentShow` and `swapIn`, putting the slide on that window's
// pictures instead of this one's.
// ---------------------------------------------------------------------------

/// The show with notes, while it is on: the audience's window (`screen`:
/// the window and its two pictures, or null when there is none, with
/// `why` it is missing), and the clock -- the time run before the last
/// pause (`ran`) and when it was last started (`since`, null while paused).
let presenter = null;
let presenterTick = null;
/// The picture of the next slide, and which request for it is the newest.
let pvNextUrl = null;
let pvNextSeq = 0;

/// How the audience's window is dressed: black, the slide fitted to it.
const AUDIENCE_CSS = "html, body { margin: 0; height: 100%; background: #000; overflow: hidden; }"
  + " img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: contain; display: block; }"
  + " img[hidden], #say[hidden] { display: none; }"
  + " #say { position: absolute; left: 50%; bottom: 28px; transform: translateX(-50%); max-width: 80%;"
  + " padding: 10px 18px; border-radius: 999px; background: rgba(22, 20, 30, .88); color: #ece9f5;"
  + " font: 14px system-ui, -apple-system, 'Segoe UI', sans-serif; text-align: center; }";
const AUDIENCE_SAYING = "Move this window to the screen your audience sees, then double-click it to fill that screen";

/// Open the audience's window and fill it in: two stacked pictures (the
/// slide and, during a transition, the one it replaces) and a line that
/// says what the window is for. Null when the browser will not open one.
function openAudience() {
  let win = null, doc = null;
  try {
    win = window.open("", "xenonAudience", "popup=yes,width=960,height=540");
    doc = win && win.document;
  } catch (e) { doc = null; }
  if (!doc || !doc.body || !doc.head) return null;
  const style = doc.createElement("style");
  style.textContent = AUDIENCE_CSS;
  const old = doc.createElement("img"), img = doc.createElement("img"), say = doc.createElement("div");
  old.hidden = true;
  old.alt = "";
  img.alt = "";
  say.id = "say";
  say.textContent = AUDIENCE_SAYING;
  doc.head.replaceChildren(style);
  doc.body.replaceChildren(old, img, say);
  // Named last: filling the head in would take the name away again.
  doc.title = "Slide show";
  const full = () => {
    try {
      const asked = doc.fullscreenElement ? doc.exitFullscreen() : doc.documentElement.requestFullscreen();
      if (asked && typeof asked.catch === "function") asked.catch(() => {});
    } catch (e) { /* refused: the window stays a window */ }
  };
  // Handlers by property, so a window that is filled in a second time
  // does not answer twice.
  win.ondblclick = full;
  win.onkeydown = (e) => audienceKey(e, full);
  win.onpagehide = () => audienceGone(win);
  doc.onfullscreenchange = () => { if (doc.fullscreenElement) say.hidden = true; };
  return { win, img, old, say };
}

/// A key pressed in the audience's window. F fills the screen with it;
/// Esc is the browser's own way out of that; every other key is the
/// show's, as in the presenter's window.
function audienceKey(e, full) {
  if (e.key === "Escape") return;
  if (e.key === "f" || e.key === "F") { full(); e.preventDefault(); return; }
  keyPresent(e);
}

/// The audience's window was closed, or went to another page.
function audienceGone(win) {
  const p = presenter;
  if (!p || !p.screen || p.screen.win !== win) return;
  p.screen = null;
  p.why = "closed";
  paintAudienceState();
}

/// The pictures the show is put on: those of the audience's window while
/// there is one, else the show's own in this window.
function showImages() {
  const s = presenter && presenter.screen;
  if (s && !s.win.closed) return { img: s.img, old: s.old };
  return { img: $("presentImg"), old: $("presentOld") };
}

/// Start the show with notes: the presenter's view here, and the window
/// for the audience. Called while the click that asked for it is still
/// being handled -- a browser opens a window for a page only then.
function startPresenter() {
  const screen = openAudience();
  presenter = { screen, why: screen ? "" : "blocked", ran: 0, since: performance.now(), first: -1 };
  $("present").classList.add("notesMode");
  $("presenter").hidden = false;
  $("presenter").style.setProperty("--slide-w", String(slideCx));
  $("presenter").style.setProperty("--slide-h", String(slideCy));
  setLabel($("pvPause"), "Pause", "pause");
  paintAudienceState();
  paintClock();
  presenterTick = setInterval(paintClock, 250);
}

/// End the show with notes: the audience's window is closed with it.
function stopPresenter() {
  const p = presenter;
  if (!p) return;
  presenter = null;
  clearInterval(presenterTick);
  presenterTick = null;
  if (p.screen) {
    try {
      p.screen.win.onpagehide = null;
      p.screen.win.close();
    } catch (e) { /* already gone */ }
  }
  $("present").classList.remove("notesMode");
  $("presenter").hidden = true;
  for (const id of ["pvNowImg", "pvNextImg"]) $(id).removeAttribute("src");
  pvNextSeq++;
  if (pvNextUrl) URL.revokeObjectURL(pvNextUrl);
  pvNextUrl = null;
}

/// Whether the audience has their window, in words, and the button that
/// opens one when they have not.
function paintAudienceState() {
  const p = presenter;
  if (!p) return;
  $("pvOpen").hidden = !!p.screen;
  $("pvScreenSay").textContent = p.screen
    ? "The slide is showing in its own window. Put that window on the screen your audience sees, then double-click it to fill that screen."
    : p.why === "closed"
      ? "The audience's window was closed. The show goes on here."
      : "The window for the audience did not open: the browser may have stopped it. The show goes on here, and the button tries again.";
}

/// Open the audience's window again, and put the slide now showing in it.
function reopenAudience() {
  const p = presenter;
  if (!p) return;
  p.screen = openAudience();
  p.why = p.screen ? "" : "blocked";
  paintAudienceState();
  if (p.screen) presentShow(presentAt);
}

/// The presenter's view of the slide the show is on: which slide it is,
/// its notes, and the slide that comes next.
function paintPresenter() {
  const p = presenter;
  if (!p) return;
  $("pvCount").textContent = `Slide ${presentAt + 1} of ${slideCount}`;
  const text = notesOf(presentAt);
  $("pvNotes").textContent = text || "No notes for this slide.";
  $("pvNotes").classList.toggle("none", !text);
  $("pvNotes").scrollTop = 0;
  // Hidden slides are skipped, as the show itself skips them.
  const next = nextShown(presentAt + 1, 1);
  loadPresenterNext(next !== presentAt ? next : -1);
  $("pvPrev").disabled = nextShown(presentAt - 1, -1) === presentAt;
  $("pvNext").disabled = next === presentAt;
  // The line in the audience's window has done its work once the show
  // has moved on.
  if (p.first < 0) p.first = presentAt;
  else if (p.screen && presentAt !== p.first) p.screen.say.hidden = true;
}

/// The engine's picture of slide `n` in the "next" pane; -1 when the show
/// is on its last slide.
async function loadPresenterNext(n) {
  const seq = ++pvNextSeq;
  $("pvEnd").hidden = n >= 0;
  $("pvNextImg").hidden = n < 0;
  if (n < 0) return;
  try {
    const res = await fetch(`/api/slide?n=${n}&scale=1`);
    if (!res.ok || seq !== pvNextSeq || !presenter) return;
    const url = URL.createObjectURL(await res.blob());
    if (seq !== pvNextSeq || !presenter) { URL.revokeObjectURL(url); return; }
    $("pvNextImg").src = url;
    $("pvNextImg").alt = `Slide ${n + 1}`;
    if (pvNextUrl) URL.revokeObjectURL(pvNextUrl);
    pvNextUrl = url;
  } catch (e) { /* the pane keeps the picture it had; the next step asks again */ }
}

/// The slide now showing, in the presenter's view: the same engine
/// picture the audience has just been given.
function paintPresenterNow(url, want) {
  if (!presenter) return;
  $("pvNowImg").src = url;
  $("pvNowImg").alt = `Slide ${want + 1}`;
}

/// A click on the slide now showing moves the show on, as a click on the
/// slide does in the plain show -- and, as there, not on a slide whose
/// timing turns "On click" off.
function presenterSlideClicked() {
  const t = slideFlags[presentAt] && slideFlags[presentAt].transition;
  if (t && !t.advance_on_click) return;
  presentNext();
}

/// The clock: how long the show has run. It also notices the audience's
/// window being closed.
function paintClock() {
  const p = presenter;
  if (!p) return;
  const ms = p.ran + (p.since === null ? 0 : performance.now() - p.since);
  const s = Math.floor(ms / 1000), h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60);
  const two = (v) => String(v).padStart(2, "0");
  $("pvClock").textContent = h ? `${h}:${two(m)}:${two(s % 60)}` : `${m}:${two(s % 60)}`;
  if (p.screen && p.screen.win.closed) audienceGone(p.screen.win);
}

/// Pause the clock, or let it run again.
function toggleClock() {
  const p = presenter;
  if (!p) return;
  if (p.since === null) {
    p.since = performance.now();
    setLabel($("pvPause"), "Pause", "pause");
  } else {
    p.ran += performance.now() - p.since;
    p.since = null;
    setLabel($("pvPause"), "Resume", "replay");
  }
  paintClock();
}

/// Start the clock again from nothing.
function resetClock() {
  const p = presenter;
  if (!p) return;
  p.ran = 0;
  if (p.since !== null) p.since = performance.now();
  paintClock();
}

function enterPresenter() {
  return enterPresent(true);
}

/// The two ways to present, under the arrow beside Present.
function openPresentMenu() {
  openMenu($("presentMore"), [
    { label: "Present full screen", ic: "present", hint: "F", run: () => enterPresent() },
    { label: "Present with notes", ic: "notes", run: enterPresenter },
    {
      note: "With notes, this window shows you the slide, the next one, your notes and a clock. The slide alone opens in a second window, for the screen your audience sees.",
      kind: "",
    },
  ]);
}
