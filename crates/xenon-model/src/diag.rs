//! Package-open diagnostics (SPEC-03 vocabulary).
//!
//! SPEC-03's error classes make everything here *recoverable*: diagnostics
//! are report content, never errors (API-REQ-16). The variants use the
//! spec's own names — `duplicate-rel-id` and `invalid-structure` warnings
//! (IO-A1), `broken-reference` (IO-REQ-3 / rel edge table), the
//! self-referential-rel row, the IO-A8 duplicate-Default rule, the
//! `duplicate-part` and `malformed-part` warns of the SPEC-03 edge table,
//! and `invalid-value` (§"Part-name normalization & classification").
//! Mapping into the SPEC-06 diagnostic catalog (ids, severities, JSON)
//! lands with the verify layer; this enum is the crate-internal rich form,
//! the same posture as `xenon_opc::container::ContainerError`.

/// How an invalid value was absorbed — Appendix E's own closed `handling`
/// enum for the `invalid-value` detail dictionary
/// (`appendix/appE.tex:362-363`), modeled as a real enum rather than a
/// `String` so an emission site can never author a wire spelling outside
/// the dictionary's closed three-value set. Single-sourced here (this
/// crate is the workspace's dependency floor for diagnostics-carrying
/// crates) and reused by `xenon-anim`'s own scoped `Diagnostic` enum: the
/// established "one scoped `Diagnostic` enum per layer" posture is about
/// the *enums* themselves, not about shared closed vocabulary types —
/// `xenon-anim` already reuses this crate's `ShapeTree`/`ObjectId` the
/// same way, and duplicating a normative closed set invites drift the
/// schema-stability tests would only catch after the fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidValueHandling {
    /// The attribute's authored value (or its absence, for a required
    /// attribute) was not used; the modeled default took its place.
    AttributeIgnoredDefaultUsed,
    /// The authored value was out of range and clamped to a bound; the
    /// owning [`Diagnostic::InvalidValue`]'s `clamped_to` carries the
    /// bound (required exactly and only for this handling — Appendix E:
    /// "`clamped_to` (required when clamped)").
    Clamped,
    /// The whole owning element was skipped (not lifted / not entered
    /// into the parsed map); its bytes still round-trip.
    ElementSkipped,
}

impl InvalidValueHandling {
    /// The Appendix E wire spelling, verbatim.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            InvalidValueHandling::AttributeIgnoredDefaultUsed => "attribute_ignored_default_used",
            InvalidValueHandling::Clamped => "clamped",
            InvalidValueHandling::ElementSkipped => "element_skipped",
        }
    }
}

