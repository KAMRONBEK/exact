//! Apple timings are resolved once per plan and gated per mounted row. Rotation, scale,
//! opacity and dimensions come from the mounted row, including in keyed lists.
pub use crate::paint::rotates;
pub use crate::swipes::*;
pub use crate::translate::UIKIT_GROUPED_ROW_INSET;

mod css_transitions;
mod dataset;
mod gestures;
pub mod literals;
pub use crate::code::VIEWPORT_GUARD;
use crate::sites::{enclosing, literal_prop, node_bindings, BindingKey};
use crate::{code::scalar_choice, AdmissionHost, Declaration, StyleLink, BOUND_STYLE, GUARD_CALLS};
pub use css_transitions::*;
#[cfg(not(exact_core_no_std))]
pub(crate) use dataset::is_dataset_value;
#[cfg(not(exact_core_no_std))]
pub use dataset::only_hint_size;
use dataset::{dataset_key, DatasetKey};
pub(crate) use dataset::{holds_dataset_key, may_have_dataset_key};
use exact_motion::{Property, Transition, TransitionProperty, Transitions};
use exact_plan::{
    BindingKind, BindingsId, BindingsRow, EventKind, NodesId, NodesRow, Opcode, Plan, Value,
};
pub use exact_scene::TransitionTiming;
use exact_schema::{PropId, StyleId};
pub use gestures::*;
use std::{borrow::Cow, collections::BTreeMap};

/// Active policies, sorted by declaration, including drag handles and their targets.
pub type Policies = Box<[(u32, Presentation)]>;

#[derive(Debug, Default, Clone, Copy)]
pub struct Presentation {
    /// The declaration owns edge overrides. The mounted order decides adjacency.
    pub grouped_edges: u32,
    pub continuous: bool,
    pub smooth_scroll: bool,
    /// Fixed control hit extensions in top, right, bottom, left order.
    pub slop: [f32; 4],
    /// A local selection boundary. Unspecified children inherit from their owner.
    pub selection: Option<bool>,
    /// Low two bits select auto, none, pan-x or pan-y. Bits 2 and 3
    /// request incremental pan deltas and the matching release velocity.
    /// Bits 8 and 9 turn those four into any set of directions ([`pan_policy`]).
    pub touch: u32,
    /// Bits 0..3 select scale, opacity, translate and height respectively.
    /// Bit 5 binds translation to a scale pivot instead of a separate transition.
    pub transitions: u32,
    pub timing: [TransitionTiming; 4],
    /// Bit 4 governs the box independently of CSS property transitions.
    pub layout: TransitionTiming,
    /// Bit 6 animates the native layer that paints the background.
    pub background: TransitionTiming,
    /// Bit 7 animates planar rotation and bit 8 the mutually exclusive function list.
    pub rotate: TransitionTiming,
    /// A handle carries the distance to its ancestor, never a global id.
    pub depth: u32,
    pub photo: bool,
    pub target: bool,
}

pub fn hears_pan(plan: &Plan) -> bool {
    plan.handlers.iter().any(|h| h.event == EventKind::Pan)
}

/// A native pan reads its dataset when a condition or a start band governs recognition.
pub fn conditional_pan(plan: &Plan) -> bool {
    let reads = |node: &NodesRow, key| {
        dataset_key::<false>(plan, node, key, None) != Some(DatasetKey::Absent)
    };
    hears_pan(plan)
        && (plan.strings.iter().any(|s| s == "exact-pan")
            && crate::native_tables::listeners(plan, EventKind::Pan)
                .any(|(_, node)| reads(&node, "exact-pan"))
            || plan.strings.iter().any(|s| s == PAN_START)
                && plan.nodes.iter().any(|node| reads(&node, PAN_START)))
}

const PAN_START: &str = "exact-pan-start";

/// The bits of [`pan_start`] for `none`: a side without a length.
pub const PAN_STOP: u32 = 1 << 6;

pub(crate) fn owns_drag(plan: &Plan, node: &NodesRow) -> bool {
    may_have_gesture(plan, node)
        || node_bindings(plan, node).any(|b| {
            b.is_prop(PropId::ReorderFor)
                || b.is_prop(PropId::HeightDragFor)
                || b.is_prop(PropId::TransformDragFor)
        })
}

// Local to rotation checks. Closed choices need no arithmetic on their results.
const DEGREES: u32 = 2;
pub const ROTATION_GUARDS: u32 = BOUND_STYLE | GUARD_CALLS | VIEWPORT_GUARD | DEGREES;

pub(crate) struct RotationChecks {
    pub node: fn(&Plan, &NodesRow, AdmissionHost, StyleLink, bool) -> bool,
    pub photo: Option<fn(&Plan, NodesId) -> Option<(NodesId, BindingsId)>>,
}

impl crate::paint::PaintUnit {
    /// `CHOICES` links guard checks for computed rotations. `PHOTO` links the
    /// ancestor check for a plan with a `transformDragFor` handle.
    pub const fn with_rotation<const CHOICES: bool, const PHOTO: bool>(self) -> Self {
        if CHOICES {
            self.rotation_checks::<BOUND_STYLE, PHOTO>()
        } else {
            self.rotation_checks::<0, PHOTO>()
        }
    }

    pub const fn rotation_checks<const SELECT: u32, const PHOTO: bool>(mut self) -> Self {
        self.rotation = Some(
            &const {
                RotationChecks {
                    node: rotation_on_node_with::<SELECT>,
                    photo: if PHOTO {
                        Some(photo_rotation::<SELECT>)
                    } else {
                        None
                    },
                }
            },
        );
        self
    }

    pub const fn with_scale_origin(mut self) -> Self {
        self.scale_origin = Some(scale_origin);
        self
    }
}

