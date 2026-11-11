//! xenon-cli: thin scriptable wrapper over xenon-core (SPEC-11).
//! CLI-INV-1: no capability of its own. CLI-INV-2: --json output byte-deterministic.
//!
//! **First real command** (landed the forty-third run, see
//! `docs/PROGRESS.md` for status): `xenon render FILE [--slide N | --all]
//! [--scale S] -o OUT.png|OUTDIR` -- a thin arg-parsing + exit-code
//! wrapper over [`xenon_core::render::render_slide_by_index`]/
//! [`xenon_core::render::render_all_slides`], themselves composing
//! [`xenon_core::render::render_slide_png_with_theme`] (the CLI-current
//! "richest render entry point", see that function's own doc comment).
//! **`--all` batch mode landed the forty-fifth run**: SPEC-11's own
//! citation (`xenon render FILE [--slide N | --all] [--scale S |
//! --thumb-edge PX] -o PATH_OR_DIR`) names the exact batch semantics this
//! implements -- `-o` names an output *directory* in this mode, every
//! slide-typed part renders to `slideNNN.png` inside it (zero-padded to 3
//! digits, `slide%03d.png`), a per-slide failure is reported on stderr
//! and does not stop the remaining slides unless `--fail-fast` is given,
//! and the process exits 1 if *any* slide failed (0 only if every slide
//! rendered). **`--format png|jpeg` added** (JPEG output encode,
//! `docs/decisions/dep-intake-010-jpeg-encoder.md` /
//! `docs/decisions/media-intake-003-jpeg-raster-encode.md`): defaults to
//! `png` -- every invocation that never passes this flag behaves exactly
//! as before this flag existed, single-slide or `--all` alike; `--all`
//! mode's own per-slide file extension follows the selected format
//! (`slideNNN.png` vs `slideNNN.jpeg`), while single-slide mode's `-o`
//! path is always written exactly as given (its extension is cosmetic,
//! not format-selecting -- `--format` alone chooses the actual bytes).
//! **`--format pdf` added** (`docs/decisions/
//! pdf-export-001-hand-rolled-writer.md`): single-slide mode needs no
//! special-casing at all -- `render_slide_by_index` already dispatches
//! `--format pdf` to a one-page-PDF encode the same way it dispatches
//! `png`/`jpeg`, and `run_render_single` writes whatever bytes come back
//! to `-o` unchanged, format-agnostic as it always was. `--all --format
//! pdf` is the one real shape change: unlike every other `--all` mode,
//! `-o` names a single output *file* (one combined multi-page PDF for the
//! whole deck), not a directory -- unlike `slideNNN.{png,jpeg}`,
//! individual pages cannot be split back out of one PDF file, so there is
//! no per-slide file-naming scheme to parallel. `--fail-fast` is accepted
//! but has no additional effect in this combination: a combined multi-page
//! PDF already has nothing "continue past a failing slide" could mean
//! (see that design doc's own §7), so the first per-slide failure always
//! aborts the whole `--all --format pdf` call, `--fail-fast` or not.
//! **`--thumb-edge PX` added**: SPEC-11's own `[--scale S | --thumb-edge
//! PX]` citation (line 12 above) is now fully wired, not just named --
//! `run_render_dispatch` resolves it to the exact `--scale` decimal-string
//! grammar up front, via
//! [`xenon_core::engine::resolve_thumb_edge_scale`] (the same
//! `thumbnail_scale_fx` arithmetic `xenon thumbnails`' own `--px` already
//! uses), before either the single-slide or `--all` dispatch path runs --
//! so nothing downstream of that one resolution step needed to change,
//! `--scale`'s own three call sites included. Rejected together with
//! `--scale` as a usage error (exit 3), the same posture
//! `--all`/`--slide` already established for their own mutual exclusion.
//! This is still a **narrow subset** of SPEC-11's full `xenon
//! render` reference, not the whole command:
//!
//! - **No `--json`/`--dpi`/`--config`/`XENON_LOG`/NDJSON streaming** --
//!   none of CLI-REQ-3/4/7/8/9/10's machine-output surface exists yet (no
//!   published JSON schemas to emit per CLI-REQ-10; no config-file
//!   precedence chain; `--all`'s own NDJSON streaming mode, SPEC-11's
//!   "Streaming commands" paragraph, is `--json`-gated and so is out of
//!   scope along with the rest of that surface -- this module's `--all`
//!   is human-output-only).
//! - **Every SPEC-11 command this workspace can honestly wire now exists.**
//!   (This bullet named `inspect`, `verify`, `serialize`, `thumbnails`,
//!   `timeline`, `schema`, and `edit` in turn until each landed -- see
//!   their own paragraphs below.) The dispatcher in `main` below is the
//!   authoritative list of what exists.
//!
//! **`xenon open FILE [--json]` landed this run** (SPEC-11's own command
//! reference: `xenon open <file>` -- "validates; summary line or JSON
//! {slides, parts, variant}; exit 0/2"): opens the package via
//! [`xenon_core::open::open_summary`] (the composition itself lives in
//! `xenon-core` for the same ARCH-REQ-1 reason `render`'s own module doc
//! comment already states -- this crate cannot reach `xenon-model`
//! directly) and reports the three-fact summary, human-readable by default
//! or as a single JSON object with `--json`. SPEC-11's own "Self-contained
//! machine-output contract" section says a failed operation's error record
//! belongs on **stdout** as its own JSON document under `--json` (`"the
//! error-0.1 record on exit 2"`); this paragraph used to record that gap as
//! open in two halves (no published `error-0.1` schema at all, and even
//! after `xenon schema --kind error` published one, `open --json`'s own
//! failure branch still not wired onto it). Both halves are closed now: a
//! derived `error-0.1.schema.json` document exists, [`XnError::record`]
//! already builds the exact shape it describes, and a failed `open --json`
//! now prints that record ([`xenon_core::open::CliOpenError::record`], via
//! this module's own [`emit_json_error_record`]) to stdout in addition to
//! the unchanged, still-human-readable stderr line -- `--json` or not, the
//! stderr line and the exit code are byte-for-byte what they were before
//! this closed. `-` for `FILE` reads the package from stdin (CLI-REQ-9,
//! landed a later run via the shared [`read_input_bytes`] helper) --
//! `render`, `inspect`, `verify`, `thumbnails`, `serialize`, and `edit`
//! (its own `FILE` argument, not `--txn`) share the identical support.
//!
//! **Exit codes.** SPEC-11 has two textually different exit-code
//! descriptions: CLI-REQ-2's "v1.5 retained" paragraph names only three
//! codes (0 success / 1 diagnostics-at-or-above-threshold / 2 fatal), and
//! a later "v1.9 EXPANSION" section's "Exit-code matrix (normative)"
//! names five (0 clean; 1 findings-at/above-threshold; 2 operation
//! failed; 3 usage error; 4 I/O error outside the engine) and explicitly
//! restates itself as *the* normative matrix. This module follows the
//! five-code v1.9 matrix -- see `docs/PROGRESS.md` flag (k) for the
//! CLI-REQ-2-vs-matrix reconciliation recorded this run, same registry-
//! discipline posture as flags (a)-(j). Single-slide `render` never emits
//! exit 1 (no findings/threshold concept applies to rendering one named
//! slide); `render --all` is the first command to actually use it, per
//! SPEC-11's own "exit 1 if any failed" batch-mode citation above.
//!
//! Also note a second, separate matrix contradiction spotted while
//! implementing this: SPEC-11's own "Edge cases" section says a not-found
//! input file is "exit 2, E_INVALID_ARG", while the v1.9 matrix's own
//! category 4 explicitly names "file unreadable" as its example. This
//! module follows the v1.9 matrix (4) for I/O failures reaching neither
//! the arg parser nor the engine, on the reasoning that the matrix's own
//! worked pipeline example (`3|4 => "harness bug ... our invocation/IO,
//! not the deck's fault"`) frames a file the engine never even opened as
//! an invocation/IO problem, not an engine-level finding -- also recorded
//! under flag (k).
//!
//! **`xenon inspect FILE [--json]` landed this run** (SPEC-11 v1.9
//! expansion's own `xenon inspect FILE [--query JSON | --kind K ...]
//! [--paginate]`: "thin `model_view` passthrough"): opens the package via
//! [`xenon_core::inspect::inspect_view`] (the composition itself lives in
//! `xenon-core`, same ARCH-REQ-1 reason `open`'s own doc comment already
//! states) and reports every resolved slide (id, part name, resolved
//! layout part name), every resolved slide master, and the optional notes
//! master -- human-readable by default, or as a single JSON object with
//! `--json`. See `xenon_core::inspect`'s own module doc comment for a
//! registry-discipline note this run recorded: SPEC-11 names this same
//! read-only surface twice under two different command names (`read` in
//! the "Command reference (normative)" table, `inspect` in the later
//! "v1.9 EXPANSION" section) that never cross-reference each other; this
//! module follows the v1.9 `inspect` name, per this run's own assignment
//! and the "Self-contained machine-output contract" section's own
//! single-document-commands list (which names `inspect`, not `read`).
//! Narrower than SPEC-11's full citation in one remaining documented way:
//! `--paginate` (below). The other two documented gaps this paragraph
//! used to name are both closed as of this run: `inspect --json` now
//! prints [`xenon_core::inspect::CliInspectError::record`] to stdout on
//! failure, identically to `open` (see `open`'s own paragraph above for
//! the `error-0.1` shape); and the `--kind`/`--query` selection surface
//! below is real.
//!
//! **`--kind K` / `--query JSON` landed a later run** (this file's own
//! gap note above, closed): the fixed slide/master/notes-master view is
//! now the true no-flag fallback, not the only mode. Either flag switches
//! `inspect` to a real, thin [`xenon_core::engine::Engine::model_view`]
//! passthrough -- `--kind K` builds the one-field envelope `{"kind":K}`;
//! `--query JSON` forwards the caller's own JSON verbatim, unparsed and
//! unvalidated by this file (the engine's own `model_view` is the sole
//! validator, same posture `run_schema`'s `schema_document` call already
//! takes). The two are mutually exclusive per SPEC-11's own grammar line
//! (`--query JSON | --kind K ...`), enforced in `parse_inspect_args`. In
//! this mode the engine's JSON prints verbatim on stdout in *either*
//! `--json` mode -- same "no separate human form exists to switch away
//! from" posture `run_timeline`'s and `run_schema`'s own doc comments
//! already establish for their own single-shape outputs; SPEC-11's
//! `inspect` row names no human form for the `model_view` passthrough
//! either. **`K` is not validated against the six-kind list here** --
//! `Engine::model_view` already returns `E_QUERY` (with the supported
//! list in its detail) for an unknown or not-yet-implemented kind, so
//! duplicating that check in this file would be a second, driftable copy
//! of the same list. **No `--index`/`--object-id`/filter flags were
//! added for `slide`/`shape`/`text`/`diagnostics`** -- SPEC-11's grammar
//! line names only `--kind K`, not any kind-specific parameter flags;
//! `--query JSON` is the documented escape hatch for those four kinds'
//! required fields, and inventing an undocumented per-kind flag shape is
//! exactly the scope creep this module's own top-of-file doc comment
//! argues against everywhere else.
//!
//! **`--paginate` landed a later run** (SPEC-11's own text: "streams
//! NDJSON pages (CLI-REQ-8 framing) for large decks"), closing the one gap
//! the previous paragraph left open. It is the CLI's first NDJSON
//! streaming output anywhere in this crate ([`run_inspect_paginate`]),
//! following App L C.12's framing rule (also restated in this spec's own
//! "Self-contained machine-output contract" section): `start` first,
//! `done` last, exactly once each, `"event"` on every line, `done.exit`
//! equal to the real process exit code, no non-JSON bytes on stdout
//! between them. C.12's own worked example is `render`'s
//! `start`/`slide`/`slide_error`/`done` shape; this command's own frames
//! (`start`/`page`/`page_error`/`done`, [`run_inspect_paginate`]'s own doc
//! comment) are the same *framing* generalized to a different, page-based
//! per-line event, not a copy of `render`'s own per-slide fields (a
//! page is not a slide -- it has its own natural fields, `index` and the
//! verbatim `model_view` response, not `bytes`/`frame_sha256`).
//!
//! Two judgment calls SPEC-11 leaves genuinely open, made and recorded
//! here rather than guessed silently:
//!
//! - **Which kinds `--paginate` accepts.** App L C.14's poll-point map
//!   classifies every `model_view` kind as either "per page item batch
//!   (list kinds)" or "single check (scalar kinds)" -- `"document"`
//!   (`parts`) and `"diagnostics"` (`items`) are the two list kinds (App
//!   L C.6.2's own `{items|parts,total,offset,limit}` rule), everything
//!   else (`meta`/`slide`/`shape`/`text`, plus `fonts` and any unknown
//!   string) answers with one fixed object and no `total` a page loop
//!   could key off. `--paginate` on anything but the two list kinds is
//!   therefore rejected as a **usage error, exit 3** -- not forwarded to
//!   the engine at all (which would answer `meta`/`slide`/etc. just fine,
//!   `offset`/`limit` silently ignored per API-REQ-28, and the page loop
//!   would then have no way to know it should stop after one page) --
//!   checked by [`xenon_core::inspect::PAGINATED_MODEL_VIEW_KINDS`]
//!   before any file is even opened, the same "usage errors are checked
//!   before any I/O" posture `--kind`/`--query` mutual exclusion already
//!   has in `parse_inspect_args`.
//! - **Page size.** SPEC-11 names no default (contrast `thumbnail_png`'s
//!   `max_edge`, SPEC-05 RN-REQ-8's pinned `256`). [`INSPECT_PAGE_SIZE`]
//!   picks `10`, reasoned from App L C.14's own "per page item batch" is
//!   the poll-point granularity for these two kinds -- a page is that
//!   batch (even though no cancellation token is threaded through
//!   `model_view` yet, `crate::cancel`'s own module doc comment's honest
//!   scope note), so a smaller page keeps each individual
//!   `model_view` call and each NDJSON line small and bounded, letting a
//!   streaming consumer start acting on page 1 without waiting for a
//!   giant single-page blob first -- the exact motivation SPEC-11's own
//!   "for large decks" phrase names. `10` is deliberately conservative
//!   rather than tuned to any one fixture's item count.
//!
//! `--paginate`'s NDJSON output is unconditional on `--json` (present or
//! absent, identical bytes) -- the identical "no separate human form
//! exists to switch away from" posture this file already established for
//! `--kind`/`--query` alone (this same paragraph's own prior entry, just
//! above): a page stream has no tabular human rendering to fall back to
//! either, and the "Self-contained machine-output contract" section's own
//! partition ("single-document commands" vs. "streaming commands: ...,
//! paginated inspect") names `--paginate` itself, not `--paginate --json`,
//! as what selects streaming mode.
//!
//! `inspect`'s own `--json` shape embeds real, package-authored part names
//! verbatim (unlike `open`'s own `{slides,parts,variant}` shape, where
//! every field is a plain integer or one of three fixed ASCII strings
//! needing no escaping) -- so this module's own [`json_escape_string`] is
//! the first hand-rolled JSON string escaper in this codebase (still no
//! `serde_json` dependency: ARCH-REQ-9/18 intake, same posture `open`'s own
//! JSON already established).
//!
//! **`xenon verify FILE [--json] [--fail-on error|warning|info|never]`
//! landed this run.** SPEC-11 has named this command since v1.5 (its
//! "Command reference (normative)" row: "`xenon verify <file>` ... report
//! JSON (`--json`) or human summary; exit per `--fail-on`") and it did not
//! exist -- the capability was reachable only from inside the engine
//! (`xenon_core::verify::verify_document`, `xenon_core::engine::Engine::
//! verify`) or, indirectly, through `debug-bundle --op verify`, whose own
//! landing commit said outright that no standalone `xenon verify`
//! subcommand existed. This is that wiring; it adds no verification logic
//! of its own (CLI-INV-1). Under `--json` stdout carries exactly one
//! document, the engine's own SPEC-06 report JSON emitted verbatim
//! (CLI-REQ-3/CLI-REQ-10: a published engine schema, not a CLI-private
//! shape -- `xenon_verify::report::Report::to_json_string`'s canonical
//! bytes, unmodified); human mode prints a summary line plus one line per
//! diagnostic on stdout.
//!
//! **Why [`xenon_core::verify::verify_document`] and not
//! [`xenon_core::engine::Engine::verify`]** -- both produce the same
//! bytes, so this is a return-type choice, not a behavior one:
//! `Engine::verify` is `crate::verify::verify_package(&self.package,
//! &XmlLimits::default()).to_json_string()` and `verify_document` is
//! `Package::open(...)` then `verify_package(&package,
//! &XmlLimits::default())`, i.e. the same detector pass over the same
//! package with the same limits (see both functions in
//! `crates/xenon-core/src/{engine,verify}.rs`). `Engine::verify` returns
//! only the serialized `String`, so gating `--fail-on` on it would mean
//! *re-parsing the report schema inside the CLI* -- precisely the
//! CLI-private JSON handling CLI-INV-1/CLI-REQ-10 forbid.
//! `verify_document` returns the typed report, whose own
//! `summary.{errors,warnings,infos}` counts (computed by
//! `Report::set_diagnostics`, post-truncation) are what the threshold
//! compares against. The CLI never counts diagnostics itself.
//!
//! **`--fail-on` is real, not decorative.** SPEC-11's own exit contract
//! for this command is quoted rather than paraphrased, because it is the
//! part most easily gotten wrong -- the generated `xenon-verify(1)`
//! excerpt in spec11.tex's "Man-page excerpt" section spells the whole
//! matrix: "0 operation succeeded; no findings at or above `--fail-on` /
//! 1 operation succeeded; findings at or above `--fail-on` / 2 operation
//! failed; an error record was emitted / 3 usage error 4 I/O error
//! outside the engine". The v1.9 per-command section says the same thing
//! ("Exit: 0 clean (per `--fail-on`), 1 findings at/above the bar, 2
//! operation error"). Note what that means concretely and is easy to
//! invert: a report that *contains findings* is still a **successful**
//! verify run -- a deck with three off-slide errors exits 1, not 2, and
//! exit 2 is reserved for the run that could not be performed at all (a
//! malformed/non-OPC/encrypted input, which fails in `Package::open`
//! before any detector runs). "Findings at or above" is severity-ordered
//! against `xenon_verify::diagnostic::Severity`'s own
//! `Error < Warning < Info` scale, so
//! `--fail-on warning` fires on errors too, never only on warnings.
//!
//! `--fail-on`'s accepted value set is the **union** of SPEC-11's own two
//! non-identical lists (a registry-discipline note, same posture flags
//! (a)-(k) already record): the v1.5-retained "Global flags" line says
//! `--fail-on error|warning|info` and the v1.9 per-command section says
//! `--fail-on error|warning|never`. Both agree the default is `error`
//! (the TOML reference's `fail_on = "error"` agrees a third time), and
//! each of the four spellings has an unambiguous meaning on one severity
//! ladder, so all four are accepted rather than making a value the spec
//! itself documents into a usage error. `never` disables gating
//! entirely (always exit 0 on a successful run); `info` gates on any
//! diagnostic at all.
//!
//! Narrower than SPEC-11's full `verify` citation in four documented
//! ways, none of them silent (a fifth, no stdin support for `-` as `FILE`,
//! closed in a later run via the shared [`read_input_bytes`] helper --
//! CLI-REQ-9):
//!
//! - **No `--no-raster`** -- and deliberately not accepted as a no-op.
//!   The engine has no perceptual oracle to switch off: every report this
//!   command can produce already carries `perceptual: not_run,
//!   reason:"raster:false"` unconditionally (see
//!   `xenon_core::verify::verify_package`). A flag whose only effect
//!   would be to be ignored is worse than an absent one, so passing
//!   `--no-raster` is a usage error (exit 3) until there is a raster
//!   oracle for it to mean something against.
//! - **No `--reference DIR`/`--checks LIST`/`--tolerances V`/
//!   `--limits-profile P`/`--bundle`/`--suppressions FILE`**, same
//!   reasoning: no geometry oracle, no detector-selection surface, no
//!   tolerances or limits-profile registry, and `--bundle`'s job is
//!   already done by the separate `xenon debug-bundle --op verify`
//!   command that landed earlier.
//! - ~~No `error-0.1` record on stdout for exit 2~~ -- closed: the identical
//!   gap `open`/`inspect` also had is closed for all three the same run
//!   ([`emit_json_error_record`], this module's own top-of-file doc
//!   comment). A failed `verify --json` run now prints
//!   [`XnError::record`]'s own bytes to stdout in addition to the
//!   unchanged, still-human-readable `E_*`-leading stderr line.
//! - **Two of the thirteen v0.1 `DiagnosticClass` variants have no
//!   detector at all** (`xenon_core::engine::Engine::verify`'s own doc
//!   comment records which: of SPEC-06's own nine -- `off-slide`,
//!   `collision` (DX-A2), `reading-order` (DX-A4), `broken-reference`
//!   (DX-A5), `font-substitution`, `unsupported-script`,
//!   `unsupported-feature` (the `p:animEffect` sub-case and the SPEC-05
//!   RN-REQ-1a/1b image-poster sub-case; the SPEC-15 grid sub-case is
//!   still open), and `contrast` (DX-A3) are all landed; only `overflow`
//!   (DX-A1) has none. Of the four later Appendix-E widening classes
//!   (`invalid-value`, `placeholder-orphan`, `duplicate-id`,
//!   `autofit-mismatch`), the first three are landed; only
//!   `autofit-mismatch` has none, both blocked on the identical gap:
//!   `xenon-layout`'s own missing real font ascent/descent/line-height
//!   measurement), so a clean report from this command means "the landed
//!   detectors found nothing", not "this deck is clean" for those two
//!   classes -- **and the report already says so itself, correctly, in
//!   both output modes below**: `Engine::verify`'s own
//!   `skipped_detectors[]` names both, tagged `"overflow:not_implemented"`
//!   and `"autofit-mismatch:not_implemented"` on every real call (this
//!   command parses no `--checks` filter of its own, so a `":filtered"`
//!   entry can never appear here); `--json` mode emits that field verbatim
//!   as part of the canonical report, and human mode's own
//!   `for skipped in &report.skipped_detectors` loop below prints one
//!   `"  skipped detector: ..."` line per entry -- proven end to end, not
//!   just asserted here, by `crates/xenon-cli/tests/verify_cli.rs`'s own
//!   `verify_names_the_unimplemented_classes_as_skipped_in_both_output_modes`
//!   test. **Stated plainly, not overclaimed**: App L C.6.4's
//!   "absence-of-finding vs absence-of-looking must be distinguishable
//!   downstream" now genuinely, fully holds at this command's boundary for
//!   both classes -- `xenon_core::verify`'s own `UNIMPLEMENTED_CLASSES`
//!   doc comment names both, and this round's workspace-wide grep for any
//!   `DiagnosticClass` variant constructed nowhere outside
//!   `xenon-verify`'s own boilerplate found none left unnamed. Should a
//!   future taxonomy widening add another such class, that claim would
//!   need re-checking again then -- it is a fact about today's thirteen
//!   variants, not a permanent guarantee.
//!
//! **`xenon thumbnails FILE [--slide N] [--px PX] -o OUT.png` landed this
//! run** (SPEC-11's own command-reference row: `xenon thumbnails <file>`
//! / `--px <n>` (default 256) / `--out <dir>`). It is the first command in
//! this file to drive [`xenon_core::engine::Engine`] itself rather than one
//! of `xenon-core`'s pre-composed `Cli*`-error helper functions, because
//! `Engine::thumbnail_png` is where SPEC-05 RN-REQ-8/9-12's thumbnail rule
//! actually lives.
//!
//! **This command deliberately re-derives none of that rule.** RN-REQ-8's
//! "scale chosen so the longest edge equals `max_edge_px` (default 256), no
//! upscaling, never post-downsampled" is implemented once, inside
//! `xenon_core::engine`'s own `thumbnail_scale_fx`/`parse_thumbnail_max_edge`
//! (read `Engine::thumbnail_png`'s doc comment for the arithmetic and the
//! three guards). This file therefore does exactly two things with `--px`:
//! it parses the value as an `i64`, and it spells it into the engine's
//! `opts_json` as `{"max_edge":N}`. In particular **`--px`'s own default
//! is not written down here**: when the flag is absent the CLI passes the
//! empty options object `{}` and the engine applies its own
//! `DEFAULT_THUMBNAIL_MAX_EDGE_PX`, so the CLI can never drift from the
//! engine's default (a second `256` literal in this file is precisely the
//! drift CLI-INV-1 forbids). Likewise RN-REQ-8's "`max_edge` <= 0 is
//! `E_INVALID_ARG`" is *not* checked here: `--px 0` is passed through and
//! the engine's own typed refusal is what reaches the user's stderr.
//!
//! Narrower than SPEC-11's `thumbnails` row in two documented ways: `-o`
//! names a single output **file** (one slide's PNG), not the row's `--out
//! <dir>` whole-deck directory, and there is no "+ metadata" sidecar --
//! the row names one but no schema for it is published anywhere in this
//! workspace (CLI-REQ-10 forbids inventing a CLI-private JSON shape, the
//! same reason `render`'s own `frames.json` is still absent). `--json` is
//! not accepted by this command at all for the same reason.
//!
//! **`xenon serialize FILE [-o OUT.pptx] [--check] [--json]` landed this
//! run** (SPEC-11's own row: `--out <file>` / `--check` "round-trip + loss
//! report, write nothing"; "LossReport JSON in `--json`; exit 1 if
//! unexplained > 0"). It wraps [`xenon_core::engine::Engine::serialize`],
//! which returns `(bytes, loss_summary_json)`, and emits **both**: the
//! bytes to `-o` (unless `--check`), the loss summary to stdout.
//!
//! **The honesty this command is required to carry.** `Engine::serialize`
//! is a zero-edit *verbatim* round trip, and its loss summary is a fixed
//! constant labelled `"detector":"not-run","mode":"unedited-verbatim"` --
//! no detector executes, so the empty `explained`/`unexplained` arrays are
//! a structural consequence of copying every ZIP member through unchanged,
//! not a verified-clean finding (read that method's own doc comment, and
//! the `UNEDITED_LOSS_SUMMARY` constant's, for the full statement). A CLI
//! that printed that payload and exited 0 with no further comment would be
//! laundering "we made no edits" into "we verified no loss". So:
//!
//! - The engine's summary is printed **verbatim**, `"detector":"not-run"`
//!   field included and never stripped (CLI-REQ-3's "engine JSON verbatim
//!   on stdout"). That field is the machine-readable half of the caveat:
//!   a script that wants to know whether anything was actually detected
//!   tests `.detector == "run"`, not `.unexplained | length == 0`.
//! - [`SERIALIZE_LOSS_CAVEAT`] goes to **stderr on every successful run**,
//!   in `--json` mode too (stderr is where CLI-REQ-8 puts human text, so
//!   this costs stdout's one-JSON-document rule nothing). It says in
//!   words that the report is not a verified-clean result, and names the
//!   two specific false conclusions available to a reader who ignores it.
//! - SPEC-11's `exit 1 if unexplained > 0` gate is **not implemented**,
//!   and this is a deliberate refusal rather than an oversight: the
//!   predicate is evaluated against a compile-time constant whose
//!   `unexplained` array is `[]` by construction, so a gate on it would be
//!   theater that reports "clean" without ever having looked. It lands
//!   for real when a real detector does.
//!
//! What the command *can* honestly report it does report: whether the
//! round trip reproduced the input file byte for byte. That is this
//! crate's own `Vec<u8>` comparison of two byte strings it is already
//! holding -- a real, computed observation, explicitly labelled as not
//! being a loss-detector result. It deliberately does **not** drive the
//! exit code: `reserialize_unedited`'s byte identity is documented (in
//! `xenon-opc`'s own `roundtrip_write.rs`) as a property of how the
//! `corpus/00_smoke` fixtures were built, so a differing byte stream on
//! some other deck is not by itself evidence of loss, and gating on it
//! would trade this command's false-clean risk for a false-alarm one.
//!
//! **SPEC-19 OBS-REQ-3/4 structured logging (new)**: `main` installs a
//! `xenon_core::obs` JSON-line subscriber for the process (stderr) iff
//! `XENON_LOG` names a recognized level (CLI-REQ-9's one env var; see
//! `xenon_core::obs::parse_xenon_log_level` for the exact set) -- absent or
//! unrecognized, nothing is installed and every `log_event!` call below is
//! a few cheap no-op atomic loads (OBS-REQ-1's default-off posture). `xenon
//! render` emits exactly one `op:"render", stage:"api.dispatch"` line per
//! invocation (`dur_us`/`code` fields; see `xenon_core::obs`'s own module
//! doc comment for why `api.dispatch` is this slice's chosen stage tag).
//! `run_render_single`/`run_render_all` return a plain `u8` exit code
//! (rather than the opaque `std::process::ExitCode`, which stable Rust
//! provides no accessor to read back) so the wrapping `run_render` can log
//! the real outcome code before converting to `ExitCode` at the very end.
//!
//! **SPEC-19 OBS-REQ-7 `report.json` (new, round 3)**: `xenon debug-bundle
//! FILE --op verify -o OUT.zip` captures `xenon_core::verify::
//! verify_document` (a real `.pptx` -> [`xenon_verify::report::Report`]
//! run) instead of a render, writing the bundle's `report.json` member --
//! see `xenon_core::bundle`'s own module doc comment for the exact bundle
//! shape this produces. (`stage_trace.json` was absent when this paragraph
//! was written; as of SPEC-19 round 4 a `--op render` bundle carries it --
//! `xenon_core::trace`.) `--op` defaults to `render` (every
//! existing invocation that never passes it keeps behaving exactly as
//! before this flag existed); `--slide`/`--scale`/`--format` are rejected
//! together with `--op verify` rather than silently ignored, since
//! `verify_document` has no such options to apply them to. `xenon repro`
//! itself needs no `--op` flag at all -- it reads the bundle's own
//! recorded `manifest.json` `"op"` field
//! ([`xenon_core::bundle::reproduce_debug_bundle`]) and reproduces
//! whichever operation the bundle actually captured.
//!
//! **`xenon edit FILE --txn TXN.json -o OUT.pptx [--dry-run] [--json]`
//! landed this run** (SPEC-11 v1.9 expansion's own row: `xenon edit FILE
//! --txn TXN.json -o OUT.pptx [--changeset-out CS.json] [--dry-run]`). It
//! is the CLI wiring for [`xenon_core::engine::Engine::apply_transaction`]
//! (DM-REQ-17/18) -- reads `FILE` and the JSON transaction named by
//! `--txn` (a file **path**, per the spec citation above; there is no
//! literal-JSON flag value, unlike `render`/`thumbnails`' inline numeric
//! flags), calls `apply_transaction` exactly once, and on success writes
//! [`Engine::document_bytes`] to `-o` (mirroring `serialize`'s own
//! bytes-to-`-o` convention) while printing the engine's own result JSON
//! (`{"result_version":"0.1","applied":[...],"dirty_parts":[...]}`)
//! verbatim (CLI-REQ-3/CLI-REQ-10 -- no CLI-private reshaping, same
//! posture `verify`'s report and `serialize`'s loss summary already have).
//!
//! **What this adds is reach, not capability (CLI-INV-1), and the reach is
//! narrow.** `xenon_core::transaction`'s own module doc comment (that
//! module is `pub(crate)`, not reachable from here, hence plain text
//! rather than an intra-doc link -- see
//! `crates/xenon-core/src/transaction.rs`) is explicit that the op grammar
//! covers **all twenty-three of `xenon_model::edit`'s write primitives** --
//! DM-REQ-17's frozen `set_run_text`, `set_shape_transform`, `reset_all`,
//! plus `add_shape`, `delete_shape`, `set_run_style`,
//! `set_paragraph_align`, `set_shape_fill`, `reorder_shape_z`,
//! `duplicate_shape`, `set_shape_line`, `insert_paragraph`,
//! `delete_paragraph`, `insert_run`, `delete_run`, `set_run_hyperlink`,
//! `set_paragraph_bullet`, `set_shape_shadow`, `group_shapes`,
//! `ungroup_shapes`, `set_slide_background`, `add_title` and `add_slide`
//! added under that requirement's own additive-growth rule. There is no
//! slide delete or reorder, because no write primitive exists for one. This command inherits that grammar exactly and cannot widen it: a
//! `--txn` file naming any other op comes back as the engine's own
//! `E_INVALID_ARG`, unedited, exactly as it would from any other caller of
//! `apply_transaction`. That refusal now names the op-set version
//! alongside the accepted list, so a script can tell which revision
//! answered. This is the engine's whitelist, not an arbitrary limit this
//! CLI layer invented.
//!
//! **`--dry-run`**: SPEC-11's own sentence is "validates and prints the
//! would-be result JSON without serializing (agent preflight); rejection
//! prints the per-op table (C.6.6) and exits 1." This command reads
//! "without serializing" as "the same real `apply_transaction` call, just
//! skip the `-o` write" -- there is no separate validate-only entry point
//! anywhere in `xenon-core` to call instead, and inventing one that
//! re-derives DM-REQ-17's rules a second time would be exactly the
//! CLI-INV-1 violation this file's own doc comment warns against
//! everywhere else. Concretely: `--dry-run` opens a private, process-local
//! `Engine` (the same one every invocation of this binary opens fresh),
//! calls `apply_transaction` for real so validation is the engine's own
//! and not reimplemented, prints the result JSON, and returns without
//! ever calling `fs::write` -- nothing persists past process exit either
//! way, since this CLI keeps no session across invocations. On a
//! REJECTED transaction under `--dry-run` specifically, this command
//! exits **1**, matching that one sentence's literal exit code -- narrower
//! than the general v1.9 exit-code-matrix mapping every other command
//! here uses ([`xn_error_exit_code`]'s 2-or-3 split), and deliberately so:
//! this is the one place SPEC-11 names a different exit code for the
//! identical engine failure depending on a flag. A non-`--dry-run` run
//! that gets the identical rejection uses the general mapping instead (2
//! or 3), because outside `--dry-run` this sentence does not apply.
//!
//! **The "per-op table (C.6.6)" is not implemented, and cannot be
//! honestly faked.** No Appendix L exists anywhere as an actual document
//! in `specs/`: `specs/spec01.tex`, `spec09.tex` and this file's own
//! `spec11.tex` all cite section numbers inside it -- including this very
//! C.6.6 -- but the appendix itself is not a file this workspace ships
//! (checked by `grep`, not assumed). A rejected `--dry-run` therefore
//! prints the engine's own `XnError` display (the same
//! `"{name} ({stage}): {message}"` line every other command's stderr
//! already uses) rather than a table format nothing here defines.
//!
//! **`--changeset-out CS.json` is not implemented and is rejected as an
//! unrecognized flag** (exit 3) -- the same posture `verify`'s own
//! `--no-raster`/`--reference`/... flags already have; see that command's
//! own paragraph above for why an accepted-but-inert flag is worse than an
//! absent one. Two independent reasons, both real: (1) App. E's `{txn_id,
//! seq, op, target, old, new}` ChangeSet projection does not exist --
//! `Engine::apply_transaction`'s own doc comment already records that no
//! `txn_id` generation counter or `seq` field exists anywhere in this
//! workspace; and (2) even the untyped `Engine::last_changeset` this
//! session already tracks is not nameable from this crate at all under
//! ARCH-REQ-1 -- its `ChangeSet` return type lives in
//! `xenon_opc::changeset`, which `xenon-core` imports privately and never
//! re-exports (grepped: no `pub use` of it anywhere in
//! `crates/xenon-core/src/`), and `xenon-cli`'s own `Cargo.toml` depends
//! on `xenon-core` only (ARCH-REQ-1's edge set, enforced by
//! `crates/xenon-core/tests/layer_check.rs` against dev-dependencies too).
//!
//! Narrower than SPEC-11's full `edit` citation in one more documented way:
//! `-` for `FILE` reads the package from stdin (CLI-REQ-9, via the shared
//! [`read_input_bytes`] helper, landed a later run), but `--txn` does not --
//! it is still always a real file path, never stdin, since SPEC-11's own
//! citation for this flag (`--txn TXN.json`) names a file and there is no
//! second stdin stream to give a `-` there a distinct meaning from `FILE`'s
//! own.
//!
//! **`xenon timeline FILE [--slide N] [--json]` landed this run**
//! (`docs/Gaps.md` §3's "`timeline`: **Absent** -- Consistent with
//! `xenon-anim` isolation" finding; SPEC-11's own row: `xenon timeline
//! <file>` / `--slide <n>` / "IR JSON"): a thin wrapper over
//! [`xenon_core::engine::Engine::compile_timeline`]. See
//! [`run_timeline`]'s own doc comment for the exit-code matrix and for why
//! `--json` is accepted but changes nothing (this row's own "Output/exit"
//! column names exactly one shape, unlike `verify`/`inspect`/`serialize`'s
//! own rows). **The honesty this command is required to carry**: the IR
//! document this prints is a real, computed compile of the slide's
//! `p:transition` and `p:timing` blocks, but `xenon_core::timeline`'s own
//! module doc comment states plainly that its emitter fills only nineteen
//! of Appendix E §3's roughly thirty leaf fields plus one v1.9-only
//! extension (no `edges`/`effect`/`class`/... -- the compiler behind it
//! does not model them; `transition` and `media_deps`/
//! `requires_media_runtime` ARE real).
//! [`TIMELINE_PARTIAL_IR_CAVEAT`] carries that same statement to stderr on
//! every successful run, `--json` or not -- the same posture
//! [`SERIALIZE_LOSS_CAVEAT`] already established above for `serialize`'s
//! own honesty requirement.
//!
//! **`xenon schema --kind K [--json]` landed this run** (`docs/Gaps.md`
//! §3's "`schema`: **Absent** -- No published JSON Schema documents to
//! print" finding; SPEC-11's own row: `xenon schema` / `--kind
//! report|modelview|ir|changeset` / "the JSON Schema document"): a thin
//! wrapper over [`xenon_core::schema::schema_document`]. **What landing
//! this command actually found, stated up front because it changes what
//! the command can honestly do**: a repository-wide search (recorded in
//! full in `xenon_core::schema`'s own module doc comment) confirms
//! `appendix/appL-body.tex`'s own P0 register -- the thirteen
//! `.schema.json` artifacts SPEC-11/CLI-REQ-10 presuppose (P0-15) are
//! explicitly still open, and none exists anywhere in this repository.
//! So `xenon schema --kind K` is honest by refusal for six of the seven
//! kinds it accepts (`report`, `modelview`, `ir`, `changeset`,
//! `lossreport`, `frames-metadata`, `version`): each prints a
//! kind-specific, checked reason to stderr and exits 2, never a
//! transcribed-from-prose or invented document. Only `--kind error`
//! actually publishes something, and even that is *derived* from
//! [`xenon_core::error::XnCode`]'s real, frozen catalog rather than
//! copied from any spec text -- see [`run_schema`]'s own doc comment for
//! the exit-code matrix and `xenon_core::schema`'s own doc comment for
//! exactly how strong a claim "published" is for that one kind.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::env;
use std::fs;
use std::io::{self, Read};
use std::process::ExitCode;
use std::time::Instant;

