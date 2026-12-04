// --- Version history -------------------------------------------------------------
//
// The way back. Xenon saves over the file a moment after every change, so
// the file alone only ever holds the newest state; the server keeps
// earlier ones (`/api/versions`): the file as it was when it was first
// changed, then one every ten minutes of work. This sheet lists them by
// date, shows any of them slide by slide, and can go back to one or open
// one as a copy beside the file.
//
// Every picture in it is the engine's: of the open presentation
// (`/api/slide`) for the "Now" row, and of the version's own bytes
// (`/api/version/slide`) for the rest. Nothing is drawn here.
//
// Going back loses nothing. The server first writes what is open to the
// file and keeps that as a version too, so the step back can be taken
// back from this same list. What it cannot keep is Undo: the presentation
// that is open afterwards is the version, as opened.
// ---------------------------------------------------------------------------

/// The sheet while it is open: the versions listed (`rows`, newest
/// first), the one being looked at (`at`: its number, null for what is
/// open now, undefined for none), how many slides that has (`count`),
/// which is shown (`n`), and whether a restore or a copy is under way.
let versions = null;
/// Which look at a version is the newest: an answer to an older one is
/// dropped.
let versionSeq = 0;

const VERSION_MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// When a version is from, the way a person would say it: "Today, 14:05",
/// "Yesterday, 09:12", "28 Nov, 16:40" (with the year when it is not this
/// one). `unix` is in seconds.
function versionWhen(unix) {
  const d = new Date(unix * 1000), now = new Date();
  const time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const dayOf = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((dayOf(now) - dayOf(d)) / 86400000);
  if (days === 0) return `Today, ${time}`;
  if (days === 1) return `Yesterday, ${time}`;
  const year = d.getFullYear() === now.getFullYear() ? "" : ` ${d.getFullYear()}`;
  return `${d.getDate()} ${VERSION_MONTHS[d.getMonth()]}${year}, ${time}`;
}

/// How long ago that was, roughly: "a moment ago", "25 minutes ago",
/// "3 hours ago", "2 days ago", "5 weeks ago", "4 months ago".
function versionAgo(unix) {
  const mins = Math.max(0, Math.round((Date.now() / 1000 - unix) / 60));
  const say = (n, word) => `${n} ${word}${n === 1 ? "" : "s"} ago`;
  if (mins < 2) return "a moment ago";
  if (mins < 60) return say(mins, "minute");
  if (mins < 60 * 36) return say(Math.round(mins / 60), "hour");
  const days = Math.round(mins / 1440);
  if (days < 14) return say(days, "day");
  if (days < 70) return say(Math.round(days / 7), "week");
  return say(Math.round(days / 30), "month");
}

/// The date of a version as part of a file's name: "3 Dec 2026 14.05".
/// No character a file name cannot hold.
function versionStamp(unix) {
  const d = new Date(unix * 1000);
  const two = (v) => String(v).padStart(2, "0");
  return `${d.getDate()} ${VERSION_MONTHS[d.getMonth()]} ${d.getFullYear()} ${two(d.getHours())}.${two(d.getMinutes())}`;
}

/// What the sheet says above the list; `warn` for something that went
/// wrong.
function sayVersions(text, warn) {
  const el = $("versionSay");
  el.textContent = text;
  el.classList.toggle("warn", !!warn);
}

/// Open the sheet and ask the server what it has kept of this file.
async function openVersions() {
  if (slideCount === 0 || presenting || !$("versionSheet").hidden) return;
  closePops();
  if (typing || cellTyping || typingStop) await stopTyping();
  if (cropping) await finishCrop(true);
  versions = { rows: [], at: undefined, count: 0, n: current, busy: false };
  $("versionSheet").classList.remove("listed");
  $("versionPanes").hidden = true;
  $("versionFoot").hidden = true;
  sayVersions("Looking for earlier versions…");
  $("versionSheet").hidden = false;
  $("versionClose").focus();
  await loadVersions();
}

/// Ask for the list and show it, with the newest version looked at.
/// `trouble` is said in place of the usual line above the list: what just
/// went wrong, when the list is being read again because of it.
async function loadVersions(trouble) {
  const s = versions;
  let data;
  try {
    const res = await fetch("/api/versions");
    data = await res.json();
    if (!res.ok) throw new Error(data.error || "the list could not be read");
  } catch (e) {
    if (versions === s) sayVersions("The versions could not be listed: " + (e.message || e), true);
    return;
  }
  if (versions !== s) return;
  s.rows = Array.isArray(data.versions) ? data.versions : [];
  const listed = !!data.has_file && s.rows.length > 0;
  $("versionSheet").classList.toggle("listed", listed);
  $("versionPanes").hidden = !listed;
  $("versionFoot").hidden = !listed;
  const every = data.every_min || 10;
  if (trouble) sayVersions(trouble, true);
  else if (!data.has_file) {
    sayVersions("This presentation has not been saved to a file yet. Once it has, Xenon keeps earlier versions of it and lists them here.");
  } else if (!listed) {
    sayVersions(`No earlier versions yet. Xenon keeps one when you first change a file, and then every ${every} minutes while you work on it.`);
  } else {
    sayVersions(`Xenon keeps a version when you first change a file, and then every ${every} minutes while you work on it. They are kept on this computer only.`);
  }
  if (!listed) return;
  paintVersions();
  await pickVersion(s.rows[0].v);
}

