//! `xenon_core::trace`: SPEC-19 OBS-REQ-6 (render trace capture, opt-in) --
//! the stage timeline the debug bundle's `stage_trace.json` member carries.
//!
//! **Why this module exists.** `crate::bundle`'s own module doc comment has
//! disclosed, since that module's first slice, that it writes SPEC-19's
//! "Failure bundle (normative layout)" *minus* `stage_trace.json`, because
//! "this workspace still has no OBS-REQ-6 render-trace capture to produce
//! it". `crate::obs`'s doc comment says the same thing from the other end
//! (its [`STAGE_VOCABULARY`](crate::obs::STAGE_VOCABULARY) transcribes
//! SPEC-19's whole "Stage tree (complete enumeration)" table, but only one
//! stage -- `api.dispatch` -- ever had a real emission site). This module is
//! the missing capture: a [`StageTrace`] threaded through the real render
//! composition, recording one timed [`StageEntry`] per pipeline phase, and
//! serialized into the bundle by `crate::bundle`.
//!
//! **Determinism, which matters more here than richness.** SPEC-19's own
//! "Render trace (opt-in, content-free)" section states the rule this
//! module implements literally: "The trace is deterministic in structure
//! (same stages, same order) but not in timing values -- timing fields are
//! excluded from any hash and marked `nondeterministic:true` in the schema
//! so no tooling ever gates on them (DET separation)." Concretely, in this
//! implementation:
//!
//! - Every per-stage wall-clock reading lives in its own `"timing"`
//!   sub-object carrying a literal `"nondeterministic":true` marker, and
//!   the document's top level repeats the same fact machine-readably as
//!   `"nondeterministic_fields":["stages[].timing.dur_us"]`.
//! - [`StageTrace::structure_sha256`] hashes the *structural projection*
//!   only -- format version, op, engine version, and each entry's stage
//!   name, slide, and counter fields, in order, with every `timing` object
//!   omitted. It is the one value tooling may compare across runs, and
//!   `stage_trace_structure_sha256_is_stable_across_two_renders_of_the_same_deck`
//!   proves two real renders of the same fixture agree on it.
//! - The trace itself never reaches any byte-compared artifact. The debug
//!   bundle's own reproduction check (`crate::bundle::
//!   reproduce_render_debug_bundle`) compares `BundleOutcome` -- a SHA-256
//!   of the *rendered output bytes* plus their length -- and never the
//!   bundle ZIP's own bytes, so adding a timing-bearing member to that ZIP
//!   cannot make reproduction flaky. That was already true of `log.ndjson`
//!   (it carries a wall-clock `ts` and a `dur_us` field); `stage_trace.json`
//!   inherits the identical posture rather than inventing a second one.
//! - Recording is opt-in and clock-free when off: [`StageTrace::disabled`]
//!   makes [`StageTrace::time`] call the wrapped closure and return, taking
//!   no `Instant` reading and pushing no entry, so the ordinary render path
//!   (`render::render_slide_png_with_theme` and every one of its many
//!   callers) is unchanged in both behavior and cost.
//!
//! **Stage names are taken, never invented.** Every stage this module emits
//! is already in [`crate::obs::STAGE_VOCABULARY`], SPEC-19's own closed
//! table; `stage_trace_uses_only_spec19_stage_names_and_allowlisted_field_keys`
//! asserts that over a real render's trace rather than by inspection. The
//! same test asserts every counter key is in
//! [`crate::obs::FIELD_KEY_ALLOWLIST`] (OBS-REQ-2's closed key set -- the
//! trace is a second consumer of the same allowlist the NDJSON log schema
//! uses, exactly as SPEC-19's stage-tree preamble says: "The closed `stage`
//! vocabulary shared by logs, error records, and traces").
//!
//! **What this slice deliberately does NOT land**, stated plainly rather
//! than implied complete (same posture `crate::obs` and `crate::bundle`
//! already hold):
//!
//! - **`raster.encode` is absent, and `raster.tile` covers both.**
//!   `xenon_raster::render`'s split between `paint_scene` (backend
//!   painting) and `encode_png` (PNG encode) is private to that crate --
//!   the one public entry point `xenon-core` may call
//!   (`render_scene_png_with_..._and_shadows`) performs paint *and* encode
//!   in a single call. So this slice records one `raster.tile` entry whose
//!   `dur_us` genuinely covers painting plus encoding, and emits no
//!   `raster.encode` entry at all, rather than fabricating a split it
//!   cannot measure. Making that boundary observable means widening
//!   `xenon-raster`'s public surface, which is its own ticket.
//! - **No per-slide fan-out.** SPEC-19's render-trace section describes
//!   "per slide {resolve_us, itemize_us, shape_us, break_us, autofit_iters,
//!   scene_nodes, raster_us, encode_us, peak_rss_delta}". The traced entry
//!   point here is `render::render_slide_by_index_traced`, i.e. exactly one
//!   slide per trace (the shape `xenon render --slide N` and the debug
//!   bundle both have); every entry carries the `slide` counter so a
//!   multi-slide trace is a later additive change, not a reshape. Of that
//!   field list, this slice measures `resolve_us`, `shape_us` (as
//!   `layout.shape`'s `dur_us`), `scene_nodes` (as `scene.build`'s `shapes`
//!   counter) and `raster_us`; `itemize_us`, `break_us`, `autofit_iters`
//!   and `peak_rss_delta` have no measurement point in this workspace's
//!   current render composition (itemization/breaking/autofit are inside
//!   `xenon-layout` calls this module does not straddle, and nothing here
//!   samples RSS at all).
//! - **No `--debug-trace` CLI flag and no API-flag surface.** OBS-REQ-6's
//!   own "With `--debug-trace` (CLI) or the API flag" wording names two
//!   entry points neither of which exists yet; this slice's only enabled
//!   caller is `crate::bundle::build_render_debug_bundle`, which turns the
//!   trace on unconditionally for the render it captures (a debug bundle is
//!   by construction the "enabled" case of the layout comment's own
//!   `stage_trace.json # render trace if enabled`).
//! - **`crate::bundle::build_verify_debug_bundle` gains nothing.** A verify
//!   bundle has no render, so its `stage_trace.json` is legitimately absent
//!   -- the same honest-absence posture `report.json` and `input/` already
//!   have there.

