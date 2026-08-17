//! `xenon_core::obs`: SPEC-19 (Observability, Logging, Metrics & Debug
//! Bundles) — a first, deliberately narrow slice.
//!
//! **What this slice lands**: OBS-REQ-3's structured NDJSON log schema
//! (the "v1.9 EXPANSION / Structured log schema (normative)" section's own
//! worked example: `{ts, level, trace, op, stage, fields, engine}`),
//! OBS-REQ-4's random, never-content-derived [`TraceId`], and OBS-REQ-2's
//! content-free discipline enforced two ways: (1) a closed, reviewed field-
//! key allowlist ([`FIELD_KEY_ALLOWLIST`]) plus a closed stage vocabulary
//! ([`STAGE_VOCABULARY`], SPEC-19's own "Stage tree" table) that any real
//! log call site is checked against by `crates/xenon-core/tests/
//! obs_lint.rs`'s grep-lint (OBS-REQ-2's own text: "same mechanism as
//! ARCH-REQ-17d" — a reviewed allowlist file plus a workspace source-text
//! scan, not a runtime content filter); (2) every log call in this
//! workspace is required to funnel through this module's [`log_event!`]
//! macro rather than calling `tracing::` directly — enforced structurally
//! (only `xenon-core`'s own `Cargo.toml` depends on `tracing`; every other
//! crate reaches it only via `$crate::obs::tracing` macro-hygiene
//! re-export, so a raw `tracing::info!(...)` call site outside this module
//! does not even compile from any crate that has not *also* taken a direct
//! `tracing` dependency) and textually (the same lint's own "no raw
//! `tracing::` outside this file" check, which still matters as a second
//! layer in case a future crate ever *does* gain its own direct `tracing`
//! dependency for an unrelated reason); (3) a `cfg!(debug_assertions)`
//! compile-time ceiling ([`release_level_ceiling`]) on the one real
//! `XENON_LOG`-driven entry point ([`install_from_env`]): `debug`/`trace`
//! (the v1.9 EXPANSION's "Structured log schema (normative)" section's own
//! "`debug` = off in release builds" clause, extended here to `trace` too
//! since both are strictly more verbose than the `info` stage-summary
//! level that clause's own surrounding sentence keeps unconditionally) are
//! silently downgraded to `info` in release builds, in every other build
//! profile the requested level is honored unchanged.
//!
//! **What this slice deliberately does NOT land** (scope, stated honestly
//! rather than silently implied complete):
//! - The literal `feature = "obs"` Cargo feature gate OBS-REQ-1's own
//!   parenthetical names ("Observability features are sinks the embedder
//!   or operator attaches (feature `obs`)"). This slice compiles the
//!   facility unconditionally into `xenon-core` and gates *emission*
//!   purely at runtime (no subscriber installed => `tracing`'s own global
//!   no-op dispatcher makes every `log_event!` call a few cheap atomic
//!   loads, no allocation, no I/O — "nothing when idle" in spirit, but not
//!   the literal Cargo-feature reading). A real Cargo feature flag would
//!   need every future call site gated too; tracked here as open, not
//!   implemented.
//! - Only one real call site exists so far: `xenon-cli`'s `render` command
//!   (`crates/xenon-cli/src/main.rs`), emitting one `info`-level
//!   `op:"render", stage:"api.dispatch"` line per invocation with `dur_us`/
//!   `code` fields. SPEC-19's own "Stage tree" table has no row for "a CLI
//!   command as a whole" (every row is a library-internal phase:
//!   `open.*`/`layout.*`/`raster.*`/... ); `api.dispatch` ("argument
//!   grammar; id resolution; lifecycle CAS") is the closest existing entry
//!   to "a top-level operation was dispatched and completed", so this slice
//!   uses it — a documented interpretive choice, not a registry-disciplined
//!   reading, same honesty posture `docs/PROGRESS.md`'s own flags (h)-(m)
//!   established for genuine spec silences.
//! - Metrics (OBS-REQ-5), render trace (OBS-REQ-6), debug bundles
//!   (OBS-REQ-7/8), and the entire hosted-service surface (OBS-REQ-9 and
//!   the v1.9 EXPANSION's metrics-catalog/dashboards/alert-runbook
//!   sections) are all out of scope for this slice — SPEC-19 is a large
//!   spec; this is its first vertical sliver (structured logging only).

use std::fmt;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

// Re-exported so `log_event!` can expand to `$crate::obs::tracing::event!`
// from *any* invoking crate's macro-hygiene context, without that crate
// needing `tracing` as its own direct Cargo dependency (see this module's
// own doc comment, and `crates/xenon-core/tests/obs_lint.rs`, which turns
// the "only xenon-core has this dependency" property into an enforced
// check). Callers should not reach into this path directly; it exists for
// the macro's own expansion.
#[doc(hidden)]
pub use tracing;

/// The engine's public log level, `tracing::Level` re-exported directly
/// (OBS-REQ-3: "levels error/warn/info/debug/trace" — `tracing::Level`'s
/// five variants are already exactly this set, so no separate mirror enum
/// is introduced).
pub use tracing::Level;

