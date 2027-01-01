//! The binding bridge decides validity and the meaning of a paint literal. A paint
//! requiring an environment or a colour role has no fixed operand.
use super::super::paint::{
    paints, press_opacity_active, press_scale_active, shape::Radial, Gradient, LinearFill,
    PaintField, PaintOp, LAYERS,
};
use super::{literal_pair, resolve_role_pair, Roles};
use exact_core_plan::{binding_closed_values_with, BindingKey, GUARD_CALLS};
use exact_kernel_style::gradient::GradientKind;
use exact_kernel_style::style::relative;
use exact_kernel_style::svg::filter::{FilterFn, FilterList};
use exact_kernel_style::{ColorValue, Dimension, RowValue, StyleId, StyleProps};
use exact_plan::{BindingsId, BindingsRow, Opcode, Plan, Value};

#[path = "display_corner.rs"]
mod display_corner;

const _: () = {
    assert!(exact_motion::MAX_ANIMATIONS == exact_scene::motion::MAX_ANIMS);
    assert!(exact_motion::MAX_KEYFRAMES == exact_scene::motion::MAX_STOPS);
};

pub(super) fn foreground_blur_radius(filters: &FilterList) -> Option<f32> {
    match filters.0.as_slice() {
        [] => Some(0.),
        [FilterFn::Blur(radius)] if (0. ..=64.).contains(radius) => Some(*radius),
        _ => None,
    }
}

/// The layers of a background, the bottom one holding those above it.
pub(super) fn gradient(
    image: &exact_kernel_style::gradient::BackgroundImage,
    roles: Roles,
    source: impl FnOnce() -> u32,
) -> Option<Option<Gradient>> {
    let Some((bottom, above)) = image.layers().split_last() else {
        return Some(None);
    };
    let source = if image
        .layers()
        .iter()
        .any(|g| g.needs_box() || matches!(g.kind, GradientKind::Conic { .. }))
    {
        source()
    } else {
        0
    };
    let layer = |g| layer(g, source, roles);
    let mut fill = layer(bottom)?;
    if !above.is_empty() {
        let above = above.iter().rev().map(layer).collect::<Option<_>>()?;
        fill = fill.below(above)?;
    }
    Some(Some(fill.into()))
}

/// Whether the native painter can bake this background without the layer
/// reader that places stops after layout.
pub fn single_linear_gradient(css: &str) -> bool {
    exact_kernel_style::gradient::BackgroundImage::check(css).is_ok_and(|image| {
        matches!(image.layers(), [g] if matches!(g.kind, GradientKind::Linear(_))
            && !g.needs_box() && layer(g, 0, Roles::Scene).is_some())
    })
}

