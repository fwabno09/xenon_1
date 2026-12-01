//! Emitting text: run properties, runs, paragraphs and text bodies.

use super::edit_kind::ChildEdit;
use super::edits_text::{ColorEdit, HlinkEdit, RunEdit, TextEdit};
use super::raw::{merged_content, raw_typed, wrap_element};
use super::shape_add::escape_attr_value;
use crate::tree::{
    CapsKind, ColorValue, Paragraph, Run, RunProps, StrikeKind, TextBody, UnderlineKind,
};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::{RawKind, RawTree, Span};
use xenon_xml::text::escape_text;

/// `@u`'s ECMA `ST_TextUnderlineType` lexical space, WRITE direction —
/// the exact reverse of `xenon_model::lift`'s own (private) `underline_kind`
/// read-side match arms. Kept as its own independent transcription of the
/// same ECMA string table rather than a shared helper: the two modules
/// read in opposite directions over disjoint concerns (lift never writes,
/// emit never parses), the same posture this crate's read/write split
/// takes everywhere else (B.47).
fn strike_kind_str(kind: StrikeKind) -> &'static str {
    match kind {
        StrikeKind::NoStrike => "noStrike",
        StrikeKind::SingleStrike => "sngStrike",
        StrikeKind::DoubleStrike => "dblStrike",
    }
}

