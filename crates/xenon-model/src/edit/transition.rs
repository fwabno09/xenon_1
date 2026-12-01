//! The slide-transition edit path.

use super::error::EditError;
use super::locate::{splice_at, splice_node};
use super::notes::open_part_tree;
use super::package::reassemble_with_edited_part;
use super::slide_add::{find_child_by_local_name, local_name};
use xenon_opc::changeset::ChangeSet;
use xenon_xml::rawtree::{RawKind, RawTree};

/// How long a transition takes, in ECMA's three qualitative steps
/// (`p:transition@spd`). ECMA's default is `fast`, and PowerPoint writes
/// no `@spd` at all for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionSpeed {
    /// `spd="slow"`.
    Slow,
    /// `spd="med"`.
    Medium,
    /// No `@spd` (ECMA's default).
    Fast,
}

impl TransitionSpeed {
    /// This speed's name in the transaction grammar.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            TransitionSpeed::Slow => "slow",
            TransitionSpeed::Medium => "medium",
            TransitionSpeed::Fast => "fast",
        }
    }

    fn spd(self) -> Option<&'static [u8]> {
        match self {
            TransitionSpeed::Slow => Some(b"slow"),
            TransitionSpeed::Medium => Some(b"med"),
            TransitionSpeed::Fast => None,
        }
    }
}

/// The way a push or a wipe travels (`ST_TransitionSideDirectionType`):
/// `Left` moves the incoming slide leftward, i.e. in from the right edge.
/// ECMA's default, and PowerPoint writes no `@dir` for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionSide {
    /// No `@dir` (ECMA's default `l`).
    Left,
    /// `dir="u"`.
    Up,
    /// `dir="r"`.
    Right,
    /// `dir="d"`.
    Down,
}

impl TransitionSide {
    /// This side's name in the transaction grammar.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            TransitionSide::Left => "left",
            TransitionSide::Up => "up",
            TransitionSide::Right => "right",
            TransitionSide::Down => "down",
        }
    }

    fn dir(self) -> Option<&'static str> {
        match self {
            TransitionSide::Left => None,
            TransitionSide::Up => Some("u"),
            TransitionSide::Right => Some("r"),
            TransitionSide::Down => Some("d"),
        }
    }
}

/// The visual effect a slide enters with.
///
/// **The five base effects `xenon_anim` reads back** (its
/// `transitions_set_v0`), each with the options PowerPoint offers for
/// it, and nothing else: an effect this engine cannot read back is an
/// effect it cannot show a caller it wrote. The markup is what PowerPoint
/// itself writes for each (asked of PowerPoint, one slide per
/// `ppEffect*` value, attribute order included): `<p:fade thruBlk="1"/>`,
/// `<p:push dir="u"/>`, `<p:split orient="vert" dir="in"/>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionEffect {
    /// No visual effect: the next slide simply replaces this one.
    None,
    /// `p:cut` -- an instant change, optionally through a black frame.
    Cut {
        /// `@thruBlk`.
        through_black: bool,
    },
    /// `p:fade` -- a cross-fade, or a fade through black.
    Fade {
        /// `@thruBlk`.
        through_black: bool,
    },
    /// `p:push` -- the new slide pushes the old one off.
    Push {
        /// `@dir`.
        toward: TransitionSide,
    },
    /// `p:wipe` -- the new slide is revealed behind a moving edge.
    Wipe {
        /// `@dir`.
        toward: TransitionSide,
    },
    /// `p:split` -- the slide opens from (or closes to) a centre line.
    Split {
        /// `orient="vert"`: a vertical centre line, opening sideways.
        vertical: bool,
        /// `dir="in"`: closing from the edges rather than opening out.
        inward: bool,
    },
}

