//! The run-style edit path: one run's own direct character properties.

use crate::emit::{ChildEdit, ColorEdit, EditKind, HlinkEdit, emit_edited_part};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use crate::tree::{CapsKind, StrikeKind, UnderlineKind};
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{OpcLimits, read_inventory, read_member_bytes};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;
use super::error::EditError;
use super::locate::locate_run_props_mut;
use super::package::reassemble_with_edited_part;
use super::recording::run_style_node_path;

/// One run's stylistic edit request: any subset of these fields, all
/// combinable in a single [`set_run_style_and_reserialize`] call/one
/// re-save — the user-facing shape this module's own doc comment
/// describes ("simultaneously or just alone"). `Default` gives the
/// all-`None` "nothing selected" starting point, which
/// [`set_run_style_and_reserialize`] itself treats as
/// [`EditError::NoStyleChangeRequested`], not a silent no-op success —
/// see that variant's own doc comment for the REL-REQ-5 reasoning.
// NOT `Copy`: `latin_typeface` is an owned `String`. It was `Copy` while
// every field was a scalar; a typeface is not one, and boxing or interning
// a font name to keep the marker would be contorting the type to preserve
// a convenience.
#[derive(Debug, Clone, Default)]
pub struct RunStyleEdit {
    /// New RGB color ([`crate::tree::RunProps::set_solid_fill_rgb`]'s own
    /// `(r, g, b)` channel shape); `None` leaves color untouched.
    pub color_rgb: Option<(u8, u8, u8)>,
    /// New bold state ([`crate::tree::RunProps::set_bold`]); `None` leaves
    /// bold untouched.
    pub bold: Option<bool>,
    /// New italic state ([`crate::tree::RunProps::set_italic`]); `None`
    /// leaves italic untouched.
    pub italic: Option<bool>,
    /// New underline on/off state
    /// ([`crate::tree::RunProps::set_underline`]'s own simple boolean
    /// convenience shape — [`crate::tree::UnderlineKind`]'s full 18-value
    /// vocabulary is not exposed at this orchestrator layer, same posture `bold`/
    /// `italic`'s own plain booleans already take); `None` leaves
    /// underline untouched.
    pub underline: Option<bool>,
    /// New font size in centipoints
    /// ([`crate::tree::RunProps::set_size_centipt`]); `None` leaves size
    /// untouched. A value outside
    /// [`crate::tree::RunProps::SZ_CENTIPT_RANGE`] fails the whole call
    /// with [`EditError::InvalidFontSize`], the same "invalid value fails
    /// the whole call" posture every other field of this orchestrator
    /// already follows for invalid *identity* (unlike `bold`/`italic`/
    /// `underline`, whose `bool`/simple-on-off shapes have no invalid
    /// value to reject in the first place).
    pub size_centipt: Option<i32>,
    /// New strikethrough kind (`a:rPr@strike`); `None` leaves it
    /// untouched. Unlike `underline`, the full
    /// [`crate::tree::StrikeKind`] vocabulary IS exposed here, because it
    /// is only three values (`noStrike`/`sngStrike`/`dblStrike`) and the
    /// middle one is not expressible as a boolean without losing the
    /// double-strike form that real decks use.
    pub strike: Option<StrikeKind>,
    /// New capitalization (`a:rPr@cap`); `None` leaves it untouched. Note
    /// this is a RENDERING property, not a text transform: the run's own
    /// characters are unchanged, which is why it belongs here rather than
    /// alongside `set_run_text`.
    pub caps: Option<CapsKind>,
    /// New letter spacing (tracking) in centipoints (`a:rPr@spc`); `None`
    /// leaves it untouched. Negative tightens, which ECMA permits and
    /// real decks use, so there is no range to reject here.
    pub tracking_centipt: Option<i32>,
    /// New baseline shift in 1/1000 of a percent (`a:rPr@baseline`);
    /// `None` leaves it untouched. Positive raises (superscript),
    /// negative lowers (subscript), `0` returns the run to the baseline --
    /// ECMA's own convention, carried through verbatim rather than
    /// re-expressed as a three-value enum, because the authored value is a
    /// magnitude and decks do use magnitudes other than the familiar
    /// 30000/-25000 pair.
    pub baseline_pct1000: Option<i32>,
    /// New highlight colour (`a:rPr/a:highlight`), as `(r, g, b)`; `None`
    /// leaves it untouched. To take a highlight OFF, see
    /// [`Self::highlight_clear`] -- a colour is not a way to say "none".
    pub highlight_rgb: Option<(u8, u8, u8)>,
    /// Remove the run's highlight (`a:rPr/a:highlight`) altogether;
    /// `false` leaves it alone. On a run that has none this changes
    /// nothing, and the edit records no touch for it.
    ///
    /// A separate field rather than a third state of
    /// [`Self::highlight_rgb`]: "remove" is not a colour, and every
    /// existing constructor of this struct keeps meaning what it meant.
    /// The two are not combined -- the transaction parser sets one or the
    /// other -- and where both are set the colour wins, since a caller
    /// that named a colour wants one.
    pub highlight_clear: bool,
    /// New underline KIND (`a:rPr@u`), the full
    /// [`crate::tree::UnderlineKind`] vocabulary; `None` leaves it
    /// untouched.
    ///
    /// **Why this sits beside `underline` rather than replacing it.**
    /// That field is a plain on/off, which is what `set_run_style`
    /// offers and what most callers want; this one reaches the kinds a
    /// boolean cannot name — a double underline above all, which this
    /// engine's renderer draws but nothing could previously ask for.
    /// Applied AFTER `underline`, so an edit that somehow set both ends
    /// on the explicit kind rather than on the coarser answer.
    pub underline_kind: Option<UnderlineKind>,
    /// New `a:rPr@lang` -- the language the run's text is written in, as
    /// an IETF tag; `None` leaves it untouched. See
    /// [`crate::tree::RunProps::set_lang`] for what reads it.
    pub lang: Option<String>,
    /// New latin typeface (`a:rPr/a:latin@typeface`); `None` leaves it
    /// untouched.
    ///
    /// Written verbatim, as authored. No font is resolved, substituted or
    /// validated here: whether the name matches anything installed is a
    /// rendering question, and a deck may legitimately name a font the
    /// authoring machine has and this one does not.
    pub latin_typeface: Option<String>,
}

