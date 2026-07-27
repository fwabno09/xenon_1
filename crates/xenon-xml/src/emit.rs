//! `emit_children`: the dirty-part writer's two-stream anchor merge.
//!
//! App K B.5 (normative): dirty parts re-emit in full from the model plus
//! the part's `UnknownBag`, "unknown children re-inserted at their recorded
//! sibling positions, raw bytes verbatim"; the merge is "a zip over two
//! ordered streams". App K B.47 (normative detail) fixes the anchor
//! vocabulary and the flush order; SPEC-03 IO-REQ-7 (amended v1.7) names
//! this function as the mechanism. SPEC-02 places it here in `xenon-xml` —
//! "shared by every part writer so fidelity rules live once".
//!
//! Anchor semantics (B.47): every unknown child records where it sat among
//! its parent's *typed* siblings at parse time — [`Anchor::AtStart`] (no
//! preceding typed sibling; B.5's "ordinal … or 0"), [`Anchor::AfterTyped`]
//! (immediately after the typed sibling with that recorded ordinal), or
//! [`Anchor::AtEnd`]. Recorded anchors are never rewritten by mutation
//! (B.47: "the model never rewrites recorded anchors"); deletions are
//! handled at emit time as a *projection* — see [`emit_children`].
//!
//! Unknown **attributes** are the companion rule (B.5/B.47: typed
//! attributes first, then unknown attributes in recorded order, per
//! element). That merge is a plain concatenation performed by the element
//! writer where the typed attribute tables live (xenon-model, W4) — it has
//! no anchor machinery and is not this module's concern.

/// Where an unknown child re-inserts among its parent's typed children
/// (App K B.47; B.5 "anchors record: (ordinal of preceding known sibling,
/// or 0)" — `AtStart` is the "or 0" case, `AfterTyped(k)` records the
/// preceding typed sibling's 0-based ordinal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// Before every typed child (no typed sibling preceded the entry).
    AtStart,
    /// Immediately after the typed sibling whose recorded parse-time
    /// ordinal (0-based, counted over typed siblings only) is given.
    AfterTyped(u32),
    /// After every typed child, including any appended by mutation.
    AtEnd,
}

/// One preserved-unknown child: its recorded anchor and its raw source
/// bytes, verbatim (never normalized, never re-escaped — IO-REQ-25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownChild {
    /// Recorded insertion anchor (never rewritten after capture).
    pub anchor: Anchor,
    /// The child's exact source bytes (a `RawTree` span, materialized).
    pub bytes: Vec<u8>,
}

/// A parent's unknown children in recorded (document) order — the raw
/// stream of the B.5 two-stream merge (`UnknownBag{raw_bytes,
/// insert_anchor}` in SPEC-03's notation).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnknownBag {
    entries: Vec<UnknownChild>,
}

impl UnknownBag {
    /// An empty bag (the common case: fully modeled content).
    pub fn new() -> UnknownBag {
        UnknownBag::default()
    }

    /// Record one unknown child. Capture order is document order; the
    /// merge flushes same-anchor entries in exactly this order.
    pub fn push(&mut self, anchor: Anchor, bytes: Vec<u8>) {
        self.entries.push(UnknownChild { anchor, bytes });
    }

    /// The recorded entries, in recorded order.
    pub fn entries(&self) -> &[UnknownChild] {
        &self.entries
    }

    /// Number of recorded entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when nothing was recorded.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// A typed child as the merge sees it: its serialized identity and its
/// serialization (B.47: "the typed children in model order (the writer
/// knows their serialized identities)").
pub trait TypedChild {
    /// The child's recorded parse-time ordinal among its typed siblings
    /// (0-based, document order at capture), or `None` for children
    /// created by mutation — new children never attract anchors.
    fn ordinal(&self) -> Option<u32>;

    /// Serialize this child into `out`. B.5: "recurses, same rule" — an
    /// element child runs its own [`emit_children`] over its own typed
    /// children and bag inside this call.
    fn emit_into(&self, out: &mut Vec<u8>);
}

/// The trivial [`TypedChild`]: an identity plus verbatim bytes. This is
/// what the span-preserving writer hands the merge for children it
/// re-emits unchanged (their `RawTree` span bytes), and what the test
/// suites drive the merge with before xenon-model exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTypedChild {
    /// Recorded parse-time ordinal; `None` for mutation-created children.
    pub ordinal: Option<u32>,
    /// The serialized form, emitted verbatim.
    pub bytes: Vec<u8>,
}

