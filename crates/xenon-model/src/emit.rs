//! First-slice path-splice re-emit: given one already-lifted, already-
//! mutated [`LiftedPart`] (produced by [`crate::lift::lift_part`] against
//! some original [`RawTree`], then mutated in place via any combination of
//! [`crate::tree::RunProps::set_solid_fill_rgb`], [`crate::tree::RunProps::set_bold`],
//! [`crate::tree::RunProps::set_italic`], and
//! [`crate::tree::RunProps::set_underline`]/[`crate::tree::RunProps::set_underline_kind`]),
//! rebuild that part's **complete** bytes — root start tag through root
//! end tag — with every byte outside the one edited run's `a:rPr`
//! unchanged from the original. Color is a *child element* of `a:rPr`
//! (`a:solidFill`, schema-ordered among `a:rPr`'s other typed children —
//! see [`emit_run_props`]'s own reasoning below); bold/italic/underline
//! are `a:rPr`'s own *attributes* (unordered, on its start tag) — the two
//! need genuinely different splice mechanisms, [`wrap_element`]'s
//! content-only rewrite for the former,
//! [`build_run_props_start_tag`]/[`wrap_run_props`]'s start-tag rewrite
//! for the latter, composed together in [`emit_run_props`].
//!
//! This is the write-side counterpart of [`crate::capture::capture_children`]
//! (the read-time half of the App K B.5/B.47 contract), but it does **not**
//! call `capture_children` again: every typed struct [`crate::lift::lift_part`]
//! already produced carries the exact [`ChildRef`] (parse-time ordinal +
//! source node index) and [`UnknownBag`] that a second `capture_children`
//! call with the same predicate would recompute — they *are* that
//! function's own output, stored on the model. Re-deriving them a second
//! time from raw predicates would risk drifting from `lift.rs`'s real
//! predicates and would need several of its private `NsIndex`/`Family`
//! helpers exposed just to duplicate logic that already ran once, correctly,
//! during the lift this module is always handed the result of. So instead:
//! every sibling **not** on the edit path is wrapped as a
//! [`RawTypedChild`] straight from its own original span (`tree.bytes`,
//! verbatim); the **one** child continuing down the path recurses one
//! level deeper; [`emit_children`] merges the assembled typed slice against
//! the level's own already-captured [`UnknownBag`]; the result is wrapped
//! between that level's own original start/end tag bytes
//! ([`wrap_element`]) and handed back up.
//!
//! **Known limitation, stated honestly (not silently claimed correct):**
//! when the target run had *no* prior color at all (`RunProps::color` was
//! `None`), the freshly-inserted `a:solidFill` is placed correctly
//! relative to `a:rPr`'s *other typed* children (`a:latin`/`a:ea`/`a:cs`/
//! `a:highlight` — schema-first among that subset, so it always sorts to
//! the front of them). It is **not** guaranteed correctly ordered against
//! *untyped* `a:rPr` children recorded only in the bag (`a:ln`,
//! `a:effectLst`, `a:uLn`/`a:uFill`, …) that happened to sit before every
//! typed sibling at capture time (anchored [`Anchor::AtStart`]) but whose
//! true ECMA schema position is *after* the fill-choice slot (`a:effectLst`
//! in particular). [`emit_children`]'s anchor model has no notion of "a
//! typed child inserted between two anchor points" for a child that did
//! not exist at capture time — a structural gap in the merge algorithm
//! itself, not specific to this slice, and out of scope to fix here. Every
//! test this slice ships avoids exercising that combination; a general
//! writer would need to close it.
//!
//! **This module's second, SHAPE-level edit kind** (as of this slice):
//! given a [`LiftedPart`] mutated instead via
//! [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`] (reached
//! through [`crate::tree::SpPr::xfrm_or_insert`]), rebuild the same way —
//! every sibling not on the edit path wrapped verbatim, the one shape on
//! the path recursed one level deeper into its own `p:spPr`/`a:xfrm`
//! (never into its `p:txBody` — a shape-transform edit and a run-style
//! edit are always two different edit kinds, never combined in one call,
//! see [`EditKind`]'s own doc comment). `a:off`/`a:ext` are BOTH `a:xfrm`'s
//! own *child elements* (schema-ordered, exactly like `a:solidFill` under
//! `a:rPr`), so this new path reuses [`wrap_element`]'s content-only
//! splice mechanism throughout for `a:off`/`a:ext` — `a:xfrm`'s own `rot`/
//! `flipH`/`flipV` *attributes* were deferred scope as of this original
//! slice (see [`crate::edit::ShapeTransformEdit`]'s own doc comment
//! history), so this original slice had no shape-level counterpart to
//! [`build_run_props_start_tag`]'s start-tag rewrite at all. See
//! [`emit_sp_pr`]/[`emit_xfrm`]'s own doc comments for the descent this new
//! path takes: `emit_shape` -> `emit_sp_pr` (mirrors `emit_run`'s own
//! shape) -> `emit_xfrm` (mirrors `emit_run_props`'s own shape).
//!
//! **A later slice closed that deferred scope**:
//! [`crate::tree::Xfrm::set_rotation`]/[`crate::tree::Xfrm::set_flip_h`]/
//! [`crate::tree::Xfrm::set_flip_v`] mutate `a:xfrm`'s own three
//! attributes; [`XfrmAttrsEdit`] carries which of them one edit
//! touched (a fourth, attribute-level signal alongside [`XfrmChildEdit`]'s
//! child-element one), and [`build_xfrm_start_tag`] is the shape-level
//! counterpart of [`build_run_props_start_tag`] this module's own doc
//! comment above said didn't exist yet — reached only when at least one
//! attribute was actually touched (see [`emit_xfrm`]/[`XfrmAttrsEdit`]'s
//! own doc comments for the full four-combination reasoning: pre-existing-
//! vs-fresh `a:xfrm` crossed with touched-vs-untouched attributes).
//!
//! **This module's third edit kind** (as of this slice), back down at the
//! RUN level alongside the first: given a [`LiftedPart`] mutated instead by
//! setting [`crate::tree::Run::text`] directly (a text edit is simply
//! `run.text = new_value` on the model side — [`crate::tree::Run::text`]
//! is already the fully-decoded value, there is no setter method to call,
//! unlike every `RunProps`/`Xfrm` field this module's other two edit kinds
//! mutate through), rebuild the SAME way `RunStyle` already does — one
//! target run recursed, every sibling (other runs, other paragraphs, other
//! shapes) wrapped verbatim — through the identical shape/txBody/paragraph
//! descent [`emit_shape`]/[`emit_txbody`]/[`emit_paragraph`] already walk
//! for a style edit; only the LEAF-level handling inside [`emit_run`]
//! itself differs by edit kind, now expressed as [`RunEdit`] (the
//! generalization of what those three functions used to hardcode as a bare
//! `color_edit: ColorEdit` parameter before this slice). Unlike the
//! `RunStyle`/`ShapeTransform` split (two genuinely different subtrees,
//! `p:txBody` vs `p:spPr`), `RunText` shares `RunStyle`'s exact subtree
//! choice — both always recurse into `p:txBody` and copy `p:spPr` verbatim
//! — so no new shape-level or txBody-level descent function was needed,
//! only [`emit_run`]'s own leaf grew a second arm. See [`RunEdit`]/
//! [`TextEdit`]'s own doc comments for the edit-signal shape, and
//! [`emit_run`]'s own doc comment for the two arms themselves.
//!
//! **Reach through `p:grpSp`** (as of this slice): every earlier slice's
//! own doc comment above states the target shape must be TOP-LEVEL on
//! `p:spTree` — "a target nested inside a `p:grpSp` is out of scope". This
//! slice closes that for all three edit kinds at once, by making the
//! LOCATE step ([`crate::edit::find_shape_mut`]) and this module's own
//! EMIT/splice step both recurse into [`ShapeNode::Group`]. The splice
//! side adds exactly one new descent function, [`emit_group`], mirroring
//! [`emit_sp_tree`]'s own exact structure one level down for one group's
//! own `children`, genuinely recursively — a target nested `k` `p:grpSp`
//! levels deep recurses through `k` calls to [`emit_group`], not one
//! hardcoded extra level — and one new read-only helper,
//! [`shape_or_subtree_contains`], used by both [`emit_sp_tree`] (to decide
//! whether to recurse into a top-level `Group` instead of failing outright)
//! and [`emit_group`] itself (to decide, among one group's own children,
//! which ONE to recurse into vs. raw-copy verbatim). This module's own
//! established "every sibling not on the edit path is wrapped as a
//! [`RawTypedChild`] straight from its own original span, verbatim"
//! principle (this doc comment's own opening paragraph) is exactly what
//! [`emit_group`] applies to a group's own untouched children — a `p:grpSp`
//! element's own start/end tag and its own `p:grpSpPr` child are preserved
//! untouched by [`emit_group`], same as every other ancestor this module
//! ever wraps ([`wrap_element`]'s own doc comment: "no ancestor's own
//! attributes are ever touched by this module"); only the ONE child
//! actually on the path gets rebuilt. A group's own `p:grpSpPr/a:xfrm`
//! (child-coordinate-space, `chOff`/`chExt`-bearing) stays out of scope as
//! an edit TARGET itself — this slice only extends REACH THROUGH a group
//! to find a `Shape`/`Connector` inside one, it does not add `p:grpSp`
//! itself, or `p:pic`/`p:graphicFrame` inside one, as new editable kinds
//! (unchanged from every earlier slice's own scope statement).
//!
//! **This module's first APPEND path** (as of this slice), structurally
//! different from every edit kind above it: every function above this
//! point SPLICES one already-existing element somewhere inside `tree`
//! (recursing to it, wrapping every sibling verbatim from its own source
//! span); [`emit_part_with_appended_shape`]/[`synthesize_new_shape_xml`]
//! instead synthesize a brand-new `<p:sp>` with NO source span at all and
//! append it as `p:spTree`'s own new last top-level child -- see
//! [`crate::edit::add_shape_and_reserialize`]'s own doc comment for the
//! full orchestration and v1 scope statement this serves. Because
//! appending never needs to "find" an existing target the way every
//! `emit_*` function above it does, this whole path is INFALLIBLE (plain
//! `Vec<u8>` returns, no `Option`) once the part itself is confirmed
//! shape-bearing by `lift_part` -- see [`emit_part_with_appended_shape`]'s
//! own doc comment.

use xenon_xml::emit::{emit_children, RawTypedChild, UnknownBag};
use xenon_xml::rawtree::{RawKind, RawTree, Span};
use xenon_xml::text::escape_text;

use crate::object_id::ObjectId;
use crate::tree::{
    ChildRef, ColorValue, GroupShape, LiftedPart, Paragraph, Run, RunProps, Shape, ShapeNode,
    ShapeTree, SpPr, TextBody, UnderlineKind, Xfrm,
};