/// AppKit can take a settled Boolean directly. Other presenters also check
/// its inputs at the mount. Select only the readers each presenter needs.
pub fn rotation_guards(
    p: &Plan,
    host: AdmissionHost,
    mut need: impl FnMut(BindingsId, u32),
) -> u32 {
    let mut guards = BOUND_STYLE;
    for node in p.nodes.iter() {
        for id in node.bindings.iter() {
            let b = p.binding(id);
            if !b.is_style(StyleId::Rotate) {
                continue;
            }
            let mut selected = 0;
            let degrees = angles::<ROTATION_GUARDS>(p, &b, false) == Some(Angles::Degrees);
            if degrees {
                selected |= DEGREES;
            } else if host == AdmissionHost::AppKit && !crate::computed::inline_guard_calls(p, &b) {
                continue;
            }
            // Omit each reader in turn so a derive can require either or both.
            if !scalar_choice::<VIEWPORT_GUARD>(p, node.arm, &b, false, degrees) {
                selected |= GUARD_CALLS;
            }
            if !p.resources.is_empty()
                && !scalar_choice::<GUARD_CALLS>(p, node.arm, &b, true, degrees)
            {
                selected |= VIEWPORT_GUARD;
            }
            need(id, selected);
            guards |= selected;
        }
    }
    guards
}

/// UIKit gestures and rotation transitions need a planar pose.
pub fn rotation_on_node<const CHOICES: bool>(p: &Plan, node: &NodesRow) -> bool {
    let check = if CHOICES {
        rotation_on_node_with::<ROTATION_GUARDS>
    } else {
        rotation_on_node_with::<0>
    };
    check(p, node, AdmissionHost::UIKit, css_declaration, CHOICES)
}

/// Literals pair in declaration order. A computed rotation needs the
/// mount's sole operand and a type check in that mount's scope.
fn rotation_on_node_with<const SELECT: u32>(
    p: &Plan,
    node: &NodesRow,
    host: AdmissionHost,
    parse: StyleLink,
    calls: bool,
) -> bool {
    let planar = match host {
        AdmissionHost::AppKit | AdmissionHost::AndroidCanvas => true,
        _ => {
            let Some(gesture) = gesture_owner::<false>(p, node) else {
                return false;
            };
            gesture != DatasetKey::Absent
                || node_bindings(p, node).any(|b| {
                    if !b.is_style(StyleId::Transition) {
                        return false;
                    }
                    let mut policy = Presentation::default();
                    policy.css(p, &b, parse, true).is_some() && policy.transitions & 128 != 0
                })
        }
    };
    let fields = |style| node_bindings(p, node).filter(move |b| b.is_style(style));
    let mut axes = fields(StyleId::RotateAxis);
    let mut computed = false;
    fields(StyleId::Rotate).enumerate().all(|(index, angle)| {
        if !axes
            .next()
            .is_some_and(|axis| p.code_at(axis.expr) == p.code_at(angle.expr))
        {
            return false;
        }
        let Some(domain) = angles::<SELECT>(p, &angle, planar) else {
            return false;
        };
        let degrees = domain == Angles::Degrees;
        computed |= crate::literal_value(p, &angle).is_none();
        if computed && index != 0 {
            return false;
        }
        let needs_scope = degrees
            || host != AdmissionHost::AppKit
            || SELECT & GUARD_CALLS != 0 && crate::computed::inline_guard_calls(p, &angle);
        !computed || !needs_scope || scalar_choice::<SELECT>(p, node.arm, &angle, calls, degrees)
    }) && axes.next().is_none()
}

pub fn slop_edge(id: StyleId) -> Option<usize> {
    match id {
        StyleId::HitSlopTop => Some(0),
        StyleId::HitSlopRight => Some(1),
        StyleId::HitSlopBottom => Some(2),
        StyleId::HitSlopLeft => Some(3),
        _ => None,
    }
}

/// These declarations need a plan-wide presentation policy. Each mounted
/// row supplies its rotation directly from paint.
pub fn resolves_policy(b: &BindingsRow) -> bool {
    let Some(id) = b.style_id() else {
        return b.is_prop(PropId::HeightDragFor) || b.is_prop(PropId::TransformDragFor);
    };
    slop_edge(id).is_some()
        || matches!(
            id,
            StyleId::CornerShape
                | StyleId::ScrollBehavior
                | StyleId::TouchAction
                | StyleId::Transition
                | StyleId::LayoutTransition
                | StyleId::TransformOrigin
        )
}

// Dynamic paint resolves token names before parsing. In a decoded plan, a
// token named "1turn" could move a container admitted for an identity pose.
fn rotation_value(plan: &Plan, value: &Value) -> Option<([f32; 3], f32)> {
    if value
        .as_str()
        .is_some_and(|s| crate::theme::any_token(plan, s).is_some())
    {
        return None;
    }
    crate::paint::rotation(value)
}

/// Signed degrees for a literal rotation on AppKit or the Android canvas.
pub fn planar_rotation(plan: &Plan, binding: &BindingsRow) -> Option<f32> {
    if !rotates(binding) {
        return None;
    }
    let value = crate::literal_value(plan, binding)?;
    planar_degrees(rotation_value(plan, &value)?)
}

/// Affine presenters turn a negative z axis into the opposite angle.
pub fn planar_degrees(([x, y, z], angle): ([f32; 3], f32)) -> Option<f32> {
    (x == 0. && y == 0.).then_some(if z < 0. { -angle } else { angle })
}

/// A box whose resting style can move its pixels away from its layout.
/// A shape inside an SVG applies its own transform in the drawing.
pub fn transforms_box(plan: &Plan, node: &NodesRow) -> bool {
    !crate::sites::svg_part(node) && node_bindings(plan, node).any(|b| transform_binding(&b))
}

/// Whether a binding can move a box without changing layout.
pub fn transform_binding(b: &BindingsRow) -> bool {
    matches!(
        b.style_id(),
        Some(
            StyleId::Scale
                | StyleId::Translate
                | StyleId::TranslatePercent
                | StyleId::Rotate
                | StyleId::Transform
        )
    )
}

impl Presentation {
    pub fn styled(self) -> bool {
        self.continuous || self.touch != 0 || self.transitions != 0 || self.target
    }

    fn timing(row: &Transition) -> Option<TransitionTiming> {
        let t = row.native()?;
        let [x1, y1, x2, y2] = t.points;
        Some(TransitionTiming {
            curve: t.curve,
            duration: t.duration,
            delay: t.delay,
            stiffness: t.stiffness,
            damping: t.damping,
            mass: t.mass,
            x1,
            y1,
            x2,
            y2,
        })
    }

