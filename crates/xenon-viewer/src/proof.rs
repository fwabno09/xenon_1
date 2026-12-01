//! Proofreading: spelling and grammar put together, as JSON for the page.
//!
//! Everything here is computed in this process from the bundled word list
//! and rules. No text leaves the machine (VV-INV-2), nothing is written to
//! the document, and no render is touched: what this returns is drawn by
//! the page over the editor's slide and nowhere else.
//!
//! Offsets in the replies are UTF-16 units within a paragraph, which is
//! how the page's strings count.

use std::collections::BTreeMap;

use xenon_core::text_layout::{LayoutPiece, SlideTextLayout};

use crate::http::json_escape;
use crate::{grammar, spell};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Spelling,
    Grammar,
}

struct Issue {
    start: usize,
    end: usize,
    kind: Kind,
    message: &'static str,
    /// Empty for spelling: those are worked out when asked for (`suggestions`).
    fixes: Vec<String>,
}

/// Whether the word at `start..end` is part of something that is not
/// prose: an address, a path, a tag, a code with digits in it.
fn not_prose(text: &str, start: usize, end: usize) -> bool {
    let from = text[..start]
        .rfind(char::is_whitespace)
        .and_then(|at| text[at..].chars().next().map(|c| at + c.len_utf8()))
        .unwrap_or(0);
    let to = text[end..]
        .find(char::is_whitespace)
        .map_or(text.len(), |at| end + at);
    let chunk = &text[from..to];
    if chunk.contains(['@', '\\', '_', '#']) || chunk.contains("://") || chunk.starts_with("www.") {
        return true;
    }
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    if digit(text[..start].chars().next_back()) || digit(text[end..].chars().next()) {
        return true;
    }
    let c: Vec<char> = chunk.chars().collect();
    c.windows(3)
        .any(|w| w[0].is_alphanumeric() && w[1] == '.' && w[2].is_ascii_lowercase())
}

/// Check the paragraphs of one shape together. When most of its words are
/// unknown it is text in another language, or not language at all, and it
/// is left unmarked rather than underlined from end to end.
fn check_shape(paragraphs: &[&str]) -> Vec<Vec<Issue>> {
    let dictionary = spell::dictionary();
    let (mut total, mut unknown) = (0usize, 0usize);
    let mut out = Vec::new();
    for &text in paragraphs {
        let words = grammar::words(text);
        let mut issues: Vec<Issue> = Vec::new();
        for word in &words {
            if not_prose(text, word.start, word.end) {
                continue;
            }
            total += 1;
            let hyphenated = text[..word.start].ends_with('-') || text[word.end..].starts_with('-');
            if !dictionary.accepts(word.text, hyphenated) {
                unknown += 1;
                issues.push(Issue {
                    start: word.start,
                    end: word.end,
                    kind: Kind::Spelling,
                    message: "Spelling",
                    fixes: Vec::new(),
                });
            }
        }
        for m in grammar::check(text, &words) {
            // One line under any one word: the first thing found wins.
            if issues
                .iter()
                .all(|had| m.end <= had.start || m.start >= had.end)
            {
                issues.push(Issue {
                    start: m.start,
                    end: m.end,
                    kind: Kind::Grammar,
                    message: m.message,
                    fixes: m.fixes,
                });
            }
        }
        issues.sort_by_key(|issue| issue.start);
        out.push(issues);
    }
    if total >= 6 && unknown * 5 > total * 3 {
        out.iter_mut().for_each(Vec::clear);
    }
    out
}

fn utf16_at(text: &str, byte: usize) -> usize {
    text[..byte].encode_utf16().count()
}

fn string_list(items: &[String]) -> String {
    let quoted: Vec<String> = items
        .iter()
        .map(|s| format!("\"{}\"", json_escape(s)))
        .collect();
    format!("[{}]", quoted.join(","))
}

fn issue_fields(text: &str, paragraph: u32, issue: &Issue) -> String {
    format!(
        r#""paragraph":{paragraph},"from":{},"to":{},"kind":"{}","message":"{}","was":"{}","fixes":{}"#,
        utf16_at(text, issue.start),
        utf16_at(text, issue.end),
        match issue.kind {
            Kind::Spelling => "spelling",
            Kind::Grammar => "grammar",
        },
        json_escape(issue.message),
        json_escape(&text[issue.start..issue.end]),
        string_list(&issue.fixes),
    )
}

/// The stretches under which a line is drawn for bytes `from..to` of a
/// paragraph: its drawn pieces, joined where they continue one another on
/// the same line (two runs of one word, the words of one phrase).
fn boxes(pieces: &[(usize, usize, &LayoutPiece)], from: usize, to: usize) -> Vec<LayoutPiece> {
    // Two pieces within about two pixels of each other continue one another.
    const TOUCHING: f64 = 20_000.0;
    let mut out: Vec<LayoutPiece> = Vec::new();
    for &(start, end, piece) in pieces {
        if start >= to || end <= from || piece.w <= 0.0 {
            continue;
        }
        if let Some(last) = out.last_mut() {
            let angle = last.deg.to_radians();
            let end_at = (last.x + last.w * angle.cos(), last.y + last.w * angle.sin());
            if (piece.deg - last.deg).abs() < 0.01
                && (piece.h - last.h).abs() < 1.0
                && (piece.x - end_at.0).hypot(piece.y - end_at.1) < TOUCHING
            {
                last.w += piece.w;
                continue;
            }
        }
        out.push(piece.clone());
    }
    out
}

