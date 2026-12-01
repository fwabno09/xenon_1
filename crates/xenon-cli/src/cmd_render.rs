//! `xenon render`: one slide or all, as PNG, JPEG or PDF.

use super::shared::read_input_bytes;
use super::USAGE;
use std::fs;
use std::process::ExitCode;
use std::time::Instant;
use xenon_core::obs::{Level, TraceId};
use xenon_core::pdf::render_all_slides_pdf;
use xenon_core::render::{render_all_slides, render_slide_by_index, CliRenderError};

struct RenderArgs {
    file: String,
    slide: Option<u32>,
    all: bool,
    fail_fast: bool,
    scale: Option<String>,
    /// `--thumb-edge PX`, mutually exclusive with `scale` (SPEC-11's own
    /// `[--scale S | --thumb-edge PX]` citation). Resolved to an
    /// equivalent `scale` decimal string in [`run_render_dispatch`] via
    /// [`xenon_core::engine::resolve_thumb_edge_scale`] before either of
    /// the `--all`/single-slide dispatch paths runs, so nothing
    /// downstream of that point needs to know this flag exists.
    thumb_edge: Option<i64>,
    format: Option<String>,
    out: String,
}

/// Hand-rolled flag parsing (no `clap`: a new external dependency needs
/// its own ARCH-REQ-9/18 intake note before landing, and this command's
/// flag set is small enough not to need one yet).
fn parse_render_args(args: &[String]) -> Result<RenderArgs, String> {
    let mut file: Option<String> = None;
    let mut slide: Option<u32> = None;
    let mut all = false;
    let mut fail_fast = false;
    let mut scale: Option<String> = None;
    let mut thumb_edge: Option<i64> = None;
    let mut format: Option<String> = None;
    let mut out: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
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
            "--all" => {
                all = true;
            }
            "--fail-fast" => {
                fail_fast = true;
            }
            "--scale" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--scale requires a value".to_string())?;
                scale = Some(v.clone());
            }
            "--thumb-edge" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--thumb-edge requires a value".to_string())?;
                let n: i64 = v
                    .parse()
                    .map_err(|_| format!("--thumb-edge value {v:?} is not an integer"))?;
                thumb_edge = Some(n);
            }
            "--format" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--format requires a value".to_string())?;
                format = Some(v.clone());
            }
            "-o" | "--out" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "-o/--out requires a value".to_string())?;
                out = Some(v.clone());
            }
            // CLI-REQ-9: same "-" carve-out as `parse_open_args`'s own --
            // see that function's comment for why the ordering matters.
            "-" if file.is_none() => {
                file = Some("-".to_string());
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
    let out = out.ok_or_else(|| "missing required -o/--out OUT.png".to_string())?;
    if all && slide.is_some() {
        return Err("--all and --slide are mutually exclusive".to_string());
    }
    if fail_fast && !all {
        return Err("--fail-fast only applies to --all".to_string());
    }
    if scale.is_some() && thumb_edge.is_some() {
        return Err("--scale and --thumb-edge are mutually exclusive".to_string());
    }
    if let Some(edge) = thumb_edge {
        if edge <= 0 {
            return Err(format!(
                "--thumb-edge must be a positive pixel count (SPEC-05 RN-REQ-8), got {edge}"
            ));
        }
    }
    Ok(RenderArgs {
        file,
        slide,
        all,
        fail_fast,
        scale,
        thumb_edge,
        format,
        out,
    })
}

/// SPEC-19 OBS-REQ-3/4 wrapper: times the whole `render` invocation, runs
/// it via [`run_render_dispatch`], emits exactly one structured log line
/// (op `"render"`, stage `"api.dispatch"` -- see this module's own top doc
/// comment) with the elapsed microseconds and the real numeric exit code,
/// then converts to the opaque [`ExitCode`] `main`'s dispatcher expects.
pub(super) fn run_render(args: &[String]) -> ExitCode {
    let trace = TraceId::new_random();
    let started = Instant::now();
    let code = run_render_dispatch(args);
    let dur_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    xenon_core::log_event!(
        Level::INFO,
        &trace,
        "render",
        "api.dispatch",
        dur_us = dur_us,
        code = u64::from(code),
    );
    ExitCode::from(code)
}

