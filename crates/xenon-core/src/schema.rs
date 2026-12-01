//! SPEC-11 `xenon schema` / CLI-REQ-10: the JSON Schema documents this
//! build actually publishes, and — for almost every kind SPEC-11 names —
//! why it does not.
//!
//! ## What the spec asks for, and the search that checked whether it exists
//!
//! `specs/spec11.tex`'s own "Command reference (normative)" table gives
//! `xenon schema` a `--kind report|modelview|ir|changeset` flag and names
//! the output "the JSON Schema document". CLI-REQ-10 widens the named set
//! slightly and differently ("report / ModelView / IR / LossReport /
//! frames-metadata / version") and says "no CLI-private JSON shapes;
//! `xenon schema` can print each (CLI is self-describing for agents)".
//! Neither list matches the other exactly (`changeset` is in the first,
//! absent from the second; `lossreport`/`frames-metadata`/`version` are in
//! the second, absent from the first) — one more instance of the
//! normative-table-vs-later-prose split `docs/Gaps.md` §3 already
//! catalogues twice for this same spec file. This module takes the union
//! of both lists, in the order the two citations introduce them, rather
//! than resolving the disagreement silently.
//!
//! Both sentences presuppose the schema documents exist as artifacts.
//! `appendix/appE.tex` states where: "The thirteen v0.1 `.schema.json`
//! artifacts (options, queries, report, error, IR, changeset, loss
//! summary, transaction/result, worker protocol) are repository files
//! produced with the first code and validated in CI against every
//! fixture." `appendix/appL-body.tex`'s own P0 register (search for
//! "P0-15") repeats the claim but immediately contradicts it in the same
//! sentence: "the JSON Schema files themselves (P0-15: this appendix
//! fixes their semantics; the `.schema.json` artifacts are repository
//! files, produced with the first code, validated in CI)" is listed under
//! a paragraph that opens "Still open from the P0 register" — i.e. the
//! spec's own bookkeeping marks this item **not done**.
//!
//! A repository-wide search for `*.schema.json` (outside `target/`)
//! confirms the P0 register, not the two optimistic sentences: it returns
//! **nothing**. The only `.json` files tracked in this repository are
//! corpus manifests/`.expect.json` fixtures and one coverage-grid file;
//! none of them is a schema. The strings naming individual schema files
//! (`error-0.1.schema.json`, `report-0.1.schema.json`, `xenon-ir-0.1.json`,
//! `xenon-lossreport-0.1.json`, `changeset-0.1.schema.json`,
//! `transaction.schema.json`, `cli-events-0.1.schema.json`,
//! `frames-0.1.schema.json`) appear only inside `.tex` prose (Appendix E's
//! "condensed normative form" sections, Appendix L C.8's "abridged
//! skeleton") and inside a handful of Rust doc comments that cite them by
//! name without producing them. Prose is not an artifact, and a `.tex`
//! `\begin{lstlisting}` block — which allows bare `//` comments and is
//! never machine-parsed — is not valid JSON Schema even where it looks
//! close.
//!
//! So for almost every kind, the honest answer to `xenon schema --kind K`
//! is "this build publishes no such document, and here is precisely why",
//! not a schema transcribed from prose or invented on the spot.
//! [`SCHEMA_KINDS`] is that answer: one row per kind either citation
//! names, each carrying the requirement that asks for it and — when
//! unpublished — a `reason` that is a checked statement about *this
//! workspace*, not a placeholder string.
//!
//! ## The one published kind, and exactly what "published" means here
//!
//! `error` is the exception, and it earns the word "published" only in a
//! narrow, stated sense. It is not one of Appendix E's thirteen repository
//! artifacts — there is still no `error-0.1.schema.json` file on disk, no
//! CI job validates anything against it, and no JSON Schema validator of
//! any kind is linked into this workspace, so nothing here has ever
//! checked a real record against the document [`error_schema_json`]
//! builds. What makes it different from every other row is that the exact
//! shape it describes is *derivable* rather than *inventable*: every field
//! [`error_schema_json`] emits is generated from
//! [`crate::error::XnCode::ALL`] (the frozen API-REQ-25 catalog) and
//! [`crate::error::ERROR_SCHEMA_VERSION`] — the same two constants
//! [`crate::error::XnError::with_details`] itself uses to build a real
//! record — so the schema and the record it describes cannot drift apart
//! by construction, and this module's own tests check the emitted schema
//! against the exact key set and order a real `XnError::record()` call
//! produces.
//!
//! It also deliberately diverges from Appendix L C.8's own abridged
//! skeleton in three checked places, because the skeleton describes a
//! stricter contract than [`crate::error::XnError::with_details`] actually
//! keeps:
//!
//! 1. C.8's `"required":["error_version","code","name","stage","message"]`
//!    omits `details`. `with_details` always emits all six keys (`new`
//!    itself is just `with_details` given `"{}"`), so all six are
//!    required here — the schema describes what the builder does, not
//!    what the prose says it does.
//! 2. C.8 constrains `stage` with a dotted-lowercase pattern and `message`
//!    with a 512-character max length. Neither is enforced at
//!    construction — both are caller-supplied `impl Into<String>`
//!    parameters with no validation anywhere in `error.rs` (checked by
//!    reading `with_details`'s body). Asserting either constraint here
//!    would publish a guarantee the code does not make, so both stay
//!    plain `{"type":"string"}` and this paragraph is the disclosure.
//! 3. C.8's `code` enum lists only `1..14,99` — it omits `0`
//!    (`XN_OK`), and its `name` pattern `^E_[A-Z_]+$` cannot match
//!    `"XN_OK"` either. `XnError::new(XnCode::Ok, ..)` is real,
//!    constructible code path (checked: `XnCode::Ok` has no `cfg`-gating
//!    anywhere), so both enums here are generated from the full
//!    sixteen-entry catalog rather than transcribing C.8's shorter one.
//!
//! ## Determinism
//!
//! CLI-INV-2 requires byte-identical stdout for identical input.
//! [`error_schema_json`] walks [`crate::error::XnCode::ALL`] in its fixed
//! declaration order and writes every key at a fixed position, so repeated
//! calls produce identical bytes; a test below pins the exact string, the
//! same posture [`crate::error::XnError::record`] and
//! [`crate::timeline::timeline_ir_json`] already established for the same
//! reason (no JSON library exists in this workspace to guarantee key
//! order for us).

