use crate::sites::{node_bindings, BindingKey};
use crate::support::{VISIBILITY_ID, VISIBILITY_KEY};
use crate::vocab::{NodeType, PropId, StyleId};
use alloc::{vec, vec::Vec};
use core::cell::LazyCell;
use exact_plan::{BindingKind, BindingsRow, NodesId, NodesRow, Plan};

/// The high bit distinguishes this style from a property with the same ordinal.
pub const VISIBILITY_COLUMN: u16 = 0x8000 | VISIBILITY_ID;

pub fn selected(used: &crate::Counts) -> bool {
    used.contains_key(VISIBILITY_KEY)
}

pub fn declaration(b: &BindingsRow) -> bool {
    b.kind == BindingKind::Style && b.id == VISIBILITY_ID
}

impl crate::Links {
    /// Whether each node carries the `visibility` that it declares.
    pub fn carries_visibility(&self) -> bool {
        self.columns.is_some_and(crate::ColumnLink::visibility)
    }
}

/// What a declared word sets. Any other word leaves the element that of the one around it.
pub fn word(text: &str) -> Option<bool> {
    let is = |word: &&str| text.trim().eq_ignore_ascii_case(word);
    let hidden = ["hidden", "collapse"].iter().any(is);
    (hidden || ["visible", "initial"].iter().any(is)).then_some(!hidden)
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn timing(value: &exact_plan::Value) -> Option<[f64; 2]> {
    let text = crate::presentation::transition_text(value)?;
    let list = exact_motion::Transitions::parse(text).ok()?;
    let t = list.matching(exact_motion::Property::Visibility)?;
    t.starts().then_some([ms(t.delay), ms(t.duration)])
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn ms(seconds: f64) -> f64 {
    // Undo the parser's seconds conversion without moving a whole-millisecond
    // deadline one floating-point step past the corresponding clock tick.

    let value = seconds * 1000.;
    let nearest = value.round();
    if (value - nearest).abs() <= 2. * f64::EPSILON * value.abs() {
        nearest
    } else {
        value
    }
}

#[cfg(exact_core_no_std)]
pub(crate) fn timed_binding(_: &Plan, _: &BindingsRow) -> bool {
    false
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn timed_binding(p: &Plan, b: &BindingsRow) -> bool {
    b.is_style(StyleId::Transition)
        && crate::binding_closed_values(p, b, |v| timing(&v).is_none().then_some(())).is_none()
}

pub(crate) fn timed_list(p: &Plan, node: &NodesRow) -> Option<BindingsRow> {
    node_bindings(p, node)
        .rfind(|b| b.is_style(StyleId::Transition))
        .filter(|b| timed_binding(p, b))
}

#[cfg(not(exact_core_no_std))]
/// End time of a mounted visibility track, in milliseconds.
pub fn fade(p: &Plan, b: &BindingsRow) -> Option<f64> {
    let a = track(p, b)?;
    Some(ms(a.delay) + ms(a.duration) * a.iterations)
}

#[cfg(not(exact_core_no_std))]
pub fn has_hidden_stop(p: &Plan, b: &BindingsRow) -> bool {
    track(p, b).is_some_and(|a| {
        a.keyframes
            .0
            .iter()
            .any(|frame| shows(frame) == Some(false))
    })
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn track(p: &Plan, b: &BindingsRow) -> Option<exact_motion::Animation> {
    use exact_motion::{Easing, Property, StepPosition};
    if !cfg!(exact_visibility_keyframes) || !b.is_style(StyleId::Animation) {
        return None;
    }
    let value = crate::literal_value(p, b)?;
    let mut list = crate::named_animations(p, value.as_str()?)?;
    let [a] = list.0.as_slice() else { return None };
    let frames = &a.keyframes.0;
    if a.paused
        || a.iterations < 1.
        || a.iterations.fract() != 0.
        || a.duration <= 0.
        || a.delay < 0.
        || !matches!(
            a.easing,
            Easing::Linear
                | Easing::Ease
                | Easing::EaseIn
                | Easing::EaseOut
                | Easing::EaseInOut
                | Easing::Steps {
                    position: StepPosition::JumpEnd,
                    ..
                }
        )
        || frames.first()?.offset != 0.
        || frames.last()?.offset != 1.
        || frames
            .windows(2)
            .any(|pair| pair[0].offset >= pair[1].offset)
    {
        return None;
    }
    for (i, frame) in frames.iter().enumerate() {
        shows(frame)?;
        if frame.transform.is_some()
            || i + 1 < frames.len() && frame.easing.is_some()
            || frame
                .values
                .iter()
                .any(|(k, _)| *k != Property::Visibility && *k != Property::Opacity)
        {
            return None;
        }
    }
    list.0.pop()
}

#[cfg(not(exact_core_no_std))]
fn has_opacity(track: &exact_motion::Animation) -> bool {
    track.keyframes.0.iter().any(|frame| {
        frame
            .values
            .iter()
            .any(|(key, _)| *key == exact_motion::Property::Opacity)
    })
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn android_track(a: &exact_motion::Animation) -> bool {
    use exact_motion::{Direction, Easing, FillMode};
    let frames = &a.keyframes.0;
    let hide = a.iterations == 1.
        && a.direction == Direction::Normal
        && a.fill == FillMode::Both
        && frames.len() == 2
        && shows(&frames[0]) == Some(true)
        && shows(&frames[1]) == Some(false);
    !matches!(a.easing, Easing::Steps { .. }) && (hide || !has_opacity(a))
}

/// A reveal can attach the layer partway through playback. A fade that
/// stays visible until it hides for good can use the layer's own clock.
#[cfg(not(exact_core_no_std))]
pub(crate) fn needs_opacity_start(a: &exact_motion::Animation) -> bool {
    use exact_motion::{Direction, FillMode};
    if !has_opacity(a) {
        return false;
    }
    let frames = &a.keyframes.0;
    let reverse = matches!(
        a.direction,
        Direction::Reverse | Direction::AlternateReverse
    );
    let mut hidden = a.delay > 0. && !matches!(a.fill, FillMode::Both | FillMode::Backwards);
    let mut visible = false;
    for i in 0..frames.len() {
        let frame = &frames[if reverse { frames.len() - 1 - i } else { i }];
        if shows(frame) == Some(true) {
            if hidden {
                return true;
            }
            visible = true;
        } else {
            hidden = true;
        }
    }
    // Another play or a return to the underlying style can reveal the box.
    hidden
        && (visible && a.iterations > 1. || !matches!(a.fill, FillMode::Both | FillMode::Forwards))
}

/// A layer created after a hidden interval needs the original session start.
#[cfg(not(exact_core_no_std))]
pub fn timed_opacity(p: &Plan) -> bool {
    !p.keyframes.is_empty()
        && p.bindings
            .unique_iter()
            .any(|b| track(p, &b).as_ref().is_some_and(needs_opacity_start))
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn shows(frame: &exact_motion::animation::Keyframe) -> Option<bool> {
    frame
        .values
        .iter()
        .find(|(k, _)| *k == exact_motion::Property::Visibility)
        .map(|(_, v)| v.x > 0.)
}

#[cfg(exact_core_no_std)]
pub fn fade(_: &Plan, _: &BindingsRow) -> Option<f64> {
    None
}

pub fn fades(p: &Plan) -> bool {
    cfg!(exact_visibility_keyframes)
        && !p.keyframes.is_empty()
        && p.bindings.unique_iter().any(|b| fade(p, &b).is_some())
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn owns_fade(p: &Plan, node: &NodesRow) -> bool {
    !awaited(p, node)
        && node_bindings(p, node).all(|b| {
            !b.is_style(StyleId::AnimationTimeline)
                && !b.is_style(StyleId::AnimationStartTime)
                && !b.is_style(StyleId::ExitAnimation)
                && !b.is_style(StyleId::Transition)
                && (!declaration(&b)
                    || crate::binding_closed_values(p, &b, |v| word(v.as_str()?).map(|_| ()))
                        .is_some())
        })
        && node_bindings(p, node)
            .filter(|b| b.is_style(StyleId::Animation))
            .count()
            == 1
}

pub fn timed(p: &Plan) -> bool {
    fades(p) || p.nodes.iter().any(|n| timed_list(p, &n).is_some())
}

pub(crate) fn changing_panel(p: &Plan, node: &NodesRow) -> Option<BindingsRow> {
    node_bindings(p, node)
        .any(|b| declaration(&b) && crate::literal_value(p, &b).is_none())
        .then(|| timed_list(p, node))?
}

pub fn has_changing_panel(p: &Plan) -> bool {
    fades(p) || p.nodes.iter().any(|n| changing_panel(p, &n).is_some())
}

/// A hidden layer keeps the transform from which its next transition starts.
pub fn keeps_transform(p: &Plan, declaration: u32) -> bool {
    cfg!(exact_visibility_motion) && timed_list(p, &p.node(NodesId(declaration))).is_some()
}

#[cfg(exact_core_no_std)]
fn awaited(_: &Plan, _: &NodesRow) -> bool {
    false
}

// Apple completion groups watch layer animations. A scene deadline cannot
// complete a ticket, so allow only waits known to name a different element.
#[cfg(not(exact_core_no_std))]
fn awaited(p: &Plan, node: &NodesRow) -> bool {
    let Some(id) = node_bindings(p, node).rfind(|b| b.is_prop(PropId::Id)) else {
        return false;
    };
    if !crate::uses_motion_results(p) {
        return false;
    }
    let name = id.direct_text(p);
    let mut waits = false;
    p.each_code(&mut |code| {
        use exact_plan::{Opcode, StrId};
        let mut literal = None;
        let mut joins = alloc::collections::BTreeSet::new();
        for op in exact_plan::bytecode::instructions(&p.code_at(code)).flatten() {
            if matches!(
                op.op,
                Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone
            ) {
                joins.insert(op.args[0] as usize);
            }
            if op.op == Opcode::Command
                && p.str(StrId(op.args[0] as u32))
                    .starts_with(exact_plan::MOTION_THEN)
            {
                waits |= op.args[1] != 1
                    || joins.contains(&op.pc)
                    || literal.is_none()
                    || name.is_none()
                    || literal == name;
            }
            literal = (op.op == Opcode::Str).then(|| p.str(StrId(op.args[0] as u32)));
        }
    });
    waits
}

/// A timed change needs one known target on a box the scene can hide.
pub fn apple_transition(
    p: &Plan,
    node: &NodesRow,
    binding: &BindingsRow,
    projected: impl FnOnce() -> bool,
) -> bool {
    if !cfg!(exact_visibility_motion)
        || !binding.is_style(StyleId::Transition)
        || timed_list(p, node).is_none_or(|b| b.expr != binding.expr)
    {
        return true;
    }
    let mut own = node_bindings(p, node).filter(declaration);
    own.next().is_some_and(|v| {
        crate::binding_closed_values(p, &v, |value| word(value.as_str()?).map(|_| ())).is_some()
    }) && own.next().is_none()
        && projected()
        && !awaited(p, node)
}

/// Whether any binding of the plan sets it.
pub fn declared(p: &Plan) -> bool {
    p.bindings.unique_iter().any(|b| declaration(&b))
}

/// Scene projection of an admitted declaration. Admission checked the value and its owner.
pub fn at(p: &Plan, id: NodesId) -> bool {
    let node = p.node(id);
    let declared = |n: &NodesRow| node_bindings(p, n).any(|b| declaration(&b));
    declared(&node)
        || node.node_type == NodeType::Text as u8
            && node.parent.is_some_and(|parent| declared(&p.node(parent)))
}

/// Whether an element can show while one around it is hidden, because it is `visible` itself or its
/// own transition keeps it, or can be outside the widget of the hidden one, because it is `fixed`.
/// With `controls`, only a `visible` one counts, and only with something other than a plain box
/// from it to the hidden element.
#[cfg(not(any(exact_core_product, exact_core_no_std)))]
fn nested(p: &Plan, controls: bool) -> Vec<NodesId> {
    let steps = |v: exact_plan::Value, visible: bool| {
        let list = crate::named_animations(p, v.as_str()?)?;
        let mut values = (list.0.iter()).flat_map(|a| a.keyframes.0.iter().flat_map(|f| &f.values));
        let named = exact_motion::Property::Visibility;
        Some(values.any(|(property, value)| *property == named && (value.x > 0.) == visible))
    };
    let keyframes = |b: &BindingsRow, visible: bool| {
        let other = |v| (steps(v, visible) != Some(true)).then_some(());
        (b.is_style(StyleId::Animation) || b.is_style(StyleId::ExitAnimation))
            && crate::binding_closed_values(p, b, other).is_none()
    };
    let can = |n: &NodesRow, visible: bool| {
        node_bindings(p, n).any(|b| {
            let other = |v: exact_plan::Value| {
                (matches!(v, exact_plan::Value::Option(None)) || word(v.as_str()?) != Some(visible))
                    .then_some(())
            };
            declaration(&b) && crate::binding_closed_values(p, &b, other).is_none()
                || keyframes(&b, visible)
        })
    };
    let lasts = |n: &NodesRow| {
        let at_once = |v: exact_plan::Value| {
            let text = crate::presentation::transition_text(&v)?;
            let list = exact_motion::Transitions::parse(text).ok()?;
            let own = list.matching(exact_motion::Property::Visibility);
            (!own.is_some_and(|t| t.starts())).then_some(())
        };
        node_bindings(p, n).any(|b| {
            b.is_style(StyleId::Transition)
                && crate::binding_closed_values(p, &b, at_once).is_none()
        })
    };
    let fixed = |n: &NodesRow| {
        let other = |v: exact_plan::Value| (v.as_str() != Some("fixed")).then_some(());
        node_bindings(p, n).any(|b| {
            b.is_style(StyleId::PositionType)
                && crate::binding_closed_values(p, &b, other).is_none()
        })
    };
    let mut index = Default::default();
    let mounts: crate::Mounts<'_> = crate::Mounts::new(p, &mut index);
    let independent = |n: NodesRow| {
        if !can(&n, true) && (controls || !lasts(&n) && !fixed(&n)) {
            return false;
        }
        let hides = |id: &NodesId| can(&p.node(*id), false);
        let around = mounts.ancestors(&n);
        if !controls {
            return around.iter().any(hides);
        }
        // The platform draws a surface around every popover but a menu, which is `auto`.
        let plain = |n: &NodesRow| {
            let hint = |b: BindingsRow| {
                b.is_prop(PropId::Popover)
                    && crate::literal_value(p, &b).is_none_or(|v| v.as_str() != Some("auto"))
            };
            n.node_type == NodeType::View as u8 && !node_bindings(p, n).any(hint)
        };
        // The list joins every use of a component, so ask what is around each control.
        around.iter().any(|id| {
            let control = p.node(*id);
            let within = |id: &NodesId| around.contains(id) && hides(id);
            !plain(&control) && (hides(id) || mounts.ancestors(&control).iter().any(within))
        })
    };
    p.nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| independent(n).then_some(NodesId(i as u32)))
        .collect()
}

/// Elements that need a separate visibility decision from their ancestors.
#[cfg(not(any(exact_core_product, exact_core_no_std)))]
pub fn independent_children(p: &Plan) -> Vec<NodesId> {
    nested(p, false)
}

/// Whether an element can need its own answer to whether it shows inside a hidden one.
#[cfg(not(any(exact_core_product, exact_core_no_std)))]
pub fn outlasts_hidden(p: &Plan) -> bool {
    !independent_children(p).is_empty()
}

/// Whether an element that can be `visible` is in one that can be hidden, with something other
/// than a plain box around it. A host can empty a box and keep what shows in it. A button, a
/// scroller or a hint goes with all of its content.
#[cfg(not(any(exact_core_product, exact_core_no_std)))]
pub fn shows_inside_hidden_control(p: &Plan) -> bool {
    !nested(p, true).is_empty()
}

/// This checks the declaration. Callers check for children and admission
/// verifies that the label owns its frame at every mount.
pub fn passive_hidden_text(p: &Plan, n: &NodesRow) -> bool {
    n.node_type == NodeType::Text as u8 && passive(p, n, false)
}

impl<'p, const SELECT: u32> crate::Mounts<'p, SELECT> {
    /// A hidden box becomes an empty scene box. A platform surface that owns
    /// content outside the box must stay mounted under its own presenter's rules.
    pub fn apple_visibility(&self, uikit: bool) -> impl Fn(NodesId) -> bool + use<'_, 'p, SELECT> {
        let p = self.plan;
        let ancestors =
            |node: &NodesRow| self.ancestors_until(node.parent, node.arm, None, |_, _, _| false);
        let bar = |b: &BindingsRow| {
            b.is_prop(PropId::ToolbarPlacement)
                || b.is_prop(PropId::SemanticTag) && b.direct_text(p) == Some("header")
        };
        let outside = move |n: &NodesRow| {
            !crate::sites::button(p, n)
                && !matches!(
                    NodeType::from_wire(n.node_type),
                    Some(NodeType::View | NodeType::Text | NodeType::Pressable | NodeType::Image)
                )
                || node_bindings(p, n).any(|b| {
                    b.is_prop(PropId::Popover)
                        || b.is_prop(PropId::NavigationKey)
                        || b.is_prop(PropId::NavigationScroll)
                        || b.is_prop(PropId::MenuPlacement)
                        || b.is_prop(PropId::SemanticTag) && b.direct_text(p) == Some("dialog")
                })
        };
        #[derive(Clone, Default)]
        struct Surface {
            bar: bool,
            contains_native: bool,
        }
        let surfaces = LazyCell::new(move || {
            let mut sites = vec![Surface::default(); p.nodes.len()];
            // AppKit only replaces sidebar tabs, already covered by toolbarPlacement.
            if uikit && SELECT & crate::TABS != 0 {
                crate::visit_native_tab_bars(
                    self,
                    true,
                    |_| true,
                    |id, _| sites[id.0 as usize].bar = true,
                );
            }
            for (i, n) in p.nodes.iter().enumerate() {
                sites[i].bar |= node_bindings(p, &n).any(|b| bar(&b));
                if sites[i].bar || outside(&n) {
                    sites[i].contains_native = true;
                    for id in ancestors(&n) {
                        sites[id.0 as usize].contains_native = true;
                    }
                }
            }
            sites
        });
        move |id| {
            let node = p.node(id);
            !surfaces[id.0 as usize].contains_native
                && self.independent(&node)
                && ancestors(&node).into_iter().all(|parent| {
                    let n = p.node(parent);
                    !surfaces[parent.0 as usize].bar
                        && !crate::sites::button(p, &n)
                        && n.node_type != NodeType::Pressable as u8
                })
        }
    }

    /// A native caption or paragraph may draw its descendants as a single string.
    /// `leaf` answers whether an element holds nothing.
    pub fn hidden_content<'a>(
        &'a self,
        leaf: &'a dyn Fn(NodesId) -> bool,
    ) -> impl Fn(NodesId) -> bool + use<'a, 'p, SELECT> {
        let p = self.plan;
        let other = LazyCell::new(move || holds_other_content(p, leaf));
        move |id| {
            let node = p.node(id);
            let hidden = if node.node_type == NodeType::View as u8 {
                passive(p, &node, false) && !other[id.0 as usize]
            } else {
                passive_hidden_text(p, &node) && leaf(id)
            };
            hidden && self.independent(&node)
        }
    }
}

/// The elements that hold more than passive text, so none of them is a measurement box.
fn holds_other_content(p: &Plan, leaf: &dyn Fn(NodesId) -> bool) -> Vec<bool> {
    let mut other = vec![false; p.nodes.len()];
    for (i, n) in p.nodes.iter().enumerate() {
        if let Some(parent) = n.parent {
            other[parent.0 as usize] |= n.node_type != NodeType::Text as u8
                || !leaf(NodesId(i as u32))
                || !passive(p, &n, true);
        }
    }
    for id in crate::sites::mount_parents(p) {
        other[id.0 as usize] = true;
    }
    other
}

fn passive(p: &Plan, n: &NodesRow, inherited: bool) -> bool {
    if n.handlers.len != 0 {
        return false;
    }
    let (mut hidden, mut text) = (false, false);
    for b in node_bindings(p, n) {
        if declaration(&b) {
            if hidden || b.direct_text(p) != Some("hidden") {
                return false;
            }
            hidden = true;
        } else if (inherited || n.node_type == NodeType::View as u8)
            && (b.is_style(StyleId::UserSelect) || b.is_style(StyleId::LayoutTransition))
        {
            return false;
        } else if b.kind == BindingKind::Prop {
            match PropId::from_wire(b.id) {
                Some(PropId::Text) => text = true,
                Some(PropId::TestId | PropId::AccessibilityLabel | PropId::FontShorthand) => {}
                _ => return false,
            }
        }
    }
    (inherited || hidden) && (text || n.node_type == NodeType::View as u8)
}