impl TransitionEffect {
    /// The effect element's own markup, or nothing for [`Self::None`].
    fn xml(self, prefix: &[u8]) -> Vec<u8> {
        let flag = |on: bool, attr: &'static str, value: &'static str| on.then_some((attr, value));
        let (local, attrs): (&str, Vec<(&str, &str)>) = match self {
            TransitionEffect::None => return Vec::new(),
            TransitionEffect::Cut { through_black } => (
                "cut",
                flag(through_black, "thruBlk", "1").into_iter().collect(),
            ),
            TransitionEffect::Fade { through_black } => (
                "fade",
                flag(through_black, "thruBlk", "1").into_iter().collect(),
            ),
            TransitionEffect::Push { toward } => (
                "push",
                toward.dir().map(|d| ("dir", d)).into_iter().collect(),
            ),
            TransitionEffect::Wipe { toward } => (
                "wipe",
                toward.dir().map(|d| ("dir", d)).into_iter().collect(),
            ),
            TransitionEffect::Split { vertical, inward } => (
                "split",
                [flag(vertical, "orient", "vert"), flag(inward, "dir", "in")]
                    .into_iter()
                    .flatten()
                    .collect(),
            ),
        };
        let mut out = Vec::with_capacity(32);
        out.push(b'<');
        out.extend_from_slice(prefix);
        out.extend_from_slice(local.as_bytes());
        for (attr, value) in attrs {
            out.extend_from_slice(format!(" {attr}=\"{value}\"").as_bytes());
        }
        out.extend_from_slice(b"/>");
        out
    }
}

/// What one transition edit writes. Every field is optional and `None`
/// means "keep what the slide has", so the effect and the advance
/// settings -- two different groups in every editor's Transitions tab --
/// can be set by two different ops without either clobbering the other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransitionWrite {
    /// The visual effect, replacing whatever effect the slide had.
    pub effect: Option<TransitionEffect>,
    /// `@spd`.
    pub speed: Option<TransitionSpeed>,
    /// `@advClick`: whether a click moves on. ECMA's default is `true`,
    /// and `Some(true)` removes the attribute.
    pub advance_on_click: Option<bool>,
    /// `@advTm` in milliseconds. `Some(None)` removes the timed advance.
    pub advance_after_ms: Option<Option<u32>>,
}

/// One slide's transition as authored -- what a caller showing it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideTransitionView {
    /// `"none"`, one of the five base effects, or the local name of any
    /// other effect element verbatim (`"blinds"`, `"vortex"`).
    pub effect: String,
    /// In the transaction grammar's own vocabulary (`"up"`,
    /// `"vertical_in"`); `None` for an effect with no direction choice.
    pub direction: Option<&'static str>,
    /// `@thruBlk` on a cut or a fade.
    pub through_black: bool,
    /// `@spd`.
    pub speed: TransitionSpeed,
    /// `@advClick` (default `true`).
    pub advance_on_click: bool,
    /// `@advTm`.
    pub advance_after_ms: Option<u64>,
}

/// Where a slide's transition lives: `(the node a write replaces, the
/// `p:transition` to read)`. The two differ for the form PowerPoint
/// itself writes whenever a transition has a custom duration -- an
/// `mc:AlternateContent` whose `mc:Choice` carries `p14:dur` and whose
/// `mc:Fallback` carries the plain ECMA element. The Fallback is the one
/// read, because Markup Compatibility gives it to every consumer that
/// does not claim the Choice's namespace, which this engine does not;
/// and the WRAPPER is the one replaced, so a write never leaves a second,
/// stale transition behind in the Choice.
fn locate_transition(tree: &RawTree) -> Option<(usize, usize)> {
    let root = tree.root_index();
    let RawKind::Element { children, .. } = &tree.node(root).kind else {
        return None;
    };
    for &child in children {
        let RawKind::Element { name, .. } = &tree.node(child).kind else {
            continue;
        };
        match local_name(name) {
            b"transition" => return Some((child, child)),
            b"AlternateContent" => {
                let inside = |branch: &[u8]| {
                    find_child_by_local_name(tree, child, branch)
                        .and_then(|b| find_child_by_local_name(tree, b, b"transition"))
                };
                if let Some(t) = inside(b"Fallback").or_else(|| inside(b"Choice")) {
                    return Some((child, t));
                }
            }
            _ => {}
        }
    }
    None
}

/// One attribute's unescaped value, matched by local name (so
/// `p14:dur` answers to `dur`).
pub(super) fn attr_by_local(tree: &RawTree, node: usize, want: &[u8]) -> Option<String> {
    let RawKind::Element { attrs, .. } = &tree.node(node).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| local_name(&a.name) == want)
        .and_then(|a| xenon_xml::text::attr_value(&a.value_raw).ok())
}

/// The effect element of a `p:transition`: its first element child that
/// is neither the sound action nor the extension list.
fn transition_effect_node(tree: &RawTree, transition: usize) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(transition).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. }
            if !matches!(local_name(name), b"sndAc" | b"extLst"))
    })
}

