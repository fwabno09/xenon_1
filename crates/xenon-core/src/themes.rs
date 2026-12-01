//! The built-in themes: twelve designs of this project's own.
//!
//! A theme is twelve colours, a heading and a body face, a background and
//! one edge motif. [`crate::theme_apply`] puts one into a document; this
//! module only says what they are.
//!
//! Three rules hold for every palette, and a test checks them:
//!
//! - `dk1` is always the ink and `lt1` always the page, on dark themes too.
//!   So anything that follows the theme stays readable when it changes.
//! - ink, muted ink and every accent can be read as text on the page
//!   (4.5:1), which also means page-coloured text can be read on every
//!   accent.
//! - ink and muted ink can be read on the panel colour (`lt2`).
//!
//! The faces are ones this engine draws in a face of their own, so the
//! picture on screen is the theme that was picked.

/// The shape drawn at the edge of every slide of a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Motif {
    Stripe,
    Side,
    Band,
    Frame,
    Sun,
    Dots,
    Wedge,
    Steps,
    Stars,
    Rule,
    Corners,
    Tabs,
}

/// One built-in theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckTheme {
    /// The name a transaction uses.
    pub id: &'static str,
    /// The name a person sees.
    pub label: &'static str,
    /// `dk1 lt1 dk2 lt2 accent1..6 hlink folHlink`, as `RRGGBB`.
    pub colors: [&'static str; 12],
    /// The heading face.
    pub heading: &'static str,
    /// The body face.
    pub body: &'static str,
    /// Whether the page runs from `lt1` into `lt2`.
    pub(crate) shaded: bool,
    pub(crate) motif: Motif,
}

/// The slot names of [`DeckTheme::colors`], in order.
pub(crate) const SLOTS: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

const CALIBRI: &str = "Calibri";
const CAMBRIA: &str = "Cambria";
const TIMES: &str = "Times New Roman";

/// The themes, in the order they are offered.
pub static DECK_THEMES: [DeckTheme; 12] = [
    DeckTheme {
        id: "daybreak",
        label: "Daybreak",
        colors: [
            "3A2733", "FFF8F0", "6B5561", "FBE6D8", "B23A2E", "8A4B08", "7A3E65", "2F6672",
            "9C3D5C", "4F6228", "8F3A2E", "7A3E65",
        ],
        heading: CAMBRIA,
        body: CALIBRI,
        shaded: false,
        motif: Motif::Sun,
    },
    DeckTheme {
        id: "harbour",
        label: "Harbour",
        colors: [
            "EEF6FA", "0F2A3D", "A9C3D3", "1B3C53", "5FD0D8", "F2C66D", "8FB8F0", "9BD8A5",
            "F2A08C", "C6B4EA", "7FD8E0", "C6B4EA",
        ],
        heading: CALIBRI,
        body: CALIBRI,
        shaded: false,
        motif: Motif::Band,
    },
    DeckTheme {
        id: "meadow",
        label: "Meadow",
        colors: [
            "1E3326", "F4F9F0", "4D6354", "DFECD6", "286B3A", "6C5A0C", "1D6262", "8C4020",
            "5E4B8B", "8A3458", "1D6262", "5E4B8B",
        ],
        heading: CALIBRI,
        body: CALIBRI,
        shaded: false,
        motif: Motif::Side,
    },
    DeckTheme {
        id: "ink-paper",
        label: "Ink & Paper",
        colors: [
            "161616", "FFFFFF", "575757", "EFEEEA", "B01E23", "303030", "7A5A1E", "27506E",
            "4C5A2A", "6E3C6A", "B01E23", "6E3C6A",
        ],
        heading: TIMES,
        body: CALIBRI,
        shaded: false,
        motif: Motif::Frame,
    },
    DeckTheme {
        id: "nightfall",
        label: "Nightfall",
        colors: [
            "F3EEFF", "17122B", "B9AED6", "2C2352", "C3A6FF", "FFD27A", "7FD4F5", "F59AC3",
            "9BE3B8", "FFB08A", "9CCBFF", "D7B3F2",
        ],
        heading: CALIBRI,
        body: CALIBRI,
        shaded: true,
        motif: Motif::Stars,
    },
    DeckTheme {
        id: "citrus",
        label: "Citrus",
        colors: [
            "33291A", "FFFCE8", "66593F", "FBEDB4", "A8410A", "4A6512", "8A5300", "1F5F6B",
            "9A2F46", "5A4A86", "1F5F6B", "5A4A86",
        ],
        heading: CALIBRI,
        body: CALIBRI,
        shaded: false,
        motif: Motif::Stripe,
    },
    DeckTheme {
        id: "slate",
        label: "Slate",
        colors: [
            "202A35", "F1F3F6", "535F6C", "DDE3EA", "245C94", "3D4D5E", "7A4A12", "28674F",
            "8A3535", "5B4A8C", "245C94", "5B4A8C",
        ],
        heading: CALIBRI,
        body: CALIBRI,
        shaded: false,
        motif: Motif::Tabs,
    },
    DeckTheme {
        id: "blossom",
        label: "Blossom",
        colors: [
            "43243A", "FFF3F8", "70506A", "FADCE9", "A8286A", "6E3A94", "2E6658", "9A4418",
            "3A558E", "8C2F3D", "6E3A94", "8C2F3D",
        ],
        heading: CAMBRIA,
        body: CALIBRI,
        shaded: false,
        motif: Motif::Dots,
    },
    DeckTheme {
        id: "espresso",
        label: "Espresso",
        colors: [
            "F8EEDF", "2B1D16", "CDB6A0", "432F25", "E9B96E", "E5937A", "A9C98B", "8FC6C8",
            "D8A6D0", "F2D98D", "E9B96E", "D8A6D0",
        ],
        heading: CAMBRIA,
        body: CALIBRI,
        shaded: false,
        motif: Motif::Corners,
    },
    DeckTheme {
        id: "glacier",
        label: "Glacier",
        colors: [
            "0E2C45", "F6FBFF", "40596F", "D5E8F6", "0B5C8E", "14615E", "4B4793", "8A3B62",
            "855012", "3E5A2A", "0B5C8E", "4B4793",
        ],
        heading: CALIBRI,
        body: CALIBRI,
        shaded: true,
        motif: Motif::Rule,
    },
    DeckTheme {
        id: "voltage",
        label: "Voltage",
        colors: [
            "FFFFFF", "111111", "B8B8B8", "262626", "C6F432", "39D5FF", "FF7BC2", "FFB020",
            "A99BFF", "5BE7A9", "39D5FF", "A99BFF",
        ],
        heading: CALIBRI,
        body: CALIBRI,
        shaded: false,
        motif: Motif::Wedge,
    },
    DeckTheme {
        id: "terracotta",
        label: "Terracotta",
        colors: [
            "3B241B", "F8EFE4", "694F42", "EBDAC6", "9A3C1C", "2D5C58", "765016", "6B3556",
            "4C5A22", "8A2C2C", "2D5C58", "6B3556",
        ],
        heading: TIMES,
        body: CALIBRI,
        shaded: false,
        motif: Motif::Steps,
    },
];

