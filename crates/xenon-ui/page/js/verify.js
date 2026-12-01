// ---------------------------------------------------------------------------
// Verify: started on the server's worker thread and polled.
//
// The engine offers no intermediate progress signal for verify (its only
// in-flight hook is the cancellation epoch), so this reports two true things
// -- how long the call has been running, and that the server answered a
// poll this instant -- and explicitly declines to show a percentage it would
// have to invent.
// ---------------------------------------------------------------------------
const POLL_MS = 250;
let verifyJob = null;
let pollTimer = null;
let pollsAnswered = 0;

function verifyRunningUi(on) {
  $("verifyBtn").disabled = on || slideCount === 0;
  $("verifyBox").hidden = !on;
  $("cancelBtn").disabled = false;
}

function stopPolling() {
  if (pollTimer !== null) { clearInterval(pollTimer); pollTimer = null; }
  verifyJob = null;
}

async function runVerify() {
  if (verifyJob !== null) return;
  $("report").hidden = false;
  closeOptions();
  document.body.classList.remove("picking");
  verifyRunningUi(true);
  pollsAnswered = 0;
  $("verifyLine").textContent = "Verifying — starting…";
  $("verifyNote").textContent =
    "The engine reports no per-step progress for verify, so this is elapsed time plus a live " +
    "server poll, not a percentage. Cancel is the engine's own cancellation epoch (E_CANCELLED).";
  setStatus("Verifying…");
  try {
    const res = await fetch("/api/verify/start", { method: "POST" });
    const started = await res.json();
    if (!res.ok || typeof started.job !== "number") {
      failVerify(started.error || "verify could not be started");
      return;
    }
    verifyJob = started.job;
    pollTimer = setInterval(pollVerify, POLL_MS);
    pollVerify();
  } catch (e) {
    failVerify("verify could not be started: " + e);
  }
}

async function pollVerify() {
  if (verifyJob === null) return;
  const job = verifyJob;
  try {
    const res = await fetch(`/api/verify/status?job=${job}`);
    const s = await res.json();
    if (verifyJob !== job) return;
    if (s.state === "running") {
      pollsAnswered++;
      const secs = (s.elapsed_ms / 1000).toFixed(1);
      $("verifyLine").textContent =
        `verifying — ${secs}s elapsed · server answered ${pollsAnswered} progress ` +
        `poll${pollsAnswered === 1 ? "" : "s"}` +
        (s.cancel_requested ? " · cancel requested, stopping at the next slide boundary" : "");
      setStatus(`Verifying… ${secs} s`);
      return;
    }
    stopPolling();
    await collectVerify(job, s);
  } catch (e) {
    // A failed poll is itself information. Say so rather than freezing on
    // the last good line, which is the exact failure this endpoint exists
    // to make impossible.
    $("verifyLine").textContent = "Verifying — lost contact with the viewer: " + e;
  }
}

async function collectVerify(job, status) {
  try {
    const res = await fetch(`/api/verify/result?job=${job}`);
    const text = await res.text();
    if (!res.ok) { failVerify(text); return; }
    // VV-INV-3: keep the bytes exactly as received, then parse a view of
    // them. `reportText` is never rebuilt from `report`.
    reportText = text;
    report = JSON.parse(text);
    expanded.clear();
    verifyRunningUi(false);
    $("filters").hidden = false;
    $("diagsView").hidden = false;
    $("diagsView").scrollTop = 0;
    renderReport();
    const total = (report.diagnostics || []).length;
    const secs = ((status.elapsed_ms || 0) / 1000).toFixed(1);
    setStatus(`Verified: ${total} finding${total === 1 ? "" : "s"} in ${secs} s`);
  } catch (e) {
    failVerify("verify result could not be read: " + e);
  }
}

function failVerify(detail) {
  stopPolling();
  verifyRunningUi(false);
  $("report").hidden = false;
  closeOptions();
  document.body.classList.remove("picking");
  $("filters").hidden = true;
  $("diagsView").hidden = true;
  $("reportNote").replaceChildren(textNode("div", null, detail));
  setStatus("Verification did not complete");
}