    /// A gesture on the Android canvas moves with its own spring unless it has a timing. Record a
    /// `transition` that is always `none` as the disabled timings that a bound `none` selects.
    fn keep_none(
        &mut self,
        plan: &Plan,
        binding: &BindingsRow,
        requires_gesture: Option<&NodesRow>,
    ) {
        const MOVES: u32 = 1 | 4 | 128;
        let none = crate::binding_closed_values(plan, binding, |value| {
            (transition_text(&value)?.eq_ignore_ascii_case("none")).then_some(())
        });
        if none.is_some() && requires_gesture.is_none_or(|node| may_have_gesture(plan, node)) {
            let disabled = TransitionTiming {
                curve: u32::MAX,
                ..Default::default()
            };
            (self.timing[0], self.timing[2], self.rotate) = (disabled, disabled, disabled);
            self.transitions |= MOVES;
        }
    }

    fn layout_transition(&mut self, text: &str) -> Option<()> {
        let rows = transitions(text)?;
        self.transitions &= !16;
        if let Some(row) = rows.matching(Property::Layout) {
            self.layout = Self::timing(row)?;
            self.transitions |= 16;
        }
        Some(())
    }

    fn css(&mut self, plan: &Plan, b: &BindingsRow, parse: StyleLink, choices: bool) -> Option<()> {
        let mut first: Option<CssList> = None;
        crate::binding_closed_values(plan, b, |value| {
            if transition_text(&value)? == "none" {
                return Some(());
            }
            let Declaration::Transition(list) = parse(plan, b, &value)? else {
                return None;
            };
            match &first {
                Some(base) => (base.compatible(&list)
                    && (choices || base.layer().eq(list.layer())))
                .then_some(()),
                None => {
                    first = Some(list);
                    Some(())
                }
            }
        })?;
        self.transitions &= 16;
        if let Some(list) = first {
            list.apply(self);
        }
        Some(())
    }

    fn style(&mut self, plan: &Plan, b: &BindingsRow, parse: Option<StyleLink>) -> Option<()> {
        let id = StyleId::from_bit(b.id.into())?;
        if let Some(edge) = slop_edge(id) {
            let value = crate::literal_value(plan, b)?;
            let length = match value {
                Value::Number(n) => n as f32,
                _ => crate::computed::parse_pixel_length_open(value.as_str()?)?,
            };
            if !length.is_finite() {
                return None;
            }
            self.slop[edge] = length.max(0.);
            return Some(());
        }
        if id == StyleId::Transition {
            return self.css(plan, b, parse?, true);
        }
        let literal = b.direct_text(plan);
        if id == StyleId::LayoutTransition {
            if let Some(text) = literal {
                return self.layout_transition(text);
            }
            let mut first: Option<(u32, TransitionTiming)> = None;
            crate::code::closed_values(plan, b, |value| {
                let text = transition_text(&value)?;
                if text == "none" {
                    return Some(());
                }
                let mut arm = Presentation::default();
                arm.layout_transition(text)?;
                if let Some((bits, layout)) = first {
                    arm.layout.duration = layout.duration;
                    if arm.transitions != bits || arm.layout != layout {
                        return None;
                    }
                } else {
                    first = Some((arm.transitions, arm.layout));
                }
                Some(())
            })?;
            let (bits, layout) = first.unwrap_or_default();
            self.layout = layout;
            self.transitions = (self.transitions & !16) | bits;
            return Some(());
        }
        let text = literal?;
        match id {
            StyleId::ScrollBehavior => {
                self.smooth_scroll = match text {
                    "smooth" => true,
                    "auto" => false,
                    _ => return None,
                }
            }
            StyleId::TouchAction => {
                self.touch = match text {
                    "auto" => 0,
                    "none" => 1,
                    "manipulation" => 32,
                    _ if text.ends_with("pinch-zoom") => return None,
                    _ => pan_policy(open_pans(text)?),
                }
            }
            StyleId::CornerShape => {
                self.continuous = match text {
                    "squircle" | "-exact-continuous" => true,
                    "round" => false,
                    _ => return None,
                }
            }
            _ => return None,
        }
        Some(())
    }
}

#[derive(PartialEq)]
enum Angles {
    Still,
    Moving,
    // The mount must prove the expression returns a number.
    Degrees,
}

fn angles<const SELECT: u32>(plan: &Plan, b: &BindingsRow, planar: bool) -> Option<Angles> {
    let ty = crate::direct(&plan.code_at(b.expr), Opcode::LoadDerive)
        .map(|id| plan.derives[id as usize].ty);
    let mut moves = false;
    let mut check = |value: Value| {
        if ty.is_some_and(|ty| !value.conforms(plan, ty)) {
            return None;
        }
        if matches!(value, Value::Option(None)) {
            return Some(());
        }
        let rotation = rotation_value(plan, &value)?;
        moves |= if planar {
            planar_degrees(rotation)? % 360. != 0.
        } else {
            rotation.1 != 0.
        };
        Some(())
    };
    if let Some(value) = crate::literal_value(plan, b) {
        check(value)?;
    } else if SELECT & BOUND_STYLE != 0 {
        // An invalid literal in a closed choice must never fall back to numeric paint.
        let mut valid = true;
        let closed = crate::code::guarded_values::<SELECT>(plan, b, |value| {
            valid &= check(value).is_some();
            Some(())
        });
        if !valid {
            return None;
        }
        if closed.is_none() {
            return (SELECT & DEGREES != 0).then_some(Angles::Degrees);
        }
    } else {
        return None;
    }
    Some(if moves { Angles::Moving } else { Angles::Still })
}

/// Whether every angle a binding can give turns the box about the axis that points at the reader.
pub fn turns_flat(plan: &Plan, b: &BindingsRow) -> bool {
    angles::<ROTATION_GUARDS>(plan, b, true).is_some()
}

/// Whether only the condition refuses a rotation that chooses between literal flat angles.
pub fn refuses_condition(plan: &Plan, site: crate::AdmissionSite) -> bool {
    use Angles::{Moving, Still};
    let crate::AdmissionSite::NodeBinding(node, id) = site else {
        return false;
    };
    let b = plan.binding(id);
    crate::literal_value(plan, &b).is_none()
        && matches!(
            angles::<ROTATION_GUARDS>(plan, &b, true),
            Some(Moving | Still)
        )
        && !scalar_choice::<ROTATION_GUARDS>(plan, plan.node(node).arm, &b, true, false)
}

