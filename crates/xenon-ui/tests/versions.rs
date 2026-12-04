//! Version history: the button beside the presentation's name, and the
//! sheet that lists the earlier versions kept of its file, shows any of
//! them, goes back to one and opens one as a copy. Each test pins how the
//! feature is built into the page; what the server keeps and does is
//! tested with the server (`crates/xenon-viewer/src/tests/version_history.rs`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_ui::PAGE;

/// The text of one function of the page's script, by its opening line.
fn body(start: &str) -> &'static str {
    xenon_ui::function_body(start).unwrap_or_else(|| panic!("{start} is in the page"))
}

/// Every one of `needed` is in `text`.
fn has_all(text: &str, needed: &[&str]) {
    for n in needed {
        assert!(text.contains(n), "{n}\n--- in ---\n{text}");
    }
}

/// Where `needle` is in `text`.
fn at(text: &str, needle: &str) -> usize {
    text.find(needle)
        .unwrap_or_else(|| panic!("{needle}\n--- in ---\n{text}"))
}

/// **History is beside the name.** One button, after the name and the
/// note that says "Saved", shown whenever a presentation is open and put
/// away with it. It wears an icon and keeps its word until the window is
/// as narrow as the one where Present loses its own.
#[test]
fn history_is_a_button_beside_the_presentations_name() {
    let (name, saved, history, spacer) = (
        at(PAGE, r#"<input id="deckName""#),
        at(PAGE, r#"<button id="saveState""#),
        at(PAGE, r#"<button id="versionsBtn" type="button" hidden"#),
        at(PAGE, r#"<button id="saveTop""#),
    );
    assert!(name < saved && saved < history && history < spacer);
    has_all(
        PAGE,
        &[
            r#"'#versionsBtn': "history""#,
            r#"$("versionsBtn").addEventListener("click", openVersions);"#,
            "#versionsBtn[hidden] { display: none; }",
            "@media (max-width: 540px) {\n    #versionsBtn { font-size: 0;",
        ],
    );
    let deck = body("function applyDeck(state) {");
    has_all(
        deck,
        &[
            "$(\"versionsBtn\").hidden = true;\n    closeVersions();",
            r#"$("versionsBtn").hidden = false;"#,
        ],
    );
}

/// **The sheet lists what the server kept, and says so when there is
/// nothing.** A presentation with no file, and a file with no versions
/// yet, each get a sentence instead of an empty list; otherwise the list
/// starts with the presentation as it is now and the newest version is
/// the one looked at.
#[test]
fn the_sheet_lists_the_versions_or_says_why_there_are_none() {
    has_all(
        PAGE,
        &[
            r#"<div id="versionSheet" class="modal" hidden role="dialog" aria-modal="true" aria-labelledby="versionTitle">"#,
            r#"<h2 id="versionTitle">Version history</h2>"#,
            r#"<ul id="versionList" aria-label="Versions, newest first"></ul>"#,
            r#"'Version history': "history""#,
        ],
    );
    let load = body("async function loadVersions(trouble) {");
    has_all(
        load,
        &[
            r#"const res = await fetch("/api/versions");"#,
            "const listed = !!data.has_file && s.rows.length > 0;",
            r#"$("versionSheet").classList.toggle("listed", listed);"#,
            "This presentation has not been saved to a file yet.",
            "No earlier versions yet. Xenon keeps one when you first change a file, and then every ${every} minutes while you work on it.",
            "They are kept on this computer only.",
            "await pickVersion(s.rows[0].v);",
        ],
    );
    let paint = body("function paintVersions() {");
    has_all(
        paint,
        &[
            r#"versionRow(null, "Now", "What you are working on", "/api/slide?n=0&scale=0.25")"#,
            "versionRow(r.v, versionWhen(r.when), versionAgo(r.when), `/api/version/slide?v=${r.v}&n=0&scale=0.25`)",
        ],
    );
    // Typing and cropping are put away before the sheet opens, and the
    // sheet is not opened over a slide show.
    let open = body("async function openVersions() {");
    has_all(
        open,
        &[
            r#"if (slideCount === 0 || presenting || !$("versionSheet").hidden) return;"#,
            "if (typing || cellTyping || typingStop) await stopTyping();",
            "versions = { rows: [], at: undefined, count: 0, n: current, busy: false };",
        ],
    );
}

/// **Every slide in the sheet is the engine's picture** (VV-INV-1): an
/// `<img>` whose address is the open presentation's slide or the
/// version's, and nothing drawn by the page. A version is asked for by
/// the number the list gave it.
#[test]
fn a_version_is_shown_as_the_engines_pictures() {
    has_all(
        PAGE,
        &[
            r#"<div id="versionFrame"><img id="versionImg" alt=""><div id="versionMsg" hidden></div></div>"#,
        ],
    );
    let show = body("function showVersionSlide(n) {");
    has_all(
        show,
        &[
            "s.n = Math.max(0, Math.min(s.count - 1, n));",
            "img.src = s.at === null ? `/api/slide?n=${s.n}&scale=1` : `/api/version/slide?v=${s.at}&n=${s.n}&scale=1`;",
            "$(\"versionCount\").textContent = `Slide ${s.n + 1} of ${s.count}`;",
        ],
    );
    let pick = body("async function pickVersion(v) {");
    has_all(
        pick,
        &[
            "const seq = ++versionSeq;",
            "const res = await fetch(`/api/version?v=${v}`);",
            "if (versions !== s || seq !== versionSeq) return;",
            // The slide has the version's own shape, not the open deck's.
            r#"$("versionFrame").style.setProperty("--slide-w", String(shape.cx > 0 ? shape.cx : 16));"#,
            // What is open now can be looked at, not gone back to.
            r#"$("versionRestore").disabled = v === null;"#,
            r#"$("versionCopy").disabled = v === null;"#,
            "showVersionSlide(s.n);",
        ],
    );
    // A version let go since the list was read: the list is read again.
    has_all(
        pick,
        &[
            "if (!res.ok && info.gone) {",
            "await loadVersions(versionRefusal(info));",
        ],
    );
    let versions_js = PAGE
        .split("// --- Version history ---")
        .nth(1)
        .and_then(|rest| rest.split("// --- ").next())
        .expect("the version history script");
    for drawn in ["<canvas", "getContext", "drawImage", "createImageBitmap"] {
        assert!(!versions_js.contains(drawn), "{drawn}");
    }
}

/// **Going back is asked first and says what it keeps.** Xenon's own
/// question, never the browser's; the server is sent the version's
/// number and answers with the deck that is then open, which the page
/// takes like any opened deck, on the slide that was being looked at.
#[test]
fn restoring_is_asked_first_and_takes_the_deck_the_server_answers_with() {
    let restore = body("async function restoreVersion() {");
    has_all(
        restore,
        &[
            "const row = s && s.rows.find((r) => r.v === s.at);",
            "if (!row || s.busy) return;",
            r#"title: "Restore this version?","#,
            "What you have now is kept as a version too, so you can come back to it from this list.",
            r#"ok: "Restore", okIcon: "restart","#,
            r#"if (answer !== "ok" || versions !== s) return;"#,
            r#"const data = await sendVersion("/api/version/restore", String(row.v));"#,
            "closeVersions();\n  applyDeck(data);",
            "await showSlide(Math.min(was, slideCount - 1));",
            "setStatus(`Restored the version of ${versionWhen(row.when)}`);",
        ],
    );
    let (asked, sent) = (
        at(restore, "await askUser({"),
        at(restore, "await sendVersion("),
    );
    assert!(asked < sent, "asked before anything is sent");
    // What was typed in the notes strip reaches the engine first, and a
    // save that was waiting its turn is put away: the server saves.
    let send = body("async function sendVersion(url, body) {");
    has_all(
        send,
        &[
            "s.busy = true;",
            "clearTimeout(autosaveTimer);\n  autosaveTimer = null;\n  await settleNotes();",
            r#"res = await fetch(url, { method: "POST", body });"#,
            "if (res && res.ok) return data;",
            "if (data.gone) await loadVersions(versionRefusal(data));",
            "sayVersions(versionRefusal(data), true);",
        ],
    );
    let why = body("function versionRefusal(data) {");
    has_all(
        why,
        &[
            "Another program has saved over this file since it was opened here, so nothing was changed.",
            "That version is no longer kept.",
        ],
    );
}

/// **A copy is named after the presentation and the version's date**, in
/// characters a file name can hold, and is opened in the presentation's
/// place.
#[test]
fn a_copy_is_named_for_the_presentation_and_the_date() {
    let copy = body("async function copyVersion() {");
    has_all(
        copy,
        &[
            r#"const name = `${(deckTitle || "Presentation").slice(0, 110)} (${versionStamp(row.when)})`;"#,
            "const data = await sendVersion(`/api/version/copy?v=${row.v}`, name);",
            "closeVersions();\n  applyDeck(data);",
        ],
    );
    let stamp = body("function versionStamp(unix) {");
    has_all(stamp, &["${two(d.getHours())}.${two(d.getMinutes())}"]);
    assert!(
        !stamp.contains("toLocale"),
        "the same name on every machine"
    );
}

/// **The sheet has the keyboard while it is open.** Esc closes it, left
/// and right turn the slides of the version, up and down go from version
/// to version; nothing reaches the editor behind it. Closing tells the
/// server to let go of the version it was holding.
#[test]
fn the_sheet_has_its_own_keys_and_lets_go_when_closed() {
    let sheets = body("function keySheets(e) {");
    assert!(
        sheets.starts_with("\n  if (keyVersions(e)) return true;"),
        "{sheets}"
    );
    let keys = body("function keyVersions(e) {");
    has_all(
        keys,
        &[
            r#"if ($("versionSheet").hidden) return false;"#,
            r#"if (e.key === "Escape") closeVersions();"#,
            r#"else if (e.key === "ArrowLeft" || e.key === "PageUp") showVersionSlide(s.n - 1);"#,
            r#"else if (e.key === "ArrowRight" || e.key === "PageDown") showVersionSlide(s.n + 1);"#,
            r#"else if (e.key === "ArrowUp") stepVersion(-1);"#,
            r#"else if (e.key === "ArrowDown") stepVersion(1);"#,
            "else return true;\n  e.preventDefault();\n  return true;",
        ],
    );
    let close = body("function closeVersions() {");
    has_all(
        close,
        &[
            "versions = null;\n  versionSeq++;",
            r#"$("versionImg").removeAttribute("src");"#,
            r#"fetch("/api/version/done", { method: "POST" }).catch(() => {});"#,
        ],
    );
}

/// **Every control of the sheet wears an icon**, and help says where the
/// versions are and that they are on this computer only.
#[test]
fn the_sheets_controls_have_icons_and_help_names_history() {
    has_all(
        PAGE,
        &[
            r#"'#versionClose': "close""#,
            r#"'#versionPrev': "prev", '#versionNext': "next", '#versionCopy': "duplicate", '#versionRestore': "restart""#,
            r#"<button id="versionCopy" type="button""#,
            r#"<button id="versionRestore" class="primary" type="button""#,
            "<tr><td>History</td><td>Beside the presentation&rsquo;s name: the earlier versions Xenon has kept of the file",
            "They are kept on this computer only</td></tr>",
            "<em>History</em>, beside the presentation&rsquo;s name, lists those earlier versions.",
        ],
    );
    // The page no longer says a file it opened is never changed: it is
    // saved over as the work goes, which is why the versions are kept.
    assert!(!PAGE.contains("is never modified"));
}