/// OBS-REQ-4: a random, per-top-level-operation identifier, "the join key
/// for support without content" — never derived from deck bytes, text, or
/// any other document content. Rendered as `"tr_"` + 8 lowercase hex
/// characters (SPEC-19's own worked examples: `"tr_8c1f22ab"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceId(String);

impl TraceId {
    /// Generates a new trace id. The entropy sources (wall-clock
    /// nanoseconds, a process-local monotonically increasing counter, and
    /// a stack address, which varies per call under ASLR/stack growth) are
    /// all ambient-environment values, never document-derived — satisfying
    /// OBS-REQ-4's "never content-derived" requirement without needing a
    /// cryptographic RNG crate. This is a uniqueness/non-content-derivation
    /// property, not a claim of cryptographic unpredictability (no security
    /// property depends on trace ids being unguessable — see OBS-REQ-4's
    /// own framing, "the join key for support", not an auth token).
    pub fn new_random() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = wall_clock_now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let stack_addr = &counter as *const u64 as usize as u64;

        let mut hasher = Sha256::new();
        hasher.update(nanos.to_le_bytes());
        hasher.update(counter.to_le_bytes());
        hasher.update(stack_addr.to_le_bytes());
        let digest = hasher.finalize();

        let mut hex = String::with_capacity(11);
        hex.push_str("tr_");
        for byte in &digest[..4] {
            hex.push_str(&format!("{byte:02x}"));
        }
        TraceId(hex)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TraceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The one sanctioned `SystemTime::now()` call site in this crate.
/// `clippy.toml`'s `disallowed-methods` bans it workspace-wide (ARCH-REQ-11:
/// "no wall clock in engine crates" -- the concern is ambient time reaching
/// a *deterministic output* path, e.g. render/serialize bytes). Logging is
/// explicitly the one place SPEC-19 requires real wall-clock time: OBS-REQ-3
/// says logging "runs on a side channel fed by value snapshots, never
/// interleaved with computation", and the v1.9 EXPANSION's render-trace
/// section says timing fields are "excluded from any hash" -- i.e. this is
/// the documented exception, not an accidental violation. Centralized to
/// one function (rather than an `#[allow(...)]` scattered at each call
/// site) so the whole exception is one grep away, same "visible,
/// greppable opt-out" discipline this workspace's own root `Cargo.toml`
/// already established for `unwrap_used`/`expect_used` in tests.
#[allow(clippy::disallowed_methods)]
fn wall_clock_now() -> SystemTime {
    SystemTime::now()
}

/// Validates a lowercase-hex string of an exact length (SHA-256
/// fingerprints: 64; ObjectId's canonical rendering, SPEC-01 §4.2: 32).
fn is_lowercase_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// OBS-REQ-2's "SHA-256 fingerprints" allowlist entry: validates (in debug
/// builds; see this module's own top doc comment on what is and is not
/// enforced at runtime in release) that `hash` is a 64-lowercase-hex
/// string before it may flow into a [`log_event!`] field, then returns it
/// unchanged for use as that field's value.
pub fn sha256_hex(hash: &str) -> &str {
    debug_assert!(
        is_lowercase_hex(hash, 64),
        "xenon_core::obs::sha256_hex: expected 64 lowercase hex chars, got {hash:?}"
    );
    hash
}

/// OBS-REQ-2's "ObjectIds" allowlist entry: validates (debug builds) that
/// `id` is a 32-lowercase-hex string (`ObjectId::to_hex`'s own canonical
/// rendering) before it may flow into a [`log_event!`] field.
pub fn object_id_hex(id: &str) -> &str {
    debug_assert!(
        is_lowercase_hex(id, 32),
        "xenon_core::obs::object_id_hex: expected 32 lowercase hex chars, got {id:?}"
    );
    id
}

/// OBS-REQ-2's closed field-key allowlist ("the OBS-REQ-2 grep-lint
/// enforces the closed key set" — v1.9 EXPANSION, "Structured log schema
/// (normative)"). This is the "allowlist file, reviewed" ARCH-REQ-17d-style
/// mechanism OBS-REQ-2 itself cites; `crates/xenon-core/tests/obs_lint.rs`
/// is the enforcement. Additive-only: growing this list is a reviewable
/// diff, same discipline the Stage tree table's own "adding a stage is
/// additive" note establishes for [`STAGE_VOCABULARY`].
pub const FIELD_KEY_ALLOWLIST: &[&str] = &[
    "dur_us",
    "dur_ms",
    "code",
    "count",
    "counts",
    "bytes",
    "parts",
    "size",
    "sizes",
    "slide",
    "shapes",
    "iters",
    "cache_hits",
    "glyphs",
    "part_role",
    "input_sha256",
    "object_id",
];

pub fn is_allowed_field_key(key: &str) -> bool {
    FIELD_KEY_ALLOWLIST.contains(&key)
}

/// SPEC-19's "Stage tree (complete enumeration)" table, transcribed as the
/// closed `stage` vocabulary. "Adding a stage is additive... renaming is
/// 0.x-forbidden" (the table's own text) — this list is the full table,
/// not just the one stage this slice's own real call site uses, so the
/// vocabulary check does not need touching again the moment the next stage
/// gets a real call site.
pub const STAGE_VOCABULARY: &[&str] = &[
    "api.validate",
    "api.resolve",
    "api.dispatch",
    "open.container",
    "open.content_types",
    "open.rels",
    "open.parse_part",
    "open.fontset",
    "layout.resolve",
    "layout.itemize",
    "layout.shape",
    "layout.break",
    "layout.autofit",
    "layout.geom",
    "scene.build",
    "raster.tile",
    "raster.encode",
    "verify.semantic",
    "verify.geometry",
    "verify.perceptual",
    "verify.assemble",
    "timeline.compile",
    "mutate.txn",
    "serialize.emit",
    "serialize.zip",
    "serialize.loss",
];

pub fn is_known_stage(stage: &str) -> bool {
    STAGE_VOCABULARY.contains(&stage)
}

/// The engine's own logging entry point (OBS-REQ-3). Every argument after
/// `stage` is a `key = value` pair; `key` must be a bare identifier (so
/// `crates/xenon-core/tests/obs_lint.rs` can extract it textually) drawn
/// from [`FIELD_KEY_ALLOWLIST`] — the lint enforces this over real call
/// sites, this macro does not check it itself (macro-time enforcement
/// would need a proc-macro; SPEC-19's own text asks for "a grep-lint",
/// which is what the test does).
///
/// Expands to `$crate::obs::tracing::event!` — see this module's own top
/// doc comment for why the path goes through the `tracing` re-export
/// rather than a bare `tracing::event!` path.
#[macro_export]
macro_rules! log_event {
    ($level:expr, $trace:expr, $op:expr, $stage:expr $(, $key:ident = $val:expr)* $(,)?) => {{
        $crate::obs::tracing::event!(
            $level,
            trace = $trace.as_str(),
            op = $op,
            stage = $stage,
            $( $key = $val, )*
        );
    }};
}

#[derive(Debug, Clone)]
enum JsonScalar {
    U64(u64),
    I64(i64),
    Bool(bool),
    Str(String),
}

/// Collects one event's fields: `trace`/`op`/`stage` are pulled out into
/// their own top-level schema slots, everything else lands in `fields` in
/// call-site (== `tracing` field-declaration) order.
#[derive(Debug, Default)]
struct JsonVisitor {
    trace: Option<String>,
    op: Option<String>,
    stage: Option<String>,
    fields: Vec<(String, JsonScalar)>,
}

impl JsonVisitor {
    /// Reserved-key dispatch: `trace`/`op`/`stage` overwrite their own
    /// slot (last write wins) rather than being appended to `fields` --
    /// exercised directly (not just through the macro) by
    /// `visitor_reserved_key_second_write_overwrites_the_first`, the
    /// "check overwriting, not just filling an absent value" case this
    /// project's own standing test-discipline rule calls for.
    fn push(&mut self, name: &str, value: JsonScalar) {
        let as_string = || match &value {
            JsonScalar::Str(s) => s.clone(),
            JsonScalar::U64(n) => n.to_string(),
            JsonScalar::I64(n) => n.to_string(),
            JsonScalar::Bool(b) => b.to_string(),
        };
        match name {
            "trace" => self.trace = Some(as_string()),
            "op" => self.op = Some(as_string()),
            "stage" => self.stage = Some(as_string()),
            other => self.fields.push((other.to_string(), value)),
        }
    }
}

impl tracing::field::Visit for JsonVisitor {
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.push(field.name(), JsonScalar::U64(value));
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.push(field.name(), JsonScalar::I64(value));
    }

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.push(field.name(), JsonScalar::Bool(value));
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.push(field.name(), JsonScalar::Str(value.to_string()));
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
        // `log_event!`'s own sanctioned call sites only ever pass
        // u64/&str-typed values (see the macro's own doc comment), which
        // `tracing` always dispatches to `record_u64`/`record_str` above,
        // never here. This arm firing at all is itself evidence a call
        // site bypassed the typed helpers (e.g. passed a `f64` or a
        // `Debug`-only type) -- captured, not dropped silently, so
        // `red_fixture_debug_fallback_is_reachable_only_from_bypassing_call_sites`
        // can prove the path exists and is exercised, without any real
        // sanctioned call site ever reaching it.
        self.push(field.name(), JsonScalar::Str(format!("{value:?}")));
    }
}

