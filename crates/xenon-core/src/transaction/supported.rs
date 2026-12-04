//! What the op set supports: its version, the op names, and the closed
//! vocabularies and limits its fields are checked against.

use super::attr_ops::AlignEdge;
use xenon_model::edit::{DashKind, LineEndKind, TransitionSide, TransitionSpeed};
use xenon_model::tree::UnderlineKind;

pub(crate) const SUPPORTED_OPS: &[&str] = &[
    "set_run_text",
    "set_shape_transform",
    "reset_all",
    "add_shape",
    "delete_shape",
    "set_run_style",
    "set_paragraph_align",
    "set_shape_fill",
    "reorder_shape_z",
    "duplicate_shape",
    "set_shape_line",
    "insert_paragraph",
    "delete_paragraph",
    "insert_run",
    "delete_run",
    "set_run_hyperlink",
    "set_paragraph_bullet",
    "set_shape_shadow",
    "group_shapes",
    "ungroup_shapes",
    "set_slide_background",
    "add_title",
    "add_slide",
    // The four `a:rPr` attribute ops -- see `RunAttrOp`.
    "set_run_strike",
    "set_run_caps",
    "set_run_spacing",
    "set_run_baseline",
    // The three `a:pPr` attribute ops -- see `ParaAttrOp`.
    "set_paragraph_level",
    "set_paragraph_indent",
    "set_paragraph_direction",
    // The three `a:bodyPr` ops -- see `BodyAttrOp`.
    "set_shape_text_anchor",
    "set_shape_text_wrap",
    "set_shape_text_inset",
    // The two `a:rPr` CHILD ops -- see `RunAttrOp`.
    "set_run_font",
    "set_run_highlight",
    // Slide lifecycle. `add_slide` has been here since the op set grew to
    // twenty-three; these three complete it.
    "delete_slide",
    "reorder_slide",
    "duplicate_slide",
    // The fill choices beyond solid/none.
    "set_shape_gradient",
    "set_shape_picture_fill",
    // Paragraph spacing -- the three `a:pPr` spacing children.
    "set_paragraph_line_spacing",
    "set_paragraph_space_before",
    "set_paragraph_space_after",
    // The rest of `a:bodyPr`.
    "set_shape_text_vertical",
    "set_shape_autofit",
    // Competitor parity: text styling every other editor offers and this
    // engine's model already carried, with no op reaching it.
    "set_run_underline",
    "set_paragraph_bullet_size",
    "set_paragraph_bullet_color",
    "set_paragraph_bullet_font",
    "set_shape_text_columns",
    "set_shape_text_anchor_center",
    // `a:ln`'s own style properties -- all four already drawn by this
    // engine's renderer, none of them reachable until now.
    "set_shape_line_dash",
    "set_shape_line_cap",
    "set_shape_line_join",
    "set_shape_line_arrows",
    "set_run_language",
    // "Change Shape".
    "set_shape_geometry",
    // The yellow handle, and the two things every editor's Selection
    // Pane and Alt Text pane write.
    "set_shape_adjust",
    "set_shape_name",
    "set_shape_alt_text",
    // An effect this engine has always PAINTED and nothing could write.
    "set_shape_soft_edge",
    // The deck and its slides, rather than what is on them.
    "set_slide_size",
    "set_theme",
    "set_slide_hidden",
    "set_slide_name",
    // The Selection Pane's eye, and the Transparency slider every
    // editor's Format Shape pane has for a fill and an outline.
    "set_shape_hidden",
    "set_shape_fill_alpha",
    "set_shape_line_alpha",
    // The Transitions tab: how a slide enters, and when it moves on.
    "set_slide_transition",
    "set_slide_advance",
    // The notes pane, and the Arrange menu's Align and Distribute.
    "set_slide_notes",
    "align_shapes",
    "distribute_shapes",
    // What formatting PART of a run is made of: split it, then style a half.
    "split_run",
    // 0.24: the crop tool -- which part of a picture's image its frame shows.
    "set_picture_crop",
    // 0.25: step back to the document before the last transaction, and
    // forward again. Each is the sole op in its transaction.
    "undo",
    "redo",
    // 0.26: a picture from a file, onto a slide.
    "add_picture",
    // 0.28: a real table, and the seven things done to one.
    "add_table",
    "set_table_cell_text",
    "insert_table_row",
    "delete_table_row",
    "insert_table_column",
    "delete_table_column",
    "set_table_column_width",
    "set_table_row_height",
];

