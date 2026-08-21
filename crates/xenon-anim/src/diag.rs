//! xenon-anim's own crate-scoped diagnostic vocabulary.
//!
//! SPEC-08 shares a project-wide diagnostic *vocabulary* (`broken-
//! reference`/`unsupported-feature`/`invalid-value`/`invalid-structure`)
//! but this project's own established posture is one scoped `Diagnostic`
//! enum per layer, not one type reused everywhere verbatim — see
//! `xenon_model::diag::Diagnostic`'s own doc comment ("the same posture
//! as `xenon_opc::container::ContainerError`"). Reusing
//! `xenon_model::diag::Diagnostic` here would be a worse fit anyway: its
//! `BrokenReference{source,id,target}` shape is a *relationship-edge*
//! diagnostic, and a `p:spTgt@spid` animation target is not a
//! relationship edge (no `source` part, no rel `id`).
//!
//! Mapping these into a future shared SPEC-06 diagnostic catalog (ids,
//! severities, canonical JSON) is out of this slice's scope, same
//! posture `xenon_model::diag`'s own doc comment states for its own enum.

/// Appendix E's closed `handling` set for `invalid-value` records,
/// re-exported from `xenon-model` (single-sourced there; see
/// [`Diagnostic::InvalidValue`]'s own doc comment for why reuse, not
/// redeclaration).
pub use xenon_model::diag::InvalidValueHandling;