/// Bake both appearances once. The host only resolves the current appearance
/// and Core Animation interpolates the kernel's premultiplied ramp.
fn layer(
    g: &exact_kernel_style::gradient::Gradient,
    source: u32,
    roles: Roles,
) -> Option<LinearFill> {
    use exact_color::ramp;
    use exact_kernel_style::gradient::{Direction, StopUnit};
    let (axis, corner) = match g.kind {
        GradientKind::Linear(direction) => direction.axis(),
        GradientKind::Radial { .. } if LAYERS => ([0.; 2], false),
        GradientKind::Conic { from, .. } if LAYERS => Direction::Angle(from).axis(),
        _ => return None,
    };
    let needs_box = g.needs_box();
    if needs_box && !LAYERS
        || !axis.iter().all(|v| v.is_finite())
        || g.stops.iter().any(|s| {
            !s.at.is_finite()
                // Beyond 2^24, binary32 loses whole pixels. Bound the distance before
                // conversion to a percentage of a potentially subpixel line.
                || (s.unit == StopUnit::Px && s.at.abs() > 16_777_216.)
                || (s.unit == StopUnit::Percent && !(0.0..=100.).contains(&s.at))
                || !matches!(
                    s.color,
                    ColorValue::Fixed(_) | ColorValue::LightDark(..) | ColorValue::Wide(_) | ColorValue::Platform(_)
                )
        })
    {
        return None;
    }
    let max_stops = exact_scene::GradientRamp::default().stops.len();
    if g.stops.len() > max_stops {
        return None;
    }
    // A placed layer may extend at either end. A repeating layer spans one period.
    let pad = if needs_box {
        [!g.repeating; 2]
    } else {
        [g.stops.first()?.at > 0., g.stops.last()?.at < 100.]
    };
    let stops = g.stops.iter().map(|s| (s.at.to_bits(), s.unit));
    let stops: Box<[_]> = needs_box.then_some(stops).into_iter().flatten().collect();
    let mut g = g.spaced();
    // Keep authored positions, including both sides of a hard stop. Sampling
    // against the fallback here would give even a transparent neighbour its hue.
    let g_count = g.stops.len();
    let mut names = Vec::new();
    for (index, stop) in g.stops.iter_mut().enumerate() {
        if let ColorValue::Platform(id) = stop.color {
            let colour = exact_kernel_style::style::roles::platform(id)?;
            stop.color = colour.fallback;
            let name = match roles {
                Roles::Accent { macos: true } => colour.macos.as_deref(),
                Roles::Accent { macos: false } => colour.ios.as_deref(),
                _ => None,
            };
            if let Some(name) = name {
                names.resize(g_count, String::new());
                names[index] = name.into();
            }
        }
    }
    let has_wide = g
        .stops
        .iter()
        .any(|s| matches!(s.color, ColorValue::Wide(_)));
    let bake = |dark| {
        if !names.is_empty() {
            // Thinning can remove samples between stops, but must keep both hues
            // at a transparent stop. A platform asset can itself be transparent.
            let split = g
                .stops
                .iter()
                .enumerate()
                .filter(|(i, s)| {
                    (*i > 0 || pad[0])
                        && (*i + 1 < g_count || pad[1])
                        && (!names[*i].is_empty() || s.color.fallback().resolve(dark).a() == 0)
                })
                .count();
            if g_count + usize::from(pad[0]) + usize::from(pad[1]) + split > max_stops {
                return None;
            }
            return Some(
                g.stops
                    .iter()
                    .map(|s| [(s.at / 100.).to_bits(), s.color.fallback().resolve(dark).0])
                    .collect(),
            );
        }
        let resolved: Vec<_> = (g.resolved(dark).iter().map(|&(at, c)| (at, c.0))).collect();
        let ramp = ramp::premultiplied(&resolved);
        (has_wide || ramp.len() <= max_stops).then_some(())?;
        ramp::thinned(&ramp, g.stops.iter().map(|s| s.at / 100.), max_stops)
    };
    let ramps = [bake(false)?, bake(true)?];
    let axis = axis.map(f32::to_bits);
    let fill = match g.kind {
        GradientKind::Radial { circle, size, at } => {
            LinearFill::radial(Radial { circle, size, at }, ramps)?
        }
        GradientKind::Conic { at, .. } => LinearFill::conic(at, axis, ramps, source)?,
        GradientKind::Linear(_) => LinearFill::linear(axis, corner, ramps),
    };
    #[cfg(any(not(exact_core_product), exact_platform_paint))]
    let fill = if names.is_empty() {
        fill
    } else {
        let how = [false, true].map(|dark| {
            g.interpolation(dark)
                .map_or_else(String::new, |how| how.css())
        });
        fill.platform_stops(&[how.join("\0"), names.join("\0")].join("\0"))
    };
    if needs_box {
        return fill.placed_by(stops, g.repeating, source);
    }
    Some(fill)
}

/// The Rust source of a declaration. Only one that needs [`LAYERS`] names their readers.
pub(crate) fn emit_gradient(g: &LinearFill) -> String {
    use std::fmt::Write as _;
    let ramps = format!("[Box::new({:?}),Box::new({:?})]", g.ramps[0], g.ramps[1]);
    let mut out = String::from("exact_core_plan::paint::LinearFill::");
    let _ = match (g.shape(), g.centre()) {
        (Some(shape), _) => write!(
            out,
            "radial({{ use exact_core_plan::paint::shape::{{*, Extent::*, Length::*, RadialSize::*}}; {shape:?} }}, {ramps}).unwrap()"
        ),
        (_, Some(centre)) => write!(
            out,
            "conic({{ use exact_core_plan::paint::shape::Length::*; {centre:?} }}, {:?}, {ramps}, {}).unwrap()",
            g.axis, g.stop_source()
        ),
        _ => write!(out, "linear({:?}, {}, {ramps})", g.axis, g.corner),
    };
    #[cfg(any(not(exact_core_product), exact_platform_paint))]
    if !g.platform.is_empty() {
        let _ = write!(out, ".platform_stops({:?})", g.platform);
    }
    if !g.stops().is_empty() {
        let _ = write!(
            out,
            ".placed_by({{ use exact_core_plan::paint::shape::StopUnit::*; Box::new({:?}) }}, {}, {}).unwrap()",
            g.stops(),
            g.repeats(),
            g.stop_source()
        );
    }
    if !g.above().is_empty() {
        let above: Vec<_> = g.above().iter().map(emit_gradient).collect();
        let _ = write!(out, ".below(Box::new([{}])).unwrap()", above.join(","));
    }
    out
}

fn uses_filter(plan: &Plan, draw: impl Fn(&FilterList) -> bool) -> bool {
    let _theme = (!plan.theme.is_empty()).then(|| super::theme_batch::bind(plan));
    let inactive = |value: Value| {
        if matches!(value, Value::Option(None)) || super::unsets(StyleId::Filter as u16, &value) {
            return Some(());
        }
        (!draw(&FilterList::parse(value.as_str()?)?)).then_some(())
    };
    plan.bindings.unique_iter().any(|b| {
        b.is_style(StyleId::Filter)
            && binding_closed_values_with::<GUARD_CALLS>(plan, &b, true, inactive).is_none()
    })
}

