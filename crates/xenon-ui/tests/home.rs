//! The home page: what Xenon shows when no presentation is open.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_ui::PAGE;

/// **Nothing lies on the Xenon button.** A tall menu scrolls in the
/// room under what opened it, and an open window passes the press on.
#[test]
fn the_xenon_button_works_the_first_time() {
    let place = PAGE.split("function placePop(").nth(1).expect("placePop");
    let place = place
        .split(
            "
}
",
        )
        .next()
        .expect("its body");
    assert!(place.contains("const below = full <= under || under >= over;"));
    assert!(PAGE.contains(r#"e.target.classList.contains("modal")"#));
}

/// The start screen exists, offers both routes, and is what a deckless
/// viewer shows.
#[test]
fn the_start_screen_offers_both_ways_in() {
    assert!(PAGE.contains(r#"id="start""#), "a start screen");
    assert!(PAGE.contains(r#"id="startOpen""#), "an open-a-deck choice");
    assert!(PAGE.contains(r#"id="startNew""#), "a create-a-deck choice");
    assert!(
        PAGE.contains("/api/new"),
        "the create choice must call the endpoint"
    );
    // The create path must land in the editor, not just open a deck.
    // The editor is the bar above the slide, which every open deck
    // has; a new one is pointed at it rather than at a side panel.
    let new_deck = PAGE
        .split("async function newDeck()")
        .nth(1)
        .expect("newDeck");
    let new_deck = new_deck
        .split("async function goHome()")
        .next()
        .expect("its body");
    assert!(
        new_deck.contains("applyDeck(data)"),
        "a new deck is applied like any other"
    );
    assert!(
        new_deck.contains("Text box"),
        "and the user is told where to start"
    );
    assert!(
        PAGE.contains(r#"id="fmtBar""#),
        "the bar it points at exists"
    );
}

/// The home page is what the user asked for, held to the page: two
/// buttons, the recent list wired to its endpoints, and the Google
/// Slides route explained without naming an off-machine address.
#[test]
fn the_home_page_has_two_ways_in_and_the_recent_list() {
    for needed in [
        r#"id="startOpen""#,
        r#"id="startNew""#,
        r#"id="recentGrid""#,
        r#"id="recentClear""#,
        "/api/recent",
        "/api/recent/thumb?key=",
        "/api/recent/remove",
        "/api/recent/clear",
        "Google Slides",
        r#"id="gLink""#,
    ] {
        assert!(PAGE.contains(needed), "the home page needs {needed}");
    }
    // The typed-path row moved into the picker; nothing may still reach
    // for the old controls.
    assert!(!PAGE.contains("startPath") && !PAGE.contains("startGo"));
    // Clearing forgets a list, not files, and asks first.
    assert!(PAGE.contains("function clearRecents") && PAGE.contains("Only the list is cleared"));
    // The foot of the page says of saving what happens: a change is
    // written to the opened file a moment later, and the file as it was
    // is kept first. It used to say the opened file is never changed,
    // which stopped being so when Xenon began to save as the work goes.
    let foot = PAGE
        .split(r#"<div class="startFoot">"#)
        .nth(1)
        .expect("the home page's foot");
    let foot = foot.split("</div>").next().expect("the end of the foot");
    assert!(!foot.contains("never changed") && !foot.contains("writes a copy"));
    for needed in [
        "Your files never leave it",
        "Changes are saved to the file you opened",
        "first keeps the file as it was",
    ] {
        assert!(foot.contains(needed), "the home page's foot needs {needed}");
    }
}