/// What (if anything) one edit did to a run's `RunProps::color` --
/// threaded down through every level between [`emit_edited_part`] and
/// [`emit_run_props`] so a bold/italic/underline-only edit can reuse
/// `a:rPr`'s original CONTENT bytes verbatim (see [`emit_run_props`]'s own
/// doc comment) instead of always paying the [`emit_children`] anchor-
/// merge path, which is only actually needed when a color change is
/// really happening. Independent of whatever this same edit did to
/// `b`/`i`/`u` — see [`build_run_props_start_tag`]'s own doc comment for
/// why the start-tag side needs no equivalent "touched" tracking.
#[derive(Debug, Clone, Copy)]
pub enum ColorEdit {
    /// This edit did not touch `RunProps::color` at all -- it is exactly
    /// whatever it was before the edit (`None`, or a pre-existing
    /// [`crate::tree::ColorSpec`] untouched by this call).
    Untouched,
    /// This edit set a fresh color; `RunProps::color` was `None` before.
    Inserted,
    /// This edit replaced an already-authored color; carries that prior
    /// color's own captured ordinal (same meaning
    /// [`crate::edit::set_run_color_and_reserialize`]'s own doc comment
    /// already gives `existing_color_ordinal`).
    Replaced {
        /// The prior `a:solidFill`'s own captured ordinal among `a:rPr`'s
        /// typed children.
        ordinal: u32,
    },
}

/// Which of a run's own two edit kinds a single [`emit_run`]/
/// [`emit_paragraph`]/[`emit_txbody`] descent is threading down to its one
/// target run — the generalization of what those three functions used to
/// hardcode as a bare `color_edit: ColorEdit` parameter before this slice,
/// now covering BOTH a run-STYLE edit ([`RunEdit::Style`], `a:rPr`,
/// unchanged in behavior from every version of this module before this
/// slice) and a run-TEXT edit ([`RunEdit::Text`], `a:t`, this slice's own
/// new kind). The two share the identical shape/txBody/paragraph descent
/// path (this module's own doc comment: `RunText` shares `RunStyle`'s
/// exact subtree choice) — only the leaf-level handling inside
/// [`emit_run`] itself differs by variant, see that function's own doc
/// comment.
#[derive(Debug, Clone, Copy)]
pub enum RunEdit {
    /// Edit the target run's own `a:rPr` — see [`ColorEdit`]'s own doc
    /// comment for what `color_edit` itself carries (bold/italic/
    /// underline/size are read straight back out of the already-mutated
    /// `RunProps` by [`build_run_props_start_tag`]; only the color signal
    /// needs threading down separately, unchanged from before this slice).
    Style {
        /// Whether/how this edit touched `RunProps::color`.
        color_edit: ColorEdit,
    },
    /// Edit the target run's own `a:t` text content — see [`TextEdit`]'s
    /// own doc comment.
    Text {
        /// Whether `a:t` already existed on this run before this edit.
        text_edit: TextEdit,
    },
}

/// What (if anything) one edit did to a run's own `a:t` — the same
/// "untouched implicit / freshly inserted / replaced in place" shape
/// [`ColorEdit`]/[`XfrmChildEdit`] already establish, narrowed to exactly
/// two variants here rather than three: a run-TEXT edit ALWAYS touches
/// `a:t` (there is no "untouched" case the way a run-STYLE edit's own
/// `color_edit` can be [`ColorEdit::Untouched`] when only bold/italic/
/// underline/size changed — [`crate::edit::set_run_text_and_reserialize`]'s
/// entire reason for existing is to change `a:t`, so every call touches
/// it), so this enum only needs to say WHICH of the two splice shapes
/// applies. Carries no `String` — the actual new text is read from the
/// run's own (already-mutated) [`crate::tree::Run::text`] by [`emit_run`]
/// itself, the same "read current model state, don't carry a redundant
/// copy" pattern [`XfrmChildEdit`]/[`ColorEdit`] already establish for
/// their own fields — which is what keeps this type `Copy`.
#[derive(Debug, Clone, Copy)]
pub enum TextEdit {
    /// `a:t` already existed on this run ([`crate::tree::Run::t`] was
    /// `Some`); reuse its own original start/end tag bytes ([`wrap_element`]
    /// at its own captured [`ChildRef`]), replacing only its CONTENT with
    /// the run's own current (already-mutated) text.
    Replaced,
    /// No `a:t` existed on this run before this edit
    /// ([`crate::tree::Run::t`] was `None`); synthesize a fresh
    /// `<a:t>...</a:t>` from scratch, the same "ordinal: None, no prior
    /// position to preserve" posture [`ColorEdit::Inserted`]/
    /// [`XfrmChildEdit::Inserted`] already establish for their own fresh
    /// inserts.
    Inserted,
}

/// What (if anything) one edit did to one of `a:xfrm`'s own `a:off`/`a:ext`
/// children — the exact same three-variant shape [`ColorEdit`] already
/// established for `RunProps::color` (untouched / freshly inserted /
/// replacing a known prior ordinal), needed independently for `a:off` and
/// `a:ext` since [`crate::edit::ShapeTransformEdit`] lets a caller set
/// either one alone, or both, in the same call.
///
/// Kept as its own, separately named enum rather than reusing [`ColorEdit`]
/// directly: the two enums' variants are structurally identical, but
/// [`ColorEdit`]'s own name and doc comment are color-specific, and
/// [`emit_run_props`]'s already-tested logic reads cleanest against a
/// color-named type — renaming it into a shared, generic name would touch
/// that already-working, already-tested path for no real reduction in
/// complexity (this module would still need two independently-tracked
/// values of the shared type, one per xfrm child, exactly as many call
/// sites as the two-enum version costs). A fresh, identically-shaped enum
/// costs one small duplicated definition and keeps every existing
/// color-path call site, test, and doc comment untouched — the safer
/// choice for a slice whose own hard requirement is "keep
/// `set_run_style_and_reserialize`'s own existing behavior and tests
/// completely unaffected."
#[derive(Debug, Clone, Copy)]
pub enum XfrmChildEdit {
    /// This edit did not touch this child at all -- it is exactly whatever
    /// it was before the edit (`None`, or a pre-existing
    /// [`crate::tree::PointEl`]/[`crate::tree::SizeEl`] untouched by this
    /// call).
    Untouched,
    /// This edit set a fresh value; the child was `None` before.
    Inserted,
    /// This edit replaced an already-authored child; carries that prior
    /// child's own captured ordinal (same meaning [`ColorEdit::Replaced`]'s
    /// own doc comment already gives its own `ordinal`).
    Replaced {
        /// The prior `a:off`/`a:ext`'s own captured ordinal among
        /// `a:xfrm`'s typed children.
        ordinal: u32,
    },
}

/// Which of `a:xfrm`'s own three ATTRIBUTES (`rot`/`flipH`/`flipV`) one edit
/// touched — the attribute-level counterpart of [`XfrmChildEdit`]'s own
/// child-ELEMENT edit signal for `a:off`/`a:ext`. Needed as its own
/// explicit signal (rather than read back out of [`Xfrm::rot_60kdeg`]/
/// `flip_h`/`flip_v`'s own current value, the way [`build_run_props_start_tag`]
/// reads `RunProps::sz`/`b`/`i`/`u`'s own `Option`-ness) because those three
/// `Xfrm` fields are typed as plain, always-populated values (SPEC-01's
/// attribute-lift table gives each of them a defined ECMA default rather
/// than an absent/present distinction worth modeling as `Option` — see
/// [`Xfrm`]'s own doc comment) — so "the field's current value" alone can
/// never distinguish "this edit just set rot to 0" from "rot was already 0
/// (or absent, defaulting to 0) and this edit never touched it at all", the
/// distinction [`build_xfrm_start_tag`] needs to decide whether to rewrite
/// each attribute or reproduce it byte-for-byte from the source. Three
/// independent bools, not one combined flag: [`crate::edit::ShapeTransformEdit`]
/// lets a caller touch any subset of `rot_60kdeg`/`flip_h`/`flip_v` in one
/// call, exactly like its own `off`/`ext` pair.
#[derive(Debug, Clone, Copy, Default)]
pub struct XfrmAttrsEdit {
    /// This edit touched `Xfrm::rot_60kdeg` (via [`Xfrm::set_rotation`]).
    pub rot: bool,
    /// This edit touched `Xfrm::flip_h` (via [`Xfrm::set_flip_h`]).
    pub flip_h: bool,
    /// This edit touched `Xfrm::flip_v` (via [`Xfrm::set_flip_v`]).
    pub flip_v: bool,
}

impl XfrmAttrsEdit {
    /// True when at least one of the three attributes was touched — the
    /// gate [`emit_xfrm`] uses to decide whether `a:xfrm`'s own start tag
    /// needs rebuilding at all (an all-`false` value means the existing
    /// "reuse the whole element verbatim via [`wrap_element`]" path stays
    /// completely unchanged, exactly as it was before this type existed).
    fn touched_any(self) -> bool {
        self.rot || self.flip_h || self.flip_v
    }
}

/// Bundles both `a:xfrm` children's own edit signals, its own three
/// attributes' edit signal, plus `a:xfrm` itself's own pre-edit state,
/// threaded from [`crate::edit::set_shape_transform_and_reserialize`]
/// (which captures all of this BEFORE mutating, the same "snapshot prior
/// state before mutating" pattern that module's own
/// `set_run_color_and_reserialize` already uses for [`ColorEdit`]) down to
/// [`emit_sp_pr`]/[`emit_xfrm`].
#[derive(Debug, Clone, Copy)]
pub struct XfrmEdit {
    /// The edit signal for `a:off`.
    pub off: XfrmChildEdit,
    /// The edit signal for `a:ext`.
    pub ext: XfrmChildEdit,
    /// The edit signal for `a:xfrm`'s own `rot`/`flipH`/`flipV`
    /// attributes — see [`XfrmAttrsEdit`]'s own doc comment.
    pub attrs: XfrmAttrsEdit,
    /// `Some(prior xfrm's own captured ordinal)` when `a:xfrm` itself
    /// already existed on this shape's `p:spPr` before this edit (rebuild
    /// in place at that slot, reusing its own original start/end tag bytes
    /// verbatim when `attrs` is untouched, or rebuilding just the start tag
    /// via [`build_xfrm_start_tag`] when it isn't — see [`emit_xfrm`]'s own
    /// doc comment); `None` when `a:xfrm` itself is being freshly inserted
    /// into `p:spPr`'s own content (no prior ordinal to preserve, and no
    /// original tag bytes to reuse either — the same `ColorEdit::Inserted`-
    /// style "ordinal: None" posture, generalized here to the parent
    /// `a:xfrm` element itself, one level up from where [`ColorEdit`]
    /// applies it to `a:solidFill`).
    pub xfrm_ordinal: Option<u32>,
}

