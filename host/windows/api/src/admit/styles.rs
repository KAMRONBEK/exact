use super::{family::draws_family, literal, Report, OVERFLOW};
use exact_core_plan::{
    binding_closed_values, literal_value, named_animations, node_bindings,
    presentation::transition_text, result_literals, AdmissionSite, BindingKey,
};
use exact_kernel_style::Color;
use exact_motion::{Property, Transitions};
use exact_plan::{BindingsRow, NodesRow, Plan, Value};
use exact_schema::{NodeType, PropId, StyleId};

/// Layout, which the shared engine computes, and boxes, on any element.
pub(super) const ANY: &[StyleId] = {
    use StyleId::*;
    &[
        Mode,
        CaretColor,
        UserSelect,
        TouchCallout,
        Width,
        Height,
        MinWidth,
        MinHeight,
        MaxWidth,
        MaxHeight,
        AspectRatio,
        BoxSizing,
        PaddingTop,
        PaddingRight,
        PaddingBottom,
        PaddingLeft,
        PaddingInlineStart,
        PaddingInlineEnd,
        MarginTop,
        MarginRight,
        MarginBottom,
        MarginLeft,
        MarginInlineStart,
        MarginInlineEnd,
        Display,
        Direction,
        FlexDirection,
        FlexWrap,
        FlexGrow,
        FlexShrink,
        FlexBasis,
        JustifyContent,
        AlignItems,
        AlignSelf,
        Order,
        RowGap,
        ColumnGap,
        GridTemplateColumns,
        GridTemplateRows,
        GridColumn,
        GridRow,
        PositionType,
        Top,
        Right,
        Bottom,
        Left,
        InsetInlineStart,
        InsetInlineEnd,
        ZIndex,
        OverflowX,
        OverflowY,
        ScrollMarginTop,
        ScrollMarginRight,
        ScrollMarginBottom,
        ScrollMarginLeft,
        ScrollSnapAlign,
        ScrollSnapStop,
        BackgroundColor,
        Opacity,
        Scale,
        Translate,
        TranslatePercent,
        TranslateZ,
        Rotate,
        RotateAxis,
        Transform,
        TransformOrigin,
        Visibility,
        Transition,
        Animation,
        AnimationStartTime,
        ExitAnimation,
        BorderWidthTop,
        BorderWidthRight,
        BorderWidthBottom,
        BorderWidthLeft,
        BorderStyleTop,
        BorderStyleRight,
        BorderStyleBottom,
        BorderStyleLeft,
        BorderColorTop,
        BorderColorRight,
        BorderColorBottom,
        BorderColorLeft,
        BorderRadiusTopLeft,
        BorderRadiusTopRight,
        BorderRadiusBottomLeft,
        BorderRadiusBottomRight,
        CornerShape,
        // Inherited, so any box can set them for the text inside it.
        FontFamily,
        FontSize,
        FontWeight,
        FontStyle,
        FontVariantNumeric,
        LetterSpacing,
        LineHeight,
        TextAlign,
        TextColor,
        TextTransform,
        WhiteSpace,
        TextWrapStyle,
        TextUnderlineOffset,
        OverflowWrap,
        // CSS leaves hyphenation to the platform's dictionaries. There are none here.
        Hyphens,
        ColorScheme,
        AccentColor,
        PointerEvents,
        Cursor,
        ViewThatFits,
        // A window has no insets to keep clear of.
        SafeArea,
    ]
};

/// What only some elements draw.
pub(super) const ONLY: &[(&[NodeType], &[StyleId])] = {
    use NodeType::*;
    &[
        (
            &[Text],
            &[
                StyleId::TextDecorationLine,
                StyleId::TextDecorationColor,
                StyleId::TextOverflow,
                StyleId::LineClamp,
            ],
        ),
        (
            &[ScrollView, List, View],
            &[
                StyleId::ScrollSnapType,
                StyleId::ScrollPaddingTop,
                StyleId::ScrollPaddingRight,
                StyleId::ScrollPaddingBottom,
                StyleId::ScrollPaddingLeft,
                StyleId::ScrollbarWidth,
            ],
        ),
        (&[Pressable, Control, TextInput], &[StyleId::Appearance]),
        (&[TextInput], &[StyleId::PlaceholderColor]),
        (&[Image], &[StyleId::ObjectFit, StyleId::TintColor]),
        (
            &[Svg],
            &[
                StyleId::Fill,
                StyleId::FillOpacity,
                StyleId::FillRule,
                StyleId::Stroke,
                StyleId::StrokeOpacity,
                StyleId::StrokeWidth,
                StyleId::StrokeLinecap,
                StyleId::StrokeLinejoin,
                StyleId::StrokeMiterlimit,
                StyleId::StrokeDasharray,
                StyleId::StrokeDashoffset,
            ],
        ),
    ]
};