/// One row of the list: a small picture of the first slide, and when the
/// version is from. `v` is null for the presentation as it is now.
function versionRow(v, title, under, src) {
  const li = document.createElement("li");
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "vRow";
  btn.dataset.v = v === null ? "now" : String(v);
  btn.setAttribute("aria-pressed", "false");
  const img = document.createElement("img");
  img.alt = "";
  img.loading = "lazy";
  img.src = src;
  const words = textNode("span", "vWords", "");
  words.append(textNode("span", "vWhen", title), textNode("span", "vAgo", under));
  btn.append(img, words);
  btn.addEventListener("click", () => pickVersion(v));
  li.append(btn);
  return li;
}

/// The list: what is open now first, then the versions, newest first.
function paintVersions() {
  const s = versions;
  const rows = [versionRow(null, "Now", "What you are working on", "/api/slide?n=0&scale=0.25")];
  for (const r of s.rows) {
    rows.push(versionRow(r.v, versionWhen(r.when), versionAgo(r.when), `/api/version/slide?v=${r.v}&n=0&scale=0.25`));
  }
  $("versionList").replaceChildren(...rows);
}

/// Look at version `v` (null: the presentation as it is now), on the
/// slide that was being looked at where it has one.
async function pickVersion(v) {
  const s = versions;
  if (!s || s.busy) return;
  const seq = ++versionSeq;
  s.at = v;
  s.count = 0;
  for (const btn of $("versionList").querySelectorAll(".vRow")) {
    const on = btn.dataset.v === (v === null ? "now" : String(v));
    btn.setAttribute("aria-pressed", on ? "true" : "false");
    if (on) btn.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
  const row = s.rows.find((r) => r.v === v);
  $("versionWhich").textContent = row ? `${versionWhen(row.when)} — ${versionAgo(row.when)}` : "The presentation as it is now";
  $("versionRestore").disabled = true;
  $("versionCopy").disabled = true;
  let shape = { count: slideCount, cx: slideCx, cy: slideCy };
  if (v !== null) {
    try {
      const res = await fetch(`/api/version?v=${v}`);
      const info = await res.json();
      if (!res.ok && info.gone) {
        // Let go since the list was read: the list is read again.
        if (versions === s && seq === versionSeq) await loadVersions(versionRefusal(info));
        return;
      }
      if (!res.ok) throw new Error(info.error || "it could not be opened");
      shape = { count: info.slide_count, cx: info.slide_cx_emu, cy: info.slide_cy_emu };
    } catch (e) {
      if (versions === s && seq === versionSeq) versionTrouble("This version cannot be shown: " + (e.message || e));
      return;
    }
  }
  if (versions !== s || seq !== versionSeq) return;
  s.count = shape.count;
  $("versionFrame").style.setProperty("--slide-w", String(shape.cx > 0 ? shape.cx : 16));
  $("versionFrame").style.setProperty("--slide-h", String(shape.cy > 0 ? shape.cy : 9));
  $("versionRestore").disabled = v === null;
  $("versionCopy").disabled = v === null;
  showVersionSlide(s.n);
}

/// Say, where the slide would be, why there is none to show.
function versionTrouble(text) {
  $("versionImg").hidden = true;
  $("versionMsg").hidden = false;
  $("versionMsg").textContent = text;
  $("versionCount").textContent = "";
  $("versionPrev").disabled = true;
  $("versionNext").disabled = true;
}

/// Show slide `n` of the version being looked at: the engine's picture of
/// it, in an <img>.
function showVersionSlide(n) {
  const s = versions;
  if (!s || !s.count || s.at === undefined) return;
  s.n = Math.max(0, Math.min(s.count - 1, n));
  const img = $("versionImg");
  $("versionMsg").hidden = true;
  img.hidden = false;
  img.alt = `Slide ${s.n + 1}`;
  img.src = s.at === null ? `/api/slide?n=${s.n}&scale=1` : `/api/version/slide?v=${s.at}&n=${s.n}&scale=1`;
  $("versionCount").textContent = `Slide ${s.n + 1} of ${s.count}`;
  $("versionPrev").disabled = s.n <= 0;
  $("versionNext").disabled = s.n >= s.count - 1;
}

/// Look at the version above or below the one being looked at.
function stepVersion(by) {
  const s = versions;
  if (!s || !s.rows.length) return;
  const order = [null, ...s.rows.map((r) => r.v)];
  const at = order.indexOf(s.at === undefined ? null : s.at) + by;
  if (at >= 0 && at < order.length) pickVersion(order[at]);
}

function closeVersions() {
  if ($("versionSheet").hidden) return;
  $("versionSheet").hidden = true;
  versions = null;
  versionSeq++;
  $("versionImg").removeAttribute("src");
  $("versionList").replaceChildren();
  // The server stops holding the version that was being looked at.
  fetch("/api/version/done", { method: "POST" }).catch(() => {});
}

/// Why the server would not do it, in words for the person.
function versionRefusal(data) {
  if (data && data.changed) {
    return "Another program has saved over this file since it was opened here, so nothing was changed. Press Ctrl+S to choose which to keep, then try again.";
  }
  if (data && data.gone) return "That version is no longer kept.";
  return String((data && (data.error || data.message)) || "It could not be done").replace(/^E_[A-Z_]+:\s*/, "");
}

/// Send the restore or the copy that is under way, and take the deck the
/// server answers with. Null (and the reason said) when it was refused.
async function sendVersion(url, body) {
  const s = versions;
  s.busy = true;
  $("versionRestore").disabled = true;
  $("versionCopy").disabled = true;
  // A save that was waiting its turn is not needed: the server writes
  // what is open to the file before it puts anything in its place.
  clearTimeout(autosaveTimer);
  autosaveTimer = null;
  await settleNotes();
  let res, data = {};
  try {
    res = await fetch(url, { method: "POST", body });
    data = await res.json().catch(() => ({}));
  } catch (e) {
    data = { error: "Could not reach Xenon: " + e };
  }
  if (res && res.ok) return data;
  if (versions === s) {
    s.busy = false;
    // A version that has since been let go: the list is read again.
    if (data.gone) await loadVersions(versionRefusal(data));
    else {
      sayVersions(versionRefusal(data), true);
      $("versionRestore").disabled = s.at === null;
      $("versionCopy").disabled = s.at === null;
    }
  }
  return null;
}

/// Go back to the version being looked at. Asked first: it replaces what
/// is in the file, and Undo does not reach back across it.
async function restoreVersion() {
  const s = versions;
  const row = s && s.rows.find((r) => r.v === s.at);
  if (!row || s.busy) return;
  const answer = await askUser({
    title: "Restore this version?",
    text: `The presentation goes back to how it was ${versionAgo(row.when)} (${versionWhen(row.when)}). What you have now is kept as a version too, so you can come back to it from this list.`,
    ok: "Restore", okIcon: "restart",
  });
  if (answer !== "ok" || versions !== s) return;
  const was = s.n;
  const data = await sendVersion("/api/version/restore", String(row.v));
  if (!data) return;
  closeVersions();
  applyDeck(data);
  // On the slide that was being looked at, and said once it is drawn:
  // the stage's own line would otherwise be the last word.
  await showSlide(Math.min(was, slideCount - 1));
  setStatus(`Restored the version of ${versionWhen(row.when)}`);
}

/// Open the version being looked at as a file of its own, beside this
/// one and named after it and the version's date. This presentation's
/// file is left as it is.
async function copyVersion() {
  const s = versions;
  const row = s && s.rows.find((r) => r.v === s.at);
  if (!row || s.busy) return;
  const was = s.n;
  const name = `${(deckTitle || "Presentation").slice(0, 110)} (${versionStamp(row.when)})`;
  const data = await sendVersion(`/api/version/copy?v=${row.v}`, name);
  if (!data) return;
  closeVersions();
  applyDeck(data);
  await showSlide(Math.min(was, slideCount - 1));
  setStatus(`Opened a copy: ${String(data.path || "").split(/[\\/]/).pop()}`);
}

/// The keys of the sheet: Esc closes it, left and right turn the slides
/// of the version being looked at, up and down go from version to
/// version. Every other key is left to the button or list it is on.
function keyVersions(e) {
  if ($("versionSheet").hidden) return false;
  const s = versions;
  if (e.key === "Escape") closeVersions();
  else if (!s || s.busy) return true;
  else if (e.key === "ArrowLeft" || e.key === "PageUp") showVersionSlide(s.n - 1);
  else if (e.key === "ArrowRight" || e.key === "PageDown") showVersionSlide(s.n + 1);
  else if (e.key === "ArrowUp") stepVersion(-1);
  else if (e.key === "ArrowDown") stepVersion(1);
  else return true;
  e.preventDefault();
  return true;
}

$("versionsBtn").addEventListener("click", openVersions);
$("versionClose").addEventListener("click", closeVersions);
$("versionPrev").addEventListener("click", () => { if (versions) showVersionSlide(versions.n - 1); });
$("versionNext").addEventListener("click", () => { if (versions) showVersionSlide(versions.n + 1); });
$("versionRestore").addEventListener("click", restoreVersion);
$("versionCopy").addEventListener("click", copyVersion);
// A click on the dark round the sheet closes it, as it does a menu.
$("versionSheet").addEventListener("mousedown", (e) => { if (e.target === $("versionSheet")) closeVersions(); });
$("versionImg").addEventListener("error", () => {
  if (versions && $("versionImg").getAttribute("src")) versionTrouble("This slide could not be drawn.");
});