use xenon_core::bundle::{
    build_render_debug_bundle, build_verify_debug_bundle, reproduce_debug_bundle,
    RenderBundleOptions, ReproOutcome, ReproResult, VerifyReproOutcome,
};
use xenon_core::engine::{Blob, Engine};
use xenon_core::error::{XnCode, XnError};
use xenon_core::inspect::{
    inspect_view, model_view_query_kind, model_view_response_total, PAGINATED_MODEL_VIEW_KINDS,
};
use xenon_core::obs::{self, Level, TraceId};
use xenon_core::open::open_summary;
use xenon_core::pdf::render_all_slides_pdf;
use xenon_core::render::{render_all_slides, render_slide_by_index, CliRenderError};
use xenon_core::schema::{known_kinds, schema_document, SchemaError};
use xenon_core::verify::verify_document;

const USAGE: &str = "\
usage:
    xenon render FILE [--slide N] [--scale S | --thumb-edge PX] [--format png|jpeg|pdf] -o OUT
    xenon render FILE --all [--fail-fast] [--scale S | --thumb-edge PX] [--format png|jpeg|pdf] -o OUTDIR|OUT.pdf
    xenon thumbnails FILE [--slide N] [--px PX] -o OUT.png
    xenon serialize FILE [-o OUT.pptx] [--check] [--json]
    xenon open FILE [--json]
    xenon inspect FILE [--json]
    xenon inspect FILE --kind K [--json]
    xenon inspect FILE --query JSON [--json]
    xenon inspect FILE --kind K --paginate
    xenon inspect FILE --query JSON --paginate
    xenon verify FILE [--json] [--fail-on error|warning|info|never]
    xenon debug-bundle FILE [--op render|verify] [--slide N] [--scale S] [--format F] [--include-input] -o OUT.zip
    xenon repro BUNDLE.zip [--input FILE] [--force]
    xenon edit FILE --txn TXN.json [-o OUT.pptx | --dry-run] [--json]
    xenon timeline FILE [--slide N] [--json]
    xenon schema --kind report|modelview|ir|changeset|lossreport|frames-metadata|version|error [--json]
    xenon version

    FILE           path to a .pptx package, or \"-\" to read it from stdin
                   (render/open/inspect/verify/thumbnails/serialize/edit
                   only -- CLI-REQ-9; debug-bundle/repro/timeline still
                   require a real path)
    --slide N      1-based slide index (default: 1, the first slide)
    --all          render every slide (mutually exclusive with --slide);
                   with --format pdf, combines every slide into ONE
                   multi-page PDF at -o (a file, not a directory);
                   otherwise renders OUTDIR/slideNNN.{png,jpeg}
    --fail-fast    with --all, stop at the first slide that fails to
                   render instead of continuing past it (ignored without
                   --all; has no additional effect with --format pdf,
                   which already always stops at the first failure --
                   see crates/xenon-cli/src/main.rs's own doc comment)
    --scale S      render-scale k as a decimal string, e.g. \"1.5\" (default:
                   \"1.0\"); mutually exclusive with --thumb-edge
    --thumb-edge PX  (render only) longest-edge target in device pixels;
                   resolved to the equivalent --scale decimal string up
                   front via the same thumbnail_scale_fx arithmetic
                   \"xenon thumbnails\"' own --px already uses (deck-level
                   p:sldSz, no-upscale floor at one Q16.16 tick -- see
                   xenon_core::engine::resolve_thumb_edge_scale's own doc
                   comment); mutually exclusive with --scale; must be a
                   positive pixel count (SPEC-05 RN-REQ-8)
    --format F     output encode format, \"png\", \"jpeg\", or \"pdf\" (default:
                   \"png\" -- every invocation that never passes this flag
                   renders exactly as before this flag existed)
    -o, --out P    output path (single-slide mode, or --all --format pdf:
                   exactly the file named, whatever its extension --
                   --format controls the actual bytes written, not this
                   path) or output directory (--all mode without
                   --format pdf, created if missing); required
    --json         (open/inspect/verify only) print the summary/model-view/
                   SPEC-06 report as one JSON document on stdout instead of
                   human-readable lines
    --fail-on L    (verify only) lowest diagnostic severity that makes the
                   process exit 1, one of \"error\" (default), \"warning\",
                   \"info\", or \"never\" (never gate). A verify run that
                   finds diagnostics is still a SUCCESSFUL run: it exits
                   0 or 1 per this threshold, never 2 (SPEC-11's
                   xenon-verify(1) EXIT STATUS block)
    --px PX        (thumbnails only) longest-edge target in device pixels;
                   passed straight through to Engine::thumbnail_png as
                   {\"max_edge\":PX} (SPEC-05 RN-REQ-8: never upscales,
                   never post-downsamples). OMITTED means the ENGINE's own
                   default applies -- this CLI does not carry a second copy
                   of that number, nor of RN-REQ-8's \"PX <= 0 is
                   E_INVALID_ARG\" rule (the engine refuses, the CLI
                   reports)
    --check        (serialize only) round-trip and report, write nothing;
                   mutually exclusive with -o
    --json         (open/inspect/serialize/edit only) print the summary /
                   model-view / loss report / apply_transaction result as
                   one JSON document on stdout instead of human-readable
                   lines
    --op OP        (debug-bundle only) which operation to capture, 'render'
                   (default) or 'verify' -- 'verify' runs
                   xenon_core::verify::verify_document instead of a render
                   and writes report.json into the bundle (SPEC-19
                   OBS-REQ-7); --slide/--scale/--format are rejected
                   together with '--op verify' (verify_document has no
                   such options)
    --include-input (debug-bundle only) bundle the input deck itself under
                   input/deck.pptx; ABSENT by default (SPEC-19 OBS-REQ-7 --
                   privacy-safe reproducible bug reports)
    --input FILE   (repro only) re-supply the deck a bundle built without
                   --include-input; checked against the bundle's own
                   recorded input SHA-256, never trusted blindly
    --force        (repro only) proceed despite an engine-version mismatch
                   between the bundle and this binary (SPEC-19 Edge cases)
    --txn TXN.json (edit only) path to a JSON file holding the transaction
                   ({\"ops\":[...]}) passed verbatim to
                   Engine::apply_transaction; NOT a literal JSON value on
                   the command line (SPEC-11's own --txn TXN.json citation
                   names a file)
    --dry-run      (edit only) apply_transaction runs for real against a
                   private, process-local Engine and its result JSON
                   prints, but nothing is written to -o; mutually
                   exclusive with -o. A REJECTED transaction under
                   --dry-run exits 1 (SPEC-11's own edit citation),
                   narrower than every other command's usual 2-or-3 split
                   -- see crates/xenon-cli/src/main.rs's own doc comment
    --kind K       (schema only) which JSON Schema document to print; only
                   \"error\" is actually published today -- every other
                   kind prints a checked reason to stderr and exits 2
                   (xenon_core::schema's own module doc comment has the
                   full repository-wide search behind this)
    --kind K       (inspect only) switches to the Engine::model_view
                   passthrough, sending the query {\"kind\":K}; K is one of
                   API-REQ-4/5's six kinds (document/slide/shape/text/
                   diagnostics/fonts) or \"meta\" -- the engine, not this
                   CLI, validates K and reports E_QUERY with the supported
                   list for anything else; mutually exclusive with --query;
                   ABSENT (with --query also absent) keeps today's fixed
                   slide/master/notes-master view
    --query JSON   (inspect only) switches to the same Engine::model_view
                   passthrough as --kind, sending JSON verbatim and
                   unvalidated by this file -- the only way to reach
                   \"slide\"/\"shape\"/\"text\"'s required index/object_id
                   or \"diagnostics\"' filters, none of which this CLI adds
                   dedicated flags for; mutually exclusive with --kind
    --paginate     (inspect only) requires --kind or --query naming a
                   LIST-shaped model_view kind (\"document\" or
                   \"diagnostics\" -- App L C.14: \"model_view: per page
                   item batch (list kinds), single check (scalar kinds)\");
                   a scalar kind (meta/slide/shape/text), or --paginate with
                   neither --kind nor --query, is a usage error (exit 3).
                   Streams NDJSON pages on stdout (CLI-REQ-8 framing:
                   start/page/page_error/done, one JSON object per line,
                   \"event\" on every line) instead of the single JSON
                   document --kind/--query alone print; unconditional on
                   --json, same \"no separate human form\" posture --kind
                   alone already has

`debug-bundle --op verify` covers SPEC-19 OBS-REQ-7's `report.json` member
(a real xenon_core::verify::verify_document run); `debug-bundle --op render`
now also writes `stage_trace.json`, the OBS-REQ-6 render trace of that exact
captured render (there is no `--debug-trace` flag: a bundle is the only
place a trace is produced so far -- see crates/xenon-core/src/trace.rs).
`xenon repro` reproduces either op automatically from the bundle's own
recorded manifest.json 'op' field -- no --op flag needed on repro itself.

`verify` reports only the diagnostic classes this engine actually
implements (`off-slide`, `broken-reference`); a clean report is not a
clean bill of health for the seven classes that do not exist yet, and
SPEC-11's own --no-raster/--reference/--checks/--tolerances/
--limits-profile/--bundle flags are rejected rather than accepted as
no-ops -- see crates/xenon-cli/src/main.rs's own doc comment.

`serialize`'s loss report is NOT a verified-clean result: no loss detector
runs, the report is a fixed constant labelled \"detector\":\"not-run\", and
SPEC-11's \"exit 1 if unexplained > 0\" gate consequently cannot fire. The
full statement is printed to stderr on every successful `serialize` run.

`edit` reaches Engine::apply_transaction, whose op grammar covers all 23 of
xenon_model::edit's write primitives (set_run_text,
set_shape_transform, reset_all, add_shape, delete_shape, set_run_style,
set_paragraph_align, set_shape_fill, reorder_shape_z, duplicate_shape,
set_shape_line, insert_paragraph, delete_paragraph, insert_run,
delete_run, set_run_hyperlink, set_paragraph_bullet, set_shape_shadow,
group_shapes, ungroup_shapes, set_slide_background, add_title, add_slide --
DM-REQ-17's own whitelist plus the growth that requirement itself provides
for, not a limit this CLI invented); --changeset-out is not implemented and is
rejected as an unrecognized flag (exit 3) -- see crates/xenon-cli/src/main.rs's own
doc comment for why.

`timeline`'s IR document is PARTIAL: xenon-anim's compiler does not model
edges or per-node effect/class classification, so those fields never
appear regardless of what the slide actually authors. The slide's
transition IS real (plain or PowerPoint's mc:AlternateContent form), and
so are media_deps[]/requires_media_runtime (populated from p:audio/
p:video media triggers, including broken ones). The full statement is
printed to stderr on every successful `timeline` run.

`schema --kind K` publishes exactly one kind today, `error` -- every other
kind SPEC-11/CLI-REQ-10 name (report, modelview, ir, changeset, lossreport,
frames-metadata, version) prints a checked, kind-specific reason to stderr
and exits 2 rather than a fabricated document; no `.schema.json` artifact
exists anywhere in this repository (xenon_core::schema's own module doc
comment records the repository-wide search).

Only `render` (single-slide or --all batch), `thumbnails`, `serialize`,
`open`, `inspect`, `verify`, `debug-bundle`, `repro`, `edit`, `timeline`,
`schema`, and `version` exist so far -- see
crates/xenon-cli/src/main.rs's own doc comment for the SPEC-11 subset
this covers.";

fn main() -> ExitCode {
    let _obs_guard = obs::install_from_env(env!("CARGO_PKG_VERSION"));
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("render") => run_render(&args[1..]),
        Some("thumbnails") => run_thumbnails(&args[1..]),
        Some("serialize") => run_serialize(&args[1..]),
        Some("open") => run_open(&args[1..]),
        Some("inspect") => run_inspect(&args[1..]),
        Some("verify") => run_verify(&args[1..]),
        Some("debug-bundle") => run_debug_bundle(&args[1..]),
        Some("repro") => run_repro(&args[1..]),
        Some("edit") => run_edit(&args[1..]),
        Some("timeline") => run_timeline(&args[1..]),
        Some("schema") => run_schema(&args[1..]),
        Some("version") => run_version(),
        Some("--help") | Some("-h") => {
            eprintln!("{USAGE}");
            ExitCode::SUCCESS
        }
        None => {
            eprintln!("xenon: no command given\n{USAGE}");
            ExitCode::from(3)
        }
        Some(other) => {
            eprintln!("xenon: unknown command {other:?}\n{USAGE}");
            ExitCode::from(3)
        }
    }
}

/// SPEC-18 REL-REQ-8 (`specs/spec18.tex` line 16): "schema versions
/// (report/ModelView/IR/changeset) evolve per their own rules and are
/// printed by `xenon version`." Until this run that half of the sentence
/// was simply not true: `run_version` printed the engine version and
/// nothing else (see this doc comment's own prior text, kept below for the
/// record of what changed and why). The four values REL-REQ-8 asks for
/// were not missing from the workspace -- [`xenon_core::schema::
/// SCHEMA_VERSIONS`]'s own doc comment traces each one to the exact
/// constant its emitter already stamps into real documents -- `xenon
/// version` simply never read them. This is that wiring.
///
/// **Format, and the open question it does not resolve.** REL-REQ-8 says
/// only that the four values must be *printed*; it gives no shape. A
/// `key=value, key=value` line keeps the four names next to their values
/// without inventing a JSON envelope this command does not otherwise
/// emit -- `xenon-core::schema::SCHEMA_KINDS`'s own `"version"` row still
/// correctly reports no JSON document exists for this command; only its
/// stale "one human-readable line" phrasing needed updating (see that
/// row's own comment, adjusted in the same change as this function).
/// `specs/spec11.tex`'s CLI-REQ-6 separately asks `--version` to print an
/// "engine + schema versions triple" -- three values, not REL-REQ-8's four
/// -- and CLI-REQ-10 names a still-different six-kind schema list; this
/// function does not attempt to reconcile either against REL-REQ-8, for
/// the same reason [`xenon_core::schema::SchemaVersions`]'s own doc
/// comment gives: three specs already disagree with each other here
/// (`docs/Gaps.md`'s spec18/REL-REQ-8 entry), and picking a winner is a
/// spec-reconciliation decision, not this wiring task's to make silently.
/// What changed here is narrowly REL-REQ-8's own sentence: the four named
/// schema versions are now genuinely printed, by their own real constants,
/// every time `xenon version` runs.
///
/// **What this still does not print**: [`xenon_core::error::
/// ERROR_SCHEMA_VERSION`] (the one schema `xenon schema` actually
/// publishes as a document) is not one of REL-REQ-8's four named kinds --
/// `xenon schema --kind error` remains where a caller finds that number,
/// unchanged from before this run.
fn run_version() -> ExitCode {
    let v = xenon_core::schema::SCHEMA_VERSIONS;
    println!("xenon {}", env!("CARGO_PKG_VERSION"));
    println!(
        "schema versions (REL-REQ-8): report={}, modelview={}, ir={}, changeset={} \
         (run `xenon schema --kind error` for the one published JSON schema, see CLI-REQ-10)",
        v.report, v.modelview, v.ir, v.changeset
    );
    ExitCode::SUCCESS
}

/// CLI-REQ-9: `-` as a `FILE` argument means "read the package from stdin"
/// instead of opening a named path. Shared by every subcommand whose `FILE`
/// argument names a `.pptx` package to read (`render`, `open`, `inspect`,
/// `verify`, `thumbnails`, `serialize`, `edit`) so the stdin-vs-path branch
/// exists in exactly one place rather than drifting across seven
/// near-identical copies of it.
///
/// Returns the exact same `io::Result<Vec<u8>>` shape `fs::read` already
/// does, so every existing call site's `match fs::read(&parsed.file) { Ok(b)
/// => ..., Err(e) => ... }` arm needs no change beyond the function name --
/// an I/O failure reading stdin reaches the identical "cannot read {file:?}:
/// {e}" / exit-4 path a not-found file already takes, not a new ad hoc one.
/// Empty or malformed stdin is not an I/O error at all here: `read_to_end`
/// still returns `Ok` with a short/garbage byte vector, and that vector
/// fails later at the same engine-level open/parse call a corrupt on-disk
/// file would, with the same `E_*` diagnostic -- this function has no
/// opinion on package validity, exactly like `fs::read` never did.
fn read_input_bytes(path: &str) -> io::Result<Vec<u8>> {
    if path == "-" {
        let mut buf = Vec::new();
        io::stdin().read_to_end(&mut buf)?;
        Ok(buf)
    } else {
        fs::read(path)
    }
}

struct OpenArgs {
    file: String,
    json: bool,
}

/// Hand-rolled flag parsing, same posture as [`parse_render_args`]'s own
/// doc comment (no `clap` without its own dependency intake first).
fn parse_open_args(args: &[String]) -> Result<OpenArgs, String> {
    let mut file: Option<String> = None;
    let mut json = false;

    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            // CLI-REQ-9: a literal "-" names stdin, not a flag -- caught
            // here, before the generic `starts_with('-')` flag-rejection
            // arm below would otherwise swallow it as an unrecognized
            // flag (a real bug this exact ordering fixes: a bare "-"
            // starts with '-' too). Guarded on `file.is_none()` so a
            // SECOND bare "-" (FILE already set) still falls through to
            // the same "extra argument" rejection every other repeated
            // positional gets.
            "-" if file.is_none() => file = Some("-".to_string()),
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            positional if file.is_none() => file = Some(positional.to_string()),
            extra => return Err(format!("unexpected extra argument {extra:?}")),
        }
    }

    let file = file.ok_or_else(|| "missing required FILE argument".to_string())?;
    Ok(OpenArgs { file, json })
}

/// `xenon open FILE [--json]` (SPEC-11's own command reference row) --
/// see this module's own top-of-file doc comment for the exact scope this
/// covers and does not. Exit codes: 0 (opens cleanly), 2
/// (`Package::open` failed -- an `E_*`-named engine finding), 3 (usage:
/// missing/extra args, unrecognized flag), 4 (the input file itself could
/// not be read -- an invocation/IO problem the engine never got to look
/// at, same v1.9-exit-code-matrix precedent `run_render`'s own
/// `cli_render_error_exit_code` doc comment already applies for a
/// not-found `FILE`).
fn run_open(args: &[String]) -> ExitCode {
    let parsed = match parse_open_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon open: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon open: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let summary = match open_summary(&bytes) {
        Ok(s) => s,
        Err(e) => {
            // CLI-REQ-2: exit-2 failures name an E_* code on stderr --
            // `CliOpenError`'s own `Display` already does this (it wraps
            // `PackageError`, whose `Display` emits `E_MALFORMED_REQUIRED`
            // or the container layer's own `E_NOT_OPC`/`E_ENCRYPTED`/
            // `E_RESOURCE`). Under `--json`, the same failure's API-REQ-27
            // record also goes to stdout (SPEC-11's own "Self-contained
            // machine-output contract" -- see this module's top-of-file
            // doc comment, `open`'s own paragraph, for the gap this
            // closes); the stderr line above is unchanged either way.
            emit_json_error_record(parsed.json, &e.record());
            eprintln!("xenon open: {e}");
            return ExitCode::from(2);
        }
    };

    if parsed.json {
        // Hand-rolled, not a `serde_json` value: every field here is
        // either a plain integer or one of `PackageVariant`'s three fixed
        // strings, so there is no untrusted text needing escaping, and a
        // new JSON dependency needs its own ARCH-REQ-9/18 intake first
        // (same posture this crate's own `Cargo.toml` doc comment already
        // states for `clap`). CLI-INV-2: identical input bytes always
        // produce this exact same string.
        println!(
            "{{\"slides\":{},\"parts\":{},\"variant\":\"{}\"}}",
            summary.slides, summary.parts, summary.variant
        );
    } else {
        println!(
            "opened {}: {} slide(s), {} part(s), variant {}",
            parsed.file, summary.slides, summary.parts, summary.variant
        );
    }
    ExitCode::SUCCESS
}

/// Minimal, allocation-cheap JSON string escaper (RFC 8259 `string`
/// production) -- `inspect`'s own JSON shape embeds real,
/// package-authored part names verbatim, unlike `open`'s own
/// `{slides,parts,variant}` shape where every field is a plain integer or
/// one of three fixed ASCII strings needing no escaping at all (see that
/// call site's own comment). No `serde_json`: a new JSON dependency needs
/// its own ARCH-REQ-9/18 intake first, same posture this crate's
/// `Cargo.toml` doc comment already states for `clap`.
fn json_escape_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

struct InspectArgs {
    file: String,
    json: bool,
    /// `--kind K` (SPEC-11 v1.9 EXPANSION: `--query JSON | --kind K ...`).
    /// `Some` switches `run_inspect` to the `Engine::model_view`
    /// passthrough; mutually exclusive with `query`, enforced below.
    kind: Option<String>,
    /// `--query JSON` -- the other half of the same alternative; the
    /// caller's raw JSON, kept as typed (not parsed here at all).
    query: Option<String>,
    /// `--paginate` -- switches the `--kind`/`--query` passthrough from
    /// printing one JSON document to streaming NDJSON pages
    /// ([`run_inspect_paginate`]). A bare flag, no value; requires `kind`
    /// or `query` to also be present and to name a list-shaped kind
    /// (checked in `run_inspect`, not here -- see this module's own
    /// top-of-file doc comment for why that check needs the resolved
    /// `query_json`, which this function alone cannot produce for the
    /// `--query` case without a real JSON parse).
    paginate: bool,
}

/// Hand-rolled flag parsing, same value-taking-flag shape
/// [`parse_timeline_args`]/[`parse_schema_args`] already use (an indexed
/// `while` loop, since `--kind`/`--query` each consume a second `args[]`
/// slot `parse_open_args`'s simpler `for` loop never needed).
fn parse_inspect_args(args: &[String]) -> Result<InspectArgs, String> {
    let mut file: Option<String> = None;
    let mut json = false;
    let mut kind: Option<String> = None;
    let mut query: Option<String> = None;
    let mut paginate = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--paginate" => paginate = true,
            "--kind" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--kind requires a value".to_string())?;
                kind = Some(v.clone());
            }
            "--query" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--query requires a value".to_string())?;
                query = Some(v.clone());
            }
            // CLI-REQ-9: same "-" carve-out as `parse_open_args`'s own --
            // see that function's comment for why the ordering matters.
            "-" if file.is_none() => file = Some("-".to_string()),
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            positional if file.is_none() => file = Some(positional.to_string()),
            extra => return Err(format!("unexpected extra argument {extra:?}")),
        }
        i += 1;
    }

    let file = file.ok_or_else(|| "missing required FILE argument".to_string())?;
    if kind.is_some() && query.is_some() {
        // SPEC-11's own grammar line spells this as an alternative
        // (`--query JSON | --kind K ...`), not a combinable pair.
        return Err(
            "--kind and --query are mutually exclusive (SPEC-11: `--query JSON | --kind K`)"
                .to_string(),
        );
    }
    Ok(InspectArgs {
        file,
        json,
        kind,
        query,
        paginate,
    })
}

