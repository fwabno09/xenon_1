//! Parses and classifies `p:transition` (spec08.tex's own
//! `transitions_set_v0`) — the per-slide slide-transition element, a
//! sibling of `p:timing` directly under `p:sld`'s own root level (real
//! ECMA-376 `CT_Slide`'s sequence: `cSld`, `clrMapOvr?`, `transition?`,
//! `timing?`, ...), so it lands in the identical `LiftedPart::root_unknown`
//! bag `p:timing` does, found the identical way ([`raw::find_element_bytes`]
//! is generic over any element local name — see that function's own doc
//! comment).
//!
//! Scope of this module (see this crate's own top-level doc comment for the
//! full "done vs. deferred" account — this closes the `p:transition`/
//! `transitions_set_v0` half of "`p:transition` and `p:bldLst`... neither
//! is read/diagnosed yet", `p:bldLst` remains untouched): locates the one
//! `p:transition` element (if any) for a slide; classifies its own visual-
//! effect child element against `transitions_set_v0`, Appendix E's own
//! closed six-value `Transition.kind` enum (`appendix/appE.tex`'s JSON
//! Schema, verbatim: `"kind":{"enum":["none","cut","fade","push","wipe",
//! "split"]}`) — everything else opaque (see [`TransitionClassification`]'s
//! own doc comment for the open design question this raises and how this
//! slice resolves it); reads `advClick`/(local-name-matched) `dur`/`advTm`
//! into [`TransitionInfo::duration_ms`]/[`Advance`]; reads `dir` as a raw
//! string, never mapped onto a closed 8-way enum, matching
//! [`crate::node::EffectClassification::Typed::dir`]'s own identical
//! posture and the identical spec citation
//! (spec08.tex's "IR full schema" table: `Transition | ... dir? | ...` —
//! `appE.tex`'s own JSON Schema: `"dir":{"type":"string"}`, not a closed
//! enum).
//!
//! ## Real ECMA-376 shape this module reads, briefly
//!
//! `p:transition`'s own real schema (`CT_SlideTransition`) is: an optional
//! *single* child chosen from a large `EG_SlideTransition` choice group
//! (`p:cut`/`p:fade`/`p:push`/`p:wipe`/`p:split`/`p:blinds`/`p:checker`/
//! `p:circle`/`p:comb`/`p:cover`/`p:diamond`/`p:dissolve`/`p:newsflash`/
//! `p:plus`/`p:pull`/`p:random`/`p:randomBar`/`p:strips`/`p:wedge`/
//! `p:wheel`/`p:zoom`/… plus later `p14:`/`p15:`-namespaced extension
//! transitions such as `prism`, `vortex`, `gallery`, reached only via
//! `mc:AlternateContent` — see "PowerPoint's wrapped form" below), then an
//! optional `p:sndAc` (a transition sound action, unrelated to visual
//! kind) and an optional `p:extLst`; plus its own
//! `spd`/`advClick`/`advTm` attributes. `spd` (`"slow"`/`"med"`/`"fast"`, a
//! *qualitative* speed) has no corresponding field anywhere in Appendix E's
//! `Transition` JSON object at all — deliberately left unmodeled here, not
//! an oversight.
//!
//! `duration_ms` deserves its own note: the base ECMA-376 schema above has
//! **no** numeric transition-duration attribute at all (only the
//! qualitative `spd`) — yet Appendix E's own `Transition` JSON Schema
//! requires `duration_ms` (`"required":["kind","duration_ms","advance"]`).
//! Real PowerPoint (2013+) closes that exact gap with its own `p14:dur`
//! extension attribute (namespace
//! `http://schemas.microsoft.com/office/powerpoint/2010/main`), which this
//! module reads through [`raw::attr`]'s existing local-name-only matching
//! (see `raw.rs`'s own top doc comment) — the identical "prefix-agnostic is
//! enough for this narrow, well-known subtree" posture already applied to
//! every other attribute/element this crate reads, here picking up a
//! `p14:`-prefixed attribute for free without this module needing to know
//! that prefix exists. When no `dur`-local-name attribute was authored at
//! all (the common case — most real decks only ever author `spd`),
//! [`TransitionInfo::duration_ms`] is `None`: this slice does not invent a
//! numeric duration by mapping the qualitative `spd` enum onto a guessed
//! millisecond value.
//!
//! ## PowerPoint's wrapped form, and which branch is read
//!
//! PowerPoint writes `p14:dur` only inside Markup Compatibility: any
//! transition with a custom duration (and every effect newer than
//! ECMA-376) is stored as
//! `<mc:AlternateContent><mc:Choice Requires="p14"><p:transition … p14:dur=…>
//! …</p:transition></mc:Choice><mc:Fallback><p:transition …>…</p:transition>
//! </mc:Fallback></mc:AlternateContent>`, with no plain `p:transition` at
//! all. So when the root bag holds no plain `p:transition`,
//! [`compile_transition`] looks inside the first `mc:AlternateContent`
//! that wraps one, and must pick a branch:
//!
//! - **The Fallback is the baseline.** Markup Compatibility hands it to
//!   every consumer that does not understand the Choice's namespaces, and
//!   this reader does not understand p14 or p15 as a whole (it has no idea
//!   what `p14:vortex` or `p15:prstTrans` look like). For a newer effect
//!   the Fallback holds the base effect PowerPoint itself chose as the
//!   stand-in (`p14:vortex` -> `p:fade`), which is a better answer than an
//!   opaque classification of the Choice.
//! - **A Choice is read instead when it says the same thing as the
//!   Fallback** — the same [`TransitionClassification`] and the same
//!   [`Advance`] — so that the only thing it adds is the one p14 attribute
//!   this reader does understand, `p14:dur`. That is PowerPoint's form for
//!   a base effect with a custom duration (`<p:push dir="u"/>` in both
//!   branches, `p14:dur="2000"` in the Choice), the common case, and the
//!   only place a real deck's numeric duration ever lives; reading the
//!   Fallback there would always report `duration_ms: None`. Choices are
//!   tried in document order, as Markup Compatibility selects them.
//! - **A wrapper with no Fallback** gives its first Choice, so a slide
//!   that does have a transition never reads as having none; **one with
//!   no Choice** gives its Fallback.
//!
//! Only the branch that is read contributes diagnostics. This agrees with
//! `xenon_model::edit::read_slide_transition` (which reads the Fallback)
//! on kind, direction and advance in every case; the two differ only in
//! that this reader also keeps the duration when the Choice is the same
//! transition.

