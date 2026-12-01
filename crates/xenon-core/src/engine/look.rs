//! The deck's theme: applying one, and restoring the look it was opened
//! with.

use super::Engine;
use crate::error::{map_edit_error, XnCode, XnError};

impl Engine {
    /// Whether [`ORIGINAL_LOOK`](crate::transaction::ORIGINAL_LOOK) has
    /// anything to go back to.
    #[must_use]
    pub fn can_restore_look(&self) -> bool {
        self.before_theme.is_some()
    }

    /// Take the themes off and keep the work: the document from before the
    /// first one, with every edit made since applied to it again. Refused
    /// whole if one of those edits will not apply there.
    pub(super) fn restore_look(&mut self) -> Result<(), XnError> {
        let Some(before) = self.before_theme.take() else {
            return Err(XnError::new(
                XnCode::InvalidArg,
                "set_theme",
                "set_theme: this document has had no theme put on it since it was opened"
                    .to_string(),
            ));
        };
        let (bytes, log) = (self.current.clone(), self.changeset.clone());
        self.restore(before.bytes.to_vec(), before.log.clone());
        for ops in &before.since {
            if let Err(error) = self.apply_ops(ops) {
                self.restore(bytes, log);
                self.before_theme = Some(before);
                return Err(error);
            }
        }
        Ok(())
    }

    /// Resolve a 32-hex [`ObjectId`](xenon_model::object_id::ObjectId) rendering to the slide part that owns
    /// that shape, and the id itself.
    ///
    /// **Why a scan and not a lookup.** `ObjectId` is the first 16 bytes of
    /// `sha256(part_name + "#cNvPr:" + id)` (`xenon_model::object_id`), a
    /// one-way derivation: nothing can recover a part name from a hex
    /// string. So the transaction grammar's `target` can only be honoured
    /// by re-deriving candidate ids and comparing, which is what this does
    /// — walking the deck's slides in presentation order, lifting each,
    /// and matching every shape's own derived id (groups recursively,
    /// since `xenon_model::edit`'s write primitives reach nested shapes
    /// too). First match wins; ids are content-derived and collision-free
    /// across parts by construction (the part name is *in* the hash key),
    /// so "first" and "only" coincide.
    ///
    /// **Scope, stated plainly:** slides only. A shape living on a
    /// slideLayout, slideMaster or notesSlide is not addressable by a
    /// transaction from this slice and resolves to `None` (reported as
    /// `E_MUTATION_REJECTED`, "resolves to no shape"). That is narrower
    /// than DM-REQ-17's own wording, which does not restrict targets by
    /// part kind; widening it is a matter of which part list this loop
    /// walks, but layout/master edits also change every slide that
    /// inherits from them, which is a loss-accounting question this slice
    /// has no answer for.
    ///
    /// Reads under [`Engine::xml_limits`] — the ceilings this engine was
    /// opened with (API-REQ-19), like every other part re-read in this
    /// file. A slide that will not parse or lift is skipped rather than
    /// failing the whole resolution: a broken part cannot own the target,
    /// and the caller's real error is "target did not resolve", not that
    /// part's own unrelated defect.
    /// The OPC part name of the slide at 0-based presentation index
    /// `slide`, or `None` when the deck has no such slide.
    ///
    /// Reads [`Engine::ordered_slide_part_names`] — presentation order,
    /// the same order `slide_count` counts and `model_view`'s
    /// `{"kind":"slide","index":N}` indexes — rather than assuming
    /// `/ppt/slides/slideN.xml` maps to index `N-1`. It routinely does
    /// not: `p:sldIdLst` is what fixes presentation order, and a deck
    /// whose slides have been reordered or whose parts were minted out of
    /// order would send an `add_shape` to the wrong slide under the naive
    /// reading.
    /// The built-in theme this document has, if it has one.
    #[must_use]
    pub fn deck_theme(&self) -> Option<&'static crate::themes::DeckTheme> {
        crate::theme_apply::current_theme(&self.package, &self.xml_limits)
    }

    /// Put a built-in theme into the document (`set_theme`): the theme
    /// parts, every master, layout and slide, and the charts and diagram
    /// drawings on them. See [`crate::theme_apply`] for what changes.
    ///
    /// # Errors
    /// An id that is no theme, or a document with no master to carry one.
    pub fn set_theme(&mut self, id: &str) -> Result<(), XnError> {
        let refuse = |why: String| {
            XnError::new(XnCode::InvalidArg, "set_theme", format!("set_theme: {why}"))
        };
        let theme = crate::themes::deck_theme(id)
            .ok_or_else(|| refuse(format!("{id:?} is not a theme")))?;
        let slides = self.ordered_slide_part_names();
        let edits = crate::theme_apply::themed_parts(
            &self.package,
            &self.xml_limits,
            &slides,
            self.slide_size_emu(),
            theme,
        )
        .map_err(refuse)?;
        if edits.is_empty() {
            return Ok(()); // the theme it already has
        }
        let parts: Vec<(&str, &[u8], &str)> = edits
            .iter()
            .map(|e| (e.part.as_str(), e.bytes.as_slice(), e.path.as_str()))
            .collect();
        let (bytes, unit) =
            xenon_model::edit::replace_parts_and_reserialize_recording(&self.current, &parts)
                .map_err(|e| map_edit_error("set_theme", &e))?;
        self.adopt_mutation("set_theme", bytes, unit)
    }
}
