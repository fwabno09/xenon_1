// ---------------------------------------------------------------------------
// Opening from Google Slides.
//
// A Google Slides presentation is a document on Google's servers, not a
// file, so there is nothing on this computer to open until a copy has been
// downloaded. This page does not do that download and could not: it talks
// to its own loopback listener and nothing else. What it does is hand the
// BROWSER one link -- the presentation's own "download a copy" address,
// built from the link the user pasted -- in a new tab, exactly as if they
// had clicked it themselves, and then watch the Downloads folder (through
// /api/browse, like the file picker) for the copy to arrive.
//
// That link is the ONE off-machine address this page ever sends the browser
// to, and `googleExportLink` is the whole of the gate: it must be a
// presentation on docs.google.com, and what is opened is rebuilt from the
// presentation's id rather than passed through. No other host, no other
// path, and never a `src`.
// ---------------------------------------------------------------------------
let gWatch = null;

/// The address Google serves a presentation's downloadable copy from, built
/// from a link to that presentation -- or null when `raw` is not one.
function googleExportLink(raw) {
  const text = String(raw || "").trim();
  if (!text) return null;
  let u;
  try {
    u = new URL(text);
  } catch (e) {
    // Pasted without its scheme ("docs.google.com/presentation/..."):
    // read it as a host and path, and require the secure scheme below.
    try {
      u = new URL("//" + text.replace(/^\/+/, ""), location.href);
      u.protocol = "https:";
    } catch (e2) { return null; }
  }
  if (u.protocol !== "https:" || u.hostname !== "docs.google.com") return null;
  const m = u.pathname.match(/^\/presentation\/(?:u\/\d+\/)?d\/([A-Za-z0-9_-]{20,})(?:\/|$)/);
  return m ? `${u.origin}/presentation/d/${m[1]}/export/pptx` : null;
}

function gSay(text, busy) {
  $("gStatus").hidden = false;
  $("gStatus").classList.toggle("busy", !!busy);
  $("gStatusText").textContent = text;
  $("gCancel").hidden = !busy;
}

function stopGoogleWatch() {
  if (gWatch) clearTimeout(gWatch.timer);
  gWatch = null;
  $("gStatus").hidden = true;
}

/// Every presentation file in `dir`, by path, with its size.
async function deckSizes(dir) {
  const data = await (await fetch("/api/browse?path=" + encodeURIComponent(dir))).json();
  return new Map((data.decks || []).map((d) => [d.path, d.size]));
}

/// The Downloads folder and what is in it right now, or null when this
/// computer does not have one where the server expects it.
async function downloadsSnapshot() {
  try {
    const roots = (await (await fetch("/api/browse")).json()).roots || [];
    const downloads = roots.find((r) => r.label === "Downloads");
    if (!downloads) return null;
    return { dir: downloads.path, files: await deckSizes(downloads.path) };
  } catch (e) {
    return null;
  }
}

async function openFromGoogle() {
  const target = googleExportLink($("gLink").value);
  if (!target) {
    stopGoogleWatch();
    startError("That does not look like a link to a Google Slides presentation. Open the "
      + "presentation in Google Slides and copy the link from the address bar \u2014 it "
      + "contains docs.google.com/presentation/d/ followed by a long code. (A \u201cpublish "
      + "to the web\u201d link will not work; use the ordinary one.)");
    return;
  }
  $("startErr").hidden = true;
  stopGoogleWatch();
  // What is in Downloads BEFORE the copy can arrive, so it can be told
  // apart from everything already there. The look is STARTED here and
  // collected below: it is one request to this computer, answered in
  // milliseconds, and no download from Google finishes sooner than that.
  const looking = downloadsSnapshot();

  // A real link, clicked -- and clicked NOW, inside the user's own click,
  // because a browser lets a page open a tab only while it is still
  // handling one. A new tab, with no way back to this page from it and no
  // word to Google about where the click came from.
  const link = document.createElement("a");
  link.href = target;
  link.target = "_blank";
  link.rel = "noopener noreferrer";
  document.body.append(link);
  link.click();
  link.remove();

  const before = await looking;
  if (!before) {
    gSay("Your browser is downloading a copy. When it has finished, choose Open a "
      + "presentation and pick the downloaded file.", false);
    return;
  }
  watchDownloads(before);
}

/// Wait for a presentation that was not in Downloads before, and open it.
///
/// A file counts once it is non-empty and the same size on two looks in a
/// row: some browsers create the final name first and fill it in after.
function watchDownloads(before, timeoutMs) {
  const started = Date.now();
  const limit = timeoutMs || 180000;
  let seen = null;
  gSay("Waiting for your browser to download the presentation\u2026 "
    + "(sign in to Google in the new tab if it asks)", true);
  const tick = async () => {
    if (!gWatch) return;
    let now = null;
    try { now = await deckSizes(before.dir); } catch (e) { /* look again next time */ }
    if (!gWatch) return;
    if (now) {
      let found = null;
      for (const [path, size] of now) {
        if (size > 0 && before.files.get(path) !== size) { found = { path, size }; break; }
      }
      if (found && seen && seen.path === found.path && seen.size === found.size) {
        stopGoogleWatch();
        $("gLink").value = "";
        $("path").value = found.path;
        await openDeck();
        return;
      }
      seen = found;
    }
    if (Date.now() - started > limit) {
      gWatch = null;
      gSay("No download has arrived. If the new tab showed an error, check that you can "
        + "open the presentation in Google Slides. If it downloaded somewhere other than "
        + "your Downloads folder, choose Open a presentation and pick it.", false);
      return;
    }
    gWatch.timer = setTimeout(tick, 1200);
  };
  gWatch = { timer: setTimeout(tick, 1200) };
}