pub fn uikit_carries(plan: &Plan, binding: &BindingsRow) -> bool {
    if binding.is_style(StyleId::Transition) {
        return transition_supported(plan, binding, AdmissionHost::UIKit, css_declaration);
    }
    carries(plan, binding)
}

pub fn carries(plan: &Plan, binding: &BindingsRow) -> bool {
    binding.kind == BindingKind::Style
        && (binding.id == StyleId::Scale as u16
            || (resolves_policy(binding)
                && Presentation::default()
                    .style(plan, binding, Some(css_declaration))
                    .is_some()))
}

/// The duration in seconds that a mount's layout timing text selects.
pub fn layout_duration(text: &str) -> Option<f32> {
    let mut policy = Presentation::default();
    policy.layout_transition(text)?;
    (policy.transitions & 16 != 0).then_some(policy.layout.duration)
}

fn layout_policy(plan: &Plan, binding: &BindingsRow) -> Option<Presentation> {
    if !binding.is_style(StyleId::LayoutTransition) {
        return None;
    }
    let mut policy = Presentation::default();
    policy.style(plan, binding, None)?;
    Some(policy)
}

/// A layout declaration that can move a box selects the Android presenter.
pub fn uses_layout_motion(plan: &Plan) -> bool {
    plan.bindings
        .unique_iter()
        .any(|b| layout_policy(plan, &b).is_some_and(|p| p.transitions & 16 != 0))
}

/// A full turn leaves the canvas at identity, even in a computed arm.
pub fn uses_planar_rotation(plan: &Plan) -> bool {
    plan.bindings.unique_iter().any(|b| {
        b.is_style(StyleId::Rotate)
            && matches!(
                angles::<ROTATION_GUARDS>(plan, &b, true),
                Some(Angles::Moving | Angles::Degrees)
            )
    })
}

pub(crate) fn android_motion_refusal(
    plan: &Plan,
    b: &BindingsRow,
    turns: impl FnOnce() -> bool,
    box_moves: impl FnOnce() -> bool,
) -> Option<&'static str> {
    let style = b.style_id()?;
    match style {
        StyleId::LayoutTransition => layout_policy(plan, b)
            .is_none_or(|p| p.transitions & 16 != 0 && !box_moves())
            .then_some("value.style.layout_transition"),
        // The paint unit checks the choices on a box that turns. Others need a fixed identity.
        StyleId::Rotate | StyleId::RotateAxis => {
            if planar_rotation(plan, b).is_some_and(|angle| angle % 360. == 0.) || turns() {
                return None;
            }
            Some(if style == StyleId::Rotate {
                "value.style.rotate"
            } else {
                "value.style.rotate_axis"
            })
        }
        _ => None,
    }
}

/// AppKit plays box geometry, height, planar transforms, opacity and background color on native
/// layers.
pub fn transition_supported(
    plan: &Plan,
    binding: &BindingsRow,
    host: AdmissionHost,
    parse: StyleLink,
) -> bool {
    let mut policy = Presentation::default();
    let valid = if binding.id == StyleId::Transition as u16 {
        policy.css(plan, binding, parse, host != AdmissionHost::AppKit)
    } else {
        policy.style(plan, binding, None)
    };
    valid.is_some()
        && (host != AdmissionHost::AppKit
            || policy.transitions & !(LIST_TRANSITION | 128 | 64 | 16 | 0b1111) == 0)
}

pub fn drag(plan: &Plan, handle: NodesId, photo: bool) -> Option<(NodesId, u32)> {
    let node = plan.node(handle);
    let (prop, release) = if photo {
        (PropId::TransformDragFor, EventKind::Transformrelease)
    } else {
        (PropId::HeightDragFor, EventKind::Heightrelease)
    };
    let name = literal_prop(plan, &node, prop)?;
    let hears = |kind| node.handlers.iter().any(|h| plan.handler(h).event == kind);
    if !hears(release) || (photo && !hears(EventKind::Transformgeometry)) {
        return None;
    }
    let mut parent = handle;
    let mut found = None;
    for depth in 1..=plan.nodes.len() as u32 {
        let Some(id) = enclosing(plan, parent) else {
            break;
        };
        parent = id;
        if literal_prop(plan, &plan.node(id), PropId::Id) == Some(name) {
            if found.is_some() || (photo && enclosing(plan, id).is_none()) {
                return None;
            }
            found = Some((id, depth));
        }
    }
    found
}

/// Photo drags use an unrotated coordinate system from the handle to the root.
/// The target receives translation and scale from the gesture presenter.
fn photo_rotation<const SELECT: u32>(
    plan: &Plan,
    handle: NodesId,
) -> Option<(NodesId, BindingsId)> {
    crate::ancestor_nodes(plan, Some(handle), None)
        .into_iter()
        .find_map(|node| {
            let bindings = plan.node(node).bindings;
            let (id, angle) = bindings
                .iter()
                .map(|id| (id, plan.binding(id)))
                .filter(|(_, b)| b.is_style(StyleId::Rotate))
                .last()?;
            (angles::<SELECT>(plan, &angle, false) != Some(Angles::Still)).then_some((node, id))
        })
}