fn level_name(level: tracing::Level) -> &'static str {
    match level {
        tracing::Level::ERROR => "error",
        tracing::Level::WARN => "warn",
        tracing::Level::INFO => "info",
        tracing::Level::DEBUG => "debug",
        tracing::Level::TRACE => "trace",
    }
}

/// Minimal JSON-string escaper. Every value this module ever actually
/// feeds it (trace ids, static enum-shaped op/stage names, validated
/// hex fingerprints/ids) is already escape-free by construction; this
/// still escapes generically (rather than assuming that) so the one path
/// that is NOT construction-safe -- [`JsonVisitor::record_debug`]'s
/// deliberately-unreachable-from-sanctioned-code fallback -- can never
/// itself produce invalid JSON even if it is ever (mis-)reached.
///
/// `pub(crate)` (not private): `crate::bundle`'s own hand-rolled
/// `manifest.json` writer (SPEC-19 OBS-REQ-7) reuses this exact escaper
/// rather than re-deriving a second copy of the same "how does this
/// module emit a JSON string" logic -- one escaper, two closed JSON
/// shapes (the NDJSON log schema and the bundle manifest schema).
pub(crate) fn write_json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Howard Hinnant's `civil_from_days` (<http://howardhinnant.github.io/date_algorithms.html>,
/// public domain): days since the Unix epoch -> proleptic-Gregorian
/// `(year, month, day)`. Used only to format the log schema's own `ts`
/// field (never a determinism-relevant value -- OBS-REQ-3's own text notes
/// timing/wall-clock fields are outside the deterministic path).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// Formats a [`SystemTime`] as `"YYYY-MM-DDTHH:MM:SS.mmmZ"` (millisecond
/// precision, always UTC -- matches SPEC-19's own worked NDJSON examples).
fn format_timestamp(t: SystemTime) -> String {
    let dur = t.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    let secs = dur.as_secs();
    let millis = dur.subsec_millis();
    let (y, mo, d) = civil_from_days((secs / 86_400) as i64);
    let rem = secs % 86_400;
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{millis:03}Z")
}