fn run_render_dispatch(args: &[String]) -> u8 {
    let mut parsed = match parse_render_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon render: {e}\n{USAGE}");
            return 3;
        }
    };

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon render: cannot read {:?}: {e}", parsed.file);
            return 4;
        }
    };

    // `--thumb-edge` resolves to the exact `--scale` decimal-string
    // grammar up front, via the same `thumbnail_scale_fx` primitive
    // `xenon thumbnails` already uses (see
    // `xenon_core::engine::resolve_thumb_edge_scale`'s own doc comment)
    // -- `parsed.scale` is `None` at this point whenever `--thumb-edge`
    // was given (`parse_render_args` already rejected both together), so
    // this cannot silently override an explicit `--scale`. Every dispatch
    // path below this point is unchanged: it only ever sees
    // `parsed.scale`, exactly as it did before `--thumb-edge` existed.
    if let Some(edge) = parsed.thumb_edge {
        match xenon_core::engine::resolve_thumb_edge_scale(&bytes, edge) {
            Ok(s) => parsed.scale = Some(s),
            Err(e) => {
                let code = cli_render_error_exit_code(&e);
                eprintln!("xenon render: {e}");
                return code;
            }
        }
    }

    if parsed.all {
        // `--all --format pdf` is the one combination that produces a
        // single combined file rather than one file per slide (see this
        // module's own doc comment) -- routed to its own function rather
        // than folded into `run_render_all`'s own directory-of-files
        // shape, which does not apply here.
        if parsed.format.as_deref() == Some("pdf") {
            run_render_all_pdf(&parsed, &bytes)
        } else {
            run_render_all(&parsed, &bytes)
        }
    } else {
        run_render_single(&parsed, &bytes)
    }
}

/// A [`CliRenderError`] that happens before any per-slide work starts
/// (invalid `--scale`, package-open failure, zero slide-typed parts) --
/// shared between single-slide and `--all` mode, since both call this
/// same classification (see each `CliRenderError` variant's own doc
/// comment on [`xenon_core::render::CliRenderError`] for why each maps
/// where it does).
fn cli_render_error_exit_code(e: &CliRenderError) -> u8 {
    match e {
        // A malformed --scale/--format value, caught before any engine
        // work happens, is a usage error, not an engine finding.
        CliRenderError::InvalidScale(_) | CliRenderError::InvalidFormat(_) => 3,
        // Everything else here is the engine looking at real
        // package/slide-selection content and saying no.
        CliRenderError::Package(_)
        | CliRenderError::NoSlideParts
        | CliRenderError::SlideIndexOutOfRange { .. }
        | CliRenderError::Render(_) => 2,
    }
}

fn run_render_single(parsed: &RenderArgs, bytes: &[u8]) -> u8 {
    let out_bytes = match render_slide_by_index(
        bytes,
        parsed.slide,
        parsed.scale.as_deref(),
        parsed.format.as_deref(),
    ) {
        Ok(bytes) => bytes,
        Err(e) => {
            let code = cli_render_error_exit_code(&e);
            eprintln!("xenon render: {e}");
            return code;
        }
    };

    match fs::write(&parsed.out, &out_bytes) {
        Ok(()) => {
            println!(
                "rendered {} -> {} ({} bytes)",
                parsed.file,
                parsed.out,
                out_bytes.len()
            );
            0
        }
        Err(e) => {
            eprintln!("xenon render: cannot write {:?}: {e}", parsed.out);
            4
        }
    }
}

