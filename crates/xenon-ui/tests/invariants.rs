//! What the page must never do, whatever it grows into: draw a slide,
//! load anything off this machine, wait on a browser dialog, or say it can
//! do something it cannot.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_ui::PAGE;

/// **Xenon asks its own questions.** An embedded browser may switch
/// `confirm()` off and answer "no" for the person: the Xenon button
/// then did nothing at all whenever there were unsaved edits, as did
/// Delete slide, Discard all changes and Clear list.
#[test]
fn no_feature_waits_on_a_browser_dialog() {
    for native in ["confirm(", "alert(", "prompt("] {
        assert!(
            !PAGE.contains(native),
            "{native} can be switched off by the browser"
        );
    }
    let part = |start: &str| {
        let rest = PAGE
            .split(start)
            .nth(1)
            .unwrap_or_else(|| panic!("{start} is in the page"));
        rest.split("\n}\n").next().expect("its body").to_string()
    };
    for start in [
        "async function resetAllAsk() {",
        "async function clearRecents() {",
    ] {
        assert!(
            part(start).contains("await askUser({"),
            "{start} asks in the page"
        );
    }
    // A slide is deleted at once, as in every editor: Undo brings it
    // back, so there is nothing to ask.
    assert!(!part("async function deleteSlide() {").contains("askUser"));
    // Every way out of a deck with unsaved work asks, the picker's too.
    assert!(part("async function openDeck() {").contains("await okToLeave()"));
    // A double click on Xenon must not answer its own question: only
    // the dialog's buttons and Esc do.
    assert!(!PAGE.contains(r#"$("askSheet").addEventListener("click""#));
}

/// The page is text. A raw control byte in it (one NUL sat in the script
/// for a long time) makes tools treat the file as binary, and the HTML
/// parser replaces it before the script ever sees it.
#[test]
fn the_page_source_holds_no_control_characters() {
    let bad: Vec<usize> = PAGE
        .bytes()
        .enumerate()
        .filter(|(_, b)| *b < 0x20 && *b != b'\n')
        .map(|(i, _)| i)
        .collect();
    assert!(bad.is_empty(), "control bytes at offsets {bad:?}");
}

/// **The hostile-deck discipline, made mechanical.** Shape names and
/// diagnostic messages from an untrusted `.pptx` reach this page. Every
/// one of them goes through `textContent` or an attribute assignment;
/// none of the sinks below appears anywhere in the page, so a deck
/// cannot inject markup through a diagnostic payload. The origin checks
/// are VV-INV-2's other half: a page that loads nothing off-machine
/// names no off-machine origin.
#[test]
fn the_page_uses_no_markup_sink_and_names_no_off_machine_origin() {
    for sink in [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "eval(",
        "new Function(",
    ] {
        assert!(
            !PAGE.contains(sink),
            "the page must never route engine-derived text through {sink}"
        );
    }
    // **Deliberately blunt: no off-machine origin may appear anywhere in
    // this page, in any position.** This fired once on a `placeholder`
    // attribute reading "https://…" in the hyperlink box -- inert text
    // the browser never fetches, and arguably a false positive. The
    // placeholder was reworded rather than the check narrowed, because
    // a rule that admits "origins are fine in *these* positions" is a
    // rule whose exceptions have to be re-audited every time the page
    // grows, and this one does not.
    //
    // The page still *handles* off-machine URLs: `set_run_hyperlink`
    // takes one the user types at runtime and puts it in a transaction.
    // That URL is never fetched by the page, never becomes a `src` or
    // an `href`, and never appears in this file -- which is exactly the
    // distinction this check keeps sharp.
    //
    // **One host IS named, on purpose, and only as a guard.**
    // `docs.google.com` appears where the page checks that a pasted
    // link is a Google Slides presentation, before it sends the browser
    // to that presentation's download address in a new tab
    // (`the_google_slides_link_is_the_pages_only_way_off_this_machine`
    // pins how narrow that is). No scheme-and-host literal is written
    // even there: the address is rebuilt at runtime from the parsed
    // link's own origin, so the blunt check below holds unchanged.
    for origin in ["http://", "https://", "//cdn", "//unpkg", "//fonts."] {
        assert!(
            !PAGE.contains(origin),
            "VV-INV-2: the page must name no off-machine origin, found {origin}"
        );
    }
}

/// **The footer's honesty, held to the code.** SPEC-09's v0.2 surface is
/// still wider than this slice, and the page's own scope line says so.
/// This test couples the two directions in both senses: the line must
/// keep naming what is genuinely absent, *and* those things must really
/// still be absent -- and the capabilities it now claims must really be
/// present. A scope line is only worth having if changing the code
/// without changing it fails a build.
///
/// The list of absences shrank this run, deliberately and with the code
/// to match: a selection overlay and an editing surface now exist. What
/// remains absent is narrower and is asserted structurally below rather
/// than taken on the sentence's word.
#[test]
fn the_pages_scope_line_still_matches_what_the_page_can_actually_do() {
    let scope = PAGE
        .split(r#"<span id="scope">"#)
        .nth(1)
        .and_then(|tail| tail.split("</span>").next())
        .expect("the footer's scope line");

    for absent in [
        "no report export",
        "no before/after compare",
        // "no slide delete or reorder" used to be here. It came out
        // when those three ops landed -- not to quiet the guard, but
        // because the line no longer says it: a denial that is no
        // longer true is the one thing this test must NOT keep
        // enforcing. The claim that replaced it is checked below,
        // against the endpoints, the same way every other positive
        // claim in this line is.
    ] {
        assert!(
            scope.contains(absent),
            "the scope line must keep naming {absent:?} as not implemented: {scope}"
        );
    }

    // **No report export, proven rather than promised.** The page holds
    // the verbatim report in `reportText`; an export would have to turn
    // that into a file, and the only way to do that in a browser is to
    // build a Blob or a data: URL from it. Neither construct appears, so
    // the claim is structural: there is no code path by which the report
    // could leave the page as a file.
    assert!(
        !PAGE.contains("new Blob("),
        "the page builds no file from data it holds; a report export would need one"
    );
    assert!(
        !PAGE.contains("data:text") && !PAGE.contains("data:application"),
        "no data: URL export path may appear while the scope line denies one"
    );

    // **No before/after compare.** The word appears exactly once in the
    // whole page -- in the scope line, denying the feature. A compare
    // view would name itself somewhere: a button, a handler, a CSS class.
    // (An earlier draft of this test looked for the word "baseline" and
    // matched `align-items: baseline` in the stylesheet; a check that
    // can be tripped by unrelated CSS proves nothing, which is why the
    // count is pinned to the one deliberate occurrence instead.)
    assert_eq!(
        PAGE.matches("compare").count(),
        1,
        "the only mention of compare must be the scope line denying it"
    );

    // **VV-INV-1 stays structural.** The selection overlay is DOM boxes
    // positioned from the engine's own xfrm -- never a drawing surface.
    // A <canvas> in this page would be the second rendering path the
    // invariant exists to forbid, whatever it was drawn with.
    assert!(
        !PAGE.contains("<canvas") && !PAGE.contains("getContext("),
        "a drawing surface exists now, which VV-INV-1 forbids outright"
    );

    // What the line *claims*, checked to be real.
    assert!(
        PAGE.contains("/api/browse"),
        "the line claims browsing; the page must really call the browse endpoint"
    );
    assert!(
        PAGE.contains(r#"id="present""#) && PAGE.contains("requestFullscreen"),
        "the line claims a presentation mode"
    );
    assert!(
        PAGE.contains("/api/save/bytes") && PAGE.contains("/api/save/to"),
        "the line claims saving a copy, by download and to a path"
    );
    assert!(
        scope.contains("virtualiz"),
        "the scope line should say the lists virtualize: {scope}"
    );
    // The line claims a deck can be created here, not only opened --
    // which is only true if the start screen's second choice reaches a
    // real endpoint.
    assert!(
        scope.contains("create a deck"),
        "the scope line must say a deck can be created: {scope}"
    );
    assert!(
        PAGE.contains("/api/new"),
        "the line claims creating a deck; the page must really call the endpoint"
    );
    // The line now claims the three slide-lifecycle ops where it used
    // to deny two of them, so each has to be real in the page.
    assert!(
        scope.contains("delete, duplicate and reorder slides"),
        "the scope line must say what it can now do to slides: {scope}"
    );
    for op in ["delete_slide", "duplicate_slide", "reorder_slide"] {
        assert!(
            PAGE.contains(op),
            "the line claims {op}; the page must really compose it"
        );
    }
    assert!(
        PAGE.contains("/api/verify/status") && PAGE.contains("/api/verify/cancel"),
        "the page must really poll and really offer a cancel"
    );
}

/// **No two functions in the page may share a name.**
///
/// The page is one classic script, where two `function f()`
/// declarations are not an error -- the later one silently wins.
/// This file had exactly that: a no-argument `refreshDeck` and a
/// later `refreshDeck(index)`, so the boot call `refreshDeck()`
/// reached the indexed one with `undefined`, `Math.min(undefined,
/// n)` gave `NaN`, and `current` was `NaN` from the moment the deck
/// loaded. The visible symptom was a counter reading "NaN / 4"; the
/// real cost was that every feature keyed on the current slide --
/// the whole edit panel among them -- was dead until the user
/// clicked a thumbnail.
///
/// Nothing about that is visible in a diff, a review or a test of
/// either function on its own, which is why the guard is a scan of
/// the whole file rather than a test of the one that broke.
#[test]
fn no_function_name_is_declared_twice_in_the_page() {
    let mut seen: Vec<&str> = Vec::new();
    let mut twice: Vec<&str> = Vec::new();
    // Declarations only (`function name(`), not expressions assigned
    // to a `const`, which the engine would reject outright.
    for (at, _) in PAGE.match_indices("function ") {
        let rest = &PAGE[at + "function ".len()..];
        let Some(open) = rest.find('(') else { continue };
        let name = rest[..open].trim();
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        {
            continue;
        }
        if seen.contains(&name) {
            if !twice.contains(&name) {
                twice.push(name);
            }
        } else {
            seen.push(name);
        }
    }
    assert!(
        twice.is_empty(),
        "these function names are declared more than once, and the              later declaration silently wins: {twice:?}"
    );
    // The scan has to have found the page's functions at all, or an
    // empty result would read as a pass.
    assert!(
        seen.len() > 60,
        "the scan found only {} function declarations; it is probably              no longer matching the page",
        seen.len()
    );
}