/// Which of this module's three edit kinds a single [`emit_edited_part`]
/// call is performing — run-style (`RunStyleEdit`'s own splice, unchanged
/// from before this slice), run-text (this slice's new `a:t` splice), or
/// shape-transform (the earlier slice's `a:xfrm` splice). Exactly one
/// variant is active per call, mirroring `edit.rs`'s own three separate
/// top-level orchestrators ([`crate::edit::set_run_style_and_reserialize`]
/// / [`crate::edit::set_run_text_and_reserialize`] /
/// [`crate::edit::set_shape_transform_and_reserialize`]), each of which
/// only ever knows how to build the one variant it needs — never a single
/// struct carrying every edit kind's fields side by side as unused
/// `Option`s, which would let a caller accidentally populate (or a future
/// maintainer accidentally read) the wrong kind's fields for a given call.
/// `RunStyle` and `RunText` are still two distinct variants here, despite
/// sharing the exact same subtree descent (this module's own doc comment)
/// — collapsing them into one `Run { paragraph_index, run_index, run_edit:
/// RunEdit }` variant was considered and rejected: `EditKind`'s job is to
/// mirror `edit.rs`'s own three orchestrator functions one-to-one, and
/// [`RunEdit`] already exists one level down as the leaf-level distinction
/// [`emit_run`] itself needs — folding it up here too would just rename
/// the same distinction twice.
#[derive(Debug, Clone, Copy)]
pub enum EditKind {
    /// Edit one run's own `a:rPr` — `paragraph_index`/`run_index` identify
    /// it within the target shape (unchanged meaning from every version of
    /// this module before this slice); `color_edit` says whether/how this
    /// touched `RunProps::color` (see [`ColorEdit`]'s own doc comment).
    RunStyle {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// The target run's index within that paragraph.
        run_index: u32,
        /// Whether/how this edit touched `RunProps::color`.
        color_edit: ColorEdit,
    },
    /// Edit one run's own `a:t` text content — same `paragraph_index`/
    /// `run_index` identity shape as `RunStyle`; `text_edit` says whether
    /// `a:t` already existed on this run before the edit (see
    /// [`TextEdit`]'s own doc comment).
    RunText {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// The target run's index within that paragraph.
        run_index: u32,
        /// Whether `a:t` already existed on this run before this edit.
        text_edit: TextEdit,
    },
    /// Edit one shape's own `p:spPr/a:xfrm` — `xfrm_edit` says whether/how
    /// this touched `a:off`/`a:ext`, and whether `a:xfrm` itself was
    /// pre-existing or freshly inserted (see [`XfrmEdit`]'s own doc
    /// comment).
    ShapeTransform {
        /// The `a:xfrm`-level edit signal.
        xfrm_edit: XfrmEdit,
    },
}

/// One original child's exact source bytes, materialized (the same
/// `tree.bytes(tree.node(node).span)` recipe [`crate::capture::capture_children`]
/// uses for `UnknownBag` entries — applied here to *typed* siblings we are
/// not touching).
fn raw_bytes(tree: &RawTree, node: usize) -> Vec<u8> {
    tree.bytes(tree.node(node).span).to_vec()
}

/// An untouched typed sibling, wrapped verbatim at its recorded ordinal.
fn raw_typed(tree: &RawTree, at: ChildRef) -> RawTypedChild {
    RawTypedChild {
        ordinal: Some(at.ordinal),
        bytes: raw_bytes(tree, at.node),
    }
}

/// Wrap freshly-merged content bytes between one element's own original
/// start/end tag bytes, verbatim (IO-REQ-25/IO-REQ-7: no ancestor's own
/// attributes are ever touched by this module).
///
/// Every call site in this module always hands non-empty `content` (the
/// edit path always continues through every element it wraps), so the one
/// real case this function must handle is the source element having been
/// authored in **self-closing form** (`<a:rPr sz="1800"/>`, `empty_form`)
/// with nothing to hold new content between — this is exactly the
/// "run had no `a:rPr` children at all" shape of the "color: None, insert
/// fresh" case. XML well-formedness guarantees a self-closing tag's own
/// span ends literally `/>`; converting to expanded form is stripping
/// those two bytes, appending `>`, the new content, then a synthesized
/// `</name>` using the element's own original name bytes (prefix
/// included, so a non-default namespace prefix round-trips exactly).
fn wrap_element(tree: &RawTree, elem_node: usize, content: &[u8]) -> Vec<u8> {
    let RawKind::Element {
        start_tag,
        end_tag,
        empty_form,
        name,
        ..
    } = &tree.node(elem_node).kind
    else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (every caller passes a `ChildRef.node`/`LiftedPart`
        // field that lift_part only ever populates with element indices),
        // but total rather than panicking either way (REL-REQ-5).
        return content.to_vec();
    };
    let mut out = Vec::with_capacity(content.len() + 32);
    if *empty_form {
        let open = tree.bytes(*start_tag);
        let cut = open.len().saturating_sub(2);
        out.extend_from_slice(&open[..cut]);
        out.push(b'>');
        out.extend_from_slice(content);
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
    } else {
        out.extend_from_slice(tree.bytes(*start_tag));
        out.extend_from_slice(content);
        out.extend_from_slice(tree.bytes((*end_tag).unwrap_or(*start_tag)));
    }
    out
}

/// Build one element's content-region bytes: the assembled typed slice
/// merged against its already-captured bag (App K B.47 anchor merge).
fn merged_content(items: &[RawTypedChild], bag: &UnknownBag) -> Vec<u8> {
    let mut out = Vec::new();
    emit_children(&mut out, items, bag);
    out
}

/// `@u`'s ECMA `ST_TextUnderlineType` lexical space, WRITE direction —
/// the exact reverse of `xenon_model::lift`'s own (private) `underline_kind`
/// read-side match arms. Kept as its own independent transcription of the
/// same ECMA string table rather than a shared helper: the two modules
/// read in opposite directions over disjoint concerns (lift never writes,
/// emit never parses), the same posture this crate's read/write split
/// takes everywhere else (B.47).
fn underline_kind_str(kind: UnderlineKind) -> &'static str {
    match kind {
        UnderlineKind::None => "none",
        UnderlineKind::Words => "words",
        UnderlineKind::Single => "sng",
        UnderlineKind::Double => "dbl",
        UnderlineKind::Heavy => "heavy",
        UnderlineKind::Dotted => "dotted",
        UnderlineKind::DottedHeavy => "dottedHeavy",
        UnderlineKind::Dash => "dash",
        UnderlineKind::DashHeavy => "dashHeavy",
        UnderlineKind::DashLong => "dashLong",
        UnderlineKind::DashLongHeavy => "dashLongHeavy",
        UnderlineKind::DotDash => "dotDash",
        UnderlineKind::DotDashHeavy => "dotDashHeavy",
        UnderlineKind::DotDotDash => "dotDotDash",
        UnderlineKind::DotDotDashHeavy => "dotDotDashHeavy",
        UnderlineKind::Wavy => "wavy",
        UnderlineKind::WavyHeavy => "wavyHeavy",
        UnderlineKind::WavyDouble => "wavyDbl",
    }
}

/// Append one ` name="value"` attribute to an in-progress start tag,
/// double-quoted — see [`build_run_props_start_tag`]'s own doc comment
/// for why double-quoting specifically (not necessarily what the source
/// used).
fn push_attr(out: &mut Vec<u8>, name: &[u8], value: &[u8]) {
    out.push(b' ');
    out.extend_from_slice(name);
    out.extend_from_slice(b"=\"");
    out.extend_from_slice(value);
    out.push(b'"');
}