use crate::diag::Diagnostic;
use crate::raw;
use crate::time::{parse_clock_value_ms, ClockValue};
use xenon_model::tree::{RawKind, RawTree, UnknownBag, XmlLimits};

/// SPEC-08's `transitions_set_v0` — Appendix E's own closed, six-value
/// `Transition.kind` enum (see this module's own top doc comment for the
/// exact JSON Schema citation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionKind {
    /// `p:transition` authored with **no** recognized visual-effect child
    /// at all — only `p:sndAc` and/or bare `advClick`/`advTm`/`spd`
    /// attributes, or a fully empty `<p:transition/>`. A real, common
    /// authored shape (an auto-advance-only slide with no visual
    /// transition), **not** this module's own "the element itself is
    /// absent" case: a slide with no `p:transition` element at all
    /// compiles to no [`TransitionInfo`] whatsoever ([`compile_transition`]
    /// returns `None`) — see that function's own doc comment, and
    /// spec08.tex's own edge-case table row ("Transition on only some
    /// slides -> per-slide transition present/absent accordingly",
    /// AC-REQ-6).
    None,
    Cut,
    Fade,
    Push,
    Wipe,
    Split,
}

/// The typed-vs-opaque classification of one `p:transition` element's own
/// visual-effect child (spec08.tex's own "typed-vs-opaque classification
/// against `effects_set_v0`/`transitions_set_v0`" — the `p:animEffect` half
/// closed in [`crate::node::EffectClassification`]; this closes the
/// `p:transition` half). Deliberately shaped as the direct structural
/// analog of [`crate::node::EffectClassification`] — same `Typed { .. } |
/// Opaque { reason }` split, same "push a matching
/// [`Diagnostic::UnsupportedFeature`] at the point `Opaque` is built"
/// posture.
///
/// **Open design question, disclosed rather than silently resolved**: for
/// `p:animEffect`, `Opaque` has an obviously-correct home once IR JSON
/// serialization exists — the IR schema's own `Node(kind=opaque)` is a
/// *distinct object shape* (its own `reason`/`source` fields, no `filter`)
/// sitting alongside `Node(kind=effect)`, so an unrecognized effect simply
/// becomes a different *node kind*. `Transition` has no such sibling shape
/// at all: Appendix E's own JSON Schema for `Transition` (this module's own
/// top doc comment) defines exactly one object with a single `kind`
/// property whose enum is closed to the six typed values above — there is
/// no `"opaque"` member of that enum, and no `reason` property anywhere on
/// the `Transition` object for one to populate. So when a real deck authors
/// a visual transition element outside the six-value set (`p:zoom`,
/// `p:cover`, `p:randomBar`, `p:blinds`, ... — all real, common PowerPoint
/// transitions), there is no slot in the *published* IR schema to record
/// that classification faithfully at all. This crate keeps the
/// `Typed`/`Opaque` split at the Rust level regardless; the serializer
/// (`xenon_core::timeline`) is where the JSON encoding is decided, and it
/// takes the lossy-but-marked route: `"kind":"cut"` (an instant change,
/// which invents no motion the slide did not author) plus
/// `"approx":"opaque_as_cut"` and this variant's own `reason`, the same
/// "nearest supported shape + an `approx` mark" posture the v1.9 mapping
/// table already takes for `p:excl` -> `par` + `approx:"excl_as_par"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionClassification {
    /// The visual-effect child (if any) is one of the six
    /// `transitions_set_v0` kinds.
    Typed {
        kind: TransitionKind,
        /// The element's own directional attribute(s), raw/verbatim —
        /// never mapped onto a closed 8-way enum (see this module's own
        /// top doc comment for why). `p:push`/`p:wipe`'s own `dir`
        /// attribute, verbatim; `p:split`'s own `orient`+`dir` attribute
        /// pair, joined (see [`join_split_dir`]); `None` for
        /// [`TransitionKind::None`]/[`TransitionKind::Cut`]/
        /// [`TransitionKind::Fade`] (none of those three ECMA-376 elements
        /// carry any directional attribute at all — `p:cut`/`p:fade` only
        /// ever carry `thruBlk`, unmodeled here, out of this slice's scope:
        /// no IR schema field corresponds to it).
        dir: Option<String>,
    },
    /// The visual-effect child is a real, well-formed ECMA-376 transition
    /// element, just outside `transitions_set_v0` (e.g. `p:zoom`,
    /// `p:cover`, `p:randomBar`, `p:blinds`, ...) — see this enum's own doc
    /// comment for the open "where does this go once the IR is
    /// serialized" question this raises. A matching
    /// [`Diagnostic::UnsupportedFeature`] is pushed at the point this
    /// variant is built, same posture as
    /// [`crate::node::EffectClassification::Opaque`].
    Opaque {
        /// Human-readable detail — `"unsupported-transition: {name}"`,
        /// the element's name as authored (`p:zoom`, `p14:vortex`), so a
        /// newer-namespace effect is never misnamed as a `p:` one.
        /// **Not** the identical `unsupported-effect:`/`broken-target:`
        /// prefix convention Appendix E's own `Node(kind=opaque).reason`
        /// documents (this module invents `unsupported-transition:` by
        /// analogy, disclosed here rather than silently borrowing a prefix
        /// that names a different object's own schema-defined convention —
        /// see this enum's own doc comment: `Transition` has no `reason`
        /// field in Appendix E's schema at all, so no prefix convention for
        /// it is actually defined anywhere to borrow).
        reason: String,
    },
}