pub fn plan_uses_foreground_blur(plan: &Plan) -> bool {
    uses_filter(plan, |filters| {
        foreground_blur_radius(filters).is_some_and(|r| r > 0.)
    })
}

pub(crate) fn literal_none(p: &Plan, b: &BindingsRow) -> bool {
    p.code_at(b.expr) == [Opcode::None as u8, Opcode::Return as u8]
}

pub(crate) fn active_text(text: &str) -> bool {
    let t = text.trim();
    !t.is_empty()
        && !t.eq_ignore_ascii_case("none")
        && !t.eq_ignore_ascii_case("unset")
        && !t.eq_ignore_ascii_case("initial")
}

pub(crate) const TRANSLATIONS: &[StyleId] = &[
    StyleId::Translate,
    StyleId::TranslatePercent,
    StyleId::TranslateZ,
];

pub(crate) fn has_style_value(p: &Plan, b: &BindingsRow, styles: &[StyleId]) -> bool {
    styles.iter().any(|&id| b.is_style(id)) && !literal_none(p, b)
}

// A dynamic expression can start producing a nonempty value after launch.
fn active_bindings<'a>(
    p: &'a Plan,
    styles: &'a [StyleId],
) -> impl Iterator<Item = BindingsId> + 'a {
    p.bindings.iter().enumerate().filter_map(move |(index, b)| {
        let active = has_style_value(p, &b, styles)
            && crate::literal_value(p, &b).is_none_or(|v| v.as_str().is_some_and(active_text));
        active.then_some(BindingsId(index as u32))
    })
}

/// Shared hosts can draw box shadows independently of UIKit filters.
pub fn plan_uses_box_shadow(p: &Plan) -> bool {
    active_bindings(p, &[StyleId::BoxShadow]).next().is_some()
}

/// Android's optional canvas shadow reader handles both boxes and glyphs.
pub fn plan_uses_canvas_shadow(p: &Plan) -> bool {
    active_bindings(p, &[StyleId::BoxShadow, StyleId::TextShadow])
        .next()
        .is_some()
}

pub fn plan_uses_alpha_shadow(p: &Plan) -> bool {
    active_bindings(p, &[StyleId::TextShadow]).next().is_some()
        || uses_filter(p, |filters| {
            filters
                .0
                .iter()
                .any(|f| matches!(f, FilterFn::DropShadow(..)))
        })
}

pub fn plan_uses_gradient(p: &Plan) -> bool {
    active_bindings(p, &[StyleId::BackgroundImage])
        .next()
        .is_some()
}

/// Whether a background needs more than one linear gradient.
pub fn plan_uses_background_layers(p: &Plan) -> bool {
    let layered = |b: &BindingsRow| paints(p, b, super::parse, LinearFill::layered);
    active_bindings(p, &[StyleId::BackgroundImage]).any(|id| layered(&p.binding(id)))
}

/// Check all three translation styles, including translations owned by a gesture.
pub fn plan_uses_translate(p: &Plan) -> bool {
    active_bindings(p, TRANSLATIONS).next().is_some()
}

/// Whether `p` declares any tactile press-feedback style binding (`press_opacity`,
/// `press_opacity_to`, `press_scale`, `press_background_color`) whose value is not statically a
/// no-op, on a control or on a child that a control names.
pub fn plan_uses_press_feedback(p: &Plan) -> bool {
    press_feedback_bindings(p).next().is_some()
}

pub fn press_feedback_bindings(p: &Plan) -> impl Iterator<Item = BindingsId> + '_ {
    use StyleId::{PressBackgroundColor, PressOpacity, PressOpacityTo, PressScale};
    let active = p.bindings.iter().enumerate().filter(|(_, b)| {
        let Some(id @ (PressOpacity | PressOpacityTo | PressScale | PressBackgroundColor)) =
            b.style_id()
        else {
            return false;
        };
        if literal_none(p, b) {
            return false;
        }
        let Some(val) = crate::literal_value(p, b) else {
            return true;
        };
        if id == PressBackgroundColor {
            return val.as_str().is_none_or(active_text);
        }
        let number = val.as_number().or_else(|| {
            let raw = val.as_str()?;
            exact_core_plan::theme_fixed_number(p, raw).or_else(|| raw.trim().parse().ok())
        });
        let Some(n) = number else {
            return val.as_str().is_none_or(active_text);
        };
        let v = n as f32;
        v.is_finite()
            && match id {
                PressOpacity => press_opacity_active(v),
                PressScale => press_scale_active(v),
                _ => true,
            }
    });
    let named = exact_core_plan::pressed_rows(p).map(|(id, _)| id);
    active
        .map(|(index, _)| BindingsId(index as u32))
        .chain(named)
}

