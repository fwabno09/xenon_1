// ---------------------------------------------------------------------------
// Wiring
// ---------------------------------------------------------------------------
$("openBtn").addEventListener("click", openDeck);
$("path").addEventListener("keydown", (e) => { if (e.key === "Enter") openDeck(); });
$("verifyBtn").addEventListener("click", runVerify);
$("prevBtn").addEventListener("click", () => showSlide(current - 1));
$("nextBtn").addEventListener("click", () => showSlide(current + 1));
$("cancelBtn").addEventListener("click", cancelVerify);
$("diagsView").addEventListener("scroll", paintRows, { passive: true });
$("strip").addEventListener("scroll", paintStrip, { passive: true });
document.addEventListener("visibilitychange", () => {
  // Browsers throttle timers hard in a hidden tab, so a backgrounded page
  // can sit on an elapsed figure that is minutes stale -- which reads as
  // "hung" to the returning user, the exact ambiguity this panel exists to
  // remove. Poll once immediately on return so the first thing they see is
  // current.
  if (document.visibilityState === "visible" && verifyJob !== null) pollVerify();
});
window.addEventListener("resize", () => {
  if (slideCount === 0) return;
  measureThumb();
  paintStrip();
  if (report) paintRows();
});

for (const b of document.querySelectorAll("#filters button")) {
  b.addEventListener("click", () => {
    filter = b.dataset.sev;
    for (const o of document.querySelectorAll("#filters button")) {
      o.setAttribute("aria-pressed", o === b ? "true" : "false");
    }
    if (report) { $("diagsView").scrollTop = 0; renderReport(); }
  });
}

// SPEC-09's keyboard map, the subset this slice implements.