/// The `query_json` this invocation's `--kind`/`--query` flags resolve to,
/// or `None` when neither was given -- [`run_inspect`]'s own cue to fall
/// back to the pre-existing fixed slide/master/notes-master view instead
/// of the `Engine::model_view` passthrough. `--kind K` becomes the
/// one-field envelope `{"kind":K}` (escaped through the same
/// [`json_escape_string`] `run_inspect`'s own fixed-view JSON already
/// uses); `--query JSON` passes through verbatim, unparsed and
/// unvalidated here -- `Engine::model_view` is the sole validator for
/// both, so this function never needs to know the six-kind list itself.
fn inspect_query_json(parsed: &InspectArgs) -> Option<String> {
    match (&parsed.kind, &parsed.query) {
        (Some(kind), None) => Some(format!("{{\"kind\":\"{}\"}}", json_escape_string(kind))),
        (None, Some(query)) => Some(query.clone()),
        (None, None) => None,
        // Unreachable: `parse_inspect_args` already rejects this combination.
        (Some(_), Some(_)) => unreachable!("--kind and --query are mutually exclusive"),
    }
}

/// `xenon inspect FILE [--json]` / `xenon inspect FILE [--query JSON |
/// --kind K] [--paginate]` (SPEC-11 v1.9 expansion's own command reference
/// row) -- see [`xenon_core::inspect`]'s own module doc comment and this
/// module's own top-of-file doc comment (the original gap note, the entry
/// closing it for `--kind`/`--query`, and the later entry closing it for
/// `--paginate`) for the exact scope this covers and does not. Exit codes:
/// 0 (opens cleanly / `model_view` answered / paginated stream completed
/// with every page fetched), 1 is never used by this command (no
/// findings/threshold concept applies to a read-only view), 2
/// (`Package::open` failed, or -- `--kind`/`--query`/`--paginate` only --
/// `Engine::model_view` itself returned `E_QUERY` at any point, including
/// mid-stream under `--paginate`; both are `E_*`-named engine findings), 3
/// (usage: missing/extra args, unrecognized flag, `--kind`/`--query` both
/// given, or -- `--paginate` only -- neither `--kind` nor `--query` given,
/// or the resolved kind is not list-shaped, [`PAGINATED_MODEL_VIEW_KINDS`]),
/// 4 (the input file itself could not be read -- the identical
/// v1.9-exit-code-matrix precedent `run_open`'s own doc comment already
/// applies).
fn run_inspect(args: &[String]) -> ExitCode {
    let parsed = match parse_inspect_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon inspect: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    // `--paginate`: dispatched before the ordinary `--kind`/`--query`
    // passthrough below (returns from this branch unconditionally, same
    // "handled here, does not fall through" shape that passthrough
    // itself already has beneath the fixed-view path) -- see this
    // module's own top-of-file doc comment for the two judgment calls
    // this branch encodes (which kinds are eligible, and why the check
    // happens before any file is opened).
    if parsed.paginate {
        return run_inspect_paginate_command(&parsed);
    }

    // SPEC-11 v1.9 EXPANSION's `--query JSON | --kind K` alternative: a
    // thin `Engine::model_view` passthrough, dispatched here and returned
    // from before this function's own pre-existing fixed-view code path
    // below -- which stays byte-for-byte unchanged beneath this branch, so
    // today's no-flag behavior cannot regress.
    if let Some(query_json) = inspect_query_json(&parsed) {
        let bytes = match read_input_bytes(&parsed.file) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("xenon inspect: cannot read {:?}: {e}", parsed.file);
                return ExitCode::from(4);
            }
        };
        let mut engine = match open_engine_for(&bytes) {
            Ok(e) => e,
            Err(e) => {
                let code = xn_error_exit_code(&e);
                emit_json_error_record(parsed.json, e.record());
                eprintln!("xenon inspect: {e}");
                return ExitCode::from(code);
            }
        };
        return match engine.model_view(&query_json) {
            Ok(doc) => {
                // Verbatim engine JSON, one document, nothing else
                // (CLI-REQ-3/8) -- same "no separate human form exists"
                // posture `run_timeline`/`run_schema` already take for
                // their own single-shape outputs; unconditional on
                // `parsed.json`, for the same reason.
                println!("{doc}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                let code = xn_error_exit_code(&e);
                eprintln!("xenon inspect: {e}");
                ExitCode::from(code)
            }
        };
    }

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon inspect: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let view = match inspect_view(&bytes) {
        Ok(v) => v,
        Err(e) => {
            // CLI-REQ-2: exit-2 failures name an E_* code on stderr, same
            // as `run_open`'s own identical handling -- including the
            // `--json` error-0.1 record now closing the identical gap
            // `run_open` itself just closed.
            emit_json_error_record(parsed.json, &e.record());
            eprintln!("xenon inspect: {e}");
            return ExitCode::from(2);
        }
    };

    if parsed.json {
        // One JSON document on stdout, nothing else (CLI-REQ-8); the
        // shape is a documented, narrower-than-SPEC-11-schema surface --
        // see this module's own top-of-file doc comment.
        let mut out = String::from("{\"slides\":[");
        for (i, slide) in view.slides.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let layout = match &slide.layout_part_name {
                Some(name) => format!("\"{}\"", json_escape_string(name)),
                None => "null".to_string(),
            };
            out.push_str(&format!(
                "{{\"index\":{},\"id\":\"{}\",\"part_name\":\"{}\",\"layout_part_name\":{}}}",
                i + 1,
                slide.id.to_hex(),
                json_escape_string(&slide.part_name),
                layout,
            ));
        }
        out.push_str("],\"masters\":[");
        for (i, master) in view.masters.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"index\":{},\"id\":\"{}\",\"part_name\":\"{}\"}}",
                i + 1,
                master.id.to_hex(),
                json_escape_string(&master.part_name),
            ));
        }
        out.push_str("],\"notes_master\":");
        match &view.notes_master {
            Some(nm) => out.push_str(&format!(
                "{{\"id\":\"{}\",\"part_name\":\"{}\"}}",
                nm.id.to_hex(),
                json_escape_string(&nm.part_name),
            )),
            None => out.push_str("null"),
        }
        out.push('}');
        println!("{out}");
    } else {
        println!(
            "inspected {}: {} slide(s), {} master(s), notes-master: {}",
            parsed.file,
            view.slides.len(),
            view.masters.len(),
            if view.notes_master.is_some() {
                "yes"
            } else {
                "no"
            }
        );
        for (i, slide) in view.slides.iter().enumerate() {
            println!(
                "  slide {}: id={} part={} layout={}",
                i + 1,
                slide.id.to_hex(),
                slide.part_name,
                slide.layout_part_name.as_deref().unwrap_or("(none)"),
            );
        }
        for (i, master) in view.masters.iter().enumerate() {
            println!(
                "  master {}: id={} part={}",
                i + 1,
                master.id.to_hex(),
                master.part_name,
            );
        }
        if let Some(nm) = &view.notes_master {
            println!(
                "  notes-master: id={} part={}",
                nm.id.to_hex(),
                nm.part_name
            );
        }
    }
    ExitCode::SUCCESS
}