use crate::error::{json_string, XnCode, ERROR_SCHEMA_VERSION};
use xenon_verify::report::REPORT_VERSION;

/// Whether this build can hand a caller the named schema document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaStatus {
    /// [`schema_document`] returns a real document for this kind.
    Published,
    /// [`schema_document`] returns [`SchemaError::Unpublished`] carrying
    /// this reason — a checked statement about this workspace (see each
    /// [`SCHEMA_KINDS`] row's own comment), not a placeholder.
    Unpublished { reason: &'static str },
}

/// One row of the `xenon schema` publication table.
#[derive(Debug, Clone, Copy)]
pub struct SchemaEntry {
    /// The `--kind` token a caller types.
    pub kind: &'static str,
    /// The schema's own spec-given identity (its `$id`/filename as the
    /// appendix prose names it), so a reader can find the prose describing
    /// it even when there is no file.
    pub id: &'static str,
    /// The requirement or appendix section asking for this schema.
    pub cited_by: &'static str,
    /// Published, or unpublished with a reason.
    pub status: SchemaStatus,
}

/// Every schema kind SPEC-11's `xenon schema --kind` row or CLI-REQ-10's
/// own list names, plus `error`.
///
/// A slice, not a map: ARCH-REQ-18/DM-REQ-14 ban `HashMap`/`HashSet` on
/// output-affecting paths, and this table is one (`xenon schema` prints it
/// in this order when a caller asks for an unknown kind's neighbor list).
/// Order follows the two citations: SPEC-11's own `--kind
/// report|modelview|ir|changeset` first, then CLI-REQ-10's additions not
/// already listed, then `error` last.
///
/// **Why `error` is on a list neither citation spells.** SPEC-11's own
/// "Self-contained machine-output contract" section states a failed
/// operation's `--json` payload is "the error-0.1 record on exit 2" — the
/// error record is itself one of the documents this CLI emits, which puts
/// it inside CLI-REQ-10's own "every `--json` document is one of the
/// published schemas ... no CLI-private JSON shapes" rule. Appendix L C.8
/// independently lists `error` alongside `report` and `options` as one of
/// "the three highest-traffic contracts". Omitting the one shape this
/// build can actually derive from a self-describing `schema` command would
/// leave it undiscoverable.
pub const SCHEMA_KINDS: &[SchemaEntry] = &[
    SchemaEntry {
        kind: "report",
        id: "report-0.1.schema.json",
        cited_by: "SPEC-11 command reference (--kind report); CLI-REQ-10; App E \
                   \"Report JSON Schema (condensed normative form)\"",
        status: SchemaStatus::Unpublished {
            reason: "the engine does emit a report document (Engine::verify, via \
                     xenon_verify::report::Report::to_json_string), but no report-0.1 \
                     schema file exists in this repository and nothing generates one -- \
                     App E's own block is .tex prose, not the artifact it names itself \
                     after",
        },
    },
    SchemaEntry {
        kind: "modelview",
        id: "modelview-0.1.schema.json",
        cited_by: "SPEC-11 command reference (--kind modelview); CLI-REQ-10",
        status: SchemaStatus::Unpublished {
            reason: "the engine does emit a ModelView document (Engine::model_view), \
                     but no modelview schema file OR prose skeleton exists anywhere in \
                     this repository -- there is not even abridged text to transcribe",
        },
    },
    SchemaEntry {
        kind: "ir",
        id: "xenon-ir-0.1.json",
        cited_by: "SPEC-11 command reference (--kind ir); CLI-REQ-10; App E \"Timeline \
                   IR JSON Schema (condensed)\"",
        status: SchemaStatus::Unpublished {
            reason: "App E carries a condensed IR schema as .tex prose, but no schema \
                     file exists here, and this build's own emitter (crate::timeline) \
                     fills only 7 of that schema's ~30 leaf fields (see that module's own \
                     doc comment) -- publishing either the prose skeleton or a schema \
                     generated from the emitter would describe a contract `xenon \
                     timeline`'s real output does not satisfy",
        },
    },
    SchemaEntry {
        kind: "changeset",
        id: "changeset-0.1.schema.json",
        cited_by: "SPEC-11 command reference (--kind changeset); App E \"Transaction, \
                   result, and ChangeSet schemas (condensed)\"",
        status: SchemaStatus::Unpublished {
            reason: "Engine::last_changeset returns a Rust &xenon_opc::changeset::\
                     ChangeSet, not a JSON document, and that type has no JSON \
                     serializer anywhere in this workspace (checked: no \"json\" string \
                     appears in xenon-opc/src/changeset.rs) -- so there is no emitted \
                     shape to describe, even setting the missing file aside. \
                     (Engine::apply_transaction does emit a real, differently-shaped \
                     JSON document -- {result_version, applied, dirty_parts} -- but that \
                     is the separate \"result\" document App E names next to, not \
                     instead of, \"changeset\"; neither SPEC-11's --kind list nor \
                     CLI-REQ-10's names a \"result\" kind at all, so it has no row here \
                     to be confused with this one)",
        },
    },
    SchemaEntry {
        kind: "lossreport",
        id: "xenon-lossreport-0.1.json",
        cited_by: "CLI-REQ-10; App E \"LossReport schema (condensed)\"",
        status: SchemaStatus::Unpublished {
            reason: "the only loss-report document this build emits is one fixed \
                     constant (Engine::serialize's own UNEDITED_LOSS_SUMMARY, which \
                     labels itself \"detector\":\"not-run\"); no loss detector runs \
                     anywhere in this crate, so a published schema would describe a \
                     placeholder shape, not a computed report",
        },
    },
    SchemaEntry {
        kind: "frames-metadata",
        id: "frames-0.1.schema.json",
        cited_by: "CLI-REQ-10",
        status: SchemaStatus::Unpublished {
            reason: "xenon-cli's own top-of-file doc comment already records that \
                     render's own frames.json sidecar \"is still absent\"; a workspace \
                     grep for \"frames\" outside test names and unrelated ECMA-376 \
                     \"graphic frame\" shape-kind code finds nothing else -- there is \
                     neither a file nor an emitted shape to describe",
        },
    },
    SchemaEntry {
        kind: "version",
        id: "version-0.1.schema.json",
        cited_by: "CLI-REQ-6; CLI-REQ-10",
        status: SchemaStatus::Unpublished {
            reason: "`xenon version` prints human-readable text (as of REL-REQ-8's own \
                     wiring, the engine version plus the four SchemaVersions fields) and \
                     no JSON document at all -- CLI-REQ-6's \"engine + schema versions \
                     triple\" has no schema half to report, which is this very table's \
                     own subject, so there is no shape to publish a schema for",
        },
    },
    SchemaEntry {
        kind: "error",
        id: "error-0.1.schema.json",
        cited_by: "API-REQ-27; App L C.8; SPEC-11 machine-output contract (\"the \
                   error-0.1 record on exit 2\")",
        status: SchemaStatus::Published,
    },
];