/// `set_slide_transition`'s effects: the five base effects
/// `xenon_anim` reads back, plus `none`. See
/// `xenon_model::edit::TransitionEffect` for why the list stops there.
pub(crate) const SUPPORTED_TRANSITIONS: &[&str] = &["none", "cut", "fade", "push", "wipe", "split"];

/// The way a push or a wipe travels. `left` brings the new slide in
/// from the right edge, moving left -- ECMA names the direction of
/// travel, not the edge it starts from.
pub(crate) const SUPPORTED_TRANSITION_SIDES: &[(&str, TransitionSide)] = &[
    ("left", TransitionSide::Left),
    ("up", TransitionSide::Up),
    ("right", TransitionSide::Right),
    ("down", TransitionSide::Down),
];

/// A split's four variants, as `(vertical, inward)`.
pub(crate) const SUPPORTED_SPLITS: &[(&str, (bool, bool))] = &[
    ("horizontal_out", (false, false)),
    ("horizontal_in", (false, true)),
    ("vertical_out", (true, false)),
    ("vertical_in", (true, true)),
];

/// `align_shapes`'s accepted values.
pub(crate) const SUPPORTED_ALIGN_EDGES: &[(&str, AlignEdge)] = &[
    ("left", AlignEdge::Left),
    ("center", AlignEdge::Center),
    ("right", AlignEdge::Right),
    ("top", AlignEdge::Top),
    ("middle", AlignEdge::Middle),
    ("bottom", AlignEdge::Bottom),
];

/// `p:transition@spd`'s three steps.
pub(crate) const SUPPORTED_TRANSITION_SPEEDS: &[(&str, TransitionSpeed)] = &[
    ("slow", TransitionSpeed::Slow),
    ("medium", TransitionSpeed::Medium),
    ("fast", TransitionSpeed::Fast),
];

/// `set_shape_geometry`'s accepted presets.
///
/// **Narrower than ECMA's own `ST_ShapeType`, deliberately, and this is
/// the reason.** That enumeration has well over a hundred members; this
/// list is the subset `xenon_core::shape_kind` can actually DRAW. Every
/// value here therefore both writes correctly and shows correctly,
/// which is a property none of the other vocabularies in this module
/// can claim -- an unrecognized preset falls through that module's own
/// `_ => PathKind::Rect` arm, so accepting the full enumeration would
/// mean cheerfully turning a rectangle into a "cloud" that still draws
/// as a rectangle, and reporting success.
///
/// Widening this is a data change, not a design change: add the preset
/// to `shape_kind`'s own match, then add its name here. The two lists
/// are kept in step by `the_geometry_vocabulary_is_what_the_renderer_
/// draws` in this module's own tests.
pub(crate) const SUPPORTED_GEOMETRIES: &[&str] = &[
    "rect",
    "roundRect",
    "snip1Rect",
    "snip2SameRect",
    "ellipse",
    "triangle",
    "rtTriangle",
    "diamond",
    "dodecagon",
    "smileyFace",
    "leftArrow",
    "rightArrow",
    "flowChartProcess",
    "flowChartDecision",
    "flowChartInputOutput",
    "flowChartConnector",
    "flowChartOr",
    "flowChartSummingJunction",
    "flowChartExtract",
    "flowChartSort",
    "flowChartCollate",
    "flowChartMerge",
    "flowChartOfflineStorage",
    "flowChartOffpageConnector",
    "flowChartManualInput",
    "flowChartManualOperation",
    "flowChartPreparation",
    "flowChartPunchedCard",
    "flowChartMagneticDisk",
    "curvedConnector2",
    "curvedConnector3",
    "curvedConnector4",
    "curvedConnector5",
];

