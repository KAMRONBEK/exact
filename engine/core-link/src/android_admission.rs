//! What an Android host can present: checked at compile time and again when an app is linked.
use super::*;

#[path = "android_interactive.rs"]
mod interactive;

/// The literal strings supplied to an image, including through forwarded props.
/// A computed argument leaves the set open and needs a prepared host.
pub fn android_image_literals(plan: &Plan, binding: BindingsRow) -> Option<Vec<&str>> {
    use exact_plan::{Opcode, StrId};
    let mut pending = vec![binding.expr];
    let mut seen = BTreeSet::new();
    let mut paths = Vec::new();
    while let Some(expr) = pending.pop() {
        let code = plan.code_at(expr);
        if let Some(id) = exact_core_plan::direct(&code, Opcode::Str) {
            paths.push(plan.str(StrId(id)));
            continue;
        }
        let id = exact_core_plan::direct(&code, Opcode::LoadDerive)?;
        if seen.insert(id) {
            let (def, index) = plan.component_prop(id)?;
            for site in plan.component_uses.iter().filter(|site| site.def == def) {
                let arg = site.args.iter().nth(index as usize)?;
                pending.push(plan.arg(arg).expr);
            }
        }
    }
    (!paths.is_empty()).then_some(paths)
}

/// Admission for the Android source host (LLP 1209.002 D1). `streams` has the rows of
/// `event_streams`. Every other resource needs a host pack.
pub fn check_android_source_plan(plan: &Plan, streams: &str) -> Result<(), String> {
    use exact_core_plan::vocab::{NodeType, PropId, StyleId::*};
    use exact_plan::EventKind;

    if crate::plan_uses_composition(plan) {
        return Err("For compositionstart, compositionend or isComposing on Windows, supply --host-pack STAGE built with the Android hybrid host for this plan.".into());
    }
    let paragraphs = crate::plan_uses_paragraphs(plan);
    if plan.nodes.iter().any(|node| {
        node.node_type != NodeType::View as u8
            && exact_core_plan::node_bindings(plan, &node).any(|b| b.is_style(BackgroundImage))
    }) {
        return Err("Set background-image on a view containing the text or image.".into());
    }
    let looks = || plan.looks.iter().flat_map(|look| look.bindings.iter());
    if looks().any(|id| plan.binding(id).is_style(BoxShadow)) {
        return Err("Android draws no box-shadow in a state block such as :hover. Set box-shadow on the view itself.".into());
    }
    let run_binding = |b: BindingsRow| {
        b.is_prop(PropId::Text)
            || b.is_prop(PropId::FontShorthand)
            || matches!(
                b.style_id(),
                Some(
                    FontSize
                        | FontWeight
                        | FontStyle
                        | FontFamily
                        | FontVariantNumeric
                        | LetterSpacing
                        | TextColor
                )
            )
    };
    // Android measures and paints each run as a span with no layout box of its own.
    let text = |id| plan.node(id).node_type == NodeType::Text as u8;
    if exact_core_plan::mount_parents(plan).any(text)
        || plan.nodes.iter().any(|node| {
            node.parent.is_some_and(text)
                && (node.node_type != NodeType::Text as u8
                    || !exact_core_plan::node_bindings(plan, &node).all(run_binding))
        })
    {
        return Err("An inline text run supports text, color, font styles and letter spacing. Set padding and background-color on the paragraph. Place images outside it.".into());
    }
    let text_value =
        |b: BindingsRow| b.direct_text(plan).is_some() || interactive::local_read(plan, b.expr);
    let supported = |b: BindingsRow, button: bool, field: bool| {
        if field {
            if b.is_prop(PropId::Value) {
                return interactive::slot_read(plan, b.expr, exact_plan::TypeKind::String);
            }
            if b.is_prop(PropId::Placeholder)
                || b.is_prop(PropId::AccessibilityLabel)
                || b.is_prop(PropId::SemanticTag)
                || b.is_prop(PropId::TextAxis)
                || b.is_style(FieldSizing)
            {
                return b.direct_text(plan).is_some();
            }
            if b.is_prop(PropId::Type) {
                return b.direct_text(plan) == Some("text");
            }
        }
        if button
            && !b.written
            && (b.is_prop(PropId::Type)
                || b.is_prop(PropId::AccessibilityRole)
                || b.is_style(Appearance)
                || b.is_style(BoxSizing))
        {
            return b.direct_text(plan).is_some();
        }
        if b.is_prop(PropId::TestId)
            || b.is_prop(PropId::StatusBarStyle)
            || b.is_prop(PropId::NavigationBarStyle)
        {
            return b.direct_text(plan).is_some();
        }
        if b.is_prop(PropId::ImageSource) {
            return android_image_literals(plan, b).is_some_and(|paths| {
                paths
                    .iter()
                    .all(|src| src.trim_start_matches("./").starts_with("assets/"))
            });
        }
        if b.is_prop(PropId::Text) {
            return text_value(b);
        }
        let style = match b.style_id() {
            Some(
                Width | Height | PaddingTop | PaddingRight | PaddingBottom | PaddingLeft
                | PaddingInlineStart | PaddingInlineEnd,
            ) => true,
            Some(Display | FlexDirection | AlignItems | JustifyContent) => true,
            Some(RowGap | ColumnGap) => true,
            Some(AccentColor | ColorScheme | BackgroundColor) => true,
            Some(BackgroundImage | BoxShadow) => true,
            Some(Rotate | RotateAxis | Scale | TransformOrigin) => true,
            Some(Translate | TranslatePercent | TranslateZ) => true,
            Some(
                LineHeight | LineClamp | WhiteSpace | TextAlign | TextWrapStyle | OverflowWrap,
            ) => !paragraphs,
            _ => run_binding(b),
        };
        style
            && exact_core_plan::literal_value(plan, &b).is_some_and(|value| {
                !(b.is_style(BackgroundImage) || b.is_style(BoxShadow))
                    || crate::parse_style(plan, &b, &value).is_some()
            })
    };
    let image_label = |n: &exact_plan::NodesRow, b: BindingsRow| {
        n.node_type == NodeType::Image as u8 && b.is_prop(PropId::AccessibilityLabel)
    };
    if plan.nodes.iter().any(|n| {
        exact_core_plan::node_bindings(plan, &n).any(|b| {
            image_label(&n, b) && !text_value(b) && android_image_literals(plan, b).is_none()
        })
    }) {
        return Err("On Windows, write an image's alt as text or as a template of local state, such as alt=`Photo ${count}`. For another alt, supply --host-pack STAGE.".into());
    }
    if !plan.nodes.iter().all(|n| {
        let button = exact_core_plan::button_box(plan, &n) || exact_core_plan::button(plan, &n);
        let hears = |event| exact_core_plan::handles(plan, &n, event);
        let input = hears(EventKind::Input);
        let field = n.node_type == NodeType::TextInput as u8
            && n.handlers.len == 1 + u32::from(hears(EventKind::Submit))
            && input
            && exact_core_plan::node_bindings(plan, &n).any(|b| b.is_prop(PropId::Value));
        ((button && !input)
            || field
            || (n.handlers.is_empty()
                && matches!(
                    NodeType::from_wire(n.node_type),
                    Some(NodeType::View | NodeType::Text | NodeType::Image)
                )))
            && exact_core_plan::node_bindings(plan, &n)
                .all(|b| image_label(&n, b) || supported(b, button, field))
    }) || !looks().all(|id| supported(plan.binding(id), false, false))
        || !interactive::supported(plan)
        || !(plan.resources.iter()).all(|r| interactive::stream(plan, &r, streams))
        || !(plan.sources.iter()).all(|s| plan.resources.iter().any(|r| r.source == s.name))
        || !plan.routes.is_empty()
        || !plan.timers.is_empty()
        || !plan.keyframes.is_empty()
        || plan.root_settings_required()
        || exact_core_plan::wakelock_required(plan)
        || exact_core_plan::window_requests_required(plan)
        || (paragraphs && crate::plan_needs_tier2_text(plan))
    {
        return Err("Windows source builds support views, text, bundled images, buttons, keyed rows and text inputs with local state, declared sounds and `event_streams`. Supply --host-pack STAGE for another app.".into());
    }
    // The core linker refuses the same values, but only after the build has staged its files.
    let admission =
        super::android_target().admit_on(AdmissionHost::AndroidCanvas, plan, |_, _| {})?;
    if let Some(key) = admission.missing.keys().next() {
        let name = key.rsplit('.').next().unwrap().replace('_', "-");
        return Err(format!("Android cannot present this use of `{name}`. Run exact check android to find it and see what Android accepts."));
    }
    Ok(())
}