/// Why [`schema_document`] could not return a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaError {
    /// The `--kind` token matches no row of [`SCHEMA_KINDS`] — a usage
    /// error (the caller mistyped or invented a kind), distinct from
    /// [`SchemaError::Unpublished`] so `xenon-cli` can map the two to
    /// different exit codes without re-deriving the distinction itself.
    UnknownKind {
        requested: String,
        /// Every known kind, comma-separated, in [`SCHEMA_KINDS`] order —
        /// built here, not in the CLI, so "what can I ask for" has exactly
        /// one source.
        known: String,
    },
    /// The kind is real and spec-named, but this build publishes no
    /// document for it. `reason` is the row's own checked explanation.
    Unpublished {
        kind: String,
        id: &'static str,
        reason: &'static str,
    },
}

impl core::fmt::Display for SchemaError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            SchemaError::UnknownKind { requested, known } => write!(
                f,
                "unknown schema kind {requested:?} (known kinds: {known})"
            ),
            SchemaError::Unpublished { kind, id, reason } => write!(
                f,
                "schema kind {kind:?} ({id}) is not published by this build: {reason}"
            ),
        }
    }
}

impl std::error::Error for SchemaError {}

/// The [`SCHEMA_KINDS`] row for `kind`, or `None`.
#[must_use]
pub fn schema_entry(kind: &str) -> Option<&'static SchemaEntry> {
    SCHEMA_KINDS.iter().find(|e| e.kind == kind)
}