/// `Transition.advance` (spec08.tex's "IR full schema" table:
/// `advance{on_click: bool, after_ms?}`) — real ECMA-376 `p:transition@
/// advClick`/`@advTm`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advance {
    /// `p:transition@advClick`, OOXML boolean lexical space (`"1"`/
    /// `"true"`/`"0"`/`"false"`). ECMA-376's own `CT_SlideTransition`
    /// default is `true` when the attribute is absent entirely — applied
    /// here. A *present but lexically malformed* value (neither of the
    /// four recognized spellings) also falls back to that same default,
    /// a deliberate, disclosed policy call rather than a new diagnostic
    /// variant: this slice's existing `Diagnostic` vocabulary has no
    /// "malformed boolean attribute" shape, and inventing a
    /// single-attribute-wide one felt like more machinery than this
    /// narrow case earns (contrast [`ClockValue::Raw`]'s own dedicated
    /// unparseable-numeric handling, reused as-is below for `after_ms`/
    /// [`TransitionInfo::duration_ms`] rather than reinvented).
    pub on_click: bool,
    /// `p:transition@advTm`, time-normalized through the same
    /// [`crate::time::parse_clock_value_ms`] machinery every other
    /// millisecond-scale clock attribute in this crate already uses
    /// (negative clamps to 0, beyond-24h clamps, unparseable kept
    /// [`ClockValue::Raw`] — all plus a diagnostic, per that function's own
    /// doc comment). `None` when `advTm` was never authored at all (no
    /// auto-advance timer — the slide only advances on click, or per
    /// [`Self::on_click`]'s own resolved value).
    pub after_ms: Option<ClockValue>,
}

/// One compiled `p:transition` (spec08.tex's "IR full schema" table's own
/// `Transition` object, in full: `kind`/`dir?`/`duration_ms`/`advance`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionInfo {
    pub classification: TransitionClassification,
    /// See this module's own top doc comment for the full account of where
    /// this comes from (real PowerPoint's own `p14:dur` extension
    /// attribute, matched by local name only) and why it is so often
    /// `None` in practice.
    pub duration_ms: Option<ClockValue>,
    pub advance: Advance,
}