/// Rebuild `a:rPr`'s own START-TAG bytes around mutated `sz`/`b`/`i`/`u`
/// attributes — the attribute counterpart to [`wrap_element`]'s
/// content-only, verbatim-start-tag posture (this module's own doc
/// comment: `wrap_element` sufficed for the color feature because
/// `a:solidFill` is a *child element*, not one of `a:rPr`'s own
/// attributes; `sz`/`b`/`i`/`u` need this parallel mechanism instead).
///
/// XML attributes are unordered (unlike `a:rPr`'s schema-ordered typed
/// CHILDREN, which is what forces [`emit_run_props`]'s own careful "does
/// a fresh a:solidFill belong before latin/ea/cs" reasoning) — so this
/// function is free to rebuild the attribute list without any placement
/// care. It walks the ORIGINAL `a:rPr` element's own attrs in document
/// order and, for each one named `sz`/`b`/`i`/`u` specifically, substitutes
/// `props`'s CURRENT value (formatted per the exact ECMA string
/// conventions the read side already established: `sz` as its plain
/// decimal centipoint integer per [`crate::lift`]'s own `parse_num::<i32>`
/// acceptance set, `b`/`i` as `"1"`/`"0"` per that module's own
/// `parse_bool` acceptance set, `u` per [`underline_kind_str`]) if still
/// `Some`, or omits that attribute entirely if now `None`; every other
/// original attribute name/value passes through unchanged, in its
/// original position. After that pass, any of `sz`/`b`/`i`/`u` that is
/// `Some` in `props` but was **not** found among the original attrs at
/// all (a genuinely new attribute) is appended at the end.
///
/// Deliberately unconditional: this always re-derives `sz`/`b`/`i`/`u` from
/// `props`'s CURRENT value, whether or not *this specific edit* actually
/// touched that one field — a field the caller never touched still reads
/// back out as whatever [`crate::lift`] originally parsed it as, so
/// substituting it back in is a no-op in the common case (`sz`
/// specifically: its formatting is a plain `i32` decimal via
/// [`i32::to_string`], the same textual shape [`crate::lift`]'s own
/// `parse_num::<i32>` accepts back, so an untouched, canonically-authored
/// `sz` round-trips byte-for-byte). It is not a byte-for-byte no-op in one
/// narrow case, flagged honestly: an originally-authored non-canonical
/// boolean spelling (`b="true"` rather than `b="1"`) is reformatted to
/// this function's own canonical `"1"`/`"0"` spelling even when that
/// attribute itself was not part of this edit. This is a deliberate,
/// narrow simplification (the alternative — tracking "was sz/b/i/u
/// individually touched by *this* call" all the way down from
/// [`crate::edit::RunStyleEdit`] just to preserve an untouched attribute's
/// original textual spelling — was judged not worth the added plumbing for
/// a real-world corpus that overwhelmingly already authors `"1"`/`"0"`
/// and plain decimal `sz` values), not a silent one.
///
/// **Honest limitation**: `RawAttr` carries no per-attribute span (only
/// name + raw value bytes — "no per-attribute span" per its own doc
/// comment), so a pass-through attribute is re-serialized as
/// `name="value"` (double-quoted, the universal real-world OOXML
/// convention) rather than copied byte-for-byte from the source. This
/// only actually changes anything for authored forms this function
/// cannot see at all (single-quoted attribute values, or non-single
/// interior whitespace between attributes) — real but narrow, flagged
/// rather than silently claimed byte-identical.
///
/// Always produces a tag ending in a bare `>` (never self-closing `/>`)
/// — the caller ([`emit_run_props`]) has its own separate, correct answer
/// for whether the element needs a closing `</a:rPr>` or can stay
/// self-closing, from its own content-emptiness check; a start tag alone
/// cannot know that.
fn build_run_props_start_tag(tree: &RawTree, elem_node: usize, props: &RunProps) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (same defensive posture as `wrap_element`'s own
        // branch), but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };

    let mut seen_sz = false;
    let mut seen_b = false;
    let mut seen_i = false;
    let mut seen_u = false;
    let mut out = Vec::with_capacity(64);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        match attr.name.as_slice() {
            b"sz" => {
                seen_sz = true;
                if let Some(sz) = props.sz_centipt {
                    push_attr(&mut out, b"sz", sz.to_string().as_bytes());
                }
            }
            b"b" => {
                seen_b = true;
                if let Some(b) = props.bold {
                    push_attr(&mut out, b"b", if b { b"1" } else { b"0" });
                }
            }
            b"i" => {
                seen_i = true;
                if let Some(i) = props.italic {
                    push_attr(&mut out, b"i", if i { b"1" } else { b"0" });
                }
            }
            b"u" => {
                seen_u = true;
                if let Some(u) = props.underline {
                    push_attr(&mut out, b"u", underline_kind_str(u).as_bytes());
                }
            }
            _ => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    if !seen_sz {
        if let Some(sz) = props.sz_centipt {
            push_attr(&mut out, b"sz", sz.to_string().as_bytes());
        }
    }
    if !seen_b {
        if let Some(b) = props.bold {
            push_attr(&mut out, b"b", if b { b"1" } else { b"0" });
        }
    }
    if !seen_i {
        if let Some(i) = props.italic {
            push_attr(&mut out, b"i", if i { b"1" } else { b"0" });
        }
    }
    if !seen_u {
        if let Some(u) = props.underline {
            push_attr(&mut out, b"u", underline_kind_str(u).as_bytes());
        }
    }
    out.push(b'>');
    out
}

/// The original `a:rPr` element's own CONTENT bytes, verbatim — empty for
/// a self-closing source (`empty_form`), otherwise the exact bytes between
/// its start and end tags. Used in place of the [`emit_children`] anchor
/// merge when [`ColorEdit::Untouched`] (see [`emit_run_props`]'s own doc
/// comment): a b/i/u-only edit never needs to touch content at all, so
/// this reuses it exactly rather than re-deriving something that should,
/// by construction, come out identical.
fn original_run_props_content(tree: &RawTree, elem_node: usize) -> Vec<u8> {
    let RawKind::Element {
        start_tag,
        end_tag,
        empty_form,
        ..
    } = &tree.node(elem_node).kind
    else {
        return Vec::new();
    };
    if *empty_form {
        return Vec::new();
    }
    let end = (*end_tag).unwrap_or(*start_tag);
    tree.bytes(Span {
        start: start_tag.end,
        end: end.start,
    })
    .to_vec()
}

/// Compose one `a:rPr`'s final bytes from its freshly-rebuilt start tag
/// ([`build_run_props_start_tag`], open, ending in a bare `>`) and its
/// content: self-closing (`<a:rPr .../>`) when content is empty —
/// preserving the clean, minimal-diff self-closing form real authored
/// decks (and this crate's own existing tests) already use when no
/// bold/italic/underline/color edit actually produces a child element —
/// or expanded (`<a:rPr ...>content</a:rPr>`) otherwise, closed with the
/// element's own original end-tag bytes when the source was already
/// expanded, or a synthesized `</name>` (the element's own original name
/// bytes, prefix included) when converting up from the source's own
/// self-closing form — the same conversion [`wrap_element`]'s own doc
/// comment already establishes for the color-only case, generalized here
/// to run off the REBUILT start tag instead of the verbatim original one.
///
/// Despite the name, this function's own logic is generic over any
/// already-existing element being given a freshly-rebuilt start tag — it
/// only ever queries `tree.node(elem_node)` for the element's own original
/// end-tag bytes/`empty_form`/`name`, never anything `RunProps`-specific.
/// [`emit_xfrm`] reuses it unchanged for `a:xfrm`'s own `rot`/`flipH`/
/// `flipV` attribute rewrite (paired with [`build_xfrm_start_tag`] instead
/// of [`build_run_props_start_tag`]) rather than duplicating this exact
/// compose step under a second name.
fn wrap_run_props(tree: &RawTree, elem_node: usize, start_tag: &[u8], content: &[u8]) -> Vec<u8> {
    let RawKind::Element {
        start_tag: orig_start_tag,
        end_tag,
        empty_form,
        name,
        ..
    } = &tree.node(elem_node).kind
    else {
        // Not an element -- unreachable (same defensive posture as
        // `wrap_element`), but total rather than panicking (REL-REQ-5).
        return content.to_vec();
    };
    let mut out = Vec::with_capacity(start_tag.len() + content.len() + 16);
    if content.is_empty() {
        // start_tag always ends in a bare '>' (build_run_props_start_tag's
        // own contract) -- swap it for '/>' to stay self-closing.
        out.extend_from_slice(&start_tag[..start_tag.len().saturating_sub(1)]);
        out.extend_from_slice(b"/>");
        return out;
    }
    out.extend_from_slice(start_tag);
    out.extend_from_slice(content);
    if *empty_form {
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
    } else {
        out.extend_from_slice(tree.bytes((*end_tag).unwrap_or(*orig_start_tag)));
    }
    out
}

/// `a:rPr` (the leaf): rebuild both its own START TAG (around mutated
/// `b`/`i`/`u`, via [`build_run_props_start_tag`]) and, when `color_edit`
/// says this edit actually touched `RunProps::color`, its CONTENT (around
/// a mutated `a:solidFill`) from the run's own (already mutated)
/// [`RunProps`] — superseding the color-only version this module shipped
/// with commit c01b897, now combinable with bold/italic/underline in one
/// call. When `color_edit` is [`ColorEdit::Untouched`], content is reused
/// verbatim via [`original_run_props_content`] instead ([`emit_run_props`]
/// doesn't so much as look at `props.color`, `props.highlight`,
/// `props.latin`, `props.ea`, or `props.cs` on that path) — see this
/// function's own field-by-field reasoning below for the touched path,
/// unchanged from the color-only feature.
fn emit_run_props(tree: &RawTree, props: &RunProps, color_edit: ColorEdit) -> Option<Vec<u8>> {
    let elem_node = props.at.node;
    let start_tag = build_run_props_start_tag(tree, elem_node, props);

    let content = match color_edit {
        ColorEdit::Untouched => original_run_props_content(tree, elem_node),
        ColorEdit::Inserted | ColorEdit::Replaced { .. } => {
            let ColorValue::Srgb(hex) = &props.color.as_ref()?.value else {
                // set_solid_fill_rgb only ever produces ColorValue::Srgb;
                // anything else here means this was called against an
                // unmutated RunProps -- a caller bug, degraded rather than
                // panicked (REL-REQ-5).
                return None;
            };
            let solid_fill_bytes =
                format!(r#"<a:solidFill><a:srgbClr val="{hex}"/></a:solidFill>"#).into_bytes();

            // The run's other rPr-typed children (latin/ea/cs/highlight),
            // each still verbatim, sorted by their own original ordinal
            // (schema/document order).
            let mut others: Vec<RawTypedChild> = Vec::with_capacity(4);
            if let Some(highlight) = &props.highlight {
                others.push(raw_typed(tree, highlight.at));
            }
            if let Some(latin) = &props.latin {
                others.push(raw_typed(tree, latin.at));
            }
            if let Some(ea) = &props.ea {
                others.push(raw_typed(tree, ea.at));
            }
            if let Some(cs) = &props.cs {
                others.push(raw_typed(tree, cs.at));
            }
            others.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));

            let mut items = Vec::with_capacity(others.len() + 1);
            match color_edit {
                ColorEdit::Replaced { ordinal } => {
                    items.push(RawTypedChild {
                        ordinal: Some(ordinal),
                        bytes: solid_fill_bytes,
                    });
                    items.extend(others);
                    items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
                }
                ColorEdit::Inserted | ColorEdit::Untouched => {
                    // Fresh insert: schema-first among latin/ea/cs/highlight
                    // (ECMA CT_TextCharacterProperties orders the
                    // fill-choice group before effectLst/highlight/uLn/
                    // uFill/latin/ea/cs), so this always belongs at the
                    // front of this level's typed array. (`Untouched` is
                    // unreachable in this match arm -- the outer match
                    // already excluded it -- listed only so this inner
                    // match stays exhaustive without a wildcard, REL-REQ-5
                    // "total, not silently-wildcarded" posture.)
                    items.push(RawTypedChild {
                        ordinal: None,
                        bytes: solid_fill_bytes,
                    });
                    items.extend(others);
                }
            }
            merged_content(&items, &props.unknown)
        }
    };

    Some(wrap_run_props(tree, elem_node, &start_tag, &content))
}

/// `a:r` / `a:br` / `a:fld`: `a:rPr` and `a:t`, in original document order
/// — which one is rebuilt and which passes through verbatim depends on
/// `run_edit`.
///
/// [`RunEdit::Style`] (EXACTLY the logic this module shipped before this
/// slice, byte-for-byte unchanged): `a:rPr` is REQUIRED (`run.r_pr.as_ref()?`
/// — a style edit can only ever have been produced against a run that
/// already had properties to mutate, [`crate::edit::EditError::RunHasNoProperties`]'s
/// own guard) and recursed via [`emit_run_props`]; `a:t`, if present, passes
/// through verbatim via [`raw_typed`] — this arm never looks at
/// `run.text` at all.
///
/// [`RunEdit::Text`]: the exact inverse allocation of "required vs.
/// verbatim". `a:rPr`, if present, passes through 100% verbatim via
/// [`raw_typed`] — never required (ECMA's `CT_RegularTextRun` makes it
/// `minOccurs="0"`; a text edit works on a bare run with no properties at
/// all, [`crate::edit::set_run_text_and_reserialize`]'s own headline
/// regression case), never rebuilt — this edit kind never touches styling.
/// `a:t` is the one being rebuilt, from [`xenon_xml::text::escape_text`]'s
/// own output over the run's own current (already-mutated)
/// [`crate::tree::Run::text`] — always, even when `run.text` is empty (a
/// legitimate, real case: a run can validly hold `""` text; nothing here
/// treats that as an error or a special case beyond what
/// [`wrap_element`]/synthesis already handle naturally for empty content).
/// [`TextEdit::Replaced`] hands the escaped bytes to [`wrap_element`] at
/// `a:t`'s own captured node (reusing its original start/end tag bytes —
/// self-closing `<a:t/>` converts to expanded form exactly the way
/// [`wrap_element`]'s own doc comment already establishes for `a:rPr`);
/// [`TextEdit::Inserted`] synthesizes a bare `<a:t>...</a:t>` directly
/// (`run.t` is `None` in this case — the source has no `a:t` node at all
/// to index `tree` with, so this arm must not, and does not, ever call
/// [`wrap_element`] against it).
fn emit_run(tree: &RawTree, run: &Run, run_edit: RunEdit) -> Option<Vec<u8>> {
    match run_edit {
        RunEdit::Style { color_edit } => {
            let props = run.r_pr.as_ref()?;
            let rpr_bytes = emit_run_props(tree, props, color_edit)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(props.at.ordinal),
                bytes: rpr_bytes,
            }];
            if let Some(t) = run.t {
                items.push(raw_typed(tree, t));
            }
            items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
            Some(wrap_element(
                tree,
                run.at.node,
                &merged_content(&items, &run.unknown),
            ))
        }
        RunEdit::Text { text_edit } => {
            let mut items = Vec::with_capacity(2);
            if let Some(props) = &run.r_pr {
                items.push(raw_typed(tree, props.at));
            }
            let escaped = escape_text(&run.text);
            let (t_ordinal, t_bytes) = match text_edit {
                TextEdit::Replaced => {
                    // TextEdit::Replaced is only ever constructed by
                    // set_run_text_and_reserialize when run.t was Some
                    // before the edit (the model side never clears a:t's
                    // own ChildRef when replacing its text) -- a None here
                    // means this was called against a mismatched
                    // (text_edit, run) pair, a caller-invariant violation,
                    // degraded rather than panicked (REL-REQ-5), the same
                    // posture emit_run_props's own ColorEdit branch
                    // already takes for props.color.
                    let t = run.t?;
                    (
                        Some(t.ordinal),
                        wrap_element(tree, t.node, escaped.as_bytes()),
                    )
                }
                TextEdit::Inserted => {
                    let mut out = Vec::with_capacity(escaped.len() + "<a:t></a:t>".len());
                    out.extend_from_slice(b"<a:t>");
                    out.extend_from_slice(escaped.as_bytes());
                    out.extend_from_slice(b"</a:t>");
                    (None, out)
                }
            };
            items.push(RawTypedChild {
                ordinal: t_ordinal,
                bytes: t_bytes,
            });
            items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
            Some(wrap_element(
                tree,
                run.at.node,
                &merged_content(&items, &run.unknown),
            ))
        }
    }
}

