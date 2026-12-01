//! What the loss detector reports: the side a change is on, the target
//! an op named, the kind of each difference, and the summary.

use crate::object_id::ObjectId;
use xenon_opc::container::ContainerError;
use xenon_xml::rawtree::XmlError;

/// Package-level pseudo-part name used for [`DeltaKind::MemberOrderChanged`]
/// rows, which concern the whole member sequence rather than any one part.
pub(super) const PACKAGE_LEVEL: &str = "<package>";

/// Which side of a before/after comparison a [`LossDetectError`] concerns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The pre-edit (input) bytes.
    Before,
    /// The post-edit (output) bytes — IO-A4 step 1's own "must succeed,
    /// else `InvalidOutput`, release blocker" side.
    After,
}

impl core::fmt::Display for Side {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Side::Before => write!(f, "before"),
            Side::After => write!(f, "after"),
        }
    }
}

/// Failures from [`detect_losses`](super::detect::detect_losses) itself — distinct from every other
/// `*Error` enum in this crate (own small catalog, not the frozen SPEC-07
/// 16-code catalog — this function sits outside it, the same posture
/// [`crate::edit::EditError`]'s own doc comment already states for its own
/// catalog).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LossDetectError {
    /// The container layer refused one side's bytes or a member's data.
    Container {
        /// Which side's bytes failed to read.
        side: Side,
        /// The underlying container error.
        error: ContainerError,
    },
    /// `touched_part` has no matching member (by normalized part name) in
    /// one side's own inventory — a caller precondition violation (the
    /// touched part is asserted by the caller, not discovered), reported
    /// rather than silently treated as "no delta" or panicked (REL-REQ-5).
    PartNotFound {
        /// Which side is missing the part.
        side: Side,
        /// The part name that was looked up.
        name: String,
    },
    /// The named part's bytes did not parse as XML on one side.
    Xml {
        /// Which side failed to parse.
        side: Side,
        /// The part name being parsed.
        part: String,
        /// The underlying XML error.
        error: XmlError,
    },
    /// `target` was `Some(..)` but [`resolve_target_path`](super::target::resolve_target_path) could not find
    /// that shape (by `cNvPr@id` re-derivation against `touched_part`) in
    /// the BEFORE tree, or — for [`EditTarget::Paragraph`]/
    /// [`EditTarget::Run`] — could not find the given
    /// `paragraph_index`(`/run_index`) within it, or — for
    /// [`EditTarget::Part`] — could not find `p:cSld` itself in the BEFORE
    /// tree (`shape_id: None` in that one case; every real shape-bearing
    /// part has one, so this is not reachable against a genuinely
    /// shape-bearing part, but stated rather than assumed — REL-REQ-5).
    /// Target identity is always resolved against the BEFORE bytes only
    /// (SPEC-01 identity is stable for the engine lifetime; every op in
    /// this crate's own current surface mutates WITHIN one existing
    /// run/shape/part, never inserts/removes a sibling shape/paragraph/run
    /// ahead of it, so the same breadcrumb path is valid on the AFTER side
    /// too — see the module doc comment's "Path anchoring" section).
    TargetNotFound {
        /// The shape identity that could not be resolved, or `None` for
        /// [`EditTarget::Part`]'s own shape-less failure case.
        shape_id: Option<ObjectId>,
    },
}

impl core::fmt::Display for LossDetectError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            LossDetectError::Container { side, error } => write!(f, "{side} bytes: {error}"),
            LossDetectError::PartNotFound { side, name } => {
                write!(f, "{side} bytes: no such part: {name}")
            }
            LossDetectError::Xml { side, part, error } => {
                write!(f, "{side} bytes: part {part}: {error}")
            }
            LossDetectError::TargetNotFound {
                shape_id: Some(shape_id),
            } => write!(
                f,
                "edit target not found in before-bytes: shape_id={}",
                shape_id.to_hex()
            ),
            LossDetectError::TargetNotFound { shape_id: None } => write!(
                f,
                "edit target not found in before-bytes: part-level target (p:cSld)"
            ),
        }
    }
}

impl std::error::Error for LossDetectError {}

