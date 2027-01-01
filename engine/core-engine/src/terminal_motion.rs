//! What a host that moves or fades boxes itself reads from one mounted node.
use exact_core_plan::{
    lists, node_bindings, paint::Calculation, paint::PaintInputs, presentation, vocab::NodeType,
    vocab::StyleId, BindingKey, Session,
};
use exact_plan::{NodesId, NodesRow, Plan};

/// The transform a box is styled with, and the text of its `transition`, `animation` and
/// `-exact-exit-animation`.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionStyle {
    pub scale: [f32; 2],
    /// Pixels across and down, then percentages of the box.
    pub translate: [f32; 4],
    /// What gives the pixels. While it stays, new pixels follow the viewport or the box and play
    /// no transition.
    pub calculation: Calculation,
    pub degrees: f32,
    /// Its own `visibility`, `None` when it takes that of the element around it.
    pub visible: Option<bool>,
    /// The text of its `transform` list, `"none"` while the declaration has no value, and
    /// `None` when the node declares none.
    pub list: Option<Box<str>>,
    /// From the center to the `transform-origin`: pixels across and down, then percentages.
    pub origin: [f32; 4],
    /// `None` when the node declares none.
    pub transition: Option<String>,
    pub animation: Option<Box<str>>,
    /// When the animation starts, as [`exact_core_plan::paint::session_ms`].
    pub start: Option<u32>,
    pub exit: Option<String>,
    pub timeline: Option<Box<TimelineStyle>>,
}

impl MotionStyle {
    /// Whether the box is styled to show away from its place in the layout, or an animation can
    /// move it.
    pub fn moves(&self) -> bool {
        self.scale != [1.; 2]
            || self.translate != [0.; 4]
            || self.degrees != 0.
            || self.list.as_deref().is_some_and(|list| list != "none")
            || self.animation.is_some()
    }
}

/// The drag timelines that a node names, each by the number that the plan gives its name.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineStyle {
    /// The one that the node's own drag moves, or 0.
    pub source: u32,
    pub horizontal: bool,
    /// The names of its `timeline-scope`. A 0 stands for `all`.
    pub scope: Box<[u32]>,
    /// The one that its animation follows, or 0.
    pub consumer: u32,
    /// Whether both ends are percentages of the swipe threshold.
    pub knee: bool,
    /// The distances in pixels or knee percentages at which the animation starts and ends.
    pub range: [f32; 2],
}

impl TimelineStyle {
    pub fn scopes(&self, name: u32) -> bool {
        self.scope
            .iter()
            .any(|&listed| listed == 0 || listed == name)
    }
}

impl MotionStyle {
    /// Whether the node itself has a transform or a visibility, or can move, fade or change color.
    pub fn plays(&self) -> bool {
        self.scale != [1.; 2]
            || self.translate != [0.; 4]
            || self.degrees != 0.
            || self.visible.is_some()
            || self.list.is_some()
            || self.transition.is_some()
            || self.animation.is_some()
            || self.exit.is_some()
    }
}

/// Whether an app declares any of them on a box. Its nodes are read only then.
pub(super) fn declared(plan: &Plan, uses: &exact_core_plan::Counts) -> bool {
    let named = |key: &String| {
        let style = key.strip_prefix("style.").unwrap_or_default();
        let known = [
            "transition",
            "animation",
            "exit_animation",
            "rotate",
            "rotate_axis",
            "drag_timeline",
            "timeline_scope",
            "visibility",
        ];
        known.contains(&style) || style.starts_with("scale") || style.starts_with("translate")
    };
    uses.keys().any(named) || uses.contains_key("style.transform") && lists_a_box(plan)
}

/// A shape in an `svg` draws its own `transform`.
fn lists_a_box(plan: &Plan) -> bool {
    let shape = |node: &NodesRow| {
        let kind = NodeType::from_wire(node.node_type);
        kind.is_some_and(|k| k == NodeType::SvgGroup || k.is_svg_shape())
    };
    let mut boxes = plan.nodes.iter().filter(|node| !shape(node));
    boxes.any(|node| node_bindings(plan, &node).any(|b| b.is_style(StyleId::Transform)))
}