use std::time::Instant;

use sha2::{Digest, Sha256};

use crate::obs::{is_allowed_field_key, is_known_stage, write_json_string};

/// The `stage_trace.json` schema version, named the same way
/// [`crate::bundle::BUNDLE_FORMAT_VERSION`] names the manifest's
/// (`bundle-0.1`). SPEC-19's own layout listing gives the member's file
/// name but no version token of its own, so this follows the manifest's
/// established `<artifact>-<major>.<minor>` shape rather than inventing a
/// different convention.
pub const STAGE_TRACE_FORMAT_VERSION: &str = "stage_trace-0.1";

/// One timed pipeline phase.
///
/// `stage` is always a `&'static str` drawn from
/// [`crate::obs::STAGE_VOCABULARY`] and `counters`' keys are always
/// `&'static str`s drawn from [`crate::obs::FIELD_KEY_ALLOWLIST`] -- both
/// are `&'static` on purpose: a stage name or field key that could be
/// computed at runtime is exactly how a document-derived string would get
/// into a trace, and OBS-REQ-2 forbids that. `counters` is a `Vec`, not a
/// map: ARCH-REQ-18/DM-REQ-14 ban `HashMap` on output-affecting paths, and
/// insertion order is itself part of the serialized shape
/// [`StageTrace::structure_sha256`] pins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageEntry {
    pub stage: &'static str,
    /// 1-based slide index this phase belongs to, when the phase happens
    /// after the slide has been resolved (`None` for the package-level
    /// phases that run before any slide is selected).
    pub slide: Option<u32>,
    pub counters: Vec<(&'static str, u64)>,
    /// Wall-clock duration in microseconds. **Nondeterministic**: excluded
    /// from [`StageTrace::structure_sha256`], marked
    /// `"nondeterministic":true` in the serialized document, and never
    /// compared by anything in this workspace.
    pub dur_us: u64,
}