struct Paragraph<'a> {
    index: u32,
    text: String,
    pieces: Vec<(usize, usize, &'a LayoutPiece)>,
}

/// `GET /api/proof?n=` -- what is wrong on one slide, and where it is drawn.
pub fn slide_json(layout: &SlideTextLayout) -> String {
    let mut shapes: BTreeMap<&str, Vec<Paragraph<'_>>> = BTreeMap::new();
    let mut run_at: BTreeMap<(&str, u32, u32), usize> = BTreeMap::new();
    for run in &layout.runs {
        let paragraphs = shapes.entry(run.object.as_str()).or_default();
        if paragraphs.last().map(|p| p.index) != Some(run.paragraph) {
            paragraphs.push(Paragraph {
                index: run.paragraph,
                text: String::new(),
                pieces: Vec::new(),
            });
        }
        if let Some(paragraph) = paragraphs.last_mut() {
            run_at.insert(
                (run.object.as_str(), run.paragraph, run.run),
                paragraph.text.len(),
            );
            paragraph.text.push_str(&run.text);
        }
    }
    for piece in &layout.pieces {
        let key = (piece.object.as_str(), piece.paragraph, piece.run);
        let Some(&at) = run_at.get(&key) else {
            continue;
        };
        if let Some(paragraph) = shapes
            .get_mut(piece.object.as_str())
            .and_then(|all| all.iter_mut().find(|p| p.index == piece.paragraph))
        {
            paragraph
                .pieces
                .push((at + piece.start, at + piece.end, piece));
        }
    }

    let mut checked = Vec::new();
    let (mut total, mut unknown) = (0usize, 0usize);
    for (object, paragraphs) in &shapes {
        let texts: Vec<&str> = paragraphs.iter().map(|p| p.text.as_str()).collect();
        for (paragraph, issues) in paragraphs.iter().zip(check_shape(&texts)) {
            total += grammar::words(&paragraph.text).len();
            unknown += issues.iter().filter(|i| i.kind == Kind::Spelling).count();
            checked.push((*object, paragraph, issues));
        }
    }
    // A slide in another language is short labels as often as sentences,
    // and a label alone is too few words to tell by.
    if total >= 10 && unknown * 5 > total * 3 {
        checked.clear();
    }
    let mut items = Vec::new();
    for (object, paragraph, issues) in checked {
        for issue in issues {
            let drawn: Vec<String> = boxes(&paragraph.pieces, issue.start, issue.end)
                .iter()
                .map(|b| {
                    format!(
                        r#"{{"x":{:.0},"y":{:.0},"w":{:.0},"h":{:.0},"deg":{:.3}}}"#,
                        b.x, b.y, b.w, b.h, b.deg
                    )
                })
                .collect();
            items.push(format!(
                r#"{{"id":"{}",{},"boxes":[{}]}}"#,
                json_escape(object),
                issue_fields(&paragraph.text, paragraph.index, &issue),
                drawn.join(","),
            ));
        }
    }
    format!(r#"{{"issues":[{}]}}"#, items.join(","))
}

/// `POST /api/proof/text` -- what is wrong in text being typed, a paragraph
/// to a line.
pub fn text_json(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut items = Vec::new();
    for (index, (line, issues)) in (0u32..).zip(lines.iter().zip(check_shape(&lines))) {
        for issue in issues {
            items.push(format!("{{{}}}", issue_fields(line, index, &issue)));
        }
    }
    format!(r#"{{"issues":[{}]}}"#, items.join(","))
}

/// `POST /api/proof/suggest` -- what a misspelled word may have been.
pub fn suggest_json(word: &str) -> String {
    format!(
        r#"{{"fixes":{}}}"#,
        string_list(&spell::dictionary().suggest(word))
    )
}

#[cfg(test)]
mod tests {
    use super::{text_json, Kind};

    #[test]
    fn spelling_and_grammar_are_both_reported_in_utf16() {
        // The emoji is two UTF-16 units, so "teh" starts at 3.
        let got = text_json("\u{1f600} teh cold\nHe don't care");
        assert!(
            got.contains(r#""paragraph":0,"from":3,"to":6,"kind":"spelling""#),
            "{got}"
        );
        assert!(
            got.contains(r#""paragraph":1,"from":3,"to":8,"kind":"grammar""#),
            "{got}"
        );
        assert!(got.contains(r#""fixes":["doesn't"]"#), "{got}");
    }

    #[test]
    fn addresses_codes_and_other_languages_are_not_marked() {
        for text in [
            "Email someone@exampel.org today",
            "See www.exampel.com for details",
            "Open budgte.xlsx first",
            "La planeta tiene trece anillos oscuros y muchas lunas pequenas",
        ] {
            let found = super::check_shape(&[text]);
            let spelled = found[0].iter().filter(|i| i.kind == Kind::Spelling).count();
            assert_eq!(spelled, 0, "{text}");
        }
    }
}
