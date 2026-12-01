//! The shape-line splice: `a:ln` and everything in it.

use super::edits_shape::{LnFillEdit, LnWrite};
use super::fill::{
    element_local_name, line_cap_str, render_line_end_xml, render_line_join_xml,
    render_prst_dash_xml, render_solid_fill_bytes, sp_pr_children,
};
use super::raw::{raw_bytes, wrap_element};
use super::text::{original_run_props_content, push_attr, wrap_run_props};
use crate::tree::LnProps;
use xenon_xml::rawtree::{RawKind, RawTree};

/// Rebuild `a:ln`'s own START-TAG bytes around a mutated `@w` — the `a:ln`
/// counterpart of `build_xfrm_start_tag` (`rot`/`flipH`/`flipV`),
/// narrowed to `a:ln`'s own one write-relevant attribute
/// ([`crate::edit::ShapeLineEdit::width_emu`]); `@cap`/`@cmpd`/`@algn`
/// (this primitive's remaining, out-of-v1-scope `CT_LineProperties`
/// attributes) pass through unchanged, in their original position, from
/// the source element's own original attrs — same "double-quoted, not
/// necessarily the source's own quoting" honest limitation
/// `build_run_props_start_tag`'s own doc comment already states. Always
/// produces a tag ending in a bare `>` (never self-closing `/>`) — same
/// contract as `build_run_props_start_tag`/`build_xfrm_start_tag`,
/// for the same reason (this function is only ever reached by [`emit_ln`]
/// when `content` is not provably empty — see that function's own call
/// site).
fn build_ln_start_tag(tree: &RawTree, elem_node: usize, write: &LnWrite) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (same defensive posture as `wrap_element`'s own
        // branch), but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };

    // The same table shape [`build_body_pr_start_tag`] uses, and with the
    // same guard, for the same reason: this table is built from the EDIT,
    // not from a fully-lifted struct, so a `None` entry means "not this
    // edit's business" rather than "absent from the document". Matching
    // on position alone would mark such an attribute seen and write
    // nothing -- a cap edit would silently delete the width it was not
    // asked about.
    let table: [(&[u8], Option<Vec<u8>>); 2] = [
        (b"w", write.w_emu.map(|v| v.to_string().into_bytes())),
        (
            b"cap",
            write.cap.map(|v| line_cap_str(v).as_bytes().to_vec()),
        ),
    ];

    let mut seen = [false; 2];
    let mut out = Vec::with_capacity(48);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        match table.iter().position(|(n, _)| *n == attr.name.as_slice()) {
            Some(idx) if table[idx].1.is_some() => {
                seen[idx] = true;
                if let Some(value) = &table[idx].1 {
                    push_attr(&mut out, table[idx].0, value);
                }
            }
            _ => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    for (idx, (attr_name, value)) in table.iter().enumerate() {
        if !seen[idx] {
            if let Some(value) = value {
                push_attr(&mut out, attr_name, value);
            }
        }
    }
    out.push(b'>');
    out
}

/// `a:ln`'s content, rebuilt in ECMA's own sequence.
///
/// **Why this slot rebuilds where every other one merges.** The
/// ordinal-anchored merge [`emit_children`](xenon_xml::emit::emit_children) performs cannot REPLACE a
/// bag entry -- every entry it is handed is emitted -- and `a:prstDash`,
/// the join choice and the two line ends all live in
/// [`LnProps::unknown`] (they are not lifted; see that struct's own doc
/// comment). Writing one therefore means removing what was there, which
/// the merge has no vocabulary for.
///
/// Rebuilding is safe HERE and would not be elsewhere, which is the
/// point worth stating rather than assuming: `CT_LineProperties`' content
/// model is short, closed and a fixed `xsd:sequence` -- the fill choice,
/// the dash choice, the join choice, `a:headEnd`, `a:tailEnd`,
/// `a:extLst`, in that order and no other. So "recognize each child by
/// its own name, substitute the ones this edit writes, re-emit in schema
/// order" cannot lose a child and cannot invent an order the schema
/// forbids. Against an open-ended content model it could do both, which
/// is why `p:spPr` one level up still goes the long way round.
///
/// Anything unrecognized (an `a:extLst`, or a child a future ECMA
/// revision adds) is replayed verbatim after the five known slots, in
/// its own recorded order.
fn rebuild_ln_content(
    tree: &RawTree,
    ln: &LnProps,
    write: &LnWrite,
    fill_edit: LnFillEdit,
) -> Vec<u8> {
    let mut dash: Option<Vec<u8>> = None;
    let mut join: Option<Vec<u8>> = None;
    let mut head: Option<Vec<u8>> = None;
    let mut tail: Option<Vec<u8>> = None;
    let mut rest: Vec<&[u8]> = Vec::new();
    for entry in ln.unknown.entries() {
        match element_local_name(&entry.bytes) {
            // `a:custDash` shares the dash CHOICE slot with
            // `a:prstDash`, so writing a preset replaces a custom one
            // -- which is what a caller asking for a named dash means,
            // and what leaving both in place would make schema-invalid.
            Some(b"prstDash" | b"custDash") => dash = Some(entry.bytes.clone()),
            Some(b"round" | b"bevel" | b"miter") => join = Some(entry.bytes.clone()),
            Some(b"headEnd") => head = Some(entry.bytes.clone()),
            Some(b"tailEnd") => tail = Some(entry.bytes.clone()),
            _ => rest.push(&entry.bytes),
        }
    }

    if let Some(kind) = write.dash {
        dash = Some(render_prst_dash_xml(kind));
    }
    if let Some(kind) = write.join {
        join = Some(render_line_join_xml(kind));
    }
    if let Some(end) = write.head_end {
        head = Some(render_line_end_xml("a:headEnd", end));
    }
    if let Some(end) = write.tail_end {
        tail = Some(render_line_end_xml("a:tailEnd", end));
    }

    let original_fill = || ln.fill.as_ref().map(|f| raw_bytes(tree, f.at.node));
    let fill = match fill_edit {
        LnFillEdit::Inserted | LnFillEdit::Replaced { .. } => match write.rgb_hex {
            Some(hex) => Some(render_solid_fill_bytes(hex)),
            // A mismatched `(fill_edit, write)` pair -- a caller-invariant
            // violation. Keeping whatever was there degrades (REL-REQ-5)
            // rather than silently dropping the line's colour, which is
            // the worse of the two failures.
            None => original_fill(),
        },
        LnFillEdit::Untouched => original_fill(),
    };

    let mut out = Vec::with_capacity(96);
    for part in [fill, dash, join, head, tail].into_iter().flatten() {
        out.extend_from_slice(&part);
    }
    for bytes in rest {
        out.extend_from_slice(bytes);
    }
    out
}

/// An already-existing `a:ln` ([`crate::lift::scan_sp_pr_fill_and_ln`]'s
/// own second return value is `Some`, per [`emit_sp_pr_ln`]'s own call
/// site) — mirrors `emit_run_props`'s own shape one
/// level down: content (the nested fill child, [`LnFillEdit`]'s own three
/// cases) and the start tag (around `@w`, only rebuilt when `w_touched`)
/// are each independently rebuilt-or-reused-verbatim.
///
/// [`LnFillEdit::Untouched`]: reuses `a:ln`'s own original CONTENT bytes
/// verbatim via [`original_run_props_content`] — despite its name, that
/// function's own logic is generic over any already-existing element (its
/// own doc comment already states this; [`emit_xfrm`](super::xfrm::emit_xfrm) reuses it the same
/// way) — a width-only edit never needs to touch `a:ln`'s own fill child
/// or any of its other unmodeled children (dash/join/headEnd/tailEnd/
/// extLst) at all.
///
/// [`LnFillEdit::Inserted`]/[`LnFillEdit::Replaced`]: `write.rgb_hex` is
/// required — `None` here means this was called against a mismatched
/// `(fill_edit, write)` pair, a caller-invariant violation, degraded
/// rather than panicked (REL-REQ-5), the same posture `emit_run_props`'s
/// own `ColorEdit` branch already takes for `props.color`. The freshly
/// rendered `a:solidFill` is merged against `a:ln`'s own bag exactly the
/// same [`merged_content`](super::raw::merged_content) shape [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill)'s own `Replaced`
/// branch uses one level up — safe here unconditionally (both
/// `Inserted`/`Replaced`), unlike `p:spPr`'s own fill slot, because
/// `a:ln`'s own fill choice has no "content that can legitimately precede
/// it" the way `p:spPr`'s fill slot has geometry: `EG_LineFillProperties`
/// is always `a:ln`'s own FIRST content, so a fresh insert is exactly the
/// same "prepend, then replay everything else verbatim" shape
/// [`emit_sp_pr`](super::xfrm::emit_sp_pr)'s own doc comment establishes for `a:xfrm` — no
/// `emit_sp_pr_fill`-style before/after split is needed at this level.
fn emit_ln(
    tree: &RawTree,
    ln: &LnProps,
    write: LnWrite,
    w_touched: bool,
    fill_edit: LnFillEdit,
) -> Option<Vec<u8>> {
    // Any edit that writes a CHILD rebuilds; an attribute-only one
    // (`@w`, `@cap`) still reuses `a:ln`'s content byte for byte.
    //
    // **The fill edit goes through the rebuild too, and that is a FIX,
    // not symmetry for its own sake.** This function used to splice a
    // fresh `a:solidFill` in through `merged_content` with no ordinal,
    // on the stated reasoning that `EG_LineFillProperties` is always
    // `a:ln`'s first content so an un-ordinalled typed child would
    // naturally lead. That is not what the merge does. With no typed
    // child to anchor against, every bag entry projects to `AtStart` or
    // past the end, and `emit_children` flushes the start group BEFORE
    // the typed items -- so setting a colour on an `a:ln` that already
    // had, say, an `a:prstDash` produced
    // `<a:ln><a:prstDash/><a:solidFill/></a:ln>`: the fill after the
    // dash, which `CT_LineProperties`' sequence forbids and PowerPoint
    // refuses to open. Nothing had ever written a dash before this
    // batch, so no existing deck could reach it; the moment one op
    // could, `line_style_lands_in_schema_order` caught it.
    let content = if write.touches_children() || !matches!(fill_edit, LnFillEdit::Untouched) {
        rebuild_ln_content(tree, ln, &write, fill_edit)
    } else {
        original_run_props_content(tree, ln.at.node)
    };
    if w_touched || write.cap.is_some() {
        let start_tag = build_ln_start_tag(tree, ln.at.node, &write);
        Some(wrap_run_props(tree, ln.at.node, &start_tag, &content))
    } else {
        Some(wrap_element(tree, ln.at.node, &content))
    }
}

/// A brand-new `a:ln`, synthesized from scratch
/// ([`crate::lift::scan_sp_pr_fill_and_ln`]'s own second return value is
/// `None`, per [`emit_sp_pr_ln`]'s own call site) — [`emit_sp_pr_ln`]'s
/// own fresh-insert counterpart of [`emit_ln`]'s "already existed"
/// rebuild, reached only after that function's own caller has already
/// replayed every one of `p:spPr`'s OTHER children verbatim, in their own
/// original relative position (see [`emit_sp_pr_ln`]'s own doc comment for
/// why appending at the very end is exact).
///
/// `w`, when [`w_touched`](LnFillEdit), is written explicitly (`@w="..."`);
/// a caller inserting a fresh `a:ln` with `width_emu: None` (only setting
/// `rgb_hex`) omits `@w` entirely — ECMA's own default line width applies,
/// not a fabricated one — the same "omit at the format's own default,
/// don't fabricate a value the caller never asked for" posture
/// [`emit_xfrm`](super::xfrm::emit_xfrm)'s own fresh-insert branch already takes for an untouched
/// `rot`/`flipH`/`flipV`.
///
/// [`LnFillEdit::Untouched`] here means something genuinely different from
/// [`emit_ln`]'s own same-named case: there is no ORIGINAL content to
/// reuse (`a:ln` never existed), so a caller who only set `width_emu`
/// against an absent `a:ln` gets a bare `<a:ln w="..."/>` with no fill
/// child at all — not an error, and not a fabricated color the caller
/// never asked for.
fn emit_fresh_ln(write: LnWrite, w_touched: bool, fill_edit: LnFillEdit) -> Option<Vec<u8>> {
    let mut content: Vec<u8> = match fill_edit {
        LnFillEdit::Untouched => Vec::new(),
        LnFillEdit::Inserted => render_solid_fill_bytes(write.rgb_hex?),
        // Replaced only makes sense against an EXISTING a:ln's own fill
        // child -- unreachable against a freshly-synthesized one (no prior
        // ordinal could ever have been captured), a caller-invariant
        // violation, degraded rather than panicked (REL-REQ-5).
        LnFillEdit::Replaced { .. } => return None,
    };
    // ECMA's own sequence, same order `rebuild_ln_content` imposes on an
    // existing `a:ln` -- here there is nothing to classify, so the four
    // slots simply append after the fill.
    if let Some(kind) = write.dash {
        content.extend_from_slice(&render_prst_dash_xml(kind));
    }
    if let Some(kind) = write.join {
        content.extend_from_slice(&render_line_join_xml(kind));
    }
    if let Some(end) = write.head_end {
        content.extend_from_slice(&render_line_end_xml("a:headEnd", end));
    }
    if let Some(end) = write.tail_end {
        content.extend_from_slice(&render_line_end_xml("a:tailEnd", end));
    }
    let mut out = Vec::with_capacity(content.len() + 32);
    out.extend_from_slice(b"<a:ln");
    if w_touched {
        push_attr(&mut out, b"w", write.w_emu?.to_string().as_bytes());
    }
    if let Some(cap) = write.cap {
        push_attr(&mut out, b"cap", line_cap_str(cap).as_bytes());
    }
    if content.is_empty() {
        out.extend_from_slice(b"/>");
    } else {
        out.push(b'>');
        out.extend_from_slice(&content);
        out.extend_from_slice(b"</a:ln>");
    }
    Some(out)
}

/// `p:spPr`'s own `a:ln` child ([`EditKind::ShapeLine`](super::edit_kind::EditKind::ShapeLine)) — the line-level
/// counterpart of [`emit_sp_pr`](super::xfrm::emit_sp_pr)'s own `a:xfrm` splice and
/// [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill)'s own fill splice, the THIRD and last
/// `CT_ShapeProperties` slot this crate's write primitives reach (ECMA's
/// own sequence: `xfrm?, geometry?, fill?, ln?, effects?, …` — `a:ln` is
/// this crate's own last typed `p:spPr` slot, though not ECMA's own last
/// possible child; see this function's own doc comment below for what
/// that means for a fresh insert). **Bypasses `p:spPr`'s own typed/bag
/// partition entirely**, walking [`sp_pr_children`] directly, for the
/// identical reason [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill)'s own doc comment gives in full —
/// this function's own short version: typing `a:ln` permanently on
/// [`SpPr`](crate::tree::SpPr) would silently blind `xenon_core::theme`'s own already-shipped
/// direct-stroke-color/-width/-style resolvers, which scan
/// [`SpPr::unknown`](crate::tree::SpPr::unknown) for it independently of this crate's write
/// primitives.
///
/// [`crate::lift::scan_sp_pr_fill_and_ln`]'s own second return value says
/// whether `a:ln` already exists (and, if so, its own current `w_emu`/
/// nested-fill state, needed to build [`LnFillEdit`] correctly — see the
/// call site in `emit_shape`) — [`emit_ln`] rebuilds it in place
/// unchanged; [`emit_fresh_ln`] synthesizes a brand-new one when it does
/// not. Either way, the resulting bytes replace `a:ln`'s own original span
/// (already-existing case) or are appended once, verbatim, at the very
/// end of `p:spPr`'s own children (fresh-insert case) — every other
/// child, [`sp_pr_children`]'s own full raw list, is otherwise reproduced
/// exactly in its own original relative position, precisely mirroring
/// [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill)'s own walk one slot over.
///
/// **Known limitation, stated honestly (the same class of gap
/// [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill)'s own doc comment already flags):** ECMA's own
/// sequence does not end at `a:ln` — `EG_EffectProperties`/`a:scene3d`/
/// `a:sp3d`/`a:extLst` schema-follow it. When `a:ln` is being freshly
/// inserted and any such unmodeled content is ALSO already present on
/// `p:spPr`, appending the fresh `a:ln` at the very end places it AFTER
/// that content instead of before — schema-backwards. Out of scope to
/// close in this slice for the identical reason
/// [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill)'s own doc comment already gives; every test this
/// function ships avoids exercising that specific combination.
pub(super) fn emit_sp_pr_ln(
    tree: &RawTree,
    sp_pr_node: usize,
    write: LnWrite,
    w_touched: bool,
) -> Option<Vec<u8>> {
    let (_, existing_ln) = crate::lift::scan_sp_pr_fill_and_ln(tree, sp_pr_node);
    let ln_bytes = match &existing_ln {
        Some(ln) => {
            let fill_edit = match write.rgb_hex {
                None => LnFillEdit::Untouched,
                Some(_) => match &ln.fill {
                    None => LnFillEdit::Inserted,
                    Some(f) => LnFillEdit::Replaced {
                        ordinal: f.at.ordinal,
                    },
                },
            };
            emit_ln(tree, ln, write, w_touched, fill_edit)?
        }
        None => {
            let fill_edit = if write.rgb_hex.is_some() {
                LnFillEdit::Inserted
            } else {
                LnFillEdit::Untouched
            };
            emit_fresh_ln(write, w_touched, fill_edit)?
        }
    };

    let replace_node = existing_ln.as_ref().map(|l| l.at.node);
    let mut out = Vec::with_capacity(ln_bytes.len() + 128);
    let mut placed = false;
    for &child in sp_pr_children(tree, sp_pr_node) {
        if Some(child) == replace_node {
            out.extend_from_slice(&ln_bytes);
            placed = true;
            continue;
        }
        out.extend_from_slice(&raw_bytes(tree, child));
    }
    if !placed {
        out.extend_from_slice(&ln_bytes);
    }
    Some(wrap_element(tree, sp_pr_node, &out))
}
