//! The engine's themes, as the page's picker lists and draws them.

use std::net::TcpStream;
use std::sync::Mutex;

use xenon_core::engine::{Blob, Engine};

use crate::http;
use crate::session::BLANK_DECK;

/// `GET /api/themes` -- the engine's themes, as the picker lists them.
pub(crate) fn themes_json() -> String {
    let items: Vec<String> = xenon_core::themes::DECK_THEMES
        .iter()
        .map(|t| {
            let colors: Vec<String> = t.colors.iter().map(|c| format!(r#""{c}""#)).collect();
            format!(
                r#"{{"id":"{}","label":"{}","colors":[{}]}}"#,
                t.id,
                http::json_escape(t.label),
                colors.join(",")
            )
        })
        .collect();
    format!(r#"{{"themes":[{}]}}"#, items.join(","))
}

/// The picker's cards, each drawn once.
static THEME_CARDS: Mutex<std::collections::BTreeMap<&'static str, Vec<u8>>> =
    Mutex::new(std::collections::BTreeMap::new());

/// A small sample slide in one theme, drawn by the engine that will apply
/// it: heading, a line of text, a panel and three of the accents.
fn theme_card(theme: &'static xenon_core::themes::DeckTheme) -> Result<Vec<u8>, String> {
    let fail = |e: xenon_core::error::XnError| format!("{e}");
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let mut engine = Engine::open(&blobs, "{}").map_err(fail)?;
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_theme":{{"id":"{}"}}}}]}}"#,
            theme.id
        ))
        .map_err(fail)?;
    let (w, h) = engine.slide_size_emu();
    let at = |x: i64, y: i64, cx: i64, cy: i64| {
        format!(
            r#""off_emu":{{"x":{},"y":{}}},"ext_emu":{{"cx":{},"cy":{}}}"#,
            w * x / 100,
            h * y / 100,
            w * cx / 100,
            h * cy / 100
        )
    };
    let mut pieces: Vec<(String, String)> = vec![
        ("rectangle".to_string(), at(10, 56, 48, 24)),
        ("textbox".to_string(), at(8, 12, 84, 24)),
        ("textbox".to_string(), at(9, 36, 84, 18)),
    ];
    for x in [64, 72, 80] {
        pieces.push(("rectangle".to_string(), at(x, 56, 6, 24)));
    }
    let words = ["", "Heading", "Your words here", "", "", ""];
    for (index, ((kind, place), word)) in pieces.iter().zip(words).enumerate() {
        let made = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"add_shape":{{"slide":0,"kind":"{kind}",{place},"text":"{word}"}}}}]}}"#
            ))
            .map_err(fail)?;
        let id = made
            .split(r#""created":""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .ok_or_else(|| "the sample shape was not made".to_string())?;
        let style = |colour: &str, size: u32, face: &str| {
            format!(
                r#"{{"set_run_style":{{"target":"{id}:p0:r0","size_centipt":{size},"color_rgb":"{colour}"}}}},{{"set_run_font":{{"target":"{id}:p0:r0","typeface":"{face}"}}}}"#
            )
        };
        let fill = |colour: &str| {
            format!(r#"{{"set_shape_fill":{{"target":"{id}","fill":{{"solid":"{colour}"}}}}}}"#)
        };
        let ops = match index {
            0 => fill(theme.colors[3]),
            1 => style(theme.colors[4], 9600, theme.heading),
            2 => style(theme.colors[0], 5400, theme.body),
            n => fill(theme.colors[n + 1]),
        };
        engine
            .apply_transaction(&format!(r#"{{"ops":[{ops}]}}"#))
            .map_err(fail)?;
    }
    engine.render_png(0, r#"{"scale":0.25}"#).map_err(fail)
}

/// `GET /api/theme/preview?id=` -- one card of the picker.
pub(crate) fn serve_theme_preview(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let Some(theme) = request
        .query
        .get("id")
        .and_then(|id| xenon_core::themes::deck_theme(id.as_str()))
    else {
        return http::respond(
            stream,
            404,
            "application/json",
            br#"{"error":"no such theme"}"#,
        );
    };
    let kept = THEME_CARDS
        .lock()
        .ok()
        .and_then(|cards| cards.get(theme.id).cloned());
    let png = match kept {
        Some(png) => png,
        None => match theme_card(theme) {
            Ok(png) => {
                if let Ok(mut cards) = THEME_CARDS.lock() {
                    cards.insert(theme.id, png.clone());
                }
                png
            }
            Err(why) => {
                let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&why));
                return http::respond(stream, 500, "application/json", body.as_bytes());
            }
        },
    };
    http::respond(stream, 200, "image/png", &png)
}
