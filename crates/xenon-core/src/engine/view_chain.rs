//! A slide's inheritance chain for text, loaded once.
//!
//! What the text on a slide looks like is decided along a chain: the
//! slide's own shapes, the layout's and the master's placeholders, the
//! master's text styles, the presentation's defaults, and the theme's
//! colours and fonts. Every question about text the engine answers for a
//! caller starts by loading that chain. This is the loading, in one place,
//! so that two answers about the same slide cannot be given from two
//! different readings of it.

use super::view_shape::{
    shape_find_rel_target, shape_read_clr_map_for, shape_try_lift_named_part,
    SHAPE_SLIDE_LAYOUT_REL_SUFFIX, SHAPE_SLIDE_MASTER_REL_SUFFIX, SHAPE_THEME_REL_SUFFIX,
};
use super::Engine;
use crate::theme::{
    effective_clr_map, read_color_scheme, read_font_scheme, ClrMap, ColorScheme, FontScheme,
};
use xenon_model::tree::ShapeTree;
use xenon_xml::rawtree::RawTree;

/// The chain behind one slide's text.
///
/// Best-effort at every hop -- the posture `model_view`'s `"shape"` view
/// set: a link that is missing, or a part that does not read, leaves its
/// tier out of the answer, as it leaves it out of the picture.
pub(super) struct TextChain<'p> {
    /// The slide's layout, lifted.
    pub(super) layout: Option<ShapeTree>,
    /// The layout's master, lifted.
    pub(super) master: Option<ShapeTree>,
    /// The master's own raw tree: `p:txStyles` lives outside the typed
    /// model.
    pub(super) master_raw: Option<&'p RawTree>,
    /// `presentation.xml`'s raw tree: `p:defaultTextStyle`, the last tier.
    pub(super) presentation_raw: Option<&'p RawTree>,
    /// The master's colour map, as the slide overrides it.
    pub(super) clr_map: ClrMap,
    /// The theme's colours.
    pub(super) scheme: ColorScheme,
    /// The theme's fonts.
    pub(super) font_scheme: FontScheme,
}

impl Engine {
    /// Load the chain behind the slide at `part_name`, whose own raw tree
    /// is `slide_raw` (the slide's colour-map override is read from it).
    pub(super) fn text_chain<'p>(&'p self, part_name: &str, slide_raw: &RawTree) -> TextChain<'p> {
        let raw_of = |name: Option<&str>| {
            name.and_then(|n| self.package.part(n))
                .and_then(|p| p.xml(&self.xml_limits).ok())
        };
        let lifted = |name: Option<&str>| {
            name.and_then(|n| shape_try_lift_named_part(&self.package, n, &self.xml_limits))
        };

        let layout_name =
            shape_find_rel_target(&self.package, part_name, SHAPE_SLIDE_LAYOUT_REL_SUFFIX);
        let master_name = layout_name
            .as_deref()
            .and_then(|ln| shape_find_rel_target(&self.package, ln, SHAPE_SLIDE_MASTER_REL_SUFFIX));
        let theme_name = master_name
            .as_deref()
            .and_then(|m| shape_find_rel_target(&self.package, m, SHAPE_THEME_REL_SUFFIX));
        let theme_raw = raw_of(theme_name.as_deref());
        let master_map = master_name
            .as_deref()
            .and_then(|m| shape_read_clr_map_for(&self.package, m, &self.xml_limits))
            .unwrap_or_default();

        TextChain {
            layout: lifted(layout_name.as_deref()),
            master: lifted(master_name.as_deref()),
            master_raw: raw_of(master_name.as_deref()),
            presentation_raw: crate::presentation::presentation_raw_tree(
                &self.package,
                &self.xml_limits,
            ),
            clr_map: effective_clr_map(Some(slide_raw), &master_map),
            scheme: theme_raw.and_then(read_color_scheme).unwrap_or_default(),
            font_scheme: theme_raw.map(read_font_scheme).unwrap_or_default(),
        }
    }
}