/// SPEC-11's `xenon render --all` batch mode: every slide-typed part
/// renders to `OUTDIR/slideNNN.{png,jpeg}` (zero-padded to 3 digits, the
/// `slide%03d.png` citation, extended to `--format jpeg`'s own
/// `slide%03d.jpeg`); a per-slide failure prints to stderr and (absent
/// `--fail-fast`) does not stop the remaining slides; the process exits 1
/// if *any* slide failed, 0 only if every slide rendered. `-o` names the
/// output *directory* here, not a file -- created via `create_dir_all` if
/// it does not already exist.
fn run_render_all(parsed: &RenderArgs, bytes: &[u8]) -> u8 {
    if let Err(e) = fs::create_dir_all(&parsed.out) {
        eprintln!(
            "xenon render --all: cannot create output directory {:?}: {e}",
            parsed.out
        );
        return 4;
    }

    let outcomes = match render_all_slides(
        bytes,
        parsed.scale.as_deref(),
        parsed.format.as_deref(),
        parsed.fail_fast,
    ) {
        Ok(outcomes) => outcomes,
        Err(e) => {
            let code = cli_render_error_exit_code(&e);
            eprintln!("xenon render --all: {e}");
            return code;
        }
    };

    // `render_all_slides` above already validated `parsed.format` (an
    // invalid value returns `Err(CliRenderError::InvalidFormat)` before
    // any `SlideRenderOutcome` ever exists, handled above) -- by this
    // point it is genuinely `None`/`Some("png")`/`Some("jpeg")`, so a
    // literal string match here picks the matching file extension without
    // re-validating anything itself (CLI-INV-1: file *naming* is this
    // crate's own presentation concern, not a second copy of the engine's
    // own format-parsing/validation logic).
    let ext = if parsed.format.as_deref() == Some("jpeg") {
        "jpeg"
    } else {
        "png"
    };

    let mut rendered = 0usize;
    let mut failed = 0usize;
    for outcome in &outcomes {
        let out_bytes = match &outcome.result {
            Ok(b) => b,
            Err(e) => {
                failed += 1;
                eprintln!("xenon render --all: slide {}: {e}", outcome.index_1based);
                continue;
            }
        };
        let out_path = format!("{}/slide{:03}.{ext}", parsed.out, outcome.index_1based);
        match fs::write(&out_path, out_bytes) {
            Ok(()) => {
                rendered += 1;
                println!(
                    "rendered slide {} -> {out_path} ({} bytes)",
                    outcome.index_1based,
                    out_bytes.len()
                );
            }
            Err(e) => {
                failed += 1;
                eprintln!("xenon render --all: cannot write {out_path:?}: {e}");
            }
        }
    }

    if parsed.fail_fast && failed > 0 {
        // render_all_slides's own fail_fast contract (see its doc
        // comment) means `outcomes` simply stops after the first
        // failure -- slides after it were never attempted, so there is
        // no per-slide record to report for them, only this summary.
        let last_attempted = outcomes.last().map_or(0, |o| o.index_1based);
        eprintln!(
            "xenon render --all: stopped after slide {last_attempted} (--fail-fast); \
             {rendered} rendered, {failed} failed, remaining slides not attempted"
        );
    } else {
        println!("xenon render --all: {rendered} rendered, {failed} failed");
    }

    if failed > 0 {
        1
    } else {
        0
    }
}

/// `xenon render --all --format pdf`: combines every slide-typed part
/// into **one** multi-page PDF (`xenon_core::pdf::render_all_slides_pdf`,
/// `docs/decisions/pdf-export-001-hand-rolled-writer.md`), written to `-o`
/// as a single file -- unlike every other `--all` mode, `-o` is never
/// treated as a directory here (no `create_dir_all` call), the same
/// "write exactly the path given" contract single-slide mode's own
/// `run_render_single` already has, since there is exactly one output
/// file to name either way.
///
/// All-or-nothing: the first slide that fails to render aborts the whole
/// call (mapped through the same [`cli_render_error_exit_code`] every
/// other `CliRenderError` already uses) -- there is no partial-PDF/
/// `--fail-fast` concept here, see `xenon_core::pdf::render_all_slides_pdf`'s
/// own doc comment for why.
fn run_render_all_pdf(parsed: &RenderArgs, bytes: &[u8]) -> u8 {
    let pdf_bytes = match render_all_slides_pdf(bytes, parsed.scale.as_deref()) {
        Ok(b) => b,
        Err(e) => {
            let code = cli_render_error_exit_code(&e);
            eprintln!("xenon render --all: {e}");
            return code;
        }
    };

    match fs::write(&parsed.out, &pdf_bytes) {
        Ok(()) => {
            println!(
                "rendered {} -> {} ({} bytes, multi-page PDF)",
                parsed.file,
                parsed.out,
                pdf_bytes.len()
            );
            0
        }
        Err(e) => {
            eprintln!("xenon render --all: cannot write {:?}: {e}", parsed.out);
            4
        }
    }
}