impl RunStyleEdit {
    /// True when every field is `None` — no actual change requested.
    ///
    /// Public for the same reason [`ShapeTransformEdit::is_empty`](super::transform::ShapeTransformEdit::is_empty) is: the
    /// transaction grammar one crate up refuses an all-absent edit before
    /// dispatching it, so that a caller learns "you named nothing to
    /// change" as a pre-validation error rather than as a mid-apply one.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.color_rgb.is_none()
            && self.bold.is_none()
            && self.italic.is_none()
            && self.underline.is_none()
            && self.size_centipt.is_none()
            && self.strike.is_none()
            && self.caps.is_none()
            && self.tracking_centipt.is_none()
            && self.baseline_pct1000.is_none()
            && self.highlight_rgb.is_none()
            && !self.highlight_clear
            && self.underline_kind.is_none()
            && self.lang.is_none()
            && self.latin_typeface.is_none()
    }
}

/// **First-slice proof-of-primitive** — see this module's own doc comment
/// for the full scope/limits statement. The general orchestrator behind
/// both this function and [`set_run_color_and_reserialize`] (its original,
/// single-property, still-shipped entry point — a thin wrapper over this
/// one as of this slice, so the splice logic exists in exactly one place).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, walks its shape tree to the run identified by
/// `(shape_id, paragraph_index, run_index)`, applies whichever fields of
/// `edit` are `Some` (any subset of the five, including all five, in one
/// call — [`RunProps::set_solid_fill_rgb`](crate::tree::RunProps::set_solid_fill_rgb)/[`RunProps::set_bold`](crate::tree::RunProps::set_bold)/
/// [`RunProps::set_italic`](crate::tree::RunProps::set_italic)/[`RunProps::set_underline`](crate::tree::RunProps::set_underline)/
/// [`RunProps::set_size_centipt`](crate::tree::RunProps::set_size_centipt)), re-emits that one part's bytes via
/// [`emit_edited_part`] (every byte outside the touched `a:rPr` unchanged
/// from the original — [`crate::emit`]'s own contract), and reassembles
/// the whole package: the edited part freshly Deflate-6-compressed
/// ([`compress_member`](xenon_opc::writer::compress_member)), every other part **raw-copied at the ZIP-member
/// level** (original compressed bytes, method, and CRC32 untouched —
/// [`read_member_raw_bytes`](xenon_opc::container::read_member_raw_bytes), the same IO-REQ-7 clean-part rule
/// `xenon_opc::writer::reserialize_unedited` already follows), in the
/// original member order ([`xenon_opc::container::read_inventory`]'s own
/// central-directory order, IO-INV-5).
///
/// `edit.is_empty()` (every field `None`) is
/// [`EditError::NoStyleChangeRequested`] rather than a quiet `Ok` no-op —
/// see that variant's own doc comment. Every other identity-resolution
/// failure (`part_name`/`shape_id`/`paragraph_index`/`run_index`) is
/// checked and reported *before* any field of `edit` is applied to the
/// returned bytes — an invalid identity, or an out-of-range
/// `edit.size_centipt` ([`EditError::InvalidFontSize`]), fails the whole
/// call: the function only ever returns a freshly re-serialized whole
/// package on `Ok`, never a partial apply of some fields and not others on
/// the bytes a caller actually receives.
pub fn set_run_style_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    edit: RunStyleEdit,
) -> Result<Vec<u8>, EditError> {
    set_run_style_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        run_index,
        edit,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`set_run_style_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it touched — see
/// this module's "ChangeSet recording (IO-REQ-22)" section for the full
/// scope statement.
///
/// **One touch per APPLIED field**, in [`RunStyleEdit`]'s own field order
/// (`color`, `bold`, `italic`, `underline`, `size`). Fields left `None`
/// produce no record at all, so the log never claims a field was written
/// that was not — the same discipline
/// [`set_shape_transform_and_reserialize_recording`](super::transform::set_shape_transform_and_reserialize_recording) already established,
/// for the same audit-trail reason.
///
/// No structural record: this op rewrites one existing member and copies
/// every other through verbatim.
///
/// # Errors
/// Identical to [`set_run_style_and_reserialize`]'s own — this is that
/// function's body. In particular `edit.is_empty()` is still
/// [`EditError::NoStyleChangeRequested`], so "no fields applied, therefore
/// an empty `ChangeSet`" is unreachable rather than silently successful.
pub fn set_run_style_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    edit: RunStyleEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if edit.is_empty() {
        return Err(EditError::NoStyleChangeRequested {
            shape_id,
            paragraph_index,
            run_index,
        });
    }

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let (color_edit, highlight_edit, latin_edit) = {
        let run_props =
            locate_run_props_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?;

        let color_edit = match edit.color_rgb {
            Some(rgb) => {
                let existing = run_props.color.as_ref().map(|c| c.at.ordinal);
                run_props.set_solid_fill_rgb(rgb.0, rgb.1, rgb.2);
                match existing {
                    Some(ordinal) => ColorEdit::Replaced { ordinal },
                    None => ColorEdit::Inserted,
                }
            }
            None => ColorEdit::Untouched,
        };
        if let Some(bold) = edit.bold {
            run_props.set_bold(bold);
        }
        if let Some(italic) = edit.italic {
            run_props.set_italic(italic);
        }
        if let Some(underline) = edit.underline {
            run_props.set_underline(underline);
        }
        // After the boolean, deliberately -- see `underline_kind`.
        if let Some(kind) = edit.underline_kind {
            run_props.set_underline_kind(kind);
        }
        if let Some(lang) = edit.lang.clone() {
            run_props.set_lang(lang);
        }
        if let Some(centipt) = edit.size_centipt {
            if !run_props.set_size_centipt(centipt) {
                return Err(EditError::InvalidFontSize {
                    shape_id,
                    paragraph_index,
                    run_index,
                    centipt,
                });
            }
        }
        // The four attribute-only fields. No validation step: each one's
        // own type IS its lexical space (two closed enums and two i32
        // magnitudes ECMA leaves unbounded), so unlike `size_centipt`
        // there is no out-of-range value to reject.
        if let Some(strike) = edit.strike {
            run_props.set_strike(strike);
        }
        if let Some(caps) = edit.caps {
            run_props.set_caps(caps);
        }
        if let Some(spc) = edit.tracking_centipt {
            run_props.set_tracking_centipt(spc);
        }
        if let Some(baseline) = edit.baseline_pct1000 {
            run_props.set_baseline_pct1000(baseline);
        }

        // The two CHILD elements. Each needs the same before/after
        // bookkeeping `color_edit` does: whether there was one already
        // decides between rewriting in place (keeping its ordinal, so the
        // child order is preserved) and inserting a fresh one.
        let highlight_edit = match edit.highlight_rgb {
            Some(rgb) => {
                let existing = run_props.highlight.as_ref().map(|c| c.at.ordinal);
                run_props.set_highlight_rgb(rgb.0, rgb.1, rgb.2);
                match existing {
                    Some(ordinal) => ChildEdit::Replaced { ordinal },
                    None => ChildEdit::Inserted,
                }
            }
            // Taking the highlight off: the typed slot is emptied, and the
            // emitter is told so -- an empty slot alone reads as "nothing
            // was there", which is also what an untouched run without a
            // highlight looks like.
            None if edit.highlight_clear => match run_props.highlight.take() {
                Some(_) => ChildEdit::Removed,
                None => ChildEdit::Untouched,
            },
            None => ChildEdit::Untouched,
        };
        let latin_edit = match &edit.latin_typeface {
            Some(typeface) => {
                let existing = run_props.latin.as_ref().map(|f| f.at.ordinal);
                run_props.set_latin_typeface(typeface.clone());
                match existing {
                    Some(ordinal) => ChildEdit::Replaced { ordinal },
                    None => ChildEdit::Inserted,
                }
            }
            None => ChildEdit::Untouched,
        };
        (color_edit, highlight_edit, latin_edit)
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::RunStyle {
            paragraph_index,
            run_index,
            color_edit,
            hlink_edit: HlinkEdit::Untouched,
            highlight_edit,
            latin_edit,
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: run identity resolved during mutation but not during re-emit"
        ),
    })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    // Built from the caller's `edit` -- which, unlike the transform op's
    // per-field `XfrmChildEdit`, IS the record of what was applied here:
    // every `Some` field above was written unconditionally, and every
    // `None` was skipped, with no intermediate "requested but not
    // applicable" state for the two to diverge through.
    let mut changeset = ChangeSet::new();
    let path = |leaf: &str| {
        Some(run_style_node_path(
            shape_id,
            paragraph_index,
            run_index,
            leaf,
        ))
    };
    if edit.color_rgb.is_some() {
        changeset.record_touch(part_name, path("/solidFill"))?;
    }
    if edit.bold.is_some() {
        changeset.record_touch(part_name, path("@b"))?;
    }
    if edit.italic.is_some() {
        changeset.record_touch(part_name, path("@i"))?;
    }
    if edit.underline.is_some() || edit.underline_kind.is_some() {
        changeset.record_touch(part_name, path("@u"))?;
    }
    if edit.lang.is_some() {
        changeset.record_touch(part_name, path("@lang"))?;
    }
    if edit.size_centipt.is_some() {
        changeset.record_touch(part_name, path("@sz"))?;
    }
    if edit.strike.is_some() {
        changeset.record_touch(part_name, path("@strike"))?;
    }
    if edit.caps.is_some() {
        changeset.record_touch(part_name, path("@cap"))?;
    }
    if edit.tracking_centipt.is_some() {
        changeset.record_touch(part_name, path("@spc"))?;
    }
    if edit.baseline_pct1000.is_some() {
        changeset.record_touch(part_name, path("@baseline"))?;
    }
    if edit.highlight_rgb.is_some() || matches!(highlight_edit, ChildEdit::Removed) {
        changeset.record_touch(part_name, path("/highlight"))?;
    }
    if edit.latin_typeface.is_some() {
        changeset.record_touch(part_name, path("/latin@typeface"))?;
    }
    Ok((final_bytes, changeset))
}

/// Original, single-property entry point (commit c01b897) — kept with its
/// public signature completely unchanged; now a thin wrapper over
/// [`set_run_style_and_reserialize`] with only `color_rgb` set, so the
/// splice logic exists in exactly one place, not duplicated. See that
/// function's own doc comment for the real scope/behavior statement.
pub fn set_run_color_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    rgb: (u8, u8, u8),
) -> Result<Vec<u8>, EditError> {
    set_run_style_and_reserialize(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        run_index,
        RunStyleEdit {
            color_rgb: Some(rgb),
            ..RunStyleEdit::default()
        },
    )
}