const LINE: &[&str] = &["solid", "none"];
/// The lines of a border that the uniform renderer draws.
const PATTERNS: &[&str] = &["solid", "dashed", "dotted", "none"];

/// Styles of which only these values are drawn.
pub(super) const VALUES: &[(StyleId, &[&str])] = {
    use StyleId::*;
    &[
        (BorderStyleTop, LINE),
        (BorderStyleRight, LINE),
        (BorderStyleBottom, LINE),
        (BorderStyleLeft, LINE),
        // DirectWrite breaks a word only when it is wider than its line.
        (OverflowWrap, &["break-word", "anywhere"]),
        // A grouped list asks for the platform's corners, which are round here.
        (CornerShape, &["round", "squircle"]),
    ]
};

/// What an `iframe` does not draw. Its web view is a square window over the page.
pub(super) const UNFRAMED: &[StyleId] = {
    use StyleId::*;
    &[
        Opacity,
        BorderRadiusTopLeft,
        BorderRadiusTopRight,
        BorderRadiusBottomLeft,
        BorderRadiusBottomRight,
        PaddingTop,
        PaddingRight,
        PaddingBottom,
        PaddingLeft,
        PaddingInlineStart,
        PaddingInlineEnd,
    ]
};

impl Report<'_> {
    /// Whether the host paints the box of this element itself in an app with the uniform renderer.
    fn host_paints(&self, on: NodeType, site: AdmissionSite) -> bool {
        let button = |id| {
            let node = self.plan.node(id);
            literal(self.plan, &node, PropId::Type) == Some("button")
        };
        match (on, site) {
            (NodeType::TextInput, _) => true,
            (NodeType::Control, AdmissionSite::NodeBinding(id, _)) => !button(id),
            _ => false,
        }
    }

    /// Read each list of transitions or animations that a declaration can give.
    fn lists(
        &mut self,
        b: &BindingsRow,
        site: AdmissionSite,
        why: impl Fn(&str) -> Option<String>,
    ) {
        let (mut refused, mut timed) = (None, false);
        let closed = binding_closed_values(self.plan, b, |value| {
            let text = transition_text(&value)?;
            timed |= text != "none";
            refused = why(text);
            refused.is_none().then_some(())
        });
        self.moves |= timed;
        if closed.is_none() {
            let name = css(StyleId::from_bit(b.id.into()).expect("a list"));
            let fixed = || {
                format!("Windows needs a fixed `{name}`, or a choice between fixed ones. Write each one in full.")
            };
            self.refuse(refused.unwrap_or_else(fixed), Some(site));
        }
    }

    pub(super) fn style(
        &mut self,
        on: NodeType,
        style: StyleId,
        b: &BindingsRow,
        site: AdmissionSite,
    ) {
        if style == StyleId::Appearance && b.direct_text(self.plan) == Some("none") {
            return;
        }
        if style == StyleId::UserSelect && self.uniform && b.direct_text(self.plan) == Some("text")
        {
            return self.refuse(
                "On Windows, `user-select=\"text\"` needs the system renderer. Turn off `uniform` or remove `user-select`.".into(),
                Some(site),
            );
        }
        if style == StyleId::UserSelect
            && !(on == NodeType::Text && matches!(b.direct_text(self.plan), Some("text" | "none")))
        {
            return self.refuse(
                "On Windows, put `user-select` on a text element and use the literal `text` or `none`.".into(),
                Some(site),
            );
        }
        if style == StyleId::Cursor {
            let blocked = matches!(on, NodeType::TextInput | NodeType::WebView)
                || matches!(site, AdmissionSite::NodeBinding(id, _) if self.unheard(on, &self.plan.node(id)).is_some());
            if blocked {
                return self.refuse("Windows needs a pointer target for `cursor`. Use a box in the standard window.".into(), Some(site));
            }
            let mut invalid = false;
            let closed = binding_closed_values(self.plan, b, |value| {
                invalid |= exact_core_plan::parse_scalar_open(self.plan, b, &value).is_none();
                Some(())
            });
            if closed.is_some() && invalid {
                return self.refuse(
                    "Windows needs a CSS keyword for `cursor`. Use `default` for the arrow.".into(),
                    Some(site),
                );
            }
            self.controls = true;
        }
        // The plain program draws every line where the font puts it, in the colour of the letters.
        if matches!(
            style,
            StyleId::TextDecorationColor | StyleId::TextUnderlineOffset
        ) {
            self.controls = true;
        }
        let name = css(style);
        let drawn = |(nodes, styles): &(&[NodeType], &[StyleId])| {
            styles.contains(&style).then(|| {
                nodes.contains(&on)
                    || cfg!(feature = "video")
                        && on == NodeType::Video
                        && style == StyleId::ObjectFit
            })
        };
        let unframed = on == NodeType::WebView && UNFRAMED.contains(&style);
        match ONLY.iter().find_map(drawn) {
            found if found == Some(false) || unframed => {
                let message = format!("Windows does not draw `{name}` on this element.");
                return self.refuse(message, Some(site));
            }
            // A state and an effect that the uniform renderer draws (LLP 1172.023.007 D10, D20).
            None if self.uniform && PRESSED.contains(&style) => (),
            None if self.uniform && EFFECTS.contains(&style) => {
                if self.host_paints(on, site) {
                    let message = format!("Windows does not draw `{name}` on this control. Put it on a box around the control.");
                    return self.refuse(message, Some(site));
                }
            }
            None if !ANY.contains(&style) => {
                if matches!(
                    style,
                    StyleId::SymbolVariableValueMode | StyleId::SymbolColorRenderingMode
                ) {
                    return self.refuse(format!("Remove `-exact-{name}` from the Windows entry. Only iOS and macOS support this symbol mode."), Some(site));
                }
                if style == StyleId::SymbolScale {
                    return self.refuse(
                        "Remove `-exact-symbol-scale` from the Windows entry. Only iOS and macOS draw a symbol at another scale of its font.".into(),
                        Some(site),
                    );
                }
                if style == StyleId::ControlSize {
                    return self.refuse(
                        "Windows draws its controls at one size. Remove `-exact-control-size` from the Windows entry.".into(),
                        Some(site),
                    );
                }
                if style == StyleId::MaxTextSize {
                    return self.refuse(
                        "Omit `-exact-max-text-size` from the Windows entry. Let the row wrap with `flex-wrap=\"wrap\"`.".into(),
                        Some(site),
                    );
                }
                if matches!(style, StyleId::TextStrokeWidth | StyleId::TextStrokeColor) {
                    return self.refuse(
                        format!("Windows cannot draw `-webkit-{name}`. Remove `-webkit-text-stroke` from the Windows entry."),
                        Some(site),
                    );
                }
                let mut message = format!("Windows does not draw the style `{name}` yet.");
                if style == StyleId::SymbolEffect {
                    message.push_str(" Remove `-exact-symbol-effect` from the Windows entry.");
                }
                return self.refuse(message, Some(site));
            }
            _ => (),
        }
        if on == NodeType::Text
            && matches!(
                style,
                StyleId::Rotate | StyleId::Translate | StyleId::Scale | StyleId::Transform
            )
        {
            if let AdmissionSite::NodeBinding(id, _) = site {
                let node = self.plan.node(id);
                let around = exact_core_plan::ancestor_nodes(self.plan, node.parent, node.arm);
                if self.run(on, &around) {
                    return self.refuse(format!("Windows cannot draw `{name}` on inline text. Put it on the box around the paragraph."), Some(site));
                }
            }
        }
        if style == StyleId::TransformOrigin
            && result_literals(self.plan, b.expr).is_none_or(|values| {
                values.iter().any(|v| {
                    v.as_str()
                        .and_then(exact_kernel_style::svg::TransformOrigin::parse)
                        .is_none()
                })
            })
        {
            return self.refuse("Windows needs a fixed `transform-origin` or a choice of fixed points. Use a value such as `50% 0`.".into(), Some(site));
        }
        if style == StyleId::Rotate {
            use exact_core_plan::presentation::{rotation_on_node, turns_flat};
            let readable = match site {
                AdmissionSite::NodeBinding(id, _) => {
                    rotation_on_node::<true>(self.plan, &self.plan.node(id))
                }
                _ => true,
            };
            if !readable || !turns_flat(self.plan, b) {
                return self.refuse("Windows turns a box only about the z axis. Remove `rotate` or give it a number of degrees or a planar angle such as `5deg`.".into(), Some(site));
            }
        }
        if style == StyleId::TranslateZ {
            let depth = |text: &str| {
                exact_kernel_style::style::space::translate_z(text).is_some_and(|z| z != 0.)
            };
            if result_literals(self.plan, b.expr)
                .is_none_or(|values| values.iter().any(|v| v.as_str().is_some_and(depth)))
            {
                return self.refuse(
                    "Windows draws only 2D transforms. Remove the third length from `translate`. Use a literal or a choice of literals."
                        .into(),
                    Some(site),
                );
            }
        }
        if style == StyleId::Transition {
            let plan = self.plan;
            let changes = |style| match site {
                AdmissionSite::NodeBinding(id, _) => node_bindings(plan, &plan.node(id))
                    .any(|b| b.is_style(style) && literal_value(plan, &b).is_none()),
                _ => true,
            };
            return self.lists(b, site, |text| transition(text, on, changes));
        }
        if matches!(style, StyleId::Animation | StyleId::ExitAnimation) {
            if let AdmissionSite::NodeBinding(id, _) = site {
                let node = self.plan.node(id);
                let around = exact_core_plan::ancestor_nodes(self.plan, node.parent, node.arm);
                let moves = self.moved.get(&id).is_some_and(|m| match style {
                    StyleId::ExitAnimation => m.exit,
                    _ => m.animation,
                });
                if moves
                    && style == StyleId::ExitAnimation
                    && node_bindings(self.plan, &node)
                        .any(|b| b.is_prop(exact_schema::PropId::Popover))
                {
                    return self.refuse(format!("Windows lifts a popover out of its container. Remove `{name}` from the popover or put it on a box inside it."), Some(site));
                }
                if moves && self.run(on, &around) {
                    return self.refuse(format!("Windows cannot move inline text. Put `{name}` on the box around the paragraph."), Some(site));
                }
            }
            let plan = self.plan;
            return self.lists(b, site, |text| animation(plan, text, on, style));
        }
        if style == StyleId::FontFamily {
            // A name the page computes can be any installed font.
            let values = result_literals(self.plan, b.expr);
            // A uniform app has a font of its own for its headings and buttons.
            let title = |v: &Value| self.uniform && v.as_str() == Some("-exact-title");
            let drawn = |v: &Value| title(v) || draws_family(self.plan, v);
            if !values.is_some_and(|all| all.iter().all(drawn)) {
                self.refuse(FONT.into(), Some(site));
            }
        }
        // Only a scroll view or a list moves its content.
        let scrolls = matches!(on, NodeType::ScrollView | NodeType::List);
        if matches!(style, StyleId::OverflowX | StyleId::OverflowY) && !scrolls {
            let still = |v: &Value| matches!(v.as_str(), Some("visible" | "hidden" | "clip"));
            let values = exact_core_plan::literal_values(self.plan, b);
            if !values.is_some_and(|all| all.iter().all(still)) {
                self.refuse(OVERFLOW.into(), Some(site));
            }
            return;
        }
        let Some((_, mut allowed)) = VALUES.iter().find(|(id, _)| *id == style) else {
            return;
        };
        if allowed == LINE && self.uniform && !self.host_paints(on, site) {
            allowed = PATTERNS;
        }
        let values = exact_core_plan::literal_values(self.plan, b);
        // The compiler names a grouped list's look, and the theme draws it.
        let grouped = ["-exact-grouped-card-", "-exact-grouped-edge-"];
        let drawn = |v: &str| allowed.contains(&v) || grouped.iter().any(|g| v.starts_with(g));
        if !values.is_some_and(|all| all.iter().all(|v| v.as_str().is_some_and(drawn))) {
            let allowed = allowed.join("`, `");
            self.refuse(
                format!("Windows draws `{name}` only as a literal `{allowed}`."),
                Some(site),
            );
        }
    }
}