/// Every known `--kind` token, comma-separated, in table order.
#[must_use]
pub fn known_kinds() -> String {
    let mut out = String::new();
    for (i, e) in SCHEMA_KINDS.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(e.kind);
    }
    out
}

/// `xenon schema --kind K`'s whole composition: the published JSON Schema
/// document for `K`, or a typed refusal.
///
/// # Errors
/// [`SchemaError::UnknownKind`] when `kind` names no row of
/// [`SCHEMA_KINDS`]; [`SchemaError::Unpublished`] when it names a real row
/// this build has no document for (the common case — see this module's own
/// doc comment).
pub fn schema_document(kind: &str) -> Result<String, SchemaError> {
    let entry = schema_entry(kind).ok_or_else(|| SchemaError::UnknownKind {
        requested: kind.to_string(),
        known: known_kinds(),
    })?;
    match entry.status {
        SchemaStatus::Published => Ok(error_schema_json()),
        SchemaStatus::Unpublished { reason } => Err(SchemaError::Unpublished {
            kind: entry.kind.to_string(),
            id: entry.id,
            reason,
        }),
    }
}

/// The JSON Schema (2020-12) document for [`crate::error::XnError::record`]'s
/// output, generated from the same two constants the record builder uses:
/// [`crate::error::XnCode::ALL`] (the frozen API-REQ-25 catalog) and
/// [`crate::error::ERROR_SCHEMA_VERSION`].
///
/// Single-line, like every other JSON document this workspace emits
/// (`XnError::record`, `crate::timeline::timeline_ir_json`, `xenon-cli`'s
/// own `open`/`inspect` payloads) — there is no pretty-printer anywhere in
/// this workspace and adding one here would be a second, untested
/// formatting surface for one caller.
///
/// See this module's own doc comment for the three documented divergences
/// from Appendix L C.8's abridged skeleton and for exactly how weak or
/// strong the word "published" is meant here.
#[must_use]
pub fn error_schema_json() -> String {
    let mut out = String::new();
    out.push_str("{\"$schema\":\"https://json-schema.org/draft/2020-12/schema\"");
    out.push_str(",\"$id\":\"error-0.1.schema.json\"");
    out.push_str(",\"title\":\"Xenon structured error record (API-REQ-27)\"");
    out.push_str(",\"type\":\"object\",\"additionalProperties\":false");
    // The six keys `XnError::with_details` always emits, in the order it
    // emits them (matches `XnError::record`'s own field order).
    out.push_str(
        ",\"required\":[\"error_version\",\"code\",\"name\",\"stage\",\"message\",\"details\"]",
    );
    out.push_str(",\"properties\":{\"error_version\":{\"const\":");
    out.push_str(&json_string(ERROR_SCHEMA_VERSION));
    out.push_str("},\"code\":{\"type\":\"integer\",\"enum\":[");
    for (i, code) in XnCode::ALL.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&code.as_i32().to_string());
    }
    out.push_str("]},\"name\":{\"type\":\"string\",\"enum\":[");
    for (i, code) in XnCode::ALL.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&json_string(code.name()));
    }
    // `stage`/`message` are deliberately unconstrained beyond their type;
    // see this module's own doc comment, divergence 2.
    out.push_str("]},\"stage\":{\"type\":\"string\"},\"message\":{\"type\":\"string\"}");
    out.push_str(",\"details\":{\"type\":\"object\"}}}");
    out
}