/// `xenon inspect --paginate`'s internal page size (items per `model_view`
/// call / per `"page"` NDJSON frame) -- one CLI-owned constant, not a
/// user-facing flag (SPEC-11's own grammar line names no such flag, only
/// `[--paginate]`, a bare switch).
///
/// **The design decision this module's own top-of-file doc comment names
/// and this constant is the concrete answer to.** App L C.14's poll-point
/// map names `model_view`'s own granularity for list kinds as "per page
/// item batch" -- i.e. in this spec's own vocabulary, "a page" *is* the
/// unit `model_view` would poll a cancellation token at, if one were
/// threaded through it (`crate::cancel`'s module doc comment: `model_view`
/// polls nothing today, an honestly-scoped gap, not a mechanism this run
/// invents). Choosing a page size therefore doubles as choosing that
/// granularity ahead of any future wiring, which argues for *smaller*
/// pages -- each one bounded, fast to serialize, and (per C.14's own
/// worst-case-bound argument for other operations) individually cheap
/// regardless of how large the full deck's item count is. `10` is picked
/// as a conservative, round default in that spirit: small enough that no
/// single `model_view` call or NDJSON line is ever large just because the
/// underlying list is, large enough to avoid degenerate one-item-per-line
/// overhead for a realistic deck's diagnostics or part inventory. It is
/// not tuned to any one test fixture's item count (`minimal.pptx`'s real
/// 11-part inventory splitting into a 10-item and a 1-item page under this
/// default is a consequence of that fixture's own real part count, useful
/// for this crate's own integration tests, not the reason `10` was
/// chosen).
const INSPECT_PAGE_SIZE: usize = 10;