/// A missing, ambiguous or computed target must not leave an inert handle.
pub fn invalid_handles(plan: &Plan) -> impl Iterator<Item = (u32, &'static str)> + '_ {
    plan.nodes.iter().enumerate().filter_map(|(i, node)| {
        let prop = |id: PropId| node_bindings(plan, &node).any(|b| b.is_prop(id));
        let photo = prop(PropId::TransformDragFor);
        let sheet = prop(PropId::HeightDragFor);
        let geometry = node
            .handlers
            .iter()
            .any(|h| plan.handler(h).event == EventKind::Transformgeometry);
        let handle = NodesId(i as u32);
        match (photo, sheet, geometry) {
            (false, false, false) => None,
            (false, true, false) => drag(plan, handle, false)
                .is_none()
                .then_some((handle.0, "heightDragFor")),
            (true, false, true) if drag(plan, handle, true).is_some() => {
                photo_rotation::<ROTATION_GUARDS>(plan, handle).map(|(node, _)| (node.0, "rotate"))
            }
            _ => Some((handle.0, "transformDragFor")),
        }
    })
}

/// Count writes a grouped edge on its text. Row separators and titles are implied.
fn grouped_count(b: &BindingsRow) -> bool {
    b.written && b.is_prop(PropId::GroupedRowSeparator)
}

fn section_button(plan: &Plan, id: NodesId) -> bool {
    enclosing(plan, id).is_some_and(|header| crate::Site::section_header(plan, header))
}

pub fn has_section_disclosures(plan: &Plan) -> bool {
    plan.nodes.iter().enumerate().any(|(i, node)| {
        node_bindings(plan, &node).any(|b| b.is_prop(PropId::AccessibilityExpanded))
            && section_button(plan, NodesId(i as u32))
    })
}

pub fn has_grouped_counts(plan: &Plan) -> bool {
    plan.bindings.unique_iter().any(|b| grouped_count(&b))
}

pub use crate::translate::grouped_margin;

pub fn has_grouped_rows(plan: &Plan) -> bool {
    plan.bindings.unique_iter().any(|b| grouped_row(&b))
}

pub fn grouped_row(b: &BindingsRow) -> bool {
    !b.written && b.is_prop(PropId::GroupedRowSeparator)
}

pub use literals::optional_sidebar;

fn generated_delete(plan: &Plan, b: &BindingsRow) -> bool {
    !b.written && b.is_prop(PropId::SwipeTrailing) && swipe_group(plan, b).is_none()
}

pub fn has_grouped_delete(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        let bindings = || node_bindings(plan, &node);
        bindings().any(|b| generated_delete(plan, &b)) && bindings().any(|b| grouped_row(&b))
    })
}

// A leading grouped symbol has a reserved slot. UIKit supplies the glyph
// size only while the author leaves its fitting and typography to the cell.
fn list_symbol(plan: &Plan, node: &NodesRow) -> bool {
    if node.node_type != exact_schema::NodeType::Image as u8 {
        return false;
    }
    let mut leading = false;
    for b in node_bindings(plan, node) {
        use exact_schema::StyleId::*;
        match b.style_id() {
            Some(Width | Height | FontSize | FontWeight | ObjectFit) if b.written => return false,
            Some(Width) => leading = b.direct_text(plan) == Some("-exact-grouped-symbol-width"),
            _ => {}
        }
    }
    leading
}

fn readable(plan: &Plan, b: &BindingsRow) -> bool {
    !b.written
        && b.is_style(StyleId::PaddingRight)
        && b.direct_text(plan) == Some(exact_schema::metrics::READABLE_ROW_INSET)
}

/// Marks a section button whose disclosure follows the row direction.
pub const SECTION_DISCLOSURE: u32 = 1 << 12;

/// Marks the title that the separator under its grouped row starts at.
pub const GROUPED_TITLE: u32 = 1 << 31;

/// Shifts an edge's bit to the one that says its border is computed, so the mounted row decides
/// whether the author has the edge. The scene never carries these bits.
pub const GROUPED_ASKED: u32 = 28;

fn grouped_background(plan: &Plan, binding: &BindingsRow) -> Option<u32> {
    let role = binding.direct_text(plan)?;
    let flag = match role {
        "-exact-grouped-background" => 32,
        "-exact-secondary-grouped-background" => 64,
        _ => return None,
    };
    let overridden = plan
        .theme
        .iter()
        .any(|row| plan.str(row.role).eq_ignore_ascii_case(role));
    (!overridden).then_some(flag)
}

fn grouped_edges(plan: &Plan, node: &NodesRow, uikit: bool) -> u32 {
    use exact_schema::StyleId::*;
    let (mut edges, mut asked) = (1, 0);
    for b in node_bindings(plan, node) {
        if uikit && generated_delete(plan, &b) {
            edges |= 16;
        } else if b.written {
            let edge = match b.style_id() {
                Some(BorderWidthTop | BorderStyleTop) => 2,
                Some(BorderWidthBottom | BorderStyleBottom) => 4,
                Some(BackgroundImage) => {
                    edges |= 4;
                    continue;
                }
                _ => continue,
            };
            if crate::literal_value(plan, &b).is_some() {
                edges |= edge;
            } else {
                asked |= edge;
            }
        }
    }
    edges | asked | (asked & !edges) << GROUPED_ASKED
}

/// The edges of a row that a line can stand under, or [`GROUPED_TITLE`] for the title it starts
/// at. A host that draws its own lines reads them from here.
pub fn row_edges(plan: &Plan, node: &NodesRow) -> Option<u32> {
    let mark = node_bindings(plan, node).find(grouped_row)?;
    Some(match crate::literal_value(plan, &mark) {
        Some(Value::Bool(false)) => GROUPED_TITLE,
        _ => grouped_edges(plan, node, false),
    })
}

pub fn resolve(plan: &Plan) -> Policies {
    resolve_with(plan, Some(css_declaration))
}

pub(crate) fn resolve_with(plan: &Plan, parse: Option<StyleLink>) -> Policies {
    resolve_for(plan, parse, AdmissionHost::CURRENT)
}

/// The literal raster resolution of an offscreen report (LLP 1069.003).
pub fn template_scale(plan: &Plan, node: &NodesRow) -> Option<u32> {
    crate::sites::report_scale(crate::literal_text(plan, node, PropId::SemanticTag)?)
}