/// Check both entry and exit animations for a potentially active binding.
pub fn plan_uses_animations(p: &Plan) -> bool {
    animation_bindings(p).next().is_some()
}

/// Whether an element can play keyframes after its removal.
pub fn plan_uses_exits(p: &Plan) -> bool {
    active_bindings(p, &[StyleId::ExitAnimation])
        .next()
        .is_some()
}

pub fn animation_bindings(p: &Plan) -> impl Iterator<Item = BindingsId> + '_ {
    active_bindings(p, &[StyleId::Animation, StyleId::ExitAnimation])
}

/// Whether an entry animation can play, so an Android host needs its player.
pub fn plan_uses_entry_keyframes(p: &Plan) -> bool {
    active_bindings(p, &[StyleId::Animation]).next().is_some()
}

/// Only a player that can receive a start needs the session clock.
pub fn plan_uses_animation_start(p: &Plan) -> bool {
    plan_uses_entry_keyframes(p)
        && p.bindings
            .unique_iter()
            .any(|b| has_style_value(p, &b, &[StyleId::AnimationStartTime]))
}

/// Whether an animation can follow a drag instead of the clock. A name that nothing declares
/// counts, because only the code for drags keeps its animation still.
pub fn plan_uses_drag_timelines(p: &Plan) -> bool {
    let mut scrolled = std::collections::BTreeSet::new();
    for b in p.bindings.iter() {
        if b.is_style(StyleId::ScrollTimelineName) || b.is_style(StyleId::ViewTimelineName) {
            exact_core_plan::closed_string_words(p, &b, |name| {
                scrolled.insert(name.trim().to_owned());
            });
        }
    }
    let follows = |b: &BindingsRow| {
        let mut named = false;
        let closed = exact_core_plan::closed_string_words(p, b, |name| {
            named |= name.trim().starts_with("--") && !scrolled.contains(name.trim());
        });
        named || !closed
    };
    plan_uses_entry_keyframes(p)
        && active_bindings(p, &[StyleId::AnimationTimeline]).any(|id| follows(&p.binding(id)))
}

pub(crate) fn has_scroll_container(p: &Plan) -> bool {
    use exact_kernel_style::generated::NodeType;
    p.nodes.iter().any(|node| {
        matches!(
            NodeType::from_wire(node.node_type),
            Some(NodeType::ScrollView | NodeType::List)
        )
    })
}

// A subject need not animate itself. Keep its source if any animation
// can read the name, including from a sibling through timeline-scope.
#[cfg(exact_view_timelines)]
fn reads_view_timeline(plan: &Plan, name: &str) -> bool {
    use exact_core_plan::{binding_closed_values, node_bindings};
    // Without a scroll container the presenter omits the view source reader.
    if !has_scroll_container(plan) {
        return false;
    }
    plan.nodes.iter().any(|node| {
        let can_match = |style, accepts: &dyn Fn(&str) -> bool| {
            node_bindings(plan, &node).any(|b| {
                b.is_style(style)
                    && binding_closed_values(plan, &b, |v| {
                        (!v.as_str().is_some_and(accepts)).then_some(())
                    })
                    .is_none()
            })
        };
        can_match(StyleId::AnimationTimeline, &|s| s.trim() == name)
            && can_match(StyleId::Animation, &active_text)
    })
}

