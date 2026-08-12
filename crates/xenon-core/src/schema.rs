//! SPEC-11 `xenon schema` / CLI-REQ-10: the JSON Schema documents this
//! build publishes, and — far more of them — the ones it does not.
//!
//! ## The search that produced this module's shape
//!
//! SPEC-11's command reference gives `xenon schema` a `--kind report|
//! modelview|ir|changeset` flag and the output "the JSON Schema document";
//! CLI-REQ-10 widens the set ("report / ModelView / IR / LossReport /
//! frames-metadata / version") and says "no CLI-private JSON shapes;
//! `xenon schema` can print each (CLI is self-describing for agents)".
//! Both sentences presuppose that the schema documents exist. Appendix E
//! says where: "The thirteen v0.1 `.schema.json` artifacts (options,
//! queries, report, error, IR, changeset, loss summary, transaction/result,
//! worker protocol) are repository files produced with the first code and
//! validated in CI against every fixture" (`appendix/appE.tex`), a claim
//! Appendix L repeats (`appendix/appL-body.tex`, P0-15: "the
//! `.schema.json` artifacts are repository files, produced with the first
//! code, validated in CI").
//!
//! They are not. A repository-wide search for `*.schema.json` (and for any
//! file whose name contains "schema") outside `target/` and `.git/`
//! returns **nothing**; the only `.json` files tracked here are five
//! corpus manifests, three corpus `.expect.json` files, and
//! `tools/coverage-grid.json`. The strings `error-0.1.schema.json`,
//! `report-0.1.schema.json`, `options-0.1.schema.json`,
//! `transaction.schema.json`, `cli-events-0.1.schema.json` and
//! `log-0.1.schema.json` appear only inside `.tex` prose and inside one
//! Rust doc comment (`crate::error`'s). Appendix L C.8 and Appendix E each
//! carry *abridged* skeletons, described in their own words as "the review
//! surface" — prose, not artifacts, and explicitly not the files.
//!
//! So for almost every kind the truthful answer to `xenon schema --kind K`
//! is "this build does not publish that schema, and here is precisely
//! why", not a document invented on the spot. [`SCHEMA_KINDS`] is that
//! answer, one row per kind SPEC-11 or CLI-REQ-10 names, each carrying the
//! citation that asks for it and — when unpublished — a reason that is a
//! statement about *this workspace*, checked against it, not a guess.
//!
//! ## The one published kind, and what "published" means here
//!
//! `error` is the exception, and it is the exception for a specific
//! reason: unlike every other kind, the exact bytes of an error record are
//! already pinned by a test in the module that builds them
//! (`crate::error`'s `record_has_the_exact_api_req_27_field_order_and_
//! shape`, an exact string equality over `XnError::record()`), and the
//! catalog those records draw their `code`/`name` from is frozen by
//! API-REQ-25 and enumerated in [`crate::error::XnCode::ALL`]. A schema for
//! that shape is therefore *derivable* rather than *inventable*:
//! [`error_schema_json`] builds it from `XnCode::ALL` and
//! `crate::error::ERROR_SCHEMA_VERSION` — the same constants the record
//! builder itself uses — so the two cannot drift apart by construction,
//! and this module's own tests re-check the emitted schema against the
//! keys a real `XnError::record()` actually contains, in order.
//!
//! **What "published" does not mean here, stated plainly.** This is not
//! one of Appendix E's thirteen repository artifacts: there is still no
//! `error-0.1.schema.json` file, CI still validates no fixture against it,
//! and no JSON Schema validator exists anywhere in this workspace (the
//! cross-checks below are hand-rolled string comparisons against real
//! record bytes, which is a weaker guarantee than a validator over a
//! corpus). It also deliberately diverges from Appendix L C.8's own
//! skeleton in three places, each because the skeleton describes a
//! stricter contract than the code actually keeps:
//!
//! 1. C.8's `"required":["error_version","code","name","stage","message"]`
//!    omits `details`, and Appendix E's condensed form requires only three
//!    fields. `XnError::with_details` always emits all six, so all six are
//!    required here — the schema describes the builder, not the prose.
//! 2. C.8 constrains `stage` with `"pattern":"^[a-z_]+(\\.[a-z_]+)*$"` and
//!    `message` with `"maxLength":512`. Neither is enforced at
//!    construction: `stage` and `message` are caller-supplied `impl
//!    Into<String>` parameters with no validation. Asserting those
//!    constraints in a published schema would promise a guarantee the code
//!    does not make, so both are plain `{"type":"string"}` and this note
//!    is the disclosure.
//! 3. C.8's `code` enum is `[1..14, 99]` — it omits `0` (`XN_OK`) and
//!    C.8's `name` pattern `^E_[A-Z_]+$` cannot match `"XN_OK"` either.
//!    `XnError::new(XnCode::Ok, …)` is constructible and would produce
//!    exactly that record, so both enums here are generated from the full
//!    sixteen-entry catalog. `http_status` (C.8's "hosted projection
//!    only") is absent, because this builder never emits it and
//!    `additionalProperties` is `false`.
//!
//! ## Determinism
//!
//! CLI-INV-2 requires byte-identical stdout for identical input.
//! [`error_schema_json`] walks [`crate::error::XnCode::ALL`] in its fixed
//! declaration order and emits every key at a fixed position, so repeated
//! calls produce identical bytes; the exact string is pinned by a test
//! below, the same posture `crate::error::XnError::record` and
//! `crate::timeline` already established (no JSON library exists in this
//! workspace to guarantee key order).