/// The theme of this id.
#[must_use]
pub fn deck_theme(id: &str) -> Option<&'static DeckTheme> {
    DECK_THEMES.iter().find(|t| t.id == id)
}

/// The `a:theme@name` a theme is written under, which is how a document
/// says it has one.
pub(crate) fn theme_part_name_of(theme: &DeckTheme) -> String {
    format!("Xenon {}", theme.label.replace('&', "and"))
}

/// The theme an `a:theme@name` says a document has.
pub(crate) fn theme_by_part_name(name: &str) -> Option<&'static DeckTheme> {
    DECK_THEMES.iter().find(|t| theme_part_name_of(t) == name)
}

/// One piece of a motif, in EMU.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Piece {
    pub geom: &'static str,
    pub slot: &'static str,
    /// Drawn as an outline of this width rather than filled.
    pub line: Option<i64>,
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

/// A motif on a `w` by `h` page. Everything keeps to the edges, where a
/// slide's own content is least likely to be.
pub(crate) fn motif_pieces(motif: Motif, w: i64, h: i64) -> Vec<Piece> {
    // `u` is a thousandth of the page's height.
    let u = (h / 1000).max(1);
    let fill = |geom, slot, x, y, w, h| Piece {
        geom,
        slot,
        line: None,
        x,
        y,
        w,
        h,
    };
    let dot = |slot, x: i64, y: i64, size: i64| {
        fill("ellipse", slot, x - size / 2, y - size / 2, size, size)
    };
    match motif {
        Motif::Stripe => vec![
            fill("rect", "accent1", 0, 0, w, 22 * u),
            fill("rect", "accent2", w - w / 5, 0, w / 5, 22 * u),
        ],
        Motif::Side => vec![
            fill("rect", "accent1", 0, 0, 24 * u, h),
            fill("rect", "lt2", 24 * u, 0, 14 * u, h),
        ],
        Motif::Band => vec![
            fill("rect", "lt2", 0, h - 48 * u, w, 48 * u),
            fill("rect", "accent1", 0, h - 56 * u, w, 8 * u),
        ],
        Motif::Frame => vec![
            Piece {
                line: Some(2 * u),
                ..fill("rect", "dk2", 22 * u, 22 * u, w - 44 * u, h - 44 * u)
            },
            fill("rect", "accent1", w / 2 - 70 * u, 16 * u, 140 * u, 12 * u),
        ],
        Motif::Sun => vec![
            dot("lt2", w, 0, 330 * u),
            dot("accent2", w, 0, 190 * u),
            dot("accent1", w, 0, 110 * u),
        ],
        Motif::Dots => ["accent1", "accent2", "accent3", "accent4", "accent5"]
            .into_iter()
            .zip(0i64..)
            .map(|(slot, i)| dot(slot, w - 190 * u + i * 38 * u, h - 36 * u, 22 * u))
            .collect(),
        Motif::Wedge => vec![
            fill("rtTriangle", "accent1", 0, h - 120 * u, 120 * u, 120 * u),
            fill("rtTriangle", "accent2", 0, h - 60 * u, 60 * u, 60 * u),
            fill("rect", "accent1", w - 170 * u, 0, 170 * u, 12 * u),
        ],
        Motif::Steps => vec![
            fill("rect", "accent3", w - 120 * u, h - 30 * u, 40 * u, 30 * u),
            fill("rect", "accent2", w - 80 * u, h - 55 * u, 40 * u, 55 * u),
            fill("rect", "accent1", w - 40 * u, h - 80 * u, 40 * u, 80 * u),
        ],
        Motif::Stars => [
            (948, 45, 10, "accent2"),
            (975, 95, 6, "dk2"),
            (905, 30, 6, "dk2"),
            (985, 25, 5, "accent3"),
            (865, 48, 4, "dk2"),
            (968, 170, 5, "accent1"),
            (30, 962, 6, "dk2"),
            (75, 975, 4, "accent3"),
            (18, 915, 4, "dk2"),
            (925, 72, 4, "dk2"),
        ]
        .into_iter()
        .map(|(x, y, size, slot)| dot(slot, w / 1000 * x, u * y, u * size))
        .collect(),
        Motif::Rule => vec![
            fill("rect", "accent1", 0, h - 14 * u, w, 14 * u),
            fill("rect", "accent2", 0, h - 14 * u, w / 3, 14 * u),
            fill("rect", "accent3", 0, h - 14 * u, w / 8, 14 * u),
        ],
        Motif::Corners => vec![
            fill("rect", "accent1", 20 * u, 20 * u, 110 * u, 6 * u),
            fill("rect", "accent1", 20 * u, 20 * u, 6 * u, 110 * u),
            fill("rect", "accent1", w - 130 * u, h - 26 * u, 110 * u, 6 * u),
            fill("rect", "accent1", w - 26 * u, h - 130 * u, 6 * u, 110 * u),
        ],
        Motif::Tabs => vec![
            fill("rect", "accent1", 60 * u, 0, 170 * u, 18 * u),
            fill("rect", "accent2", 240 * u, 0, 70 * u, 18 * u),
            fill("rect", "lt2", 320 * u, 0, 35 * u, 18 * u),
        ],
    }
}