/// Locate and compile the one `p:transition` element (if any) for a slide,
/// from its `LiftedPart::root_unknown` bag — the exact same lookup
/// [`crate::node::compile_timing`] already performs for `p:timing`, this
/// module's own closest structural analog. A plain `p:transition` wins;
/// without one, the first `mc:AlternateContent` wrapping one is read, by
/// the branch rule in this module's "PowerPoint's wrapped form" section.
///
/// Returns `None` with no diagnostics pushed when no `p:transition` element
/// is present at all, plain or wrapped — spec08.tex's own edge-case table:
/// "Transition on only some slides -> per-slide transition present/absent
/// accordingly" (AC-REQ-6). A `p:transition` element that **is** present,
/// however minimal (`<p:transition/>`, no children, no attributes at all),
/// always returns `Some` — see [`TransitionKind::None`]'s own doc comment
/// for why that is a distinct, real, positively-compiled case rather than
/// folded into this same `None`.
#[must_use]
pub fn compile_transition(
    root_unknown: &UnknownBag,
    limits: &XmlLimits,
    diags: &mut Vec<Diagnostic>,
) -> Option<TransitionInfo> {
    if let Some(transition_bytes) = raw::find_element_bytes(root_unknown, b"transition", limits) {
        return compile_transition_bytes(transition_bytes, limits, diags);
    }
    root_unknown.entries().iter().find_map(|entry| {
        let tree = RawTree::parse(&entry.bytes, limits).ok()?;
        compile_wrapped_transition(&tree, tree.root_index(), diags)
    })
}

/// One `mc:AlternateContent` element (`idx`), read by this module's
/// "PowerPoint's wrapped form" rule; `None` when it is something else or
/// wraps no `p:transition` in any branch.
fn compile_wrapped_transition(
    tree: &RawTree,
    idx: usize,
    diags: &mut Vec<Diagnostic>,
) -> Option<TransitionInfo> {
    if raw::tag_local_name(tree, idx) != b"AlternateContent" {
        return None;
    }
    let branch_transition = |branch: usize| raw::find_child(tree, branch, b"transition");
    let choices: Vec<usize> = raw::find_children(tree, idx, b"Choice")
        .into_iter()
        .filter_map(branch_transition)
        .collect();
    let fallback = raw::find_child(tree, idx, b"Fallback").and_then(branch_transition);

    let Some(fallback) = fallback else {
        let first_choice = *choices.first()?;
        return Some(compile_transition_node(tree, first_choice, diags));
    };
    let mut fallback_diags = Vec::new();
    let fallback_info = compile_transition_node(tree, fallback, &mut fallback_diags);
    for choice in choices {
        let mut choice_diags = Vec::new();
        let choice_info = compile_transition_node(tree, choice, &mut choice_diags);
        if choice_info.classification == fallback_info.classification
            && choice_info.advance == fallback_info.advance
        {
            diags.extend(choice_diags);
            return Some(choice_info);
        }
    }
    diags.extend(fallback_diags);
    Some(fallback_info)
}

/// [`compile_transition`], starting from already-extracted `<p:transition
/// …/>` bytes directly — the entry point this module's own unit tests use,
/// same split [`crate::node::compile_timing_bytes`] already offers for
/// `p:timing`.
///
/// A malformed/oversized `<p:transition>` subtree (SEC-REQ-2 guard
/// rejection, or a plain well-formedness failure) is reported as one
/// [`Diagnostic::InvalidStructure`] and `None`, matching
/// [`crate::node::compile_timing_bytes`]'s own identical posture for
/// `p:timing`.
#[must_use]
pub fn compile_transition_bytes(
    transition_bytes: &[u8],
    limits: &XmlLimits,
    diags: &mut Vec<Diagnostic>,
) -> Option<TransitionInfo> {
    let tree = match RawTree::parse(transition_bytes, limits) {
        Ok(t) => t,
        Err(e) => {
            diags.push(Diagnostic::InvalidStructure {
                detail: format!("p:transition failed to (re-)parse: {e}"),
            });
            return None;
        }
    };
    Some(compile_transition_node(&tree, tree.root_index(), diags))
}

/// Compile one `p:transition` element (`idx`) already parsed into `tree` —
/// the shared body of [`compile_transition_bytes`] (the element is the
/// root) and the wrapped-form reader (the element sits inside an
/// `mc:Choice`/`mc:Fallback`).
fn compile_transition_node(
    tree: &RawTree,
    idx: usize,
    diags: &mut Vec<Diagnostic>,
) -> TransitionInfo {
    let classification = classify_transition(tree, idx, diags);
    let duration_ms =
        raw::attr(tree, idx, b"dur").map(|v| parse_clock_value_ms(&v, "p:transition@dur", diags));
    let advance = parse_advance(tree, idx, diags);

    TransitionInfo {
        classification,
        duration_ms,
        advance,
    }
}