/// **Read one slide's transition**, or `None` when it has none.
///
/// Reads both forms [`locate_transition`] finds. Deliberately small: the
/// timeline compiler in `xenon_anim` is the full reader; this is the
/// handful of facts an editor's Transitions panel shows, in the same
/// vocabulary [`TransitionWrite`] accepts, so a caller can display what
/// it can set.
#[must_use]
pub fn read_slide_transition(tree: &RawTree) -> Option<SlideTransitionView> {
    let (_, transition) = locate_transition(tree)?;
    let truthy = |v: Option<String>| matches!(v.as_deref(), Some("1" | "true"));

    let (effect, direction, through_black) = match transition_effect_node(tree, transition) {
        None => ("none".to_string(), None, false),
        Some(node) => {
            let RawKind::Element { name, .. } = &tree.node(node).kind else {
                return None;
            };
            let local = String::from_utf8_lossy(local_name(name)).into_owned();
            let attr = |a: &[u8]| attr_by_local(tree, node, a);
            let direction = match local.as_str() {
                "push" | "wipe" => Some(match attr(b"dir").as_deref() {
                    Some("u") => "up",
                    Some("r") => "right",
                    Some("d") => "down",
                    _ => "left",
                }),
                "split" => {
                    let vertical = attr(b"orient").as_deref() == Some("vert");
                    let inward = attr(b"dir").as_deref() == Some("in");
                    Some(match (vertical, inward) {
                        (false, false) => "horizontal_out",
                        (false, true) => "horizontal_in",
                        (true, false) => "vertical_out",
                        (true, true) => "vertical_in",
                    })
                }
                _ => None,
            };
            let through_black =
                matches!(local.as_str(), "cut" | "fade") && truthy(attr(b"thruBlk"));
            (local, direction, through_black)
        }
    };

    let speed = match attr_by_local(tree, transition, b"spd").as_deref() {
        Some("slow") => TransitionSpeed::Slow,
        Some("med") => TransitionSpeed::Medium,
        _ => TransitionSpeed::Fast,
    };
    let advance_on_click = !matches!(
        attr_by_local(tree, transition, b"advClick").as_deref(),
        Some("0" | "false")
    );
    let advance_after_ms =
        attr_by_local(tree, transition, b"advTm").and_then(|v| v.trim().parse::<u64>().ok());

    Some(SlideTransitionView {
        effect,
        direction,
        through_black,
        speed,
        advance_on_click,
        advance_after_ms,
    })
}