/// WCAG relative luminance.
pub(crate) fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let linear = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// WCAG contrast, 1 to 21.
pub(crate) fn contrast(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `RRGGBB` as channels.
pub(crate) fn rgb(hex: &str) -> Option<(u8, u8, u8)> {
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
    Some((channel(0)?, channel(2)?, channel(4)?))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::{contrast, motif_pieces, rgb, theme_by_part_name, theme_part_name_of, DECK_THEMES};

    #[test]
    fn every_theme_is_readable() {
        let mut failures = Vec::new();
        for t in &DECK_THEMES {
            let c = |slot: usize| rgb(t.colors[slot]).expect("a colour");
            for ink in [0, 2, 4, 5, 6, 7, 8, 9, 10, 11] {
                let got = contrast(c(ink), c(1));
                if got < 4.5 {
                    failures.push(format!("{} slot {ink} on the page: {got:.2}", t.id));
                }
            }
            for ink in [0, 2] {
                let got = contrast(c(ink), c(3));
                if got < 4.5 {
                    failures.push(format!("{} slot {ink} on a panel: {got:.2}", t.id));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn the_twelve_are_different_designs() {
        for (i, a) in DECK_THEMES.iter().enumerate() {
            assert_eq!(theme_by_part_name(&theme_part_name_of(a)), Some(a));
            assert!(!motif_pieces(a.motif, 9_144_000, 5_143_500).is_empty());
            for b in &DECK_THEMES[i + 1..] {
                assert_ne!(a.id, b.id);
                assert_ne!(a.motif, b.motif, "{} and {}", a.id, b.id);
                assert_ne!(a.colors[1], b.colors[1], "{} and {}", a.id, b.id);
            }
        }
    }
}
