//! `xenon thumbnails`.

use super::shared::{open_engine_for, read_input_bytes, xn_error_exit_code};
use super::USAGE;
use std::fs;
use std::process::ExitCode;
use xenon_core::error::XnCode;

struct ThumbnailArgs {
    file: String,
    /// SPEC-11 surface units: 1-based, as every `--slide` flag in this
    /// file is. Converted to the engine's 0-based index exactly once, in
    /// [`run_thumbnails`].
    slide_1based: u32,
    /// `--px`, verbatim as typed (parsed only far enough to be an `i64`).
    /// `None` means "the flag was absent" and is passed to the engine as
    /// the empty options object, NOT as a default this file knows -- see
    /// this module's own doc comment for why that distinction matters.
    max_edge_px: Option<i64>,
    out: String,
}

/// Hand-rolled flag parsing, same posture as `parse_render_args`'s own
/// doc comment (no `clap` without its own dependency intake first).
///
/// `--slide 0` is rejected **here**, as a usage error, rather than passed
/// on: SPEC-11's `--slide` is 1-based and the engine's index space is
/// 0-based (API-REQ-4/5, frozen), so [`run_thumbnails`]'s conversion is
/// `N - 1` and `0` would underflow before any engine call could form an
/// opinion. This diverges deliberately from `render`, where `--slide 0`
/// reaches `xenon_core::render::render_slide_by_index` and comes back as
/// an exit-2 `SlideIndexOutOfRange`: that function takes the 1-based index
/// itself and so *can* range-check it, while `Engine::thumbnail_png`
/// cannot be handed a 1-based 0 at all. Slot 3 ("argument parsing only")
/// is the honest home for an index that names no slide in any deck.
fn parse_thumbnails_args(args: &[String]) -> Result<ThumbnailArgs, String> {
    let mut file: Option<String> = None;
    let mut slide: Option<u32> = None;
    let mut px: Option<i64> = None;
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
            "--px" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--px requires a value".to_string())?;
                // Parsed only far enough to be an integer the engine's
                // `opts_json` grammar can carry. Range/sign is the
                // ENGINE's rule (RN-REQ-8) and is not duplicated here:
                // `--px 0` and `--px -1` both parse fine and are refused
                // downstream, by name, with the engine's own message.
                let n: i64 = v
                    .parse()
                    .map_err(|_| format!("--px value {v:?} is not an integer"))?;
                px = Some(n);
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
    let slide_1based = slide.unwrap_or(1);
    if slide_1based == 0 {
        return Err(
            "--slide is 1-based (SPEC-11); 0 names no slide -- the first slide is --slide 1"
                .to_string(),
        );
    }
    Ok(ThumbnailArgs {
        file,
        slide_1based,
        max_edge_px: px,
        out,
    })
}

/// `xenon thumbnails FILE [--slide N] [--px PX] -o OUT.png` (SPEC-11's own
/// command-reference row) -- a pass-through over
/// [`Engine::thumbnail_png`](xenon_core::engine::Engine::thumbnail_png), which owns SPEC-05 RN-REQ-8/9-12's whole
/// thumbnail rule. See this module's top-of-file doc comment for what this
/// command deliberately does *not* re-derive (the 256 default, the
/// no-upscale clamp, the `max_edge <= 0` refusal) and for the two ways it
/// is narrower than the spec row (single output file, no metadata
/// sidecar).
///
/// Exit codes: 0 wrote the PNG; 2 the engine said no about the *document*
/// (a package that will not open, `E_RANGE` for a `--slide N` past the end
/// of this deck); 3 usage (bad/extra flags, `--slide 0`, and `--px` values
/// the engine refuses per RN-REQ-8 -- see [`xn_error_exit_code`]); 4 the
/// input could not be read or the output could not be written.
pub(super) fn run_thumbnails(args: &[String]) -> ExitCode {
    let parsed = match parse_thumbnails_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon thumbnails: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon thumbnails: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let mut engine = match open_engine_for(&bytes) {
        Ok(e) => e,
        Err(e) => {
            // CLI-REQ-2: an exit-2 failure names its `E_*` code on stderr.
            // `thumbnails` has no `--json` mode at all (this module's own
            // top-of-file doc comment), so there is no error-0.1 record to
            // gate here -- unlike the identical open-failure branch in
            // `serialize`/`edit`/`timeline` below.
            let code = xn_error_exit_code(&e);
            eprintln!("xenon thumbnails: {e}");
            return ExitCode::from(code);
        }
    };

    // The ONE index conversion in this command. SPEC-11's CLI surface is
    // 1-based (`--slide N`, every row that has the flag); API-REQ-4/5
    // freezes the Engine at "indexes are 0-based everywhere". `--slide 0`
    // was already rejected during parsing, so this cannot underflow.
    // `thumbnails_slide_n_selects_the_same_slide_as_engine_index_n_minus_1`
    // in `crates/xenon-cli/tests/thumbnails_cli.rs` pins the
    // correspondence against real `Engine::thumbnail_png` output rather
    // than asserting it in prose here.
    let slide_0based = parsed.slide_1based - 1;

    // CLI-INV-1 in one line: the only thing this file knows about
    // `max_edge` is how to spell it as JSON. Absent flag => `{}` => the
    // engine's own default, never a second copy of 256 living here.
    let opts_json = match parsed.max_edge_px {
        Some(px) => format!("{{\"max_edge\":{px}}}"),
        None => "{}".to_string(),
    };

    let png = match engine.thumbnail_png(slide_0based, &opts_json) {
        Ok(b) => b,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            eprintln!("xenon thumbnails: {e}");
            // `E_RANGE`'s message is written in the ENGINE's index space
            // ("slide index 98 ... indexes are 0-based") because that is
            // the space the engine was asked about, and rewriting an
            // engine-authored message would be worse than annotating it.
            // A user who typed `--slide 99` needs the mapping spelled out
            // rather than being left to guess why the number moved -- so
            // the boundary conversion is stated, once, exactly where it
            // becomes visible.
            if e.code() == XnCode::Range.as_i32() {
                eprintln!(
                    "xenon thumbnails: (--slide {} is 1-based per SPEC-11; the engine's index \
                     space is 0-based per API-REQ-4/5, so it was passed as index {slide_0based})",
                    parsed.slide_1based
                );
            }
            return ExitCode::from(code);
        }
    };

    match fs::write(&parsed.out, &png) {
        Ok(()) => {
            println!(
                "thumbnailed {} slide {} -> {} ({} bytes)",
                parsed.file,
                parsed.slide_1based,
                parsed.out,
                png.len()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("xenon thumbnails: cannot write {:?}: {e}", parsed.out);
            ExitCode::from(4)
        }
    }
}