pub(super) fn timeline(
    p: &Plan,
    binding: &BindingsRow,
    value: &Value,
) -> Option<super::super::paint::Timeline> {
    use super::super::paint::Timeline;
    use exact_kernel_style::timeline::{self, Offset, RangeEdge, TimelineScope};
    use exact_scene::motion::{VIEW_X, VIEW_Y};
    timeline::link();
    let mut patch = StyleProps::default();
    let id = super::set_binding_style(&mut patch, binding, value, p).ok()?;
    let position = |found: &dyn Fn(&str) -> bool| {
        let mut parts = p.strings.iter().flat_map(|s| s.split(','));
        parts
            .position(found)
            .and_then(|i| u32::try_from(i + 1).ok())
            .filter(|&id| id < VIEW_Y.min(VIEW_X))
    };
    let offsets = |edges: [Offset; 2]| {
        let mut mask = 0;
        let values = core::array::from_fn(|i| match edges[i] {
            Offset::Px(v) => v.to_bits(),
            Offset::Percent(v) => {
                mask |= 1 << i;
                v.to_bits()
            }
        });
        (values, mask)
    };
    let key = |name: &str| position(&|s| s.trim() == name);
    Some(match id {
        StyleId::AnimationTimeline => {
            let t = &patch.rare.animation_timeline;
            if let Some(anonymous) = t.anonymous() {
                let timeline::Anonymous::View { axis, inset } = anonymous else {
                    return None;
                };
                if inset != Default::default() {
                    return None;
                }
                return Some(Timeline::Consumer(if timeline::reads_x(axis) {
                    VIEW_X
                } else {
                    VIEW_Y
                }));
            }
            if t.clock().is_some() {
                return None;
            }
            Timeline::Consumer(match t.name() {
                Some(n) => key(n)?,
                None => 0,
            })
        }
        #[cfg(exact_view_timelines)]
        StyleId::ViewTimelineName => {
            Timeline::ViewName(match patch.rare.view_timeline_name.0.as_deref() {
                Some(n) if reads_view_timeline(p, n) => key(n)?,
                _ => 0,
            })
        }
        #[cfg(exact_view_timelines)]
        StyleId::ViewTimelineAxis => {
            Timeline::ViewHorizontal(timeline::reads_x(patch.rare.view_timeline_axis))
        }
        #[cfg(exact_view_timelines)]
        StyleId::ViewTimelineInset => {
            let (values, mask) = offsets(
                patch
                    .rare
                    .view_timeline_inset
                    .0
                    .map(|v| v.unwrap_or(Offset::Px(0.))),
            );
            Timeline::ViewInset(values, mask)
        }
        StyleId::ScrollTimelineName => {
            Timeline::Source(match patch.rare.scroll_timeline_name.0.as_deref() {
                Some(n) => key(n)?,
                None => 0,
            })
        }
        StyleId::ScrollTimelineAxis => {
            Timeline::Horizontal(timeline::reads_x(patch.rare.scroll_timeline_axis))
        }
        StyleId::DragTimeline => {
            let t = &patch.rare.drag_timeline;
            let id = match &t.name {
                // Without a consumer, the name stands only in front of its axis.
                Some(n) => key(n)
                    .or_else(|| position(&|s| s.split_ascii_whitespace().next() == Some(n)))?,
                None => 0,
            };
            Timeline::Drag(id, t.axis == timeline::Axis::X)
        }
        StyleId::TimelineScope => Timeline::Scope(match &patch.rare.timeline_scope {
            TimelineScope::None => Box::new([]),
            TimelineScope::All => Box::new([0]),
            TimelineScope::Names(names) => names.split(", ").map(key).collect::<Option<_>>()?,
        }),
        StyleId::AnimationRange => {
            let ends = patch
                .animation_range
                .0
                .unwrap_or([RangeEdge::START, RangeEdge::END]);
            use exact_scene::motion::view_range;
            use timeline::RangeName::*;
            let (values, mut mask) = offsets(ends.map(|edge| edge.offset));
            for (i, edge) in ends.iter().enumerate() {
                let code = match edge.name.unwrap_or(Cover) {
                    Cover => view_range::COVER,
                    Knee => exact_scene::motion::KNEE_RANGE,
                    Contain => view_range::CONTAIN,
                    Entry => view_range::ENTRY,
                    Exit => view_range::EXIT,
                    EntryCrossing => view_range::ENTRY_CROSSING,
                    ExitCrossing => view_range::EXIT_CROSSING,
                };
                mask |= code << (2 + i * 3);
            }
            Timeline::Range(values, mask)
        }
        _ => return None,
    })
}

pub(super) fn parse_keyframe_anim(
    plan: &Plan,
    id: StyleId,
    value: &Value,
) -> Option<super::super::Declaration> {
    exact_core_plan::parse_keyframe_animation(plan, id == StyleId::ExitAnimation, value)
}

pub(crate) fn render_anim_list(list: &super::super::paint::AnimList, lists: bool) -> String {
    use super::super::paint::AnimEasing;
    use std::fmt::Write as _;
    let fmt_easing = |e: &AnimEasing| match e {
        AnimEasing::PiecewiseLinear(stops) => {
            format!("exact_core_plan::paint::AnimEasing::PiecewiseLinear(Box::new({stops:?}))")
        }
        _ => format!("exact_core_plan::paint::AnimEasing::{e:?}"),
    };
    let mut out = String::from("KeyframeAnims(exact_core_plan::paint::AnimList::new(Box::new([");
    for e in list.entries() {
        let _ = write!(
            out,
            "exact_core_plan::paint::AnimEntry {{ name: alloc::borrow::Cow::Borrowed({:?}), duration_ms: {}, delay_ms: {}, iterations: {}, infinite: {}, paused: {}, direction: {}, fill_mode: {}, easing: {}, ",
            &*e.name,
            e.duration_ms,
            e.delay_ms,
            e.iterations,
            e.infinite,
            e.paused,
            e.direction,
            e.fill_mode,
            fmt_easing(&e.easing),
        );
        #[cfg(any(not(exact_core_product), exact_box_transforms))]
        if lists {
            let _ = write!(
                out,
                "transform_stops: {}, transforms: Box::new([",
                e.transform_stops
            );
            for (rest, samples) in &e.transforms {
                let _ = write!(
                    out,
                    "(alloc::borrow::Cow::Borrowed({rest:?}), Box::new({samples:?})),"
                );
            }
            out.push_str("]),");
        }
        out.push_str("stops: Box::new([");
        for s in e.stops.iter() {
            let stop_easing = match &s.easing {
                None => "None".to_owned(),
                Some(se) => format!("Some({})", fmt_easing(se)),
            };
            let _ = write!(
                out,
                "exact_core_plan::paint::AnimStop {{ offset: {}, easing: {}, opacity: {:?}, translate: {:?}, scale: {:?}, rotate: {:?}, background: {:?} }},",
                s.offset,
                stop_easing,
                s.opacity,
                s.translate,
                s.scale,
                s.rotate,
                s.background,
            );
        }
        out.push_str("]) },");
    }
    let _ = write!(out, "]), {}))", list.is_exit());
    out
}

