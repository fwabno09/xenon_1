//! Proof-of-repair: take a deck, ask the engine what is wrong with it, act
//! on the engine's own `move_shape` hints, and write a repaired deck --
//! then re-verify to show the errors are actually gone.
//!
//! This is SPEC-09's Flow V3 ("apply a hint -> ... -> apply + re-verify ->
//! download via serialize") reduced to its smallest honest form: no UI, no
//! dry-run preview, one diagnostic class. It exists to demonstrate that the
//! repair loop closes with the engine's *existing* public surface --
//! `verify` -> `apply_transaction` -> `serialize` -- rather than needing
//! anything new.
//!
//! Scope, stated plainly: it repairs `off-slide` only, because that is the
//! one class whose hint (`move_shape` with exact `dx`/`dy`) is fully
//! mechanical -- the engine has already computed the correction, so applying
//! it invents nothing. The other classes this deck reports
//! (font-substitution, reading-order, contrast, collision) carry advisory or
//! absent hints and are deliberately left alone; "fixing" them would mean
//! this example choosing a layout opinion the engine never expressed.
//!
//! Usage:
//!   cargo run -p xenon-viewer --example fix_off_slide -- IN.pptx [OUT.pptx]

#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::engine::{Blob, Engine};

/// Pull `"key": <number>` out of a flat JSON object slice. The engine's
/// report is canonical JSON with a known shape; this example only needs a
/// few scalars out of it, so it scans rather than pulling in a parser (this
/// crate is deliberately dependency-free -- see its Cargo.toml).
fn number_after(haystack: &str, key: &str) -> Option<i64> {
    let at = haystack.find(key)? + key.len();
    let rest = &haystack[at..];
    let start = rest.find(|c: char| c == '-' || c.is_ascii_digit())?;
    let tail = &rest[start..];
    let end = tail
        .find(|c: char| !(c == '-' || c.is_ascii_digit()))
        .unwrap_or(tail.len());
    tail[..end].parse().ok()
}

fn string_after(haystack: &str, key: &str) -> Option<String> {
    let at = haystack.find(key)? + key.len();
    let rest = &haystack[at..];
    let open = rest.find('"')? + 1;
    let tail = &rest[open..];
    let close = tail.find('"')?;
    Some(tail[..close].to_string())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(input) = args.next() else {
        eprintln!("usage: fix_off_slide IN.pptx [OUT.pptx]");
        std::process::exit(3);
    };
    let output = args.next();

    let bytes = std::fs::read(&input).expect("read input deck");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open deck");
    println!("opened {input}  ({} slides)", engine.slide_count());

    // 1. Ask the engine what is wrong. VV-INV-3 posture: the report is used
    //    verbatim, never re-scored.
    let report = engine.verify("{}").expect("verify");
    let before_errors = number_after(&report, r#""errors":"#).unwrap_or(-1);
    println!("before: {before_errors} error(s)");

    // 2. Turn every off-slide diagnostic into a set_shape_transform op, using
    //    the engine's OWN hint deltas -- this example computes no geometry of
    //    its own beyond adding the hint's dx/dy to the reported rect.
    let mut ops: Vec<String> = Vec::new();
    // Each diagnostic object opens with `diagnostic_id`, then `class` --
    // split on the record boundary, then filter by class within the record.
    for chunk in report.split(r#"{"diagnostic_id":"#).skip(1) {
        if !chunk.contains(r#""class":"off-slide""#) {
            continue;
        }
        let (Some(object_id), Some(x), Some(y), Some(dx), Some(dy)) = (
            string_after(chunk, r#""object_id":"#),
            number_after(chunk, r#""x":"#),
            number_after(chunk, r#""y":"#),
            number_after(chunk, r#""dx":"#),
            number_after(chunk, r#""dy":"#),
        ) else {
            continue;
        };
        ops.push(format!(
            r#"{{"set_shape_transform":{{"target":"{object_id}","off_emu":{{"x":{},"y":{}}}}}}}"#,
            x + dx,
            y + dy
        ));
    }
    println!(
        "built {} move_shape op(s) from the engine's own hints",
        ops.len()
    );
    if ops.is_empty() {
        println!("nothing to repair");
        return;
    }

    // 3. Apply. `apply_transaction` pre-validates every target before running
    //    any op (DM-REQ-17 atomicity), so a single unresolvable target fails
    //    the whole batch. Try the batch first; if it is rejected, fall back to
    //    per-op application so one un-addressable shape cannot block the other
    //    nineteen repairs -- and so this example can report exactly which
    //    targets the mutation API could not address.
    let txn = format!(r#"{{"ops":[{}]}}"#, ops.join(","));
    match engine.apply_transaction(&txn) {
        Ok(result) => println!(
            "applied all {} op(s): {}",
            ops.len(),
            result.chars().take(140).collect::<String>()
        ),
        Err(batch_err) => {
            println!("batch rejected ({batch_err}); retrying per-op to isolate");
            let mut applied = 0usize;
            let mut unresolvable: Vec<String> = Vec::new();
            for op in &ops {
                let single = format!(r#"{{"ops":[{op}]}}"#);
                match engine.apply_transaction(&single) {
                    Ok(_) => applied += 1,
                    Err(e) => {
                        let target = string_after(op, r#""target":"#).unwrap_or_default();
                        unresolvable.push(format!("{target} ({e})"));
                    }
                }
            }
            println!("applied {applied}/{} op(s)", ops.len());
            if !unresolvable.is_empty() {
                println!(
                    "\n*** {} target(s) verify reported but apply_transaction cannot address:",
                    unresolvable.len()
                );
                for u in &unresolvable {
                    println!("      {u}");
                }
                println!(
                    "    (a diagnostic whose hint cannot be acted on through the public\n\
                     \x20    mutation API is a real cross-surface gap, not a deck problem)"
                );
            }
        }
    }

    // 4. Re-verify the mutated document -- the actual proof.
    let after = engine.verify("{}").expect("re-verify");
    let after_errors = number_after(&after, r#""errors":"#).unwrap_or(-1);
    println!("after:  {after_errors} error(s)");

    // 5. Write the repaired deck, with the engine's own loss summary shown
    //    rather than hidden (SPEC-09 flow V3's "trust through visibility").
    if let Some(out_path) = output {
        let (repaired, loss) = engine.serialize().expect("serialize");
        std::fs::write(&out_path, &repaired).expect("write repaired deck");
        println!("wrote {out_path} ({} bytes)", repaired.len());
        println!(
            "loss summary: {}",
            loss.chars().take(200).collect::<String>()
        );
    }

    println!(
        "\nresult: {before_errors} -> {after_errors} error(s){}",
        if after_errors == 0 { "  [clean]" } else { "" }
    );
}
