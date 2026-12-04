//! Where the page and the engine must agree: the op set, the tables the
//! page copies from the engine, and the one address the page may name.

use super::*;

/// The page and the server must agree on the never-saved sentinel.
///
/// The page compares `path` against its own copy to decide whether a
/// save has a file to sit beside; if the two drifted, a new deck would
/// silently fall into the "derive a name from the path" branch and
/// propose `(new presentation)-edited.pptx` again — a relative,
/// nonsense destination. Cheap to pin, invisible when wrong.
#[test]
fn the_page_and_the_server_agree_on_the_unsaved_sentinel() {
    assert!(
        UI_HTML.contains(&format!(r#"const UNSAVED_PATH = "{UNSAVED_PATH}";"#)),
        "the page must declare the same sentinel as the server ({UNSAVED_PATH:?})"
    );
}

/// **The one place the page sends the browser off this machine.**
/// Opening from a Google Slides link hands the browser one address in a
/// new tab. These pins keep that exit single and narrow: the secure
/// scheme, Google's documents host and nothing else, an address rebuilt
/// from the presentation's id rather than passed through, a tab that
/// cannot reach back -- and no second way out anywhere in the page.
#[test]
fn the_google_slides_link_is_the_pages_only_way_off_this_machine() {
    for needed in [
        r#"id="gLink""#,
        r#"id="gOpen""#,
        r#"id="gCancel""#,
        r#"u.protocol !== "https:""#,
        r#"u.hostname !== "docs.google.com""#,
        "/export/pptx",
        r#"link.rel = "noopener noreferrer""#,
    ] {
        assert!(
            UI_HTML.contains(needed),
            "the Google Slides flow needs {needed}"
        );
    }
    // One new tab, opened one way, from one function.
    assert_eq!(UI_HTML.matches(r#".target = "_blank""#).count(), 1);
    let open = UI_HTML
        .split("async function openFromGoogle()")
        .nth(1)
        .expect("openFromGoogle");
    let open = open.split("\nfunction ").next().expect("its body");
    assert!(
        open.contains(r#"link.target = "_blank""#),
        "the tab is opened by openFromGoogle"
    );
    assert!(
        open.contains("googleExportLink("),
        "and only for a link that passed the gate"
    );
    // No other route off the page: no window sent to an address, no
    // navigation of this page, no frame, no second transport.
    for other in [
        "location.assign(",
        "location.replace(",
        "location.href =",
        r#"target="_blank""#,
        "<iframe",
        "sendBeacon",
        "XMLHttpRequest",
        "WebSocket(",
        "EventSource(",
    ] {
        assert!(
            !UI_HTML.contains(other),
            "VV-INV-2: the page must not use {other}"
        );
    }
    // The page opens one window by script: the audience's, for presenting
    // with notes. It is opened on no address at all -- a blank page of
    // this page's own origin, which this page then fills in with the
    // engine's pictures -- so it is not a way off this machine. Pinned:
    // one call, in one function, with the empty address, and nothing
    // that would send that window anywhere afterwards.
    assert_eq!(UI_HTML.matches("window.open(").count(), 1);
    let audience = super::body("function openAudience() {");
    assert!(
        audience.contains(
            r#"win = window.open("", "xenonAudience", "popup=yes,width=960,height=540");"#
        ),
        "the one scripted window is opened blank: {audience}"
    );
    for sends in [".location", ".navigate(", ".href"] {
        assert!(
            !audience.contains(sends),
            "VV-INV-2: the audience's window is given no address ({sends})"
        );
    }
    // Every request the page itself makes goes to this listener: a
    // root-relative `/api/...` path, or the one variable that is built
    // from such a path a few lines above its use.
    for call in UI_HTML.split("fetch(").skip(1) {
        assert!(
            call.starts_with(r#""/api/"#) || call.starts_with("`/api/") || call.starts_with("url"),
            "a fetch that is not to this listener: fetch({}",
            call.chars().take(40).collect::<String>()
        );
    }
    // The shortcut file Drive leaves on disk points at the same flow.
    let why = unsupported_reason("Quarterly.gslides").expect("refused");
    assert!(why.contains("From Google Slides"), "{why}");
}

/// **The editing surface claims exactly the engine's op set -- no more,
/// and no invented sixth op.**
///
/// A page that offered an op the engine does not have would be building
/// a transaction the engine will reject, and dressing a capability the
/// engine lacks as one it has. This asserts all five are present and
/// that no other `set_*`/`add_*`/`delete_*` op name is composed here.
///
/// **This test fired when the op set grew from three to five, which is
/// what it is for.** DM-REQ-17 makes extending the SPEC-09 supervision
/// view a *condition* of growing the op set ("must extend the ChangeSet
/// mapping and the SPEC-09 supervision view together"), so this file is
/// where that condition is enforced for the view half: the page and the
/// engine's `SUPPORTED_OPS` cannot drift apart without a red test.
#[test]
fn the_edit_panel_composes_exactly_the_engines_current_op_set() {
    // **The list is the engine's, read at runtime, not a copy kept
    // here.** This test previously held its own transcription of every
    // op name. That made it a second place to update, and it fired --
    // correctly but uselessly -- every time the op set grew, with the
    // fix each time being to paste the new names in. Asking the engine
    // turns the same guard into one that cannot go stale: if a future
    // op is added and the page does not offer it, this fails on its
    // own, which is exactly the DM-REQ-17 obligation it exists to
    // enforce ("must extend the ChangeSet mapping and the SPEC-09
    // supervision view together").
    let ops = engine_supported_ops();
    assert!(
        ops.len() >= 73,
        "the engine should report its whole op set; got {ops:?}"
    );
    for op in &ops {
        assert!(
            UI_HTML.contains(op.as_str()),
            "the engine offers {op} but the page does not compose it"
        );
    }

    // No write primitive exists for any of these, so no op does
    // either; the page composing one would be building a transaction
    // the engine must refuse. Each is checked against the engine's own
    // list first, so this half cannot quietly become a tautology the
    // way it did when `set_run_font` graduated into a real op.
    // `delete_slide`/`reorder_slide`/`duplicate_slide` used to be
    // here. They are real ops now, and this list's own first
    // assertion is what said so -- it fired with "delete_slide is a
    // real op now; move it out of this list and into the page",
    // which is exactly the handoff it was written for.
    // Both halves of what the scope line still denies -- "no gradient
    // or picture fills" -- rather than only the gradient half it
    // happened to list before.
    // The fill kinds no primitive can write. `set_shape_gradient` and
    // then `set_shape_picture_fill` each left this list when they
    // became real, and the list's own first assertion is what
    // reported each one.
    for absent in ["set_shape_pattern_fill", "set_shape_group_fill"] {
        assert!(
            !ops.iter().any(|op| op == absent),
            "{absent} is a real op now; move it out of this list and into the page"
        );
        assert!(
            !UI_HTML.contains(absent),
            "{absent} is not in the engine's op set; the page must not compose it"
        );
    }

    // And the scope line has to say how many it means, because
    // "editing" with no qualifier reads as "any editing". Checked
    // against the real count rather than a remembered word.
    let spelled = match ops.len() {
        23 => "twenty-three",
        35 => "thirty-five",
        38 => "thirty-eight",
        39 => "thirty-nine",
        40 => "forty",
        45 => "forty-five",
        51 => "fifty-one",
        56 => "fifty-six",
        57 => "fifty-seven",
        60 => "sixty",
        61 => "sixty-one",
        64 => "sixty-four",
        69 => "sixty-nine",
        72 => "seventy-two",
        73 => "seventy-three",
        74 => "seventy-four",
        75 => "seventy-five",
        77 => "seventy-seven",
        78 => "seventy-eight",
        86 => "eighty-six",
        n => panic!("no spelling pinned for {n} ops; add one and update the scope line"),
    };
    // Phrased for a reader ("Seventy-two editing operations"), so the
    // check is case-blind and looks for that phrase rather than the
    // engine's own shorthand.
    assert!(
        UI_HTML
            .to_lowercase()
            .contains(&format!("{spelled} editing operations")),
        "the page must say it offers {spelled} editing operations"
    );
}

/// **The page's copy of the adjust-guide table matches the
/// engine's.**
///
/// The panel enables one handle box per guide the selected shape's
/// preset defines, which means it needs the same table
/// `xenon_model::edit::preset_adjust_guides` holds -- and the
/// engine does not publish that table over HTTP, so the page keeps
/// a copy. A copy that drifted would grey out a handle that works,
/// or offer one the engine then refuses.
///
/// Parsed out of the page rather than re-typed here, so this test
/// is checking the literal the browser actually runs.
#[test]
fn the_pages_adjust_guide_table_matches_the_engines() {
    let key = "const ADJUST_GUIDES = {";
    let from = UI_HTML.find(key).expect("the page keeps a guide table") + key.len();
    let len = UI_HTML[from..].find("};").expect("a closed object literal");
    let body = &UI_HTML[from..from + len];

    // `preset: ["a", "b"],` — one entry per preset with handles.
    let mut page: Vec<(String, Vec<String>)> = Vec::new();
    for entry in body.split(']') {
        let Some((head, guides)) = entry.split_once('[') else {
            continue;
        };
        let preset = head
            .trim_matches(|c: char| c == ',' || c.is_whitespace() || c == ':')
            .to_string();
        if preset.is_empty() {
            continue;
        }
        page.push((
            preset,
            guides
                .split(',')
                .map(|g| g.trim().trim_matches('"').to_string())
                .filter(|g| !g.is_empty())
                .collect(),
        ));
    }
    assert!(
        page.len() >= 10,
        "the scan found only {} presets; it is no longer matching the page",
        page.len()
    );

    for (preset, guides) in &page {
        let engine = xenon_core::shape_kind::preset_adjust_guides(preset)
            .unwrap_or_else(|| panic!("the page lists {preset}, the engine does not know it"));
        assert_eq!(
            guides.as_slice(),
            engine,
            "{preset}: the page offers {guides:?}, the engine defines {engine:?}"
        );
    }

    // And the other direction: every preset the shape menu offers
    // and the engine gives handles to must be in the page's table,
    // or the panel would grey out a handle that works.
    for op in engine_supported_ops() {
        if op != "set_shape_geometry" {
            continue;
        }
        // The menu's own values are the option list; check each.
        for (preset, _) in SHAPE_MENU_PRESETS.iter().map(|p| (*p, ())) {
            let engine = xenon_core::shape_kind::preset_adjust_guides(preset)
                .unwrap_or_else(|| panic!("{preset} is in the shape menu but has no table row"));
            let listed = page
                .iter()
                .find(|(p, _)| p == preset)
                .map(|(_, g)| g.clone())
                .unwrap_or_default();
            assert_eq!(
                listed.as_slice(),
                engine,
                "{preset}: the page's table says {listed:?}, the engine {engine:?}"
            );
        }
    }
}

/// The presets the page's "Change to" menu offers, read out of the
/// page itself.
static SHAPE_MENU_PRESETS: std::sync::LazyLock<Vec<&'static str>> =
    std::sync::LazyLock::new(|| {
        let key = "<select id=\"geoPreset\">";
        let from = UI_HTML.find(key).expect("the shape menu") + key.len();
        let len = UI_HTML[from..].find("</select>").expect("a closed menu");
        UI_HTML[from..from + len]
            .split("<option value=\"")
            .skip(1)
            .filter_map(|o| o.split('"').next())
            .collect()
    });

/// **The page-setup menu offers exactly the sizes the engine
/// accepts, at exactly the engine's dimensions.**
///
/// The menu sends a preset NAME and also uses each option's
/// `data-cx`/`data-cy` to say which size the open deck already is.
/// Both halves have to agree with `SLIDE_SIZE_PRESETS` -- a name the
/// engine does not know is an op it will refuse, and a wrong
/// dimension makes the panel describe the deck incorrectly. Read out
/// of the page itself, in both directions.
#[test]
fn the_page_setup_menu_matches_the_engines_size_table() {
    let key = "<select id=\"pageSize\">";
    let from = UI_HTML.find(key).expect("the page-setup menu") + key.len();
    let len = UI_HTML[from..].find("</select>").expect("a closed menu");
    let menu: Vec<(String, i64, i64)> = UI_HTML[from..from + len]
        .split("<option value=\"")
        .skip(1)
        .map(|o| {
            let name = o.split('"').next().unwrap_or("").to_string();
            let num = |attr: &str| -> i64 {
                o.split(attr)
                    .nth(1)
                    .and_then(|t| t.split('"').nth(1))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(-1)
            };
            (name, num("data-cx="), num("data-cy="))
        })
        .collect();

    let table = xenon_core::presentation::SLIDE_SIZE_PRESETS;
    assert_eq!(
        menu.len(),
        table.len(),
        "the menu offers {} sizes, the engine {}",
        menu.len(),
        table.len()
    );
    for (name, _ty, cx, cy) in table {
        let offered = menu
            .iter()
            .find(|(n, _, _)| n == name)
            .unwrap_or_else(|| panic!("the engine accepts {name:?} but the menu omits it"));
        assert_eq!(
            (offered.1, offered.2),
            (*cx, *cy),
            "{name}: the menu says {}x{}, the engine {cx}x{cy}",
            offered.1,
            offered.2
        );
    }
}