/// Classify `idx`'s own `p:transition` element per
/// [`TransitionClassification`]: its first direct element child whose local
/// name is neither `sndAc` (the transition sound action, unrelated to
/// visual kind) nor `extLst` (the extension list, which
/// `xenon_model::edit`'s transition op carries verbatim and can leave as
/// the only child) — real ECMA-376 `CT_SlideTransition`'s own
/// `EG_SlideTransition` choice group is always the *first* child when
/// present, `p:sndAc`/`p:extLst` always after it, but this scan does not
/// depend on that ordering holding — it simply skips every such sibling it
/// meets, in document order, same "don't assume, just scan" posture
/// [`raw::find_element_bytes`] already takes for its own "skip
/// non-matching siblings silently" behavior.
///
/// A newer-namespace effect (`p14:vortex`, `p15:prstTrans`) only reaches
/// this function from a Choice that has no Fallback to defer to (see this
/// module's "PowerPoint's wrapped form" section); it classifies `Opaque`
/// under its authored name like any other unrecognized element.
fn classify_transition(
    tree: &RawTree,
    idx: usize,
    diags: &mut Vec<Diagnostic>,
) -> TransitionClassification {
    let effect_child = raw::element_children(tree, idx)
        .into_iter()
        .find(|&c| !matches!(raw::tag_local_name(tree, c), b"sndAc" | b"extLst"));

    let Some(child) = effect_child else {
        return TransitionClassification::Typed {
            kind: TransitionKind::None,
            dir: None,
        };
    };

    match raw::tag_local_name(tree, child) {
        b"cut" => TransitionClassification::Typed {
            kind: TransitionKind::Cut,
            dir: None,
        },
        b"fade" => TransitionClassification::Typed {
            kind: TransitionKind::Fade,
            dir: None,
        },
        b"push" => TransitionClassification::Typed {
            kind: TransitionKind::Push,
            dir: raw::attr(tree, child, b"dir"),
        },
        b"wipe" => TransitionClassification::Typed {
            kind: TransitionKind::Wipe,
            dir: raw::attr(tree, child, b"dir"),
        },
        b"split" => TransitionClassification::Typed {
            kind: TransitionKind::Split,
            dir: join_split_dir(
                raw::attr(tree, child, b"orient"),
                raw::attr(tree, child, b"dir"),
            ),
        },
        _ => {
            let name = match &tree.node(child).kind {
                RawKind::Element { name, .. } => String::from_utf8_lossy(name).into_owned(),
                _ => String::new(),
            };
            let reason = format!("unsupported-transition: {name}");
            diags.push(Diagnostic::UnsupportedFeature {
                detail: reason.clone(),
            });
            TransitionClassification::Opaque { reason }
        }
    }
}

/// `p:split`'s own `orient` (`"horz"`/`"vert"`) + `dir` (`"in"`/`"out"`)
/// attribute pair, joined into the IR schema's single bare-string `dir`
/// field (per this module's own top doc comment: `dir` is never a closed
/// enum, so this is string concatenation, not a mapped 2×2 enum) —
/// `"{orient}-{dir}"` when both are authored (e.g. `"horz-in"`), just the
/// one side verbatim when only one of the pair is authored, `None` when
/// neither is.
fn join_split_dir(orient: Option<String>, dir: Option<String>) -> Option<String> {
    match (orient, dir) {
        (Some(o), Some(d)) => Some(format!("{o}-{d}")),
        (Some(o), None) => Some(o),
        (None, Some(d)) => Some(d),
        (None, None) => None,
    }
}