/// `a:p`: `a:pPr` (verbatim, if present) plus every run, the target run
/// recursed and every other run verbatim, in original document order.
/// `run_edit` says which of [`emit_run`]'s two leaf shapes the recursion
/// takes — this function itself makes no distinction between a style edit
/// and a text edit, it only knows "one run on the path, recurse into it".
fn emit_paragraph(
    tree: &RawTree,
    para: &Paragraph,
    run_index: u32,
    run_edit: RunEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(para.runs.len() + 1);
    if let Some(props) = &para.props {
        items.push(raw_typed(tree, props.at));
    }
    let mut found = false;
    for (idx, run) in para.runs.iter().enumerate() {
        if !found && idx as u32 == run_index {
            found = true;
            let bytes = emit_run(tree, run, run_edit)?;
            items.push(RawTypedChild {
                ordinal: Some(run.at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, run.at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        para.at.node,
        &merged_content(&items, &para.unknown),
    ))
}

/// `p:txBody`: `a:bodyPr` (verbatim, if present) plus every paragraph, the
/// target paragraph recursed and every other paragraph verbatim. Same
/// `run_edit` pass-through posture as [`emit_paragraph`] — this level,
/// too, makes no distinction between the two [`RunEdit`] variants.
fn emit_txbody(
    tree: &RawTree,
    body: &TextBody,
    paragraph_index: u32,
    run_index: u32,
    run_edit: RunEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    let mut found = false;
    for (idx, para) in body.paragraphs.iter().enumerate() {
        if !found && idx as u32 == paragraph_index {
            found = true;
            let bytes = emit_paragraph(tree, para, run_index, run_edit)?;
            items.push(RawTypedChild {
                ordinal: Some(para.at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, para.at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        body.at.node,
        &merged_content(&items, &body.unknown),
    ))
}

/// `a:xfrm` (the leaf, mirroring [`emit_run_props`]'s own shape): rebuild
/// its own CONTENT (`a:off`/`a:ext`, each independently untouched-verbatim/
/// inserted/replaced per `xfrm_edit`; `a:chOff`/`a:chExt`, always
/// untouched-verbatim when present — see below) and, when `a:xfrm` itself
/// is being freshly inserted OR `xfrm_edit.attrs` says this edit touched at
/// least one of `rot`/`flipH`/`flipV`, its own START/END tags too.
///
/// **Two independent axes, not one**: whether `a:xfrm` itself is
/// pre-existing or freshly inserted (`xfrm_edit.xfrm_ordinal`), and whether
/// this edit touched any of its three attributes (`xfrm_edit.attrs`) — a
/// caller may set `rot` alone on an ALREADY-EXISTING `a:xfrm` (needing a
/// start-tag rebuild but no fresh-element synthesis), or set `off` alone on
/// a freshly-inserted one (needing fresh-element synthesis but no attribute
/// rebuild, exactly the pre-existing behavior this function already had),
/// or any other combination — this function's own final `match` below
/// handles all four combinations explicitly.
///
/// When `a:xfrm` already existed (`xfrm_edit.xfrm_ordinal` is `Some`, so
/// `xfrm.at.node` is a genuine node index into `tree` — see
/// [`XfrmEdit::xfrm_ordinal`]'s own doc comment) **and** `xfrm_edit.attrs`
/// is untouched, this function is simply [`wrap_element`] applied to that
/// node: `a:xfrm`'s original start/end tag bytes (rot/flipH/flipV and any
/// unknown attributes included) are reused byte-for-byte, unconditionally
/// — no rebuild mechanism is needed at all, the same shape
/// [`wrap_element`]'s own doc comment already establishes for the
/// color-only feature's `a:rPr` case, and the exact behavior this function
/// had before `a:xfrm`'s own attributes were ever in scope. When `a:xfrm`
/// already existed **and** `xfrm_edit.attrs` touched at least one
/// attribute, [`build_xfrm_start_tag`] rebuilds just the start tag (the
/// attribute-level counterpart of [`build_run_props_start_tag`]) and
/// [`wrap_run_props`] composes it with the (possibly also rebuilt) content
/// — reusing that function even though its name says "run props": its own
/// logic (start tag + content + the original element's own closing
/// convention) is generic over any already-existing element, not
/// `RunProps`-specific, see its own doc comment.
///
/// When `a:xfrm` is being freshly inserted (`xfrm_edit.xfrm_ordinal` is
/// `None` — `xfrm.at.node` is **not** a real `a:xfrm` node in this case,
/// see [`crate::tree::SpPr::xfrm_or_insert`]'s own doc comment for why, so
/// this function must not query `tree` for it), a `<a:xfrm ...>` open tag
/// (attributes included only for whichever of `rot`/`flipH`/`flipV`
/// `xfrm_edit.attrs` says this edit touched — see below) and matching
/// `</a:xfrm>` close tag are synthesized directly. For an untouched
/// attribute on a fresh insert, omitting it is correct, not a lossy
/// simplification: a freshly-synthesized [`Xfrm`] always has
/// `rot_60kdeg: 0`/`flip_h: false`/`flip_v: false`
/// ([`crate::tree::SpPr::xfrm_or_insert`]'s own contract), exactly ECMA's
/// own stated default values for those three attributes — omitting an
/// untouched one is equivalent to authoring it at its default. A TOUCHED
/// attribute on a fresh insert (e.g. a caller rotates a placeholder shape
/// that never had its own `a:xfrm` at all) is written explicitly instead,
/// from `xfrm`'s own current (already-mutated) value — the same "explicit
/// edit signal always wins, even when the value happens to equal the
/// default" posture [`build_run_props_start_tag`] already takes for
/// `props.bold == Some(false)`. At least one of `a:off`/`a:ext`/`rot`/
/// `flipH`/`flipV` is always being inserted/replaced/touched on this whole
/// path — an all-untouched edit is rejected up front by
/// [`crate::edit::ShapeTransformEdit::is_empty`] before this function is
/// ever reached — but CONTENT specifically (the `a:off`/`a:ext` child
/// bytes) *can* still be empty here: a caller may touch only `rot`/
/// `flipH`/`flipV` on a freshly-inserted `a:xfrm` that has no `a:off`/
/// `a:ext` at all, e.g. rotating a placeholder shape that inherits its own
/// position/size and has never authored its own `a:xfrm`. That produces a
/// non-self-closing `<a:xfrm rot="..."></a:xfrm>` with empty content
/// (rather than a self-closing `<a:xfrm rot="..."/>`) — schema-valid
/// (`CT_Transform2D`'s `off`/`ext` are both `minOccurs="0"`) and
/// byte-for-byte reparseable, just not the minimal-diff form
/// [`wrap_run_props`]'s own self-closing branch would pick for an
/// ALREADY-EXISTING element with empty content; this function's own
/// fresh-insert branch does not reuse [`wrap_run_props`] at all (it
/// synthesizes both tags directly, since there is no original element to
/// query for `empty_form`/end-tag bytes in the first place — see
/// [`crate::tree::SpPr::xfrm_or_insert`]'s own doc comment), so this
/// asymmetry is inherent to the fresh-insert case, not a missed
/// optimization.
///
/// `a:chOff`/`a:chExt` (group-child-space) are never touched by this
/// slice — out of scope, module doc comment — but [`Xfrm`] types them
/// generically regardless of whether the source `a:xfrm` sits under
/// `p:spPr` or `p:grpSpPr` ([`crate::lift::lift_part`]'s own `build_xfrm`
/// does not distinguish the two contexts). Real ECMA-376 `p:spPr/a:xfrm`
/// (`CT_Transform2D`, this function's own only real-world input — see this
/// module's own scope statement, `p:sp`/`p:cxnSp` only, never `p:grpSp`)
/// has no `chOff`/`chExt` at all (only `CT_GroupTransform2D`, `p:grpSpPr`'s
/// own xfrm type, does), so this is a defensive path for malformed/
/// adversarial input, not an expected real-world case — but when present,
/// they are preserved verbatim, unconditionally, so this splice never
/// silently drops them (the same REL-REQ-5-motivated defensive posture
/// [`crate::edit::EditError::ShapeHasNoSpPr`] takes for its own
/// adversarial-input case).
fn emit_xfrm(tree: &RawTree, xfrm: &Xfrm, xfrm_edit: XfrmEdit) -> Option<Vec<u8>> {
    let mut items: Vec<RawTypedChild> = Vec::with_capacity(4);

    match xfrm_edit.off {
        XfrmChildEdit::Untouched => {
            if let Some(off) = &xfrm.off {
                items.push(raw_typed(tree, off.at));
            }
        }
        XfrmChildEdit::Inserted | XfrmChildEdit::Replaced { .. } => {
            // Xfrm::set_off is infallible and always leaves Xfrm::off
            // Some(..) once called -- Inserted/Replaced both mean this
            // edit called it. A None here would mean this XfrmEdit was
            // built against a different (unmutated) Xfrm than the one
            // handed to this call -- a caller-invariant violation,
            // degraded rather than panicked (REL-REQ-5), same posture
            // emit_run_props's own ColorEdit branch already takes for
            // props.color.
            let off = xfrm.off.as_ref()?;
            let ordinal = match xfrm_edit.off {
                XfrmChildEdit::Replaced { ordinal } => Some(ordinal),
                _ => None,
            };
            items.push(RawTypedChild {
                ordinal,
                bytes: format!(r#"<a:off x="{}" y="{}"/>"#, off.x, off.y).into_bytes(),
            });
        }
    }

    match xfrm_edit.ext {
        XfrmChildEdit::Untouched => {
            if let Some(ext) = &xfrm.ext {
                items.push(raw_typed(tree, ext.at));
            }
        }
        XfrmChildEdit::Inserted | XfrmChildEdit::Replaced { .. } => {
            // Same reasoning as the a:off arm above, for Xfrm::set_ext.
            let ext = xfrm.ext.as_ref()?;
            let ordinal = match xfrm_edit.ext {
                XfrmChildEdit::Replaced { ordinal } => Some(ordinal),
                _ => None,
            };
            items.push(RawTypedChild {
                ordinal,
                bytes: format!(r#"<a:ext cx="{}" cy="{}"/>"#, ext.cx, ext.cy).into_bytes(),
            });
        }
    }

    // a:chOff/a:chExt -- see this function's own doc comment above.
    if let Some(ch_off) = &xfrm.ch_off {
        items.push(raw_typed(tree, ch_off.at));
    }
    if let Some(ch_ext) = &xfrm.ch_ext {
        items.push(raw_typed(tree, ch_ext.at));
    }

    // a:off precedes a:ext precedes a:chOff precedes a:chExt in ECMA's own
    // CT_Transform2D/CT_GroupTransform2D child order; sorting by captured
    // ordinal (Some) reproduces that for every untouched/replaced child,
    // and `emit_children`'s own array-order fallback for freshly-inserted
    // (ordinal: None) items means the push order above already puts a
    // fresh a:off before a fresh a:ext when both are inserted together --
    // this sort is a no-op in that specific case, not load-bearing for it.
    items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
    let content = merged_content(&items, &xfrm.unknown);

    Some(match xfrm_edit.xfrm_ordinal {
        Some(_) if xfrm_edit.attrs.touched_any() => {
            let start_tag = build_xfrm_start_tag(tree, xfrm.at.node, xfrm, xfrm_edit.attrs);
            wrap_run_props(tree, xfrm.at.node, &start_tag, &content)
        }
        Some(_) => wrap_element(tree, xfrm.at.node, &content),
        None => {
            let mut out = Vec::with_capacity(content.len() + "<a:xfrm></a:xfrm>".len() + 48);
            out.extend_from_slice(b"<a:xfrm");
            push_xfrm_touched_attrs(&mut out, xfrm, xfrm_edit.attrs);
            out.push(b'>');
            out.extend_from_slice(&content);
            out.extend_from_slice(b"</a:xfrm>");
            out
        }
    })
}

/// Appends whichever of `rot`/`flipH`/`flipV` `attrs_edit` says was
/// touched, formatted from `xfrm`'s own CURRENT (already-mutated) value —
/// shared by [`emit_xfrm`]'s own fresh-insert branch (appending to a bare
/// `<a:xfrm`) and [`build_xfrm_start_tag`]'s own "touched attribute absent
/// from the original tag" fallback (appending to a start tag rebuilt from
/// an existing element) so the exact attribute-formatting convention (plain
/// decimal `rot`; `"1"`/`"0"` `flipH`/`flipV`, the same canonical boolean
/// spelling [`build_run_props_start_tag`] already uses for `b`/`i`) lives
/// in exactly one place.
fn push_xfrm_touched_attrs(out: &mut Vec<u8>, xfrm: &Xfrm, attrs_edit: XfrmAttrsEdit) {
    if attrs_edit.rot {
        push_attr(out, b"rot", xfrm.rot_60kdeg.to_string().as_bytes());
    }
    if attrs_edit.flip_h {
        push_attr(out, b"flipH", if xfrm.flip_h { b"1" } else { b"0" });
    }
    if attrs_edit.flip_v {
        push_attr(out, b"flipV", if xfrm.flip_v { b"1" } else { b"0" });
    }
}

/// Rebuild `a:xfrm`'s own START-TAG bytes around mutated `rot`/`flipH`/
/// `flipV` attributes — the `a:xfrm` counterpart of
/// [`build_run_props_start_tag`], reached only when [`XfrmAttrsEdit::touched_any`]
/// is true (see [`emit_xfrm`]'s own doc comment for why an untouched
/// `attrs` never reaches this function at all: the existing element is
/// reused byte-for-byte via [`wrap_element`] instead, cheaper and provably
/// no-op-equivalent).
///
/// Unlike [`build_run_props_start_tag`] — which can tell "write this
/// attribute" from "omit it" purely from `RunProps::sz`/`b`/`i`/`u` each
/// being `Option` — `Xfrm::rot_60kdeg`/`flip_h`/`flip_v` are plain,
/// always-populated fields (see [`XfrmAttrsEdit`]'s own doc comment for
/// why), so this function consults `attrs_edit`'s own three bools instead:
/// for each of `rot`/`flipH`/`flipV` found among the ORIGINAL element's own
/// attrs, TOUCHED ones are substituted with `xfrm`'s current value
/// (formatted per the same convention [`push_xfrm_touched_attrs`] uses);
/// UNTOUCHED ones are reproduced from their own original raw bytes,
/// unchanged — a real difference from `build_run_props_start_tag`, which
/// always re-derives every one of its four attributes from the current
/// model value regardless of whether this specific call touched it (safe
/// there only because an untouched `Option` field's value is, by
/// construction, identical to whatever was originally authored — not true
/// here, since "untouched" and "the field's current value" are genuinely
/// different pieces of information for a non-`Option` field). Every other
/// original attribute passes through unchanged, in its original position,
/// same "double-quoted, not necessarily the source's own quoting" honest
/// limitation [`build_run_props_start_tag`]'s own doc comment already
/// states. After that pass, any TOUCHED attribute not found among the
/// original attrs at all (a genuinely new attribute) is appended at the
/// end via [`push_xfrm_touched_attrs`].
///
/// Always produces a tag ending in a bare `>` (never self-closing `/>`) —
/// same contract as [`build_run_props_start_tag`], for the same reason
/// ([`emit_xfrm`]'s own doc comment: content is never empty on this path).
fn build_xfrm_start_tag(
    tree: &RawTree,
    elem_node: usize,
    xfrm: &Xfrm,
    attrs_edit: XfrmAttrsEdit,
) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (same defensive posture as `wrap_element`'s own
        // branch), but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };

    let mut seen_rot = false;
    let mut seen_flip_h = false;
    let mut seen_flip_v = false;
    let mut out = Vec::with_capacity(64);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        match attr.name.as_slice() {
            b"rot" => {
                seen_rot = true;
                if attrs_edit.rot {
                    push_attr(&mut out, b"rot", xfrm.rot_60kdeg.to_string().as_bytes());
                } else {
                    push_attr(&mut out, &attr.name, &attr.value_raw);
                }
            }
            b"flipH" => {
                seen_flip_h = true;
                if attrs_edit.flip_h {
                    push_attr(&mut out, b"flipH", if xfrm.flip_h { b"1" } else { b"0" });
                } else {
                    push_attr(&mut out, &attr.name, &attr.value_raw);
                }
            }
            b"flipV" => {
                seen_flip_v = true;
                if attrs_edit.flip_v {
                    push_attr(&mut out, b"flipV", if xfrm.flip_v { b"1" } else { b"0" });
                } else {
                    push_attr(&mut out, &attr.name, &attr.value_raw);
                }
            }
            _ => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    if !seen_rot && attrs_edit.rot {
        push_attr(&mut out, b"rot", xfrm.rot_60kdeg.to_string().as_bytes());
    }
    if !seen_flip_h && attrs_edit.flip_h {
        push_attr(&mut out, b"flipH", if xfrm.flip_h { b"1" } else { b"0" });
    }
    if !seen_flip_v && attrs_edit.flip_v {
        push_attr(&mut out, b"flipV", if xfrm.flip_v { b"1" } else { b"0" });
    }
    out.push(b'>');
    out
}

/// `p:spPr` (mirrors [`emit_run`]'s own shape one level up): `a:xfrm`
/// recursed via [`emit_xfrm`] — [`SpPr`]'s own *only* typed child; every
/// other child of `p:spPr` (`a:prstGeom`, fill/line choices, effects, …)
/// is not in the P0 typed subset at all (see [`SpPr`]'s own doc comment)
/// and always stays in [`SpPr::unknown`], merged back in at its own
/// recorded anchor exactly as it always was.
///
/// **`a:xfrm`, when present, must be `p:spPr`'s own *first* child**
/// (ECMA-376 `CT_ShapeProperties`'s fixed sequence: `xfrm?, (custGeom|
/// prstGeom)?, EG_FillProperties?, ln?, EG_EffectProperties?, …`). When
/// `a:xfrm` already existed (`xfrm_edit.xfrm_ordinal` is `Some`), the
/// generic [`merged_content`]/[`xenon_xml::emit::emit_children`] merge
/// already reproduces that correctly, since its original position was
/// necessarily schema-valid to begin with. **When `a:xfrm` is being
/// freshly synthesized** (`xfrm_edit.xfrm_ordinal` is `None`), the
/// generic merge cannot be used to place it: every one of `p:spPr`'s own
/// real untyped children was necessarily captured as
/// [`xenon_xml::emit::Anchor::AtStart`] when no `a:xfrm` existed yet to
/// anchor against ([`crate::lift::lift_part`]'s own `build_sppr`), and
/// `emit_children`'s own merge primitive has no flush point earlier than
/// `AtStart` — a freshly-created (`ordinal() == None`) typed child
/// "receive[s] no flush point" of its own (that function's own doc
/// comment) and so can never be placed *before* `AtStart` bag content
/// through the generic merge alone. This function bypasses the generic
/// merge for exactly this one case instead: the fresh `a:xfrm` bytes are
/// prepended directly, then `p:spPr`'s own original untyped content is
/// replayed verbatim in its own original order (`merged_content` called
/// with an empty typed slice is exactly that replay — there is nothing
/// else to merge it against, since `a:xfrm` is `SpPr`'s only typed
/// field). A real, adversarially-found bug this exact function used to
/// have: the naive one-`items`-list version placed a freshly-inserted
/// `a:xfrm` *after* `a:prstGeom`/fills/etc. instead of before them —
/// schema-invalid output that the shipped test suite's own "fresh
/// insert" test did not catch, since it only asserted the other
/// content's *presence*, never its position relative to the new
/// `a:xfrm`. Fixed here; see the regression test proving `a:xfrm`
/// precedes `a:prstGeom` in the output specifically, not just that both
/// are present.
///
/// `None` only if `sp_pr.xfrm` is somehow still absent here — unreachable
/// in practice, since [`crate::edit::set_shape_transform_and_reserialize`]
/// always calls [`crate::tree::SpPr::xfrm_or_insert`] before ever
/// constructing an [`XfrmEdit`] to hand to this module, but this function
/// stays total (REL-REQ-5) rather than assuming that invariant with an
/// `unwrap`/panic.
fn emit_sp_pr(tree: &RawTree, sp_pr: &SpPr, xfrm_edit: XfrmEdit) -> Option<Vec<u8>> {
    let xfrm = sp_pr.xfrm.as_ref()?;
    let xfrm_bytes = emit_xfrm(tree, xfrm, xfrm_edit)?;
    let content = match xfrm_edit.xfrm_ordinal {
        Some(ordinal) => {
            let items = [RawTypedChild {
                ordinal: Some(ordinal),
                bytes: xfrm_bytes,
            }];
            merged_content(&items, &sp_pr.unknown)
        }
        None => {
            let mut out = Vec::with_capacity(xfrm_bytes.len() + 64);
            out.extend_from_slice(&xfrm_bytes);
            out.extend_from_slice(&merged_content(&[], &sp_pr.unknown));
            out
        }
    };
    Some(wrap_element(tree, sp_pr.at.node, &content))
}

/// `p:spPr` verbatim (if present) plus `p:txBody` recursed via
/// [`emit_txbody`] — the one subtree shape BOTH [`EditKind::RunStyle`] and
/// [`EditKind::RunText`] take (this module's own doc comment: `RunText`
/// shares `RunStyle`'s exact subtree choice), factored out once so
/// [`emit_shape`]'s own two run-level match arms don't duplicate this
/// four-line body a second time — only the [`RunEdit`] each arm builds to
/// pass down differs.
fn emit_shape_run_edit(
    tree: &RawTree,
    shape: &Shape,
    paragraph_index: u32,
    run_index: u32,
    run_edit: RunEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    let body = shape.body.as_ref()?;
    let body_bytes = emit_txbody(tree, body, paragraph_index, run_index, run_edit)?;
    items.push(RawTypedChild {
        ordinal: Some(body.at.ordinal),
        bytes: body_bytes,
    });
    Some(wrap_element(
        tree,
        shape.at.node,
        &merged_content(&items, &shape.unknown),
    ))
}

/// `p:sp` / `p:cxnSp` (both [`ShapeNode`] variants wrap [`crate::tree::Shape`]):
/// exactly one of `p:spPr`/`p:txBody` recursed and the other verbatim, per
/// `edit_kind` — both [`EditKind::RunStyle`] and [`EditKind::RunText`]
/// recurse into `p:txBody` (via [`emit_shape_run_edit`]/[`emit_txbody`])
/// and copy `p:spPr` verbatim, unchanged in shape from every version of
/// this module before this slice; only [`EditKind::ShapeTransform`]
/// recurses into `p:spPr` (via [`emit_sp_pr`]) and copies `p:txBody`
/// verbatim instead — no two of this module's three edit kinds ever both
/// recurse in the same call (see [`EditKind`]'s own doc comment). `None`
/// when `node` is not a `Shape`/`Connector` variant at all (a `p:pic`/
/// `p:grpSp`/`p:graphicFrame` has no `p:txBody`, so no run identity can
/// resolve inside one, and this module's own scope excludes all three from
/// the shape-transform path too — see this module's own doc comment) or,
/// for a `RunStyle`/`RunText` edit, has no `p:txBody`.
fn emit_shape(tree: &RawTree, node: &ShapeNode, edit_kind: EditKind) -> Option<Vec<u8>> {
    let shape = match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s,
        ShapeNode::Picture(_) | ShapeNode::Group(_) | ShapeNode::GraphicFrame(_) => return None,
    };
    match edit_kind {
        EditKind::RunStyle {
            paragraph_index,
            run_index,
            color_edit,
        } => emit_shape_run_edit(
            tree,
            shape,
            paragraph_index,
            run_index,
            RunEdit::Style { color_edit },
        ),
        EditKind::RunText {
            paragraph_index,
            run_index,
            text_edit,
        } => emit_shape_run_edit(
            tree,
            shape,
            paragraph_index,
            run_index,
            RunEdit::Text { text_edit },
        ),
        EditKind::ShapeTransform { xfrm_edit } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr(tree, sp_pr, xfrm_edit)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
    }
}

/// Whether `node` itself IS the shape identified by `shape_id`, OR (for a
/// [`ShapeNode::Group`]) CONTAINS it somewhere in its own subtree, at any
/// depth — the read-only containment predicate both [`emit_sp_tree`] (to
/// decide whether to recurse into a top-level `Group` instead of failing
/// outright) and [`emit_group`] (to decide, among one group's own
/// children, which ONE to recurse into vs. raw-copy verbatim) both need.
/// Every [`ShapeNode`] variant carries a derived id ([`ShapeNode::id`]),
/// so the identity check alone covers `Shape`/`Connector`/`Picture`/
/// `GraphicFrame`/`Group` all matching directly; only `Group` additionally
/// recurses. Id-comparison only, as its own name says — this never
/// inspects or mutates anything about whether a match is actually
/// splice-able (that is [`emit_shape`]/[`emit_group`]'s own concern, via
/// their own `Option` return), and performs no splicing itself.
fn shape_or_subtree_contains(node: &ShapeNode, shape_id: ObjectId) -> bool {
    if node.id() == shape_id {
        return true;
    }
    match node {
        ShapeNode::Group(group) => group
            .children
            .iter()
            .any(|child| shape_or_subtree_contains(child, shape_id)),
        ShapeNode::Shape(_)
        | ShapeNode::Connector(_)
        | ShapeNode::Picture(_)
        | ShapeNode::GraphicFrame(_) => false,
    }
}

/// `p:grpSp` (mirrors [`emit_sp_tree`]'s own exact structure, one level
/// down, for ONE group's own `children`, as of the slice that closed the
/// "nested inside a `p:grpSp` is out of scope" limitation — this module's
/// own top-of-file doc comment): `p:grpSpPr`, when present, wrapped
/// verbatim via [`raw_typed`] — a group's own transform is never an edit
/// TARGET on this path, only something shapes are reached THROUGH (this
/// module's own doc comment) — plus every child, the ONE child on the edit
/// path recursed and every other child (shape OR group) wrapped verbatim,
/// in original document order.
///
/// "On the edit path" per child, decided by [`shape_or_subtree_contains`]:
/// a direct `Shape`/`Connector` match recurses via [`emit_shape`] (the same
/// leaf every top-level match already used before this slice); another
/// `ShapeNode::Group` that CONTAINS the target somewhere inside itself
/// recurses via **this function again** — genuinely recursive, not a
/// single hardcoded extra level, so a target nested `k` `p:grpSp` levels
/// deep costs exactly `k` nested calls to this function, however large `k`
/// is (ECMA places no limit on group nesting). A `Picture`/`GraphicFrame`
/// child can never itself satisfy [`shape_or_subtree_contains`] (it has no
/// subtree to recurse into, and this task adds no new editable kinds — this
/// module's own doc comment), so it always falls to the verbatim branch.
///
/// `None` when the recursed-into child itself returns `None`
/// ([`emit_shape`]/[`emit_group`]'s own failure cases) or — a
/// caller-invariant violation, never expected in practice, since every real
/// call site only ever reaches this function after
/// [`shape_or_subtree_contains`] already confirmed `shape_id` is somewhere
/// inside `group` one level up — when no child at this level actually
/// contains it after all (REL-REQ-5: total, not panicking, even on an
/// unreachable-in-practice mismatch).
fn emit_group(
    tree: &RawTree,
    group: &GroupShape,
    shape_id: ObjectId,
    edit_kind: EditKind,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len() + 1);
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        items.push(raw_typed(tree, grp_sp_pr.at));
    }
    let mut found = false;
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            let bytes = match child {
                ShapeNode::Group(nested) => emit_group(tree, nested, shape_id, edit_kind)?,
                _ => emit_shape(tree, child, edit_kind)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(child.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, child.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        group.at.node,
        &merged_content(&items, &group.unknown),
    ))
}

/// `p:spTree`: every top-level shape, the target shape recursed and every
/// other shape verbatim. **As of the slice that closed the "nested inside a
/// `p:grpSp` is out of scope" limitation**: when the target is not directly
/// among the top-level `Shape`/`Connector`/`Picture`/`GraphicFrame` nodes,
/// every top-level [`ShapeNode::Group`] is checked via
/// [`shape_or_subtree_contains`] for whether it CONTAINS the target
/// somewhere inside it; the one that does recurses via [`emit_group`].
/// Every other `ShapeNode` variant besides `Shape`/`Connector`/`Group`
/// still cannot itself be an edit target, at any depth — unchanged from
/// before this slice, this slice only extends REACH through `Group`
/// nodes to find a `Shape`/`Connector` inside one.
fn emit_sp_tree(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    edit_kind: EditKind,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            let bytes = match node {
                ShapeNode::Group(group) => emit_group(tree, group, shape_id, edit_kind)?,
                _ => emit_shape(tree, node, edit_kind)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// Rebuild a whole part's bytes (root start tag through root end tag)
/// around one already-mutated edit target, per this module's own doc
/// comment. `lifted` must be the [`LiftedPart`] `lift_part` produced from
/// `tree` itself (same `RawTree`, mutated in place afterward) — a
/// mismatched pair degrades to `None` rather than emitting bytes that
/// don't actually correspond to `tree`'s spans.
///
/// `edit_kind` says which of this module's three edit kinds this call is
/// performing and carries that kind's own identity/edit-signal fields —
/// see [`EditKind`]'s own doc comment. For [`EditKind::RunStyle`],
/// `color_edit` says whether/how this mutation touched `RunProps::color`
/// (see [`ColorEdit`]'s own doc comment); callers get this fact from
/// inspecting the *pre-mutation* `RunProps::color`, not from anything this
/// module recomputes (it only ever sees the already-mutated tree). Any
/// bold/italic/underline change is read straight back out of the
/// already-mutated `RunProps` itself ([`build_run_props_start_tag`] needs
/// no equivalent out-of-band signal for those three — see that function's
/// own doc comment for why). For [`EditKind::RunText`], `text_edit` says
/// whether `a:t` already existed on the target run before this mutation
/// (see [`TextEdit`]'s own doc comment); the run's own new text itself
/// needs no separate signal at all — it is read straight back out of the
/// already-mutated [`crate::tree::Run::text`] by [`emit_run`], the same
/// "no out-of-band copy" posture `RunStyle`'s own bold/italic/underline
/// fields already take. For [`EditKind::ShapeTransform`], `xfrm_edit`
/// carries the equivalent pre-mutation snapshot for `a:off`/`a:ext`/
/// `a:xfrm` itself — see [`XfrmEdit`]'s own doc comment.
///
/// Returns `None` when `shape_id` (plus, for a `RunStyle`/`RunText` edit,
/// `paragraph_index`/`run_index`) does not resolve inside `lifted.tree`
/// (not found anywhere, at any `p:grpSp` nesting depth; out of range; not a
/// `Shape`/`Connector` node; or — for a `ShapeTransform` edit — the shape
/// has no `p:spPr`) —
/// a total, no-panic contract (REL-REQ-5); callers that already validated
/// this same identity during mutation should treat a `None` here as an
/// internal-invariant failure.
pub fn emit_edited_part(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    edit_kind: EditKind,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = emit_sp_tree(tree, &lifted.tree, shape_id, edit_kind)?;
    let csld_items = vec![RawTypedChild {
        ordinal: Some(lifted.tree.at.ordinal),
        bytes: sp_tree_bytes,
    }];
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Everything document-level around the root element -- the XML
    // declaration (`<?xml version="1.0" encoding="UTF-8" standalone="yes"?>`),
    // any PIs/comments/whitespace before it, and (rarely, for a real
    // .pptx part) anything after the root's own end tag -- is tracked by
    // `RawTree::top_level` as siblings of the root, never captured into
    // `LiftedPart` (capture only walks the root ELEMENT's own children,
    // per this module's own doc comment), and so was silently dropped by
    // every earlier version of this function. SPEC-03 IO-REQ-7 (amended
    // v1.7, App K B.5) requires "declaration as read" as part of a dirty
    // part's own canonical form -- this is not an optional nicety.
    // `tree.src()` is the one authority for these bytes; slicing around
    // the root element's own span (not walking `top_level` node-by-node)
    // is simpler and cannot drift from whatever the guard/parser actually
    // accepted, including insignificant top-level whitespace between
    // prolog items that `top_level` itself does not separately track.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    Some(out)
}

// ----------------------------------------------------------- add-shape path

/// Escapes `&`/`<`/`>`/`"` for safe placement inside a double-quoted XML
/// attribute value -- this crate's only spot that ever writes a FRESH,
/// caller-supplied string into an attribute, rather than either
/// re-serializing an already-valid source byte span verbatim ([`push_attr`]'s
/// every other call site: numeric strings, closed enum spellings like
/// `"1"`/`"0"`/`"sng"`, or bytes already copied straight from the
/// original source's own already-valid attribute value -- never open,
/// arbitrary text) or escaping TEXT CONTENT via
/// [`xenon_xml::text::escape_text`] (a deliberately different, narrower
/// escape set -- that function's own doc comment: no `"` escaping at all,
/// since text content never sits inside quotes, so it is not reusable
/// here as-is). No existing helper in this crate covers this exact case
/// (confirmed by grep before writing this function), so this is a small,
/// new, narrowly-scoped one rather than a reuse --
/// [`synthesize_new_shape_xml`]'s own fresh `p:cNvPr@name` value is the
/// one place this crate ever splices a genuinely open, caller-supplied
/// string into an attribute.
fn escape_attr_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Hand-synthesizes one brand-new `<p:sp>...</p:sp>` element's complete
/// byte sequence from scratch for [`crate::edit::add_shape_and_reserialize`]
/// -- the genuinely new capability nothing else in this crate has ever
/// needed before it (this module's own top-of-file doc comment: every
/// OTHER emit function here re-slices an EXISTING `tree.node()` span; this
/// one has no source span to slice at all, since the shape it builds
/// never existed in any `RawTree` in the first place).
///
/// ECMA-376 `CT_Shape`'s own child order (`p:nvSpPr`, `p:spPr`, `p:style`?,
/// `p:txBody`?) is followed exactly, minus `p:style` (deliberately absent
/// in v1 -- [`crate::edit::add_shape_and_reserialize`]'s own "Scope,
/// precisely" section states this boundary plainly): within `p:nvSpPr`,
/// `p:cNvPr`/`p:cNvSpPr`/`p:nvPr`, in that order (`CT_ShapeNonVisual`);
/// within `p:spPr`, `a:xfrm`/`a:prstGeom`, in that order
/// (`CT_ShapeProperties`'s own schema order -- the transform always
/// precedes the geometry/fill/line choice groups), with no fill/line
/// choice at all (also a stated v1 boundary). `p:txBody`, when `text` is
/// `Some`, is exactly one paragraph holding exactly one plain run
/// (`CT_TextBody`: `a:bodyPr` required, `a:p+` required -- the minimal
/// legal shape, matching the self-closing `<a:bodyPr/>` convention this
/// crate's own synthetic test fixtures already use elsewhere);
/// `is_text_box` sets `p:cNvSpPr@txBox="1"` (ECMA
/// `CT_NonVisualDrawingShapeProps`'s own boolean flag distinguishing a
/// dedicated text box from a plain autoshape that merely happens to hold
/// text) and is otherwise omitted entirely (ECMA default `false`),
/// mirroring how a real, non-text-box autoshape is actually authored in
/// practice (never an explicit `txBox="0"`). `a:prstGeom` carries a bare
/// `<a:avLst/>` (ECMA marks it optional, `minOccurs="0", but every real
/// PowerPoint-authored preset geometry includes it, and doing the same
/// here costs nothing and reduces the odds of tripping up some other,
/// stricter downstream consumer).
///
/// `name` is escaped via [`escape_attr_value`] (a fresh, open, caller-
/// supplied attribute value -- unlike every OTHER attribute this function
/// writes, which are all either closed-vocabulary literals (`"rect"`/
/// `"ellipse"`/`"1"`) or plain decimal integers, neither of which can ever
/// contain a character needing escaping); `text`, when present, is
/// escaped via [`xenon_xml::text::escape_text`] -- the exact TEXT-CONTENT
/// escape rules [`emit_run`]'s own [`RunEdit::Text`] arm already uses for
/// the identical concern one level down (a fresh `<a:t>` built from a
/// caller-supplied `String`). Neither `name` nor `text` is checked here
/// for XML-illegal control characters -- [`crate::edit::add_shape_and_reserialize`]'s
/// own pre-flight validation (mirroring
/// [`crate::edit::contains_illegal_xml_char`]) already rejects those
/// before this function is ever reached, the same "reject before writing
/// anything" division of labor [`crate::edit::set_run_text_and_reserialize`]
/// already establishes between its own up-front check and [`emit_run`]'s
/// escape-only leaf.
#[allow(clippy::too_many_arguments)]
pub(crate) fn synthesize_new_shape_xml(
    cnvpr_id: u32,
    name: &str,
    is_text_box: bool,
    prst: &str,
    off: (i64, i64),
    ext: (i64, i64),
    text: Option<&str>,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(192 + name.len() + text.map_or(0, str::len));

    out.extend_from_slice(b"<p:sp><p:nvSpPr><p:cNvPr");
    push_attr(&mut out, b"id", cnvpr_id.to_string().as_bytes());
    push_attr(&mut out, b"name", escape_attr_value(name).as_bytes());
    out.extend_from_slice(b"/><p:cNvSpPr");
    if is_text_box {
        push_attr(&mut out, b"txBox", b"1");
    }
    out.extend_from_slice(b"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off");
    push_attr(&mut out, b"x", off.0.to_string().as_bytes());
    push_attr(&mut out, b"y", off.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:ext");
    push_attr(&mut out, b"cx", ext.0.to_string().as_bytes());
    push_attr(&mut out, b"cy", ext.1.to_string().as_bytes());
    out.extend_from_slice(b"/></a:xfrm><a:prstGeom");
    push_attr(&mut out, b"prst", prst.as_bytes());
    out.extend_from_slice(b"><a:avLst/></a:prstGeom></p:spPr>");

    if let Some(text) = text {
        out.extend_from_slice(b"<p:txBody><a:bodyPr/><a:p><a:r><a:t>");
        out.extend_from_slice(escape_text(text).as_bytes());
        out.extend_from_slice(b"</a:t></a:r></a:p></p:txBody>");
    }

    out.extend_from_slice(b"</p:sp>");
    out
}

/// `p:spTree` (append path): every existing top-level shape, wrapped
/// verbatim in original document order, PLUS `new_shape_bytes` appended
/// as one more [`RawTypedChild`] at the very end with `ordinal: None`
/// ("new children never attract anchors" -- [`xenon_xml::emit::TypedChild::ordinal`]'s
/// own doc comment), so [`emit_children`]'s own anchor merge places it
/// strictly after every existing typed child AND every `AtEnd`/tail-bucket
/// unknown bag entry ([`emit_children`]'s own doc comment, flush order
/// rule 3) -- the new shape becomes the tree's new LAST child, full stop.
///
/// **Infallible**, unlike [`emit_sp_tree`]: appending never needs to
/// "find" an existing target, so there is no `Option`-failure case here at
/// all (this module's own top-of-file doc comment already establishes the
/// fuller reasoning for the whole append path).
fn emit_sp_tree_with_appended_shape(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    new_shape_bytes: Vec<u8>,
) -> Vec<u8> {
    let mut items: Vec<RawTypedChild> = shape_tree
        .shapes
        .iter()
        .map(|node| raw_typed(tree, node.at()))
        .collect();
    items.push(RawTypedChild {
        ordinal: None,
        bytes: new_shape_bytes,
    });
    wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    )
}

/// The append path's own top-level entry point -- the sibling of
/// [`emit_edited_part`] this module's own top-of-file doc comment and
/// [`crate::edit::add_shape_and_reserialize`]'s own doc comment both
/// promise: the SAME 3-level wrap-up (`p:spTree` -> `p:cSld` -> the root
/// `p:sld` element) [`emit_edited_part`] already performs, calling
/// [`emit_sp_tree_with_appended_shape`] at the bottom instead of
/// [`emit_sp_tree`] -- see that function's own doc comment for why
/// appending needs no `shape_id`/`Option`-failure case at any level.
///
/// **Infallible**: every level of this wrap-up is now a plain
/// [`wrap_element`]/[`merged_content`] call over data
/// [`crate::lift::lift_part`] already produced successfully (the caller
/// only ever reaches this function after `lift_part` returned `Some`) --
/// there is nothing left that could fail to resolve, unlike a splice into
/// an ALREADY-EXISTING target somewhere inside the tree
/// ([`emit_edited_part`]'s own `Option` return, by contrast, is there
/// purely to cover exactly that "target didn't resolve" case, which
/// cannot arise here).
///
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, same as [`emit_edited_part`]'s own contract -- a mismatched
/// pair would produce bytes that don't actually correspond to `tree`'s
/// spans, exactly the same caller invariant [`emit_edited_part`]'s own
/// doc comment already states.
pub fn emit_part_with_appended_shape(
    tree: &RawTree,
    lifted: &LiftedPart,
    new_shape_bytes: Vec<u8>,
) -> Vec<u8> {
    let sp_tree_bytes = emit_sp_tree_with_appended_shape(tree, &lifted.tree, new_shape_bytes);
    let csld_items = vec![RawTypedChild {
        ordinal: Some(lifted.tree.at.ordinal),
        bytes: sp_tree_bytes,
    }];
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Same prolog/epilog XML-declaration preservation as
    // emit_edited_part's own tail -- see that function's own doc comment
    // for the full SPEC-03 IO-REQ-7 citation; applied identically here,
    // not re-derived.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    out
}
