//! `xenon debug-bundle` and `xenon repro`.

use super::USAGE;
use std::process::ExitCode;
use std::{env, fs};
use xenon_core::bundle::{
    build_render_debug_bundle, build_verify_debug_bundle, reproduce_debug_bundle,
    RenderBundleOptions, ReproOutcome, ReproResult, VerifyReproOutcome,
};

struct DebugBundleArgs {
    file: String,
    op: String,
    slide: Option<u32>,
    scale: Option<String>,
    format: Option<String>,
    include_input: bool,
    out: String,
}

/// Hand-rolled flag parsing, same posture as `parse_render_args`'s own
/// doc comment. `--op` defaults to `"render"` (SPEC-19 round 2's original,
/// only op) -- every existing call site that never passes `--op` parses
/// identically to before this flag existed.
fn parse_debug_bundle_args(args: &[String]) -> Result<DebugBundleArgs, String> {
    let mut file: Option<String> = None;
    let mut op: Option<String> = None;
    let mut slide: Option<u32> = None;
    let mut scale: Option<String> = None;
    let mut format: Option<String> = None;
    let mut include_input = false;
    let mut out: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--op" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--op requires a value".to_string())?;
                op = Some(v.clone());
            }
            "--slide" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--slide requires a value".to_string())?;
                let n: u32 = v
                    .parse()
                    .map_err(|_| format!("--slide value {v:?} is not a non-negative integer"))?;
                slide = Some(n);
            }
            "--scale" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--scale requires a value".to_string())?;
                scale = Some(v.clone());
            }
            "--format" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--format requires a value".to_string())?;
                format = Some(v.clone());
            }
            "--include-input" => {
                include_input = true;
            }
            "-o" | "--out" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "-o/--out requires a value".to_string())?;
                out = Some(v.clone());
            }
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            positional if file.is_none() => {
                file = Some(positional.to_string());
            }
            extra => {
                return Err(format!("unexpected extra argument {extra:?}"));
            }
        }
        i += 1;
    }

    let file = file.ok_or_else(|| "missing required FILE argument".to_string())?;
    let out = out.ok_or_else(|| "missing required -o/--out OUT.zip".to_string())?;
    let op = op.unwrap_or_else(|| "render".to_string());
    if op != "render" && op != "verify" {
        return Err(format!("--op value {op:?} is not \"render\" or \"verify\""));
    }
    if op == "verify" && (slide.is_some() || scale.is_some() || format.is_some()) {
        return Err(
            "--slide/--scale/--format are not valid with --op verify (verify_document takes no such options)"
                .to_string(),
        );
    }
    Ok(DebugBundleArgs {
        file,
        op,
        slide,
        scale,
        format,
        include_input,
        out,
    })
}

/// `xenon debug-bundle FILE [--op render|verify] ... -o OUT.zip` (SPEC-19
/// OBS-REQ-7). Builds a bundle for one `render`- or `verify`-shaped
/// invocation (`--op`, default `render`) and writes it to `-o` -- succeeds
/// (exit 0) whether the *captured* operation itself succeeded or failed,
/// since a bundle documenting a failure is the whole point (DET-REQ-4).
/// See `xenon_core::bundle`'s own module doc comment for exactly what this
/// bundle format does and does not contain yet.
pub(super) fn run_debug_bundle(args: &[String]) -> ExitCode {
    let parsed = match parse_debug_bundle_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon debug-bundle: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match fs::read(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon debug-bundle: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let build_result = if parsed.op == "verify" {
        build_verify_debug_bundle(&bytes, env!("CARGO_PKG_VERSION"), parsed.include_input)
    } else {
        let options = RenderBundleOptions {
            slide: parsed.slide,
            scale: parsed.scale.clone(),
            format: parsed.format.clone(),
        };
        build_render_debug_bundle(
            &bytes,
            &options,
            env!("CARGO_PKG_VERSION"),
            parsed.include_input,
        )
    };
    let bundle_bytes = match build_result {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon debug-bundle: failed to assemble bundle: {e}");
            return ExitCode::from(2);
        }
    };

    match fs::write(&parsed.out, &bundle_bytes) {
        Ok(()) => {
            println!(
                "wrote debug bundle {} -> {} ({} bytes)",
                parsed.file,
                parsed.out,
                bundle_bytes.len()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("xenon debug-bundle: cannot write {:?}: {e}", parsed.out);
            ExitCode::from(4)
        }
    }
}

struct ReproArgs {
    bundle: String,
    input: Option<String>,
    force: bool,
}

fn parse_repro_args(args: &[String]) -> Result<ReproArgs, String> {
    let mut bundle: Option<String> = None;
    let mut input: Option<String> = None;
    let mut force = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--input" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--input requires a value".to_string())?;
                input = Some(v.clone());
            }
            "--force" => {
                force = true;
            }
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            positional if bundle.is_none() => {
                bundle = Some(positional.to_string());
            }
            extra => {
                return Err(format!("unexpected extra argument {extra:?}"));
            }
        }
        i += 1;
    }

    let bundle = bundle.ok_or_else(|| "missing required BUNDLE argument".to_string())?;
    Ok(ReproArgs {
        bundle,
        input,
        force,
    })
}

/// `xenon repro BUNDLE.zip [--input FILE] [--force]` (SPEC-19 OBS-REQ-8):
/// re-runs the exact recorded operation and reports whether the outcome
/// matches. Exit codes: 0 identical; 1 reproduced but diverged (a real
/// finding, same "1 = findings" v1.9 exit-code-matrix slot `render --all`
/// already uses for "some slides failed"); 2 could not even attempt
/// reproduction (bad bundle, missing/mismatched input, refused version
/// mismatch); 3 usage; 4 I/O.
pub(super) fn run_repro(args: &[String]) -> ExitCode {
    let parsed = match parse_repro_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon repro: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bundle_bytes = match fs::read(&parsed.bundle) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon repro: cannot read {:?}: {e}", parsed.bundle);
            return ExitCode::from(4);
        }
    };

    let supplied = match &parsed.input {
        Some(path) => match fs::read(path) {
            Ok(b) => Some(b),
            Err(e) => {
                eprintln!("xenon repro: cannot read --input {path:?}: {e}");
                return ExitCode::from(4);
            }
        },
        None => None,
    };

    match reproduce_debug_bundle(
        &bundle_bytes,
        supplied.as_deref(),
        env!("CARGO_PKG_VERSION"),
        parsed.force,
    ) {
        Ok(ReproResult::Render(manifest, ReproOutcome::Identical)) => {
            println!(
                "reproduced {}: identical outcome (trace {})",
                parsed.bundle, manifest.trace
            );
            ExitCode::SUCCESS
        }
        Ok(ReproResult::Render(manifest, ReproOutcome::Diverged { recorded, actual })) => {
            eprintln!(
                "xenon repro: {} diverged from its recorded outcome (trace {})\n  recorded: {recorded:?}\n  actual:   {actual:?}",
                parsed.bundle, manifest.trace
            );
            ExitCode::from(1)
        }
        Ok(ReproResult::Verify(manifest, VerifyReproOutcome::Identical)) => {
            println!(
                "reproduced {}: identical report (trace {})",
                parsed.bundle, manifest.trace
            );
            ExitCode::SUCCESS
        }
        Ok(ReproResult::Verify(manifest, VerifyReproOutcome::Diverged { recorded, actual })) => {
            eprintln!(
                "xenon repro: {} diverged from its recorded report (trace {})\n  recorded: {recorded:?}\n  actual:   {actual:?}",
                parsed.bundle, manifest.trace
            );
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("xenon repro: {e}");
            ExitCode::from(2)
        }
    }
}