/// Whether a declaration can give its nodes another opacity later.
pub(super) fn opacity_varies(plan: &Plan, declaration: u32) -> bool {
    declaration != lists::VIEW
        && node_bindings(plan, &plan.node(NodesId(declaration))).any(|b| {
            b.is_style(StyleId::Opacity) && exact_core_plan::literal_value(plan, &b).is_none()
        })
}

/// A box takes the last declaration of each style. Read them together before
/// evaluating any dynamic values in the mounted slot.
pub(super) fn read<const DATA: bool, const SELECT: u32>(
    session: &Session<DATA, SELECT>,
    slot: exact_core::SlotId,
    (plan, declaration): (&Plan, u32),
    paint: Option<&PaintInputs<'_>>,
) -> (Option<Box<MotionStyle>>, bool) {
    if declaration == lists::VIEW {
        return (None, false);
    }
    let (mut color, mut transition, mut animation, mut exit) = (None, None, None, None);
    let mut visibility = None;
    #[cfg(not(exact_core_product))]
    let mut transform = false;
    for binding in node_bindings(plan, &plan.node(NodesId(declaration))) {
        match binding.style_id() {
            Some(StyleId::TextColor) => color = Some(binding),
            Some(StyleId::Transition) => transition = Some(binding),
            Some(StyleId::Animation) => animation = Some(binding),
            Some(StyleId::ExitAnimation) => exit = Some(binding),
            Some(StyleId::Visibility) => visibility = Some(binding),
            #[cfg(not(exact_core_product))]
            Some(StyleId::Transform) => transform = true,
            _ => {}
        }
    }
    let value = |binding: exact_plan::BindingsRow| {
        exact_core_plan::literal_value(plan, &binding)
            .or_else(|| session.mounted_style(slot, binding.style_id()?))
    };
    let own_ink = color.and_then(value).is_some_and(|value| {
        let text = presentation::transition_text(&value).unwrap_or_default();
        !["", "none", "unset", "inherit", "currentcolor"]
            .iter()
            .any(|keyword| text.eq_ignore_ascii_case(keyword))
    });
    let text = |binding: Option<_>| {
        let value = value(binding?)?;
        let text = presentation::transition_text(&value).unwrap_or("none");
        Some(text.to_owned())
    };
    let [x, y] = paint.and_then(|p| p.translate).unwrap_or_default();
    let [across, down] = paint.and_then(|p| p.translate_percent).unwrap_or_default();
    let turn = paint.and_then(|p| p.rotation).map(|r| r.transform());
    let names = paint.map(|p| &p.timeline);
    let names = names.filter(|t| t.source != 0 || t.consumer != 0 || !t.scope.is_empty());
    let timeline = names.map(|t| {
        Box::new(TimelineStyle {
            source: t.source,
            horizontal: t.horizontal,
            scope: t.scope.into(),
            consumer: t.consumer,
            knee: t
                .range
                .is_some_and(|(_, mask)| mask == exact_scene::motion::KNEE_MASK),
            range: t.range.unwrap_or_default().0,
        })
    });
    let origin = paint.and_then(|p| p.scale_origin).unwrap_or_default();
    let ([ox, oy], [ow, oh]) = (origin.length, origin.percent);
    // No product draws the list.
    #[cfg(exact_core_product)]
    let list = None;
    #[cfg(not(exact_core_product))]
    let list = paint
        .and_then(|p| p.transform_list.map(|list| list.text.as_ref()))
        .or_else(|| transform.then_some("none"))
        .map(Into::into);
    let style = MotionStyle {
        scale: paint.and_then(|p| p.scale).unwrap_or([1.; 2]),
        translate: [x, y, across, down],
        calculation: paint.map_or_else(Default::default, PaintInputs::calculation),
        visible: text(visibility)
            .as_deref()
            .and_then(exact_core_plan::visibility::word),
        degrees: turn.and_then(presentation::planar_degrees).unwrap_or(0.),
        list,
        origin: [ox, oy, ow, oh],
        transition: text(transition),
        animation: text(animation).map(String::into_boxed_str),
        start: paint.and_then(|p| p.animation_start),
        exit: text(exit),
        timeline,
    };
    let motion = (style.plays() || style.timeline.is_some()).then(|| Box::new(style));
    (motion, own_ink)
}