fn render_json_line(
    level: tracing::Level,
    visitor: &JsonVisitor,
    engine_version: &str,
    now: SystemTime,
) -> String {
    let mut out = String::with_capacity(160);
    out.push('{');
    out.push_str("\"ts\":");
    write_json_string(&mut out, &format_timestamp(now));
    out.push_str(",\"level\":");
    write_json_string(&mut out, level_name(level));
    out.push_str(",\"trace\":");
    write_json_string(&mut out, visitor.trace.as_deref().unwrap_or(""));
    out.push_str(",\"op\":");
    write_json_string(&mut out, visitor.op.as_deref().unwrap_or(""));
    out.push_str(",\"stage\":");
    write_json_string(&mut out, visitor.stage.as_deref().unwrap_or(""));
    out.push_str(",\"fields\":{");
    for (i, (k, v)) in visitor.fields.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_json_string(&mut out, k);
        out.push(':');
        match v {
            JsonScalar::U64(n) => out.push_str(&n.to_string()),
            JsonScalar::I64(n) => out.push_str(&n.to_string()),
            JsonScalar::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            JsonScalar::Str(s) => write_json_string(&mut out, s),
        }
    }
    out.push('}');
    out.push_str(",\"engine\":");
    write_json_string(&mut out, engine_version);
    out.push('}');
    out
}

/// A `tracing::Subscriber` that renders every event as one OBS-REQ-3 NDJSON
/// line, written to `sink`. Spans are accepted (required by the trait) but
/// not yet given any real semantics -- this slice's own call sites never
/// open a span, only emit bare events via [`log_event!`].
pub struct JsonLineSubscriber<W: Write + Send + 'static> {
    sink: Mutex<W>,
    engine_version: &'static str,
    max_level: tracing::Level,
}

impl<W: Write + Send + 'static> JsonLineSubscriber<W> {
    pub fn new(sink: W, engine_version: &'static str, max_level: tracing::Level) -> Self {
        JsonLineSubscriber {
            sink: Mutex::new(sink),
            engine_version,
            max_level,
        }
    }
}

impl<W: Write + Send + 'static> tracing::Subscriber for JsonLineSubscriber<W> {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.level() <= &self.max_level
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut visitor = JsonVisitor::default();
        event.record(&mut visitor);
        let line = render_json_line(
            *event.metadata().level(),
            &visitor,
            self.engine_version,
            wall_clock_now(),
        );
        if let Ok(mut sink) = self.sink.lock() {
            let _ = writeln!(sink, "{line}");
        }
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

/// CLI-REQ-9 / OBS-REQ-3's "`XENON_LOG` filters by target/level" -- this
/// slice implements only the bare global-level subset (`error`/`warn`/
/// `info`/`debug`/`trace`), not target-scoped filtering
/// (`xenon_core=debug,xenon_layout=warn`-style directives); an unrecognized
/// value (including empty/unset) means "no subscriber installed" (fully
/// idle, per OBS-REQ-1).
pub fn parse_xenon_log_level(raw: &str) -> Option<tracing::Level> {
    match raw.trim() {
        "error" => Some(tracing::Level::ERROR),
        "warn" => Some(tracing::Level::WARN),
        "info" => Some(tracing::Level::INFO),
        "debug" => Some(tracing::Level::DEBUG),
        "trace" => Some(tracing::Level::TRACE),
        _ => None,
    }
}