/// `@cap`'s own ECMA spellings (`ST_TextCapsType`), the [`CapsKind`]
/// counterpart of [`strike_kind_str`] one field over.
fn caps_kind_str(kind: CapsKind) -> &'static str {
    match kind {
        CapsKind::None => "none",
        CapsKind::Small => "small",
        CapsKind::All => "all",
    }
}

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
pub(super) fn push_attr(out: &mut Vec<u8>, name: &[u8], value: &[u8]) {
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

    // **Every attribute this emitter is willing to rewrite, in one table.**
    //
    // Was eight hand-written `seen_x` flags and two parallel blocks per
    // attribute -- one inside the passthrough loop, one after it -- which
    // is twenty lines of identical shape for every field added and four
    // places to get a new one wrong. The table says the same thing once:
    // the attribute's name, and the bytes it should carry, or `None` to
    // mean "this edit does not speak to that attribute, leave whatever the
    // document already had".
    //
    // **`None` and absent are not the same thing.** A `None` entry whose
    // attribute IS present copies it through verbatim; a `Some` entry
    // overwrites it in place, keeping its original position so the diff
    // stays minimal; a `Some` entry whose attribute is absent is appended.
    // That is exactly the old behaviour, which is why this refactor is
    // pinned by the existing b/i/u/sz tests rather than new ones.
    let bool_bytes = |v: bool| -> Vec<u8> {
        if v {
            b"1".to_vec()
        } else {
            b"0".to_vec()
        }
    };
    let table: [(&[u8], Option<Vec<u8>>); 9] = [
        (b"sz", props.sz_centipt.map(|v| v.to_string().into_bytes())),
        (b"b", props.bold.map(bool_bytes)),
        (b"i", props.italic.map(bool_bytes)),
        (
            b"u",
            props
                .underline
                .map(|v| underline_kind_str(v).as_bytes().to_vec()),
        ),
        (
            b"strike",
            props.strike.map(|v| strike_kind_str(v).as_bytes().to_vec()),
        ),
        (
            b"cap",
            props.caps.map(|v| caps_kind_str(v).as_bytes().to_vec()),
        ),
        (
            b"spc",
            props.tracking_centipt.map(|v| v.to_string().into_bytes()),
        ),
        (
            b"baseline",
            props.baseline_pct1000.map(|v| v.to_string().into_bytes()),
        ),
        // `@lang` is a free string, so unlike every row above it has to
        // be escaped on the way out. `@altLang` is deliberately NOT here:
        // it is lifted but no op writes it, so it stays in the
        // passthrough where an edit cannot disturb it.
        (
            b"lang",
            props
                .lang
                .as_deref()
                .map(|v| escape_attr_value(v).into_bytes()),
        ),
    ];

    let mut seen = [false; 9];
    let mut out = Vec::with_capacity(64);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        match table.iter().position(|(n, _)| *n == attr.name.as_slice()) {
            Some(idx) => {
                seen[idx] = true;
                if let Some(value) = &table[idx].1 {
                    push_attr(&mut out, table[idx].0, value);
                }
            }
            None => push_attr(&mut out, &attr.name, &attr.value_raw),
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

/// The original `a:rPr` element's own CONTENT bytes, verbatim — empty for
/// a self-closing source (`empty_form`), otherwise the exact bytes between
/// its start and end tags. Used in place of the [`emit_children`](xenon_xml::emit::emit_children) anchor
/// merge when [`ColorEdit::Untouched`] (see [`emit_run_props`]'s own doc
/// comment): a b/i/u-only edit never needs to touch content at all, so
/// this reuses it exactly rather than re-deriving something that should,
/// by construction, come out identical.
pub(super) fn original_run_props_content(tree: &RawTree, elem_node: usize) -> Vec<u8> {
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
/// [`emit_xfrm`](super::xfrm::emit_xfrm) reuses it unchanged for `a:xfrm`'s own `rot`/`flipH`/
/// `flipV` attribute rewrite (paired with `build_xfrm_start_tag` instead
/// of [`build_run_props_start_tag`]) rather than duplicating this exact
/// compose step under a second name.
pub(super) fn wrap_run_props(
    tree: &RawTree,
    elem_node: usize,
    start_tag: &[u8],
    content: &[u8],
) -> Vec<u8> {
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

/// Hand-synthesizes one fresh `<a:hlinkClick r:id="..."/>` element's
/// complete bytes -- [`crate::edit::set_run_hyperlink_and_reserialize`]'s
/// own Insert/Replace path, one `a:rPr`-child level down from
/// [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)'s own "genuinely new bytes" posture.
/// Deliberately WHOLESALE, matching
/// [`crate::edit::SlideBackgroundEdit`]'s own documented "every call
/// replaces content wholesale, never a partial edit" posture: even a
/// REPLACE of an already-authored `a:hlinkClick` that carried other
/// attributes (`@tooltip`, `@action`, `@history`, …) drops all of that --
/// the fresh element always carries `@r:id` alone (see
/// [`crate::tree::HlinkClick::unknown_attrs`]'s own doc comment for the
/// same limitation stated at the model level). Inlines its own
/// `xmlns:r="..."` declaration rather than relying on whatever the rest of
/// the document happens to already bind: unlike `p:`/`a:` (used by the
/// document's own root element, so trivially always in scope for anything
/// this crate ever splices into a slide part), a slide with zero existing
/// `r:`-namespaced attributes anywhere could in principle never bind the
/// prefix at all -- rare in practice (every real, PowerPoint-authored
/// slide declares it regardless of use) but not assumed, the same
/// REL-REQ-5 "don't depend on an unstated fact" posture this module
/// already takes throughout. `r_id` is escaped via [`escape_attr_value`]
/// even though a mint id is always ASCII alnum by construction (the
/// `rId{N}` scheme every real call site actually uses) -- defense in
/// depth, not load-bearing today.
fn build_hlink_click_bytes(r_id: &str) -> Vec<u8> {
    format!(
        r#"<a:hlinkClick xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="{}"/>"#,
        escape_attr_value(r_id)
    )
    .into_bytes()
}

/// `a:rPr` (the leaf): rebuild both its own START TAG (around mutated
/// `b`/`i`/`u`, via [`build_run_props_start_tag`]) and, when `color_edit`
/// and/or `hlink_edit` says this edit actually touched `RunProps::color`/
/// `RunProps::hlink_click`, its CONTENT (around a mutated `a:solidFill`
/// and/or `a:hlinkClick`) from the run's own (already mutated)
/// [`RunProps`] — superseding the color-only version this module shipped
/// with commit c01b897, now combinable with bold/italic/underline/hyperlink
/// in one call. When BOTH `color_edit` and `hlink_edit` are
/// [`ColorEdit::Untouched`]/[`HlinkEdit::Untouched`], content is reused
/// verbatim via [`original_run_props_content`] instead ([`emit_run_props`]
/// doesn't so much as look at `props.color`/`props.hlink_click`/
/// `props.highlight`/`props.latin`/`props.ea`/`props.cs` on that path) —
/// see this function's own field-by-field reasoning below for the touched
/// path.
///
/// Either signal alone (or both together) enters the rebuild path. Each of
/// `color`/`hlink_click`'s own resulting [`RawTypedChild`] (`Some` when
/// untouched-but-present, freshly built when Inserted/Replaced, absent
/// entirely when `hlink_edit` is [`HlinkEdit::Removed`] or the field was
/// simply never present) is bucketed by whether it carries a REAL captured
/// ordinal: a `None`-ordinal (freshly Inserted) item has no true document
/// position to sort by, so it is placed directly at this level's own
/// front (`a:solidFill` — ECMA `CT_TextCharacterProperties`'s own fill
/// group sits before `effectLst`/`highlight`/`latin`/`ea`/`cs`/`hlinkClick`
/// entirely) or back (`a:hlinkClick` — that same sequence's own last-typed
/// slot here, after `cs`) by construction; every item that DOES carry a
/// real ordinal (untouched-verbatim, or Replaced-in-place) — `highlight`/
/// `latin`/`ea`/`cs` always fall in this bucket, never being a target of
/// any edit this module knows about yet — is collected into one middle
/// group and sorted by that ordinal, the same defensive "correct even
/// against a non-schema-order-authored file" posture the original
/// color-only `Replaced` arm already established.
fn emit_run_props(
    tree: &RawTree,
    props: &RunProps,
    color_edit: ColorEdit,
    hlink_edit: HlinkEdit,
    highlight_edit: ChildEdit,
    latin_edit: ChildEdit,
) -> Option<Vec<u8>> {
    let elem_node = props.at.node;
    let start_tag = build_run_props_start_tag(tree, elem_node, props);

    let color_untouched = matches!(color_edit, ColorEdit::Untouched);
    let hlink_untouched = matches!(hlink_edit, HlinkEdit::Untouched);
    let highlight_untouched = matches!(highlight_edit, ChildEdit::Untouched);
    let latin_untouched = matches!(latin_edit, ChildEdit::Untouched);

    let content = if color_untouched && hlink_untouched && highlight_untouched && latin_untouched {
        original_run_props_content(tree, elem_node)
    } else {
        let color_item: Option<RawTypedChild> = match color_edit {
            ColorEdit::Untouched => props.color.as_ref().map(|c| raw_typed(tree, c.at)),
            ColorEdit::Inserted | ColorEdit::Replaced { .. } => {
                let ColorValue::Srgb(hex) = &props.color.as_ref()?.value else {
                    // set_solid_fill_rgb only ever produces ColorValue::Srgb;
                    // anything else here means this was called against an
                    // unmutated RunProps -- a caller bug, degraded rather
                    // than panicked (REL-REQ-5).
                    return None;
                };
                let bytes =
                    format!(r#"<a:solidFill><a:srgbClr val="{hex}"/></a:solidFill>"#).into_bytes();
                let ordinal = match color_edit {
                    ColorEdit::Replaced { ordinal } => Some(ordinal),
                    _ => None,
                };
                Some(RawTypedChild { ordinal, bytes })
            }
        };

        let hlink_item: Option<RawTypedChild> = match hlink_edit {
            HlinkEdit::Untouched => props.hlink_click.as_ref().map(|h| raw_typed(tree, h.at)),
            HlinkEdit::Removed => None,
            HlinkEdit::Inserted | HlinkEdit::Replaced { .. } => {
                let bytes = build_hlink_click_bytes(&props.hlink_click.as_ref()?.r_id);
                let ordinal = match hlink_edit {
                    HlinkEdit::Replaced { ordinal } => Some(ordinal),
                    _ => None,
                };
                Some(RawTypedChild { ordinal, bytes })
            }
        };

        let mut front: Vec<RawTypedChild> = Vec::with_capacity(1);
        let mut middle: Vec<RawTypedChild> = Vec::with_capacity(4);
        let mut back: Vec<RawTypedChild> = Vec::with_capacity(1);

        if let Some(item) = color_item {
            if item.ordinal.is_some() {
                middle.push(item);
            } else {
                front.push(item);
            }
        }
        // **Placing a FRESHLY inserted child.** `middle` is sorted by
        // ordinal, and a fresh child has none. Putting it in `front` the
        // way a fresh `a:solidFill` goes would be wrong for these two:
        // ECMA's `CT_TextCharacterProperties` sequence puts `a:highlight`
        // after the fill group and `a:latin` after that, so a fresh one
        // landing first would produce a document in the wrong child
        // order.
        //
        // So a fresh child inherits the ordinal of the last EXISTING
        // sibling that must precede it, and is pushed after it. The sort
        // is stable, so equal keys keep push order, which puts the fresh
        // child immediately after its predecessor and before everything
        // with a higher ordinal. With no predecessor at all it takes 0 and
        // sorts to the front, which is also correct — nothing of lower
        // rank exists to sit above it.
        let mut last_existing: u32 = 0;
        if let Some(color) = &props.color {
            last_existing = color.at.ordinal;
        }

        match highlight_edit {
            ChildEdit::Untouched => {
                if let Some(highlight) = &props.highlight {
                    last_existing = highlight.at.ordinal;
                    middle.push(raw_typed(tree, highlight.at));
                }
            }
            // Removed: nothing takes its place.
            ChildEdit::Removed => {}
            ChildEdit::Inserted | ChildEdit::Replaced { .. } => {
                let spec = props.highlight.as_ref()?;
                let ColorValue::Srgb(hex) = &spec.value else {
                    // set_highlight_rgb only ever produces Srgb; anything
                    // else means this ran against an unmutated RunProps --
                    // a caller bug, degraded rather than panicked
                    // (REL-REQ-5), same posture as the color arm above.
                    return None;
                };
                let bytes =
                    format!(r#"<a:highlight><a:srgbClr val="{hex}"/></a:highlight>"#).into_bytes();
                let ordinal = match highlight_edit {
                    ChildEdit::Replaced { ordinal } => ordinal,
                    _ => last_existing,
                };
                last_existing = ordinal;
                middle.push(RawTypedChild {
                    ordinal: Some(ordinal),
                    bytes,
                });
            }
        }

        match latin_edit {
            ChildEdit::Untouched => {
                if let Some(latin) = &props.latin {
                    last_existing = latin.at.ordinal;
                    middle.push(raw_typed(tree, latin.at));
                }
            }
            // No op removes `a:latin`; were one to, nothing would take
            // its place either.
            ChildEdit::Removed => {}
            ChildEdit::Inserted | ChildEdit::Replaced { .. } => {
                let face = props.latin.as_ref()?;
                let bytes = format!(
                    r#"<a:latin typeface="{}"/>"#,
                    escape_attr_value(&face.typeface)
                )
                .into_bytes();
                let ordinal = match latin_edit {
                    ChildEdit::Replaced { ordinal } => ordinal,
                    _ => last_existing,
                };
                last_existing = ordinal;
                middle.push(RawTypedChild {
                    ordinal: Some(ordinal),
                    bytes,
                });
            }
        }
        let _ = last_existing;

        if let Some(ea) = &props.ea {
            middle.push(raw_typed(tree, ea.at));
        }
        if let Some(cs) = &props.cs {
            middle.push(raw_typed(tree, cs.at));
        }
        if let Some(item) = hlink_item {
            if item.ordinal.is_some() {
                middle.push(item);
            } else {
                back.push(item);
            }
        }
        middle.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));

        let mut items = Vec::with_capacity(front.len() + middle.len() + back.len());
        items.extend(front);
        items.extend(middle);
        items.extend(back);

        merged_content(&items, &props.unknown)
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
        RunEdit::Style {
            color_edit,
            hlink_edit,
            highlight_edit,
            latin_edit,
        } => {
            let props = run.r_pr.as_ref()?;
            let rpr_bytes = emit_run_props(
                tree,
                props,
                color_edit,
                hlink_edit,
                highlight_edit,
                latin_edit,
            )?;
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

/// One run re-emitted exactly as it is, except that its text is `text` --
/// the building block of [`RunOp::Split`](super::run_op::RunOp::Split): the same `a:rPr`, the same
/// unmodeled children, a different `a:t`. `None` only on the
/// caller-invariant violations [`emit_run`] itself degrades on.
pub(crate) fn clone_run_with_text(tree: &RawTree, run: &Run, text: &str) -> Option<Vec<u8>> {
    let mut copy = run.clone();
    copy.text = text.to_string();
    let text_edit = if run.t.is_some() {
        TextEdit::Replaced
    } else {
        TextEdit::Inserted
    };
    emit_run(tree, &copy, RunEdit::Text { text_edit })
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
pub(super) fn emit_txbody(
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