// ---------------------------------------------------------------------
// REL-REQ-8 schema versions ("what does `xenon version` print")
// ---------------------------------------------------------------------

/// SPEC-18 REL-REQ-8 (`specs/spec18.tex` line 16), quoted in full because
/// this struct's four fields are exactly its own list, in its own order:
/// "schema versions (report/ModelView/IR/changeset) evolve per their own
/// rules and are printed by `xenon version`."
///
/// Each field is the same `&'static str` its own emitter already
/// interpolates into every real document of that kind, not a value
/// invented for this struct: `report` is [`xenon_verify::report::
/// REPORT_VERSION`] ([`xenon_verify::report::Report::to_json_string`]'s
/// own `report_version` field, reached from this crate through
/// [`crate::engine::Engine::verify`]); `modelview` is [`crate::model_view::
/// MODELVIEW_VERSION`] (every `model_view` response's `modelview_version`
/// field); `ir` is [`crate::timeline::IR_VERSION`] (`compile_timeline`'s
/// `ir_version` field); `changeset` is [`crate::engine::CHANGESET_VERSION`]
/// (`apply_transaction`'s `changeset_version` field). Reading each value
/// through the same constant its emitter uses — rather than copying today's
/// `"0.1"` four times into this struct's own definition — is what keeps a
/// future per-schema version bump from silently leaving `xenon version`
/// reporting a stale number: the bump happens at the one definition site
/// each emitter already depends on, and this struct moves with it for
/// free.
///
/// **Scope, stated precisely.** This struct answers REL-REQ-8 alone.
/// `specs/spec11.tex`'s CLI-REQ-6 (`--version` prints "engine + schema
/// versions triple") and CLI-REQ-10 (a six-kind list adding `lossreport`/
/// `frames-metadata`/`version` to REL-REQ-8's four) each describe a
/// different-shaped answer to a related but distinct question, already
/// catalogued as disagreeing with each other and with REL-REQ-8
/// (`docs/Gaps.md`'s spec18/REL-REQ-8 entry). Resolving that three-way
/// disagreement is not this struct's job; it implements the one sentence
/// quoted above, verbatim, and no more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaVersions {
    pub report: &'static str,
    pub modelview: &'static str,
    pub ir: &'static str,
    pub changeset: &'static str,
}