/// `set_shape_line_dash`'s accepted values, paired with the [`DashKind`]
/// each names -- ECMA's own eleven `ST_PresetLineDashVal` presets under
/// their own spellings, plus a friendlier alias for the two whose ECMA
/// name reads as an abbreviation. Paired, rather than two lists, so what
/// a refusal prints and what the parser accepts cannot drift apart.
pub(crate) const SUPPORTED_DASHES: &[(&str, DashKind)] = &[
    ("solid", DashKind::Solid),
    ("dot", DashKind::Dot),
    ("dash", DashKind::Dash),
    ("long_dash", DashKind::LgDash),
    ("lgDash", DashKind::LgDash),
    ("dash_dot", DashKind::DashDot),
    ("dashDot", DashKind::DashDot),
    ("long_dash_dot", DashKind::LgDashDot),
    ("lgDashDot", DashKind::LgDashDot),
    ("long_dash_dot_dot", DashKind::LgDashDotDot),
    ("lgDashDotDot", DashKind::LgDashDotDot),
    ("sysDash", DashKind::SysDash),
    ("sysDot", DashKind::SysDot),
    ("sysDashDot", DashKind::SysDashDot),
    ("sysDashDotDot", DashKind::SysDashDotDot),
];

/// `set_shape_line_arrows`' accepted marker types
/// (ECMA `ST_LineEndType`).
pub(crate) const SUPPORTED_ARROWS: &[(&str, LineEndKind)] = &[
    ("none", LineEndKind::None),
    ("triangle", LineEndKind::Triangle),
    ("arrow", LineEndKind::Arrow),
    ("stealth", LineEndKind::Stealth),
    ("diamond", LineEndKind::Diamond),
    ("oval", LineEndKind::Oval),
];

/// `set_run_underline`'s accepted values, paired with the
/// [`UnderlineKind`] each names, so the list a refusal prints and the
/// list the parser accepts cannot drift apart.
///
/// Every one of ECMA's eighteen `ST_TextUnderlineType` values is here
/// under its own spelling; the common few also answer to a friendlier
/// one (`"single"` for `sng`, `"double"` for `dbl`). The underscored
/// aliases follow `set_paragraph_align`'s own `justify_low`
/// convention rather than ECMA's camelCase.
pub(crate) const SUPPORTED_UNDERLINES: &[(&str, UnderlineKind)] = &[
    ("none", UnderlineKind::None),
    ("single", UnderlineKind::Single),
    ("sng", UnderlineKind::Single),
    ("double", UnderlineKind::Double),
    ("dbl", UnderlineKind::Double),
    ("heavy", UnderlineKind::Heavy),
    ("words", UnderlineKind::Words),
    ("dotted", UnderlineKind::Dotted),
    ("dotted_heavy", UnderlineKind::DottedHeavy),
    ("dash", UnderlineKind::Dash),
    ("dash_heavy", UnderlineKind::DashHeavy),
    ("dash_long", UnderlineKind::DashLong),
    ("dash_long_heavy", UnderlineKind::DashLongHeavy),
    ("dot_dash", UnderlineKind::DotDash),
    ("dot_dash_heavy", UnderlineKind::DotDashHeavy),
    ("dot_dot_dash", UnderlineKind::DotDotDash),
    ("dot_dot_dash_heavy", UnderlineKind::DotDotDashHeavy),
    ("wavy", UnderlineKind::Wavy),
    ("wavy_heavy", UnderlineKind::WavyHeavy),
    ("wavy_double", UnderlineKind::WavyDouble),
];

