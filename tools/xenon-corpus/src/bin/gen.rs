//! `xenon-corpus-gen` -- CLI front end for CO-REQ-9's synthetic fixture
//! generator (`xenon_corpus::generator`).
//!
//! Usage:
//!   xenon-corpus-gen --seed N --slides N -o OUT.pptx
//!     [--script latin|rtl|cjk|devanagari|mixed]
//!     [--density sparse|medium|dense]
//!     [--group-depth N] [--theme N]
//!
//! Exit code 0 and a one-line summary (slide count, byte length, sha256)
//! on success; exit code 1 and a diagnostic on failure -- the same
//! convention `xenon-corpus-check` already uses.
#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use xenon_corpus::generator::{Density, FixtureSpec, Script};
use xenon_corpus::sha256::sha256_hex;

fn usage() -> &'static str {
    "usage: xenon-corpus-gen --seed N --slides N -o OUT.pptx \
     [--script latin|rtl|cjk|devanagari|mixed] [--density sparse|medium|dense] \
     [--group-depth N] [--theme N]"
}

struct Args {
    seed: u64,
    slides: u32,
    script: Script,
    density: Density,
    group_depth: u32,
    theme: u32,
    out: PathBuf,
}

fn parse_args(raw: Vec<String>) -> Result<Args, String> {
    let mut seed: Option<u64> = None;
    let mut slides: Option<u32> = None;
    let mut script = Script::Latin;
    let mut density = Density::Medium;
    let mut group_depth = 0u32;
    let mut theme = 0u32;
    let mut out: Option<PathBuf> = None;

    let mut it = raw.into_iter();
    while let Some(flag) = it.next() {
        let mut next_val = || it.next().ok_or_else(|| format!("{flag}: missing value"));
        match flag.as_str() {
            "--seed" => {
                seed = Some(
                    next_val()?
                        .parse::<u64>()
                        .map_err(|e| format!("--seed: {e}"))?,
                )
            }
            "--slides" => {
                slides = Some(
                    next_val()?
                        .parse::<u32>()
                        .map_err(|e| format!("--slides: {e}"))?,
                )
            }
            "--script" => {
                script = match next_val()?.as_str() {
                    "latin" => Script::Latin,
                    "rtl" => Script::Rtl,
                    "cjk" => Script::Cjk,
                    "devanagari" => Script::Devanagari,
                    "mixed" => Script::Mixed,
                    other => return Err(format!("--script: unknown value {other:?}")),
                }
            }
            "--density" => {
                density = match next_val()?.as_str() {
                    "sparse" => Density::Sparse,
                    "medium" => Density::Medium,
                    "dense" => Density::Dense,
                    other => return Err(format!("--density: unknown value {other:?}")),
                }
            }
            "--group-depth" => {
                group_depth = next_val()?
                    .parse::<u32>()
                    .map_err(|e| format!("--group-depth: {e}"))?
            }
            "--theme" => {
                theme = next_val()?
                    .parse::<u32>()
                    .map_err(|e| format!("--theme: {e}"))?
            }
            "-o" | "--out" => out = Some(PathBuf::from(next_val()?)),
            other => return Err(format!("unknown flag: {other}")),
        }
    }

    Ok(Args {
        seed: seed.ok_or("missing required --seed")?,
        slides: slides.ok_or("missing required --slides")?,
        script,
        density,
        group_depth,
        theme,
        out: out.ok_or("missing required -o/--out")?,
    })
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.is_empty() {
        eprintln!("{}", usage());
        return ExitCode::FAILURE;
    }
    let args = match parse_args(raw) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("xenon-corpus-gen: {e}\n{}", usage());
            return ExitCode::FAILURE;
        }
    };

    let spec = FixtureSpec {
        seed: args.seed,
        slide_count: args.slides,
        script: args.script,
        density: args.density,
        group_nesting_depth: args.group_depth,
        theme_variant: args.theme,
    };

    let bytes = match xenon_corpus::generator::generate_fixture(&spec) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon-corpus-gen: generation failed: {e}");
            return ExitCode::FAILURE;
        }
    };

    if let Err(e) = std::fs::write(&args.out, &bytes) {
        eprintln!("xenon-corpus-gen: cannot write {}: {e}", args.out.display());
        return ExitCode::FAILURE;
    }

    println!(
        "xenon-corpus-gen: wrote {} ({} slides, {} bytes, sha256 {})",
        args.out.display(),
        args.slides,
        bytes.len(),
        sha256_hex(&bytes)
    );
    ExitCode::SUCCESS
}