pub struct PresenterRefusal {
    pub key: String,
    pub message: String,
    pub repair: String,
    pub sites: BTreeSet<AdmissionSite>,
}

/// Check the commands at compile time and again with the linked Android presenters.
pub fn check_android_commands(
    plan: &Plan,
    fields: bool,
    replacements: bool,
    reveals: bool,
    captures: bool,
) -> Result<(), &'static str> {
    let mut check = Ok(());
    exact_core_plan::any_command(plan, |name, arity| {
        check = match (name, arity) {
            ("setRangeText", _) if fields && replacements => Ok(()),
            ("setRangeText", _) => {
                Err("setRangeText requires --cfg exact_field_commands --cfg exact_set_range_text")
            }
            ("setSelectionRange", 5) => Err("Remove `affinity` from `setSelectionRange` on Android."),
            ("focus" | "selectText", 1) | ("blur", 0 | 1) | ("setSelectionRange", 3 | 4) | ("format", _) if fields => Ok(()),
            ("focus" | "selectText" | "blur" | "setSelectionRange" | "format", _) => {
                Err("Use focus(id), selectText(id), blur(), blur(id), setSelectionRange(id, start, end) or format(id, command) with --cfg exact_field_commands")
            }
            ("scrollIntoView", 4 | 7) if reveals => Ok(()),
            ("scrollIntoView", _) => {
                Err("Use element or keyed scrollIntoView with --cfg exact_list_reveals")
            }
            ("scrollBy", _) if !reveals => Err("scrollBy requires --cfg exact_list_reveals"),
            ("captureScreenshot", _) if !captures => {
                Err("captureScreenshot requires --cfg exact_native --cfg exact_canvas_capture")
            }
            _ => Ok(()),
        };
        check.is_err()
    });
    check
}

