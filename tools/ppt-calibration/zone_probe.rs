//! Zone-height probe for `crates/xenon-core/src/glyph_zones.rs`: cap H, x-height x, ascender l, descender p (and digit 1)
//! of a font at integer ppem, unhinted and hinted by skrifa's TrueType interpreter / autohinter, y-only.
//!
//! Not part of the workspace (it would add a build target and clippy's `expect` lint denies its shape): copy to
//! `crates/xenon-raster/examples/zone_probe.rs`, `cargo run --release -p xenon-raster --example zone_probe -- FONT MODE`
//! with MODE one of `interp` (table), `auto`, `ratios` (unhinted ratios at 2048 ppem) or `csv` (hinted heights, 6..=135).
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, Engine, HintingInstance, HintingOptions, OutlinePen, SmoothMode, Target};
use skrifa::{FontRef, MetadataProvider};

#[derive(Default)]
struct B {
    min_y: f32,
    max_y: f32,
    any: bool,
}
impl B {
    fn add(&mut self, y: f32) {
        if !self.any {
            self.min_y = y;
            self.max_y = y;
            self.any = true;
        } else {
            self.min_y = self.min_y.min(y);
            self.max_y = self.max_y.max(y);
        }
    }
}
impl OutlinePen for B {
    fn move_to(&mut self, _x: f32, y: f32) {
        self.add(y)
    }
    fn line_to(&mut self, _x: f32, y: f32) {
        self.add(y)
    }
    fn quad_to(&mut self, _cx: f32, cy: f32, _x: f32, y: f32) {
        self.add(cy);
        self.add(y)
    }
    fn curve_to(&mut self, _a: f32, ay: f32, _b: f32, by: f32, _x: f32, y: f32) {
        self.add(ay);
        self.add(by);
        self.add(y)
    }
    fn close(&mut self) {}
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = &args[1];
    let engine_name = args.get(2).map(String::as_str).unwrap_or("interp");
    let bytes = std::fs::read(path).expect("read font");
    let font = if path.ends_with(".ttc") { FontRef::from_index(&bytes, 0).expect("ttc face") } else { FontRef::new(&bytes).expect("font") };
    let outlines = font.outline_glyphs();
    let cmap = font.charmap();
    let chars = [('H', "cap"), ('x', "xh"), ('l', "asc"), ('p', "desc"), ('1', "dig")];
    if engine_name == "ratios" {
        // unhinted zone ratios at a huge ppem: cap, x-height, ascender, descender, digit (fractions of an em)
        let ppem = 2048.0f32;
        let mut r = Vec::new();
        for (ch, _) in chars {
            let gid = cmap.map(ch).expect("glyph");
            let g = outlines.get(gid).expect("outline");
            let mut b = B::default();
            g.draw(DrawSettings::unhinted(Size::new(ppem), LocationRef::default()), &mut b).ok();
            r.push(if ch == 'p' { -b.min_y } else { b.max_y } / ppem);
        }
        println!("{:.6} {:.6} {:.6} {:.6} {:.6}", r[0], r[1], r[2], r[3], r[4]);
        return;
    }
    let csv = engine_name == "csv";
    if !csv {
        println!("font {path} engine {engine_name}");
        println!("ppem  | unhinted cap xh asc desc dig | hinted cap xh asc desc dig");
    }
    for ppem in (if csv { 6u32 } else { 8 })..=(if csv { 135 } else { 72 }) {
        let mut un = Vec::new();
        let mut hi = Vec::new();
        let engine = if engine_name == "auto" { Engine::Auto(None) } else { Engine::Interpreter };
        let inst = HintingInstance::new(
            &outlines,
            Size::new(ppem as f32),
            LocationRef::default(),
            skrifa::outline::HintingOptions {
                engine,
                target: Target::Smooth { mode: SmoothMode::Normal, symmetric_rendering: true, preserve_linear_metrics: true },
            },
        );
        for (ch, _) in chars {
            let gid = cmap.map(ch).expect("glyph");
            let g = outlines.get(gid).expect("outline");
            let mut b = B::default();
            g.draw(DrawSettings::unhinted(Size::new(ppem as f32), LocationRef::default()), &mut b).ok();
            un.push(if ch == 'p' { -b.min_y } else { b.max_y });
            let mut h = B::default();
            let ok = match &inst {
                Ok(i) => g.draw(DrawSettings::hinted(i, false), &mut h).is_ok(),
                Err(_) => false,
            };
            hi.push(if !ok { f32::NAN } else if ch == 'p' { -h.min_y } else { h.max_y });
        }
        if csv {
            println!("{ppem} {} {} {} {}", hi[0], hi[1], hi[2], hi[3]);
            continue;
        }
        println!(
            "{ppem:3}   | {:6.2} {:6.2} {:6.2} {:6.2} {:6.2} | {:6.2} {:6.2} {:6.2} {:6.2} {:6.2}",
            un[0], un[1], un[2], un[3], un[4], hi[0], hi[1], hi[2], hi[3], hi[4]
        );
    }
    let _ = HintingOptions::default();
}