pub fn resolve_for(plan: &Plan, parse: Option<StyleLink>, host: AdmissionHost) -> Policies {
    use exact_schema::StyleId::{BackgroundColor, BorderWidthTop, CornerShape};
    let uikit = matches!(host, AdmissionHost::UIKit | AdmissionHost::Portable);
    let mut rows = BTreeMap::<u32, Presentation>::new();
    let selection = crate::uses_selection_group(plan, uikit);
    let grouped = host == AdmissionHost::UIKit && has_grouped_rows(plan);
    let canvas = host.presenter() == AdmissionHost::AndroidCanvas;
    let stops_pan = hears_pan(plan) && plan.strings.iter().any(|s| s == PAN_START);
    let mut photos = Vec::new();
    for (i, node) in plan.nodes.iter().enumerate() {
        // A part of a drawing has no box to present.
        if crate::sites::svg_part(&node) {
            continue;
        }
        let mut row = Presentation::default();
        let mut transition = None;
        let mut scale = None;
        for b in node_bindings(plan, &node) {
            if (uikit || host == AdmissionHost::AppKit) && b.is_prop(PropId::SemanticTag) {
                scale = b.direct_text(plan).and_then(crate::sites::report_scale);
            }
            if (uikit || host == AdmissionHost::AppKit)
                && b.is_prop(PropId::ListStyle)
                && (b.direct_text(plan) == Some("sidebar")
                    || uikit && !plan.route_inspectors.is_empty() && !plan.route_splits.is_empty())
            {
                row.grouped_edges |= 1 << 13;
            }
            if uikit && readable(plan, &b) {
                // The scroll owns the line. Its cell can be inside a wrapper or disclosure.
                let cell = NodesId(i as u32);
                let mut path = core::iter::successors(Some(cell), |&id| enclosing(plan, id));
                if let Some(id) = path.find(|&id| {
                    node_bindings(plan, &plan.node(id)).any(|b| {
                        grouped_row(&b) && crate::literal_value(plan, &b) == Some(Value::Bool(true))
                    })
                }) {
                    rows.entry(id.0).or_default().grouped_edges |= 8;
                    if id != cell && has_swipe(plan, &plan.node(id)) {
                        row.grouped_edges |= 8;
                    }
                }
            }
            if matches!(
                host,
                AdmissionHost::UIKit | AdmissionHost::AppKit | AdmissionHost::Portable
            ) && b.is_prop(PropId::AccessibilityExpanded)
                && section_button(plan, NodesId(i as u32))
            {
                row.grouped_edges |= SECTION_DISCLOSURE;
            } else if let Some(edges) = swipe_group(plan, &b) {
                row.grouped_edges |= edges;
            } else if matches!(
                host,
                AdmissionHost::UIKit | AdmissionHost::AppKit | AdmissionHost::Portable
            ) && grouped_count(&b)
            {
                row.grouped_edges |= 1 << 11;
            } else if grouped_row(&b) {
                row.grouped_edges |= if crate::literal_value(plan, &b) == Some(Value::Bool(false)) {
                    GROUPED_TITLE
                } else {
                    grouped_edges(plan, &node, uikit)
                };
            } else if grouped && b.written && b.is_style(BackgroundColor) {
                row.grouped_edges |= grouped_background(plan, &b).unwrap_or_default();
            } else if host == AdmissionHost::UIKit
                && !b.written
                && matches!(b.style_id(), Some(BackgroundColor | BorderWidthTop))
            {
                row.grouped_edges |= match b.direct_text(plan) {
                    Some("-exact-grouped-ground" | "-exact-grouped-page-ground") => 32,
                    Some("-exact-grouped-card-fill") => 64,
                    Some("-exact-grouped-edge-width") => 128,
                    _ => 0,
                };
            } else if host == AdmissionHost::UIKit && !b.written && b.is_style(CornerShape) {
                // The iOS column of this metric is the continuous curve.
                let card = "-exact-grouped-card-corner-shape";
                row.continuous = b.direct_text(plan) == Some(card);
            } else if !resolves_policy(&b) {
                continue;
            } else if b.kind == BindingKind::Style {
                if row.style(plan, &b, parse).is_none()
                    && ANDROID
                    && canvas
                    && b.is_style(StyleId::TouchAction)
                {
                    if let Some(open) = b.direct_text(plan).and_then(open_pans) {
                        // Bit 5 tells `pinch-zoom` from `none` for a `scroll` that zooms.
                        row.touch = pan_policy(open) | u32::from(open == 0) << 5;
                    }
                }
                if canvas && b.is_style(StyleId::Transition) {
                    transition = Some(b);
                }
            } else {
                let photo = b.id == PropId::TransformDragFor as u16;
                if let Some((target, depth)) = drag(plan, NodesId(i as u32), photo) {
                    rows.entry(target.0).or_default().target = true;
                    if canvas && photo {
                        photos.push(target);
                    }
                    row.depth = depth;
                    row.photo = photo;
                }
            }
        }
        if uikit && list_symbol(plan, &node) {
            row.grouped_edges |= 8;
        } else if let Some(scale) = scale {
            row.grouped_edges |= scale << 14;
        }
        // Only a `scroll` that zooms tells `manipulation` from `auto`.
        if row.touch == 32 && !node_bindings(plan, &node).any(|b| b.is_prop(PropId::MaxZoom)) {
            row.touch = 0;
        }
        // Without a layout transition of its own, a shared element flies on Android. Only a policy
        // tells the host that the element turns its motion off (LLP 1013.000 D2).
        if canvas
            && node_bindings(plan, &node).any(|b| b.is_style(StyleId::LayoutTransition))
            && node_bindings(plan, &node).any(|b| b.is_prop(PropId::SharedElement))
        {
            row.transitions |= 16;
        }
        if let Some(binding) = transition.filter(|_| row.transitions & !16 == 0) {
            row.keep_none(plan, &binding, Some(&node));
        }
        let hears = |event| {
            node.handlers
                .iter()
                .any(|id| plan.handler(id).event == event)
        };
        if hears(EventKind::Pan) {
            row.touch |= 4;
            if hears(EventKind::Panrelease) {
                row.touch |= 8;
            }
            if hears(EventKind::Pancancel) {
                row.touch |= 16;
            }
        } else if stops_pan
            && dataset_key::<false>(plan, &node, PAN_START, None) != Some(DatasetKey::Absent)
        {
            // The engine reads whether the value is `none` now.
            row.touch |= PAN_STOP;
        }
        if selection {
            let id = NodesId(i as u32);
            row.selection = crate::style_selection::selection_boundary(plan, id, uikit);
            // An explicit AppKit reader owns its text even inside a selectable box.
            if host == AdmissionHost::AppKit
                && node.node_type == exact_schema::NodeType::Text as u8
                && node_bindings(plan, &node).any(|b| crate::selection_binding(plan, &b))
            {
                row.selection = Some(true);
            }
        }
        if row.styled()
            || row.smooth_scroll
            || row.slop != [0.; 4]
            || row.depth != 0
            || row.selection.is_some()
            || row.grouped_edges != 0
        {
            let entry = rows.entry(i as u32).or_default();
            row.target = entry.target;
            row.grouped_edges |= entry.grouped_edges;
            *entry = row;
        }
    }
    for id in photos {
        let node = plan.node(id);
        let timings = node_bindings(plan, &node).filter(|b| b.is_style(StyleId::Transition));
        if let Some(binding) = timings.last() {
            rows.entry(id.0)
                .or_default()
                .keep_none(plan, &binding, None);
        }
    }
    rows.into_iter().collect()
}

