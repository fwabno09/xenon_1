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
//! `p:wheel`/`p:zoom`/… plus later `p14:`/`p159:`-namespaced extension
//! transitions such as `prism`, `vortex`, `gallery`, reached only via
//! `mc:AlternateContent` — **not walked by this slice**, see
//! [`classify_transition`]'s own doc comment), then an optional `p:sndAc`
//! (a transition sound action, unrelated to visual kind); plus its own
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

use crate::diag::Diagnostic;
use crate::raw;
use crate::time::{parse_clock_value_ms, ClockValue};
use xenon_model::tree::{RawTree, UnknownBag, XmlLimits};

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
/// that classification faithfully at all once serialization exists. This
/// slice's answer: mirror `EffectClassification`'s own `Typed`/`Opaque`
/// split at the Rust level regardless — this crate does not yet serialize
/// IR JSON at all (see this crate's own top-level "What this slice
/// deliberately does NOT do" doc-comment bullet), so no actual JSON-
/// encoding decision is being made here, only a Rust-internal
/// representation one. A future slice that *does* serialize this will have
/// to face the schema's own gap head-on — pick one of (a) omitting
/// `transition` from the serialized IR entirely for an opaque kind, (b)
/// coercing to the closest typed `kind` as a lossy visual fallback (e.g.
/// `"cut"`), or (c) proposing a schema amendment adding a seventh `"opaque"`
/// member plus a `reason` property, matching `Node`'s own precedent — this
/// slice does not pick among those, it only names the fork plainly so a
/// future implementer doesn't have to rediscover it.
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
        /// Human-readable detail — `"unsupported-transition: p:{tag}"`.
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
/// module's own closest structural analog.
///
/// Returns `None` with no diagnostics pushed when no `p:transition` element
/// is present at all — spec08.tex's own edge-case table: "Transition on
/// only some slides -> per-slide transition present/absent accordingly"
/// (AC-REQ-6). A `p:transition` element that **is** present, however
/// minimal (`<p:transition/>`, no children, no attributes at all), always
/// returns `Some` — see [`TransitionKind::None`]'s own doc comment for why
/// that is a distinct, real, positively-compiled case rather than folded
/// into this same `None`.
#[must_use]
pub fn compile_transition(
    root_unknown: &UnknownBag,
    limits: &XmlLimits,
    diags: &mut Vec<Diagnostic>,
) -> Option<TransitionInfo> {
    let transition_bytes = raw::find_element_bytes(root_unknown, b"transition", limits)?;
    compile_transition_bytes(transition_bytes, limits, diags)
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
    let root = tree.root_index();

    let classification = classify_transition(&tree, root, diags);
    let duration_ms =
        raw::attr(&tree, root, b"dur").map(|v| parse_clock_value_ms(&v, "p:transition@dur", diags));
    let advance = parse_advance(&tree, root, diags);

    Some(TransitionInfo {
        classification,
        duration_ms,
        advance,
    })
}

/// Classify `idx`'s own `p:transition` element per
/// [`TransitionClassification`]: its first direct element child whose local
/// name is not `sndAc` (the transition sound action, unrelated to visual
/// kind — real ECMA-376 `CT_SlideTransition`'s own `EG_SlideTransition`
/// choice group is always the *first* child when present, `p:sndAc`
/// always last, but this scan does not depend on that ordering holding —
/// it simply skips every `sndAc` sibling it meets, in document order,
/// same "don't assume, just scan" posture [`raw::find_element_bytes`]
/// already takes for its own "skip non-matching siblings silently"
/// behavior).
///
/// **Extension transitions not walked**: a `p14:`/`p159:`-namespaced
/// exotic transition (`prism`, `vortex`, `gallery`, …) real PowerPoint
/// reaches only via an `mc:AlternateContent`/`mc:Choice`/`mc:Fallback`
/// wrapper is not specially unwrapped here — this module's own
/// [`raw::element_children`] walk sees `mc:AlternateContent` itself as one
/// opaque, unrecognized element local name (any well-formed
/// `mc:Fallback`-only reading is exactly as "outside the six-value set" as
/// a same-named unwrapped element would be), so it still classifies
/// `Opaque` rather than panicking or silently skipping past it — just
/// without this slice attempting to look *inside* the wrapper for a
/// same-shaped legacy fallback element the way a full `mc:` processor
/// would. Disclosed, not silently narrowed further than that.
fn classify_transition(
    tree: &RawTree,
    idx: usize,
    diags: &mut Vec<Diagnostic>,
) -> TransitionClassification {
    let effect_child = raw::element_children(tree, idx)
        .into_iter()
        .find(|&c| raw::tag_local_name(tree, c) != b"sndAc");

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
        other => {
            let tag = String::from_utf8_lossy(other).into_owned();
            let reason = format!("unsupported-transition: p:{tag}");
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
}