/// **Set how one slide enters, and when it moves on** -- `p:transition`.
///
/// Every field of `edit` that is `None` keeps what the slide has: its
/// effect element, its sound (`p:sndAc`) and extension list, which ride
/// along verbatim, and any attribute this edit does not name.
///
/// **Always written in the plain ECMA form**, which is exactly what
/// PowerPoint writes for a transition timed by speed. A slide whose
/// transition PowerPoint stored as `mc:AlternateContent` (its form for a
/// custom duration) has that whole wrapper replaced by the plain element,
/// built from its `mc:Fallback`, so no stale copy survives in the Choice.
/// The custom duration (`p14:dur`) is not carried: it lives in a
/// namespace this engine does not write, and it would override a speed
/// set here. A newer effect that exists only in the Choice (PowerPoint
/// 2010's own `vortex`, `gallery` and so on) is replaced too, by whatever
/// its Fallback names, unless this edit names an effect itself.
///
/// **No effect and default advancing removes the element**, as
/// PowerPoint does when a slide's transition is set to None -- there is
/// nothing left for it to say. A sound or an extension list keeps it.
///
/// # Errors
///
/// The usual package and XML errors. A part whose root is not an
/// element yields [`EditError::Internal`].
pub fn set_slide_transition_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    edit: TransitionWrite,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let (tree, inventory, opc_limits) = open_part_tree(pptx_bytes, part_name)?;
    let root = tree.root_index();
    let RawKind::Element {
        name: root_name,
        children: root_children,
        end_tag: root_end,
        ..
    } = &tree.node(root).kind
    else {
        return Err(EditError::Internal {
            detail: format!("{part_name}: root is not an element"),
        });
    };
    let prefix = match root_name.iter().rposition(|&b| b == b':') {
        Some(colon) => &root_name[..=colon],
        None => &root_name[..0],
    };
    let existing = locate_transition(&tree);

    // What the slide has now: effect bytes, then sound + extension list
    // bytes, then every attribute as authored.
    let mut effect_bytes = Vec::new();
    let mut tail = Vec::new();
    let mut attrs: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    if let Some((_, t)) = existing {
        let effect_node = transition_effect_node(&tree, t);
        if let RawKind::Element {
            attrs: old_attrs,
            children,
            ..
        } = &tree.node(t).kind
        {
            attrs = old_attrs
                .iter()
                .map(|a| (a.name.clone(), a.value_raw.clone()))
                .collect();
            for &c in children {
                let node = tree.node(c);
                if !matches!(node.kind, RawKind::Element { .. }) {
                    continue;
                }
                if Some(c) == effect_node {
                    effect_bytes = tree.bytes(node.span).to_vec();
                } else {
                    tail.extend_from_slice(tree.bytes(node.span));
                }
            }
        }
    }

    if let Some(effect) = edit.effect {
        effect_bytes = effect.xml(prefix);
    }
    let set_attr = |attrs: &mut Vec<(Vec<u8>, Vec<u8>)>, key: &[u8], value: Option<Vec<u8>>| {
        let at = attrs.iter().position(|(k, _)| local_name(k) == key);
        match (at, value) {
            (Some(i), Some(v)) => attrs[i].1 = v,
            (Some(i), None) => {
                attrs.remove(i);
            }
            (None, Some(v)) => attrs.push((key.to_vec(), v)),
            (None, None) => {}
        }
    };
    if let Some(speed) = edit.speed {
        set_attr(&mut attrs, b"spd", speed.spd().map(<[u8]>::to_vec));
        // A custom duration would override the speed just set.
        set_attr(&mut attrs, b"dur", None);
    }
    if let Some(on_click) = edit.advance_on_click {
        set_attr(&mut attrs, b"advClick", (!on_click).then(|| b"0".to_vec()));
    }
    if let Some(after) = edit.advance_after_ms {
        set_attr(
            &mut attrs,
            b"advTm",
            after.map(|ms| ms.to_string().into_bytes()),
        );
    }
    // ECMA attribute order, which is also PowerPoint's: spd, advClick,
    // advTm, then anything else as it was.
    let rank = |k: &[u8]| match local_name(k) {
        b"spd" => 0,
        b"advClick" => 1,
        b"advTm" => 2,
        _ => 3,
    };
    attrs.sort_by_key(|(k, _)| rank(k));
    // A transition with no effect has no speed to speak of either.
    let says_something = !effect_bytes.is_empty()
        || !tail.is_empty()
        || attrs.iter().any(|(k, _)| local_name(k) != b"spd");

    let new_transition = if says_something {
        let mut out = Vec::with_capacity(64 + effect_bytes.len() + tail.len());
        out.push(b'<');
        out.extend_from_slice(prefix);
        out.extend_from_slice(b"transition");
        for (k, v) in &attrs {
            out.push(b' ');
            out.extend_from_slice(k);
            out.extend_from_slice(b"=\"");
            out.extend_from_slice(v);
            out.push(b'"');
        }
        if effect_bytes.is_empty() && tail.is_empty() {
            out.extend_from_slice(b"/>");
        } else {
            out.push(b'>');
            out.extend_from_slice(&effect_bytes);
            out.extend_from_slice(&tail);
            out.extend_from_slice(b"</");
            out.extend_from_slice(prefix);
            out.extend_from_slice(b"transition>");
        }
        out
    } else {
        Vec::new()
    };

    let new_part_bytes = match existing {
        Some((wrapper, _)) => splice_node(&tree, wrapper, &new_transition),
        None if new_transition.is_empty() => tree.src().to_vec(),
        None => {
            // ECMA's `CT_Slide` sequence: cSld, clrMapOvr?, transition?,
            // timing?, extLst? -- so before the first of the last two.
            let before = root_children.iter().copied().find(|&c| {
                matches!(&tree.node(c).kind, RawKind::Element { name, .. }
                    if matches!(local_name(name), b"timing" | b"extLst"))
            });
            let at = match (before, root_end) {
                (Some(node), _) => tree.node(node).span.start,
                (None, Some(end)) => end.start,
                (None, None) => {
                    return Err(EditError::Internal {
                        detail: format!("{part_name}: slide root is self-closing"),
                    })
                }
            };
            splice_at(tree.src(), at, at, &new_transition)
        }
    };

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some("/sld/transition".to_string()))?;
    Ok((final_bytes, changeset))
}