/// The list presenter carries the pivot even when the resting list is identity.
/// Every choice must select it, or the scale correction could replace a translation.
pub fn list_pivot(plan: &Plan, node: &NodesRow) -> bool {
    node_bindings(plan, node).any(|b| {
        b.is_style(StyleId::Transform)
            || (b.is_style(StyleId::Animation) || b.is_style(StyleId::ExitAnimation))
                && crate::binding_closed_values(plan, &b, |v| {
                    let animations = crate::paint::named_animations(plan, v.as_str()?.trim())?;
                    animations
                        .0
                        .iter()
                        .any(|a| a.keyframes.transforms().next().is_some())
                        .then_some(())
                })
                .is_some()
    })
}

/// A scale uses the translation channel to keep its pivot still. A separately
/// authored translation or gesture must retain its own timing and position.
pub fn scale_origin(plan: &Plan, node: &NodesRow, b: &BindingsRow) -> bool {
    b.is_style(StyleId::TransformOrigin)
        && crate::direct(&plan.code_at(b.expr), Opcode::Str).is_some()
        && !may_have_gesture(plan, node)
        && (list_pivot(plan, node)
            || !node_bindings(plan, node).any(|b| {
                rotates(&b)
                    || b.is_style(StyleId::LayoutTransition)
                    || (b.kind == BindingKind::Style
                        && crate::paint::translate_kind(b.id).is_some())
            }))
}

pub fn has_gesture(plan: &Plan, node: &NodesRow) -> bool {
    gesture_owner::<false>(plan, node).is_some_and(|key| key != DatasetKey::Absent)
}

/// An opaque dataset can still publish a gesture. Keep the bridge available
/// and leave its translation channel free.
pub fn may_have_gesture(plan: &Plan, node: &NodesRow) -> bool {
    gesture_owner::<false>(plan, node) != Some(DatasetKey::Absent)
}

/// A gesture row takes the transform while its key is present. NativeProps
/// omits an absent optional value, so a changing gesture can need both presenters.
pub fn uses_box_transform(plan: &Plan, node: &NodesRow, vector: bool) -> bool {
    // A part of a drawing has no box to move.
    if crate::sites::svg_part(node) {
        return false;
    }
    let (mut rotation, mut scale) = (None, None);
    for b in node_bindings(plan, node) {
        if resolves_policy(&b) && !b.is_style(StyleId::ScrollBehavior) {
            return true;
        }
        if b.is_style(StyleId::Rotate) {
            rotation = Some(b);
        } else if !vector && b.is_style(StyleId::Scale) {
            scale = Some(b);
        }
    }
    let moves = rotation
        .is_some_and(|b| angles::<ROTATION_GUARDS>(plan, &b, false) != Some(Angles::Still))
        || scale.is_some_and(
            |b| !matches!(crate::literal_value(plan, &b), Some(Value::Number(n)) if n as f32 == 1.),
        );
    moves && gesture_owner::<true>(plan, node) != Some(DatasetKey::Present)
}

/// A decoded dataset can supply the serialized value directly. An open
/// string cannot establish which presenter owns the transform.
/// Only product selection needs to prove that a key is always present.
fn gesture_owner<const PRESENCE: bool>(plan: &Plan, node: &NodesRow) -> Option<DatasetKey> {
    dataset_key::<PRESENCE>(plan, node, GESTURE, None)
}

const GESTURE: &str = "exact-gesture";
const MARKDOWN_LINKS: &str = "markdown-links";

const FRAME_SIZING: &str = "exact-frame-sizing";

/// Whether an `iframe` takes the height of its document, with `frame-sizing="content-height"`.
pub fn fits_document(plan: &Plan, node: &NodesRow) -> bool {
    let sizing = dataset_key::<false>(plan, node, FRAME_SIZING, Some("content-height"));
    sizing == Some(DatasetKey::Present)
}

/// Whether [`fits_document`] holds and the dataset says nothing else.
#[cfg(not(exact_core_no_std))]
pub fn only_fits_document(plan: &Plan, node: &NodesRow) -> bool {
    fits_document(plan, node) && crate::page_motion::only_keys(plan, node, [FRAME_SIZING])
}

/// Whether the dataset of `node` can say where its `pan` starts.
#[cfg(not(exact_core_no_std))]
pub fn starts_pan_at_side(plan: &Plan, node: &NodesRow) -> bool {
    may_have_dataset_key(plan, node, "exact-pan-start")
}

/// A data value may spell the reserved key. Only fall back to the string pool
/// when the other bindings make the dataset opaque.
pub fn field_graphemes(plan: &Plan, node: &NodesRow) -> bool {
    const KEY: &str = "exact-maxlength-boundary";
    match dataset_key::<false>(plan, node, KEY, Some("grapheme")) {
        Some(key) => key == DatasetKey::Present,
        None => plan.strings.iter().any(|s| s == KEY),
    }
}

pub fn uses_paragraph_links(plan: &Plan, host: AdmissionHost) -> bool {
    crate::paragraph_readers::<{ u32::MAX }>(plan, host).any(|id| {
        let node = plan.node(id);
        node_bindings(plan, &node).any(|b| {
            b.is_prop(PropId::Markup)
                && crate::native_tables::literal_string(plan, b.expr) != Some("none")
        }) && dataset_key::<false>(plan, &node, MARKDOWN_LINKS, Some("true"))
            != Some(DatasetKey::Absent)
    })
}

/// Fixed values of `data-pane-layout`. An axis limits which folds divide an overlay.
/// In other poses the first pane overlaps the second. A fitted split asks for the
/// second pane's content height when stacked and leaves the axis to UIKit.
pub const PANE_LAYOUTS: [&str; 9] = [
    "automatic",
    "split",
    "split fit",
    "horizontal",
    "vertical",
    "vertical-fit",
    "overlay",
    "overlay horizontal",
    "overlay vertical",
];