pub(super) fn parse(
    p: &Plan,
    b: &BindingsRow,
    k: StyleId,
    f: PaintField,
    v: &Value,
    allow_roles: Roles,
) -> Option<PaintOp> {
    // The vector catalogue bakes these literals, so the scene carries neither.
    // Admission limits a percentage to a gradient, and a reference to a host that draws one.
    let baked = b.direct_text(p).filter(|&t| v.as_str() == Some(t));
    #[cfg(any(not(exact_core_product), exact_vectors))]
    if let (PaintField::VectorMetric(i @ (0 | 3 | 4)), Some(text)) = (f, baked) {
        let number = text.trim().strip_suffix('%').map(str::parse::<f32>);
        if number.is_some_and(|n| n.is_ok_and(f32::is_finite)) {
            return Some(PaintOp::vector_metric(i, 0));
        }
    }
    // The catalogue also reads the units of a literal `stroke-dashoffset`, and names one it cannot.
    #[cfg(any(not(exact_core_product), exact_vectors))]
    if let (PaintField::VectorMetric(9), Some(_)) = (f, baked) {
        return Some(PaintOp::vector_metric(9, 0));
    }
    if matches!(f, PaintField::VectorMetric(_)) {
        return match super::super::parse_scalar_open(p, b, v)? {
            super::super::Declaration::Paint(op) => Some(op),
            _ => None,
        };
    }
    let mut patch = StyleProps::default();
    let resolved = v
        .as_str()
        .filter(|s| !allow_roles.keeps_name(p, s))
        .and_then(|s| {
            exact_core_plan::theme_paint_value(p, k, s)
                .or_else(|| super::platform_token(p, s).map(Value::str))
        });
    let v = resolved.as_ref().unwrap_or(v);
    if v.as_str().is_some_and(|s| {
        if matches!(f, PaintField::Corner(_))
            && (relative::concentric(s).is_some() || display_corner::named(s))
        {
            return false;
        }
        let s = s.trim().to_ascii_lowercase();
        (s.contains("-exact-")
            || s.contains("color(--")
            || exact_kernel_style::style::theme::names(&s))
            && exact_kernel_style::style::roles::role(&s).is_none()
    }) {
        return None;
    }
    if matches!(
        f,
        PaintField::Translate | PaintField::TranslatePercent | PaintField::TranslateZ
    ) {
        use exact_kernel_style::style::offset::Offset;
        if let Some(offset) = v.as_str().and_then(Offset::read) {
            // The slot of a computed value holds numbers, so it cannot take a calculation.
            binding_closed_values_with::<GUARD_CALLS>(p, b, true, |_| Some(()))?;
            let axes = offset.ok()?.axes;
            return match f {
                PaintField::Translate => super::math::offset(axes),
                PaintField::TranslatePercent => Some(PaintOp::translate_percent([0; 2])),
                _ => Some(PaintOp::translate_z(0)),
            };
        }
    }
    super::set_binding_style(&mut patch, b, v, p).ok()?;
    if let Some((unit, n)) = patch.relative.get(k) {
        use exact_kernel_style::style::relative::Unit;
        let PaintField::Corner(i) = f else {
            return None;
        };
        if !n.is_finite() || n < 0. {
            return None;
        }
        return match unit {
            Unit::Em => Some(PaintOp::em(i, n.to_bits())),
            Unit::Rem => PaintOp::rem(i, n),
            Unit::Concentric => Some(PaintOp::concentric(i, n.to_bits())),
            _ => None,
        };
    }
    if !patch.mask.has(k) {
        return None;
    }
    use super::super::paint::{ScopeColor, Tint, VectorColor};
    use exact_kernel_style::{style::roles, svg::Paint as SvgPaint};
    use PaintField as F;
    let point = |x: f32, y: f32| [x, y].map(f32::to_bits);
    let opacity = |n: f32| n.is_finite().then(|| n.clamp(0., 1.).to_bits());
    let pair = |colour| match colour {
        ColorValue::Role(id) => resolve_role_pair(p, id),
        c => literal_pair(c),
    };
    Some(match f {
        // The style row stores a float. Take whole milliseconds from the original number.
        F::AnimationStart => PaintOp::animation_start(exact_core_plan::paint::session_ms(
            v.as_number()
                .unwrap_or(f64::from(patch.animation_start_time)),
        )?),
        F::Tint => PaintOp::tint(match patch.tint_color {
            None => Tint::Current,
            Some(ColorValue::Role(id)) if allow_roles.keeps(p, id) => Tint::Role(id + 1),
            Some(c) => Tint::Pair(pair(c)?),
        }),
        F::Fill | F::Stroke => {
            let RowValue::Paint(svg) = patch.get(k) else {
                return None;
            };
            let colour = match svg {
                SvgPaint::None => VectorColor::None,
                SvgPaint::CurrentColor => VectorColor::Current,
                SvgPaint::Color(ColorValue::Role(id)) if allow_roles.keeps(p, *id) => {
                    VectorColor::Role(*id + 1)
                }
                SvgPaint::Color(c) => VectorColor::Pair(pair(*c)?),
                SvgPaint::Url(..) if baked.is_some() => VectorColor::None,
                _ => return None,
            };
            if f == F::Fill {
                PaintOp::fill(colour)
            } else {
                PaintOp::stroke(colour)
            }
        }
        F::AccentColor => PaintOp::accent_color(match patch.accent_color {
            None => ScopeColor::Auto,
            Some(ColorValue::Role(id)) if roles::is_tint_role(id) => ScopeColor::Inherit,
            Some(c) => ScopeColor::Pair(literal_pair(c.fallback())?),
        }),
        #[cfg(any(not(exact_core_product), exact_text_line_ink, exact_core_dynamic))]
        F::TextStrokeWidth => PaintOp::text_stroke_width(patch.text_stroke_width.to_bits()),
        #[cfg(any(not(exact_core_product), exact_text_line_ink, exact_core_dynamic))]
        F::TextStrokeColor => PaintOp::text_stroke_color(match patch.text_stroke_color {
            Some(c) => Some(pair(c)?),
            None => None,
        }),
        F::CaretColor => PaintOp::caret_color(match patch.caret_color {
            None => None,
            Some(ColorValue::Role(id)) => Some(resolve_role_pair(p, id)?),
            Some(c) => Some(literal_pair(c.fallback())?),
        }),
        F::GlassTint => PaintOp::glass_tint(literal_pair(patch.rare.glass_tint.fallback())?),
        F::ScrollEdgeEffect => PaintOp::scroll_edge_effect(patch.scroll_edge_effect.into()),
        F::ScrollEdgeHidden => PaintOp::scroll_edge_hidden(patch.scroll_edge_effect_hidden.into()),
        F::Cursor => PaintOp::cursor(patch.cursor as u32),
        F::Translate => PaintOp::translate(point(patch.translate.x, patch.translate.y)),
        F::TranslatePercent => {
            let t = patch.translate_percent;
            PaintOp::translate_percent(point(t.x, t.y))
        }
        F::TranslateZ => PaintOp::translate_z(patch.translate_z.to_bits()),
        F::TransformOrigin => {
            let mut percent = 0;
            let mut axis = |value: &Dimension, bit| match value {
                Dimension::Points(n) => Some(n.to_bits()),
                Dimension::Percent(n) => {
                    percent |= bit;
                    Some(n.to_bits())
                }
                _ => None,
            };
            let origin = &patch.transform_origin;
            let bits = [axis(&origin.x, 1)?, axis(&origin.y, 2)?];
            PaintOp::transform_origin(bits, percent)
        }
        F::Scale => PaintOp::scale(point(patch.scale.x, patch.scale.y)),
        F::PressOpacity => PaintOp::press_opacity(opacity(patch.press_opacity)?),
        F::PressOpacityTo => PaintOp::press_opacity_to(opacity(patch.press_opacity_to)?),
        F::PressScale if patch.press_scale.is_finite() => {
            PaintOp::press_scale(patch.press_scale.to_bits())
        }
        F::PressScale => return None,
        _ => return parse_row(p, f, k, &patch, allow_roles),
    })
}

