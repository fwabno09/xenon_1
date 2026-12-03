//! The layout holds still: nothing a person does while editing changes
//! the size of the slide, and no bar pushes the page wider or taller.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_ui::PAGE;

/// The text of one function of the page's script, by its opening line.
fn body(start: &str) -> &'static str {
    xenon_ui::function_body(start).unwrap_or_else(|| panic!("{start} is in the page"))
}

/// **The slide does not change size when something is selected or
/// typed in.** Reported: "whenever I click on a text box it adjusts the
/// slide to be smaller, then when I click on it again to type the slide
/// gets bigger ... I need it so that the slide does not change size
/// whenever I click on something to edit it". The format bar wrapped
/// onto a second row when a selection's controls did not fit, and the
/// slide gave up that row's height. Measured before the fix in a 990px
/// window: 44px with nothing selected, 77px with a text box selected,
/// 44px while typing. The bar is now one row of a fixed height that
/// never wraps; what does not fit scrolls sideways.
#[test]
fn the_format_bar_is_one_fixed_row_so_the_slide_never_changes_size() {
    let css = PAGE.split("  #fmtBar {\n").nth(1).expect("the bar's rule");
    let css = css.split('}').next().expect("a closed rule");
    assert!(css.contains("flex-wrap: nowrap;"), "{css}");
    assert!(
        css.contains("height: 58px; box-sizing: border-box;"),
        "a fixed height, not a minimum: {css}"
    );
    assert!(!css.contains("min-height"), "{css}");
    assert!(
        css.contains("overflow-x: auto; overflow-y: hidden;"),
        "too much scrolls, it does not grow: {css}"
    );
    assert!(
        PAGE.contains("#fmtBar > * { flex: none; }"),
        "controls keep their size rather than squash"
    );
    assert!(
        !PAGE.contains("flex-wrap: wrap;\n    padding: 5px 12px"),
        "the wrapping rule is gone"
    );
    // The wheel reaches what is off the edge, and the edge says there is more.
    assert!(PAGE.contains(r#"$("fmtBar").addEventListener("wheel", (e) => {"#));
    let edges = body("function paintBarEdges() {");
    assert!(edges.contains(r#"$("barBack").hidden = !left;"#));
    assert!(edges.contains(r#"$("barMore").hidden = !right;"#));
    assert!(PAGE.contains(r#"$("barMore").addEventListener("click", () => pageBar(1));"#));
    // Undo and Redo do not scroll away with the rest.
    assert!(PAGE.contains(
        "#fmtBar > #fgHistory {
    position: sticky; left: 0;"
    ));
    // In a narrow window the bar brings a selection's own controls into
    // view -- once, when what it shows controls FOR changes, so that it
    // never fights a person scrolling it.
    let follow = body("function barFollowsSelection() {");
    assert!(follow.contains("if (shows === barShows) return;"));
    assert!(follow.contains("bar.scrollTo({ left: to });"));
    assert!(body("function syncBar() {")
        .contains("setTimeout(() => { barFollowsSelection(); paintBarEdges(); }, 0);"));
}

/// **The top bar and the footer never push the page wider or taller.**
/// Measured in a 583px window: each time "Saving..." appeared beside the
/// presentation's name the top bar ran 32px past the window, the page
/// grew a sideways scrollbar, and the scrollbar's height came out of the
/// slide -- so everything jumped after every edit and jumped back two
/// seconds later. The page itself no longer scrolls; the top bar's
/// buttons give up their words before anything is pushed off the edge;
/// and the footer is one line whatever its status says.
#[test]
fn the_top_bar_and_the_footer_fit_any_window() {
    assert!(PAGE.contains("html, body { height: 100%; margin: 0; overflow: hidden; }"));
    assert!(PAGE.contains(
        "@media (max-width: 780px) {
    #saveTop, #verifyBtn { font-size: 0;"
    ));
    assert!(PAGE.contains("header > button { flex: none; }"));
    let name = PAGE
        .split(
            "  #deckName {
",
        )
        .nth(1)
        .expect("the name's rule");
    let name = name.split('}').next().expect("a closed rule");
    assert!(
        name.contains("flex: 0 1 auto;") && name.contains("text-overflow: ellipsis;"),
        "the name is what shortens: {name}"
    );
    let footer = PAGE
        .split(
            "  footer {
",
        )
        .nth(1)
        .expect("the footer's rule");
    let footer = footer.split('}').next().expect("a closed rule");
    assert!(footer.contains("flex-wrap: nowrap;"), "{footer}");
    assert!(!footer.contains("flex-wrap: wrap"), "{footer}");
}

/// **The whole slide is in view in any window.** What it may be tall
/// is the stage less the arrows under it: "100%" left those out, and
/// in a short window the slide's top went behind the bar.
#[test]
fn the_slide_leaves_room_for_the_arrows_under_it() {
    assert!(PAGE.contains("container-type: size;"));
    assert!(PAGE.contains("max-height: max(80px, calc(100cqh - 52px));"));
}