async function cancelVerify() {
  if (verifyJob === null) return;
  $("cancelBtn").disabled = true;
  try {
    const res = await fetch("/api/verify/cancel", { method: "POST" });
    const data = await res.json();
    $("verifyLine").textContent = data.engine_call_signalled
      ? "cancel sent to the running engine call; it stops at the next slide boundary…"
      : "cancel recorded; the engine call had not started yet and will not start.";
  } catch (e) {
    $("verifyLine").textContent = "Could not cancel: " + e;
    $("cancelBtn").disabled = false;
  }
}

// ---------------------------------------------------------------------------
// Report display model (VV-REQ-7).
//
// Two properties matter and are worth stating separately:
//
//  1. "Lists virtualize" -- rows are uniform-height, and only the window
//     intersecting the scroll viewport is in the DOM. 2063 diagnostics cost
//     ~20 <li> elements, not 2063.
//  2. "grouping collapses classes > 50 per slide behind a count expander" --
//     partitions of report.diagnostics keyed by (slide, class) with more
//     than GROUP_THRESHOLD members become ONE row carrying the count, at the
//     position of their first member so the engine's own ordering survives.
//
// "no diagnostic is ever dropped from export": every row holds *indices*
// into report.diagnostics, and report itself is never written to. Report
// export is not implemented in this slice (the footer says so), but the
// bytes it would write are `reportText`, which no code path below touches.
// reportSelfCheck() proves the reachability half of that at runtime.
// ---------------------------------------------------------------------------
function groupKey(d) { return `${d.slide}\u0000${d.class}`; }

function filteredIndices() {
  const all = (report && report.diagnostics) || [];
  const out = [];
  for (let i = 0; i < all.length; i++) {
    if (filter === "all" || all[i].severity === filter) out.push(i);
  }
  return out;
}

function buildRows() {
  const all = (report && report.diagnostics) || [];
  const idx = filteredIndices();

  const members = new Map();
  for (const i of idx) {
    const k = groupKey(all[i]);
    let m = members.get(k);
    if (!m) { m = []; members.set(k, m); }
    m.push(i);
  }

  const emitted = new Set();
  const out = [];
  for (const i of idx) {
    const k = groupKey(all[i]);
    const m = members.get(k);
    if (m.length > GROUP_THRESHOLD) {
      if (emitted.has(k)) continue;
      emitted.add(k);
      out.push({ kind: "group", key: k, slide: all[i].slide, cls: all[i].class, members: m });
      if (expanded.has(k)) for (const j of m) out.push({ kind: "diag", i: j, nested: true });
    } else {
      out.push({ kind: "diag", i, nested: false });
    }
  }
  rows = out;
}

// The runtime proof of VV-REQ-7's hard clause. Walks the display model and
// collects every diagnostic index it can reach; `reachable` must equal the
// number of diagnostics the current filter selects, for every filter and
// every expand/collapse state. Exposed so it can be called from a console
// against a real deck.
function reportSelfCheck() {
  const all = (report && report.diagnostics) || [];
  const seen = new Set();
  for (const r of rows) {
    if (r.kind === "group") { for (const j of r.members) seen.add(j); }
    else seen.add(r.i);
  }
  const filtered = filteredIndices().length;
  return {
    total: all.length,
    filtered: filtered,
    reachable: seen.size,
    rows: rows.length,
    collapsedGroups: rows.filter((r) => r.kind === "group").length,
    domNodes: $("diags").childElementCount,
    ok: seen.size === filtered,
  };
}
window.__xenonReportSelfCheck = reportSelfCheck;

function renderReport() {
  buildRows();
  $("diagsSpacer").style.height = (rows.length * ROW_H) + "px";
  paintRows();
  updateReportNote();
}

function paintRows() {
  const view = $("diagsView");
  const list = $("diags");
  const total = rows.length;
  const first = Math.max(0, Math.floor(view.scrollTop / ROW_H) - OVERSCAN);
  const last = Math.min(total, Math.ceil((view.scrollTop + view.clientHeight) / ROW_H) + OVERSCAN);
  list.style.transform = `translateY(${first * ROW_H}px)`;
  const kids = [];
  for (let p = first; p < last; p++) kids.push(makeRow(rows[p], p, total));
  list.replaceChildren(...kids);
}