/// **The version of the op set above, and the reason this constant exists
/// at all.**
///
/// DM-REQ-17 froze three ops and then said exactly how the freeze is meant
/// to thaw: *"The op set grows additively with the API minor version and
/// must extend the ChangeSet mapping and the SPEC-09 supervision view
/// together."* Adding `add_shape`/`delete_shape` is that sanctioned growth,
/// not a violation of the freeze — but the sentence attaches three
/// obligations to it, and all three are discharged rather than assumed:
///
/// 1. **Additive.** Nothing was removed or re-spelled. A caller written
///    against the three-op set sends byte-identical transactions and gets
///    byte-identical results; `result_version` stays `"0.1"` because the
///    result's *shape* (`{result_version, applied, dirty_parts}`) did not
///    change. The one addition to that shape is a `created` field, and it
///    appears **only** on an `add_shape` entry — an op the old caller never
///    sends, so the old caller never sees it. Pinned by this module's own
///    `the_original_three_ops_parse_exactly_as_before`.
/// 2. **The ChangeSet mapping was extended with it.** `xenon_model::edit`
///    gained `add_shape_and_reserialize_recording` and
///    `delete_shape_and_reserialize_recording`, and
///    `xenon_core::engine::Engine` reaches the two new ops only through
///    those, so the "nothing reachable through `Engine` can produce
///    undeclared bytes" property that module's own doc comment states still
///    holds. Wiring the byte-only primitives (which exist, and were
///    tempting, and record nothing) would have broken it silently.
/// 3. **The SPEC-09 supervision view was extended with it.**
///    `crates/xenon-viewer`'s edit panel offers both ops in the same commit,
///    so the surface a person supervises mutations through did not fall
///    behind the surface that performs them.
///
/// **Why this is a *minor* bump and not a major one:** API-REQ-14's
/// additive-only rule, and the fact that every pre-existing transaction
/// keeps its exact meaning. **Why "0.2" and not a bump of some central API
/// version constant:** no such constant exists in this workspace yet —
/// SPEC-07 C.13's `version()` method (whose JSON carries the `api`
/// major.minor field DM-REQ-17's sentence refers to) is not implemented
/// here. Inventing one now would mean publishing an API version number
/// whose only other half does not exist. This constant versions the one
/// thing that actually changed, names the rule it followed, and is where a
/// real `version()` should read its op-set line from when it lands.
///
/// **What this growth did NOT unlock, stated so nobody infers it.**
/// DM-REQ-17's own sentence about diagnostic hints lists six that stay
/// advisory "until the op set grows": `adjust_font_size`, `enable_autofit`,
/// `reorder_z`, `adjust_color`, `embed_font`, `fix_reference`. **None of
/// them became mechanically applicable here.** Not one is expressible as
/// "insert a shape" or "delete a shape", so the set of hints a repair loop
/// can apply is exactly what it was: `move_shape`/`resize_shape` through
/// `set_shape_transform` and `reduce_text` through `set_run_text`. The op
/// set grew; the hint story did not, and a reader who saw "the op set
/// grew" and assumed otherwise would be wrong.
///
/// **0.20** is the first growth that adds no op: `add_shape` learned a
/// fourth kind (`line`, a `p:cxnSp`) and `duplicate_shape` an optional
/// `slide` (put the copy on another slide). Both are new VALUES an
/// existing op accepts, additive in exactly the sense above, and the
/// version moves because a caller reading it must be able to tell an
/// engine that understands them from one that would refuse them.
///
/// **0.21** adds `split_run`: one run becomes two with identical
/// formatting. It writes nothing a reader can see; it exists so that the
/// run-level ops can reach PART of a run -- "make this word bold" is a
/// split or two, then `set_run_style` on the piece.
///
/// **0.22** adds no op: `set_run_highlight` learned `color_rgb: null`,
/// which takes the run's highlight off. Until now a highlight, once set,
/// could only be recoloured. A new VALUE an existing op accepts, and the
/// version moves for the reason 0.20's did: an older engine refuses it.
///
/// **0.23** adds `set_theme`, and **0.24** `set_picture_crop`: which part
/// of a picture's own image its frame shows (`p:blipFill/a:srcRect`).
///
/// **0.25** adds `undo` and `redo`, and the envelope's optional
/// `undo_group`: consecutive transactions carrying the same group are
/// one step back. Both ops are sole in their transaction, like
/// `reset_all`, and like it they address the whole document.
///
/// **0.26** adds `add_picture`: an image (base64, one of the formats
/// `set_shape_picture_fill` takes) stored in the package and shown on a
/// slide in a new `p:pic`, reported back as `created` like `add_shape`.
///
/// **0.27** adds no op: `add_slide` learned `layout` -- a KIND of slide
/// ([`SUPPORTED_SLIDE_LAYOUTS`]) -- and `near`, the slide the new one is to
/// match. The slide arrives with that kind's placeholders, on the deck's
/// own layout of the kind, which is built when the deck has none. Until
/// now a new slide was always empty and always on slide 1's layout; with
/// neither field it still is. New VALUES an existing op accepts, and the
/// version moves for the reason 0.20's did: an older engine ignores them
/// and answers with an empty slide.
///
/// **0.28** adds the eight table ops. `add_table` makes a real table (an
/// `a:tbl` in a `p:graphicFrame`), reported back as `created`; the other
/// seven take a table's shape target and change the text of one cell, add
/// or remove a row or a column, or set a column's width or a row's
/// height. They work on any table, not only one made here -- with one
/// refusal: the rows and columns of a table that has merged cells.
pub(crate) const OP_SET_VERSION: &str = "0.28";