/// The transform that the styles of a box give it, as an affine in the axes of its parent.
#[cfg(not(any(exact_native, exact_core_product)))]
pub(super) fn pose<const DATA: bool, const SELECT: u32>(
    session: &Session<DATA, SELECT>,
    view: &crate::state::PublicationState<SELECT>,
    node: &exact_scene::Node,
    row: &exact_core::scene_delta::TextNode,
) -> Option<[f64; 6]> {
    if !view.moves {
        return None;
    }
    #[cfg(feature = "painted-motion")]
    if let Some(poses) = view.measured.as_ref().and_then(|m| m.target_poses.as_ref()) {
        if let Some(pose) = poses.get(&(node.node, node.generation)) {
            return Some(*pose);
        }
    }
    let (_, site) = view.sites.site(session.core(), row.id)?;
    let size = [node.width, node.height];
    let reader = session.style_reader();
    let paint = reader.paint(site.declaration, row, size)?;
    resting_pose(&paint, size)
}

/// Map the box's local coordinates through its resting CSS transform.
#[cfg(any(feature = "painted-motion", not(any(exact_native, exact_core_product))))]
pub fn resting_pose(paint: &PaintInputs<'_>, size: [f32; 2]) -> Option<[f64; 6]> {
    let part = |pixels: f32, percent: f32, side: f32| f64::from(pixels + percent / 100. * side);
    let [x, y] = paint.translate.unwrap_or_default();
    let [across, down] = paint.translate_percent.unwrap_or_default();
    let turn = paint.rotation.map(|r| r.transform());
    let turn = turn.and_then(presentation::planar_degrees).unwrap_or(0.);
    let [wide, high] = paint.scale.unwrap_or([1.; 2]).map(f64::from);
    #[cfg(any(not(exact_core_product), exact_box_transforms))]
    let list = paint.matrix();
    #[cfg(all(exact_core_product, not(exact_box_transforms)))]
    let list = None;
    let pose = compose_pose(
        [part(x, across, size[0]), part(y, down, size[1])],
        turn.into(),
        [wide, high],
        pose_origin(paint, size),
        list,
    );
    (pose != [1., 0., 0., 1., 0., 0.] && pose.iter().all(|n| n.is_finite())).then_some(pose)
}

/// The `transform-origin` from the corner of a box of this size.
#[cfg(any(feature = "painted-motion", not(any(exact_native, exact_core_product))))]
pub fn pose_origin(paint: &PaintInputs<'_>, size: [f32; 2]) -> [f64; 2] {
    let origin = paint.scale_origin.unwrap_or_default();
    [0, 1].map(|i| {
        let percent = 50. + origin.percent[i];
        f64::from(origin.length[i] + percent / 100. * size[i])
    })
}

/// Compose the individual properties and then the list about the given local origin.
#[cfg(any(feature = "painted-motion", not(any(exact_native, exact_core_product))))]
pub fn compose_pose(
    [dx, dy]: [f64; 2],
    turn: f64,
    [wide, high]: [f64; 2],
    [ox, oy]: [f64; 2],
    list: Option<[f32; 6]>,
) -> [f64; 6] {
    let [a, b, c, d, e, f] = list.unwrap_or([1., 0., 0., 1., 0., 0.]).map(f64::from);
    let (sin, cos) = match turn.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        turn => turn.to_radians().sin_cos(),
    };
    let along = |x: f64, y: f64| {
        let (x, y) = (wide * x, high * y);
        [cos * x - sin * y, sin * x + cos * y]
    };
    let ([a, b], [c, d]) = (along(a, b), along(c, d));
    let [e, f] = along(e, f);
    [
        a,
        b,
        c,
        d,
        dx + ox + e - a * ox - c * oy,
        dy + oy + f - b * ox - d * oy,
    ]
}