/// One recoverable anomaly observed while compiling a `p:timing` tree.
/// Compilation never fails the open (spec08.tex §"Error handling,
/// security, performance": "problems are diagnostics") — every variant
/// here describes a node/trigger that was still produced, just imperfectly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Diagnostic {
    /// AC-REQ-2: a `p:spTgt@spid` does not resolve to any shape currently
    /// in the slide's own shape tree (deleted/renamed/never-existed
    /// shape, or a slide this simplified lookup does not fully replay —
    /// see [`crate::target::resolve_spid`]'s own doc comment on the
    /// duplicate-`cNvPr@id` simplification). The owning node/trigger is
    /// kept, with its target `None` — never dropped ("the IR never omits
    /// a node it parsed").
    BrokenTarget {
        /// The unresolved `spid`, verbatim.
        spid: u32,
    },
    /// v1.9 node-mapping table: an element outside the typed set this
    /// slice recognizes (`p:excl`; any element under a `p:childTnLst`
    /// this slice's own container/behavior walk doesn't map) — kept
    /// raw/approximated ([`crate::node::TimingNode::Unmapped`] or
    /// [`crate::node::TimingContainer::excl_as_par`]), one diagnostic per
    /// instance (table: "diagnostic per instance").
    UnsupportedFeature {
        /// Human-readable detail (which element, what happened).
        detail: String,
    },
    /// AC-REQ-11: a clock value's own normalization clamped or otherwise
    /// adjusted an authored number (negative delay/dur -> 0; beyond the
    /// 24h ceiling -> the ceiling). Structured per Appendix E's own
    /// `invalid-value` detail dictionary (`appendix/appE.tex:362-363`),
    /// the same widening `xenon_model::diag::Diagnostic::InvalidValue`
    /// carries -- the [`InvalidValueHandling`] closed set is *reused*
    /// from `xenon-model` rather than redeclared: the "one scoped
    /// `Diagnostic` enum per layer" posture this module's own doc comment
    /// states is about the enums themselves, not shared closed vocabulary
    /// types (this crate already reuses `xenon_model`'s `ShapeTree`/
    /// `ObjectId` the same way, and ARCH-REQ-1's edge set already grants
    /// the `xenon-anim -> xenon-model` dependency this rides on).
    InvalidValue {
        /// Element/attr path, authored-prefix form -- the same strings
        /// this module already passes as clock-value `context` (e.g.
        /// `"p:cTn@dur"`, `"p:cond@delay"`).
        attr: String,
        /// The authored text, verbatim (e.g. `"-500"`, `"200%"`).
        raw: String,
        /// How the value was absorbed. Every emission site in this crate
        /// clamps today ([`crate::time`]'s AC-REQ-11 normalization is the
        /// only producer), so this is always
        /// [`InvalidValueHandling::Clamped`] -- carried anyway so the
        /// variant *is* the dictionary, not a hardcoded projection a
        /// future non-clamping site would have to re-widen.
        handling: InvalidValueHandling,
        /// The bound the value was clamped to -- `Some` exactly when
        /// `handling` is [`InvalidValueHandling::Clamped`] (Appendix E:
        /// "`clamped_to` (required when clamped)").
        clamped_to: Option<String>,
        /// Human-readable detail (diagnostic text, unchanged role).
        detail: String,
    },
    /// A `dur`/`delay`/`repeatCount` value that is present, is not the
    /// `"indefinite"` sentinel, and does not parse as an integer at all
    /// (v1.9 node-mapping table, "delays/conditions" row: "unparseable =
    /// raw + diagnostic").
    UnparseableClockValue {
        /// Which attribute (e.g. `"p:cTn@dur"`, `"p:cond@delay"`).
        context: String,
        /// The raw authored text, verbatim.
        raw: String,
    },
    /// AC-REQ-11's third clause: a clock value authored as a percentage
    /// (e.g. `"50%"`) whose immediate parent has no concretely resolved
    /// duration to resolve the percentage against — the parent's own
    /// `dur` was never authored, resolved to `"indefinite"`, or is itself
    /// raw-preserved (unparseable or an unresolved percentage in turn).
    /// Spec text, verbatim: "percentage-of-parent times resolve against
    /// the parent's normalized duration where defined, **else compile
    /// opaque**" — this slice's answer to "compile opaque" for a clock
    /// value is [`crate::time::ClockValue::Raw`] (kept verbatim, never
    /// guessed), with this diagnostic pushed alongside it. Distinct from
    /// [`Diagnostic::UnparseableClockValue`]: the percentage syntax itself
    /// parsed just fine here — it is the *resolution* that has nothing
    /// concrete to resolve against.
    UnresolvedPercentageClockValue {
        /// Which attribute (e.g. `"p:cTn@dur"`).
        context: String,
        /// The raw authored percentage text, verbatim (e.g. `"50%"`).
        raw: String,
    },
    /// The extracted `p:timing` bytes themselves failed the SEC-REQ-2
    /// guard or quick-xml's own well-formedness check — includes the
    /// SEC-REQ-7 256-deep nesting ceiling case. See
    /// [`crate::node::compile_timing`]'s own doc comment for why this
    /// slice reports that as a whole-tree failure rather than the
    /// edge-case table's more granular per-subtree opaquing.
    InvalidStructure {
        /// Human-readable detail (the underlying parse error).
        detail: String,
    },
    /// "Trigger & condition mapping" table, `evt="onBegin"/"onEnd"` row:
    /// no usable `p:tn@val` reference found (the `p:tn` child itself is
    /// absent, or its `val` attribute is missing/unparseable) — table:
    /// "dangling = diagnostic + node:null". **Narrower than the table's
    /// own word "dangling"**: this only covers the *structurally absent*
    /// case; actually cross-checking a *present*, well-formed `tn@val`
    /// against the set of `p:cTn@id` values really authored elsewhere in
    /// the same timing tree (the case where the referenced id simply
    /// does not exist) is not implemented in this slice — see
    /// [`crate::trigger::Trigger::NodeBegin`]'s own doc comment.
    DanglingNodeReference {
        /// The triggering event (`"onBegin"` or `"onEnd"`), verbatim.
        evt: String,
    },
    /// AC-REQ-9 edge case ("Media trigger to absent part"): a `p:audio`/
    /// `p:video` behavior's own target shape names a media-file
    /// relationship id (`a:videoFile`/`a:audioFile@r:link`/`@r:embed`)
    /// that does not resolve to a real, present part -- either the id has
    /// no matching `Relationship` row at all in the owning part's own
    /// rels, or the row exists but its `Target` is a dangling reference
    /// (spec text, verbatim: "broken-reference; `media_deps` still lists
    /// the name" -- see [`crate::media::collect_media_deps`]'s own doc
    /// comment for exactly which name survives into `media_deps` for each
    /// of those two broken shapes). The owning `p:audio`/`p:video` node is
    /// kept regardless (this crate's own standing "never drop a node it
    /// parsed" posture, same as [`Diagnostic::BrokenTarget`]).
    BrokenMediaReference {
        /// The `r:link`/`r:embed` relationship id, verbatim.
        rid: String,
        /// The name [`crate::media::collect_media_deps`] still recorded
        /// into `media_deps` for this broken reference.
        name: String,
    },
}