/// Where in `touched_part`'s own shape tree an edit's own delta contracts
/// are anchored — mirrors the exact `(shape_id, paragraph_index,
/// run_index)` / `shape_id`-alone identity space
/// [`crate::edit`]'s own four entry points already use. See the module
/// doc comment's "Deliberate deviations" section for why [`detect_losses`](super::detect::detect_losses)
/// needs this at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTarget {
    /// A run-level edit ([`EditOpKind::RunColorSet`](super::op_kind::EditOpKind::RunColorSet) through
    /// [`EditOpKind::RunTextSet`](super::op_kind::EditOpKind::RunTextSet)), identified the same way
    /// `crate::edit::find_run_mut` locates it.
    Run {
        /// The owning shape's identity.
        shape_id: ObjectId,
        /// The target paragraph's index within the shape's `p:txBody`
        /// (among `a:p` children only).
        paragraph_index: u32,
        /// The target run's index within that paragraph (among
        /// `a:r`/`a:br`/`a:fld` children together, document order).
        run_index: u32,
    },
    /// A paragraph-level edit ([`EditOpKind::ParagraphAlignSet`](super::op_kind::EditOpKind::ParagraphAlignSet)),
    /// identified the same `(shape_id, paragraph_index)` way
    /// [`crate::edit::set_paragraph_alignment_and_reserialize`] itself
    /// resolves it (that function indexes `body.paragraphs` directly, the
    /// lifted counterpart of the `a:p`-children-of-`p:txBody` walk
    /// [`find_paragraph_in_shape`](super::target::find_paragraph_in_shape) does here).
    ///
    /// A separate variant rather than reusing [`EditTarget::Run`] with a
    /// throwaway `run_index`: a paragraph-level op's deltas anchor at the
    /// `a:p` element itself (`a:p/a:pPr@algn`), one level ABOVE any run, so
    /// resolving to a run's path would put every contract formula one
    /// segment too deep and silently match nothing.
    Paragraph {
        /// The owning shape's identity.
        shape_id: ObjectId,
        /// The target paragraph's index within the shape's `p:txBody`
        /// (among `a:p` children only) — the same index space
        /// [`EditTarget::Run::paragraph_index`] uses.
        paragraph_index: u32,
    },
    /// A shape-level edit ([`EditOpKind::ShapeOffsetSet`](super::op_kind::EditOpKind::ShapeOffsetSet) through
    /// [`EditOpKind::ShapeShadowSet`](super::op_kind::EditOpKind::ShapeShadowSet), excluding
    /// [`EditOpKind::ParagraphAlignSet`](super::op_kind::EditOpKind::ParagraphAlignSet)), identified the same way
    /// `crate::edit::find_shape_mut` locates it.
    Shape {
        /// The target shape's identity.
        shape_id: ObjectId,
    },
    /// A whole-part edit with no shape/paragraph/run identity at all --
    /// [`EditOpKind::SlideBackgroundSet`](super::op_kind::EditOpKind::SlideBackgroundSet)'s own target,
    /// `p:cSld/p:bg` (ECMA `CT_Background`), a SIBLING of `p:spTree` rather
    /// than anything reachable through a shape ([`crate::edit::
    /// set_slide_background_and_reserialize`]'s own doc comment: "the first
    /// entry point in this module for which that is true"). The FIRST
    /// [`EditTarget`] variant with no `shape_id` at all -- see
    /// [`EditTarget::shape_id`]'s own doc comment for how that ripples into
    /// this method's return type, and [`resolve_target_path`](super::target::resolve_target_path)'s own doc
    /// comment for how it resolves (`p:cSld`'s own path directly, never
    /// [`find_shape_node`](super::target::find_shape_node)). Reused, unchanged, as [`EditOpKind::
    /// ShapeInserted`]/[`EditOpKind::TitlePlaceholderInserted`](super::op_kind::EditOpKind::TitlePlaceholderInserted)'s own
    /// target too -- `p:spTree` is `p:cSld`'s OTHER required-cardinality-one
    /// child, so the identical `p:cSld` resolution already built for `p:bg`
    /// serves both without a new [`EditTarget`] case.
    Part,
}

impl EditTarget {
    /// The target shape's own identity, for the three variants that
    /// address one -- `None` for [`EditTarget::Part`], which addresses no
    /// shape at all (REL-REQ-5: no fabricated `ObjectId` standing in for
    /// "there is no shape here"). Every EXISTING caller of this method
    /// (every `*_target` helper and every direct `target.shape_id()` call
    /// in `crates/xenon-model/tests/loss.rs`) only ever constructs
    /// [`EditTarget::Run`]/[`EditTarget::Paragraph`]/[`EditTarget::Shape`],
    /// so this is `Some` in every case any pre-existing call site actually
    /// reaches -- the `Option` only bites new [`EditTarget::Part`] callers.
    #[must_use]
    pub fn shape_id(&self) -> Option<ObjectId> {
        match self {
            EditTarget::Run { shape_id, .. }
            | EditTarget::Paragraph { shape_id, .. }
            | EditTarget::Shape { shape_id } => Some(*shape_id),
            EditTarget::Part => None,
        }
    }
}

