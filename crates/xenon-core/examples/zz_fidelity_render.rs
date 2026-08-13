//! Throwaway fidelity harness: render every (fixture, slide) in the
//! fidelity sample set at exactly 1280x720 so each render can be diffed
//! against the matching real-PowerPoint reference export.
//!
//! Reads `sample_set.json` from the fidelity scratch dir and writes
//! `<profile>_slide<N>.png` into that dir's own `xenon/` subfolder.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

const FIDELITY_DIR: &str = r"C:\Users\fwabn\AppData\Local\Temp\claude\C--Users-fwabn--claude\4d26e5c6-4dbf-43be-a137-88bbf165f39f\scratchpad\fidelity";

/// Minimal field extraction from the sample-set JSON -- deliberately a
/// hand-rolled scan rather than a new serde dependency (this crate has
/// none, and ARCH-REQ-9 forbids inventing one for throwaway tooling).
fn parse_sample_set(json: &str) -> Vec<(String, String, Vec<u32>)> {
    let mut out = Vec::new();
    for chunk in json.split('{').skip(1) {
        let get = |key: &str| -> Option<String> {
            let pat = format!("\"{key}\"");
            let i = chunk.find(&pat)?;
            let rest = &chunk[i + pat.len()..];
            let c = rest.find(':')?;
            let after = rest[c + 1..].trim_start();
            let after = after.strip_prefix('"')?;
            let end = {
                // Honor backslash escapes so Windows paths survive.
                let bytes = after.as_bytes();
                let mut k = 0usize;
                loop {
                    if k >= bytes.len() {
                        return None;
                    }
                    if bytes[k] == b'\\' {
                        k += 2;
                        continue;
                    }
                    if bytes[k] == b'"' {
                        break k;
                    }
                    k += 1;
                }
            };
            Some(after[..end].replace("\\\\", "\\"))
        };
        let (Some(profile), Some(file)) = (get("profile"), get("file")) else {
            continue;
        };
        let slides = chunk
            .find("\"slides\"")
            .and_then(|i| {
                let rest = &chunk[i..];
                let a = rest.find('[')?;
                let b = rest.find(']')?;
                Some(
                    rest[a + 1..b]
                        .split(',')
                        .filter_map(|s| s.trim().parse::<u32>().ok())
                        .collect::<Vec<_>>(),
                )
            })
            .unwrap_or_default();
        out.push((profile, file, slides));
    }
    out
}

fn main() {
    // argv[2] = an alternate sample-set file (relative to the fidelity
    // dir), so a probe fixture can be rendered by the same harness.
    let set = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "sample_set.json".to_string());
    let json = fs::read_to_string(format!("{FIDELITY_DIR}\\{set}")).expect("read sample set");
    let entries = parse_sample_set(&json);
    // argv[1] = output directory name under the fidelity dir. Each
    // concurrent agent MUST pass its own unique name so parallel runs
    // never clobber each other's measurements. Defaults to the shared
    // baseline dir when omitted.
    let sub = std::env::args().nth(1).unwrap_or_else(|| "xenon".to_string());
    let out_dir = PathBuf::from(format!("{FIDELITY_DIR}\\{sub}"));
    fs::create_dir_all(&out_dir).expect("create xenon out dir");

    let mut ok = 0usize;
    let mut failed = 0usize;
    for (profile, file, slides) in &entries {
        let bytes = match fs::read(file) {
            Ok(b) => b,
            Err(e) => {
                println!("READFAIL {profile}: {e}");
                failed += slides.len();
                continue;
            }
        };
        for idx in slides {
            let part = format!("/ppt/slides/slide{idx}.xml");
            match xenon_core::render::render_slide_png_with_theme(
                &bytes,
                &part,
                xenon_layout::math::SCALE_FX_ONE,
            ) {
                Ok(png) => {
                    let dest = out_dir.join(format!("{profile}_slide{idx}.png"));
                    fs::write(&dest, png).expect("write png");
                    ok += 1;
                }
                Err(e) => {
                    println!("RENDERFAIL {profile}_slide{idx}: {e}");
                    failed += 1;
                }
            }
        }
    }
    println!("rendered ok={ok} failed={failed} into {}", out_dir.display());
}