use crate::error::{json_string, XnCode, ERROR_SCHEMA_VERSION};

/// Whether this build can hand a caller the named schema document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaStatus {
    /// [`schema_document`] returns a real document for this kind.
    Published,
    /// [`schema_document`] returns [`SchemaError::Unpublished`] carrying
    /// this reason. The reason is a checked statement about this
    /// workspace (see each [`SCHEMA_KINDS`] row), not a placeholder.
    Unpublished { reason: &'static str },
}

/// One row of the `xenon schema` publication table.
#[derive(Debug, Clone, Copy)]
pub struct SchemaEntry {
    /// The `--kind` token a caller types.
    pub kind: &'static str,
    /// The schema's own spec-given identity (its `$id`/filename in the
    /// appendix prose that names it), so a reader can find the prose even
    /// when there is no file.
    pub id: &'static str,
    /// The requirement or appendix section that asks for this schema.
    pub cited_by: &'static str,
    /// Published, or unpublished-with-a-reason.
    pub status: SchemaStatus,
}

/// Every schema kind SPEC-11's `xenon schema --kind` row or CLI-REQ-10's
/// own list names, plus `error`.
///
/// A `Vec`/slice, not a map: ARCH-REQ-18/DM-REQ-14 ban `HashMap`/`HashSet`
/// on output-affecting paths, and this table *is* an output-affecting path
/// (`xenon schema` prints it in this order). The order is the order the
/// two spec citations introduce the kinds — SPEC-11's `--kind
/// report|modelview|ir|changeset` first, then CLI-REQ-10's additions,
/// then `error` — rather than alphabetical, so the table reads as the
/// spec reads.
///
/// **Why `error` is in a list neither citation spells.** SPEC-11's own
/// "Self-contained machine-output contract" section says a failed
/// operation's payload under `--json` is "the error-0.1 record on exit 2"
/// — i.e. the error record is one of the documents the CLI itself emits,
/// which puts it squarely inside CLI-REQ-10's "every `--json` document is
/// one of the published schemas ... no CLI-private JSON shapes" rule.
/// Appendix L C.8 likewise lists error alongside report and options as one
/// of "the three highest-traffic contracts". Omitting it from a
/// self-describing `schema` command would leave the one shape this build
/// can actually describe undiscoverable.
pub const SCHEMA_KINDS: &[SchemaEntry] = &[
    SchemaEntry {
        kind: "report",
        id: "report-0.1.schema.json",
        cited_by: "SPEC-11 command reference (--kind report); CLI-REQ-10; App L C.8",
        status: SchemaStatus::Unpublished {
            reason: "the engine does emit a report document (Engine::verify -> \
                     xenon_verify::report::Report::to_json_string), but no report-0.1 \
                     schema file exists in this repository and nothing generates one; \
                     App L C.8's listing is an abridged skeleton in .tex prose, which \
                     that appendix itself calls \"the review surface\", not the artifact",
        },
    },
    SchemaEntry {
        kind: "modelview",
        id: "modelview-0.1.schema.json",
        cited_by: "SPEC-11 command reference (--kind modelview); CLI-REQ-10",
        status: SchemaStatus::Unpublished {
            reason: "the engine does emit a ModelView document (Engine::model_view -> \
                     String), but no modelview schema file or skeleton exists anywhere \
                     in this repository -- not even as appendix prose to transcribe",
        },
    },
    SchemaEntry {
        kind: "ir",
        id: "xenon-ir-0.1.json",
        cited_by: "SPEC-11 command reference (--kind ir); CLI-REQ-10; App E section 3",
        status: SchemaStatus::Unpublished {
            reason: "App E section 3 carries the normative IR schema as .tex prose, but no \
                     schema file exists here; and this build's emitter \
                     (crate::timeline) fills only 7 of that schema's ~30 leaf fields, so \
                     a schema generated from the emitter would describe the partial \
                     output rather than the normative contract, and transcribing the \
                     prose would publish a schema this build's own `xenon timeline` \
                     output does not satisfy",
        },
    },
    SchemaEntry {
        kind: "changeset",
        id: "changeset-0.1.schema.json",
        cited_by: "SPEC-11 command reference (--kind changeset); App E \"Transaction, \
                   result, and ChangeSet schemas (condensed)\"",
        status: SchemaStatus::Unpublished {
            reason: "no changeset JSON is produced anywhere in this build at all: \
                     Engine::last_changeset returns a Rust &ChangeSet, not a document, \
                     and no serializer for it exists -- so there is no emitted shape to \
                     describe even if the prose skeleton were transcribed",
        },
    },
    SchemaEntry {
        kind: "lossreport",
        id: "xenon-lossreport-0.1.json",
        cited_by: "CLI-REQ-10; App E \"LossReport schema (condensed)\"",
        status: SchemaStatus::Unpublished {
            reason: "the only loss-report document this build emits is one fixed constant \
                     (Engine::serialize's UNEDITED_LOSS_SUMMARY, which says of itself \
                     \"detector\":\"not-run\"); no loss detector runs, so a published \
                     schema would describe a placeholder, not a computed report",
        },
    },
    SchemaEntry {
        kind: "frames-metadata",
        id: "frames-0.1.schema.json",
        cited_by: "CLI-REQ-10",
        status: SchemaStatus::Unpublished {
            reason: "nothing in this workspace mentions frames metadata at all -- the \
                     animation-frame render surface CLI-REQ-10 names it for does not \
                     exist, so there is neither a file nor an emitted shape",
        },
    },
    SchemaEntry {
        kind: "version",
        id: "version-0.1.schema.json",
        cited_by: "CLI-REQ-6; CLI-REQ-10",
        status: SchemaStatus::Unpublished {
            reason: "`xenon version` prints one human-readable line and no JSON document \
                     at all (CLI-REQ-6's \"engine + schema versions triple\" has no \
                     schema half to report -- which is this very table's subject), so \
                     there is no shape to publish a schema for",
        },
    },
    SchemaEntry {
        kind: "error",
        id: "error-0.1.schema.json",
        cited_by: "API-REQ-27; App L C.8; SPEC-11 machine-output contract \
                   (\"the error-0.1 record on exit 2\")",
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
        /// built here rather than in the CLI so the "what can I ask for"
        /// answer has exactly one source.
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
/// `crate::error::ERROR_SCHEMA_VERSION`.
///
/// Single-line, like every other JSON document this workspace emits
/// (`XnError::record`, `crate::timeline::timeline_ir_json`,
/// `xenon-cli`'s `open`/`inspect` payloads) — there is no pretty-printer
/// here and adding one would be a second, untested formatting surface.
///
/// See this module's own doc comment for the three documented divergences
/// from Appendix L C.8's abridged skeleton and for exactly how weak or
/// strong the word "published" is here.
#[must_use]
pub fn error_schema_json() -> String {
    let mut out = String::new();
    out.push_str("{\"$schema\":\"https://json-schema.org/draft/2020-12/schema\"");
    out.push_str(",\"$id\":\"error-0.1.schema.json\"");
    out.push_str(",\"title\":\"Xenon structured error record (API-REQ-27)\"");
    out.push_str(",\"type\":\"object\",\"additionalProperties\":false");
    // The six keys `XnError::with_details` always emits, in the order it
    // emits them (Appendix D's own worked-example field order).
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
    // see this module's doc comment, divergence 2.
    out.push_str("]},\"stage\":{\"type\":\"string\"},\"message\":{\"type\":\"string\"}");
    out.push_str(",\"details\":{\"type\":\"object\"}}}");
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::error::XnError;

    /// Extract a JSON object's **top-level** keys, in order, from a
    /// single-line document. Deliberately hand-rolled and deliberately
    /// small: this workspace links no JSON parser, and the only inputs it
    /// is ever given here are two strings this crate itself just built.
    /// It tracks string state and backslash escapes so a `message` value
    /// containing `":` or `}` cannot be mistaken for structure.
    fn top_level_keys(json: &str) -> Vec<String> {
        let mut keys = Vec::new();
        let mut depth = 0usize;
        let mut in_string = false;
        let mut escaped = false;
        let mut current = String::new();
        // True while the next string literal we meet would be a key
        // (i.e. we are directly after `{` or after a `,` at depth 1).
        let mut expect_key = false;
        for c in json.chars() {
            if in_string {
                if escaped {
                    escaped = false;
                    current.push(c);
                } else if c == '\\' {
                    escaped = true;
                    current.push(c);
                } else if c == '"' {
                    in_string = false;
                    if expect_key && depth == 1 {
                        keys.push(current.clone());
                        expect_key = false;
                    }
                } else {
                    current.push(c);
                }
                continue;
            }
            match c {
                '"' => {
                    in_string = true;
                    current.clear();
                }
                '{' => {
                    depth += 1;
                    expect_key = depth == 1;
                }
                '[' => depth += 1,
                '}' | ']' => {
                    depth = depth.saturating_sub(1);
                    expect_key = false;
                }
                ',' => expect_key = depth == 1,
                _ => {}
            }
        }
        keys
    }

    /// The `"required":[...]` array of the generated schema, parsed back
    /// out of the emitted text (not read from the source constant), so
    /// the cross-checks below really compare *the document* against *a
    /// record* rather than one constant against itself.
    fn required_list(schema: &str) -> Vec<String> {
        let start = schema
            .find("\"required\":[")
            .expect("schema has a required array")
            + "\"required\":[".len();
        let end = start + schema[start..].find(']').expect("required array closes");
        schema[start..end]
            .split(',')
            .map(|s| s.trim_matches('"').to_string())
            .collect()
    }

    #[test]
    fn top_level_keys_ignores_structure_inside_strings_and_nested_objects() {
        // The helper above is test infrastructure that the real
        // assertions depend on, so it gets its own adversarial case: a
        // value containing `":`, `{`, `}` and an escaped quote, plus a
        // nested object whose keys must NOT be reported.
        let json = r#"{"a":"x\":{ }y","b":{"inner":1},"c":[{"deep":2}],"d":3}"#;
        assert_eq!(top_level_keys(json), vec!["a", "b", "c", "d"]);
    }

    /// The exact bytes, pinned as a string equality rather than a
    /// `contains` check — field order, punctuation and the full catalog
    /// enums all at once (CLI-INV-2's byte-determinism is only meaningful
    /// if the bytes are pinned somewhere).
    #[test]
    fn error_schema_document_is_exactly_these_bytes() {
        assert_eq!(
            error_schema_json(),
            concat!(
                r#"{"$schema":"https://json-schema.org/draft/2020-12/schema","#,
                r#""$id":"error-0.1.schema.json","#,
                r#""title":"Xenon structured error record (API-REQ-27)","#,
                r#""type":"object","additionalProperties":false,"#,
                r#""required":["error_version","code","name","stage","message","details"],"#,
                r#""properties":{"error_version":{"const":"0.1"},"#,
                r#""code":{"type":"integer","enum":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,99]},"#,
                r#""name":{"type":"string","enum":["XN_OK","E_INVALID_ARG","E_NOT_OPC","#,
                r#""E_MALFORMED_REQUIRED","E_RESOURCE","E_CANCELLED","E_RANGE","#,
                r#""E_UNKNOWN_OBJECT","E_MUTATION_REJECTED","E_SERIALIZE","E_FONT","#,
                r#""E_QUERY","E_BUSY","E_ENCRYPTED","E_INVALID_HANDLE","E_INTERNAL"]},"#,
                r#""stage":{"type":"string"},"message":{"type":"string"},"#,
                r#""details":{"type":"object"}}}"#
            )
        );
    }

    /// **The load-bearing cross-check.** The schema's `required` array must
    /// be exactly the top-level keys a real [`XnError::record`] emits, in
    /// the order it emits them. This is what makes the document a
    /// description of the code rather than a transcription of prose: break
    /// the record builder's field order and this fails.
    #[test]
    fn schema_required_list_equals_a_real_records_top_level_keys_in_order() {
        let e = XnError::with_details(
            XnCode::Resource,
            "open.parse_slide",
            "budget exceeded",
            r#"{"limit":"max_parts"}"#,
        );
        let record_keys = top_level_keys(e.record());
        let schema_required = required_list(&error_schema_json());
        assert_eq!(
            record_keys,
            schema_required,
            "the published error schema's required[] must be the record's own \
             top-level keys in order; record was {}",
            e.record()
        );
    }

    /// `additionalProperties:false` is only honest if `properties` covers
    /// every key a record can carry. Checked against a *second*, differently
    /// constructed record (empty `details`, a different code and stage) so
    /// the two record-derived tests cannot both pass on one lucky input.
    #[test]
    fn schema_properties_cover_every_key_a_real_record_emits() {
        let e = XnError::new(XnCode::InvalidHandle, "api.validate", "no such handle");
        let schema = error_schema_json();
        for key in top_level_keys(e.record()) {
            let needle = format!("\"{key}\":{{");
            assert!(
                schema.contains(&needle),
                "record key {key:?} has no `properties` entry, but the schema declares \
                 additionalProperties:false; schema was {schema}"
            );
        }
    }

    /// Both generated enums must cover the whole frozen catalog — every
    /// code number and every symbol, checked one at a time against
    /// [`XnCode::ALL`] rather than against a second hand-written list.
    #[test]
    fn schema_enums_cover_every_frozen_catalog_entry() {
        let schema = error_schema_json();
        assert_eq!(XnCode::ALL.len(), 16, "API-REQ-25's catalog has 16 entries");
        for code in XnCode::ALL {
            assert!(
                schema.contains(&format!("\"{}\"", code.name())),
                "catalog symbol {} missing from the schema's name enum: {schema}",
                code.name()
            );
        }
        // The number enum is checked as a whole substring so a code that
        // appeared only *inside another number* (e.g. "1" inside "14")
        // cannot pass by accident.
        let numbers: Vec<String> = XnCode::ALL.iter().map(|c| c.as_i32().to_string()).collect();
        let expected = format!("\"enum\":[{}]", numbers.join(","));
        assert!(
            schema.contains(&expected),
            "expected the code enum {expected} in {schema}"
        );
    }

    #[test]
    fn error_schema_json_is_byte_stable_across_calls() {
        assert_eq!(error_schema_json(), error_schema_json());
    }

    /// `error` is the only published kind, and asking for it really does
    /// return the generated document.
    #[test]
    fn error_is_the_only_published_kind_and_it_returns_the_generated_document() {
        let published: Vec<&str> = SCHEMA_KINDS
            .iter()
            .filter(|e| e.status == SchemaStatus::Published)
            .map(|e| e.kind)
            .collect();
        assert_eq!(published, vec!["error"]);
        assert_eq!(schema_document("error").unwrap(), error_schema_json());
    }

    /// Every unpublished row must carry a non-empty reason, and asking for
    /// it must fail with that reason rather than with an empty or generic
    /// message — the whole point of this module is that the refusal is
    /// informative.
    #[test]
    fn every_unpublished_kind_refuses_with_its_own_named_reason() {
        let mut checked = 0usize;
        for entry in SCHEMA_KINDS {
            let SchemaStatus::Unpublished { reason } = entry.status else {
                continue;
            };
            checked += 1;
            assert!(
                reason.len() > 40,
                "kind {} has a stub reason: {reason:?}",
                entry.kind
            );
            let err = schema_document(entry.kind).expect_err("unpublished kinds must refuse");
            match err {
                SchemaError::Unpublished {
                    kind,
                    id,
                    reason: got,
                } => {
                    assert_eq!(kind, entry.kind);
                    assert_eq!(id, entry.id);
                    assert_eq!(got, reason);
                }
                other => panic!("expected Unpublished for {}, got {other:?}", entry.kind),
            }
        }
        assert_eq!(
            checked,
            SCHEMA_KINDS.len() - 1,
            "exactly one kind (error) should be published"
        );
    }

    /// An invented kind is a *different* failure from an unpublished one —
    /// `xenon-cli` maps them to different exit codes (3 vs 2), so the
    /// distinction has to be made here, once.
    #[test]
    fn an_invented_kind_is_unknown_not_unpublished() {
        let err = schema_document("definitely-not-a-kind").expect_err("must fail");
        match err {
            SchemaError::UnknownKind { requested, known } => {
                assert_eq!(requested, "definitely-not-a-kind");
                assert!(known.contains("report"), "known list was {known:?}");
                assert!(known.contains("error"), "known list was {known:?}");
            }
            other => panic!("expected UnknownKind, got {other:?}"),
        }
    }

    /// Table hygiene: no duplicate `--kind` token (a duplicate would make
    /// `schema_entry`'s `find` silently prefer the first row and leave the
    /// second unreachable), and every row cites something.
    #[test]
    fn kind_tokens_are_unique_and_every_row_cites_a_requirement() {
        for (i, a) in SCHEMA_KINDS.iter().enumerate() {
            assert!(!a.cited_by.is_empty(), "row {} cites nothing", a.kind);
            assert!(!a.id.is_empty(), "row {} names no schema id", a.kind);
            for b in SCHEMA_KINDS.iter().skip(i + 1) {
                assert_ne!(a.kind, b.kind, "duplicate kind token {:?}", a.kind);
            }
        }
    }

    /// The seven kinds SPEC-11's own `--kind` row and CLI-REQ-10's own
    /// list name must all be present — a table that quietly dropped one
    /// would make `xenon schema` under-report the gap it exists to report.
    #[test]
    fn the_table_covers_every_spec_named_kind() {
        for kind in [
            "report",
            "modelview",
            "ir",
            "changeset",
            "lossreport",
            "frames-metadata",
            "version",
        ] {
            assert!(
                schema_entry(kind).is_some(),
                "spec-named kind {kind:?} missing from SCHEMA_KINDS"
            );
        }
    }
}