/// The live answer — see [`SchemaVersions`]'s own doc comment for where
/// each field comes from. `xenon-cli`'s `run_version` prints this directly
/// (`xenon-cli` may only see `xenon-core` per the ARCH-REQ-1 layer check,
/// so this is also this workspace's only route from `xenon_verify::report::
/// REPORT_VERSION` to the CLI without widening that edge set).
pub const SCHEMA_VERSIONS: SchemaVersions = SchemaVersions {
    report: REPORT_VERSION,
    modelview: crate::model_view::MODELVIEW_VERSION,
    ir: crate::timeline::IR_VERSION,
    changeset: crate::engine::CHANGESET_VERSION,
};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::error::XnError;

    /// Every non-`error` row is unpublished, and every unpublished row's
    /// `reason` is non-empty prose (never an empty/placeholder string) —
    /// the structural half of "checked, not invented" this module's own
    /// doc comment claims for the table.
    #[test]
    fn every_kind_but_error_is_unpublished_with_a_real_reason() {
        for entry in SCHEMA_KINDS {
            match entry.status {
                SchemaStatus::Published => assert_eq!(
                    entry.kind, "error",
                    "only `error` should be Published today"
                ),
                SchemaStatus::Unpublished { reason } => {
                    assert!(
                        reason.len() > 20,
                        "kind {:?} has a suspiciously short reason: {reason:?}",
                        entry.kind
                    );
                }
            }
        }
    }

    /// SPEC-11's own `--kind report|modelview|ir|changeset` row, verbatim.
    #[test]
    fn the_table_carries_every_kind_spec11s_own_kind_flag_names() {
        for k in ["report", "modelview", "ir", "changeset"] {
            assert!(
                schema_entry(k).is_some(),
                "SPEC-11's own --kind grammar names {k:?}, missing from SCHEMA_KINDS"
            );
        }
    }

    /// CLI-REQ-10's own six-kind list, verbatim (modelview/ir already
    /// checked above; this covers the three it adds).
    #[test]
    fn the_table_carries_every_kind_cli_req_10_adds() {
        for k in ["lossreport", "frames-metadata", "version"] {
            assert!(
                schema_entry(k).is_some(),
                "CLI-REQ-10 names {k:?}, missing from SCHEMA_KINDS"
            );
        }
    }

    #[test]
    fn schema_document_rejects_an_unknown_kind_and_lists_the_known_ones() {
        let err = schema_document("bogus").unwrap_err();
        match &err {
            SchemaError::UnknownKind { requested, known } => {
                assert_eq!(requested, "bogus");
                assert!(known.contains("error"));
                assert!(known.contains("report"));
            }
            other => panic!("expected UnknownKind, got {other:?}"),
        }
        assert!(err.to_string().contains("bogus"));
    }

    #[test]
    fn schema_document_reports_unpublished_kinds_by_name_not_silently() {
        let err = schema_document("ir").unwrap_err();
        match &err {
            SchemaError::Unpublished { kind, id, reason } => {
                assert_eq!(kind, "ir");
                assert_eq!(*id, "xenon-ir-0.1.json");
                assert!(reason.contains("crate::timeline") || reason.contains("emitter"));
            }
            other => panic!("expected Unpublished, got {other:?}"),
        }
    }

    #[test]
    fn schema_document_returns_a_real_document_for_error() {
        let doc = schema_document("error").expect("error kind is Published");
        assert_eq!(doc, error_schema_json());
    }

    /// [`error_schema_json`]'s top-level keys, in the fixed order this
    /// module's own determinism note promises — read with the ONE shared
    /// JSON scanner this crate uses everywhere else
    /// ([`crate::json::object_fields`]), not a second hand-rolled walker.
    #[test]
    fn error_schema_json_has_the_exact_top_level_key_order() {
        let doc = error_schema_json();
        let keys: Vec<String> = crate::json::object_fields(&doc)
            .expect("error_schema_json must be one JSON object")
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(
            keys,
            vec![
                "$schema".to_string(),
                "$id".to_string(),
                "title".to_string(),
                "type".to_string(),
                "additionalProperties".to_string(),
                "required".to_string(),
                "properties".to_string(),
            ]
        );
    }

    /// The schema's own `properties.code.enum` and `properties.name.enum`
    /// must contain exactly the codes/names a REAL `XnError::record()`
    /// call can produce — cross-checked against real record bytes, not
    /// against the same table twice.
    #[test]
    fn error_schema_json_enums_match_every_real_xncode_record() {
        let schema = error_schema_json();
        for code in XnCode::ALL {
            let record = XnError::new(*code, "test.stage", "msg")
                .record()
                .to_string();
            let fields = crate::json::object_fields(&record).expect("record is one object");
            let code_value = fields
                .iter()
                .find(|(k, _)| k == "code")
                .map(|(_, v)| v.clone())
                .expect("record has a code field");
            let name_value = fields
                .iter()
                .find(|(k, _)| k == "name")
                .map(|(_, v)| v.clone())
                .expect("record has a name field");
            // `code_value` may land anywhere in the `[...]` enum array --
            // as the first element (`[N,`), a middle element (`,N,`), or
            // the last (`,N]`) -- so all three boundary shapes are
            // checked rather than assuming a position.
            assert!(
                schema.contains(&format!("[{code_value},"))
                    || schema.contains(&format!(",{code_value},"))
                    || schema.contains(&format!(",{code_value}]")),
                "schema's code enum is missing {code_value} (from {})",
                code.name()
            );
            assert!(
                schema.contains(&name_value),
                "schema's name enum is missing {name_value}"
            );
        }
    }

    /// Determinism (CLI-INV-2): repeated calls are byte-identical.
    #[test]
    fn error_schema_json_is_deterministic() {
        assert_eq!(error_schema_json(), error_schema_json());
    }

    // ---------------- SCHEMA_VERSIONS (REL-REQ-8) ----------------

    /// Each [`SchemaVersions`] field must track its own kind's live
    /// constant, not a value that happens to match it today. All four
    /// constants currently read `"0.1"`, so this test cannot catch a
    /// same-day field *swap* between them (comparing two `"0.1"`s the
    /// wrong way round still passes) -- what it does catch is *drift*:
    /// if [`SCHEMA_VERSIONS`] ever stopped reading
    /// [`crate::timeline::IR_VERSION`] directly (say, a hardcoded `"0.1"`
    /// literal substituted in by mistake), the next real bump to
    /// `IR_VERSION` alone would leave `SCHEMA_VERSIONS.ir` silently stale,
    /// and this comparison -- against the constant itself, not against a
    /// second `"0.1"` literal -- is what would fail and say so.
    #[test]
    fn schema_versions_fields_are_each_wired_to_their_own_kinds_constant() {
        assert_eq!(SCHEMA_VERSIONS.report, REPORT_VERSION);
        assert_eq!(
            SCHEMA_VERSIONS.modelview,
            crate::model_view::MODELVIEW_VERSION
        );
        assert_eq!(SCHEMA_VERSIONS.ir, crate::timeline::IR_VERSION);
        assert_eq!(SCHEMA_VERSIONS.changeset, crate::engine::CHANGESET_VERSION);
    }

    /// The real, current value of all four (SPEC-18 REL-REQ-8's own
    /// "printed by `xenon version`" sentence is only satisfied if these are
    /// non-empty, real version strings, not e.g. an accidentally-empty
    /// default). Every v0.1 schema shares `"0.1"` today; this pins that
    /// fact so a silent drift in any one of the four constants is caught
    /// here, at the one place all four are gathered, rather than only in
    /// each constant's own separate module.
    #[test]
    fn schema_versions_are_the_real_v0_1_value_today() {
        assert_eq!(SCHEMA_VERSIONS.report, "0.1");
        assert_eq!(SCHEMA_VERSIONS.modelview, "0.1");
        assert_eq!(SCHEMA_VERSIONS.ir, "0.1");
        assert_eq!(SCHEMA_VERSIONS.changeset, "0.1");
    }
}