/// A render's collected stage timeline (OBS-REQ-6).
///
/// Construct with [`StageTrace::enabled`] to record, or
/// [`StageTrace::disabled`] for the default, non-recording path -- the
/// disabled form takes no clock readings at all, so threading a trace
/// parameter through the render composition costs an untraced caller one
/// `bool` test per phase and nothing else.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StageTrace {
    enabled: bool,
    /// Stamped onto every entry recorded from here on (see
    /// [`StageTrace::set_current_slide`]) -- "sticky" rather than
    /// per-call so a phase deep inside the pipeline does not have to be
    /// handed a slide index it has no other use for.
    current_slide: Option<u32>,
    entries: Vec<StageEntry>,
}

impl StageTrace {
    pub fn enabled() -> Self {
        StageTrace {
            enabled: true,
            current_slide: None,
            entries: Vec::new(),
        }
    }

    pub fn disabled() -> Self {
        StageTrace {
            enabled: false,
            current_slide: None,
            entries: Vec::new(),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn entries(&self) -> &[StageEntry] {
        &self.entries
    }

    /// The recorded stage names in order -- the "deterministic in
    /// structure (same stages, same order)" half of SPEC-19's render-trace
    /// rule, exposed directly so tests and callers can assert on it
    /// without reparsing the serialized form.
    pub fn stage_names(&self) -> Vec<&'static str> {
        self.entries.iter().map(|e| e.stage).collect()
    }

    /// Runs `f`, and (when enabled) records how long it took as a new
    /// [`StageEntry`] for `stage`.
    ///
    /// The closure form is deliberate: it makes "the timed region" and "the
    /// work" the same syntactic thing, so a future edit cannot leave a
    /// start/stop pair straddling code that was moved out from between
    /// them. Returns `f`'s own value untouched -- the trace never
    /// influences what the pipeline computes, only what it reports.
    pub(crate) fn time<T>(&mut self, stage: &'static str, f: impl FnOnce() -> T) -> T {
        debug_assert!(
            is_known_stage(stage),
            "xenon_core::trace: stage {stage:?} is not in SPEC-19's Stage tree \
             (crate::obs::STAGE_VOCABULARY)"
        );
        if !self.enabled {
            return f();
        }
        let started = Instant::now();
        let out = f();
        let dur_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.entries.push(StageEntry {
            stage,
            slide: self.current_slide,
            counters: Vec::new(),
            dur_us,
        });
        out
    }

    /// Attaches a content-free counter to the most recently timed entry --
    /// called right after [`StageTrace::time`] returns, so the counter can
    /// be computed from that phase's own result. A no-op when disabled (or
    /// when, impossibly, no entry has been recorded yet).
    pub(crate) fn counter(&mut self, key: &'static str, value: u64) {
        debug_assert!(
            is_allowed_field_key(key),
            "xenon_core::trace: counter key {key:?} is not in OBS-REQ-2's \
             closed field-key allowlist (crate::obs::FIELD_KEY_ALLOWLIST)"
        );
        if let Some(last) = self.entries.last_mut() {
            last.counters.push((key, value));
        }
    }

    /// Declares that every entry recorded from here on belongs to slide
    /// `slide` (1-based). Package-level phases that run before a slide is
    /// selected (`open.container`, `open.rels`) therefore keep `slide:
    /// null`, which is the honest answer for them.
    pub(crate) fn set_current_slide(&mut self, slide: u32) {
        self.current_slide = Some(slide);
    }

    /// The structural projection this trace hashes: format version, op,
    /// engine version, then each entry's stage name, slide, and counters in
    /// order -- **no** `timing` object and **no** trace id (the trace id is
    /// random per operation by OBS-REQ-4, so including it would make the
    /// digest differ on every run for reasons that have nothing to do with
    /// structure). Rendered as a compact, unambiguous byte string rather
    /// than re-serialized JSON so the digest cannot silently change when
    /// the JSON writer's cosmetics change.
    fn structure_repr(&self, op: &str, engine_version: &str) -> String {
        let mut out = String::with_capacity(64 + self.entries.len() * 48);
        out.push_str(STAGE_TRACE_FORMAT_VERSION);
        out.push('\u{1f}');
        out.push_str(op);
        out.push('\u{1f}');
        out.push_str(engine_version);
        for e in &self.entries {
            out.push('\u{1e}');
            out.push_str(e.stage);
            out.push('\u{1f}');
            match e.slide {
                Some(n) => out.push_str(&n.to_string()),
                None => out.push('-'),
            }
            for (k, v) in &e.counters {
                out.push('\u{1f}');
                out.push_str(k);
                out.push('=');
                out.push_str(&v.to_string());
            }
        }
        out
    }

    /// SHA-256 of [`StageTrace::structure_repr`], lowercase hex -- the one
    /// value in a `stage_trace.json` that is stable across runs of the same
    /// engine on the same input, and therefore the only one any tooling may
    /// gate on (SPEC-19: "timing fields are excluded from any hash").
    pub fn structure_sha256(&self, op: &str, engine_version: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.structure_repr(op, engine_version).as_bytes());
        let digest = hasher.finalize();
        let mut s = String::with_capacity(64);
        for b in digest.iter() {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }

    /// Serializes this trace as the debug bundle's `stage_trace.json`
    /// member. Key order is fixed and pinned by
    /// `stage_trace_json_key_order_is_exact` -- same "order is a fact under
    /// test" posture `crate::bundle::render_manifest_json` and
    /// `crate::obs::render_json_line` both already hold.
    pub fn to_json_string(&self, trace_id: &str, op: &str, engine_version: &str) -> String {
        let mut out = String::with_capacity(256 + self.entries.len() * 96);
        out.push('{');
        out.push_str("\"trace_version\":");
        write_json_string(&mut out, STAGE_TRACE_FORMAT_VERSION);
        out.push_str(",\"trace\":");
        write_json_string(&mut out, trace_id);
        out.push_str(",\"op\":");
        write_json_string(&mut out, op);
        out.push_str(",\"engine\":");
        write_json_string(&mut out, engine_version);
        out.push_str(",\"nondeterministic_fields\":[");
        write_json_string(&mut out, "stages[].timing.dur_us");
        out.push_str("],\"structure_sha256\":");
        write_json_string(&mut out, &self.structure_sha256(op, engine_version));
        out.push_str(",\"stages\":[");
        for (i, e) in self.entries.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"stage\":");
            write_json_string(&mut out, e.stage);
            out.push_str(",\"slide\":");
            match e.slide {
                Some(n) => out.push_str(&n.to_string()),
                None => out.push_str("null"),
            }
            out.push_str(",\"fields\":{");
            for (j, (k, v)) in e.counters.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                write_json_string(&mut out, k);
                out.push(':');
                out.push_str(&v.to_string());
            }
            out.push_str("},\"timing\":{\"dur_us\":");
            out.push_str(&e.dur_us.to_string());
            out.push_str(",\"nondeterministic\":true}}");
        }
        out.push_str("]}");
        out
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn sample() -> StageTrace {
        let mut t = StageTrace::enabled();
        t.time("open.container", || ());
        t.counter("bytes", 4096);
        t.counter("parts", 12);
        t.set_current_slide(1);
        t.time("layout.resolve", || ());
        t.counter("shapes", 3);
        t
    }

    #[test]
    fn disabled_trace_records_nothing_but_still_runs_the_work() {
        let mut t = StageTrace::disabled();
        let mut ran = 0u32;
        let out = t.time("open.container", || {
            ran += 1;
            7u32
        });
        t.counter("bytes", 1);
        assert_eq!(out, 7, "the timed closure's own value must pass through");
        assert_eq!(ran, 1, "the work must still run when tracing is off");
        assert!(t.entries().is_empty());
        assert!(!t.is_enabled());
    }

    #[test]
    fn enabled_trace_records_one_entry_per_timed_phase_in_call_order() {
        let t = sample();
        assert_eq!(t.stage_names(), vec!["open.container", "layout.resolve"]);
        assert_eq!(
            t.entries()[0].counters,
            vec![("bytes", 4096), ("parts", 12)]
        );
        assert_eq!(t.entries()[0].slide, None);
        assert_eq!(t.entries()[1].slide, Some(1));
        assert_eq!(t.entries()[1].counters, vec![("shapes", 3)]);
    }

    #[test]
    fn structure_sha256_ignores_timing_but_not_stages_or_counters() {
        let mut a = sample();
        let mut b = sample();
        // Force the one thing that is allowed to differ between two runs.
        a.entries[0].dur_us = 1;
        b.entries[0].dur_us = 999_999;
        assert_eq!(
            a.structure_sha256("render", "0.1.0"),
            b.structure_sha256("render", "0.1.0"),
            "timing must be excluded from the hash (SPEC-19: 'timing fields \
             are excluded from any hash')"
        );

        // ... and the converse: the hash must actually be sensitive to the
        // structure it claims to cover, otherwise it would be a constant
        // that proves nothing.
        let mut c = sample();
        c.entries[0].counters[0].1 = 4097;
        assert_ne!(
            a.structure_sha256("render", "0.1.0"),
            c.structure_sha256("render", "0.1.0"),
            "a counter change must change the structural digest"
        );
        let mut d = sample();
        d.entries.swap(0, 1);
        assert_ne!(
            a.structure_sha256("render", "0.1.0"),
            d.structure_sha256("render", "0.1.0"),
            "stage order must change the structural digest"
        );
        assert_ne!(
            a.structure_sha256("render", "0.1.0"),
            a.structure_sha256("verify", "0.1.0"),
            "the op must change the structural digest"
        );
    }

    #[test]
    fn structure_sha256_is_sensitive_to_the_slide_index_too() {
        // `slide` is a real structural dimension (a per-slide trace's whole
        // point), not decoration -- so it has to be inside the digest, and
        // "absent" has to differ from "present with a value".
        let a = sample();
        let mut b = sample();
        b.entries[1].slide = Some(2);
        let mut c = sample();
        c.entries[1].slide = None;
        let ha = a.structure_sha256("render", "0.1.0");
        assert_ne!(ha, b.structure_sha256("render", "0.1.0"));
        assert_ne!(ha, c.structure_sha256("render", "0.1.0"));
    }

    #[test]
    fn stage_trace_json_key_order_is_exact() {
        let mut t = sample();
        // Pin the timings so the whole document can be compared exactly;
        // in a real trace these are the two nondeterministic values.
        t.entries[0].dur_us = 91;
        t.entries[1].dur_us = 8123;
        let json = t.to_json_string("tr_8c1f22ab", "render", "0.1.0");
        let expected = format!(
            "{{\"trace_version\":\"stage_trace-0.1\",\"trace\":\"tr_8c1f22ab\",\
             \"op\":\"render\",\"engine\":\"0.1.0\",\
             \"nondeterministic_fields\":[\"stages[].timing.dur_us\"],\
             \"structure_sha256\":\"{}\",\"stages\":[\
             {{\"stage\":\"open.container\",\"slide\":null,\
             \"fields\":{{\"bytes\":4096,\"parts\":12}},\
             \"timing\":{{\"dur_us\":91,\"nondeterministic\":true}}}},\
             {{\"stage\":\"layout.resolve\",\"slide\":1,\
             \"fields\":{{\"shapes\":3}},\
             \"timing\":{{\"dur_us\":8123,\"nondeterministic\":true}}}}]}}",
            t.structure_sha256("render", "0.1.0")
        );
        assert_eq!(json, expected);
    }

    #[test]
    fn empty_trace_serializes_to_a_well_formed_document_with_no_stages() {
        let t = StageTrace::disabled();
        let json = t.to_json_string("tr_00000000", "render", "0.1.0");
        assert!(json.contains("\"stages\":[]"), "{json}");
        assert!(json.ends_with("]}"), "{json}");
    }
}
