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
//! derived `error-0.1.schema.json` document exists, [`XnError::record`](xenon_core::error::XnError::record)
//! already builds the exact shape it describes, and a failed `open --json`
//! now prints that record ([`xenon_core::open::CliOpenError::record`], via
//! this module's own [`emit_json_error_record`](self::shared::emit_json_error_record)) to stdout in addition to
//! the unchanged, still-human-readable stderr line -- `--json` or not, the
//! stderr line and the exit code are byte-for-byte what they were before
//! this closed. `-` for `FILE` reads the package from stdin (CLI-REQ-9,
//! landed a later run via the shared [`read_input_bytes`](self::shared::read_input_bytes) helper) --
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
//! streaming output anywhere in this crate (`run_inspect_paginate`),
//! following App L C.12's framing rule (also restated in this spec's own
//! "Self-contained machine-output contract" section): `start` first,
//! `done` last, exactly once each, `"event"` on every line, `done.exit`
//! equal to the real process exit code, no non-JSON bytes on stdout
//! between them. C.12's own worked example is `render`'s
//! `start`/`slide`/`slide_error`/`done` shape; this command's own frames
//! (`start`/`page`/`page_error`/`done`, `run_inspect_paginate`'s own doc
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
//!   `max_edge`, SPEC-05 RN-REQ-8's pinned `256`). `INSPECT_PAGE_SIZE`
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
//! needing no escaping) -- so this module's own [`json_escape_string`](self::shared::json_escape_string) is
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
//! closed in a later run via the shared [`read_input_bytes`](self::shared::read_input_bytes) helper --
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
//!   ([`emit_json_error_record`](self::shared::emit_json_error_record), this module's own top-of-file doc
//!   comment). A failed `verify --json` run now prints
//!   [`XnError::record`](xenon_core::error::XnError::record)'s own bytes to stdout in addition to the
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
//! - `SERIALIZE_LOSS_CAVEAT` goes to **stderr on every successful run**,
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
//! [`Engine::document_bytes`](xenon_core::engine::Engine::document_bytes) to `-o` (mirroring `serialize`'s own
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
//! here uses ([`xn_error_exit_code`](self::shared::xn_error_exit_code)'s 2-or-3 split), and deliberately so:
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
//! [`read_input_bytes`](self::shared::read_input_bytes) helper, landed a later run), but `--txn` does not --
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
//! `TIMELINE_PARTIAL_IR_CAVEAT` carries that same statement to stderr on
//! every successful run, `--json` or not -- the same posture
//! `SERIALIZE_LOSS_CAVEAT` already established above for `serialize`'s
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

mod cmd_debug_bundle;
mod cmd_edit;
mod cmd_inspect;
mod cmd_open;
mod cmd_render;
mod cmd_schema;
mod cmd_serialize;
mod cmd_thumbnails;
mod cmd_timeline;
mod cmd_verify;
mod shared;

use self::cmd_debug_bundle::{run_debug_bundle, run_repro};
use self::cmd_edit::run_edit;
use self::cmd_inspect::run_inspect;
use self::cmd_open::run_open;
use self::cmd_render::run_render;
use self::cmd_schema::run_schema;
use self::cmd_serialize::run_serialize;
use self::cmd_thumbnails::run_thumbnails;
use self::cmd_timeline::run_timeline;
use self::cmd_verify::run_verify;
use std::env;
use std::process::ExitCode;
use xenon_core::obs;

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
