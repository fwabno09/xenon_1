//! The engine's side of report_char_lefts.py: every glyph's plain and kerned advance, in the font's own units, for the runs of a RUNS csv.
//! Copy to crates/xenon-layout/examples/ and run `char_advances REGULAR.ttf BOLD.ttf RUNS.csv > ours.csv`; RUNS.csv is measure_char_lefts.ps1's input
//! (header `bold,underline,cps`, one run per row, cps = hex codepoints joined by '+'). Keeps that example out of the tree: it is a measuring instrument.
use xenon_layout::shape::{RustybuzzShaper, Shaper};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let regular = std::fs::read(&args[1]).expect("regular face");
    let bold = std::fs::read(&args[2]).expect("bold face");
    let csv = std::fs::read_to_string(&args[3]).expect("runs csv");
    let shaper = RustybuzzShaper;
    println!("run,cp,unkerned,kerned");
    for (k, line) in csv.lines().skip(1).enumerate() {
        let mut it = line.split(',');
        let is_bold = it.next().unwrap_or("0") == "1";
        let _underline = it.next();
        let cps = it.next().unwrap_or("");
        let text: String = cps
            .split('+')
            .filter_map(|h| u32::from_str_radix(h, 16).ok())
            .filter_map(char::from_u32)
            .collect();
        let font = if is_bold { &bold } else { &regular };
        let on = shaper.shape_kerned(font, &text, true).expect("kerned shaping");
        let off = shaper.shape_kerned(font, &text, false).expect("plain shaping");
        assert_eq!(on.glyphs.len(), off.glyphs.len(), "a ligature or a split changed the glyph count");
        for (i, (a, c)) in on.glyphs.iter().zip(off.glyphs.iter()).enumerate() {
            let cp = text.chars().nth(i).map_or(0, |ch| ch as u32);
            println!("{k},{cp:04X},{},{}", c.x_advance, a.x_advance);
        }
    }
}