/// `--paginate`'s own pre-flight usage checks (SPEC-11's grammar names
/// `--paginate` as compatible with either half of `--query JSON | --kind
/// K`, so this accepts both, exactly like `inspect_query_json` does for
/// the non-paginated passthrough) plus the real file-open, kept out of
/// [`run_inspect`] itself only to keep that function's own top-level
/// branch structure flat. Everything checked here happens **before any
/// file is opened** -- both because these are genuine usage mistakes
/// (SPEC-11's exit-code matrix slot 3, the same "checked before any I/O"
/// posture `parse_inspect_args`'s own `--kind`/`--query` mutual-exclusion
/// check already has), and because once real NDJSON output starts
/// (`start`, [`run_inspect_paginate`]) there is no way to retract it and
/// report a usage error instead.
///
/// # Errors / exit codes
/// 3 when `--paginate` was given with neither `--kind` nor `--query` (no
/// kind to page over at all -- the fixed default view has no `model_view`
/// shape, pagination-or-not), or when the resolved kind is not one of
/// [`PAGINATED_MODEL_VIEW_KINDS`] (this module's own top-of-file doc
/// comment states why that is a usage error, not an engine query
/// forwarded and left to fail). A malformed `--query` envelope maps
/// through [`xn_error_exit_code`] like every other engine-shaped error in
/// this file (in practice always `E_QUERY`, exit 2) -- it is the same
/// malformed-request problem `Engine::model_view` itself would report had
/// `--paginate` been omitted, not a new usage-error case invented for
/// this flag. 4 when the file itself cannot be read; 2 when
/// `Package::open` fails.
fn run_inspect_paginate_command(parsed: &InspectArgs) -> ExitCode {
    let Some(query_json) = inspect_query_json(parsed) else {
        eprintln!(
            "xenon inspect: --paginate requires --kind K or --query JSON (SPEC-11: \
             `xenon inspect FILE [--query JSON | --kind K ...] [--paginate]`)\n{USAGE}"
        );
        return ExitCode::from(3);
    };

    let kind = match model_view_query_kind(&query_json) {
        Ok(k) => k,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            eprintln!("xenon inspect: {e}");
            return ExitCode::from(code);
        }
    };
    if !PAGINATED_MODEL_VIEW_KINDS.contains(&kind.as_str()) {
        eprintln!(
            "xenon inspect: --paginate only supports list-shaped model_view kinds ({}); \
             {kind:?} is not one of them (App L C.14: \"model_view: per page item batch \
             (list kinds), single check (scalar kinds)\")\n{USAGE}",
            PAGINATED_MODEL_VIEW_KINDS.join(", "),
        );
        return ExitCode::from(3);
    }

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon inspect: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };
    let mut engine = match open_engine_for(&bytes) {
        Ok(e) => e,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            // Package-open failure happens before any NDJSON `start`
            // frame -- ordinary single-document error handling, same as
            // the non-paginated `--kind`/`--query` passthrough's own
            // identical branch a few lines up, not a streaming-mode
            // error frame (there is no stream to be "mid" of yet).
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon inspect: {e}");
            return ExitCode::from(code);
        }
    };

    run_inspect_paginate(&mut engine, &kind, &query_json)
}

