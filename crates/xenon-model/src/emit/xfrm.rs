//! Emitting a shape's transform (`a:xfrm`) and its `p:spPr`.

use super::edits_shape::{XfrmAttrsEdit, XfrmChildEdit, XfrmEdit};
use super::raw::{merged_content, raw_typed, wrap_element};
use super::text::{push_attr, wrap_run_props};
use crate::tree::{SpPr, Xfrm};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::{RawKind, RawTree};

/// `a:xfrm` (the leaf, mirroring `emit_run_props`'s own shape): rebuild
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
/// attribute-level counterpart of `build_run_props_start_tag`) and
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
/// default" posture `build_run_props_start_tag` already takes for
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
pub(super) fn emit_xfrm(tree: &RawTree, xfrm: &Xfrm, xfrm_edit: XfrmEdit) -> Option<Vec<u8>> {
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
/// spelling `build_run_props_start_tag` already uses for `b`/`i`) lives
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
/// `build_run_props_start_tag`, reached only when [`XfrmAttrsEdit::touched_any`]
/// is true (see [`emit_xfrm`]'s own doc comment for why an untouched
/// `attrs` never reaches this function at all: the existing element is
/// reused byte-for-byte via [`wrap_element`] instead, cheaper and provably
/// no-op-equivalent).
///
/// Unlike `build_run_props_start_tag` — which can tell "write this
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
/// limitation `build_run_props_start_tag`'s own doc comment already
/// states. After that pass, any TOUCHED attribute not found among the
/// original attrs at all (a genuinely new attribute) is appended at the
/// end via [`push_xfrm_touched_attrs`].
///
/// Always produces a tag ending in a bare `>` (never self-closing `/>`) —
/// same contract as `build_run_props_start_tag`, for the same reason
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

/// `p:spPr` (mirrors `emit_run`'s own shape one level up): `a:xfrm`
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
pub(super) fn emit_sp_pr(tree: &RawTree, sp_pr: &SpPr, xfrm_edit: XfrmEdit) -> Option<Vec<u8>> {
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