/// Android check and the APK linker must reject the same missing presenters.
pub fn android_presenter_refusals(p: &Plan) -> impl Iterator<Item = PresenterRefusal> {
    use exact_core_plan::binding_closed_values;
    use exact_core_plan::presentation::{
        carries, drag, list_pivot, may_have_gesture, scale_origin, slop_edge, transition_text,
    };
    use exact_motion::{Property, Transitions};
    use std::collections::BTreeMap;

    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    enum Gap {
        Transition(Property),
        Visibility(String),
        VisibilityValue,
        ListTransition,
        ListExit,
        ListControl(&'static str),
        OpenTransition,
        OpenAnimation,
        PivotTracks,
        OpenBackground,
        HitSlop,
        InitialColour,
        Input(String),
        DateStep,

        Format,
        Frame(String),
        FrameCommand(String),
        Decorations(String),
        Atoms(String),
        Seek,
        Picture,
        PictureOptions,
    }

    let mut gaps = BTreeMap::<Gap, BTreeSet<_>>::new();
    if !crate::reader::selected(p) {
        // The build links the page host only for an `iframe`. Without one, `reload(id)` does nothing.
        exact_core_plan::any_command(p, |name, n| {
            if name != "reload" && exact_core_plan::frame_command(name, n as usize) {
                gaps.entry(Gap::FrameCommand(name.into())).or_default();
            }
            false
        });
    }
    if exact_core_plan::uses_media_seek(p)
        && !crate::plan_uses_video(p)
        && !exact_core_plan::native_tables::uses_audio(p)
    {
        gaps.entry(Gap::Seek).or_default();
    }
    if !crate::plan_uses_markdown_field(p)
        && exact_core_plan::any_command(p, |name, _| name == "format")
    {
        gaps.entry(Gap::Format).or_default();
    }
    let commands = |wrong: fn(&str, u64) -> bool| exact_core_plan::any_command(p, wrong);
    if commands(|name, n| name == "requestPictureInPicture" && n != 1) {
        gaps.entry(Gap::PictureOptions).or_default();
    }
    if !crate::plan_uses_video(p) && commands(|name, _| name.ends_with("PictureInPicture")) {
        gaps.entry(Gap::Picture).or_default();
    }
    let mut hides = BTreeSet::new();
    let mut record = |gap, site| gaps.entry(gap).or_default().insert(site);
    for (i, node) in p.nodes.iter().enumerate() {
        use exact_core_plan::{native_tables::unsupported_field_type, vocab};
        let control = node.node_type == vocab::NodeType::Control as u8;
        let field = node.node_type == vocab::NodeType::TextInput as u8;
        if let Some(step) = exact_core_plan::unkept_date_step(p, &node) {
            let site = AdmissionSite::NodeBinding(NodesId(i as u32), step);
            record(Gap::DateStep, site);
        }
        for b in exact_core_plan::node_bindings(p, &node) {
            if exact_core_plan::visibility::declaration(&b) {
                let id = NodesId(i as u32);
                let valid = binding_closed_values(p, &b, |v| {
                    if matches!(v, exact_plan::Value::Option(None)) {
                        return Some(());
                    }
                    let text = v.as_str()?;
                    if text.trim().eq_ignore_ascii_case("unset")
                        || text.trim().eq_ignore_ascii_case("inherit")
                    {
                        return Some(());
                    }
                    if !exact_core_plan::visibility::word(text)? {
                        hides.insert(id);
                    }
                    Some(())
                });
                if valid.is_none() {
                    record(Gap::VisibilityValue, AdmissionSite::Node(id));
                }
            } else if exact_core_plan::visibility::has_hidden_stop(p, &b) {
                hides.insert(NodesId(i as u32));
            }
            let kind = if field {
                unsupported_field_type(p, &b)
            } else {
                b.direct_text(p)
                    .filter(|kind| control && b.is_prop(vocab::PropId::Type) && *kind == "radio")
            };
            if let Some(kind) = kind {
                record(
                    Gap::Input(kind.into()),
                    AdmissionSite::Node(NodesId(i as u32)),
                );
            }
        }
    }
    use exact_core_plan::vocab::PropId;
    let decorations = crate::check_decorations(p, exact_core_plan::AdmissionHost::AndroidCanvas);
    for (prop, result) in [
        (PropId::Decorations, decorations.map_err(Gap::Decorations)),
        (PropId::AtomFaces, crate::check_atoms(p).map_err(Gap::Atoms)),
    ] {
        let Err(gap) = result else { continue };
        for (i, node) in p.nodes.iter().enumerate() {
            if exact_core_plan::node_bindings(p, &node).any(|b| b.is_prop(prop)) {
                record(gap.clone(), AdmissionSite::Node(NodesId(i as u32)));
            }
        }
    }
    if crate::reader::selected(p) {
        let command = crate::reader::android_command(p);
        for (i, node) in p.nodes.iter().enumerate() {
            if node.node_type != exact_core_plan::vocab::NodeType::WebView as u8 {
                continue;
            }
            let site = AdmissionSite::Node(NodesId(i as u32));
            if let Err(error) = crate::reader::android(p, node) {
                record(Gap::Frame(error), site);
            }
            if let Some(reason) = &command {
                record(Gap::Frame(format!("Android iframe {reason}.")), site);
            }
        }
    }
    // A gesture's engine times the translation, scale and rotation of its box, and only the
    // first two of a photo that a handle drags.
    let gestured: BTreeSet<_> = p
        .nodes
        .iter()
        .filter(|node| may_have_gesture(p, node))
        .flat_map(|node| node.bindings.iter())
        .collect();
    let photos: BTreeSet<_> = (0..p.nodes.len() as u32)
        .filter_map(|id| drag(p, NodesId(id), true))
        .flat_map(|(target, _)| p.node(target).bindings.iter())
        .collect();
    // The handle's engine knows only the pixels of the photo's translation.
    let percents: BTreeSet<_> = p
        .nodes
        .iter()
        .filter(|node| {
            node.bindings.iter().any(|id| {
                photos.contains(&id)
                    && crate::open_lengths::moves_by_percent(
                        p,
                        id.0 as usize,
                        &p.binding(id),
                        false,
                    )
            })
        })
        .flat_map(|node| node.bindings.iter())
        .collect();
    let mut moving = BTreeSet::new();
    if crate::animates_list(p) {
        for (i, node) in p.nodes.iter().enumerate() {
            for (id, b) in node
                .bindings
                .iter()
                .zip(exact_core_plan::node_bindings(p, &node))
            {
                let exit = b.is_style(StyleId::ExitAnimation);
                if !exit && !b.is_style(StyleId::Animation) {
                    continue;
                }
                let mut plays = false;
                let _ = binding_closed_values(p, &b, |v| {
                    if let Some(list) = v
                        .as_str()
                        .and_then(|s| exact_core_plan::named_animations(p, s.trim()))
                    {
                        plays |= list
                            .0
                            .iter()
                            .any(|a| a.keyframes.transforms().next().is_some());
                    }
                    Some(())
                });
                if plays {
                    if exit {
                        record(Gap::ListExit, AdmissionSite::Binding(id));
                    } else {
                        moving.insert(NodesId(i as u32));
                    }
                }
            }
        }
    }
    // The list shares rotation's clock. A gesture or a keyframe player owns its own sample.
    use exact_core_plan::presentation::{transition_properties, LIST_TRANSITION};
    let mut conflicts = BTreeSet::new();
    let mut invalid_panels = BTreeSet::new();
    for (i, node) in p.nodes.iter().enumerate() {
        let bindings = || exact_core_plan::node_bindings(p, &node);
        for (id, b) in node.bindings.iter().zip(bindings()) {
            if b.is_style(StyleId::Transition)
                && !exact_core_plan::visibility::apple_transition(p, &node, &b, || true)
            {
                invalid_panels.insert(id);
            }
        }
        if exact_core_plan::vocab::NodeType::from_wire(node.node_type)
            .is_some_and(|ty| ty.svg_tag().is_some())
            || !bindings().any(|b| b.is_style(StyleId::Transform))
        {
            continue;
        }
        let bits = bindings().fold(0, |bits, b| bits | transition_properties(p, &b));
        if bits & LIST_TRANSITION == 0 {
            continue;
        }
        let animates = bindings().any(|b| {
            b.is_style(StyleId::Animation)
                && binding_closed_values(p, &b, |v| {
                    transition_text(&v)?
                        .eq_ignore_ascii_case("none")
                        .then_some(())
                })
                .is_none()
        });
        if bits & 128 != 0 || animates {
            conflicts.extend(node.bindings.iter());
        }
        moving.insert(NodesId(i as u32));
    }
    #[cfg(not(exact_core_product))]
    if !hides.is_empty() {
        for child in exact_core_plan::visibility::independent_children(p) {
            let repair = "Write visibility=\"unset\" on the child and remove its delay, or move a visible or fixed child beside the hidden box.";
            record(Gap::Visibility(repair.into()), AdmissionSite::Node(child));
        }
    }
    if !moving.is_empty() || !hides.is_empty() {
        use exact_core_plan::vocab::NodeType;
        let mut cache = Default::default();
        let mounts = exact_core_plan::Mounts::<{ u32::MAX }>::new(p, &mut cache);
        for (i, node) in p.nodes.iter().enumerate() {
            let id = NodesId(i as u32);
            let around = || mounts.ancestors(&node);
            let inside = |set: &BTreeSet<_>| {
                set.contains(&id) || !set.is_empty() && around().iter().any(|n| set.contains(n))
            };
            let native = match NodeType::from_wire(node.node_type) {
                Some(NodeType::TextInput) => "input",
                Some(NodeType::WebView) => "iframe",
                Some(NodeType::Video) => "video",
                Some(NodeType::NativeView) => "native view",
                Some(NodeType::Control) => {
                    match exact_core_plan::literal_text(p, &node, PropId::Type) {
                        Some("button" | "progress") => "",
                        _ => "input",
                    }
                }
                _ => "",
            };
            if !native.is_empty() && inside(&moving) {
                record(Gap::ListControl(native), AdmissionSite::Node(id));
            }
            if hides.is_empty() {
                continue;
            }
            let kind = if !native.is_empty() {
                native
            } else if node.node_type == NodeType::Canvas as u8 && node.surface.is_some() {
                "canvas surface"
            } else if exact_core_plan::node_bindings(p, &node).any(|b| b.is_prop(PropId::Popover)) {
                "popover"
            } else if exact_core_plan::literal_text(p, &node, PropId::SemanticTag) == Some("dialog")
                || exact_core_plan::node_bindings(p, &node).any(|b| {
                    b.is_prop(PropId::AccessibilityRole)
                        && binding_closed_values(p, &b, |v| {
                            (!exact_core_plan::native_tables::is_alertdialog_role(v.as_str()?))
                                .then_some(())
                        })
                        .is_none()
                })
            {
                "dialog"
            } else if node.node_type == NodeType::Text as u8
                && hides.contains(&id)
                && around()
                    .iter()
                    .any(|n| p.node(*n).node_type == NodeType::Text as u8)
            {
                let repair =
                    "Set visibility on the whole paragraph, or use an if to remove the text run.";
                record(Gap::Visibility(repair.into()), AdmissionSite::Node(id));
                continue;
            } else {
                continue;
            };
            if inside(&hides) {
                let repair = format!("Move the {kind} outside the box with visibility, or use an if to remove the {kind}.");
                record(Gap::Visibility(repair), AdmissionSite::Node(id));
            }
        }
    }
    let listed: BTreeSet<_> = p
        .nodes
        .iter()
        .enumerate()
        .filter(|(i, node)| {
            moving.contains(&NodesId(*i as u32))
                || exact_core_plan::vocab::NodeType::from_wire(node.node_type)
                    .is_some_and(|ty| ty.svg_tag().is_none())
                    && exact_core_plan::node_bindings(p, node)
                        .any(|b| b.is_style(StyleId::Transform))
        })
        .flat_map(|(_, node)| node.bindings.iter())
        .collect();
    // A list carries its own pivot. Only a separate scale reserves translation.
    let pivots: BTreeSet<_> = p
        .nodes
        .iter()
        .filter(|node| exact_core_plan::node_bindings(p, node).any(|b| scale_origin(p, node, &b)))
        .filter(|node| {
            !list_pivot(p, node)
                || exact_core_plan::vocab::NodeType::from_wire(node.node_type)
                    .is_some_and(|ty| ty.svg_tag().is_some())
        })
        .flat_map(|node| node.bindings.iter())
        .collect();
    // The canvas receives the width and colour of each edge.
    for (index, b) in p.bindings.iter().enumerate() {
        if b.kind != exact_plan::BindingKind::Style {
            continue;
        }
        let id = BindingsId(index as u32);
        let site = AdmissionSite::Binding(id);
        if b.is_style(StyleId::Animation) || b.is_style(StyleId::ExitAnimation) {
            if crate::literal_value(p, &b).is_none()
                && product_forms(p, &b, ANDROID_STYLES).is_none()
            {
                record(Gap::OpenAnimation, site);
            } else if pivots.contains(&id)
                && !crate::appkit::all_stops(p, &b, |s| s.translate.is_none() && s.rotate.is_none())
            {
                record(Gap::PivotTracks, site);
            }
        } else if b.is_style(StyleId::BackgroundImage) {
            // Admission names a listed value that Android cannot draw.
            let any = |_: &Plan, _: &BindingsRow, _: &_| Some(exact_core_plan::Declaration::Clear);
            if crate::literal_value(p, &b).is_none()
                && exact_core_plan::guarded_forms::<{ crate::STYLE_CHOICES }>(p, &b, any).is_none()
            {
                record(Gap::OpenBackground, site);
            }
        } else if b.id == StyleId::Transition as u16 {
            // One entry the row cannot carry drops the whole list.
            let supported = exact_core_plan::presentation::transition_supported(
                p,
                &b,
                exact_core_plan::AdmissionHost::AndroidCanvas,
                crate::open_colours::android,
            );
            let plays = |property| {
                supported
                    && match property {
                        Property::Translate => !pivots.contains(&id) && !percents.contains(&id),
                        Property::Visibility => !invalid_panels.contains(&id),
                        Property::Rotate => !photos.contains(&id),
                        Property::Scale => true,
                        _ => !gestured.contains(&id) && !photos.contains(&id),
                    }
            };
            let known = binding_closed_values(p, &b, |value| {
                let rows = Transitions::parse(transition_text(&value)?).ok()?;
                use exact_motion::TransitionProperty::{All, Transform};
                if rows
                    .0
                    .iter()
                    .rev()
                    .find(|row| matches!(row.property, All | Transform))
                    .is_some_and(|row| {
                        row.starts()
                            && (row.property == Transform || listed.contains(&id))
                            && (row.property == All
                                || !supported
                                || conflicts.contains(&id)
                                || gestured.contains(&id)
                                || photos.contains(&id))
                    })
                {
                    record(Gap::ListTransition, site);
                }
                use Property::{Opacity, Rotate, Scale, Translate, Visibility};
                for property in [Translate, Opacity, Rotate, Scale, Visibility] {
                    if !plays(property) && rows.matching(property).is_some_and(|row| row.starts()) {
                        record(Gap::Transition(property), site);
                    }
                }
                Some(())
            });
            if known.is_none() {
                record(Gap::OpenTransition, site);
            }
        } else if b.style_id().and_then(slop_edge).is_some() && !carries(p, &b) {
            record(Gap::HitSlop, site);
        } else if crate::open_colours::invalid_initial_colour(p, &b) {
            record(Gap::InitialColour, site);
        }
    }
    gaps.into_iter().map(|(gap, sites)| {
        let (key, message, repair) = match gap {
            Gap::VisibilityValue => (
                "host.android.visibility.value".into(),
                "Android needs to know the possible values of visibility.".into(),
                "Write visibility=(open ? \"visible\" : \"hidden\") or a literal visibility keyword.".into(),
            ),
            Gap::Visibility(repair) => (
                "host.android.visibility".into(),
                "Android hides a canvas box and all its contents together.".into(),
                repair,
            ),
            Gap::Transition(Property::Visibility) => (
                "host.android.transition.visibility".into(),
                "Android cannot time `visibility` on this box.".into(),
                "Set visibility on the same box, choose visible or hidden and use a keyword easing such as linear. Omit a motion wait on the box. For an immediate change, append `visibility 0s`.".into(),
            ),
            Gap::Transition(property) => {
                let name = property.name();
                (
                    format!("host.android.transition.{name}"),
                    format!("Android cannot animate `{name}` with this `transition`."),
                    format!("If the list uses `all`, replace it with the properties to animate. Remove `{name}` from the `transition`, or give every entry an easing that Android plays: a keyword such as `linear`, `cubic-bezier()` or `-exact-spring()`. One entry with another easing or property stops the whole list. Android animates `opacity`, `rotate`, `scale` and `translate`, except `opacity` on a box with a `gesture`, `opacity` and `rotate` on a photo that `transformDragFor` moves, and `translate` beside `transform-origin` on a box without a `transform` list. On such a photo, write the lengths of `translate` in px, not as a percentage."),
                )
            }
            Gap::ListExit => (
                "host.android.exit-animation.transform".into(),
                "Android cannot play a `transform` list in `-exact-exit-animation`.".into(),
                "Use `translate`, `rotate` and `scale` for the exit.".into(),
            ),
            Gap::ListControl(kind) => (
                "host.android.animation.transform".into(),
                format!("Android cannot move this `{kind}` with a moving `transform` list."),
                "Place the control outside the animated box.".into(),
            ),
            Gap::ListTransition => (
                "host.android.transition.transform".into(),
                "Android cannot transition `transform` on this box.".into(),
                "Use `transition=\"transform 300ms ease\"` on a canvas box. Put gestures, keyframes and a separate `rotate` transition on a surrounding box.".into(),
            ),
            Gap::OpenAnimation => (
                "host.android.animation".into(),
                "Android cannot read every value of this animation.".into(),
                "Write a complete animation string as a literal or choose between complete literal strings.".into(),
            ),
            Gap::PivotTracks => (
                "host.android.animation.transform-origin".into(),
                "Android keeps a `transform-origin` still only while the keyframes leave `rotate` and `translate` alone.".into(),
                "Move the `rotate` or `translate` keyframes to a box around this one, or remove `transform-origin`.".into(),
            ),
            Gap::OpenBackground => (
                "host.android.background-image".into(),
                "Android cannot read every value of this `background-image`.".into(),
                "Write one complete linear gradient as a literal, or choose between complete literals, as in `background-image=(on ? \"linear-gradient(red, blue)\" : \"none\")`.".into(),
            ),
            Gap::OpenTransition => (
                "host.android.transition".into(),
                "Android cannot check every property in this transition.".into(),
                "Use a literal transition or omit `transition`.".into(),
            ),
            Gap::HitSlop => (
                "host.android.hit-slop".into(),
                "Android takes `-exact-hit-slop` only as fixed pixel lengths.".into(),
                "Write each length in px, such as `-exact-hit-slop=\"8px\"`.".into(),
            ),
            Gap::InitialColour => (
                "host.android.initial-colour".into(),
                "Android cannot read this record field as a colour.".into(),
                "Initialize the field with a colour such as `#123456` or `AccentColor`.".into(),
            ),
            Gap::Input(kind) => (
                format!("host.android.unpresented-control.{kind}"),
                format!("Android cannot display `input type=\"{kind}\"`."),
                match kind.as_str() {
                    "radio" => "Use a `select`, or a `role=\"radiogroup\"` of `button role=\"radio\"` choices.",
                    _ => "Use a `select` of the values to offer, or a text field.",
                }
                .into(),
            ),
            Gap::DateStep => (
                "host.android.date-step".into(),
                format!("Android {}.", exact_core_plan::DATE_STEP_REASON),
                exact_core_plan::DATE_STEP_REPAIR.into(),
            ),
            Gap::FrameCommand(name) => (
                format!("command.{name}"),
                format!("`{name}` needs an `iframe`, and this app has none."),
                "Add an `iframe` with that `id`, or remove the command.".into(),
            ),
            Gap::Seek => (
                "command.fastSeek".into(),
                "`fastSeek` needs a `video` or an `audio`, and this app has none.".into(),
                "Add a player with that `id`, or remove the command.".into(),
            ),
            Gap::Picture => (
                "command.requestPictureInPicture".into(),
                "Picture in picture needs a `video`, and this app has none.".into(),
                "Give `requestPictureInPicture` the `id` of a video, or remove the command.".into(),
            ),
            Gap::PictureOptions => (
                "command.requestPictureInPicture".into(),
                "Android shows only a video in its small window.".into(),
                "Pass `requestPictureInPicture` the `id` of a video alone. Remove the image window options.".into(),
            ),
            Gap::Frame(message) => (
                "host.android.iframe".into(),
                message,
                r#"Use an HTTPS source with a `partition`, or an HTTPS or data:text/html source with sandbox="" or sandbox="allow-scripts". It takes the load, navigate, currententrychange, navigatesuccess and navigateerror handlers, message with `messageOrigins`, and newwindow with a `partition`."#.into(),
            ),
            Gap::Format => (
                "command.format".into(),
                r#"`format` needs a `textarea markup="markdown"`, and this app has none."#.into(),
                r#"Add `markup="markdown"` to the `textarea` with that `id`, or remove the command."#.into(),
            ),
            Gap::Atoms(message) => (
                "prop.atomFaces".into(),
                message,
                "Omit `atoms` and `atomFaces` to keep the plain text.".into(),
            ),
            Gap::Decorations(message) => (
                "prop.decorations".into(),
                message,
                "Omit `decorations` to keep the plain text.".into(),
            ),
        };
        PresenterRefusal { key, message, repair, sites }
    })
    .chain(length_refusals(p, crate::ANDROID_STYLES))
}
