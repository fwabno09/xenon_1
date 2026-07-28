//! Manual end-to-end example for the rendering-pipeline vertical slice:
//! open a real `.pptx` file, resolve one slide's geometry, rasterize it,
//! and write a PNG to disk. Uses
//! [`xenon_core::render::render_slide_png_with_theme`] — **the current
//! "richest entry point" convention, see that name below**: not the
//! plain [`xenon_core::render::render_slide_png`] nor the intermediate
//! [`xenon_core::render::render_slide_png_with_chain`], so this example
//! demonstrates the full pipeline as of whatever has actually landed —
//! placeholder-chain geometry inheritance (LR-A1 step 3), resolved theme/
//! style-matrix fill colors (LR-A2), and `prstGeom` shape-kind rendering
//! (`rect`/`ellipse`, App K B.9) all included, not just whichever slice
//! landed first.
//!
//! **Convention (read this before adding a new `render_slide_png_with_*`
//! function)**: `render_slide_png_with_theme` is the one stable "current
//! best" name every iteration extends *in place* as new rendering
//! capability lands (fills, then shape-kinds, …), rather than each new
//! capability spawning its own `_with_something_else` sibling that this
//! CLI example — the one command an actual person runs — has to be
//! separately remembered and updated to call. This has already
//! regressed twice (`_with_chain` landed but the example kept calling
//! plain `render_slide_png`; `_with_theme` landed but the example kept
//! calling `_with_chain`) before this comment was added. `render_e2e.rs`
//! has a cheap regression test
//! (`cli_example_calls_the_current_richest_render_entry_point`) that
//! greps this file's own source for the canonical function name, so a
//! future slice that adds a *new* name instead of extending this one
//! fails a test here rather than silently shipping a stale CLI.
//!
//! Usage: `cargo run -p xenon-core --example render_slide -- <deck.pptx>
//! [part-name] [out.png] [scale]` — `part-name` defaults to the first
//! slide-typed part found (lexicographic order, see
//! `xenon_core::render::slide_part_names`'s recorded ordering note);
//! `out.png` defaults to `<deck-stem>.png` in the current directory;
//! `scale` is App K B.10/B.52's render-scale `k` (a decimal string, e.g.
//! `"1.5"`; defaults to `"1.0"` — `xenon_layout::math::parse_scale_fx`'s
//! documented grammar and `0 < scale <= 16.0` range apply here too, an
//! out-of-grammar/out-of-range value fails with a usage error rather than
//! silently clamping).
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use xenon_layout::math::parse_scale_fx;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let Some(pptx_path) = args.get(1) else {
        eprintln!(
            "usage: render_slide <deck.pptx> [part-name] [out.png] [scale]\n\
             (part-name defaults to the first slide part found; out.png defaults to \
             <deck-stem>.png; scale is a decimal string, e.g. \"1.5\", defaulting to \"1.0\")"
        );
        return ExitCode::FAILURE;
    };

    let bytes = match fs::read(pptx_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("failed to read {pptx_path}: {e}");
            return ExitCode::FAILURE;
        }
    };

    let part_name = match args.get(2) {
        Some(explicit) => explicit.clone(),
        None => match first_slide_part_name(&bytes) {
            Ok(name) => name,
            Err(e) => {
                eprintln!("failed to find a slide part in {pptx_path}: {e}");
                return ExitCode::FAILURE;
            }
        },
    };

    let out_path: PathBuf = match args.get(3) {
        Some(p) => PathBuf::from(p),
        None => default_out_path(pptx_path),
    };

    let scale_fx = match args.get(4) {
        Some(s) => match parse_scale_fx(s) {
            Some(fx) => fx,
            None => {
                eprintln!(
                    "invalid scale {s:?}: must be a decimal string in (0, 16.0], e.g. \"1.5\""
                );
                return ExitCode::FAILURE;
            }
        },
        None => xenon_layout::math::SCALE_FX_ONE,
    };

    match xenon_core::render::render_slide_png_with_theme(&bytes, &part_name, scale_fx) {
        Ok(png_bytes) => match fs::write(&out_path, &png_bytes) {
            Ok(()) => {
                println!(
                    "rendered {pptx_path} [{part_name}] -> {} ({} bytes)",
                    out_path.display(),
                    png_bytes.len()
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("failed to write {}: {e}", out_path.display());
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("render failed for {pptx_path} [{part_name}]: {e}");
            ExitCode::FAILURE
        }
    }
}

fn first_slide_part_name(bytes: &[u8]) -> Result<String, String> {
    let package = Package::open(bytes, &OpcLimits::default(), &XmlLimits::default())
        .map_err(|e| e.to_string())?;
    xenon_core::render::slide_part_names(&package)
        .into_iter()
        .next()
        .ok_or_else(|| "no slide-typed part found in package".to_string())
}

fn default_out_path(pptx_path: &str) -> PathBuf {
    let stem = Path::new(pptx_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "slide".to_string());
    PathBuf::from(format!("{stem}.png"))
}
