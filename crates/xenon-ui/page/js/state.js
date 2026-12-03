"use strict";
// ---------------------------------------------------------------------------
// State. Deliberately minimal: everything here is rebuildable from /api/deck
// plus per-slide image requests, matching SPEC-09's "the viewer holds no
// document state outside the worker" stance.
// ---------------------------------------------------------------------------
/// What the server reports as `path` for a deck that has never been saved.
/// Must match `UNSAVED_PATH` in `main.rs`; the page tests `path` against it
/// to decide whether a save has a file to sit beside. (Worded to avoid the
/// word the footer scope line reserves for denying a before/after view: a
/// guard in `main.rs` pins that word to exactly one occurrence, and an
/// incidental use here would weaken it into noise.)
const UNSAVED_PATH = "(new presentation)";

let slideCount = 0;
let current = 0;
let filter = "all";

// VV-INV-3's client half. `reportText` is the response body exactly as it
// came off the socket -- the bytes an export would write, untouched by any
// display decision. `report` is JSON.parse of it and is treated as
// immutable: nothing below ever assigns into it or into its diagnostics.
let reportText = "";
let report = null;

// The display model: an array of rows, each of which is either one
// diagnostic (by index into report.diagnostics) or one collapsed group (by
// the list of indices it stands for). Indices, never copies -- which is what
// makes "no diagnostic is ever dropped" a structural property rather than a
// promise.
let rows = [];
const expanded = new Set();

// VV-REQ-7: "grouping collapses classes > 50 per slide behind a count
// expander". The group key is (slide, class); a partition strictly larger
// than this collapses to one row.
const GROUP_THRESHOLD = 50;
// Keep in sync with --row / --row-box in the stylesheet above.
const ROW_H = 64;
const OVERSCAN = 6;

// VV-REQ-10: "thumbnails requested lazily at <= 4 concurrent". The engine
// takes `&mut self`, so the server draws one picture at a time whatever is
// asked of it: several thumbnails in flight are drawn no sooner than one
// after another would be, and all that asking for four at once did was
// put four renders in front of whatever the user did next -- an edit made
// while the strip was filling waited for all of them. One at a time, an
// edit waits for at most the one being drawn. SPEC-09 lists thumbnail
// cache eviction as an open question, so nothing is evicted here -- the
// cache is dropped whole when a new deck is opened.
const THUMB_CONCURRENCY = 1;
const thumbCache = new Map();
/// Slides whose held picture is out of date but still on screen, waiting
/// for its replacement (`staleThumbs`).
const thumbStale = new Set();
/// How many times each slide's picture has gone out of date: a request
/// that comes back with an older count than this delivered an old picture.
const thumbVer = new Map();
/// Counts every time ALL pictures were dropped (`dropThumbs`).
let thumbGen = 0;
const thumbQueue = [];
/// How many pictures for the stage are being drawn right now. Thumbnails
/// wait while there is one (`holdThumbs`): the engine draws one picture at
/// a time, and the one being looked at goes first.
let thumbHeld = 0;
// Saving (Ctrl+S and automatically): declared up here so nothing that
// runs while the page loads can reach them before they exist.
let saveHereBusy = false;
let autosaveTimer = null;
let autosaveHeld = null;
/// A slide being dragged in the strip (see "Dragging a slide in the strip"),
/// and whether a slide is being moved there now.
let stripDrag = null;
let stripMoving = false;
/// The crop being changed (see "Cropping"): the picture, the box it had,
/// and in its own axes the whole image (`img`) and the part kept (`win`).
let cropping = null;
let cropEl = null;
const thumbInFlight = new Set();
let thumbActive = 0;
let thumbH = 128;
let slideCx = 9144000;
let slideCy = 6858000;

const $ = (id) => document.getElementById(id);
const statusEl = $("status");

function setStatus(text) { statusEl.textContent = text; }

// Engine-derived text ALWAYS goes through this, never markup.
function textNode(tag, cls, text) {
  const el = document.createElement(tag);
  if (cls) el.className = cls;
  if (text !== undefined) el.textContent = text;
  return el;
}

