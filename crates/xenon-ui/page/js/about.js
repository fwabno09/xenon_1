// ---------------------------------------------------------------------------
// About. The version comes from the server, which is the binary that is
// actually running -- not from a string in this page that could be left
// behind by a rebuild.
// ---------------------------------------------------------------------------
function openAbout() { $("aboutSheet").hidden = false; $("aboutClose").focus(); }
function closeAbout() { $("aboutSheet").hidden = true; }
$("aboutBtn").addEventListener("click", openAbout);
$("aboutClose").addEventListener("click", closeAbout);
$("aboutSheet").addEventListener("click", (e) => { if (e.target === $("aboutSheet")) closeAbout(); });
(async () => {
  try {
    const a = await (await fetch("/api/about")).json();
    $("aboutVer").textContent = a.version;
    $("footVer").textContent = "v" + a.version;
    $("startVer").textContent = "v" + a.version;
  } catch (e) { /* the sheet still opens; it just shows no number */ }
})();