/// One recoverable anomaly observed while opening a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Diagnostic {
    /// IO-A1 step 2: duplicate `Id` within one rels part. Both edges are
    /// kept; navigation uses the first (documented tie-break).
    DuplicateRelId {
        /// Source part of the rels part carrying the duplicate.
        source: String,
        /// The duplicated relationship id.
        id: String,
    },
    /// IO-A1 step 4: more than one package-level officeDocument edge
    /// (first in file order wins), or a structurally invalid required
    /// construct that stays recoverable.
    InvalidStructure {
        /// Human-readable detail (diagnostic text, not an output path).
        detail: String,
    },
    /// Rel edge table: internal target absent or unresolvable — the edge
    /// is retained and round-trips; navigation is nil (IO-REQ-3).
    BrokenReference {
        /// Source part whose rels part carries the edge.
        source: String,
        /// Relationship id.
        id: String,
        /// The target string, verbatim as authored.
        target: String,
    },
    /// Rel edge table: self-referential rel — navigational nil +
    /// diagnostic; preserved (IO-A1).
    SelfReference {
        /// Source part (== resolved target).
        source: String,
        /// Relationship id.
        id: String,
    },
    /// IO-A8 edge rule: two Defaults for one extension (the spec pins the
    /// case-differing form) — first wins, both preserved.
    DuplicateDefault {
        /// The losing row's extension, as authored.
        extension: String,
    },
    /// SPEC-03 edge table: duplicate member name — last wins content,
    /// both recorded (`duplicate-part` warn).
    DuplicatePartName {
        /// The duplicated part name (lookup form).
        name: String,
    },
    /// SPEC-03 edge table / error classes: a part whose bytes could not be
    /// read or whose XML could not be parsed where the open path needed it
    /// — bytes retained, lift skipped, continue (`malformed-part` warn,
    /// IO-REQ-15).
    MalformedPart {
        /// Part name (lookup form) or raw member name when no part name
        /// exists.
        name: String,
        /// Human-readable detail.
        detail: String,
    },
    /// §"Part-name normalization & classification": a value that parses
    /// but is not usable as declared (`invalid-value` info). Structured
    /// per Appendix E's own `invalid-value` detail dictionary
    /// (`appendix/appE.tex:362-363`): `attr`/`raw`/`handling` required,
    /// `clamped_to` required exactly when `handling` is
    /// [`InvalidValueHandling::Clamped`] (no emission site in this crate
    /// clamps today, so every site here carries `clamped_to: None` — the
    /// field exists so the variant *is* the dictionary, not a subset a
    /// future clamping site would have to re-widen).
    InvalidValue {
        /// Part the anomaly is about, lookup form (leading `/`) — the
        /// *subject* part, not the carrier stream: a bad rels row names
        /// the rels stream's source part (the same convention
        /// [`Diagnostic::BrokenReference::source`] uses), a role/type
        /// disagreement names the part whose declared type disagrees, and
        /// `[Content_Types].xml`'s own malformed rows name
        /// `[Content_Types].xml` itself (the one OPC member with a fixed
        /// name and no leading-slash part form).
        part: String,
        /// Element/attr path in authored-prefix form (Appendix E's own
        /// example spelling, e.g. `p:ph/@idx`; unprefixed for the
        /// no-prefix content-types/rels vocabularies, e.g.
        /// `Relationship/@TargetMode`). An element path alone (no `/@`)
        /// scopes the record to the whole element — used when no single
        /// authored scalar is at fault (e.g. an `a:xfrm` whose typed
        /// attribute set failed to parse as a unit).
        attr: String,
        /// The authored value, verbatim where it decodes, lossy-decoded
        /// where it does not, `""` where the attribute/value is absent
        /// entirely or the anomaly is element-scoped — the honest
        /// projection of what each site actually knows. Uncapped here
        /// (crate-internal rich form); Appendix E's 256-byte cap is the
        /// wire boundary's job (the verify-layer mapping), not this
        /// enum's.
        raw: String,
        /// How the value was absorbed (closed set, Appendix E).
        handling: InvalidValueHandling,
        /// The bound the value was clamped to — `Some` exactly when
        /// `handling` is [`InvalidValueHandling::Clamped`].
        clamped_to: Option<String>,
        /// Human-readable detail (diagnostic text, unchanged role).
        detail: String,
    },
    /// SPEC-01 §5 / B.4: duplicate `cNvPr@id` within one part — the
    /// first occurrence keeps the derived id, later ones take
    /// `:dup<ordinal>` (`duplicate-id` warning; DM-A1 step 4).
    DuplicateId {
        /// Part carrying the duplicate.
        part: String,
        /// The duplicated authored id (re-emitted verbatim regardless).
        cnvpr_id: u32,
    },
    /// SPEC-01 DM-REQ-19: a structural ceiling was breached — lifting of
    /// the named part stopped, its bytes stay opaque and authoritative
    /// (`resource-limit` warning).
    ResourceLimit {
        /// Part whose lift stopped.
        part: String,
        /// Which ceiling, and what happens next.
        detail: String,
    },
    /// SPEC-01 §"Algorithm DM-A2 — object-graph validation (post-lift)"
    /// step 5: a `p:ph@idx` value repeats among a part's top-level shapes
    /// (the same non-recursive scope `xenon_layout::placeholder`'s own
    /// candidate scan already uses — placeholders are never authored
    /// nested inside a `p:grpSp` in any real-world corpus file this
    /// project has found, and SPEC-04's placeholder-matching algorithm
    /// only ever looks at spTree's top level). Both shapes keep their
    /// authored `idx` unchanged; this is purely informational — SPEC-04's
    /// own matching rule (not this diagnostic) decides which one, if any,
    /// a downstream chain lookup resolves to (`duplicate-placeholder`
    /// info).
    DuplicatePlaceholder {
        /// Part carrying the duplicate.
        part: String,
        /// The repeated `p:ph@idx` value, verbatim.
        idx: u32,
    },
    /// SPEC-01 §"Algorithm DM-A2 — object-graph validation (post-lift)"
    /// step 1: two (or more) `p:sldIdLst/p:sldId` entries resolve to the
    /// *same* slide part — "entries are unique" is one half of that
    /// step's compound check, and its own text bundles a failure of
    /// either half under one "broken-reference error-severity" outcome.
    /// A dedicated variant (not the existing [`Diagnostic::BrokenReference`])
    /// is used here anyway, following the same precedent
    /// [`Diagnostic::DuplicateId`]/[`Diagnostic::DuplicatePlaceholder`]
    /// already set for other DM-A1/DM-A2 anomalies: this case is fully
    /// *resolvable* (unlike `BrokenReference`'s dangling/unresolvable
    /// shape, whose `target` field is documented as "the target string,
    /// verbatim as authored" — a duplicate's second entry has no such
    /// unauthored-target story to tell), so reusing that variant's field
    /// shape for a different meaning would be a worse fit than a small
    /// new one. First occurrence keeps no diagnostic (it is the one
    /// that "won"); every later entry sharing its resolved part gets one.
    DuplicateSlideReference {
        /// The officeDocument part whose own `p:sldIdLst` carries the
        /// duplicate (almost always `/ppt/presentation.xml`, but never
        /// hardcoded — resolved via the rel graph like every other part
        /// name in this crate).
        office_document: String,
        /// The slide part name more than one `p:sldId` entry resolves to.
        part: String,
    },
}