/// Both iOS diagnostics and live datasets admit the same pane layouts.
pub fn native_pane_layout(layout: &str) -> bool {
    if PANE_LAYOUTS.contains(&layout) {
        return true;
    }
    if let Some(edges) = layout.strip_prefix("overlay ") {
        let mut words = edges.split_ascii_whitespace();
        let mut edge = || {
            matches!(
                words.next(),
                Some("top" | "bottom" | "leading" | "trailing")
            )
        };
        return edge() && edge() && words.next().is_none();
    }
    fn ordered(range: &str) -> bool {
        let mut words = range.split_ascii_whitespace();
        let mut last = 0.;
        for _ in 0..3 {
            let Some(value) = words
                .next()
                .and_then(|word| word.strip_suffix('%')?.parse::<f64>().ok())
            else {
                return false;
            };
            if !(last..=100.).contains(&value) {
                return false;
            }
            last = value;
        }
        words.next().is_none()
    }
    layout
        .strip_prefix("automatic ")
        .and_then(|ranges| ranges.split_once('/'))
        .is_some_and(|(width, height)| ordered(width) && ordered(height))
}

pub fn uses_native_panes(dataset: &str) -> bool {
    let layout = exact_core_eval::native_props::string_property(dataset, "pane-layout");
    layout.as_deref().is_none_or(native_pane_layout)
}

pub fn fits_secondary_pane(dataset: &str) -> bool {
    matches!(
        exact_core_eval::native_props::string_property(dataset, "pane-layout").as_deref(),
        Some("split fit" | "vertical-fit")
    )
}

pub fn gesture_spec(dataset: &str) -> Option<String> {
    exact_core_eval::native_props::string_property(dataset, GESTURE)
}

const ANDROID: bool = cfg!(any(not(exact_core_product), exact_android_canvas));

/// The directions in which the page may scroll from an element with this `touch-action`: 1 for
/// left, 2 for right, 4 for up and 8 for down. They name the way the page goes, so `pan-right` is
/// a finger that moves left. `pinch-zoom` alone leaves none. None when the value has no `pan-` word
/// or `pinch-zoom`.
pub fn open_pans(touch_action: &str) -> Option<u32> {
    let mut open = 0;
    for word in touch_action.split(' ') {
        open |= match word {
            "pan-left" => 1,
            "pan-right" => 2,
            "pan-x" => 3,
            "pan-up" => 4,
            "pan-down" => 8,
            "pan-y" => 12,
            _ => 0,
        };
    }
    (open != 0 || touch_action == "pinch-zoom").then_some(open)
}

/// The bits of [`Presentation::touch`] for a set of [`open_pans`]. Bit 0 closes right, and bit 1
/// tells down from right. Bit 8 tells left from right, and bit 9 tells up from down. Without bits
/// 8 and 9 the values are those of `auto`, `none`, `pan-x` and `pan-y`.
fn pan_policy(open: u32) -> u32 {
    let closed = |bit: u32| u32::from(open & bit == 0);
    let (left, right, up, down) = (closed(1), closed(2), closed(4), closed(8));
    right | (right ^ down) << 1 | (left ^ right) << 8 | (up ^ down) << 9
}

/// Bits 6 and 7 of the transform's touch policy name the physical side. The high
/// 22 bits carry a positive length rounded to 14 fraction bits. Zero means auto. Bit 6 without a
/// length is `none`: a pan around the element does not start in it.
pub fn pan_start(dataset: &str, rtl: bool) -> u32 {
    let Some(value) = exact_core_eval::native_props::string_property(dataset, PAN_START) else {
        return 0;
    };
    if value == "none" {
        return PAN_STOP;
    }
    let Some((side, length)) = value.split_once(' ') else {
        return 0;
    };
    let edge = match side {
        "left" => 0,
        "right" => 1,
        "top" => 2,
        "bottom" => 3,
        "inline-start" => u32::from(rtl),
        "inline-end" => u32::from(!rtl),
        _ => return 0,
    };
    let Some(px) = length
        .strip_suffix("px")
        .and_then(|n| n.parse::<f32>().ok())
    else {
        return 0;
    };
    if !px.is_finite() || px <= 0.0 {
        return 0;
    }
    let width = ((px.to_bits() + 256) >> 9).clamp(1, f32::MAX.to_bits() >> 9);
    (width << 10) | (edge << 6)
}

/// Whether the condition of `pan=(off ? none : action)` has its pan off.
pub fn pan_off(dataset: &str) -> bool {
    exact_core_eval::native_props::string_property(dataset, "exact-pan").as_deref() == Some("none")
}

/// Whether a gesture of this plan can take its knee from the width of its element, as
/// `knee=25%` does. It can also stand in text that the app puts together, as in `knee=${n}%`.
pub fn percent_knees(plan: &Plan) -> bool {
    plan.strings.iter().any(|text| {
        text.split("knee").skip(1).any(|rest| {
            rest.trim_start().strip_prefix('=').is_some_and(|value| {
                let end = value.find([',', ')']);
                end.is_none_or(|end| value[..end].contains('%'))
            })
        })
    })
}

pub fn markdown_links(dataset: &str) -> bool {
    exact_core_eval::native_props::string_property(dataset, MARKDOWN_LINKS).as_deref()
        == Some("true")
}

/// Keep native captions and precomputed rows on the same whitespace policy.
pub fn append_caption(text: &mut String, raw: &str, space: u8) {
    if matches!(space, 2 | 3) {
        text.push_str(raw);
        return;
    }
    for ch in raw.chars() {
        if !ch.is_ascii_whitespace() || (ch == '\n' && space == 4) {
            text.push(ch);
        } else if !text.is_empty() && !text.ends_with([' ', '\n']) {
            text.push(' ');
        }
    }
}

#[test]
fn pan_start_requires_a_positive_finite_distance() {
    for length in ["0", "-5", "NaN", "inf"] {
        let data = alloc::format!(r#"{{"exact-pan-start":"right {length}px"}}"#);
        assert_eq!(pan_start(&data, false), 0, "{length}");
    }
}

#[test]
fn pan_start_leaves_room_for_the_directions_of_touch_action() {
    for px in [0.1f32, 4., 20.3, 20.5, 1234.56] {
        let start = pan_start(
            &alloc::format!(r#"{{"exact-pan-start":"right {px}px"}}"#),
            false,
        );
        assert_eq!(start & 0x3ff, 1 << 6, "{px}");
        let touch = start | pan_policy(open_pans("pan-left pan-up").unwrap());
        let read = f32::from_bits((touch >> 10) << 9);
        assert!((read - px).abs() <= px / 32768., "{px} became {read}");
    }
}