/// Caps `level` at [`Level::INFO`] when `is_release` is true, otherwise
/// returns it unchanged. `error`/`warn`/`info` are never touched by either
/// branch -- SPEC-19's own "debug = off in release builds" clause (v1.9
/// EXPANSION, "Structured log schema (normative)") names only `debug`, but
/// its surrounding sentence keeps `info` as the coarsest level unconditionally
/// and `trace` is strictly more verbose than `debug`, so both `debug` and
/// `trace` are downgraded here. Parameterized on a plain `bool` (rather
/// than reading `cfg!(debug_assertions)` internally) so both directions of
/// the ceiling are exercised by an ordinary `cargo test` run regardless of
/// which profile that run itself happens to be compiled under --
/// [`release_level_ceiling`] is the one real call site that supplies the
/// crate's own actual build profile.
fn cap_level_for_profile(level: tracing::Level, is_release: bool) -> tracing::Level {
    if is_release {
        level.min(tracing::Level::INFO)
    } else {
        level
    }
}

/// The real compile-time ceiling: caps `level` using this crate's own
/// actual build profile via `cfg!(debug_assertions)` -- a compile-time
/// constant the compiler folds, so the untaken branch (and the `debug`/
/// `trace` detail it would have let through) is not merely skipped at
/// runtime but dead-code-eliminated from a release build's generated code,
/// same "cfg!(debug_assertions) ... ceiling" this module's own top doc
/// comment names as the mechanism. The one and only call site is
/// [`install_from_env`]; SPEC-19's "debug = off in release builds" clause
/// is stated for the `XENON_LOG`-driven sink specifically, not for every
/// possible future subscriber construction (e.g. `crate::bundle`'s own
/// always-`Level::TRACE` debug-bundle capture is a deliberately different,
/// unconditional design -- it exists to capture whatever the one real
/// `log_event!` call site inside it emits, not to honor an operator's
/// `XENON_LOG` request).
#[allow(clippy::let_and_return)]
fn release_level_ceiling(level: tracing::Level) -> tracing::Level {
    let is_release = !cfg!(debug_assertions);
    cap_level_for_profile(level, is_release)
}

/// Installs a [`JsonLineSubscriber`] writing to stderr for the current
/// thread, for as long as the returned guard lives, if and only if
/// `XENON_LOG` is set to a recognized level name. Returns `None` (installs
/// nothing) when the variable is absent or unrecognized -- the OBS-REQ-1
/// default-off posture: a CLI invocation that never sets `XENON_LOG` never
/// touches `tracing`'s dispatch machinery beyond the one cheap env lookup.
/// The installed subscriber's effective level is capped by
/// [`release_level_ceiling`]: a release build asking for `debug`/`trace`
/// silently gets `info` instead (SPEC-19's own "debug = off in release
/// builds" clause) rather than being treated as unrecognized -- the
/// operator's `XENON_LOG=trace` still installs a working sink, just not
/// the release build's now-absent verbose detail.
pub fn install_from_env(engine_version: &'static str) -> Option<tracing::subscriber::DefaultGuard> {
    let raw = std::env::var("XENON_LOG").ok()?;
    let level = parse_xenon_log_level(&raw)?;
    let level = release_level_ceiling(level);
    let subscriber = JsonLineSubscriber::new(std::io::stderr(), engine_version, level);
    Some(tracing::subscriber::set_default(subscriber))
}

