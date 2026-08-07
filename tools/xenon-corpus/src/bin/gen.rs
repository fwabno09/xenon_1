//! `xenon-corpus-gen` -- CLI front end for CO-REQ-9's synthetic fixture
//! generator (`xenon_corpus::generator`).
//!
//! Usage:
//!   xenon-corpus-gen --seed N --slides N -o OUT.pptx
//!     [--script latin|rtl|cjk|devanagari|mixed]
//!     [--density sparse|medium|dense]
//!     [--group-depth N] [--theme N] [--autofit none|shrink|resize]
//!
//! Exit code 0 and a one-line summary (slide count, byte length, sha256)
//! on success; exit code 1 and a diagnostic on failure -- the same
//! convention `xenon-corpus-check` already uses.
#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use xenon_corpus::generator::{Autofit, Density, FixtureSpec, Script};
use xenon_corpus::sha256::sha256_hex;

fn usage() -> &'static str {
    "usage: xenon-corpus-gen --seed N --slides N -o OUT.pptx \
     [--script latin|rtl|cjk|devanagari|mixed] [--density sparse|medium|dense] \
     [--group-depth N] [--theme N] [--autofit none|shrink|resize]"
}

#[derive(Debug)]
struct Args {
    seed: u64,
    slides: u32,
    script: Script,
    density: Density,
    group_depth: u32,
    theme: u32,
    autofit: Autofit,
    out: PathBuf,
}

fn parse_args(raw: Vec<String>) -> Result<Args, String> {
    let mut seed: Option<u64> = None;
    let mut slides: Option<u32> = None;
    let mut script = Script::Latin;
    let mut density = Density::Medium;
    let mut group_depth = 0u32;
    let mut theme = 0u32;
    let mut autofit = Autofit::None;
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
            "--autofit" => {
                autofit = match next_val()?.as_str() {
                    "none" => Autofit::None,
                    "shrink" => Autofit::Shrink,
                    "resize" => Autofit::Resize,
                    other => return Err(format!("--autofit: unknown value {other:?}")),
                }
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
        autofit,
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
        autofit: args.autofit,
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn min_args(extra: &[&str]) -> Vec<String> {
        let mut v = vec![
            "--seed".to_string(),
            "1".to_string(),
            "--slides".to_string(),
            "1".to_string(),
            "-o".to_string(),
            "out.pptx".to_string(),
        ];
        v.extend(extra.iter().map(|s| s.to_string()));
        v
    }

    #[test]
    fn autofit_defaults_to_none_when_flag_absent() {
        let args = parse_args(min_args(&[])).expect("parse");
        assert_eq!(args.autofit, Autofit::None);
    }

    #[test]
    fn autofit_flag_parses_every_valid_value() {
        for (flag_val, expected) in [
            ("none", Autofit::None),
            ("shrink", Autofit::Shrink),
            ("resize", Autofit::Resize),
        ] {
            let args = parse_args(min_args(&["--autofit", flag_val])).expect("parse");
            assert_eq!(args.autofit, expected, "flag value {flag_val:?}");
        }
    }

    #[test]
    fn autofit_flag_rejects_unknown_value() {
        let err = parse_args(min_args(&["--autofit", "bogus"]))
            .expect_err("bogus autofit value must be rejected");
        assert!(err.contains("--autofit"), "{err}");
    }

    #[test]
    fn last_autofit_flag_wins_when_given_twice() {
        // Overwrite semantics, not accumulation -- the same bug class
        // `generator.rs`'s own title-overwrite test guards against, here
        // for CLI flag parsing instead of XML content.
        let args =
            parse_args(min_args(&["--autofit", "shrink", "--autofit", "resize"])).expect("parse");
        assert_eq!(args.autofit, Autofit::Resize);
    }
}
