//! The pair kerning this engine's shaper applies, in the font's own units: the engine's side of report_pair_kerning.py.
//! Copy to crates/xenon-layout/examples/ and run `pair_kern FONT.ttf PAIRS.csv > ours.csv`; PAIRS.csv is gen_pair_list.py's (a `cps` header, then
//! `XXXX+YYYY` rows; single characters are skipped). Keeps that example out of the tree: it is a measuring instrument.
use xenon_layout::shape::{RustybuzzShaper, Shaper};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let font = std::fs::read(&args[1]).expect("font");
    let csv = std::fs::read_to_string(&args[2]).expect("csv");
    let shaper = RustybuzzShaper;
    println!("cps,kern_units");
    for line in csv.lines().skip(1) {
        let cps = line.split(',').next().unwrap_or("");
        let Some((a, b)) = cps.split_once('+') else { continue };
        let (Ok(a), Ok(b)) = (u32::from_str_radix(a, 16), u32::from_str_radix(b, 16)) else { continue };
        let (Some(a), Some(b)) = (char::from_u32(a), char::from_u32(b)) else { continue };
        let text: String = [a, b].iter().collect();
        let on = shaper.shape_kerned(&font, &text, true);
        let off = shaper.shape_kerned(&font, &text, false);
        if let (Some(on), Some(off)) = (on, off) {
            if on.glyphs.len() == 2 && off.glyphs.len() == 2 {
                println!("{cps},{}", on.glyphs[0].x_advance - off.glyphs[0].x_advance);
                continue;
            }
        }
        println!("{cps},NA");
    }
}