/// OOXML boolean lexical space (`"1"`/`"true"`/`"0"`/`"false"`) — the same
/// four spellings `xenon_model::lift`'s own private `parse_bool` helper
/// recognizes, duplicated here rather than imported: this crate's own
/// ARCH-REQ-1 edge set is `xenon-anim -> xenon-model` only, and
/// `xenon-model::lift`'s own helper is a private `fn`, not part of that
/// crate's public surface for this crate to reuse.
fn parse_advclick_bool(raw: &str) -> Option<bool> {
    match raw {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}

fn parse_advance(tree: &RawTree, idx: usize, diags: &mut Vec<Diagnostic>) -> Advance {
    let on_click = raw::attr(tree, idx, b"advClick")
        .as_deref()
        .and_then(parse_advclick_bool)
        .unwrap_or(true); // ECMA-376 CT_SlideTransition's own advClick default.
    let after_ms = raw::attr(tree, idx, b"advTm")
        .map(|v| parse_clock_value_ms(&v, "p:transition@advTm", diags));
    Advance { on_click, after_ms }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::test_support::{lift, slide_xml};

    fn compile(root_level_extra: &str) -> (Option<TransitionInfo>, Vec<Diagnostic>) {
        let xml = slide_xml("", root_level_extra);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let info = compile_transition(&lifted.root_unknown, &XmlLimits::default(), &mut diags);
        (info, diags)
    }

    // -- Absence / presence-with-no-content (AC-REQ-6's own edge case) ----

    #[test]
    fn no_p_transition_element_at_all_compiles_to_none_with_no_diagnostics() {
        let (info, diags) = compile("");
        assert_eq!(info, None, "AC-REQ-6: absent transition -> absent IR field");
        assert!(diags.is_empty());
    }

    /// A `p:timing` sibling with no `p:transition` at all must not be
    /// mistaken for one — proves [`raw::find_element_bytes`]'s own
    /// by-local-name matching (already unit-tested in `raw.rs`) is wired
    /// correctly for `b"transition"` specifically, not just `b"timing"`.
    #[test]
    fn p_timing_alone_does_not_get_mistaken_for_a_transition() {
        let (info, diags) = compile("<p:timing><p:tnLst/></p:timing>");
        assert_eq!(info, None);
        assert!(diags.is_empty());
    }

    #[test]
    fn an_empty_p_transition_element_is_present_with_kind_none_and_default_advance() {
        let (info, diags) = compile("<p:transition/>");
        let info = info.expect("p:transition element present -> Some, even when empty");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::None,
                dir: None
            }
        );
        assert_eq!(info.duration_ms, None);
        assert_eq!(
            info.advance,
            Advance {
                on_click: true,
                after_ms: None
            },
            "advClick's own ECMA-376 default (true) applies when absent"
        );
        assert!(diags.is_empty(), "clean input: {diags:?}");
    }

    /// `p:sndAc` alone (a transition sound action, no visual effect) is the
    /// same "no visual effect" shape as a fully empty element -- proves the
    /// scan does not mistake the sound-action child for a visual one.
    #[test]
    fn p_transition_with_only_sndac_compiles_to_kind_none() {
        let (info, diags) = compile(
            "<p:transition><p:sndAc><p:stSnd><p:snd r:embed=\"rId9\"/></p:stSnd></p:sndAc>\
             </p:transition>",
        );
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::None,
                dir: None
            }
        );
        assert!(diags.is_empty());
    }

    // -- The six typed transitions_set_v0 kinds ----------------------------

    #[test]
    fn typed_kind_cut() {
        let (info, diags) = compile("<p:transition><p:cut/></p:transition>");
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Cut,
                dir: None
            }
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn typed_kind_fade() {
        let (info, diags) = compile("<p:transition><p:fade/></p:transition>");
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Fade,
                dir: None
            }
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn typed_kind_push_captures_its_own_dir_attribute_verbatim() {
        let (info, diags) = compile("<p:transition><p:push dir=\"l\"/></p:transition>");
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Push,
                dir: Some("l".to_string())
            }
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn typed_kind_wipe_captures_its_own_dir_attribute_verbatim() {
        let (info, diags) = compile("<p:transition><p:wipe dir=\"d\"/></p:transition>");
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Wipe,
                dir: Some("d".to_string())
            }
        );
        assert!(diags.is_empty());
    }

    /// `p:wipe` with no `dir` authored at all -- `dir` stays `None` rather
    /// than this slice inventing ECMA-376's own real schema default
    /// (`"r"`) — this slice reads what was authored, never a spec default.
    #[test]
    fn typed_kind_wipe_with_no_dir_authored_leaves_dir_none() {
        let (info, diags) = compile("<p:transition><p:wipe/></p:transition>");
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Wipe,
                dir: None
            }
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn typed_kind_split_joins_orient_and_dir_into_one_dir_string() {
        let (info, diags) =
            compile("<p:transition><p:split orient=\"horz\" dir=\"in\"/></p:transition>");
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Split,
                dir: Some("horz-in".to_string())
            }
        );
        assert!(diags.is_empty());
    }

    /// Order/structure check: a different `orient`/`dir` pair round-trips
    /// distinctly -- catches an implementation that happened to hardcode
    /// one joined string regardless of input.
    #[test]
    fn typed_kind_split_with_a_different_orient_dir_pair_joins_differently() {
        let (info, _diags) =
            compile("<p:transition><p:split orient=\"vert\" dir=\"out\"/></p:transition>");
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Split,
                dir: Some("vert-out".to_string())
            }
        );
    }

    // -- Opaque: outside the six-value set ---------------------------------

    /// `p:zoom` is a real, common ECMA-376 transition element -- outside
    /// `transitions_set_v0`, so it must compile opaque with a real
    /// diagnostic, never silently dropped or misclassified as one of the
    /// six typed kinds.
    #[test]
    fn an_unrecognized_transition_element_compiles_opaque_with_a_diagnostic() {
        let (info, diags) = compile("<p:transition><p:zoom dir=\"in\"/></p:transition>");
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Opaque {
                reason: "unsupported-transition: p:zoom".to_string()
            }
        );
        assert_eq!(
            diags,
            vec![Diagnostic::UnsupportedFeature {
                detail: "unsupported-transition: p:zoom".to_string()
            }]
        );
    }

    /// A second, differently-named unrecognized element -- confirms the
    /// marking isn't accidentally specific to one tag (mirrors
    /// `node.rs`'s own `p:inkTgt`-then-`p:sldTgt` pair of checks for the
    /// analogous `p:tgtEl` case).
    #[test]
    fn a_second_unrecognized_transition_element_is_also_opaque() {
        let (info, diags) = compile("<p:transition><p:randomBar dir=\"horz\"/></p:transition>");
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Opaque {
                reason: "unsupported-transition: p:randomBar".to_string()
            }
        );
        assert_eq!(
            diags,
            vec![Diagnostic::UnsupportedFeature {
                detail: "unsupported-transition: p:randomBar".to_string()
            }]
        );
    }

    // -- Advance{on_click, after_ms} ----------------------------------------

    #[test]
    fn advance_on_click_false_when_advclick_is_authored_zero() {
        let (info, diags) = compile("<p:transition advClick=\"0\"><p:fade/></p:transition>");
        let info = info.expect("present");
        assert!(!info.advance.on_click);
        assert!(diags.is_empty());
    }

    #[test]
    fn advance_on_click_true_when_advclick_is_authored_explicitly() {
        let (info, diags) = compile("<p:transition advClick=\"1\"><p:fade/></p:transition>");
        let info = info.expect("present");
        assert!(info.advance.on_click);
        assert!(diags.is_empty());
    }

    #[test]
    fn advance_after_ms_parses_advtm_into_a_clock_value() {
        let (info, diags) = compile("<p:transition advTm=\"3000\"><p:fade/></p:transition>");
        let info = info.expect("present");
        assert_eq!(info.advance.after_ms, Some(ClockValue::Ms(3000)));
        assert!(diags.is_empty());
    }

    /// Both `advClick` and `advTm` authored together -- the real-world
    /// "click OR after 5s, whichever first" shape.
    #[test]
    fn advance_captures_both_advclick_and_advtm_together() {
        let (info, diags) =
            compile("<p:transition advClick=\"1\" advTm=\"5000\"><p:cut/></p:transition>");
        let info = info.expect("present");
        assert_eq!(
            info.advance,
            Advance {
                on_click: true,
                after_ms: Some(ClockValue::Ms(5000))
            }
        );
        assert!(diags.is_empty());
    }

    // -- duration_ms (the p14:dur extension attribute, local-name matched) -

    /// Proves the real-world shape this module's own top doc comment
    /// documents: PowerPoint's own `p14:dur` extension attribute is read
    /// through this crate's existing local-name-only attribute matching,
    /// without this module needing to know the `p14` prefix/namespace URI
    /// exists at all (same posture already unit-tested for element names
    /// in `raw.rs`'s own `local_name_strips_a_namespace_prefix`).
    #[test]
    fn duration_ms_is_read_from_a_namespace_prefixed_dur_attribute() {
        let (info, diags) = compile(
            "<p:transition xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\" \
             p14:dur=\"2500\"><p:fade/></p:transition>",
        );
        let info = info.expect("present");
        assert_eq!(info.duration_ms, Some(ClockValue::Ms(2500)));
        assert!(diags.is_empty());
    }

    #[test]
    fn duration_ms_is_none_when_no_dur_local_name_attribute_is_authored() {
        let (info, diags) = compile("<p:transition><p:fade/></p:transition>");
        let info = info.expect("present");
        assert_eq!(
            info.duration_ms, None,
            "the common real-world case: only spd authored, no numeric duration anywhere"
        );
        assert!(diags.is_empty());
    }

    /// An extension list rides along on an edited transition and can be
    /// its only child; it is not a visual effect.
    #[test]
    fn an_extlst_only_transition_is_kind_none_not_opaque() {
        let (info, diags) =
            compile("<p:transition><p:extLst><p:ext uri=\"{X}\"/></p:extLst></p:transition>");
        assert_eq!(
            info.expect("present").classification,
            TransitionClassification::Typed {
                kind: TransitionKind::None,
                dir: None
            }
        );
        assert!(diags.is_empty(), "{diags:?}");
    }

    // -- PowerPoint's mc:AlternateContent form ------------------------------

    /// `mc:AlternateContent` exactly as PowerPoint writes it around a
    /// transition: the namespace declarations on the wrapper and the
    /// Choice, `Requires="p14"`, `p14:dur` in the Choice only.
    fn wrapped(choices: &[&str], fallback: Option<&str>) -> String {
        let mut out = String::from(
            "<mc:AlternateContent \
             xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
        );
        for choice in choices {
            out.push_str(choice);
        }
        if let Some(f) = fallback {
            out.push_str("<mc:Fallback>");
            out.push_str(f);
            out.push_str("</mc:Fallback>");
        }
        out.push_str("</mc:AlternateContent>");
        out
    }

    fn p14_choice(transition: &str) -> String {
        format!(
            "<mc:Choice xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\" \
             Requires=\"p14\">{transition}</mc:Choice>"
        )
    }

    /// The common case, and the reason this form matters: a base effect
    /// with a custom duration. Both branches name the same push, so the
    /// Choice is read and its `p14:dur` survives.
    #[test]
    fn a_wrapped_base_effect_reads_the_choice_and_keeps_its_duration() {
        let (info, diags) = compile(&wrapped(
            &[&p14_choice(
                "<p:transition spd=\"slow\" p14:dur=\"2000\" advTm=\"4000\">\
                 <p:push dir=\"u\"/></p:transition>",
            )],
            Some("<p:transition spd=\"slow\" advTm=\"4000\"><p:push dir=\"u\"/></p:transition>"),
        ));
        let info = info.expect("a wrapped transition is a transition");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Push,
                dir: Some("u".to_string())
            }
        );
        assert_eq!(info.duration_ms, Some(ClockValue::Ms(2000)));
        assert_eq!(
            info.advance,
            Advance {
                on_click: true,
                after_ms: Some(ClockValue::Ms(4000))
            }
        );
        assert!(diags.is_empty(), "{diags:?}");
    }

    /// A newer effect: the Choice holds `p14:vortex`, the Fallback the
    /// `p:fade` PowerPoint chose as its stand-in. The branches disagree,
    /// so the Fallback is read -- a typed fade, no duration (the Choice's
    /// belongs to the vortex), and no diagnostic from the unread Choice.
    #[test]
    fn a_newer_effect_reads_the_fallback_stand_in_and_only_its_diagnostics() {
        let (info, diags) = compile(&wrapped(
            &[&p14_choice(
                "<p:transition spd=\"slow\" p14:dur=\"3000\"><p14:vortex dir=\"r\"/></p:transition>",
            )],
            Some("<p:transition spd=\"slow\"><p:fade/></p:transition>"),
        ));
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Fade,
                dir: None
            }
        );
        assert_eq!(info.duration_ms, None);
        assert!(
            diags.is_empty(),
            "the unread Choice must not report: {diags:?}"
        );
    }

    /// The branches name the same effect but advance differently, so the
    /// Choice is not "the Fallback plus a duration" and is not read.
    #[test]
    fn a_choice_that_advances_differently_is_not_read() {
        let (info, _diags) = compile(&wrapped(
            &[&p14_choice(
                "<p:transition p14:dur=\"2000\" advTm=\"4000\"><p:fade/></p:transition>",
            )],
            Some("<p:transition advTm=\"5000\"><p:fade/></p:transition>"),
        ));
        let info = info.expect("present");
        assert_eq!(info.advance.after_ms, Some(ClockValue::Ms(5000)));
        assert_eq!(info.duration_ms, None);
    }

    /// Choices are tried in document order: a p15 Choice the reader
    /// cannot match is passed over for a later p14 one that matches the
    /// Fallback.
    #[test]
    fn a_later_choice_that_matches_the_fallback_is_read() {
        let p15 =
            "<mc:Choice xmlns:p15=\"http://schemas.microsoft.com/office/powerpoint/2012/main\" \
                   Requires=\"p15\"><p:transition p14:dur=\"1500\">\
                   <p15:prstTrans prst=\"fallOver\"/></p:transition></mc:Choice>";
        let (info, diags) = compile(&wrapped(
            &[
                p15,
                &p14_choice("<p:transition p14:dur=\"1250\"><p:fade/></p:transition>"),
            ],
            Some("<p:transition><p:fade/></p:transition>"),
        ));
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Fade,
                dir: None
            }
        );
        assert_eq!(info.duration_ms, Some(ClockValue::Ms(1250)));
        assert!(diags.is_empty(), "{diags:?}");
    }

    /// No Fallback to defer to: the first Choice is all there is, so a
    /// newer effect classifies opaque under its own authored name.
    #[test]
    fn a_wrapper_with_no_fallback_reads_its_first_choice() {
        let (info, diags) = compile(&wrapped(
            &[&p14_choice(
                "<p:transition p14:dur=\"3000\"><p14:vortex dir=\"r\"/></p:transition>",
            )],
            None,
        ));
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Opaque {
                reason: "unsupported-transition: p14:vortex".to_string()
            }
        );
        assert_eq!(info.duration_ms, Some(ClockValue::Ms(3000)));
        assert_eq!(
            diags,
            vec![Diagnostic::UnsupportedFeature {
                detail: "unsupported-transition: p14:vortex".to_string()
            }]
        );
    }

    #[test]
    fn a_wrapper_with_only_a_fallback_reads_it() {
        let (info, diags) = compile(&wrapped(
            &[],
            Some("<p:transition advClick=\"0\"><p:wipe dir=\"d\"/></p:transition>"),
        ));
        let info = info.expect("present");
        assert_eq!(
            info.classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Wipe,
                dir: Some("d".to_string())
            }
        );
        assert!(!info.advance.on_click);
        assert!(diags.is_empty());
    }

    /// A wrapper around something other than a transition is not one, and
    /// a plain `p:transition` wins over a wrapped one.
    #[test]
    fn only_a_wrapped_transition_counts_and_a_plain_one_wins() {
        let other = wrapped(&[&p14_choice("<p14:creationId val=\"1\"/>")], None);
        let (info, diags) = compile(&other);
        assert_eq!(info, None);
        assert!(diags.is_empty());

        let (info, _diags) = compile(&format!(
            "{other}<p:transition><p:cut/></p:transition>{}",
            wrapped(&[], Some("<p:transition><p:fade/></p:transition>"))
        ));
        assert_eq!(
            info.expect("present").classification,
            TransitionClassification::Typed {
                kind: TransitionKind::Cut,
                dir: None
            }
        );
    }
}