fn css(style: StyleId) -> String {
    if style == StyleId::ExitAnimation {
        return "-exact-exit-animation".into();
    }
    let mut out = String::new();
    for ch in format!("{style:?}").chars() {
        if ch.is_ascii_uppercase() && !out.is_empty() {
            out.push('-');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

/// What a window shows between two values, beside a `transform` list.
const PLAYED: &[Property] = &[
    Property::Visibility,
    Property::Opacity,
    Property::Translate,
    Property::Scale,
    Property::Rotate,
    Property::BackgroundColor,
];

/// What `:active` gives an element.
const PRESSED: &[StyleId] = &[
    StyleId::PressBackgroundColor,
    StyleId::PressOpacity,
    StyleId::PressOpacityTo,
    StyleId::PressScale,
];

/// What the uniform renderer draws of a box and what is in it, beside its colours.
const EFFECTS: &[StyleId] = &[
    StyleId::BackgroundImage,
    StyleId::BoxShadow,
    StyleId::Filter,
    StyleId::TextShadow,
    StyleId::TextStrokeWidth,
    StyleId::TextStrokeColor,
];

/// Why a window would not play a transition.
fn transition(list: &str, on: NodeType, changes: impl Fn(StyleId) -> bool) -> Option<String> {
    let Ok(list) = Transitions::parse(list) else {
        return Some(format!("Windows cannot read the `transition` `{list}`."));
    };
    if !list.0.iter().any(|t| t.starts()) {
        return None;
    }
    if on == NodeType::TextInput {
        return Some(unplayed("transition"));
    }
    let name = exact_linux_api::unplayed(&list, PLAYED, changes)?;
    Some(format!("Windows plays no transition of `{name}`. Name the properties to animate: `visibility`, `opacity`, `translate`, `scale`, `rotate`, `transform` or `background-color`."))
}

/// Why a window would not play an animation.
fn animation(plan: &Plan, list: &str, on: NodeType, style: StyleId) -> Option<String> {
    let Some(list) = named_animations(plan, list) else {
        return Some(format!(
            "Windows cannot read `{}` set to `{list}`. Use a keyframes rule defined in the app.",
            css(style)
        ));
    };
    if list.0.is_empty() {
        return None;
    }
    // The check for native controls inside a departing box includes the box itself.
    let live = style == StyleId::Animation;
    if live && on == NodeType::TextInput {
        return Some(unplayed("animation"));
    }
    list.0.iter().find_map(|animation| {
        let mut named = animation.keyframes.properties().into_iter();
        if live && on == NodeType::WebView && named.clone().any(|p| p == Property::Opacity) {
            return Some("Windows plays no keyframes of `opacity` on an `iframe`, whose web view is a window over the page. Remove `animation` from it.".into());
        }
        let name = named.find(|p| !PLAYED.contains(p))?.name();
        Some(format!("Windows plays no keyframes of `{name}`. Remove it from the keyframes `{}`. They can set `visibility`, `opacity`, `translate`, `scale`, `rotate`, `transform` and `background-color`.", animation.name))
    })
}

fn unplayed(style: &str) -> String {
    format!("Windows plays no `{style}` on a text field. Put `{style}` and the styles that it changes on a box around the field.")
}

/// Whether something plays on a dialog while its card can be the one that the window draws.
pub(super) fn fades_card(plan: &Plan, dialog: &NodesRow) -> bool {
    let (mut plays, mut colors) = (false, Vec::new());
    for b in node_bindings(plan, dialog) {
        match b.style_id() {
            Some(StyleId::Transition | StyleId::Animation) => {
                let still = |v: Value| (transition_text(&v)? == "none").then_some(());
                plays |= binding_closed_values(plan, &b, still).is_none();
            }
            Some(StyleId::BackgroundColor) => colors.push(result_literals(plan, b.expr)),
            _ => (),
        }
    }
    let shows = |v: &Value| match v.as_str() {
        // The name of a system colour is no value that `Color` reads.
        Some(text) => Color::parse(text).is_none_or(|c| c.0 & 255 != 0),
        None => false,
    };
    let shown = |all: &Option<Vec<Value>>| all.as_ref().is_some_and(|all| all.iter().all(shows));
    plays && !(!colors.is_empty() && colors.iter().all(shown))
}

/// A state alone can require a picture. Each animation also needs its own diagnostic.
#[derive(Default)]
pub(super) struct Moves {
    pub exit: bool,
    animation: bool,
}

pub(super) fn moves(plan: &Plan, node: &NodesRow) -> Option<Moves> {
    use Property::{Rotate, Scale, Translate};
    let mut found = Moves::default();
    for b in node_bindings(plan, node)
        .filter(|b| b.is_style(StyleId::Animation) || b.is_style(StyleId::ExitAnimation))
    {
        binding_closed_values(plan, &b, |value| {
            let list = named_animations(plan, transition_text(&value)?)?;
            if b.is_style(StyleId::ExitAnimation) && !list.0.is_empty() {
                found.exit = true;
            } else if list.0.iter().any(|a| {
                a.keyframes.transforms().next().is_some()
                    || (a.keyframes.properties().iter())
                        .any(|p| matches!(p, Rotate | Scale | Translate))
            }) {
                found.animation = true;
            }
            Some(())
        });
    }
    (found.animation
        || found.exit
        || node_bindings(plan, node).any(|b| b.is_style(StyleId::PressScale)))
    .then_some(found)
}

const FONT: &str =
    "Windows draws the families that the app declares with `font`, and the generic font families, such as `sans-serif`, `serif` and `monospace`. Write one of them, or a list in `font-family` itself that starts with a declared family, `system-ui` or `sans-serif`.";

impl Report<'_> {
    /// A Windows editor or system menu has its own window. The page painter
    /// cannot hide it by leaving its parent out of the frame.
    pub(super) fn visibility(&mut self) {
        use exact_core_plan::visibility::{declaration, independent_children};
        use exact_plan::NodesId;
        use exact_schema::PropId;
        let p = self.plan;
        let mut owners = std::collections::BTreeSet::new();
        for (i, node) in p.nodes.iter().enumerate() {
            let hides = |b: BindingsRow| {
                if declaration(&b) {
                    return true;
                }
                if !b.is_style(StyleId::Animation) {
                    return false;
                }
                let other = |v| {
                    let list = named_animations(p, transition_text(&v)?)?;
                    (!list
                        .0
                        .iter()
                        .any(|a| a.keyframes.properties().contains(&Property::Visibility)))
                    .then_some(())
                };
                binding_closed_values(p, &b, other).is_none()
            };
            if node_bindings(p, &node).any(hides) {
                owners.insert(NodesId(i as u32));
            }
        }
        if owners.is_empty() {
            return;
        }
        self.moves = true;
        for id in independent_children(p) {
            self.refuse("Windows hides a panel and its contents together. Write visibility=\"unset\" on the child and remove its delay, or move it beside the panel.".into(), Some(AdmissionSite::Node(id)));
        }
        let mut cache = Default::default();
        let mounts: exact_core_plan::Mounts = exact_core_plan::Mounts::new(p, &mut cache);
        for (i, node) in p.nodes.iter().enumerate() {
            let id = NodesId(i as u32);
            let kind = NodeType::from_wire(node.node_type);
            let native = matches!(
                kind,
                Some(NodeType::WebView | NodeType::Video | NodeType::Canvas)
            ) || kind == Some(NodeType::TextInput)
                && !exact_core_plan::color_input(p, &node)
                || super::literal(p, &node, PropId::SemanticTag) == Some("dialog")
                || node_bindings(p, &node)
                    .any(|b| b.is_prop(PropId::Popover) || b.is_prop(PropId::MenuPlacement));
            if !native && !owners.contains(&id) {
                continue;
            }
            let around = mounts.ancestors(&node);
            let inside = around.iter().any(|a| owners.contains(a));
            let special = around.iter().any(|&a| {
                let parent = p.node(a);
                parent.node_type == NodeType::Text as u8
                    || node_bindings(p, &parent).any(|b| b.is_prop(PropId::Popover))
            });
            if native && (inside || owners.contains(&id)) || special && owners.contains(&id) {
                self.refuse("Windows applies visibility to painted boxes and whole paragraphs. Keep fields, native views, dialogs, popovers and menus outside the box. To hide a text run, put it under an if.".into(), Some(AdmissionSite::Node(id)));
            }
        }
    }
}
