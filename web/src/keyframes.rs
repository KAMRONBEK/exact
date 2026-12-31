//! Collect the rules a document's animation shorthands can name (LLP 1055 D5).
use crate::{lowering, plan::Plan};
use exact_kernel_style::StyleId;
use exact_motion::animation::Animations;
use exact_plan::BindingKind;
use std::collections::BTreeSet;

fn names(value: &lowering::Expr, used: &mut BTreeSet<String>) -> Option<()> {
    match value {
        lowering::Expr::Text(text) => {
            used.extend(Animations::parse(text).ok()?.0.into_iter().map(|a| a.name));
            Some(())
        }
        lowering::Expr::Choose(_, yes, no) => {
            names(yes, used)?;
            names(no, used)
        }
        _ => None,
    }
}

/// The name of a rule in CSS. The page around an embedded app can have another rule of that name,
/// so there it has a digest of the rule.
fn rule_name(plan: &Plan, name: &str) -> String {
    let rule = plan
        .facts
        .route_options
        .embedded
        .then(|| {
            plan.keyframes
                .iter()
                .find(|rule| plan.str(rule.name) == name)
        })
        .flatten();
    match rule {
        Some(rule) => {
            let digest = crate::embed_build::digest(&[plan.str(rule.css)]);
            format!("{name}-{}", &digest[..8])
        }
        None => name.into(),
    }
}

/// The `animation` shorthand of `list`, with the names that `stylesheet` gives the rules.
pub(crate) fn shorthand(plan: &Plan, list: &Animations) -> String {
    let mut list = list.clone();
    for animation in &mut list.0 {
        animation.name = rule_name(plan, &animation.name);
    }
    list.css()
}

/// Writes the rules that the document's animations name, and those in `used`.
pub(crate) fn stylesheet(plan: &Plan, mut used: BTreeSet<String>) -> String {
    if plan.keyframes.is_empty() {
        return String::new();
    }
    used.extend(crate::page_motion::keyframes(plan));
    let looks = plan
        .looks
        .iter()
        .filter(|look| plan.baked_site(&plan.node(look.node)))
        .flat_map(|look| look.bindings.iter().map(|id| plan.binding(id)));
    let dynamic = plan
        .view_bindings()
        .chain(looks)
        .filter(|b| b.kind == BindingKind::Style && b.id == StyleId::Animation as u16)
        .any(|b| {
            lowering::lower(plan, b.expr)
                .ok()
                .and_then(|body| names(&body.value, &mut used))
                .is_none()
        });
    let mut css = String::new();
    for rule in &plan.keyframes {
        let name = plan.str(rule.name);
        if dynamic || used.contains(name) {
            css.push_str("@keyframes ");
            cssparser::serialize_identifier(&rule_name(plan, name), &mut css)
                .expect("write to string");
            css.push('{');
            css.push_str(plan.str(rule.css));
            css.push('}');
        }
    }
    css
}

// Web Animations takes camel-case property names except for custom properties.
fn animation_key(name: &str) -> String {
    if name.starts_with("--") {
        return name.to_owned();
    }
    let mut words = name.split('-');
    let mut key = words.next().unwrap().to_owned();
    for word in words {
        key.push_str(&word[..1].to_ascii_uppercase());
        key.push_str(&word[1..]);
    }
    key
}

pub(crate) fn effect(list: &Animations) -> String {
    use serde_json::json;
    let mut effects = Vec::new();
    let mut reads_style = false;
    for a in &list.0 {
        let stops = &a.keyframes.0;
        let mut timing = json!({"duration":a.duration*1000., "delay":a.delay*1000.,
            "iterations":a.iterations, "direction":a.direction.name(), "fill":a.fill.name()});
        let only_to = stops.len() == 1 && stops[0].offset == 1.;
        if only_to {
            timing["easing"] = json!(a.easing.css());
        }
        let needs_start = !only_to && a.easing != exact_motion::Easing::Linear;
        let mut frames = Vec::new();
        let mut seen = BTreeSet::new();
        let mut initial = Vec::new();
        for stop in stops.iter() {
            let mut frame = json!({"offset":stop.offset});
            if stop.offset < 1. {
                frame["easing"] = json!(stop.easing.as_ref().unwrap_or(&a.easing).css());
            }
            stop.css_properties(|name, css| {
                let key = animation_key(name);
                // An implicit start in Web Animations is linear. Give each
                // missing track its underlying value and CSS interval easing.
                if needs_start && seen.insert(name) && stop.offset > 0. {
                    initial.push(format!("{key:?}:css.getPropertyValue({name:?})"));
                }
                frame[key] = json!(css);
            });
            frames.push(frame.to_string());
        }
        if !initial.is_empty() {
            reads_style = true;
            let easing = json!(a.easing.css());
            let values = initial.join(",");
            frames.insert(0, format!("{{offset:0,easing:{easing},{values}}}"));
        }
        effects.push(format!("[[{}],{timing}]", frames.join(",")));
    }
    let factory = if reads_style { "css=>" } else { "" };
    format!("{factory}[{}]", effects.join(","))
}

/// Whether a copy of the box can hold scroll offsets, or why the box cannot be copied.
pub(crate) fn check_exit(plan: &Plan, site: usize) -> Result<bool, String> {
    use exact_kernel_style::NodeType;
    use exact_plan::NodesId;
    let root = NodesId(site as u32);
    let mut scrolls = false;
    let mut pending = vec![(Some(root), plan.node(root).arm)];
    let mut bodies = BTreeSet::new();
    while let Some((parent, arm)) = pending.pop() {
        if let Some(id) = parent {
            let node = plan.node(id);
            let surface = match NodeType::from_wire(node.node_type) {
                Some(NodeType::Video) => Some("media"),
                Some(NodeType::Canvas) => Some("a canvas"),
                Some(NodeType::WebView) => Some("an iframe"),
                Some(NodeType::NativeView) => Some("a custom view"),
                _ => None,
            };
            if let Some(tag) = surface {
                return Err(format!(
                    "cannot copy {tag}. Move it outside the departing element."
                ));
            }
            scrolls |= node.node_type == NodeType::TextInput as u8
                || NodeType::from_wire(node.node_type).is_some_and(NodeType::scrolls_by_default)
                || [StyleId::OverflowX, StyleId::OverflowY]
                    .iter()
                    .any(|style| crate::mode::style_binding(plan, &node, *style).is_some());
        }
        pending.extend(
            plan.nodes_at(parent, arm)
                .map(|(i, _)| (Some(NodesId(i as u32)), arm)),
        );
        for (_, region) in plan.regions_at(parent, arm) {
            pending.extend(region.arms.iter().map(|a| (None, Some(a))));
        }
        for (i, call) in plan.uses_at(parent, arm) {
            if let Some(fill) = plan
                .use_frame(exact_plan::ComponentUsesId(i as u32))
                .and_then(|f| f.slot_arm)
            {
                pending.push((None, Some(fill)));
            }
            let body = plan.component_def(call.def).arm;
            if bodies.insert(body) {
                pending.push((None, Some(body)));
            }
        }
        for (_, slot) in plan.slots_at(parent, arm) {
            // A nested call supplied its own fill above. For an exit
            // inside the shared body, examine every fill of this outlet.
            if !bodies.contains(&plan.component_def(slot.def).arm) {
                for frame in &plan.component_use_frames {
                    if plan.component_use(frame.use_id).def == slot.def {
                        if let Some(fill) = frame.slot_arm {
                            pending.push((None, Some(fill)));
                        }
                    }
                }
            }
        }
    }
    Ok(scrolls)
}