impl TypedChild for RawTypedChild {
    fn ordinal(&self) -> Option<u32> {
        self.ordinal
    }
    fn emit_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.bytes);
    }
}

/// Projected flush point of one bag entry against the surviving typed
/// children (internal to the merge; degradation lives here and only here).
enum Slot {
    /// Start flush point (before typed child 0).
    Start,
    /// After the typed child at this *position* in the `typed` slice.
    After(usize),
    /// The AtEnd flush point (after every typed child).
    End,
    /// B.47's tail bucket: anchor beyond every surviving ordinal — flushes
    /// after the AtEnd entries.
    PastEnd,
}

/// Emit a parent's content region: typed children in model order, merged
/// with the unknown children at their recorded anchors (App K B.5
/// normative algorithm; B.47 detail; IO-REQ-7).
///
/// Flush order, exactly as B.47 states it:
/// 1. before typed child 0: `AtStart` entries, in recorded order;
/// 2. after emitting typed child with surviving ordinal `k`: entries
///    anchored `AfterTyped(k)`, in recorded order;
/// 3. after the last typed child: `AtEnd` entries in recorded order, then
///    entries whose anchor exceeds every surviving ordinal (recorded
///    order).
///
/// Anchor degradation is an emit-time projection (B.47: recorded anchors
/// are never rewritten): an entry anchored to a deleted sibling joins the
/// flush point of the nearest surviving predecessor — the start point when
/// no predecessor survives, the rule-3 tail bucket when its anchor exceeds
/// every surviving ordinal. Re-adding the deleted sibling therefore
/// restores the original positions (the B.47 property the suite pins).
/// Children with `ordinal() == None` (created by mutation) receive no
/// flush point.
///
/// Total and deterministic on any input: orphan anchors land in the tail
/// bucket; duplicate ordinals (a model-invariant violation upstream)
/// resolve to the first occurrence in model order. Output goes to an
/// in-memory buffer — dirty parts are assembled in memory under the
/// SPEC-03 ceilings, so the merge itself is infallible (IO-REQ-15 posture:
/// no panic path, no error path).
pub fn emit_children<T: TypedChild>(out: &mut Vec<u8>, typed: &[T], bag: &UnknownBag) {
    // Surviving identity table: (ordinal, position), sorted by ordinal,
    // first position winning duplicates. Binary search keeps projection
    // deterministic with no hashed structure anywhere near output order.
    let mut table: Vec<(u32, usize)> = typed
        .iter()
        .enumerate()
        .filter_map(|(pos, t)| t.ordinal().map(|o| (o, pos)))
        .collect();
    table.sort_by_key(|&(o, pos)| (o, pos));
    table.dedup_by_key(|&mut (o, _)| o);
    let max_ordinal = table.last().map(|&(o, _)| o);

    // Bag entry indices grouped by projected flush point, recorded order
    // preserved within each group.
    let mut start_flush: Vec<usize> = Vec::new();
    let mut after_flush: Vec<Vec<usize>> = vec![Vec::new(); typed.len()];
    let mut end_flush: Vec<usize> = Vec::new();
    let mut past_end_flush: Vec<usize> = Vec::new();
    for (i, entry) in bag.entries().iter().enumerate() {
        let slot = match entry.anchor {
            Anchor::AtStart => Slot::Start,
            Anchor::AtEnd => Slot::End,
            Anchor::AfterTyped(k) => match table.binary_search_by_key(&k, |&(o, _)| o) {
                // The anchor sibling survives: flush right after it.
                Ok(hit) => Slot::After(table[hit].1),
                // Deleted sibling: degrade (projection, B.47).
                Err(insert) => {
                    if max_ordinal.is_none_or(|m| k > m) {
                        Slot::PastEnd
                    } else if insert == 0 {
                        Slot::Start
                    } else {
                        Slot::After(table[insert - 1].1)
                    }
                }
            },
        };
        match slot {
            Slot::Start => start_flush.push(i),
            Slot::After(pos) => after_flush[pos].push(i),
            Slot::End => end_flush.push(i),
            Slot::PastEnd => past_end_flush.push(i),
        }
    }

    let flush = |out: &mut Vec<u8>, group: &[usize]| {
        for &i in group {
            out.extend_from_slice(&bag.entries()[i].bytes);
        }
    };

    flush(out, &start_flush);
    for (pos, child) in typed.iter().enumerate() {
        child.emit_into(out);
        flush(out, &after_flush[pos]);
    }
    flush(out, &end_flush);
    flush(out, &past_end_flush);
}