/// Inject this page's `offset`/`limit` into an already-resolved
/// `query_json` envelope, overriding any `offset`/`limit` it already
/// carries while leaving every other field -- including kind-specific
/// filters like `"diagnostics"`' own `min_severity`, which a real
/// `--query --paginate` caller may have supplied -- exactly as written.
///
/// **Why textual splice, not a JSON merge.** `query_json` is known
/// well-formed here (the caller already ran it through
/// [`xenon_core::inspect::model_view_query_kind`] successfully, which
/// only returns `Ok` for exactly one well-formed top-level JSON object
/// with nothing trailing it) -- so its trimmed form ends in exactly one
/// `}`, unambiguously. Appending `,"offset":O,"limit":L` immediately
/// before that closing brace produces a second, *later* `"offset"`/
/// `"limit"` occurrence if the caller's own JSON already had one; the
/// engine's own query-envelope reader
/// (`xenon_core::model_view::extract_top_level_raw`'s documented
/// last-wins duplicate-key rule) resolves that in favor of this
/// injected, later pair, so this page's own values always win without
/// this function needing to find and remove any pre-existing occurrence
/// itself -- one guaranteed-safe append, not a second JSON parser.
///
/// # Panics
/// If `query_json` does not end (after trailing whitespace) in `}` --
/// unreachable from [`run_inspect_paginate_command`]'s own call site,
/// which only ever calls this after [`xenon_core::inspect::
/// model_view_query_kind`] already proved that invariant.
fn inject_pagination(query_json: &str, offset: usize, limit: usize) -> String {
    let trimmed = query_json.trim_end();
    assert!(
        trimmed.ends_with('}'),
        "inject_pagination: query_json must already be a well-formed JSON object \
         (caller must validate via model_view_query_kind first): {query_json:?}"
    );
    let body = &trimmed[..trimmed.len() - 1];
    format!("{body},\"offset\":{offset},\"limit\":{limit}}}")
}

/// The real `--paginate` page loop: repeated [`Engine::model_view`] calls
/// over `base_query_json` (already known well-formed and to name a
/// [`PAGINATED_MODEL_VIEW_KINDS`] `kind`, both checked by
/// [`run_inspect_paginate_command`] before this is ever called), each
/// page's `offset` advanced by [`INSPECT_PAGE_SIZE`], printed as one
/// NDJSON frame per line (App L C.12's framing rule, restated in this
/// spec's own "Self-contained machine-output contract" section): a
/// `"start"` frame first, one `"page"` frame per successful `model_view`
/// call (verbatim engine JSON nested under `"data"` -- CLI-REQ-3's
/// "engine JSON verbatim" discipline extended to a streaming frame,
/// exactly the way C.12's own render example nests an `error-0.1` record
/// under `slide_error`'s own `"error"` field), and a `"done"` frame last,
/// exactly once, whose `"exit"` field is always the same code this
/// function itself returns (C.12: "`done.exit` equal to the process exit
/// code, pipelines can act before process teardown").
///
/// **Always at least one page, even for an empty result set.** The first
/// `model_view` call happens unconditionally; a `total:0` response (e.g.
/// `"diagnostics"` before any `verify` call on this same `Engine` --
/// `Engine::model_view_diagnostics`'s own doc comment) still gets one
/// `"page"` frame reporting that emptily, not zero page frames left for a
/// consumer to infer from their absence.
///
/// **A `model_view` error at any page (including the first) ends the
/// stream honestly, not silently.** Pagination here is a strictly
/// sequential walk over contiguous, caller-controlled `offset` values
/// into a real, already-open `Engine` -- unlike `render --all`'s
/// independent per-slide attempts, one page failing gives no reason to
/// expect a later page would succeed, so this does not attempt to
/// "continue past" a failure the way that command's own `--fail-fast`
/// paragraph describes for itself. Instead: one `"page_error"` frame
/// (the real `error-0.1` record nested under `"error"`, C.12's own
/// `slide_error` shape generalized) immediately followed by `"done"`,
/// both before this function returns.
fn run_inspect_paginate(engine: &mut Engine, kind: &str, base_query_json: &str) -> ExitCode {
    println!(
        "{{\"event\":\"start\",\"command\":\"inspect\",\"kind\":\"{}\"}}",
        json_escape_string(kind)
    );

    let mut offset = 0usize;
    let mut page_index: u64 = 0;
    loop {
        let page_query = inject_pagination(base_query_json, offset, INSPECT_PAGE_SIZE);
        match engine.model_view(&page_query) {
            Ok(doc) => {
                println!("{{\"event\":\"page\",\"index\":{page_index},\"data\":{doc}}}");
                page_index += 1;
                let Some(total) = model_view_response_total(&doc) else {
                    // Unreachable for a real `PAGINATED_MODEL_VIEW_KINDS`
                    // response (both always carry a "total" field, see
                    // `model_view_response_total`'s own doc comment) --
                    // treated as "no more pages" rather than looping
                    // forever or panicking on an internal-contract
                    // violation this function did not itself cause.
                    break;
                };
                offset += INSPECT_PAGE_SIZE;
                if offset >= total {
                    break;
                }
            }
            Err(e) => {
                let code = xn_error_exit_code(&e);
                println!(
                    "{{\"event\":\"page_error\",\"index\":{page_index},\"error\":{}}}",
                    e.record()
                );
                println!("{{\"event\":\"done\",\"pages\":{page_index},\"exit\":{code}}}");
                eprintln!("xenon inspect: {e}");
                return ExitCode::from(code);
            }
        }
    }

    println!("{{\"event\":\"done\",\"pages\":{page_index},\"exit\":0}}");
    ExitCode::SUCCESS
}

/// SPEC-11's `--fail-on` threshold: the lowest diagnostic severity that
/// turns an otherwise-successful `verify` run into exit 1. See this
/// module's own top-of-file doc comment for why all four spellings are
/// accepted (SPEC-11 documents two different, non-identical value lists
/// for this one flag) and why `never` exists at all.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FailOn {
    Error,
    Warning,
    Info,
    Never,
}

fn parse_fail_on(value: &str) -> Result<FailOn, String> {
    match value {
        "error" => Ok(FailOn::Error),
        "warning" => Ok(FailOn::Warning),
        "info" => Ok(FailOn::Info),
        "never" => Ok(FailOn::Never),
        other => Err(format!(
            "--fail-on value {other:?} is not \"error\", \"warning\", \"info\", or \"never\""
        )),
    }
}

/// How many of the report's own diagnostics sit **at or above** the
/// `--fail-on` bar -- SPEC-11's exact phrase, and the reason this is a
/// cumulative sum rather than an equality test: the severity scale is
/// ordered (`xenon_verify::diagnostic::Severity`: `Error < Warning <
/// Info`), so `--fail-on warning` gates on errors as well as warnings,
/// and `--fail-on info` gates on any diagnostic at all. Reading
/// "at or above" as "of exactly this severity" is the natural misreading
/// and would let a deck full of errors pass `--fail-on warning`.
///
/// The counts are the report's own `summary` fields, not something this
/// CLI recomputes by walking `diagnostics[]` (CLI-INV-1) -- which also
/// means the gate uses the same post-truncation counts a consumer reading
/// the JSON sees (`xenon_verify::report::Summary`'s own doc comment:
/// "post-truncation counts", so `errors + warnings + infos ==
/// diagnostics.len()`).
fn findings_at_or_above(errors: u32, warnings: u32, infos: u32, fail_on: FailOn) -> u32 {
    match fail_on {
        FailOn::Never => 0,
        FailOn::Error => errors,
        FailOn::Warning => errors.saturating_add(warnings),
        FailOn::Info => errors.saturating_add(warnings).saturating_add(infos),
    }
}

struct VerifyArgs {
    file: String,
    json: bool,
    fail_on: FailOn,
}

/// Hand-rolled flag parsing, same posture as [`parse_open_args`]'s own
/// doc comment. Note what is deliberately *not* here: SPEC-11 also names
/// `--no-raster`, `--reference`, `--checks`, `--tolerances`,
/// `--limits-profile`, `--suppressions` and `--bundle` for this command,
/// and every one of them falls through to the `unrecognized flag` arm
/// (exit 3) rather than being accepted and ignored. See this module's own
/// top-of-file doc comment for why an accepted-but-inert flag is the
/// worse of the two honest options here.
fn parse_verify_args(args: &[String]) -> Result<VerifyArgs, String> {
    let mut file: Option<String> = None;
    let mut json = false;
    let mut fail_on: Option<FailOn> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--fail-on" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--fail-on requires a value".to_string())?;
                fail_on = Some(parse_fail_on(v)?);
            }
            // CLI-REQ-9: same "-" carve-out as `parse_open_args`'s own --
            // see that function's comment for why the ordering matters.
            "-" if file.is_none() => file = Some("-".to_string()),
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            positional if file.is_none() => file = Some(positional.to_string()),
            extra => return Err(format!("unexpected extra argument {extra:?}")),
        }
        i += 1;
    }

    let file = file.ok_or_else(|| "missing required FILE argument".to_string())?;
    // SPEC-11 states the default three independent times and agrees with
    // itself every time: the "Global flags" line ("default error"), the
    // CI usage example (`--fail-on error` spelled out), and the TOML
    // configuration reference (`fail_on = "error"`).
    Ok(VerifyArgs {
        file,
        json,
        fail_on: fail_on.unwrap_or(FailOn::Error),
    })
}