function makeRow(row, pos, total) {
  const li = document.createElement("li");
  li.tabIndex = 0;
  li.setAttribute("role", "option");
  li.setAttribute("aria-posinset", String(pos + 1));
  li.setAttribute("aria-setsize", String(total));

  if (row.kind === "group") {
    const open = expanded.has(row.key);
    li.className = "grp";
    li.setAttribute("aria-expanded", open ? "true" : "false");
    const top = textNode("div", "top");
    top.append(
      textNode("span", "sev", "group"),
      textNode("span", null, row.cls || ""),
      textNode("span", null, `slide ${row.slide}`)
    );
    const n = row.members.length;
    li.append(top, textNode("div", "msg", open
      ? `${n} diagnostics of this class on this slide — shown; activate to collapse`
      : `${n} diagnostics of this class on this slide (over ${GROUP_THRESHOLD}) — activate to show all`));
    li.setAttribute("aria-label",
      `${row.cls || "diagnostics"} on slide ${row.slide}, ${n} collapsed`);
    const toggle = () => {
      if (expanded.has(row.key)) expanded.delete(row.key); else expanded.add(row.key);
      renderReport();
    };
    li.addEventListener("click", toggle);
    li.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggle(); }
    });
    return li;
  }

  const d = ((report && report.diagnostics) || [])[row.i] || {};
  li.className = `diag ${d.severity || ""}${row.nested ? " nested" : ""}`;
  const top = textNode("div", "top");
  top.append(
    textNode("span", "sev", d.severity || "?"),
    textNode("span", null, d.class || ""),
    textNode("span", null, `slide ${d.slide}`)
  );
  li.append(top, textNode("div", "msg", d.message || ""));
  // Attribute values, not markup: a hostile message cannot escape either of
  // these into the document.
  li.title = d.message || "";
  li.setAttribute("aria-label",
    `${d.class || "diagnostic"}, ${d.severity || "unknown severity"}, slide ${d.slide}: ${d.message || ""}`);

  const jump = () => { if (d.slide >= 1) showSlide(d.slide - 1); };
  li.addEventListener("click", jump);
  li.addEventListener("keydown", (e) => { if (e.key === "Enter") jump(); });
  return li;
}

function updateReportNote() {
  const note = $("reportNote");
  const all = (report && report.diagnostics) || [];
  const check = reportSelfCheck();
  note.replaceChildren();

  if (all.length === 0) {
    // SPEC-09 edge case: say what was actually checked, never "perfect deck".
    note.append(textNode("div", null, "No issues found by the detectors that ran."));
  } else if (check.filtered === 0) {
    note.append(textNode("div", null, `No ${filter} diagnostics (${all.length} total).`));
  } else {
    // State the display strategy out loud, including that it drops nothing.
    note.append(textNode("div", null,
      `${all.length} diagnostic(s) in the report · ${check.filtered} match the ${filter} filter · ` +
      `${check.rows} list row(s), ${check.collapsedGroups} of them a collapsed class · ` +
      `${check.domNodes} row(s) actually in the DOM.`));
    note.append(textNode("div", null,
      `All ${check.filtered} filtered diagnostics remain reachable in this list; nothing was ` +
      `removed from the report this page received.`));
  }

  // The report's own honest disclosure of what did NOT run, surfaced rather
  // than hidden -- App L C.6.4's absence-of-looking vs absence-of-finding.
  const skipped = (report && report.skipped_detectors) || [];
  if (skipped.length) {
    note.append(textNode("div", null, `Not run: ${skipped.join(", ")}`));
  }

  const banner = $("checkBanner");
  banner.hidden = check.ok;
  if (!check.ok) {
    banner.textContent =
      `Display bug: ${check.reachable} of ${check.filtered} filtered diagnostics are reachable ` +
      `in this list. The report itself still holds all ${check.total}.`;
  }
}