/// One structural delta's own category — the STRUCTURAL vocabulary App K
/// B.20's own recipe describes ("element counts, attr sets, text hashes"),
/// not a byte-diff (see the module doc comment's own citation of B.20's
/// "the inventory is structural... not byte-diff" property).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeltaKind {
    /// A whole part exists in the after-bytes with no before-bytes
    /// counterpart (by raw ZIP member name).
    PartAdded,
    /// A whole part exists in the before-bytes with no after-bytes
    /// counterpart.
    PartDropped,
    /// A part present on both sides (other than `touched_part`) differs --
    /// method, CRC32, or raw compressed bytes (IO-REQ-7's own clean-part
    /// guarantee; see the module doc comment).
    PartContentChanged,
    /// The parts common to both sides keep the same NAME SET but a
    /// different relative ORDER (IO-INV-5/IO-REQ-9: member order is
    /// preserved, clean or dirty). Anchored at [`PACKAGE_LEVEL`], not any
    /// one part.
    MemberOrderChanged,
    /// An element with this tag appears in the after-tree with no
    /// before-tree counterpart at this position (anchored at the PARENT's
    /// own path).
    ElementInserted {
        /// The inserted element's own tag name.
        tag: String,
    },
    /// An element with this tag appears in the before-tree with no
    /// after-tree counterpart at this position (anchored at the PARENT's
    /// own path).
    ElementRemoved {
        /// The removed element's own tag name.
        tag: String,
    },
    /// An attribute present after but not before (anchored at the OWNING
    /// element's own path).
    AttributeAdded {
        /// The attribute's own name.
        attr: String,
        /// Its value in the after-tree (raw, still XML-escaped).
        value: String,
    },
    /// An attribute present before but not after (anchored at the OWNING
    /// element's own path).
    AttributeRemoved {
        /// The attribute's own name.
        attr: String,
        /// Its value in the before-tree (raw, still XML-escaped).
        value: String,
    },
    /// An attribute present on both sides with a different value (anchored
    /// at the OWNING element's own path).
    AttributeChanged {
        /// The attribute's own name.
        attr: String,
        /// Its value before (raw, still XML-escaped).
        before: String,
        /// Its value after (raw, still XML-escaped).
        after: String,
    },
    /// A matched element's own inner content differs (anchored at that
    /// element's own path) — see the module doc comment's "Text-content
    /// comparison" section for why this is a span-based byte compare, not
    /// a child-node alignment.
    TextChanged {
        /// Raw inner content before (still XML-escaped).
        before: String,
        /// Raw inner content after (still XML-escaped).
        after: String,
    },
    /// A non-element node (comment/PI/CDATA/declaration, or the
    /// whole-document root itself when the two roots' own tag names
    /// differ) was inserted, removed, or changed. Collapsed into one
    /// coarse bucket — no [`EditOpKind`](super::op_kind::EditOpKind) contract in this module's own
    /// current op surface ever needs finer granularity here, stated
    /// honestly as a scope simplification rather than silently
    /// mis-categorized as one of the richer kinds above.
    NonElementNodeChanged,
}

/// One structural delta, fully classified and located — the unit both
/// [`LossSummary::explained`] and [`LossSummary::unexplained`] are made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LossRow {
    /// The part this delta concerns (normalized name, e.g.
    /// `/ppt/slides/slide1.xml`), or [`PACKAGE_LEVEL`] for a
    /// whole-package-level finding.
    pub part: String,
    /// A `/`-joined structural breadcrumb locating the delta within the
    /// part's own XML tree (empty for package/part-level rows that are not
    /// XML-structural at all — [`DeltaKind::PartAdded`]/`PartDropped`/
    /// `PartContentChanged`/`MemberOrderChanged`). See the module doc
    /// comment's "Path anchoring" section for the exact `tag#k` scheme.
    pub path: String,
    /// What kind of structural change this is.
    pub kind: DeltaKind,
}

impl core::fmt::Display for LossRow {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.path.is_empty() {
            write!(f, "{}: {:?}", self.part, self.kind)
        } else {
            write!(f, "{}: {} -- {:?}", self.part, self.path, self.kind)
        }
    }
}

/// SPEC-03 IO-A4 step 6's own output shape: every structural delta this
/// call found, sorted into whether some applied op's own contract covers
/// it.
#[derive(Debug, Clone, Default)]
pub struct LossSummary {
    /// Deltas a claimed [`EditOpKind`](super::op_kind::EditOpKind) contract accounts for.
    pub explained: Vec<LossRow>,
    /// Deltas no claimed op's contract accounts for — IO-A4 step 6's own
    /// release-blocking predicate: any non-empty `unexplained` is the
    /// zero-silent-loss failure this whole mechanism exists to catch.
    pub unexplained: Vec<LossRow>,
}

impl LossSummary {
    /// `true` iff [`Self::unexplained`] is empty.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.unexplained.is_empty()
    }
}