/// `xenon verify FILE [--json] [--fail-on LEVEL]` (SPEC-11's own command
/// reference row: "report JSON (`--json`) or human summary; exit per
/// `--fail-on`"). Thin wrapper over
/// [`xenon_core::verify::verify_document`] -- no detection, counting, or
/// report-shaping happens here (CLI-INV-1); see this module's own
/// top-of-file doc comment for why this entry point and not
/// [`xenon_core::engine::Engine::verify`], and for the five documented
/// ways this is narrower than SPEC-11's full `verify` citation.
///
/// **Exit codes, quoted from spec11.tex's generated `xenon-verify(1)`
/// EXIT STATUS block** (the one place the whole matrix is spelled for
/// this specific command): "0 operation succeeded; no findings at or
/// above `--fail-on` / 1 operation succeeded; findings at or above
/// `--fail-on` / 2 operation failed; an error record was emitted / 3
/// usage error 4 I/O error outside the engine". The v1.9 per-command
/// section agrees ("Exit: 0 clean (per `--fail-on`), 1 findings at/above
/// the bar, 2 operation error"), as does the "Exit-code matrix
/// (normative)" and the pipeline worked example's own case arms ("1
/// gates, 2 triages the *deck*, 3/4 triage the *pipeline*").
///
/// The distinction that matrix turns on, restated because inverting it is
/// the likely bug: **findings are not failures**. A deck whose report
/// carries three off-slide errors verified *successfully* -- the engine
/// did exactly what it was asked -- so it exits 1 (or 0 under `--fail-on
/// never`), and the full report still goes to stdout. Exit 2 is only for
/// a run that could not be performed at all, which for this command means
/// `Package::open` rejecting the input (`E_NOT_OPC`, `E_ENCRYPTED`,
/// `E_MALFORMED_REQUIRED`, `E_RESOURCE`) before any detector ran; there
/// is deliberately no path from a *finding* to exit 2, and none from a
/// malformed deck to exit 1. Exit 4 covers the file this process could
/// not even read, which the engine never saw -- the same
/// v1.9-matrix-over-"Edge cases" reading `run_open`'s own doc comment
/// already applies, and for the same reason.
fn run_verify(args: &[String]) -> ExitCode {
    let parsed = match parse_verify_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon verify: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon verify: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let report = match verify_document(&bytes) {
        Ok(r) => r,
        Err(e) => {
            // CLI-REQ-2: exit-2 failures name an E_* code on stderr.
            // `XnError`'s own `Display` is `{name} ({stage}): {message}`,
            // so this line leads with the catalog symbol without this
            // crate naming the type (which is why the grep-claim in
            // `xenon_core::error`'s own test doc comment -- "xenon-cli
            // never names XnError" -- stays true after this command
            // landed). Under `--json`, the same `XnError`'s own
            // pre-built API-REQ-27 record also goes to stdout -- the
            // identical gap `open`/`inspect` just closed, closed here too.
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon verify: {e}");
            return ExitCode::from(2);
        }
    };

    let gating = findings_at_or_above(
        report.summary.errors,
        report.summary.warnings,
        report.summary.infos,
        parsed.fail_on,
    );

    if parsed.json {
        // CLI-REQ-3/8: stdout is exactly this one document and nothing
        // else, and CLI-REQ-10's "no CLI-private JSON shapes" is honored
        // by emitting the engine's own canonical report bytes verbatim
        // rather than reformatting them. CLI-INV-2 follows from
        // `to_json_string` being canonical: same input, same flags, same
        // bytes.
        println!("{}", report.to_json_string());
    } else {
        println!(
            "verified {}: {} slide(s), {} error(s), {} warning(s), {} info(s)",
            parsed.file,
            report.document.slide_count,
            report.summary.errors,
            report.summary.warnings,
            report.summary.infos,
        );
        for d in &report.diagnostics {
            // Appendix E's own convention: slide 0 means the finding is
            // document-level (a broken relationship on presentation.xml,
            // say), not "slide zero".
            if d.slide == 0 {
                println!(
                    "  document: {} {}: {}",
                    d.severity.as_str(),
                    d.class.as_str(),
                    d.message
                );
            } else {
                println!(
                    "  slide {}: {} {}: {}",
                    d.slide,
                    d.severity.as_str(),
                    d.class.as_str(),
                    d.message
                );
            }
        }
        // DX-INV-5: a detector whose input turned out unusable is listed,
        // never silently absent -- so the human surface has to show these
        // too, or it would read as a clean run.
        for skipped in &report.skipped_detectors {
            println!("  skipped detector: {skipped}");
        }
        if report.summary.truncated {
            println!(
                "  (A16 ceilings truncated this report: {} diagnostic(s) dropped)",
                report.summary.dropped_total()
            );
        }
    }

    if gating > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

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
fn run_render(args: &[String]) -> ExitCode {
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

/// A frozen-catalog [`XnError`] -> v1.9 exit-code-matrix slot, for the two
/// commands that drive [`Engine`] directly (`thumbnails`, `serialize`).
/// The pre-existing [`cli_render_error_exit_code`] does the same job for
/// `render`'s own richer-but-CLI-private `CliRenderError`; this is the
/// same policy expressed against the frozen error catalog instead.
///
/// One split, one reason. `E_INVALID_ARG` means two genuinely different
/// things depending on *where* it was raised:
///
/// - Raised at an operation's own stage (`"thumbnail_png"`), it is the
///   engine rejecting a value **the user typed on the command line** --
///   here, `--px` failing SPEC-05 RN-REQ-8's "`max_edge` <= 0 is
///   `E_INVALID_ARG`". That is the matrix's slot 3, "usage error (bad
///   flags)", and it is the exact same call this file already makes for
///   `render`'s `--scale`/`--format` (`CliRenderError::InvalidScale |
///   InvalidFormat => 3`).
/// - Raised at `open*` stages, it is API-REQ-28's blob-grammar check
///   looking at the **document** (a zero-length file is the reachable
///   case from this CLI, which always names `blobs[0]` `"document"` and
///   always passes `"{}"` as `opts_json`). That is the engine looking at
///   real input and saying no -- slot 2, exactly like every other
///   package-open refusal (`E_NOT_OPC`, `E_MALFORMED_REQUIRED`, ...).
///
/// Every other catalog code maps to 2. `E_RANGE` in particular: an
/// in-grammar `--slide N` that simply exceeds this deck's slide count is a
/// fact about the deck, not about the invocation, so it is 2 -- the same
/// slot `CliRenderError::SlideIndexOutOfRange` already gets. Slots 3 and 4
/// are reached without this function at all (arg parsing, and `fs`
/// failures, respectively).
fn xn_error_exit_code(e: &XnError) -> u8 {
    if e.code() == XnCode::InvalidArg.as_i32() && !e.stage().starts_with("open") {
        3
    } else {
        2
    }
}

/// SPEC-11's own "Self-contained machine-output contract" (quoted in this
/// module's top-of-file doc comment, `open`'s own paragraph: "the error-0.1
/// record on exit 2"): under `--json`, a failed operation's error record
/// belongs on stdout as its own JSON document. `record` is always an
/// already-built API-REQ-27 record -- [`XnError::record`] itself, or one of
/// [`xenon_core::open::CliOpenError::record`]/
/// [`xenon_core::inspect::CliInspectError::record`]'s identical-shape
/// equivalent for the two commands whose failure type isn't `XnError`
/// directly -- never reshaped here (CLI-REQ-3/CLI-REQ-10).
///
/// This is additive only: it prints to stdout when (and only when) `json`
/// is true, and never touches the existing human-readable stderr line or
/// the exit code every call site already had -- both stay exactly what
/// they were before this helper existed, `--json` or not.
fn emit_json_error_record(json: bool, record: &str) {
    if json {
        println!("{record}");
    }
}

/// Open one `.pptx` byte blob as an [`Engine`], with the API-REQ-28
/// attachment grammar spelled the one way this CLI ever spells it
/// (`blobs[0].name == "document"`, no further attachments, no open
/// options). Shared by `thumbnails`/`serialize`/`edit`/`timeline` so the
/// four cannot drift apart on the envelope.
///
/// Returns the engine's own [`XnError`] on failure rather than printing or
/// picking an exit code itself: three of the four callers (`serialize`,
/// `edit`, `timeline`) also need to gate an `error-0.1` record on their own
/// `--json` flag ([`emit_json_error_record`]), which this shared helper has
/// no way to know about without a parameter every non-`--json` caller
/// (`thumbnails`) would have to pass as a constant `false` -- returning the
/// typed error and letting each of the four call sites print it themselves
/// matches every other failure branch in this file already, and keeps this
/// helper's contract (\"open the blob, or hand back why not\") unchanged by
/// a flag it does not itself own.
fn open_engine_for(bytes: &[u8]) -> Result<Engine, XnError> {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}")
}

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

/// Hand-rolled flag parsing, same posture as [`parse_render_args`]'s own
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
/// [`Engine::thumbnail_png`], which owns SPEC-05 RN-REQ-8/9-12's whole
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
fn run_thumbnails(args: &[String]) -> ExitCode {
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

/// The statement `xenon serialize` prints to stderr after **every**
/// successful run, `--json` or not. See this module's own top-of-file doc
/// comment for why it is unconditional and why it lives on stderr.
///
/// It is a `const` rather than an inline `eprintln!` so a test can assert
/// the user-facing text is the same string the code intends to print,
/// and so this file has exactly one place where the caveat's wording can
/// be weakened.
const SERIALIZE_LOSS_CAVEAT: &str = "\
xenon serialize: WARNING -- the loss report is NOT a verified-clean result.
  No loss detector ran. The report is a fixed constant that labels itself
  \"detector\":\"not-run\",\"mode\":\"unedited-verbatim\", and its empty
  \"explained\"/\"unexplained\" arrays are a structural consequence of a
  zero-edit verbatim round trip (every container member copied through
  unchanged), not the output of a detector -- xenon_core::engine::Engine::
  serialize never calls one. Two conclusions are therefore NOT available:
    * SPEC-11's \"exit 1 if unexplained > 0\" gate cannot fire here, so
      exit 0 means \"the round trip completed\", never \"this deck is
      cleanly preservable\";
    * SPEC-11's own CI example, `xenon serialize FILE --check --json |
      jq -e '.unexplained | length == 0'`, passes without anything having
      been checked.
  The machine-readable form of this warning is the report's own field:
  test `.detector == \"run\"` before trusting the arrays.";

struct SerializeArgs {
    file: String,
    /// `Some` iff bytes are to be written. There is deliberately no
    /// separate `check: bool` field: [`parse_serialize_args`] enforces
    /// that `--check` and `-o` are mutually exclusive AND that exactly one
    /// of them is present, so `out.is_none()` **is** `--check` mode, as a
    /// parser postcondition rather than as two fields that could drift out
    /// of agreement.
    out: Option<String>,
    json: bool,
}

/// Hand-rolled flag parsing, same posture as [`parse_render_args`]'s own
/// doc comment.
///
/// `--check` and `-o` are mutually exclusive because SPEC-11's own row
/// defines `--check` as "round-trip + loss report, **write nothing**".
/// (The v1.9 expansion's one-line `serialize --check` subsection says "no
/// output file unless `-o`", i.e. that the two compose; this file follows
/// the normative row's stricter reading and rejects the combination rather
/// than silently picking one of two documented behaviors. Noted here
/// because it is another instance of the normative-table-vs-v1.9-text
/// disagreement `docs/Gaps.md` §3 already catalogues for this same spec.)
fn parse_serialize_args(args: &[String]) -> Result<SerializeArgs, String> {
    let mut file: Option<String> = None;
    let mut out: Option<String> = None;
    let mut check = false;
    let mut json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--check" => check = true,
            "--json" => json = true,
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
    if check && out.is_some() {
        return Err("--check writes nothing; it cannot be combined with -o/--out".to_string());
    }
    if !check && out.is_none() {
        return Err(
            "missing required -o/--out OUT.pptx (or pass --check to write nothing)".to_string(),
        );
    }
    Ok(SerializeArgs { file, out, json })
}

/// `xenon serialize FILE [-o OUT.pptx] [--check] [--json]` (SPEC-11's own
/// command-reference row) over [`Engine::serialize`]. Emits **both** halves
/// of that method's `(bytes, loss_summary_json)` return: the bytes to `-o`
/// (skipped under `--check`), the summary to stdout.
///
/// Read this module's top-of-file doc comment before changing anything
/// that prints: the loss summary is a fixed `"detector":"not-run"`
/// constant, and this command's contract with the user is that it never
/// presents it as a detection result. [`SERIALIZE_LOSS_CAVEAT`] on stderr
/// is load-bearing, not decoration.
///
/// Exit codes: 0 the round trip completed (**not** "the deck is clean" --
/// see the caveat); 2 the engine said no (package will not open; an
/// `E_SERIALIZE`/`E_RESOURCE`/`E_NOT_OPC` from the writer -- under
/// `--json`, the failing `XnError`'s own API-REQ-27 record goes to stdout,
/// [`emit_json_error_record`], the identical gap `open`/`inspect`/`verify`
/// already closed); 3 usage; 4 the input could not be read or `-o` could
/// not be written. Exit 1 is unreachable from this command today,
/// deliberately -- the spec's own exit-1 trigger is `unexplained > 0`, and
/// no detector produces findings to count.
fn run_serialize(args: &[String]) -> ExitCode {
    let parsed = match parse_serialize_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon serialize: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon serialize: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let mut engine = match open_engine_for(&bytes) {
        Ok(e) => e,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon serialize: {e}");
            return ExitCode::from(code);
        }
    };

    let (out_bytes, loss_json) = match engine.serialize() {
        Ok(pair) => pair,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon serialize: {e}");
            return ExitCode::from(code);
        }
    };

    // This crate's own comparison of two byte strings it is already
    // holding -- a real computed fact, unlike the loss summary. It is
    // reported and deliberately NOT gated on; see this module's doc
    // comment for why a differing byte stream is not by itself loss.
    let byte_identical = out_bytes == bytes;

    if let Some(out_path) = &parsed.out {
        if let Err(e) = fs::write(out_path, &out_bytes) {
            eprintln!("xenon serialize: cannot write {out_path:?}: {e}");
            return ExitCode::from(4);
        }
    }

    let round_trip = if byte_identical {
        format!(
            "round trip reproduced the input byte-for-byte ({} bytes); this is a byte comparison \
             performed by the CLI, not a loss-detector result",
            out_bytes.len()
        )
    } else {
        format!(
            "round trip produced {} bytes from a {} byte input (not byte-identical); this is a \
             byte comparison performed by the CLI, not a loss-detector result",
            out_bytes.len(),
            bytes.len()
        )
    };

    if parsed.json {
        // CLI-REQ-3/8: stdout carries exactly one JSON document and
        // nothing else -- the engine's loss summary VERBATIM, including
        // its own `"detector":"not-run"` field, which is the machine-
        // readable half of the caveat and must never be stripped here.
        println!("{loss_json}");
        eprintln!("xenon serialize: {round_trip}");
        if let Some(out_path) = &parsed.out {
            eprintln!(
                "xenon serialize: wrote {} ({} bytes)",
                out_path,
                out_bytes.len()
            );
        }
    } else {
        match &parsed.out {
            Some(out_path) => println!(
                "serialized {} -> {} ({} bytes)",
                parsed.file,
                out_path,
                out_bytes.len()
            ),
            None => println!(
                "checked {} ({} bytes round-tripped, nothing written: --check)",
                parsed.file,
                out_bytes.len()
            ),
        }
        println!("{round_trip}");
        println!("loss report: {loss_json}");
    }

    // Unconditional, both modes, always stderr. A successful serialize
    // that printed no caveat would be the exact dishonesty this command
    // exists to avoid.
    eprintln!("{SERIALIZE_LOSS_CAVEAT}");
    ExitCode::SUCCESS
}

struct EditArgs {
    file: String,
    /// `--txn TXN.json`: a file **path** (SPEC-11's own citation names a
    /// file, not an inline value), read whole and passed to
    /// `Engine::apply_transaction` byte-for-byte -- this crate parses none
    /// of it (CLI-INV-1; `xenon_core::transaction`'s grammar, not
    /// nameable from here since that module is `pub(crate)`, is the only
    /// parser).
    txn_path: String,
    /// `Some` iff the post-apply bytes are to be written. There is
    /// deliberately no separate `dry_run: bool` field: [`parse_edit_args`]
    /// enforces that `--dry-run` and `-o` are mutually exclusive AND that
    /// exactly one of them is present, so `out.is_none()` **is**
    /// `--dry-run` mode, as a parser postcondition rather than as two
    /// fields that could drift out of agreement (same pattern
    /// `SerializeArgs`'s own `out` field already uses for `--check`).
    out: Option<String>,
    json: bool,
}

/// Hand-rolled flag parsing, same posture as [`parse_render_args`]'s own
/// doc comment. `--changeset-out CS.json` is a SPEC-11-named flag that
/// falls through to the `unrecognized flag` arm (exit 3) rather than being
/// accepted and silently ignored -- see this module's own top-of-file doc
/// comment for the two independent reasons it is not implemented.
fn parse_edit_args(args: &[String]) -> Result<EditArgs, String> {
    let mut file: Option<String> = None;
    let mut txn_path: Option<String> = None;
    let mut out: Option<String> = None;
    let mut dry_run = false;
    let mut json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--txn" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--txn requires a value".to_string())?;
                txn_path = Some(v.clone());
            }
            "-o" | "--out" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "-o/--out requires a value".to_string())?;
                out = Some(v.clone());
            }
            "--dry-run" => dry_run = true,
            "--json" => json = true,
            "--changeset-out" => {
                return Err(
                    "--changeset-out is not implemented: SPEC-11's own App. L C.6.6 ChangeSet \
                     result-projection schema (txn_id/seq) is not published anywhere in this \
                     workspace, and even the untyped ChangeSet this session already tracks is \
                     not nameable from xenon-cli under ARCH-REQ-1 -- see \
                     crates/xenon-cli/src/main.rs's own doc comment"
                        .to_string(),
                );
            }
            // CLI-REQ-9: same "-" carve-out as `parse_open_args`'s own --
            // see that function's comment for why the ordering matters.
            // `FILE` only: `--txn`'s own value is consumed unconditionally
            // by that flag's own arm above regardless of leading '-', so
            // this arm can only ever bind the positional `FILE`.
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
    let txn_path = txn_path.ok_or_else(|| "missing required --txn TXN.json".to_string())?;
    if dry_run && out.is_some() {
        return Err("--dry-run writes nothing; it cannot be combined with -o/--out".to_string());
    }
    if !dry_run && out.is_none() {
        return Err(
            "missing required -o/--out OUT.pptx (or pass --dry-run to write nothing)".to_string(),
        );
    }
    Ok(EditArgs {
        file,
        txn_path,
        out,
        json,
    })
}

