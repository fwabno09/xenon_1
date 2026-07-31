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

use xenon_xml::emit::{emit_children, RawTypedChild, UnknownBag};
use xenon_xml::rawtree::{RawKind, RawTree, Span};

use crate::object_id::ObjectId;
use crate::tree::{
    ChildRef, ColorValue, LiftedPart, Paragraph, Run, RunProps, ShapeNode, ShapeTree, TextBody,
    UnderlineKind,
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

/// `a:r` / `a:br` / `a:fld`: `a:rPr` (recursed) plus `a:t` (verbatim, if
/// present), in original document order.
fn emit_run(tree: &RawTree, run: &Run, color_edit: ColorEdit) -> Option<Vec<u8>> {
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

/// `a:p`: `a:pPr` (verbatim, if present) plus every run, the target run
/// recursed and every other run verbatim, in original document order.
fn emit_paragraph(
    tree: &RawTree,
    para: &Paragraph,
    run_index: u32,
    color_edit: ColorEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(para.runs.len() + 1);
    if let Some(props) = &para.props {
        items.push(raw_typed(tree, props.at));
    }
    let mut found = false;
    for (idx, run) in para.runs.iter().enumerate() {
        if !found && idx as u32 == run_index {
            found = true;
            let bytes = emit_run(tree, run, color_edit)?;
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
/// target paragraph recursed and every other paragraph verbatim.
fn emit_txbody(
    tree: &RawTree,
    body: &TextBody,
    paragraph_index: u32,
    run_index: u32,
    color_edit: ColorEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    let mut found = false;
    for (idx, para) in body.paragraphs.iter().enumerate() {
        if !found && idx as u32 == paragraph_index {
            found = true;
            let bytes = emit_paragraph(tree, para, run_index, color_edit)?;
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

/// `p:sp` / `p:cxnSp` (both [`ShapeNode`] variants wrap [`crate::tree::Shape`]):
/// `p:spPr` (verbatim, if present) plus `p:txBody` (recursed). `None` when
/// `node` is not a `Shape`/`Connector` variant at all (a `p:pic`/`p:grpSp`/
/// `p:graphicFrame` has no `p:txBody`, so no run identity can resolve
/// inside one — see this module's own doc comment: nested-group shapes are
/// out of this first slice's scope, same posture) or has no `p:txBody`.
fn emit_shape(
    tree: &RawTree,
    node: &ShapeNode,
    paragraph_index: u32,
    run_index: u32,
    color_edit: ColorEdit,
) -> Option<Vec<u8>> {
    let shape = match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s,
        ShapeNode::Picture(_) | ShapeNode::Group(_) | ShapeNode::GraphicFrame(_) => return None,
    };
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    let body = shape.body.as_ref()?;
    let body_bytes = emit_txbody(tree, body, paragraph_index, run_index, color_edit)?;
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

/// `p:spTree`: every top-level shape, the target shape recursed and every
/// other shape verbatim. **Top-level shapes only** — a target nested
/// inside a `p:grpSp` is not found here (this module's own doc comment;
/// `None`).
fn emit_sp_tree(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    color_edit: ColorEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && node.id() == shape_id {
            let bytes = emit_shape(tree, node, paragraph_index, run_index, color_edit)?;
            found = true;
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
/// around one already-mutated run's `a:rPr`, per this module's own doc
/// comment. `lifted` must be the [`LiftedPart`] `lift_part` produced from
/// `tree` itself (same `RawTree`, mutated in place afterward) — a
/// mismatched pair degrades to `None` rather than emitting bytes that
/// don't actually correspond to `tree`'s spans.
///
/// `color_edit` says whether/how this mutation touched `RunProps::color`
/// — see [`ColorEdit`]'s own doc comment. Callers get this fact from
/// inspecting the *pre-mutation* `RunProps::color`, not from anything this
/// module recomputes (it only ever sees the already-mutated tree). Any
/// bold/italic/underline change is read straight back out of the
/// already-mutated `RunProps` itself ([`build_run_props_start_tag`] needs
/// no equivalent out-of-band signal for those three — see that function's
/// own doc comment for why).
///
/// Returns `None` when `shape_id`/`paragraph_index`/`run_index` does not
/// resolve inside `lifted.tree` (not found, out of range, not a
/// `Shape`/`Connector` node, top-level only) — a total, no-panic contract
/// (REL-REQ-5); callers that already validated this same identity during
/// mutation should treat a `None` here as an internal-invariant failure.
pub fn emit_edited_part(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    color_edit: ColorEdit,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = emit_sp_tree(
        tree,
        &lifted.tree,
        shape_id,
        paragraph_index,
        run_index,
        color_edit,
    )?;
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