/// `add_slide`'s accepted `layout` values: the kinds of slide
/// [`xenon_model::edit::SlideLayoutKind`] names, one for one and in its
/// order (pinned by a test).
pub(crate) const SUPPORTED_SLIDE_LAYOUTS: [&str; 5] = [
    "title",
    "title_text",
    "two_columns",
    "picture_caption",
    "blank",
];

/// `set_paragraph_align`'s accepted values, matching
/// [`xenon_model::tree::AlignKind`]'s seven ECMA `ST_TextAlignType`
/// variants one-for-one. `null` is accepted alongside these and means
/// "remove the attribute, restore inheritance" — a state no member of this
/// list can spell, which is why the field is nullable rather than
/// defaulting to `left`.
pub(crate) const SUPPORTED_ALIGNMENTS: &[&str] = &[
    "left",
    "center",
    "right",
    "justify",
    "justify_low",
    "distribute",
    "thai_distribute",
];

/// `reorder_shape_z`'s accepted directions, matching
/// [`xenon_model::edit::ZOrderMove`]'s four variants.
pub(crate) const SUPPORTED_Z_DIRECTIONS: &[&str] = &["forward", "backward", "front", "back"];

/// DM-REQ-17's `add_shape` kinds, matching
/// [`xenon_model::edit::NewShapeKind`]'s variants one-for-one. `line`
/// arrived with op set 0.20: ECMA models it as `p:cxnSp`, a different
/// element from the other three, and it has its own synthesizer — see
/// `NewShapeKind`'s own doc comment.
pub(crate) const SUPPORTED_SHAPE_KINDS: &[&str] = &["textbox", "rectangle", "ellipse", "line"];

/// DM-REQ-17: `set_run_text{target, text <= 100k chars UTF-8}`. Counted in
/// `char`s (Unicode scalar values), not bytes — "chars" is the spec's own
/// word and a byte ceiling would silently make the limit 4x tighter for
/// non-ASCII text.
pub(super) const MAX_RUN_TEXT_CHARS: usize = 100_000;

/// DM-REQ-17: `ext_emu?` is constrained to `0 < c <= 2^40`. (2^40 EMU is
/// about 30 000 inches — far past any real slide, which is the point: it
/// is a sanity ceiling, not a layout rule.)
pub(super) const MAX_EXTENT_EMU: i64 = 1 << 40;

/// SPEC-01 §4.2's canonical `ObjectId` rendering: 32 lowercase hex chars.
pub(super) const OBJECT_ID_HEX_LEN: usize = 32;

/// The stage every error from this module and from
/// [`crate::engine::Engine::apply_transaction`]'s own validation carries
/// (API-REQ-27's `stage` field; SPEC-19 OBS-REQ-5's vocabulary is
/// `<operation>.<phase>`).
pub(super) const STAGE: &str = "apply_transaction";

/// Six hex digits to an `(r, g, b)` triple. `#RRGGBB` is refused rather
/// than stripped: accepting two spellings for one value leaves a caller
/// unsure which is canonical, and the write primitives accept only this
/// one.
/// The `set_theme` id that takes the themes off again, for as long as the
/// document stays open: see `Engine::restore_look`.
pub(crate) const ORIGINAL_LOOK: &str = "original";