/// `xenon edit FILE --txn TXN.json [-o OUT.pptx | --dry-run] [--json]`
/// (SPEC-11 v1.9 expansion's own row) over [`Engine::apply_transaction`].
/// See this module's own top-of-file doc comment for: the exact 3-of-36
/// write-primitive scope this inherits from DM-REQ-17's frozen v0.1 op
/// grammar (not a limit invented here), why `--dry-run`'s rejection exit
/// code (1) differs from every other command's usual 2-or-3 split, and why
/// `--changeset-out` is rejected rather than silently ignored.
///
/// Exit codes: 0 applied (and, absent `--dry-run`, written to `-o`); 1
/// ONLY for a `--dry-run` run whose transaction was rejected (SPEC-11's
/// own edit-citation sentence); 2 the engine said no -- `Package::open`
/// failed on `FILE`, or (outside `--dry-run`) `apply_transaction` rejected
/// the transaction with a non-`E_INVALID_ARG` code, or an `-o` write's own
/// `E_*` (there is none today: `fs::write` failures are reported as exit 4
/// instead, per the same input/output-vs-engine split every other command
/// here uses); 3 usage (bad/missing/extra flags, `--changeset-out`, or
/// (outside `--dry-run`) `apply_transaction` rejecting with
/// `E_INVALID_ARG` at its own `apply_transaction` stage -- a malformed
/// `--txn` file is the caller's mistake, not the document's, the same
/// `render`-established precedent [`xn_error_exit_code`] already encodes);
/// 4 `FILE`/`--txn` could not be read, or `-o` could not be written. Under
/// `--json`, any failed `apply_transaction` call (exit 1 or 2 alike) also
/// puts the engine's own API-REQ-27 record on stdout
/// ([`emit_json_error_record`]) -- the identical gap `open`/`inspect`/
/// `verify`/`serialize` already closed.
fn run_edit(args: &[String]) -> ExitCode {
    let parsed = match parse_edit_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon edit: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match read_input_bytes(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon edit: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let txn_json = match fs::read_to_string(&parsed.txn_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("xenon edit: cannot read {:?}: {e}", parsed.txn_path);
            return ExitCode::from(4);
        }
    };

    let mut engine = match open_engine_for(&bytes) {
        Ok(e) => e,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon edit: {e}");
            return ExitCode::from(code);
        }
    };

    let result_json = match engine.apply_transaction(&txn_json) {
        Ok(json) => json,
        Err(e) => {
            // CLI-REQ-2: exit-2/3 failures name their E_* code on stderr,
            // same convention as every other command in this file. No
            // "per-op table (C.6.6)" exists to print instead -- see this
            // module's own top-of-file doc comment for why that citation
            // cannot be honestly implemented. Under `--json`, the same
            // `XnError`'s own API-REQ-27 record also goes to stdout --
            // regardless of which exit code below actually fires, since
            // every one of them represents this same real
            // `apply_transaction` failure.
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon edit: {e}");
            if parsed.out.is_none() {
                // SPEC-11's own edit-citation sentence: "rejection ...
                // exits 1" is written specifically for --dry-run, and
                // applies to ANY apply_transaction rejection under it
                // (E_INVALID_ARG or E_MUTATION_REJECTED alike) -- this is
                // the one command/flag combination where that sentence
                // overrides the general v1.9 matrix mapping.
                return ExitCode::from(1);
            }
            return ExitCode::from(xn_error_exit_code(&e));
        }
    };

    match &parsed.out {
        None => {
            // --dry-run: apply_transaction already ran for real against
            // this process-local Engine (validation is the engine's own,
            // never reimplemented here per CLI-INV-1) -- only the -o write
            // is skipped, and nothing survives this process's exit either
            // way.
            if parsed.json {
                println!("{result_json}");
            } else {
                println!("xenon edit: dry run OK for {}: {result_json}", parsed.file);
            }
        }
        Some(out_path) => {
            // Engine::document_bytes's own doc comment: "exactly what the
            // last successful mutation produced", not a re-serialize with
            // serialize's zero-silent-loss check -- apply_transaction's
            // own adopt_mutation step is what already produced these
            // bytes.
            let out_bytes = engine.document_bytes();
            if let Err(e) = fs::write(out_path, out_bytes) {
                eprintln!("xenon edit: cannot write {out_path:?}: {e}");
                return ExitCode::from(4);
            }
            if parsed.json {
                println!("{result_json}");
                eprintln!("xenon edit: wrote {out_path} ({} bytes)", out_bytes.len());
            } else {
                println!(
                    "edited {} -> {out_path} ({} bytes)",
                    parsed.file,
                    out_bytes.len()
                );
                println!("{result_json}");
            }
        }
    }
    ExitCode::SUCCESS
}

struct DebugBundleArgs {
    file: String,
    op: String,
    slide: Option<u32>,
    scale: Option<String>,
    format: Option<String>,
    include_input: bool,
    out: String,
}

/// Hand-rolled flag parsing, same posture as [`parse_render_args`]'s own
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
fn run_debug_bundle(args: &[String]) -> ExitCode {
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
fn run_repro(args: &[String]) -> ExitCode {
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

/// The statement `xenon timeline` prints to stderr after every successful
/// compile, `--json` or not -- same unconditional/stderr-only posture
/// [`SERIALIZE_LOSS_CAVEAT`] already established for `serialize`'s own
/// honesty requirement, and for the same reason: a machine-readable
/// document that looks complete but is not needs the gap stated in words,
/// not left for a reader to discover by comparing against Appendix E
/// themselves. `xenon_core::timeline`'s own module doc comment is the
/// source of the field count and the field list below;
/// this constant restates it rather than letting `xenon-cli` grow its own,
/// possibly-drifting account of the same gap.
///
/// A `const` (not an inline `eprintln!`) for the same reason
/// `SERIALIZE_LOSS_CAVEAT` is: a test can assert the exact user-facing
/// text, and this file has exactly one place the wording can be weakened.
const TIMELINE_PARTIAL_IR_CAVEAT: &str = "\
xenon timeline: NOTE -- this IR document is PARTIAL, not the full Appendix E
  section 3 schema. xenon-anim's compiler does not model edges or per-node
  effect/class classification, so this document never carries \"edges\",
  or a node's \"effect\", \"class\", \"delay_ms\", \"dir\", \"iterate\", or
  \"autoreverse\" -- not because this slide lacks them, but because
  nothing in this build computes them yet.
  What IS real: the slide's \"transition\" (kind, dir, duration_ms,
  advance; plain or PowerPoint's mc:AlternateContent form; duration_ms is
  null unless the slide authors p14:dur), and node identity, kind, target
  object, duration, children, triggers, and reasons for every timing node
  this build understands, in AC-REQ-10's own id order -- plus media_deps[]
  and requires_media_runtime, populated from every p:audio/p:video media
  trigger this slide authors (a broken one still lists its own name, per
  AC-REQ-9). See
  xenon_core::timeline's own module doc comment for the exact
  field-by-field account this note summarizes.";

struct TimelineArgs {
    file: String,
    /// SPEC-11 surface units: 1-based, the same convention every other
    /// `--slide` flag in this file uses. Converted to the engine's 0-based
    /// index exactly once, in [`run_timeline`].
    slide_1based: u32,
    /// Still a no-op for a *successful* compile ([`run_timeline`]'s own doc
    /// comment states why), but no longer discarded: a FAILED compile now
    /// gates its `error-0.1` record on this flag, the identical
    /// `--json`-gated stdout behavior every other command in this file
    /// already has on its own failure path.
    json: bool,
}

/// Hand-rolled flag parsing, same posture as [`parse_render_args`]'s own
/// doc comment. `--json` no longer parses to nothing -- see
/// [`run_timeline`]'s own doc comment for the one place it now matters
/// (the failure path) and the one place it still does not (a successful
/// compile's single output shape).
///
/// `--slide 0` is rejected here as a usage error, the same posture
/// [`parse_thumbnails_args`] already takes and for the same reason
/// (SPEC-11's `--slide` is 1-based; the first slide is `--slide 1`).
fn parse_timeline_args(args: &[String]) -> Result<TimelineArgs, String> {
    let mut file: Option<String> = None;
    let mut slide: Option<u32> = None;
    let mut json = false;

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
            "--json" => json = true,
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
    let slide_1based = slide.unwrap_or(1);
    if slide_1based == 0 {
        return Err(
            "--slide is 1-based (SPEC-11); 0 names no slide -- the first slide is --slide 1"
                .to_string(),
        );
    }
    Ok(TimelineArgs {
        file,
        slide_1based,
        json,
    })
}

/// `xenon timeline FILE [--slide N] [--json]` (SPEC-11's own command
/// reference row: `xenon timeline <file>` / `--slide <n>` / "IR JSON") -- a
/// thin wrapper over [`xenon_core::engine::Engine::compile_timeline`]
/// (App L C.2 / API-REQ-18), which owns the whole `xenon-anim` compile;
/// this file adds no compilation capability of its own (CLI-INV-1).
///
/// **`--json` changes nothing about a SUCCESSFUL compile's output.** Unlike
/// `verify`/`inspect`/`serialize`, whose SPEC-11 rows literally say "...
/// JSON (`--json`) or human summary", this row's own "Output/exit" column
/// names exactly one shape -- "IR JSON" -- with no alternate human form
/// documented anywhere. So a successful run prints the same thing in either
/// mode: `Engine::compile_timeline`'s own JSON document, verbatim, on
/// stdout, nothing else (CLI-REQ-3/8). `--json` is still parsed and
/// accepted -- CLI-REQ-8 lists `timeline` among the "single-document
/// commands", so a script that always passes the flag must not be refused.
///
/// **`--json` DOES gate the failure path**, same as every other command in
/// this file: SPEC-11's own "Self-contained machine-output contract"
/// names this as a real, separate half of the same contract, not tied to
/// whether a command has an alternate human success shape to switch away
/// from -- a failed compile under `--json` now puts the engine's own
/// API-REQ-27 error record on stdout ([`emit_json_error_record`]) in
/// addition to the unchanged stderr line, the identical gap `open`/
/// `inspect`/`verify`/`serialize`/`edit` already closed.
///
/// **The honesty this command is required to carry**, per this run's own
/// brief: [`TIMELINE_PARTIAL_IR_CAVEAT`] goes to stderr on every successful
/// compile, `--json` or not -- the same unconditional/stderr-only posture
/// [`SERIALIZE_LOSS_CAVEAT`] already established for `serialize`'s own
/// honesty requirement, for the same reason (stderr costs stdout's
/// one-JSON-document rule nothing).
///
/// Exit codes: 0 compiled (compilation itself never fails -- App L C.2
/// says problems become `diagnostics[]` entries inside the document, see
/// `Engine::compile_timeline`'s own doc comment); 2 the engine said no
/// about the *document* (a package that will not open, `E_RANGE` for a
/// `--slide N` past the end of this deck); 3 usage (bad/extra flags,
/// `--slide 0`, missing FILE); 4 the input file could not be read.
fn run_timeline(args: &[String]) -> ExitCode {
    let parsed = match parse_timeline_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon timeline: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let bytes = match fs::read(&parsed.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("xenon timeline: cannot read {:?}: {e}", parsed.file);
            return ExitCode::from(4);
        }
    };

    let mut engine = match open_engine_for(&bytes) {
        Ok(e) => e,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon timeline: {e}");
            return ExitCode::from(code);
        }
    };

    // The ONE index conversion in this command -- see
    // `parse_thumbnails_args`'s own comment for why this cannot underflow
    // (`--slide 0` was already rejected during parsing).
    let slide_0based = parsed.slide_1based - 1;

    let ir = match engine.compile_timeline(slide_0based) {
        Ok(doc) => doc,
        Err(e) => {
            let code = xn_error_exit_code(&e);
            emit_json_error_record(parsed.json, e.record());
            eprintln!("xenon timeline: {e}");
            if e.code() == XnCode::Range.as_i32() {
                eprintln!(
                    "xenon timeline: (--slide {} is 1-based per SPEC-11; the engine's index \
                     space is 0-based per API-REQ-4/5, so it was passed as index {slide_0based})",
                    parsed.slide_1based
                );
            }
            return ExitCode::from(code);
        }
    };

    println!("{ir}");
    eprintln!("{TIMELINE_PARTIAL_IR_CAVEAT}");
    ExitCode::SUCCESS
}

struct SchemaArgs {
    /// `None` means no `--kind` was given at all -- a usage error (see
    /// [`run_schema`]'s own doc comment for why this command does not
    /// invent a no-flag "list everything" mode SPEC-11 never describes).
    kind: Option<String>,
}

/// Hand-rolled flag parsing, same posture as [`parse_render_args`]'s own
/// doc comment. `--json` is accepted and silently ignored, for the same
/// reason [`parse_timeline_args`]'s own doc comment gives: the document
/// this command prints is already the one and only JSON Schema document,
/// with no separate human-summary form to switch away from.
fn parse_schema_args(args: &[String]) -> Result<SchemaArgs, String> {
    let mut kind: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--kind" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "--kind requires a value".to_string())?;
                kind = Some(v.clone());
            }
            "--json" => {}
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag {other:?}"));
            }
            extra => {
                return Err(format!("unexpected extra argument {extra:?}"));
            }
        }
        i += 1;
    }

    Ok(SchemaArgs { kind })
}

/// `xenon schema --kind report|modelview|ir|changeset [--json]` (SPEC-11's
/// own command-reference row) -- a thin wrapper over
/// [`xenon_core::schema::schema_document`], which owns the whole
/// publication decision; this file adds no schema content of its own
/// (CLI-INV-1). Takes no FILE: SPEC-11's row names none, and
/// `xenon_core::schema` needs none -- every kind's publication status is a
/// fact about this BUILD, not about any one document.
///
/// **`--kind` is required.** CLI-REQ-10 frames this command as "CLI is
/// self-describing for agents", which could argue for a no-flag mode that
/// lists every kind -- but neither SPEC-11's row nor CLI-REQ-10's own
/// sentence describes one, and inventing CLI surface nothing asks for is
/// exactly what this codebase's own scope discipline (see this module's
/// top-of-file doc comment, repeated at every landed command) argues
/// against. A caller who wants the known-kinds list gets it for free in
/// the usage error `--kind` alone, or any unknown `--kind`, already
/// prints.
///
/// **What "the JSON Schema document" actually is here**, per the honest
/// accounting `xenon_core::schema`'s own module doc comment builds: six of
/// the seven kinds this command accepts (`report`, `modelview`, `ir`,
/// `changeset`, `lossreport`, `frames-metadata`, `version`) are
/// **unpublished** -- no `.schema.json` artifact exists anywhere in this
/// repository for any of them, confirmed by the repository-wide search
/// that module's doc comment records. Asking for one of those six prints
/// the checked, kind-specific reason to stderr and exits 2, never a
/// fabricated document. Only `--kind error` is published, and even that is
/// *derived* from [`xenon_core::error::XnCode`]'s real catalog rather than
/// transcribed from any spec prose -- see `xenon_core::schema`'s own doc
/// comment for exactly how strong a claim "published" is there.
///
/// **`--json` is accepted but changes nothing**, same reasoning
/// [`run_timeline`]'s own doc comment gives: the successful output IS a
/// JSON document already (that is the whole point of this command), so
/// there is no separate human form for the flag to switch away from.
///
/// Exit codes: 0 the kind is published, document printed to stdout; 2 the
/// kind is real (SPEC-11/CLI-REQ-10 name it) but this build publishes no
/// document for it; 3 usage (missing/unrecognized `--kind`, an unknown
/// kind token, bad/extra flags).
fn run_schema(args: &[String]) -> ExitCode {
    let parsed = match parse_schema_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xenon schema: {e}\n{USAGE}");
            return ExitCode::from(3);
        }
    };

    let Some(kind) = parsed.kind else {
        eprintln!(
            "xenon schema: missing required --kind (known kinds: {})\n{USAGE}",
            known_kinds()
        );
        return ExitCode::from(3);
    };

    match schema_document(&kind) {
        Ok(doc) => {
            println!("{doc}");
            ExitCode::SUCCESS
        }
        Err(SchemaError::UnknownKind { requested, known }) => {
            eprintln!("xenon schema: unknown --kind {requested:?} (known kinds: {known})");
            ExitCode::from(3)
        }
        Err(e @ SchemaError::Unpublished { .. }) => {
            eprintln!("xenon schema: {e}");
            ExitCode::from(2)
        }
    }
}