fn parse_row(
    p: &Plan,
    f: PaintField,
    k: StyleId,
    patch: &StyleProps,
    allow_roles: Roles,
) -> Option<PaintOp> {
    use exact_kernel_style::style::roles;
    use PaintField as F;
    match (f, patch.get(k)) {
        #[cfg(any(not(exact_core_product), exact_popover_side, exact_core_dynamic))]
        (F::PositionArea, RowValue::Enum(word)) => {
            let side = exact_core_plan::paint::popover_side(word.split_ascii_whitespace().next()?)?;
            Some(PaintOp::popover_side(side))
        }
        #[cfg(any(not(exact_core_product), exact_font_smoothing, exact_core_dynamic))]
        (F::FontSmoothing, RowValue::Enum(_)) => {
            Some(PaintOp::font_smoothing(patch.font_smoothing as u32 + 1))
        }
        (F::PressHaptic, RowValue::Enum("none")) => Some(PaintOp::press_haptic(0)),
        (F::PressHaptic, RowValue::Enum(word)) => {
            let cue = exact_plan::HAPTIC_KINDS
                .iter()
                .position(|&name| name == word)?;
            Some(PaintOp::press_haptic(cue as u32 + 1))
        }
        (F::ZIndex, _) => Some(PaintOp::z_index(patch.z_index)),
        (F::Opacity, _) => Some(PaintOp::opacity(patch.opacity.clamp(0., 1.).to_bits())),
        (F::SymbolValue, RowValue::Number(n)) => Some(PaintOp::symbol_value(
            exact_core_plan::paint::symbol_level(n as f32),
        )),
        (F::SymbolEffect, RowValue::Enum("replace")) => Some(PaintOp::symbol_replace(1)),
        (F::SymbolEffect, RowValue::Enum("none")) => Some(PaintOp::symbol_replace(0)),
        (F::SymbolRendering, RowValue::Enum(_)) => {
            Some(PaintOp::symbol_rendering(patch.symbol_rendering as u32))
        }
        (F::SymbolVariableValueMode, RowValue::Enum(_)) => Some(
            PaintOp::symbol_variable_value_mode(patch.symbol_variable_value_mode as u32),
        ),
        (F::SymbolColorRenderingMode, RowValue::Enum(_)) => Some(
            PaintOp::symbol_color_rendering_mode(patch.symbol_color_rendering_mode as u32),
        ),
        (F::SymbolScale, RowValue::Enum(_)) => {
            Some(PaintOp::symbol_scale(patch.symbol_scale as u32))
        }
        (F::ObjectFit, RowValue::Enum(_)) => Some(PaintOp::fit(patch.object_fit as u32 + 1)),
        (F::Corner(i), RowValue::Dimension(d)) => match d {
            Dimension::Points(n) if n.is_finite() && n >= 0. => {
                Some(PaintOp::points(i, n.to_bits()))
            }
            Dimension::Percent(n) if n.is_finite() && n >= 0. => {
                Some(PaintOp::percent(i, n.to_bits()))
            }
            length if exact_kernel_style::style::offset::taken(&length) => {
                let id = super::math::intern(length);
                Some(PaintOp::corner_math::<super::math::Offsets>(i, id))
            }
            Dimension::Compare(length) => {
                display_corner::radius(&length).map(|radius| PaintOp::display(i, radius))
            }
            _ => None,
        },
        (F::Border(i), RowValue::Enum("currentcolor")) => Some(PaintOp::border_current(i)),
        (field, RowValue::ColorValue(colour)) => {
            let supports_roles = matches!(field, F::Background | F::Border(_));
            let pair = match colour {
                ColorValue::Role(role)
                    if field == F::Background
                        && allow_roles == (Roles::Accent { macos: true })
                        && roles::role_of(role)
                            .is_some_and(|row| super::fixed_role_pair(p, row.name).is_none()) =>
                {
                    return Some(PaintOp::role(field, role + 1));
                }
                ColorValue::Role(role) if supports_roles && allow_roles.keeps(p, role) => {
                    let marked = allow_roles != Roles::Scene && dims(p, role);
                    return Some(if marked {
                        PaintOp::accent_role(field, role + 1)
                    } else {
                        PaintOp::role(field, role + 1)
                    });
                }
                ColorValue::Role(role) => {
                    let pair = resolve_role_pair(p, role)?;
                    if field == F::PressBackgroundColor && allow_roles == Roles::Scene {
                        return Some(PaintOp::press_background_role(role + 1, pair));
                    }
                    if supports_roles && dims(p, role) {
                        return match field {
                            F::Background => Some(PaintOp::accent_background(pair)),
                            F::Border(i) => Some(PaintOp::accent_border(i, pair)),
                            _ => None,
                        };
                    }
                    pair
                }
                colour => literal_pair(colour)?,
            };
            match field {
                F::Background => Some(PaintOp::background(pair)),
                F::PressBackgroundColor => Some(PaintOp::press_background_color(pair)),
                F::Border(i) => Some(PaintOp::border(i, pair)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether UIKit draws a role in the tint and a presentation of the plan can dim it.
fn dims(p: &Plan, role: u8) -> bool {
    exact_kernel_style::style::roles::follows_accent(role, false)
        && (exact_core_plan::dialog_commands_required(p)
            || exact_core_plan::needs_dialogs(p)
            || exact_core_plan::route_sheets(p))
}
