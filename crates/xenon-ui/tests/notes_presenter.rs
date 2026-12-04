//! Speaker notes under the slide, and the show with notes: the notes are
//! typed in a strip that saves as it is typed in, and "Present with notes"
//! turns this window into the presenter's view while the audience is given
//! a window that holds the slide alone. Each test pins how the feature is
//! built into the page.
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

/// **The notes are under the slide.** One strip between the slide and the
/// slide arrows, a plain text area. The box in the Slide menu, and the
/// button that had to be pressed to keep what was typed in it, are gone.
#[test]
fn the_notes_strip_is_under_the_slide_and_the_old_box_is_gone() {
    has_all(
        PAGE,
        &[
            r#"<div id="notesBar" hidden>"#,
            r#"<textarea id="notesStrip" spellcheck="true" autocomplete="off" aria-label="Speaker notes for this slide""#,
            r#"placeholder="Click to add speaker notes""#,
            r#"$("notesBar").prepend(icon("notes"));"#,
        ],
    );
    let (view, strip, foot) = (
        at(PAGE, r#"id="stageView""#),
        at(PAGE, r#"id="notesBar""#),
        at(PAGE, r#"id="stageFoot""#),
    );
    assert!(
        view < strip && strip < foot,
        "the strip is between the slide and its arrows"
    );
    for gone in ["notesText", "applyNotes", "notesSave"] {
        assert!(!PAGE.contains(gone), "{gone} is still in the page");
    }
}

/// **Notes save as they are typed.** What is typed is sent when the
/// typing pauses and when the strip is left, by the engine's own
/// `set_slide_notes`, without drawing anything again: notes are in no
/// slide's picture. One visit to the strip is one step for Undo, and the
/// slide is found again by its own id, since it may have another number
/// by the time the notes are sent.
#[test]
fn notes_are_sent_quietly_when_the_typing_pauses() {
    has_all(
        PAGE,
        &[
            "const NOTES_PAUSE_MS = 600;",
            r#"$("notesStrip").addEventListener("input", notesTyped);"#,
            r#"$("notesStrip").addEventListener("blur", notesLeft);"#,
        ],
    );
    has_all(
        body("function notesTyped() {"),
        &[
            r#"if (!notesGroup) notesGroup = newGroup("notes");"#,
            "timer: setTimeout(sendNotes, NOTES_PAUSE_MS),",
        ],
    );
    let send = body("function sendNotes() {");
    has_all(
        send,
        &[
            "slideFlags.findIndex((f) => f && f.id === d.id)",
            r#"await sendTxn([{ set_slide_notes: { slide: at, text: d.text } }], "set_slide_notes", d.group);"#,
        ],
    );
    assert!(
        !send.contains("postEdit("),
        "notes are sent without a redraw"
    );
    has_all(
        body("function notesLeft() {"),
        &["sendNotes();", "notesGroup = null;"],
    );
}

/// **The notes are the engine's.** The strip shows what the engine last
/// reported for the slide being looked at, on every slide turn -- except
/// while it holds text the engine has not been sent yet, which a redraw
/// must not take away. Notes typed for a slide that has been left are
/// sent, not dropped.
#[test]
fn the_strip_shows_the_engines_notes_unless_it_holds_unsent_text() {
    has_all(
        body("function paintNotesStrip() {"),
        &[
            r#"$("notesBar").hidden = slideCount === 0;"#,
            "if (notesDirty && notesDirty.id !== id) sendNotes();",
            "if (notesShown === id && (notesDirty || notesBusy)) return;",
            "const text = notesOf(current);",
        ],
    );
    has_all(
        body("function paintSlideControls() {"),
        &["paintNotesStrip();"],
    );
}

/// **Nothing overtakes notes that were typed.** Before another edit, a
/// save, leaving the deck, Undo or Redo, or the show, what the strip holds
/// has reached the engine -- so the file, the history and the presenter's
/// view all have the notes as they were typed.
#[test]
fn typed_notes_reach_the_engine_before_anything_that_depends_on_them() {
    has_all(
        body("async function postEdit(txn, label, group, opts) {"),
        &["if (notesDirty) await settleNotes();"],
    );
    for start in [
        "async function openSave() {",
        "async function okToLeave() {",
        "async function stepHistory(back) {",
    ] {
        has_all(body(start), &["await settleNotes();"]);
    }
    let save = body("async function saveHere() {");
    assert!(
        at(save, "await settleNotes();") < at(save, "saveHereOnce("),
        "the notes are sent before the file is written"
    );
    let show = body("async function enterPresent(withNotes) {");
    assert!(
        at(show, "await settleNotes();") < at(show, "await presentShow(presentAt);"),
        "the notes are sent before the show reads them"
    );
    has_all(
        body("function settleNotes() {"),
        &["if (notesDirty) sendNotes();", "return notesLane;"],
    );
}

/// **Notes never cross from one deck to another.** Closing a deck, or
/// opening another, drops what was typed and not sent, and a send that was
/// already queued for the old deck is not made.
#[test]
fn a_closed_deck_takes_its_unsent_notes_with_it() {
    has_all(
        body("function dropNotes() {"),
        &["notesDirty = null;", "notesDeck++;"],
    );
    has_all(
        body("function sendNotes() {"),
        &["const deck = notesDeck;", "deck === notesDeck"],
    );
    assert!(
        PAGE.matches("\n    dropNotes();\n").count() + PAGE.matches("\n  dropNotes();\n").count()
            >= 2,
        "on closing a deck and on opening one"
    );
}

/// **Present has a second way beside it.** The button still starts the
/// plain show; the arrow joined to it offers the two ways, each with an
/// icon, and says in a line what "with notes" does.
#[test]
fn present_is_a_button_with_a_second_way_beside_it() {
    has_all(
        PAGE,
        &[
            r#"<span id="presentSplit">"#,
            r#"<button id="presentMore" class="primary" disabled type="button" aria-haspopup="menu""#,
            r#"$("presentBtn").addEventListener("click", () => enterPresent());"#,
            r#"$("presentMore").addEventListener("click", openPresentMenu);"#,
            r##"'#presentMore': "chevDown""##,
        ],
    );
    has_all(
        body("function openPresentMenu() {"),
        &[
            r#"{ label: "Present full screen", ic: "present", hint: "F", run: () => enterPresent() },"#,
            r#"{ label: "Present with notes", ic: "notes", run: enterPresenter },"#,
            "The slide alone opens in a second window",
        ],
    );
    // Both are off while there is no deck, and on with one.
    has_all(
        PAGE,
        &[
            r#"$("presentMore").disabled = true;"#,
            r#"$("presentMore").disabled = false;"#,
        ],
    );
}

/// **The audience's window is asked for while the click is being
/// handled.** A browser opens a window for a page only then, so the
/// window is opened before the show waits for anything. With notes the
/// presenter's view stays a window among the others: the whole screen is
/// not asked for.
#[test]
fn the_audiences_window_is_asked_for_before_the_show_waits_for_anything() {
    let show = body("async function enterPresent(withNotes) {");
    let asked = at(show, "if (withNotes === true) startPresenter();");
    assert!(
        asked < at(show, "await "),
        "nothing is waited for before the window is opened"
    );
    has_all(show, &["if (!presenter) tryFullscreen(true);"]);
    let start = body("function startPresenter() {");
    has_all(start, &["const screen = openAudience();"]);
    assert!(!start.contains("await "), "{start}");
    assert!(
        at(start, "const screen = openAudience();")
            < at(start, r#"$("presenter").hidden = false;"#),
        "the window comes first"
    );
}

/// **There is one show.** The slide in either window is the engine's
/// picture in an image, put there by the same `swapIn` as in the plain
/// show: on the audience's two pictures while they have a window, else on
/// this window's own. The presenter's "showing now" is that same picture.
#[test]
fn the_one_show_is_put_on_the_audiences_pictures() {
    has_all(
        body("function showImages() {"),
        &[
            "if (s && !s.win.closed) return { img: s.img, old: s.old };",
            r#"return { img: $("presentImg"), old: $("presentOld") };"#,
        ],
    );
    has_all(
        body("async function swapIn(url, want) {"),
        &[
            "const { img, old } = showImages();",
            "paintPresenterNow(url, want);",
            "const seen = !presenter || img.offsetParent !== null;",
        ],
    );
    has_all(
        body("async function presentShow(n) {"),
        &["paintPresenter();"],
    );
    let open = body("function openAudience() {");
    has_all(
        open,
        &[
            r#"const old = doc.createElement("img"), img = doc.createElement("img"), say = doc.createElement("div");"#,
            "doc.body.replaceChildren(old, img, say);",
            "win.ondblclick = full;",
        ],
    );
    // The window is named after its head is filled in, or the name is lost.
    assert!(
        at(open, "doc.head.replaceChildren(style);") < at(open, r#"doc.title = "Slide show";"#)
    );
}

/// **The presenter's view.** The slide now showing, the one after it (the
/// engine's picture of the next slide the show will go to: hidden slides
/// are skipped), the notes in large text, and a clock that can be paused
/// and started again.
#[test]
fn the_presenters_view_has_the_slide_the_next_one_the_notes_and_a_clock() {
    has_all(
        PAGE,
        &[
            r#"<div id="presenter" hidden>"#,
            r#"<span id="pvClock""#,
            r#"<img id="pvNowImg""#,
            r#"<img id="pvNextImg""#,
            r#"<div id="pvEnd" hidden>This is the last slide</div>"#,
            r#"<div id="pvNotes"></div>"#,
            r#"<span id="pvScreenSay"></span>"#,
            "font-size: clamp(17px, 2.1vw, 30px);",
            r#"$("pvPause").addEventListener("click", toggleClock);"#,
            r#"$("pvReset").addEventListener("click", resetClock);"#,
            r#"$("pvNext").addEventListener("click", presentNext);"#,
            r#"$("pvExit").addEventListener("click", exitPresent);"#,
        ],
    );
    for id in ["pvPause", "pvReset", "pvExit", "pvPrev", "pvNext", "pvOpen"] {
        assert!(
            PAGE.contains(&format!(r#"<button id="{id}" type="button""#)),
            "{id}"
        );
        assert!(PAGE.contains(&format!("'#{id}': \"")), "{id} has an icon");
    }
    has_all(
        body("function paintPresenter() {"),
        &[
            "$(\"pvCount\").textContent = `Slide ${presentAt + 1} of ${slideCount}`;",
            r#"$("pvNotes").textContent = text || "No notes for this slide.";"#,
            "const next = nextShown(presentAt + 1, 1);",
            "loadPresenterNext(next !== presentAt ? next : -1);",
        ],
    );
    has_all(
        body("async function loadPresenterNext(n) {"),
        &["const res = await fetch(`/api/slide?n=${n}&scale=1`);"],
    );
    has_all(
        body("function toggleClock() {"),
        &[
            r#"setLabel($("pvPause"), "Pause", "pause");"#,
            r#"setLabel($("pvPause"), "Resume", "replay");"#,
        ],
    );
    has_all(
        body("function paintClock() {"),
        &["const ms = p.ran + (p.since === null ? 0 : performance.now() - p.since);"],
    );
}

/// **A click on the presenter's slide is a click on the slide.** It moves
/// the show on, and -- as in the plain show -- not on a slide whose timing
/// turns "On click" off.
#[test]
fn a_click_on_the_slide_now_showing_follows_the_slides_own_timing() {
    has_all(
        PAGE,
        &[r#"$("pvNowImg").addEventListener("click", presenterSlideClicked);"#],
    );
    has_all(
        body("function presenterSlideClicked() {"),
        &["if (t && !t.advance_on_click) return;", "presentNext();"],
    );
    // And a click anywhere else in the view is not a click on the slide.
    has_all(
        PAGE,
        &[r##"if (e.target.closest("#presentBar, #presenter")) return;"##],
    );
}

/// **Keys in the audience's window run the show.** Whichever window has
/// the keyboard, the arrows and the rest are the show's. F fills the
/// screen with the audience's window, and Esc there is left to the
/// browser, whose way out of the full screen it is.
#[test]
fn keys_in_the_audiences_window_run_the_show() {
    has_all(
        body("function audienceKey(e, full) {"),
        &[
            r#"if (e.key === "Escape") return;"#,
            r#"if (e.key === "f" || e.key === "F") { full(); e.preventDefault(); return; }"#,
            "keyPresent(e);",
        ],
    );
    has_all(
        body("function openAudience() {"),
        &["win.onkeydown = (e) => audienceKey(e, full);"],
    );
}

/// **A window that does not open leaves the show working.** The
/// presenter's view runs alone and says so, with a button that tries
/// again; a window that is closed during the show is noticed, and the
/// show goes on.
#[test]
fn a_window_that_does_not_open_leaves_the_show_working() {
    has_all(
        body("function startPresenter() {"),
        &[r#"why: screen ? "" : "blocked""#],
    );
    has_all(
        body("function openAudience() {"),
        &["if (!doc || !doc.body || !doc.head) return null;"],
    );
    has_all(
        body("function paintAudienceState() {"),
        &[
            r#"$("pvOpen").hidden = !!p.screen;"#,
            "The audience's window was closed. The show goes on here.",
            "The show goes on here, and the button tries again.",
        ],
    );
    has_all(
        body("function reopenAudience() {"),
        &[
            "p.screen = openAudience();",
            "if (p.screen) presentShow(presentAt);",
        ],
    );
    has_all(
        body("function paintClock() {"),
        &["if (p.screen && p.screen.win.closed) audienceGone(p.screen.win);"],
    );
    has_all(
        PAGE,
        &[r#"$("pvOpen").addEventListener("click", reopenAudience);"#],
    );
}

/// **The audience's window ends with the show.** Ending the show, closing
/// the deck and leaving the page each close it; and leaving the full
/// screen, which ends the plain show, does not end the show with notes,
/// which never asked for it.
#[test]
fn the_show_with_notes_ends_with_its_window() {
    has_all(
        body("function stopPresenter() {"),
        &[
            "clearInterval(presenterTick);",
            "p.screen.win.close();",
            r#"$("present").classList.remove("notesMode");"#,
        ],
    );
    has_all(
        body("async function exitPresent() {"),
        &["stopPresenter();"],
    );
    has_all(body("async function goHome() {"), &["stopPresenter();"]);
    has_all(
        PAGE,
        &[
            r#"window.addEventListener("pagehide", stopPresenter);"#,
            "if (!document.fullscreenElement && presenting && !presenter) exitPresent();",
        ],
    );
}

/// **"Drawing slide N" is said only while the slide is being fetched.**
/// The timer that brings the message up is put away as soon as the
/// picture is in hand: left running, it came up during any transition
/// longer than its wait and stayed on the slide.
#[test]
fn the_drawing_message_does_not_come_up_during_a_transition() {
    let show = body("async function presentShow(n) {");
    let put_away = at(
        show,
        "clearTimeout(slow);\n    msg.hidden = true;\n    await swapIn(url, want);",
    );
    assert!(at(show, "const slow = setTimeout(") < put_away);
    // In the presenter's view the message is over the view, not behind it.
    has_all(PAGE, &["#present.notesMode > #presentMsg {"]);
}

/// **Help says what the two are.** The shortcuts list names the show with
/// notes and the notes under the slide.
#[test]
fn help_names_the_notes_and_the_show_with_notes() {
    has_all(
        PAGE,
        &[
            "<tr><td>Present with notes</td><td>The arrow beside Present.",
            "<tr><td>Notes under the slide</td><td>What to say on the slide.",
        ],
    );
    for name in ["chevDown", "pause", "restart"] {
        assert!(
            PAGE.contains(&format!(r#"<svg class="i" data-i="{name}""#)),
            "{name} is drawn"
        );
    }
}