/// Runs `f` with `subscriber` installed as the thread-local default for
/// exactly the duration of the call, restoring whatever was previously
/// installed (if anything -- e.g. [`install_from_env`]'s own process-wide
/// guard) afterward. The one sanctioned way for another module in this
/// crate to get a *scoped* subscriber without itself becoming a second
/// chokepoint: `crate::bundle`'s debug-bundle builder (SPEC-19 OBS-REQ-7)
/// needs to capture exactly one operation's own log lines independent of
/// whatever `XENON_LOG` happens to be set to, and reaching the underlying
/// dispatch API directly from outside this file would itself be a
/// violation of `crates/xenon-core/tests/obs_lint.rs`'s "no raw dispatch
/// calls outside this file" check, which has no carve-out for "well, it's
/// still inside `xenon-core`".
pub fn with_scoped_subscriber<W, R>(subscriber: JsonLineSubscriber<W>, f: impl FnOnce() -> R) -> R
where
    W: Write + Send + 'static,
{
    tracing::subscriber::with_default(subscriber, f)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use std::sync::Arc;

    #[derive(Clone, Default)]
    struct SharedBuf(Arc<Mutex<Vec<u8>>>);

    impl Write for SharedBuf {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl SharedBuf {
        fn contents(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    // ---- TraceId ----

    #[test]
    fn trace_id_has_the_documented_shape() {
        let id = TraceId::new_random();
        assert!(id.as_str().starts_with("tr_"), "{}", id.as_str());
        let hex = &id.as_str()[3..];
        assert_eq!(hex.len(), 8, "{}", id.as_str());
        assert!(
            hex.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "{}",
            id.as_str()
        );
    }

    #[test]
    fn trace_id_two_calls_are_not_the_same_value() {
        // Not a proof of cryptographic randomness (see new_random's own doc
        // comment) -- a real, execution-based check that back-to-back calls
        // do not collide in the overwhelmingly common case, which a
        // content-derived (as opposed to ambient-entropy-derived) id
        // generator would fail whenever called twice for the same input.
        let ids: Vec<TraceId> = (0..64).map(|_| TraceId::new_random()).collect();
        for i in 0..ids.len() {
            for j in (i + 1)..ids.len() {
                assert_ne!(ids[i], ids[j], "collision at {i}/{j}");
            }
        }
    }

    // ---- hex validators ----

    #[test]
    fn is_lowercase_hex_checks_exact_length_and_charset() {
        assert!(is_lowercase_hex(&"a".repeat(64), 64));
        assert!(!is_lowercase_hex(&"a".repeat(63), 64), "too short");
        assert!(!is_lowercase_hex(&"a".repeat(65), 64), "too long");
        assert!(!is_lowercase_hex(&"A".repeat(64), 64), "uppercase rejected");
        assert!(
            !is_lowercase_hex(&format!("{}g", "a".repeat(63)), 64),
            "non-hex char rejected"
        );
        assert!(is_lowercase_hex(&"0".repeat(32), 32));
    }

    // ---- stage/field vocabularies ----

    #[test]
    fn stage_vocabulary_matches_the_spec19_table_count() {
        // SPEC-19's own "Stage tree (complete enumeration)" table has 26
        // leaf stage names (api.*: 3, open.*: 5, layout.*: 6, scene.build:
        // 1, raster.*: 2, verify.*: 4, timeline.compile: 1, mutate.txn: 1,
        // serialize.*: 3 -- 3+5+6+1+2+4+1+1+3 = 26). A count check (not
        // just "contains the ones I use") catches an accidental drop or
        // duplicate when the list is next edited.
        assert_eq!(STAGE_VOCABULARY.len(), 26);
        assert!(is_known_stage("api.dispatch"));
        assert!(is_known_stage("layout.autofit"));
        assert!(is_known_stage("serialize.loss"));
        assert!(!is_known_stage("api.dispatchx"));
        assert!(!is_known_stage(""));
    }

    #[test]
    fn field_key_allowlist_rejects_content_shaped_names() {
        assert!(is_allowed_field_key("dur_us"));
        assert!(is_allowed_field_key("code"));
        for poison in ["text", "content", "run_text", "raw_xml", "filename"] {
            assert!(
                !is_allowed_field_key(poison),
                "{poison} must not be allowed"
            );
        }
    }

    // ---- JsonVisitor: order + overwrite ----

    #[test]
    fn visitor_preserves_call_site_field_order_both_ways() {
        let mut v1 = JsonVisitor::default();
        v1.push("count", JsonScalar::U64(1));
        v1.push("dur_us", JsonScalar::U64(2));
        let line1 = render_json_line(tracing::Level::INFO, &v1, "0.1.0", UNIX_EPOCH);

        let mut v2 = JsonVisitor::default();
        v2.push("dur_us", JsonScalar::U64(2));
        v2.push("count", JsonScalar::U64(1));
        let line2 = render_json_line(tracing::Level::INFO, &v2, "0.1.0", UNIX_EPOCH);

        assert!(line1.contains("\"fields\":{\"count\":1,\"dur_us\":2}"));
        assert!(line2.contains("\"fields\":{\"dur_us\":2,\"count\":1}"));
        assert_ne!(
            line1, line2,
            "field order must be observable in the output, not normalized away"
        );
    }

    #[test]
    fn visitor_reserved_key_second_write_overwrites_the_first() {
        // The "overwriting an already-populated value, not just filling an
        // absent one" case this project's own standing test discipline
        // calls for: a second write to a reserved slot must replace the
        // first, not be silently ignored or appended alongside it.
        let mut v = JsonVisitor::default();
        v.push("trace", JsonScalar::Str("tr_first0".to_string()));
        assert_eq!(v.trace.as_deref(), Some("tr_first0"));
        v.push("trace", JsonScalar::Str("tr_second1".to_string()));
        assert_eq!(
            v.trace.as_deref(),
            Some("tr_second1"),
            "second write must overwrite, not be dropped or appended"
        );
        assert!(
            v.fields.is_empty(),
            "reserved keys must never land in fields"
        );
    }

    // ---- timestamp formatting ----

    #[test]
    fn civil_from_days_matches_known_reference_dates() {
        // Cross-checked independently via PowerShell `[DateTimeOffset]`
        // arithmetic (not derived from this function itself).
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(1), (1970, 1, 2));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(11017), (2000, 3, 1));
        assert_eq!(civil_from_days(20670), (2026, 8, 5));
        assert_eq!(civil_from_days(19782), (2024, 2, 29));
        assert_eq!(civil_from_days(-25567), (1900, 1, 1));
        assert_eq!(civil_from_days(47846), (2100, 12, 31));
    }

    #[test]
    fn format_timestamp_matches_a_known_instant() {
        // 2026-08-05T16:46:33.204Z, independently cross-checked via
        // PowerShell's `[DateTimeOffset]::new(...).ToUnixTimeMilliseconds()`.
        let t = UNIX_EPOCH + Duration::from_millis(1_785_948_393_204);
        assert_eq!(format_timestamp(t), "2026-08-05T16:46:33.204Z");
    }

    #[test]
    fn format_timestamp_handles_the_epoch_exactly() {
        assert_eq!(format_timestamp(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
    }

    // ---- JSON schema shape (order/structure, not just presence) ----

    #[test]
    fn render_json_line_key_order_matches_the_spec19_schema() {
        let mut v = JsonVisitor::default();
        v.push("trace", JsonScalar::Str("tr_deadbeef".to_string()));
        v.push("op", JsonScalar::Str("render".to_string()));
        v.push("stage", JsonScalar::Str("api.dispatch".to_string()));
        v.push("dur_us", JsonScalar::U64(842));
        let line = render_json_line(tracing::Level::INFO, &v, "0.1.0", UNIX_EPOCH);

        // Exact full-string equality, not `.contains()` fragments: proves
        // the *entire* key order (ts, level, trace, op, stage, fields,
        // engine -- SPEC-19's own worked NDJSON example order), not merely
        // that each key is present somewhere.
        assert_eq!(
            line,
            "{\"ts\":\"1970-01-01T00:00:00.000Z\",\"level\":\"info\",\"trace\":\"tr_deadbeef\",\
             \"op\":\"render\",\"stage\":\"api.dispatch\",\"fields\":{\"dur_us\":842},\
             \"engine\":\"0.1.0\"}"
        );
    }

    #[test]
    fn render_json_line_empty_fields_object_has_no_trailing_comma() {
        let v = JsonVisitor::default();
        let line = render_json_line(tracing::Level::WARN, &v, "0.1.0", UNIX_EPOCH);
        assert!(line.contains("\"fields\":{},"), "{line}");
    }

    #[test]
    fn write_json_string_escapes_control_and_quote_characters() {
        let mut out = String::new();
        write_json_string(&mut out, "a\"b\\c\nd\te");
        assert_eq!(out, "\"a\\\"b\\\\c\\nd\\te\"");
    }

    // ---- end-to-end through the real tracing dispatch ----

    #[test]
    fn json_line_subscriber_emits_one_line_per_event_via_log_event_macro() {
        let buf = SharedBuf::default();
        let guard = tracing::subscriber::set_default(JsonLineSubscriber::new(
            buf.clone(),
            "0.1.0",
            tracing::Level::INFO,
        ));
        let trace = TraceId::new_random();
        crate::log_event!(
            Level::INFO,
            &trace,
            "render",
            "api.dispatch",
            dur_us = 5u64,
            code = 0u64
        );
        drop(guard);

        let out = buf.contents();
        assert_eq!(out.lines().count(), 1, "{out:?}");
        assert!(out.contains(&format!("\"trace\":\"{}\"", trace.as_str())));
        assert!(out.contains("\"op\":\"render\""));
        assert!(out.contains("\"stage\":\"api.dispatch\""));
        assert!(out.contains("\"dur_us\":5"));
        assert!(out.contains("\"code\":0"));
    }

    #[test]
    fn json_line_subscriber_level_filter_drops_events_below_threshold() {
        let buf = SharedBuf::default();
        let guard = tracing::subscriber::set_default(JsonLineSubscriber::new(
            buf.clone(),
            "0.1.0",
            tracing::Level::WARN,
        ));
        let trace = TraceId::new_random();
        // INFO is below (less severe / more verbose than) a WARN
        // threshold: must be dropped.
        crate::log_event!(Level::INFO, &trace, "render", "api.dispatch", dur_us = 1u64);
        // ERROR is at/above the threshold: must come through.
        crate::log_event!(Level::ERROR, &trace, "render", "api.dispatch", code = 2u64);
        drop(guard);

        let out = buf.contents();
        assert_eq!(
            out.lines().count(),
            1,
            "expected only the ERROR line: {out:?}"
        );
        assert!(out.contains("\"level\":\"error\""));
        assert!(!out.contains("\"level\":\"info\""));
    }

    // ---- XENON_LOG parsing ----

    #[test]
    fn parse_xenon_log_level_covers_every_documented_name_and_rejects_junk() {
        assert_eq!(parse_xenon_log_level("error"), Some(tracing::Level::ERROR));
        assert_eq!(parse_xenon_log_level("warn"), Some(tracing::Level::WARN));
        assert_eq!(parse_xenon_log_level("info"), Some(tracing::Level::INFO));
        assert_eq!(parse_xenon_log_level("debug"), Some(tracing::Level::DEBUG));
        assert_eq!(parse_xenon_log_level("trace"), Some(tracing::Level::TRACE));
        assert_eq!(parse_xenon_log_level(""), None);
        assert_eq!(parse_xenon_log_level("off"), None);
        assert_eq!(parse_xenon_log_level("VERBOSE"), None);
        assert_eq!(parse_xenon_log_level("xenon_core=debug"), None);
    }

    // ---- release-build debug/trace ceiling ----

    #[test]
    fn cap_level_for_profile_leaves_every_level_untouched_when_not_release() {
        for level in [
            tracing::Level::ERROR,
            tracing::Level::WARN,
            tracing::Level::INFO,
            tracing::Level::DEBUG,
            tracing::Level::TRACE,
        ] {
            assert_eq!(cap_level_for_profile(level, false), level);
        }
    }

    #[test]
    fn cap_level_for_profile_downgrades_only_debug_and_trace_when_release() {
        // error/warn/info: SPEC-19's own coarser levels, kept unconditionally
        // -- unchanged even under the release ceiling.
        assert_eq!(
            cap_level_for_profile(tracing::Level::ERROR, true),
            tracing::Level::ERROR
        );
        assert_eq!(
            cap_level_for_profile(tracing::Level::WARN, true),
            tracing::Level::WARN
        );
        assert_eq!(
            cap_level_for_profile(tracing::Level::INFO, true),
            tracing::Level::INFO
        );
        // debug/trace: downgraded to info -- the actual "detail stripped
        // from release builds" property, not merely "still compiles".
        assert_eq!(
            cap_level_for_profile(tracing::Level::DEBUG, true),
            tracing::Level::INFO
        );
        assert_eq!(
            cap_level_for_profile(tracing::Level::TRACE, true),
            tracing::Level::INFO
        );
    }

    // The pair below exercises the *real* compile-time call site
    // (`release_level_ceiling`, which reads this crate's own actual
    // `cfg!(debug_assertions)` rather than a test-supplied bool) -- proving
    // the wiring itself, not just the pure helper above. Exactly one of
    // this pair compiles and runs for any given `cargo test` invocation
    // (`cargo test` = the first; `cargo test --release` = the second),
    // which is why both exist rather than one guessing the other's result.

    #[cfg(debug_assertions)]
    #[test]
    fn release_level_ceiling_is_the_identity_in_a_debug_assertions_build() {
        assert_eq!(
            release_level_ceiling(tracing::Level::TRACE),
            tracing::Level::TRACE,
            "this test only runs in a debug_assertions build; trace must pass through unmodified"
        );
        assert_eq!(
            release_level_ceiling(tracing::Level::DEBUG),
            tracing::Level::DEBUG
        );
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn release_level_ceiling_downgrades_to_info_in_a_release_build() {
        assert_eq!(
            release_level_ceiling(tracing::Level::TRACE),
            tracing::Level::INFO,
            "this test only runs in a release (non-debug_assertions) build; \
             trace must be downgraded to info"
        );
        assert_eq!(
            release_level_ceiling(tracing::Level::DEBUG),
            tracing::Level::INFO
        );
        // Still not touching the coarser levels even in a release build.
        assert_eq!(
            release_level_ceiling(tracing::Level::WARN),
            tracing::Level::WARN
        );
    }

    // End-to-end through the real `JsonLineSubscriber`, proving the ceiling
    // actually changes what a real subscriber emits -- not just what the
    // pure level-arithmetic functions above return in isolation. Same
    // per-profile pairing as the two tests immediately above.

    #[cfg(debug_assertions)]
    #[test]
    fn subscriber_built_with_the_release_ceiling_still_emits_debug_in_a_debug_build() {
        let buf = SharedBuf::default();
        let guard = tracing::subscriber::set_default(JsonLineSubscriber::new(
            buf.clone(),
            "0.1.0",
            release_level_ceiling(tracing::Level::DEBUG),
        ));
        let trace = TraceId::new_random();
        crate::log_event!(Level::DEBUG, &trace, "render", "api.dispatch", dur_us = 1u64);
        drop(guard);

        let out = buf.contents();
        assert_eq!(out.lines().count(), 1, "expected the DEBUG line: {out:?}");
        assert!(out.contains("\"level\":\"debug\""));
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn subscriber_built_with_the_release_ceiling_drops_debug_in_a_release_build() {
        let buf = SharedBuf::default();
        let guard = tracing::subscriber::set_default(JsonLineSubscriber::new(
            buf.clone(),
            "0.1.0",
            release_level_ceiling(tracing::Level::DEBUG),
        ));
        let trace = TraceId::new_random();
        // Requested DEBUG, but a release build's ceiling caps the
        // subscriber at INFO -- this must be silently dropped, not
        // emitted, proving the detail is genuinely absent, not just
        // unread.
        crate::log_event!(Level::DEBUG, &trace, "render", "api.dispatch", dur_us = 1u64);
        // INFO (the coarser level SPEC-19 keeps unconditionally) must
        // still come through.
        crate::log_event!(Level::INFO, &trace, "render", "api.dispatch", code = 0u64);
        drop(guard);

        let out = buf.contents();
        assert_eq!(
            out.lines().count(),
            1,
            "expected only the INFO line, DEBUG must be absent: {out:?}"
        );
        assert!(out.contains("\"level\":\"info\""));
        assert!(!out.contains("\"level\":\"debug\""));
    }
}
